package config

import (
	"bytes"
	"context"
	"encoding/json"
	"errors"
	"reflect"
	"strings"
	"sync"
	"testing"

	"github.com/jackc/pgx/v5"
	"github.com/jackc/pgx/v5/pgxpool"

	"github.com/zekurio/alloy/server/internal/httpx"
	"github.com/zekurio/alloy/server/internal/logx"
	"github.com/zekurio/alloy/server/internal/testutil"
)

type fixture struct {
	t    *testing.T
	pool *pgxpool.Pool
	logs *bytes.Buffer
}

func newFixture(t *testing.T) *fixture {
	t.Helper()
	return &fixture{t: t, pool: testutil.DB(t), logs: &bytes.Buffer{}}
}

// load builds a store on the fixture's database with the given ALLOY_*
// variables, as a server restart would.
func (f *fixture) load(vars map[string]string) *Store {
	f.t.Helper()
	f.logs.Reset()
	e := testutil.Env(f.t, fakeDatabaseURL, vars)
	s, err := Load(context.Background(), f.pool, e, logx.NewWriter(f.logs, false))
	if err != nil {
		f.t.Fatalf("load: %v", err)
	}
	return s
}

// row returns the stored JSON of a key, or "" when there is no row.
func (f *fixture) row(key string) string {
	f.t.Helper()
	var value []byte
	err := f.pool.QueryRow(context.Background(), `select value from instance_setting where key = $1`, key).Scan(&value)
	if errors.Is(err, pgx.ErrNoRows) {
		return ""
	}
	if err != nil {
		f.t.Fatal(err)
	}
	return compactJSON(f.t, value)
}

func (f *fixture) setRow(key, value string) {
	f.t.Helper()
	if err := writeSetting(context.Background(), f.pool, key, json.RawMessage(value)); err != nil {
		f.t.Fatal(err)
	}
}

// compactJSON normalizes key order and spacing for comparisons.
func compactJSON(t *testing.T, raw []byte) string {
	t.Helper()
	parsed, err := decodeTree(raw)
	if err != nil {
		t.Fatal(err)
	}
	return string(marshalJSON(parsed))
}

func decode[T any](t *testing.T, raw string) T {
	t.Helper()
	var out T
	if err := json.Unmarshal([]byte(raw), &out); err != nil {
		t.Fatalf("decode %s: %v", raw, err)
	}
	return out
}

func wantAPIError(t *testing.T, err error, status int, code string) *httpx.Error {
	t.Helper()
	apiErr, ok := httpx.AsError(err)
	if !ok || apiErr.Status != status || apiErr.Code != code {
		t.Fatalf("err = %v, want %d %s", err, status, code)
	}
	return apiErr
}

func issuePaths(t *testing.T, err error) []string {
	t.Helper()
	apiErr := wantAPIError(t, err, 400, "validation_failed")
	var paths []string
	for _, issue := range apiErr.Details.(map[string]any)["issues"].([]httpx.Issue) {
		paths = append(paths, issue.Path)
	}
	return paths
}

func TestLoadEmptyDatabase(t *testing.T) {
	f := newFixture(t)
	s := f.load(nil)
	if !reflect.DeepEqual(s.Values(), builtinValues()) {
		t.Fatalf("values = %+v", s.Values())
	}
	if !s.PasskeyEnabled() || s.OpenRegistrations() || !s.RequireAuthToBrowse() || s.OIDCUsable() || s.SetupComplete() {
		t.Fatal("unexpected built-in getters")
	}
}

