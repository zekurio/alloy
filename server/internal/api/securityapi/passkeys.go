package securityapi

import (
	"encoding/json"
	"errors"
	"fmt"
	"net/http"
	"strings"

	"github.com/zekurio/alloy/server/internal/auth"
	"github.com/zekurio/alloy/server/internal/httpx"
	"github.com/zekurio/alloy/server/internal/identity"
	"github.com/zekurio/alloy/server/internal/webauthn"
)

// registrationOptions is the WebAuthnRegistrationOptions schema.
type registrationOptions struct {
	ChallengeID string                        `json:"challengeId"`
	Options     *webauthn.RegistrationOptions `json:"options"`
}

func (a *API) listPasskeys(w http.ResponseWriter, r *http.Request) error {
	passkeys, err := a.identity.ListPasskeys(r.Context(), auth.ViewerID(r.Context()))
	if err != nil {
		return err
	}
	return httpx.OK(w, httpx.NewItems(passkeys))
}

// startPasskeyRegistration does not check whether passkeys are enabled, as
// the legacy route did not: a user may keep their passkeys current while
// passkey sign-in is off.
func (a *API) startPasskeyRegistration(w http.ResponseWriter, r *http.Request) error {
	ctx := r.Context()
	viewer := &auth.Viewer(ctx).User
	ceremony, err := webauthn.ChallengeContext(a.publicServerURL, r.Header.Get("Origin"), a.trustedOrigins)
	if err != nil {
		return startFailed(err)
	}
	stored, err := a.identity.PasskeyCredentials(ctx, viewer.ID)
	if err != nil {
		return err
	}
	existing := make([]webauthn.ExistingCredential, len(stored))
	for i := range stored {
		existing[i] = webauthn.ExistingCredential{ID: stored[i].CredentialID}
		if len(stored[i].Transports) > 0 {
			joined := strings.Join(stored[i].Transports, ",")
			existing[i].Transports = &joined
		}
	}
	options, err := webauthn.NewRegistrationOptions(ceremony,
		webauthn.User{ID: viewer.ID, Username: viewer.Username}, existing)
	if err != nil {
		return startFailed(err)
	}
	// A payload with only the user id marks the add-a-passkey flow: sign-up
	// payloads carry a username, passkey links a link id and recovery a
	// recovery hash, and each flow refuses the others' challenges.
	userID := viewer.ID
	id, err := a.challenges.Insert(ctx, a.pool, webauthn.NewChallengeRow{
		Purpose:    webauthn.PurposeRegistration,
		Identifier: viewer.ID,
		Challenge:  options.Challenge,
		Payload:    webauthn.RegistrationPayload{UserID: &userID, Context: ceremony},
		// Tied to the account, so deleting it removes the challenge.
		UserID: viewer.ID,
		TTL:    webauthn.RegistrationTTL,
	})
	if err != nil {
		return err
	}
	return httpx.OK(w, registrationOptions{ChallengeID: id, Options: options})
}

// startFailed is the legacy 400 for options that could not be built: a
// public server URL that is not a URL, or a stored credential id that is not
// base64url.
func startFailed(err error) error {
	return httpx.BadRequest("Could not start passkey registration.").WithCause(err)
}

// createPasskeyRequest is the CreateMyPasskeyRequest schema. challengeId and
// name are decoded by hand so every problem is reported at once.
type createPasskeyRequest struct {
	ChallengeID json.RawMessage               `json:"challengeId"`
	Response    webauthn.RegistrationResponse `json:"response"`
	Name        json.RawMessage               `json:"name"`
}

