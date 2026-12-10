package oidc

import (
	"context"
	"errors"
	"net/http"
	"net/http/httptest"
	"net/netip"
	"strings"
	"testing"
)

func avatarServer(t *testing.T) *httptest.Server {
	t.Helper()
	mux := http.NewServeMux()
	mux.HandleFunc("/a.png", func(w http.ResponseWriter, _ *http.Request) {
		w.Header().Set("Content-Type", "image/PNG; charset=binary")
		w.Write([]byte("\x89PNG fake")) //nolint:errcheck
	})
	mux.HandleFunc("/big.png", func(w http.ResponseWriter, _ *http.Request) {
		w.Header().Set("Content-Type", "image/png")
		w.Write([]byte(strings.Repeat("x", 2048))) //nolint:errcheck
	})
	mux.HandleFunc("/page", func(w http.ResponseWriter, _ *http.Request) {
		w.Header().Set("Content-Type", "text/html")
		w.Write([]byte("<html>")) //nolint:errcheck
	})
	mux.HandleFunc("/missing", http.NotFound)
	mux.HandleFunc("/to-private", func(w http.ResponseWriter, r *http.Request) {
		http.Redirect(w, r, "http://127.0.0.2:9/a.png", http.StatusFound)
	})
	mux.HandleFunc("/to-self", func(w http.ResponseWriter, r *http.Request) {
		http.Redirect(w, r, "/a.png", http.StatusFound)
	})
	srv := httptest.NewServer(mux)
	t.Cleanup(srv.Close)
	return srv
}

func TestAvatarGuard(t *testing.T) {
	srv := avatarServer(t)
	ctx := context.Background()
	guarded := NewAvatarFetcher(false)

	// The test server listens on loopback: refused whether named by IP or
	// by a hostname that resolves to it (checked at dial time, after DNS).
	port := srv.URL[strings.LastIndex(srv.URL, ":"):]
	for _, target := range []string{srv.URL + "/a.png", "http://localhost" + port + "/a.png", "http://[::ffff:127.0.0.1]" + port + "/a.png"} {
		if _, err := guarded.Fetch(ctx, target, 1024); !errors.Is(err, ErrNonPublicAddress) {
			t.Errorf("Fetch(%s) = %v, want ErrNonPublicAddress", target, err)
		}
	}

	// Redirects are refused outright while the guard is on.
	trustLoopback := newAvatarFetcher(false, func(a netip.Addr) bool { return a == netip.MustParseAddr("127.0.0.1") })
	if _, err := trustLoopback.Fetch(ctx, srv.URL+"/to-self", 1024); err == nil || !strings.Contains(err.Error(), "redirect refused") {
		t.Errorf("redirect followed: %v", err)
	}
	// Even a fetcher that follows redirects re-checks each hop's dialled
	// address: 127.0.0.1 stands in for a public host, 127.0.0.2 is private.
	following := newAvatarFetcher(true, func(a netip.Addr) bool { return a == netip.MustParseAddr("127.0.0.1") })
	if _, err := following.Fetch(ctx, srv.URL+"/to-private", 1024); !errors.Is(err, ErrNonPublicAddress) {
		t.Errorf("redirect to a private address = %v, want ErrNonPublicAddress", err)
	}

	// The allow flag permits private addresses and follows redirects.
	open := NewAvatarFetcher(true)
	for _, path := range []string{"/a.png", "/to-self"} {
		a, err := open.Fetch(ctx, srv.URL+path, 1024)
		if err != nil {
			t.Fatalf("allowed Fetch(%s): %v", path, err)
		}
		if a.ContentType != "image/png" || string(a.Bytes) != "\x89PNG fake" {
			t.Fatalf("avatar = %q %q", a.ContentType, a.Bytes)
		}
	}
}

func TestAvatarLimits(t *testing.T) {
	srv := avatarServer(t)
	ctx := context.Background()
	f := NewAvatarFetcher(true)
	cases := map[string]string{
		"/big.png": "exceeds byte limit",
		"/page":    "expected image content type",
		"/missing": "status 404",
	}
	for path, want := range cases {
		if _, err := f.Fetch(ctx, srv.URL+path, 1024); err == nil || !strings.Contains(err.Error(), want) {
			t.Errorf("Fetch(%s) = %v, want %q", path, err, want)
		}
	}
	for _, bad := range []string{"file:///etc/passwd", "gopher://x/", "not a url"} {
		if _, err := f.Fetch(ctx, bad, 1024); err == nil {
			t.Errorf("Fetch(%q) succeeded", bad)
		}
	}
}

func TestIsPublicAddress(t *testing.T) {
	cases := map[string]bool{
		"8.8.8.8":              true,
		"2606:4700::1111":      true,
		"127.0.0.1":            false,
		"10.1.2.3":             false,
		"172.31.0.1":           false,
		"192.168.1.1":          false,
		"100.64.0.1":           false,
		"169.254.169.254":      false,
		"0.0.0.0":              false,
		"224.0.0.1":            false,
		"::1":                  false,
		"::":                   false,
		"fd00::1":              false,
		"fe80::1":              false,
		"::ffff:127.0.0.1":     false,
		"::ffff:7f00:1":        false,
		"::ffff:8.8.8.8":       true,
		"ff02::1":              false,
		"255.255.255.255":      false,
		"198.18.0.1":           false,
		"192.0.0.8":            false,
		"2001:4860:4860::8888": true,
	}
	for in, want := range cases {
		if got := IsPublicAddress(netip.MustParseAddr(in)); got != want {
			t.Errorf("IsPublicAddress(%s) = %v, want %v", in, got, want)
		}
	}
}