func TestOverrideLayering(t *testing.T) {
	f := newFixture(t)
	vars := map[string]string{"ALLOY_UPLOAD_TTL_SEC": "1200", "ALLOY_LOGIN_SPLASH_BLUR_PX": "10"}
	s := f.load(vars)
	if s.Limits().UploadTTLSec != 1200 {
		t.Fatalf("env default not applied: %d", s.Limits().UploadTTLSec)
	}

	if _, err := s.ReplaceLimits(context.Background(), decode[LimitsRequest](t, `{"uploadTtlSec":300}`)); err != nil {
		t.Fatal(err)
	}
	if s.Limits().UploadTTLSec != 300 || s.Defaults().Limits.UploadTTLSec != 1200 {
		t.Fatalf("saved value must win over env: %d / %d", s.Limits().UploadTTLSec, s.Defaults().Limits.UploadTTLSec)
	}
	if got := f.row("limits"); got != `{"uploadTtlSec":300}` {
		t.Fatalf("row = %s", got)
	}

	// Saved values survive a restart and are reported as overriding env.
	s = f.load(vars)
	if s.Limits().UploadTTLSec != 300 {
		t.Fatalf("after reload = %d", s.Limits().UploadTTLSec)
	}
	if !strings.Contains(f.logs.String(), "ALLOY_UPLOAD_TTL_SEC is set, but a value saved in the admin settings overrides it.") {
		t.Fatalf("missing override log: %s", f.logs.String())
	}
	if strings.Contains(f.logs.String(), "ALLOY_LOGIN_SPLASH_BLUR_PX") {
		t.Fatalf("logged a variable nothing overrides: %s", f.logs.String())
	}

	// Without the env variable the saved value still applies over the
	// built-in.
	s = f.load(nil)
	if s.Limits().UploadTTLSec != 300 || s.Defaults().Limits.UploadTTLSec != 900 {
		t.Fatalf("without env = %d / %d", s.Limits().UploadTTLSec, s.Defaults().Limits.UploadTTLSec)
	}
}

func TestPutResetsOmittedFields(t *testing.T) {
	f := newFixture(t)
	s := f.load(map[string]string{"ALLOY_UPLOAD_AVATAR_MAX_BYTES": "1000"})
	ctx := context.Background()

	if _, err := s.ReplaceUploadLimits(ctx, decode[UploadLimitsRequest](t, `{"avatarMaxBytes":2000,"bannerMaxBytes":3000}`)); err != nil {
		t.Fatal(err)
	}
	if got := f.row("uploadLimits"); got != `{"avatarMaxBytes":2000,"bannerMaxBytes":3000}` {
		t.Fatalf("row = %s", got)
	}
	// A field left out of a PUT goes back to its default (env, else
	// built-in).
	cfg, err := s.ReplaceUploadLimits(ctx, decode[UploadLimitsRequest](t, `{"bannerMaxBytes":3000}`))
	if err != nil {
		t.Fatal(err)
	}
	if cfg.UploadLimits.AvatarMaxBytes != 1000 || cfg.UploadLimits.BannerMaxBytes != 3000 {
		t.Fatalf("limits = %+v", cfg.UploadLimits)
	}
	if got := f.row("uploadLimits"); got != `{"bannerMaxBytes":3000}` {
		t.Fatalf("row = %s", got)
	}

	// Limits: null is a value (unlimited), absent resets.
	s2 := f.load(map[string]string{"ALLOY_DEFAULT_STORAGE_QUOTA_BYTES": "5000"})
	if _, err := s2.ReplaceLimits(ctx, decode[LimitsRequest](t, `{"defaultStorageQuotaBytes":null}`)); err != nil {
		t.Fatal(err)
	}
	if s2.Limits().DefaultStorageQuotaBytes != nil || f.row("limits") != `{"defaultStorageQuotaBytes":null}` {
		t.Fatalf("quota = %v, row = %s", s2.Limits().DefaultStorageQuotaBytes, f.row("limits"))
	}
	if _, err := s2.ReplaceLimits(ctx, decode[LimitsRequest](t, `{}`)); err != nil {
		t.Fatal(err)
	}
	if q := s2.Limits().DefaultStorageQuotaBytes; q == nil || *q != 5000 || f.row("limits") != "" {
		t.Fatalf("quota = %v, row = %s", q, f.row("limits"))
	}
}

