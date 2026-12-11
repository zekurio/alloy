package meapi_test

import (
	"bytes"
	"context"
	"image"
	"image/color"
	"image/jpeg"
	"image/png"
	"net/http"
	"os/exec"
	"strings"
	"sync"
	"testing"
	"time"

	"github.com/jackc/pgx/v5/pgxpool"

	"github.com/zekurio/alloy/server/internal/accounts"
	"github.com/zekurio/alloy/server/internal/api/meapi"
	"github.com/zekurio/alloy/server/internal/auth"
	"github.com/zekurio/alloy/server/internal/config"
	"github.com/zekurio/alloy/server/internal/httpx"
	"github.com/zekurio/alloy/server/internal/identity"
	"github.com/zekurio/alloy/server/internal/logx"
	"github.com/zekurio/alloy/server/internal/media"
	"github.com/zekurio/alloy/server/internal/spectest"
	"github.com/zekurio/alloy/server/internal/storage"
	"github.com/zekurio/alloy/server/internal/testutil"
)

type fixture struct {
	t        *testing.T
	pool     *pgxpool.Pool
	config   *config.Store
	storage  *storage.Storage
	sessions *auth.Sessions
	identity *identity.Service
	accounts *accounts.Service
	clips    *fakeClips
	router   *httpx.Router
	anon     *testutil.Client
}

func newFixture(t *testing.T, envOverrides map[string]string) *fixture {
	t.Helper()
	ctx := context.Background()
	f := &fixture{t: t, pool: testutil.DB(t)}
	e := testutil.Env(t, "postgres://unused", envOverrides)
	var err error
	if f.config, err = config.Load(ctx, f.pool, e, logx.Discard()); err != nil {
		t.Fatalf("load config: %v", err)
	}
	if f.storage, err = storage.New(e.Storage, f.pool, logx.Discard()); err != nil {
		t.Fatalf("storage: %v", err)
	}
	tools := media.NewTools(e.Transcode)
	tools.Logger = logx.Discard()
	f.sessions = testutil.Sessions(f.pool)
	f.identity = identity.New(identity.Options{
		Pool:            f.pool,
		Settings:        f.config,
		Sessions:        f.sessions,
		Log:             logx.Discard(),
		PublicServerURL: "http://localhost:2552",
	})
	f.clips = &fakeClips{pool: f.pool}
	f.accounts = accounts.New(accounts.Options{
		Pool:     f.pool,
		Settings: f.config,
		Storage:  f.storage,
		Media:    tools,
		Identity: f.identity,
		Clips:    f.clips,
		TempDir:  t.TempDir(),
		Log:      logx.Discard(),
	})
	f.router = httpx.NewRouter("/api/v1")
	meapi.New(meapi.Deps{
		Sessions:   f.sessions,
		RateLimits: auth.NewRateLimits(f.sessions),
		Identity:   f.identity,
		Accounts:   f.accounts,
		Log:        logx.Discard(),
	}).Register(f.router)
	f.anon = testutil.Serve(t, f.sessions.Attach(f.router))
	spectest.AssertRoutesInSpec(t, f.router.Routes())
	return f
}

// user creates an account and a client signed in as it.
func (f *fixture) user(opts testutil.UserOptions) (auth.User, *testutil.Client) {
	f.t.Helper()
	user := testutil.CreateUser(f.t, f.pool, opts)
	return user, f.anon.As(testutil.SessionCookie(f.t, f.pool, user.ID))
}

func (f *fixture) exec(sql string, args ...any) {
	f.t.Helper()
	if _, err := f.pool.Exec(context.Background(), sql, args...); err != nil {
		f.t.Fatalf("%s: %v", sql, err)
	}
}

func (f *fixture) count(sql string, args ...any) int {
	f.t.Helper()
	var n int
	if err := f.pool.QueryRow(context.Background(), sql, args...).Scan(&n); err != nil {
		f.t.Fatalf("%s: %v", sql, err)
	}
	return n
}

