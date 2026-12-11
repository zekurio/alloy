package discoveryapi

import (
	"context"
	"fmt"
	"net/http"
	"net/http/httptest"
	"strings"
	"sync"
	"testing"
	"time"

	"github.com/jackc/pgx/v5/pgxpool"

	"github.com/zekurio/alloy/server/internal/auth"
	"github.com/zekurio/alloy/server/internal/clips"
	"github.com/zekurio/alloy/server/internal/config"
	"github.com/zekurio/alloy/server/internal/db"
	"github.com/zekurio/alloy/server/internal/games"
	"github.com/zekurio/alloy/server/internal/httpx"
	"github.com/zekurio/alloy/server/internal/logx"
	"github.com/zekurio/alloy/server/internal/ml"
	"github.com/zekurio/alloy/server/internal/profiles"
	"github.com/zekurio/alloy/server/internal/spectest"
	"github.com/zekurio/alloy/server/internal/testutil"
)

// fakeSGDB answers SteamGridDB requests from a table of escaped paths
// (after /api/v2); anything else is SteamGridDB's 404.
type fakeSGDB struct {
	server *httptest.Server
	mu     sync.Mutex
	routes map[string]func(w http.ResponseWriter)
}

func newFakeSGDB(t *testing.T) *fakeSGDB {
	f := &fakeSGDB{routes: map[string]func(http.ResponseWriter){}}
	f.server = httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		path := strings.TrimPrefix(r.URL.EscapedPath(), "/api/v2")
		f.mu.Lock()
		handler := f.routes[path]
		f.mu.Unlock()
		if handler == nil {
			http.NotFound(w, r)
			return
		}
		handler(w)
	}))
	t.Cleanup(f.server.Close)
	return f
}

func (f *fakeSGDB) data(path, data string) {
	f.mu.Lock()
	defer f.mu.Unlock()
	f.routes[path] = func(w http.ResponseWriter) {
		fmt.Fprintf(w, `{"success":true,"data":%s}`, data)
	}
}

func (f *fakeSGDB) status(path string, status int) {
	f.mu.Lock()
	defer f.mu.Unlock()
	f.routes[path] = func(w http.ResponseWriter) { w.WriteHeader(status) }
}

type fixture struct {
	pool   *pgxpool.Pool
	config *config.Store
	client *testutil.Client
	sgdb   *fakeSGDB
}

// setup builds the discovery routes on a fresh database. gated turns the
// instance's "require sign-in to browse" setting on.
func setup(t *testing.T, gated bool) *fixture {
	t.Helper()
	return setupWith(t, gated, "", 5*time.Second)
}

// setupWith is setup with ALLOY_ML_URL pointing at a game classifier ("" for
// none) that gets timeout to answer a classification.
func setupWith(t *testing.T, gated bool, classifierURL string, timeout time.Duration) *fixture {
	t.Helper()
	ctx := context.Background()
	url := testutil.DatabaseURL(t)
	pool, err := db.Open(ctx, url, 8)
	if err != nil {
		t.Fatalf("open database: %v", err)
	}
	t.Cleanup(pool.Close)
	gate := "0"
	if gated {
		gate = "1"
	}
	vars := map[string]string{"ALLOY_REQUIRE_AUTH_TO_BROWSE": gate, "ALLOY_ML_URL": classifierURL}
	cfg, err := config.Load(ctx, pool, testutil.Env(t, url, vars), logx.Discard())
	if err != nil {
		t.Fatalf("load config: %v", err)
	}
	if cfg.RequireAuthToBrowse() != gated {
		t.Fatalf("RequireAuthToBrowse = %v, want %v", cfg.RequireAuthToBrowse(), gated)
	}
	sessions := testutil.Sessions(pool)
	fake := newFakeSGDB(t)
	gameService := games.New(games.Options{
		Pool:        pool,
		SteamGridDB: games.NewClient(games.ClientOptions{APIKey: "test-key", BaseURL: fake.server.URL + "/api/v2"}),
		Logger:      logx.Discard(),
	})
	t.Cleanup(gameService.Close)
	api := New(Deps{
		Config:     cfg,
		Sessions:   sessions,
		Games:      gameService,
		Profiles:   profiles.New(profiles.Options{Pool: pool, Clips: clips.NewStore(pool), Games: gameService, Logger: logx.Discard()}),
		Classifier: ml.NewClient(ml.Options{PredictTimeout: timeout}),
		Logger:     logx.Discard(),
	})
	router := httpx.NewRouter("/api/v1")
	api.Register(router)
	spectest.AssertRoutesInSpec(t, router.Routes())
	return &fixture{pool: pool, config: cfg, client: testutil.Serve(t, sessions.Attach(router)), sgdb: fake}
}

