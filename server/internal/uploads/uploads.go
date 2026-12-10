// Package uploads is the clip upload lifecycle: creating a pending clip with
// its upload ticket, the resumable part protocol, completion, cancellation,
// finalize and fail, the expiry worker that cleans abandoned uploads, and the
// two in-request media edits on ready clips (poster pick and screenshot
// replacement).
//
// Two gates order the work on one clip. The media queue's "media stopped"
// gate (MediaQueue.WithClipMediaStopped) is always taken outside the upload
// activity gate (WithUploadActivityStopped), never the other way round.
package uploads

import (
	"context"
	"crypto/rand"
	"encoding/hex"
	"log/slog"

	"github.com/jackc/pgx/v5"
	"github.com/jackc/pgx/v5/pgxpool"

	"github.com/zekurio/alloy/server/internal/clips"
	"github.com/zekurio/alloy/server/internal/config"
	"github.com/zekurio/alloy/server/internal/games"
	"github.com/zekurio/alloy/server/internal/media"
	"github.com/zekurio/alloy/server/internal/storage"
)

// MediaQueue is the part of the media queue (internal/mediaqueue) the upload
// lifecycle calls into. The method names and parameters mirror the legacy
// functions requestClipMedia, wakeClipMediaWorker and withClipMediaStopped.
type MediaQueue interface {
	// RequestClipMedia records a durable media request for the clip inside
	// tx, the transaction that moves it to processing. It reports whether
	// the clip row was found.
	RequestClipMedia(ctx context.Context, tx pgx.Tx, clipID string, force bool) (bool, error)
	// WakeClipMediaWorker asks the media worker to look for work now. Call
	// it after the transaction that requested media commits.
	WakeClipMediaWorker()
	// WithClipMediaStopped cancels and waits out any media run on the clip
	// and keeps new ones from starting while fn runs.
	WithClipMediaStopped(ctx context.Context, clipID string, fn func() error) error
}

// AccountDeletionState coordinates short account mutations with account
// deletion (legacy accountDeletionState). WithInactive runs operation unless
// the user's account is being deleted, in which case it returns false
// without running it; a deletion that starts meanwhile waits for operation.
type AccountDeletionState interface {
	WithInactive(userID string, operation func() error) (bool, error)
}

// Options are the dependencies of a Service.
type Options struct {
	Pool    *pgxpool.Pool
	Storage *storage.Storage
	Config  *config.Store
	Games   *games.Service
	Hub     *clips.Hub
	Tools   *media.Tools
	Media   MediaQueue
	// Accounts may be nil, which runs every initiate as if no account were
	// being deleted.
	Accounts AccountDeletionState
	Logger   *slog.Logger
}

// Service runs the upload lifecycle. Build one per process with New; the
// composition root starts and stops its expiry worker with Start and Stop.
type Service struct {
	pool     *pgxpool.Pool
	storage  *storage.Storage
	config   *config.Store
	games    *games.Service
	hub      *clips.Hub
	tools    *media.Tools
	media    MediaQueue
	accounts AccountDeletionState
	log      *slog.Logger

	activity   activity
	expiry     *expiryWorker
	posterWork *media.KeyedWork[*sharedPoster]
}

// New builds the service. The expiry worker does not run until Start.
func New(opts Options) *Service {
	log := opts.Logger
	if log == nil {
		log = slog.Default()
	}
	s := &Service{
		pool:     opts.Pool,
		storage:  opts.Storage,
		config:   opts.Config,
		games:    opts.Games,
		hub:      opts.Hub,
		tools:    opts.Tools,
		media:    opts.Media,
		accounts: opts.Accounts,
		log:      log.With("scope", "uploads"),
		// A poster grab runs ffmpeg in the request, outside the media
		// worker and its concurrency, so at most two run at a time across
		// requests, with a short queue behind them.
		posterWork: media.NewKeyedWork[*sharedPoster](posterConcurrency, posterMaxWaiting),
	}
	s.expiry = newExpiryWorker(s, log.With("scope", "upload-expiry"))
	return s
}

// Start starts the upload expiry worker. Its first pass runs at once and
// recovers every deadline that passed while the process was down.
func (s *Service) Start() { s.expiry.worker.Start() }

// Stop stops the upload expiry worker and waits for its current pass.
func (s *Service) Stop() { s.expiry.worker.Stop() }

// WakeExpiry asks the expiry worker to look for due uploads now.
func (s *Service) WakeExpiry() { s.expiry.worker.Wake() }

func (s *Service) withAccountActive(userID string, fn func() error) (bool, error) {
	if s.accounts == nil {
		return true, fn()
	}
	return s.accounts.WithInactive(userID, fn)
}

// withClipLocks stops media work and uploads on the clip for the rest of fn,
// so a row read inside it cannot be changed underneath by either.
func (s *Service) withClipLocks(ctx context.Context, clipID string, fn func() error) error {
	return s.media.WithClipMediaStopped(ctx, clipID, func() error {
		return s.WithUploadActivityStopped(ctx, clipID, fn)
	})
}

// newUUID returns a random (version 4) uuid in its lowercase canonical form.
func newUUID() string {
	var b [16]byte
	rand.Read(b[:]) //nolint:errcheck
	b[6] = b[6]&0x0f | 0x40
	b[8] = b[8]&0x3f | 0x80
	var out [36]byte
	hex.Encode(out[0:8], b[0:4])
	out[8] = '-'
	hex.Encode(out[9:13], b[4:6])
	out[13] = '-'
	hex.Encode(out[14:18], b[6:8])
	out[18] = '-'
	hex.Encode(out[19:23], b[8:10])
	out[23] = '-'
	hex.Encode(out[24:], b[10:])
	return string(out[:])
}

// UploadLimits are the admin's current upload limits, which the createClip
// rules read at request time.
func (s *Service) UploadLimits() config.UploadLimits { return s.config.UploadLimits() }
