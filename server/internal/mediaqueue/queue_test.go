package mediaqueue

import (
	"context"
	"slices"
	"strings"
	"sync"
	"testing"
	"time"

	"github.com/zekurio/alloy/server/internal/config"
	"github.com/zekurio/alloy/server/internal/db"
	"github.com/zekurio/alloy/server/internal/httpx"
	"github.com/zekurio/alloy/server/internal/media"
	"github.com/zekurio/alloy/server/internal/storage"
)

func TestVideoToReady(t *testing.T) {
	t.Parallel()
	f := newFixture(t)
	q := f.newQueue(1)
	f.start(q)
	id := f.insertClip(clipOptions{})
	q.Wake()

	s := f.waitIdle(id)
	if s.Status != "ready" || s.FailureReason != nil {
		t.Fatalf("status = %s, reason = %v", s.Status, deref(s.FailureReason))
	}
	if s.EncodeProgress != 100 || s.EncodeStage != nil || s.EncodeGeneration != 1 || s.EncodeFingerprint == nil {
		t.Fatalf("encode state = %+v", s)
	}
	if s.PublishedAt == nil {
		t.Error("public clip has no published_at")
	}
	if !hasPrefix(s.SourceKey, RunScopedSourceKey(id, "")[:len(RunScopedSourceKey(id, ""))]) || s.CutKey != nil {
		t.Errorf("source = %v cut = %v", deref(s.SourceKey), deref(s.CutKey))
	}
	if s.Width == nil || *s.Width != 256 || *s.Height != 144 || deref(s.SourceFPS) != 10 {
		t.Errorf("facts = %v x %v @ %v", deref(s.Width), deref(s.Height), deref(s.SourceFPS))
	}
	if d := deref(s.DurationMs); d < 1400 || d > 1600 {
		t.Errorf("duration = %d", d)
	}
	if !slices.Equal(s.Renditions, []string{"144p10", "144p5"}) {
		t.Errorf("renditions = %v", s.Renditions)
	}
	for _, key := range append([]string{deref(s.SourceKey), deref(s.WaveformKey)}, s.RenditionKeys...) {
		if !f.exists(f.storage.Clips, key) {
			t.Errorf("%s missing", key)
		}
	}
	if s.ThumbKey == nil || s.ThumbBlurHash == nil || !f.exists(f.storage.Thumbnails, *s.ThumbKey) {
		t.Fatalf("thumbnail = %v", deref(s.ThumbKey))
	}
	if !f.exists(f.storage.Thumbnails, media.ThumbnailVariantKey(*s.ThumbKey, 320)) {
		t.Error("thumbnail variant missing")
	}
	if s.UploadTicketsCount != 0 {
		t.Error("upload ticket survives the ready commit")
	}
	expected := media.EncodeFingerprint(Settings(f.config.Transcoding()), media.FingerprintFacts{Height: 144, SourceFPS: 10})
	if *s.EncodeFingerprint != expected {
		t.Errorf("fingerprint = %s, want %s", *s.EncodeFingerprint, expected)
	}

	// A ready clip whose media is current is settled without running the
	// pipeline.
	if ok, err := RequestClipMedia(f.ctx, f.pool, id, RequestOptions{}); err != nil || !ok {
		t.Fatal(ok, err)
	}
	q.Wake()
	again := f.waitIdle(id)
	if again.EncodeAttempt != 1 || !slices.Equal(again.RenditionKeys, s.RenditionKeys) || deref(again.ThumbKey) != *s.ThumbKey {
		t.Errorf("skip run changed media: %+v", again)
	}

	// Once due, the staged upload and nothing else goes.
	f.drainDeletions()
	files := f.storedFiles(id)
	for _, key := range append([]string{*s.SourceKey, *s.WaveformKey, *s.ThumbKey}, s.RenditionKeys...) {
		if !files[key] {
			t.Errorf("%s was deleted", key)
		}
	}
}

func TestScreenshot(t *testing.T) {
	t.Parallel()
	f := newFixture(t)
	q := f.newQueue(1)
	f.start(q)
	id := f.insertClip(clipOptions{kind: "image", contentType: "image/png", file: "shot.png"})
	q.Wake()

	s := f.waitIdle(id)
	if s.Status != "ready" || s.FailureReason != nil {
		t.Fatalf("status = %s, reason = %v", s.Status, deref(s.FailureReason))
	}
	if deref(s.SourceContentType) != "image/png" || deref(s.EncodeFingerprint) != screenshotFingerprint {
		t.Errorf("content type %v fingerprint %v", deref(s.SourceContentType), deref(s.EncodeFingerprint))
	}
	if deref(s.Width) != 96 || deref(s.Height) != 64 || len(s.Renditions) != 0 || s.DurationMs != nil {
		t.Errorf("screenshot row = %+v", s)
	}
	if !f.exists(f.storage.Clips, deref(s.SourceKey)) || !f.exists(f.storage.Thumbnails, deref(s.ThumbKey)) {
		t.Error("screenshot assets missing")
	}
}

