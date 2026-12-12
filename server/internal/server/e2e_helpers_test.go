package server_test

import (
	"bufio"
	"context"
	"crypto/ecdsa"
	"crypto/elliptic"
	"crypto/hmac"
	"crypto/rand"
	"crypto/sha256"
	"encoding/base64"
	"encoding/binary"
	"encoding/hex"
	"encoding/json"
	"fmt"
	"io"
	"io/fs"
	"net/http"
	"net/http/httptest"
	"os"
	"os/exec"
	"path/filepath"
	"strings"
	"sync"
	"sync/atomic"
	"testing"
	"time"

	"github.com/zekurio/alloy/server/internal/logx"
	"github.com/zekurio/alloy/server/internal/server"
	"github.com/zekurio/alloy/server/internal/spectest"
	"github.com/zekurio/alloy/server/internal/testutil"
)

// End-to-end fixtures: the whole app on a test database, temp-dir storage
// and the real ffmpeg, driven over HTTP the way the web client drives it.

const (
	e2ePublicURL  = "http://localhost:2552"
	e2eSetupToken = "e2e-setup-token-0123456789abcdef0123"
	// e2eTiers is the smallest ladder the config allows: two 144p tiers
	// that differ in frame rate, the first of them the link-preview tier
	// the webhook announcement needs.
	e2eTiers = `[{"height":144,"maxFps":10,"maxrateKbps":300,"og":true},{"height":144,"maxFps":5,"maxrateKbps":200}]`
)

// e2e is one running app and the handle the tests drive it through.
type e2e struct {
	t      *testing.T
	app    *server.App
	base   *testutil.Client
	nextIP atomic.Int32

	closeOnce sync.Once
}

// newE2E builds and starts the whole app. Requests come from 127.0.0.1,
// which is a trusted proxy, so every browser can claim its own address in
// X-Forwarded-For and the per-IP auth buckets stay per user.
func newE2E(t *testing.T, overrides map[string]string) *e2e {
	t.Helper()
	return startE2E(t, testutil.DatabaseURL(t), overrides)
}

func startE2E(t *testing.T, databaseURL string, overrides map[string]string) *e2e {
	t.Helper()
	requireFFmpeg(t)
	vars := map[string]string{
		"WEB_DIST_DIR":                 webDist(t),
		"ALLOY_REQUIRE_AUTH_TO_BROWSE": "false",
		"ALLOY_SETUP_TOKEN":            e2eSetupToken,
		"ALLOY_TRANSCODE_TIERS":        e2eTiers,
		"ALLOY_TRUSTED_PROXIES":        "127.0.0.1,::1",
		"PUBLIC_SERVER_URL":            e2ePublicURL,
	}
	for k, v := range overrides {
		vars[k] = v
	}
	e := testutil.Env(t, databaseURL, vars)
	t.Cleanup(server.SetSteamGridDBBaseURL(fakeSteamGridDB(t)))
	app, err := server.New(context.Background(), e, logx.Discard())
	if err != nil {
		t.Fatalf("build app: %v", err)
	}
	x := &e2e{t: t, app: app}
	t.Cleanup(x.close)
	if err := app.Start(context.Background()); err != nil {
		t.Fatalf("start app: %v", err)
	}
	x.base = testutil.Serve(t, app.Handler())
	return x
}

// close shuts the app down once; the test may do it before its cleanup.
func (x *e2e) close() { x.closeOnce.Do(x.app.Close) }

// browser is a fresh anonymous browser with its own cookie jar and client
// address.
func (x *e2e) browser() *testutil.Client {
	c := x.base.As(&http.Cookie{Name: "e2e_unused", Value: "x", Path: "/"})
	n := x.nextIP.Add(1)
	c.Header.Set("X-Forwarded-For", fmt.Sprintf("10.9.%d.%d", n/250, n%250+1))
	return c
}

