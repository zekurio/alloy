package uploads

import (
	"context"
	"fmt"
	"log/slog"
	"time"

	"github.com/jackc/pgx/v5"

	"github.com/zekurio/alloy/server/internal/clips"
	"github.com/zekurio/alloy/server/internal/db"
	"github.com/zekurio/alloy/server/internal/work"
)

const (
	expiryBatchSize         = 100
	expiryReconcileInterval = 10 * time.Minute
	expiryErrorRetry        = 5 * time.Second
	expiryCandidateRetry    = 5 * time.Second
)

// A ticket never outlives its pending clip: it is created with the clip, and
// finalizing, failing or deleting the clip uses or removes it in the same
// transaction. So the clip's deadline is the only one to watch.
const expiryDueSQL = `
select id, upload_cleanup_at
from clip
where status = 'pending'
  and upload_cleanup_at is not null
  and upload_cleanup_at <= now()
  and not (id = any($2::uuid[]))
order by upload_cleanup_at, id
limit $1`

// expiryNextSQL is the next deadline, skipping clips cooling down after a
// failure.
const expiryNextSQL = `
select upload_cleanup_at
from clip
where status = 'pending'
  and upload_cleanup_at is not null
  and not (id = any($1::uuid[]))
order by upload_cleanup_at, id
limit 1`

// expiryWorker cleans pending uploads whose deadline passed. The clip rows
// are the durable work ledger; the in-memory cooldown only skips a clip
// whose cleanup just failed. Only the worker goroutine touches it.
type expiryWorker struct {
	s        *Service
	log      *slog.Logger
	worker   *work.SerialWorker
	cooldown map[string]time.Time
}

func newExpiryWorker(s *Service, log *slog.Logger) *expiryWorker {
	w := &expiryWorker{s: s, log: log, cooldown: map[string]time.Time{}}
	w.worker = work.NewSerialWorker(work.SerialWorkerOptions{
		ReconcileInterval: expiryReconcileInterval,
		ErrorRetry:        expiryErrorRetry,
		RunOne:            w.runOne,
		OnError: func(err error) {
			log.Error("upload expiry coordinator failed", "err", err)
		},
	})
	return w
}

type expiryCandidate struct {
	id       string
	deadline time.Time
}

func (w *expiryWorker) coolingIDs() []string {
	// Never nil: `id = any(null)` would exclude every row.
	ids := make([]string, 0, len(w.cooldown))
	for id := range w.cooldown {
		ids = append(ids, id)
	}
	return ids
}

func (w *expiryWorker) runOne(ctx context.Context) (work.RunResult, error) {
	cooling := w.coolingIDs()
	rows, err := w.s.pool.Query(ctx, expiryDueSQL, expiryBatchSize, cooling)
	if err != nil {
		return work.RunResult{}, fmt.Errorf("select expired uploads: %w", err)
	}
	candidates, err := pgx.CollectRows(rows, func(row pgx.CollectableRow) (expiryCandidate, error) {
		var c expiryCandidate
		err := row.Scan(&c.id, &c.deadline)
		return c, err
	})
	if err != nil {
		return work.RunResult{}, fmt.Errorf("select expired uploads: %w", err)
	}
	if ctx.Err() != nil {
		return work.RunResult{}, nil
	}

	if len(candidates) == 0 {
		now := time.Now()
		earliest := w.earliestCooldownEnd()
		if !earliest.IsZero() && !earliest.After(now) {
			// Every failed clip stays excluded for the whole forward drain,
			// even when a short cooldown ends while later batches run. Due
			// retries are re-armed only once no other candidate remains.
			w.releaseExpiredCooldowns(now)
			return work.RunResult{Worked: true}, nil
		}
		var next *time.Time
		err := w.s.pool.QueryRow(ctx, expiryNextSQL, cooling).Scan(&next)
		if err != nil && !db.IsNoRows(err) {
			return work.RunResult{}, fmt.Errorf("select next upload expiry: %w", err)
		}
		return work.RunResult{NextRunAt: earlier(next, earliest)}, nil
	}

	for _, c := range candidates {
		if ctx.Err() != nil {
			break
		}
		if _, err := w.processCandidate(ctx, c); err != nil {
			if ctx.Err() != nil {
				break
			}
			w.cooldown[c.id] = time.Now().Add(expiryCandidateRetry)
			w.log.Error("could not clean expired upload", "clip", c.id, "err", err)
			continue
		}
		delete(w.cooldown, c.id)
	}
	if ctx.Err() != nil {
		return work.RunResult{}, nil
	}
	return work.RunResult{Worked: true}, nil
}

