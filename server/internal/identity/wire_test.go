package identity

import (
	"encoding/json"
	"net/http/httptest"
	"strings"
	"testing"

	"github.com/zekurio/alloy/server/internal/testutil"
)

func TestWireShapes(t *testing.T) {
	f := newFixture(t)
	user := f.user(testutil.UserOptions{Username: "wire"})
	testutil.SessionCookie(t, f.pool, user.ID)
	signIn, err := f.svc.CompleteSignIn(f.ctx, request(), user.ID)
	if err != nil || signIn.Kind != SignInSession {
		t.Fatalf("sign in: %+v, %v", signIn, err)
	}
	session, err := f.svc.Session(f.ctx, signIn.Session)
	if err != nil {
		t.Fatal(err)
	}
	encoded, _ := json.Marshal(session)
	var decoded map[string]map[string]any
	if err := json.Unmarshal(encoded, &decoded); err != nil {
		t.Fatal(err)
	}
	wantUser := []string{"id", "username", "displayName", "image", "banner", "role", "status", "disabledAt",
		"storageQuotaBytes", "clipAnnouncementsEnabled", "themePreferences", "oidcManaged", "createdAt", "updatedAt"}
	for _, key := range wantUser {
		if _, ok := decoded["user"][key]; !ok {
			t.Errorf("AuthUser lacks %q: %s", key, encoded)
		}
	}
	if len(decoded["user"]) != len(wantUser) || decoded["user"]["themePreferences"] != nil {
		t.Errorf("AuthUser: %s", encoded)
	}
	for _, key := range []string{"id", "userId", "expiresAt", "createdAt", "updatedAt", "lastSeenAt"} {
		if _, ok := decoded["session"][key]; !ok {
			t.Errorf("session lacks %q", key)
		}
	}
	if !strings.HasSuffix(decoded["session"]["createdAt"].(string), "Z") {
		t.Errorf("timestamp %v", decoded["session"]["createdAt"])
	}

	list, err := f.svc.sessions.ListForUser(f.ctx, user.ID, signIn.Session.Session.ID)
	if err != nil {
		t.Fatal(err)
	}
	summaries := SessionSummaries(list, signIn.Session.Session.ID)
	if len(summaries) != 2 || !summaries[0].Current || summaries[1].Current ||
		*summaries[0].Browser != "Firefox" || *summaries[0].OS != "Linux" || summaries[1].Browser != nil {
		t.Fatalf("summaries: %+v", summaries)
	}

	config, _ := json.Marshal(f.svc.PublicAuthConfig())
	want := `{"setupRequired":false,"openRegistrations":false,"passkeyEnabled":true,"requireAuthToBrowse":true,` +
		`"oidc":null,"loginSplash":{"enabled":false,"blurPx":24,"darkenOpacity":0.8},"accentColors":{"light":null,"dark":null}}`
	if string(config) != want {
		t.Errorf("public config\n got %s\nwant %s", config, want)
	}
	f.settings.set(func(s *fakeSettings) { s.oidcUsable = true })
	config, _ = json.Marshal(f.svc.PublicAuthConfig())
	if !strings.Contains(string(config), `"oidc":{"displayName":"SSO","allowSignUp":true}`) {
		t.Errorf("public config with OIDC: %s", config)
	}

	status, _ := json.Marshal(f.svc.SetupStatus(false))
	if string(status) != `{"mode":null,"roleClaim":null,"tokenRequired":false}` {
		t.Errorf("setup status after setup: %s", status)
	}
}

func TestSessionClientLabel(t *testing.T) {
	cases := []struct{ ua, browser, os string }{
		{"Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/130.0 Safari/537.36 Edg/130.0", "Edge", "Windows"},
		{"Mozilla/5.0 (Windows NT 10.0) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/130.0 Safari/537.36 OPR/115.0", "Opera", "Windows"},
		{"Mozilla/5.0 (Macintosh; Intel Mac OS X 14_5) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/17.5 Safari/605.1.15", "Safari", "macOS"},
		{"Mozilla/5.0 (iPhone; CPU iPhone OS 17_5 like Mac OS X) AppleWebKit/605.1.15 (KHTML, like Gecko) CriOS/130.0 Mobile/15E148 Safari/604.1", "Chrome", "iOS"},
		{"Mozilla/5.0 (Linux; Android 14) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/130.0 Mobile Safari/537.36", "Chrome", "Android"},
		{"Mozilla/5.0 (X11; CrOS x86_64 14541.0.0) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/130.0 Safari/537.36", "Chrome", "ChromeOS"},
		{"curl/8.0", "", ""},
	}
	for _, c := range cases {
		browser, os := SessionClientLabel(c.ua)
		if deref(browser) != c.browser || deref(os) != c.os {
			t.Errorf("%q: %q/%q, want %q/%q", c.ua, deref(browser), deref(os), c.browser, c.os)
		}
	}
}

func TestResolveViewer(t *testing.T) {
	f := newFixture(t)
	user := f.user(testutil.UserOptions{})
	signedIn := httptest.NewRequest("GET", "/", nil)
	signedIn.AddCookie(testutil.SessionCookie(t, f.pool, user.ID))
	v, err := ResolveViewer(signedIn, f.svc.sessions)
	if err != nil || v.Key != "user:"+user.ID || v.CookieToSet != "" {
		t.Fatalf("signed in: %+v, %v", v, err)
	}
	anon := httptest.NewRequest("GET", "/", nil)
	v, _ = ResolveViewer(anon, f.svc.sessions)
	if !viewerIDPattern.MatchString(v.CookieToSet) || v.Key != "anon:"+v.CookieToSet {
		t.Fatalf("fresh viewer: %+v", v)
	}
	anon.AddCookie(ViewerCookieFor(v.CookieToSet, false))
	again, _ := ResolveViewer(anon, f.svc.sessions)
	if again.Key != v.Key || again.CookieToSet != "" {
		t.Fatalf("returning viewer: %+v", again)
	}
}

func deref(s *string) string {
	if s == nil {
		return ""
	}
	return *s
}
