package config

import (
	"encoding/json"
	"errors"
	"fmt"
	"net/url"
	"regexp"
	"strconv"
	"strings"
	"unicode/utf8"

	"github.com/zekurio/alloy/server/internal/httpx"
)

// issues collects validation problems with dotted paths.
type issues []httpx.Issue

func (is *issues) add(path, message string) {
	*is = append(*is, httpx.Issue{Path: path, Message: message})
}

func (is *issues) check(ok bool, path, message string) {
	if !ok {
		is.add(path, message)
	}
}

// sectionValue is implemented by the section structs. normalize trims and
// applies fallbacks, and validate reports what is still wrong.
type sectionValue[T any] interface {
	*T
	normalize()
	validate(*issues)
}

// resolve lays saved overrides over a section's defaults and validates the
// result.
func resolve[T any, P sectionValue[T]](defaults T, overrides tree) (T, issues) {
	var zero T
	merged := mergeTree(toTree(defaults), overrides)
	var out T
	if err := json.Unmarshal(marshalJSON(merged), &out); err != nil {
		var is issues
		is.add(jsonErrorPath(err), "Invalid value: "+err.Error())
		return zero, is
	}
	return check[T, P](out)
}

// check normalizes and validates a section value.
func check[T any, P sectionValue[T]](value T) (T, issues) {
	var is issues
	P(&value).normalize()
	P(&value).validate(&is)
	return value, is
}

func jsonErrorPath(err error) string {
	var typeErr *json.UnmarshalTypeError
	if errors.As(err, &typeErr) {
		return typeErr.Field
	}
	return ""
}

func (a *Auth) normalize()          {}
func (a *Auth) validate(is *issues) {}

func (o *OIDC) normalize() {
	o.DisplayName = strings.TrimSpace(o.DisplayName)
	o.ClientID = strings.TrimSpace(o.ClientID)
	for i, scope := range o.Scopes {
		o.Scopes[i] = strings.TrimSpace(scope)
	}
	if o.AuthParams == nil {
		o.AuthParams = map[string]string{}
	}
	o.UIDClaim = strings.TrimSpace(o.UIDClaim)
	o.UsernameClaim = strings.TrimSpace(o.UsernameClaim)
	o.AvatarClaim = strings.TrimSpace(o.AvatarClaim)
	o.QuotaClaim = strings.TrimSpace(o.QuotaClaim)
	o.RoleClaim = strings.TrimSpace(o.RoleClaim)
}

func (o *OIDC) validate(is *issues) {
	checkLength(is, "displayName", o.DisplayName, 1, 64)
	for _, field := range []struct{ path, value string }{
		{"issuerUrl", o.IssuerURL},
		{"authorizationUrl", o.AuthorizationURL},
		{"tokenUrl", o.TokenURL},
		{"userInfoUrl", o.UserInfoURL},
	} {
		if field.value != "" {
			is.check(isURI(field.value), field.path, "Expected a URL")
		}
	}
	is.check(len(o.Scopes) >= 1 && len(o.Scopes) <= 32, "scopes", "Expected 1 to 32 scopes")
	for i, scope := range o.Scopes {
		is.check(scope != "", "scopes."+strconv.Itoa(i), "Expected a non-empty scope")
	}
	is.check(o.TokenAuthMethod == TokenAuthClientSecretPost || o.TokenAuthMethod == TokenAuthClientSecretBasic,
		"tokenAuthMethod", "Expected one of: client_secret_post, client_secret_basic")
	checkLength(is, "uidClaim", o.UIDClaim, 1, 128)
	checkLength(is, "usernameClaim", o.UsernameClaim, 1, 128)
	checkLength(is, "avatarClaim", o.AvatarClaim, 1, 128)
	checkLength(is, "quotaClaim", o.QuotaClaim, 1, 128)
	checkLength(is, "roleClaim", o.RoleClaim, 1, 128)

	// A disabled provider may be half filled in; it only has to be complete
	// once sign-in can reach it.
	if !o.Enabled {
		return
	}
	is.check(o.ClientID != "", "clientId", "Enter a client ID before enabling sign-in.")
	hasEndpoints := o.IssuerURL != "" ||
		(o.AuthorizationURL != "" && o.TokenURL != "" && (o.UserInfoURL != "" || !o.FetchUserInfo))
	is.check(hasEndpoints, "issuerUrl",
		"Provide an issuer URL, or an authorization URL and token URL plus a user info URL unless fetching user info is off.")
}

