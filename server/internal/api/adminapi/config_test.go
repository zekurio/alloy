package adminapi_test

import (
	"context"
	"net/http"
	"slices"
	"testing"

	"github.com/zekurio/alloy/server/internal/api/adminapi"
	"github.com/zekurio/alloy/server/internal/config"
	"github.com/zekurio/alloy/server/internal/httpx"
	"github.com/zekurio/alloy/server/internal/logx"
	"github.com/zekurio/alloy/server/internal/media"
	"github.com/zekurio/alloy/server/internal/spectest"
	"github.com/zekurio/alloy/server/internal/testutil"
)

// adminOperations is one request per admin operation, for the auth checks.
var adminOperations = []struct {
	op, method, path string
}{
	{"listAdminGames", "GET", "/admin/games"},
	{"createAdminGame", "POST", "/admin/games"},
	{"updateAdminGame", "PATCH", "/admin/games/00000000-0000-4000-8000-000000000000"},
	{"deleteAdminGame", "DELETE", "/admin/games/00000000-0000-4000-8000-000000000000"},
	{"listAdminGameArtwork", "GET", "/admin/games/00000000-0000-4000-8000-000000000000/artwork?role=hero"},
	{"replaceAdminGameAsset", "PUT", "/admin/games/00000000-0000-4000-8000-000000000000/assets/hero"},
	{"deleteAdminGameAsset", "DELETE", "/admin/games/00000000-0000-4000-8000-000000000000/assets/hero"},
	{"getAdminConfig", "GET", "/admin/config"},
	{"replaceAdminUploadLimits", "PUT", "/admin/config/upload-limits"},
	{"replaceAdminLimits", "PUT", "/admin/config/limits"},
	{"updateAdminAuthConfig", "PATCH", "/admin/config/auth"},
	{"replaceAdminOidcConfig", "PUT", "/admin/config/oidc"},
	{"updateAdminAppearanceConfig", "PATCH", "/admin/config/appearance"},
	{"updateAdminTranscodingConfig", "PATCH", "/admin/config/transcoding"},
	{"getAdminTranscodingCapabilities", "GET", "/admin/transcoding/capabilities"},
}

func TestAdminOperationsRequireAdmin(t *testing.T) {
	f := newFixture(t)
	for _, tc := range adminOperations {
		t.Run(tc.op, func(t *testing.T) {
			expectError(t, f.anon.Do(tc.method, "/api/v1"+tc.path, map[string]any{}), tc.op, http.StatusUnauthorized, "unauthorized")
			expectError(t, f.user.Do(tc.method, "/api/v1"+tc.path, map[string]any{}), tc.op, http.StatusForbidden, "forbidden")
		})
	}
}

func adminConfig(t *testing.T, res *testutil.Response, op string) config.AdminConfig {
	t.Helper()
	spectest.Check(t, res.Expect(t, http.StatusOK), op)
	var out config.AdminConfig
	res.JSON(t, &out)
	return out
}

func TestGetAdminConfig(t *testing.T) {
	f := newFixture(t)
	cfg := adminConfig(t, f.admin.Get("/api/v1/admin/config"), "getAdminConfig")
	if cfg.AuthBaseURL != "http://localhost:2552" || !cfg.PasskeyEnabled {
		t.Errorf("config %+v", cfg)
	}
}

func TestReplaceAdminUploadLimits(t *testing.T) {
	f := newFixture(t)
	const op = "replaceAdminUploadLimits"
	cfg := adminConfig(t, f.admin.Do(http.MethodPut, "/api/v1/admin/config/upload-limits",
		spectest.Request(t, op, map[string]any{"gameAssetMaxBytes": 2048})), op)
	if cfg.UploadLimits.GameAssetMaxBytes != 2048 || cfg.UploadLimits.AvatarMaxBytes != cfg.Defaults.UploadLimits.AvatarMaxBytes {
		t.Errorf("upload limits %+v", cfg.UploadLimits)
	}

	res := expectError(t, f.admin.Do(http.MethodPut, "/api/v1/admin/config/upload-limits",
		map[string]any{"screenshotMaxBytes": 0}), op, http.StatusBadRequest, "validation_failed")
	if paths := issuePaths(t, res); !slices.Contains(paths, "screenshotMaxBytes") {
		t.Errorf("issue paths %q", paths)
	}
	res = expectError(t, f.admin.Do(http.MethodPut, "/api/v1/admin/config/upload-limits",
		map[string]any{"avatarMaxBytes": "10"}), op, http.StatusBadRequest, "validation_failed")
	if paths := issuePaths(t, res); !slices.Contains(paths, "avatarMaxBytes") {
		t.Errorf("issue paths %q", paths)
	}
}