// world is the seeded data most tests share.
type world struct {
	alice, bob, carol, dave, admin auth.User
	alpha, beta, gamma             string // game ids
	// alice's clips
	a1, a2, aPrivate, aPending, aImage, aNoGame string
	// bob's clips
	b1, bUnlisted string
	// dave (disabled)'s clip
	d1 string
}

func ptr[T any](v T) *T { return &v }

type clipSpec struct {
	author      string
	title       string
	description *string
	privacy     string
	status      string
	media       string
	gameID      *string
	game        *string
	views       int
	published   *time.Time
	tags        []string
	mentions    []string
}

func insertClip(t *testing.T, pool *pgxpool.Pool, c clipSpec) string {
	t.Helper()
	if c.privacy == "" {
		c.privacy = "public"
	}
	if c.status == "" {
		c.status = "ready"
	}
	if c.media == "" {
		c.media = "video"
	}
	var duration *int32
	if c.media == "video" {
		duration = ptr(int32(30000))
	}
	ctx := context.Background()
	var id string
	err := pool.QueryRow(ctx, `
		insert into clip (author_id, title, description, privacy, status, media_kind, game_id, game,
			view_count, published_at, created_at, source_key, source_content_type, duration_ms)
		values ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, now() - interval '1 day',
			'clips/' || gen_random_uuid() || '/source', 'video/mp4', $11)
		returning id`,
		c.author, c.title, c.description, c.privacy, c.status, c.media, c.gameID, c.game,
		c.views, c.published, duration).Scan(&id)
	if err != nil {
		t.Fatalf("insert clip: %v", err)
	}
	for _, tag := range c.tags {
		if _, err := pool.Exec(ctx, `insert into clip_tag (clip_id, tag) values ($1, $2)`, id, tag); err != nil {
			t.Fatalf("insert tag: %v", err)
		}
	}
	for _, user := range c.mentions {
		if _, err := pool.Exec(ctx, `insert into clip_mention (clip_id, mentioned_user_id) values ($1, $2)`, id, user); err != nil {
			t.Fatalf("insert mention: %v", err)
		}
	}
	return id
}

func insertGame(t *testing.T, pool *pgxpool.Pool, steamgriddbID *int32, source, name, slug string) string {
	t.Helper()
	var id string
	err := pool.QueryRow(context.Background(), `
		insert into game (steamgriddb_id, source, name, slug, icon_url, refresh_after)
		values ($1, $2, $3, $4, 'https://cdn.example/' || $4 || '.png', now() + interval '7 days')
		returning id`, steamgriddbID, source, name, slug).Scan(&id)
	if err != nil {
		t.Fatalf("insert game: %v", err)
	}
	return id
}

func ago(d time.Duration) *time.Time {
	at := time.Now().Add(-d).UTC().Truncate(time.Millisecond)
	return &at
}

