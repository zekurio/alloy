package clipops_test

import (
	"context"
	"strings"
	"testing"
	"time"

	"github.com/jackc/pgx/v5/pgxpool"

	"github.com/zekurio/alloy/server/internal/auth"
	"github.com/zekurio/alloy/server/internal/clipops"
	"github.com/zekurio/alloy/server/internal/clipops/clipopstest"
	"github.com/zekurio/alloy/server/internal/clips"
	"github.com/zekurio/alloy/server/internal/httpx"
	"github.com/zekurio/alloy/server/internal/logx"
	"github.com/zekurio/alloy/server/internal/storage"
	"github.com/zekurio/alloy/server/internal/testutil"
)

type env struct {
	pool  *pgxpool.Pool
	ops   *clipops.Service
	hub   *clips.Hub
	media *clipopstest.Media
}

func setup(t *testing.T) *env {
	t.Helper()
	url := testutil.DatabaseURL(t)
	pool := testutil.DB(t)
	log := logx.Discard()
	st, err := storage.New(testutil.Env(t, url, nil).Storage, pool, log)
	if err != nil {
		t.Fatal(err)
	}
	e := &env{pool: pool, hub: clips.NewHub(pool, log), media: &clipopstest.Media{}}
	e.ops = clipops.New(clipops.Deps{
		Pool: pool, Storage: st, Hub: e.hub, Media: e.media,
		Uploads: &clipopstest.Uploads{}, Webhooks: &clipopstest.Webhooks{}, Log: log,
	})
	return e
}

func (e *env) clip(t *testing.T, author, status, privacy string) string {
	t.Helper()
	var id string
	err := e.pool.QueryRow(context.Background(), `
		insert into clip (author_id, title, status, privacy, source_key, source_content_type)
		values ($1, 'c', $2, $3, 'x/source.mp4', 'video/mp4') returning id`, author, status, privacy).Scan(&id)
	if err != nil {
		t.Fatal(err)
	}
	return id
}

func (e *env) exists(t *testing.T, id string) bool {
	t.Helper()
	var ok bool
	if err := e.pool.QueryRow(context.Background(), `select exists (select 1 from clip where id = $1)`, id).Scan(&ok); err != nil {
		t.Fatal(err)
	}
	return ok
}

func TestDeleteClipOptions(t *testing.T) {
	e := setup(t)
	ctx := context.Background()
	author := testutil.CreateUser(t, e.pool, testutil.UserOptions{})

	// Scheduled cleanup re-checks status after the lock.
	ready := e.clip(t, author.ID, clips.StatusReady, clips.PrivacyPublic)
	if ok, err := e.ops.DeleteClip(ctx, ready, clipops.DeleteOptions{ExpectedStatus: clips.StatusPending}); err != nil || ok || !e.exists(t, ready) {
		t.Fatalf("status mismatch deleted: ok=%v err=%v", ok, err)
	}

	// ...and that the upload deadline it selected is still the one, and due.
	pending := e.clip(t, author.ID, clips.StatusPending, clips.PrivacyPublic)
	var deadline time.Time
	if err := e.pool.QueryRow(ctx, `update clip set upload_cleanup_at = now() - interval '1 minute'
		where id = $1 returning upload_cleanup_at`, pending).Scan(&deadline); err != nil {
		t.Fatal(err)
	}
	other := deadline.Add(time.Second)
	opts := clipops.DeleteOptions{ExpectedStatus: clips.StatusPending, ExpectedUploadCleanupAt: &other, OwnershipStopped: true}
	if ok, _ := e.ops.DeleteClip(ctx, pending, opts); ok || !e.exists(t, pending) {
		t.Fatal("deleted with a moved deadline")
	}
	future := time.Now().Add(time.Hour)
	if _, err := e.pool.Exec(ctx, `update clip set upload_cleanup_at = $2 where id = $1`, pending, future); err != nil {
		t.Fatal(err)
	}
	opts.ExpectedUploadCleanupAt = &future
	if ok, _ := e.ops.DeleteClip(ctx, pending, opts); ok || !e.exists(t, pending) {
		t.Fatal("deleted before the deadline was due")
	}
	if _, err := e.pool.Exec(ctx, `update clip set upload_cleanup_at = $2 where id = $1`, pending, deadline); err != nil {
		t.Fatal(err)
	}
	opts.ExpectedUploadCleanupAt = &deadline
	if ok, err := e.ops.DeleteClip(ctx, pending, opts); err != nil || !ok || e.exists(t, pending) {
		t.Fatalf("due cleanup not deleted: ok=%v err=%v", ok, err)
	}
	// OwnershipStopped skips the gates.
	if _, _, stopped := e.media.Snapshot(); len(stopped) != 1 || stopped[0] != ready {
		t.Fatalf("media stopped for %v", stopped)
	}

	// A missing clip is not an error.
	if ok, err := e.ops.DeleteClip(ctx, ready, clipops.DeleteOptions{}); err != nil || !ok {
		t.Fatalf("delete: ok=%v err=%v", ok, err)
	}
	if ok, err := e.ops.DeleteClip(ctx, ready, clipops.DeleteOptions{}); err != nil || ok {
		t.Fatalf("second delete: ok=%v err=%v", ok, err)
	}
}

