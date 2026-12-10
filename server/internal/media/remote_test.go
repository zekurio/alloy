package media

import (
	"bytes"
	"context"
	"io"
	"net"
	"net/http"
	"net/http/httptest"
	"net/netip"
	"strconv"
	"strings"
	"sync/atomic"
	"testing"
)

func TestIsPublicAddress(t *testing.T) {
	cases := map[string]bool{
		"8.8.8.8":                true,
		"93.184.216.34":          true,
		"2606:4700::1111":        true,
		"0.0.0.0":                false,
		"0.1.2.3":                false,
		"10.1.2.3":               false,
		"100.64.0.1":             false,
		"100.127.255.255":        false,
		"100.128.0.1":            true,
		"127.0.0.1":              false,
		"127.255.0.9":            false,
		"169.254.169.254":        false,
		"172.16.0.1":             false,
		"172.31.255.255":         false,
		"172.32.0.1":             true,
		"192.168.1.1":            false,
		"::":                     false,
		"::1":                    false,
		"fc00::1":                false,
		"fdff::1":                false,
		"fe80::1":                false,
		"fe80::1%eth0":           false,
		"::ffff:127.0.0.1":       false,
		"::ffff:7f00:1":          false,
		"::ffff:169.254.169.254": false,
		"::ffff:8.8.8.8":         true,
	}
	for literal, want := range cases {
		if got := IsPublicAddress(netip.MustParseAddr(literal)); got != want {
			t.Errorf("%s: got %v, want %v", literal, got, want)
		}
	}
}

// fakeResolver answers from a table; answers may change per call.
type fakeResolver struct {
	calls   atomic.Int32
	answers func(call int32, host string) []netip.Addr
}

func (r *fakeResolver) LookupNetIP(_ context.Context, _, host string) ([]netip.Addr, error) {
	addrs := r.answers(r.calls.Add(1), host)
	if addrs == nil {
		return nil, &net.DNSError{Err: "no such host", Name: host, IsNotFound: true}
	}
	return addrs, nil
}

func withResolver(t *testing.T, r *fakeResolver) {
	old := resolver
	resolver = r
	t.Cleanup(func() { resolver = old })
}

func imageServer(t *testing.T, handler http.HandlerFunc) *httptest.Server {
	server := httptest.NewServer(handler)
	t.Cleanup(server.Close)
	return server
}

func servePNG(w http.ResponseWriter, _ *http.Request) {
	w.Header().Set("Content-Type", "image/PNG; charset=binary")
	w.Write([]byte("\x89PNG fake body"))
}

func TestFetchRemoteImageRefusesPrivateAddresses(t *testing.T) {
	var hits atomic.Int32
	server := imageServer(t, func(w http.ResponseWriter, r *http.Request) {
		hits.Add(1)
		servePNG(w, r)
	})
	ctx := context.Background()

	// A literal loopback URL.
	_, err := FetchRemoteImage(ctx, server.URL, io.Discard, RemoteImageOptions{})
	if !IsNonPublicAddressError(err) {
		t.Fatalf("loopback literal: %v", err)
	}
	// A hostname that resolves to loopback and to a private address.
	withResolver(t, &fakeResolver{answers: func(_ int32, host string) []netip.Addr {
		switch host {
		case "loopback.test":
			return []netip.Addr{netip.MustParseAddr("127.0.0.1")}
		case "mixed.test":
			return []netip.Addr{netip.MustParseAddr("93.184.216.34"), netip.MustParseAddr("10.0.0.7")}
		}
		return nil
	}})
	port := server.Listener.Addr().(*net.TCPAddr).Port
	for _, host := range []string{"loopback.test", "mixed.test"} {
		_, err = FetchRemoteImage(ctx, "http://"+host+":"+strconv.Itoa(port)+"/a.png", io.Discard, RemoteImageOptions{})
		if !IsNonPublicAddressError(err) {
			t.Fatalf("%s: %v", host, err)
		}
		if ResolvesToPublicAddress(ctx, "http://"+host+"/a.png") {
			t.Fatalf("%s reported public", host)
		}
	}
	if ResolvesToPublicAddress(ctx, "http://unresolvable.test/") {
		t.Fatal("resolution failure reported public")
	}
	if hits.Load() != 0 {
		t.Fatalf("server was reached %d times", hits.Load())
	}

	// AllowPrivate lifts the rule.
	var body bytes.Buffer
	contentType, err := FetchRemoteImage(ctx, server.URL, &body, RemoteImageOptions{AllowPrivate: true})
	if err != nil || contentType != "image/png" || body.String() != "\x89PNG fake body" {
		t.Fatalf("allowed fetch: %q %q %v", contentType, body.String(), err)
	}
}

