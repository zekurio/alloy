package clipsapi_test

import (
	"net/http"
	"strings"
	"testing"

	"github.com/zekurio/alloy/server/internal/clipops/clipopstest"
	"github.com/zekurio/alloy/server/internal/clips"
	"github.com/zekurio/alloy/server/internal/spectest"
	"github.com/zekurio/alloy/server/internal/storage"
	"github.com/zekurio/alloy/server/internal/testutil"
)

func trimBody(start, end any) map[string]any { return map[string]any{"startMs": start, "endMs": end} }

func TestTrimClip(t *testing.T) {
	f := newFixture(t)
	owner, ownerClient := f.user(testutil.UserOptions{})
	_, adminClient := f.user(testutil.UserOptions{Role: "admin"})

	t.Run("accepted", func(t *testing.T) {
		id := f.clip(clipSeed{Author: owner.ID})
		autoThumb := storage.ClipAssetDir(id) + "/thumb-auto.jpg"
		f.exec(`update clip set thumb_key = $2, thumb_blur_hash = 'x' where id = $1`, id, autoThumb)
		renditionKey := f.rendition(id, "720p60", true)
		sub := f.hub.Subscribe(owner.ID)
		defer sub.Close()

		res := ownerClient.Do("POST", clipPath(id, "/trim"), spectest.Request(t, "trimClip", trimBody(1000, 5000)))
		spectest.Check(t, res.Expect(t, 200), "trimClip")
		var got clips.Clip
		res.JSON(t, &got)
		if got.Status != clips.StatusProcessing || got.TrimStartMs == nil || *got.TrimStartMs != 1000 ||
			*got.TrimEndMs != 5000 || len(got.Renditions) != 0 || got.ThumbKey != nil || !got.EncodeActive {
			t.Fatalf("trimmed clip = %+v", got)
		}
		requests, wakes, _ := f.media.Snapshot()
		last := requests[len(requests)-1]
		if last != (clipopstest.MediaRequest{ClipID: id}) || wakes == 0 {
			t.Fatalf("media requests %+v wakes %d", requests, wakes)
		}
		for _, key := range []string{renditionKey, autoThumb} {
			if n := queryValue[int](f, `select count(*) from storage_deletion where storage_key = $1`, key); n != 1 {
				t.Fatalf("%s not queued for deletion", key)
			}
		}
		if ns := queryValue[string](f, `select namespace from storage_deletion where storage_key = $1`, autoThumb); ns != "thumbnails" {
			t.Fatalf("thumb queued in %s", ns)
		}
		if e, ok := nextEvent(t, sub).(clips.QueueUpsert); !ok || e.Clip.ID != id {
			t.Fatalf("event = %#v", e)
		}
	})

	t.Run("picked poster", func(t *testing.T) {
		inside := f.clip(clipSeed{Author: owner.ID, ThumbKey: ptr("p/inside.jpg"), ThumbTimeMs: ptr(int32(2000))})
		outside := f.clip(clipSeed{Author: owner.ID, ThumbKey: ptr("p/outside.jpg"), ThumbTimeMs: ptr(int32(9000))})
		var got clips.Clip
		ownerClient.Do("POST", clipPath(inside, "/trim"), trimBody(1000, 5000)).Expect(t, 200).JSON(t, &got)
		if got.ThumbKey == nil {
			t.Fatal("poster inside the cut was dropped")
		}
		ownerClient.Do("POST", clipPath(outside, "/trim"), trimBody(1000, 5000)).Expect(t, 200).JSON(t, &got)
		if got.ThumbKey != nil {
			t.Fatal("poster outside the cut was kept")
		}
	})

	t.Run("full range clears a trim", func(t *testing.T) {
		id := f.clip(clipSeed{Author: owner.ID, TrimStartMs: ptr(int32(1000)), TrimEndMs: ptr(int32(5000)), CutKey: ptr("cut.mp4")})
		var got clips.Clip
		ownerClient.Do("POST", clipPath(id, "/trim"), trimBody(0, 30000)).Expect(t, 200).JSON(t, &got)
		if got.TrimStartMs != nil || got.TrimEndMs != nil || got.Status != clips.StatusProcessing {
			t.Fatalf("cleared clip = %+v", got)
		}
	})

	ready := f.clip(clipSeed{Author: owner.ID})
	for name, body := range map[string]any{
		"too short":   trimBody(1000, 1999),
		"fraction":    trimBody(1000.5, 5000),
		"negative":    trimBody(-1, 5000),
		"zero end":    trimBody(0, 0),
		"missing end": map[string]any{"startMs": 0},
		"string":      trimBody("0", 5000),
	} {
		t.Run(name, func(t *testing.T) {
			expectError(t, ownerClient.Do("POST", clipPath(ready, "/trim"), body), 400, "validation_failed", "trimClip")
		})
	}

	image := f.clip(clipSeed{Author: owner.ID, MediaKind: clips.MediaImage})
	noSource := f.clip(clipSeed{Author: owner.ID, NoSource: true})
	noDuration := f.clip(clipSeed{Author: owner.ID, DurationMs: ptr(int32(0))})
	untrimmed := f.clip(clipSeed{Author: owner.ID})
	trimmed := f.clip(clipSeed{Author: owner.ID, TrimStartMs: ptr(int32(1000)), TrimEndMs: ptr(int32(5000)), CutKey: ptr("cut.mp4")})
	for _, tc := range []struct {
		name, id, message string
		body              map[string]any
	}{
		{"image", image, "This operation requires a video", trimBody(0, 2000)},
		{"no source", noSource, "Clip has no source media", trimBody(0, 2000)},
		{"no duration", noDuration, "Clip duration is unknown", trimBody(0, 2000)},
		{"clamped too short", untrimmed, "The trimmed range is too short", trimBody(29500, 31000)},
		{"whole clip", untrimmed, "The trim covers the whole clip", trimBody(20, 29990)},
		{"unchanged", trimmed, "The trim is unchanged", trimBody(1000, 5000)},
	} {
		t.Run(tc.name, func(t *testing.T) {
			res := ownerClient.Do("POST", clipPath(tc.id, "/trim"), tc.body)
			expectError(t, res, 400, "bad_request", "trimClip")
			if !strings.Contains(string(res.Body), tc.message) {
				t.Fatalf("body %s, want %q", res.Body, tc.message)
			}
		})
	}

	expectError(t, adminClient.Do("POST", clipPath(ready, "/trim"), trimBody(0, 2000)), 403, "forbidden", "trimClip")
	processing := f.clip(clipSeed{Author: owner.ID, Status: clips.StatusProcessing})
	expectError(t, ownerClient.Do("POST", clipPath(processing, "/trim"), trimBody(0, 2000)), 409, "clip_state_conflict", "trimClip")
	running := f.clip(clipSeed{Author: owner.ID, EncodeRun: true})
	expectError(t, ownerClient.Do("POST", clipPath(running, "/trim"), trimBody(0, 2000)), 409, "clip_busy", "trimClip")
	expectError(t, ownerClient.Do("POST", clipPath(missingID, "/trim"), trimBody(0, 2000)), 404, "not_found", "trimClip")
	expectError(t, ownerClient.Do("POST", clipPath("x", "/trim"), trimBody(0, 2000)), 400, "validation_failed", "trimClip")
	expectError(t, f.anon().Do("POST", clipPath(ready, "/trim"), trimBody(0, 2000)), 401, "unauthorized", "trimClip")
}

