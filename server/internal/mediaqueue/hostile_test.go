package mediaqueue

import (
	"os"
	"path/filepath"
	"testing"
	"time"

	"github.com/zekurio/alloy/server/internal/media"
)

// TestReferenceFormatsDeclaredAsMP4Fail uploads, as video/mp4, text files
// ffmpeg's probing would open as demuxers that read other local files. Each
// clip must fail like any unreadable source and publish nothing.
func TestReferenceFormatsDeclaredAsMP4Fail(t *testing.T) {
	t.Parallel()
	f := newFixture(t)
	q := f.newQueue(1)
	f.start(q)
	secret := filepath.Join(f.files, "video.mp4")
	ftyp := "\x00\x00\x00\x18ftypisom\x00\x00\x02\x00isomiso2"
	dash := `<?xml version="1.0"?>
<MPD xmlns="urn:mpeg:dash:schema:mpd:2011" type="static" mediaPresentationDuration="PT1S" minBufferTime="PT1S" profiles="urn:mpeg:dash:profile:isoff-on-demand:2011">
<Period><AdaptationSet mimeType="video/mp4"><Representation id="1" bandwidth="1000">
<BaseURL>file://` + secret + `</BaseURL>
</Representation></AdaptationSet></Period></MPD>
`
	cases := []struct {
		name, body, reason string
	}{
		{"dash", dash, media.ErrUnsupportedVideo.Error()},
		{"hls", "#EXTM3U\n#EXT-X-TARGETDURATION:1\n#EXTINF:1.0,\nfile://" + secret + "\n#EXT-X-ENDLIST\n", media.ErrUnsupportedVideo.Error()},
		{"concat", "ffconcat version 1.0\nfile '" + secret + "'\n", media.ErrUnsupportedVideo.Error()},
		// Past the leading-bytes check, ffprobe itself refuses it, with the
		// same reason the legacy server gave any unreadable source.
		{"dash behind ftyp", ftyp + dash, "ffprobe exited with code 1"},
	}
	for _, tc := range cases {
		t.Run(tc.name, func(t *testing.T) {
			path := filepath.Join(t.TempDir(), "upload")
			if err := os.WriteFile(path, []byte(tc.body), 0o644); err != nil {
				t.Fatal(err)
			}
			id := f.insertClip(clipOptions{path: path})
			q.Wake()
			s := f.runToFailure(q, id)
			if s.Status != "failed" || deref(s.FailureReason) != tc.reason {
				t.Fatalf("status %s reason %q, want failed %q", s.Status, deref(s.FailureReason), tc.reason)
			}
			if s.SourceKey != nil || s.CutKey != nil || s.WaveformKey != nil || s.ThumbKey != nil || len(s.Renditions) != 0 ||
				s.Width != nil || s.DurationMs != nil || s.PublishedAt != nil {
				t.Fatalf("failed clip carries media: %+v", s)
			}
			// Only the staged upload is stored for the clip.
			for key := range f.storedFiles(id) {
				if filepath.Base(key) != "source" {
					t.Errorf("stored %s", key)
				}
			}
		})
	}
}

// runToFailure lets a failing clip spend every attempt, skipping the
// backoffs, and returns its final state.
func (f *fixture) runToFailure(q *Queue, id string) clipState {
	f.t.Helper()
	var s clipState
	for attempt := 1; attempt <= MaxAttempts; attempt++ {
		f.waitFor("failed attempt", 30*time.Second, func() bool {
			s = f.state(id)
			return s.EncodeRunID == nil && s.EncodeAttempt == attempt && s.FailureReason != nil
		})
		if attempt == MaxAttempts {
			break
		}
		if s.Status != "processing" || s.EncodeRequestID == nil {
			f.t.Fatalf("attempt %d: status %s request %v reason %q", attempt, s.Status, s.EncodeRequestID, deref(s.FailureReason))
		}
		if _, err := f.pool.Exec(f.ctx, `update clip set encode_run_after = now() where id = $1`, id); err != nil {
			f.t.Fatal(err)
		}
		q.Wake()
	}
	return s
}
