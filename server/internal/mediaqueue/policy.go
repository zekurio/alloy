package mediaqueue

import (
	"time"

	"github.com/zekurio/alloy/server/internal/media"
)

// action is what a claimed run does.
type action int

const (
	actionFull action = iota
	actionThumbnail
	actionSkip
	actionQuarantine
)

func (a action) String() string {
	switch a {
	case actionThumbnail:
		return "thumbnail"
	case actionSkip:
		return "skip"
	case actionQuarantine:
		return "quarantine"
	}
	return "full"
}

type policyInput struct {
	force                   bool
	status                  string
	facts                   *media.FingerprintFacts
	encodeFingerprint       *string
	encodeFailedFingerprint *string
	encodeFailedGeneration  *int
	hasSource               bool
	hasCut                  bool
	hasThumbnail            bool
	thumbnailFailed         bool
	settings                media.Settings
	retryFailuresGeneration int
}

// chooseAction decides between a full run, a thumbnail backfill, nothing
// (the committed media already matches the settings) and quarantine (the
// same encode already failed in this or a later retry generation).
func chooseAction(in policyInput) action {
	if in.force || in.status != "ready" || in.facts == nil {
		return actionFull
	}
	expected := media.EncodeFingerprint(in.settings, *in.facts)
	failedGeneration := 0
	if in.encodeFailedGeneration != nil {
		failedGeneration = *in.encodeFailedGeneration
	}
	if in.encodeFailedFingerprint != nil && *in.encodeFailedFingerprint == expected &&
		failedGeneration >= in.retryFailuresGeneration {
		return actionQuarantine
	}
	if in.encodeFingerprint == nil || *in.encodeFingerprint != expected {
		return actionFull
	}
	needsCut := in.facts.TrimStartMs != nil && in.facts.TrimEndMs != nil
	if in.hasCut != needsCut {
		return actionFull
	}
	if !in.hasThumbnail && !in.thumbnailFailed && in.hasSource {
		return actionThumbnail
	}
	return actionSkip
}

// MaxAttempts is how many runs a request gets before it fails for good. A
// run that dies without reporting (a crash, or a stall until its lease
// expires) still spends its attempt, so a clip that takes the server down
// cannot do so on every boot.
const MaxAttempts = 3

// retryDelay is the backoff after a failed attempt.
func retryDelay(attempt int) time.Duration {
	return 30 * time.Second * time.Duration(attempt)
}
