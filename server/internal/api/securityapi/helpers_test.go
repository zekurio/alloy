package securityapi_test

import (
	"context"
	"crypto/ecdsa"
	"crypto/elliptic"
	"crypto/rand"
	"crypto/sha256"
	"encoding/base64"
	"encoding/binary"
	"encoding/json"
	"net/http"
	"sync"
	"testing"

	"github.com/jackc/pgx/v5"
	"github.com/jackc/pgx/v5/pgxpool"

	"github.com/zekurio/alloy/server/internal/api/securityapi"
	"github.com/zekurio/alloy/server/internal/auth"
	"github.com/zekurio/alloy/server/internal/config"
	"github.com/zekurio/alloy/server/internal/db"
	"github.com/zekurio/alloy/server/internal/httpx"
	"github.com/zekurio/alloy/server/internal/identity"
	"github.com/zekurio/alloy/server/internal/spectest"
	"github.com/zekurio/alloy/server/internal/testutil"
	"github.com/zekurio/alloy/server/internal/webauthn"
)

const publicServerURL = "http://localhost:2552"

// fakeSettings is an identity.Settings whose values a test flips directly.
type fakeSettings struct {
	pool *pgxpool.Pool

	mu             sync.Mutex
	passkeyEnabled bool
	oidcUsable     bool
}

func (f *fakeSettings) lock() func() { f.mu.Lock(); return f.mu.Unlock }

func (f *fakeSettings) OpenRegistrations() bool   { return false }
func (f *fakeSettings) PasskeyEnabled() bool      { defer f.lock()(); return f.passkeyEnabled }
func (f *fakeSettings) RequireAuthToBrowse() bool { return true }
func (f *fakeSettings) OIDCUsable() bool          { defer f.lock()(); return f.oidcUsable }
func (f *fakeSettings) OIDC() config.OIDC {
	return config.OIDC{DisplayName: "SSO", UIDClaim: "sub", UsernameClaim: "preferred_username"}
}
func (f *fakeSettings) Appearance() config.Appearance { return config.Appearance{} }
func (f *fakeSettings) Limits() config.Limits         { return config.Limits{UploadTTLSec: 900} }
func (f *fakeSettings) SetupComplete() bool           { return true }
func (f *fakeSettings) CompleteSetup(ctx context.Context, create func(pgx.Tx) error) error {
	return db.Tx(ctx, f.pool, create)
}

func (f *fakeSettings) set(fn func(*fakeSettings)) { defer f.lock()(); fn(f) }

type fixture struct {
	t          *testing.T
	ctx        context.Context
	pool       *pgxpool.Pool
	settings   *fakeSettings
	identity   *identity.Service
	challenges *webauthn.Challenges
	router     *httpx.Router
	server     *testutil.Client
	anon       *testutil.Client
}

// newFixture serves the package's routes on a fresh database: passkeys on,
// OIDC off.
func newFixture(t *testing.T) *fixture {
	t.Helper()
	pool := testutil.DB(t)
	f := &fixture{
		t:          t,
		ctx:        context.Background(),
		pool:       pool,
		settings:   &fakeSettings{pool: pool, passkeyEnabled: true},
		challenges: webauthn.NewChallenges(nil),
	}
	sessions := testutil.Sessions(pool)
	f.identity = identity.New(identity.Options{
		Pool:            pool,
		Settings:        f.settings,
		Sessions:        sessions,
		PublicServerURL: publicServerURL,
		Production:      true,
		SetupToken:      "0123456789abcdef0123456789abcdef",
	})
	f.router = httpx.NewRouter("/api/v1")
	securityapi.New(securityapi.Deps{
		Pool:            pool,
		Sessions:        sessions,
		RateLimits:      auth.NewRateLimits(sessions),
		Identity:        f.identity,
		Challenges:      f.challenges,
		PublicServerURL: publicServerURL,
		TrustedOrigins:  []string{publicServerURL, "https://app.example.com"},
	}).Register(f.router)
	spectest.AssertRoutesInSpec(t, f.router.Routes())
	f.server = testutil.Serve(t, sessions.Attach(f.router))
	f.anon = f.server
	return f
}

