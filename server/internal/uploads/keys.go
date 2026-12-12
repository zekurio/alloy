package uploads

import (
	"os"
	"path/filepath"

	"github.com/zekurio/alloy/server/internal/media"
)

// StagedSourceKey is where an upload attempt's source bytes are staged. The
// extension matches the content type, which is how a staged object's type is
// read back.
func StagedSourceKey(clipID, contentType, uploadAttemptID string) string {
	return "uploads/" + clipID + "/" + uploadAttemptID + "/source" + media.SourceExtension(contentType)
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
