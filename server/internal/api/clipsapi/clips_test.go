package clipsapi_test

import (
	"net/http"
	"os"
	"path/filepath"
	"strings"
	"testing"
	"time"

	"github.com/zekurio/alloy/server/internal/clips"
	"github.com/zekurio/alloy/server/internal/spectest"
	"github.com/zekurio/alloy/server/internal/testutil"
)

const missingID = "00000000-0000-4000-8000-000000000000"

func clipPath(id string, suffix ...string) string {
	return "/api/v1/clips/" + id + strings.Join(suffix, "")
}

func expectError(t *testing.T, res *testutil.Response, status int, code, operationID string) {
	t.Helper()
	res.Expect(t, status)
	spectest.Check(t, res, operationID)
	if got := res.ErrorCode(); got != code {
		t.Fatalf("error code %q, want %q: %s", got, code, res.Body)
	}
}

func TestGetClip(t *testing.T) {
	f := newFixture(t)
	owner, ownerClient := f.user(testutil.UserOptions{})
	_, otherClient := f.user(testutil.UserOptions{})
	_, adminClient := f.user(testutil.UserOptions{Role: "admin"})
	disabled, disabledClient := f.user(testutil.UserOptions{Status: "disabled"})
	mentioned := testutil.CreateUser(t, f.pool, testutil.UserOptions{})
	anon := f.anon()

	public := f.clip(clipSeed{Author: owner.ID, Title: "public"})
	f.exec(`insert into clip_mention (clip_id, mentioned_user_id) values ($1, $2)`, public, mentioned.ID)
	unlisted := f.clip(clipSeed{Author: owner.ID, Privacy: clips.PrivacyUnlisted})
	private := f.clip(clipSeed{Author: owner.ID, Privacy: clips.PrivacyPrivate})
	processing := f.clip(clipSeed{Author: owner.ID, Status: clips.StatusProcessing, Unpublished: true})
	byDisabled := f.clip(clipSeed{Author: disabled.ID})

	res := spectest.Check(t, anon.Get(clipPath(public)).Expect(t, http.StatusOK), "getClip")
	var body clips.Clip
	res.JSON(t, &body)
	if body.ID != public || body.Mentions == nil || len(*body.Mentions) != 1 || (*body.Mentions)[0].ID != mentioned.ID {
		t.Fatalf("clip = %+v", body)
	}
	// Uppercase ids are accepted and lowercased.
	anon.Get(clipPath(strings.ToUpper(public))).Expect(t, http.StatusOK)

	cases := []struct {
		name   string
		client *testutil.Client
		id     string
		want   int
	}{
		{"unlisted anonymous", anon, unlisted, 200},
		{"private anonymous", anon, private, 404},
		{"private other user", otherClient, private, 404},
		{"private owner", ownerClient, private, 200},
		{"private admin", adminClient, private, 200},
		{"processing anonymous", anon, processing, 404},
		{"processing other user", otherClient, processing, 404},
		{"processing owner", ownerClient, processing, 200},
		{"processing admin", adminClient, processing, 200},
		{"disabled author anonymous", anon, byDisabled, 404},
		{"disabled author other user", otherClient, byDisabled, 404},
		{"disabled author as owner", disabledClient, byDisabled, 404},
		{"disabled author admin", adminClient, byDisabled, 200},
		{"missing", anon, missingID, 404},
	}
	for _, tc := range cases {
		t.Run(tc.name, func(t *testing.T) {
			res := spectest.Check(t, tc.client.Get(clipPath(tc.id)), "getClip")
			res.Expect(t, tc.want)
			if tc.want == 404 && res.ErrorCode() != "not_found" {
				t.Fatalf("code %q", res.ErrorCode())
			}
		})
	}
	expectError(t, anon.Get(clipPath("not-a-uuid")), 400, "validation_failed", "getClip")

	// One statement anonymous; the session lookup adds one.
	if n := f.statements(func() { anon.Get(clipPath(public)).Expect(t, 200) }); n != 1 {
		t.Errorf("anonymous getClip ran %d statements, want 1", n)
	}
	if n := f.statements(func() { ownerClient.Get(clipPath(public)).Expect(t, 200) }); n != 2 {
		t.Errorf("signed-in getClip ran %d statements, want 2", n)
	}
}

