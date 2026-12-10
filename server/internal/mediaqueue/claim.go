package mediaqueue

import (
	"context"
	"crypto/rand"
	"fmt"
	"time"

	"github.com/zekurio/alloy/server/internal/db"
	"github.com/zekurio/alloy/server/internal/media"
)

// MediaRow is the media-bearing subset of a clip row a run reads, as it was
// when the run claimed it.
type MediaRow struct {
	ID                string
	AuthorID          string
	SourceKey         *string
	SourceContentType *string
	SourceAudioCodec  *string
	SourceSizeBytes   *int64
	SourceDurationMs  *int64
	WaveformKey       *string
	CutKey            *string
	ThumbKey          *string
	ThumbBlurHash     *string
	ThumbFailedAt     *time.Time
	ThumbTimeMs       *int64
	TrimStartMs       *int64
	TrimEndMs         *int64
	DurationMs        *int64
	EncodeAttempt     int
}

// Claim is one claimed run: the lease (RunID), the request it serves and the
// row as claimed.
type Claim struct {
	ID        string
	RunID     string
	RequestID string
	// Attempt counts the runs started for this request, this one included.
	Attempt                 int
	TargetGeneration        int
	Force                   bool
	Status                  string
	Row                     MediaRow
	EncodeFingerprint       *string
	EncodeFailedFingerprint *string
	EncodeGeneration        int
	EncodeFailedGeneration  *int
	// Facts is nil when the clip has no probed height or frame rate yet.
	Facts *media.FingerprintFacts
}

func (c *Claim) completion() completion {
	return completion{requestID: c.RequestID, targetGeneration: c.TargetGeneration}
}

// completion identifies the request a finishing run settles.
type completion struct {
	requestID        string
	targetGeneration int
}

// newUUID returns a random version 4 UUID.
func newUUID() string {
	var b [16]byte
	_, _ = rand.Read(b[:])
	b[6] = b[6]&0x0f | 0x40
	b[8] = b[8]&0x3f | 0x80
	return fmt.Sprintf("%x-%x-%x-%x-%x", b[0:4], b[4:6], b[6:8], b[8:10], b[10:16])
}

// staleLease is how old a lease's heartbeat may get before another run may
// take the clip over. Heartbeats come every 30 s.
const staleLeaseSQL = `interval '2 minutes'`

// The explicit claim takes the most urgent requested clip whose lease is
// free or stale. A claim of the request a previous run already held spends
// another attempt; a new request starts at one.
const claimExplicitSQL = `
with candidate as (
	select c.id
	from clip c
	where c.encode_request_id is not null
		and c.status in ('processing', 'ready')
		and not (c.id = any($2::uuid[]))
		and c.encode_run_after <= now()
		and (
			c.encode_run_id is null
			or c.encode_locked_at is null
			or c.encode_locked_at < now() - ` + staleLeaseSQL + `
		)
	order by
		c.encode_priority asc,
		c.encode_run_after asc,
		c.encode_requested_at asc,
		c.id asc
	limit 1
	for update skip locked
)
update clip c
set
	encode_run_id = $1::uuid,
	encode_locked_at = now(),
	encode_claimed_request_id = c.encode_request_id,
	encode_attempt = case
		when c.encode_claimed_request_id = c.encode_request_id
			then c.encode_attempt + 1
		else 1
	end,
	status = case when c.status = 'ready' then 'ready' else 'processing' end,
	failure_reason = null,
	updated_at = now()
from candidate
where c.id = candidate.id
returning c.id, c.encode_request_id, c.encode_request_force`

// The reconciliation claim creates a background request for a ready video
// whose media lags the current generation, lacks a thumbnail, or whose cut
// does not match its trim, unless that encode already failed in this
// generation. The legacy query left that guard off the thumbnail branch, so
// a quarantined clip without a thumbnail was claimed and settled again on
// every pass, rewriting its row in a loop without doing any media work.
const claimReconciliationSQL = `
with candidate as (
	select c.id
	from clip c
	where c.status = 'ready' and c.media_kind = 'video'
		and c.source_key is not null
		and c.encode_request_id is null
		and not (c.id = any($4::uuid[]))
		and (
			c.encode_run_id is null
			or c.encode_locked_at is null
			or c.encode_locked_at < now() - ` + staleLeaseSQL + `
		)
		and (
			(
				c.encode_generation <> $3::int
				and c.encode_failed_generation is distinct from $3::int
			)
			or (
				c.encode_generation = $3::int
				and c.thumb_key is null
				and c.thumb_failed_at is null
				and c.encode_failed_generation is distinct from $3::int
			)
			or (
				(
					(c.trim_start_ms is not null and c.trim_end_ms is not null)
					<> (c.cut_key is not null)
				)
				and c.encode_failed_generation is distinct from $3::int
			)
		)
	order by c.encode_generation asc, c.id asc
	limit 1
	for update skip locked
)
update clip c
set
	encode_request_id = $2::uuid,
	encode_request_force = false,
	encode_requested_at = now(),
	encode_run_after = now(),
	encode_priority = 90,
	encode_claimed_request_id = $2::uuid,
	encode_run_id = $1::uuid,
	encode_locked_at = now(),
	encode_attempt = 1,
	failure_reason = null,
	updated_at = now()
from candidate
where c.id = candidate.id
returning c.id, c.encode_request_id, c.encode_request_force`

