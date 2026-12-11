package authapi

import (
	"net/http"
	"testing"

	"github.com/jackc/pgx/v5/pgxpool"

	"github.com/zekurio/alloy/server/internal/auth"
	"github.com/zekurio/alloy/server/internal/httpx"
	"github.com/zekurio/alloy/server/internal/identity"
	"github.com/zekurio/alloy/server/internal/logx"
	"github.com/zekurio/alloy/server/internal/testutil"
)

func TestGetSession(t *testing.T) {
	f := newFixture(t)

	// No cookie: null and no cookie work at all.
	res := f.call(f.browser, "getSession", "GET", "/api/v1/auth/session", nil).Expect(t, 200)
	if string(res.Body) != "null\n" || len(res.Cookies()) != 0 {
		t.Fatalf("anonymous session: %q, cookies %v", res.Body, res.Cookies())
	}

	// A valid session is returned and its cookies renewed with the same token.
	user := f.user(testutil.UserOptions{})
	cookieValue := testutil.SessionCookie(t, f.pool, user.ID)
	browser := f.browser.As(cookieValue)
	res = f.call(browser, "getSession", "GET", "/api/v1/auth/session", nil).Expect(t, 200)
	if s := sessionOf(t, res); s.User.ID != user.ID {
		t.Fatalf("session user %q, want %q", s.User.ID, user.ID)
	}
	renewed := expectCookie(t, res, auth.SessionCookie, "/", 34560000, true)
	if renewed.Value != cookieValue.Value {
		t.Fatal("getSession rotated the token")
	}
	expectCookie(t, res, auth.AuthMarkerCookie, "/", 34560000, false)

	// A disabled account's session is still returned.
	f.selfDisable(user.ID)
	res = f.call(browser, "getSession", "GET", "/api/v1/auth/session", nil).Expect(t, 200)
	if s := sessionOf(t, res); s.User.Status != "disabled" {
		t.Fatalf("disabled session status %q", s.User.Status)
	}

	// A cookie naming no session: null, and the session cookies are cleared.
	stale := f.browser.As(&http.Cookie{Name: auth.SessionCookie, Value: "nope", Path: "/"})
	res = f.call(stale, "getSession", "GET", "/api/v1/auth/session", nil).Expect(t, 200)
	if string(res.Body) != "null\n" {
		t.Fatalf("stale session: %q", res.Body)
	}
	expectCookie(t, res, auth.SessionCookie, "/", -1, true)
	expectCookie(t, res, auth.AuthMarkerCookie, "/", -1, true)
	expectCookie(t, res, auth.AccountReactivationCookie, "/api/v1/auth/reactivate", -1, true)
}

func TestSignOut(t *testing.T) {
	f := newFixture(t)
	user := f.user(testutil.UserOptions{})
	browser := f.signedIn(user.ID)

	res := f.call(browser, "signOut", "DELETE", "/api/v1/auth/session", nil).Expect(t, 204)
	expectCookie(t, res, auth.SessionCookie, "/", -1, true)
	expectCookie(t, res, auth.AuthMarkerCookie, "/", -1, true)
	expectCookie(t, res, auth.AccountReactivationCookie, "/api/v1/auth/reactivate", -1, true)
	expectCookie(t, res, auth.OAuthPendingLinkCookie, "/api/v1/auth/oauth/pending", -1, true)
	if n := f.count(`select count(*) from auth_session where user_id = $1`, user.ID); n != 0 {
		t.Fatalf("%d sessions left after sign-out", n)
	}
	// Without a session it is still fine.
	f.call(f.browser, "signOut", "DELETE", "/api/v1/auth/session", nil).Expect(t, 204)
	// The same-origin check comes from the server's CSRF middleware, not
	// this package; 403 is not reachable here.
}

