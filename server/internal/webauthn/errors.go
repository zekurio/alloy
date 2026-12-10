package webauthn

import (
	"errors"
	"fmt"
)

// Errors the auth flows map to the spec's error codes.
var (
	// ErrVerificationFailed matches every *VerificationError: the response
	// did not verify (passkey_verification_failed).
	ErrVerificationFailed = errors.New("passkey verification failed")
	// ErrChallengeExpired means no unexpired challenge matched: it expired,
	// was already used, or never existed (passkey_challenge_expired for the
	// passkey flows).
	ErrChallengeExpired = errors.New("challenge expired or already used")
	// ErrInvalidChallengePayload means a stored passkey challenge lacks the
	// fields this package wrote into it. Legacy: "Passkey challenge payload
	// is invalid." / "Passkey registration payload is invalid.".
	ErrInvalidChallengePayload = errors.New("passkey challenge payload is invalid")
)

// VerificationError is a failed registration or authentication. Reason is
// the message SimpleWebAuthn (or the legacy wrapper) gave for the same
// failure; the legacy server sent it to the client as the error message.
type VerificationError struct {
	Reason string
}

func (e *VerificationError) Error() string { return e.Reason }

// Is makes errors.Is(err, ErrVerificationFailed) true.
func (e *VerificationError) Is(target error) bool { return target == ErrVerificationFailed }

func verificationErrorf(format string, args ...any) error {
	return &VerificationError{Reason: fmt.Sprintf(format, args...)}
}
