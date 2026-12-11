// Package env parses the deploy-time environment once at startup, so a
// misconfigured deployment fails at boot instead of at first use.
//
// Deploy-time variables are the only source for storage paths, integrations
// and secret material. Admin-editable settings take their defaults from the
// environment too, but through internal/config, which layers saved overrides
// from Postgres on top.
package env

import (
	"errors"
	"fmt"
	"net/netip"
	"net/url"
	"os"
	"strconv"
	"strings"
	"time"
)

// Env is the validated deploy-time configuration.
type Env struct {
	// Production is true when ALLOY_ENV (or the legacy NODE_ENV) is
	// "production". It requires an https, non-loopback PublicServerURL.
	Production bool
	// DatabaseURL is a postgres:// or postgresql:// connection URL.
	DatabaseURL string
	// PublicServerURL is the externally reachable origin, without a trailing
	// slash, query or fragment.
	PublicServerURL string
	Port            int
	// WebDistDir is the built web app to serve; empty serves the API only.
	WebDistDir string
	// TrustedOrigins may send state-changing requests. Always includes the
	// origin of PublicServerURL.
	TrustedOrigins []string
	// TrustedProxies may report the client address through X-Forwarded-For.
	TrustedProxies []netip.Prefix
	// OAuthAvatarAllowPrivateURLs disables the SSRF guard on provider avatars.
	OAuthAvatarAllowPrivateURLs bool
	Storage                     Storage
	Transcode                   Transcode
	SteamGridDBAPIKey           string
	ML                          ML
	// SetupToken is the fixed first-run setup token, or empty to generate one.
	SetupToken string
	// LogJSON selects one JSON object per log line.
	LogJSON bool
	// DBPoolMax caps open Postgres connections.
	DBPoolMax int

	lookup func(string) (string, bool)
}

// Storage holds the filesystem roots of the three object stores.
type Storage struct {
	ClipsPath      string
	ThumbnailsPath string
	AssetsPath     string
}

// Transcode holds the media pipeline's process settings. Paths are as
// configured (possibly empty); internal/media resolves the binaries.
type Transcode struct {
	FfmpegPath  string
	FfprobePath string
	Concurrency int
	Threads     int
}

// ML locates the alloy-ml game classifier behind upload-time game
// identification.
type ML struct {
	// URL is the service's base URL without a trailing slash; empty disables
	// the feature.
	URL string
	// Timeout bounds one classification request.
	Timeout time.Duration
	// Model is the model name sent with each request.
	Model string
}

// Lookup returns a raw environment variable, trimmed, and whether it was set
// to a non-empty value. internal/config reads the ALLOY_* admin-setting
// defaults through it so tests can supply their own environment.
func (e *Env) Lookup(name string) (string, bool) {
	value, ok := e.lookup(name)
	value = strings.TrimSpace(value)
	return value, ok && value != ""
}

// Load parses the process environment. Outside production it first fills
// unset variables from the nearest .env file.
func Load() (*Env, error) {
	if !isProduction(os.LookupEnv) {
		if err := loadDotenv(); err != nil {
			return nil, err
		}
	}
	return Parse(os.LookupEnv)
}

func isProduction(lookup func(string) (string, bool)) bool {
	if value, ok := lookup("ALLOY_ENV"); ok && strings.TrimSpace(value) != "" {
		return strings.TrimSpace(value) == "production"
	}
	value, _ := lookup("NODE_ENV")
	return strings.TrimSpace(value) == "production"
}

