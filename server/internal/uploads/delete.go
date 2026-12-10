package uploads

import (
	"context"
	"fmt"
	"time"

	"github.com/jackc/pgx/v5"

	"github.com/zekurio/alloy/server/internal/db"
	"github.com/zekurio/alloy/server/internal/storage"
)

// DeleteOptions guard DeleteClipRowAndAssets.
type DeleteOptions struct {
	// ExpectedStatus, when set, re-checks the clip's status under the row
	// lock.
	ExpectedStatus string
	// ExpectedUploadCleanupAt, when set, re-checks under the row lock that
	// this exact upload deadline is still the clip's and has passed.
	ExpectedUploadCleanupAt *time.Time
	// OwnershipStopped says the caller already holds the media-stopped gate
	// outside the upload-stopped gate for this clip.
	OwnershipStopped bool
}

// DeleteClipRowAndAssets deletes a clip row and records the deletion of
// every object it owns: its media, its staged upload, and anything left in
// its storage folders. It reports false when the clip was gone or a guard
// no longer held. Unless OwnershipStopped, it stops media work and uploads
// on the clip first.
func (s *Service) DeleteClipRowAndAssets(ctx context.Context, clipID string, opts DeleteOptions) (bool, error) {
	if opts.OwnershipStopped {
		return s.deleteClipRow(ctx, clipID, opts)
	}
	var deleted bool
	err := s.withClipLocks(ctx, clipID, func() error {
		var err error
		deleted, err = s.deleteClipRow(ctx, clipID, opts)
		return err
	})
	return deleted, err
}

func (s *Service) deleteClipRow(ctx context.Context, clipID string, opts DeleteOptions) (bool, error) {
	storedObjects := s.listStoredClipObjects(clipID)
	var authorID string
	var queued int
	found := false
	err := db.Tx(ctx, s.pool, func(tx pgx.Tx) error {
		// Re-read after an active run has stopped: it may have committed
		// fresh base assets before observing the cancellation. The row lock
		// keeps later clip changes from attaching another key after this
		// snapshot.
		var (
			sourceKey, waveformKey, cutKey, thumbKey *string
			status                                   string
			cleanupAt                                *time.Time
			due                                      *bool
		)
		err := tx.QueryRow(ctx,
			`select author_id, source_key, waveform_key, cut_key, thumb_key, status,
				upload_cleanup_at, upload_cleanup_at <= now()
			 from clip where id = $1 for update`,
			clipID,
		).Scan(&authorID, &sourceKey, &waveformKey, &cutKey, &thumbKey, &status, &cleanupAt, &due)
		if db.IsNoRows(err) {
			return nil
		}
		if err != nil {
			return fmt.Errorf("lock clip: %w", err)
		}
		if opts.ExpectedStatus != "" && status != opts.ExpectedStatus {
			return nil
		}
		if opts.ExpectedUploadCleanupAt != nil &&
			!pendingUploadCleanupStillDue(*opts.ExpectedUploadCleanupAt, cleanupAt, due != nil && *due) {
			return nil
		}

		rows, err := tx.Query(ctx, `select storage_key from clip_rendition where clip_id = $1`, clipID)
		if err != nil {
			return fmt.Errorf("select renditions: %w", err)
		}
		renditionKeys, err := pgx.CollectRows(rows, pgx.RowTo[string])
		if err != nil {
			return fmt.Errorf("select renditions: %w", err)
		}
		intents := storage.ClipDeletionIntents(storage.ClipDeletionSnapshot{
			ClipID:        clipID,
			SourceKey:     deref(sourceKey),
			WaveformKey:   deref(waveformKey),
			CutKey:        deref(cutKey),
			ThumbKey:      deref(thumbKey),
			RenditionKeys: renditionKeys,
			StoredObjects: storedObjects,
		})
		if err := storage.EnqueueDeletions(ctx, tx, intents); err != nil {
			return err
		}
		staged, err := DeleteUploadTicketsWithStorageIntents(ctx, tx, clipID, "clip "+clipID+" deleted")
		if err != nil {
			return err
		}
		if _, err := tx.Exec(ctx, `delete from clip where id = $1`, clipID); err != nil {
			return fmt.Errorf("delete clip: %w", err)
		}
		queued = len(intents) + staged
		found = true
		return nil
	})
	if err != nil || !found {
		return false, err
	}
	if queued > 0 {
		s.storage.Deletions.Wake()
	}
	s.hub.PublishRemove(authorID, clipID)
	return true, nil
}

// listStoredClipObjects lists every object in the clip's storage folders.
// Rows point at most of them, but a run or poster request that died before
// attaching its object left it there with nothing pointing at it. Media
// runs and uploads are stopped while a clip is deleted, but the poster and
// screenshot routes are not: they stay safe because they write through
// reserved writes, so their swap sees the clip gone and queues the object's
// deletion. A file Alloy did not name is left alone.
func (s *Service) listStoredClipObjects(clipID string) []storage.ObjectRef {
	prefix := storage.ClipAssetDir(clipID)
	var objects []storage.ObjectRef
	for _, namespace := range []storage.Namespace{storage.NamespaceClips, storage.NamespaceThumbnails} {
		for object, err := range s.storage.Store(namespace).List(prefix) {
			if err != nil {
				// The objects rows point at are deleted either way.
				s.log.Warn("could not list clip objects", "clip", clipID, "namespace", string(namespace), "err", err)
				break
			}
			if storage.ValidateKey(object.Key) == nil {
				objects = append(objects, storage.ObjectRef{Namespace: namespace, Key: object.Key})
			}
		}
	}
	return objects
}

func deref(s *string) string {
	if s == nil {
		return ""
	}
	return *s
}
