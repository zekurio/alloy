package uploads

import (
	"context"
	"errors"
	"fmt"
	"os"
	"strconv"
	"time"

	"github.com/jackc/pgx/v5"

	"github.com/zekurio/alloy/server/internal/auth"
	"github.com/zekurio/alloy/server/internal/clips"
	"github.com/zekurio/alloy/server/internal/db"
	"github.com/zekurio/alloy/server/internal/httpx"
	"github.com/zekurio/alloy/server/internal/media"
	"github.com/zekurio/alloy/server/internal/storage"
)

const (
	posterConcurrency = 2
	posterMaxWaiting  = 16
	// posterRetention is how long a finished grab's work directory stays
	// for the requests that shared it. They hardlink the JPEG into storage
	// the moment the grab finishes, so this is generous.
	posterRetention = time.Minute
)

// sharedPoster is one grab, shared by every identical request that joined
// it. Its directory is removed posterRetention after the grab finished.
type sharedPoster struct {
	jpegPath string
	blurHash string
}

// SetPoster extracts the frame at timeMs (source time) from the clip's
// stored source and makes it the clip's thumbnail.
func (s *Service) SetPoster(ctx context.Context, clipID string, viewer *auth.User, timeMs int64) (*clips.Clip, error) {
	row, err := s.loadMutableClip(ctx, clipID, viewer, mutableRule{allowAdmin: true, statuses: []string{clips.StatusReady}})
	if err != nil {
		return nil, err
	}
	if row.MediaKind == clips.MediaImage {
		return nil, httpx.BadRequest("This operation requires a video")
	}
	if row.SourceKey == nil {
		return nil, httpx.BadRequest("Clip has no source media")
	}
	sourceKey := *row.SourceKey
	durationMs := int64(0)
	if row.SourceDurationMs != nil {
		durationMs = *row.SourceDurationMs
	} else if row.DurationMs != nil {
		durationMs = *row.DurationMs
	}
	if durationMs <= 0 {
		return nil, httpx.BadRequest("Clip duration is unknown")
	}

	// Timestamps are source time; clamping into the committed trim range
	// keeps the poster on a frame the published clip actually contains.
	low, high := int64(0), durationMs
	if row.TrimStartMs != nil {
		low = *row.TrimStartMs
	}
	if row.TrimEndMs != nil {
		high = *row.TrimEndMs
	}
	timeMs = min(max(timeMs, low), high)

	// Identical requests share one grab. The key names the source, so a
	// clip whose media changed never gets a frame of the old file.
	key := clipID + ":" + sourceKey + ":" + strconv.FormatInt(timeMs, 10)
	poster, err := s.posterWork.Do(ctx, key, func(ctx context.Context) (*sharedPoster, error) {
		return s.grabPoster(ctx, sourceKey, durationMs, timeMs)
	})
	if err != nil {
		if errors.Is(err, media.ErrBusy) {
			busy := httpx.TooManyRequests(5)
			busy.Message = "Too many posters are being made"
			return nil, busy
		}
		if ctx.Err() != nil {
			// The client went away, so nothing reads this answer.
			return nil, httpx.BadRequest("The request was cancelled")
		}
		return nil, err
	}
	if poster == nil {
		return nil, httpx.BadRequest("Could not extract a poster frame")
	}

	attemptID := newUUID()
	thumbKey := runScopedThumbKey(clipID, attemptID)
	thumb := []storage.ObjectRef{{Namespace: storage.NamespaceThumbnails, Key: thumbKey}}
	var accepted bool
	var queued int
	// Reserved before the write and fenced until the swap commits. If either
	// fails, or the process dies in between, the reservation deletes the
	// poster unless a row points at it. The swap runs to completion even if
	// the client leaves, like the legacy route.
	swapCtx := context.WithoutCancel(ctx)
	err = s.storage.WithReservedWrites(swapCtx, thumb, attemptID, func() error {
		if err := s.putClipThumbnail(swapCtx, thumbKey, poster.jpegPath); err != nil {
			return err
		}
		return db.Tx(swapCtx, s.pool, func(tx pgx.Tx) error {
			// Guarded on "ready" with no encode lease: a reprocess that
			// started meanwhile publishes its own thumbnail and would
			// clobber this one. Locking and re-reading also serializes two
			// poster requests, so the second retires the first one's key
			// instead of both acting on the stale snapshot.
			current, err := selectClipRow(swapCtx, tx, clipID, "for update")
			if err != nil {
				return err
			}
			if current == nil || current.AuthorID != row.AuthorID || deref(current.SourceKey) != sourceKey ||
				current.Status != clips.StatusReady || current.EncodeRunID != nil {
				intents := storage.PosterDeletionIntents("", thumbKey, false, attemptID)
				queued = len(intents)
				return storage.EnqueueDeletions(swapCtx, tx, intents)
			}
			accepted, err = updateReadyClip(swapCtx, tx, clipID, row.AuthorID, sourceKey,
				`thumb_key = $4, thumb_blur_hash = $5, thumb_failed_at = null, thumb_time_ms = $6`,
				// thumb_time_ms marks the poster as picked, so
				// reprocessing keeps it.
				thumbKey, poster.blurHash, timeMs)
			if err != nil {
				return err
			}
			if accepted {
				if err := storage.AdoptWrites(swapCtx, tx, thumb); err != nil {
					return err
				}
			}
			intents := storage.PosterDeletionIntents(deref(current.ThumbKey), thumbKey, accepted, attemptID)
			queued = len(intents)
			return storage.EnqueueDeletions(swapCtx, tx, intents)
		})
	})
	if err != nil {
		return nil, err
	}
	// Woken only once the fence is gone, which would otherwise defer the
	// rejected poster's deletion.
	if queued > 0 {
		s.storage.Deletions.Wake()
	}
	if !accepted {
		return nil, clipBusy("Clip is already processing")
	}
	s.hub.PublishUpsert(ctx, row.AuthorID, clipID)
	return s.ownerClip(swapCtx, clipID)
}

