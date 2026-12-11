package mediaqueue

import (
	"context"
	"errors"
	"fmt"
	"strings"

	"github.com/jackc/pgx/v5"

	"github.com/zekurio/alloy/server/internal/db"
	"github.com/zekurio/alloy/server/internal/storage"
)

// readyPatch is everything the ready commit writes besides the renditions.
type readyPatch struct {
	sourcePatch
	thumbPatch
	EncodeFingerprint string
}

type readyResult struct {
	committed       bool
	webhookClaims   int
	queuedDeletions int
}

// errScreenshotQuota is a user-visible failure reason.
var errScreenshotQuota = errors.New("Processed screenshot exceeds storage quota")

// commitClipMediaReady swaps the run's outputs in, renditions included, in
// one transaction, so readers never see a partial ladder. It stamps
// published_at under the same rule as commitPlayable, which covers retried
// runs whose source (and so the playable transition) predates them. Only a
// clip's first completed encode claims webhook announcements. It reports
// false when the run lost the row.
func (q *Queue) commitClipMediaReady(ctx context.Context, clipID, runID string, patch *readyPatch, renditions []renditionRecord, c completion) (bool, error) {
	var result readyResult
	err := q.withUploadActivityStopped(ctx, clipID, func() error {
		return db.Tx(ctx, q.pool, func(tx pgx.Tx) error {
			var err error
			result, err = q.commitReadyTx(ctx, tx, clipID, runID, patch, renditions, c)
			return err
		})
	})
	if err != nil {
		if errors.Is(err, errScreenshotQuota) {
			return false, errScreenshotQuota
		}
		return false, fmt.Errorf("commit clip media ready: %w", err)
	}
	if result.queuedDeletions > 0 {
		q.storage.Deletions.Wake()
	}
	if q.webhooks != nil {
		q.webhooks.WakeClaimedClipPublishedDeliveries(result.webhookClaims)
	}
	return result.committed, nil
}

