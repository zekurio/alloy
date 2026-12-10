package accounts

import (
	"context"
	"errors"
	"fmt"
	"io"
	"mime"
	"net/http"
	"os"
	"strconv"
	"strings"
	"time"

	"github.com/jackc/pgx/v5"

	"github.com/zekurio/alloy/server/internal/db"
	"github.com/zekurio/alloy/server/internal/httpx"
	"github.com/zekurio/alloy/server/internal/media"
	"github.com/zekurio/alloy/server/internal/storage"
	"github.com/zekurio/alloy/server/internal/users"
)

// assetColumn is the "user" column holding each role's public URL.
func assetColumn(role storage.AssetRole) string {
	if role == storage.AssetBanner {
		return "banner"
	}
	return "image"
}

func assetTransform(role storage.AssetRole) media.ImageTransform {
	if role == storage.AssetBanner {
		return media.UserBanner
	}
	return media.UserAvatar
}

// AssetLimit is the upload limit of a role, with the label its errors use.
func (s *Service) AssetLimit(role storage.AssetRole) (label string, maxBytes int64) {
	limits := s.settings.UploadLimits()
	if role == storage.AssetBanner {
		return "Banner", limits.BannerMaxBytes
	}
	return "Avatar", limits.AvatarMaxBytes
}

func tooLarge(label string, maxBytes int64) *httpx.Error {
	mb := strconv.FormatFloat(float64(maxBytes)/1024/1024, 'f', -1, 64)
	return httpx.PayloadTooLarge(label + " too large. Max " + mb + " MB")
}

func emptyImage() *httpx.Error {
	return httpx.BadRequest("Empty image data").WithCode("empty_image")
}

func invalidImage(message string) *httpx.Error {
	return httpx.BadRequest(message).WithCode("invalid_image")
}

// imageContentTypes are the declared types an avatar or banner may have.
var imageContentTypes = map[string]bool{
	media.ContentTypeJPEG: true,
	media.ContentTypePNG:  true,
	media.ContentTypeWebP: true,
}

// SpooledImage is an uploaded image body on disk.
type SpooledImage struct {
	Path        string
	Size        int64
	ContentType string
}

// Remove deletes the file.
func (i *SpooledImage) Remove() {
	if i != nil && i.Path != "" {
		os.Remove(i.Path) //nolint:errcheck
	}
}

// ReceiveAssetImage takes a raw avatar or banner request body into a
// temporary file, never into memory, checking in the order the spec gives:
// the role's byte limit (413, from Content-Length before reading when it is
// declared), an empty body (empty_image), then the declared type (415). The
// caller removes the file.
func (s *Service) ReceiveAssetImage(r *http.Request, role storage.AssetRole) (*SpooledImage, error) {
	label, maxBytes := s.AssetLimit(role)
	if r.ContentLength > maxBytes {
		return nil, tooLarge(label, maxBytes)
	}
	file, err := os.CreateTemp(s.tempDir, "alloy-user-asset-*")
	if err != nil {
		return nil, fmt.Errorf("create upload file: %w", err)
	}
	out := &SpooledImage{Path: file.Name()}
	written, err := io.Copy(file, io.LimitReader(r.Body, maxBytes+1))
	if closeErr := file.Close(); err == nil {
		err = closeErr
	}
	if err == nil && written > maxBytes {
		err = tooLarge(label, maxBytes)
	}
	if err == nil && written == 0 {
		err = emptyImage()
	}
	if err == nil {
		out.ContentType = mediaType(r.Header.Get("Content-Type"))
		if !imageContentTypes[out.ContentType] {
			err = httpx.UnsupportedMediaType("Unsupported image type")
		}
	}
	if err != nil {
		out.Remove()
		if errors.Is(err, io.ErrUnexpectedEOF) {
			return nil, httpx.BadRequest("Request body ended early").WithCause(err)
		}
		return nil, err
	}
	out.Size = written
	return out, nil
}

func mediaType(header string) string {
	parsed, _, err := mime.ParseMediaType(header)
	if err != nil {
		return ""
	}
	return strings.ToLower(parsed)
}

// AssetExpectation makes an upload conditional: it only lands while the
// role's URL and the row's revision (updated_at as Postgres prints it) are
// still these.
type AssetExpectation struct {
	CurrentURL *string
	Revision   string
}