// webShell is a minimal web build: the markers the server rewrites and
// nothing else.
const webShell = `<!doctype html>
<html><head>
<!-- alloy:head --><title>alloy</title><meta property="og:title" content="alloy" /><!-- /alloy:head -->
<script nonce="__ALLOY_CSP_NONCE__">/* theme */</script>
</head><body><div id="root"></div>
<!-- alloy:bootstrap --><script type="module" src="/assets/app.js"></script>
</body></html>
`

func webDist(t *testing.T) string {
	t.Helper()
	dir := t.TempDir()
	if err := os.MkdirAll(filepath.Join(dir, "assets"), 0o755); err != nil {
		t.Fatal(err)
	}
	if err := os.WriteFile(filepath.Join(dir, "index.html"), []byte(webShell), 0o644); err != nil {
		t.Fatal(err)
	}
	if err := os.WriteFile(filepath.Join(dir, "assets", "app.js"), []byte("console.log(1)"), 0o644); err != nil {
		t.Fatal(err)
	}
	return dir
}

// fakeSteamGridDB answers every SteamGridDB call with an empty success, so
// the app never reaches the real service.
func fakeSteamGridDB(t *testing.T) string {
	t.Helper()
	srv := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		w.Header().Set("Content-Type", "application/json")
		io.WriteString(w, `{"success":true,"data":[]}`) //nolint:errcheck
	}))
	t.Cleanup(srv.Close)
	return srv.URL
}

func requireFFmpeg(t *testing.T) {
	t.Helper()
	for _, bin := range []string{"ffmpeg", "ffprobe"} {
		if _, err := exec.LookPath(bin); err != nil {
			t.Skipf("%s is not on PATH; run the end-to-end tests inside `nix develop`", bin)
		}
	}
}

// Media inputs, generated once per test binary.

var (
	inputsOnce sync.Once
	inputsDir  string
	inputsErr  error
)

// inputs returns a directory holding video.mp4 (3 s, 256x144, 10 fps,
// H.264 + AAC) and shot.png (96x64).
func inputs(t *testing.T) string {
	t.Helper()
	requireFFmpeg(t)
	inputsOnce.Do(func() {
		inputsDir, inputsErr = os.MkdirTemp("", "alloy-e2e-inputs-")
		if inputsErr != nil {
			return
		}
		runs := [][]string{
			{"-f", "lavfi", "-i", "testsrc=size=256x144:rate=10:duration=3",
				"-f", "lavfi", "-i", "sine=frequency=440:duration=3",
				"-c:v", "libx264", "-pix_fmt", "yuv420p", "-c:a", "aac", "-shortest", "video.mp4"},
			{"-f", "lavfi", "-i", "testsrc=size=96x64:rate=1:duration=1", "-frames:v", "1", "shot.png"},
		}
		for _, args := range runs {
			ctx, cancel := context.WithTimeout(context.Background(), time.Minute)
			cmd := exec.CommandContext(ctx, "ffmpeg", append([]string{"-hide_banner", "-loglevel", "error", "-y"}, args...)...)
			cmd.Dir = inputsDir
			out, err := cmd.CombinedOutput()
			cancel()
			if err != nil {
				inputsErr = fmt.Errorf("ffmpeg %v: %v\n%s", args, err, out)
				return
			}
		}
	})
	if inputsErr != nil {
		t.Fatalf("generate media inputs: %v", inputsErr)
	}
	return inputsDir
}

func readInput(t *testing.T, name string) []byte {
	t.Helper()
	data, err := os.ReadFile(filepath.Join(inputs(t), name))
	if err != nil {
		t.Fatal(err)
	}
	return data
}

func TestMain(m *testing.M) {
	code := m.Run()
	if inputsDir != "" {
		os.RemoveAll(inputsDir)
	}
	os.Exit(code)
}

// eventually polls check until it reports done or the deadline passes.
// check returns a description of the state it saw, for the failure message.
func eventually(t *testing.T, timeout time.Duration, what string, check func() (bool, string)) {
	t.Helper()
	deadline := time.Now().Add(timeout)
	delay := 20 * time.Millisecond
	var last string
	for {
		done, state := check()
		if done {
			return
		}
		last = state
		if time.Now().After(deadline) {
			t.Fatalf("timed out after %s waiting for %s; last state: %s", timeout, what, last)
		}
		time.Sleep(delay)
		if delay < 250*time.Millisecond {
			delay *= 2
		}
	}
}

