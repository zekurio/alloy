package mediaqueue

import (
	"context"
	"errors"
	"fmt"
	"strings"
	"time"
	"unicode/utf8"

	"github.com/jackc/pgx/v5"
	"github.com/jackc/pgx/v5/pgxpool"

	"github.com/zekurio/alloy/server/internal/db"
	"github.com/zekurio/alloy/server/internal/media"
)

// requestPriority puts requests from an owner or admin waiting on the result
// ahead of background reconciliation (priority 90).
const requestPriority = 10

// RequestOptions are requestClipMedia's options.
type RequestOptions struct {
	// Force runs the full pipeline even when the committed media is
	// current.
	Force bool
	// RequireIdle requests only when the clip has neither a pending request
	// nor a running lease.
	RequireIdle bool
}

// RequestClipMedia queues media work for a clip through q, which may be the
// caller's transaction; wake the queue after it commits. It reports whether
// the clip row was updated (false: missing, or busy with RequireIdle).
//
// A request made while a run holds the clip leaves that run's attempt count
// and progress alone; the run sees the new request id when it finishes and
// leaves the request queued. Otherwise queue state and progress reset
// together, so a ready clip never relies on a later progress reset that
// could race the worker's commit.
func RequestClipMedia(ctx context.Context, q db.Querier, clipID string, opts RequestOptions) (bool, error) {
	var u update
	u.set("encode_request_id", newUUID())
	force := u.arg(opts.Force)
	priority := u.arg(requestPriority)
	u.raw(`encode_request_force = case when encode_request_id is null then ` + force + `::bool else encode_request_force or ` + force + `::bool end,
		encode_requested_at = coalesce(encode_requested_at, now()),
		encode_run_after = now(),
		encode_priority = case when encode_request_id is null then ` + priority + `::int else least(encode_priority, ` + priority + `::int) end,
		encode_claimed_request_id = case when encode_run_id is null then null else encode_claimed_request_id end,
		encode_attempt = case when encode_run_id is null then 0 else encode_attempt end,
		encode_progress = case when encode_run_id is null then 0 else encode_progress end,
		encode_stage = case when encode_run_id is null then null else encode_stage end,
		encode_tier = case when encode_run_id is null then null else encode_tier end,
		encode_tier_index = case when encode_run_id is null then null else encode_tier_index end,
		encode_tier_count = case when encode_run_id is null then null else encode_tier_count end,
		failure_reason = null,
		encode_failed_fingerprint = null,
		encode_failed_generation = null,
		updated_at = now()`)
	sql := "update clip set " + strings.Join(u.assigns, ", ") + " where id = " + u.arg(clipID)
	if opts.RequireIdle {
		sql += " and encode_request_id is null and encode_run_id is null"
	}
	tag, err := q.Exec(ctx, sql, u.args...)
	if err != nil {
		return false, fmt.Errorf("request clip media: %w", err)
	}
	return tag.RowsAffected() > 0, nil
}

// RequeueResult is requeueClipMedia's outcome.
type RequeueResult int

const (
	// Requeued: the request was queued.
	Requeued RequeueResult = iota
	// RequeueActiveWork: the clip already has a request or a running lease.
	RequeueActiveWork
	// RequeueMissing: no such clip.
	RequeueMissing
)

// RequeueClipMedia queues media work only for an idle clip, and tells a busy
// clip from a missing one.
func RequeueClipMedia(ctx context.Context, q db.Querier, clipID string, force bool) (RequeueResult, error) {
	ok, err := RequestClipMedia(ctx, q, clipID, RequestOptions{Force: force, RequireIdle: true})
	if err != nil {
		return 0, err
	}
	if ok {
		return Requeued, nil
	}
	var exists bool
	if err := q.QueryRow(ctx, `select exists (select 1 from clip where id = $1)`, clipID).Scan(&exists); err != nil {
		return 0, fmt.Errorf("requeue clip media: %w", err)
	}
	if exists {
		return RequeueActiveWork, nil
	}
	return RequeueMissing, nil
}

