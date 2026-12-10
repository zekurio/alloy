package uploads

import (
	"context"
	"fmt"
	"time"

	"github.com/jackc/pgx/v5"

	"github.com/zekurio/alloy/server/internal/db"
	"github.com/zekurio/alloy/server/internal/storage"
)

// DeleteOptions are the extra checks of scheduled deletions (legacy
// DeleteClipRowOptions). The zero value deletes unconditionally.
type DeleteOptions struct {
	// ExpectedStatus, when set, re-checks scheduler ownership after taking
	// the row lock: a clip in another status is left alone.
	ExpectedStatus string
	// ExpectedUploadCleanupAt, when set, requires the clip's upload deadline
	// to still be exactly this one, and due, once both gates have drained.
	ExpectedUploadCleanupAt *time.Time
	// OwnershipStopped says the caller already holds the media-stopped gate
	// outside the upload-stopped gate for this clip.
	OwnershipStopped bool
}

// DeleteClipRowAndAssets is the one clip deletion: the clip delete route,
// account deletion and the pending-upload cleanup all end here. It deletes
// the clip row (renditions, mentions, tags and views cascade) and its
// staged upload, and records the deletion of every object the clip owns in
// the storage ledger, in one transaction. After the commit it wakes the
// deletion worker and tells the author's queue streams.
//
// Media work and uploads on the clip are stopped first, unless
// opts.OwnershipStopped. Callers run it once per clip outside any
// transaction of their own: draining the gates may wait, and must not
// happen while another row is locked. It reports false when the clip was
// already gone or failed an opts check.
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
	storedObjects := s.listStoredClipObjects(ctx, clipID)
	var authorID string
	var queued int
	found := false
	err := db.Tx(ctx, s.pool, func(tx pgx.Tx) error {
		// Read under the row lock, after any active run has stopped: the run
		// may have committed fresh objects before it saw the cancellation,
		// and the lock keeps later changes from attaching another key after
		// this snapshot.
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
			return fmt.Errorf("lock clip %s: %w", clipID, err)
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
		// Every staged object goes with the clip; the deletion worker
		// removes the bytes once this commits. One statement deletes the
		// tickets and the clip, one records every deletion.
		rows, err = tx.Query(ctx, `
			with tickets as (
				delete from upload_ticket where target_id = $1 returning id, storage_key
			), gone as (
				delete from clip where id = $1
			)
			select id, storage_key from tickets`, clipID)
		if err != nil {
			return fmt.Errorf("delete clip %s: %w", clipID, err)
		}
		intents, err = stagedUploadIntents(rows, "clip "+clipID+" deleted", intents)
		if err != nil {
			return err
		}
		if err := storage.EnqueueDeletions(ctx, tx, intents); err != nil {
			return err
		}
		queued = len(intents)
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

// listStoredClipObjects lists every object in the clip's folders of the
// clips and thumbnails stores. Rows point at most of them, but a run or
// poster request that died before attaching its object left it there with
// nothing pointing at it. Media runs and uploads are stopped while a clip is
// deleted, but the poster and screenshot routes are not: they stay safe only
// because they write through storage.WithReservedWrites, so their swap sees
// the clip gone and queues the object's deletion. Any other code that writes
// into a clip folder must reserve its writes the same way.
//
// A listing failure is logged and skips the rest of that store: the objects
// rows point at are deleted either way.
func (s *Service) listStoredClipObjects(ctx context.Context, clipID string) []storage.ObjectRef {
	prefix := storage.ClipAssetDir(clipID)
	var objects []storage.ObjectRef
	for _, namespace := range [...]storage.Namespace{storage.NamespaceClips, storage.NamespaceThumbnails} {
		for object, err := range s.storage.Store(namespace).List(prefix) {
			if err != nil {
				s.log.WarnContext(ctx, "could not list stored clip objects", "clip", clipID, "namespace", string(namespace), "err", err)
				break
			}
			// A file Alloy did not name, such as one copied in by hand, is
			// left alone.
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
