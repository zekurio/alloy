package server_test

import (
	"context"
	"testing"

	"github.com/zekurio/alloy/server/internal/logx"
	"github.com/zekurio/alloy/server/internal/server"
	"github.com/zekurio/alloy/server/internal/spectest"
	"github.com/zekurio/alloy/server/internal/testutil"
)

// pendingOperations are spec operations the server does not route yet. The
// list may only shrink: spectest fails when an entry is in fact registered.
var pendingOperations = []string{
	// auth flows
	"getSession", "signOut", "reactivateAccount",
	"startPasskeySignUp", "finishPasskeySignUp", "startPasskeySignIn", "finishPasskeySignIn",
	"resolvePasskeyLink", "startPasskeyEnroll", "finishPasskeyEnroll",
	"startAccountRecovery", "finishAccountRecovery",
	"startOAuthSignIn", "handleOAuthCallback", "getPendingOAuthLink", "discardPendingOAuthLink",
	"linkPendingOAuth", "signUpPendingOAuth", "getSetupStatus", "verifySetupToken", "linkMyAccount",
	// account
	"updateMe", "deleteMe", "updateMyThemePreferences", "listMyThemes", "saveMyTheme", "deleteMyTheme",
	"getMyStorage", "disableMe", "reactivateMe", "deleteMyClips", "downloadMyClipsArchive",
	"putMyAvatar", "deleteMyAvatar", "putMyBanner", "deleteMyBanner",
	// admin users
	"listAdminUsers", "updateAdminUser", "deleteAdminUser", "createAdminInvite", "createAdminUserPasskeyLink",
}

func newApp(t *testing.T) *server.App {
	t.Helper()
	e := testutil.Env(t, testutil.DatabaseURL(t), map[string]string{"ALLOY_REQUIRE_AUTH_TO_BROWSE": "false"})
	app, err := server.New(context.Background(), e, logx.Discard())
	if err != nil {
		t.Fatalf("build app: %v", err)
	}
	t.Cleanup(app.Close)
	if err := app.Start(context.Background()); err != nil {
		t.Fatalf("start app: %v", err)
	}
	return app
}

func TestRoutesMatchSpec(t *testing.T) {
	app := newApp(t)
	routes := app.Router.Routes()
	spectest.AssertRoutesInSpec(t, routes)
	spectest.AssertSpecCovered(t, routes, pendingOperations...)
}

func TestServesThroughFullStack(t *testing.T) {
	app := newApp(t)
	client := testutil.Serve(t, app.Handler())

	client.Get("/health").Expect(t, 200)
	spectest.Check(t, client.Get("/api/v1/feed").Expect(t, 200), "listFeed")
	spectest.Check(t, client.Get("/api/v1/instance/auth").Expect(t, 200), "getPublicAuthConfig")
	spectest.Check(t, client.Get("/api/v1/games").Expect(t, 200), "listGames")
	spectest.Check(t, client.Get("/api/v1/admin/config").Expect(t, 401), "getAdminConfig")
	if code := client.Get("/api/v1/nope").Expect(t, 404).ErrorCode(); code != "not_found" {
		t.Errorf("unknown API path: code %q", code)
	}
}
