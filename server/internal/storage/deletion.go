package storage

import (
	"context"
	"errors"
	"fmt"
	"log/slog"
	"sync"
	"time"

	"github.com/jackc/pgx/v5/pgxpool"

	"github.com/zekurio/alloy/server/internal/db"
	"github.com/zekurio/alloy/server/internal/work"
)

const (
	deletionReconcileInterval = time.Minute
	deletionErrorRetry        = 5 * time.Second
)

type runResult int

const (
	runDeleted runResult = iota
	runAdopted
	runReferenced
	runInterrupted
)

type pendingDeletion struct {
	id          string
	namespace   Namespace
	key         string
	abortUpload bool
	sourceType  string
	sourceID    string
	nextAttempt time.Time
	attempts    int
	revision    int
}

// DeletionWorker drains the storage_deletion ledger, one object at a time.
// The ledger row is the source of truth across restarts; Wake only removes
// latency.
type DeletionWorker struct {
	storage *Storage
	pool    *pgxpool.Pool
	log     *slog.Logger
	worker  *work.SerialWorker

	mu      sync.Mutex
	started bool
}

func newDeletionWorker(storage *Storage, pool *pgxpool.Pool, log *slog.Logger) *DeletionWorker {
	w := &DeletionWorker{storage: storage, pool: pool, log: log}
	w.worker = work.NewSerialWorker(work.SerialWorkerOptions{
		ReconcileInterval: deletionReconcileInterval,
		ErrorRetry:        deletionErrorRetry,
		RunOne:            w.runOne,
		OnError: func(err error) {
			log.Error("storage deletion coordinator failed", "err", err)
		},
	})
	return w
}

// Start verifies the ledger table exists, so a deployment with a missing
// migration fails before the listener opens, then starts the worker. Its
// immediate first pass recovers everything that came due while the process
// was down.
func (w *DeletionWorker) Start(ctx context.Context) error {
	w.mu.Lock()
	defer w.mu.Unlock()
	if w.started {
		return nil
	}
	rows, err := w.pool.Query(ctx, `select id from storage_deletion limit 1`)
	if err != nil {
		return fmt.Errorf("probe storage_deletion: %w", err)
	}
	rows.Close()
	if err := rows.Err(); err != nil {
		return fmt.Errorf("probe storage_deletion: %w", err)
	}
	w.worker.Start()
	w.started = true
	return nil
}

// Wake asks the worker to look for due deletions now. Call it after the
// transaction that enqueued them commits.
func (w *DeletionWorker) Wake() {
	w.worker.Wake()
}

// Stop cancels the deletion in progress and waits for the worker to exit.
// An interrupted deletion stays in the ledger for the next start.
func (w *DeletionWorker) Stop() {
	w.mu.Lock()
	started := w.started
	w.started = false
	w.mu.Unlock()
	if started {
		w.worker.Stop()
	}
}

func (w *DeletionWorker) runOne(ctx context.Context) (work.RunResult, error) {
	row, found, err := w.selectNext(ctx)
	if err != nil || !found {
		return work.RunResult{}, err
	}
	if row.nextAttempt.After(time.Now()) {
		return work.RunResult{NextRunAt: row.nextAttempt}, nil
	}

	attemptedAt := time.Now()
	err = w.attempt(ctx, row, attemptedAt)
	if err == nil {
		return work.RunResult{Worked: true}, nil
	}
	if errors.Is(err, errInterrupted) || ctx.Err() != nil {
		return work.RunResult{NextRunAt: row.nextAttempt}, nil
	}
	recorded, recordErr := w.recordFailure(ctx, row, err.Error(), attemptedAt)
	if recordErr != nil {
		return work.RunResult{}, recordErr
	}
	if recorded {
		w.log.Warn("could not delete object; retry remains durable",
			"namespace", string(row.namespace), "key", row.key, "err", err)
	}
	return work.RunResult{Worked: true}, nil
}

var errInterrupted = errors.New("storage deletion interrupted")

// attempt runs one deletion and settles its ledger row. Failures of the
// settling writes count as failures of the attempt, as before.
func (w *DeletionWorker) attempt(ctx context.Context, row pendingDeletion, attemptedAt time.Time) error {
	result, err := w.storage.runDeletion(ctx, w.pool, row)
	if err != nil {
		return err
	}
	switch result {
	case runInterrupted:
		return errInterrupted
	case runReferenced:
		_, err = w.pool.Exec(ctx,
			`update storage_deletion set next_attempt_at = $3, updated_at = $4
			 where id = $1 and revision = $2`,
			row.id, row.revision, attemptedAt.Add(LiveReferenceRecheck), attemptedAt)
	default:
		// Deleted, or a prewrite reservation whose object a row now points
		// at: either way the intent is done. Completing an adopted
		// reservation keeps an upload whose commit outcome was uncertain
		// from being deferred forever.
		_, err = w.pool.Exec(ctx,
			`delete from storage_deletion where id = $1 and revision = $2`,
			row.id, row.revision)
	}
	return err
}

