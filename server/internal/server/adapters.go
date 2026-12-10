package server

import (
	"bytes"
	"context"
	"encoding/json"

	"github.com/jackc/pgx/v5"

	"github.com/zekurio/alloy/server/internal/accounts"
	"github.com/zekurio/alloy/server/internal/config"
	"github.com/zekurio/alloy/server/internal/games"
	"github.com/zekurio/alloy/server/internal/identity"
	"github.com/zekurio/alloy/server/internal/mediaqueue"
	"github.com/zekurio/alloy/server/internal/storage"
)

// uploadQueue gives the upload service the media queue in the shape it
// declares. It is filled after both are built, because each needs the other.
type uploadQueue struct {
	queue *mediaqueue.Queue
}

func (u *uploadQueue) RequestClipMedia(ctx context.Context, tx pgx.Tx, clipID string, force bool) (bool, error) {
	return mediaqueue.RequestClipMedia(ctx, tx, clipID, mediaqueue.RequestOptions{Force: force})
}

func (u *uploadQueue) WakeClipMediaWorker() { u.queue.Wake() }

func (u *uploadQueue) WithClipMediaStopped(ctx context.Context, clipID string, fn func() error) error {
	return u.queue.WithClipMediaStopped(ctx, clipID, fn)
}

// enqueueGameAssetDeletions records replaced or removed game artwork in the
// storage deletion ledger, inside the transaction that orphaned it.
func (a *App) enqueueGameAssetDeletions(ctx context.Context, tx pgx.Tx, deletions []games.StorageDeletion) error {
	inputs := make([]storage.DeletionInput, len(deletions))
	for i, d := range deletions {
		inputs[i] = storage.DeletionInput{
			Namespace: storage.Namespace(d.Namespace),
			Key:       d.Key,
			Reason:    d.Reason,
			Source:    storage.DeletionSource{Type: d.SourceType, ID: d.SourceID},
		}
	}
	return storage.EnqueueDeletions(ctx, tx, inputs)
}

// webInstance supplies the app shell with the instance settings it injects
// into every page.
type webInstance struct {
	config   *config.Store
	identity *identity.Service
}

func (i webInstance) RequireAuthToBrowse() bool { return i.config.RequireAuthToBrowse() }

func (i webInstance) PublicAuthConfig(context.Context) ([]byte, error) {
	var buf bytes.Buffer
	enc := json.NewEncoder(&buf)
	// The shell escapes what a script element needs itself; escaping here
	// too would only make the page larger.
	enc.SetEscapeHTML(false)
	if err := enc.Encode(i.identity.PublicAuthConfig()); err != nil {
		return nil, err
	}
	return bytes.TrimRight(buf.Bytes(), "\n"), nil
}

// deletionState exposes the account service's in-progress deletions to the
// packages that must not act on an account while it is being deleted. It
// reads the service through the app because some of those packages are built
// before it.
type deletionState struct {
	app *App
}

func (d deletionState) WithInactive(userID string, operation func() error) (bool, error) {
	return d.app.Accounts.Deletions().WithInactive(userID, operation)
}

func (d deletionState) DeleteUserAccount(ctx context.Context, userID string, source identity.DisableSource) (bool, error) {
	result, err := d.app.Accounts.DeleteUserAccount(ctx, userID, source)
	return err == nil && result == accounts.AccountDeleted, err
}