// heartbeatClipMedia renews the lease; false when the run lost it.
func heartbeatClipMedia(ctx context.Context, q db.Querier, claim *Claim) (bool, error) {
	tag, err := q.Exec(ctx, `update clip set encode_locked_at = now() where id = $1 and encode_run_id = $2`, claim.ID, claim.RunID)
	if err != nil {
		return false, fmt.Errorf("heartbeat clip media: %w", err)
	}
	return tag.RowsAffected() > 0, nil
}

// clipMediaClaimCompleted reports whether the claim's request finished
// durably: the row is ready at the target generation or later, no lease or
// claimed request remains, and the claim's request id is gone.
func clipMediaClaimCompleted(ctx context.Context, q db.Querier, claim *Claim) (bool, error) {
	var (
		status                    string
		generation                int
		requestID, claimedID, run *string
	)
	err := q.QueryRow(ctx, `
		select status, encode_generation, encode_request_id::text, encode_claimed_request_id::text, encode_run_id::text
		from clip where id = $1`, claim.ID).Scan(&status, &generation, &requestID, &claimedID, &run)
	if db.IsNoRows(err) {
		return false, nil
	}
	if err != nil {
		return false, fmt.Errorf("check clip media completion: %w", err)
	}
	return status == "ready" && generation >= claim.TargetGeneration && run == nil && claimedID == nil &&
		(requestID == nil || *requestID != claim.RequestID), nil
}

// selectClipMediaFacts reads the fingerprint facts as they are now.
func selectClipMediaFacts(ctx context.Context, q db.Querier, clipID string) (*media.FingerprintFacts, error) {
	var (
		height, fps        *int
		trimStart, trimEnd *int64
	)
	err := q.QueryRow(ctx, `select height, source_fps, trim_start_ms, trim_end_ms from clip where id = $1`, clipID).
		Scan(&height, &fps, &trimStart, &trimEnd)
	if db.IsNoRows(err) {
		return nil, nil
	}
	if err != nil {
		return nil, fmt.Errorf("select clip media facts: %w", err)
	}
	if height == nil || fps == nil {
		return nil, nil
	}
	return &media.FingerprintFacts{Height: *height, SourceFPS: *fps, TrimStartMs: trimStart, TrimEndMs: trimEnd}, nil
}

// CompleteClipMediaWithoutPipeline settles a claim whose committed media
// already matches the settings (or, quarantined, whose encode already failed
// in this retry generation) without running anything. It reports whether
// the run still held the clip.
func CompleteClipMediaWithoutPipeline(ctx context.Context, q db.Querier, claim *Claim, quarantined bool) (bool, error) {
	var u update
	u.raw(ClearedStageSQL)
	u.raw(completeRequestSQL(u.arg(claim.RequestID)))
	quarantine := u.arg(quarantined)
	target := u.arg(claim.TargetGeneration)
	u.raw(`encode_generation = case when ` + quarantine + `::bool then encode_generation else ` + target + `::int end,
		encode_failed_generation = case when ` + quarantine + `::bool then ` + target + `::int else null end,
		encode_progress = case when ` + quarantine + `::bool then encode_progress else 100 end,
		encode_run_id = null,
		encode_locked_at = null,
		updated_at = now()`)
	return execOwned(ctx, q, &u, claim.ID, claim.RunID, "complete clip media")
}

// Release reasons are user visible (failure_reason).
const (
	shutdownReason     = "Media processing interrupted by shutdown"
	cancellationReason = "Media processing cancelled for clip mutation"
)

// ReleaseClipMediaForShutdown hands a claim back because the server is
// stopping. The request stays queued and the attempt is not spent.
func ReleaseClipMediaForShutdown(ctx context.Context, q db.Querier, claim *Claim) error {
	return releaseClipMedia(ctx, q, claim, shutdownReason)
}

// ReleaseClipMediaForCancellation hands a claim back because a clip mutation
// needs the clip. The request stays queued and the attempt is not spent.
func ReleaseClipMediaForCancellation(ctx context.Context, q db.Querier, claim *Claim) error {
	return releaseClipMedia(ctx, q, claim, cancellationReason)
}

