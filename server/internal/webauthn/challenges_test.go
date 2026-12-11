package webauthn

import (
	"context"
	"encoding/json"
	"errors"
	"sync"
	"sync/atomic"
	"testing"
	"time"

	"github.com/zekurio/alloy/server/internal/db"
	"github.com/zekurio/alloy/server/internal/testutil"
)

func TestChallengeStore(t *testing.T) {
	pool := testutil.DB(t)
	ctx := context.Background()
	var wakes atomic.Int32
	store := NewChallenges(func() { wakes.Add(1) })
	user := testutil.CreateUser(t, pool, testutil.UserOptions{})

	username := "zoe"
	id, err := store.Insert(ctx, pool, NewChallengeRow{
		Purpose: PurposeRegistration, Identifier: "zoe", Challenge: "c1",
		Payload: RegistrationPayload{Username: &username, Context: testCtx},
		UserID:  user.ID, TTL: RegistrationTTL,
	})
	if err != nil {
		t.Fatal(err)
	}
	if wakes.Load() != 1 {
		t.Fatalf("wake called %d times", wakes.Load())
	}

	found, err := store.Find(ctx, pool, ChallengeMatch{Purpose: PurposeRegistration, ID: id})
	if err != nil {
		t.Fatal(err)
	}
	if found.Challenge != "c1" || found.Identifier != "zoe" || found.UserID == nil || *found.UserID != user.ID {
		t.Fatalf("%+v", found)
	}
	if d := time.Until(found.ExpiresAt); d < 14*time.Minute || d > 16*time.Minute {
		t.Fatalf("expires in %v", d)
	}
	payload, err := ParseRegistrationPayload(found.Payload)
	if err != nil || *payload.Username != "zoe" || payload.Context != testCtx {
		t.Fatalf("%+v %v", payload, err)
	}

	// Another purpose does not match.
	if _, err := store.Consume(ctx, pool, ChallengeMatch{Purpose: PurposeAuthentication, ID: id}); !errors.Is(err, ErrChallengeExpired) {
		t.Fatalf("wrong purpose: %v", err)
	}
	// Consumed exactly once.
	if _, err := store.Consume(ctx, pool, ChallengeMatch{Purpose: PurposeRegistration, ID: id}); err != nil {
		t.Fatal(err)
	}
	if _, err := store.Consume(ctx, pool, ChallengeMatch{Purpose: PurposeRegistration, ID: id}); !errors.Is(err, ErrChallengeExpired) {
		t.Fatalf("second consume: %v", err)
	}
	if _, err := store.Find(ctx, pool, ChallengeMatch{Purpose: PurposeRegistration, ID: id}); !errors.Is(err, ErrChallengeExpired) {
		t.Fatalf("find after consume: %v", err)
	}
	// Not a uuid: no match, no query error.
	if _, err := store.Consume(ctx, pool, ChallengeMatch{Purpose: PurposeRegistration, ID: "nope"}); !errors.Is(err, ErrChallengeExpired) {
		t.Fatalf("non-uuid id: %v", err)
	}
}

