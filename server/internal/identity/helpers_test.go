package identity

import (
	"context"
	"net/http"
	"net/http/httptest"
	"sync"
	"testing"
	"time"

	"github.com/jackc/pgx/v5"
	"github.com/jackc/pgx/v5/pgxpool"

	"github.com/zekurio/alloy/server/internal/auth"
	"github.com/zekurio/alloy/server/internal/config"
	"github.com/zekurio/alloy/server/internal/db"
	"github.com/zekurio/alloy/server/internal/httpx"
	"github.com/zekurio/alloy/server/internal/testutil"
)

// fakeSettings is a Settings whose values a test flips directly.
type fakeSettings struct {
	pool *pgxpool.Pool

	mu                sync.Mutex
	openRegistrations bool
	passkeyEnabled    bool
	oidcUsable        bool
	setupComplete     bool
	oidc              config.OIDC
	defaultQuota      *int64
}

func (f *fakeSettings) lock() func() { f.mu.Lock(); return f.mu.Unlock }

func (f *fakeSettings) OpenRegistrations() bool   { defer f.lock()(); return f.openRegistrations }
func (f *fakeSettings) PasskeyEnabled() bool      { defer f.lock()(); return f.passkeyEnabled }
func (f *fakeSettings) RequireAuthToBrowse() bool { return true }
func (f *fakeSettings) OIDCUsable() bool          { defer f.lock()(); return f.oidcUsable }
func (f *fakeSettings) OIDC() config.OIDC         { defer f.lock()(); return f.oidc.Clone() }
func (f *fakeSettings) Appearance() config.Appearance {
	return config.Appearance{LoginSplash: config.LoginSplash{BlurPx: 24, DarkenOpacity: 0.8}}
}
func (f *fakeSettings) Limits() config.Limits {
	defer f.lock()()
	return config.Limits{DefaultStorageQuotaBytes: f.defaultQuota, UploadTTLSec: 900}
}
func (f *fakeSettings) SetupComplete() bool { defer f.lock()(); return f.setupComplete }
func (f *fakeSettings) CompleteSetup(ctx context.Context, create func(pgx.Tx) error) error {
	if err := db.Tx(ctx, f.pool, create); err != nil {
		return err
	}
	defer f.lock()()
	f.setupComplete = true
	return nil
}

func (f *fakeSettings) set(fn func(f *fakeSettings)) { defer f.lock()(); fn(f) }

type fixture struct {
	t        *testing.T
	pool     *pgxpool.Pool
	settings *fakeSettings
	svc      *Service
	ctx      context.Context
	// avatars records SyncAvatar calls.
	avatarsMu sync.Mutex
	avatars   []string
}

// newFixture builds a service on a fresh database: setup complete,
// passkeys on, registrations closed, OIDC off.
func newFixture(t *testing.T) *fixture {
	t.Helper()
	pool := testutil.DB(t)
	settings := &fakeSettings{
		pool:           pool,
		passkeyEnabled: true,
		setupComplete:  true,
		oidc: config.OIDC{
			DisplayName: "SSO", AllowSignUp: true, UIDClaim: "sub",
			UsernameClaim: "preferred_username", RoleClaim: "alloy_role",
		},
	}
	f := &fixture{t: t, pool: pool, settings: settings, ctx: context.Background()}
	f.svc = New(Options{
		Pool:            pool,
		Settings:        settings,
		Sessions:        testutil.Sessions(pool),
		PublicServerURL: "http://localhost:2552",
		Production:      true,
		SetupToken:      "0123456789abcdef0123456789abcdef",
		SyncAvatar: func(_ context.Context, userID, avatarURL string) {
			f.avatarsMu.Lock()
			defer f.avatarsMu.Unlock()
			f.avatars = append(f.avatars, userID+" "+avatarURL)
		},
	})
	return f
}

func (f *fixture) user(opts testutil.UserOptions) auth.User {
	f.t.Helper()
	return testutil.CreateUser(f.t, f.pool, opts)
}

var credentialSeq struct {
	sync.Mutex
	n int
}

func credential() PasskeyCredential {
	credentialSeq.Lock()
	defer credentialSeq.Unlock()
	credentialSeq.n++
	return PasskeyCredential{
		CredentialID: auth.RandomToken(16),
		PublicKey:    []byte{0xa5, 0x01, 0x02, byte(credentialSeq.n)},
		Counter:      0,
		DeviceType:   "multiDevice",
		BackedUp:     true,
		Transports:   []string{"internal", "hybrid"},
		AAGUID:       "00000000-0000-0000-0000-000000000000",
	}
}

func (f *fixture) passkey(userID string) Passkey {
	f.t.Helper()
	p, err := f.svc.AddPasskey(f.ctx, userID, credential(), nil)
	if err != nil {
		f.t.Fatalf("add passkey: %v", err)
	}
	return p
}

func (f *fixture) link(userID, providerAccountID string) {
	f.t.Helper()
	_, err := f.pool.Exec(f.ctx,
		`insert into auth_account (user_id, provider_id, provider_account_id, account_label) values ($1, 'oidc', $2, $2)`,
		userID, providerAccountID)
	if err != nil {
		f.t.Fatalf("link account: %v", err)
	}
}

func request() *http.Request {
	r := httptest.NewRequest(http.MethodPost, "/api/v1/auth/passkey/sign-in/verify", nil)
	r.Header.Set("User-Agent", "Mozilla/5.0 (X11; Linux x86_64) Gecko/20100101 Firefox/140.0")
	return r
}

// errCode returns the API error code of err, "" for nil, or "<non-api>".
func errCode(err error) string {
	if err == nil {
		return ""
	}
	if apiErr, ok := httpx.AsError(err); ok {
		return apiErr.Code
	}
	return "<non-api: " + err.Error() + ">"
}

func expectCode(t *testing.T, what string, err error, code string) {
	t.Helper()
	if got := errCode(err); got != code {
		t.Fatalf("%s: error code %q, want %q (err: %v)", what, got, code, err)
	}
}

func ptr[T any](v T) *T { return &v }

func (f *fixture) advance(d time.Duration) {
	base := f.svc.now()
	f.svc.now = func() time.Time { return base.Add(d) }
}

func named(username string) testutil.UserOptions { return testutil.UserOptions{Username: username} }

var timeNow = time.Now
