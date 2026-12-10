package mediaqueue

import (
	"context"
	"errors"
	"os"
	"path/filepath"
	"sync"

	"github.com/zekurio/alloy/server/internal/storage"
)

// mediaWorkRoot is scratch space for media work: the sources a run reads and
// the files it writes before publishing them. It sits inside the clip
// storage root, so sources and outputs move in and out by hardlink rather
// than by copy; a private /tmp (systemd's PrivateTmp, say) is a different
// mount. No storage key points into it, and it never outlives the process.
func mediaWorkRoot(clips *storage.Store) string {
	return filepath.Join(clips.Root(), ".media-work")
}

func makeMediaWorkDir(clips *storage.Store, label string) (string, error) {
	root := mediaWorkRoot(clips)
	if err := os.MkdirAll(root, 0o755); err != nil {
		return "", err
	}
	return os.MkdirTemp(root, label+"-")
}

// ClearMediaWorkDirs removes the scratch a killed process left behind. Start
// calls it, so the queue must start before the server takes requests (the
// poster route's WithClipSourceWorkDir uses the same root).
func ClearMediaWorkDirs(clips *storage.Store) error {
	return os.RemoveAll(mediaWorkRoot(clips))
}

// WithClipSourceWorkDir runs fn against a committed clip source, read where
// it is stored rather than copied, with a scratch work dir for its outputs
// that is removed whatever the outcome. fn must not write to sourcePath.
// Shared by one-shot source readers such as the poster route.
func WithClipSourceWorkDir(clips *storage.Store, label, sourceKey string, fn func(workDir, sourcePath string) error) error {
	workDir, err := makeMediaWorkDir(clips, label)
	if err != nil {
		return err
	}
	defer os.RemoveAll(workDir) //nolint:errcheck
	sourcePath, err := clips.LocalPath(sourceKey)
	if err != nil {
		return err
	}
	return fn(workDir, sourcePath)
}

// runUploads are the objects a run writes. Each is reserved before its
// bytes are written, so the objects of a run that crashed or was killed are
// deleted once no run holds the clip and no row points at them. A run that
// fails cleanly has them deleted at once.
type runUploads struct {
	storage *storage.Storage
	runID   string
	mu      sync.Mutex
	keys    []string
}

func (u *runUploads) reserve(ctx context.Context, keys ...string) error {
	u.mu.Lock()
	u.keys = append(u.keys, keys...)
	u.mu.Unlock()
	refs := make([]storage.ObjectRef, len(keys))
	for i, key := range keys {
		refs[i] = storage.ObjectRef{Namespace: storage.ClipKeyNamespace(key), Key: key}
	}
	// The reservation must land even when the run is being cancelled: the
	// key is already recorded for cleanup.
	return u.storage.ReserveWrites(context.WithoutCancel(ctx), refs, u.runID)
}

func (u *runUploads) all() []string {
	u.mu.Lock()
	defer u.mu.Unlock()
	return append([]string(nil), u.keys...)
}

// runWorkspace is one run's scratch dir, its uploads, and the keys a failure
// must not delete.
type runWorkspace struct {
	workDir  string
	uploads  *runUploads
	retained map[string]bool
}

func (w *runWorkspace) retain(key *string) {
	if key != nil && *key != "" {
		w.retained[*key] = true
	}
}

// withRunWorkspace runs fn in a fresh work dir. When fn fails, the objects
// the run uploaded are queued for deletion, except those the row points at
// now; the work dir is removed whatever the outcome.
func (q *Queue) withRunWorkspace(ctx context.Context, claim *Claim, label string, fn func(w *runWorkspace) error) error {
	workDir, err := makeMediaWorkDir(q.storage.Clips, claim.ID)
	if err != nil {
		return err
	}
	defer func() {
		if err := os.RemoveAll(workDir); err != nil {
			q.log.Warn("failed to remove media work dir", "label", label, "dir", workDir, "err", err)
		}
	}()
	w := &runWorkspace{
		workDir:  workDir,
		uploads:  &runUploads{storage: q.storage, runID: claim.RunID},
		retained: map[string]bool{},
	}
	for _, key := range []*string{claim.Row.SourceKey, claim.Row.WaveformKey, claim.Row.CutKey, claim.Row.ThumbKey} {
		w.retain(key)
	}

	runErr := fn(w)
	if runErr == nil {
		return nil
	}
	cleanupCtx := context.WithoutCancel(ctx)
	q.retainRowAssetKeys(cleanupCtx, claim.ID, w)
	retained := make([]string, 0, len(w.retained))
	for key := range w.retained {
		retained = append(retained, key)
	}
	if _, err := q.storage.EnqueueUnownedMediaAssets(cleanupCtx, w.uploads.all(), retained,
		"failed media processing asset", runSource(claim.RunID)); err != nil {
		// The reservations still cover these objects; they are deleted once
		// their delay passes and no run holds the clip.
		q.log.Error("failed to queue failed media run assets", "clip", claim.ID, "run", claim.RunID, "err", err)
	}
	return runErr
}

// retainRowAssetKeys keeps whatever the row points at now: a competing run
// may have published while this one was failing. If the read fails, the
// uploaded keys are still safe to queue, since every generated key is scoped
// to this run.
func (q *Queue) retainRowAssetKeys(ctx context.Context, clipID string, w *runWorkspace) {
	current, err := q.currentAssetKeys(ctx, clipID)
	if err != nil {
		q.log.Warn("failed to retain row asset keys", "clip", clipID, "err", err)
		return
	}
	if current == nil {
		return
	}
	for _, key := range []*string{current.keys.source, current.keys.waveform, current.keys.cut, current.keys.thumb} {
		w.retain(key)
	}
	for _, key := range current.renditions {
		w.retained[key] = true
	}
}

// ErrMediaProcessingCancelled is how a run stops once it lost its lease or
// was aborted; it is the legacy abortMediaProcessing error.
var ErrMediaProcessingCancelled = errors.New("Clip media processing cancelled")

// AbortMediaProcessing returns the error a cancelled media run stops with.
func AbortMediaProcessing() error { return ErrMediaProcessingCancelled }

// isAbort reports whether err means the run was stopped rather than failed.
func isAbort(err error) bool {
	return errors.Is(err, ErrMediaProcessingCancelled) || errors.Is(err, context.Canceled)
}

// ensureStillPresent stops a run that was aborted or lost its lease.
func (q *Queue) ensureStillPresent(ctx context.Context, clipID, runID string) error {
	if err := ctx.Err(); err != nil {
		return err
	}
	present, err := q.runStillPresent(ctx, clipID, runID)
	if err != nil {
		return err
	}
	if !present {
		return ErrMediaProcessingCancelled
	}
	return nil
}

// abortUnless turns a lost lease into ErrMediaProcessingCancelled.
func abortUnless(ok bool, err error) error {
	if err != nil {
		return err
	}
	if !ok {
		return ErrMediaProcessingCancelled
	}
	return nil
}
