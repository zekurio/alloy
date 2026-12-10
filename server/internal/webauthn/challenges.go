package webauthn

import (
	"context"
	"encoding/json"
	"fmt"
	"time"

	"github.com/jackc/pgx/v5"

	"github.com/zekurio/alloy/server/internal/db"
	"github.com/zekurio/alloy/server/internal/httpx"
	"github.com/zekurio/alloy/server/internal/work"
)

// auth_challenge holds single-use rows with a deadline: OAuth state and
// pending links, WebAuthn challenges, account reactivation tokens and passkey
// links. The expiry worker sweeps them; reads also ignore expired rows, so a
// late sweep never lets one through.

// Expiry worker settings for auth_challenge, as in the legacy server.
const (
	ChallengeExpiryBatchSize         = 500
	ChallengeExpiryReconcileInterval = 10 * time.Minute
	ChallengeExpiryErrorRetry        = 5 * time.Second
)

// Challenge is one auth_challenge row.
type Challenge struct {
	ID         string
	UserID     *string
	Purpose    string
	Identifier string
	Challenge  string
	Payload    json.RawMessage
	ExpiresAt  time.Time
	CreatedAt  time.Time
}

// NewChallengeRow is a challenge to store.
type NewChallengeRow struct {
	Purpose    string
	Identifier string
	Challenge  string
	// Payload is marshalled to the jsonb payload column; nil stores {}.
	Payload any
	// UserID ties the row to an account, so deleting the account removes
	// it. Empty for none (sign-up has no account yet).
	UserID string
	TTL    time.Duration
}

// ChallengeMatch selects a challenge of one purpose either by ID, or by
// Identifier and Challenge together when ID is empty.
type ChallengeMatch struct {
	Purpose    string
	ID         string
	Identifier string
	Challenge  string
}

// Challenges stores auth_challenge rows.
type Challenges struct {
	wake func()
}

// NewChallenges returns a store. wake, which may be nil, is called after
// every insert so the expiry worker learns about the new deadline; its
// startup and reconcile passes cover inserts made before it ran.
func NewChallenges(wake func()) *Challenges {
	return &Challenges{wake: wake}
}

const challengeColumns = `id::text, user_id::text, purpose, identifier, challenge, payload, expires_at, created_at`

// Insert stores a challenge and returns its id.
func (c *Challenges) Insert(ctx context.Context, q db.Querier, in NewChallengeRow) (string, error) {
	payload := []byte("{}")
	if in.Payload != nil {
		var err error
		if payload, err = json.Marshal(in.Payload); err != nil {
			return "", fmt.Errorf("encode challenge payload: %w", err)
		}
	}
	var userID *string
	if in.UserID != "" {
		userID = &in.UserID
	}
	var id string
	err := q.QueryRow(ctx,
		`insert into auth_challenge (user_id, purpose, identifier, challenge, payload, expires_at)
		 values ($1, $2, $3, $4, $5, now() + $6 * interval '1 millisecond')
		 returning id::text`,
		userID, in.Purpose, in.Identifier, in.Challenge, payload, in.TTL.Milliseconds(),
	).Scan(&id)
	if err != nil {
		return "", fmt.Errorf("insert auth challenge: %w", err)
	}
	if c.wake != nil {
		c.wake()
	}
	return id, nil
}

// Find returns the matching unexpired challenge without consuming it, or
// ErrChallengeExpired.
func (c *Challenges) Find(ctx context.Context, q db.Querier, m ChallengeMatch) (*Challenge, error) {
	where, args, ok := m.where()
	if !ok {
		return nil, ErrChallengeExpired
	}
	rows, err := q.Query(ctx, `select `+challengeColumns+` from auth_challenge where `+where+` limit 1`, args...)
	if err != nil {
		return nil, fmt.Errorf("find auth challenge: %w", err)
	}
	return firstChallenge(rows)
}

