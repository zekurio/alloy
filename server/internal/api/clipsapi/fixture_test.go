package clipsapi_test

import (
	"context"
	"net/http"
	"sync/atomic"
	"testing"
	"time"

	"github.com/jackc/pgx/v5"
	"github.com/jackc/pgx/v5/pgxpool"

	"github.com/zekurio/alloy/server/internal/api/clipsapi"
	"github.com/zekurio/alloy/server/internal/auth"
	"github.com/zekurio/alloy/server/internal/clipops"
	"github.com/zekurio/alloy/server/internal/clipops/clipopstest"
	"github.com/zekurio/alloy/server/internal/clips"
	"github.com/zekurio/alloy/server/internal/games"
	"github.com/zekurio/alloy/server/internal/httpx"
	"github.com/zekurio/alloy/server/internal/logx"
	"github.com/zekurio/alloy/server/internal/spectest"
	"github.com/zekurio/alloy/server/internal/storage"
	"github.com/zekurio/alloy/server/internal/testutil"
)

// statementCounter counts every statement any connection of the pool runs,
// BEGIN and COMMIT included.
type statementCounter struct{ n atomic.Int64 }

func (c *statementCounter) TraceQueryStart(ctx context.Context, _ *pgx.Conn, _ pgx.TraceQueryStartData) context.Context {
	c.n.Add(1)
	return ctx
}

func (c *statementCounter) TraceQueryEnd(context.Context, *pgx.Conn, pgx.TraceQueryEndData) {}

type fixture struct {
	t        *testing.T
	pool     *pgxpool.Pool
	stmts    *statementCounter
	storage  *storage.Storage
	hub      *clips.Hub
	media    *clipopstest.Media
	hooks    *clipopstest.Webhooks
	ops      *clipops.Service
	sessions *auth.Sessions
	shutdown chan struct{}
	client   *testutil.Client
	// handler is the full stack f.client talks to, for tests that need
	// their own server.
	handler http.Handler
}

func newFixture(t *testing.T) *fixture { return newFixtureWith(t, 0) }

// newFixtureWith serves the package's routes behind the same middleware
// stack as the real server, so flushing and headers are tested through the
// wrapping writers.
func newFixtureWith(t *testing.T, heartbeat time.Duration) *fixture {
	t.Helper()
	return newFixtureOpts(t, fixtureOptions{heartbeat: heartbeat})
}

// fixtureOptions override the server's intervals and limits.
type fixtureOptions struct {
	heartbeat  time.Duration
	maxStreams int
	// timeouts replace httpx.DefaultTimeouts when set.
	timeouts *httpx.Timeouts
}

func newFixtureOpts(t *testing.T, opts fixtureOptions) *fixture {
	t.Helper()
	url := testutil.DatabaseURL(t)
	cfg, err := pgxpool.ParseConfig(url)
	if err != nil {
		t.Fatal(err)
	}
	cfg.ConnConfig.RuntimeParams["timezone"] = "UTC"
	stmts := &statementCounter{}
	cfg.ConnConfig.Tracer = stmts
	pool, err := pgxpool.NewWithConfig(context.Background(), cfg)
	if err != nil {
		t.Fatal(err)
	}
	t.Cleanup(pool.Close)

	log := logx.Discard()
	st, err := storage.New(testutil.Env(t, url, nil).Storage, pool, log)
	if err != nil {
		t.Fatal(err)
	}
	gameService := games.New(games.Options{Pool: pool, Logger: log})
	t.Cleanup(gameService.Close)
	f := &fixture{
		t:        t,
		pool:     pool,
		stmts:    stmts,
		storage:  st,
		hub:      clips.NewHub(pool, log),
		media:    &clipopstest.Media{},
		hooks:    &clipopstest.Webhooks{},
		sessions: testutil.Sessions(pool),
		shutdown: make(chan struct{}),
	}
	f.ops = clipops.New(clipops.Deps{
		Pool: pool, Storage: st, Games: gameService, Hub: f.hub,
		Media: f.media, Uploads: clipopstest.NewUploads(pool, st, f.hub, f.media, log), Webhooks: f.hooks, Log: log,
	})
	api := clipsapi.New(clipsapi.Deps{
		Pool: pool, Sessions: f.sessions, Clips: clips.NewStore(pool), Hub: f.hub, Ops: f.ops,
		Shutdown: f.shutdown, Heartbeat: opts.heartbeat, MaxStreams: opts.maxStreams, Log: log,
	})
	router := httpx.NewRouter("/api/v1")
	api.Register(router)

	var handler http.Handler = router
	handler = f.sessions.Attach(handler)
	handler = httpx.PrivateByDefault(handler)
	handler = httpx.CSRF(nil, handler)
	handler = httpx.SecureHeaders(handler)
	handler = httpx.CORS(nil, handler)
	timeouts := httpx.DefaultTimeouts
	if opts.timeouts != nil {
		timeouts = *opts.timeouts
	}
	handler = httpx.ObserveWithTimeouts(log, timeouts, handler)
	f.handler = handler
	f.client = testutil.Serve(t, handler)

	spectest.AssertRoutesInSpec(t, router.Routes())
	return f
}

