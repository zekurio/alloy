package adminapi

import (
	"context"
	"net/http"

	"github.com/zekurio/alloy/server/internal/config"
	"github.com/zekurio/alloy/server/internal/httpx"
	"github.com/zekurio/alloy/server/internal/media"
)

// Request bodies here only shape the input; the config store validates the
// merged section, so cross-field rules see it as it would be saved.

func (a *API) getConfig(w http.ResponseWriter, r *http.Request) error {
	return httpx.OK(w, a.deps.Config.AdminConfig())
}

// saveConfig decodes a body into Req and answers with what save returns.
func saveConfig[Req any](w http.ResponseWriter, r *http.Request, save func(context.Context, Req) (config.AdminConfig, error)) error {
	var req Req
	if err := httpx.DecodeJSON(r, &req); err != nil {
		return err
	}
	out, err := save(r.Context(), req)
	if err != nil {
		return err
	}
	return httpx.OK(w, out)
}

func (a *API) replaceUploadLimits(w http.ResponseWriter, r *http.Request) error {
	return saveConfig(w, r, a.deps.Config.ReplaceUploadLimits)
}

func (a *API) replaceLimits(w http.ResponseWriter, r *http.Request) error {
	return saveConfig(w, r, a.deps.Config.ReplaceLimits)
}

// updateAuthConfig snapshots, validates, checks for lockout and saves under
// the same lock as every user change that can remove admin access.
func (a *API) updateAuthConfig(w http.ResponseWriter, r *http.Request) error {
	return saveConfig(w, r, func(ctx context.Context, req config.AuthRequest) (out config.AdminConfig, err error) {
		err = a.deps.WithAdminAccess(ctx, func() error {
			out, err = a.deps.Config.UpdateAuth(ctx, req, a.deps.Lockout)
			return err
		})
		return out, err
	})
}

func (a *API) replaceOIDCConfig(w http.ResponseWriter, r *http.Request) error {
	return saveConfig(w, r, func(ctx context.Context, req config.OIDCRequest) (out config.AdminConfig, err error) {
		err = a.deps.WithAdminAccess(ctx, func() error {
			out, err = a.deps.Config.ReplaceOIDC(ctx, req, a.deps.Lockout)
			return err
		})
		return out, err
	})
}

func (a *API) updateAppearanceConfig(w http.ResponseWriter, r *http.Request) error {
	return saveConfig(w, r, a.deps.Config.UpdateAppearance)
}

func (a *API) updateTranscodingConfig(w http.ResponseWriter, r *http.Request) error {
	return saveConfig(w, r, func(ctx context.Context, req config.TranscodingRequest) (config.AdminConfig, error) {
		return a.deps.Config.UpdateTranscoding(ctx, req, a.deps.TranscodingHook)
	})
}

// transcodingCapabilities is the TranscodingCapabilities schema.
type transcodingCapabilities struct {
	FFmpegPath string               `json:"ffmpegPath"`
	Version    *string              `json:"version"`
	Jellyfin   bool                 `json:"jellyfin"`
	ProbedAt   httpx.Time           `json:"probedAt"`
	Encoders   []media.EncoderProbe `json:"encoders"`
}

// getTranscodingCapabilities probes against the configured VAAPI device;
// only refresh=true forces a new probe, any other value is ignored.
func (a *API) getTranscodingCapabilities(w http.ResponseWriter, r *http.Request) error {
	refresh := r.URL.Query().Get("refresh") == "true"
	caps, err := a.deps.Media.ProbeCapabilities(r.Context(), a.deps.Config.Transcoding().VAAPIDevice, refresh)
	if err != nil {
		return err
	}
	encoders := caps.Encoders
	if encoders == nil {
		encoders = []media.EncoderProbe{}
	}
	return httpx.OK(w, transcodingCapabilities{
		FFmpegPath: caps.FFmpegPath,
		Version:    caps.Version,
		Jellyfin:   caps.Jellyfin,
		ProbedAt:   httpx.Time(caps.ProbedAt),
		Encoders:   encoders,
	})
}