// Consume deletes the matching unexpired challenge and returns it, or
// returns ErrChallengeExpired. Of concurrent consumers exactly one gets the
// row. A match by identifier and challenge deletes every matching row and
// returns one of them, as the legacy store did.
func (c *Challenges) Consume(ctx context.Context, q db.Querier, m ChallengeMatch) (*Challenge, error) {
	where, args, ok := m.where()
	if !ok {
		return nil, ErrChallengeExpired
	}
	rows, err := q.Query(ctx, `delete from auth_challenge where `+where+` returning `+challengeColumns, args...)
	if err != nil {
		return nil, fmt.Errorf("consume auth challenge: %w", err)
	}
	return firstChallenge(rows)
}

func (m ChallengeMatch) where() (string, []any, bool) {
	if m.ID != "" {
		// The id column is a uuid; anything else cannot match, and would
		// otherwise be a query error.
		if !httpx.IsUUID(m.ID) {
			return "", nil, false
		}
		return `purpose = $1 and id = $2 and expires_at > now()`, []any{m.Purpose, m.ID}, true
	}
	return `purpose = $1 and identifier = $2 and challenge = $3 and expires_at > now()`,
		[]any{m.Purpose, m.Identifier, m.Challenge}, true
}

func firstChallenge(rows pgx.Rows) (*Challenge, error) {
	defer rows.Close()
	var out *Challenge
	for rows.Next() {
		if out != nil {
			continue
		}
		var ch Challenge
		var payload []byte
		if err := rows.Scan(&ch.ID, &ch.UserID, &ch.Purpose, &ch.Identifier, &ch.Challenge, &payload, &ch.ExpiresAt, &ch.CreatedAt); err != nil {
			return nil, fmt.Errorf("scan auth challenge: %w", err)
		}
		ch.Payload = payload
		out = &ch
	}
	if err := rows.Err(); err != nil {
		return nil, fmt.Errorf("read auth challenge: %w", err)
	}
	if out == nil {
		return nil, ErrChallengeExpired
	}
	return out, nil
}

// PruneExpiredChallenges deletes up to limit expired challenges, oldest
// deadline first, and returns how many it deleted.
func PruneExpiredChallenges(ctx context.Context, q db.Querier, limit int) (int, error) {
	tag, err := q.Exec(ctx,
		`with doomed as (
		   select id from auth_challenge
		   where expires_at <= now()
		   order by expires_at, id
		   limit $1
		 )
		 delete from auth_challenge using doomed where auth_challenge.id = doomed.id`,
		limit)
	if err != nil {
		return 0, fmt.Errorf("prune auth challenges: %w", err)
	}
	return int(tag.RowsAffected()), nil
}

// NextChallengeExpiry returns the earliest remaining deadline, or the zero
// time when there are no challenges.
func NextChallengeExpiry(ctx context.Context, q db.Querier) (time.Time, error) {
	var next *time.Time
	if err := q.QueryRow(ctx, `select min(expires_at) from auth_challenge`).Scan(&next); err != nil {
		return time.Time{}, fmt.Errorf("next auth challenge expiry: %w", err)
	}
	if next == nil {
		return time.Time{}, nil
	}
	return *next, nil
}

// ChallengeExpiryStore adapts auth_challenge to work.ExpiryStore.
type ChallengeExpiryStore struct {
	Q db.Querier
}

var _ work.ExpiryStore = ChallengeExpiryStore{}

func (s ChallengeExpiryStore) DeleteExpiredBatch(ctx context.Context, limit int) (int, error) {
	return PruneExpiredChallenges(ctx, s.Q, limit)
}

func (s ChallengeExpiryStore) NextExpiry(ctx context.Context) (time.Time, error) {
	return NextChallengeExpiry(ctx, s.Q)
}

// NewChallengeExpiryWorker returns the stopped auth_challenge expiry worker.
// Start it at startup, pass its Wake to NewChallenges, and Stop it on
// shutdown.
func NewChallengeExpiryWorker(q db.Querier, onError func(error)) *work.SerialWorker {
	return work.NewExpiryWorker(ChallengeExpiryStore{Q: q}, ChallengeExpiryBatchSize, work.SerialWorkerOptions{
		ReconcileInterval: ChallengeExpiryReconcileInterval,
		ErrorRetry:        ChallengeExpiryErrorRetry,
		OnError:           onError,
	})
}
