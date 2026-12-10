package storage

import (
	"context"
	"errors"
	"os"
	"strconv"
	"strings"
	"testing"
	"time"

	"github.com/jackc/pgx/v5"
	"github.com/jackc/pgx/v5/pgxpool"

	"github.com/zekurio/alloy/server/internal/db"
	"github.com/zekurio/alloy/server/internal/logx"
	"github.com/zekurio/alloy/server/internal/testutil"
	"github.com/zekurio/alloy/server/internal/work"
)

func newTestStorage(t *testing.T) (*Storage, *pgxpool.Pool) {
	t.Helper()
	pool := testutil.DB(t)
	e := testutil.Env(t, "postgres://unused/db", nil)
	s, err := New(e.Storage, pool, logx.Discard())
	if err != nil {
		t.Fatal(err)
	}
	return s, pool
}

type ledgerRow struct {
	abortUpload bool
	reason      string
	sourceType  string
	sourceID    *string
	nextAttempt time.Time
	attempts    int
	revision    int
	lastError   *string
}

func readLedger(t *testing.T, pool *pgxpool.Pool, namespace Namespace, key string) (ledgerRow, bool) {
	t.Helper()
	var row ledgerRow
	err := pool.QueryRow(context.Background(),
		`select abort_upload, reason, source_type, source_id, next_attempt_at, attempts, revision, last_error
		 from storage_deletion where namespace = $1 and storage_key = $2`,
		string(namespace), key,
	).Scan(&row.abortUpload, &row.reason, &row.sourceType, &row.sourceID, &row.nextAttempt,
		&row.attempts, &row.revision, &row.lastError)
	if db.IsNoRows(err) {
		return row, false
	}
	if err != nil {
		t.Fatal(err)
	}
	return row, true
}

func ledgerCount(t *testing.T, pool *pgxpool.Pool) int {
	t.Helper()
	var n int
	if err := pool.QueryRow(context.Background(), `select count(*) from storage_deletion`).Scan(&n); err != nil {
		t.Fatal(err)
	}
	return n
}

func TestEnqueueInsideTransaction(t *testing.T) {
	t.Parallel()
	_, pool := newTestStorage(t)
	ctx := context.Background()
	input := DeletionInput{Namespace: NamespaceClips, Key: "aa/bb/x/source.mp4", Reason: "clip deleted", Source: DeletionSource{Type: "clip"}}

	rollback := errors.New("rollback")
	err := db.Tx(ctx, pool, func(tx pgx.Tx) error {
		if _, err := EnqueueDeletion(ctx, tx, input); err != nil {
			return err
		}
		return rollback
	})
	if !errors.Is(err, rollback) {
		t.Fatal(err)
	}
	if _, ok := readLedger(t, pool, NamespaceClips, input.Key); ok {
		t.Fatal("rolled-back intent persisted")
	}

	err = db.Tx(ctx, pool, func(tx pgx.Tx) error {
		_, err := EnqueueDeletion(ctx, tx, input)
		return err
	})
	if err != nil {
		t.Fatal(err)
	}
	row, ok := readLedger(t, pool, NamespaceClips, input.Key)
	if !ok || row.reason != "clip deleted" || row.sourceID != nil || row.revision != 1 || row.attempts != 0 {
		t.Fatalf("committed intent = %+v, %v", row, ok)
	}
}