// grabPoster is the shared job: one frame grab from the committed source,
// read where it is stored rather than copied.
func (s *Service) grabPoster(ctx context.Context, sourceKey string, durationMs, atMs int64) (*sharedPoster, error) {
	sourcePath, err := s.storage.Clips.LocalPath(sourceKey)
	if err != nil {
		return nil, fmt.Errorf("poster source: %w", err)
	}
	dir, err := s.makeWorkDir("poster")
	if err != nil {
		return nil, err
	}
	poster, err := s.tools.ExtractPoster(ctx, sourcePath, dir, media.PosterOptions{DurationMs: durationMs, AtMs: &atMs})
	if err != nil || poster == nil {
		os.RemoveAll(dir) //nolint:errcheck
		return nil, err
	}
	time.AfterFunc(posterRetention, func() { os.RemoveAll(dir) }) //nolint:errcheck
	return &sharedPoster{jpegPath: poster.JPEGPath, blurHash: poster.BlurHash}, nil
}

// updateReadyClip applies set (placeholders from $4) to a ready clip that
// still has this author and source and no encode lease.
func updateReadyClip(ctx context.Context, tx pgx.Tx, clipID, authorID, sourceKey, set string, args ...any) (bool, error) {
	var id string
	err := tx.QueryRow(ctx,
		`update clip set `+set+`, updated_at = now()
		 where id = $1 and author_id = $2 and source_key = $3 and status = 'ready' and encode_run_id is null
		 returning id`,
		append([]any{clipID, authorID, sourceKey}, args...)...,
	).Scan(&id)
	if db.IsNoRows(err) {
		return false, nil
	}
	if err != nil {
		return false, fmt.Errorf("update clip: %w", err)
	}
	return true, nil
}

// putClipThumbnail stores a thumbnail JPEG and then its WebP variants. The
// caller reserves and fences the JPEG key; the deletion worker treats each
// variant as part of its thumbnail, so that reservation covers them too.
func (s *Service) putClipThumbnail(ctx context.Context, thumbKey, jpegPath string) error {
	if _, err := s.storage.Thumbnails.UploadFromFile(jpegPath, thumbKey); err != nil {
		return fmt.Errorf("store thumbnail: %w", err)
	}
	// Best effort: the thumbnail route serves the JPEG for a missing
	// variant, so a failure here only costs bandwidth.
	if err := s.putThumbnailVariants(ctx, thumbKey); err != nil {
		s.log.Warn("could not write thumbnail variants", "key", thumbKey, "err", err)
	}
	return nil
}

func (s *Service) putThumbnailVariants(ctx context.Context, thumbKey string) error {
	stored, err := s.storage.Thumbnails.LocalPath(thumbKey)
	if err != nil {
		return err
	}
	dir, err := s.makeWorkDir("thumb")
	if err != nil {
		return err
	}
	defer os.RemoveAll(dir) //nolint:errcheck
	variants, err := s.tools.ThumbnailVariants(ctx, stored, dir)
	if err != nil {
		return err
	}
	for _, variant := range variants {
		if _, err := s.storage.Thumbnails.UploadFromFile(variant.Path, media.ThumbnailVariantKey(thumbKey, variant.Width)); err != nil {
			return err
		}
	}
	return nil
}
