package clipops

import (
	"context"

	"github.com/zekurio/alloy/server/internal/auth"
	"github.com/zekurio/alloy/server/internal/uploads"
)

// Delete deletes a clip as its author or an admin, in any status. A clip
// deleted concurrently by someone else counts as deleted. The deletion
// itself is uploads.Service.DeleteClipRowAndAssets.
func (s *Service) Delete(ctx context.Context, viewer *auth.User, clipID string) error {
	if _, err := loadMutable(ctx, s.pool, clipID, viewer, mutableRule{allowAdmin: true}); err != nil {
		return err
	}
	_, err := s.uploads.DeleteClipRowAndAssets(ctx, clipID, uploads.DeleteOptions{})
	return err
}