// Parse validates an environment given as a lookup function and reports every
// invalid variable at once.
func Parse(lookup func(string) (string, bool)) (*Env, error) {
	p := &parser{lookup: lookup}
	e := &Env{lookup: lookup}

	mode := p.text("ALLOY_ENV", p.text("NODE_ENV", "development"))
	switch mode {
	case "development", "production":
	default:
		p.fail("ALLOY_ENV", `expected "development" or "production"`)
	}
	e.Production = mode == "production"

	e.DatabaseURL = p.text("DATABASE_URL", "")
	if e.DatabaseURL == "" {
		p.fail("DATABASE_URL", "is required")
	} else if u, err := url.Parse(e.DatabaseURL); err != nil || (u.Scheme != "postgres" && u.Scheme != "postgresql") {
		p.fail("DATABASE_URL", "expected a postgres:// or postgresql:// URL")
	}

	publicURL, err := normalizeURL(p.text("PUBLIC_SERVER_URL", "http://localhost:2552"), false)
	if err != nil {
		p.fail("PUBLIC_SERVER_URL", "expected an absolute http(s) URL")
	} else {
		e.PublicServerURL = publicURL
		u, _ := url.Parse(publicURL)
		if e.Production && u.Scheme != "https" {
			p.fail("PUBLIC_SERVER_URL", "must use HTTPS in production")
		}
		if e.Production && IsLoopbackHostname(u.Hostname()) {
			p.fail("PUBLIC_SERVER_URL", "must be the externally reachable origin in production")
		}
	}

	e.Port = p.integer("PORT", 2552, 1, 65535)
	e.WebDistDir = p.text("WEB_DIST_DIR", "")

	origins := map[string]bool{}
	for _, entry := range splitList(p.text("TRUSTED_ORIGINS", "")) {
		origin, err := normalizeURL(entry, true)
		if err != nil {
			p.fail("TRUSTED_ORIGINS", fmt.Sprintf("%q is not an origin", entry))
			continue
		}
		if !origins[origin] {
			origins[origin] = true
			e.TrustedOrigins = append(e.TrustedOrigins, origin)
		}
	}
	if e.PublicServerURL != "" {
		if origin, err := normalizeURL(e.PublicServerURL, true); err == nil && !origins[origin] {
			e.TrustedOrigins = append(e.TrustedOrigins, origin)
		}
	}

	for _, entry := range splitList(p.text("ALLOY_TRUSTED_PROXIES", "")) {
		prefix, err := parsePrefix(entry)
		if err != nil {
			p.fail("ALLOY_TRUSTED_PROXIES", "expected comma-separated IP addresses or CIDR ranges")
			break
		}
		e.TrustedProxies = append(e.TrustedProxies, prefix)
	}

	e.OAuthAvatarAllowPrivateURLs = p.boolean("ALLOY_OAUTH_AVATAR_ALLOW_PRIVATE_URLS", false)
	e.Storage = Storage{
		ClipsPath:      p.text("ALLOY_STORAGE_FS_CLIPS_PATH", "storage/clips"),
		ThumbnailsPath: p.text("ALLOY_STORAGE_FS_THUMBNAILS_PATH", "storage/thumbnails"),
		AssetsPath:     p.text("ALLOY_STORAGE_FS_ASSETS_PATH", "storage/assets"),
	}
	e.Transcode = Transcode{
		FfmpegPath:  p.text("ALLOY_FFMPEG_PATH", ""),
		FfprobePath: p.text("ALLOY_FFPROBE_PATH", ""),
		Concurrency: p.integer("ALLOY_TRANSCODE_CONCURRENCY", 1, 1, 16),
		Threads:     p.integer("ALLOY_TRANSCODE_THREADS", 0, 0, 64),
	}

	// Game search, artwork and canonical game names all come from
	// SteamGridDB, so a server without a key would be missing core features.
	e.SteamGridDBAPIKey = p.text("ALLOY_STEAMGRIDDB_API_KEY", "")
	if e.SteamGridDBAPIKey == "" {
		p.fail("ALLOY_STEAMGRIDDB_API_KEY", "is required")
	}

	if raw := p.text("ALLOY_ML_URL", ""); raw != "" {
		if e.ML.URL, err = normalizeURL(raw, false); err != nil {
			p.fail("ALLOY_ML_URL", "expected an absolute http(s) URL")
		}
	}
	e.ML.Timeout = time.Duration(p.integer("ALLOY_ML_TIMEOUT_MS", 10_000, 1000, 60_000)) * time.Millisecond
	e.ML.Model = p.text("ALLOY_ML_MODEL", "alloy-game-v1")

	e.SetupToken = p.text("ALLOY_SETUP_TOKEN", "")
	if e.SetupToken != "" && len(e.SetupToken) < 32 {
		p.fail("ALLOY_SETUP_TOKEN", "must be at least 32 characters")
	}

	e.LogJSON = p.text("LOG_FORMAT", "") == "json"
	e.DBPoolMax = p.integer("ALLOY_DB_POOL_MAX", 10, 1, 1000)

	if len(p.problems) > 0 {
		return nil, errors.New("invalid environment:\n  " + strings.Join(p.problems, "\n  "))
	}
	return e, nil
}

