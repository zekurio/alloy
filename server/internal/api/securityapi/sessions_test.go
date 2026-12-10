package securityapi_test

import (
	"strings"
	"testing"

	"github.com/zekurio/alloy/server/internal/spectest"
	"github.com/zekurio/alloy/server/internal/testutil"
)

type sessionSummary struct {
	ID      string `json:"id"`
	Current bool   `json:"current"`
}

func TestListMySessions(t *testing.T) {
	f := newFixture(t)
	m := f.member()
	other := testutil.SessionCookie(t, f.pool, m.user.ID)
	stranger := f.member()

	res := spectest.Check(t, m.client.Get("/api/v1/me/sessions").Expect(t, 200), "listMySessions")
	var body struct{ Items []sessionSummary }
	res.JSON(t, &body)
	if len(body.Items) != 2 {
		t.Fatalf("sessions: %+v, want 2", body.Items)
	}
	if body.Items[0].ID != f.sessionID(m.cookie) || !body.Items[0].Current {
		t.Fatalf("first session %+v, want the current one", body.Items[0])
	}
	if body.Items[1].ID != f.sessionID(other) || body.Items[1].Current {
		t.Fatalf("second session %+v, want the other one", body.Items[1])
	}
	for _, s := range body.Items {
		if s.ID == f.sessionID(stranger.cookie) {
			t.Fatal("listed another user's session")
		}
	}

	expectCode(t, spectest.Check(t, f.anon.Get("/api/v1/me/sessions"), "listMySessions"), 401, "unauthorized")
	disabled := testutil.CreateUser(t, f.pool, testutil.UserOptions{Status: "disabled"})
	client := f.server.As(testutil.SessionCookie(t, f.pool, disabled.ID))
	expectCode(t, spectest.Check(t, client.Get("/api/v1/me/sessions"), "listMySessions"), 403, "forbidden")
}

func TestRevokeMyOtherSessions(t *testing.T) {
	f := newFixture(t)
	m := f.member()
	testutil.SessionCookie(t, f.pool, m.user.ID)
	testutil.SessionCookie(t, f.pool, m.user.ID)
	// Expired sessions go too.
	if _, err := f.pool.Exec(f.ctx,
		`insert into auth_session (token_hash, user_id, expires_at, last_seen_at)
		 values ('expired', $1, now() - interval '1 day', now() - interval '91 days')`, m.user.ID); err != nil {
		t.Fatal(err)
	}
	stranger := f.member()

	res := m.client.Do("DELETE", "/api/v1/me/sessions", nil)
	spectest.Check(t, res.Expect(t, 204), "revokeMyOtherSessions")
	if n := f.count(`select count(*) from auth_session where user_id = $1`, m.user.ID); n != 1 {
		t.Fatalf("%d sessions left, want only the current one", n)
	}
	m.client.Get("/api/v1/me/sessions").Expect(t, 200)
	stranger.client.Get("/api/v1/me/sessions").Expect(t, 200)

	expectCode(t, spectest.Check(t, f.anon.Do("DELETE", "/api/v1/me/sessions", nil), "revokeMyOtherSessions"), 401, "unauthorized")
}

func TestRevokeMySession(t *testing.T) {
	f := newFixture(t)
	m := f.member()
	otherCookie := testutil.SessionCookie(t, f.pool, m.user.ID)
	otherID := f.sessionID(otherCookie)
	stranger := f.member()
	strangerID := f.sessionID(stranger.cookie)

	t.Run("another user's session is not found and stays", func(t *testing.T) {
		res := m.client.Do("DELETE", "/api/v1/me/sessions/"+strangerID, nil)
		expectCode(t, spectest.Check(t, res, "revokeMySession"), 404, "not_found")
		stranger.client.Get("/api/v1/me/sessions").Expect(t, 200)
	})

	t.Run("the current session is refused and nothing changes", func(t *testing.T) {
		currentID := f.sessionID(m.cookie)
		res := m.client.Do("DELETE", "/api/v1/me/sessions/"+strings.ToUpper(currentID), nil)
		expectCode(t, spectest.Check(t, res, "revokeMySession"), 400, "current_session")
		if cookies := res.Header.Values("Set-Cookie"); len(cookies) > 0 {
			t.Fatalf("cookies changed: %v", cookies)
		}
		m.client.Get("/api/v1/me/sessions").Expect(t, 200)
	})

	t.Run("malformed id", func(t *testing.T) {
		res := m.client.Do("DELETE", "/api/v1/me/sessions/nope", nil)
		expectCode(t, spectest.Check(t, res, "revokeMySession"), 400, "validation_failed")
	})

	t.Run("another session of the caller", func(t *testing.T) {
		// Matched case-insensitively.
		res := m.client.Do("DELETE", "/api/v1/me/sessions/"+strings.ToUpper(otherID), nil)
		spectest.Check(t, res.Expect(t, 204), "revokeMySession")
		f.server.As(otherCookie).Get("/api/v1/me/sessions").Expect(t, 401)
		res = m.client.Do("DELETE", "/api/v1/me/sessions/"+otherID, nil)
		expectCode(t, spectest.Check(t, res, "revokeMySession"), 404, "not_found")
	})

	t.Run("signed out", func(t *testing.T) {
		res := f.anon.Do("DELETE", "/api/v1/me/sessions/"+otherID, nil)
		expectCode(t, spectest.Check(t, res, "revokeMySession"), 401, "unauthorized")
	})
}

// The mutating operations share the 30-per-minute auth bucket, which counts
// before the session check.
func TestSharedAuthRateLimit(t *testing.T) {
	f := newFixture(t)
	m := f.member()
	for i := 0; i < 15; i++ {
		f.anon.Do("DELETE", "/api/v1/me/sessions", nil).Expect(t, 401)
		m.client.Do("DELETE", "/api/v1/me/sessions", nil).Expect(t, 204)
	}
	// Reads are not limited.
	m.client.Get("/api/v1/me/passkeys").Expect(t, 200)
	res := m.client.Do("POST", "/api/v1/me/recovery-key", nil)
	expectCode(t, spectest.Check(t, res, "rotateMyRecoveryKey"), 429, "rate_limited")
	if res.Header.Get("Retry-After") == "" {
		t.Fatal("no Retry-After")
	}
	expectCode(t, spectest.Check(t, m.client.Do("DELETE", "/api/v1/me/sessions", nil), "revokeMyOtherSessions"), 429, "rate_limited")
}
