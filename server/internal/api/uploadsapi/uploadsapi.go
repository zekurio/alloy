// Package uploadsapi serves the clip upload lifecycle of the clips tag:
// createClip, the part/complete/cancel protocol, finalize, fail, and the two
// in-request media edits (screenshot replacement and poster pick).
package uploadsapi

import (
	"net/http"
	"strconv"
	"time"

	"github.com/zekurio/alloy/server/internal/auth"
	"github.com/zekurio/alloy/server/internal/httpx"
	"github.com/zekurio/alloy/server/internal/storage"
	"github.com/zekurio/alloy/server/internal/uploads"
)

// Deps are the handlers' dependencies.
type Deps struct {
	Sessions *auth.Sessions
	Uploads  *uploads.Service
}

// API serves the upload operations.
type API struct {
	sessions *auth.Sessions
	uploads  *uploads.Service
	// Per user: each create reserves quota and a staged upload until it
	// expires, so a script could otherwise pile them up; this leaves room
	// for a queue of screenshots going up one after another.
	initiateLimit *httpx.RateLimiter
	// A poster grab runs ffmpeg in the request, outside the media worker,
	// so it is limited per IP on top of the server-wide grab ceiling.
	posterLimit *httpx.RateLimiter
}

// New builds the handlers.
func New(deps Deps) *API {
	return &API{
		sessions:      deps.Sessions,
		uploads:       deps.Uploads,
		initiateLimit: httpx.NewRateLimiter(10*time.Minute, 120),
		posterLimit:   httpx.NewRateLimiter(time.Minute, 20),
	}
}

// Register adds the operations to r.
func (a *API) Register(r *httpx.Router) {
	require := a.sessions.Require()
	byUser := a.initiateLimit.Limit(func(r *http.Request) string { return auth.ViewerID(r.Context()) })
	byIP := a.posterLimit.Limit(a.sessions.ClientIP)

	r.Handle("createClip", "POST", "/clips", a.createClip, httpx.Use(require, byUser))
	// Parts are raw bodies of up to one part size; the storage write bounds
	// the read to the part's exact size, and this caps the route as a whole.
	r.Handle("uploadClipPart", "PUT", "/clips/{clipId}/upload/parts/{partNumber}", a.uploadPart,
		httpx.Use(require), httpx.MaxBody(storage.UploadPartSize+1))
	r.Handle("completeClipUpload", "POST", "/clips/{clipId}/upload/complete", a.completeUpload, httpx.Use(require))
	r.Handle("cancelClipUpload", "DELETE", "/clips/{clipId}/upload", a.cancelUpload, httpx.Use(require))
	r.Handle("finalizeClip", "POST", "/clips/{clipId}/finalize", a.finalize, httpx.Use(require))
	r.Handle("failClipUpload", "POST", "/clips/{clipId}/fail", a.fail, httpx.Use(require))
	// The screenshot limit is an admin setting, so the body is bounded at
	// request time by the handler rather than by a fixed route limit.
	r.Handle("replaceClipImage", "PUT", "/clips/{clipId}/image", a.replaceImage,
		httpx.Use(require), httpx.MaxBody(0))
	r.Handle("setClipPoster", "POST", "/clips/{clipId}/poster", a.setPoster, httpx.Use(require, byIP))
}

type ticketJSON struct {
	ChunkSizeBytes int64      `json:"chunkSizeBytes"`
	ExpiresAt      httpx.Time `json:"expiresAt"`
}

type createClipResponse struct {
	ClipID string     `json:"clipId"`
	Ticket ticketJSON `json:"ticket"`
}

func (a *API) createClip(w http.ResponseWriter, r *http.Request) error {
	var body uploads.InitiateRequest
	if err := httpx.DecodeJSON(r, &body); err != nil {
		return err
	}
	in, err := body.Validate(a.uploads.UploadLimits())
	if err != nil {
		return err
	}
	result, err := a.uploads.Initiate(r.Context(), auth.ViewerID(r.Context()), in)
	if err != nil {
		return err
	}
	return httpx.Created(w, createClipResponse{
		ClipID: result.ClipID,
		Ticket: ticketJSON{ChunkSizeBytes: result.ChunkSizeBytes, ExpiresAt: httpx.Time(result.ExpiresAt)},
	})
}

