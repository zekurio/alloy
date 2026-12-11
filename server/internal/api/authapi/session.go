package authapi

import (
	"net/http"

	"github.com/zekurio/alloy/server/internal/httpx"
)

// getSession runs on every page load, so a request without a cookie costs
// nothing, and one with a cookie the store's single lookup plus, while the
// provider manages usernames, the one query that tells whether this user's
// username is managed.
func (a *API) getSession(w http.ResponseWriter, r *http.Request) error {
	token := a.cookies.SessionToken(r)
	if token == "" {
		return httpx.OK(w, nil)
	}
	data, err := a.sessions.Get(r)
	if err != nil {
		return err
	}
	if data == nil {
		a.cookies.ClearSession(w)
		return httpx.OK(w, nil)
	}
	session, err := a.identity.Session(r.Context(), data)
	if err != nil {
		return err
	}
	// Writing the same token again restarts the cookie's lifetime; the token
	// itself never rotates.
	a.cookies.SetSession(w, token)
	return httpx.OK(w, session)
}

func (a *API) signOut(w http.ResponseWriter, r *http.Request) error {
	if err := a.sessions.DeleteCurrent(r.Context(), r); err != nil {
		return err
	}
	a.cookies.ClearSession(w)
	// Whoever signs in next in this browser must not find the last person's
	// OIDC identity waiting to be linked.
	a.cookies.ClearOAuthPendingLink(w)
	return httpx.NoContent(w)
}

func accountDeletionInProgress() *httpx.Error {
	return httpx.Conflict("Account deletion is in progress.").WithCode("account_deletion_in_progress")
}

func (a *API) reactivateAccount(w http.ResponseWriter, r *http.Request) error {
	token := a.cookies.AccountReactivation(r)
	// The token is single-use whatever happens next.
	a.cookies.ClearAccountReactivation(w)
	guard := func(userID string, reactivate func() error) error {
		if a.deletion == nil {
			return reactivate()
		}
		ran, err := a.deletion.WithInactive(userID, reactivate)
		if err != nil {
			return err
		}
		if !ran {
			return accountDeletionInProgress()
		}
		return nil
	}
	signIn, err := a.identity.ReactivateAccount(r.Context(), r, token, guard)
	if err != nil {
		return err
	}
	return a.respondSignIn(w, r, signIn)
}
