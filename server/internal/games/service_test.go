package games

import (
	"context"
	"errors"
	"fmt"
	"net/http"
	"sync"
	"sync/atomic"
	"testing"
	"time"

	"github.com/jackc/pgx/v5"
	"github.com/jackc/pgx/v5/pgxpool"

	"github.com/zekurio/alloy/server/internal/blurhash"
	"github.com/zekurio/alloy/server/internal/logx"
	"github.com/zekurio/alloy/server/internal/testutil"
)

// testClock is a settable clock shared by the service and its client.
type testClock struct {
	mu  sync.Mutex
	now time.Time
}

func (c *testClock) Now() time.Time {
	c.mu.Lock()
	defer c.mu.Unlock()
	return c.now
}

func (c *testClock) Advance(d time.Duration) {
	c.mu.Lock()
	defer c.mu.Unlock()
	c.now = c.now.Add(d)
}

type testEnv struct {
	pool      *pgxpool.Pool
	fake      *fakeSGDB
	clock     *testClock
	svc       *Service
	hashCalls atomic.Int32
	deletions *recordingQueue
}

var testBlurHash = func() string {
	rgba := make([]byte, 4*4*4)
	for i := range rgba {
		rgba[i] = byte(i * 7)
	}
	return blurhash.Encode(rgba, 4, 4, 4, 3)
}()

func newTestEnv(t *testing.T) *testEnv {
	t.Helper()
	env := &testEnv{
		pool:      testutil.DB(t),
		fake:      newFakeSGDB(t),
		clock:     &testClock{now: time.Date(2026, 3, 1, 12, 0, 0, 0, time.UTC)},
		deletions: &recordingQueue{},
	}
	env.svc = New(Options{
		Pool:        env.pool,
		SteamGridDB: env.fake.client(ClientOptions{Now: env.clock.Now}),
		BlurHash: func(ctx context.Context, imageURL string) (string, error) {
			env.hashCalls.Add(1)
			return testBlurHash, nil
		},
		Deletions: env.deletions,
		Logger:    logx.Discard(),
		Now:       env.clock.Now,
	})
	t.Cleanup(env.svc.Close)
	return env
}

// sgdbGame scripts SteamGridDB's answers for one game: its detail and one
// asset per role (an empty URL means the role lists nothing).
func (e *testEnv) sgdbGame(id int32, name string, assetURLs map[string]string) {
	e.fake.data(fmt.Sprintf("/games/id/%d", id), fmt.Sprintf(`{"id":%d,"name":%q,"release_date":1600000000}`, id, name))
	for _, role := range AssetRoles {
		path, _ := assetListing(role)
		listing := fmt.Sprintf("/%s/game/%d", path, id)
		if u := assetURLs[role]; u != "" {
			e.fake.data(listing, fmt.Sprintf(`[{"id":1,"url":%q}]`, u))
		} else {
			e.fake.data(listing, `[]`)
		}
	}
}

type recordingQueue struct {
	mu      sync.Mutex
	queued  []StorageDeletion
	wakeups int
}

func (q *recordingQueue) Enqueue(ctx context.Context, tx pgx.Tx, deletions []StorageDeletion) error {
	q.mu.Lock()
	defer q.mu.Unlock()
	q.queued = append(q.queued, deletions...)
	return nil
}

func (q *recordingQueue) Wake() {
	q.mu.Lock()
	defer q.mu.Unlock()
	q.wakeups++
}

func gameCount(t *testing.T, pool *pgxpool.Pool, where string, args ...any) int {
	t.Helper()
	var n int
	if err := pool.QueryRow(context.Background(), `select count(*) from game where `+where, args...).Scan(&n); err != nil {
		t.Fatalf("count games: %v", err)
	}
	return n
}

// A caller can miss the row, lose the CPU, and reach the load only after the
// load that inserted the row has finished. Its own load must find the row
// instead of fetching the game and hashing its artwork again.
func TestLoadAfterInsertFindsTheRow(t *testing.T) {
	env := newTestEnv(t)
	env.sgdbGame(100, "Celeste", map[string]string{
		RoleHero: "https://cdn2.steamgriddb.com/hero/celeste.png",
		RoleGrid: "https://cdn2.steamgriddb.com/grid/celeste.png",
	})
	first, err := env.svc.GetBySteamGridDBID(context.Background(), 100)
	if err != nil || first == nil {
		t.Fatalf("first load: %v, %v", first, err)
	}
	requests, hashes := env.fake.count("/games/id/100"), env.hashCalls.Load()

	late, err := env.svc.insertFromSteamGridDB(context.Background(), 100)
	if err != nil || late == nil || late.ID != first.ID {
		t.Fatalf("late load: %+v, %v, want row %s", late, err, first.ID)
	}
	if n := env.fake.count("/games/id/100"); n != requests {
		t.Fatalf("detail requests = %d, want %d", n, requests)
	}
	if n := env.hashCalls.Load(); n != hashes {
		t.Fatalf("blurhash calls = %d, want %d", n, hashes)
	}
}