// Software authenticator: ES256, attestation "none", user presence and
// verification, backup eligible and backed up.

type authenticator struct {
	key     *ecdsa.PrivateKey
	credID  []byte
	counter uint32
}

func newAuthenticator(t *testing.T) *authenticator {
	t.Helper()
	key, err := ecdsa.GenerateKey(elliptic.P256(), rand.Reader)
	if err != nil {
		t.Fatal(err)
	}
	id := make([]byte, 16)
	rand.Read(id) //nolint:errcheck
	return &authenticator{key: key, credID: id}
}

func b64(b []byte) string { return base64.RawURLEncoding.EncodeToString(b) }

func (a *authenticator) id() string { return b64(a.credID) }

type cborMap []any

func cbor(v any) []byte {
	head := func(major byte, n uint64) []byte {
		m := major << 5
		switch {
		case n < 24:
			return []byte{m | byte(n)}
		case n <= 0xff:
			return []byte{m | 24, byte(n)}
		case n <= 0xffff:
			return binary.BigEndian.AppendUint16([]byte{m | 25}, uint16(n))
		}
		return binary.BigEndian.AppendUint32([]byte{m | 26}, uint32(n))
	}
	switch x := v.(type) {
	case int:
		if x < 0 {
			return head(1, uint64(-x-1))
		}
		return head(0, uint64(x))
	case []byte:
		return append(head(2, uint64(len(x))), x...)
	case string:
		return append(head(3, uint64(len(x))), x...)
	case cborMap:
		out := head(5, uint64(len(x)/2))
		for _, item := range x {
			out = append(out, cbor(item)...)
		}
		return out
	}
	panic("cbor: unsupported type")
}

func (a *authenticator) coseKey() []byte {
	pub := a.key.PublicKey
	return cbor(cborMap{1, 2, 3, -7, -1, 1, -2, pub.X.FillBytes(make([]byte, 32)), -3, pub.Y.FillBytes(make([]byte, 32))})
}

func (a *authenticator) authData(rpID string, attested bool) []byte {
	hash := sha256.Sum256([]byte(rpID))
	flags := byte(0x01 | 0x04 | 0x08 | 0x10) // UP, UV, BE, BS
	if attested {
		flags |= 0x40
	}
	out := append(append([]byte{}, hash[:]...), flags)
	out = binary.BigEndian.AppendUint32(out, a.counter)
	if attested {
		out = append(out, make([]byte, 16)...)
		out = binary.BigEndian.AppendUint16(out, uint16(len(a.credID)))
		out = append(out, a.credID...)
		out = append(out, a.coseKey()...)
	}
	return out
}

func clientData(typ, challenge string) []byte {
	raw, _ := json.Marshal(map[string]any{"type": typ, "challenge": challenge, "origin": e2ePublicURL, "crossOrigin": false})
	return raw
}

// ceremony is a started registration or authentication.
type ceremony struct {
	ChallengeID string `json:"challengeId"`
	Options     struct {
		Challenge string `json:"challenge"`
		RPID      string `json:"rpId"`
		RP        struct {
			ID string `json:"id"`
		} `json:"rp"`
	} `json:"options"`
}

func ceremonyOf(t *testing.T, res *testutil.Response) ceremony {
	t.Helper()
	var c ceremony
	res.JSON(t, &c)
	if c.ChallengeID == "" || c.Options.Challenge == "" {
		t.Fatalf("no ceremony in %s", res.Body)
	}
	return c
}

// register answers registration options.
func (a *authenticator) register(c ceremony) map[string]any {
	attObj := cbor(cborMap{"fmt", "none", "attStmt", cborMap{}, "authData", a.authData(c.Options.RP.ID, true)})
	return map[string]any{
		"challengeId": c.ChallengeID,
		"response": map[string]any{
			"id": a.id(), "rawId": a.id(), "type": "public-key", "clientExtensionResults": map[string]any{},
			"response": map[string]any{
				"clientDataJSON":    b64(clientData("webauthn.create", c.Options.Challenge)),
				"attestationObject": b64(attObj),
				"transports":        []string{"internal", "hybrid"},
			},
		},
	}
}

