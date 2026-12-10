package uploads

import (
	"os"
	"path/filepath"
	"strings"

	"github.com/zekurio/alloy/server/internal/storage"
)

// Accepted source content types.
const (
	ContentTypeMP4  = "video/mp4"
	ContentTypeJPEG = "image/jpeg"
	ContentTypePNG  = "image/png"
	ContentTypeWebP = "image/webp"
)

// StagedSourceKey is where an upload attempt's source bytes are staged. The
// extension matches the content type, which is how a staged object's type is
// read back.
func StagedSourceKey(clipID, contentType, uploadAttemptID string) string {
	return "uploads/" + clipID + "/" + uploadAttemptID + "/source" + sourceExtension(contentType)
}

func sourceExtension(contentType string) string {
	switch contentType {
	case ContentTypeJPEG:
		return ".jpg"
	case ContentTypePNG:
		return ".png"
	case ContentTypeWebP:
		return ".webp"
	case ContentTypeMP4:
		return ".mp4"
	}
	return ""
}

// Published clip asset keys are scoped to the attempt that wrote them, so two
// writers that overlap on one clip never write or delete each other's
// objects. These mirror the media queue's run-scoped keys.

func runScopedSourceKey(clipID, runID string) string {
	return storage.ClipAssetDir(clipID) + "/source-" + runKeyStamp(runID)
}

func runScopedThumbKey(clipID, runID string) string {
	return storage.ClipAssetDir(clipID) + "/thumb-" + runKeyStamp(runID) + ".jpg"
}

func runKeyStamp(runID string) string {
	stamp := strings.ReplaceAll(runID, "-", "")
	return stamp[:min(12, len(stamp))]
}

// makeWorkDir creates scratch space for in-request media work inside the
// clip storage root, so outputs move into storage by hardlink rather than by
// copy (a private /tmp can be a different mount). It is the media queue's
// scratch root, which is cleared before the server takes requests.
func (s *Service) makeWorkDir(label string) (string, error) {
	root := filepath.Join(s.storage.Clips.Root(), ".media-work")
	if err := os.MkdirAll(root, 0o755); err != nil {
		return "", err
	}
	return os.MkdirTemp(root, label+"-")
}