func TestPatchKeepsOmittedFields(t *testing.T) {
	f := newFixture(t)
	s := f.load(map[string]string{"ALLOY_ACCENT_COLOR_LIGHT": "#111111"})
	ctx := context.Background()

	if _, err := s.UpdateAppearance(ctx, decode[AppearanceRequest](t, `{"loginSplash":{"blurPx":10},"accentColors":{"dark":" #ABCDEF "}}`)); err != nil {
		t.Fatal(err)
	}
	cfg, err := s.UpdateAppearance(ctx, decode[AppearanceRequest](t, `{"loginSplash":{"enabled":true}}`))
	if err != nil {
		t.Fatal(err)
	}
	want := Appearance{
		LoginSplash:  LoginSplash{Enabled: true, BlurPx: 10, DarkenOpacity: 0.8},
		AccentColors: AccentColors{Light: ptr("#111111"), Dark: ptr("#abcdef")},
	}
	if !reflect.DeepEqual(cfg.Appearance, want) {
		t.Fatalf("appearance = %+v", cfg.Appearance)
	}
	if got := f.row("appearance"); got != `{"accentColors":{"dark":"#abcdef"},"loginSplash":{"blurPx":10,"enabled":true}}` {
		t.Fatalf("row = %s", got)
	}

	// null is itself a saved value when the environment sets an accent.
	if _, err := s.UpdateAppearance(ctx, decode[AppearanceRequest](t, `{"accentColors":{"light":null}}`)); err != nil {
		t.Fatal(err)
	}
	if s.Appearance().AccentColors.Light != nil || !strings.Contains(f.row("appearance"), `"light":null`) {
		t.Fatalf("light = %v, row = %s", s.Appearance().AccentColors.Light, f.row("appearance"))
	}

	// An empty body changes nothing.
	before := s.Appearance()
	if _, err := s.UpdateAppearance(ctx, decode[AppearanceRequest](t, `{}`)); err != nil {
		t.Fatal(err)
	}
	if !reflect.DeepEqual(before, s.Appearance()) {
		t.Fatal("empty patch changed appearance")
	}

	// Transcoding: tiers replace the whole ladder; other fields stay.
	if _, err := s.UpdateTranscoding(ctx, decode[TranscodingRequest](t, `{"quality":30}`), nil); err != nil {
		t.Fatal(err)
	}
	tc, err := s.UpdateTranscoding(ctx, decode[TranscodingRequest](t, `{"tiers":[{"height":720,"maxFps":60,"maxrateKbps":4000}],"vaapiDevice":"  "}`), nil)
	if err != nil {
		t.Fatal(err)
	}
	if tc.Transcoding.Quality != 30 || len(tc.Transcoding.Tiers) != 1 || tc.Transcoding.VAAPIDevice != DefaultVAAPIDevice {
		t.Fatalf("transcoding = %+v", tc.Transcoding)
	}
	if got := f.row("transcoding"); got != `{"quality":30,"tiers":[{"height":720,"maxFps":60,"maxrateKbps":4000}]}` {
		t.Fatalf("row = %s", got)
	}
}

func TestSavingDefaultRemovesOverride(t *testing.T) {
	f := newFixture(t)
	vars := map[string]string{"ALLOY_OPEN_REGISTRATIONS": "true", "ALLOY_TRANSCODE_QUALITY": "28"}
	s := f.load(vars)
	ctx := context.Background()

	if _, err := s.UpdateAuth(ctx, decode[AuthRequest](t, `{"openRegistrations":false}`), nil); err != nil {
		t.Fatal(err)
	}
	if f.row("auth") != `{"openRegistrations":false}` || s.OpenRegistrations() {
		t.Fatalf("row = %s", f.row("auth"))
	}
	// Sending the defaults value deletes the row and hands the setting back
	// to the environment.
	if _, err := s.UpdateAuth(ctx, decode[AuthRequest](t, `{"openRegistrations":true}`), nil); err != nil {
		t.Fatal(err)
	}
	if f.row("auth") != "" || !s.OpenRegistrations() {
		t.Fatalf("row = %s", f.row("auth"))
	}

	if _, err := s.UpdateTranscoding(ctx, decode[TranscodingRequest](t, `{"quality":30}`), nil); err != nil {
		t.Fatal(err)
	}
	if _, err := s.UpdateTranscoding(ctx, decode[TranscodingRequest](t, `{"quality":28}`), nil); err != nil {
		t.Fatal(err)
	}
	if f.row("transcoding") != "" {
		t.Fatalf("row = %s", f.row("transcoding"))
	}
	// So a later environment change takes effect.
	s = f.load(map[string]string{"ALLOY_OPEN_REGISTRATIONS": "false", "ALLOY_TRANSCODE_QUALITY": "24"})
	if s.OpenRegistrations() || s.Transcoding().Quality != 24 {
		t.Fatal("environment change did not apply")
	}
}

