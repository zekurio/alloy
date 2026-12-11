package webhooks

import (
	"bytes"
	"context"
	"encoding/json"
	"io"
	"net/http"
	"net/http/httptest"
	"net/url"
	"os"
	"path/filepath"
	"runtime"
	"strings"
	"sync"
	"testing"
	"time"

	"github.com/jackc/pgx/v5/pgxpool"
	"github.com/santhosh-tekuri/jsonschema/v6"
	"go.yaml.in/yaml/v3"

	"github.com/zekurio/alloy/server/internal/httpx"
	"github.com/zekurio/alloy/server/internal/logx"
	"github.com/zekurio/alloy/server/internal/testutil"
	"github.com/zekurio/alloy/server/internal/work"
)

const testOrigin = "https://alloy.example"

// clock is a settable time source shared by the service and the sender.
type clock struct {
	mu  sync.Mutex
	now time.Time
}

// newClock starts a minute ahead of real time, so rows whose
// next_attempt_at defaults to the database's now() are already due, at a
// millisecond boundary so stored timestamps compare equal.
func newClock() *clock {
	return &clock{now: time.Now().Add(time.Minute).Truncate(time.Millisecond).UTC()}
}

func (c *clock) Now() time.Time {
	c.mu.Lock()
	defer c.mu.Unlock()
	return c.now
}

func (c *clock) Advance(d time.Duration) {
	c.mu.Lock()
	c.now = c.now.Add(d)
	c.mu.Unlock()
}

func newTestService(t *testing.T, pool *pgxpool.Pool, c *clock, timeout time.Duration) *Service {
	t.Helper()
	opts := Options{
		Pool:            pool,
		PublicServerURL: testOrigin + "/",
		Log:             logx.Discard(),
		RequestTimeout:  timeout,
	}
	if c != nil {
		opts.Now = c.Now
	}
	s := New(opts)
	t.Cleanup(s.Stop)
	return s
}

// runOnce is one worker step.
func runOnce(t *testing.T, s *Service) work.RunResult {
	t.Helper()
	res, err := s.deliverNextPending(context.Background())
	if err != nil {
		t.Fatalf("deliverNextPending: %v", err)
	}
	return res
}

type clipFixture struct {
	ID, AuthorID, AuthorUsername, GameSlug string
}

type clipSeed struct {
	privacy, status   string
	noOG, noGame      bool
	announcementsOff  bool
	authorDisabled    bool
	noThumb           bool
	authorUsername    string
	authorDisplayName string
}

func seedClip(t *testing.T, pool *pgxpool.Pool, seed clipSeed) clipFixture {
	t.Helper()
	ctx := context.Background()
	if seed.privacy == "" {
		seed.privacy = "public"
	}
	if seed.status == "" {
		seed.status = "ready"
	}
	status := "active"
	if seed.authorDisabled {
		status = "disabled"
	}
	author := testutil.CreateUser(t, pool, testutil.UserOptions{
		Username: seed.authorUsername, DisplayName: seed.authorDisplayName, Status: status,
	})
	if seed.announcementsOff {
		if _, err := pool.Exec(ctx, `update "user" set clip_announcements_enabled = false where id = $1`, author.ID); err != nil {
			t.Fatal(err)
		}
	}
	f := clipFixture{AuthorID: author.ID, AuthorUsername: author.Username}
	var gameID, gameName *string
	if !seed.noGame {
		f.GameSlug = "deep-rock-" + strings.ToLower(httpx.NewUUID()[:8])
		var id string
		if err := pool.QueryRow(ctx, `
			insert into game (source, name, slug) values ('custom', 'Deep Rock', $1)
			returning id`, f.GameSlug).Scan(&id); err != nil {
			t.Fatal(err)
		}
		name := "Deep Rock"
		gameID, gameName = &id, &name
	}
	var thumb *string
	if !seed.noThumb {
		key := "thumbs/" + httpx.NewUUID() + ".jpg"
		thumb = &key
	}
	published := time.Date(2026, 2, 28, 10, 0, 0, 0, time.UTC)
	if err := pool.QueryRow(ctx, `
		insert into clip (author_id, title, description, privacy, status, media_kind, game_id, game,
			published_at, thumb_key, duration_ms, source_key, source_content_type, width, height)
		values ($1, 'Triple kill', 'so clean', $2, $3, 'video', $4, $5, $6, $7, 30500,
			'clips/source.mp4', 'video/mp4', 1920, 1080)
		returning id`,
		author.ID, seed.privacy, seed.status, gameID, gameName, published, thumb).Scan(&f.ID); err != nil {
		t.Fatal(err)
	}
	if _, err := pool.Exec(ctx, `
		insert into clip_rendition (clip_id, name, is_og, height, width, fps, storage_key, codecs, size_bytes)
		values ($1, '1080p60', false, 1080, 1920, 60, 'r/1080.mp4', 'avc1.640028', 10),
			($1, '720p30', $2, 720, 1280, 30, 'r/720.mp4', 'avc1.64001f', 5)`,
		f.ID, !seed.noOG); err != nil {
		t.Fatal(err)
	}
	return f
}