// user creates an account and returns it with a client signed in as it.
func (f *fixture) user(opts testutil.UserOptions) (auth.User, *testutil.Client) {
	f.t.Helper()
	u := testutil.CreateUser(f.t, f.pool, opts)
	return u, f.client.As(testutil.SessionCookie(f.t, f.pool, u.ID))
}

// anon returns a client without cookies.
func (f *fixture) anon() *testutil.Client {
	return f.client.As(&http.Cookie{Name: "unrelated", Value: "1", Path: "/"})
}

func ptr[T any](v T) *T { return &v }

// clipSeed describes a clip row. Zero values give a ready, public video of
// 30 s with a committed source, published an hour ago.
type clipSeed struct {
	Author        string
	Title         string
	Privacy       string
	Status        string
	MediaKind     string
	NoSource      bool
	SourceKey     string
	DurationMs    *int32
	TrimStartMs   *int32
	TrimEndMs     *int32
	CutKey        *string
	ThumbKey      *string
	ThumbTimeMs   *int32
	FailureReason *string
	EncodeRun     bool
	EncodeRequest bool
	Unpublished   bool
	Dismissed     bool
}

func (f *fixture) clip(s clipSeed) string {
	f.t.Helper()
	if s.Title == "" {
		s.Title = "clip"
	}
	if s.Privacy == "" {
		s.Privacy = clips.PrivacyPublic
	}
	if s.Status == "" {
		s.Status = clips.StatusReady
	}
	if s.MediaKind == "" {
		s.MediaKind = clips.MediaVideo
	}
	if s.DurationMs == nil && s.MediaKind == clips.MediaVideo {
		s.DurationMs = ptr(int32(30000))
	}
	var id string
	err := f.pool.QueryRow(context.Background(), `
		insert into clip (author_id, title, privacy, status, media_kind, duration_ms, source_duration_ms,
			trim_start_ms, trim_end_ms, cut_key, thumb_key, thumb_time_ms, failure_reason,
			encode_run_id, encode_request_id, published_at, queue_dismissed_at)
		values ($1, $2, $3, $4, $5, $6, $6, $7, $8, $9, $10, $11, $12,
			case when $13 then gen_random_uuid() end, case when $14 then gen_random_uuid() end,
			case when $15 then null else date_trunc('milliseconds', now() - interval '1 hour') end,
			case when $16 then now() end)
		returning id`,
		s.Author, s.Title, s.Privacy, s.Status, s.MediaKind, s.DurationMs,
		s.TrimStartMs, s.TrimEndMs, s.CutKey, s.ThumbKey, s.ThumbTimeMs, s.FailureReason,
		s.EncodeRun, s.EncodeRequest, s.Unpublished, s.Dismissed,
	).Scan(&id)
	if err != nil {
		f.t.Fatalf("insert clip: %v", err)
	}
	if !s.NoSource {
		key := s.SourceKey
		if key == "" {
			key = storage.ClipAssetDir(id) + "/source.mp4"
		}
		f.exec(`update clip set source_key = $2, source_content_type = $3, source_size_bytes = 1234 where id = $1`,
			id, key, sourceContentType(s.MediaKind))
	}
	return id
}

func sourceContentType(kind string) string {
	if kind == clips.MediaImage {
		return "image/png"
	}
	return "video/mp4"
}

func (f *fixture) exec(sql string, args ...any) {
	f.t.Helper()
	if _, err := f.pool.Exec(context.Background(), sql, args...); err != nil {
		f.t.Fatalf("%s: %v", sql, err)
	}
}

func (f *fixture) rendition(clipID, name string, og bool) string {
	f.t.Helper()
	key := storage.ClipAssetDir(clipID) + "/" + name + ".mp4"
	f.exec(`insert into clip_rendition (clip_id, name, is_og, height, width, fps, storage_key, codecs, size_bytes)
		values ($1, $2, $3, 720, 1280, 60, $4, 'avc1.64001f', 100)`, clipID, name, og, key)
	return key
}

func (f *fixture) game(name, slug string) string {
	f.t.Helper()
	var id string
	err := f.pool.QueryRow(context.Background(),
		`insert into game (source, name, slug) values ('custom', $1, $2) returning id`, name, slug).Scan(&id)
	if err != nil {
		f.t.Fatalf("insert game: %v", err)
	}
	return id
}

// queryValue scans one value.
func queryValue[T any](f *fixture, sql string, args ...any) T {
	f.t.Helper()
	var v T
	if err := f.pool.QueryRow(context.Background(), sql, args...).Scan(&v); err != nil {
		f.t.Fatalf("%s: %v", sql, err)
	}
	return v
}

// statements runs fn and returns how many statements it sent.
func (f *fixture) statements(fn func()) int64 {
	before := f.stmts.n.Load()
	fn()
	return f.stmts.n.Load() - before
}

// nextEvent waits for one hub event.
func nextEvent(t *testing.T, sub *clips.Subscription) clips.QueueEvent {
	t.Helper()
	select {
	case e, ok := <-sub.Events():
		if !ok {
			t.Fatal("subscription closed")
		}
		return e
	case <-time.After(2 * time.Second):
		t.Fatal("no queue event")
	}
	return nil
}