// assert answers authentication options, moving the signature counter on.
func (a *authenticator) assert(t *testing.T, c ceremony) map[string]any {
	t.Helper()
	a.counter++
	authData := a.authData(c.Options.RPID, false)
	clientJSON := clientData("webauthn.get", c.Options.Challenge)
	clientHash := sha256.Sum256(clientJSON)
	digest := sha256.Sum256(append(append([]byte{}, authData...), clientHash[:]...))
	sig, err := ecdsa.SignASN1(rand.Reader, a.key, digest[:])
	if err != nil {
		t.Fatal(err)
	}
	return map[string]any{
		"challengeId": c.ChallengeID,
		"response": map[string]any{
			"id": a.id(), "rawId": a.id(), "type": "public-key", "clientExtensionResults": map[string]any{},
			"response": map[string]any{
				"clientDataJSON":    b64(clientJSON),
				"authenticatorData": b64(authData),
				"signature":         b64(sig),
				"userHandle":        b64([]byte("user")),
			},
		},
	}
}

// Wire shapes the tests read. Only the fields they look at.

type sessionBody struct {
	Session struct {
		ID     string `json:"id"`
		UserID string `json:"userId"`
	} `json:"session"`
	User struct {
		ID       string `json:"id"`
		Username string `json:"username"`
		Role     string `json:"role"`
		Status   string `json:"status"`
	} `json:"user"`
}

type rendition struct {
	Name    string `json:"name"`
	Height  int    `json:"height"`
	Fps     int    `json:"fps"`
	Version string `json:"version"`
}

type clipBody struct {
	ID                  string      `json:"id"`
	AuthorID            string      `json:"authorId"`
	Title               string      `json:"title"`
	MediaKind           string      `json:"mediaKind"`
	Status              string      `json:"status"`
	Privacy             string      `json:"privacy"`
	FailureReason       *string     `json:"failureReason"`
	EncodeActive        bool        `json:"encodeActive"`
	EncodeProgress      int         `json:"encodeProgress"`
	PlaybackContentType string      `json:"playbackContentType"`
	SourceVersion       *string     `json:"sourceVersion"`
	SourceSizeBytes     *int64      `json:"sourceSizeBytes"`
	WaveformVersion     *string     `json:"waveformVersion"`
	ThumbVersion        *string     `json:"thumbVersion"`
	Renditions          []rendition `json:"renditions"`
	DurationMs          *int64      `json:"durationMs"`
	Width               *int        `json:"width"`
	Height              *int        `json:"height"`
	TrimStartMs         *int64      `json:"trimStartMs"`
	TrimEndMs           *int64      `json:"trimEndMs"`
	ViewCount           int64       `json:"viewCount"`
	PublishedAt         *string     `json:"publishedAt"`
	GameID              *string     `json:"gameId"`
	Tags                []string    `json:"tags"`
}

func (c clipBody) state() string {
	reason := ""
	if c.FailureReason != nil {
		reason = " failure=" + *c.FailureReason
	}
	return fmt.Sprintf("status=%s encodeActive=%v progress=%d renditions=%d%s",
		c.Status, c.EncodeActive, c.EncodeProgress, len(c.Renditions), reason)
}

func (c clipBody) rendition(name string) (rendition, bool) {
	for _, r := range c.Renditions {
		if r.Name == name {
			return r, true
		}
	}
	return rendition{}, false
}

type pageBody struct {
	Items      []json.RawMessage `json:"items"`
	NextCursor *string           `json:"nextCursor"`
}

// ids returns the "id" of every item.
func (p pageBody) ids(t *testing.T) []string {
	t.Helper()
	var out []string
	for _, raw := range p.Items {
		var item struct {
			ID string `json:"id"`
		}
		if err := json.Unmarshal(raw, &item); err != nil {
			t.Fatalf("decode page item: %v", err)
		}
		out = append(out, item.ID)
	}
	return out
}

