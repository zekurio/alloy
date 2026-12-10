package webauthn

import (
	"bytes"
	"crypto/ed25519"
	"crypto/sha256"
	"encoding/json"
	"os"
	"strconv"
	"strings"
	"testing"
)

// Compatibility with the legacy TypeScript verifier (SimpleWebAuthn 14.0.3
// with the legacy server's options).
//
// testdata/legacy_vectors.json holds registration and assertion responses
// made by this package's test authenticator and by a Node authenticator,
// each with the verdict and stored-credential fields the legacy verifier
// produced for it. TestLegacyVectors checks Go reaches the same verdict and
// the same stored fields. Vectors marked with a deviation are the documented
// places where Go is deliberately stricter.
//
// To regenerate: WEBAUTHN_WRITE_VECTORS=/tmp/go-vectors.json go test -run
// TestWriteLegacyVectors, then run the legacy verifier over the file (see
// the report that introduced this package) to fill in the verdicts.

type legacyVector struct {
	Name       string            `json:"name"`
	Kind       string            `json:"kind"` // registration | authentication
	Source     string            `json:"source"`
	Challenge  string            `json:"challenge"`
	Origin     string            `json:"origin"`
	RPID       string            `json:"rpId"`
	Response   json.RawMessage   `json:"response"`
	Credential *legacyCredential `json:"credential,omitempty"`
	Deviation  string            `json:"deviation,omitempty"`
	Legacy     *legacyResult     `json:"legacy,omitempty"`
}

type legacyCredential struct {
	ID        string `json:"id"`
	PublicKey string `json:"publicKey"`
	Counter   int64  `json:"counter"`
}

type legacyResult struct {
	OK           bool    `json:"ok"`
	Error        string  `json:"error,omitempty"`
	CredentialID string  `json:"credentialId,omitempty"`
	PublicKey    string  `json:"publicKey,omitempty"`
	Counter      uint32  `json:"counter,omitempty"`
	DeviceType   string  `json:"deviceType,omitempty"`
	BackedUp     bool    `json:"backedUp,omitempty"`
	AAGUID       string  `json:"aaguid,omitempty"`
	Transports   *string `json:"transports,omitempty"`
	Format       string  `json:"fmt,omitempty"`
	NewCounter   uint32  `json:"newCounter,omitempty"`
}

func TestLegacyVectors(t *testing.T) {
	raw, err := os.ReadFile("testdata/legacy_vectors.json")
	if err != nil {
		t.Fatal(err)
	}
	var vectors []legacyVector
	if err := json.Unmarshal(raw, &vectors); err != nil {
		t.Fatal(err)
	}
	if len(vectors) < 20 {
		t.Fatalf("only %d vectors", len(vectors))
	}
	for _, v := range vectors {
		t.Run(v.Source+"/"+v.Name, func(t *testing.T) {
			if v.Legacy == nil {
				t.Fatal("vector has no legacy verdict")
			}
			got := runVector(t, v)
			if v.Deviation != "" {
				if got.OK == v.Legacy.OK {
					t.Fatalf("documented deviation %q no longer differs (legacy ok=%v)", v.Deviation, v.Legacy.OK)
				}
				return
			}
			if got.OK != v.Legacy.OK {
				t.Fatalf("go ok=%v (%s), legacy ok=%v (%s)", got.OK, got.Error, v.Legacy.OK, v.Legacy.Error)
			}
			if !got.OK {
				return
			}
			want := *v.Legacy
			want.Error, got.Error = "", ""
			gotJSON, _ := json.Marshal(got)
			wantJSON, _ := json.Marshal(want)
			if !bytes.Equal(gotJSON, wantJSON) {
				t.Fatalf("fields differ\n  go     %s\n  legacy %s", gotJSON, wantJSON)
			}
		})
	}
}

func runVector(t *testing.T, v legacyVector) legacyResult {
	ctx := Context{Origin: v.Origin, RPID: v.RPID}
	if v.Kind == "registration" {
		var resp RegistrationResponse
		if err := json.Unmarshal(v.Response, &resp); err != nil {
			t.Fatal(err)
		}
		reg, err := VerifyRegistration(&resp, v.Challenge, ctx)
		if err != nil {
			return legacyResult{Error: err.Error()}
		}
		return legacyResult{
			OK: true, CredentialID: reg.CredentialID, PublicKey: reg.StoredPublicKey(), Counter: reg.Counter,
			DeviceType: reg.DeviceType, BackedUp: reg.BackedUp, AAGUID: reg.AAGUID,
			Transports: reg.StoredTransports(), Format: reg.Format,
		}
	}
	var resp AuthenticationResponse
	if err := json.Unmarshal(v.Response, &resp); err != nil {
		t.Fatal(err)
	}
	cred := Credential{ID: v.Credential.ID, PublicKey: v.Credential.PublicKey, Counter: v.Credential.Counter}
	auth, err := VerifyAuthentication(&resp, v.Challenge, ctx, cred)
	if err != nil {
		return legacyResult{Error: err.Error()}
	}
	return legacyResult{OK: true, NewCounter: auth.NewCounter}
}