func (q *Queue) commitReadyTx(ctx context.Context, tx pgx.Tx, clipID, runID string, patch *readyPatch, renditions []renditionRecord, c completion) (readyResult, error) {
	// A processed screenshot replaces the upload's bytes, so it is checked
	// against the owner's quota again, under the owner's row lock.
	var quota *storage.QuotaState
	if strings.HasPrefix(patch.SourceContentType, "image/") {
		var ownerID string
		err := tx.QueryRow(ctx, `select author_id from clip where id = $1`, clipID).Scan(&ownerID)
		if err != nil && !db.IsNoRows(err) {
			return readyResult{}, err
		}
		if err == nil {
			state, err := storage.LockedQuotaState(ctx, tx, ownerID)
			if err != nil {
				return readyResult{}, err
			}
			quota = &state
		}
	}

	var (
		current           assetKeys
		currentSourceSize *int64
		currentFP         *string
	)
	err := tx.QueryRow(ctx, `
		select source_key, source_size_bytes, waveform_key, cut_key, thumb_key, encode_fingerprint
		from clip where id = $1 and encode_run_id = $2 limit 1 for update`, clipID, runID).
		Scan(&current.source, &currentSourceSize, &current.waveform, &current.cut, &current.thumb, &currentFP)
	if db.IsNoRows(err) {
		return readyResult{}, nil
	}
	if err != nil {
		return readyResult{}, err
	}
	if quota != nil && quota.QuotaBytes != nil {
		reserved := int64(0)
		if currentSourceSize != nil {
			reserved = *currentSourceSize
		}
		if storage.UploadWouldExceedQuota(*quota.QuotaBytes, quota.UsedBytes, patch.SourceSizeBytes, reserved) {
			return readyResult{}, errScreenshotQuota
		}
	}

	var previous []string
	if err := tx.QueryRow(ctx, `select array(select storage_key from clip_rendition where clip_id = $1)`, clipID).Scan(&previous); err != nil {
		return readyResult{}, err
	}

	var u update
	patch.sourcePatch.apply(&u)
	patch.thumbPatch.apply(&u)
	// The source columns reset the thumbnail failure mark and the poster
	// may set it again.
	failedAt, _ := patch.thumbPatch.thumbFailedAt()
	u.set("thumb_failed_at", failedAt)
	u.raw(ClearedStageSQL)
	u.raw(`status = 'ready', ` + publishedAtSQL)
	u.set("encode_fingerprint", patch.EncodeFingerprint)
	u.raw(`encode_failed_fingerprint = null`)
	u.set("encode_generation", c.targetGeneration)
	u.raw(`encode_failed_generation = null, encode_progress = 100`)
	u.raw(completeRequestSQL(u.arg(c.requestID)))
	u.raw(`encode_run_id = null, encode_locked_at = null, failure_reason = null, updated_at = now()`)
	ok, err := execOwned(ctx, tx, &u, clipID, runID, "mark clip ready")
	if err != nil || !ok {
		return readyResult{}, err
	}

	keys := append(derefAll([]*string{current.source, current.waveform, current.cut, current.thumb}), previous...)
	retained := derefAll([]*string{&patch.SourceKey, patch.WaveformKey, patch.CutKey, patch.ThumbKey})
	for _, r := range renditions {
		retained = append(retained, r.StorageKey)
	}
	intents := storage.MediaAssetDeletionIntents(keys, retained, "media output replaced", runSource(runID))
	if err := storage.EnqueueDeletions(ctx, tx, intents); err != nil {
		return readyResult{}, err
	}
	if err := replaceRenditions(ctx, tx, clipID, renditions); err != nil {
		return readyResult{}, err
	}
	staged, err := deleteUploadTicketsWithStorageIntents(ctx, tx, clipID, "media source committed")
	if err != nil {
		return readyResult{}, err
	}

	result := readyResult{committed: true, queuedDeletions: len(intents) + staged}
	// A publish moment is the commit that first makes the clip
	// announceable. The fingerprint is written only here and never cleared,
	// so a null read under the lock means no encode has completed before.
	// Re-encodes and backfills therefore leave the ledger as it is.
	if currentFP == nil && q.webhooks != nil {
		result.webhookClaims, err = q.webhooks.ClaimClipPublishedDeliveries(ctx, tx, clipID, "")
		if err != nil {
			return readyResult{}, err
		}
	}
	return result, nil
}

func replaceRenditions(ctx context.Context, tx pgx.Tx, clipID string, renditions []renditionRecord) error {
	if _, err := tx.Exec(ctx, `delete from clip_rendition where clip_id = $1`, clipID); err != nil {
		return err
	}
	if len(renditions) == 0 {
		return nil
	}
	n := len(renditions)
	names, keys, codecs := make([]string, n), make([]string, n), make([]string, n)
	og := make([]bool, n)
	heights, widths, fps := make([]int32, n), make([]int32, n), make([]int32, n)
	sizes := make([]int64, n)
	for i, r := range renditions {
		names[i], keys[i], codecs[i], og[i] = r.Name, r.StorageKey, r.Codecs, r.IsOG
		heights[i], widths[i], fps[i], sizes[i] = int32(r.Height), int32(r.Width), int32(r.FPS), r.SizeBytes
	}
	_, err := tx.Exec(ctx, `
		insert into clip_rendition (clip_id, name, is_og, height, width, fps, storage_key, codecs, size_bytes)
		select $1, r.name, r.is_og, r.height, r.width, r.fps, r.storage_key, r.codecs, r.size_bytes
		from unnest($2::text[], $3::bool[], $4::int[], $5::int[], $6::int[], $7::text[], $8::text[], $9::bigint[])
			with ordinality as r(name, is_og, height, width, fps, storage_key, codecs, size_bytes, ord)
		order by r.ord`,
		clipID, names, og, heights, widths, fps, keys, codecs, sizes)
	return err
}