func insertWebhook(t *testing.T, pool *pgxpool.Pool, provider, url, secret string, enabled bool) string {
	t.Helper()
	var id string
	if err := pool.QueryRow(context.Background(), `
		insert into webhook (name, provider, url, secret, enabled) values ('hook', $1, $2, $3, $4)
		returning id`, provider, url, nullIfEmpty(secret), enabled).Scan(&id); err != nil {
		t.Fatal(err)
	}
	return id
}

type deliveryRow struct {
	ID             string
	Status         string
	Attempts       int
	NextAttemptAt  time.Time
	ResponseStatus *int
	MessageID      *string
	Error          *string
	DeliveredAt    *time.Time
	CreatedAt      time.Time
}

func deliveries(t *testing.T, pool *pgxpool.Pool, webhookID string) []deliveryRow {
	t.Helper()
	rows, err := pool.Query(context.Background(), `
		select id, status, attempts, next_attempt_at, response_status, discord_message_id, error,
			delivered_at, created_at
		from webhook_delivery where webhook_id = $1 order by created_at, id`, webhookID)
	if err != nil {
		t.Fatal(err)
	}
	defer rows.Close()
	var out []deliveryRow
	for rows.Next() {
		var d deliveryRow
		if err := rows.Scan(&d.ID, &d.Status, &d.Attempts, &d.NextAttemptAt, &d.ResponseStatus,
			&d.MessageID, &d.Error, &d.DeliveredAt, &d.CreatedAt); err != nil {
			t.Fatal(err)
		}
		out = append(out, d)
	}
	if err := rows.Err(); err != nil {
		t.Fatal(err)
	}
	return out
}

func onlyDelivery(t *testing.T, pool *pgxpool.Pool, webhookID string) deliveryRow {
	t.Helper()
	rows := deliveries(t, pool, webhookID)
	if len(rows) != 1 {
		t.Fatalf("deliveries for %s: got %d, want 1", webhookID, len(rows))
	}
	return rows[0]
}

type webhookState struct {
	LastDeliveryAt      *time.Time
	LastDeliveryStatus  *int
	LastDeliveryError   *string
	ConsecutiveFailures int
}

func stateOf(t *testing.T, pool *pgxpool.Pool, webhookID string) webhookState {
	t.Helper()
	var s webhookState
	if err := pool.QueryRow(context.Background(), `
		select last_delivery_at, last_delivery_status, last_delivery_error, consecutive_failures
		from webhook where id = $1`, webhookID).Scan(
		&s.LastDeliveryAt, &s.LastDeliveryStatus, &s.LastDeliveryError, &s.ConsecutiveFailures); err != nil {
		t.Fatal(err)
	}
	return s
}

// received is one request a receiver got.
type received struct {
	Method string
	Path   string
	Query  url.Values
	Header http.Header
	Body   []byte
}

