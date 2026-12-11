package accounts

import (
	"bytes"
	"context"
	"errors"
	"image"
	"image/color"
	"image/png"
	"io"
	"net/http"
	"net/http/httptest"
	"os"
	"os/exec"
	"strings"
	"sync"
	"sync/atomic"
	"testing"
	"time"

	"github.com/jackc/pgx/v5/pgxpool"

	"github.com/zekurio/alloy/server/internal/config"
	"github.com/zekurio/alloy/server/internal/identity"
	"github.com/zekurio/alloy/server/internal/logx"
	"github.com/zekurio/alloy/server/internal/media"
	"github.com/zekurio/alloy/server/internal/oidc"
	"github.com/zekurio/alloy/server/internal/storage"
	"github.com/zekurio/alloy/server/internal/testutil"
)

func TestDeletionStateSharesOneRun(t *testing.T) {
	s := NewDeletionState()
	release := make(chan struct{})
	started := make(chan struct{})
	var runs atomic.Int32
	op := func(ctx context.Context) (DeletionResult, error) {
		if runs.Add(1) == 1 {
			close(started)
		}
		<-release
		return AccountDeleted, nil
	}

	var wg sync.WaitGroup
	results := make([]DeletionResult, 3)
	errs := make([]error, 3)
	wg.Add(1)
	go func() {
		defer wg.Done()
		results[0], errs[0] = s.Run(context.Background(), "u", op)
	}()
	<-started
	for i := 1; i < 3; i++ {
		wg.Add(1)
		go func() {
			defer wg.Done()
			results[i], errs[i] = s.Run(context.Background(), "u", func(context.Context) (DeletionResult, error) {
				t.Error("a joining caller ran its own deletion")
				return AccountNotFound, nil
			})
		}()
	}
	// Reactivations are refused while the run lasts; other accounts are not.
	if ok, _ := s.WithInactive("u", func() error { t.Error("guarded fn ran"); return nil }); ok {
		t.Fatal("WithInactive allowed during a deletion")
	}
	if ok, err := s.WithInactive("other", func() error { return nil }); !ok || err != nil {
		t.Fatal("another account was blocked")
	}
	waitFor(t, func() bool { return s.joined("u") == 2 })
	close(release)
	wg.Wait()
	for i := range results {
		if results[i] != AccountDeleted || errs[i] != nil {
			t.Fatalf("caller %d: %v %v", i, results[i], errs[i])
		}
	}
	if runs.Load() != 1 {
		t.Fatalf("%d runs", runs.Load())
	}
	if s.Active("u") {
		t.Fatal("run still registered")
	}
	// A later deletion is a new run.
	if _, err := s.Run(context.Background(), "u", func(context.Context) (DeletionResult, error) { runs.Add(1); return AccountNotFound, nil }); err != nil || runs.Load() != 2 {
		t.Fatal("no new run after the first finished")
	}
}

func TestDeletionStateWaitsForActivities(t *testing.T) {
	s := NewDeletionState()
	inside := make(chan struct{})
	release := make(chan struct{})
	go func() {
		s.WithInactive("u", func() error { //nolint:errcheck
			close(inside)
			<-release
			return nil
		})
	}()
	<-inside

	var ran atomic.Bool
	runDone := make(chan struct{})
	go func() {
		defer close(runDone)
		s.Run(context.Background(), "u", func(context.Context) (DeletionResult, error) { //nolint:errcheck
			ran.Store(true)
			return AccountDeleted, nil
		})
	}()
	time.Sleep(50 * time.Millisecond)
	if ran.Load() {
		t.Fatal("deletion started while a guarded mutation ran")
	}
	if ok, _ := s.WithInactive("u", func() error { return nil }); ok {
		t.Fatal("a new guarded mutation started after the deletion was registered")
	}
	close(release)
	<-runDone
	if !ran.Load() {
		t.Fatal("deletion never ran")
	}
}

func waitFor(t *testing.T, cond func() bool) {
	t.Helper()
	deadline := time.Now().Add(10 * time.Second)
	for !cond() {
		if time.Now().After(deadline) {
			t.Fatal("condition not reached")
		}
		time.Sleep(time.Millisecond)
	}
}