func TestReEncodeClip(t *testing.T) {
	f := newFixture(t)
	owner, ownerClient := f.user(testutil.UserOptions{})
	_, adminClient := f.user(testutil.UserOptions{Role: "admin"})
	_, otherClient := f.user(testutil.UserOptions{})

	reEncode := func(client *testutil.Client, id string) *testutil.Response {
		return client.Do("POST", clipPath(id, "/re-encode"), nil)
	}

	// Failed clip with a committed source: back to processing, forced run.
	failed := f.clip(clipSeed{Author: owner.ID, Status: clips.StatusFailed, FailureReason: ptr("boom")})
	f.exec(`update clip set encode_stage = 'encoding', encode_progress = 40 where id = $1`, failed)
	sub := f.hub.Subscribe(owner.ID)
	defer sub.Close()
	res := spectest.Check(t, reEncode(ownerClient, failed).Expect(t, 200), "reEncodeClip")
	var got clips.Clip
	res.JSON(t, &got)
	if got.Status != clips.StatusProcessing || got.FailureReason != nil || got.EncodeStage != nil || got.EncodeProgress != 0 {
		t.Fatalf("re-encoded failed clip = %+v", got)
	}
	requests, _, _ := f.media.Snapshot()
	if requests[len(requests)-1] != (clipopstest.MediaRequest{ClipID: failed, Force: true}) {
		t.Fatalf("media requests %+v", requests)
	}
	if e, ok := nextEvent(t, sub).(clips.QueueUpsert); !ok || e.Clip.ID != failed {
		t.Fatalf("event = %#v", e)
	}

	// Failed clip whose only media is the staged upload a failed run kept.
	staged := f.clip(clipSeed{Author: owner.ID, Status: clips.StatusFailed, NoSource: true})
	f.exec(`insert into upload_ticket (owner_id, target_id, storage_key, content_type, expected_bytes, expires_at)
		values ($1, $2, 'up/x.mp4', 'video/mp4', 10, now())`, owner.ID, staged)
	spectest.Check(t, reEncode(adminClient, staged).Expect(t, 200), "reEncodeClip")

	gone := f.clip(clipSeed{Author: owner.ID, Status: clips.StatusFailed, NoSource: true})
	expectError(t, reEncode(ownerClient, gone), 409, "clip_source_missing", "reEncodeClip")
	failedRunning := f.clip(clipSeed{Author: owner.ID, Status: clips.StatusFailed, EncodeRun: true})
	expectError(t, reEncode(ownerClient, failedRunning), 409, "clip_busy", "reEncodeClip")

	// Ready clips: a clean one is admin only, a recovering one the author's.
	clean := f.clip(clipSeed{Author: owner.ID})
	expectError(t, reEncode(ownerClient, clean), 403, "forbidden", "reEncodeClip")
	res = spectest.Check(t, reEncode(adminClient, clean).Expect(t, 200), "reEncodeClip")
	res.JSON(t, &got)
	if got.Status != clips.StatusReady || !got.EncodeActive {
		t.Fatalf("re-encoded ready clip = %+v", got)
	}
	// Its request is now queued, so another one is refused.
	expectError(t, reEncode(adminClient, clean), 409, "clip_busy", "reEncodeClip")
	recovering := f.clip(clipSeed{Author: owner.ID, FailureReason: ptr("ladder failed")})
	spectest.Check(t, reEncode(ownerClient, recovering).Expect(t, 200), "reEncodeClip")

	pending := f.clip(clipSeed{Author: owner.ID, Status: clips.StatusPending, NoSource: true})
	expectError(t, reEncode(ownerClient, pending), 409, "clip_state_conflict", "reEncodeClip")
	expectError(t, reEncode(otherClient, failed), 403, "forbidden", "reEncodeClip")
	expectError(t, f.anon().Do("POST", clipPath(failed, "/re-encode"), nil), 401, "unauthorized", "reEncodeClip")
}