func TestReactivateAccount(t *testing.T) {
	f := newFixture(t)
	browser := f.newBrowser()
	a := newAuthenticator(t)
	s := f.signUp(browser, a, "reactivator")
	f.call(browser, "signOut", "DELETE", "/api/v1/auth/session", nil).Expect(t, 204)

	// No reactivation cookie.
	res := f.call(browser, "reactivateAccount", "POST", "/api/v1/auth/reactivate", nil)
	expectCode(t, res, 400, "bad_request")
	expectCookie(t, res, auth.AccountReactivationCookie, "/api/v1/auth/reactivate", -1, true)

	signInFor409 := func() {
		t.Helper()
		opts := startSignIn(t, browser)
		res := f.call(browser, "finishPasskeySignIn", "POST", "/api/v1/auth/passkey/sign-in/verify", a.assert(t, opts))
		expectCode(t, res, 409, "account_reactivation_required")
		expectCookie(t, res, auth.AccountReactivationCookie, "/api/v1/auth/reactivate", 600, true)
		if cookie(res, auth.SessionCookie) != nil {
			t.Fatal("a disabled account got a session cookie")
		}
	}

	f.selfDisable(s.User.ID)

	// A deletion in progress refuses the reactivation and uses the token up.
	signInFor409()
	f.deletion.mu.Lock()
	f.deletion.deleting[s.User.ID] = true
	f.deletion.mu.Unlock()
	expectCode(t, f.call(browser, "reactivateAccount", "POST", "/api/v1/auth/reactivate", nil), 409, "account_deletion_in_progress")
	f.deletion.mu.Lock()
	delete(f.deletion.deleting, s.User.ID)
	f.deletion.mu.Unlock()

	// A suspension in the meantime is refused.
	signInFor409()
	f.exec(`update "user" set admin_suspended_at = now() where id = $1`, s.User.ID)
	expectCode(t, f.call(browser, "reactivateAccount", "POST", "/api/v1/auth/reactivate", nil), 403, "account_banned")
	f.selfDisable(s.User.ID)

	// The happy path, then the token is gone.
	signInFor409()
	res = f.call(browser, "reactivateAccount", "POST", "/api/v1/auth/reactivate", nil).Expect(t, 200)
	if got := sessionOf(t, res); got.User.ID != s.User.ID || got.User.Status != "active" {
		t.Fatalf("reactivated session %+v", got)
	}
	expectCookie(t, res, auth.SessionCookie, "/", 34560000, true)
	if who := whoami(t, browser); who == nil || who.User.Status != "active" {
		t.Fatal("not signed in after reactivation")
	}
	expectCode(t, f.call(browser, "reactivateAccount", "POST", "/api/v1/auth/reactivate", nil), 400, "bad_request")
}

// With secure cookies on, every cookie this package writes is Secure.
func TestSecureCookies(t *testing.T) {
	f := newFixtureWith(t, func(pool *pgxpool.Pool) *auth.Sessions {
		return auth.NewSessions(pool, httpx.NewClientIPResolver(nil, logx.Discard()), true)
	})
	f.settings.set(func(s *fakeSettings) { s.setupComplete = false })
	browser := f.newBrowser()
	res := f.call(browser, "verifySetupToken", "POST", "/api/v1/setup/verify", map[string]any{"token": setupToken}).Expect(t, 200)
	checkSecure(t, res, identity.SetupAccessCookie)
	a := newAuthenticator(t)
	opts := ceremonyOf(t, f.call(browser, "startPasskeySignUp", "POST", signUpOptions, map[string]any{"username": "root"}).Expect(t, 200))
	res = f.call(browser, "finishPasskeySignUp", "POST", signUpVerify, a.register(opts, "")).Expect(t, 200)
	checkSecure(t, res, auth.SessionCookie, auth.AuthMarkerCookie, auth.AccountReactivationCookie, identity.SetupAccessCookie)
	res = f.call(browser, "signOut", "DELETE", "/api/v1/auth/session", nil).Expect(t, 204)
	checkSecure(t, res, auth.SessionCookie, auth.OAuthPendingLinkCookie)
}

func checkSecure(t *testing.T, res *testutil.Response, names ...string) {
	t.Helper()
	for _, name := range names {
		if c := cookie(res, name); c == nil || !c.Secure {
			t.Errorf("cookie %s not set Secure: %v", name, res.Header.Values("Set-Cookie"))
		}
	}
}
