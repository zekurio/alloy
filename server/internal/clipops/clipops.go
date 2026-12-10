// Package clipops changes clips after they exist: metadata updates, trims,
// re-encodes, deletion, views, webhook re-announcements and upload-queue
// dismissal. Reads stay in internal/clips; the upload lifecycle (create,
// upload, finalize) and the clip deletion itself live in internal/uploads.
//
// Every operation that answers with a clip returns it through clips.Load,
// after its own transaction commits, and publishes a queue event to the
// author's open streams.
package clipops

import (
	"context"
	"log/slog"

	"github.com/jackc/pgx/v5/pgxpool"

	"github.com/zekurio/alloy/server/internal/clips"
	"github.com/zekurio/alloy/server/internal/db"
	"github.com/zekurio/alloy/server/internal/games"
	"github.com/zekurio/alloy/server/internal/storage"
	"github.com/zekurio/alloy/server/internal/uploads"
)

// MediaQueue is the part of the clip media queue (legacy
// packages/server/src/queue) these operations call.
type MediaQueue interface {
	// RequestClipMedia is requestClipMedia(clipId, { force, requireIdle, tx }):
	// it records a durable media request on the clip row through q, normally
	// the caller's transaction, and resets progress when no run holds the
	// clip. With requireIdle it refuses a clip that already has queued or
	// running work. It reports whether the row was updated, and does not
	// wake the worker.
	RequestClipMedia(ctx context.Context, q db.Querier, clipID string, force, requireIdle bool) (bool, error)
	// WakeClipMediaWorker is wakeClipMediaWorker(): call it after the
	// transaction holding the request commits.
	WakeClipMediaWorker()
	// WithClipMediaStopped is withClipMediaStopped(clipId, operation): it
	// cancels any media run on the clip, keeps new runs from claiming it,
	// and runs fn while that holds.
	WithClipMediaStopped(ctx context.Context, clipID string, fn func() error) error
}

// ClipDeleter is the clip deletion, which lives with the upload lifecycle
// because the pending-upload cleanup needs it too. *uploads.Service
// implements it.
type ClipDeleter interface {
	// DeleteClipRowAndAssets is deleteClipRowAndAssets(row, options).
	DeleteClipRowAndAssets(ctx context.Context, clipID string, opts uploads.DeleteOptions) (bool, error)
}

// WebhookPublisher is the clip.published outbox (legacy
// packages/server/src/webhooks/publish.ts).
type WebhookPublisher interface {
	// ClaimClipPublishedDeliveries is claimClipPublishedDeliveries(executor,
	// clipId, dedupKey): it inserts one clip.published delivery per webhook
	// through q when the clip is ready, public, has its OG rendition, and
	// its author is enabled with announcements on, and returns how many it
	// inserted. dedupKey "" means the default "clip.published:<clipId>".
	ClaimClipPublishedDeliveries(ctx context.Context, q db.Querier, clipID, dedupKey string) (int, error)
	// WakeClaimedClipPublishedDeliveries is
	// wakeClaimedClipPublishedDeliveries(claimed): call it after the claim
	// commits.
	WakeClaimedClipPublishedDeliveries(claimed int)
}

// Deps is what the operations need.
type Deps struct {
	Pool     *pgxpool.Pool
	Storage  *storage.Storage
	Games    *games.Service
	Hub      *clips.Hub
	Media    MediaQueue
	Uploads  ClipDeleter
	Webhooks WebhookPublisher
	Log      *slog.Logger
}

// Service runs the clip operations. It is safe for concurrent use.
type Service struct {
	pool     *pgxpool.Pool
	storage  *storage.Storage
	games    *games.Service
	hub      *clips.Hub
	media    MediaQueue
	uploads  ClipDeleter
	webhooks WebhookPublisher
	log      *slog.Logger
}

// New builds the service.
func New(d Deps) *Service {
	return &Service{
		pool:     d.Pool,
		storage:  d.Storage,
		games:    d.Games,
		hub:      d.Hub,
		media:    d.Media,
		uploads:  d.Uploads,
		webhooks: d.Webhooks,
		log:      d.Log.With("scope", "clips"),
	}
}

// publishUpsert sends the clip to its author's queue streams. Callers fire
// and forget, so the request's cancellation must not cut the read short.
func (s *Service) publishUpsert(ctx context.Context, authorID, clipID string) {
	s.hub.PublishUpsert(context.WithoutCancel(ctx), authorID, clipID)
}
