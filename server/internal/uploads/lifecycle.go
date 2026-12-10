package uploads

import (
	"context"
	"errors"
	"fmt"
	"slices"
	"time"

	"github.com/jackc/pgx/v5"

	"github.com/zekurio/alloy/server/internal/auth"
	"github.com/zekurio/alloy/server/internal/clips"
	"github.com/zekurio/alloy/server/internal/db"
	"github.com/zekurio/alloy/server/internal/httpx"
	"github.com/zekurio/alloy/server/internal/storage"
)

// clipRow is the part of a clip row the upload lifecycle reads.
type clipRow struct {
	ID                string
	AuthorID          string
	Status            string
	MediaKind         string
	SourceKey         *string
	SourceContentType *string
	SourceSizeBytes   *int64
	SourceDurationMs  *int64
	DurationMs        *int64
	TrimStartMs       *int64
	TrimEndMs         *int64
	ThumbKey          *string
	UploadCleanupAt   *time.Time
	EncodeRunID       *string
}

const clipRowColumns = `id, author_id, status, media_kind, source_key, source_content_type,
	source_size_bytes, source_duration_ms, duration_ms, trim_start_ms, trim_end_ms, thumb_key,
	upload_cleanup_at, encode_run_id::text`

func (c *clipRow) scanTargets() []any {
	return []any{&c.ID, &c.AuthorID, &c.Status, &c.MediaKind, &c.SourceKey, &c.SourceContentType,
		&c.SourceSizeBytes, &c.SourceDurationMs, &c.DurationMs, &c.TrimStartMs, &c.TrimEndMs, &c.ThumbKey,
		&c.UploadCleanupAt, &c.EncodeRunID}
}

func selectClipRow(ctx context.Context, q db.Querier, clipID, suffix string) (*clipRow, error) {
	var row clipRow
	err := q.QueryRow(ctx, `select `+clipRowColumns+` from clip where id = $1 `+suffix, clipID).Scan(row.scanTargets()...)
	if db.IsNoRows(err) {
		return nil, nil
	}
	if err != nil {
		return nil, fmt.Errorf("select clip: %w", err)
	}
	return &row, nil
}

// mutableRule says who may change a clip and in which states.
type mutableRule struct {
	allowAdmin bool
	statuses   []string
}

// loadMutableClip reads the clip if viewer may change it: its author, or an
// admin when the rule allows. A missing clip is 404, someone else's 403, a
// clip outside the rule's states 409.
func (s *Service) loadMutableClip(ctx context.Context, clipID string, viewer *auth.User, rule mutableRule) (*clipRow, error) {
	row, err := selectClipRow(ctx, s.pool, clipID, "")
	if err != nil {
		return nil, err
	}
	if row == nil {
		return nil, httpx.NotFound()
	}
	if row.AuthorID != viewer.ID && !(rule.allowAdmin && viewer.IsAdmin()) {
		return nil, httpx.Forbidden()
	}
	if len(rule.statuses) > 0 && !slices.Contains(rule.statuses, row.Status) {
		return nil, clipStateConflict(row.Status)
	}
	return row, nil
}

// ownerClip is the response after a change: the clip as its owner sees it.
func (s *Service) ownerClip(ctx context.Context, clipID string) (*clips.Clip, error) {
	clip, err := clips.Load(ctx, s.pool, clipID)
	if err != nil {
		return nil, err
	}
	if clip == nil {
		return nil, errors.New("clip update did not persist")
	}
	return clip, nil
}

// Finalize moves a pending clip whose bytes are complete to processing and
// queues its media work.
func (s *Service) Finalize(ctx context.Context, clipID string, viewer *auth.User) (*clips.Clip, error) {
	err := s.withClipLocks(ctx, clipID, func() error {
		row, err := s.loadMutableClip(ctx, clipID, viewer, mutableRule{statuses: []string{clips.StatusPending}})
		if err != nil {
			return err
		}
		return s.finalize(ctx, row, viewer.ID)
	})
	if err != nil {
		return nil, err
	}
	return s.ownerClip(ctx, clipID)
}