func contains(list []string, s string) bool {
	for _, item := range list {
		if item == s {
			return true
		}
	}
	return false
}

// listIDs GETs a list operation and returns the item ids.
func listIDs(t *testing.T, c *testutil.Client, path, operationID string) []string {
	t.Helper()
	res := spectest.Check(t, c.Get(path).Expect(t, 200), operationID)
	var page pageBody
	res.JSON(t, &page)
	return page.ids(t)
}

func cookieOf(res *testutil.Response, name string) *http.Cookie {
	var found *http.Cookie
	for _, c := range res.Cookies() {
		if c.Name == name {
			found = c
		}
	}
	return found
}

func expectCode(t *testing.T, res *testutil.Response, status int, code string) *testutil.Response {
	t.Helper()
	res.Expect(t, status)
	if got := res.ErrorCode(); got != code {
		t.Fatalf("%s %s: error code %q, want %q (%s)", res.Request.Method, res.Request.URL.Path, got, code, res.Body)
	}
	return res
}

// clipFiles lists the stored files of a clip in every storage namespace.
func (x *e2e) clipFiles(clipID string) []string {
	var out []string
	st := x.app.Env.Storage
	for _, root := range []string{st.ClipsPath, st.ThumbnailsPath} {
		filepath.WalkDir(root, func(path string, d fs.DirEntry, err error) error { //nolint:errcheck
			if err == nil && !d.IsDir() && strings.Contains(path, clipID) {
				out = append(out, strings.TrimPrefix(path, root))
			}
			return nil
		})
	}
	return out
}

// userFiles lists the stored assets (avatar, banner) of a user.
func (x *e2e) userFiles(userID string) []string {
	var out []string
	root := x.app.Env.Storage.AssetsPath
	filepath.WalkDir(root, func(path string, d fs.DirEntry, err error) error { //nolint:errcheck
		if err == nil && !d.IsDir() && strings.Contains(path, userID) {
			out = append(out, strings.TrimPrefix(path, root))
		}
		return nil
	})
	return out
}

// Server-sent events.

type sseEvent struct {
	Name string
	Data string
}

type sseStream struct {
	Header http.Header
	events chan sseEvent
	cancel context.CancelFunc
	done   chan struct{}
	// seen keeps every event read so far, for failure messages.
	mu   sync.Mutex
	seen []sseEvent
}

// openStream opens an event stream as browser c and reads it in the
// background until the test ends or the server closes it.
func openStream(t *testing.T, c *testutil.Client, path string) *sseStream {
	t.Helper()
	ctx, cancel := context.WithCancel(context.Background())
	req, err := http.NewRequestWithContext(ctx, http.MethodGet, c.BaseURL+path, nil)
	if err != nil {
		t.Fatal(err)
	}
	for name, values := range c.Header {
		req.Header[name] = values
	}
	req.Header.Set("Accept", "text/event-stream")
	res, err := c.HTTP.Do(req)
	if err != nil {
		cancel()
		t.Fatalf("open %s: %v", path, err)
	}
	if res.StatusCode != 200 {
		body, _ := io.ReadAll(res.Body)
		res.Body.Close()
		cancel()
		t.Fatalf("open %s: status %d: %s", path, res.StatusCode, body)
	}
	s := &sseStream{Header: res.Header, events: make(chan sseEvent, 1024), cancel: cancel, done: make(chan struct{})}
	go func() {
		defer close(s.done)
		defer close(s.events)
		defer res.Body.Close()
		scanner := bufio.NewScanner(res.Body)
		scanner.Buffer(make([]byte, 64<<10), 4<<20)
		var ev sseEvent
		for scanner.Scan() {
			line := scanner.Text()
			switch {
			case line == "":
				if ev.Name != "" || ev.Data != "" {
					s.mu.Lock()
					s.seen = append(s.seen, ev)
					s.mu.Unlock()
					s.events <- ev
				}
				ev = sseEvent{}
			case strings.HasPrefix(line, "event:"):
				ev.Name = strings.TrimSpace(strings.TrimPrefix(line, "event:"))
			case strings.HasPrefix(line, "data:"):
				ev.Data += strings.TrimPrefix(strings.TrimPrefix(line, "data:"), " ")
			}
		}
	}()
	t.Cleanup(s.close)
	return s
}