func registrationJSON(r *RegistrationResponse) json.RawMessage {
	inner := map[string]any{"clientDataJSON": r.ClientDataJSON, "attestationObject": r.AttestationObject}
	if r.Transports != nil {
		inner["transports"] = r.Transports
	}
	out, _ := json.Marshal(map[string]any{"id": r.ID, "rawId": r.RawID, "type": r.Type,
		"clientExtensionResults": map[string]any{}, "response": inner})
	return out
}

func authenticationJSON(r *AuthenticationResponse) json.RawMessage {
	out, _ := json.Marshal(map[string]any{"id": r.ID, "rawId": r.RawID, "type": r.Type,
		"clientExtensionResults": map[string]any{}, "response": map[string]any{
			"clientDataJSON": r.ClientDataJSON, "authenticatorData": r.AuthenticatorData,
			"signature": r.Signature, "userHandle": r.UserHandle,
		}})
	return out
}

// TestWriteLegacyVectors writes the Go-made vectors for the legacy verifier
// to judge. It runs only with WEBAUTHN_WRITE_VECTORS set.
func TestWriteLegacyVectors(t *testing.T) {
	path := os.Getenv("WEBAUTHN_WRITE_VECTORS")
	if path == "" {
		t.Skip("WEBAUTHN_WRITE_VECTORS not set")
	}
	var out []legacyVector
	addReg := func(name, deviation string, r *RegistrationResponse) {
		out = append(out, legacyVector{Name: name, Kind: "registration", Source: "go", Challenge: testChallenge,
			Origin: testCtx.Origin, RPID: testCtx.RPID, Response: registrationJSON(r), Deviation: deviation})
	}
	addAuth := func(name, deviation string, a *softAuthenticator, stored int64, r *AuthenticationResponse) {
		out = append(out, legacyVector{Name: name, Kind: "authentication", Source: "go", Challenge: testChallenge,
			Origin: testCtx.Origin, RPID: testCtx.RPID, Response: authenticationJSON(r), Deviation: deviation,
			Credential: &legacyCredential{ID: encodeBase64URL(a.credID), PublicKey: a.storedKey(), Counter: stored}})
	}
	reg := func(a *softAuthenticator, r registration) *RegistrationResponse {
		r.challenge, r.ctx = testChallenge, testCtx
		return a.register(t, r)
	}
	as := func(a *softAuthenticator, s assertion) *AuthenticationResponse {
		s.challenge, s.ctx = testChallenge, testCtx
		return a.assert(t, s)
	}

	for _, alg := range []int{AlgES256, AlgEdDSA, AlgRS256} {
		name := map[int]string{AlgES256: "es256", AlgEdDSA: "eddsa", AlgRS256: "rs256"}[alg]
		a := newAuthenticator(t, alg)
		addReg(name+" none", "", reg(a, registration{transports: []string{"internal", "hybrid"}}))
		addReg(name+" packed self", "", reg(a, registration{packedSelf: true}))
		a.counter = 3
		addAuth(name+" assertion", "", a, 2, as(a, assertion{}))
		addAuth(name+" assertion bad signature", "", a, 0, as(a, assertion{tamper: flipLastByte}))
	}
	for _, alg := range []int{AlgES384, AlgES512, AlgPS256, AlgRS1, AlgRS512} {
		a := newAuthenticator(t, alg)
		a.counter = 1
		addAuth("stored alg "+strconv.Itoa(alg), "", a, 0, as(a, assertion{}))
		addReg("registration alg "+strconv.Itoa(alg), "", reg(a, registration{}))
	}

	a := newAuthenticator(t, AlgES256)
	a.flags = flagUserPresent | flagUserVerified
	addReg("single device", "", reg(a, registration{}))
	a.flags = flagUserPresent | flagUserVerified | flagBackupState
	addReg("backed up single device", "", reg(a, registration{}))
	a.flags = flagUserPresent
	addReg("no user verification", "", reg(a, registration{}))
	a.flags = defaultFlags

	addReg("token binding not-supported", "", reg(a, registration{client: clientDataFields{"tokenBinding": map[string]any{"status": "not-supported"}}}))
	addReg("token binding notSupported", "", reg(a, registration{client: clientDataFields{"tokenBinding": map[string]any{"status": "notSupported"}}}))
	addReg("token binding string", "", reg(a, registration{client: clientDataFields{"tokenBinding": "x"}}))
	addReg("token binding array", "", reg(a, registration{client: clientDataFields{"tokenBinding": []any{}}}))
	addReg("none with array statement", "", reg(a, registration{attStmt: []any{1}}))
	addReg("none with statement", "", reg(a, registration{attStmt: tmap{"x", 1}}))
	addReg("leftover bytes", "", reg(a, registration{authData: append(a.authData(testCtx.RPID, true, nil), 0)}))

	ext := func(value []byte) []byte {
		data := append(a.authData(testCtx.RPID, true, nil), value...)
		data[32] |= flagExtensionData
		return data
	}
	addReg("extensions map", "", reg(a, registration{authData: ext(cb(tmap{"credProtect", 2}))}))
	addReg("extensions number", "", reg(a, registration{authData: ext(cb(7))}))
	addReg("extensions array of arrays", "", reg(a, registration{authData: ext(cb([]any{[]any{1, 2}, "ab"}))}))
	addReg("extensions array of numbers", "", reg(a, registration{authData: ext(cb([]any{1}))}))
	addReg("extensions text", "", reg(a, registration{authData: ext(cb("hi"))}))
	addReg("extensions float16 infinity", "", reg(a, registration{authData: ext(cb(tmap{"x", rawCBOR{0xf9, 0x7c, 0x00}}))}))

	// Key quirks.
	k := newAuthenticator(t, AlgES256)
	pub := k.coseKey()
	k.coseOverride = append(append([]byte{0xa6}, pub[1:]...), cb(-4)...)
	k.coseOverride = append(k.coseOverride, 0xf9, 0x7c, 0x00) // float16 at the very end
	addReg("key ending in a half float", "", reg(k, registration{}))
	k.coseOverride = append(append([]byte{0xa6}, pub[1:]...), cb(-4)...)
	k.coseOverride = append(k.coseOverride, cb(rawCBOR{0x19, 0x00, 0x18})...) // non-minimal integer
	addReg("key with a non-minimal integer", "", reg(k, registration{}))
	k.coseOverride = append(append([]byte{0xa6}, pub[1:]...), cb(-4)...)
	k.coseOverride = append(k.coseOverride, cb("é")...) // non-ASCII text
	addReg("key with non-ASCII text", "", reg(k, registration{}))
	for name, text := range map[string][]byte{
		"invalid UTF-8 text": {0xe2, 0x82, 0x41, 0xff, 0xf0, 0x90},
		"text with a BOM":    {0xef, 0xbb, 0xbf, 'h', 'i'},
		"astral text":        []byte("\U0001F600x"),
	} {
		k.coseOverride = append(append([]byte{0xa6}, pub[1:]...), cb(-4)...)
		k.coseOverride = append(k.coseOverride, append([]byte{0x60 | byte(len(text))}, text...)...)
		addReg("key with "+name, "", reg(k, registration{}))
	}
	k.coseOverride = append(append([]byte{0xa6}, pub[1:]...), cb(-4)...)
	k.coseOverride = append(k.coseOverride, cb(rawCBOR{0xc1, 0x01})...) // tagged value
	addReg("key with a tag", "", reg(k, registration{}))

	ff := newAuthenticator(t, AlgEdDSA)
	ff.coseOverride = append(bytes.Clone(firefoxBadEdDSAKey), cb(-2)...)
	ff.coseOverride = append(ff.coseOverride, cb([]byte(ff.signer.Public().(ed25519.PublicKey)))...)
	addReg("firefox 117 eddsa key", "", reg(ff, registration{}))

	// A packed self attestation whose alg is the enum name as text: the
	// legacy isCOSEAlg accepted it, and Ed25519 ignores the hash.
	e := newAuthenticator(t, AlgEdDSA)
	{
		clientJSON := clientDataJSON("webauthn.create", testChallenge, testCtx.Origin, nil)
		authData := e.authData(testCtx.RPID, true, nil)
		hash := sha256.Sum256(clientJSON)
		sig := e.sign(append(bytes.Clone(authData), hash[:]...))
		addReg("packed alg as text", "", reg(e, registration{format: "packed", attStmt: tmap{"alg", "EdDSA", "sig", sig}}))
		addReg("packed alg as text with ES256", "", reg(a, registration{format: "packed", attStmt: tmap{"alg", "ES256", "sig", sig}}))
	}

	// Documented deviations: Go is stricter.
	// authData declared 65535 bytes long, but only the real bytes follow:
	// tiny-cbor returned the shorter string.
	truncated := append(cb(tmap{"fmt", "none", "attStmt", tmap{}})[:0:0], 0xa3)
	truncated = append(truncated, cb("fmt")...)
	truncated = append(truncated, cb("none")...)
	truncated = append(truncated, cb("attStmt")...)
	truncated = append(truncated, cb(tmap{})...)
	truncated = append(truncated, cb("authData")...)
	truncated = append(truncated, 0x59, 0xff, 0xff)
	truncated = append(truncated, a.authData(testCtx.RPID, true, nil)...)
	addReg("truncated authData byte string", "truncated CBOR byte strings are refused", reg(a, registration{attObj: truncated}))
	// The legacy decoder read a character outside the alphabet as zero
	// bits, the same as 'A'.
	r := reg(a, registration{})
	if i := strings.IndexByte(r.AttestationObject, 'A'); i >= 0 {
		r.AttestationObject = r.AttestationObject[:i] + "." + r.AttestationObject[i+1:]
	} else {
		t.Fatal("no A in attestationObject")
	}
	addReg("attestationObject with a character outside the alphabet", "base64url outside the alphabet is refused", r)
	// The legacy verifier knew the format and rejected this statement too;
	// a real TPM attestation it accepted would be refused here (not ported).
	addReg("tpm attestation", "", reg(a, registration{format: "tpm", attStmt: tmap{}}))

	// Assertion quirks.
	b := newAuthenticator(t, AlgES256)
	b.counter = 0
	addAuth("counter both zero", "", b, 0, as(b, assertion{}))
	b.counter = 5
	addAuth("counter replayed", "", b, 5, as(b, assertion{}))
	addAuth("counter forward", "", b, 4, as(b, assertion{}))
	b.counter = 0
	addAuth("counter reset", "", b, 4, as(b, assertion{}))
	b.counter = 9
	addAuth("cross origin without top origin", "", b, 0, as(b, assertion{client: clientDataFields{"crossOrigin": true}}))
	addAuth("cross origin with top origin", "", b, 0, as(b, assertion{client: clientDataFields{"crossOrigin": true, "topOrigin": "https://t.example"}}))
	addAuth("top origin only", "", b, 0, as(b, assertion{client: clientDataFields{"topOrigin": "https://t.example"}}))
	addAuth("crossOrigin zero with top origin", "", b, 0, as(b, assertion{client: clientDataFields{"crossOrigin": 0, "topOrigin": "https://t.example"}}))
	addAuth("token binding notSupported", "", b, 0, as(b, assertion{client: clientDataFields{"tokenBinding": map[string]any{"status": "notSupported"}}}))
	addAuth("token binding not-supported", "", b, 0, as(b, assertion{client: clientDataFields{"tokenBinding": map[string]any{"status": "not-supported"}}}))
	addAuth("trailing bytes after signature", "", b, 0, as(b, assertion{tamper: func(s []byte) []byte { return append(bytes.Clone(s), 0) }}))
	addAuth("assertion with extensions", "", b, 0, as(b, assertion{ext: cb(tmap{"appid", true})}))
	addAuth("assertion user not verified", "", b, 0, func() *AuthenticationResponse {
		b.flags = flagUserPresent
		defer func() { b.flags = defaultFlags }()
		return as(b, assertion{})
	}())
	addAuth("assertion user not present", "", b, 0, func() *AuthenticationResponse {
		b.flags = flagUserVerified
		defer func() { b.flags = defaultFlags }()
		return as(b, assertion{})
	}())
	bom := as(b, assertion{})
	{
		raw, _ := decodeBase64URL(bom.ClientDataJSON)
		withBOM := append([]byte{0xef, 0xbb, 0xbf}, raw...)
		hash := sha256.Sum256(withBOM)
		authData, _ := decodeBase64URL(bom.AuthenticatorData)
		bom.ClientDataJSON = encodeBase64URL(withBOM)
		bom.Signature = encodeBase64URL(b.sign(append(bytes.Clone(authData), hash[:]...)))
	}
	addAuth("clientDataJSON with a byte order mark", "", b, 0, bom)
	padded := as(b, assertion{})
	for len(padded.Signature)%4 != 0 {
		padded.Signature += "="
	}
	addAuth("padded signature", "", b, 0, padded)

	data, _ := json.MarshalIndent(out, "", "  ")
	if err := os.WriteFile(path, data, 0o644); err != nil {
		t.Fatal(err)
	}
}
