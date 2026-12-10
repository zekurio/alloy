package mediaqueue

// Clip-row writes for the media pipeline. Every write is guarded by the
// run's lease (encode_run_id) and reports false once the run has moved on,
// so a stale run that lost its clip to a takeover can never publish.

import (
	"context"
	"fmt"
	"time"

	"github.com/jackc/pgx/v5"

	"github.com/zekurio/alloy/server/internal/db"
	"github.com/zekurio/alloy/server/internal/storage"
)

// sourcePatch is the committed source and the facts probed from it.
type sourcePatch struct {
	SourceKey         string
	SourceContentType string
	SourceVideoCodec  *string
	SourceAudioCodec  *string
	SourceCodecs      *string
	SourceFPS         *int
	SourceSizeBytes   int64
	SourceDurationMs  *int64
	WaveformKey       *string
	CutKey            *string
	// CutCodecs is the RFC 6381 codec list of the committed cut; nil when
	// CutKey is.
	CutCodecs  *string
	DurationMs *int64
	Width      int
	Height     int
}

// thumbPatch is the committed poster.
type thumbPatch struct {
	ThumbKey      *string
	ThumbBlurHash *string
	// ThumbTimeMs is the source time of an owner-picked frame; nil for
	// automatic posters.
	ThumbTimeMs *int64
	// ThumbFailedAt marks content without a usable frame. nil leaves the
	// mark as it is, except that a committed poster clears it.
	ThumbFailedAt *time.Time
}

// renditionRecord is one encoded quality tier of a run.
type renditionRecord struct {
	Name       string
	IsOG       bool
	Height     int
	Width      int
	FPS        int
	StorageKey string
	Codecs     string
	SizeBytes  int64
}

// stageTier labels the encode stage with the tier in progress.
type stageTier struct {
	Name  string
	Index int
	Count int
}

func (p *sourcePatch) apply(u *update) {
	u.set("source_key", p.SourceKey)
	u.set("source_content_type", p.SourceContentType)
	u.set("source_video_codec", p.SourceVideoCodec)
	u.set("source_audio_codec", p.SourceAudioCodec)
	u.set("source_codecs", p.SourceCodecs)
	u.set("source_fps", p.SourceFPS)
	u.set("source_size_bytes", p.SourceSizeBytes)
	u.set("source_duration_ms", p.SourceDurationMs)
	u.set("waveform_key", p.WaveformKey)
	u.set("cut_key", p.CutKey)
	u.set("cut_codecs", p.CutCodecs)
	u.set("duration_ms", p.DurationMs)
	u.set("width", p.Width)
	u.set("height", p.Height)
}

func (p *thumbPatch) apply(u *update) {
	u.set("thumb_key", p.ThumbKey)
	u.set("thumb_blur_hash", p.ThumbBlurHash)
	u.set("thumb_time_ms", p.ThumbTimeMs)
}

// thumbFailedAt is the thumb_failed_at a commit of p writes: its mark, else
// null when it commits a poster, else unchanged (ok false).
func (p *thumbPatch) thumbFailedAt() (value *time.Time, ok bool) {
	if p.ThumbFailedAt != nil {
		return p.ThumbFailedAt, true
	}
	if p.ThumbKey != nil {
		return nil, true
	}
	return nil, false
}

// runStillPresent reports whether the row still holds the run's lease.
func (q *Queue) runStillPresent(ctx context.Context, clipID, runID string) (bool, error) {
	var exists bool
	err := q.pool.QueryRow(ctx, `select exists (select 1 from clip where id = $1 and encode_run_id = $2)`, clipID, runID).Scan(&exists)
	if err != nil {
		return false, fmt.Errorf("check media run lease: %w", err)
	}
	return exists, nil
}

// beginProcessing resets progress at the start of the run body.
func (q *Queue) beginProcessing(ctx context.Context, clipID, runID string) (bool, error) {
	var u update
	u.raw(keepReadyStatusSQL + `, encode_progress = 0, failure_reason = null, updated_at = now()`)
	return execOwned(ctx, q.pool, &u, clipID, runID, "begin media processing")
}