func TestReplaceAdminLimits(t *testing.T) {
	f := newFixture(t)
	const op = "replaceAdminLimits"
	cfg := adminConfig(t, f.admin.Do(http.MethodPut, "/api/v1/admin/config/limits",
		spectest.Request(t, op, map[string]any{"defaultStorageQuotaBytes": nil, "uploadTtlSec": 600})), op)
	if cfg.Limits.DefaultStorageQuotaBytes != nil || cfg.Limits.UploadTTLSec != 600 {
		t.Errorf("limits %+v", cfg.Limits)
	}
	res := expectError(t, f.admin.Do(http.MethodPut, "/api/v1/admin/config/limits",
		map[string]any{"uploadTtlSec": 10}), op, http.StatusBadRequest, "validation_failed")
	if paths := issuePaths(t, res); !slices.Contains(paths, "uploadTtlSec") {
		t.Errorf("issue paths %q", paths)
	}
}

func TestUpdateAdminAuthConfig(t *testing.T) {
	f := newFixture(t)
	const op = "updateAdminAuthConfig"
	path := "/api/v1/admin/config/auth"

	expectError(t, f.admin.Do(http.MethodPatch, path, map[string]any{}), op, http.StatusBadRequest, "validation_failed")

	// Neither passkeys nor a usable OIDC provider would remain.
	expectError(t, f.admin.Do(http.MethodPatch, path, map[string]any{"passkeyEnabled": false}),
		op, http.StatusConflict, "sign_in_method_required")

	// The lockout check runs on every save, under the admin-access lock.
	var seen []config.SignInMethods
	f.setLockout(func(next config.SignInMethods) error {
		seen = append(seen, next)
		return config.AdminSignInMethodRequired()
	})
	expectError(t, f.admin.Do(http.MethodPatch, path, map[string]any{"openRegistrations": true}),
		op, http.StatusConflict, "admin_sign_in_method_required")
	if len(seen) != 1 || !seen[0].PasskeyEnabled || seen[0].OIDCUsable {
		t.Errorf("lockout saw %+v", seen)
	}
	if f.config.OpenRegistrations() {
		t.Error("refused save was applied")
	}

	f.setLockout(func(config.SignInMethods) error { return nil })
	runs := f.lockRuns.Load()
	cfg := adminConfig(t, f.admin.Do(http.MethodPatch, path,
		spectest.Request(t, op, map[string]any{"openRegistrations": true, "requireAuthToBrowse": true})), op)
	if !cfg.OpenRegistrations || !cfg.RequireAuthToBrowse || !cfg.PasskeyEnabled {
		t.Errorf("auth after save %+v", cfg)
	}
	if f.lockRuns.Load() != runs+1 {
		t.Error("save did not take the admin-access lock")
	}
}

func TestReplaceAdminOidcConfig(t *testing.T) {
	f := newFixture(t)
	const op = "replaceAdminOidcConfig"
	path := "/api/v1/admin/config/oidc"

	res := expectError(t, f.admin.Do(http.MethodPut, path, map[string]any{"enabled": true}),
		op, http.StatusBadRequest, "validation_failed")
	if paths := issuePaths(t, res); !slices.Contains(paths, "clientId") {
		t.Errorf("issue paths %q", paths)
	}

	provider := map[string]any{
		"enabled":      true,
		"displayName":  "Example",
		"clientId":     "alloy",
		"issuerUrl":    "https://idp.example.com",
		"clientSecret": "s3cret",
	}
	f.setLockout(func(config.SignInMethods) error { return config.AdminSignInMethodRequired() })
	expectError(t, f.admin.Do(http.MethodPut, path, provider), op, http.StatusConflict, "admin_sign_in_method_required")

	f.setLockout(func(config.SignInMethods) error { return nil })
	cfg := adminConfig(t, f.admin.Do(http.MethodPut, path, spectest.Request(t, op, provider)), op)
	if !cfg.OIDC.Enabled || cfg.OIDC.ClientID != "alloy" || cfg.OIDC.ClientSecretSource != config.SecretFromSettings {
		t.Errorf("oidc after save %+v", cfg.OIDC)
	}

	// With passkeys off, OIDC is the only way in: disabling it is refused.
	f.admin.Do(http.MethodPatch, "/api/v1/admin/config/auth", map[string]any{"passkeyEnabled": false}).
		Expect(t, http.StatusOK)
	expectError(t, f.admin.Do(http.MethodPut, path, map[string]any{}), op, http.StatusConflict, "sign_in_method_required")
}