func seed(t *testing.T, pool *pgxpool.Pool) *world {
	t.Helper()
	w := &world{
		alice: testutil.CreateUser(t, pool, testutil.UserOptions{Username: "alice", DisplayName: "Alice"}),
		bob:   testutil.CreateUser(t, pool, testutil.UserOptions{Username: "bob"}),
		carol: testutil.CreateUser(t, pool, testutil.UserOptions{Username: "carol"}),
		dave:  testutil.CreateUser(t, pool, testutil.UserOptions{Username: "dave", Status: "disabled"}),
		admin: testutil.CreateUser(t, pool, testutil.UserOptions{Username: "root", Role: "admin"}),
	}
	w.alpha = insertGame(t, pool, ptr(int32(101)), "steamgriddb", "Alpha Strike", "alpha-strike")
	w.beta = insertGame(t, pool, ptr(int32(102)), "steamgriddb", "Beta Quest", "beta-quest")
	w.gamma = insertGame(t, pool, nil, "custom", "Gamma", "gamma")

	w.a1 = insertClip(t, pool, clipSpec{author: w.alice.ID, title: "Ace clutch", gameID: &w.alpha, game: ptr("Alpha Strike"),
		views: 10, published: ago(time.Hour), tags: []string{"ace", "clutch"}})
	w.a2 = insertClip(t, pool, clipSpec{author: w.alice.ID, title: "Long shot", gameID: &w.beta, game: ptr("Beta Quest"),
		views: 50, published: ago(2 * time.Hour), tags: []string{"ace"}})
	w.aPrivate = insertClip(t, pool, clipSpec{author: w.alice.ID, title: "Secret", privacy: "private", gameID: &w.alpha,
		published: ago(90 * time.Minute)})
	w.aPending = insertClip(t, pool, clipSpec{author: w.alice.ID, title: "Uploading", status: "pending"})
	w.aImage = insertClip(t, pool, clipSpec{author: w.alice.ID, title: "Screenshot", media: "image", gameID: &w.alpha,
		published: ago(4 * time.Hour)})
	w.aNoGame = insertClip(t, pool, clipSpec{author: w.alice.ID, title: "Wild", description: ptr("an ace moment"),
		game: ptr("Mystery Game"), published: ago(3 * time.Hour), tags: []string{"ace"}})
	w.b1 = insertClip(t, pool, clipSpec{author: w.bob.ID, title: "Bob plays", gameID: &w.alpha, views: 5,
		published: ago(30 * time.Minute), mentions: []string{w.alice.ID}})
	w.bUnlisted = insertClip(t, pool, clipSpec{author: w.bob.ID, title: "Bob unlisted", privacy: "unlisted", gameID: &w.alpha,
		published: ago(20 * time.Minute), mentions: []string{w.alice.ID}})
	w.d1 = insertClip(t, pool, clipSpec{author: w.dave.ID, title: "Ace from dave", gameID: &w.alpha, views: 1000,
		published: ago(10 * time.Minute), tags: []string{"ace"}})
	return w
}

func (f *fixture) as(t *testing.T, user auth.User) *testutil.Client {
	return f.client.As(testutil.SessionCookie(t, f.pool, user.ID))
}

func itemIDs(t *testing.T, res *testutil.Response) []string {
	t.Helper()
	var body struct {
		Items []struct {
			ID string `json:"id"`
		} `json:"items"`
	}
	res.JSON(t, &body)
	ids := make([]string, len(body.Items))
	for i, item := range body.Items {
		ids[i] = item.ID
	}
	return ids
}

func nextCursor(t *testing.T, res *testutil.Response) string {
	t.Helper()
	var body struct {
		NextCursor *string `json:"nextCursor"`
	}
	res.JSON(t, &body)
	if body.NextCursor == nil {
		return ""
	}
	return *body.NextCursor
}

func equalIDs(t *testing.T, label string, got []string, want ...string) {
	t.Helper()
	if len(got) != len(want) {
		t.Fatalf("%s: ids = %v, want %v", label, got, want)
	}
	for i := range got {
		if got[i] != want[i] {
			t.Fatalf("%s: ids = %v, want %v", label, got, want)
		}
	}
}

// expectError checks an error response's status and code against the spec.
func expectError(t *testing.T, res *testutil.Response, operationID string, status int, code string) {
	t.Helper()
	spectest.Check(t, res.Expect(t, status), operationID)
	if got := res.ErrorCode(); got != code {
		t.Fatalf("%s: error code %q, want %q (body %s)", operationID, got, code, res.Body)
	}
}