func TestLoadDropsStaleOverrides(t *testing.T) {
	f := newFixture(t)
	f.setRow("limits", `{"uploadTtlSec":1200,"defaultStorageQuotaBytes":5000}`)
	f.setRow("uploadLimits", `{"avatarMaxBytes":1000}`)
	// Fails validation: ignored at startup but kept for a later environment.
	f.setRow("transcoding", `{"quality":5}`)
	// Not an object: treated as no overrides and removed.
	f.setRow("auth", `"garbage"`)
	f.setRow("oidcClientSecret", `"same-secret"`)

	s := f.load(map[string]string{
		"ALLOY_UPLOAD_TTL_SEC":          "1200",
		"ALLOY_UPLOAD_AVATAR_MAX_BYTES": "1000",
		"ALLOY_OIDC_CLIENT_SECRET":      "same-secret",
	})

	if got := f.row("limits"); got != `{"defaultStorageQuotaBytes":5000}` {
		t.Fatalf("limits row = %s", got)
	}
	if got := f.row("uploadLimits"); got != "" {
		t.Fatalf("uploadLimits row = %s", got)
	}
	if got := f.row("transcoding"); got != `{"quality":5}` {
		t.Fatalf("invalid row must be kept, got %s", got)
	}
	if got := f.row("auth"); got != "" {
		t.Fatalf("auth row = %s", got)
	}
	if got := f.row("oidcClientSecret"); got != "" {
		t.Fatalf("secret equal to env must be dropped, row = %s", got)
	}
	if s.Transcoding().Quality != 22 {
		t.Fatalf("invalid saved transcoding must fall back to defaults, quality = %d", s.Transcoding().Quality)
	}
	if !strings.Contains(f.logs.String(), "Ignoring the saved transcoding settings") {
		t.Fatalf("missing log: %s", f.logs.String())
	}
	if q := s.Limits().DefaultStorageQuotaBytes; q == nil || *q != 5000 || s.Limits().UploadTTLSec != 1200 {
		t.Fatalf("limits = %+v", s.Limits())
	}
	if s.AdminConfig().OIDC.ClientSecretSource != SecretFromEnvironment {
		t.Fatalf("source = %q", s.AdminConfig().OIDC.ClientSecretSource)
	}
}

func TestLoadDropsUnknownKeys(t *testing.T) {
	f := newFixture(t)
	f.setRow("auth", `{"passkeyEnabled":false,"legacyField":1}`)
	s := f.load(nil)
	if s.PasskeyEnabled() || f.row("auth") != `{"passkeyEnabled":false}` {
		t.Fatalf("passkey = %v, row = %s", s.PasskeyEnabled(), f.row("auth"))
	}
}

func TestOIDCClientSecretRules(t *testing.T) {
	f := newFixture(t)
	ctx := context.Background()
	replace := func(s *Store, body string) AdminConfig {
		t.Helper()
		cfg, err := s.ReplaceOIDC(ctx, decode[OIDCRequest](t, body), nil)
		if err != nil {
			t.Fatalf("%s: %v", body, err)
		}
		return cfg
	}

	s := f.load(map[string]string{"ALLOY_OIDC_CLIENT_SECRET": "env-secret"})
	if s.OIDCClientSecret() != "env-secret" || s.AdminConfig().OIDC.ClientSecretSource != SecretFromEnvironment {
		t.Fatal("env secret not in use")
	}

	cfg := replace(s, `{"clientSecret":"  saved  "}`)
	if s.OIDCClientSecret() != "saved" || cfg.OIDC.ClientSecretSource != SecretFromSettings || f.row("oidcClientSecret") != `"saved"` {
		t.Fatalf("saved: secret = %q, source = %q, row = %s", s.OIDCClientSecret(), cfg.OIDC.ClientSecretSource, f.row("oidcClientSecret"))
	}
	// Absent, empty and blank keep the saved secret.
	for _, body := range []string{`{}`, `{"clientSecret":""}`, `{"clientSecret":"   "}`} {
		replace(s, body)
		if s.OIDCClientSecret() != "saved" || f.row("oidcClientSecret") != `"saved"` {
			t.Fatalf("%s dropped the secret", body)
		}
	}
	// null drops the saved secret; the environment's applies again.
	cfg = replace(s, `{"clientSecret":null}`)
	if s.OIDCClientSecret() != "env-secret" || cfg.OIDC.ClientSecretSource != SecretFromEnvironment || f.row("oidcClientSecret") != "" {
		t.Fatal("null did not clear the saved secret")
	}
	// A secret equal to the environment's is stored as no override.
	replace(s, `{"clientSecret":"env-secret"}`)
	if f.row("oidcClientSecret") != "" || s.AdminConfig().OIDC.ClientSecretSource != SecretFromEnvironment {
		t.Fatalf("row = %s", f.row("oidcClientSecret"))
	}

	// Without an env secret, null leaves none at all.
	s = f.load(nil)
	replace(s, `{"clientSecret":"abc"}`)
	cfg = replace(s, `{"clientSecret":null}`)
	if s.OIDCClientSecret() != "" || cfg.OIDC.ClientSecretSource != SecretNone {
		t.Fatal("secret survived null")
	}
	// The secret is never serialized.
	raw, _ := json.Marshal(s.AdminConfig())
	if strings.Contains(string(raw), "abc") || !strings.Contains(string(raw), `"clientSecretSource":null`) {
		t.Fatalf("admin config = %s", raw)
	}
}

