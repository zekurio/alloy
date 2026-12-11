package config

import (
	"bytes"
	"encoding/json"
	"errors"
	"fmt"
	"math"
	"os"
	"regexp"
	"strconv"
	"strings"

	"github.com/zekurio/alloy/server/internal/env"
)

// envSetting is one ALLOY_* variable and the section field it sets.
type envSetting struct {
	name    string
	section Section
	path    []string
	apply   func(v *Values, raw string) error
}

func setting(name string, section Section, path string, apply func(v *Values, raw string) error) envSetting {
	return envSetting{name: name, section: section, path: strings.Split(path, "."), apply: apply}
}

var envSettings = []envSetting{
	setting("ALLOY_OPEN_REGISTRATIONS", SectionAuth, "openRegistrations", boolean(func(v *Values) *bool { return &v.Auth.OpenRegistrations })),
	setting("ALLOY_PASSKEY_ENABLED", SectionAuth, "passkeyEnabled", boolean(func(v *Values) *bool { return &v.Auth.PasskeyEnabled })),
	setting("ALLOY_REQUIRE_AUTH_TO_BROWSE", SectionAuth, "requireAuthToBrowse", boolean(func(v *Values) *bool { return &v.Auth.RequireAuthToBrowse })),

	setting("ALLOY_OIDC_ENABLED", SectionOIDC, "enabled", boolean(func(v *Values) *bool { return &v.OIDC.Enabled })),
	setting("ALLOY_OIDC_DISPLAY_NAME", SectionOIDC, "displayName", text(func(v *Values) *string { return &v.OIDC.DisplayName })),
	setting("ALLOY_OIDC_CLIENT_ID", SectionOIDC, "clientId", text(func(v *Values) *string { return &v.OIDC.ClientID })),
	setting("ALLOY_OIDC_ISSUER_URL", SectionOIDC, "issuerUrl", text(func(v *Values) *string { return &v.OIDC.IssuerURL })),
	setting("ALLOY_OIDC_AUTHORIZATION_URL", SectionOIDC, "authorizationUrl", text(func(v *Values) *string { return &v.OIDC.AuthorizationURL })),
	setting("ALLOY_OIDC_TOKEN_URL", SectionOIDC, "tokenUrl", text(func(v *Values) *string { return &v.OIDC.TokenURL })),
	setting("ALLOY_OIDC_USERINFO_URL", SectionOIDC, "userInfoUrl", text(func(v *Values) *string { return &v.OIDC.UserInfoURL })),
	setting("ALLOY_OIDC_SCOPES", SectionOIDC, "scopes", func(v *Values, raw string) error {
		v.OIDC.Scopes = splitScopes(raw)
		return nil
	}),
	setting("ALLOY_OIDC_ALLOW_SIGN_UP", SectionOIDC, "allowSignUp", boolean(func(v *Values) *bool { return &v.OIDC.AllowSignUp })),
	setting("ALLOY_OIDC_MANAGE_USERNAMES", SectionOIDC, "manageUsernames", boolean(func(v *Values) *bool { return &v.OIDC.ManageUsernames })),
	setting("ALLOY_OIDC_PKCE", SectionOIDC, "pkce", boolean(func(v *Values) *bool { return &v.OIDC.PKCE })),
	setting("ALLOY_OIDC_TOKEN_AUTH_METHOD", SectionOIDC, "tokenAuthMethod", text(func(v *Values) *string { return &v.OIDC.TokenAuthMethod })),
	setting("ALLOY_OIDC_FETCH_USERINFO", SectionOIDC, "fetchUserInfo", boolean(func(v *Values) *bool { return &v.OIDC.FetchUserInfo })),
	setting("ALLOY_OIDC_AUTH_PARAMS", SectionOIDC, "authParams", func(v *Values, raw string) error {
		params, err := stringRecord(raw)
		v.OIDC.AuthParams = params
		return err
	}),
	setting("ALLOY_OIDC_UID_CLAIM", SectionOIDC, "uidClaim", text(func(v *Values) *string { return &v.OIDC.UIDClaim })),
	setting("ALLOY_OIDC_USERNAME_CLAIM", SectionOIDC, "usernameClaim", text(func(v *Values) *string { return &v.OIDC.UsernameClaim })),
	setting("ALLOY_OIDC_AVATAR_CLAIM", SectionOIDC, "avatarClaim", text(func(v *Values) *string { return &v.OIDC.AvatarClaim })),
	setting("ALLOY_OIDC_QUOTA_CLAIM", SectionOIDC, "quotaClaim", text(func(v *Values) *string { return &v.OIDC.QuotaClaim })),
	setting("ALLOY_OIDC_ROLE_CLAIM", SectionOIDC, "roleClaim", text(func(v *Values) *string { return &v.OIDC.RoleClaim })),

	setting("ALLOY_ACCENT_COLOR_LIGHT", SectionAppearance, "accentColors.light", hexColor(func(v *Values) **string { return &v.Appearance.AccentColors.Light })),
	setting("ALLOY_ACCENT_COLOR_DARK", SectionAppearance, "accentColors.dark", hexColor(func(v *Values) **string { return &v.Appearance.AccentColors.Dark })),
	setting("ALLOY_LOGIN_SPLASH_ENABLED", SectionAppearance, "loginSplash.enabled", boolean(func(v *Values) *bool { return &v.Appearance.LoginSplash.Enabled })),
	setting("ALLOY_LOGIN_SPLASH_BLUR_PX", SectionAppearance, "loginSplash.blurPx", decimal(func(v *Values) *float64 { return &v.Appearance.LoginSplash.BlurPx })),
	setting("ALLOY_LOGIN_SPLASH_DARKEN_OPACITY", SectionAppearance, "loginSplash.darkenOpacity", decimal(func(v *Values) *float64 { return &v.Appearance.LoginSplash.DarkenOpacity })),

	setting("ALLOY_TRANSCODE_VIDEO_CODEC", SectionTranscoding, "videoCodec", text(func(v *Values) *string { return &v.Transcoding.VideoCodec })),
	setting("ALLOY_TRANSCODE_HARDWARE_ACCELERATION", SectionTranscoding, "hardwareAcceleration", text(func(v *Values) *string { return &v.Transcoding.HardwareAcceleration })),
	setting("ALLOY_TRANSCODE_VAAPI_DEVICE", SectionTranscoding, "vaapiDevice", text(func(v *Values) *string { return &v.Transcoding.VAAPIDevice })),
	setting("ALLOY_TRANSCODE_QUALITY", SectionTranscoding, "quality", integer(func(v *Values) *int { return &v.Transcoding.Quality })),
	setting("ALLOY_TRANSCODE_AUDIO_BITRATE_KBPS", SectionTranscoding, "audioBitrateKbps", integer(func(v *Values) *int { return &v.Transcoding.AudioBitrateKbps })),
	setting("ALLOY_TRANSCODE_TIERS", SectionTranscoding, "tiers", func(v *Values, raw string) error {
		var tiers []RenditionTier
		if err := json.Unmarshal([]byte(raw), &tiers); err != nil {
			return fmt.Errorf("Expected a JSON array of tiers: %v", err)
		}
		v.Transcoding.Tiers = tiers
		return nil
	}),

	setting("ALLOY_UPLOAD_SCREENSHOT_MAX_BYTES", SectionUploadLimits, "screenshotMaxBytes", integer(func(v *Values) *int64 { return &v.UploadLimits.ScreenshotMaxBytes })),
	setting("ALLOY_UPLOAD_SCREENSHOT_MAX_PIXELS", SectionUploadLimits, "screenshotMaxPixels", integer(func(v *Values) *int64 { return &v.UploadLimits.ScreenshotMaxPixels })),
	setting("ALLOY_UPLOAD_AVATAR_MAX_BYTES", SectionUploadLimits, "avatarMaxBytes", integer(func(v *Values) *int64 { return &v.UploadLimits.AvatarMaxBytes })),
	setting("ALLOY_UPLOAD_BANNER_MAX_BYTES", SectionUploadLimits, "bannerMaxBytes", integer(func(v *Values) *int64 { return &v.UploadLimits.BannerMaxBytes })),
	setting("ALLOY_UPLOAD_GAME_ASSET_MAX_BYTES", SectionUploadLimits, "gameAssetMaxBytes", integer(func(v *Values) *int64 { return &v.UploadLimits.GameAssetMaxBytes })),

	setting("ALLOY_DEFAULT_STORAGE_QUOTA_BYTES", SectionLimits, "defaultStorageQuotaBytes", func(v *Values, raw string) error {
		var quota int64
		if err := integer(func(*Values) *int64 { return &quota })(v, raw); err != nil {
			return err
		}
		v.Limits.DefaultStorageQuotaBytes = &quota
		return nil
	}),
	setting("ALLOY_UPLOAD_TTL_SEC", SectionLimits, "uploadTtlSec", integer(func(v *Values) *int { return &v.Limits.UploadTTLSec })),

	setting("ALLOY_ML_URL", SectionGameIdentification, "url", func(v *Values, raw string) error {
		v.GameIdentification.URL = &raw
		return nil
	}),
	setting("ALLOY_ML_MODEL", SectionGameIdentification, "model", text(func(v *Values) *string { return &v.GameIdentification.Model })),
}