var hexColorPattern = regexp.MustCompile(`^#[0-9a-f]{6}$`)

func (a *Appearance) normalize() {}

func (a *Appearance) validate(is *issues) {
	s := a.LoginSplash
	is.check(s.BlurPx >= 0 && s.BlurPx <= 48, "loginSplash.blurPx", "Must be between 0 and 48")
	is.check(s.DarkenOpacity >= 0 && s.DarkenOpacity <= 1, "loginSplash.darkenOpacity", "Must be between 0 and 1")
	for _, accent := range []struct {
		path  string
		value *string
	}{{"accentColors.light", a.AccentColors.Light}, {"accentColors.dark", a.AccentColors.Dark}} {
		if accent.value != nil {
			is.check(hexColorPattern.MatchString(*accent.value), accent.path, "Expected a lowercase #rrggbb color")
		}
	}
}

func (t *Transcoding) normalize() {
	// A blank or missing device falls back to the default render node instead
	// of failing, so a bad stored value cannot break startup.
	t.VAAPIDevice = strings.TrimSpace(t.VAAPIDevice)
	if t.VAAPIDevice == "" {
		t.VAAPIDevice = DefaultVAAPIDevice
	}
}

func isCodec(codec string) bool {
	return codec == CodecH264 || codec == CodecHEVC || codec == CodecAV1
}

func isHWAccel(accel string) bool {
	switch accel {
	case HWAccelNone, HWAccelNVENC, HWAccelQSV, HWAccelVAAPI, HWAccelVideoToolbox:
		return true
	}
	return false
}

func (t *Transcoding) validate(is *issues) {
	is.check(isCodec(t.VideoCodec), "videoCodec", "Expected one of: h264, hevc, av1")
	is.check(isHWAccel(t.HardwareAcceleration), "hardwareAcceleration",
		"Expected one of: none, nvenc, qsv, vaapi, videotoolbox")
	checkRange(is, "quality", int64(t.Quality), 10, 51)
	checkRange(is, "audioBitrateKbps", int64(t.AudioBitrateKbps), 64, 320)
	if len(t.Tiers) < 1 || len(t.Tiers) > 6 {
		is.add("tiers", "Expected 1 to 6 tiers")
	}
	for i, tier := range t.Tiers {
		path := "tiers." + strconv.Itoa(i)
		checkRange(is, path+".height", int64(tier.Height), 144, 4320)
		is.check(tier.Height%2 == 0, path+".height", "Must be a multiple of 2")
		checkRange(is, path+".maxFps", int64(tier.MaxFps), 1, 240)
		checkRange(is, path+".maxrateKbps", int64(tier.MaxrateKbps), 100, 100000)
		if tier.Codec != "" {
			is.check(isCodec(tier.Codec), path+".codec", "Expected one of: h264, hevc, av1")
		}
	}
	seen := make(map[string]bool, len(t.Tiers))
	ogCount := 0
	for _, tier := range t.Tiers {
		codec := tier.Codec
		if codec == "" {
			codec = "default"
		}
		seen[fmt.Sprintf("%d:%d:%s", tier.Height, tier.MaxFps, codec)] = true
		if tier.IsOG() {
			ogCount++
		}
	}
	is.check(len(seen) == len(t.Tiers), "tiers", "tiers must differ in height, max FPS, or codec")
	is.check(ogCount <= 1, "tiers", "only one tier can be the link preview tier")
}

func (u *UploadLimits) normalize() {}

