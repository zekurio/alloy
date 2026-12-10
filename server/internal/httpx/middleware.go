package httpx

import (
	"context"
	"crypto/rand"
	"encoding/hex"
	"fmt"
	"io"
	"log/slog"
	"net/http"
	"regexp"
	"runtime/debug"
	"strings"
	"time"
)

type contextKey int

const (
	requestIDKey contextKey = iota
	loggerKey
)

// RequestID returns the id assigned to the request, or "".
func RequestID(ctx context.Context) string {
	id, _ := ctx.Value(requestIDKey).(string)
	return id
}

// Logger returns the request-scoped logger, which tags records with the
// request id.
func Logger(ctx context.Context) *slog.Logger { return logger(ctx) }

func logger(ctx context.Context) *slog.Logger {
	if l, ok := ctx.Value(loggerKey).(*slog.Logger); ok {
		return l
	}
	return slog.Default()
}

var requestIDPattern = regexp.MustCompile(`^[\w-]{1,64}$`)

func newRequestID() string {
	var raw [4]byte
	rand.Read(raw[:]) //nolint:errcheck // never fails on supported platforms
	return hex.EncodeToString(raw[:])
}

// statusWriter records the status for the access log. It forwards Flush and
// exposes Unwrap so http.ResponseController reaches the real writer (SSE,
// sendfile through io.ReaderFrom).
type statusWriter struct {
	http.ResponseWriter
	status int
}

func (w *statusWriter) WriteHeader(status int) {
	if w.status == 0 {
		w.status = status
	}
	w.ResponseWriter.WriteHeader(status)
}

func (w *statusWriter) Write(b []byte) (int, error) {
	if w.status == 0 {
		w.status = http.StatusOK
	}
	return w.ResponseWriter.Write(b)
}

func (w *statusWriter) Unwrap() http.ResponseWriter { return w.ResponseWriter }

// ReadFrom keeps net/http's sendfile path: io.Copy from a file to the
// response looks for io.ReaderFrom on the writer it is given.
func (w *statusWriter) ReadFrom(src io.Reader) (int64, error) {
	if w.status == 0 {
		w.status = http.StatusOK
	}
	return readFrom(w.ResponseWriter, src)
}

func readFrom(w http.ResponseWriter, src io.Reader) (int64, error) {
	if rf, ok := w.(io.ReaderFrom); ok {
		return rf.ReadFrom(src)
	}
	// Hide any ReadFrom on w so io.Copy does not recurse.
	return io.Copy(struct{ io.Writer }{w}, src)
}

// Observe is the outermost wrapper: it assigns the request id (reusing a
// well-formed X-Request-Id), attaches the request logger, writes one access
// log line per request, and turns a panic into a logged 500.
func Observe(log *slog.Logger, next http.Handler) http.Handler {
	access := log.With("scope", "http")
	return http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		start := time.Now()
		id := r.Header.Get("X-Request-Id")
		if !requestIDPattern.MatchString(id) {
			id = newRequestID()
		}
		w.Header().Set("X-Request-Id", id)

		ctx := context.WithValue(r.Context(), requestIDKey, id)
		ctx = context.WithValue(ctx, loggerKey, log.With("req", id))
		r = r.WithContext(ctx)

		sw := &statusWriter{ResponseWriter: w}
		defer func() {
			if recovered := recover(); recovered != nil {
				// http.ErrAbortHandler is how a handler deliberately drops
				// the connection; let net/http handle it.
				if recovered == http.ErrAbortHandler {
					panic(recovered)
				}
				logger(ctx).Error("panic in request handler",
					"panic", fmt.Sprint(recovered), "stack", string(debug.Stack()))
				if sw.status == 0 {
					WriteError(sw, r, Internal(fmt.Errorf("panic: %v", recovered)))
				}
			}
			status := sw.status
			if status == 0 {
				status = http.StatusOK
			}
			access.LogAttrs(ctx, slog.LevelInfo, "",
				slog.String("method", r.Method),
				slog.String("path", r.URL.Path),
				slog.Int("status", status),
				slog.Int64("ms", time.Since(start).Milliseconds()),
				slog.String("req", id),
			)
		}()
		next.ServeHTTP(sw, r)
	})
}

// CORS answers cross-origin requests from the trusted origins, with
// credentials. Other origins get no CORS headers, so browsers block them.
func CORS(trustedOrigins []string, next http.Handler) http.Handler {
	trusted := make(map[string]bool, len(trustedOrigins))
	for _, origin := range trustedOrigins {
		trusted[origin] = true
	}
	return http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		origin := r.Header.Get("Origin")
		if origin == "" {
			next.ServeHTTP(w, r)
			return
		}
		header := w.Header()
		header.Add("Vary", "Origin")
		if trusted[origin] {
			header.Set("Access-Control-Allow-Origin", origin)
			header.Set("Access-Control-Allow-Credentials", "true")
		}
		if r.Method == http.MethodOptions && r.Header.Get("Access-Control-Request-Method") != "" {
			if trusted[origin] {
				header.Set("Access-Control-Allow-Methods", "GET,HEAD,PUT,POST,DELETE,PATCH")
				if requested := r.Header.Get("Access-Control-Request-Headers"); requested != "" {
					header.Set("Access-Control-Allow-Headers", requested)
					header.Add("Vary", "Access-Control-Request-Headers")
				}
			}
			w.WriteHeader(http.StatusNoContent)
			return
		}
		next.ServeHTTP(w, r)
	})
}