// receiver is an httptest endpoint whose answer the test sets per request.
type receiver struct {
	*httptest.Server
	mu       sync.Mutex
	requests []received
	respond  func(w http.ResponseWriter, r *http.Request)
}

func newReceiver(t *testing.T) *receiver {
	t.Helper()
	rc := &receiver{respond: func(w http.ResponseWriter, _ *http.Request) { w.WriteHeader(http.StatusNoContent) }}
	rc.Server = httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		body, _ := io.ReadAll(r.Body)
		rc.mu.Lock()
		rc.requests = append(rc.requests, received{
			Method: r.Method, Path: r.URL.Path, Query: r.URL.Query(), Header: r.Header.Clone(), Body: body,
		})
		respond := rc.respond
		rc.mu.Unlock()
		respond(w, r)
	}))
	t.Cleanup(rc.Close)
	return rc
}

func (rc *receiver) setRespond(fn func(w http.ResponseWriter, r *http.Request)) {
	rc.mu.Lock()
	rc.respond = fn
	rc.mu.Unlock()
}

func (rc *receiver) got() []received {
	rc.mu.Lock()
	defer rc.mu.Unlock()
	return append([]received(nil), rc.requests...)
}

func (rc *receiver) last(t *testing.T) received {
	t.Helper()
	all := rc.got()
	if len(all) == 0 {
		t.Fatal("receiver got no request")
	}
	return all[len(all)-1]
}

func respondStatus(status int, body string) func(http.ResponseWriter, *http.Request) {
	return func(w http.ResponseWriter, _ *http.Request) {
		w.WriteHeader(status)
		io.WriteString(w, body) //nolint:errcheck
	}
}

// Webhook schemas. spectest only indexes operations under `paths`, so it
// cannot look up the request body of a top-level `webhooks` entry; this
// compiles the named component schemas from the same document instead.
var (
	specOnce     sync.Once
	specCompiler *jsonschema.Compiler
	specErr      error
)

const specURL = "file:///openapi.json"

func webhookSchema(t *testing.T, name string) *jsonschema.Schema {
	t.Helper()
	specOnce.Do(func() {
		_, file, _, _ := runtime.Caller(0)
		data, err := os.ReadFile(filepath.Join(filepath.Dir(file), "..", "..", "..", "api", "openapi.yaml"))
		if err != nil {
			specErr = err
			return
		}
		var doc any
		if err := yaml.Unmarshal(data, &doc); err != nil {
			specErr = err
			return
		}
		raw, err := json.Marshal(doc)
		if err != nil {
			specErr = err
			return
		}
		value, err := jsonschema.UnmarshalJSON(bytes.NewReader(raw))
		if err != nil {
			specErr = err
			return
		}
		c := jsonschema.NewCompiler()
		c.DefaultDraft(jsonschema.Draft2020)
		c.AssertFormat()
		// Assert the formats the envelopes rely on; the rest stay
		// annotations, as in spectest.
		for _, name := range []string{"binary", "byte", "int32", "int64", "uri-reference", "email", "password"} {
			c.RegisterFormat(&jsonschema.Format{Name: name, Validate: func(any) error { return nil }})
		}
		if err := c.AddResource(specURL, value); err != nil {
			specErr = err
			return
		}
		specCompiler = c
	})
	if specErr != nil {
		t.Fatalf("load spec: %v", specErr)
	}
	sch, err := specCompiler.Compile(specURL + "#/components/schemas/" + name)
	if err != nil {
		t.Fatalf("compile %s: %v", name, err)
	}
	return sch
}

// checkSchema fails unless body validates against the named schema.
func checkSchema(t *testing.T, name string, body []byte) {
	t.Helper()
	value, err := jsonschema.UnmarshalJSON(bytes.NewReader(body))
	if err != nil {
		t.Fatalf("%s: body is not JSON: %v\n%s", name, err, body)
	}
	if err := webhookSchema(t, name).Validate(value); err != nil {
		t.Fatalf("%s: body does not match api/openapi.yaml: %v\n%s", name, err, body)
	}
}
