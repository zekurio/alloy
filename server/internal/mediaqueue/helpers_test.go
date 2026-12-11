package mediaqueue

import (
	"context"
	"io/fs"
	"log/slog"
	"os"
	"os/exec"
	"path/filepath"
	"strings"
	"sync"
	"testing"
	"time"

	"github.com/jackc/pgx/v5/pgxpool"

	"github.com/zekurio/alloy/server/internal/auth"
	"github.com/zekurio/alloy/server/internal/clips"
	"github.com/zekurio/alloy/server/internal/config"
	"github.com/zekurio/alloy/server/internal/httpx"
	"github.com/zekurio/alloy/server/internal/media"
	"github.com/zekurio/alloy/server/internal/storage"
	"github.com/zekurio/alloy/server/internal/testutil"
)

// testTiers is a two-step ladder at the smallest height the config allows:
// same height, different frame rates, so it encodes "144p10" and "144p5".
const testTiers = `[{"height":144,"maxFps":10,"maxrateKbps":300},{"height":144,"maxFps":5,"maxrateKbps":200}]`

var (
	fixturesOnce sync.Once
	fixturesDir  string
	fixturesErr  error
)

// fixtureFiles generates the shared inputs once: a 1.5 s 256x144 10 fps
// H.264/AAC MP4, an audio-only "MP4", and a PNG screenshot.
func fixtureFiles(t *testing.T, tools *media.Tools) string {
	t.Helper()
	fixturesOnce.Do(func() {
		fixturesDir, fixturesErr = os.MkdirTemp("", "mediaqueue-fixtures-")
		if fixturesErr != nil {
			return
		}
		ctx, cancel := context.WithTimeout(context.Background(), time.Minute)
		defer cancel()
		runs := [][]string{
			{"-f", "lavfi", "-i", "testsrc=size=256x144:rate=10:duration=1.5",
				"-f", "lavfi", "-i", "sine=frequency=440:duration=1.5",
				"-c:v", "libx264", "-pix_fmt", "yuv420p", "-c:a", "aac", "-shortest", "video.mp4"},
			{"-f", "lavfi", "-i", "sine=frequency=440:duration=1.5", "-c:a", "aac", "-movflags", "+faststart", "-f", "mp4", "audio.mp4"},
			{"-f", "lavfi", "-i", "testsrc=size=96x64:rate=1:duration=1", "-frames:v", "1", "shot.png"},
		}
		for _, args := range runs {
			if fixturesErr = tools.RunFFmpeg(ctx, media.FFmpegRun{Args: args, Dir: fixturesDir, Timeout: time.Minute}); fixturesErr != nil {
				return
			}
		}
	})
	if fixturesErr != nil {
		t.Fatalf("generate fixtures: %v", fixturesErr)
	}
	return fixturesDir
}

func TestMain(m *testing.M) {
	code := m.Run()
	if fixturesDir != "" {
		os.RemoveAll(fixturesDir)
	}
	os.Exit(code)
}

type fixture struct {
	t       *testing.T
	ctx     context.Context
	pool    *pgxpool.Pool
	storage *storage.Storage
	config  *config.Store
	hub     *clips.Hub
	tools   *media.Tools
	user    auth.User
	files   string
}

func newFixture(t *testing.T) *fixture {
	t.Helper()
	ffmpeg, err := exec.LookPath("ffmpeg")
	if err != nil {
		t.Skip("ffmpeg not on PATH")
	}
	ffprobe, err := exec.LookPath("ffprobe")
	if err != nil {
		t.Skip("ffprobe not on PATH")
	}
	tools := &media.Tools{FFmpeg: ffmpeg, FFprobe: ffprobe, Concurrency: 1, Logger: quietLog()}
	pool := testutil.DB(t)
	e := testutil.Env(t, pool.Config().ConnString(), map[string]string{"ALLOY_TRANSCODE_TIERS": testTiers})
	ctx := context.Background()
	st, err := storage.New(e.Storage, pool, quietLog())
	if err != nil {
		t.Fatal(err)
	}
	cfg, err := config.Load(ctx, pool, e, quietLog())
	if err != nil {
		t.Fatal(err)
	}
	return &fixture{
		t: t, ctx: ctx, pool: pool, storage: st, config: cfg,
		hub: clips.NewHub(pool, quietLog()), tools: tools,
		user:  testutil.CreateUser(t, pool, testutil.UserOptions{}),
		files: fixtureFiles(t, tools),
	}
}