func TestTrim(t *testing.T) {
	t.Parallel()
	f := newFixture(t)
	q := f.newQueue(1)
	f.start(q)
	start, end := int64(300), int64(1200)
	id := f.insertClip(clipOptions{trimStart: &start, trimEnd: &end})
	q.Wake()

	s := f.waitIdle(id)
	if s.Status != "ready" || s.FailureReason != nil {
		t.Fatalf("status = %s, reason = %v", s.Status, deref(s.FailureReason))
	}
	if s.CutKey == nil || !f.exists(f.storage.Clips, *s.CutKey) {
		t.Fatalf("cut = %v", deref(s.CutKey))
	}
	if d := deref(s.DurationMs); d < 800 || d > 1000 {
		t.Errorf("cut duration = %d", d)
	}
	if !strings.Contains(deref(s.EncodeFingerprint), `"cut":[300,1200]`) {
		t.Errorf("fingerprint = %v", deref(s.EncodeFingerprint))
	}
	probe, err := f.tools.ProbeMedia(f.ctx, mustPath(t, f, s.RenditionKeys[0]))
	if err != nil {
		t.Fatal(err)
	}
	if probe.DurationMs > 1100 {
		t.Errorf("rendition is not cut: %d ms", probe.DurationMs)
	}
}

func mustPath(t *testing.T, f *fixture, key string) string {
	t.Helper()
	path, err := f.storage.Clips.LocalPath(key)
	if err != nil {
		t.Fatal(err)
	}
	return path
}

func TestProbeFailureFailsAfterAttemptCap(t *testing.T) {
	t.Parallel()
	f := newFixture(t)
	q := f.newQueue(1)
	f.start(q)
	id := f.insertClip(clipOptions{file: "audio.mp4"})
	q.Wake()

	for attempt := 1; attempt <= MaxAttempts; attempt++ {
		var s clipState
		f.waitFor("failed attempt", 30*time.Second, func() bool {
			s = f.state(id)
			return s.EncodeRunID == nil && s.EncodeAttempt == attempt && s.FailureReason != nil
		})
		if attempt < MaxAttempts {
			if s.Status != "processing" || s.EncodeRequestID == nil {
				t.Fatalf("attempt %d: status %s request %v", attempt, s.Status, s.EncodeRequestID)
			}
			// The retry waits out its backoff.
			if wait := time.Until(*s.EncodeRunAfter); wait < retryDelay(attempt)-5*time.Second {
				t.Errorf("attempt %d retries in %v", attempt, wait)
			}
			if _, err := f.pool.Exec(f.ctx, `update clip set encode_run_after = now() where id = $1`, id); err != nil {
				t.Fatal(err)
			}
			q.Wake()
			continue
		}
		if s.Status != "failed" || s.EncodeRequestID != nil || deref(s.FailureReason) != "No video track found" {
			t.Fatalf("final state: status %s request %v reason %q", s.Status, s.EncodeRequestID, deref(s.FailureReason))
		}
		if deref(s.EncodeFailedGen) != 1 {
			t.Errorf("failed generation = %v", s.EncodeFailedGen)
		}
		// The staged upload stays for a re-encode.
		if s.UploadTicketsCount != 1 {
			t.Error("staged upload released on failure")
		}
	}
}