func TestOIDCValidationAndMerge(t *testing.T) {
	f := newFixture(t)
	ctx := context.Background()
	s := f.load(map[string]string{
		"ALLOY_OIDC_ISSUER_URL":  "https://env.example.com",
		"ALLOY_OIDC_AUTH_PARAMS": `{"prompt":"consent"}`,
	})

	_, err := s.ReplaceOIDC(ctx, decode[OIDCRequest](t, `{"enabled":true,"clientSecret":"x"}`), nil)
	if got := issuePaths(t, err); !reflect.DeepEqual(got, []string{"clientId"}) {
		t.Fatalf("issues = %v", got)
	}
	_, err = s.ReplaceOIDC(ctx, decode[OIDCRequest](t, `{"tokenUrl":"","displayName":"  ","scopes":[" "]}`), nil)
	if got := issuePaths(t, err); !reflect.DeepEqual(got, []string{"tokenUrl", "displayName", "scopes.0"}) {
		t.Fatalf("issues = %v", got)
	}
	_, err = s.ReplaceOIDC(ctx, decode[OIDCRequest](t, `{"enabled":null}`), nil)
	if got := issuePaths(t, err); !reflect.DeepEqual(got, []string{"enabled"}) {
		t.Fatalf("issues = %v", got)
	}

	cfg, err := s.ReplaceOIDC(ctx, decode[OIDCRequest](t,
		`{"enabled":true,"clientId":" client ","displayName":" Pocket ID ","clientSecret":"x","authParams":{"evil":"1"}}`), nil)
	if err != nil {
		t.Fatal(err)
	}
	// The environment's issuer applies (admins cannot clear it), auth params
	// come from the environment only, and strings are trimmed.
	if cfg.OIDC.IssuerURL != "https://env.example.com" || cfg.OIDC.ClientID != "client" || cfg.OIDC.DisplayName != "Pocket ID" ||
		!reflect.DeepEqual(cfg.OIDC.AuthParams, map[string]string{"prompt": "consent"}) {
		t.Fatalf("oidc = %+v", cfg.OIDC)
	}
	if !s.OIDCUsable() {
		t.Fatal("provider should be usable")
	}
	if got := f.row("oidc"); got != `{"clientId":"client","displayName":"Pocket ID","enabled":true}` {
		t.Fatalf("row = %s", got)
	}

	// Manual endpoints without an issuer, user info off.
	s = f.load(nil)
	if _, err := s.ReplaceOIDC(ctx, decode[OIDCRequest](t,
		`{"enabled":true,"clientId":"c","authorizationUrl":"https://a/auth","tokenUrl":"https://a/token","fetchUserInfo":false}`), nil); err != nil {
		t.Fatal(err)
	}
	_, err = s.ReplaceOIDC(ctx, decode[OIDCRequest](t,
		`{"enabled":true,"clientId":"c","authorizationUrl":"https://a/auth","tokenUrl":"https://a/token"}`), nil)
	if got := issuePaths(t, err); !reflect.DeepEqual(got, []string{"issuerUrl"}) {
		t.Fatalf("issues = %v", got)
	}
}

