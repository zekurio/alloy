// Package server is the composition root: it builds every subsystem from the
// environment, registers the API routes, and runs the HTTP server and the
// background workers until shutdown.
package server

import (
	"context"
	"errors"
	"fmt"
	"log/slog"
	"net"
	"net/http"
	"strconv"
	"time"

	"github.com/jackc/pgx/v5/pgxpool"

	"github.com/zekurio/alloy/server/internal/auth"
	"github.com/zekurio/alloy/server/internal/db"
	"github.com/zekurio/alloy/server/internal/env"
	"github.com/zekurio/alloy/server/internal/httpx"
	"github.com/zekurio/alloy/server/migrations"
)

// APIPrefix is the base path of every versioned operation.
const APIPrefix = "/api/v1"

// App holds the long-lived subsystems.
type App struct {
	Env      *env.Env
	Log      *slog.Logger
	DB       *pgxpool.Pool
	Sessions *auth.Sessions
	Router   *httpx.Router
}

// New connects to the database, applies migrations, and builds the app.
func New(ctx context.Context, e *env.Env, log *slog.Logger) (*App, error) {
	applied, err := db.Migrate(ctx, e.DatabaseURL, migrations.FS)
	if err != nil {
		return nil, err
	}
	for _, tag := range applied {
		log.Info("applied migration " + tag)
	}

	pool, err := db.Open(ctx, e.DatabaseURL, e.DBPoolMax)
	if err != nil {
		return nil, err
	}

	ips := httpx.NewClientIPResolver(e.TrustedProxies, log.With("scope", "server"))
	secureCookies := e.Production || len(e.PublicServerURL) >= 6 && e.PublicServerURL[:6] == "https:"
	app := &App{
		Env:      e,
		Log:      log,
		DB:       pool,
		Sessions: auth.NewSessions(pool, ips, secureCookies),
		Router:   httpx.NewRouter(APIPrefix),
	}
	app.routes()
	return app, nil
}

// Close releases the app's resources.
func (a *App) Close() {
	a.DB.Close()
}

func (a *App) routes() {
	a.Router.Mount("GET /health", func(w http.ResponseWriter, r *http.Request) error {
		return httpx.OK(w, map[string]string{"status": "ok"})
	})
}

// Handler returns the full HTTP handler: the middleware every request passes
// through, around the route table.
func (a *App) Handler() http.Handler {
	var handler http.Handler = a.Router
	handler = a.Sessions.Attach(handler)
	handler = httpx.PrivateByDefault(handler)
	handler = httpx.CSRF(a.Env.TrustedOrigins, handler)
	handler = httpx.SecureHeaders(handler)
	handler = httpx.CORS(a.Env.TrustedOrigins, handler)
	handler = httpx.Observe(a.Log, handler)
	return handler
}

// Run serves until ctx is cancelled, then shuts down gracefully.
func (a *App) Run(ctx context.Context) error {
	log := a.Log.With("scope", "server")
	server := &http.Server{
		Handler:           a.Handler(),
		ReadHeaderTimeout: 10 * time.Second,
		IdleTimeout:       2 * time.Minute,
		ErrorLog:          slog.NewLogLogger(log.Handler(), slog.LevelWarn),
	}
	listener, err := net.Listen("tcp", ":"+strconv.Itoa(a.Env.Port))
	if err != nil {
		return fmt.Errorf("listen on port %d: %w", a.Env.Port, err)
	}
	log.Info("listening on " + listener.Addr().String())

	serveErr := make(chan error, 1)
	go func() { serveErr <- server.Serve(listener) }()

	select {
	case err := <-serveErr:
		return err
	case <-ctx.Done():
	}

	shutdownCtx, cancel := context.WithTimeout(context.Background(), shutdownGrace)
	defer cancel()
	if err := server.Shutdown(shutdownCtx); err != nil {
		log.Warn("forcing shutdown after graceful deadline")
		server.Close() //nolint:errcheck
	}
	if err := <-serveErr; err != nil && !errors.Is(err, http.ErrServerClosed) {
		return err
	}
	return nil
}

// A stopping media run first waits for ffmpeg to exit, then records which of
// its objects to delete; exiting sooner strands them.
const shutdownGrace = 20 * time.Second