func TestDeletionStateJoinerContext(t *testing.T) {
	s := NewDeletionState()
	release := make(chan struct{})
	started := make(chan struct{})
	go s.Run(context.Background(), "u", func(context.Context) (DeletionResult, error) { //nolint:errcheck
		close(started)
		<-release
		return AccountDeleted, nil
	})
	<-started
	ctx, cancel := context.WithCancel(context.Background())
	cancel()
	if _, err := s.Run(ctx, "u", nil); !errors.Is(err, context.Canceled) {
		t.Fatalf("joiner with a cancelled context: %v", err)
	}
	close(release)
}

func TestArchiveEntryName(t *testing.T) {
	cases := []struct{ id, title, contentType, want string }{
		{"id1", "  My clip  ", "video/mp4", "My clip.mp4"},
		{"id2", `a/b\c`, "image/png", "a-b-c.png"},
		{"id3", `x??*:y`, "image/jpeg", "x-y.jpg"},
		{"id4", `"<quoted>"|`, "image/webp", "-quoted-.webp"},
		{"id5", "   ", "video/mp4", "id5.mp4"},
		{"id6", "100% fun", "application/octet-stream", "100- fun.bin"},
		{"id7", "émoji 🎮", "", "émoji 🎮.bin"},
	}
	for _, tc := range cases {
		if got := ArchiveEntryName(tc.id, tc.title, tc.contentType); got != tc.want {
			t.Errorf("ArchiveEntryName(%q) = %q, want %q", tc.title, got, tc.want)
		}
	}
}

func TestConditionalUploadMatches(t *testing.T) {
	url := "/api/v1/assets/users/x?v=1"
	other := "/api/v1/assets/users/y?v=2"
	cases := []struct {
		name     string
		current  *string
		revision string
		expected *AssetExpectation
		want     bool
	}{
		{"unconditional", &url, "r1", nil, true},
		{"same", &url, "r1", &AssetExpectation{CurrentURL: &url, Revision: "r1"}, true},
		{"both empty", nil, "r1", &AssetExpectation{Revision: "r1"}, true},
		{"revision moved", nil, "r2", &AssetExpectation{Revision: "r1"}, false},
		{"url appeared", &url, "r1", &AssetExpectation{Revision: "r1"}, false},
		{"url changed", &other, "r1", &AssetExpectation{CurrentURL: &url, Revision: "r1"}, false},
	}
	for _, tc := range cases {
		if got := ConditionalUploadMatches(tc.current, tc.revision, tc.expected); got != tc.want {
			t.Errorf("%s: got %v", tc.name, got)
		}
	}
}

func TestParseThemeInput(t *testing.T) {
	input, err := ParseThemeInput([]byte(`{"name":" N ","guided":false,"extra":1,
		"variants":[{"id":"a","name":"  V ","appearance":"light","colors":{"text":"#000000","background":"#ffffff"}}]}`), "request body")
	if err != nil {
		t.Fatal(err)
	}
	if input.Name != "N" || *input.Variants[0].Name != "V" || *input.Variants[0].Colors.Text != "#000000" {
		t.Fatalf("parsed %+v", input)
	}
	for _, body := range []string{
		`{"name":"N","variants":[{"id":"a","name":null,"appearance":"light","colors":{}}]}`,               // guided missing
		`{"name":"N","guided":true,"variants":[{"id":"a","appearance":"light","colors":{}}]}`,             // name missing
		`{"name":"N","guided":true,"variants":[{"id":"a","name":"","appearance":"light","colors":{}}]}`,   // empty name
		`{"name":"N","guided":true,"variants":[{"id":"A","name":null,"appearance":"light","colors":{}}]}`, // bad id
		`{"name":"N","guided":true,"variants":[{"id":"a","name":null,"appearance":"dim","colors":{}}]}`,   // bad appearance
		`{"name":"N","guided":true,"variants":[{"id":"a","name":null,"appearance":"dark","colors":{"text":null}}]}`,
		`{"name":"` + strings.Repeat("x", 49) + `","guided":true,"variants":[{"id":"a","name":null,"appearance":"dark","colors":{}}]}`,
		`{"name":5}`,
	} {
		if _, err := ParseThemeInput([]byte(body), "request body"); err == nil {
			t.Errorf("accepted %s", body)
		}
	}
}

// ---- Database-backed tests ----

type domainFixture struct {
	pool     *pgxpool.Pool
	storage  *storage.Storage
	accounts *Service
}