func TestUpdateClip(t *testing.T) {
	f := newFixture(t)
	owner, ownerClient := f.user(testutil.UserOptions{})
	_, otherClient := f.user(testutil.UserOptions{})
	_, adminClient := f.user(testutil.UserOptions{Role: "admin"})
	disabled, disabledClient := f.user(testutil.UserOptions{Status: "disabled"})
	friend := testutil.CreateUser(t, f.pool, testutil.UserOptions{})
	gameID := f.game("Custom Game", "custom-game")

	id := f.clip(clipSeed{Author: owner.ID, Privacy: clips.PrivacyPrivate, Unpublished: true})
	f.exec(`insert into clip_tag (clip_id, tag) values ($1, 'old')`, id)
	sub := f.hub.Subscribe(owner.ID)
	defer sub.Close()

	body := map[string]any{
		"title":            "  New title  ",
		"description":      "  hello  ",
		"gameId":           strings.ToUpper(gameID),
		"mentionedUserIds": []string{strings.ToUpper(friend.ID), friend.ID, owner.ID, missingID},
		"tags":             []string{"#Ace", "ace", "Clutch!", "#"},
	}
	res := spectest.Check(t, ownerClient.Do("PATCH", clipPath(id), spectest.Request(t, "updateClip", body)).Expect(t, 200), "updateClip")
	var got clips.Clip
	res.JSON(t, &got)
	if got.Title != "New title" || got.Description == nil || *got.Description != "hello" ||
		got.GameID == nil || *got.GameID != gameID || got.Game == nil || *got.Game != "Custom Game" ||
		got.GameRef == nil || strings.Join(got.Tags, ",") != "ace,clutch" ||
		got.Mentions == nil || len(*got.Mentions) != 1 || (*got.Mentions)[0].ID != friend.ID {
		t.Fatalf("updated clip = %+v", got)
	}
	if e, ok := nextEvent(t, sub).(clips.QueueUpsert); !ok || e.Clip.ID != id {
		t.Fatalf("event = %#v", e)
	}

	// "" clears the description, null detaches the game, and empty lists
	// clear mentions and tags; other fields stay.
	res = ownerClient.Do("PATCH", clipPath(id), map[string]any{
		"description": "   ", "gameId": nil, "mentionedUserIds": []string{}, "tags": []string{},
	}).Expect(t, 200)
	res.JSON(t, &got)
	if got.Title != "New title" || got.Description != nil || got.GameID != nil || got.Game != nil ||
		len(got.Tags) != 0 || len(*got.Mentions) != 0 {
		t.Fatalf("cleared clip = %+v", got)
	}
	claims, _ := f.hooks.Snapshot()
	if len(claims) != 0 {
		t.Fatalf("claims without a publish: %+v", claims)
	}

	// Making a ready clip public stamps publishedAt once and claims
	// webhook deliveries in the update's transaction.
	f.hooks.SetResult(2)
	res = ownerClient.Do("PATCH", clipPath(id), map[string]any{"privacy": "public"}).Expect(t, 200)
	res.JSON(t, &got)
	if got.Privacy != "public" || got.PublishedAt == nil {
		t.Fatalf("published clip = %+v", got)
	}
	firstStamp := *got.PublishedAt
	claims, woken := f.hooks.Snapshot()
	if len(claims) != 1 || claims[0].ClipID != id || claims[0].DedupKey != "" || !claims[0].InTx ||
		woken[len(woken)-1] != 2 {
		t.Fatalf("claims %+v woken %v", claims, woken)
	}
	// Public again while already public: no new claim, stamp kept.
	adminClient.Do("PATCH", clipPath(id), map[string]any{"privacy": "public"}).Expect(t, 200)
	if claims, _ = f.hooks.Snapshot(); len(claims) != 1 {
		t.Fatalf("claimed while already public: %+v", claims)
	}
	// A round trip through private keeps the first stamp.
	time.Sleep(5 * time.Millisecond)
	ownerClient.Do("PATCH", clipPath(id), map[string]any{"privacy": "private"}).Expect(t, 200)
	res = ownerClient.Do("PATCH", clipPath(id), map[string]any{"privacy": "public"}).Expect(t, 200)
	res.JSON(t, &got)
	if got.PublishedAt == nil || got.PublishedAt.String() != firstStamp.String() {
		t.Fatalf("publishedAt moved from %s to %v", firstStamp, got.PublishedAt)
	}

	// A clip that is not ready is stamped later, by the pipeline.
	processing := f.clip(clipSeed{Author: owner.ID, Status: clips.StatusProcessing, Privacy: clips.PrivacyPrivate, Unpublished: true})
	res = ownerClient.Do("PATCH", clipPath(processing), map[string]any{"privacy": "public"}).Expect(t, 200)
	res.JSON(t, &got)
	if got.PublishedAt != nil {
		t.Fatalf("processing clip stamped: %+v", got)
	}

	// The admin may edit someone else's clip.
	spectest.Check(t, adminClient.Do("PATCH", clipPath(id), map[string]any{"title": "By admin"}).Expect(t, 200), "updateClip")

	for name, body := range map[string]any{
		"blank title":      map[string]any{"title": "   "},
		"long title":       map[string]any{"title": strings.Repeat("x", 101)},
		"null title":       map[string]any{"title": nil},
		"null description": map[string]any{"description": nil},
		"long description": map[string]any{"description": strings.Repeat("x", 2001)},
		"bad game id":      map[string]any{"gameId": "nope"},
		"bad privacy":      map[string]any{"privacy": "friends"},
		"too many tags":    map[string]any{"tags": []string{"a", "b", "c", "d", "e", "f", "g", "h", "i", "j", "k"}},
		"long tag":         map[string]any{"tags": []string{strings.Repeat("a", 52)}},
		"bad mention":      map[string]any{"mentionedUserIds": []string{"x"}},
		"wrong title type": map[string]any{"title": 5},
		"not an object":    []int{1},
		"null mentions":    map[string]any{"mentionedUserIds": nil},
	} {
		t.Run(name, func(t *testing.T) {
			expectError(t, ownerClient.Do("PATCH", clipPath(id), body), 400, "validation_failed", "updateClip")
		})
	}
	expectError(t, ownerClient.Do("PATCH", clipPath(id), map[string]any{"gameId": missingID}), 400, "bad_request", "updateClip")
	expectError(t, ownerClient.Do("PATCH", clipPath("x"), map[string]any{}), 400, "validation_failed", "updateClip")
	expectError(t, f.anon().Do("PATCH", clipPath(id), map[string]any{}), 401, "unauthorized", "updateClip")
	expectError(t, otherClient.Do("PATCH", clipPath(id), map[string]any{"title": "x"}), 403, "forbidden", "updateClip")
	ownClip := f.clip(clipSeed{Author: disabled.ID})
	expectError(t, disabledClient.Do("PATCH", clipPath(ownClip), map[string]any{"title": "x"}), 403, "forbidden", "updateClip")
	expectError(t, ownerClient.Do("PATCH", clipPath(missingID), map[string]any{"title": "x"}), 404, "not_found", "updateClip")
}

