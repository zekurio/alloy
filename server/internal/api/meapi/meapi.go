// Package meapi serves the account half of the `me` tag: profile fields,
// theme preferences and custom themes, storage usage, self-disable and
// reactivation, account deletion, bulk clip deletion, the clips archive,
// and the avatar and banner. Sessions, passkeys, the recovery key and
// linked accounts are another package's.
package meapi

import (
	"encoding/json"
	"fmt"
	"log/slog"
	"net/http"
	"time"
	"unicode/utf16"

	"github.com/zekurio/alloy/server/internal/accounts"
	"github.com/zekurio/alloy/server/internal/auth"
	"github.com/zekurio/alloy/server/internal/httpx"
	"github.com/zekurio/alloy/server/internal/identity"
	"github.com/zekurio/alloy/server/internal/storage"
)

// Theme writes get their own per-user limit rather than the shared auth
// bucket: they follow clicks in the theme picker, and must neither spend
// the budget that guards signing in nor be starved by it. 120 a minute
// leaves room for importing a full set of themes at once.
const (
	themeWriteWindow = time.Minute
	themeWriteMax    = 120
)

// Deps is what the handlers need.
type Deps struct {
	Sessions   *auth.Sessions
	RateLimits auth.RateLimits
	Identity   *identity.Service
	Accounts   *accounts.Service
	Log        *slog.Logger
}

// API holds the handlers.
type API struct {
	sessions   *auth.Sessions
	limits     auth.RateLimits
	identity   *identity.Service
	accounts   *accounts.Service
	log        *slog.Logger
	themeLimit httpx.Middleware
}

// New builds the handlers.
func New(d Deps) *API {
	log := d.Log
	if log == nil {
		log = slog.New(slog.DiscardHandler)
	}
	return &API{
		sessions: d.Sessions,
		limits:   d.RateLimits,
		identity: d.Identity,
		accounts: d.Accounts,
		log:      log.With("scope", "meapi"),
		themeLimit: httpx.NewRateLimiter(themeWriteWindow, themeWriteMax).Limit(func(r *http.Request) string {
			return auth.ViewerID(r.Context())
		}),
	}
}

// Register adds the routes.
func (a *API) Register(r *httpx.Router) {
	active := a.sessions.Require()
	anySession := a.sessions.RequireAny()
	standard := a.limits.Standard

	r.Handle("updateMe", http.MethodPatch, "/me", a.updateMe, httpx.Use(standard, active))
	r.Handle("deleteMe", http.MethodDelete, "/me", a.deleteMe, httpx.Use(standard, anySession))
	r.Handle("updateMyThemePreferences", http.MethodPut, "/me/theme", a.updateThemePreferences, httpx.Use(active, a.themeLimit))
	r.Handle("listMyThemes", http.MethodGet, "/me/themes", a.listThemes, httpx.Use(active))
	r.Handle("saveMyTheme", http.MethodPut, "/me/themes/{themeId}", a.saveTheme, httpx.Use(active, a.themeLimit))
	r.Handle("deleteMyTheme", http.MethodDelete, "/me/themes/{themeId}", a.deleteTheme, httpx.Use(active, a.themeLimit))
	r.Handle("getMyStorage", http.MethodGet, "/me/storage", a.getStorage, httpx.Use(active))
	r.Handle("disableMe", http.MethodPost, "/me/disable", a.disableMe, httpx.Use(active))
	r.Handle("reactivateMe", http.MethodPost, "/me/reactivate", a.reactivateMe, httpx.Use(anySession))
	r.Handle("deleteMyClips", http.MethodDelete, "/me/clips", a.deleteClips, httpx.Use(active))
	r.Handle("downloadMyClipsArchive", http.MethodGet, "/me/clips/archive", a.downloadArchive, httpx.Use(active))
	// Image bodies are bounded by the configurable role limit, which the
	// handler enforces itself.
	r.Handle("putMyAvatar", http.MethodPut, "/me/avatar", a.putAsset(storage.AssetAvatar), httpx.Use(active), httpx.MaxBody(0))
	r.Handle("deleteMyAvatar", http.MethodDelete, "/me/avatar", a.deleteAsset(storage.AssetAvatar), httpx.Use(active))
	r.Handle("putMyBanner", http.MethodPut, "/me/banner", a.putAsset(storage.AssetBanner), httpx.Use(active), httpx.MaxBody(0))
	r.Handle("deleteMyBanner", http.MethodDelete, "/me/banner", a.deleteAsset(storage.AssetBanner), httpx.Use(active))
}