func (w *expiryWorker) earliestCooldownEnd() time.Time {
	var earliest time.Time
	for _, at := range w.cooldown {
		if earliest.IsZero() || at.Before(earliest) {
			earliest = at
		}
	}
	return earliest
}

func (w *expiryWorker) releaseExpiredCooldowns(now time.Time) {
	for id, at := range w.cooldown {
		if !at.After(now) {
			delete(w.cooldown, id)
		}
	}
}

func earlier(next *time.Time, cooldown time.Time) time.Time {
	switch {
	case next == nil:
		return cooldown
	case cooldown.IsZero() || next.Before(cooldown):
		return *next
	}
	return cooldown
}

func (w *expiryWorker) processCandidate(ctx context.Context, c expiryCandidate) (cleanupResult, error) {
	var exists bool
	err := w.s.pool.QueryRow(ctx,
		`select exists (select 1 from clip where id = $1 and status = 'pending' and upload_cleanup_at = $2)`,
		c.id, c.deadline,
	).Scan(&exists)
	if err != nil {
		return cleanupChanged, fmt.Errorf("select expired upload: %w", err)
	}
	if !exists || ctx.Err() != nil {
		return cleanupChanged, nil
	}
	// The setting is read now, so completed bytes get the same grace as an
	// upload finishing through the HTTP route at this moment.
	return w.s.cleanupPendingUploadCandidate(ctx, c.id, c.deadline, w.s.config.Limits().UploadTTLSec)
}

type cleanupResult int

const (
	cleanupChanged cleanupResult = iota
	cleanupAdopted
	cleanupDeleted
)

// cleanupPendingUploadCandidate cleans a pending upload whose deadline
// passed, first recovering a complete object whose storage commit outran
// its adoption in the database. Storage IO happens outside any transaction;
// both ownership gates stay held, and the adoption repeats the exact
// deadline predicate.
func (s *Service) cleanupPendingUploadCandidate(ctx context.Context, clipID string, deadline time.Time, uploadTTLSec int) (cleanupResult, error) {
	result := cleanupChanged
	err := s.withClipLocks(ctx, clipID, func() error {
		due, err := s.pendingUploadStillDue(ctx, clipID, deadline)
		if err != nil || !due {
			return err
		}

		rows, err := s.pool.Query(ctx,
			`select `+ticketColumns+` from upload_ticket where target_id = $1 and used_at is null`, clipID)
		if err != nil {
			return fmt.Errorf("select upload tickets: %w", err)
		}
		tickets, err := pgx.CollectRows(rows, func(row pgx.CollectableRow) (Ticket, error) {
			var t Ticket
			err := row.Scan(t.scanTargets()...)
			return t, err
		})
		if err != nil {
			return fmt.Errorf("select upload tickets: %w", err)
		}
		for _, ticket := range tickets {
			object, exists, err := statObject(s.storage.Clips, ticket.StorageKey)
			if err != nil {
				return err
			}
			if !exists || !completedUploadMatches(object, ticket.ExpectedBytes, ticket.ContentType) {
				continue
			}
			adopted, err := s.markUploadTicketUsedAndExtendDeadline(ctx, ticket.ID, uploadTTLSec, expectCleanupAt(&deadline))
			if err != nil {
				return err
			}
			if adopted {
				result = cleanupAdopted
			}
			return nil
		}

		deleted, err := s.DeleteClipRowAndAssets(ctx, clipID, DeleteOptions{
			ExpectedStatus:          clips.StatusPending,
			ExpectedUploadCleanupAt: &deadline,
			OwnershipStopped:        true,
		})
		if deleted {
			result = cleanupDeleted
		}
		return err
	})
	return result, err
}

func (s *Service) pendingUploadStillDue(ctx context.Context, clipID string, selected time.Time) (bool, error) {
	var (
		status  string
		current *time.Time
		due     *bool
	)
	err := s.pool.QueryRow(ctx,
		`select status, upload_cleanup_at, upload_cleanup_at <= now() from clip where id = $1`, clipID,
	).Scan(&status, &current, &due)
	if db.IsNoRows(err) {
		return false, nil
	}
	if err != nil {
		return false, fmt.Errorf("re-read pending upload: %w", err)
	}
	return status == clips.StatusPending && pendingUploadCleanupStillDue(selected, current, due != nil && *due), nil
}
