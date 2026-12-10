package httpx

import (
	"fmt"
	"net/http"
	"sort"
	"strings"
)

// HandlerFunc is an http.HandlerFunc that reports failure by returning an
// error instead of writing one. Return an *Error for an API error; anything
// else becomes a logged 500. A handler that has started writing the body must
// return nil.
type HandlerFunc func(w http.ResponseWriter, r *http.Request) error

// Middleware wraps a handler. Route middleware runs in the order given:
// the first one listed is outermost.
type Middleware func(next HandlerFunc) HandlerFunc

// Route is one registered operation.
type Route struct {
	// OperationID matches the operationId in api/openapi.yaml.
	OperationID string
	Method      string
	// Path is relative to the router's prefix, in net/http pattern syntax
	// with {name} parameters.
	Path string
	// Pattern is the full ServeMux pattern.
	Pattern string
}

// Router is the API route table: an http.ServeMux plus the registry of
// operation ids, which tests compare against the OpenAPI document so the
// spec and the server cannot drift apart.
type Router struct {
	mux    *http.ServeMux
	prefix string
	routes *[]Route
	seen   map[string]bool
	use    []Middleware
}

// NewRouter creates a route table whose paths all start with prefix, for
// example "/api/v1".
func NewRouter(prefix string) *Router {
	return &Router{
		mux:    http.NewServeMux(),
		prefix: strings.TrimSuffix(prefix, "/"),
		routes: &[]Route{},
		seen:   map[string]bool{},
	}
}

// With returns a view of the router that applies extra middleware to the
// routes registered through it. The route table is shared.
func (rt *Router) With(mw ...Middleware) *Router {
	clone := *rt
	clone.use = append(append([]Middleware{}, rt.use...), mw...)
	return &clone
}

// RouteOption adjusts one route.
type RouteOption func(*routeConfig)

type routeConfig struct {
	maxBody    int64
	middleware []Middleware
}

// MaxBody replaces the default request body limit (DefaultMaxBody) for a
// route. Zero or less removes the limit; the handler must then bound what it
// reads itself.
func MaxBody(bytes int64) RouteOption {
	return func(c *routeConfig) { c.maxBody = bytes }
}

// Use adds middleware to one route, inside the router's own.
func Use(mw ...Middleware) RouteOption {
	return func(c *routeConfig) { c.middleware = append(c.middleware, mw...) }
}

// Handle registers an operation. operationID must be the operationId of this
// method and path in api/openapi.yaml; registering one twice panics.
//
//	r.Handle("getClip", "GET", "/clips/{clipId}", h.getClip)
//
// A GET route also answers HEAD.
func (rt *Router) Handle(operationID, method, path string, handler HandlerFunc, opts ...RouteOption) {
	if rt.seen[operationID] {
		panic(fmt.Sprintf("httpx: operation %q registered twice", operationID))
	}
	rt.seen[operationID] = true

	config := routeConfig{maxBody: DefaultMaxBody}
	for _, opt := range opts {
		opt(&config)
	}

	chain := handler
	all := append(append([]Middleware{}, rt.use...), config.middleware...)
	for i := len(all) - 1; i >= 0; i-- {
		chain = all[i](chain)
	}

	pattern := method + " " + rt.prefix + path
	*rt.routes = append(*rt.routes, Route{
		OperationID: operationID,
		Method:      method,
		Path:        path,
		Pattern:     pattern,
	})

	maxBody := config.maxBody
	rt.mux.HandleFunc(pattern, func(w http.ResponseWriter, r *http.Request) {
		if maxBody > 0 && r.Body != nil && r.Body != http.NoBody {
			r.Body = http.MaxBytesReader(w, r.Body, maxBody)
		}
		if err := chain(w, r); err != nil {
			WriteError(w, r, err)
		}
	})
}

// Mount registers a plain handler for a ServeMux pattern outside the
// operation registry: aliases, the web app, health probes. The pattern is
// used as given, without the router's prefix.
func (rt *Router) Mount(pattern string, handler HandlerFunc) {
	rt.mux.HandleFunc(pattern, func(w http.ResponseWriter, r *http.Request) {
		if err := handler(w, r); err != nil {
			WriteError(w, r, err)
		}
	})
}

// Routes lists the registered operations, sorted by operation id.
func (rt *Router) Routes() []Route {
	out := append([]Route{}, *rt.routes...)
	sort.Slice(out, func(i, j int) bool { return out[i].OperationID < out[j].OperationID })
	return out
}

// ServeHTTP dispatches to the matching route. An unknown path under the
// prefix, or a known path with the wrong method, answers with the standard
// error body rather than net/http's plain text.
func (rt *Router) ServeHTTP(w http.ResponseWriter, r *http.Request) {
	_, pattern := rt.mux.Handler(r)
	if pattern == "" {
		rt.notFound(w, r)
		return
	}
	rt.mux.ServeHTTP(w, r)
}

func (rt *Router) notFound(w http.ResponseWriter, r *http.Request) {
	// ServeMux answers 405 itself when the path matches under another
	// method; capture that to keep the JSON error shape.
	probe := &statusProbe{header: http.Header{}}
	rt.mux.ServeHTTP(probe, r)
	if probe.status == http.StatusMethodNotAllowed {
		if allow := probe.header.Get("Allow"); allow != "" {
			w.Header().Set("Allow", allow)
		}
		WriteError(w, r, NewError(http.StatusMethodNotAllowed, "method_not_allowed", "Method not allowed"))
		return
	}
	WriteError(w, r, NotFound())
}

type statusProbe struct {
	header http.Header
	status int
}

func (p *statusProbe) Header() http.Header { return p.header }
func (p *statusProbe) WriteHeader(status int) {
	if p.status == 0 {
		p.status = status
	}
}
func (p *statusProbe) Write(b []byte) (int, error) {
	if p.status == 0 {
		p.status = http.StatusOK
	}
	return len(b), nil
}