func TestDeleteClip(t *testing.T) {
	f := newFixture(t)
	owner, ownerClient := f.user(testutil.UserOptions{})
	_, otherClient := f.user(testutil.UserOptions{})
	_, adminClient := f.user(testutil.UserOptions{Role: "admin"})

	id := f.clip(clipSeed{Author: owner.ID})
	dir := strings.TrimSuffix(queryValue[string](f, `select source_key from clip where id = $1`, id), "/source.mp4")
	thumbKey := dir + "/thumb-1.jpg"
	f.exec(`update clip set thumb_key = $2, waveform_key = $3 where id = $1`, id, thumbKey, dir+"/waveform.m4a")
	renditionKey := f.rendition(id, "720p60", true)
	stagedKey := dir + "/upload.mp4"
	f.exec(`insert into upload_ticket (owner_id, target_id, storage_key, content_type, expected_bytes, expires_at)
		values ($1, $2, $3, 'video/mp4', 10, now() + interval '1 hour')`, owner.ID, id, stagedKey)
	for _, key := range []string{dir + "/source.mp4", dir + "/orphan-run.mp4"} {
		if _, err := f.storage.Clips.Put(key, strings.NewReader("bytes")); err != nil {
			t.Fatal(err)
		}
	}
	// A file Alloy did not name is not queued.
	if err := os.WriteFile(filepath.Join(f.storage.Clips.Root(), dir, "hand copied?.mp4"), []byte("x"), 0o644); err != nil {
		t.Fatal(err)
	}
	if _, err := f.storage.Thumbnails.Put(thumbKey, strings.NewReader("jpg")); err != nil {
		t.Fatal(err)
	}
	sub := f.hub.Subscribe(owner.ID)
	defer sub.Close()

	expectError(t, otherClient.Do("DELETE", clipPath(id), nil), 403, "forbidden", "deleteClip")
	spectest.Check(t, ownerClient.Do("DELETE", clipPath(id), nil).Expect(t, 204), "deleteClip")

	if n := queryValue[int](f, `select count(*) from clip where id = $1`, id); n != 0 {
		t.Fatal("clip row survived")
	}
	if n := queryValue[int](f, `select count(*) from upload_ticket where target_id = $1`, id); n != 0 {
		t.Fatal("upload ticket survived")
	}
	rows, err := f.pool.Query(t.Context(), `select namespace, storage_key, abort_upload from storage_deletion`)
	if err != nil {
		t.Fatal(err)
	}
	queued := map[string]bool{}
	for rows.Next() {
		var ns, key string
		var abort bool
		if err := rows.Scan(&ns, &key, &abort); err != nil {
			t.Fatal(err)
		}
		queued[ns+":"+key] = abort
	}
	want := map[string]bool{
		"clips:" + dir + "/source.mp4":     false,
		"clips:" + dir + "/waveform.m4a":   false,
		"clips:" + dir + "/orphan-run.mp4": false,
		"clips:" + renditionKey:            false,
		"clips:" + stagedKey:               true,
		"thumbnails:" + thumbKey:           false,
	}
	if len(queued) != len(want) {
		t.Fatalf("queued %v, want %v", queued, want)
	}
	for key, abort := range want {
		if got, ok := queued[key]; !ok || got != abort {
			t.Fatalf("queued %v, want %v", queued, want)
		}
	}
	if e, ok := nextEvent(t, sub).(clips.QueueRemove); !ok || e.ID != id {
		t.Fatalf("event = %#v", e)
	}
	_, _, mediaStopped := f.media.Snapshot()
	if len(mediaStopped) != 1 || mediaStopped[0] != id || len(f.uploads.Stopped) != 1 || f.uploads.Stopped[0] != id {
		t.Fatalf("gates: media %v uploads %v", mediaStopped, f.uploads.Stopped)
	}

	expectError(t, ownerClient.Do("DELETE", clipPath(id), nil), 404, "not_found", "deleteClip")
	other := f.clip(clipSeed{Author: owner.ID, Status: clips.StatusPending, NoSource: true})
	spectest.Check(t, adminClient.Do("DELETE", clipPath(other), nil).Expect(t, 204), "deleteClip")
	expectError(t, ownerClient.Do("DELETE", clipPath("x"), nil), 400, "validation_failed", "deleteClip")
	expectError(t, f.anon().Do("DELETE", clipPath(missingID), nil), 401, "unauthorized", "deleteClip")
}