func TestLockoutChecks(t *testing.T) {
	f := newFixture(t)
	ctx := context.Background()
	s := f.load(nil)

	// No OIDC: turning passkeys off would leave no sign-in method.
	called := false
	_, err := s.UpdateAuth(ctx, decode[AuthRequest](t, `{"passkeyEnabled":false}`), func(context.Context, SignInMethods) error {
		called = true
		return nil
	})
	wantAPIError(t, err, 409, "sign_in_method_required")
	if called || !s.PasskeyEnabled() {
		t.Fatal("refused save must not reach the hook or change config")
	}

	// The check sees the would-be state and runs on every save; its error
	// aborts the save and passes through unchanged.
	var seen []SignInMethods
	refuse := func(_ context.Context, next SignInMethods) error {
		seen = append(seen, next)
		return AdminSignInMethodRequired()
	}
	_, err = s.UpdateAuth(ctx, decode[AuthRequest](t, `{"openRegistrations":true}`), refuse)
	wantAPIError(t, err, 409, "admin_sign_in_method_required")
	if s.OpenRegistrations() || f.row("auth") != "" {
		t.Fatal("refused save was applied")
	}

	// Enable OIDC with a secret; the check sees it as usable.
	_, err = s.ReplaceOIDC(ctx, decode[OIDCRequest](t, `{"enabled":true,"clientId":"c","issuerUrl":"https://i","clientSecret":"s"}`), refuse)
	wantAPIError(t, err, 409, "admin_sign_in_method_required")
	if s.OIDC().Enabled || f.row("oidc") != "" || f.row("oidcClientSecret") != "" {
		t.Fatal("refused oidc save was applied")
	}
	want := []SignInMethods{{PasskeyEnabled: true}, {PasskeyEnabled: true, OIDCUsable: true}}
	if !reflect.DeepEqual(seen, want) {
		t.Fatalf("checks saw %+v", seen)
	}

	allow := func(context.Context, SignInMethods) error { return nil }
	if _, err := s.ReplaceOIDC(ctx, decode[OIDCRequest](t, `{"enabled":true,"clientId":"c","issuerUrl":"https://i","clientSecret":"s"}`), allow); err != nil {
		t.Fatal(err)
	}
	// With OIDC usable, passkeys may go.
	if _, err := s.UpdateAuth(ctx, decode[AuthRequest](t, `{"passkeyEnabled":false}`), allow); err != nil {
		t.Fatal(err)
	}
	// Now dropping the secret would make OIDC unusable with passkeys off.
	_, err = s.ReplaceOIDC(ctx, decode[OIDCRequest](t, `{"enabled":true,"clientId":"c","issuerUrl":"https://i","clientSecret":null}`), allow)
	wantAPIError(t, err, 409, "sign_in_method_required")
	if s.OIDCClientSecret() != "s" {
		t.Fatal("refused save dropped the secret")
	}

	_, err = s.UpdateAuth(ctx, decode[AuthRequest](t, `{}`), allow)
	apiErr := wantAPIError(t, err, 400, "validation_failed")
	if !strings.Contains(apiErr.Message, "No updates provided") {
		t.Fatalf("message = %s", apiErr.Message)
	}
}

func TestTranscodingHook(t *testing.T) {
	f := newFixture(t)
	ctx := context.Background()
	s := f.load(nil)

	var got Transcoding
	hook := func(ctx context.Context, tx pgx.Tx, next Transcoding) error {
		got = next
		// Writes in the hook share the save's transaction.
		return writeSetting(ctx, tx, "mediaEncodeGeneration", json.RawMessage(`{"signature":"`+next.MediaSignature()+`"}`))
	}
	if _, err := s.UpdateTranscoding(ctx, decode[TranscodingRequest](t, `{"videoCodec":"hevc"}`), hook); err != nil {
		t.Fatal(err)
	}
	if got.VideoCodec != CodecHEVC || len(got.Tiers) != 3 {
		t.Fatalf("hook saw %+v", got)
	}
	if !strings.Contains(f.row("mediaEncodeGeneration"), got.MediaSignature()) {
		t.Fatal("hook write not committed")
	}

	// A failing hook rolls back the whole save.
	boom := errors.New("boom")
	_, err := s.UpdateTranscoding(ctx, decode[TranscodingRequest](t, `{"quality":40}`), func(ctx context.Context, tx pgx.Tx, next Transcoding) error {
		if err := writeSetting(ctx, tx, "mediaEncodeGeneration", json.RawMessage(`{"signature":"rolled-back"}`)); err != nil {
			return err
		}
		return boom
	})
	if !errors.Is(err, boom) {
		t.Fatalf("err = %v", err)
	}
	if s.Transcoding().Quality != 22 || f.row("transcoding") != `{"videoCodec":"hevc"}` || strings.Contains(f.row("mediaEncodeGeneration"), "rolled-back") {
		t.Fatal("failed hook did not roll back")
	}

	// Ladder rules apply to the merged section.
	_, err = s.UpdateTranscoding(ctx, decode[TranscodingRequest](t,
		`{"tiers":[{"height":720,"maxFps":30,"maxrateKbps":3000,"og":true},{"height":480,"maxFps":30,"maxrateKbps":2000,"og":true}]}`), hook)
	if paths := issuePaths(t, err); !reflect.DeepEqual(paths, []string{"tiers"}) {
		t.Fatalf("issues = %v", paths)
	}
}

