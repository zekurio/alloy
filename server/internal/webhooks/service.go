// Package webhooks owns outgoing webhooks: the admin-managed webhook table,
// the clip.published delivery ledger and outbox, building and signing what
// is sent, and the worker that delivers queued announcements with retries.
package webhooks

import (
	"crypto/rand"
	"fmt"
	"log/slog"
	"time"

	"github.com/jackc/pgx/v5/pgxpool"

	"github.com/zekurio/alloy/server/internal/web/linkpreview"
	"github.com/zekurio/alloy/server/internal/work"
)

// Delivery policy defaults (the spec's webhooks section).
const (
	// MaxAttempts is the total number of attempts per delivery.
	MaxAttempts = 5
	// DefaultRetryBackoff is the linear backoff unit: attempt n waits n of
	// these.
	DefaultRetryBackoff = 30 * time.Second
	// Bounds for a wait the endpoint asked for.
	DefaultRetryAfterMin = time.Second
	DefaultRetryAfterMax = 15 * time.Minute
	// DefaultReconcileInterval bounds how long the worker sleeps without a
	// wake-up or a due delivery.
	DefaultReconcileInterval = time.Minute
)

// Options configures a Service. Only Pool and PublicServerURL are required;
// the rest exist for tests.
type Options struct {
	Pool *pgxpool.Pool
	// PublicServerURL is the instance origin the envelope's URLs use.
	PublicServerURL string
	Log             *slog.Logger

	Now               func() time.Time
	RequestTimeout    time.Duration
	RetryBackoff      time.Duration
	RetryAfterMin     time.Duration
	RetryAfterMax     time.Duration
	ReconcileInterval time.Duration
}

// Service is the webhook subsystem. Construct it with New, Start it with the
// server and Stop it on shutdown. It is safe for concurrent use.
type Service struct {
	pool   *pgxpool.Pool
	origin string
	log    *slog.Logger
	now    func() time.Time
	sender *Sender
	worker *work.SerialWorker

	retryBackoff  time.Duration
	retryAfterMin time.Duration
	retryAfterMax time.Duration
}

// New builds a stopped service.
func New(opts Options) *Service {
	if opts.Now == nil {
		opts.Now = time.Now
	}
	if opts.Log == nil {
		opts.Log = slog.Default()
	}
	if opts.RetryBackoff <= 0 {
		opts.RetryBackoff = DefaultRetryBackoff
	}
	if opts.RetryAfterMin <= 0 {
		opts.RetryAfterMin = DefaultRetryAfterMin
	}
	if opts.RetryAfterMax <= 0 {
		opts.RetryAfterMax = DefaultRetryAfterMax
	}
	if opts.ReconcileInterval <= 0 {
		opts.ReconcileInterval = DefaultReconcileInterval
	}
	s := &Service{
		pool:          opts.Pool,
		origin:        linkpreview.Origin(opts.PublicServerURL),
		log:           opts.Log.With("scope", "webhooks"),
		now:           opts.Now,
		sender:        NewSender(opts.RequestTimeout, opts.Now),
		retryBackoff:  opts.RetryBackoff,
		retryAfterMin: opts.RetryAfterMin,
		retryAfterMax: opts.RetryAfterMax,
	}
	s.worker = work.NewSerialWorker(work.SerialWorkerOptions{
		ReconcileInterval: opts.ReconcileInterval,
		RunOne:            s.deliverNextPending,
		OnError: func(err error) {
			s.log.Error("webhook outbox worker failed", "err", err)
		},
	})
	return s
}

// Start begins delivering queued announcements.
func (s *Service) Start() { s.worker.Start() }

// Stop stops the worker. A delivery in flight finishes and is recorded
// first: once a request is out, its result must be recorded or a restart
// resends the message.
func (s *Service) Stop() { s.worker.Stop() }

// Wake asks the worker to look for due deliveries now.
func (s *Service) Wake() { s.worker.Wake() }

// newUUID returns a random version 4 UUID.
func newUUID() string {
	var b [16]byte
	if _, err := rand.Read(b[:]); err != nil {
		panic(err) // crypto/rand never fails on supported platforms
	}
	b[6] = b[6]&0x0f | 0x40
	b[8] = b[8]&0x3f | 0x80
	return fmt.Sprintf("%x-%x-%x-%x-%x", b[0:4], b[4:6], b[6:8], b[8:10], b[10:16])
}
