package mediaapi

import (
	"bytes"
	"context"
	"log/slog"
	"net/http"
	"os"
	"path/filepath"
	"strings"
	"sync"
	"sync/atomic"
	"testing"
	"time"

	"github.com/jackc/pgx/v5"
	"github.com/jackc/pgx/v5/pgconn"
	"github.com/jackc/pgx/v5/pgxpool"

	"github.com/zekurio/alloy/server/internal/auth"
	"github.com/zekurio/alloy/server/internal/clips"
	"github.com/zekurio/alloy/server/internal/config"
	"github.com/zekurio/alloy/server/internal/db"
	"github.com/zekurio/alloy/server/internal/httpx"
	"github.com/zekurio/alloy/server/internal/logx"
	"github.com/zekurio/alloy/server/internal/spectest"
	"github.com/zekurio/alloy/server/internal/storage"
	"github.com/zekurio/alloy/server/internal/testutil"
)

const publicURL = "https://alloy.example"

// countingQuerier counts the SQL statements the clip store sends.
type countingQuerier struct {
	q     db.Querier
	count atomic.Int64
}

func (c *countingQuerier) Exec(ctx context.Context, sql string, args ...any) (pgconn.CommandTag, error) {
	c.count.Add(1)
	return c.q.Exec(ctx, sql, args...)
}

func (c *countingQuerier) Query(ctx context.Context, sql string, args ...any) (pgx.Rows, error) {
	c.count.Add(1)
	return c.q.Query(ctx, sql, args...)
}

func (c *countingQuerier) QueryRow(ctx context.Context, sql string, args ...any) pgx.Row {
	c.count.Add(1)
	return c.q.QueryRow(ctx, sql, args...)
}

// syncBuffer collects log output from concurrent handlers.
type syncBuffer struct {
	mu  sync.Mutex
	buf bytes.Buffer
}

func (b *syncBuffer) Write(p []byte) (int, error) {
	b.mu.Lock()
	defer b.mu.Unlock()
	return b.buf.Write(p)
}

func (b *syncBuffer) String() string {
	b.mu.Lock()
	defer b.mu.Unlock()
	return b.buf.String()
}

type fixture struct {
	t       testing.TB
	pool    *pgxpool.Pool
	queries *countingQuerier
	storage *storage.Storage
	router  *httpx.Router
	logs    *syncBuffer
	anon    *testutil.Client

	author, other, admin, disabled auth.User
	asAuthor, asOther, asAdmin     *testutil.Client
	asDisabled                     *testutil.Client
}

// newFixture builds the media routes behind the same middleware the server
// uses, with "require sign-in to browse" set to gated.
func newFixture(t testing.TB, gated bool) *fixture {
	t.Helper()
	pool := testutil.DB(t)
	dir := t.TempDir()
	mustStore := func(name string) *storage.Store {
		s, err := storage.NewStore(filepath.Join(dir, name))
		if err != nil {
			t.Fatal(err)
		}
		return s
	}
	st := &storage.Storage{Clips: mustStore("clips"), Thumbnails: mustStore("thumbnails"), Assets: mustStore("assets")}

	browse := "0"
	if gated {
		browse = "1"
	}
	e := testutil.Env(t, "postgres://unused/db", map[string]string{"ALLOY_REQUIRE_AUTH_TO_BROWSE": browse})
	cfg, err := config.Load(context.Background(), pool, e, logx.Discard())
	if err != nil {
		t.Fatal(err)
	}
	if cfg.RequireAuthToBrowse() != gated {
		t.Fatalf("RequireAuthToBrowse = %v", cfg.RequireAuthToBrowse())
	}

	queries := &countingQuerier{q: pool}
	sessions := testutil.Sessions(pool)
	api := New(Deps{
		Clips:           clips.NewStore(queries),
		Storage:         st,
		Sessions:        sessions,
		Config:          cfg,
		PublicServerURL: publicURL,
	})
	router := httpx.NewRouter("/api/v1")
	api.Register(router)
	spectest.AssertRoutesInSpec(t, router.Routes())

	logs := &syncBuffer{}
	var handler http.Handler = router
	handler = sessions.Attach(handler)
	handler = httpx.PrivateByDefault(handler)
	handler = httpx.SecureHeaders(handler)
	handler = httpx.ObserveWithTimeouts(slog.New(slog.NewTextHandler(logs, nil)), httpx.DefaultTimeouts, handler)

	f := &fixture{t: t, pool: pool, queries: queries, storage: st, router: router, logs: logs}
	f.anon = testutil.Serve(t, handler)
	f.author = testutil.CreateUser(t, pool, testutil.UserOptions{Username: "ann"})
	f.other = testutil.CreateUser(t, pool, testutil.UserOptions{})
	f.admin = testutil.CreateUser(t, pool, testutil.UserOptions{Role: "admin"})
	f.disabled = testutil.CreateUser(t, pool, testutil.UserOptions{Status: "disabled"})
	f.asAuthor = f.anon.As(testutil.SessionCookie(t, pool, f.author.ID))
	f.asOther = f.anon.As(testutil.SessionCookie(t, pool, f.other.ID))
	f.asAdmin = f.anon.As(testutil.SessionCookie(t, pool, f.admin.ID))
	f.asDisabled = f.anon.As(testutil.SessionCookie(t, pool, f.disabled.ID))
	return f
}

