package clipops

import (
	"context"
	"fmt"
	"time"

	"github.com/jackc/pgx/v5"

	"github.com/zekurio/alloy/server/internal/auth"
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
	// OwnershipStopped says the caller already holds the media stop, outside
	// the upload stop, for this clip.
	OwnershipStopped bool
}

// DeletedClip is a committed clip deletion, for AfterClipDeleted.
type DeletedClip struct {
	ClipID   string
	AuthorID string
	// QueuedDeletions counts the storage deletion intents recorded.
	QueuedDeletions int
}

// Delete deletes a clip as its author or an admin, in any status. A clip
// deleted concurrently by someone else counts as deleted.
func (s *Service) Delete(ctx context.Context, viewer *auth.User, clipID string) error {
	if _, err := loadMutable(ctx, s.pool, clipID, viewer, mutableRule{allowAdmin: true}); err != nil {
		return err
	}
	_, err := s.DeleteClip(ctx, clipID, DeleteOptions{})
	return err
}

// DeleteClip deletes the clip row (renditions, mentions, tags and views
// cascade), its staged upload, and queues every stored object of the clip
// for deletion. Media work and uploads on the clip are stopped first, unless
// opts.OwnershipStopped. It reports false when the clip was already gone or
// failed an opts check. Account deletion and the pending-upload cleanup call
// this once per clip, outside any transaction of their own: draining the
// gates may wait, and must not happen while a user row is locked.
func (s *Service) DeleteClip(ctx context.Context, clipID string, opts DeleteOptions) (bool, error) {
	var deleted *DeletedClip
	remove := func() error {
		stored := s.StoredClipObjects(ctx, clipID)
		var err error
		deleted, err = db.TxValue(ctx, s.pool, func(tx pgx.Tx) (*DeletedClip, error) {
			return DeleteClipRow(ctx, tx, clipID, stored, opts)
		})
		return err
	}
	var err error
	if opts.OwnershipStopped {
		err = remove()
	} else {
		err = s.media.WithClipMediaStopped(ctx, clipID, func() error {
			return s.uploads.WithUploadActivityStopped(ctx, clipID, remove)
		})
	}
	if err != nil || deleted == nil {
		return false, err
	}
	s.AfterClipDeleted(deleted)
	return true, nil
}

// AfterClipDeleted does what follows a committed DeleteClipRow: wake the
// storage deletion worker and tell the author's queue streams.
func (s *Service) AfterClipDeleted(d *DeletedClip) {
	if d.QueuedDeletions > 0 {
		s.storage.Deletions.Wake()
	}
	s.hub.PublishRemove(d.AuthorID, d.ClipID)
}

