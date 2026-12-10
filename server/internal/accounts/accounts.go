// Package accounts is the account half of the signed-in user's own
// resources: avatar and banner assets, custom color themes, storage usage,
// bulk clip deletion and the clips archive, the OIDC avatar copy, and
// account deletion with the guard that keeps reactivations out of a
// running deletion.
//
// Profile fields, account state and sign-in methods live in identity; this
// package calls it where an account operation needs them.
package accounts

import (
	"context"
	"crypto/rand"
	"encoding/hex"
	"log/slog"
	"os"

	"github.com/jackc/pgx/v5/pgxpool"

	"github.com/zekurio/alloy/server/internal/config"
	"github.com/zekurio/alloy/server/internal/identity"
	"github.com/zekurio/alloy/server/internal/media"
	"github.com/zekurio/alloy/server/internal/oidc"
	"github.com/zekurio/alloy/server/internal/storage"
)

// ClipDeleter deletes one clip the way a single clip delete does: media work
// and uploads on it are stopped first, the row goes, every stored object is
// queued for deletion and a remove event reaches the author's queue stream.
// It mirrors the legacy deleteClipRowAndAssets(row) with no options; only the
// row's id was ever read. It reports false when the clip was already gone,
// which counts as deleted. It must not be called with a user row locked:
// stopping media work may wait.
//
// The upload service holds the one clip deletion
// (uploads.Service.DeleteClipRowAndAssets with zero DeleteOptions); the
// composition root adapts it with ClipDeleterFunc.
type ClipDeleter interface {
	DeleteClipRowAndAssets(ctx context.Context, clipID string) (bool, error)
}

// ClipDeleterFunc adapts a function to ClipDeleter.
type ClipDeleterFunc func(ctx context.Context, clipID string) (bool, error)

// DeleteClipRowAndAssets calls f.
func (f ClipDeleterFunc) DeleteClipRowAndAssets(ctx context.Context, clipID string) (bool, error) {
	return f(ctx, clipID)
}

// Settings is the part of *config.Store this package reads.
type Settings interface {
	UploadLimits() config.UploadLimits
}

var _ Settings = (*config.Store)(nil)

// Options configures a Service.
type Options struct {
	Pool     *pgxpool.Pool
	Settings Settings
	Storage  *storage.Storage
	Media    *media.Tools
	Identity *identity.Service
	// Clips deletes clips for account deletion and deleteMyClips.
	Clips ClipDeleter
	// Avatars downloads provider avatars for SyncOAuthAvatar; nil turns
	// the sync off.
	Avatars *oidc.AvatarFetcher
	// TempDir holds spooled uploads and transformed images; "" is the
	// system temporary directory.
	TempDir string
	Log     *slog.Logger
}

// Service is the account domain. It is safe for concurrent use. Build one
// per process: the account-deletion state it holds is process-wide, and
// every handler package that deletes accounts or reactivates them must share
// the same Service.
type Service struct {
	pool     *pgxpool.Pool
	settings Settings
	storage  *storage.Storage
	media    *media.Tools
	identity *identity.Service
	clips    ClipDeleter
	avatars  *oidc.AvatarFetcher
	tempDir  string
	log      *slog.Logger

	deletions *DeletionState
}

// New builds the service.
func New(opts Options) *Service {
	log := opts.Log
	if log == nil {
		log = slog.New(slog.DiscardHandler)
	}
	tempDir := opts.TempDir
	if tempDir == "" {
		tempDir = os.TempDir()
	}
	return &Service{
		pool:      opts.Pool,
		settings:  opts.Settings,
		storage:   opts.Storage,
		media:     opts.Media,
		identity:  opts.Identity,
		clips:     opts.Clips,
		avatars:   opts.Avatars,
		tempDir:   tempDir,
		log:       log.With("scope", "accounts"),
		deletions: NewDeletionState(),
	}
}

// Deletions is the process-wide account-deletion state.
func (s *Service) Deletions() *DeletionState { return s.deletions }

// randomUUID returns a version 4 UUID.
func randomUUID() string {
	var b [16]byte
	rand.Read(b[:]) //nolint:errcheck // crypto/rand never fails on supported platforms
	b[6] = b[6]&0x0f | 0x40
	b[8] = b[8]&0x3f | 0x80
	var out [36]byte
	hex.Encode(out[0:8], b[0:4])
	out[8] = '-'
	hex.Encode(out[9:13], b[4:6])
	out[13] = '-'
	hex.Encode(out[14:18], b[6:8])
	out[18] = '-'
	hex.Encode(out[19:23], b[8:10])
	out[23] = '-'
	hex.Encode(out[24:], b[10:])
	return string(out[:])
}
