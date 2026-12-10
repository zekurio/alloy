// Package adminusersapi is the user administration part of the admin tag:
// listing accounts with their storage use, changing role, status and quota,
// deleting accounts, and making passkey invites and recovery links.
package adminusersapi

import (
	"context"
	"math"
	"net/http"
	"strconv"
	"strings"
	"unicode/utf8"

	"github.com/jackc/pgx/v5/pgxpool"

	"github.com/zekurio/alloy/server/internal/auth"
	"github.com/zekurio/alloy/server/internal/httpx"
	"github.com/zekurio/alloy/server/internal/identity"
)

// Accounts is the account-deletion side of the server (legacy
// users/account-deletion.ts and account-deletion-state.ts), which the
// accounts package implements.
type Accounts interface {
	// DeleteUserAccount is deleteUserAccount(userId, source): it disables
	// the account (identity.Service.DisableUser, so the last-admin rule
	// applies and its LastAdminSignIn error comes back as is), deletes the
	// user's clips and then the user row, and returns once that is done.
	// Concurrent calls for one user share one deletion and its result.
	// found is false when the account does not exist (or no longer does).
	// The handler passes a context that is not cancelled when the client
	// goes away, so a started deletion runs to the end as it did before.
	DeleteUserAccount(ctx context.Context, userID string, source identity.DisableSource) (found bool, err error)
	// WithInactive is accountDeletionState.withInactive(userId, operation):
	// it runs operation unless the user's account is being deleted, in
	// which case it returns false without running it; a deletion that
	// starts meanwhile waits for operation to finish.
	WithInactive(userID string, operation func() error) (bool, error)
}

// Deps are the package's dependencies.
type Deps struct {
	Pool     *pgxpool.Pool
	Sessions *auth.Sessions
	Identity *identity.Service
	Accounts Accounts
}

// API serves the admin user operations.
type API struct {
	pool     *pgxpool.Pool
	sessions *auth.Sessions
	identity *identity.Service
	accounts Accounts
}

// New builds the handlers.
func New(d Deps) *API {
	return &API{pool: d.Pool, sessions: d.Sessions, identity: d.Identity, accounts: d.Accounts}
}

// Register adds the routes. Every one needs an active admin session, which
// is checked before any parameter is read.
func (a *API) Register(r *httpx.Router) {
	admin := httpx.Use(a.sessions.RequireAdmin())
	r.Handle("listAdminUsers", http.MethodGet, "/admin/users", a.listUsers, admin)
	r.Handle("updateAdminUser", http.MethodPatch, "/admin/users/{userId}", a.updateUser, admin)
	r.Handle("deleteAdminUser", http.MethodDelete, "/admin/users/{userId}", a.deleteUser, admin)
	r.Handle("createAdminInvite", http.MethodPost, "/admin/invites", a.createInvite, admin)
	r.Handle("createAdminUserPasskeyLink", http.MethodPost, "/admin/users/{userId}/passkey-link", a.createPasskeyLink, admin)
}

func userNotFound() *httpx.Error { return httpx.NotFound("User not found") }

// userID reads the userId path parameter, lowercased. A value that is not a
// UUID cannot name an account, so it is the same 404 as an unknown one.
func userID(r *http.Request) (string, error) {
	id := r.PathValue("userId")
	if !httpx.IsUUID(id) {
		return "", userNotFound()
	}
	return strings.ToLower(id), nil
}

const maxSearchLength = 100

func (a *API) listUsers(w http.ResponseWriter, r *http.Request) error {
	q := httpx.NewQuery(r)
	query := userListQuery{limit: q.Limit(50, 100)}
	query.search = strings.TrimSpace(q.String("search", ""))
	q.Validator().Check(utf8.RuneCountInString(query.search) <= maxSearchLength,
		"search", "Must be at most "+strconv.Itoa(maxSearchLength)+" characters")
	if err := q.Err(); err != nil {
		return err
	}
	if q.Has("cursor") {
		after, err := decodeUserCursor(q.String("cursor", ""))
		if err != nil {
			return err
		}
		query.after = after
	}
	page, err := listUsers(r.Context(), a.pool, query)
	if err != nil {
		return err
	}
	return httpx.OK(w, page)
}

// updateUserRequest is the UpdateAdminUserRequest body. The quota decodes
// as a float64 like the JavaScript number it was, so 1e3 is 1000 and the
// bounds are checked on the same value the legacy server saw.
type updateUserRequest struct {
	Role              httpx.Optional[string]  `json:"role"`
	Status            httpx.Optional[string]  `json:"status"`
	StorageQuotaBytes httpx.Optional[float64] `json:"storageQuotaBytes"`
}