// ConditionalUploadMatches is legacy userAssetConditionalUploadMatches: an
// unconditional upload always matches; a conditional one matches while
// neither the URL nor the revision has moved.
func ConditionalUploadMatches(currentURL *string, currentRevision string, expected *AssetExpectation) bool {
	if expected == nil {
		return true
	}
	return deref(currentURL) == deref(expected.CurrentURL) &&
		(currentURL == nil) == (expected.CurrentURL == nil) &&
		currentRevision == expected.Revision
}

func userAssetDeletionIntents(userID string, input storage.ManagedAssetDeletion) []storage.DeletionInput {
	return storage.ManagedAssetDeletionIntents(storage.UserAssetPathPrefix, userID, input)
}

// UploadUserAsset replaces the user's avatar or banner with the image at
// image.Path. The image is validated against its declared type, oriented,
// resized to the role's exact size and encoded as WebP by ffmpeg, then
// stored under a new key and swapped in.
//
// The order keeps every object known to the deletion ledger: the new key is
// reserved (a delayed deletion intent) and fenced before its bytes are
// written; the row swap, the adoption of the reservation and the deletion
// intent for the displaced object commit together; a rejected swap queues
// the new object instead. A crash anywhere in between leaves at most a
// reservation the worker deletes later.
//
// With expected set, the swap only happens while the row still matches it;
// otherwise the current profile is returned unchanged.
func (s *Service) UploadUserAsset(ctx context.Context, userID string, role storage.AssetRole, image *SpooledImage, expected *AssetExpectation) (*users.Public, error) {
	label, maxBytes := s.AssetLimit(role)
	if image.Size == 0 {
		return nil, emptyImage()
	}
	if image.Size > maxBytes {
		return nil, tooLarge(label, maxBytes)
	}
	header, err := media.ValidateImageFile(image.Path, image.ContentType, media.MaxImagePixels)
	switch {
	case errors.Is(err, media.ErrImageTooLarge):
		return nil, httpx.BadRequest(err.Error()).WithCode("image_dimensions_too_large")
	case errors.Is(err, media.ErrEmptyImage):
		return nil, emptyImage()
	case errors.Is(err, media.ErrUnsupportedImage), errors.Is(err, media.ErrImageTypeMismatch),
		errors.Is(err, media.ErrImageDimensions):
		return nil, invalidImage(err.Error())
	case err != nil:
		return nil, fmt.Errorf("validate %s: %w", role, err)
	}

	resized, err := os.CreateTemp(s.tempDir, "alloy-user-asset-*.webp")
	if err != nil {
		return nil, fmt.Errorf("create %s output: %w", role, err)
	}
	resizedPath := resized.Name()
	resized.Close()
	defer os.Remove(resizedPath) //nolint:errcheck
	if err := s.media.TransformImage(ctx, image.Path, header, resizedPath, assetTransform(role)); err != nil {
		if ctx.Err() != nil {
			return nil, ctx.Err()
		}
		// Image jobs share a few slots; a full queue is the server being
		// busy, not a bad image.
		if errors.Is(err, media.ErrBusy) {
			busy := httpx.TooManyRequests(5)
			busy.Message = "Too many images are being processed"
			return nil, busy
		}
		s.log.Error("failed to process user asset upload", "role", string(role), "err", err)
		return nil, invalidImage("Could not process image")
	}

	attemptID := randomUUID()
	key, err := storage.VersionedAssetKey(userID, role, attemptID)
	if err != nil {
		return nil, err
	}
	writes := []storage.ObjectRef{{Namespace: storage.NamespaceAssets, Key: key}}
	var (
		user   *users.Public
		queued int
	)
	// Reserved before the write and fenced until the swap commits. If either
	// fails, or the process dies in between, the reservation deletes the
	// object unless a row points at it.
	err = s.storage.WithReservedWrites(ctx, writes, attemptID, func() error {
		if err := putFile(s.storage.Assets, key, resizedPath); err != nil {
			return fmt.Errorf("store %s: %w", role, err)
		}
		return db.Tx(ctx, s.pool, func(tx pgx.Tx) error {
			var err error
			user, queued, err = swapUserAsset(ctx, tx, userID, role, key, attemptID, expected)
			return err
		})
	})
	if err != nil {
		return nil, err
	}
	// Woken only once the fence is gone, which would otherwise just defer
	// the deletions just queued.
	if queued > 0 {
		s.storage.Deletions.Wake()
	}
	if user == nil {
		return nil, errUserNotPersisted()
	}
	return user, nil
}