func (a *API) createPasskey(w http.ResponseWriter, r *http.Request) error {
	ctx := r.Context()
	userID := auth.ViewerID(ctx)

	var body createPasskeyRequest
	if err := httpx.DecodeJSON(r, &body); err != nil {
		return err
	}
	v := httpx.NewValidator("request body")
	challengeID := uuidField(v, "challengeId", body.ChallengeID)
	body.Response.Validate(v, "response")
	name := passkeyName(v, body.Name, false)
	if err := v.Err(); err != nil {
		return err
	}

	// The challenge is used up before anything else is checked, so any
	// failure from here on means starting over.
	challenge, err := a.challenges.Consume(ctx, a.pool, webauthn.ChallengeMatch{
		Purpose: webauthn.PurposeRegistration,
		ID:      challengeID,
	})
	if errors.Is(err, webauthn.ErrChallengeExpired) {
		return httpx.BadRequest("Passkey registration expired. Try again.").WithCode("passkey_challenge_expired")
	}
	if err != nil {
		return err
	}
	ceremony, err := webauthn.ParseContext(challenge.Payload)
	if err != nil {
		return httpx.BadRequest("Passkey challenge payload is invalid.").WithCause(err)
	}
	registration, err := webauthn.VerifyRegistration(&body.Response, challenge.Challenge, ceremony)
	if err != nil {
		var failed *webauthn.VerificationError
		if errors.As(err, &failed) {
			return httpx.BadRequest(failed.Reason).WithCode("passkey_verification_failed")
		}
		return err
	}
	payload, err := webauthn.ParseRegistrationPayload(challenge.Payload)
	if err != nil {
		return httpx.BadRequest("Passkey registration payload is invalid.").WithCause(err)
	}
	// Link and recovery registrations finish where their secrets are used
	// up, and sign-up creates an account; only this account's own
	// add-a-passkey challenge is accepted here.
	if payload.UserID == nil || *payload.UserID != userID ||
		payload.LinkID != nil || payload.RecoveryHash != nil || payload.Username != nil {
		return httpx.BadRequest("Invalid passkey registration request.").WithCode("invalid_passkey_registration")
	}

	created, err := a.identity.AddPasskey(ctx, userID, identity.PasskeyCredential{
		// The id from the authenticator data, as the legacy server stored
		// it, not the `id` the client posted.
		CredentialID: registration.CredentialID,
		PublicKey:    registration.PublicKey,
		Counter:      int64(registration.Counter),
		DeviceType:   registration.DeviceType,
		BackedUp:     registration.BackedUp,
		Transports:   registration.Transports,
		AAGUID:       registration.AAGUID,
	}, name)
	if err != nil {
		return err
	}
	return httpx.Created(w, created)
}

// updatePasskeyRequest is the UpdateMyPasskeyRequest schema.
type updatePasskeyRequest struct {
	Name json.RawMessage `json:"name"`
}

func (a *API) updatePasskey(w http.ResponseWriter, r *http.Request) error {
	passkeyID, err := httpx.PathUUID(r, "passkeyId")
	if err != nil {
		return err
	}
	var body updatePasskeyRequest
	if err := httpx.DecodeJSON(r, &body); err != nil {
		return err
	}
	v := httpx.NewValidator("request body")
	name := passkeyName(v, body.Name, true)
	if err := v.Err(); err != nil {
		return err
	}
	updated, err := a.identity.RenamePasskey(r.Context(), auth.ViewerID(r.Context()), passkeyID, name)
	if err != nil {
		return err
	}
	return httpx.OK(w, updated)
}

func (a *API) deletePasskey(w http.ResponseWriter, r *http.Request) error {
	passkeyID, err := httpx.PathUUID(r, "passkeyId")
	if err != nil {
		return err
	}
	if err := a.identity.DeletePasskey(r.Context(), auth.ViewerID(r.Context()), passkeyID); err != nil {
		return err
	}
	return httpx.NoContent(w)
}

// uuidField reads a required uuid string member, lowercased.
func uuidField(v *httpx.Validator, path string, raw json.RawMessage) string {
	if raw == nil {
		v.Add(path, "Required")
		return ""
	}
	var s string
	if string(raw) == "null" || json.Unmarshal(raw, &s) != nil {
		v.Add(path, "Expected string")
		return ""
	}
	if !v.Check(httpx.IsUUID(s), path, "Expected a UUID") {
		return ""
	}
	return strings.ToLower(s)
}

// passkeyName reads a passkey name member: a string or null, absent only
// when not required. It returns the name as identity.NormalizePasskeyName
// leaves it: trimmed, nil when blank, null or absent.
func passkeyName(v *httpx.Validator, raw json.RawMessage, required bool) *string {
	if raw == nil {
		if required {
			v.Add("name", "Required")
		}
		return nil
	}
	var value *string
	if json.Unmarshal(raw, &value) != nil {
		v.Add("name", "Expected string")
		return nil
	}
	name, err := identity.NormalizePasskeyName(value)
	if err != nil {
		v.Add("name", fmt.Sprintf("Must be at most %d characters", identity.PasskeyNameMaxLength))
		return nil
	}
	return name
}
