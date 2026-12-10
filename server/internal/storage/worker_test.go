package storage

import (
	"context"
	"testing"
	"time"

	"github.com/jackc/pgx/v5"

	"github.com/zekurio/alloy/server/internal/db"
	"github.com/zekurio/alloy/server/internal/testutil"
)

func TestWorkerStartStop(t *testing.T) {
	t.Parallel()
	s, pool := newTestStorage(t)
	ctx := context.Background()

	// Stop before Start and a second Start are no-ops.
	s.Deletions.Stop()
	if err := s.Deletions.Start(ctx); err != nil {
		t.Fatal(err)
	}
	if err := s.Deletions.Start(ctx); err != nil {
		t.Fatal(err)
	}

	keys := []string{"aa/bb/x/a.mp4", "aa/bb/x/b.mp4", "aa/bb/y/c.mp4"}
	for _, key := range keys {
		putObject(t, s.Clips, key)
	}
	// Enqueued in a transaction, woken after the commit, the way producers
	// do it.
	err := db.Tx(ctx, pool, func(tx pgx.Tx) error {
		for _, key := range keys {
			if _, err := EnqueueDeletion(ctx, tx, DeletionInput{Namespace: NamespaceClips, Key: key, Reason: "r", Source: DeletionSource{Type: "t"}}); err != nil {
				return err
			}
		}
		return nil
	})
	if err != nil {
		t.Fatal(err)
	}
	s.Deletions.Wake()

	deadline := time.Now().Add(10 * time.Second)
	for ledgerCount(t, pool) > 0 {
		if time.Now().After(deadline) {
			t.Fatal("worker did not drain the ledger")
		}
		time.Sleep(10 * time.Millisecond)
	}
	for _, key := range keys {
		if exists(t, s.Clips, key) {
			t.Fatalf("%s survives", key)
		}
	}

	// Wakes racing a stop are harmless.
	done := make(chan struct{})
	go func() {
		defer close(done)
		for range 100 {
			s.Deletions.Wake()
		}
	}()
	s.Deletions.Stop()
	<-done
	s.Deletions.Stop()

	// A stopped worker leaves new work alone; a restart picks it up.
	putObject(t, s.Clips, "aa/bb/z/d.mp4")
	if err := s.EnqueueDeletions(ctx, []DeletionInput{{Namespace: NamespaceClips, Key: "aa/bb/z/d.mp4", Reason: "r", Source: DeletionSource{Type: "t"}}}); err != nil {
		t.Fatal(err)
	}
	time.Sleep(50 * time.Millisecond)
	if ledgerCount(t, pool) != 1 {
		t.Fatal("stopped worker ran")
	}
	if err := s.Deletions.Start(ctx); err != nil {
		t.Fatal(err)
	}
	defer s.Deletions.Stop()
	deadline = time.Now().Add(10 * time.Second)
	for ledgerCount(t, pool) > 0 {
		if time.Now().After(deadline) {
			t.Fatal("restarted worker did not recover the pending deletion")
		}
		time.Sleep(10 * time.Millisecond)
	}
}

func TestWorkerStartFailsWithoutLedger(t *testing.T) {
	t.Parallel()
	s, pool := newTestStorage(t)
	ctx := context.Background()
	if _, err := pool.Exec(ctx, `drop table storage_deletion`); err != nil {
		t.Fatal(err)
	}
	if err := s.Deletions.Start(ctx); err == nil {
		s.Deletions.Stop()
		t.Fatal("Start succeeded without the ledger table")
	}
	s.Deletions.Stop()
}