func newDomainFixture(t *testing.T, avatars *oidc.AvatarFetcher) *domainFixture {
	t.Helper()
	if _, err := exec.LookPath("ffmpeg"); err != nil {
		t.Skip("ffmpeg not on PATH")
	}
	ctx := context.Background()
	pool := testutil.DB(t)
	e := testutil.Env(t, "postgres://unused", nil)
	cfg, err := config.Load(ctx, pool, e, logx.Discard())
	if err != nil {
		t.Fatal(err)
	}
	store, err := storage.New(e.Storage, pool, logx.Discard())
	if err != nil {
		t.Fatal(err)
	}
	tools := media.NewTools(e.Transcode)
	tools.Logger = logx.Discard()
	sessions := testutil.Sessions(pool)
	id := identity.New(identity.Options{Pool: pool, Settings: cfg, Sessions: sessions, Log: logx.Discard()})
	return &domainFixture{
		pool:    pool,
		storage: store,
		accounts: New(Options{
			Pool: pool, Settings: cfg, Storage: store, Media: tools, Identity: id,
			Clips:   ClipDeleterFunc(func(context.Context, string) (bool, error) { return false, nil }),
			Avatars: avatars, TempDir: t.TempDir(), Log: logx.Discard(),
		}),
	}
}

func pngData(t *testing.T) []byte {
	t.Helper()
	img := image.NewRGBA(image.Rect(0, 0, 20, 20))
	for i := range img.Pix {
		img.Pix[i] = byte(i)
	}
	img.Set(0, 0, color.White)
	var buf bytes.Buffer
	if err := png.Encode(&buf, img); err != nil {
		t.Fatal(err)
	}
	return buf.Bytes()
}

func (f *domainFixture) userImage(t *testing.T, userID string) *string {
	t.Helper()
	var image *string
	if err := f.pool.QueryRow(context.Background(), `select image from "user" where id = $1`, userID).Scan(&image); err != nil {
		t.Fatal(err)
	}
	return image
}

func TestSyncOAuthAvatar(t *testing.T) {
	data := pngData(t)
	var hits atomic.Int32
	server := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		hits.Add(1)
		switch r.URL.Path {
		case "/avatar.png":
			w.Header().Set("Content-Type", "image/png")
			w.Write(data) //nolint:errcheck
		case "/gif":
			w.Header().Set("Content-Type", "image/gif")
			w.Write([]byte("GIF89a....")) //nolint:errcheck
		default:
			http.NotFound(w, r)
		}
	}))
	defer server.Close()
	// Private addresses allowed, since the test server is on loopback.
	f := newDomainFixture(t, oidc.NewAvatarFetcher(true))
	ctx := context.Background()

	user := testutil.CreateUser(t, f.pool, testutil.UserOptions{})
	if err := f.accounts.SyncOAuthAvatar(ctx, user.ID, server.URL+"/avatar.png"); err != nil {
		t.Fatal(err)
	}
	image := f.userImage(t, user.ID)
	if image == nil || !strings.HasPrefix(*image, storage.UserAssetPathPrefix) {
		t.Fatalf("avatar not set: %v", image)
	}

	// An account with an avatar is left alone, without a download.
	before := hits.Load()
	if err := f.accounts.SyncOAuthAvatar(ctx, user.ID, server.URL+"/avatar.png"); err != nil {
		t.Fatal(err)
	}
	if hits.Load() != before || *f.userImage(t, user.ID) != *image {
		t.Fatal("existing avatar replaced")
	}

	// An unsupported image is skipped; a failed download is an error the
	// syncer only logs.
	other := testutil.CreateUser(t, f.pool, testutil.UserOptions{})
	if err := f.accounts.SyncOAuthAvatar(ctx, other.ID, server.URL+"/gif"); err != nil {
		t.Fatalf("unsupported avatar: %v", err)
	}
	if err := f.accounts.SyncOAuthAvatar(ctx, other.ID, server.URL+"/missing"); err == nil {
		t.Fatal("404 avatar not reported")
	}
	f.accounts.AvatarSyncer()(ctx, other.ID, server.URL+"/missing")
	if f.userImage(t, other.ID) != nil {
		t.Fatal("avatar set from a failed sync")
	}

	// The guarded fetcher refuses loopback.
	guarded := newDomainFixture(t, oidc.NewAvatarFetcher(false))
	third := testutil.CreateUser(t, guarded.pool, testutil.UserOptions{})
	before = hits.Load()
	if err := guarded.accounts.SyncOAuthAvatar(ctx, third.ID, server.URL+"/avatar.png"); err != nil {
		t.Fatalf("non-public address: %v", err)
	}
	if hits.Load() != before || guarded.userImage(t, third.ID) != nil {
		t.Fatal("guarded fetcher reached loopback")
	}
}

