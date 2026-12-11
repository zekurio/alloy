package webauthn

import (
	"bytes"
	"encoding/json"
	"os"
	"strings"
	"testing"
)

// Passkeys registered under the previous server (SimpleWebAuthn 14.0.3) must
// keep verifying.
//
// testdata/legacy_vectors.json holds registration and assertion responses
// made by this package's test authenticator and by a Node authenticator,
// each with the verdict and stored-credential fields that verifier produced
// for it. TestLegacyVectors checks this package reaches the same verdict and
// the same stored fields. Vectors marked with a deviation are the documented
// places where it is deliberately stricter. The file is fixed: the verifier
// that judged it no longer exists.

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
		// The stored forms: user_passkey.public_key is unpadded base64url,
		// user_passkey.transports a comma-separated list or null.
		var transports *string
		if len(reg.Transports) > 0 {
			joined := strings.Join(reg.Transports, ",")
			transports = &joined
		}
		return legacyResult{
			OK: true, CredentialID: reg.CredentialID, PublicKey: encodeBase64URL(reg.PublicKey), Counter: reg.Counter,
			DeviceType: reg.DeviceType, BackedUp: reg.BackedUp, AAGUID: reg.AAGUID,
			Transports: transports, Format: reg.Format,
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