// member is a signed-in user with a client.
type member struct {
	user   auth.User
	client *testutil.Client
	cookie *http.Cookie
}

func (f *fixture) member() member {
	f.t.Helper()
	user := testutil.CreateUser(f.t, f.pool, testutil.UserOptions{})
	cookie := testutil.SessionCookie(f.t, f.pool, user.ID)
	return member{user: user, client: f.server.As(cookie), cookie: cookie}
}

// sessionID returns the id of the session a cookie authenticates.
func (f *fixture) sessionID(cookie *http.Cookie) string {
	f.t.Helper()
	var id string
	if err := f.pool.QueryRow(f.ctx, `select id::text from auth_session where token_hash = $1`,
		auth.HashToken(cookie.Value)).Scan(&id); err != nil {
		f.t.Fatalf("session id: %v", err)
	}
	return id
}

func (f *fixture) count(query string, args ...any) int {
	f.t.Helper()
	var n int
	if err := f.pool.QueryRow(f.ctx, query, args...).Scan(&n); err != nil {
		f.t.Fatalf("count: %v", err)
	}
	return n
}

var credentialSeq struct {
	sync.Mutex
	n int
}

// storedPasskey adds a passkey through the domain, without a ceremony.
func (f *fixture) storedPasskey(userID string) identity.Passkey {
	f.t.Helper()
	credentialSeq.Lock()
	credentialSeq.n++
	n := credentialSeq.n
	credentialSeq.Unlock()
	p, err := f.identity.AddPasskey(f.ctx, userID, identity.PasskeyCredential{
		CredentialID: auth.RandomToken(16),
		PublicKey:    []byte{0xa5, 0x01, 0x02, byte(n)},
		DeviceType:   webauthn.DeviceMulti,
		BackedUp:     true,
		Transports:   []string{"internal", "hybrid"},
	}, nil)
	if err != nil {
		f.t.Fatalf("add passkey: %v", err)
	}
	return p
}

func (f *fixture) link(userID, providerAccountID string) {
	f.t.Helper()
	_, err := f.pool.Exec(f.ctx,
		`insert into auth_account (user_id, provider_id, provider_account_id, account_label)
		 values ($1, 'oidc', $2, $2)`, userID, providerAccountID)
	if err != nil {
		f.t.Fatalf("link account: %v", err)
	}
}

func expectCode(t *testing.T, res *testutil.Response, status int, code string) {
	t.Helper()
	res.Expect(t, status)
	if got := res.ErrorCode(); got != code {
		t.Fatalf("%s %s: error code %q, want %q\nbody: %s", res.Request.Method, res.Request.URL.Path, got, code, res.Body)
	}
}

// A software authenticator: an ES256 key that answers registrations the
// way a browser and platform authenticator would, with "none" attestation.

type authenticator struct {
	key    *ecdsa.PrivateKey
	credID []byte
}

func newAuthenticator(t *testing.T) *authenticator {
	t.Helper()
	key, err := ecdsa.GenerateKey(elliptic.P256(), rand.Reader)
	if err != nil {
		t.Fatal(err)
	}
	id := make([]byte, 16)
	_, _ = rand.Read(id)
	return &authenticator{key: key, credID: id}
}

// credentialID is the credential id as user_passkey stores it.
func (a *authenticator) credentialID() string { return b64(a.credID) }

func b64(b []byte) string { return base64.RawURLEncoding.EncodeToString(b) }

// cbor encodes the few CBOR shapes a registration needs: ints, byte and
// text strings, and maps given as interleaved key/value slices.
type cborMap []any

