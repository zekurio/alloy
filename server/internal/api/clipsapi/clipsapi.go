// Package clipsapi serves the clip resource operations of the clips tag
// outside the upload lifecycle: read, update, delete, trim, re-encode,
// reannounce, views, queue dismissal, and the upload-queue event stream.
package clipsapi

import (
	"log/slog"
	"net/http"
	"time"

	"github.com/jackc/pgx/v5/pgxpool"

	"github.com/zekurio/alloy/server/internal/auth"
	"github.com/zekurio/alloy/server/internal/clipops"
	"github.com/zekurio/alloy/server/internal/clips"
	"github.com/zekurio/alloy/server/internal/httpx"
)

// HeartbeatInterval is how long an idle event stream waits before sending a
// heartbeat, and how often a stream re-checks its session.
const HeartbeatInterval = 25 * time.Second

// Deps is what the handlers need.
type Deps struct {
	Pool     *pgxpool.Pool
	Sessions *auth.Sessions
	Clips    *clips.Store
	Hub      *clips.Hub
	Ops      *clipops.Service
	// Shutdown is closed when the server starts shutting down. Open event
	// streams end then; http.Server.Shutdown does not cancel the contexts
	// of requests in flight, so without it a stream would hold shutdown
	// until the grace period runs out.
	Shutdown <-chan struct{}
	// Heartbeat overrides HeartbeatInterval; zero means the default. Tests
	// set it.
	Heartbeat time.Duration
	// MaxStreams overrides MaxEventStreamsPerUser; zero means the default.
	// Tests set it.
	MaxStreams int
	Log        *slog.Logger
}

// API holds the handlers.
type API struct {
	pool      *pgxpool.Pool
	sessions  *auth.Sessions
	clips     *clips.Store
	hub       *clips.Hub
	ops       *clipops.Service
	shutdown  <-chan struct{}
	heartbeat time.Duration
	log       *slog.Logger

	viewLimit       *httpx.RateLimiter
	reEncodeLimit   *httpx.RateLimiter
	reannounceLimit *httpx.RateLimiter
	streams         *httpx.ConcurrencyLimiter
}

// New builds the handlers.
func New(d Deps) *API {
	heartbeat := d.Heartbeat
	if heartbeat <= 0 {
		heartbeat = HeartbeatInterval
	}
	maxStreams := d.MaxStreams
	if maxStreams <= 0 {
		maxStreams = MaxEventStreamsPerUser
	}
	return &API{
		pool:      d.Pool,
		sessions:  d.Sessions,
		clips:     d.Clips,
		hub:       d.Hub,
		ops:       d.Ops,
		shutdown:  d.Shutdown,
		heartbeat: heartbeat,
		log:       d.Log.With("scope", "clips"),
		viewLimit: httpx.NewRateLimiter(clipops.AnonymousViewWindow, clipops.AnonymousViewMax),
		// Re-encode is non-destructive but enqueues real transcode work.
		reEncodeLimit:   httpx.NewRateLimiter(time.Minute, 10),
		reannounceLimit: httpx.NewRateLimiter(time.Minute, 3),
		streams:         httpx.NewConcurrencyLimiter(maxStreams, eventStreamRetryAfterSec),
	}
}

// Register adds the operations to r.
func (a *API) Register(r *httpx.Router) {
	require := httpx.Use(a.sessions.Require())
	r.Handle("getClip", http.MethodGet, "/clips/{clipId}", a.getClip)
	r.Handle("updateClip", http.MethodPatch, "/clips/{clipId}", a.updateClip, require)
	r.Handle("deleteClip", http.MethodDelete, "/clips/{clipId}", a.deleteClip, require)
	r.Handle("trimClip", http.MethodPost, "/clips/{clipId}/trim", a.trimClip, require)
	r.Handle("reEncodeClip", http.MethodPost, "/clips/{clipId}/re-encode", a.reEncodeClip,
		require, httpx.Use(a.reEncodeLimit.Limit(a.clientIP)))
	r.Handle("reannounceClip", http.MethodPost, "/clips/{clipId}/reannounce", a.reannounceClip,
		httpx.Use(a.sessions.RequireAdmin(), a.reannounceLimit.Limit(a.clientIP)))
	r.Handle("recordClipView", http.MethodPost, "/clips/{clipId}/views", a.recordClipView)
	r.Handle("dismissClipFromQueue", http.MethodPost, "/clips/{clipId}/queue-dismissal", a.dismissClipFromQueue, require)
	r.Handle("streamClipQueueEvents", http.MethodGet, "/me/clip-queue/events", a.streamClipQueueEvents,
		require, httpx.Use(a.streams.Limit(viewerID)))
}

