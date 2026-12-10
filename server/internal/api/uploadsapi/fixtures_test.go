package uploadsapi

import (
	"bytes"
	"context"
	"encoding/binary"
	"image"
	"image/color"
	"image/png"
	"io"
	"io/fs"
	"net/http"
	"os"
	"os/exec"
	"path/filepath"
	"strconv"
	"sync"
	"testing"
	"time"

	"github.com/jackc/pgx/v5"
	"github.com/jackc/pgx/v5/pgxpool"

	"github.com/zekurio/alloy/server/internal/auth"
	"github.com/zekurio/alloy/server/internal/clips"
	"github.com/zekurio/alloy/server/internal/config"
	"github.com/zekurio/alloy/server/internal/db"
	"github.com/zekurio/alloy/server/internal/games"
	"github.com/zekurio/alloy/server/internal/httpx"
	"github.com/zekurio/alloy/server/internal/logx"
	"github.com/zekurio/alloy/server/internal/media"
	"github.com/zekurio/alloy/server/internal/spectest"
	"github.com/zekurio/alloy/server/internal/storage"
	"github.com/zekurio/alloy/server/internal/testutil"
	"github.com/zekurio/alloy/server/internal/uploads"
)

// fakeMedia stands in for the media queue: it records requests on the row
// the way the real one does (encode_request_id) and counts wakes.
type fakeMedia struct {
	mu        sync.Mutex
	requested []string
	wakes     int
	stopped   []string
}

func (f *fakeMedia) RequestClipMedia(ctx context.Context, tx pgx.Tx, clipID string, force bool) (bool, error) {
	tag, err := tx.Exec(ctx, `update clip set encode_request_id = gen_random_uuid(), encode_request_force = $2 where id = $1`, clipID, force)
	if err != nil {
		return false, err
	}
	f.mu.Lock()
	f.requested = append(f.requested, clipID)
	f.mu.Unlock()
	return tag.RowsAffected() > 0, nil
}

func (f *fakeMedia) WakeClipMediaWorker() {
	f.mu.Lock()
	f.wakes++
	f.mu.Unlock()
}

func (f *fakeMedia) WithClipMediaStopped(_ context.Context, clipID string, fn func() error) error {
	f.mu.Lock()
	f.stopped = append(f.stopped, clipID)
	f.mu.Unlock()
	return fn()
}

func (f *fakeMedia) snapshot() (requested []string, wakes int) {
	f.mu.Lock()
	defer f.mu.Unlock()
	return append([]string{}, f.requested...), f.wakes
}

// fakeAccounts marks users whose account deletion is in progress.
type fakeAccounts struct {
	mu       sync.Mutex
	deleting map[string]bool
}

func (f *fakeAccounts) WithInactive(userID string, operation func() error) (bool, error) {
	f.mu.Lock()
	deleting := f.deleting[userID]
	f.mu.Unlock()
	if deleting {
		return false, nil
	}
	return true, operation()
}

type fixture struct {
	t        *testing.T
	pool     *pgxpool.Pool
	cfg      *config.Store
	storage  *storage.Storage
	uploads  *uploads.Service
	media    *fakeMedia
	accounts *fakeAccounts
	tools    *media.Tools
	client   *testutil.Client
	// handler is what client talks to, for tests that need their own
	// server.
	handler http.Handler
}

func setup(t *testing.T) *fixture {
	t.Helper()
	ctx := context.Background()
	url := testutil.DatabaseURL(t)
	pool, err := db.Open(ctx, url, 16)
	if err != nil {
		t.Fatalf("open database: %v", err)
	}
	t.Cleanup(pool.Close)
	e := testutil.Env(t, url, nil)
	cfg, err := config.Load(ctx, pool, e, logx.Discard())
	if err != nil {
		t.Fatalf("load config: %v", err)
	}
	st, err := storage.New(e.Storage, pool, logx.Discard())
	if err != nil {
		t.Fatalf("storage: %v", err)
	}
	t.Cleanup(st.Deletions.Stop)
	gameService := games.New(games.Options{Pool: pool, Logger: logx.Discard()})
	t.Cleanup(gameService.Close)
	tools := media.NewTools(e.Transcode)
	tools.Logger = logx.Discard()
	fm := &fakeMedia{}
	accounts := &fakeAccounts{deleting: map[string]bool{}}
	svc := uploads.New(uploads.Options{
		Pool:     pool,
		Storage:  st,
		Config:   cfg,
		Games:    gameService,
		Hub:      clips.NewHub(pool, logx.Discard()),
		Tools:    tools,
		Media:    fm,
		Accounts: accounts,
		Logger:   logx.Discard(),
	})
	t.Cleanup(svc.Stop)
	sessions := testutil.Sessions(pool)
	router := httpx.NewRouter("/api/v1")
	New(Deps{Sessions: sessions, Uploads: svc}).Register(router)
	spectest.AssertRoutesInSpec(t, router.Routes())
	return &fixture{
		t:        t,
		pool:     pool,
		cfg:      cfg,
		storage:  st,
		uploads:  svc,
		media:    fm,
		accounts: accounts,
		tools:    tools,
		client:   testutil.Serve(t, sessions.Attach(router)),
		handler:  sessions.Attach(router),
	}
}