func (a *API) respondUser(w http.ResponseWriter, r *http.Request, user *auth.User) error {
	out, err := a.identity.AuthUser(r.Context(), user)
	if err != nil {
		return err
	}
	return httpx.OK(w, out)
}

// jsLength is the length of s in UTF-16 code units, as the legacy body
// schema counted.
func jsLength(s string) int {
	n := 0
	for _, r := range s {
		n += utf16.RuneLen(r)
	}
	return n
}

type updateMeRequest struct {
	Username                 httpx.Optional[string] `json:"username"`
	DisplayName              httpx.Optional[string] `json:"displayName"`
	ClipAnnouncementsEnabled httpx.Optional[bool]   `json:"clipAnnouncementsEnabled"`
}

func (a *API) updateMe(w http.ResponseWriter, r *http.Request) error {
	var body updateMeRequest
	if err := httpx.DecodeJSON(r, &body); err != nil {
		return err
	}
	// The schema bounds the raw strings; the identity rules then trim and
	// check the values (invalid_username, invalid_display_name).
	v := httpx.NewValidator("request body")
	v.Check(!body.Username.Null, "username", "Expected string")
	v.Check(!body.DisplayName.Null, "displayName", "Expected string")
	v.Check(!body.ClipAnnouncementsEnabled.Null, "clipAnnouncementsEnabled", "Expected boolean")
	if username := body.Username.Ptr(); username != nil {
		n := jsLength(*username)
		v.Check(n >= identity.UsernameMinLength && n <= identity.UsernameMaxLength, "username",
			fmt.Sprintf("Must be between %d and %d characters", identity.UsernameMinLength, identity.UsernameMaxLength))
	}
	if name := body.DisplayName.Ptr(); name != nil {
		v.Check(jsLength(*name) <= identity.DisplayNameMaxLength, "displayName",
			fmt.Sprintf("Must be at most %d characters", identity.DisplayNameMaxLength))
	}
	if err := v.Err(); err != nil {
		return err
	}
	user, err := a.identity.UpdateProfile(r.Context(), auth.ViewerID(r.Context()), identity.ProfilePatch{
		Username:                 body.Username.Ptr(),
		DisplayName:              body.DisplayName.Ptr(),
		ClipAnnouncementsEnabled: body.ClipAnnouncementsEnabled.Ptr(),
	})
	if err != nil {
		return err
	}
	return a.respondUser(w, r, user)
}

func (a *API) deleteMe(w http.ResponseWriter, r *http.Request) error {
	// An account that is already gone (a concurrent delete finished first)
	// answers like a deleted one.
	if _, err := a.accounts.DeleteUserAccount(r.Context(), auth.ViewerID(r.Context()), identity.DisabledBySelf); err != nil {
		return err
	}
	a.sessions.Cookies().ClearSession(w)
	return httpx.NoContent(w)
}

func (a *API) updateThemePreferences(w http.ResponseWriter, r *http.Request) error {
	var prefs accounts.ThemePreferences
	if err := httpx.DecodeJSON(r, &prefs); err != nil {
		return err
	}
	if err := prefs.Validate(); err != nil {
		return err
	}
	raw, err := json.Marshal(prefs)
	if err != nil {
		return err
	}
	user, err := a.identity.UpdateThemePreferences(r.Context(), auth.ViewerID(r.Context()), raw)
	if err != nil {
		return err
	}
	return a.respondUser(w, r, user)
}

func (a *API) listThemes(w http.ResponseWriter, r *http.Request) error {
	themes, err := a.accounts.ListUserThemes(r.Context(), auth.ViewerID(r.Context()))
	if err != nil {
		return err
	}
	return httpx.OK(w, httpx.NewItems(themes))
}

func pathThemeID(r *http.Request) (string, error) {
	id := r.PathValue("themeId")
	if !accounts.ValidUserThemeID(id) {
		return "", httpx.ValidationFailed("path parameters", httpx.Issue{Path: "themeId", Message: "Invalid theme id"})
	}
	return id, nil
}