func TestSubscribe(t *testing.T) {
	f := newFixture(t)
	s := f.load(nil)
	var sections []Section
	unsubscribe := s.Subscribe(func(section Section) { sections = append(sections, section) })
	ctx := context.Background()
	if _, err := s.UpdateAppearance(ctx, decode[AppearanceRequest](t, `{"loginSplash":{"enabled":true}}`)); err != nil {
		t.Fatal(err)
	}
	// A refused save notifies nobody.
	_, _ = s.ReplaceLimits(ctx, decode[LimitsRequest](t, `{"uploadTtlSec":1}`))
	unsubscribe()
	if _, err := s.ReplaceLimits(ctx, decode[LimitsRequest](t, `{"uploadTtlSec":120}`)); err != nil {
		t.Fatal(err)
	}
	if !reflect.DeepEqual(sections, []Section{SectionAppearance}) {
		t.Fatalf("notified %v", sections)
	}
}

func TestGettersReturnCopies(t *testing.T) {
	f := newFixture(t)
	s := f.load(map[string]string{"ALLOY_ACCENT_COLOR_LIGHT": "#111111", "ALLOY_DEFAULT_STORAGE_QUOTA_BYTES": "10"})

	tc := s.Transcoding()
	tc.Tiers[0].Height = 1
	*tc.Tiers[0].OG = false
	oidc := s.OIDC()
	oidc.Scopes[0] = "mutated"
	oidc.AuthParams["x"] = "y"
	ap := s.Appearance()
	*ap.AccentColors.Light = "#000000"
	lim := s.Limits()
	*lim.DefaultStorageQuotaBytes = 99
	cfg := s.AdminConfig()
	cfg.Transcoding.Tiers[1].Height = 2
	cfg.Defaults.OIDC.Scopes[0] = "mutated"

	if s.Transcoding().Tiers[0].Height != 1080 || !s.Transcoding().Tiers[0].IsOG() || s.Transcoding().Tiers[1].Height != 720 ||
		s.OIDC().Scopes[0] != "openid" || len(s.OIDC().AuthParams) != 0 || s.Defaults().OIDC.Scopes[0] != "openid" ||
		*s.Appearance().AccentColors.Light != "#111111" || *s.Limits().DefaultStorageQuotaBytes != 10 {
		t.Fatal("a getter leaked shared state")
	}
}

func TestAdminConfigJSON(t *testing.T) {
	f := newFixture(t)
	s := f.load(map[string]string{"ALLOY_OIDC_CLIENT_SECRET": "x", "ALLOY_UPLOAD_TTL_SEC": "1200"})
	raw, err := json.Marshal(s.AdminConfig())
	if err != nil {
		t.Fatal(err)
	}
	var got map[string]any
	if err := json.Unmarshal(raw, &got); err != nil {
		t.Fatal(err)
	}
	for _, key := range []string{"openRegistrations", "passkeyEnabled", "requireAuthToBrowse", "oidc", "limits",
		"uploadLimits", "storage", "appearance", "transcoding", "defaults", "authBaseURL"} {
		if _, ok := got[key]; !ok {
			t.Errorf("missing %s", key)
		}
	}
	oidc := got["oidc"].(map[string]any)
	for _, key := range []string{"issuerUrl", "authorizationUrl", "tokenUrl", "userInfoUrl"} {
		if _, ok := oidc[key]; ok {
			t.Errorf("unset %s must be omitted", key)
		}
	}
	if oidc["clientSecretSource"] != "environment" || !reflect.DeepEqual(oidc["authParams"], map[string]any{}) {
		t.Errorf("oidc = %v", oidc)
	}
	defaults := got["defaults"].(map[string]any)
	if defaults["oidc"].(map[string]any)["clientSecretSource"] != "environment" {
		t.Errorf("defaults.oidc = %v", defaults["oidc"])
	}
	if defaults["limits"].(map[string]any)["uploadTtlSec"] != float64(1200) {
		t.Errorf("defaults.limits = %v", defaults["limits"])
	}
	tiers := got["transcoding"].(map[string]any)["tiers"].([]any)
	if !reflect.DeepEqual(tiers[0], map[string]any{"height": float64(1080), "maxFps": float64(60), "maxrateKbps": float64(8000), "og": true}) ||
		!reflect.DeepEqual(tiers[1], map[string]any{"height": float64(720), "maxFps": float64(60), "maxrateKbps": float64(5000)}) {
		t.Errorf("tiers = %v", tiers)
	}
	accents := got["appearance"].(map[string]any)["accentColors"].(map[string]any)
	if v, ok := accents["light"]; !ok || v != nil {
		t.Errorf("accents = %v", accents)
	}
	if v, ok := got["limits"].(map[string]any)["defaultStorageQuotaBytes"]; !ok || v != nil {
		t.Errorf("limits = %v", got["limits"])
	}
	if got["authBaseURL"] != "http://localhost:2552" {
		t.Errorf("authBaseURL = %v", got["authBaseURL"])
	}
}