func TestEnqueueMergesIntents(t *testing.T) {
	t.Parallel()
	_, pool := newTestStorage(t)
	ctx := context.Background()
	key := "uploads/r/a/source.mp4"
	later := time.Now().Add(time.Hour).Truncate(time.Microsecond)

	if _, err := EnqueueDeletion(ctx, pool, StagedUploadDeletionIntent(key, "upload cancelled", DeletionSource{Type: "upload-ticket", ID: "t1"})); err != nil {
		t.Fatal(err)
	}
	first, _ := readLedger(t, pool, NamespaceClips, key)

	// A second producer: weaker abort, later deadline. The abort stays, the
	// earlier deadline stays, the labels are the newest.
	_, err := EnqueueDeletion(ctx, pool, DeletionInput{
		Namespace: NamespaceClips, Key: key, Reason: "  expired  ",
		Source: DeletionSource{Type: "upload-expiry"}, RunAt: later,
	})
	if err != nil {
		t.Fatal(err)
	}
	row, _ := readLedger(t, pool, NamespaceClips, key)
	if !row.abortUpload || row.reason != "expired" || row.sourceType != "upload-expiry" || row.sourceID != nil ||
		!row.nextAttempt.Equal(first.nextAttempt) || row.revision != 2 {
		t.Fatalf("merged = %+v (first %+v)", row, first)
	}

	// Duplicates within one batch merge the same way.
	err = EnqueueDeletions(ctx, pool, []DeletionInput{
		{Namespace: NamespaceAssets, Key: "k.webp", AbortUpload: true, Reason: "one", Source: DeletionSource{Type: "a"}, RunAt: later},
		{Namespace: NamespaceAssets, Key: "k.webp", Reason: "two", Source: DeletionSource{Type: "b"}, RunAt: later.Add(time.Hour)},
		{Namespace: NamespaceThumbnails, Key: "k.webp", Reason: "three", Source: DeletionSource{Type: "c"}},
	})
	if err != nil {
		t.Fatal(err)
	}
	row, _ = readLedger(t, pool, NamespaceAssets, "k.webp")
	if !row.abortUpload || row.reason != "two" || row.sourceType != "b" || !row.nextAttempt.Equal(later) {
		t.Fatalf("batch merge = %+v", row)
	}
	if _, ok := readLedger(t, pool, NamespaceThumbnails, "k.webp"); !ok {
		t.Fatal("other namespace not enqueued")
	}
}

func TestEnqueueValidation(t *testing.T) {
	t.Parallel()
	_, pool := newTestStorage(t)
	ctx := context.Background()
	valid := DeletionInput{Namespace: NamespaceClips, Key: "a/b", Reason: "r", Source: DeletionSource{Type: "t"}}
	for name, mutate := range map[string]func(*DeletionInput){
		"namespace": func(in *DeletionInput) { in.Namespace = "other" },
		"key":       func(in *DeletionInput) { in.Key = "a/../b" },
		"reason":    func(in *DeletionInput) { in.Reason = "   " },
		"long":      func(in *DeletionInput) { in.Reason = strings.Repeat("x", 501) },
		"type":      func(in *DeletionInput) { in.Source.Type = "" },
		"id":        func(in *DeletionInput) { in.Source.ID = " " },
	} {
		input := valid
		mutate(&input)
		if _, err := EnqueueDeletion(ctx, pool, input); !errors.Is(err, ErrInvalidDeletion) {
			t.Errorf("%s: %v", name, err)
		}
	}
	if n := ledgerCount(t, pool); n != 0 {
		t.Fatalf("%d rows after invalid input", n)
	}
}

func TestAdoptWritesCancelsReservations(t *testing.T) {
	t.Parallel()
	s, pool := newTestStorage(t)
	ctx := context.Background()
	writes := []ObjectRef{{NamespaceAssets, "01/23/x/avatar-1.webp"}, {NamespaceThumbnails, "01/23/x/thumb-1.jpg"}}
	before := time.Now()
	if err := s.ReserveWrites(ctx, writes, "attempt-1"); err != nil {
		t.Fatal(err)
	}
	row, ok := readLedger(t, pool, NamespaceAssets, writes[0].Key)
	if !ok || row.sourceType != SourcePrewrite || *row.sourceID != "attempt-1" || row.reason != "pending upload" ||
		row.nextAttempt.Before(before.Add(reservationDelay-time.Millisecond)) {
		t.Fatalf("reservation = %+v", row)
	}
	err := db.Tx(ctx, pool, func(tx pgx.Tx) error { return AdoptWrites(ctx, tx, writes[:1]) })
	if err != nil {
		t.Fatal(err)
	}
	if _, ok := readLedger(t, pool, NamespaceAssets, writes[0].Key); ok {
		t.Fatal("adopted reservation remains")
	}
	if _, ok := readLedger(t, pool, NamespaceThumbnails, writes[1].Key); !ok {
		t.Fatal("unrelated reservation cancelled")
	}
}

