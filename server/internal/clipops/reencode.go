package clipops

import (
	"context"
	"fmt"

	"github.com/jackc/pgx/v5"

	"github.com/zekurio/alloy/server/internal/auth"
	"github.com/zekurio/alloy/server/internal/clips"
	"github.com/zekurio/alloy/server/internal/db"
	"github.com/zekurio/alloy/server/internal/httpx"
)

// clipOwnsUpload holds while the clip row c still owns a staged upload.
const clipOwnsUpload = `exists (select 1 from upload_ticket t where t.target_id = c.id)`

// ResetFailedResult says why ResetFailedClipForEncode refused.
type ResetFailedResult uint8

const (
	ResetAccepted ResetFailedResult = iota
	// ResetActiveWork: the clip is not failed, or a run holds it.
	ResetActiveWork
	// ResetNoMedia: the clip is failed with nothing to encode from.
	ResetNoMedia
	// ResetMissing: the clip does not exist.
	ResetMissing
)

// ResetFailedClipForEncode flips a failed clip back to processing with its
// terminal stage and failure columns cleared, through tx. The media worker
// only claims processing and ready clips, so an owner or admin re-encode
// must do this first, in the transaction that records the media request.
// The update is guarded on a null run id, so a run that just took over is
// not clobbered, and on media to encode from: a committed source, or the
// upload a failed run kept. When it refuses, the row is read in the same
// transaction to say why.
func ResetFailedClipForEncode(ctx context.Context, tx pgx.Tx, clipID string) (ResetFailedResult, error) {
	tag, err := tx.Exec(ctx, `
		update clip c set status = 'processing', encode_progress = 0, encode_attempt = 0,
			encode_stage = null, encode_tier = null, encode_tier_index = null,
			encode_tier_count = null, failure_reason = null, encode_failed_fingerprint = null,
			updated_at = now()
		where c.id = $1 and c.status = 'failed' and c.encode_run_id is null
			and (c.source_key is not null or `+clipOwnsUpload+`)`, clipID)
	if err != nil {
		return 0, fmt.Errorf("reset failed clip: %w", err)
	}
	if tag.RowsAffected() > 0 {
		return ResetAccepted, nil
	}
	var status string
	var hasMedia bool
	err = tx.QueryRow(ctx, `
		select c.status, (c.source_key is not null or `+clipOwnsUpload+`)
		from clip c where c.id = $1`, clipID).Scan(&status, &hasMedia)
	if db.IsNoRows(err) {
		return ResetMissing, nil
	}
	if err != nil {
		return 0, fmt.Errorf("read failed clip: %w", err)
	}
	if status == clips.StatusFailed && !hasMedia {
		return ResetNoMedia, nil
	}
	return ResetActiveWork, nil
}

// ReEncode queues a forced media run on a ready or failed clip, as its
// author or an admin, and returns the clip.
func (s *Service) ReEncode(ctx context.Context, viewer *auth.User, clipID string) (*clips.Clip, error) {
	row, err := loadMutable(ctx, s.pool, clipID, viewer, mutableRule{
		allowAdmin: true,
		statuses:   []string{clips.StatusReady, clips.StatusFailed},
	})
	if err != nil {
		return nil, err
	}

	if row.Status == clips.StatusFailed {
		// A failed upload deletes its staged file, so a clip with nothing to
		// encode from is refused rather than queued to fail every attempt.
		result, err := db.TxValue(ctx, s.pool, func(tx pgx.Tx) (ResetFailedResult, error) {
			result, err := ResetFailedClipForEncode(ctx, tx, clipID)
			if err != nil || result != ResetAccepted {
				return result, err
			}
			if _, err := s.media.RequestClipMedia(ctx, tx, clipID, true, false); err != nil {
				return 0, fmt.Errorf("request clip media: %w", err)
			}
			return ResetAccepted, nil
		})
		if err != nil {
			return nil, err
		}
		switch result {
		case ResetNoMedia:
			return nil, httpx.Conflict("The clip's upload is gone; upload it again").WithCode("clip_source_missing")
		case ResetActiveWork:
			return nil, errBusy()
		case ResetMissing:
			return nil, httpx.NotFound()
		}
	} else {
		// A ready clip carrying failure_reason is recovering from a failed
		// rendition ladder; a clean ready clip is full transcode work, which
		// stays admin only.
		if row.FailureReason == nil && !viewer.IsAdmin() {
			return nil, httpx.Forbidden()
		}
		// Re-encode in place: the clip keeps serving its committed
		// renditions. Queued or running work refuses the request.
		ok, err := s.media.RequestClipMedia(ctx, s.pool, clipID, true, true)
		if err != nil {
			return nil, fmt.Errorf("request clip media: %w", err)
		}
		if !ok {
			var exists bool
			if err := s.pool.QueryRow(ctx, `select exists (select 1 from clip where id = $1)`, clipID).Scan(&exists); err != nil {
				return nil, fmt.Errorf("check clip: %w", err)
			}
			if !exists {
				return nil, httpx.NotFound()
			}
			return nil, errBusy()
		}
	}

	s.media.WakeClipMediaWorker()
	s.publishUpsert(ctx, row.AuthorID, clipID)
	return s.loadUpdated(ctx, clipID)
}
