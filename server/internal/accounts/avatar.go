package accounts

import (
	"context"
	"errors"
	"fmt"
	"os"
	"strings"

	"github.com/zekurio/alloy/server/internal/db"
	"github.com/zekurio/alloy/server/internal/media"
	"github.com/zekurio/alloy/server/internal/oidc"
	"github.com/zekurio/alloy/server/internal/storage"
)

// SyncOAuthAvatar copies a provider avatar to an account that has none
// (legacy syncOAuthAvatar). It skips an account that already has an avatar,
// downloads the URL through the SSRF-guarded fetcher (at most the avatar
// upload limit), and stores it like an upload, conditional on the account
// still having no avatar at the revision read first, so an avatar the user
// uploaded meanwhile is never overwritten.
//
// A non-public address and an image that is not JPEG, PNG or WebP are
// skipped and logged, not errors. Any other failure is returned; the
// sign-in that triggered the sync must not fail over it (see AvatarSyncer).
func (s *Service) SyncOAuthAvatar(ctx context.Context, userID, avatarURL string) error {
	if avatarURL == "" || s.avatars == nil {
		return nil
	}
	var (
		image    *string
		revision string
	)
	err := s.pool.QueryRow(ctx,
		`select image, updated_at::text from "user" where id = $1`, userID,
	).Scan(&image, &revision)
	if db.IsNoRows(err) {
		return nil
	}
	if err != nil {
		return fmt.Errorf("read user avatar: %w", err)
	}
	if image != nil && strings.TrimSpace(*image) != "" {
		return nil
	}

	_, maxBytes := s.AssetLimit(storage.AssetAvatar)
	avatar, err := s.avatars.Fetch(ctx, avatarURL, maxBytes)
	if errors.Is(err, oidc.ErrNonPublicAddress) {
		s.log.Warn("skipped OAuth avatar: URL resolves to a non-public address", "user", userID)
		return nil
	}
	if err != nil {
		return err
	}
	header, ok := media.ParseImageBytes(avatar.Bytes)
	if !ok {
		s.log.Warn("skipped unsupported OAuth avatar", "user", userID)
		return nil
	}

	// The fetcher already holds the bytes (bounded by the avatar limit);
	// the transform reads them from a file like any upload.
	file, err := os.CreateTemp(s.tempDir, "alloy-oauth-avatar-*")
	if err != nil {
		return fmt.Errorf("create avatar file: %w", err)
	}
	spooled := &SpooledImage{Path: file.Name(), Size: int64(len(avatar.Bytes)), ContentType: header.ContentType}
	defer spooled.Remove()
	_, err = file.Write(avatar.Bytes)
	if closeErr := file.Close(); err == nil {
		err = closeErr
	}
	if err != nil {
		return fmt.Errorf("write avatar file: %w", err)
	}

	_, err = s.UploadUserAsset(ctx, userID, storage.AssetAvatar, spooled,
		&AssetExpectation{CurrentURL: image, Revision: revision})
	if err != nil {
		return fmt.Errorf("oauth avatar upload: %w", err)
	}
	return nil
}

// AvatarSyncer is SyncOAuthAvatar with its error logged, in the shape
// identity.Options.SyncAvatar takes: a failed avatar never fails a sign-in.
func (s *Service) AvatarSyncer() func(ctx context.Context, userID, avatarURL string) {
	return func(ctx context.Context, userID, avatarURL string) {
		if err := s.SyncOAuthAvatar(ctx, userID, avatarURL); err != nil {
			s.log.Warn("avatar sync failed", "user", userID, "err", err)
		}
	}
}