func TestDismissClipFromQueue(t *testing.T) {
	f := newFixture(t)
	owner, ownerClient := f.user(testutil.UserOptions{})
	_, adminClient := f.user(testutil.UserOptions{Role: "admin"})
	disabled, disabledClient := f.user(testutil.UserOptions{Status: "disabled"})
	idle := f.clip(clipSeed{Author: owner.ID})
	active := f.clip(clipSeed{Author: owner.ID, Status: clips.StatusProcessing, Unpublished: true})
	sub := f.hub.Subscribe(owner.ID)
	defer sub.Close()

	spectest.Check(t, ownerClient.Do("POST", clipPath(idle, "/queue-dismissal"), nil).Expect(t, 204), "dismissClipFromQueue")
	if e, ok := nextEvent(t, sub).(clips.QueueRemove); !ok || e.ID != idle {
		t.Fatalf("idle dismissal event = %#v", e)
	}
	first := queryValue[time.Time](f, `select queue_dismissed_at from clip where id = $1`, idle)
	ownerClient.Do("POST", clipPath(idle, "/queue-dismissal"), nil).Expect(t, 204)
	nextEvent(t, sub)
	if again := queryValue[time.Time](f, `select queue_dismissed_at from clip where id = $1`, idle); !again.Equal(first) {
		t.Fatalf("dismissal time moved from %v to %v", first, again)
	}

	ownerClient.Do("POST", clipPath(active, "/queue-dismissal"), nil).Expect(t, 204)
	if e, ok := nextEvent(t, sub).(clips.QueueUpsert); !ok || e.Clip.ID != active {
		t.Fatalf("active dismissal event = %#v", e)
	}

	expectError(t, adminClient.Do("POST", clipPath(active, "/queue-dismissal"), nil), 404, "not_found", "dismissClipFromQueue")
	expectError(t, ownerClient.Do("POST", clipPath(missingID, "/queue-dismissal"), nil), 404, "not_found", "dismissClipFromQueue")
	expectError(t, ownerClient.Do("POST", clipPath("x", "/queue-dismissal"), nil), 400, "validation_failed", "dismissClipFromQueue")
	expectError(t, f.anon().Do("POST", clipPath(idle, "/queue-dismissal"), nil), 401, "unauthorized", "dismissClipFromQueue")
	own := f.clip(clipSeed{Author: disabled.ID})
	expectError(t, disabledClient.Do("POST", clipPath(own, "/queue-dismissal"), nil), 403, "forbidden", "dismissClipFromQueue")
}

