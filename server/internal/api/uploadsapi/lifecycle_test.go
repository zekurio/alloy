package uploadsapi

import (
	"context"
	"net/http"
	"slices"
	"strings"
	"testing"
	"time"

	"github.com/zekurio/alloy/server/internal/spectest"
	"github.com/zekurio/alloy/server/internal/testutil"
)

type clipJSON struct {
	ID              string  `json:"id"`
	Status          string  `json:"status"`
	SourceSizeBytes *int64  `json:"sourceSizeBytes"`
	FailureReason   *string `json:"failureReason"`
	ThumbVersion    *string `json:"thumbVersion"`
	ThumbBlurHash   *string `json:"thumbBlurHash"`
	SourceVersion   *string `json:"sourceVersion"`
	SourceType      *string `json:"sourceContentType"`
	Width           *int32  `json:"width"`
	Height          *int32  `json:"height"`
}

func finalize(c *testutil.Client, id string) *testutil.Response {
	return c.Do("POST", "/api/v1/clips/"+id+"/finalize", nil)
}

func TestFinalizeClip(t *testing.T) {
	t.Parallel()
	f := setup(t)
	alice, c := f.user(testutil.UserOptions{})
	_, bob := f.user(testutil.UserOptions{})
	_, admin := f.user(testutil.UserOptions{Role: "admin"})

	check := func(res *testutil.Response, status int, code, message string) {
		t.Helper()
		spectest.Check(t, res.Expect(t, status), "finalizeClip")
		if code != "" && res.ErrorCode() != code {
			t.Fatalf("code = %s, want %s: %s", res.ErrorCode(), code, res.Body)
		}
		if message != "" && !strings.Contains(string(res.Body), message) {
			t.Fatalf("body = %s, want %q", res.Body, message)
		}
	}
	failedWith := func(id, reason string) {
		t.Helper()
		var status string
		var failure *string
		f.pool.QueryRow(context.Background(), `select status, failure_reason from clip where id = $1`, id).Scan(&status, &failure)
		if status != "failed" || failure == nil || *failure != reason {
			t.Fatalf("clip %s: %s %v, want failed %q", id, status, failure, reason)
		}
		if f.ticket(id) != nil {
			t.Fatalf("clip %s keeps its ticket", id)
		}
	}

	id := uploadSmall(t, c, []byte("video"))
	check(finalize(f.client, id), http.StatusUnauthorized, "", "")
	check(finalize(bob, id), http.StatusForbidden, "forbidden", "")
	// The author only; admins get 403 too.
	check(finalize(admin, id), http.StatusForbidden, "forbidden", "")
	check(finalize(c, "00000000-0000-4000-8000-000000000000"), http.StatusNotFound, "", "")

	res := check2(t, finalize(c, id), http.StatusOK)
	var clip clipJSON
	res.JSON(t, &clip)
	if clip.Status != "processing" || clip.SourceSizeBytes == nil || *clip.SourceSizeBytes != 5 {
		t.Fatalf("clip = %+v", clip)
	}
	requested, wakes := f.media.snapshot()
	if !slices.Contains(requested, id) || wakes == 0 {
		t.Fatalf("media requested %v, wakes %d", requested, wakes)
	}
	var cleanup *time.Time
	f.pool.QueryRow(context.Background(), `select upload_cleanup_at from clip where id = $1`, id).Scan(&cleanup)
	if cleanup != nil {
		t.Fatal("deadline survives finalize")
	}
	check(finalize(c, id), http.StatusConflict, "clip_state_conflict", "Clip is already processing")

	// 1. Cancelled ticket.
	cancelled := createOK(t, c, videoBody(3))
	c.Do("DELETE", "/api/v1/clips/"+cancelled+"/upload", nil).Expect(t, http.StatusNoContent)
	check(finalize(c, cancelled), http.StatusBadRequest, "bad_request", "Upload ticket missing")
	failedWith(cancelled, "Upload ticket missing")

	// 2. Never completed.
	missing := createOK(t, c, videoBody(3))
	check(finalize(c, missing), http.StatusBadRequest, "bad_request", "Upload bytes are missing")
	failedWith(missing, "Upload bytes are missing")

	// 3. Exact bytes with the ticket unused: finalize adopts them.
	crashed := createOK(t, c, videoBody(3))
	if _, err := f.storage.Clips.Put(f.ticket(crashed).StorageKey, strings.NewReader("abc")); err != nil {
		t.Fatal(err)
	}
	check2(t, finalize(c, crashed), http.StatusOK)
	if f.clipStatus(crashed) != "processing" {
		t.Fatal("recovered clip not processing")
	}

	// 4. A completed ticket past the deadline complete extended.
	late := uploadSmall(t, c, []byte("abc"))
	f.exec(`update clip set upload_cleanup_at = now() - interval '1 second' where id = $1`, late)
	check(finalize(c, late), http.StatusGone, "gone", "Upload ticket expired")
	failedWith(late, "Upload ticket expired")

	// 5. A quota lowered during the upload.
	over := uploadSmall(t, c, []byte("abcdef"))
	f.setQuota(alice.ID, 3)
	check(finalize(c, over), http.StatusRequestEntityTooLarge, "storage_quota_exceeded", "")
	failedWith(over, "Storage quota exceeded")
	f.exec(`update "user" set storage_quota_bytes = null where id = $1`, alice.ID)

	// 6. Staged size differs from the clip's declared size. Only reachable
	// through crash recovery: a used ticket must match the declared size.
	stage := func() string {
		id := createOK(t, c, videoBody(3))
		if _, err := f.storage.Clips.Put(f.ticket(id).StorageKey, strings.NewReader("abc")); err != nil {
			t.Fatal(err)
		}
		return id
	}
	resized := stage()
	f.exec(`update clip set source_size_bytes = 4 where id = $1`, resized)
	check(finalize(c, resized), http.StatusBadRequest, "bad_request", "")
	failedWith(resized, "Upload size did not match declared size")

	// 7. Staged type differs from the clip's declared type.
	retyped := stage()
	f.exec(`update clip set source_content_type = 'image/png' where id = $1`, retyped)
	check(finalize(c, retyped), http.StatusBadRequest, "bad_request", "")
	failedWith(retyped, "Upload content type did not match declared type")
}

