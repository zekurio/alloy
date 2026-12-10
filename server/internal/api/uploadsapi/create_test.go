package uploadsapi

import (
	"context"
	"net/http"
	"slices"
	"strings"
	"sync"
	"testing"
	"time"

	"github.com/zekurio/alloy/server/internal/spectest"
	"github.com/zekurio/alloy/server/internal/storage"
	"github.com/zekurio/alloy/server/internal/testutil"
	"github.com/zekurio/alloy/server/internal/uploads"
)

func TestCreateClip(t *testing.T) {
	t.Parallel()
	f := setup(t)
	ctx := context.Background()
	alice, c := f.user(testutil.UserOptions{})
	bob := testutil.CreateUser(t, f.pool, testutil.UserOptions{})
	var gameID string
	if err := f.pool.QueryRow(ctx,
		`insert into game (source, name, slug) values ('custom', 'Test Game', 'test-game') returning id`,
	).Scan(&gameID); err != nil {
		t.Fatal(err)
	}

	t.Run("video", func(t *testing.T) {
		clientID := "6F1C6F43-6C1D-4E83-9D43-6F6A5B6C7D8E"
		before := time.Now().Unix()
		res := spectest.Check(t, create(t, c, createBody{
			"clientClipId":     clientID,
			"filename":         "ignored.mp4",
			"contentType":      "video/mp4",
			"sizeBytes":        1234,
			"title":            "  Hello  ",
			"description":      "   ",
			"gameId":           gameID,
			"privacy":          "unlisted",
			"mentionedUserIds": []string{bob.ID, strings.ToUpper(bob.ID), alice.ID, "00000000-0000-4000-8000-000000000000"},
			"tags":             []string{"#Fun", "fun", "x-y z", "###"},
			"durationMs":       30000,
			"trimStartMs":      1000,
			"trimEndMs":        5000,
		}).Expect(t, http.StatusCreated), "createClip")
		var out struct {
			ClipID string `json:"clipId"`
			Ticket struct {
				ChunkSizeBytes int64     `json:"chunkSizeBytes"`
				ExpiresAt      time.Time `json:"expiresAt"`
			} `json:"ticket"`
		}
		res.JSON(t, &out)
		if out.ClipID != strings.ToLower(clientID) {
			t.Fatalf("clipId = %q", out.ClipID)
		}
		if out.Ticket.ChunkSizeBytes != storage.UploadPartSize {
			t.Fatalf("chunk = %d", out.Ticket.ChunkSizeBytes)
		}
		ttl := int64(f.cfg.Limits().UploadTTLSec)
		if exp := out.Ticket.ExpiresAt.Unix(); exp < before+ttl || exp > time.Now().Unix()+ttl || out.Ticket.ExpiresAt.Nanosecond() != 0 {
			t.Fatalf("expiresAt = %v", out.Ticket.ExpiresAt)
		}

		var (
			status, privacy, title, kind string
			description, game            *string
			trimStart, trimEnd           *int32
			cleanup                      time.Time
		)
		if err := f.pool.QueryRow(ctx,
			`select status, privacy, title, description, game, media_kind, trim_start_ms, trim_end_ms, upload_cleanup_at from clip where id = $1`,
			out.ClipID).Scan(&status, &privacy, &title, &description, &game, &kind, &trimStart, &trimEnd, &cleanup); err != nil {
			t.Fatal(err)
		}
		if status != "pending" || privacy != "unlisted" || title != "Hello" || description != nil || kind != "video" ||
			game == nil || *game != "Test Game" || trimStart == nil || *trimStart != 1000 || *trimEnd != 5000 ||
			!cleanup.Equal(out.Ticket.ExpiresAt) {
			t.Fatalf("row = %s %s %q %v %v %s %v %v %v", status, privacy, title, description, game, kind, trimStart, trimEnd, cleanup)
		}
		var tags, mentions []string
		f.pool.QueryRow(ctx, `select coalesce(array_agg(tag order by tag), '{}') from clip_tag where clip_id = $1`, out.ClipID).Scan(&tags)
		f.pool.QueryRow(ctx, `select coalesce(array_agg(mentioned_user_id::text), '{}') from clip_mention where clip_id = $1`, out.ClipID).Scan(&mentions)
		if !slices.Equal(tags, []string{"fun", "xyz"}) || !slices.Equal(mentions, []string{bob.ID}) {
			t.Fatalf("tags = %v mentions = %v", tags, mentions)
		}
		ticket := f.ticket(out.ClipID)
		if ticket == nil || ticket.OwnerID != alice.ID || ticket.ExpectedBytes != 1234 || ticket.ContentType != "video/mp4" ||
			!strings.HasPrefix(ticket.StorageKey, "uploads/"+out.ClipID+"/") || !strings.HasSuffix(ticket.StorageKey, "/source.mp4") {
			t.Fatalf("ticket = %+v", ticket)
		}

		// The same id again is a conflict, whoever's it is.
		res = create(t, c, createBody{"clientClipId": clientID, "contentType": "video/mp4", "sizeBytes": 10, "title": "x"})
		spectest.Check(t, res.Expect(t, http.StatusConflict), "createClip")
		if res.ErrorCode() != "clip_id_conflict" {
			t.Fatalf("code = %s", res.ErrorCode())
		}
	})

	t.Run("screenshot and full-range trim", func(t *testing.T) {
		id := createOK(t, c, createBody{"contentType": "image/png", "sizeBytes": 2048, "title": "shot", "width": 100, "height": 50})
		var kind string
		var trimStart *int32
		f.pool.QueryRow(ctx, `select media_kind, trim_start_ms from clip where id = $1`, id).Scan(&kind, &trimStart)
		if kind != "image" || trimStart != nil {
			t.Fatalf("kind = %s trim = %v", kind, trimStart)
		}
		id = createOK(t, c, createBody{"contentType": "video/mp4", "sizeBytes": 1, "title": "t", "durationMs": 10000, "trimStartMs": 20, "trimEndMs": 9990})
		f.pool.QueryRow(ctx, `select trim_start_ms from clip where id = $1`, id).Scan(&trimStart)
		if trimStart != nil {
			t.Fatalf("full-range trim stored %v", *trimStart)
		}
	})

	t.Run("validation", func(t *testing.T) {
		for name, body := range map[string]createBody{
			"blank title":       {"contentType": "video/mp4", "sizeBytes": 1, "title": "   "},
			"long title":        {"contentType": "video/mp4", "sizeBytes": 1, "title": strings.Repeat("é", 101)},
			"missing size":      {"contentType": "video/mp4", "title": "x"},
			"zero size":         {"contentType": "video/mp4", "sizeBytes": 0, "title": "x"},
			"bad type":          {"contentType": "video/webm", "sizeBytes": 1, "title": "x"},
			"null description":  {"contentType": "video/mp4", "sizeBytes": 1, "title": "x", "description": nil},
			"bad privacy":       {"contentType": "video/mp4", "sizeBytes": 1, "title": "x", "privacy": "secret"},
			"bad mention":       {"contentType": "video/mp4", "sizeBytes": 1, "title": "x", "mentionedUserIds": []string{"nope"}},
			"too many tags":     {"contentType": "video/mp4", "sizeBytes": 1, "title": "x", "tags": slices.Repeat([]string{"a"}, 11)},
			"long tag":          {"contentType": "video/mp4", "sizeBytes": 1, "title": "x", "tags": []string{strings.Repeat("a", 52)}},
			"one-sided trim":    {"contentType": "video/mp4", "sizeBytes": 1, "title": "x", "trimStartMs": 0},
			"short trim":        {"contentType": "video/mp4", "sizeBytes": 1, "title": "x", "trimStartMs": 0, "trimEndMs": 999},
			"clamped trim":      {"contentType": "video/mp4", "sizeBytes": 1, "title": "x", "durationMs": 1500, "trimStartMs": 1000, "trimEndMs": 2500},
			"big screenshot":    {"contentType": "image/png", "sizeBytes": 52428801, "title": "x"},
			"screenshot pixels": {"contentType": "image/png", "sizeBytes": 1, "title": "x", "width": 10000, "height": 10000},
			"screenshot trim":   {"contentType": "image/jpeg", "sizeBytes": 1, "title": "x", "durationMs": 5},
			"fractional size":   {"contentType": "video/mp4", "sizeBytes": 1.5, "title": "x"},
		} {
			res := create(t, c, body)
			spectest.Check(t, res.Expect(t, http.StatusBadRequest), "createClip")
			if res.ErrorCode() != "validation_failed" {
				t.Errorf("%s: code = %s", name, res.ErrorCode())
			}
		}
		res := create(t, c, createBody{"contentType": "video/mp4", "sizeBytes": 1, "title": "x", "gameId": "00000000-0000-4000-8000-000000000000"})
		spectest.Check(t, res.Expect(t, http.StatusBadRequest), "createClip")
		if res.ErrorCode() != "bad_request" || !strings.Contains(string(res.Body), "Unknown game") {
			t.Fatalf("unknown game: %s", res.Body)
		}
	})

	t.Run("auth", func(t *testing.T) {
		spectest.Check(t, create(t, f.client, videoBody(1)).Expect(t, http.StatusUnauthorized), "createClip")
		_, disabled := f.user(testutil.UserOptions{Status: "disabled"})
		spectest.Check(t, create(t, disabled, videoBody(1)).Expect(t, http.StatusForbidden), "createClip")
	})

	t.Run("account deletion", func(t *testing.T) {
		carol, cc := f.user(testutil.UserOptions{})
		f.accounts.mu.Lock()
		f.accounts.deleting[carol.ID] = true
		f.accounts.mu.Unlock()
		res := create(t, cc, videoBody(1))
		spectest.Check(t, res.Expect(t, http.StatusConflict), "createClip")
		if res.ErrorCode() != "account_deletion_in_progress" {
			t.Fatalf("code = %s", res.ErrorCode())
		}
	})
}