func TestGetBySteamGridDBIDCreatesExactlyOneRow(t *testing.T) {
	env := newTestEnv(t)
	env.sgdbGame(100, "Celeste", map[string]string{
		RoleHero: "https://cdn2.steamgriddb.com/hero/celeste.png",
		RoleGrid: "https://cdn2.steamgriddb.com/grid/celeste.png",
		RoleIcon: "https://cdn2.steamgriddb.com/icon/celeste.png",
	})
	// Hold the detail lookup until every caller is waiting on it.
	release := make(chan struct{})
	env.fake.handle("/games/id/100", func(w http.ResponseWriter, r *http.Request) {
		<-release
		fmt.Fprint(w, `{"success":true,"data":{"id":100,"name":"Celeste","release_date":1516752000}}`)
	})

	const callers = 16
	var wg sync.WaitGroup
	refs := make([]*Ref, callers)
	errs := make([]error, callers)
	for i := range callers {
		wg.Go(func() { refs[i], errs[i] = env.svc.GetBySteamGridDBID(context.Background(), 100) })
	}
	waitFor(t, func() bool { return env.fake.count("/games/id/100") == 1 })
	time.Sleep(20 * time.Millisecond) // let the stragglers join
	close(release)
	wg.Wait()

	for i := range callers {
		if errs[i] != nil || refs[i] == nil {
			t.Fatalf("caller %d: %v, %v", i, refs[i], errs[i])
		}
		if refs[i].ID != refs[0].ID {
			t.Fatalf("callers got different rows: %s vs %s", refs[i].ID, refs[0].ID)
		}
	}
	if n := gameCount(t, env.pool, `steamgriddb_id = 100`); n != 1 {
		t.Fatalf("rows = %d, want 1", n)
	}
	if n := env.fake.count("/games/id/100"); n != 1 {
		t.Fatalf("detail requests = %d, want 1", n)
	}

	ref := refs[0]
	if ref.Name != "Celeste" || ref.Slug != "celeste" || ref.Source != SourceSteamGridDB ||
		ref.SteamGridDBID == nil || *ref.SteamGridDBID != 100 ||
		ref.ReleaseDate == nil || time.Time(*ref.ReleaseDate).Unix() != 1516752000 ||
		ref.HeroURL == nil || ref.GridURL == nil || ref.LogoURL != nil || ref.IconURL == nil ||
		ref.HeroBlurHash == nil || *ref.HeroBlurHash != testBlurHash || ref.GridBlurHash == nil {
		t.Fatalf("ref = %+v", ref)
	}
	if env.hashCalls.Load() != 2 {
		t.Fatalf("blurhash calls = %d, want 2 (hero and grid)", env.hashCalls.Load())
	}
	var refreshAfter time.Time
	var failures int
	env.pool.QueryRow(context.Background(), `select refresh_after, refresh_failures from game where id = $1`, ref.ID).
		Scan(&refreshAfter, &failures)
	if !refreshAfter.Equal(env.clock.Now().Add(7*24*time.Hour)) || failures != 0 {
		t.Fatalf("refresh_after = %v, failures = %d", refreshAfter, failures)
	}

	// The existing row answers later calls without an upstream call.
	again, err := env.svc.GetBySteamGridDBID(context.Background(), 100)
	if err != nil || again.ID != ref.ID || env.fake.count("/games/id/100") != 1 {
		t.Fatalf("second call = %v, %v", again, err)
	}
}