// user creates an account and a client signed in as it.
func (f *fixture) user(opts testutil.UserOptions) (auth.User, *testutil.Client) {
	f.t.Helper()
	u := testutil.CreateUser(f.t, f.pool, opts)
	return u, f.client.As(testutil.SessionCookie(f.t, f.pool, u.ID))
}

func (f *fixture) exec(sql string, args ...any) {
	f.t.Helper()
	if _, err := f.pool.Exec(context.Background(), sql, args...); err != nil {
		f.t.Fatalf("exec %q: %v", sql, err)
	}
}

func (f *fixture) setQuota(userID string, quota int64) {
	f.t.Helper()
	f.exec(`update "user" set storage_quota_bytes = $2 where id = $1`, userID, quota)
}

func (f *fixture) clipStatus(clipID string) string {
	f.t.Helper()
	var status string
	err := f.pool.QueryRow(context.Background(), `select status from clip where id = $1`, clipID).Scan(&status)
	if db.IsNoRows(err) {
		return ""
	}
	if err != nil {
		f.t.Fatal(err)
	}
	return status
}

func (f *fixture) ticket(clipID string) *uploads.Ticket {
	f.t.Helper()
	ticket, err := uploads.SelectVideoTicket(context.Background(), f.pool, clipID, "")
	if err != nil {
		f.t.Fatal(err)
	}
	return ticket
}

// waitDeletions starts the deletion worker and waits until the ledger has
// nothing due.
func (f *fixture) waitDeletions() {
	f.t.Helper()
	ctx := context.Background()
	if err := f.storage.Deletions.Start(ctx); err != nil {
		f.t.Fatal(err)
	}
	f.storage.Deletions.Wake()
	deadline := time.Now().Add(15 * time.Second)
	for {
		var n int
		if err := f.pool.QueryRow(ctx, `select count(*) from storage_deletion where next_attempt_at <= now()`).Scan(&n); err != nil {
			f.t.Fatal(err)
		}
		if n == 0 {
			return
		}
		if time.Now().After(deadline) {
			f.t.Fatalf("%d deletions still due", n)
		}
		time.Sleep(20 * time.Millisecond)
	}
}

// filesUnder lists the regular files below a directory of a store root.
func filesUnder(t *testing.T, root, dir string) []string {
	t.Helper()
	var files []string
	err := filepath.WalkDir(filepath.Join(root, dir), func(path string, entry fs.DirEntry, err error) error {
		if err != nil {
			if os.IsNotExist(err) {
				return nil
			}
			return err
		}
		if entry.Type().IsRegular() {
			files = append(files, path)
		}
		return nil
	})
	if err != nil {
		t.Fatal(err)
	}
	return files
}

type createBody map[string]any

func videoBody(size int64) createBody {
	return createBody{"contentType": "video/mp4", "sizeBytes": size, "title": "  My clip  "}
}

// create sends createClip and returns the response.
func create(t *testing.T, c *testutil.Client, body createBody) *testutil.Response {
	t.Helper()
	return c.Do("POST", "/api/v1/clips", map[string]any(body))
}

// createOK creates a clip and returns its id.
func createOK(t *testing.T, c *testutil.Client, body createBody) string {
	t.Helper()
	res := spectest.Check(t, create(t, c, body).Expect(t, http.StatusCreated), "createClip")
	var out struct {
		ClipID string `json:"clipId"`
	}
	res.JSON(t, &out)
	return out.ClipID
}