// The pre-flight check and the connection resolve separately; an answer
// that turns private in between must still be refused at dial time.
func TestFetchRemoteImageResistsDNSRebinding(t *testing.T) {
	server := imageServer(t, servePNG)
	port := server.Listener.Addr().(*net.TCPAddr).Port
	withResolver(t, &fakeResolver{answers: func(call int32, _ string) []netip.Addr {
		if call == 1 {
			return []netip.Addr{netip.MustParseAddr("93.184.216.34")}
		}
		return []netip.Addr{netip.MustParseAddr("127.0.0.1")}
	}})
	url := "http://rebind.test:" + strconv.Itoa(port) + "/a.png"
	if !ResolvesToPublicAddress(context.Background(), url) {
		t.Fatal("pre-flight should see the public answer")
	}
	if _, err := FetchRemoteImage(context.Background(), url, io.Discard, RemoteImageOptions{}); !IsNonPublicAddressError(err) {
		t.Fatalf("rebound fetch: %v", err)
	}
	// The socket hook refuses a non-public address on its own too.
	if err := publicOnlyControl("tcp4", "127.0.0.1:80", nil); !IsNonPublicAddressError(err) {
		t.Fatalf("control hook: %v", err)
	}
	if err := publicOnlyControl("tcp4", "8.8.8.8:443", nil); err != nil {
		t.Fatalf("control hook public: %v", err)
	}
}

func TestFetchRemoteImageRedirectsAndLimits(t *testing.T) {
	target := imageServer(t, servePNG)
	var chainHits atomic.Int32
	var chain *httptest.Server
	chain = imageServer(t, func(w http.ResponseWriter, r *http.Request) {
		chainHits.Add(1)
		switch {
		case r.URL.Path == "/to-target":
			http.Redirect(w, r, target.URL+"/img", http.StatusFound)
		case strings.HasPrefix(r.URL.Path, "/loop"):
			http.Redirect(w, r, chain.URL+"/loop", http.StatusMovedPermanently)
		case strings.HasPrefix(r.URL.Path, "/hop/"):
			n, _ := strconv.Atoi(strings.TrimPrefix(r.URL.Path, "/hop/"))
			if n > 0 {
				http.Redirect(w, r, "/hop/"+strconv.Itoa(n-1), http.StatusTemporaryRedirect)
				return
			}
			servePNG(w, r)
		case r.URL.Path == "/html":
			w.Header().Set("Content-Type", "text/html")
			w.Write([]byte("<html>"))
		case r.URL.Path == "/declared-big":
			w.Header().Set("Content-Type", "image/jpeg")
			w.Header().Set("Content-Length", "2048")
			w.Write(make([]byte, 2048))
		case r.URL.Path == "/streamed-big":
			w.Header().Set("Content-Type", "image/jpeg")
			w.(http.Flusher).Flush() // chunked, no Content-Length
			for range 4 {
				w.Write(make([]byte, 512))
			}
		case r.URL.Path == "/missing":
			http.NotFound(w, r)
		default:
			servePNG(w, r)
		}
	})
	ctx := context.Background()
	allow := RemoteImageOptions{AllowPrivate: true, Label: "test image"}

	if _, err := FetchRemoteImage(ctx, chain.URL+"/to-target", io.Discard, allow); err != nil {
		t.Fatalf("followed redirect: %v", err)
	}
	refuse := allow
	refuse.RefuseRedirects = true
	if _, err := FetchRemoteImage(ctx, chain.URL+"/to-target", io.Discard, refuse); err == nil || !strings.Contains(err.Error(), "test image: redirect refused") {
		t.Fatalf("refused redirect: %v", err)
	}
	if _, err := FetchRemoteImage(ctx, chain.URL+"/hop/5", io.Discard, allow); err != nil {
		t.Fatalf("five redirects: %v", err)
	}
	if _, err := FetchRemoteImage(ctx, chain.URL+"/hop/6", io.Discard, allow); err == nil || !strings.Contains(err.Error(), "too many redirects") {
		t.Fatalf("six redirects: %v", err)
	}
	chainHits.Store(0)
	if _, err := FetchRemoteImage(ctx, chain.URL+"/loop", io.Discard, allow); err == nil || !strings.Contains(err.Error(), "too many redirects") {
		t.Fatalf("redirect loop: %v", err)
	}
	if chainHits.Load() != 6 {
		t.Fatalf("loop made %d requests, want 6 (the original and five redirects)", chainHits.Load())
	}

	// A guarded fetch is refused before the first request, so a public page
	// redirecting inward is covered by the same dial check.
	if _, err := FetchRemoteImage(ctx, chain.URL+"/to-target", io.Discard, RemoteImageOptions{}); !IsNonPublicAddressError(err) {
		t.Fatalf("guarded redirect chain: %v", err)
	}

	small := allow
	small.MaxBytes = 1024
	for path, want := range map[string]string{
		"/html":         "expected image content type",
		"/declared-big": "image exceeds byte limit",
		"/streamed-big": "image exceeds byte limit",
		"/missing":      "fetch failed with status 404",
	} {
		if _, err := FetchRemoteImage(ctx, chain.URL+path, io.Discard, small); err == nil || !strings.Contains(err.Error(), want) {
			t.Errorf("%s: %v, want %q", path, err, want)
		}
	}
	if _, err := FetchRemoteImage(ctx, "ftp://example.com/a.png", io.Discard, allow); err == nil || !strings.Contains(err.Error(), "http or https") {
		t.Errorf("ftp: %v", err)
	}
}