// A conditional upload whose expectation went stale stores nothing on the
// row and queues its own object.
func TestUploadUserAssetConditionalRejection(t *testing.T) {
	f := newDomainFixture(t, nil)
	ctx := context.Background()
	user := testutil.CreateUser(t, f.pool, testutil.UserOptions{})
	path := t.TempDir() + "/a.png"
	if err := os.WriteFile(path, pngData(t), 0o644); err != nil {
		t.Fatal(err)
	}
	image := &SpooledImage{Path: path, Size: int64(len(pngData(t))), ContentType: media.ContentTypePNG}

	got, err := f.accounts.UploadUserAsset(ctx, user.ID, storage.AssetAvatar, image, &AssetExpectation{Revision: "stale"})
	if err != nil {
		t.Fatal(err)
	}
	if got.Image != nil || f.userImage(t, user.ID) != nil {
		t.Fatal("stale conditional upload landed")
	}
	var reason, source string
	err = f.pool.QueryRow(ctx,
		`select reason, source_type from storage_deletion where namespace = 'assets' and next_attempt_at <= now()`,
	).Scan(&reason, &source)
	if err != nil {
		t.Fatalf("rejected object not queued: %v", err)
	}
	if reason != "conditional user asset upload rejected" || source != storage.SourcePrewrite {
		t.Fatalf("queued %q from %q", reason, source)
	}
}

func TestDeleteUserAccountNotFound(t *testing.T) {
	f := newDomainFixture(t, nil)
	result, err := f.accounts.DeleteUserAccount(context.Background(), "00000000-0000-4000-8000-000000000000", identity.DisabledByAdministrator)
	if err != nil || result != AccountNotFound {
		t.Fatalf("got %v %v", result, err)
	}
}

// failingWriter fails once more than limit bytes were written, like a
// response whose client went away.
type failingWriter struct {
	limit, written int
}

var errClientGone = errors.New("client gone")

func (w *failingWriter) Write(p []byte) (int, error) {
	if w.written+len(p) > w.limit {
		return 0, errClientGone
	}
	w.written += len(p)
	return len(p), nil
}

func TestWriteClipsArchiveStops(t *testing.T) {
	f := newDomainFixture(t, nil)
	ctx := context.Background()
	user := testutil.CreateUser(t, f.pool, testutil.UserOptions{})
	for i := range 3 {
		var id string
		if err := f.pool.QueryRow(ctx,
			`insert into clip (author_id, title, created_at) values ($1, 'c', now() + make_interval(secs => $2)) returning id`,
			user.ID, i).Scan(&id); err != nil {
			t.Fatal(err)
		}
		key := storage.ClipAssetDir(id) + "/source.mp4"
		if _, err := f.storage.Clips.Put(key, bytes.NewReader(bytes.Repeat([]byte{byte(i)}, 100_000))); err != nil {
			t.Fatal(err)
		}
		if _, err := f.pool.Exec(ctx, `update clip set source_key = $2, source_content_type = 'video/mp4' where id = $1`, id, key); err != nil {
			t.Fatal(err)
		}
	}

	var full bytes.Buffer
	if err := f.accounts.WriteClipsArchive(ctx, user.ID, &full); err != nil {
		t.Fatal(err)
	}
	w := &failingWriter{limit: 150_000}
	if err := f.accounts.WriteClipsArchive(ctx, user.ID, w); !errors.Is(err, errClientGone) {
		t.Fatalf("failed write: %v", err)
	}
	if w.written >= full.Len() {
		t.Fatal("archive kept going after the client left")
	}

	cancelled, cancel := context.WithCancel(ctx)
	cancel()
	if err := f.accounts.WriteClipsArchive(cancelled, user.ID, io.Discard); err == nil {
		t.Fatal("cancelled archive did not stop")
	}
}

func (s *DeletionState) joined(userID string) int {
	s.mu.Lock()
	defer s.mu.Unlock()
	if run := s.active[userID]; run != nil {
		return run.joined
	}
	return 0
}
