package oidc

import (
	"crypto/rand"
	"crypto/sha256"
	"crypto/subtle"
	"encoding/base64"
	"encoding/json"
	"time"
)

// The state challenge kept across the redirect: an auth_challenge row with
// purpose ChallengePurpose whose identifier and challenge are the state and
// whose payload is a ChallengePayload. Storing and consuming the row, and
// the state cookie carrying the browser nonce, belong to the caller.
const (
	ChallengePurpose = "oauth-state"
	StateTTL         = 10 * time.Minute
)

// Mode is the flow an authorization request started.
type Mode string

const (
	ModeSignIn Mode = "sign-in"
	ModeLink   Mode = "link"
)

// ChallengePayload is the JSON payload stored with the state.
type ChallengePayload struct {
	BrowserNonce string `json:"browserNonce"`
	CallbackURL  string `json:"callbackURL"`
	CodeVerifier string `json:"codeVerifier,omitempty"`
	Mode         Mode   `json:"mode"`
	UserID       string `json:"userId,omitempty"`
	// Nonce is the OIDC nonce, when the caller sends one. The legacy flow
	// did not, so rows it wrote have none.
	Nonce string `json:"nonce,omitempty"`
}

// Flow failures with messages from the legacy flow, for the oauth_error
// parameter.
var (
	ErrStateMissing            = &Error{Stage: StageCallback, Message: "Missing OAuth state."}
	ErrStateExpired            = &Error{Stage: StageCallback, Message: "OAuth sign-in expired. Try again."}
	ErrBrowserMismatch         = &Error{Stage: StageCallback, Message: "OAuth sign-in did not start in this browser."}
	ErrInvalidChallengePayload = &Error{Stage: StageCallback, Message: "OAuth state payload is invalid."}
)

// ParseChallengePayload decodes and validates a stored payload: browserNonce
// and callbackURL strings, mode sign-in or link, and codeVerifier, userId and
// nonce strings when present.
func ParseChallengePayload(raw []byte) (ChallengePayload, error) {
	var fields map[string]json.RawMessage
	if err := json.Unmarshal(raw, &fields); err != nil || fields == nil {
		return ChallengePayload{}, ErrInvalidChallengePayload
	}
	str := func(name string, required bool) (string, bool) {
		value, ok := fields[name]
		if !ok {
			return "", !required
		}
		var s string
		if string(value) == "null" || json.Unmarshal(value, &s) != nil {
			return "", false
		}
		return s, true
	}
	var p ChallengePayload
	var ok [6]bool
	p.BrowserNonce, ok[0] = str("browserNonce", true)
	p.CallbackURL, ok[1] = str("callbackURL", true)
	p.CodeVerifier, ok[2] = str("codeVerifier", false)
	var mode string
	mode, ok[3] = str("mode", true)
	p.Mode = Mode(mode)
	p.UserID, ok[4] = str("userId", false)
	p.Nonce, ok[5] = str("nonce", false)
	for _, valid := range ok {
		if !valid {
			return ChallengePayload{}, ErrInvalidChallengePayload
		}
	}
	if p.Mode != ModeSignIn && p.Mode != ModeLink {
		return ChallengePayload{}, ErrInvalidChallengePayload
	}
	return p, nil
}

// BrowserNonceMatches reports whether the state cookie carries the nonce
// stored with the challenge. A missing cookie ("") never matches.
func BrowserNonceMatches(cookieNonce, storedNonce string) bool {
	return cookieNonce != "" && subtle.ConstantTimeCompare([]byte(cookieNonce), []byte(storedNonce)) == 1
}

// RandomValue returns 32 random bytes as unpadded base64url, the form of
// states, nonces, browser nonces and PKCE verifiers.
func RandomValue() string {
	raw := make([]byte, 32)
	rand.Read(raw) //nolint:errcheck // never fails on supported platforms
	return base64.RawURLEncoding.EncodeToString(raw)
}

// CodeChallenge is the S256 PKCE challenge for a verifier.
func CodeChallenge(verifier string) string {
	sum := sha256.Sum256([]byte(verifier))
	return base64.RawURLEncoding.EncodeToString(sum[:])
}