// ---- Deletion runs ----

func insertClip(t *testing.T, pool *pgxpool.Pool, authorID string, columns map[string]any) string {
	t.Helper()
	names, placeholders, args := []string{"author_id", "title"}, []string{"$1", "$2"}, []any{authorID, "clip"}
	for name, value := range columns {
		args = append(args, value)
		names = append(names, name)
		placeholders = append(placeholders, "$"+strconv.Itoa(len(args)))
	}
	var id string
	err := pool.QueryRow(context.Background(),
		`insert into clip (`+strings.Join(names, ", ")+`) values (`+strings.Join(placeholders, ", ")+`) returning id`,
		args...).Scan(&id)
	if err != nil {
		t.Fatal(err)
	}
	return id
}

func runOnce(t *testing.T, s *Storage) work.RunResult {
	t.Helper()
	result, err := s.Deletions.runOne(context.Background())
	if err != nil {
		t.Fatal(err)
	}
	return result
}

func putObject(t *testing.T, store *Store, key string) {
	t.Helper()
	if _, err := store.Put(key, strings.NewReader("bytes")); err != nil {
		t.Fatal(err)
	}
}

func exists(t *testing.T, store *Store, key string) bool {
	t.Helper()
	ok, err := store.Exists(key)
	if err != nil {
		t.Fatal(err)
	}
	return ok
}

func TestDeletionRemovesUnreferencedObject(t *testing.T) {
	t.Parallel()
	s, pool := newTestStorage(t)
	ctx := context.Background()
	thumb := ClipAssetDir(testClipID) + "/thumb-1.jpg"
	putObject(t, s.Thumbnails, thumb)
	for _, key := range ThumbnailVariantKeys(thumb) {
		putObject(t, s.Thumbnails, key)
	}
	upload := "uploads/r/a/source.mp4"
	if _, err := s.Clips.WriteUploadPart(upload, 1, 4, 8, strings.NewReader("aaaa")); err != nil {
		t.Fatal(err)
	}
	err := EnqueueDeletions(ctx, pool, []DeletionInput{
		{Namespace: NamespaceThumbnails, Key: thumb, Reason: "clip deleted", Source: DeletionSource{Type: "clip"}},
		StagedUploadDeletionIntent(upload, "upload cancelled", DeletionSource{Type: "upload-ticket"}),
	})
	if err != nil {
		t.Fatal(err)
	}

	if r := runOnce(t, s); !r.Worked {
		t.Fatalf("first run = %+v", r)
	}
	if r := runOnce(t, s); !r.Worked {
		t.Fatalf("second run = %+v", r)
	}
	if r := runOnce(t, s); r.Worked || !r.NextRunAt.IsZero() {
		t.Fatalf("empty ledger run = %+v", r)
	}
	if exists(t, s.Thumbnails, thumb) {
		t.Fatal("thumbnail survives")
	}
	for _, key := range ThumbnailVariantKeys(thumb) {
		if exists(t, s.Thumbnails, key) {
			t.Fatalf("variant %s survives", key)
		}
	}
	full, _ := s.Clips.Path(upload)
	if _, err := os.Stat(full + ".parts"); !os.IsNotExist(err) {
		t.Fatalf("upload parts survive: %v", err)
	}
	if n := ledgerCount(t, pool); n != 0 {
		t.Fatalf("%d ledger rows remain", n)
	}
}