func TestResolveViewer(t *testing.T) {
	session := &auth.SessionData{User: auth.User{ID: "u1", Status: "disabled"}}
	if v := clipops.ResolveViewer(session, "ignored"); v.Key != "user:u1" || v.UserID == nil || *v.UserID != "u1" || v.CookieToSet != "" {
		t.Fatalf("session viewer = %+v", v)
	}
	const id = "0b5c1a52-8f6e-4d3c-9a1b-2c3d4e5f6a7b"
	if v := clipops.ResolveViewer(nil, id); v.Key != "anon:"+id || v.UserID != nil || v.CookieToSet != "" {
		t.Fatalf("cookie viewer = %+v", v)
	}
	for _, bad := range []string{"", strings.ToUpper(id), "nope", id + "0"} {
		v := clipops.ResolveViewer(nil, bad)
		if v.CookieToSet == "" || v.CookieToSet == bad || v.Key != "anon:"+v.CookieToSet || !httpx.IsUUID(v.CookieToSet) ||
			v.CookieToSet != strings.ToLower(v.CookieToSet) || v.CookieToSet[14] != '4' {
			t.Fatalf("fresh viewer for %q = %+v", bad, v)
		}
	}
}

// TestRecordViewMatchesEvaluate keeps the view statement's inline policy in
// step with clips.Evaluate under PolicyEngagement.
func TestRecordViewMatchesEvaluate(t *testing.T) {
	e := setup(t)
	ctx := context.Background()
	author := testutil.CreateUser(t, e.pool, testutil.UserOptions{})
	disabledAuthor := testutil.CreateUser(t, e.pool, testutil.UserOptions{Status: "disabled"})
	admin := testutil.CreateUser(t, e.pool, testutil.UserOptions{Role: "admin"})
	disabledAdmin := testutil.CreateUser(t, e.pool, testutil.UserOptions{Role: "admin", Status: "disabled"})
	stranger := testutil.CreateUser(t, e.pool, testutil.UserOptions{})

	viewers := map[string]*auth.User{
		"anonymous": nil, "author": &author, "disabled author": &disabledAuthor,
		"admin": &admin, "disabled admin": &disabledAdmin, "stranger": &stranger,
	}
	for _, owner := range []auth.User{author, disabledAuthor} {
		for _, status := range []string{clips.StatusPending, clips.StatusProcessing, clips.StatusReady, clips.StatusFailed} {
			for _, privacy := range []string{clips.PrivacyPublic, clips.PrivacyUnlisted, clips.PrivacyPrivate} {
				id := e.clip(t, owner.ID, status, privacy)
				for name, viewer := range viewers {
					_, policyErr := clips.Evaluate(clips.PolicyEngagement, viewer, clips.Subject{
						AuthorID: owner.ID, Privacy: privacy, Status: status, AuthorDisabled: owner.Status == "disabled",
					})
					var session *auth.SessionData
					if viewer != nil {
						session = &auth.SessionData{User: *viewer}
					}
					err := e.ops.RecordView(ctx, id, clipops.ResolveViewer(session, ""), viewer)
					if (err == nil) != (policyErr == nil) {
						t.Errorf("owner %s, %s %s, viewer %s: RecordView %v, Evaluate %v",
							owner.Status, status, privacy, name, err, policyErr)
					}
				}
			}
		}
	}
}

func TestRecordViewCountsOnce(t *testing.T) {
	e := setup(t)
	ctx := context.Background()
	author := testutil.CreateUser(t, e.pool, testutil.UserOptions{})
	id := e.clip(t, author.ID, clips.StatusReady, clips.PrivacyPublic)
	viewer := clipops.ResolveViewer(nil, "")
	for range 3 {
		if err := e.ops.RecordView(ctx, id, viewer, nil); err != nil {
			t.Fatal(err)
		}
	}
	var count, rows int
	if err := e.pool.QueryRow(ctx, `select view_count, (select count(*) from clip_view where clip_id = $1)
		from clip where id = $1`, id).Scan(&count, &rows); err != nil {
		t.Fatal(err)
	}
	if count != 1 || rows != 1 {
		t.Fatalf("view_count %d, clip_view rows %d", count, rows)
	}
}
