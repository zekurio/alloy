package webauthn

import (
	"bytes"
	"encoding/json"
	"testing"
)

func cborSeeds(f *testing.F) {
	a := newAuthenticator(f, AlgES256)
	f.Add(a.authData(testCtx.RPID, true, nil))
	f.Add(a.authData(testCtx.RPID, true, cb(tmap{"credProtect", 2})))
	f.Add(a.authData(testCtx.RPID, false, nil))
	f.Add(cb(tmap{"fmt", "none", "attStmt", tmap{}, "authData", a.authData(testCtx.RPID, true, nil)}))
	f.Add(newAuthenticator(f, AlgRS256).coseKey())
	f.Add(newAuthenticator(f, AlgEdDSA).coseKey())
	f.Add(append(bytes.Clone(firefoxBadEdDSAKey), 0x21, 0x41, 0x00))
	f.Add([]byte{0x9b, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff})
	f.Add([]byte{0xf9, 0x7c, 0x00})
	f.Add([]byte{0x7a, 0xff, 0xff, 0xff, 0xff})
}

// FuzzCBOR checks the decoder and re-encoder never panic, and that
// re-encoding is stable: what the legacy parser produced decodes to the same
// bytes again (except text, whose header tiny-cbor got wrong for non-ASCII).
func FuzzCBOR(f *testing.F) {
	cborSeeds(f)
	f.Fuzz(func(t *testing.T, data []byte) {
		v, n, err := decodeCBORFirst(data)
		if err != nil {
			return
		}
		if n <= 0 || n > len(data) {
			t.Fatalf("consumed %d of %d", n, len(data))
		}
		encoded := encodeCBOR(v)
		if hasNonASCIIText(v) {
			return // tiny-cbor wrote non-ASCII text with a wrong header
		}
		again, _, err := decodeCBORFirst(encoded)
		if err != nil {
			t.Fatalf("re-encoding %x does not decode: %v", encoded, err)
		}
		if !bytes.Equal(encodeCBOR(again), encoded) {
			t.Fatalf("re-encoding is not stable: %x -> %x", encoded, encodeCBOR(again))
		}
	})
}

// FuzzAuthenticatorData checks the authenticator data parser and the
// signature path never panic on arbitrary bytes.
func FuzzAuthenticatorData(f *testing.F) {
	cborSeeds(f)
	f.Fuzz(func(t *testing.T, data []byte) {
		parsed, err := parseAuthenticatorData(data)
		if err != nil {
			return
		}
		if parsed.hasAttest {
			key, _, err := decodeCBORFirst(parsed.publicKey)
			if err == nil {
				_, _ = verifyCOSESignature(key, data, data, cborValue{})
				_, _ = verifyCOSESignature(key, data, data, cborValue{kind: cborNumber, num: AlgES256})
			}
		}
	})
}

// FuzzVerifyRegistration feeds arbitrary attestation objects through the
// whole registration verifier.
func FuzzVerifyRegistration(f *testing.F) {
	cborSeeds(f)
	clientJSON := clientDataJSON("webauthn.create", testChallenge, testCtx.Origin, nil)
	f.Fuzz(func(t *testing.T, attObj []byte) {
		body, _ := json.Marshal(map[string]any{
			"id": "AA", "rawId": "AA", "type": "public-key", "clientExtensionResults": map[string]any{},
			"response": map[string]any{
				"clientDataJSON":    encodeBase64URL(clientJSON),
				"attestationObject": encodeBase64URL(attObj),
			},
		})
		var resp RegistrationResponse
		if err := json.Unmarshal(body, &resp); err != nil {
			t.Fatal(err)
		}
		_, _ = VerifyRegistration(&resp, testChallenge, testCtx)
	})
}

func hasNonASCIIText(v cborValue) bool {
	if v.kind == cborText {
		for _, b := range v.raw {
			if b >= 0x80 {
				return true
			}
		}
		// A leading BOM was dropped, so the text is shorter than it was.
		return false
	}
	for _, item := range v.items {
		if hasNonASCIIText(item) {
			return true
		}
	}
	return false
}