func TestDeletionSkipsReferencedObject(t *testing.T) {
	t.Parallel()
	s, pool := newTestStorage(t)
	ctx := context.Background()
	user := testutil.CreateUser(t, pool, testutil.UserOptions{})
	key := "01/23/" + testClipID + "/source.mp4"
	putObject(t, s.Clips, key)
	if _, err := EnqueueDeletion(ctx, pool, DeletionInput{Namespace: NamespaceClips, Key: key, Reason: "r", Source: DeletionSource{Type: "t"}}); err != nil {
		t.Fatal(err)
	}
	// The key is referenced again (in another case) after the intent.
	insertClip(t, pool, user.ID, map[string]any{"source_key": strings.ToUpper(key)})

	before := time.Now()
	if r := runOnce(t, s); !r.Worked {
		t.Fatalf("run = %+v", r)
	}
	if !exists(t, s.Clips, key) {
		t.Fatal("referenced object deleted")
	}
	row, ok := readLedger(t, pool, NamespaceClips, key)
	if !ok || row.attempts != 0 || row.nextAttempt.Before(before.Add(LiveReferenceRecheck-time.Second)) ||
		row.nextAttempt.After(time.Now().Add(LiveReferenceRecheck)) {
		t.Fatalf("deferred row = %+v", row)
	}
	// Not due yet: the worker reports when it will be.
	if r := runOnce(t, s); r.Worked || !r.NextRunAt.Equal(row.nextAttempt) {
		t.Fatalf("early run = %+v, want next %v", r, row.nextAttempt)
	}
}

func TestDeletionWaitsForMediaRun(t *testing.T) {
	t.Parallel()
	s, pool := newTestStorage(t)
	ctx := context.Background()
	user := testutil.CreateUser(t, pool, testutil.UserOptions{})
	runID := "9a9a9a9a-0000-4000-8000-000000000001"
	clipID := insertClip(t, pool, user.ID, map[string]any{"encode_run_id": runID})
	key := ClipAssetDir(clipID) + "/720p.mp4"
	thumb := ClipAssetDir(clipID) + "/thumb-2.jpg"
	putObject(t, s.Clips, key)
	putObject(t, s.Thumbnails, thumb)

	for _, tc := range []struct {
		namespace Namespace
		key       string
		source    DeletionSource
		want      reference
	}{
		{NamespaceClips, key, DeletionSource{Type: "clip"}, referenceRun},
		{NamespaceClips, key, DeletionSource{Type: SourceMediaRun}, referenceRun},
		{NamespaceClips, key, DeletionSource{Type: SourceMediaRun, ID: runID}, referenceNone},
		{NamespaceThumbnails, thumb + ".w320.webp", DeletionSource{Type: "poster-request"}, referenceRun},
		{NamespaceThumbnails, thumb, DeletionSource{Type: SourceMediaRun, ID: runID}, referenceNone},
		{NamespaceClips, "uploads/r/a/source.mp4", DeletionSource{Type: "clip"}, referenceNone},
	} {
		got, err := checkReference(ctx, pool, tc.namespace, tc.key, tc.source)
		if err != nil || got != tc.want {
			t.Errorf("checkReference(%s, %s, %+v) = %v, %v; want %v", tc.namespace, tc.key, tc.source, got, err, tc.want)
		}
	}

	// A reservation waits for the run too, rather than being adopted.
	if _, err := EnqueueDeletion(ctx, pool, PrewriteDeletionIntent(NamespaceClips, key, "att", "")); err != nil {
		t.Fatal(err)
	}
	runOnce(t, s)
	if _, ok := readLedger(t, pool, NamespaceClips, key); !ok || !exists(t, s.Clips, key) {
		t.Fatal("reservation under an active run was settled")
	}
}