// commitStage persists the active encode stage labels and announces them.
func (q *Queue) commitStage(ctx context.Context, clipID, runID, stage string, tier *stageTier) (bool, error) {
	var u update
	u.set("encode_stage", stage)
	if tier != nil {
		u.set("encode_tier", tier.Name)
		u.set("encode_tier_index", tier.Index)
		u.set("encode_tier_count", tier.Count)
	} else {
		u.raw(`encode_tier = null, encode_tier_index = null, encode_tier_count = null`)
	}
	u.raw(`updated_at = now()`)
	ok, err := execOwned(ctx, q.pool, &u, clipID, runID, "commit media stage")
	if err != nil || !ok {
		return ok, err
	}
	q.hub.PublishUpsertByID(ctx, clipID)
	if q.onStage != nil {
		q.onStage(ctx, clipID, stage, tier)
	}
	return true, nil
}

// commitProgress persists a progress percentage; true when the row advanced.
func (q *Queue) commitProgress(ctx context.Context, clipID, runID string, pct int) (bool, error) {
	tag, err := q.pool.Exec(ctx, `
		update clip set encode_progress = $3, updated_at = now()
		where id = $1 and encode_run_id = $2 and encode_progress < $3`, clipID, runID, pct)
	if err != nil {
		return false, fmt.Errorf("commit media progress: %w", err)
	}
	return tag.RowsAffected() > 0, nil
}

// assetKeys are the asset key columns of a clip row.
type assetKeys struct {
	source, waveform, cut, thumb *string
}

// assetReplacement is commitAssetReplacement's input.
type assetReplacement struct {
	columns func(u *update)
	// replaced picks the current keys this write may displace.
	replaced     func(current assetKeys) []*string
	retainedKeys []*string
	reason       string
	// alsoQueue queues deletions of its own in the transaction and returns
	// their count.
	alsoQueue func(tx pgx.Tx) (int, error)
}

// commitAssetReplacement locks the row the run still owns, applies the
// columns, and queues deletion of the displaced assets the retained keys no
// longer reference, all in one transaction. It reports false when the run
// lost the row.
func (q *Queue) commitAssetReplacement(ctx context.Context, clipID, runID string, r assetReplacement) (bool, error) {
	queued := 0
	owned := false
	err := db.Tx(ctx, q.pool, func(tx pgx.Tx) error {
		var current assetKeys
		err := tx.QueryRow(ctx, `
			select source_key, waveform_key, cut_key, thumb_key from clip
			where id = $1 and encode_run_id = $2 limit 1 for update`, clipID, runID).
			Scan(&current.source, &current.waveform, &current.cut, &current.thumb)
		if db.IsNoRows(err) {
			return nil
		}
		if err != nil {
			return err
		}
		var u update
		r.columns(&u)
		u.raw(`updated_at = now()`)
		ok, err := execOwned(ctx, tx, &u, clipID, runID, "commit media assets")
		if err != nil || !ok {
			return err
		}
		intents := storage.MediaAssetDeletionIntents(
			derefAll(r.replaced(current)), derefAll(r.retainedKeys), r.reason, runSource(runID))
		if err := storage.EnqueueDeletions(ctx, tx, intents); err != nil {
			return err
		}
		queued = len(intents)
		if r.alsoQueue != nil {
			n, err := r.alsoQueue(tx)
			if err != nil {
				return err
			}
			queued += n
		}
		owned = true
		return nil
	})
	if err != nil {
		return false, fmt.Errorf("commit media assets: %w", err)
	}
	if queued > 0 {
		q.storage.Deletions.Wake()
	}
	return owned, nil
}

// commitSource commits the source facts and the current cut and waveform,
// and releases the staged upload the source came from.
func (q *Queue) commitSource(ctx context.Context, clipID, runID string, patch *sourcePatch) (bool, error) {
	var owned bool
	err := q.withUploadActivityStopped(ctx, clipID, func() error {
		var err error
		owned, err = q.commitAssetReplacement(ctx, clipID, runID, assetReplacement{
			columns: func(u *update) {
				patch.apply(u)
				u.raw(`thumb_failed_at = null`)
			},
			replaced:     func(c assetKeys) []*string { return []*string{c.source, c.waveform, c.cut} },
			retainedKeys: []*string{&patch.SourceKey, patch.WaveformKey, patch.CutKey},
			reason:       "media source replaced",
			alsoQueue: func(tx pgx.Tx) (int, error) {
				return deleteUploadTicketsWithStorageIntents(ctx, tx, clipID, "media source committed")
			},
		})
		return err
	})
	return owned, err
}