func quietLog() *slog.Logger {
	return slog.New(slog.NewTextHandler(os.Stderr, &slog.HandlerOptions{Level: slog.LevelError}))
}

func (f *fixture) newQueue(concurrency int) *Queue {
	q := New(Deps{
		Pool: f.pool, Storage: f.storage, Tools: f.tools, Config: f.config, Hub: f.hub,
		Concurrency: concurrency, Log: quietLog(),
	})
	return q
}

func (f *fixture) start(q *Queue) {
	f.t.Helper()
	if err := q.Start(f.ctx); err != nil {
		f.t.Fatal(err)
	}
	f.t.Cleanup(q.Stop)
}

type clipOptions struct {
	kind        string // "video" (default) or "image"
	contentType string // default video/mp4
	file        string // fixture file name, default video.mp4
	path        string // any other file to upload; overrides file
	trimStart   *int64
	trimEnd     *int64
}

// insertClip creates a clip with a staged upload, the way initiate and
// finalize leave it, and requests its media.
func (f *fixture) insertClip(opts clipOptions) string {
	f.t.Helper()
	if opts.kind == "" {
		opts.kind = "video"
	}
	if opts.contentType == "" {
		opts.contentType = "video/mp4"
	}
	if opts.file == "" {
		opts.file = "video.mp4"
	}
	id := httpx.NewUUID()
	_, err := f.pool.Exec(f.ctx, `
		insert into clip (id, author_id, title, media_kind, status, source_content_type, trim_start_ms, trim_end_ms)
		values ($1, $2, 'clip', $3, 'processing', $4, $5, $6)`,
		id, f.user.ID, opts.kind, opts.contentType, opts.trimStart, opts.trimEnd)
	if err != nil {
		f.t.Fatal(err)
	}
	path := filepath.Join(f.files, opts.file)
	if opts.path != "" {
		path = opts.path
	}
	key := "uploads/" + id + "/" + httpx.NewUUID() + "/source" + filepath.Ext(opts.file)
	size, err := f.storage.Clips.UploadFromFile(path, key)
	if err != nil {
		f.t.Fatal(err)
	}
	_, err = f.pool.Exec(f.ctx, `
		insert into upload_ticket (owner_id, target_id, storage_key, content_type, expected_bytes, expires_at, used_at)
		values ($1, $2, $3, $4, $5, now() + interval '1 hour', now())`,
		f.user.ID, id, key, opts.contentType, size)
	if err != nil {
		f.t.Fatal(err)
	}
	ok, err := RequestClipMedia(f.ctx, f.pool, id, RequestOptions{})
	if err != nil || !ok {
		f.t.Fatalf("request clip media: %v %v", ok, err)
	}
	return id
}

// clipState is the part of a clip row the tests check.
type clipState struct {
	Status             string
	FailureReason      *string
	SourceKey          *string
	SourceContentType  *string
	WaveformKey        *string
	CutKey             *string
	ThumbKey           *string
	ThumbBlurHash      *string
	ThumbFailedAt      *time.Time
	DurationMs         *int64
	Width, Height      *int
	SourceFPS          *int
	EncodeProgress     int
	EncodeStage        *string
	EncodeRunID        *string
	EncodeRequestID    *string
	EncodeAttempt      int
	EncodeFingerprint  *string
	EncodeGeneration   int
	EncodeFailedGen    *int
	PublishedAt        *time.Time
	EncodeRunAfter     *time.Time
	Renditions         []string
	RenditionKeys      []string
	UploadTicketsCount int
}