type parser struct {
	lookup   func(string) (string, bool)
	problems []string
}

func (p *parser) fail(name, problem string) {
	p.problems = append(p.problems, name+" "+problem)
}

func (p *parser) text(name, fallback string) string {
	value, _ := p.lookup(name)
	if value = strings.TrimSpace(value); value != "" {
		return value
	}
	return fallback
}

func (p *parser) integer(name string, fallback, low, high int) int {
	raw := p.text(name, "")
	if raw == "" {
		return fallback
	}
	value, err := strconv.Atoi(raw)
	if err != nil || value < low || value > high {
		p.fail(name, fmt.Sprintf("expected an integer from %d to %d", low, high))
		return fallback
	}
	return value
}

func (p *parser) boolean(name string, fallback bool) bool {
	raw := p.text(name, "")
	if raw == "" {
		return fallback
	}
	value, ok := ParseBool(raw)
	if !ok {
		p.fail(name, "expected a boolean (true/false, yes/no, on/off, 1/0)")
		return fallback
	}
	return value
}

// ParseBool reads the boolean spellings the environment accepts.
func ParseBool(raw string) (value, ok bool) {
	switch strings.ToLower(strings.TrimSpace(raw)) {
	case "1", "true", "yes", "on":
		return true, true
	case "0", "false", "no", "off":
		return false, true
	}
	return false, false
}

func splitList(value string) []string {
	var out []string
	for entry := range strings.SplitSeq(value, ",") {
		if entry = strings.TrimSpace(entry); entry != "" {
			out = append(out, entry)
		}
	}
	return out
}

func parsePrefix(entry string) (netip.Prefix, error) {
	if strings.Contains(entry, "/") {
		prefix, err := netip.ParsePrefix(entry)
		if err != nil {
			return netip.Prefix{}, err
		}
		return prefix.Masked(), nil
	}
	addr, err := netip.ParseAddr(entry)
	if err != nil {
		return netip.Prefix{}, err
	}
	return netip.PrefixFrom(addr, addr.BitLen()), nil
}

// normalizeURL drops the query, fragment and trailing slash. With originOnly
// it also drops the path, leaving scheme://host[:port].
func normalizeURL(raw string, originOnly bool) (string, error) {
	u, err := url.Parse(raw)
	if err != nil || u.Host == "" || (u.Scheme != "http" && u.Scheme != "https") {
		return "", errors.New("not an absolute http(s) URL")
	}
	u.RawQuery, u.Fragment, u.User = "", "", nil
	u.Scheme = strings.ToLower(u.Scheme)
	u.Host = strings.ToLower(u.Host)
	// A default port is not part of the serialized origin.
	if (u.Scheme == "http" && u.Port() == "80") || (u.Scheme == "https" && u.Port() == "443") {
		u.Host = u.Hostname()
		if strings.Contains(u.Host, ":") {
			u.Host = "[" + u.Host + "]"
		}
	}
	if originOnly {
		u.Path, u.RawPath = "", ""
	}
	return strings.TrimSuffix(u.String(), "/"), nil
}

// Origin reduces a URL to scheme://host[:port], or returns "" when it is not
// an absolute http(s) URL.
func Origin(raw string) string {
	origin, err := normalizeURL(raw, true)
	if err != nil {
		return ""
	}
	return origin
}

// IsLoopbackHostname reports whether a hostname only reaches this machine.
func IsLoopbackHostname(hostname string) bool {
	hostname = strings.Trim(hostname, "[]")
	if hostname == "localhost" || strings.HasSuffix(hostname, ".localhost") {
		return true
	}
	addr, err := netip.ParseAddr(hostname)
	return err == nil && addr.IsLoopback()
}