const claimSelectSQL = `
select id, author_id, status, source_key, source_content_type, source_audio_codec,
	source_size_bytes, source_duration_ms, waveform_key, cut_key, thumb_key,
	thumb_blur_hash, thumb_failed_at, thumb_time_ms, trim_start_ms, trim_end_ms,
	duration_ms, encode_attempt, encode_fingerprint, encode_failed_fingerprint,
	encode_generation, encode_failed_generation, height, source_fps
from clip
where id = $1 and encode_run_id = $2
limit 1`

type rawClaim struct {
	id        string
	requestID string
	force     bool
}

// claimClipMedia claims the next clip to process: an explicit request
// first, then reconciliation against generation. excluded clips (running
// here or held by WithClipMediaStopped) are skipped. It returns nil when
// nothing is due.
func claimClipMedia(ctx context.Context, q db.Querier, generation Generation, excluded []string) (*Claim, error) {
	runID := newUUID()
	if excluded == nil {
		excluded = []string{}
	}
	raw, err := scanRawClaim(q.QueryRow(ctx, claimExplicitSQL, runID, excluded))
	if err != nil {
		return nil, fmt.Errorf("claim clip media: %w", err)
	}
	if raw == nil {
		raw, err = scanRawClaim(q.QueryRow(ctx, claimReconciliationSQL, runID, newUUID(), generation.Generation, excluded))
		if err != nil {
			return nil, fmt.Errorf("claim clip media reconciliation: %w", err)
		}
	}
	if raw == nil {
		return nil, nil
	}

	claim := &Claim{ID: raw.id, RunID: runID, RequestID: raw.requestID, TargetGeneration: generation.Generation, Force: raw.force}
	r := &claim.Row
	var height, sourceFPS *int
	err = q.QueryRow(ctx, claimSelectSQL, raw.id, runID).Scan(
		&r.ID, &r.AuthorID, &claim.Status, &r.SourceKey, &r.SourceContentType, &r.SourceAudioCodec,
		&r.SourceSizeBytes, &r.SourceDurationMs, &r.WaveformKey, &r.CutKey, &r.ThumbKey,
		&r.ThumbBlurHash, &r.ThumbFailedAt, &r.ThumbTimeMs, &r.TrimStartMs, &r.TrimEndMs,
		&r.DurationMs, &r.EncodeAttempt, &claim.EncodeFingerprint, &claim.EncodeFailedFingerprint,
		&claim.EncodeGeneration, &claim.EncodeFailedGeneration, &height, &sourceFPS)
	if db.IsNoRows(err) {
		return nil, nil
	}
	if err != nil {
		return nil, fmt.Errorf("read claimed clip: %w", err)
	}
	claim.Attempt = r.EncodeAttempt
	if height != nil && sourceFPS != nil {
		claim.Facts = &media.FingerprintFacts{
			Height: *height, SourceFPS: *sourceFPS, TrimStartMs: r.TrimStartMs, TrimEndMs: r.TrimEndMs,
		}
	}
	return claim, nil
}

func scanRawClaim(row interface{ Scan(...any) error }) (*rawClaim, error) {
	var raw rawClaim
	err := row.Scan(&raw.id, &raw.requestID, &raw.force)
	if db.IsNoRows(err) {
		return nil, nil
	}
	if err != nil {
		return nil, err
	}
	return &raw, nil
}

// nextClipMediaRunAt is when the earliest pending request becomes claimable,
// counting a held lease as busy until it goes stale. Zero means none.
func nextClipMediaRunAt(ctx context.Context, q db.Querier, excluded []string) (time.Time, error) {
	if excluded == nil {
		excluded = []string{}
	}
	var next *time.Time
	err := q.QueryRow(ctx, `
		select min(
			case
				when c.encode_run_id is null
					or c.encode_locked_at is null
					or c.encode_locked_at < now() - `+staleLeaseSQL+`
					then coalesce(c.encode_run_after, now())
				else greatest(
					coalesce(c.encode_run_after, now()),
					c.encode_locked_at + `+staleLeaseSQL+`
				)
			end
		) as next_run_at
		from clip c
		where c.encode_request_id is not null
			and c.status in ('processing', 'ready')
			and not (c.id = any($1::uuid[]))`, excluded).Scan(&next)
	if err != nil {
		return time.Time{}, fmt.Errorf("next clip media run: %w", err)
	}
	if next == nil {
		return time.Time{}, nil
	}
	return *next, nil
}