func TestPrewriteReservation(t *testing.T) {
	t.Parallel()
	s, pool := newTestStorage(t)
	ctx := context.Background()
	user := testutil.CreateUser(t, pool, testutil.UserOptions{})
	key, _ := VersionedAssetKey(user.ID, AssetAvatar, "aaaabbbbccccdddd1111222233334444")
	putObject(t, s.Assets, key)
	if _, err := EnqueueDeletion(ctx, pool, PrewriteAssetDeletionIntent(key, "att", "")); err != nil {
		t.Fatal(err)
	}

	// While the write is fenced the reservation is deferred, whatever the
	// database says.
	err := s.WithWriteActivity(NamespaceAssets, strings.ToUpper(key), func() error {
		if !s.WriteActive(NamespaceAssets, key) {
			t.Error("fence not visible")
		}
		runOnce(t, s)
		return nil
	})
	if err != nil {
		t.Fatal(err)
	}
	if s.WriteActive(NamespaceAssets, key) {
		t.Fatal("fence outlives the write")
	}
	if _, ok := readLedger(t, pool, NamespaceAssets, key); !ok || !exists(t, s.Assets, key) {
		t.Fatal("fenced reservation settled")
	}

	// A row now points at the object: the reservation is adopted, the
	// object kept.
	if _, err := pool.Exec(ctx, `update "user" set image = $2 where id = $1`, user.ID, UserAssetURL(key, time.Now())); err != nil {
		t.Fatal(err)
	}
	if _, err := pool.Exec(ctx, `update storage_deletion set next_attempt_at = now()`); err != nil {
		t.Fatal(err)
	}
	if r := runOnce(t, s); !r.Worked {
		t.Fatalf("run = %+v", r)
	}
	if _, ok := readLedger(t, pool, NamespaceAssets, key); ok {
		t.Fatal("adopted reservation remains")
	}
	if !exists(t, s.Assets, key) {
		t.Fatal("adopted object deleted")
	}

	// An ordinary deletion of the same key is referenced and deferred.
	if _, err := EnqueueDeletion(ctx, pool, DeletionInput{Namespace: NamespaceAssets, Key: key, Reason: "x", Source: DeletionSource{Type: "user-asset"}}); err != nil {
		t.Fatal(err)
	}
	runOnce(t, s)
	if row, ok := readLedger(t, pool, NamespaceAssets, key); !ok || row.nextAttempt.Before(time.Now().Add(time.Minute)) {
		t.Fatalf("referenced asset row = %+v, %v", row, ok)
	}
}

func TestDeletionBackoffAfterFailure(t *testing.T) {
	t.Parallel()
	s, pool := newTestStorage(t)
	ctx := context.Background()
	key := "aa/bb/x/stuck.mp4"
	// A non-empty directory where the object should be makes the delete
	// fail every time.
	putObject(t, s.Clips, key+"/inner")
	if _, err := EnqueueDeletion(ctx, pool, DeletionInput{Namespace: NamespaceClips, Key: key, Reason: "r", Source: DeletionSource{Type: "t"}}); err != nil {
		t.Fatal(err)
	}

	for attempt := 1; attempt <= 3; attempt++ {
		before := time.Now()
		if r := runOnce(t, s); !r.Worked {
			t.Fatalf("attempt %d: run = %+v", attempt, r)
		}
		row, ok := readLedger(t, pool, NamespaceClips, key)
		if !ok || row.attempts != attempt || row.lastError == nil || *row.lastError == "" {
			t.Fatalf("attempt %d: row = %+v", attempt, row)
		}
		wantDelay := RetryAt(attempt-1, time.Time{}).Sub(time.Time{})
		if row.nextAttempt.Before(before.Add(wantDelay-time.Millisecond)) || row.nextAttempt.After(time.Now().Add(wantDelay)) {
			t.Fatalf("attempt %d: next attempt %v not %v after %v", attempt, row.nextAttempt, wantDelay, before)
		}
		if _, err := pool.Exec(ctx, `update storage_deletion set next_attempt_at = now() - interval '1 second'`); err != nil {
			t.Fatal(err)
		}
	}

	// A failure recorded against a revision a producer has since replaced
	// is dropped: the new intent owns the row.
	var row pendingDeletion
	row, _, err := s.Deletions.selectNext(ctx)
	if err != nil {
		t.Fatal(err)
	}
	if _, err := EnqueueDeletion(ctx, pool, DeletionInput{Namespace: NamespaceClips, Key: key, Reason: "again", Source: DeletionSource{Type: "t"}}); err != nil {
		t.Fatal(err)
	}
	recorded, err := s.Deletions.recordFailure(ctx, row, "stale", time.Now())
	if err != nil || recorded {
		t.Fatalf("stale failure recorded = %v, %v", recorded, err)
	}
}