// clientIP keys the per-IP limiters. Peers without a usable address share
// one bucket rather than going unlimited, as in the legacy server.
func (a *API) clientIP(r *http.Request) string {
	if ip := a.sessions.ClientIP(r); ip != "" {
		return ip
	}
	return "unknown"
}

func (a *API) getClip(w http.ResponseWriter, r *http.Request) error {
	id, err := httpx.PathUUID(r, "clipId")
	if err != nil {
		return err
	}
	session, err := a.sessions.Get(r)
	if err != nil {
		return err
	}
	var viewer *auth.User
	if session != nil {
		viewer = &session.User
	}
	c, _, err := a.clips.Get(r.Context(), id, viewer, clips.PolicyMetadata)
	if err != nil {
		return err
	}
	return httpx.OK(w, c)
}

func (a *API) updateClip(w http.ResponseWriter, r *http.Request) error {
	id, err := httpx.PathUUID(r, "clipId")
	if err != nil {
		return err
	}
	var body clipops.UpdateRequest
	if err := httpx.DecodeJSON(r, &body); err != nil {
		return err
	}
	c, err := a.ops.Update(r.Context(), &auth.Viewer(r.Context()).User, id, body)
	if err != nil {
		return err
	}
	return httpx.OK(w, c)
}

func (a *API) deleteClip(w http.ResponseWriter, r *http.Request) error {
	id, err := httpx.PathUUID(r, "clipId")
	if err != nil {
		return err
	}
	if err := a.ops.Delete(r.Context(), &auth.Viewer(r.Context()).User, id); err != nil {
		return err
	}
	return httpx.NoContent(w)
}

func (a *API) trimClip(w http.ResponseWriter, r *http.Request) error {
	id, err := httpx.PathUUID(r, "clipId")
	if err != nil {
		return err
	}
	var body clipops.TrimRequest
	if err := httpx.DecodeJSON(r, &body); err != nil {
		return err
	}
	c, err := a.ops.Trim(r.Context(), &auth.Viewer(r.Context()).User, id, body)
	if err != nil {
		return err
	}
	return httpx.OK(w, c)
}

func (a *API) reEncodeClip(w http.ResponseWriter, r *http.Request) error {
	id, err := httpx.PathUUID(r, "clipId")
	if err != nil {
		return err
	}
	c, err := a.ops.ReEncode(r.Context(), &auth.Viewer(r.Context()).User, id)
	if err != nil {
		return err
	}
	return httpx.OK(w, c)
}

func (a *API) reannounceClip(w http.ResponseWriter, r *http.Request) error {
	id, err := httpx.PathUUID(r, "clipId")
	if err != nil {
		return err
	}
	if err := a.ops.Reannounce(r.Context(), id); err != nil {
		return err
	}
	return httpx.NoContent(w)
}

func (a *API) recordClipView(w http.ResponseWriter, r *http.Request) error {
	id, err := httpx.PathUUID(r, "clipId")
	if err != nil {
		return err
	}
	session, err := a.sessions.Get(r)
	if err != nil {
		return err
	}
	var cookie string
	if c, err := r.Cookie(clipops.ViewerCookie); err == nil {
		cookie = c.Value
	}
	viewer := clipops.ResolveViewer(session, cookie)
	// Counted before the access check, so a 404 still uses up the budget.
	if viewer.UserID == nil {
		if ok, retryAfter := a.viewLimit.Allow(a.clientIP(r)); !ok {
			return httpx.TooManyRequests(retryAfter)
		}
	}
	var active *auth.User
	if session != nil {
		active = &session.User
	}
	if err := a.ops.RecordView(r.Context(), id, viewer, active); err != nil {
		return err
	}
	if viewer.CookieToSet != "" {
		http.SetCookie(w, &http.Cookie{
			Name:     clipops.ViewerCookie,
			Value:    viewer.CookieToSet,
			Path:     "/",
			MaxAge:   int(clipops.ViewerCookieMaxAge / time.Second),
			HttpOnly: true,
			Secure:   a.sessions.Cookies().Secure,
			SameSite: http.SameSiteLaxMode,
		})
	}
	return httpx.NoContent(w)
}

func (a *API) dismissClipFromQueue(w http.ResponseWriter, r *http.Request) error {
	id, err := httpx.PathUUID(r, "clipId")
	if err != nil {
		return err
	}
	if err := a.ops.DismissFromQueue(r.Context(), auth.ViewerID(r.Context()), id); err != nil {
		return err
	}
	return httpx.NoContent(w)
}
