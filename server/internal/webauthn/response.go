package webauthn

import (
	"encoding/json"
	"math"
	"slices"

	"github.com/zekurio/alloy/server/internal/httpx"
)

// Transports are the authenticator transports a registration may report and
// a stored credential may list.
var Transports = []string{"ble", "cable", "hybrid", "internal", "nfc", "smart-card", "usb"}

var authenticatorAttachments = []string{"cross-platform", "platform"}

// RegistrationResponse is the `response` member of
// WebAuthnRegistrationVerifyRequest: a RegistrationResponseJSON.
//
// Decoding never fails on a wrong member type; Validate reports what the
// legacy request schema rejected, and the verifiers refuse an invalid
// response too.
type RegistrationResponse struct {
	ID                      string
	RawID                   string
	Type                    string
	AuthenticatorAttachment string // "" when absent
	ClientExtensionResults  map[string]json.RawMessage
	ClientDataJSON          string
	AttestationObject       string
	Transports              []string // nil when absent

	issues []fieldIssue
}

// AuthenticationResponse is the `response` member of
// WebAuthnAuthenticationVerifyRequest: an AuthenticationResponseJSON.
type AuthenticationResponse struct {
	ID                      string
	RawID                   string
	Type                    string
	AuthenticatorAttachment string
	ClientExtensionResults  map[string]json.RawMessage
	ClientDataJSON          string
	AuthenticatorData       string
	Signature               string
	UserHandle              string // "" when absent

	issues []fieldIssue
}

type fieldIssue struct{ path, message string }

// Validate records the problems the legacy request schema reported, under
// prefix (normally "response").
func (r *RegistrationResponse) Validate(v *httpx.Validator, prefix string) {
	report(v, prefix, r.checked())
}

// Validate records the problems the legacy request schema reported, under
// prefix (normally "response").
func (r *AuthenticationResponse) Validate(v *httpx.Validator, prefix string) {
	report(v, prefix, r.checked())
}

func report(v *httpx.Validator, prefix string, issues []fieldIssue) {
	for _, issue := range issues {
		path := prefix
		if issue.path != "" {
			path += "." + issue.path
		}
		v.Add(path, issue.message)
	}
}

// A zero value (member absent from the request) is missing.
var missingResponse = []fieldIssue{{"", "Required"}}

func (r *RegistrationResponse) checked() []fieldIssue {
	if r.issues == nil && r.ID == "" && r.RawID == "" && r.Type == "" && r.ClientDataJSON == "" {
		return missingResponse
	}
	return r.issues
}

func (r *AuthenticationResponse) checked() []fieldIssue {
	if r.issues == nil && r.ID == "" && r.RawID == "" && r.Type == "" && r.ClientDataJSON == "" {
		return missingResponse
	}
	return r.issues
}

// UnmarshalJSON reads the members by their exact names.
func (r *RegistrationResponse) UnmarshalJSON(data []byte) error {
	*r = RegistrationResponse{}
	d := newFields(data)
	r.ID = d.str("id", true)
	r.RawID = d.str("rawId", true)
	r.AuthenticatorAttachment = d.enum("authenticatorAttachment", false, authenticatorAttachments)
	r.ClientExtensionResults = d.record("clientExtensionResults")
	r.Type = d.enum("type", true, []string{"public-key"})
	inner := d.object("response")
	r.ClientDataJSON = inner.str("clientDataJSON", true)
	r.AttestationObject = inner.str("attestationObject", true)
	inner.str("authenticatorData", false)
	r.Transports = inner.enumArray("transports", Transports)
	inner.integer("publicKeyAlgorithm")
	inner.str("publicKey", false)
	r.issues = append(d.issues, inner.issues...)
	if r.issues == nil {
		r.issues = []fieldIssue{}
	}
	return nil
}

// UnmarshalJSON reads the members by their exact names.
func (r *AuthenticationResponse) UnmarshalJSON(data []byte) error {
	*r = AuthenticationResponse{}
	d := newFields(data)
	r.ID = d.str("id", true)
	r.RawID = d.str("rawId", true)
	r.AuthenticatorAttachment = d.enum("authenticatorAttachment", false, authenticatorAttachments)
	r.ClientExtensionResults = d.record("clientExtensionResults")
	r.Type = d.enum("type", true, []string{"public-key"})
	inner := d.object("response")
	r.ClientDataJSON = inner.str("clientDataJSON", true)
	r.AuthenticatorData = inner.str("authenticatorData", true)
	r.Signature = inner.str("signature", true)
	r.UserHandle = inner.str("userHandle", false)
	r.issues = append(d.issues, inner.issues...)
	if r.issues == nil {
		r.issues = []fieldIssue{}
	}
	return nil
}

// fields reads typed members out of one JSON object, collecting issues.
type fields struct {
	prefix  string
	members map[string]json.RawMessage
	issues  []fieldIssue
}

func newFields(data []byte) *fields {
	f := &fields{}
	if json.Unmarshal(data, &f.members) != nil || f.members == nil {
		f.issues = append(f.issues, fieldIssue{"", "Expected object"})
	}
	return f
}

func (f *fields) add(name, message string) {
	f.issues = append(f.issues, fieldIssue{f.prefix + name, message})
}

func (f *fields) raw(name string, required bool) (json.RawMessage, bool) {
	if f.members == nil {
		return nil, false
	}
	raw, ok := f.members[name]
	if !ok {
		if required {
			f.add(name, "Required")
		}
		return nil, false
	}
	return raw, true
}

func (f *fields) str(name string, required bool) string {
	raw, ok := f.raw(name, required)
	if !ok {
		return ""
	}
	s, ok := jsonString(raw)
	if !ok {
		f.add(name, "Expected string")
	}
	return s
}

func (f *fields) enum(name string, required bool, allowed []string) string {
	raw, ok := f.raw(name, required)
	if !ok {
		return ""
	}
	s, ok := jsonString(raw)
	if !ok || !slices.Contains(allowed, s) {
		f.add(name, "Invalid enum value")
		return ""
	}
	return s
}

func (f *fields) record(name string) map[string]json.RawMessage {
	raw, ok := f.raw(name, true)
	if !ok {
		return nil
	}
	var out map[string]json.RawMessage
	if json.Unmarshal(raw, &out) != nil || out == nil {
		f.add(name, "Expected object")
		return nil
	}
	return out
}

func (f *fields) object(name string) *fields {
	inner := &fields{prefix: f.prefix + name + "."}
	raw, ok := f.raw(name, true)
	if !ok {
		return inner
	}
	if json.Unmarshal(raw, &inner.members) != nil || inner.members == nil {
		f.add(name, "Expected object")
	}
	return inner
}

func (f *fields) enumArray(name string, allowed []string) []string {
	raw, ok := f.raw(name, false)
	if !ok {
		return nil
	}
	var items []json.RawMessage
	if json.Unmarshal(raw, &items) != nil || items == nil {
		f.add(name, "Expected array")
		return nil
	}
	out := make([]string, 0, len(items))
	for _, item := range items {
		s, ok := jsonString(item)
		if !ok || !slices.Contains(allowed, s) {
			f.add(name, "Invalid enum value")
			return nil
		}
		out = append(out, s)
	}
	return out
}

func (f *fields) integer(name string) {
	raw, ok := f.raw(name, false)
	if !ok {
		return
	}
	var n float64
	if len(raw) == 0 || raw[0] == '"' || json.Unmarshal(raw, &n) != nil || n != math.Trunc(n) {
		f.add(name, "Expected integer")
	}
}