func TestGetBySteamGridDBIDEdgeCases(t *testing.T) {
	env := newTestEnv(t)
	ctx := context.Background()

	// Unknown to SteamGridDB: nil, and nothing inserted.
	ref, err := env.svc.GetBySteamGridDBID(ctx, 404)
	if err != nil || ref != nil {
		t.Fatalf("unknown id = %v, %v", ref, err)
	}

	// Upstream outage surfaces as an UpstreamError.
	env.fake.handle("/games/id/500", statusHandler(http.StatusServiceUnavailable))
	_, err = env.svc.GetBySteamGridDBID(ctx, 500)
	var upstream *UpstreamError
	if !errors.As(err, &upstream) || !upstream.Unavailable {
		t.Fatalf("outage err = %v", err)
	}

	// A custom game holds the slug: the new row takes the first variant.
	mustExec(t, env.pool, `insert into game (source, name, slug) values ('custom', 'Hades', 'hades')`)
	env.sgdbGame(7, "Hades", nil)
	ref, err = env.svc.GetBySteamGridDBID(ctx, 7)
	if err != nil || ref.Slug != "hades-variant" {
		t.Fatalf("collision = %v, %v", ref, err)
	}

	// A lost insert race returns the winner's row.
	env.sgdbGame(8, "Hollow Knight", nil)
	mustExec(t, env.pool, `insert into game (steamgriddb_id, source, name, slug) values (8, 'custom', 'HK (admin)', 'hk-admin')`)
	ref, err = env.svc.insertFromSteamGridDB(ctx, 8)
	if err != nil || ref == nil || ref.Name != "HK (admin)" {
		t.Fatalf("lost race = %v, %v", ref, err)
	}

	// SteamGridDB artwork from another origin is stored but never fetched
	// for a BlurHash.
	env.sgdbGame(9, "Tunic", map[string]string{RoleHero: "https://evil.example/hero.png"})
	before := env.hashCalls.Load()
	ref, err = env.svc.GetBySteamGridDBID(ctx, 9)
	if err != nil || ref.HeroURL == nil || ref.HeroBlurHash != nil || env.hashCalls.Load() != before {
		t.Fatalf("foreign hero = %+v, %v", ref, err)
	}
}

func mustExec(t *testing.T, pool *pgxpool.Pool, sql string, args ...any) {
	t.Helper()
	if _, err := pool.Exec(context.Background(), sql, args...); err != nil {
		t.Fatalf("exec %s: %v", sql, err)
	}
}

type refreshState struct {
	name         string
	slug         string
	iconURL      *string
	refreshAfter time.Time
	failures     int
}

func readRefreshState(t *testing.T, pool *pgxpool.Pool, id string) refreshState {
	t.Helper()
	var s refreshState
	err := pool.QueryRow(context.Background(),
		`select name, slug, icon_url, refresh_after, refresh_failures from game where id = $1`, id).
		Scan(&s.name, &s.slug, &s.iconURL, &s.refreshAfter, &s.failures)
	if err != nil {
		t.Fatalf("read game: %v", err)
	}
	return s
}