func TestReEncodeClipLimits(t *testing.T) {
	f := newFixture(t)
	_, client := f.user(testutil.UserOptions{})
	expectError(t, client.Do("POST", clipPath("x", "/re-encode"), nil), 400, "validation_failed", "reEncodeClip")
	expectError(t, client.Do("POST", clipPath(missingID, "/re-encode"), nil), 404, "not_found", "reEncodeClip")
	for range 8 {
		client.Do("POST", clipPath(missingID, "/re-encode"), nil).Expect(t, 404)
	}
	expectError(t, client.Do("POST", clipPath(missingID, "/re-encode"), nil), 429, "rate_limited", "reEncodeClip")
}

func viewCount(f *fixture, id string) int {
	return queryValue[int](f, `select view_count from clip where id = $1`, id)
}

func viewerCookie(res *testutil.Response) *http.Cookie {
	for _, c := range res.Cookies() {
		if c.Name == "alloy_viewer" {
			return c
		}
	}
	return nil
}

func TestRecordClipView(t *testing.T) {
	f := newFixture(t)
	owner, ownerClient := f.user(testutil.UserOptions{})
	_, otherClient := f.user(testutil.UserOptions{})
	_, adminClient := f.user(testutil.UserOptions{Role: "admin"})
	disabled, disabledClient := f.user(testutil.UserOptions{Status: "disabled"})

	id := f.clip(clipSeed{Author: owner.ID})
	anon := f.anon()
	res := spectest.Check(t, anon.Do("POST", clipPath(id, "/views"), nil).Expect(t, 204), "recordClipView")
	cookie := viewerCookie(res)
	if cookie == nil || len(cookie.Value) != 36 || cookie.Value != strings.ToLower(cookie.Value) ||
		cookie.MaxAge != 31536000 || cookie.Path != "/" || !cookie.HttpOnly || cookie.SameSite != http.SameSiteLaxMode || cookie.Secure {
		t.Fatalf("viewer cookie = %+v", cookie)
	}
	if viewCount(f, id) != 1 {
		t.Fatal("anonymous view not counted")
	}
	// The cookie jar sends the id back: counted once, no new cookie.
	res = anon.Do("POST", clipPath(id, "/views"), nil).Expect(t, 204)
	if viewerCookie(res) != nil || viewCount(f, id) != 1 {
		t.Fatalf("repeat view: cookie %v count %d", viewerCookie(res), viewCount(f, id))
	}
	// A malformed cookie gets replaced.
	res = f.client.As(&http.Cookie{Name: "alloy_viewer", Value: strings.ToUpper(cookie.Value), Path: "/"}).
		Do("POST", clipPath(id, "/views"), nil).Expect(t, 204)
	if c := viewerCookie(res); c == nil || c.Value == cookie.Value || viewCount(f, id) != 2 {
		t.Fatalf("malformed cookie: new %v count %d", c, viewCount(f, id))
	}

	// Signed-in viewers count once per user, without a cookie.
	res = otherClient.Do("POST", clipPath(id, "/views"), nil).Expect(t, 204)
	otherClient.Do("POST", clipPath(id, "/views"), nil).Expect(t, 204)
	if viewerCookie(res) != nil || viewCount(f, id) != 3 {
		t.Fatalf("signed-in view: cookie %v count %d", viewerCookie(res), viewCount(f, id))
	}

	private := f.clip(clipSeed{Author: owner.ID, Privacy: clips.PrivacyPrivate})
	processing := f.clip(clipSeed{Author: owner.ID, Status: clips.StatusProcessing})
	byDisabled := f.clip(clipSeed{Author: disabled.ID})
	unlisted := f.clip(clipSeed{Author: owner.ID, Privacy: clips.PrivacyUnlisted})
	for _, tc := range []struct {
		name   string
		client *testutil.Client
		id     string
		want   int
	}{
		{"unlisted anonymous", f.anon(), unlisted, 204},
		{"private anonymous", f.anon(), private, 404},
		{"private other user", otherClient, private, 404},
		{"private owner", ownerClient, private, 204},
		{"private admin", adminClient, private, 204},
		{"processing owner", ownerClient, processing, 404},
		{"processing admin", adminClient, processing, 404},
		{"disabled author anonymous", f.anon(), byDisabled, 404},
		{"disabled author as owner", disabledClient, byDisabled, 404},
		{"disabled author admin", adminClient, byDisabled, 204},
		{"missing", f.anon(), missingID, 404},
	} {
		t.Run(tc.name, func(t *testing.T) {
			res := spectest.Check(t, tc.client.Do("POST", clipPath(tc.id, "/views"), nil), "recordClipView")
			res.Expect(t, tc.want)
			if tc.want == 404 && viewerCookie(res) != nil {
				t.Fatal("cookie set on an error")
			}
		})
	}
	expectError(t, f.anon().Do("POST", clipPath("x", "/views"), nil), 400, "validation_failed", "recordClipView")

	// One statement for an anonymous view; the session lookup adds one.
	known := f.anon()
	known.Do("POST", clipPath(id, "/views"), nil).Expect(t, 204)
	if n := f.statements(func() { known.Do("POST", clipPath(id, "/views"), nil).Expect(t, 204) }); n != 1 {
		t.Errorf("anonymous view ran %d statements, want 1", n)
	}
	if n := f.statements(func() { ownerClient.Do("POST", clipPath(unlisted, "/views"), nil).Expect(t, 204) }); n != 2 {
		t.Errorf("signed-in view ran %d statements, want 2", n)
	}
}

func TestRecordClipViewRateLimit(t *testing.T) {
	f := newFixture(t)
	owner, ownerClient := f.user(testutil.UserOptions{})
	id := f.clip(clipSeed{Author: owner.ID})
	anon := f.anon()
	// Errors count too: the limit runs before the access check.
	anon.Do("POST", clipPath(missingID, "/views"), nil).Expect(t, 404)
	for range 59 {
		anon.Do("POST", clipPath(id, "/views"), nil).Expect(t, 204)
	}
	res := anon.Do("POST", clipPath(id, "/views"), nil)
	expectError(t, res, 429, "rate_limited", "recordClipView")
	if viewerCookie(res) != nil {
		t.Fatal("cookie set on 429")
	}
	// Signed-in viewers are not limited.
	ownerClient.Do("POST", clipPath(id, "/views"), nil).Expect(t, 204)
}
