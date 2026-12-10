package mediaqueue

import (
	"context"
	"fmt"

	"github.com/jackc/pgx/v5"

	"github.com/zekurio/alloy/server/internal/db"
	"github.com/zekurio/alloy/server/internal/storage"
)

// UploadActivity is the per-clip upload gate of the uploads package
// (legacy uploads/activity.ts): upload writes hold it shared, and the media
// commits that consume or release a staged upload hold it exclusively, so an
// upload finalize can never interleave with them.
type UploadActivity interface {
	WithUploadActivityStopped(ctx context.Context, clipID string, fn func() error) error
}

// PublishWebhooks is the clip.published webhook producer (legacy
// webhooks/publish.ts).
type PublishWebhooks interface {
	// ClaimClipPublishedDeliveries claims a clip.published delivery per
	// webhook through q, the publishing transaction, and returns how many it
	// claimed. dedupKey "" means the default "clip.published:<clipId>".
	// (The same shape internal/clipops declares.)
	ClaimClipPublishedDeliveries(ctx context.Context, q db.Querier, clipID, dedupKey string) (int, error)
	// WakeClaimedClipPublishedDeliveries wakes the delivery worker after the
	// commit when claimed > 0.
	WakeClaimedClipPublishedDeliveries(claimed int)
}

func (q *Queue) withUploadActivityStopped(ctx context.Context, clipID string, fn func() error) error {
	if q.uploads == nil {
		return fn()
	}
	return q.uploads.WithUploadActivityStopped(ctx, clipID, fn)
}

// selectVideoTicketKey is the staged upload key of the clip's newest upload
// ticket, "" when it has none. Initiate inserts the only one, in the
// transaction that creates the clip, so the order only keeps the pick
// deterministic.
func selectVideoTicketKey(ctx context.Context, q db.Querier, clipID string) (string, error) {
	var key string
	err := q.QueryRow(ctx, `
		select storage_key from upload_ticket where target_id = $1
		order by created_at desc, id desc limit 1`, clipID).Scan(&key)
	if db.IsNoRows(err) {
		return "", nil
	}
	if err != nil {
		return "", fmt.Errorf("select upload ticket: %w", err)
	}
	return key, nil
}

// deleteUploadTicketsWithStorageIntents drops the clip's upload tickets and
// queues deletion of their staged objects in tx, returning how many.
func deleteUploadTicketsWithStorageIntents(ctx context.Context, tx pgx.Tx, clipID, reason string) (int, error) {
	rows, err := tx.Query(ctx, `delete from upload_ticket where target_id = $1 returning id::text, storage_key`, clipID)
	if err != nil {
		return 0, fmt.Errorf("delete upload tickets: %w", err)
	}
	var intents []storage.DeletionInput
	for rows.Next() {
		var id, key string
		if err := rows.Scan(&id, &key); err != nil {
			rows.Close()
			return 0, fmt.Errorf("delete upload tickets: %w", err)
		}
		intents = append(intents, storage.StagedUploadDeletionIntent(key, reason,
			storage.DeletionSource{Type: "upload-ticket", ID: id}))
	}
	rows.Close()
	if err := rows.Err(); err != nil {
		return 0, fmt.Errorf("delete upload tickets: %w", err)
	}
	if err := storage.EnqueueDeletions(ctx, tx, intents); err != nil {
		return 0, err
	}
	return len(intents), nil
}
