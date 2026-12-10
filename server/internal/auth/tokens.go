// Package auth owns accounts' credentials and sessions: the session store
// and its cookies, the middleware that authenticates requests, and the
// passkey, recovery, OAuth and first-run setup flows.
package auth

import (
	"crypto/rand"
	"crypto/sha256"
	"crypto/subtle"
	"encoding/base64"
)

// RandomToken returns n random bytes as unpadded base64url.
func RandomToken(n int) string {
	raw := make([]byte, n)
	rand.Read(raw) //nolint:errcheck // never fails on supported platforms
	return base64.RawURLEncoding.EncodeToString(raw)
}

// HashToken is the stored form of a bearer secret: the unpadded base64url
// SHA-256 of its text. Only the hash is ever written to the database.
func HashToken(token string) string {
	sum := sha256.Sum256([]byte(token))
	var out [43]byte // base64.RawURLEncoding.EncodedLen(sha256.Size)
	base64.RawURLEncoding.Encode(out[:], sum[:])
	return string(out[:])
}

// ConstantTimeEqual compares two secrets without leaking where they differ.
func ConstantTimeEqual(a, b string) bool {
	return subtle.ConstantTimeCompare([]byte(a), []byte(b)) == 1
}