func check2(t *testing.T, res *testutil.Response, status int) *testutil.Response {
	t.Helper()
	return spectest.Check(t, res.Expect(t, status), "finalizeClip")
}

func TestFailClipUpload(t *testing.T) {
	t.Parallel()
	f := setup(t)
	alice, c := f.user(testutil.UserOptions{})
	_, bob := f.user(testutil.UserOptions{})
	_, admin := f.user(testutil.UserOptions{Role: "admin"})
	fail := func(client *testutil.Client, id string) *testutil.Response {
		return client.Do("POST", "/api/v1/clips/"+id+"/fail", nil)
	}

	data := []byte("abcdef")
	id := createOK(t, c, videoBody(int64(len(data))))
	putPart(c, id, 1, data).Expect(t, http.StatusNoContent)
	spectest.Check(t, fail(f.client, id).Expect(t, http.StatusUnauthorized), "failClipUpload")
	spectest.Check(t, fail(bob, id).Expect(t, http.StatusForbidden), "failClipUpload")
	spectest.Check(t, fail(admin, id).Expect(t, http.StatusForbidden), "failClipUpload")
	spectest.Check(t, fail(c, "00000000-0000-4000-8000-000000000000").Expect(t, http.StatusNotFound), "failClipUpload")
	spectest.Check(t, fail(c, id).Expect(t, http.StatusNoContent), "failClipUpload")
	var status, reason string
	var progress int
	f.pool.QueryRow(context.Background(), `select status, failure_reason, encode_progress from clip where id = $1`, id).Scan(&status, &reason, &progress)
	if status != "failed" || reason != "Upload failed" || progress != 0 || f.ticket(id) != nil {
		t.Fatalf("clip = %s %q %d", status, reason, progress)
	}
	// The reservation is released.
	f.setQuota(alice.ID, int64(len(data)))
	createOK(t, c, videoBody(int64(len(data))))
	f.waitDeletions()
	if files := filesUnder(t, f.storage.Clips.Root(), "uploads/"+id); len(files) != 0 {
		t.Fatalf("staged files left: %v", files)
	}

	res := fail(c, id)
	spectest.Check(t, res.Expect(t, http.StatusConflict), "failClipUpload")
	if res.ErrorCode() != "clip_state_conflict" {
		t.Fatalf("code = %s", res.ErrorCode())
	}

	// A processing clip can be failed too.
	f.exec(`update "user" set storage_quota_bytes = null where id = $1`, alice.ID)
	processing := uploadSmall(t, c, []byte("xyz"))
	finalize(c, processing).Expect(t, http.StatusOK)
	spectest.Check(t, fail(c, processing).Expect(t, http.StatusNoContent), "failClipUpload")
	if f.clipStatus(processing) != "failed" {
		t.Fatal("processing clip not failed")
	}
}

func TestExpiryWorker(t *testing.T) {
	t.Parallel()
	f := setup(t)
	ctx := context.Background()
	_, c := f.user(testutil.UserOptions{})

	// An abandoned upload with a staged part.
	abandoned := createOK(t, c, videoBody(10))
	putPart(c, abandoned, 1, []byte("0123456789")).Expect(t, http.StatusNoContent)
	// A completed object whose ticket never got marked used (a crash
	// between storage and the database): the worker adopts it.
	adopted := createOK(t, c, videoBody(3))
	if _, err := f.storage.Clips.Put(f.ticket(adopted).StorageKey, strings.NewReader("abc")); err != nil {
		t.Fatal(err)
	}
	// One that is not due yet.
	alive := createOK(t, c, videoBody(3))

	f.exec(`update clip set upload_cleanup_at = now() - interval '1 second' where id = any($1::uuid[])`, []string{abandoned, adopted})
	f.uploads.Start()
	f.uploads.WakeExpiry()

	deadline := time.Now().Add(15 * time.Second)
	for f.clipStatus(abandoned) != "" || f.ticket(adopted).UsedAt == nil {
		if time.Now().After(deadline) {
			t.Fatalf("worker did not clean: abandoned %q, adopted used %v", f.clipStatus(abandoned), f.ticket(adopted).UsedAt)
		}
		time.Sleep(20 * time.Millisecond)
	}
	var cleanup time.Time
	f.pool.QueryRow(ctx, `select upload_cleanup_at from clip where id = $1`, adopted).Scan(&cleanup)
	if !cleanup.After(time.Now()) || f.clipStatus(adopted) != "pending" {
		t.Fatalf("adopted clip: %s deadline %v", f.clipStatus(adopted), cleanup)
	}
	if f.clipStatus(alive) != "pending" || f.ticket(alive) == nil {
		t.Fatal("a live upload was cleaned")
	}
	if f.ticket(abandoned) != nil {
		t.Fatal("abandoned ticket survives")
	}
	f.waitDeletions()
	if files := filesUnder(t, f.storage.Clips.Root(), "uploads/"+abandoned); len(files) != 0 {
		t.Fatalf("abandoned files left: %v", files)
	}
	// The adopted clip finalizes normally.
	spectest.Check(t, finalize(c, adopted).Expect(t, http.StatusOK), "finalizeClip")
}
