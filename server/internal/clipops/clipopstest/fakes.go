// Package clipopstest has stand-ins for the collaborators clipops declares
// as interfaces, for tests of clipops and of the handlers on top of it.
package clipopstest

import (
	"context"
	"log/slog"
	"sync"

	"github.com/jackc/pgx/v5"
	"github.com/jackc/pgx/v5/pgxpool"

	"github.com/zekurio/alloy/server/internal/clips"
	"github.com/zekurio/alloy/server/internal/db"
	"github.com/zekurio/alloy/server/internal/storage"
	"github.com/zekurio/alloy/server/internal/uploads"
)

// MediaRequest is one RequestClipMedia call.
type MediaRequest struct {
	ClipID             string
	Force, RequireIdle bool
}

// Media is a MediaQueue that records a request on the clip row the way the
// legacy requestClipMedia does (request id set, progress and stage reset
// when no run holds the clip), and counts wakes and stops.
type Media struct {
	mu       sync.Mutex
	Requests []MediaRequest
	Wakes    int
	Stopped  []string
}

func (m *Media) RequestClipMedia(ctx context.Context, q db.Querier, clipID string, force, requireIdle bool) (bool, error) {
	tag, err := q.Exec(ctx, `
		update clip set encode_request_id = gen_random_uuid(),
			encode_request_force = case when encode_request_id is null then $2 else encode_request_force or $2 end,
			encode_requested_at = coalesce(encode_requested_at, now()),
			encode_progress = case when encode_run_id is null then 0 else encode_progress end,
			encode_stage = case when encode_run_id is null then null else encode_stage end,
			failure_reason = null, updated_at = now()
		where id = $1 and (not $3 or (encode_request_id is null and encode_run_id is null))`,
		clipID, force, requireIdle)
	if err != nil {
		return false, err
	}
	m.mu.Lock()
	m.Requests = append(m.Requests, MediaRequest{ClipID: clipID, Force: force, RequireIdle: requireIdle})
	m.mu.Unlock()
	return tag.RowsAffected() > 0, nil
}

func (m *Media) WakeClipMediaWorker() {
	m.mu.Lock()
	m.Wakes++
	m.mu.Unlock()
}

func (m *Media) WithClipMediaStopped(_ context.Context, clipID string, fn func() error) error {
	m.mu.Lock()
	m.Stopped = append(m.Stopped, clipID)
	m.mu.Unlock()
	return fn()
}

// Snapshot returns copies of the recorded calls.
func (m *Media) Snapshot() (requests []MediaRequest, wakes int, stopped []string) {
	m.mu.Lock()
	defer m.mu.Unlock()
	return append([]MediaRequest(nil), m.Requests...), m.Wakes, append([]string(nil), m.Stopped...)
}

// NewUploads builds a real upload service, for the clip deletion clipops
// delegates to it, whose media gate is m.
func NewUploads(pool *pgxpool.Pool, st *storage.Storage, hub *clips.Hub, m *Media, log *slog.Logger) *uploads.Service {
	return uploads.New(uploads.Options{Pool: pool, Storage: st, Hub: hub, Media: uploadsMedia{m}, Logger: log})
}

// uploadsMedia adapts Media to uploads.MediaQueue.
type uploadsMedia struct{ *Media }

func (m uploadsMedia) RequestClipMedia(ctx context.Context, tx pgx.Tx, clipID string, force bool) (bool, error) {
	return m.Media.RequestClipMedia(ctx, tx, clipID, force, false)
}

// Claim is one ClaimClipPublishedDeliveries call.
type Claim struct {
	ClipID, DedupKey string
	// InTx reports whether the claim ran on a transaction rather than the
	// pool.
	InTx bool
}

// Webhooks is a WebhookPublisher that claims Result deliveries per call.
type Webhooks struct {
	mu     sync.Mutex
	Result int
	Claims []Claim
	Woken  []int
}

func (w *Webhooks) ClaimClipPublishedDeliveries(_ context.Context, q db.Querier, clipID, dedupKey string) (int, error) {
	_, inTx := q.(interface{ Commit(context.Context) error })
	w.mu.Lock()
	defer w.mu.Unlock()
	w.Claims = append(w.Claims, Claim{ClipID: clipID, DedupKey: dedupKey, InTx: inTx})
	return w.Result, nil
}

func (w *Webhooks) WakeClaimedClipPublishedDeliveries(claimed int) {
	w.mu.Lock()
	w.Woken = append(w.Woken, claimed)
	w.mu.Unlock()
}

// Snapshot returns copies of the recorded calls.
func (w *Webhooks) Snapshot() (claims []Claim, woken []int) {
	w.mu.Lock()
	defer w.mu.Unlock()
	return append([]Claim(nil), w.Claims...), append([]int(nil), w.Woken...)
}

// SetResult sets how many deliveries later claims report.
func (w *Webhooks) SetResult(n int) {
	w.mu.Lock()
	w.Result = n
	w.mu.Unlock()
}
