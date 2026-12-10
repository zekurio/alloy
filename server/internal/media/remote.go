package media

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
	remoteImageTimeout      = 10 * time.Second
	remoteImageMaxBytes     = 10 << 20
	remoteImageMaxRedirects = 5
)

// privatePrefixes is address space an attacker-influenced URL must never
// reach from the server: unspecified, RFC 1918/6598 private, loopback,
// link-local and IPv6 unique-local. IPv4-mapped IPv6 (a classic guard
// bypass encoding) is unwrapped to its IPv4 address before the check.
var privatePrefixes = []netip.Prefix{
	netip.MustParsePrefix("0.0.0.0/8"),
	netip.MustParsePrefix("10.0.0.0/8"),
	netip.MustParsePrefix("100.64.0.0/10"),
	netip.MustParsePrefix("127.0.0.0/8"),
	netip.MustParsePrefix("169.254.0.0/16"),
	netip.MustParsePrefix("172.16.0.0/12"),
	netip.MustParsePrefix("192.168.0.0/16"),
	netip.MustParsePrefix("::/128"),
	netip.MustParsePrefix("::1/128"),
	netip.MustParsePrefix("fc00::/7"),
	netip.MustParsePrefix("fe80::/10"),
}

// IsPublicAddress reports whether addr is outside privatePrefixes.
func IsPublicAddress(addr netip.Addr) bool {
	addr = addr.Unmap().WithZone("")
	if !addr.IsValid() {
		return false
	}
	for _, prefix := range privatePrefixes {
		if prefix.Contains(addr) {
			return false
		}
	}
	return true
}

// resolver is the DNS resolver the guard uses; tests replace it.
var resolver interface {
	LookupNetIP(ctx context.Context, network, host string) ([]netip.Addr, error)
} = net.DefaultResolver

// ResolvesToPublicAddress reports whether every address the URL's host
// resolves to is public. A resolution failure counts as non-public: the
// fetch would fail anyway, and treating it as public would let DNS errors
// bypass the guard. This is only a pre-flight answer; FetchRemoteImage
// enforces the same rule on the addresses it actually connects to.
func ResolvesToPublicAddress(ctx context.Context, rawURL string) bool {
	u, err := url.Parse(rawURL)
	if err != nil {
		return false
	}
	addrs, err := resolvePublic(ctx, u.Hostname())
	return err == nil && len(addrs) > 0
}

// errNonPublic is wrapped by every refusal of a non-public address.
var errNonPublic = errors.New("does not resolve to a public address")

// resolvePublic resolves host and fails unless every address is public.
func resolvePublic(ctx context.Context, host string) ([]netip.Addr, error) {
	if addr, err := netip.ParseAddr(host); err == nil {
		if !IsPublicAddress(addr) {
			return nil, fmt.Errorf("%s %w", host, errNonPublic)
		}
		return []netip.Addr{addr}, nil
	}
	addrs, err := resolver.LookupNetIP(ctx, "ip", host)
	if err != nil {
		return nil, err
	}
	if len(addrs) == 0 {
		return nil, fmt.Errorf("%s %w", host, errNonPublic)
	}
	for _, addr := range addrs {
		if !IsPublicAddress(addr) {
			return nil, fmt.Errorf("%s %w", host, errNonPublic)
		}
	}
	return addrs, nil
}

// guardedDial resolves the host itself, refuses it unless every address is
// public, and connects to exactly the addresses it checked, so a DNS answer
// that changes between a pre-flight check and the connection (rebinding)
// cannot slip through. The socket's Control hook checks the final address
// once more.
func guardedDial(ctx context.Context, network, address string) (net.Conn, error) {
	host, port, err := net.SplitHostPort(address)
	if err != nil {
		return nil, err
	}
	addrs, err := resolvePublic(ctx, host)
	if err != nil {
		return nil, err
	}
	dialer := &net.Dialer{Timeout: remoteImageTimeout, Control: publicOnlyControl}
	var firstErr error
	for _, addr := range addrs {
		conn, err := dialer.DialContext(ctx, network, net.JoinHostPort(addr.String(), port))
		if err == nil {
			return conn, nil
		}
		if firstErr == nil {
			firstErr = err
		}
		if ctx.Err() != nil {
			break
		}
	}
	return nil, firstErr
}

// publicOnlyControl runs just before connect(2) with the literal address.
func publicOnlyControl(_, address string, _ syscall.RawConn) error {
	addrPort, err := netip.ParseAddrPort(address)
	if err != nil || !IsPublicAddress(addrPort.Addr()) {
		return fmt.Errorf("%s %w", address, errNonPublic)
	}
	return nil
}

