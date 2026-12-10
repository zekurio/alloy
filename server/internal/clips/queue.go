package clips

import (
	"context"
	"fmt"
	"time"

	"github.com/zekurio/alloy/server/internal/blurhash"
	"github.com/zekurio/alloy/server/internal/db"
	"github.com/zekurio/alloy/server/internal/httpx"
)

// queueRecentLimit is how many recent clips the queue snapshot lists besides
// active work.
const queueRecentLimit = 50

// queueActive holds for clips with work in flight: an upload that has not
// finished processing, or an encode queued or running.
const queueActive = `(c.status in ('pending', 'processing')
	or c.encode_request_id is not null or c.encode_run_id is not null)`

// queueVisible holds for clips the queue shows: not dismissed, or dismissed
// but still active. A dismissed clip comes back while it has work in
// flight.
const queueVisible = `(c.queue_dismissed_at is null or ` + queueActive + `)`

const queueColumns = `c.id, c.title, c.status,
	(c.encode_request_id is not null or c.encode_run_id is not null),
	c.encode_progress, c.encode_stage, c.encode_tier, c.encode_tier_index, c.encode_tier_count,
	c.failure_reason, c.thumb_key, c.thumb_blur_hash, c.created_at, c.updated_at, c.game_id, g.slug`

type queueRow struct {
	clip      QueueClip
	thumbKey  *string
	blurHash  *string
	createdAt time.Time
	updatedAt time.Time
	targets   []any
}

func newQueueRow() *queueRow {
	r := &queueRow{}
	c := &r.clip
	r.targets = []any{
		&c.ID, &c.Title, &c.Status, &c.EncodeActive,
		&c.EncodeProgress, &c.EncodeStage, &c.EncodeTier, &c.EncodeTierIndex, &c.EncodeTierCount,
		&c.FailureReason, &r.thumbKey, &r.blurHash, &r.createdAt, &r.updatedAt, &c.GameID, &c.GameSlug,
	}
	return r
}

func (r *queueRow) value() QueueClip {
	c := r.clip
	c.HasThumb = r.thumbKey != nil
	c.ThumbVersion = assetVersionPtr(r.thumbKey)
	c.ThumbBlurHash = blurhash.Normalize(r.blurHash)
	c.CreatedAt = httpx.Time(r.createdAt)
	c.UpdatedAt = httpx.Time(r.updatedAt)
	return c
}

// QueueSnapshot returns the queue a user sees when the stream opens or
// reconnects: every active clip (most recently updated first), then up to 50
// of the most recently created visible clips (newest first) without
// repeats. Active work is always included, even when it is older than the
// recent history. One statement, so both parts read one snapshot.
func QueueSnapshot(ctx context.Context, q db.Querier, authorID string) ([]QueueClip, error) {
	// Active rows count toward the 50 recent rows before they are dropped
	// from that part as repeats, as the two separate legacy queries did.
	rows, err := q.Query(ctx, `
		select `+queueColumns+` from (
			select c.id, 0 as part from clip c
			where c.author_id = $1 and `+queueActive+`
			union all
			select recent.id, 1 from (
				select c.id, `+queueActive+` as active from clip c
				where c.author_id = $1 and `+queueVisible+`
				order by c.created_at desc
				limit `+fmt.Sprint(queueRecentLimit)+`
			) recent where not recent.active
		) q
		join clip c on c.id = q.id
		left join game g on g.id = c.game_id
		order by q.part,
			case when q.part = 0 then c.updated_at end desc,
			case when q.part = 1 then c.created_at end desc,
			c.id`, authorID)
	if err != nil {
		return nil, fmt.Errorf("queue snapshot: %w", err)
	}
	defer rows.Close()
	r := newQueueRow()
	out := []QueueClip{}
	for rows.Next() {
		if err := rows.Scan(r.targets...); err != nil {
			return nil, fmt.Errorf("scan queue clip: %w", err)
		}
		out = append(out, r.value())
	}
	if err := rows.Err(); err != nil {
		return nil, fmt.Errorf("queue snapshot: %w", err)
	}
	return out, nil
}

// QueueClipByID returns the clip as the queue shows it, or nil when the
// queue does not show it (missing, or dismissed and idle).
func QueueClipByID(ctx context.Context, q db.Querier, clipID string) (*QueueClip, error) {
	r := newQueueRow()
	err := q.QueryRow(ctx, `select `+queueColumns+`
		from clip c left join game g on g.id = c.game_id
		where c.id = $1 and `+queueVisible, clipID,
	).Scan(r.targets...)
	if db.IsNoRows(err) {
		return nil, nil
	}
	if err != nil {
		return nil, fmt.Errorf("load queue clip %s: %w", clipID, err)
	}
	c := r.value()
	return &c, nil
}