func TestUpdateAdminAppearanceConfig(t *testing.T) {
	f := newFixture(t)
	const op = "updateAdminAppearanceConfig"
	path := "/api/v1/admin/config/appearance"

	cfg := adminConfig(t, f.admin.Do(http.MethodPatch, path, spectest.Request(t, op, map[string]any{
		"loginSplash":  map[string]any{"blurPx": 12},
		"accentColors": map[string]any{"light": " #ABCDEF "},
	})), op)
	if cfg.Appearance.LoginSplash.BlurPx != 12 || cfg.Appearance.AccentColors.Light == nil ||
		*cfg.Appearance.AccentColors.Light != "#abcdef" {
		t.Errorf("appearance %+v", cfg.Appearance)
	}
	adminConfig(t, f.admin.Do(http.MethodPatch, path, map[string]any{}), op)

	res := expectError(t, f.admin.Do(http.MethodPatch, path,
		map[string]any{"loginSplash": map[string]any{"blurPx": 100}}), op, http.StatusBadRequest, "validation_failed")
	if paths := issuePaths(t, res); !slices.Contains(paths, "loginSplash.blurPx") {
		t.Errorf("issue paths %q", paths)
	}
}

func TestUpdateAdminTranscodingConfig(t *testing.T) {
	f := newFixture(t)
	const op = "updateAdminTranscodingConfig"
	path := "/api/v1/admin/config/transcoding"

	cfg := adminConfig(t, f.admin.Do(http.MethodPatch, path,
		spectest.Request(t, op, map[string]any{"quality": 30})), op)
	if cfg.Transcoding.Quality != 30 || f.hookRuns.Load() != 1 {
		t.Errorf("quality %d, hook runs %d", cfg.Transcoding.Quality, f.hookRuns.Load())
	}

	res := expectError(t, f.admin.Do(http.MethodPatch, path, map[string]any{"videoCodec": "mpeg2"}),
		op, http.StatusBadRequest, "validation_failed")
	if paths := issuePaths(t, res); !slices.Contains(paths, "videoCodec") {
		t.Errorf("issue paths %q", paths)
	}
	if f.hookRuns.Load() != 1 {
		t.Error("hook ran for a refused save")
	}
}

func TestGetAdminTranscodingCapabilities(t *testing.T) {
	f := newFixture(t)
	const op = "getAdminTranscodingCapabilities"
	// A binary that cannot be started still answers: no version, every
	// encoder missing. Probing a real ffmpeg is the media package's test.
	tools := &media.Tools{FFmpeg: "/nonexistent/ffmpeg", FFprobe: "/nonexistent/ffprobe", Logger: logx.Discard()}
	api := adminapi.New(adminapi.Deps{
		Pool:            f.pool,
		Config:          f.config,
		Sessions:        testutil.Sessions(f.pool),
		Games:           f.games,
		Storage:         f.storage,
		Media:           tools,
		Logger:          logx.Discard(),
		WithAdminAccess: func(ctx context.Context, fn func() error) error { return fn() },
		Lockout:         func(context.Context, config.SignInMethods) error { return nil },
	})
	router := httpx.NewRouter("/api/v1")
	api.Register(router)
	client := testutil.Serve(t, router).As(testutil.SessionCookie(t, f.pool, f.adminID))

	for _, query := range []string{"", "?refresh=true", "?refresh=yes"} {
		res := spectest.Check(t, client.Get("/api/v1/admin/transcoding/capabilities"+query).Expect(t, http.StatusOK), op)
		var body struct {
			FFmpegPath string  `json:"ffmpegPath"`
			Version    *string `json:"version"`
			Encoders   []struct {
				Status string `json:"status"`
			} `json:"encoders"`
		}
		res.JSON(t, &body)
		if body.FFmpegPath != tools.FFmpeg || body.Version != nil || len(body.Encoders) != 15 {
			t.Fatalf("capabilities %s", res.Body)
		}
		for _, encoder := range body.Encoders {
			if encoder.Status != media.EncoderMissing {
				t.Fatalf("encoder status %q", encoder.Status)
			}
		}
	}
}