// Remote fetch transports. Neither uses an environment proxy: a proxy would
// make the guarded dial check the proxy instead of the target.
var (
	guardedTransport = &http.Transport{
		DialContext:           guardedDial,
		TLSHandshakeTimeout:   remoteImageTimeout,
		ResponseHeaderTimeout: remoteImageTimeout,
		MaxIdleConns:          8,
		IdleConnTimeout:       30 * time.Second,
		ForceAttemptHTTP2:     true,
	}
	openTransport = &http.Transport{
		DialContext:           (&net.Dialer{Timeout: remoteImageTimeout}).DialContext,
		TLSHandshakeTimeout:   remoteImageTimeout,
		ResponseHeaderTimeout: remoteImageTimeout,
		MaxIdleConns:          8,
		IdleConnTimeout:       30 * time.Second,
		ForceAttemptHTTP2:     true,
	}
)

// RemoteImageOptions configures FetchRemoteImage.
type RemoteImageOptions struct {
	// Label prefixes error messages, e.g. "oauth avatar".
	Label string
	// MaxBytes caps the download; zero means 10 MiB.
	MaxBytes int64
	// AllowPrivate lifts the public-address rule, for deployments whose
	// identity provider serves avatars from the LAN.
	AllowPrivate bool
	// RefuseRedirects fails on any redirect instead of following up to five
	// (each re-checked by the guarded dial).
	RefuseRedirects bool
}

// FetchRemoteImage downloads an http(s) image into dst, bounded by a 10s
// timeout and opts.MaxBytes, and returns its media type (lowercase, no
// parameters). Unless AllowPrivate is set, every connection, including each
// followed redirect, may only reach public addresses. On error dst may hold
// a partial body; the caller discards it.
func FetchRemoteImage(ctx context.Context, rawURL string, dst io.Writer, opts RemoteImageOptions) (string, error) {
	label := opts.Label
	if label == "" {
		label = "remote image"
	}
	maxBytes := opts.MaxBytes
	if maxBytes <= 0 {
		maxBytes = remoteImageMaxBytes
	}
	u, err := url.Parse(rawURL)
	if err != nil {
		return "", fmt.Errorf("%s: invalid URL: %w", label, err)
	}
	if u.Scheme != "http" && u.Scheme != "https" {
		return "", fmt.Errorf("%s: URL must use http or https", label)
	}

	ctx, cancel := context.WithTimeout(ctx, remoteImageTimeout)
	defer cancel()

	transport := guardedTransport
	if opts.AllowPrivate {
		transport = openTransport
	}
	client := &http.Client{
		Transport: transport,
		CheckRedirect: func(req *http.Request, via []*http.Request) error {
			if opts.RefuseRedirects {
				return fmt.Errorf("%s: redirect refused", label)
			}
			if len(via) > remoteImageMaxRedirects {
				return fmt.Errorf("%s: too many redirects", label)
			}
			if req.URL.Scheme != "http" && req.URL.Scheme != "https" {
				return fmt.Errorf("%s: URL must use http or https", label)
			}
			return nil
		},
	}
	req, err := http.NewRequestWithContext(ctx, http.MethodGet, u.String(), nil)
	if err != nil {
		return "", fmt.Errorf("%s: %w", label, err)
	}
	req.Header.Set("Accept", "image/*")
	req.Header.Set("User-Agent", "Alloy")
	resp, err := client.Do(req)
	if err != nil {
		var urlErr *url.Error
		if errors.As(err, &urlErr) {
			err = urlErr.Err
		}
		return "", fmt.Errorf("%s: %w", label, err)
	}
	defer resp.Body.Close()

	if resp.StatusCode < 200 || resp.StatusCode > 299 {
		return "", fmt.Errorf("%s: fetch failed with status %d", label, resp.StatusCode)
	}
	contentType := resp.Header.Get("Content-Type")
	if !strings.HasPrefix(strings.ToLower(contentType), "image/") {
		return "", fmt.Errorf("%s: expected image content type", label)
	}
	if length := resp.Header.Get("Content-Length"); length != "" {
		if n, err := strconv.ParseInt(length, 10, 64); err == nil && n > maxBytes {
			return "", fmt.Errorf("%s: image exceeds byte limit", label)
		}
	}
	n, err := io.Copy(dst, io.LimitReader(resp.Body, maxBytes+1))
	if err != nil {
		return "", fmt.Errorf("%s: %w", label, err)
	}
	if n > maxBytes {
		return "", fmt.Errorf("%s: image exceeds byte limit", label)
	}
	mediaType, _, _ := strings.Cut(contentType, ";")
	return strings.ToLower(strings.TrimSpace(mediaType)), nil
}

// IsNonPublicAddressError reports whether err is the guard refusing a
// non-public address.
func IsNonPublicAddressError(err error) bool { return errors.Is(err, errNonPublic) }
