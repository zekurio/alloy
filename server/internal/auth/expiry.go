package auth

import (
	"context"
	"time"

	"github.com/zekurio/alloy/server/internal/db"
	"github.com/zekurio/alloy/server/internal/work"
)

// Lookups already ignore expired sessions, so pruning only bounds table
// growth. A new session's deadline is 90 days out, never earlier than one
// the worker already waits for, so sign-in does not need to wake it.
const (
	sessionExpiryBatchSize = 500
	sessionExpiryReconcile = time.Hour
	sessionExpiryRetry     = 5 * time.Second
)

type sessionExpiryStore struct{ q db.Querier }

func (s sessionExpiryStore) DeleteExpiredBatch(ctx context.Context, limit int) (int, error) {
	tag, err := s.q.Exec(ctx, `delete from auth_session where id in (
		select id from auth_session where expires_at <= now() order by expires_at limit $1)`, limit)
	return int(tag.RowsAffected()), err
}

func (s sessionExpiryStore) NextExpiry(ctx context.Context) (time.Time, error) {
	var next *time.Time
	err := s.q.QueryRow(ctx, `select min(expires_at) from auth_session`).Scan(&next)
	if err != nil || next == nil {
		return time.Time{}, err
	}
	return *next, nil
}

// NewSessionExpiryWorker returns the worker that deletes expired sessions.
func NewSessionExpiryWorker(q db.Querier, onError func(error)) *work.SerialWorker {
	return work.NewExpiryWorker(sessionExpiryStore{q: q}, sessionExpiryBatchSize, work.SerialWorkerOptions{
		ReconcileInterval: sessionExpiryReconcile,
		ErrorRetry:        sessionExpiryRetry,
		OnError:           onError,
	})
}