func (f *fixture) state(id string) clipState {
	f.t.Helper()
	var s clipState
	err := f.pool.QueryRow(f.ctx, `
		select status, failure_reason, source_key, source_content_type, waveform_key, cut_key, thumb_key,
			thumb_blur_hash, thumb_failed_at, duration_ms, width, height, source_fps, encode_progress,
			encode_stage, encode_run_id::text, encode_request_id::text, encode_attempt, encode_fingerprint,
			encode_generation, encode_failed_generation, published_at, encode_run_after,
			array(select name from clip_rendition r where r.clip_id = c.id order by name),
			array(select storage_key from clip_rendition r where r.clip_id = c.id order by name),
			(select count(*) from upload_ticket u where u.target_id = c.id)
		from clip c where id = $1`, id).Scan(
		&s.Status, &s.FailureReason, &s.SourceKey, &s.SourceContentType, &s.WaveformKey, &s.CutKey, &s.ThumbKey,
		&s.ThumbBlurHash, &s.ThumbFailedAt, &s.DurationMs, &s.Width, &s.Height, &s.SourceFPS, &s.EncodeProgress,
		&s.EncodeStage, &s.EncodeRunID, &s.EncodeRequestID, &s.EncodeAttempt, &s.EncodeFingerprint,
		&s.EncodeGeneration, &s.EncodeFailedGen, &s.PublishedAt, &s.EncodeRunAfter,
		&s.Renditions, &s.RenditionKeys, &s.UploadTicketsCount)
	if err != nil {
		f.t.Fatal(err)
	}
	return s
}

func (f *fixture) waitFor(what string, timeout time.Duration, cond func() bool) {
	f.t.Helper()
	deadline := time.Now().Add(timeout)
	for !cond() {
		if time.Now().After(deadline) {
			f.t.Fatalf("timed out waiting for %s", what)
		}
		time.Sleep(20 * time.Millisecond)
	}
}

// waitIdle waits until the clip has no request and no lease.
func (f *fixture) waitIdle(id string) clipState {
	f.t.Helper()
	var s clipState
	f.waitFor("clip "+id+" to settle", 60*time.Second, func() bool {
		s = f.state(id)
		return s.EncodeRequestID == nil && s.EncodeRunID == nil
	})
	return s
}

func (f *fixture) exists(store *storage.Store, key string) bool {
	f.t.Helper()
	ok, err := store.Exists(key)
	if err != nil {
		f.t.Fatal(err)
	}
	return ok
}

// storedFiles lists every file under the clip's folder in both stores.
func (f *fixture) storedFiles(id string) map[string]bool {
	f.t.Helper()
	out := map[string]bool{}
	dir := storage.ClipAssetDir(id)
	for _, store := range []*storage.Store{f.storage.Clips, f.storage.Thumbnails} {
		root := filepath.Join(store.Root(), dir)
		err := filepath.WalkDir(root, func(path string, d fs.DirEntry, err error) error {
			if err != nil {
				if os.IsNotExist(err) {
					return nil
				}
				return err
			}
			if !d.IsDir() {
				rel, _ := filepath.Rel(store.Root(), path)
				out[filepath.ToSlash(rel)] = true
			}
			return nil
		})
		if err != nil {
			f.t.Fatal(err)
		}
	}
	return out
}

// drainDeletions runs the deletion worker until no intent is due.
func (f *fixture) drainDeletions() {
	f.t.Helper()
	if err := f.storage.Deletions.Start(f.ctx); err != nil {
		f.t.Fatal(err)
	}
	defer f.storage.Deletions.Stop()
	f.storage.Deletions.Wake()
	f.waitFor("due deletions to drain", 30*time.Second, func() bool {
		var due int
		if err := f.pool.QueryRow(f.ctx, `select count(*) from storage_deletion where next_attempt_at <= now()`).Scan(&due); err != nil {
			f.t.Fatal(err)
		}
		return due == 0
	})
}

func deref[T any](p *T) T {
	var zero T
	if p == nil {
		return zero
	}
	return *p
}

func hasPrefix(p *string, prefix string) bool { return p != nil && strings.HasPrefix(*p, prefix) }