func TestReannounceClip(t *testing.T) {
	f := newFixture(t)
	owner, ownerClient := f.user(testutil.UserOptions{})
	_, adminClient := f.user(testutil.UserOptions{Role: "admin"})
	id := f.clip(clipSeed{Author: owner.ID})

	f.hooks.SetResult(2)
	spectest.Check(t, adminClient.Do("POST", clipPath(id, "/reannounce"), nil).Expect(t, 204), "reannounceClip")
	claims, woken := f.hooks.Snapshot()
	if len(claims) != 1 || claims[0].ClipID != id || !strings.HasPrefix(claims[0].DedupKey, "clip.reannounce:"+id+":") ||
		len(claims[0].DedupKey) != len("clip.reannounce:"+id+":")+36 || len(woken) != 1 || woken[0] != 2 {
		t.Fatalf("claims %+v woken %v", claims, woken)
	}

	f.hooks.SetResult(0)
	expectError(t, adminClient.Do("POST", clipPath(missingID, "/reannounce"), nil), 409, "conflict", "reannounceClip")
	expectError(t, adminClient.Do("POST", clipPath("x", "/reannounce"), nil), 400, "validation_failed", "reannounceClip")
	expectError(t, ownerClient.Do("POST", clipPath(id, "/reannounce"), nil), 403, "forbidden", "reannounceClip")
	expectError(t, f.anon().Do("POST", clipPath(id, "/reannounce"), nil), 401, "unauthorized", "reannounceClip")
	// Three per minute per IP.
	res := adminClient.Do("POST", clipPath(id, "/reannounce"), nil)
	expectError(t, res, 429, "rate_limited", "reannounceClip")
	if res.Header.Get("Retry-After") == "" {
		t.Fatal("no Retry-After")
	}
}