// clipRow describes a clip to insert. Zero values give a ready, public video
// by f.author with a source file.
type clipRow struct {
	Author     string
	Title      string
	Privacy    string
	Status     string
	MediaKind  string
	NoSource   bool
	SourceType string
	Cut        bool
	Waveform   bool
	Thumb      bool
}

type seeded struct {
	ID          string
	SourceKey   string
	CutKey      string
	WaveformKey string
	ThumbKey    string
}

func (f *fixture) clip(c clipRow) seeded {
	f.t.Helper()
	if c.Author == "" {
		c.Author = f.author.ID
	}
	if c.Title == "" {
		c.Title = "clip"
	}
	if c.Privacy == "" {
		c.Privacy = clips.PrivacyPublic
	}
	if c.Status == "" {
		c.Status = clips.StatusReady
	}
	if c.MediaKind == "" {
		c.MediaKind = clips.MediaVideo
	}
	if c.SourceType == "" {
		c.SourceType = "video/mp4"
	}
	var id string
	if err := f.pool.QueryRow(context.Background(), `select gen_random_uuid()::text`).Scan(&id); err != nil {
		f.t.Fatal(err)
	}
	dir := storage.ClipAssetDir(id)
	s := seeded{ID: id}
	var sourceKey, sourceType, cutKey, waveformKey, thumbKey *string
	if !c.NoSource {
		s.SourceKey = dir + "/source.mp4"
		sourceKey, sourceType = &s.SourceKey, &c.SourceType
	}
	if c.Cut {
		s.CutKey = dir + "/cut-run1.mp4"
		cutKey = &s.CutKey
	}
	if c.Waveform {
		s.WaveformKey = dir + "/waveform-run1.m4a"
		waveformKey = &s.WaveformKey
	}
	if c.Thumb {
		s.ThumbKey = dir + "/thumb-run1.jpg"
		thumbKey = &s.ThumbKey
	}
	_, err := f.pool.Exec(context.Background(), `
		insert into clip (id, author_id, title, privacy, status, media_kind, source_key,
			source_content_type, cut_key, cut_codecs, waveform_key, thumb_key, published_at)
		values ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, now())`,
		id, c.Author, c.Title, c.Privacy, c.Status, c.MediaKind, sourceKey, sourceType,
		cutKey, cutCodecs(cutKey), waveformKey, thumbKey)
	if err != nil {
		f.t.Fatalf("insert clip: %v", err)
	}
	return s
}

func cutCodecs(cutKey *string) *string {
	if cutKey == nil {
		return nil
	}
	codecs := "avc1.640028,mp4a.40.2"
	return &codecs
}

func (f *fixture) rendition(clipID, name string, og bool) string {
	f.t.Helper()
	key := storage.ClipAssetDir(clipID) + "/rendition-" + name + "-run1.mp4"
	_, err := f.pool.Exec(context.Background(), `
		insert into clip_rendition (clip_id, name, is_og, height, width, fps, storage_key, codecs, size_bytes)
		values ($1, $2, $3, 720, 1280, 30, $4, 'avc1.64001f', 100)`, clipID, name, og, key)
	if err != nil {
		f.t.Fatalf("insert rendition: %v", err)
	}
	return key
}

// put writes an object into a store.
func (f *fixture) put(store *storage.Store, key string, body []byte) {
	f.t.Helper()
	if _, err := store.Put(key, bytes.NewReader(body)); err != nil {
		f.t.Fatalf("put %s: %v", key, err)
	}
}

// pattern is deterministic content whose every window differs, so a wrong
// range offset cannot pass by accident.
func pattern(n int) []byte {
	out := make([]byte, n)
	for i := range out {
		out[i] = byte(i*7 + i/251)
	}
	return out
}

// statements runs fn and returns how many SQL statements the clip store sent.
func (f *fixture) statements(fn func()) int64 {
	before := f.queries.count.Load()
	fn()
	return f.queries.count.Load() - before
}

// waitForAccessLog waits until the access log has a line for path, which
// Observe writes after the handler returned.
func (f *fixture) waitForAccessLog(path string, count int) string {
	f.t.Helper()
	deadline := time.Now().Add(5 * time.Second)
	for time.Now().Before(deadline) {
		if logs := f.logs.String(); strings.Count(logs, "path="+path+" ") >= count {
			return logs
		}
		time.Sleep(10 * time.Millisecond)
	}
	f.t.Fatalf("no access log for %s:\n%s", path, f.logs.String())
	return ""
}

func openFDs(t testing.TB) int {
	t.Helper()
	entries, err := os.ReadDir("/proc/self/fd")
	if err != nil {
		t.Skip("no /proc/self/fd")
	}
	return len(entries)
}
