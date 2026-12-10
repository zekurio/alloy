package clipops_test

import (
	"context"
	"strings"
	"testing"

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
		Uploads: clipopstest.NewUploads(pool, st, e.hub, e.media, log), Webhooks: &clipopstest.Webhooks{}, Log: log,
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