func (w *DeletionWorker) selectNext(ctx context.Context) (pendingDeletion, bool, error) {
	var (
		row       pendingDeletion
		namespace string
		sourceID  *string
	)
	err := w.pool.QueryRow(ctx,
		`select id, namespace, storage_key, abort_upload, source_type, source_id,
			next_attempt_at, attempts, revision
		 from storage_deletion
		 order by next_attempt_at, created_at
		 limit 1`,
	).Scan(&row.id, &namespace, &row.key, &row.abortUpload, &row.sourceType, &sourceID,
		&row.nextAttempt, &row.attempts, &row.revision)
	if db.IsNoRows(err) {
		return row, false, nil
	}
	if err != nil {
		return row, false, fmt.Errorf("select next storage deletion: %w", err)
	}
	row.namespace = Namespace(namespace)
	if sourceID != nil {
		row.sourceID = *sourceID
	}
	return row, true, nil
}

// recordFailure schedules the retry of the exact revision that failed. A
// producer that re-enqueued the object meanwhile owns the row now, and its
// deadline stands.
func (w *DeletionWorker) recordFailure(ctx context.Context, row pendingDeletion, message string, attemptedAt time.Time) (bool, error) {
	tag, err := w.pool.Exec(ctx,
		`update storage_deletion
		 set attempts = attempts + 1, last_error = $3, next_attempt_at = $4, updated_at = $5
		 where id = $1 and revision = $2`,
		row.id, row.revision, message, RetryAt(row.attempts, attemptedAt), attemptedAt)
	if err != nil {
		return false, fmt.Errorf("record storage deletion failure: %w", err)
	}
	return tag.RowsAffected() > 0, nil
}

// runDeletion performs one idempotent physical deletion. Ledger transitions
// stay with the worker, so a crash after the delete but before the commit
// just retries into the missing-object success path.
func (s *Storage) runDeletion(ctx context.Context, q db.Querier, row pendingDeletion) (runResult, error) {
	if ctx.Err() != nil {
		return runInterrupted, nil
	}
	// A prewrite reservation exists on purpose before any row points at its
	// object. This in-process fence is separate from the reference check: an
	// active writer always defers the deletion, while a row found later means
	// the reservation was adopted. A media run that holds the object's clip
	// may still attach it, so a reservation waits for the run like any other
	// deletion.
	if s.writeActiveForDeletion(row.namespace, row.key) {
		return runReferenced, nil
	}
	source := DeletionSource{Type: row.sourceType, ID: row.sourceID}
	ref, err := checkReference(ctx, q, row.namespace, row.key, source)
	if err != nil {
		return 0, err
	}
	if ref == referenceRow && row.sourceType == SourcePrewrite {
		return runAdopted, nil
	}
	if ref != referenceNone {
		return runReferenced, nil
	}
	if ctx.Err() != nil {
		return runInterrupted, nil
	}

	store := s.Store(row.namespace)
	if row.abortUpload {
		if err := store.AbortUpload(row.key); err != nil {
			return 0, err
		}
		// The abort is idempotent on its own. If shutdown arrived while it
		// ran, leave the row for the next start rather than begin a delete.
		if ctx.Err() != nil {
			return runInterrupted, nil
		}
	}
	// Derived objects go first, so a retry after a crash in between still
	// finds the key that names them. A thumbnail's variants exist only for
	// it.
	if row.namespace == NamespaceThumbnails {
		for _, key := range ThumbnailVariantKeys(row.key) {
			if err := store.Delete(key); err != nil {
				return 0, err
			}
		}
	}
	if err := store.Delete(row.key); err != nil {
		return 0, err
	}
	return runDeleted, nil
}

// writeActiveForDeletion: a thumbnail's variants are written under the
// thumbnail's own reservation and fence, so a variant also waits on writes
// to its thumbnail.
func (s *Storage) writeActiveForDeletion(namespace Namespace, key string) bool {
	if s.WriteActive(namespace, key) {
		return true
	}
	if namespace == NamespaceThumbnails {
		if base, ok := ThumbnailVariantBase(key); ok {
			return s.WriteActive(namespace, base)
		}
	}
	return false
}