func (s *Service) finalize(ctx context.Context, row *clipRow, viewerID string) error {
	fail := func(apiErr *httpx.Error) error {
		if err := s.MarkUploadFailed(ctx, row.AuthorID, row.ID, apiErr.Message); err != nil {
			return err
		}
		return apiErr
	}

	ticket, err := SelectVideoTicket(ctx, s.pool, row.ID, "")
	if err != nil {
		return err
	}
	if ticket == nil || row.SourceContentType == nil || row.SourceSizeBytes == nil {
		return fail(httpx.BadRequest("Upload ticket missing"))
	}
	contentType, sizeBytes := *row.SourceContentType, *row.SourceSizeBytes

	staged, exists, err := statObject(s.storage.Clips, ticket.StorageKey)
	if err != nil {
		return err
	}
	if !exists {
		return fail(httpx.BadRequest("Upload bytes are missing"))
	}

	action := pendingUploadFinalizationAction(ticket.state(), ticket.ExpectedBytes, ticket.ContentType, staged, row.UploadCleanupAt, time.Now())
	recovered := false
	if action == finalizeRecover {
		recovered, err = s.markUploadTicketUsedAndExtendDeadline(ctx, ticket.ID, s.config.Limits().UploadTTLSec, expectCleanupAt(row.UploadCleanupAt))
		if err != nil {
			return err
		}
		if !recovered {
			return clipBusy("Clip upload ownership changed")
		}
	}

	ticketOK := recovered
	if !ticketOK && action == finalizeUsable {
		ticketOK, err = usableVideoTicket(ctx, s.pool, row.ID, ticket.StorageKey, contentType, sizeBytes, row.UploadCleanupAt, time.Now())
		if err != nil {
			return err
		}
	}
	if !ticketOK {
		return fail(httpx.Gone("Upload ticket expired"))
	}

	var quotaErr *httpx.Error
	err = db.Tx(ctx, s.pool, func(tx pgx.Tx) error {
		quota, err := storage.LockedQuotaState(ctx, tx, viewerID)
		if err != nil {
			return err
		}
		// The clip's own reservation is swapped for the bytes actually
		// staged, which catches a quota an admin lowered meanwhile.
		quotaErr = quotaCheck(quota.QuotaBytes, quota.UsedBytes, staged.Size, sizeBytes)
		return nil
	})
	if err != nil {
		return err
	}
	if quotaErr != nil {
		return fail(quotaErr)
	}

	if staged.Size != sizeBytes {
		return fail(httpx.BadRequest("Upload size did not match declared size"))
	}
	if !completedUploadMatches(staged, sizeBytes, contentType) {
		return fail(httpx.BadRequest("Upload content type did not match declared type"))
	}

	transitioned := false
	err = db.Tx(ctx, s.pool, func(tx pgx.Tx) error {
		finalizedAt := time.Now()
		var id string
		err := tx.QueryRow(ctx,
			`update clip set status = 'processing', upload_cleanup_at = null, source_size_bytes = $3, updated_at = now()
			 where id = $1 and author_id = $2 and status = 'pending' and upload_cleanup_at > $4
			 returning id`,
			row.ID, viewerID, staged.Size, finalizedAt,
		).Scan(&id)
		if db.IsNoRows(err) {
			return nil
		}
		if err != nil {
			return fmt.Errorf("finalize clip: %w", err)
		}
		if _, err := markUploadTicketUsed(ctx, tx, ticket.ID, finalizedAt); err != nil {
			return err
		}
		if _, err := s.media.RequestClipMedia(ctx, tx, row.ID, false); err != nil {
			return fmt.Errorf("request clip media: %w", err)
		}
		transitioned = true
		return nil
	})
	if err != nil {
		return err
	}
	if !transitioned {
		return clipBusy("Clip is already being finalized")
	}
	s.media.WakeClipMediaWorker()
	s.hub.PublishUpsert(ctx, viewerID, row.ID)
	return nil
}

// Fail marks the viewer's pending or processing clip failed, as the client
// reports an upload failure.
func (s *Service) Fail(ctx context.Context, clipID string, viewer *auth.User) error {
	return s.withClipLocks(ctx, clipID, func() error {
		row, err := s.loadMutableClip(ctx, clipID, viewer, mutableRule{statuses: []string{clips.StatusPending, clips.StatusProcessing}})
		if err != nil {
			return err
		}
		return s.MarkUploadFailed(ctx, row.AuthorID, row.ID, "Upload failed")
	})
}

// failureReasonMax bounds the stored failure reason.
const failureReasonMax = 500

// MarkUploadFailed fails a pending or processing clip with reason, clears
// its encode state, and deletes its upload ticket and staged bytes in the
// same transaction, which releases the quota reservation. A clip in another
// state is left alone.
func (s *Service) MarkUploadFailed(ctx context.Context, authorID, clipID, reason string) error {
	if runes := []rune(reason); len(runes) > failureReasonMax {
		reason = string(runes[:failureReasonMax])
	}
	var updated bool
	var queued int
	err := db.Tx(ctx, s.pool, func(tx pgx.Tx) error {
		var id string
		err := tx.QueryRow(ctx,
			`update clip set
				status = 'failed', upload_cleanup_at = null,
				encode_request_id = null, encode_request_force = false, encode_requested_at = null,
				encode_run_after = null, encode_priority = 90, encode_claimed_request_id = null,
				encode_run_id = null, encode_locked_at = null, encode_attempt = 0,
				encode_stage = null, encode_tier = null, encode_tier_index = null, encode_tier_count = null,
				encode_progress = 0, encode_failed_fingerprint = null, encode_failed_generation = null,
				failure_reason = $2, updated_at = now()
			 where id = $1 and status in ('pending', 'processing')
			 returning id`,
			clipID, reason,
		).Scan(&id)
		if db.IsNoRows(err) {
			return nil
		}
		if err != nil {
			return fmt.Errorf("mark upload failed: %w", err)
		}
		updated = true
		queued, err = DeleteUploadTicketsWithStorageIntents(ctx, tx, clipID, "clip upload failed: "+reason)
		return err
	})
	if err != nil {
		return err
	}
	if queued > 0 {
		s.storage.Deletions.Wake()
	}
	if updated {
		s.hub.PublishUpsert(ctx, authorID, clipID)
	}
	return nil
}