func (u *UploadLimits) validate(is *issues) {
	checkRange(is, "screenshotMaxBytes", u.ScreenshotMaxBytes, 1, UploadMaxBytes)
	checkRange(is, "screenshotMaxPixels", u.ScreenshotMaxPixels, 1, UploadMaxPixels)
	checkRange(is, "avatarMaxBytes", u.AvatarMaxBytes, 1, UploadMaxBytes)
	checkRange(is, "bannerMaxBytes", u.BannerMaxBytes, 1, UploadMaxBytes)
	checkRange(is, "gameAssetMaxBytes", u.GameAssetMaxBytes, 1, UploadMaxBytes)
}

func (l *Limits) normalize() {}

func (l *Limits) validate(is *issues) {
	if l.DefaultStorageQuotaBytes != nil {
		checkRange(is, "defaultStorageQuotaBytes", *l.DefaultStorageQuotaBytes, 1, maxSafeInteger)
	}
	checkRange(is, "uploadTtlSec", int64(l.UploadTTLSec), UploadTTLMinSec, UploadTTLMaxSec)
}

// Bounds on the game identification settings. The model pattern is the one
// GameIdentificationConfig.model has in the spec.
const (
	classifierURLMaxLength   = 2048
	classifierModelMaxLength = 200
)

var classifierModelPattern = regexp.MustCompile(
	`^[A-Za-z0-9][A-Za-z0-9._-]{0,95}(/[A-Za-z0-9][A-Za-z0-9._-]{0,95})?(@[A-Za-z0-9][A-Za-z0-9._-]{0,63})?$`)

func (g *GameIdentification) normalize() {
	g.Model = strings.TrimSpace(g.Model)
	if g.URL == nil {
		return
	}
	// A blank URL is no URL. The pointer is replaced, never written through:
	// the value may share it with a published snapshot.
	trimmed := strings.TrimSpace(*g.URL)
	if trimmed == "" {
		g.URL = nil
		return
	}
	trimmed = strings.TrimRight(trimmed, "/")
	g.URL = &trimmed
}

func (g *GameIdentification) validate(is *issues) {
	if g.URL != nil {
		switch {
		case len(*g.URL) > classifierURLMaxLength:
			is.add("url", "Must be at most "+strconv.Itoa(classifierURLMaxLength)+" characters")
		case !isServiceURL(*g.URL):
			is.add("url", "Expected an absolute http or https URL without userinfo, query or fragment")
		}
	}
	switch {
	case g.Model == "":
		is.add("model", "Must not be empty")
	case len(g.Model) > classifierModelMaxLength:
		is.add("model", "Must be at most "+strconv.Itoa(classifierModelMaxLength)+" characters")
	case !classifierModelPattern.MatchString(g.Model):
		is.add("model", `Expected a Hugging Face repository ("owner/name", optionally "@revision") or a model name without "/"`)
	}
}

// isServiceURL accepts the base URL of an HTTP service the server calls: an
// absolute http or https URL with a host and no userinfo, query or fragment.
func isServiceURL(raw string) bool {
	if strings.ContainsAny(raw, " \t\r\n?#") {
		return false
	}
	u, err := url.Parse(raw)
	return err == nil && (u.Scheme == "http" || u.Scheme == "https") && u.Hostname() != "" && u.User == nil
}

func checkRange(is *issues, path string, value, low, high int64) {
	is.check(value >= low && value <= high, path,
		"Must be between "+strconv.FormatInt(low, 10)+" and "+strconv.FormatInt(high, 10))
}

func checkLength(is *issues, path, value string, low, high int) {
	n := utf8.RuneCountInString(value)
	switch {
	case n < low && low == 1:
		is.add(path, "Must not be empty")
	case n < low || n > high:
		is.add(path, "Must be "+strconv.Itoa(low)+" to "+strconv.Itoa(high)+" characters")
	}
}

// isURI accepts an absolute URI: a scheme, then no whitespace.
func isURI(raw string) bool {
	if strings.ContainsAny(raw, " \t\r\n") {
		return false
	}
	u, err := url.Parse(raw)
	return err == nil && u.Scheme != "" && (u.Host != "" || u.Opaque != "" || u.Path != "")
}