func TestValidationIssues(t *testing.T) {
	f := newFixture(t)
	s := f.load(nil)
	ctx := context.Background()
	_, err := s.ReplaceUploadLimits(ctx, decode[UploadLimitsRequest](t, `{"avatarMaxBytes":0,"screenshotMaxPixels":256000001,"bannerMaxBytes":null}`))
	if paths := issuePaths(t, err); !reflect.DeepEqual(paths, []string{"bannerMaxBytes", "screenshotMaxPixels", "avatarMaxBytes"}) {
		t.Fatalf("issues = %v", paths)
	}
	_, err = s.UpdateAppearance(ctx, decode[AppearanceRequest](t, `{"loginSplash":{"blurPx":49},"accentColors":{"light":"blue"}}`))
	if paths := issuePaths(t, err); !reflect.DeepEqual(paths, []string{"accentColors.light", "loginSplash.blurPx"}) {
		t.Fatalf("issues = %v", paths)
	}
	_, err = s.UpdateTranscoding(ctx, decode[TranscodingRequest](t, `{"videoCodec":"vp9","tiers":[]}`), nil)
	if paths := issuePaths(t, err); !reflect.DeepEqual(paths, []string{"videoCodec", "tiers"}) {
		t.Fatalf("issues = %v", paths)
	}
}

func TestCompleteSetup(t *testing.T) {
	f := newFixture(t)
	s := f.load(nil)
	boom := errors.New("boom")
	if err := s.CompleteSetup(context.Background(), func(pgx.Tx) error { return boom }); !errors.Is(err, boom) || s.SetupComplete() {
		t.Fatal("failed create must not complete setup")
	}
	if err := s.CompleteSetup(context.Background(), func(pgx.Tx) error { return nil }); err != nil || !s.SetupComplete() {
		t.Fatal(err)
	}
	if !f.load(nil).SetupComplete() {
		t.Fatal("setup flag not persisted")
	}
}

func TestConcurrentReadsDuringSaves(t *testing.T) {
	f := newFixture(t)
	s := f.load(nil)
	ctx := context.Background()

	stop := make(chan struct{})
	var readers sync.WaitGroup
	for range 8 {
		readers.Add(1)
		go func() {
			defer readers.Done()
			for {
				select {
				case <-stop:
					return
				default:
				}
				tc := s.Transcoding()
				// Every snapshot is internally consistent.
				if tc.Quality != 22 && tc.Quality != 30 {
					t.Errorf("torn read: quality %d", tc.Quality)
				}
				tc.Tiers[0].Height++
				_ = s.RequireAuthToBrowse()
				_ = s.UploadLimits()
				_ = s.Appearance()
				_ = s.OIDCUsable()
				cfg := s.AdminConfig()
				cfg.OIDC.Scopes[0] = "x"
			}
		}()
	}

	var writers sync.WaitGroup
	for i := range 4 {
		writers.Add(1)
		go func() {
			defer writers.Done()
			for j := range 5 {
				quality := 22
				if (i+j)%2 == 0 {
					quality = 30
				}
				req := TranscodingRequest{Quality: httpx.Optional[int]{Set: true, Value: quality}}
				if _, err := s.UpdateTranscoding(ctx, req, nil); err != nil {
					t.Error(err)
				}
				if _, err := s.UpdateAppearance(ctx, decode[AppearanceRequest](t, `{"loginSplash":{"enabled":true}}`)); err != nil {
					t.Error(err)
				}
			}
		}()
	}
	writers.Wait()
	close(stop)
	readers.Wait()

	if s.Transcoding().Tiers[0].Height != 1080 {
		t.Fatal("readers mutated the snapshot")
	}
}

// Values returns a copy of every section.
func (s *Store) Values() Values { return s.current().values.Clone() }

// Defaults returns a copy of what every section resolves to without saved
// values.
func (s *Store) Defaults() Values { return s.defaults.Clone() }