func putPart(c *testutil.Client, clipID string, part int, body any) *testutil.Response {
	return c.Do("PUT", "/api/v1/clips/"+clipID+"/upload/parts/"+strconv.Itoa(part), body, "Content-Type", "application/octet-stream")
}

// chunked hides a body's length so the client sends it chunked.
func chunked(data []byte) io.Reader { return io.MultiReader(bytes.NewReader(data)) }

// uploadSmall creates a clip of data's size, sends it as one part and
// completes it.
func uploadSmall(t *testing.T, c *testutil.Client, data []byte) string {
	t.Helper()
	id := createOK(t, c, videoBody(int64(len(data))))
	spectest.Check(t, putPart(c, id, 1, data).Expect(t, http.StatusNoContent), "uploadClipPart")
	spectest.Check(t, c.Do("POST", "/api/v1/clips/"+id+"/upload/complete", nil).Expect(t, http.StatusNoContent), "completeClipUpload")
	return id
}

func requireFFmpeg(t *testing.T) {
	t.Helper()
	if _, err := exec.LookPath("ffmpeg"); err != nil {
		t.Skip("ffmpeg not on PATH")
	}
	if _, err := exec.LookPath("ffprobe"); err != nil {
		t.Skip("ffprobe not on PATH")
	}
}

// makeMP4 writes a short real MP4 (with the moov atom first) and returns
// its path.
func makeMP4(t *testing.T, dir string, seconds int) string {
	t.Helper()
	requireFFmpeg(t)
	out := filepath.Join(dir, "clip.mp4")
	cmd := exec.Command("ffmpeg", "-hide_banner", "-loglevel", "error", "-y",
		"-f", "lavfi", "-i", "testsrc=size=320x240:rate=25:duration="+strconv.Itoa(seconds),
		"-f", "lavfi", "-i", "sine=frequency=440:duration="+strconv.Itoa(seconds),
		"-c:v", "libx264", "-pix_fmt", "yuv420p", "-c:a", "aac", "-shortest",
		"-movflags", "+faststart", out)
	if output, err := cmd.CombinedOutput(); err != nil {
		t.Fatalf("ffmpeg: %v\n%s", err, output)
	}
	return out
}

// padMP4 appends a top-level free box so the file grows to at least size
// bytes and stays a valid MP4.
func padMP4(t *testing.T, path string, size int64) {
	t.Helper()
	file, err := os.OpenFile(path, os.O_WRONLY|os.O_APPEND, 0)
	if err != nil {
		t.Fatal(err)
	}
	defer file.Close()
	st, err := file.Stat()
	if err != nil {
		t.Fatal(err)
	}
	pad := size - st.Size()
	if pad < 8 {
		pad = 8
	}
	var header [8]byte
	binary.BigEndian.PutUint32(header[:4], uint32(pad))
	copy(header[4:], "free")
	if _, err := file.Write(header[:]); err != nil {
		t.Fatal(err)
	}
	if _, err := io.CopyN(file, zeroReader{}, pad-8); err != nil {
		t.Fatal(err)
	}
}

type zeroReader struct{}

func (zeroReader) Read(p []byte) (int, error) {
	clear(p)
	return len(p), nil
}

// pngBytes encodes a small opaque PNG.
func pngBytes(t *testing.T, w, h int) []byte {
	t.Helper()
	img := image.NewRGBA(image.Rect(0, 0, w, h))
	for y := range h {
		for x := range w {
			img.Set(x, y, color.RGBA{uint8(x * 255 / w), uint8(y * 255 / h), 90, 255})
		}
	}
	var buf bytes.Buffer
	if err := png.Encode(&buf, img); err != nil {
		t.Fatal(err)
	}
	return buf.Bytes()
}

// readyClip inserts a ready clip row of author with the given media and
// source key, returning its id.
func (f *fixture) readyClip(authorID, mediaKind, sourceKey, contentType string, durationMs *int32) string {
	f.t.Helper()
	var id string
	err := f.pool.QueryRow(context.Background(), `
		insert into clip (author_id, title, privacy, status, media_kind, source_key, source_content_type,
			source_size_bytes, duration_ms, width, height, published_at)
		values ($1, 'ready clip', 'public', 'ready', $2, $3, $4, 100, $5, 320, 240, now())
		returning id`,
		authorID, mediaKind, sourceKey, contentType, durationMs,
	).Scan(&id)
	if err != nil {
		f.t.Fatalf("insert clip: %v", err)
	}
	return id
}