func TestChallengeStoreExpiry(t *testing.T) {
	pool := testutil.DB(t)
	ctx := context.Background()
	store := NewChallenges(nil)

	expired, err := store.Insert(ctx, pool, NewChallengeRow{Purpose: PurposeAuthentication, Identifier: DiscoverableIdentifier, Challenge: "old", TTL: -time.Second})
	if err != nil {
		t.Fatal(err)
	}
	if _, err := store.Find(ctx, pool, ChallengeMatch{Purpose: PurposeAuthentication, ID: expired}); !errors.Is(err, ErrChallengeExpired) {
		t.Fatalf("expired find: %v", err)
	}
	if _, err := store.Consume(ctx, pool, ChallengeMatch{Purpose: PurposeAuthentication, ID: expired}); !errors.Is(err, ErrChallengeExpired) {
		t.Fatalf("expired consume: %v", err)
	}

	live, err := store.Insert(ctx, pool, NewChallengeRow{Purpose: PurposeAuthentication, Identifier: DiscoverableIdentifier, Challenge: "new", TTL: AuthenticationTTL})
	if err != nil {
		t.Fatal(err)
	}
	// A nil payload is stored as {}.
	row, err := store.Find(ctx, pool, ChallengeMatch{Purpose: PurposeAuthentication, Identifier: DiscoverableIdentifier, Challenge: "new"})
	if err != nil || row.ID != live || string(row.Payload) != "{}" {
		t.Fatalf("%+v %v", row, err)
	}

	next, err := NextChallengeExpiry(ctx, pool)
	if err != nil || next.After(time.Now()) {
		t.Fatalf("next expiry %v %v", next, err)
	}
	expiry := ChallengeExpiryStore{Q: pool}
	n, err := expiry.DeleteExpiredBatch(ctx, 10)
	if err != nil || n != 1 {
		t.Fatalf("pruned %d, %v", n, err)
	}
	next, err = expiry.NextExpiry(ctx)
	if err != nil || time.Until(next) < 4*time.Minute {
		t.Fatalf("next expiry %v %v", next, err)
	}
	if _, err := store.Consume(ctx, pool, ChallengeMatch{Purpose: PurposeAuthentication, ID: live}); err != nil {
		t.Fatal(err)
	}
	next, err = NextChallengeExpiry(ctx, pool)
	if err != nil || !next.IsZero() {
		t.Fatalf("empty table next expiry %v %v", next, err)
	}

	// Batches are bounded.
	for i := 0; i < 3; i++ {
		if _, err := store.Insert(ctx, pool, NewChallengeRow{Purpose: "x", Identifier: "i", Challenge: "c", TTL: -time.Minute}); err != nil {
			t.Fatal(err)
		}
	}
	if n, err := PruneExpiredChallenges(ctx, pool, 2); err != nil || n != 2 {
		t.Fatalf("pruned %d, %v", n, err)
	}
}

func TestChallengeConsumeIsExclusive(t *testing.T) {
	pool := testutil.DB(t)
	ctx := context.Background()
	store := NewChallenges(nil)
	id, err := store.Insert(ctx, pool, NewChallengeRow{Purpose: PurposeAuthentication, Identifier: DiscoverableIdentifier, Challenge: "c",
		Payload: json.RawMessage(`{"webAuthnOrigin":"o","webAuthnRpId":"r"}`), TTL: time.Minute})
	if err != nil {
		t.Fatal(err)
	}
	var wg sync.WaitGroup
	var won atomic.Int32
	for i := 0; i < 8; i++ {
		wg.Add(1)
		go func() {
			defer wg.Done()
			if _, err := store.Consume(ctx, pool, ChallengeMatch{Purpose: PurposeAuthentication, ID: id}); err == nil {
				won.Add(1)
			} else if !errors.Is(err, ErrChallengeExpired) {
				t.Error(err)
			}
		}()
	}
	wg.Wait()
	if won.Load() != 1 {
		t.Fatalf("%d consumers got the challenge", won.Load())
	}
}

func TestChallengeExpiryWorker(t *testing.T) {
	pool := testutil.DB(t)
	ctx := context.Background()
	if _, err := NewChallenges(nil).Insert(ctx, pool, NewChallengeRow{Purpose: "x", Identifier: "i", Challenge: "c", TTL: -time.Second}); err != nil {
		t.Fatal(err)
	}
	worker := NewChallengeExpiryWorker(pool, func(err error) { t.Error(err) })
	worker.Start()
	defer worker.Stop()
	deadline := time.Now().Add(5 * time.Second)
	for {
		var n int
		if err := pool.QueryRow(ctx, `select count(*) from auth_challenge`).Scan(&n); err != nil {
			t.Fatal(err)
		}
		if n == 0 {
			return
		}
		if time.Now().After(deadline) {
			t.Fatal("worker did not delete the expired challenge")
		}
		time.Sleep(20 * time.Millisecond)
	}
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
		return nil, err
	}
	return firstChallenge(rows)
}