func (s *sseStream) close() {
	s.cancel()
	<-s.done
}

// next returns the next event, or fails the test after timeout.
func (s *sseStream) next(t *testing.T, timeout time.Duration) (sseEvent, bool) {
	t.Helper()
	select {
	case ev, ok := <-s.events:
		return ev, ok
	case <-time.After(timeout):
		t.Fatalf("no event within %s; events so far: %s", timeout, s.history())
		return sseEvent{}, false
	}
}

// waitFor reads events until match accepts one, and returns the events read
// up to and including it.
func (s *sseStream) waitFor(t *testing.T, timeout time.Duration, what string, match func(sseEvent) bool) []sseEvent {
	t.Helper()
	deadline := time.After(timeout)
	var read []sseEvent
	for {
		select {
		case ev, ok := <-s.events:
			if !ok {
				t.Fatalf("stream closed while waiting for %s; events: %s", what, s.history())
			}
			read = append(read, ev)
			if match(ev) {
				return read
			}
		case <-deadline:
			t.Fatalf("timed out after %s waiting for %s; events: %s", timeout, what, s.history())
		}
	}
}

func (s *sseStream) history() string {
	s.mu.Lock()
	defer s.mu.Unlock()
	var b strings.Builder
	for _, ev := range s.seen {
		data := ev.Data
		if len(data) > 160 {
			data = data[:160] + "…"
		}
		fmt.Fprintf(&b, "\n  %s: %s", ev.Name, data)
	}
	return b.String()
}

// Webhook receiver.

type delivery struct {
	Header http.Header
	Body   []byte
}

type webhookReceiver struct {
	srv *httptest.Server
	mu  sync.Mutex
	got []delivery
	// failEvent is answered 503 with Retry-After: 1 while failures > 0.
	failEvent string
	failures  int
}

// failNext makes the next n deliveries of event fail with a retry hint.
func (w *webhookReceiver) failNext(event string, n int) {
	w.mu.Lock()
	defer w.mu.Unlock()
	w.failEvent, w.failures = event, n
}

func newWebhookReceiver(t *testing.T) *webhookReceiver {
	t.Helper()
	w := &webhookReceiver{}
	w.srv = httptest.NewServer(http.HandlerFunc(func(rw http.ResponseWriter, r *http.Request) {
		body, _ := io.ReadAll(r.Body)
		w.mu.Lock()
		w.got = append(w.got, delivery{Header: r.Header.Clone(), Body: body})
		fail := w.failures > 0 && r.Header.Get("X-Alloy-Event") == w.failEvent
		if fail {
			w.failures--
		}
		w.mu.Unlock()
		if fail {
			rw.Header().Set("Retry-After", "1")
			http.Error(rw, "try again", http.StatusServiceUnavailable)
			return
		}
		rw.WriteHeader(http.StatusNoContent)
	}))
	t.Cleanup(w.srv.Close)
	return w
}

func (w *webhookReceiver) deliveries() []delivery {
	w.mu.Lock()
	defer w.mu.Unlock()
	return append([]delivery(nil), w.got...)
}

// byEvent returns the deliveries with X-Alloy-Event event.
func (w *webhookReceiver) byEvent(event string) []delivery {
	var out []delivery
	for _, d := range w.deliveries() {
		if d.Header.Get("X-Alloy-Event") == event {
			out = append(out, d)
		}
	}
	return out
}

func signatureOf(secret string, body []byte) string {
	mac := hmac.New(sha256.New, []byte(secret))
	mac.Write(body)
	return "sha256=" + hex.EncodeToString(mac.Sum(nil))
}