func releaseClipMedia(ctx context.Context, q db.Querier, claim *Claim, reason string) error {
	var u update
	u.raw(ClearedStageSQL)
	request := u.arg(claim.RequestID)
	// The run was stopped, not failed, so it does not spend an attempt.
	u.raw(`encode_run_id = null,
		encode_locked_at = null,
		encode_attempt = greatest(encode_attempt - 1, 0),
		encode_run_after = case when encode_request_id = ` + request + `::uuid then now() else encode_run_after end,
		updated_at = now()`)
	u.set("failure_reason", reason)
	_, err := execOwned(ctx, q, &u, claim.ID, claim.RunID, "release clip media")
	return err
}

// failOutcome is what failing a run did.
type failOutcome int

const (
	failRetry failOutcome = iota
	failFailed
	failSuperseded
	failLost
)

// failureReasonLimit bounds a stored failure reason.
const failureReasonLimit = 500

// truncateReason cuts a reason to failureReasonLimit characters.
func truncateReason(reason string) string {
	if utf8.RuneCountInString(reason) <= failureReasonLimit {
		return reason
	}
	runes := []rune(reason)
	return string(runes[:failureReasonLimit])
}

// failClipMedia records a failed run: a superseded request is released, an
// attempt below the cap is retried after its backoff, and the last attempt
// fails the clip (a ready clip stays ready and only its encode is marked
// failed). A thumbnail-only run marks the thumbnail failed instead.
func (qu *Queue) failClipMedia(ctx context.Context, claim *Claim, reason string, failedFingerprint *string, thumbnailOnly bool) (failOutcome, error) {
	var outcome failOutcome
	err := qu.withUploadActivityStopped(ctx, claim.ID, func() error {
		return db.Tx(ctx, qu.pool, func(tx pgx.Tx) error {
			var (
				requestID *string
				attempt   int
				status    string
			)
			err := tx.QueryRow(ctx, `
				select encode_request_id::text, encode_attempt, status from clip
				where id = $1 and encode_run_id = $2 limit 1 for update`, claim.ID, claim.RunID).
				Scan(&requestID, &attempt, &status)
			if db.IsNoRows(err) {
				outcome = failLost
				return nil
			}
			if err != nil {
				return err
			}

			if requestID == nil || *requestID != claim.RequestID {
				var u update
				u.raw(ClearedStageSQL)
				u.raw(`encode_run_id = null, encode_locked_at = null, encode_claimed_request_id = null, updated_at = now()`)
				u.set("failure_reason", truncateReason(reason))
				outcome = failSuperseded
				_, err := execOwned(ctx, tx, &u, claim.ID, claim.RunID, "release superseded clip media")
				return err
			}

			if attempt < MaxAttempts {
				var u update
				u.raw(ClearedStageSQL)
				u.raw(`encode_run_id = null, encode_locked_at = null, updated_at = now()`)
				u.raw(`encode_run_after = now() + ` + u.arg(retryDelay(attempt).Milliseconds()) + `::bigint * interval '1 millisecond'`)
				u.set("failure_reason", truncateReason(reason))
				outcome = failRetry
				_, err := execOwned(ctx, tx, &u, claim.ID, claim.RunID, "retry clip media")
				return err
			}

			// The staged upload stays: until a run commits a source it is
			// the only copy of the clip, and the failure may be the
			// server's (a missing encoder, a full disk), so a re-encode
			// must still find it. A committed source, deleting the clip, or
			// deleting its owner releases it, and it counts toward the
			// owner's quota meanwhile.
			var u update
			u.raw(ClearedStageSQL)
			u.raw(completeRequestSQL(u.arg(claim.RequestID)))
			nextStatus := "failed"
			if status == "ready" {
				nextStatus = "ready"
			}
			u.set("status", nextStatus)
			u.raw(`encode_run_id = null, encode_locked_at = null, updated_at = now()`)
			if thumbnailOnly {
				u.raw(`thumb_failed_at = now(), failure_reason = null`)
			} else {
				u.raw(`encode_failed_fingerprint = coalesce(` + u.arg(failedFingerprint) + `::text, encode_failed_fingerprint)`)
				u.set("encode_failed_generation", claim.TargetGeneration)
				u.set("failure_reason", truncateReason(reason))
			}
			owned, err := execOwned(ctx, tx, &u, claim.ID, claim.RunID, "fail clip media")
			outcome = failLost
			if owned {
				outcome = failFailed
			}
			return err
		})
	})
	if err != nil {
		return failLost, fmt.Errorf("fail clip media: %w", err)
	}
	if outcome == failFailed {
		qu.hub.PublishUpsertByID(ctx, claim.ID)
	}
	return outcome, nil
}