func TestCreateClipQuota(t *testing.T) {
	t.Parallel()
	f := setup(t)
	alice, c := f.user(testutil.UserOptions{})
	f.setQuota(alice.ID, 1000)

	// Exactly at the boundary fits; one byte more does not.
	createOK(t, c, videoBody(600))
	res := create(t, c, videoBody(401))
	spectest.Check(t, res.Expect(t, http.StatusRequestEntityTooLarge), "createClip")
	var body struct {
		Error struct {
			Code    string                              `json:"code"`
			Details uploads.StorageQuotaExceededDetails `json:"details"`
		} `json:"error"`
	}
	res.JSON(t, &body)
	if body.Error.Code != "storage_quota_exceeded" || body.Error.Details.UsedBytes != 600 || body.Error.Details.QuotaBytes != 1000 {
		t.Fatalf("body = %s", res.Body)
	}
	createOK(t, c, videoBody(400))
	// No staged key leaks from the refused create.
	var tickets int
	f.pool.QueryRow(context.Background(), `select count(*) from upload_ticket where owner_id = $1`, alice.ID).Scan(&tickets)
	if tickets != 2 {
		t.Fatalf("tickets = %d", tickets)
	}
}

func TestCreateClipConcurrentQuota(t *testing.T) {
	t.Parallel()
	f := setup(t)
	alice, c := f.user(testutil.UserOptions{})
	f.setQuota(alice.ID, 100)

	const racers = 6
	statuses := make([]int, racers)
	var wg sync.WaitGroup
	start := make(chan struct{})
	for i := range racers {
		wg.Go(func() {
			<-start
			statuses[i] = create(t, c, videoBody(60)).StatusCode
		})
	}
	close(start)
	wg.Wait()
	created := 0
	for _, status := range statuses {
		switch status {
		case http.StatusCreated:
			created++
		case http.StatusRequestEntityTooLarge:
		default:
			t.Fatalf("status %d", status)
		}
	}
	if created != 1 {
		t.Fatalf("%d creates fit a quota with room for one: %v", created, statuses)
	}
}

func TestCreateClipRateLimit(t *testing.T) {
	t.Parallel()
	f := setup(t)
	_, c := f.user(testutil.UserOptions{})
	// The limiter runs before validation, so invalid bodies count too.
	for range 120 {
		create(t, c, createBody{}).Expect(t, http.StatusBadRequest)
	}
	res := create(t, c, videoBody(1))
	spectest.Check(t, res.Expect(t, http.StatusTooManyRequests), "createClip")
	if res.Header.Get("Retry-After") == "" {
		t.Fatal("no Retry-After")
	}
	// Per user: someone else is not limited.
	_, other := f.user(testutil.UserOptions{})
	createOK(t, other, videoBody(1))
}