// maxQuotaBytes is Number.MAX_SAFE_INTEGER, the spec's bound and the
// database's check constraint.
const maxQuotaBytes = 1<<53 - 1

func (req *updateUserRequest) patch() (identity.AdminUserPatch, error) {
	v := httpx.NewValidator("request body")
	var patch identity.AdminUserPatch
	if req.Role.Set {
		if v.Check(!req.Role.Null && (req.Role.Value == identity.RoleUser || req.Role.Value == identity.RoleAdmin),
			"role", "Must be one of: user, admin") {
			patch.Role = &req.Role.Value
		}
	}
	if req.Status.Set {
		if v.Check(!req.Status.Null && (req.Status.Value == identity.StatusActive || req.Status.Value == identity.StatusDisabled),
			"status", "Must be one of: active, disabled") {
			patch.Status = &req.Status.Value
		}
	}
	if quota := req.StorageQuotaBytes; quota.Set {
		patch.StorageQuotaBytes.Set = true
		if quota.Null {
			patch.StorageQuotaBytes.Null = true
		} else {
			n := quota.Value
			switch {
			case n != math.Trunc(n):
				v.Add("storageQuotaBytes", "Expected an integer")
			case n < 1:
				v.Add("storageQuotaBytes", "Must be at least 1")
			case n > maxQuotaBytes:
				v.Add("storageQuotaBytes", "Must be at most "+strconv.FormatInt(maxQuotaBytes, 10))
			default:
				patch.StorageQuotaBytes.Value = int64(n)
			}
		}
	}
	if err := v.Err(); err != nil {
		return patch, err
	}
	if !req.Role.Set && !req.Status.Set && !req.StorageQuotaBytes.Set {
		return patch, httpx.ValidationFailed("request body", httpx.Issue{Message: "No updates provided"})
	}
	return patch, nil
}

func (a *API) updateUser(w http.ResponseWriter, r *http.Request) error {
	id, err := userID(r)
	if err != nil {
		return err
	}
	var req updateUserRequest
	if err := httpx.DecodeJSON(r, &req); err != nil {
		return err
	}
	patch, err := req.patch()
	if err != nil {
		return err
	}

	ctx := r.Context()
	var found bool
	mutate := func() error {
		var err error
		found, err = a.identity.UpdateUserAsAdmin(ctx, id, patch)
		return err
	}
	// Reactivating must not race an account deletion, which disabled the
	// account first: the deletion would delete an account that is active
	// again. Other changes leave the account no more usable than it was.
	if patch.Status != nil && *patch.Status == identity.StatusActive {
		ran, err := a.accounts.WithInactive(id, mutate)
		if err != nil {
			return err
		}
		if !ran {
			return httpx.Conflict("Account deletion is in progress.").WithCode("account_deletion_in_progress")
		}
	} else if err := mutate(); err != nil {
		return err
	}
	if !found {
		return userNotFound()
	}

	user, err := getUser(ctx, a.pool, id)
	if err != nil {
		return err
	}
	if user == nil {
		// Deleted between the update and the read.
		return userNotFound()
	}
	return httpx.OK(w, user)
}

func (a *API) deleteUser(w http.ResponseWriter, r *http.Request) error {
	id, err := userID(r)
	if err != nil {
		return err
	}
	// Deleting an account with many clips takes a while. Like the legacy
	// server, a deletion that has started finishes even if the admin's
	// request goes away; it is shared with any concurrent request anyway.
	found, err := a.accounts.DeleteUserAccount(context.WithoutCancel(r.Context()), id, identity.DisabledByAdministrator)
	if err != nil {
		return err
	}
	if !found {
		return userNotFound()
	}
	return httpx.NoContent(w)
}

func (a *API) createInvite(w http.ResponseWriter, r *http.Request) error {
	link, err := a.identity.CreateInvite(r.Context())
	if err != nil {
		return err
	}
	return httpx.Created(w, link)
}

func (a *API) createPasskeyLink(w http.ResponseWriter, r *http.Request) error {
	// passkeys_disabled comes before the user lookup, malformed id included.
	id := strings.ToLower(r.PathValue("userId"))
	link, err := a.identity.CreateAccountPasskeyLink(r.Context(), id)
	if err != nil {
		return err
	}
	return httpx.OK(w, link)
}