// interruptedRun is a run the previous process left behind.
type interruptedRun struct {
	clipID     string
	runID      string
	attempt    int
	retryDelay time.Duration
}

// recoverClipMediaWork requeues runs the previous process left behind. A run
// still recorded at boot died with its process, so it waits out the same
// backoff as a failed attempt instead of restarting right away.
func recoverClipMediaWork(ctx context.Context, pool *pgxpool.Pool) ([]interruptedRun, error) {
	return db.TxValue(ctx, pool, func(tx pgx.Tx) ([]interruptedRun, error) {
		rows, err := tx.Query(ctx, `
			select id, encode_run_id::text, encode_attempt, encode_request_id::text, encode_claimed_request_id::text
			from clip where encode_run_id is not null for update`)
		if err != nil {
			return nil, err
		}
		var (
			runs   []interruptedRun
			ids    []string
			delays []int64
		)
		for rows.Next() {
			var (
				run                interruptedRun
				request, claimedID *string
			)
			if err := rows.Scan(&run.clipID, &run.runID, &run.attempt, &request, &claimedID); err != nil {
				rows.Close()
				return nil, err
			}
			run.retryDelay = interruptedRetryDelay(run.attempt, request, claimedID)
			runs = append(runs, run)
			ids = append(ids, run.clipID)
			delays = append(delays, run.retryDelay.Milliseconds())
		}
		rows.Close()
		if err := rows.Err(); err != nil {
			return nil, err
		}
		if len(ids) == 0 {
			return nil, nil
		}
		_, err = tx.Exec(ctx, `
			update clip c set
				encode_stage = null, encode_tier = null, encode_tier_index = null, encode_tier_count = null,
				encode_request_id = coalesce(c.encode_request_id, c.encode_claimed_request_id, gen_random_uuid()),
				encode_request_force = coalesce(c.encode_request_force, false),
				encode_requested_at = coalesce(c.encode_requested_at, now()),
				encode_run_after = now() + r.delay_ms * interval '1 millisecond',
				encode_run_id = null,
				encode_locked_at = null,
				updated_at = now()
			from unnest($1::uuid[], $2::bigint[]) as r(id, delay_ms)
			where c.id = r.id`, ids, delays)
		if err != nil {
			return nil, err
		}
		return runs, nil
	})
}

// interruptedRetryDelay is the backoff for a run that died with its process.
func interruptedRetryDelay(attempt int, requestID, claimedRequestID *string) time.Duration {
	// A request that replaced the one the run claimed starts over at
	// attempt one, so it has nothing to back off from.
	sameRequest := claimedRequestID != nil && (requestID == nil || *requestID == *claimedRequestID)
	if !sameRequest {
		return 0
	}
	// Out of attempts: the next claim fails the clip, so do not hold it
	// back.
	if attempt >= MaxAttempts {
		return 0
	}
	return retryDelay(attempt)
}

// execOwned runs u guarded by the run's lease and reports whether the run
// still held the clip.
func execOwned(ctx context.Context, q db.Querier, u *update, clipID, runID, what string) (bool, error) {
	sql := u.ownedByRun(clipID, runID)
	var id string
	err := q.QueryRow(ctx, sql, u.args...).Scan(&id)
	if db.IsNoRows(err) {
		return false, nil
	}
	if err != nil {
		return false, fmt.Errorf("%s: %w", what, err)
	}
	return true, nil
}

var errNoSnapshot = errors.New("media worker has no generation snapshot")
