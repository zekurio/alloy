package webauthn

import (
	"errors"
	"net/url"
	"slices"
	"strconv"
	"strings"
)

// Context is the origin and relying-party id of one ceremony. It is chosen
// when the options are created, stored in the challenge payload, and used
// again to verify the response, so a ceremony started on a trusted origin
// finishes against that origin.
type Context struct {
	Origin string `json:"webAuthnOrigin"`
	RPID   string `json:"webAuthnRpId"`
}

// ChallengeContext picks the origin and RP ID for a ceremony. requestOrigin
// is the request's Origin header (may be empty). It is used when it is one
// of trustedOrigins, otherwise the origin of publicServerURL is. The RP ID is
// the public server's host when that is a registrable suffix of the chosen
// origin's host, so passkeys made on a trusted subdomain also work on the
// main site; otherwise it is the origin's own host.
func ChallengeContext(publicServerURL, requestOrigin string, trustedOrigins []string) (Context, error) {
	publicOrigin, ok := normalizeOrigin(publicServerURL)
	if !ok {
		return Context{}, errors.New("webauthn: public server URL is not a URL")
	}
	origin := publicOrigin
	if requestOrigin != "" {
		if normalized, ok := normalizeOrigin(requestOrigin); ok && slices.Contains(trustedOrigins, normalized) {
			origin = normalized
		}
	}
	publicRPID, _ := urlHostname(publicServerURL)
	originHostname, _ := urlHostname(origin)
	rpID := originHostname
	if canUseRPIDWithOrigin(publicRPID, originHostname) {
		rpID = publicRPID
	}
	return Context{Origin: origin, RPID: rpID}, nil
}

// normalizeOrigin ports @alloy/env normalizeOrigin: the URL without path,
// query and fragment, and without a trailing slash. Like the WHATWG URL
// serializer it lower-cases scheme and host and drops a default port. It
// keeps user info, as the legacy function did, so such a value never
// matches a trusted origin. Unlike WHATWG URL it does not apply IDNA or
// rewrite shorthand IPv4 hosts.
func normalizeOrigin(raw string) (string, bool) {
	u, err := url.Parse(raw)
	if err != nil || u.Scheme == "" {
		return "", false
	}
	scheme := strings.ToLower(u.Scheme)
	if scheme != "http" && scheme != "https" {
		// Never one of the configured trusted origins, which are http(s).
		return scheme + ":" + u.Opaque, true
	}
	host, ok := whatwgHost(u, scheme)
	if !ok {
		return "", false
	}
	var b strings.Builder
	b.WriteString(scheme)
	b.WriteString("://")
	if u.User != nil {
		b.WriteString(u.User.String())
		b.WriteByte('@')
	}
	b.WriteString(host)
	return b.String(), true
}

// whatwgHost is URL.host: lower-cased hostname (IPv6 in brackets) and a
// non-default port in canonical decimal.
func whatwgHost(u *url.URL, scheme string) (string, bool) {
	hostname := strings.ToLower(u.Hostname())
	if hostname == "" {
		return "", false
	}
	if strings.Contains(hostname, ":") {
		hostname = "[" + hostname + "]"
	}
	port := u.Port()
	if port == "" {
		return hostname, true
	}
	n, err := strconv.Atoi(port)
	if err != nil || n < 0 || n > 65535 {
		return "", false
	}
	if (scheme == "http" && n == 80) || (scheme == "https" && n == 443) {
		return hostname, true
	}
	return hostname + ":" + strconv.Itoa(n), true
}

// urlHostname is URL.hostname for an http(s) URL.
func urlHostname(raw string) (string, bool) {
	u, err := url.Parse(raw)
	if err != nil {
		return "", false
	}
	hostname := strings.ToLower(u.Hostname())
	if strings.Contains(hostname, ":") {
		hostname = "[" + hostname + "]"
	}
	return hostname, hostname != ""
}

func canUseRPIDWithOrigin(rpID, originHostname string) bool {
	candidate := strings.ToLower(rpID)
	hostname := strings.ToLower(originHostname)
	if candidate == hostname {
		return true
	}
	if isSpecialHostname(candidate) || isSpecialHostname(hostname) {
		return false
	}
	return strings.HasSuffix(hostname, "."+candidate)
}

func isSpecialHostname(hostname string) bool {
	return isLoopbackHostname(hostname) || isIPHostname(hostname)
}

// isLoopbackHostname ports the TypeScript @alloy/env isLoopbackHostname,
// which differs slightly from the Go env package's.
func isLoopbackHostname(hostname string) bool {
	if hostname == "localhost" || hostname == "[::1]" || hostname == "::1" || strings.HasSuffix(hostname, ".localhost") {
		return true
	}
	parts := strings.Split(hostname, ".")
	return len(parts) == 4 && parts[0] == "127" && isDottedIPv4(parts)
}

func isIPHostname(hostname string) bool {
	return strings.Contains(hostname, ":") || isDottedIPv4(strings.Split(hostname, "."))
}

func isDottedIPv4(parts []string) bool {
	if len(parts) != 4 {
		return false
	}
	for _, part := range parts {
		if part == "" {
			return false
		}
		for i := 0; i < len(part); i++ {
			if part[i] < '0' || part[i] > '9' {
				return false
			}
		}
		// Number("0000000300") is 300: leading zeros do not shorten it.
		trimmed := strings.TrimLeft(part, "0")
		if len(trimmed) > 3 {
			return false
		}
		if n, _ := strconv.Atoi("0" + trimmed); n > 255 {
			return false
		}
	}
	return true
}