func (a *API) uploadPart(w http.ResponseWriter, r *http.Request) error {
	clipID, err := httpx.PathUUID(r, "clipId")
	if err != nil {
		return err
	}
	partNumber, err := strconv.ParseInt(r.PathValue("partNumber"), 10, 64)
	if err != nil || partNumber < 1 || partNumber > 1<<53-1 {
		return httpx.ValidationFailed("path parameters", httpx.Issue{Path: "partNumber", Message: "Expected a positive integer"})
	}
	var body = r.Body
	if body == http.NoBody {
		body = nil
	}
	if err := a.uploads.WritePart(r.Context(), clipID, auth.ViewerID(r.Context()), partNumber, r.ContentLength, body); err != nil {
		return err
	}
	return httpx.NoContent(w)
}

func (a *API) completeUpload(w http.ResponseWriter, r *http.Request) error {
	clipID, err := httpx.PathUUID(r, "clipId")
	if err != nil {
		return err
	}
	if err := a.uploads.CompleteUpload(r.Context(), clipID, auth.ViewerID(r.Context())); err != nil {
		return err
	}
	return httpx.NoContent(w)
}

func (a *API) cancelUpload(w http.ResponseWriter, r *http.Request) error {
	clipID, err := httpx.PathUUID(r, "clipId")
	if err != nil {
		return err
	}
	if err := a.uploads.CancelUpload(r.Context(), clipID, auth.ViewerID(r.Context())); err != nil {
		return err
	}
	return httpx.NoContent(w)
}

func (a *API) finalize(w http.ResponseWriter, r *http.Request) error {
	clipID, err := httpx.PathUUID(r, "clipId")
	if err != nil {
		return err
	}
	clip, err := a.uploads.Finalize(r.Context(), clipID, &auth.Viewer(r.Context()).User)
	if err != nil {
		return err
	}
	return httpx.OK(w, clip)
}

func (a *API) fail(w http.ResponseWriter, r *http.Request) error {
	clipID, err := httpx.PathUUID(r, "clipId")
	if err != nil {
		return err
	}
	if err := a.uploads.Fail(r.Context(), clipID, &auth.Viewer(r.Context()).User); err != nil {
		return err
	}
	return httpx.NoContent(w)
}

func (a *API) replaceImage(w http.ResponseWriter, r *http.Request) error {
	clipID, err := httpx.PathUUID(r, "clipId")
	if err != nil {
		return err
	}
	q := httpx.NewQuery(r)
	sourceVersion := q.String("sourceVersion", "")
	v := q.Validator()
	if v.Check(sourceVersion != "", "sourceVersion", "Required") {
		v.Check(len(sourceVersion) <= 128, "sourceVersion", "Must be at most 128 characters")
	}
	if err := q.Err(); err != nil {
		return err
	}
	// A declared length past the limit is refused before any check that
	// reads the database; the streaming copy catches one that lies.
	if limit := a.uploads.ImageBodyLimit(); r.ContentLength > limit {
		return httpx.PayloadTooLarge("Request body is too large")
	}
	var body = r.Body
	if body == http.NoBody {
		body = nil
	}
	clip, err := a.uploads.ReplaceImage(r.Context(), clipID, &auth.Viewer(r.Context()).User, uploads.ImageEdit{
		SourceVersion: sourceVersion,
		ContentType:   r.Header.Get("Content-Type"),
		ContentLength: r.ContentLength,
		Body:          body,
	})
	if err != nil {
		return err
	}
	return httpx.OK(w, clip)
}

type posterRequest struct {
	TimeMs httpx.Optional[int64] `json:"timeMs"`
}

func (a *API) setPoster(w http.ResponseWriter, r *http.Request) error {
	clipID, err := httpx.PathUUID(r, "clipId")
	if err != nil {
		return err
	}
	var body posterRequest
	if err := httpx.DecodeJSON(r, &body); err != nil {
		return err
	}
	v := httpx.NewValidator("request body")
	if v.Check(body.TimeMs.Set && !body.TimeMs.Null, "timeMs", "Required") {
		v.Check(body.TimeMs.Value >= 0, "timeMs", "Must be at least 0")
	}
	if err := v.Err(); err != nil {
		return err
	}
	clip, err := a.uploads.SetPoster(r.Context(), clipID, &auth.Viewer(r.Context()).User, body.TimeMs.Value)
	if err != nil {
		return err
	}
	return httpx.OK(w, clip)
}