func TestRefreshPolicy(t *testing.T) {
	env := newTestEnv(t)
	ctx := context.Background()
	icon := "https://cdn2.steamgriddb.com/icon/v1.png"
	env.sgdbGame(200, "Celeste", map[string]string{RoleIcon: icon})
	ref, err := env.svc.GetBySteamGridDBID(ctx, 200)
	if err != nil {
		t.Fatal(err)
	}
	created := env.clock.Now()
	env.sgdbGame(200, "Celeste Deluxe", map[string]string{RoleIcon: "https://cdn2.steamgriddb.com/icon/v2.png"})
	read := func() {
		t.Helper()
		if _, err := env.svc.GetByID(ctx, ref.ID); err != nil {
			t.Fatal(err)
		}
		env.svc.waitRefreshes()
	}

	// Not due yet: nothing happens.
	env.clock.Advance(7*24*time.Hour - time.Second)
	read()
	if s := readRefreshState(t, env.pool, ref.ID); s.name != "Celeste" {
		t.Fatalf("refreshed early: %+v", s)
	}

	// Due: the read returns the stored row and refreshes in the background.
	env.clock.Advance(time.Second)
	got, err := env.svc.GetByID(ctx, ref.ID)
	if err != nil || got.Name != "Celeste" {
		t.Fatalf("due read = %v, %v", got, err)
	}
	env.svc.waitRefreshes()
	s := readRefreshState(t, env.pool, ref.ID)
	if s.name != "Celeste Deluxe" || s.slug != "celeste-deluxe" || s.iconURL == nil ||
		*s.iconURL != "https://cdn2.steamgriddb.com/icon/v2.png" || s.failures != 0 ||
		!s.refreshAfter.Equal(created.Add(14*24*time.Hour)) {
		t.Fatalf("after refresh: %+v", s)
	}

	// An upstream failure backs off from one hour, doubling.
	env.fake.handle("/games/id/200", statusHandler(http.StatusInternalServerError))
	env.clock.Advance(7 * 24 * time.Hour)
	read()
	s = readRefreshState(t, env.pool, ref.ID)
	if s.failures != 1 || !s.refreshAfter.Equal(env.clock.Now().Add(time.Hour)) || s.name != "Celeste Deluxe" {
		t.Fatalf("after first failure: %+v", s)
	}
	env.clock.Advance(59 * time.Minute)
	requests := env.fake.count("/games/id/200")
	read()
	if env.fake.count("/games/id/200") != requests {
		t.Fatalf("retried before the backoff elapsed")
	}
	env.clock.Advance(time.Minute)
	read()
	s = readRefreshState(t, env.pool, ref.ID)
	if s.failures != 2 || !s.refreshAfter.Equal(env.clock.Now().Add(2*time.Hour)) {
		t.Fatalf("after second failure: %+v", s)
	}

	// A game SteamGridDB stopped listing counts as a failure too.
	env.fake.handle("/games/id/200", statusHandler(http.StatusNotFound))
	env.clock.Advance(2 * time.Hour)
	read()
	if s = readRefreshState(t, env.pool, ref.ID); s.failures != 3 || !s.refreshAfter.Equal(env.clock.Now().Add(4*time.Hour)) {
		t.Fatalf("after vanished game: %+v", s)
	}

	// A failed artwork listing keeps the stored artwork and counts as a
	// failure, but the rest of the snapshot is written.
	env.sgdbGame(200, "Celeste DX", nil)
	env.fake.handle("/icons/game/200", statusHandler(http.StatusInternalServerError))
	env.clock.Advance(4 * time.Hour)
	read()
	s = readRefreshState(t, env.pool, ref.ID)
	if s.name != "Celeste DX" || s.iconURL == nil || *s.iconURL != "https://cdn2.steamgriddb.com/icon/v2.png" ||
		s.failures != 4 || !s.refreshAfter.Equal(env.clock.Now().Add(8*time.Hour)) {
		t.Fatalf("after artwork failure: %+v", s)
	}

	// A clean refresh resets the count.
	env.sgdbGame(200, "Celeste DX", nil)
	env.clock.Advance(8 * time.Hour)
	read()
	if s = readRefreshState(t, env.pool, ref.ID); s.failures != 0 || s.iconURL != nil ||
		!s.refreshAfter.Equal(env.clock.Now().Add(7*24*time.Hour)) {
		t.Fatalf("after recovery: %+v", s)
	}
}

func TestRefreshBackoff(t *testing.T) {
	tests := map[int32]time.Duration{
		0: time.Hour, 1: time.Hour, 2: 2 * time.Hour, 3: 4 * time.Hour, 8: 128 * time.Hour,
		9: 7 * 24 * time.Hour, 40: 7 * 24 * time.Hour,
	}
	for failures, want := range tests {
		if got := refreshBackoff(failures); got != want {
			t.Errorf("refreshBackoff(%d) = %v, want %v", failures, got, want)
		}
	}
}

func TestCustomGamesNeverRefresh(t *testing.T) {
	env := newTestEnv(t)
	ctx := context.Background()
	env.sgdbGame(300, "Upstream Name", nil)
	var id string
	env.pool.QueryRow(ctx,
		`insert into game (steamgriddb_id, source, name, slug, refresh_after)
		 values (300, 'custom', 'Admin Name', 'admin-name', $1) returning id`,
		env.clock.Now().Add(-time.Hour)).Scan(&id)

	for _, read := range []func() error{
		func() error { _, err := env.svc.GetByID(ctx, id); return err },
		func() error { _, err := env.svc.GetBySlug(ctx, "admin-name"); return err },
		func() error { _, err := env.svc.GetBySteamGridDBID(ctx, 300); return err },
		func() error { _, err := env.svc.GetByIDs(ctx, []string{id}); return err },
		func() error { _, err := env.svc.GameDetail(ctx, "admin-name", MediaVideo); return err },
	} {
		if err := read(); err != nil {
			t.Fatal(err)
		}
	}
	env.svc.waitRefreshes()
	if n := env.fake.count("/games/id/300"); n != 0 {
		t.Fatalf("custom game refreshed (%d requests)", n)
	}

	// A refresh that started before an admin edit does not overwrite it.
	mustExec(t, env.pool, `update game set source = 'steamgriddb' where id = $1`, id)
	release := make(chan struct{})
	env.fake.handle("/games/id/300", func(w http.ResponseWriter, r *http.Request) {
		<-release
		fmt.Fprint(w, `{"success":true,"data":{"id":300,"name":"Upstream Name"}}`)
	})
	if _, err := env.svc.GetByID(ctx, id); err != nil {
		t.Fatal(err)
	}
	waitFor(t, func() bool { return env.fake.count("/games/id/300") == 1 })
	mustExec(t, env.pool, `update game set source = 'custom' where id = $1`, id)
	close(release)
	env.svc.waitRefreshes()
	if s := readRefreshState(t, env.pool, id); s.name != "Admin Name" {
		t.Fatalf("refresh overwrote an admin edit: %+v", s)
	}
}