func boolean(field func(*Values) *bool) func(*Values, string) error {
	return func(v *Values, raw string) error {
		value, ok := env.ParseBool(raw)
		if !ok {
			return errors.New("Expected true or false")
		}
		*field(v) = value
		return nil
	}
}

func text(field func(*Values) *string) func(*Values, string) error {
	return func(v *Values, raw string) error {
		*field(v) = raw
		return nil
	}
}

var wholeNumber = regexp.MustCompile(`^-?\d+$`)

func integer[T int | int64](field func(*Values) *T) func(*Values, string) error {
	return func(v *Values, raw string) error {
		if !wholeNumber.MatchString(raw) {
			return errors.New("Expected a whole number")
		}
		value, err := strconv.ParseInt(raw, 10, 64)
		if err != nil || int64(T(value)) != value {
			return errors.New("Expected a whole number in range")
		}
		*field(v) = T(value)
		return nil
	}
}

func decimal(field func(*Values) *float64) func(*Values, string) error {
	return func(v *Values, raw string) error {
		value, err := strconv.ParseFloat(raw, 64)
		if err != nil || math.IsNaN(value) || math.IsInf(value, 0) {
			return errors.New("Expected a number")
		}
		*field(v) = value
		return nil
	}
}

// hexColor accepts a color with or without the leading # in any case and
// stores it lowercase; the section rules then check the #rrggbb shape.
func hexColor(field func(*Values) **string) func(*Values, string) error {
	return func(v *Values, raw string) error {
		value := strings.ToLower(raw)
		if !strings.HasPrefix(value, "#") {
			value = "#" + value
		}
		*field(v) = &value
		return nil
	}
}