func cbor(v any) []byte {
	head := func(major byte, n uint64) []byte {
		m := major << 5
		switch {
		case n < 24:
			return []byte{m | byte(n)}
		case n <= 0xff:
			return []byte{m | 24, byte(n)}
		case n <= 0xffff:
			return binary.BigEndian.AppendUint16([]byte{m | 25}, uint16(n))
		}
		return binary.BigEndian.AppendUint32([]byte{m | 26}, uint32(n))
	}
	switch x := v.(type) {
	case int:
		if x < 0 {
			return head(1, uint64(-x-1))
		}
		return head(0, uint64(x))
	case []byte:
		return append(head(2, uint64(len(x))), x...)
	case string:
		return append(head(3, uint64(len(x))), x...)
	case cborMap:
		out := head(5, uint64(len(x)/2))
		for _, item := range x {
			out = append(out, cbor(item)...)
		}
		return out
	}
	panic("cbor: unsupported type")
}

func (a *authenticator) coseKey() []byte {
	pub := a.key.PublicKey
	// kty EC2, alg ES256, crv P-256, x, y.
	return cbor(cborMap{1, 2, 3, -7, -1, 1, -2, pub.X.FillBytes(make([]byte, 32)), -3, pub.Y.FillBytes(make([]byte, 32))})
}

// register answers registration options as navigator.credentials.create()
// would, for a page on origin.
func (a *authenticator) register(options *webauthn.RegistrationOptions, origin string) map[string]any {
	clientJSON, _ := json.Marshal(map[string]any{
		"type": "webauthn.create", "challenge": options.Challenge, "origin": origin, "crossOrigin": false,
	})
	rpHash := sha256.Sum256([]byte(options.RP.ID))
	// User present, user verified, backup eligible and backed up, attested
	// credential data.
	authData := append([]byte{}, rpHash[:]...)
	authData = append(authData, 0x01|0x04|0x08|0x10|0x40)
	authData = binary.BigEndian.AppendUint32(authData, 0)
	authData = append(authData, make([]byte, 16)...) // AAGUID
	authData = binary.BigEndian.AppendUint16(authData, uint16(len(a.credID)))
	authData = append(authData, a.credID...)
	authData = append(authData, a.coseKey()...)
	attestation := cbor(cborMap{"fmt", "none", "attStmt", cborMap{}, "authData", authData})
	id := b64(a.credID)
	return map[string]any{
		"id": id, "rawId": id, "type": "public-key", "clientExtensionResults": map[string]any{},
		"authenticatorAttachment": "platform",
		"response": map[string]any{
			"clientDataJSON":    b64(clientJSON),
			"attestationObject": b64(attestation),
			"transports":        []string{"internal", "hybrid"},
		},
	}
}

// startedRegistration is a decoded startMyPasskeyRegistration reply.
type startedRegistration struct {
	ChallengeID string                       `json:"challengeId"`
	Options     webauthn.RegistrationOptions `json:"options"`
}

func (m member) startRegistration(t *testing.T, headers ...string) startedRegistration {
	t.Helper()
	res := m.client.Do("POST", "/api/v1/me/passkeys/options", nil, headers...)
	spectest.Check(t, res.Expect(t, 200), "startMyPasskeyRegistration")
	var out startedRegistration
	res.JSON(t, &out)
	return out
}

// expectBadParam checks a 400 validation_failed whose issues name the path
// parameter param.
func expectBadParam(t *testing.T, res *testutil.Response, param string) {
	t.Helper()
	res.Expect(t, 400)
	var body struct {
		Error struct {
			Code    string `json:"code"`
			Details struct {
				Issues []httpx.Issue `json:"issues"`
			} `json:"details"`
		} `json:"error"`
	}
	res.JSON(t, &body)
	if body.Error.Code == "validation_failed" {
		for _, issue := range body.Error.Details.Issues {
			if issue.Path == param {
				return
			}
		}
	}
	t.Fatalf("%s %s: want validation_failed naming %q, got %s", res.Request.Method, res.Request.URL.Path, param, res.Body)
}