func TestBackgroundRefreshCap(t *testing.T) {
	env := newTestEnv(t)
	// A wider client window than the cap, so the cap is what limits.
	env.svc.sgdb = env.fake.client(ClientOptions{Now: env.clock.Now, MaxConcurrent: 16})
	ctx := context.Background()
	release := make(chan struct{})
	var ids []string
	for i := range 6 {
		sgdbID := int32(400 + i)
		env.sgdbGame(sgdbID, fmt.Sprintf("Game %d", i), nil)
		env.fake.handle(fmt.Sprintf("/games/id/%d", sgdbID), func(w http.ResponseWriter, r *http.Request) {
			<-release
			fmt.Fprintf(w, `{"success":true,"data":{"id":%d,"name":"Fresh %d"}}`, sgdbID, i)
		})
		var id string
		env.pool.QueryRow(ctx,
			`insert into game (steamgriddb_id, name, slug, refresh_after) values ($1, $2, $3, $4) returning id`,
			sgdbID, fmt.Sprintf("Game %d", i), fmt.Sprintf("game-%d", i), env.clock.Now().Add(-time.Minute)).Scan(&id)
		ids = append(ids, id)
	}
	refs, err := env.svc.GetByIDs(ctx, ids)
	if err != nil || len(refs) != 6 {
		t.Fatalf("GetByIDs = %d, %v", len(refs), err)
	}
	total := func() int {
		n := 0
		for i := range 6 {
			n += env.fake.count(fmt.Sprintf("/games/id/%d", 400+i))
		}
		return n
	}
	waitFor(t, func() bool { return total() == maxBackgroundRefreshes })
	// Reading again while they run starts nothing new.
	if _, err := env.svc.GetByIDs(ctx, ids); err != nil {
		t.Fatal(err)
	}
	time.Sleep(20 * time.Millisecond)
	if total() != maxBackgroundRefreshes {
		t.Fatalf("refreshes = %d, want %d", total(), maxBackgroundRefreshes)
	}
	close(release)
	env.svc.waitRefreshes()
	if n := gameCount(t, env.pool, `name like 'Fresh %'`); n != maxBackgroundRefreshes {
		t.Fatalf("refreshed rows = %d", n)
	}
	// The skipped games are still due and refresh on a later read.
	if _, err := env.svc.GetByIDs(ctx, ids); err != nil {
		t.Fatal(err)
	}
	env.svc.waitRefreshes()
	if n := gameCount(t, env.pool, `name like 'Fresh %'`); n != 6 {
		t.Fatalf("refreshed rows after second read = %d", n)
	}
}

func TestResolveSlugAndLookups(t *testing.T) {
	env := newTestEnv(t)
	ctx := context.Background()
	for _, slug := range []string{UncategorisedSlug, UncategorisedID} {
		ref, err := env.svc.ResolveSlug(ctx, slug)
		if err != nil || ref.ID != UncategorisedID || ref.Name != "Uncategorised" || ref.Source != SourceCustom {
			t.Fatalf("ResolveSlug(%s) = %+v, %v", slug, ref, err)
		}
	}
	if ref, err := env.svc.ResolveSlug(ctx, "nope"); err != nil || ref != nil {
		t.Fatalf("unknown slug = %v, %v", ref, err)
	}
	if ref, err := env.svc.GetByID(ctx, "not-a-uuid"); err != nil || ref != nil {
		t.Fatalf("bad id = %v, %v", ref, err)
	}
	if refs, err := env.svc.GetByIDs(ctx, []string{"x", UncategorisedID}); err != nil || len(refs) != 0 {
		t.Fatalf("GetByIDs = %v, %v", refs, err)
	}
}

// waitRefreshes blocks until every background refresh has finished.
func (s *Service) waitRefreshes() { s.refreshWG.Wait() }
