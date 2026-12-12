package uploads

import (
	"context"
	"errors"
	"fmt"
	"io"
	"mime"
	"os"
	"path/filepath"

	"github.com/jackc/pgx/v5"

	"github.com/zekurio/alloy/server/internal/auth"
	"github.com/zekurio/alloy/server/internal/clips"
	"github.com/zekurio/alloy/server/internal/db"
	"github.com/zekurio/alloy/server/internal/httpx"
	"github.com/zekurio/alloy/server/internal/media"
	"github.com/zekurio/alloy/server/internal/storage"
)

// ImageBodyLimit is the largest screenshot body accepted now. It is read at
// request time so an admin change applies without a restart.
func (s *Service) ImageBodyLimit() int64 { return s.config.UploadLimits().ScreenshotMaxBytes }

// ImageEdit is a replaceClipImage request.
type ImageEdit struct {
	SourceVersion string
	ContentType   string
	// ContentLength is the declared body length, -1 when unknown.
	ContentLength int64
	Body          io.Reader
}

// ReplaceImage replaces a ready screenshot's source with an edited PNG and
// regenerates its thumbnail and BlurHash.
func (s *Service) ReplaceImage(ctx context.Context, clipID string, viewer *auth.User, edit ImageEdit) (*clips.Clip, error) {
	limits := s.config.UploadLimits()
	row, err := s.loadMutableClip(ctx, clipID, viewer, mutableRule{statuses: []string{clips.StatusReady}})
	if err != nil {
		return nil, err
	}
	if row.MediaKind != clips.MediaImage || row.SourceKey == nil {
		return nil, httpx.BadRequest("This operation requires a screenshot")
	}
	if row.EncodeRunID != nil || clips.AssetVersion(*row.SourceKey) != edit.SourceVersion {
		return nil, clipSourceChanged()
	}
	if mediaType, _, err := mime.ParseMediaType(edit.ContentType); err != nil || mediaType != media.ContentTypePNG {
		return nil, httpx.UnsupportedMediaType("Expected an image/png request body")
	}
	sizeMessage := "Expected a PNG image up to " + mib(limits.ScreenshotMaxBytes) + " MiB"
	if edit.ContentLength == 0 || edit.Body == nil {
		return nil, httpx.BadRequest(sizeMessage)
	}
	if edit.ContentLength > limits.ScreenshotMaxBytes {
		return nil, httpx.PayloadTooLarge(sizeMessage)
	}

	dir, err := s.makeWorkDir("screenshot")
	if err != nil {
		return nil, err
	}
	defer os.RemoveAll(dir) //nolint:errcheck

	inPath := filepath.Join(dir, "upload.png")
	size, err := receiveFile(inPath, edit.Body, limits.ScreenshotMaxBytes)
	switch {
	case err != nil && (ctx.Err() != nil || isBodyReadError(err)):
		return nil, interrupted()
	case err != nil:
		return nil, err
	case size == 0:
		return nil, httpx.BadRequest(sizeMessage)
	case size > limits.ScreenshotMaxBytes:
		return nil, httpx.PayloadTooLarge(sizeMessage)
	}

	image, err := s.tools.PrepareScreenshot(ctx, inPath, media.ContentTypePNG, dir, media.ScreenshotLimits{
		MaxBytes:  limits.ScreenshotMaxBytes,
		MaxPixels: limits.ScreenshotMaxPixels,
	})
	if err != nil {
		if ctx.Err() != nil {
			return nil, interrupted()
		}
		// Image jobs share a few slots; a full queue is the server being
		// busy, not a bad image.
		if errors.Is(err, media.ErrBusy) {
			busy := httpx.TooManyRequests(5)
			busy.Message = "Too many images are being processed"
			return nil, busy
		}
		return nil, httpx.BadRequest("Invalid screenshot").WithCause(err)
	}

	attemptID := httpx.NewUUID()
	sourceKey := storage.RunScopedSourceKey(clipID, attemptID)
	thumbKey := storage.RunScopedThumbKey(clipID, attemptID)
	writes := []storage.ObjectRef{
		{Namespace: storage.NamespaceClips, Key: sourceKey},
		{Namespace: storage.NamespaceThumbnails, Key: thumbKey},
	}
	source := storage.DeletionSource{Type: "screenshot-edit", ID: attemptID}
	accepted := false
	// Reserved before the writes and fenced until the swap commits. If
	// either fails, or the process dies in between, the reservations delete
	// whatever no row points at.
	swapCtx := context.WithoutCancel(ctx)
	err = s.storage.WithReservedWrites(swapCtx, writes, attemptID, func() error {
		if _, err := s.storage.Clips.UploadFromFile(image.PNGPath, sourceKey); err != nil {
			return fmt.Errorf("store screenshot: %w", err)
		}
		if err := s.putClipThumbnail(swapCtx, thumbKey, image.ThumbnailPath); err != nil {
			return err
		}
		return db.Tx(swapCtx, s.pool, func(tx pgx.Tx) error {
			current, err := selectClipRow(swapCtx, tx, clipID, "for update")
			if err != nil {
				return err
			}
			if current == nil || deref(current.SourceKey) != *row.SourceKey || current.AuthorID != row.AuthorID ||
				current.Status != clips.StatusReady || current.EncodeRunID != nil {
				return storage.EnqueueDeletions(swapCtx, tx, storage.MediaAssetDeletionIntents(
					[]string{sourceKey, thumbKey}, nil, "screenshot edit superseded", source))
			}
			if _, err := tx.Exec(swapCtx,
				`update clip set source_key = $2, source_content_type = 'image/png', source_size_bytes = $3,
					width = $4, height = $5, thumb_key = $6, thumb_blur_hash = $7, thumb_failed_at = null,
					updated_at = now()
				 where id = $1`,
				clipID, sourceKey, image.PNGBytes, image.Width, image.Height, thumbKey, image.BlurHash,
			); err != nil {
				return fmt.Errorf("update screenshot: %w", err)
			}
			if err := storage.AdoptWrites(swapCtx, tx, writes); err != nil {
				return err
			}
			accepted = true
			return storage.EnqueueDeletions(swapCtx, tx, storage.MediaAssetDeletionIntents(
				[]string{deref(current.SourceKey), deref(current.ThumbKey)}, nil, "screenshot edit replaced media", source))
		})
	})
	if err != nil {
		return nil, err
	}
	// Woken only once the fence is gone, which would otherwise defer the
	// deletions just queued.
	s.storage.Deletions.Wake()
	if !accepted {
		return nil, clipSourceChanged()
	}
	s.hub.PublishUpsert(ctx, row.AuthorID, clipID)
	return s.ownerClip(swapCtx, clipID)
}

// bodyReadError marks a failure to read the request body, as opposed to
// writing the file.
type bodyReadError struct{ err error }

func (e *bodyReadError) Error() string { return "read request body: " + e.err.Error() }
func (e *bodyReadError) Unwrap() error { return e.err }

func isBodyReadError(err error) bool {
	var target *bodyReadError
	return errors.As(err, &target)
}

// receiveFile streams body into path, reading at most limit+1 bytes so an
// oversized body is detected without reading the rest of it.
func receiveFile(path string, body io.Reader, limit int64) (int64, error) {
	file, err := os.OpenFile(path, os.O_WRONLY|os.O_CREATE|os.O_TRUNC, 0o644)
	if err != nil {
		return 0, err
	}
	tracked := &bodyReader{r: body}
	size, err := io.Copy(file, io.LimitReader(tracked, limit+1))
	if closeErr := file.Close(); err == nil {
		err = closeErr
	}
	if err != nil && tracked.err != nil {
		err = &bodyReadError{err: tracked.err}
	}
	return size, err
}