func TestAbortDuringEncodeLeavesNoOrphans(t *testing.T) {
	t.Parallel()
	f := newFixture(t)
	q := f.newQueue(1)
	var (
		once       sync.Once
		stopped    = make(chan error, 1)
		duringStop clipState
		orphans    int
	)
	var id string
	q.onStage = func(ctx context.Context, clipID, stage string, tier *stageTier) {
		if stage != "encoding" || tier == nil || tier.Index != 2 {
			return
		}
		once.Do(func() {
			go func() {
				stopped <- q.WithClipMediaStopped(context.Background(), clipID, func() error {
					duringStop = f.state(clipID)
					// The first rendition was uploaded but never committed.
					return f.pool.QueryRow(f.ctx, `
						select count(*) from storage_deletion
						where source_type = 'media-run' and reason = 'failed media processing asset'
							and storage_key like '%/rendition-144p10-%'`).Scan(&orphans)
				})
			}()
			// Hold the run here until the cancellation reaches it, so the
			// first rendition is uploaded but never committed.
			select {
			case <-ctx.Done():
			case <-time.After(10 * time.Second):
				t.Error("run was not cancelled")
			}
		})
	}
	f.start(q)
	id = f.insertClip(clipOptions{})
	q.Wake()

	select {
	case err := <-stopped:
		if err != nil {
			t.Fatal(err)
		}
	case <-time.After(60 * time.Second):
		t.Fatal("WithClipMediaStopped did not return")
	}
	if duringStop.EncodeRunID != nil || deref(duringStop.FailureReason) != cancellationReason ||
		duringStop.EncodeRequestID == nil || duringStop.EncodeAttempt != 0 {
		t.Fatalf("state while stopped = %+v", duringStop)
	}
	if orphans != 1 {
		t.Fatalf("uncommitted rendition deletions queued = %d, want 1", orphans)
	}

	// The request survived the cancellation, so the clip finishes.
	s := f.waitIdle(id)
	if s.Status != "ready" {
		t.Fatalf("status = %s, reason = %v", s.Status, deref(s.FailureReason))
	}
	f.drainDeletions()
	want := map[string]bool{*s.SourceKey: true, *s.WaveformKey: true, *s.ThumbKey: true}
	for _, key := range s.RenditionKeys {
		want[key] = true
	}
	for _, key := range storage.ThumbnailVariantKeys(*s.ThumbKey) {
		want[key] = true
	}
	got := f.storedFiles(id)
	for key := range got {
		if !want[key] {
			t.Errorf("orphan %s", key)
		}
	}
	for key := range want {
		if !got[key] {
			t.Errorf("%s missing", key)
		}
	}
}

func TestStaleClaimIsTakenOver(t *testing.T) {
	t.Parallel()
	f := newFixture(t)
	q := f.newQueue(1)
	f.start(q)
	id := f.insertClip(clipOptions{})
	// Another run claimed the request and then stopped heartbeating.
	if _, err := f.pool.Exec(f.ctx, `
		update clip set encode_run_id = gen_random_uuid(), encode_locked_at = now() - interval '3 minutes',
			encode_claimed_request_id = encode_request_id, encode_attempt = 1
		where id = $1`, id); err != nil {
		t.Fatal(err)
	}
	q.Wake()
	s := f.waitIdle(id)
	if s.Status != "ready" || s.EncodeAttempt != 2 {
		t.Fatalf("status %s attempt %d reason %v", s.Status, s.EncodeAttempt, deref(s.FailureReason))
	}
}

func TestFreshClaimIsNotTakenOver(t *testing.T) {
	t.Parallel()
	f := newFixture(t)
	id := f.insertClip(clipOptions{})
	if _, err := f.pool.Exec(f.ctx, `
		update clip set encode_run_id = gen_random_uuid(), encode_locked_at = now(),
			encode_claimed_request_id = encode_request_id, encode_attempt = 1
		where id = $1`, id); err != nil {
		t.Fatal(err)
	}
	claim, err := claimClipMedia(f.ctx, f.pool, Generation{Generation: 1}, nil)
	if err != nil || claim != nil {
		t.Fatalf("claimed a live lease: %+v %v", claim, err)
	}
	next, err := nextClipMediaRunAt(f.ctx, f.pool, nil)
	if err != nil || time.Until(next) < 100*time.Second {
		t.Fatalf("next run at %v (%v), want when the lease goes stale", next, err)
	}
}

func TestStartRecoversInterruptedRuns(t *testing.T) {
	t.Parallel()
	f := newFixture(t)
	id := f.insertClip(clipOptions{})
	// The previous process died during attempt 1.
	if _, err := f.pool.Exec(f.ctx, `
		update clip set encode_run_id = gen_random_uuid(), encode_locked_at = now(), encode_stage = 'encoding',
			encode_claimed_request_id = encode_request_id, encode_attempt = 1
		where id = $1`, id); err != nil {
		t.Fatal(err)
	}
	before := f.state(id)
	q := f.newQueue(1)
	f.start(q)
	s := f.state(id)
	if s.EncodeRunID != nil || s.EncodeStage != nil || deref(s.EncodeRequestID) != deref(before.EncodeRequestID) {
		t.Fatalf("recovered state = %+v", s)
	}
	if wait := time.Until(*s.EncodeRunAfter); wait < 25*time.Second || wait > 31*time.Second {
		t.Errorf("recovered run waits %v, want the attempt-1 backoff", wait)
	}
}