// commitThumb commits the poster.
func (q *Queue) commitThumb(ctx context.Context, clipID, runID string, patch *thumbPatch) (bool, error) {
	return q.commitAssetReplacement(ctx, clipID, runID, assetReplacement{
		columns: func(u *update) {
			patch.apply(u)
			if failedAt, ok := patch.thumbFailedAt(); ok {
				u.set("thumb_failed_at", failedAt)
			}
		},
		replaced:     func(c assetKeys) []*string { return []*string{c.thumb} },
		retainedKeys: []*string{patch.ThumbKey},
		reason:       "media thumbnail replaced",
	})
}

// finishedLease settles a run that published its assets.
func finishedLease(u *update, c completion) {
	u.raw(ClearedStageSQL)
	u.raw(completeRequestSQL(u.arg(c.requestID)))
	u.set("encode_generation", c.targetGeneration)
	u.raw(`encode_failed_generation = null, encode_progress = 100, encode_run_id = null,
		encode_locked_at = null, failure_reason = null, updated_at = now()`)
}

// finishThumbnailBackfill clears a thumbnail-only run after success.
func (q *Queue) finishThumbnailBackfill(ctx context.Context, clipID, runID string, c completion) (bool, error) {
	var u update
	finishedLease(&u, c)
	return execOwned(ctx, q.pool, &u, clipID, runID, "finish thumbnail backfill")
}

// commitThumbFailed marks content as permanently unsuitable for poster
// extraction and settles the run.
func (q *Queue) commitThumbFailed(ctx context.Context, clipID, runID string, c completion) (bool, error) {
	var u update
	finishedLease(&u, c)
	u.raw(`thumb_failed_at = now()`)
	return execOwned(ctx, q.pool, &u, clipID, runID, "commit thumbnail failure")
}

// commitPlayable makes the row publicly playable once its source and poster
// are committed, while the ladder continues under the same lease. This is
// the eager-release moment, so a public clip gets its write-once
// published_at here. It leaves encode_progress alone: only the ready commit
// owns the full encode result, and it announces the clip once the link
// preview rendition is reachable.
func (q *Queue) commitPlayable(ctx context.Context, clipID, runID string) (bool, error) {
	var u update
	u.raw(`status = 'ready', ` + publishedAtSQL + `, updated_at = now()`)
	return execOwned(ctx, q.pool, &u, clipID, runID, "commit playable clip")
}

// currentAssets are the asset keys a clip row points at now.
type currentAssets struct {
	keys       assetKeys
	renditions []string
}

// currentAssetKeys reads what the row points at now, so a failing run never
// deletes live assets. nil when the clip is gone.
func (q *Queue) currentAssetKeys(ctx context.Context, clipID string) (*currentAssets, error) {
	var out currentAssets
	err := q.pool.QueryRow(ctx, `
		select c.source_key, c.waveform_key, c.cut_key, c.thumb_key,
			array(select r.storage_key from clip_rendition r where r.clip_id = c.id)
		from clip c where c.id = $1`, clipID).
		Scan(&out.keys.source, &out.keys.waveform, &out.keys.cut, &out.keys.thumb, &out.renditions)
	if db.IsNoRows(err) {
		return nil, nil
	}
	if err != nil {
		return nil, fmt.Errorf("read current clip assets: %w", err)
	}
	return &out, nil
}

func runSource(runID string) storage.DeletionSource {
	return storage.DeletionSource{Type: storage.SourceMediaRun, ID: runID}
}

func derefAll(keys []*string) []string {
	out := make([]string, 0, len(keys))
	for _, key := range keys {
		if key != nil {
			out = append(out, *key)
		}
	}
	return out
}

func ptr[T any](v T) *T { return &v }
