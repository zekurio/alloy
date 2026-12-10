package oidc

import (
	"net/url"
)

// Query keys the web app reads after a redirect.
const (
	ErrorQueryKey      = "oauth_error"
	WelcomeQueryKey    = "welcome"
	LinkQueryKey       = "link"
	ReactivateQueryKey = "reactivate"
)

// ErrUntrustedCallbackURL: a callbackURL outside the trusted origins
// (400 untrusted_callback_url).
var ErrUntrustedCallbackURL = &Error{Stage: StageConfig, Message: "OAuth callback URL is not trusted."}

// NormalizeCallbackURL resolves a requested callbackURL against
// publicServerURL, drops its fragment, and requires its origin to be
// publicServerURL's or one of trustedOrigins. Empty means publicServerURL.
// A value that does not parse is untrusted too.
func NormalizeCallbackURL(value, publicServerURL string, trustedOrigins []string) (string, error) {
	if value == "" {
		return publicServerURL, nil
	}
	base, err := parseURL(publicServerURL)
	if err != nil {
		return "", ErrUntrustedCallbackURL
	}
	ref, err := url.Parse(value)
	if err != nil {
		return "", ErrUntrustedCallbackURL
	}
	u, err := parseURL(base.ResolveReference(ref).String())
	if err != nil || !isHTTPScheme(u.Scheme) {
		return "", ErrUntrustedCallbackURL
	}
	u.Fragment, u.RawFragment = "", ""
	allowed := origin(u) == origin(base)
	for _, trusted := range trustedOrigins {
		if t, err := parseURL(trusted); err == nil && origin(t) == origin(u) {
			allowed = true
		}
	}
	if !allowed {
		return "", ErrUntrustedCallbackURL
	}
	return u.String(), nil
}

// withQuery returns raw with key set to value, or raw unchanged if it does
// not parse (callers pass URLs this package normalised).
func withQuery(raw string, edit func(u *url.URL, q url.Values)) string {
	u, err := url.Parse(raw)
	if err != nil {
		return raw
	}
	q := u.Query()
	edit(u, q)
	u.RawQuery = q.Encode()
	return u.String()
}

// CallbackURLWithError adds oauth_error to the callback URL. A failed link
// keeps the user signed in, so link mode (and setup, where /login redirects
// to /setup) sends them back to where they started.
func CallbackURLWithError(callbackURL, message string) string {
	return withQuery(callbackURL, func(_ *url.URL, q url.Values) { q.Set(ErrorQueryKey, message) })
}

// LoginURLWithError is the login page on the callback's origin with
// oauth_error. A failed sign-in leaves the visitor logged out, so the
// original callback (typically the home feed) is the wrong target: on
// instances that require auth to browse it bounces to /login and drops the
// parameter, swallowing the toast.
func LoginURLWithError(callbackURL, message string) string {
	return withQuery(callbackURL, func(u *url.URL, q url.Values) {
		u.Path, u.RawPath, u.Fragment, u.RawFragment = "/login", "", "", ""
		clear(q)
		q.Set(ErrorQueryKey, message)
	})
}

// FallbackErrorRedirect is the login page on publicServerURL with
// oauth_error, for failures before the stored callback URL is known.
func FallbackErrorRedirect(publicServerURL, message string) string {
	return LoginURLWithError(publicServerURL, message)
}

// CallbackURLWithWelcome opens the profile setup prompt on the first page
// after sign-up. The value is "true", not "1": the web router JSON-parses
// query values and reads the flag as a boolean.
func CallbackURLWithWelcome(callbackURL string) string {
	return withQuery(callbackURL, func(_ *url.URL, q url.Values) { q.Set(WelcomeQueryKey, "true") })
}

// LoginURLWithAccountReactivation sends the owner of a disabled account to
// the login page to reactivate it, returning to callbackURL afterwards.
func LoginURLWithAccountReactivation(callbackURL string) string {
	return loginURLReturningTo(callbackURL, ReactivateQueryKey)
}

// LoginURLWithLink sends the user to sign in and link the pending OIDC
// identity from there.
func LoginURLWithLink(callbackURL string) string {
	return loginURLReturningTo(callbackURL, LinkQueryKey)
}

func loginURLReturningTo(callbackURL, flag string) string {
	callback, err := url.Parse(callbackURL)
	if err != nil {
		return callbackURL
	}
	login := url.URL{Scheme: callback.Scheme, Host: callback.Host, Path: "/login"}
	q := url.Values{}
	q.Set(flag, "true")
	redirect := callback.EscapedPath()
	if redirect == "" {
		redirect = "/"
	}
	if callback.RawQuery != "" {
		redirect += "?" + callback.RawQuery
	}
	if redirect != "/" {
		q.Set("redirect", redirect)
	}
	login.RawQuery = q.Encode()
	return login.String()
}