// BaseCSP is the Content-Security-Policy of every response that is not an
// app page. Storage is filesystem-only, so media stays same-origin; OAuth
// avatars and game artwork may come from external HTTPS hosts, which is why
// img-src alone allows https:. The web handler replaces it with a variant
// carrying a script nonce (see CSPWithNonce).
const BaseCSP = "default-src 'self'; script-src 'self'; style-src 'self' 'unsafe-inline'; " +
	"img-src 'self' data: blob: https:; media-src 'self' blob:; connect-src 'self'; " +
	"font-src 'self'; object-src 'none'; frame-src 'none'; frame-ancestors 'self'; " +
	"base-uri 'self'; form-action 'self'"

// CSPWithNonce is BaseCSP with a script nonce, for the app's HTML pages.
func CSPWithNonce(nonce string) string {
	return strings.Replace(BaseCSP, "script-src 'self'", "script-src 'self' 'nonce-"+nonce+"'", 1)
}

// SecureHeaders sets the security headers of every response. TLS and HSTS are
// the reverse proxy's job. COOP, CORP and Origin-Agent-Cluster stay off so
// OAuth popups and cross-origin media embeds keep working.
//
// Referrer-Policy is same-origin, not no-referrer: the Fetch spec applies the
// referrer policy to the Origin header too, so under no-referrer browsers send
// "Origin: null" even on same-origin POSTs, which the CSRF check would reject.
func SecureHeaders(next http.Handler) http.Handler {
	return http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		header := w.Header()
		header.Set("Content-Security-Policy", BaseCSP)
		header.Set("Referrer-Policy", "same-origin")
		header.Set("X-Content-Type-Options", "nosniff")
		header.Set("X-DNS-Prefetch-Control", "off")
		header.Set("X-Download-Options", "noopen")
		header.Set("X-Frame-Options", "SAMEORIGIN")
		header.Set("X-Permitted-Cross-Domain-Policies", "none")
		header.Set("X-XSS-Protection", "0")
		next.ServeHTTP(w, r)
	})
}

// CSRF rejects state-changing requests that do not come from our own pages
// or a trusted origin. There is no token: the browser attests the source.
//
// Sec-Fetch-Site is a forbidden header name (page script can never set it),
// so "same-origin" is proof the request came from our pages. It is checked
// before Origin because browsers serialize Origin as "null" on some
// legitimate same-origin posts.
func CSRF(trustedOrigins []string, next http.Handler) http.Handler {
	trusted := make(map[string]bool, len(trustedOrigins))
	for _, origin := range trustedOrigins {
		trusted[origin] = true
	}
	return http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		switch r.Method {
		case http.MethodPost, http.MethodPut, http.MethodPatch, http.MethodDelete:
		default:
			next.ServeHTTP(w, r)
			return
		}
		switch r.Header.Get("Sec-Fetch-Site") {
		case "same-origin":
			next.ServeHTTP(w, r)
			return
		case "cross-site", "none":
			WriteError(w, r, Forbidden())
			return
		}
		if origin := r.Header.Get("Origin"); origin != "" && !trusted[origin] {
			WriteError(w, r, Forbidden())
			return
		}
		next.ServeHTTP(w, r)
	})
}

// PrivateByDefault makes every API response private and uncacheable unless
// the handler sets its own Cache-Control (public clip media, game artwork,
// avatars). Leaking an authenticated response through a shared cache then
// takes a deliberate act, not an omission.
func PrivateByDefault(next http.Handler) http.Handler {
	return http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		if !isAPIPath(r.URL.Path) {
			next.ServeHTTP(w, r)
			return
		}
		next.ServeHTTP(&cacheDefaultWriter{ResponseWriter: w}, r)
	})
}

type cacheDefaultWriter struct {
	http.ResponseWriter
	applied bool
}

func (w *cacheDefaultWriter) apply() {
	if w.applied {
		return
	}
	w.applied = true
	header := w.Header()
	if header.Get("Cache-Control") == "" {
		header.Set("Cache-Control", "private, no-store")
		header.Add("Vary", "Cookie")
	}
}

func (w *cacheDefaultWriter) WriteHeader(status int) {
	w.apply()
	w.ResponseWriter.WriteHeader(status)
}

func (w *cacheDefaultWriter) Write(b []byte) (int, error) {
	w.apply()
	return w.ResponseWriter.Write(b)
}

func (w *cacheDefaultWriter) Unwrap() http.ResponseWriter { return w.ResponseWriter }

func (w *cacheDefaultWriter) ReadFrom(src io.Reader) (int64, error) {
	w.apply()
	return readFrom(w.ResponseWriter, src)
}