func (a *API) saveTheme(w http.ResponseWriter, r *http.Request) error {
	id, err := pathThemeID(r)
	if err != nil {
		return err
	}
	var raw json.RawMessage
	if err := httpx.DecodeJSON(r, &raw); err != nil {
		return err
	}
	input, err := accounts.ParseThemeInput(raw, "request body")
	if err != nil {
		return err
	}
	theme, err := a.accounts.SaveUserTheme(r.Context(), auth.ViewerID(r.Context()), id, input)
	if err != nil {
		return err
	}
	return httpx.OK(w, theme)
}

func (a *API) deleteTheme(w http.ResponseWriter, r *http.Request) error {
	id, err := pathThemeID(r)
	if err != nil {
		return err
	}
	if err := a.accounts.DeleteUserTheme(r.Context(), auth.ViewerID(r.Context()), id); err != nil {
		return err
	}
	return httpx.NoContent(w)
}

func (a *API) getStorage(w http.ResponseWriter, r *http.Request) error {
	viewer := auth.Viewer(r.Context())
	usage, err := a.accounts.StorageUsage(r.Context(), viewer.User.ID, viewer.User.StorageQuotaBytes)
	if err != nil {
		return err
	}
	return httpx.OK(w, usage)
}

func (a *API) disableMe(w http.ResponseWriter, r *http.Request) error {
	disabledAt, err := a.identity.DisableSelf(r.Context(), auth.ViewerID(r.Context()))
	if err != nil {
		return err
	}
	a.sessions.Cookies().ClearSession(w)
	return httpx.OK(w, identity.DisableMeResponse{DisabledAt: httpx.Time(disabledAt)})
}

func (a *API) reactivateMe(w http.ResponseWriter, r *http.Request) error {
	userID := auth.ViewerID(r.Context())
	err := a.accounts.DeletionGuard(userID, func() error {
		return a.identity.ReactivateMe(r.Context(), userID)
	})
	if err != nil {
		return err
	}
	return httpx.NoContent(w)
}

func (a *API) deleteClips(w http.ResponseWriter, r *http.Request) error {
	q := httpx.NewQuery(r)
	limit := q.Limit(100, 100)
	if err := q.Err(); err != nil {
		return err
	}
	result, err := a.accounts.DeleteClips(r.Context(), auth.ViewerID(r.Context()), limit)
	if err != nil {
		return err
	}
	return httpx.OK(w, result)
}

func (a *API) downloadArchive(w http.ResponseWriter, r *http.Request) error {
	filename := accounts.ArchiveFilename(time.Now().UTC().Format("2006-01-02"))
	header := w.Header()
	header.Set("Content-Type", "application/zip")
	// The name is plain ASCII, so both forms carry it unchanged.
	header.Set("Content-Disposition", `attachment; filename="`+filename+`"; filename*=UTF-8''`+filename)
	header.Set("Cache-Control", "no-store")
	w.WriteHeader(http.StatusOK)
	// The status is out: from here a failure can only truncate the archive.
	if err := a.accounts.WriteClipsArchive(r.Context(), auth.ViewerID(r.Context()), w); err != nil {
		if r.Context().Err() == nil {
			a.log.Warn("clips archive stopped", "err", err)
		}
	}
	return nil
}

func (a *API) putAsset(role storage.AssetRole) httpx.HandlerFunc {
	return func(w http.ResponseWriter, r *http.Request) error {
		image, err := a.accounts.ReceiveAssetImage(r, role)
		if err != nil {
			return err
		}
		defer image.Remove()
		user, err := a.accounts.UploadUserAsset(r.Context(), auth.ViewerID(r.Context()), role, image, nil)
		if err != nil {
			return err
		}
		return httpx.OK(w, user)
	}
}

func (a *API) deleteAsset(role storage.AssetRole) httpx.HandlerFunc {
	return func(w http.ResponseWriter, r *http.Request) error {
		if _, err := a.accounts.RemoveUserAsset(r.Context(), auth.ViewerID(r.Context()), role); err != nil {
			return err
		}
		return httpx.NoContent(w)
	}
}
