package oidc

import (
	"errors"
	"net/url"
	"strings"
)

// parseURL parses an absolute URL and normalises it the way the WHATWG URL
// parser (which the legacy server compared and serialised URLs with) does
// for http and https: lowercase scheme and host, no default port, "/" for an
// empty path. It is an approximation: IDN hosts are not punycoded and Go's
// path escaping is kept.
func parseURL(raw string) (*url.URL, error) {
	raw = strings.TrimFunc(raw, func(r rune) bool { return r <= 0x20 })
	raw = strings.NewReplacer("\t", "", "\n", "", "\r", "").Replace(raw)
	u, err := url.Parse(raw)
	if err != nil {
		return nil, err
	}
	if u.Scheme == "" {
		return nil, errors.New("relative URL")
	}
	if !isHTTPScheme(u.Scheme) {
		return u, nil
	}
	if u.Opaque != "" || u.Host == "" {
		return nil, errors.New("http URL without a host")
	}
	u.Host = strings.ToLower(u.Host)
	if port := u.Port(); (u.Scheme == "http" && port == "80") || (u.Scheme == "https" && port == "443") {
		u.Host = strings.TrimSuffix(u.Host, ":"+port)
	} else if strings.HasSuffix(u.Host, ":") {
		u.Host = strings.TrimSuffix(u.Host, ":")
	}
	if u.Path == "" {
		u.Path = "/"
		u.RawPath = ""
	}
	return u, nil
}

func isHTTPScheme(scheme string) bool { return scheme == "http" || scheme == "https" }

// origin is scheme://host[:port] of an http(s) URL.
func origin(u *url.URL) string { return u.Scheme + "://" + u.Host }

// checkProtocol enforces https unless insecure requests are allowed, and
// http(s) always.
func checkProtocol(stage Stage, u *url.URL, enforceHTTPS bool) error {
	if enforceHTTPS && u.Scheme != "https" {
		return failf(stage, msgHTTPSOnly, "refused %s request to %s", u.Scheme, u.Redacted())
	}
	if !isHTTPScheme(u.Scheme) {
		return failf(stage, msgHTTPOnly, "refused %s request to %s", u.Scheme, u.Redacted())
	}
	return nil
}