// DeleteClipRow is the transactional half of DeleteClip, for a caller that
// owns the transaction and has stopped media work and uploads on the clip
// itself. stored is StoredClipObjects, listed before the transaction. It
// returns nil when the clip is gone or fails an opts check. After the
// commit, call AfterClipDeleted.
func DeleteClipRow(ctx context.Context, tx pgx.Tx, clipID string, stored []storage.ObjectRef, opts DeleteOptions) (*DeletedClip, error) {
	// Read under the row lock, after any active run has stopped: the run
	// may have committed fresh objects before it saw the cancellation, and
	// the lock keeps later changes from attaching another key after this
	// snapshot.
	var (
		authorID, status                         string
		sourceKey, waveformKey, cutKey, thumbKey *string
		cleanupAt                                *time.Time
		cleanupDue                               *bool
	)
	err := tx.QueryRow(ctx, `
		select author_id, source_key, waveform_key, cut_key, thumb_key, status,
			upload_cleanup_at, upload_cleanup_at <= now()
		from clip where id = $1 for update`, clipID,
	).Scan(&authorID, &sourceKey, &waveformKey, &cutKey, &thumbKey, &status, &cleanupAt, &cleanupDue)
	if db.IsNoRows(err) {
		return nil, nil
	}
	if err != nil {
		return nil, fmt.Errorf("lock clip %s: %w", clipID, err)
	}
	if opts.ExpectedStatus != "" && status != opts.ExpectedStatus {
		return nil, nil
	}
	if opts.ExpectedUploadCleanupAt != nil &&
		!(cleanupDue != nil && *cleanupDue && cleanupAt != nil && cleanupAt.Equal(*opts.ExpectedUploadCleanupAt)) {
		return nil, nil
	}

	renditionRows, err := tx.Query(ctx, `select storage_key from clip_rendition where clip_id = $1`, clipID)
	if err != nil {
		return nil, fmt.Errorf("list renditions: %w", err)
	}
	renditionKeys, err := pgx.CollectRows(renditionRows, pgx.RowTo[string])
	if err != nil {
		return nil, fmt.Errorf("list renditions: %w", err)
	}
	intents := storage.ClipDeletionIntents(storage.ClipDeletionSnapshot{
		ClipID:        clipID,
		SourceKey:     deref(sourceKey),
		WaveformKey:   deref(waveformKey),
		CutKey:        deref(cutKey),
		ThumbKey:      deref(thumbKey),
		RenditionKeys: renditionKeys,
		StoredObjects: stored,
	})

	// Every staged object goes with the clip; the deletion worker removes
	// the bytes once this commits.
	ticketRows, err := tx.Query(ctx, `
		with tickets as (
			delete from upload_ticket where target_id = $1 returning id, storage_key
		), gone as (
			delete from clip where id = $1
		)
		select id, storage_key from tickets`, clipID)
	if err != nil {
		return nil, fmt.Errorf("delete clip %s: %w", clipID, err)
	}
	reason := "clip " + clipID + " deleted"
	var ticketID, ticketKey string
	_, err = pgx.ForEachRow(ticketRows, []any{&ticketID, &ticketKey}, func() error {
		intents = append(intents, storage.StagedUploadDeletionIntent(ticketKey, reason,
			storage.DeletionSource{Type: "upload-ticket", ID: ticketID}))
		return nil
	})
	if err != nil {
		return nil, fmt.Errorf("delete clip %s: %w", clipID, err)
	}
	if err := storage.EnqueueDeletions(ctx, tx, intents); err != nil {
		return nil, err
	}
	return &DeletedClip{ClipID: clipID, AuthorID: authorID, QueuedDeletions: len(intents)}, nil
}

// StoredClipObjects lists every object in the clip's folders of the clips
// and thumbnails stores. Rows point at most of them, but a run or poster
// request that died before attaching its object left it there with nothing
// pointing at it. Media runs and uploads are stopped while a clip is
// deleted, but the poster and screenshot routes are not: they stay safe only
// because they write through storage.WithReservedWrites, so their swap sees
// the clip gone and queues the object's deletion. Any other code that writes
// into a clip folder must reserve its writes the same way.
//
// A listing failure is logged and skips the rest of that store: the objects
// rows point at are deleted either way.
func (s *Service) StoredClipObjects(ctx context.Context, clipID string) []storage.ObjectRef {
	prefix := storage.ClipAssetDir(clipID)
	var out []storage.ObjectRef
	for _, ns := range [...]storage.Namespace{storage.NamespaceClips, storage.NamespaceThumbnails} {
		for object, err := range s.storage.Store(ns).List(prefix) {
			if err != nil {
				s.log.WarnContext(ctx, "could not list stored clip objects", "clip", clipID, "namespace", ns, "err", err)
				break
			}
			// A file Alloy did not name, such as one copied in by hand, is
			// left alone.
			if storage.ValidateKey(object.Key) == nil {
				out = append(out, storage.ObjectRef{Namespace: ns, Key: object.Key})
			}
		}
	}
	return out
}

func deref(s *string) string {
	if s == nil {
		return ""
	}
	return *s
}
