package mediaqueue

import (
	"strings"

	"github.com/zekurio/alloy/server/internal/storage"
)

// Published asset keys are scoped to the encode lease's run id, so two runs
// that ever overlap on one clip (a stale-lease takeover) can never write or
// delete each other's objects. The previous object is pruned after the new
// one is committed to the clip row. Every key here must classify correctly
// in storage.ClipKeyNamespace: thumb-*.jpg goes to the thumbnails store,
// everything else to clips.

// RunScopedSourceKey is the key a run publishes a clip's source under.
func RunScopedSourceKey(clipID, runID string) string {
	return storage.ClipAssetDir(clipID) + "/source-" + runKeyStamp(runID)
}

// RunScopedThumbKey is the key a run publishes a clip's poster under.
func RunScopedThumbKey(clipID, runID string) string {
	return storage.ClipAssetDir(clipID) + "/thumb-" + runKeyStamp(runID) + ".jpg"
}

// RunScopedCutKey is the key a run publishes a clip's exact cut under.
func RunScopedCutKey(clipID, runID string) string {
	return storage.ClipAssetDir(clipID) + "/cut-" + runKeyStamp(runID) + ".mp4"
}

// RunScopedWaveformKey is the key a run publishes a clip's waveform audio
// under.
func RunScopedWaveformKey(clipID, runID string) string {
	return storage.ClipAssetDir(clipID) + "/waveform-" + runKeyStamp(runID) + ".m4a"
}

// RunScopedRenditionKey is the key a run publishes one rendition under.
func RunScopedRenditionKey(clipID, runID, name string) string {
	return storage.ClipAssetDir(clipID) + "/rendition-" + name + "-" + runKeyStamp(runID) + ".mp4"
}

func runKeyStamp(runID string) string {
	stamp := strings.ReplaceAll(runID, "-", "")
	return stamp[:min(12, len(stamp))]
}