func TestTranscodingChangeBumpsGenerationAndRequeues(t *testing.T) {
	t.Parallel()
	f := newFixture(t)
	q := f.newQueue(1)
	f.start(q)
	id := f.insertClip(clipOptions{})
	q.Wake()
	first := f.waitIdle(id)
	if first.Status != "ready" || first.EncodeGeneration != 1 {
		t.Fatalf("first run: %+v", first)
	}

	tiers := []config.RenditionTier{{Height: 144, MaxFps: 10, MaxrateKbps: 250}}
	_, err := f.config.UpdateTranscoding(f.ctx, config.TranscodingRequest{
		Tiers: httpx.Optional[[]config.RenditionTier]{Set: true, Value: tiers},
	}, TranscodingHook)
	if err != nil {
		t.Fatal(err)
	}
	var raw []byte
	if err := f.pool.QueryRow(f.ctx, `select value from instance_setting where key = $1`, generationKey).Scan(&raw); err != nil {
		t.Fatal(err)
	}
	g, ok := parseGeneration(raw)
	if !ok || g.Generation != 2 || g.RetryFailuresGeneration != 2 || g.Signature != f.config.Transcoding().MediaSignature() {
		t.Fatalf("generation = %+v (%s)", g, raw)
	}

	var s clipState
	f.waitFor("re-encode at generation 2", 60*time.Second, func() bool {
		s = f.state(id)
		return s.EncodeGeneration == 2 && s.EncodeRunID == nil && s.EncodeRequestID == nil
	})
	if s.Status != "ready" || !slices.Equal(s.Renditions, []string{"144p"}) {
		t.Fatalf("after re-encode: %+v", s)
	}
	if *s.EncodeFingerprint == *first.EncodeFingerprint {
		t.Error("fingerprint did not change")
	}

	// The same settings again change nothing.
	again, err := SynchronizeMediaGeneration(f.ctx, mustTx(t, f), f.config.Transcoding())
	if err != nil || again.Generation != 2 {
		t.Fatalf("resync = %+v %v", again, err)
	}
}

func TestTwoWorkersNeverShareAClip(t *testing.T) {
	t.Parallel()
	f := newFixture(t)
	var (
		mu     sync.Mutex
		active = map[string]bool{}
		runs   = map[string]int{}
	)
	track := func(q *Queue) {
		q.onRunStart = func(c *Claim) {
			mu.Lock()
			defer mu.Unlock()
			if active[c.ID] {
				t.Errorf("clip %s processed by two runs at once", c.ID)
			}
			active[c.ID] = true
			runs[c.ID]++
		}
		q.onRunEnd = func(c *Claim) {
			mu.Lock()
			defer mu.Unlock()
			delete(active, c.ID)
		}
	}
	a, b := f.newQueue(2), f.newQueue(2)
	track(a)
	track(b)
	f.start(a)
	f.start(b)
	var ids []string
	for range 4 {
		ids = append(ids, f.insertClip(clipOptions{}))
	}
	a.Wake()
	b.Wake()
	for _, id := range ids {
		if s := f.waitIdle(id); s.Status != "ready" {
			t.Errorf("%s: %s %v", id, s.Status, deref(s.FailureReason))
		}
	}
	mu.Lock()
	defer mu.Unlock()
	for _, id := range ids {
		if runs[id] != 1 {
			t.Errorf("clip %s ran %d times", id, runs[id])
		}
	}
}

func TestShutdownReleasesClaim(t *testing.T) {
	t.Parallel()
	f := newFixture(t)
	q := f.newQueue(1)
	reached := make(chan struct{})
	var once sync.Once
	q.onStage = func(ctx context.Context, clipID, stage string, tier *stageTier) {
		if stage == "encoding" {
			once.Do(func() { close(reached) })
			<-ctx.Done()
		}
	}
	if err := q.Start(f.ctx); err != nil {
		t.Fatal(err)
	}
	id := f.insertClip(clipOptions{})
	q.Wake()
	select {
	case <-reached:
	case <-time.After(60 * time.Second):
		t.Fatal("run did not reach the ladder")
	}
	q.Stop()
	s := f.state(id)
	if s.EncodeRunID != nil || s.EncodeRequestID == nil || deref(s.FailureReason) != shutdownReason || s.EncodeAttempt != 0 {
		t.Fatalf("after shutdown: %+v", s)
	}
}

// The callers' interfaces, as declared in internal/clipops; kept here so a
// signature drift fails this package's build.
var _ interface {
	RequestClipMedia(ctx context.Context, q db.Querier, clipID string, force, requireIdle bool) (bool, error)
	WakeClipMediaWorker()
	WithClipMediaStopped(ctx context.Context, clipID string, fn func() error) error
} = (*Queue)(nil)
