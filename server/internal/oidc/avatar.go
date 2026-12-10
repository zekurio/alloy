package oidc

import (
	"context"
	"errors"
	"fmt"
	"io"
	"net"
	"net/http"
	"net/netip"
	"net/url"
	"strconv"
	"strings"
	"syscall"
	"time"
)

const (
	avatarTimeout      = 10 * time.Second
	avatarMaxRedirects = 5
)

// ErrNonPublicAddress: the avatar host is, or resolves to, an address the
// server must not reach. The caller logs it and skips the avatar.
var ErrNonPublicAddress = errors.New("oauth avatar: URL resolves to a non-public address")

// nonPublic is the address space an attacker-influenced URL must never reach
// from the server: unspecified, "this network", loopback, RFC 1918 and 6598
// private, link-local, IPv6 unique-local (the legacy list), plus multicast,
// the reserved 240/4 and broadcast, the IETF protocol block and the
// benchmarking range, none of which is a public web server either.
// IPv4-mapped IPv6 is unwrapped before the check, so ::ffff:127.0.0.1 is
// loopback.
var nonPublic = []netip.Prefix{
	netip.MustParsePrefix("0.0.0.0/8"),
	netip.MustParsePrefix("10.0.0.0/8"),
	netip.MustParsePrefix("100.64.0.0/10"),
	netip.MustParsePrefix("127.0.0.0/8"),
	netip.MustParsePrefix("169.254.0.0/16"),
	netip.MustParsePrefix("172.16.0.0/12"),
	netip.MustParsePrefix("192.0.0.0/24"),
	netip.MustParsePrefix("192.168.0.0/16"),
	netip.MustParsePrefix("198.18.0.0/15"),
	netip.MustParsePrefix("224.0.0.0/4"),
	netip.MustParsePrefix("240.0.0.0/4"),
	netip.MustParsePrefix("::/128"),
	netip.MustParsePrefix("::1/128"),
	netip.MustParsePrefix("fc00::/7"),
	netip.MustParsePrefix("fe80::/10"),
	netip.MustParsePrefix("ff00::/8"),
}

// IsPublicAddress reports whether addr is publicly routable by the rules
// above.
func IsPublicAddress(addr netip.Addr) bool {
	addr = addr.Unmap()
	if !addr.IsValid() {
		return false
	}
	for _, p := range nonPublic {
		if p.Contains(addr) {
			return false
		}
	}
	return true
}

// Avatar is a downloaded provider avatar. ContentType is the response's
// media type (image/*), lowercased; the caller still sniffs the bytes.
type Avatar struct {
	Bytes       []byte
	ContentType string
}

// AvatarFetcher downloads provider avatars. The avatar URL is an IdP claim
// end users can influence on permissive IdPs, so unless private URLs are
// allowed (ALLOY_OAUTH_AVATAR_ALLOW_PRIVATE_URLS, for LAN IdPs) every
// connection may only reach public addresses and redirects are refused.
//
// The check runs on the socket address actually dialled (net.Dialer's
// Control hook), after DNS resolution, so neither a DNS answer that changes
// between a check and the connection (rebinding) nor a literal or mapped IP
// gets past it, and no proxy is used. The legacy server enforced the same
// rule in its socket lookup hook; this hook additionally covers every
// address the dialler falls back to.
type AvatarFetcher struct {
	client *http.Client
}

// NewAvatarFetcher builds a fetcher; allowPrivate is
// env.OAuthAvatarAllowPrivateURLs.
func NewAvatarFetcher(allowPrivate bool) *AvatarFetcher {
	if allowPrivate {
		return newAvatarFetcher(true, nil)
	}
	return newAvatarFetcher(false, IsPublicAddress)
}

// newAvatarFetcher: allowed nil disables the address guard; follow controls
// redirects (followed only when private URLs are allowed in production).
func newAvatarFetcher(follow bool, allowed func(netip.Addr) bool) *AvatarFetcher {
	dialer := &net.Dialer{Timeout: avatarTimeout, KeepAlive: 30 * time.Second}
	if allowed != nil {
		dialer.Control = func(_, address string, _ syscall.RawConn) error {
			ap, err := netip.ParseAddrPort(address)
			if err != nil || !allowed(ap.Addr()) {
				return fmt.Errorf("%w (%s)", ErrNonPublicAddress, address)
			}
			return nil
		}
	}
	transport := &http.Transport{
		Proxy:                 nil,
		DialContext:           dialer.DialContext,
		ForceAttemptHTTP2:     true,
		MaxIdleConns:          4,
		IdleConnTimeout:       30 * time.Second,
		TLSHandshakeTimeout:   avatarTimeout,
		ResponseHeaderTimeout: avatarTimeout,
	}
	client := &http.Client{
		Transport: transport,
		CheckRedirect: func(req *http.Request, via []*http.Request) error {
			if !follow {
				return errors.New("oauth avatar: redirect refused")
			}
			if len(via) > avatarMaxRedirects {
				return errors.New("oauth avatar: too many redirects")
			}
			if !isHTTPScheme(req.URL.Scheme) {
				return errors.New("oauth avatar: URL must use http or https")
			}
			return nil
		},
	}
	return &AvatarFetcher{client: client}
}

// Fetch downloads an http(s) image of at most maxBytes within ten seconds.
// It fails on a non-2xx status, a content type other than image/*, a
// declared or actual size over maxBytes, a refused redirect, or an address
// the guard refuses (errors.Is(err, ErrNonPublicAddress)).
func (f *AvatarFetcher) Fetch(ctx context.Context, rawURL string, maxBytes int64) (*Avatar, error) {
	u, err := url.Parse(rawURL)
	if err != nil || !isHTTPScheme(u.Scheme) || u.Host == "" {
		return nil, errors.New("oauth avatar: URL must use http or https")
	}
	ctx, cancel := context.WithTimeout(ctx, avatarTimeout)
	defer cancel()
	req, err := http.NewRequestWithContext(ctx, http.MethodGet, u.String(), nil)
	if err != nil {
		return nil, fmt.Errorf("oauth avatar: %w", err)
	}
	req.Header.Set("Accept", "image/*")
	req.Header.Set("User-Agent", userAgent)
	res, err := f.client.Do(req)
	if err != nil {
		if errors.Is(err, ErrNonPublicAddress) {
			return nil, fmt.Errorf("%w: %s", ErrNonPublicAddress, u.Redacted())
		}
		return nil, fmt.Errorf("oauth avatar: %w", err)
	}
	defer res.Body.Close()
	if res.StatusCode < 200 || res.StatusCode > 299 {
		return nil, fmt.Errorf("oauth avatar: fetch failed with status %d", res.StatusCode)
	}
	contentType := res.Header.Get("Content-Type")
	if !strings.HasPrefix(strings.ToLower(contentType), "image/") {
		return nil, errors.New("oauth avatar: expected image content type")
	}
	if declared := res.Header.Get("Content-Length"); declared != "" {
		if n, err := strconv.ParseInt(declared, 10, 64); err == nil && n > maxBytes {
			return nil, errors.New("oauth avatar: image exceeds byte limit")
		}
	}
	body, err := io.ReadAll(io.LimitReader(res.Body, maxBytes+1))
	if err != nil {
		return nil, fmt.Errorf("oauth avatar: %w", err)
	}
	if int64(len(body)) > maxBytes {
		return nil, errors.New("oauth avatar: image exceeds byte limit")
	}
	mediaType, _, _ := strings.Cut(contentType, ";")
	return &Avatar{Bytes: body, ContentType: strings.ToLower(strings.TrimSpace(mediaType))}, nil
}