func splitScopes(raw string) []string {
	return strings.FieldsFunc(raw, func(r rune) bool {
		return r == ',' || r == ' ' || r == '\t' || r == '\n' || r == '\r' || r == '\f' || r == '\v'
	})
}

// stringRecord reads a JSON object whose values are strings, numbers or
// booleans, as strings.
func stringRecord(raw string) (map[string]string, error) {
	parsed, err := decodeTree([]byte(raw))
	if err != nil {
		return nil, fmt.Errorf("Expected JSON: %v", err)
	}
	obj, ok := parsed.(tree)
	if !ok {
		return nil, errors.New("Expected a JSON object")
	}
	out := make(map[string]string, len(obj))
	for key, value := range obj {
		switch value := value.(type) {
		case string:
			out[key] = value
		case bool:
			out[key] = strconv.FormatBool(value)
		case json.Number:
			// JavaScript's String(number): 1.0 is "1".
			if f, err := value.Float64(); err == nil {
				out[key] = strconv.FormatFloat(f, 'f', -1, 64)
			} else {
				out[key] = value.String()
			}
		default:
			return nil, fmt.Errorf("Expected a string, number, or boolean for %s", key)
		}
	}
	return out, nil
}

// envDefaults is what the environment contributes.
type envDefaults struct {
	values Values
	// set lists the variables that were set, per section, to report the ones
	// a saved value overrides.
	set map[Section][]envSetting
	// oidcClientSecret is ALLOY_OIDC_CLIENT_SECRET (or the file it names), or
	// "" when there is none.
	oidcClientSecret string
}