// insertClip adds a clip row; sourceKey "" leaves it without a source.
func (f *fixture) insertClip(authorID, title, sourceKey, contentType string, size int64, createdAt time.Time) string {
	f.t.Helper()
	var id string
	var key, ct *string
	if sourceKey != "" {
		key, ct = &sourceKey, &contentType
	}
	err := f.pool.QueryRow(context.Background(),
		`insert into clip (author_id, title, source_key, source_content_type, source_size_bytes, status, created_at)
		 values ($1, $2, $3, $4, $5, 'ready', $6) returning id`,
		authorID, title, key, ct, size, createdAt,
	).Scan(&id)
	if err != nil {
		f.t.Fatalf("insert clip: %v", err)
	}
	return id
}

// pendingDeletion reports whether the ledger holds an intent for the object.
func (f *fixture) pendingDeletion(namespace storage.Namespace, key string) bool {
	f.t.Helper()
	return f.count(`select count(*) from storage_deletion where namespace = $1 and storage_key = $2`,
		string(namespace), key) == 1
}

// fakeClips stands in for the clip operations service: it deletes the row
// and queues its source the way a real clip delete does. With block set,
// every call first reports on entered and then waits for block to close.
type fakeClips struct {
	pool    *pgxpool.Pool
	mu      sync.Mutex
	deleted []string
	block   chan struct{}
	entered chan string
}

func (c *fakeClips) DeleteClipRowAndAssets(ctx context.Context, clipID string) (bool, error) {
	if c.block != nil {
		c.entered <- clipID
		<-c.block
	}
	c.mu.Lock()
	c.deleted = append(c.deleted, clipID)
	c.mu.Unlock()
	var sourceKey *string
	err := c.pool.QueryRow(ctx, `delete from clip where id = $1 returning source_key`, clipID).Scan(&sourceKey)
	if err != nil {
		return false, nil
	}
	intents := storage.ClipDeletionIntents(storage.ClipDeletionSnapshot{ClipID: clipID, SourceKey: deref(sourceKey)})
	return true, storage.EnqueueDeletions(ctx, c.pool, intents)
}

func (c *fakeClips) calls() []string {
	c.mu.Lock()
	defer c.mu.Unlock()
	return append([]string{}, c.deleted...)
}

func deref(s *string) string {
	if s == nil {
		return ""
	}
	return *s
}

// requireFFmpeg skips tests that transform images when ffmpeg is missing
// (run them inside `nix develop`).
func requireFFmpeg(t *testing.T) {
	t.Helper()
	if _, err := exec.LookPath("ffmpeg"); err != nil {
		t.Skip("ffmpeg not on PATH")
	}
}

func testImage(w, h int) *image.RGBA {
	img := image.NewRGBA(image.Rect(0, 0, w, h))
	for y := range h {
		for x := range w {
			img.Set(x, y, color.RGBA{R: uint8(x * 4), G: uint8(y * 4), B: 128, A: 255})
		}
	}
	return img
}

func pngBytes(t *testing.T, w, h int) []byte {
	t.Helper()
	var buf bytes.Buffer
	if err := png.Encode(&buf, testImage(w, h)); err != nil {
		t.Fatal(err)
	}
	return buf.Bytes()
}

func jpegBytes(t *testing.T, w, h int) []byte {
	t.Helper()
	var buf bytes.Buffer
	if err := jpeg.Encode(&buf, testImage(w, h), &jpeg.Options{Quality: 85}); err != nil {
		t.Fatal(err)
	}
	return buf.Bytes()
}

// assetKey extracts the storage key from a user asset URL.
func assetKey(t *testing.T, url string) string {
	t.Helper()
	key, ok := strings.CutPrefix(url, storage.UserAssetPathPrefix)
	if !ok {
		t.Fatalf("not a user asset URL: %s", url)
	}
	key, _, _ = strings.Cut(key, "?")
	return key
}

// clearedCookies lists the cookies a response clears.
func clearedCookies(res *testutil.Response) map[string]bool {
	out := map[string]bool{}
	for _, c := range res.Cookies() {
		if c.MaxAge < 0 && c.Value == "" {
			out[c.Name] = true
		}
	}
	return out
}

// rawDo sends a request outside the test goroutine's helpers, which may
// not call t.Fatal from another goroutine.
func rawDo(client *testutil.Client, method, path string) (int, error) {
	req, err := http.NewRequest(method, client.BaseURL+path, nil)
	if err != nil {
		return 0, err
	}
	for name, values := range client.Header {
		req.Header[name] = values
	}
	res, err := client.HTTP.Do(req)
	if err != nil {
		return 0, err
	}
	res.Body.Close()
	return res.StatusCode, nil
}