func TestQuota(t *testing.T) {
	t.Parallel()
	_, pool := newTestStorage(t)
	ctx := context.Background()
	alice := testutil.CreateUser(t, pool, testutil.UserOptions{})
	bob := testutil.CreateUser(t, pool, testutil.UserOptions{})
	carol := testutil.CreateUser(t, pool, testutil.UserOptions{})

	insertClip(t, pool, alice.ID, map[string]any{"source_size_bytes": int64(100), "status": "ready"})
	insertClip(t, pool, alice.ID, map[string]any{"source_size_bytes": int64(40), "status": "pending"})
	insertClip(t, pool, alice.ID, map[string]any{"source_size_bytes": int64(1000), "status": "failed"})
	// A failed clip that still owns its upload keeps counting.
	failedWithUpload := insertClip(t, pool, alice.ID, map[string]any{"source_size_bytes": int64(7), "status": "failed"})
	if _, err := pool.Exec(ctx,
		`insert into upload_ticket (owner_id, target_id, storage_key, content_type, expected_bytes, expires_at)
		 values ($1, $2, 'uploads/x/y/source.mp4', 'video/mp4', 7, now() + interval '1 hour')`,
		alice.ID, failedWithUpload); err != nil {
		t.Fatal(err)
	}
	insertClip(t, pool, bob.ID, map[string]any{"source_size_bytes": int64(5), "status": "processing"})
	insertClip(t, pool, bob.ID, map[string]any{"status": "pending"})

	used, err := SourceStorageUsedBytes(ctx, pool, alice.ID)
	if err != nil || used != 147 {
		t.Fatalf("alice used = %d, %v", used, err)
	}
	usage, err := SourceStorageUsedBytesByUserIDs(ctx, pool, []string{alice.ID, bob.ID, carol.ID})
	if err != nil || len(usage) != 2 || usage[alice.ID] != 147 || usage[bob.ID] != 5 {
		t.Fatalf("usage = %v, %v", usage, err)
	}
	if usage, err := SourceStorageUsedBytesByUserIDs(ctx, pool, nil); err != nil || len(usage) != 0 {
		t.Fatalf("empty usage = %v, %v", usage, err)
	}

	if _, err := pool.Exec(ctx, `update "user" set storage_quota_bytes = 150 where id = $1`, alice.ID); err != nil {
		t.Fatal(err)
	}
	err = db.Tx(ctx, pool, func(tx pgx.Tx) error {
		state, err := LockedQuotaState(ctx, tx, alice.ID)
		if err != nil {
			return err
		}
		if state.QuotaBytes == nil || *state.QuotaBytes != 150 || state.UsedBytes != 147 {
			t.Errorf("alice state = %+v", state)
		}
		if UploadWouldExceedQuota(*state.QuotaBytes, state.UsedBytes, 3, 0) {
			t.Error("3 bytes should fit")
		}
		if !UploadWouldExceedQuota(*state.QuotaBytes, state.UsedBytes, 4, 0) {
			t.Error("4 bytes should not fit")
		}
		// Replacing the 40-byte pending source frees its bytes.
		if UploadWouldExceedQuota(*state.QuotaBytes, state.UsedBytes, 43, 40) {
			t.Error("replacement within quota rejected")
		}

		// The row is locked: another transaction cannot take it now.
		if _, err := tx.Exec(ctx, `set local lock_timeout = '1ms'`); err != nil {
			return err
		}
		other, err := pool.Begin(ctx)
		if err != nil {
			return err
		}
		defer other.Rollback(ctx) //nolint:errcheck
		if _, err := other.Exec(ctx, `set local lock_timeout = '50ms'`); err != nil {
			return err
		}
		_, err = other.Exec(ctx, `select 1 from "user" where id = $1 for update`, alice.ID)
		if db.ErrorCode(err) != db.CodeLockNotAvailable {
			t.Errorf("concurrent lock = %v, want lock timeout", err)
		}
		return nil
	})
	if err != nil {
		t.Fatal(err)
	}

	state, err := LockedQuotaState(ctx, pool, bob.ID)
	if err != nil || state.QuotaBytes != nil || state.UsedBytes != 5 {
		t.Fatalf("bob state = %+v, %v", state, err)
	}
}