// parseEnv applies the ALLOY_* variables over the built-in values and
// validates each section. Every invalid variable is reported, and any one of
// them fails startup.
func parseEnv(e *env.Env) (envDefaults, error) {
	out := envDefaults{values: builtinValues(), set: map[Section][]envSetting{}}
	var problems []string
	failed := map[Section]bool{}
	for _, s := range envSettings {
		raw, ok := e.Lookup(s.name)
		if !ok {
			continue
		}
		if err := s.apply(&out.values, raw); err != nil {
			problems = append(problems, "Invalid "+s.name+": "+err.Error())
			failed[s.section] = true
			continue
		}
		out.set[s.section] = append(out.set[s.section], s)
	}

	for _, section := range Sections {
		if failed[section] {
			continue
		}
		var is issues
		switch section {
		case SectionAuth:
			out.values.Auth, is = check(out.values.Auth)
		case SectionOIDC:
			out.values.OIDC, is = check(out.values.OIDC)
		case SectionAppearance:
			out.values.Appearance, is = check(out.values.Appearance)
		case SectionTranscoding:
			out.values.Transcoding, is = check(out.values.Transcoding)
		case SectionUploadLimits:
			out.values.UploadLimits, is = check(out.values.UploadLimits)
		case SectionLimits:
			out.values.Limits, is = check(out.values.Limits)
		case SectionGameIdentification:
			out.values.GameIdentification, is = check(out.values.GameIdentification)
		}
		for _, issue := range is {
			problems = append(problems, "Invalid "+envLabel(out.set[section], issue.Path)+": "+issue.Message)
		}
	}

	secret, err := envSecret(e, "ALLOY_OIDC_CLIENT_SECRET")
	if err != nil {
		problems = append(problems, err.Error())
	}
	out.oidcClientSecret = secret

	if len(problems) > 0 {
		return envDefaults{}, errors.New("invalid environment:\n  " + strings.Join(problems, "\n  "))
	}
	return out, nil
}

// envLabel names the variable that owns an issue path. Rules that span
// fields may point at a field no variable set; then every variable of the
// section is named.
func envLabel(set []envSetting, issuePath string) string {
	path := strings.Split(issuePath, ".")
	if issuePath != "" {
		for _, s := range set {
			if len(s.path) <= len(path) && equalPrefix(s.path, path) {
				return s.name
			}
		}
	}
	names := make([]string, len(set))
	for i, s := range set {
		names[i] = s.name
	}
	return strings.Join(names, ", ")
}

func equalPrefix(prefix, path []string) bool {
	for i, key := range prefix {
		if path[i] != key {
			return false
		}
	}
	return true
}

// envSecret reads a secret from NAME or from the file NAME_FILE names, not
// both.
func envSecret(e *env.Env, name string) (string, error) {
	value, hasValue := e.Lookup(name)
	file, hasFile := e.Lookup(name + "_FILE")
	if hasValue && hasFile {
		return "", fmt.Errorf("Set only one of %s and %s_FILE.", name, name)
	}
	if !hasFile {
		return value, nil
	}
	contents, err := os.ReadFile(file)
	if err != nil {
		return "", fmt.Errorf("%s_FILE could not be read: %v", name, err)
	}
	secret := string(bytes.TrimSpace(contents))
	if secret == "" {
		return "", fmt.Errorf("%s_FILE is empty.", name)
	}
	return secret, nil
}