func putFile(store *storage.Store, key, path string) error {
	file, err := os.Open(path)
	if err != nil {
		return err
	}
	defer file.Close()
	_, err = store.Put(key, file)
	return err
}

func errUserNotPersisted() error {
	return httpx.Internal(errors.New("user update did not persist"))
}

// swapUserAsset is the transaction of UploadUserAsset.
func swapUserAsset(ctx context.Context, tx pgx.Tx, userID string, role storage.AssetRole, key, attemptID string, expected *AssetExpectation) (*users.Public, int, error) {
	column := assetColumn(role)
	reject := func(reason string) error {
		_, err := storage.EnqueueDeletion(ctx, tx, storage.PrewriteAssetDeletionIntent(key, attemptID, reason))
		return err
	}

	var (
		current  users.Public
		revision string
	)
	err := tx.QueryRow(ctx,
		`select `+users.PublicColumns+`, u.updated_at::text from "user" as u where u.id = $1 for update`, userID,
	).Scan(append(current.ScanTargets(), &revision)...)
	if db.IsNoRows(err) {
		if err := reject("user row missing after asset upload"); err != nil {
			return nil, 0, err
		}
		// The rejection must commit, so the error goes out after it.
		return nil, 1, nil
	}
	if err != nil {
		return nil, 0, fmt.Errorf("lock user: %w", err)
	}

	previous := current.Image
	if role == storage.AssetBanner {
		previous = current.Banner
	}
	if !ConditionalUploadMatches(previous, revision, expected) {
		if err := reject("conditional user asset upload rejected"); err != nil {
			return nil, 0, err
		}
		return &current, 1, nil
	}

	now := time.Now()
	var updated users.Public
	err = tx.QueryRow(ctx,
		`update "user" as u set `+column+` = $2, updated_at = $3 where u.id = $1 returning `+users.PublicColumns,
		userID, storage.UserAssetURL(key, now), now,
	).Scan(updated.ScanTargets()...)
	if err != nil {
		return nil, 0, fmt.Errorf("update user %s: %w", role, err)
	}

	// The pointer and the reservation change atomically. An uncertain commit
	// is still safe: the live reference blocks the re-enqueued deletion.
	if err := storage.AdoptWrites(ctx, tx, []storage.ObjectRef{{Namespace: storage.NamespaceAssets, Key: key}}); err != nil {
		return nil, 0, err
	}
	displaced := userAssetDeletionIntents(userID, storage.ManagedAssetDeletion{
		Role:        role,
		PreviousURL: deref(previous),
		RetainedKey: key,
		Reason:      string(role) + " replaced",
		Source:      storage.DeletionSource{Type: "user-asset", ID: userID},
	})
	if err := storage.EnqueueDeletions(ctx, tx, displaced); err != nil {
		return nil, 0, err
	}
	return &updated, len(displaced), nil
}

// RemoveUserAsset clears the user's avatar or banner, bumps updated_at and
// queues the stored object for deletion, in one transaction. Clearing an
// absent asset still bumps updated_at.
func (s *Service) RemoveUserAsset(ctx context.Context, userID string, role storage.AssetRole) (*users.Public, error) {
	column := assetColumn(role)
	var queued int
	user, err := db.TxValue(ctx, s.pool, func(tx pgx.Tx) (*users.Public, error) {
		var previous *string
		err := tx.QueryRow(ctx,
			`select `+column+` from "user" where id = $1 for update`, userID,
		).Scan(&previous)
		if db.IsNoRows(err) {
			return nil, errUserNotPersisted()
		}
		if err != nil {
			return nil, fmt.Errorf("lock user: %w", err)
		}
		var updated users.Public
		err = tx.QueryRow(ctx,
			`update "user" as u set `+column+` = null, updated_at = $2 where u.id = $1 returning `+users.PublicColumns,
			userID, time.Now(),
		).Scan(updated.ScanTargets()...)
		if err != nil {
			return nil, fmt.Errorf("clear user %s: %w", role, err)
		}
		intents := userAssetDeletionIntents(userID, storage.ManagedAssetDeletion{
			Role:        role,
			PreviousURL: deref(previous),
			Reason:      string(role) + " removed",
			Source:      storage.DeletionSource{Type: "user-asset", ID: userID},
		})
		if err := storage.EnqueueDeletions(ctx, tx, intents); err != nil {
			return nil, err
		}
		queued = len(intents)
		return &updated, nil
	})
	if err != nil {
		return nil, err
	}
	if queued > 0 {
		s.storage.Deletions.Wake()
	}
	return user, nil
}
