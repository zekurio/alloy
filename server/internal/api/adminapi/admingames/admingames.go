// Package admingames stores admin-uploaded game artwork: it validates and
// re-encodes an uploaded image through ffmpeg, writes it to the asset store
// and points a game row at it, for createAdminGame and
// replaceAdminGameAsset.
//
// Every write follows the same order so a crash at any point leaves no
// object the deletion ledger does not know about: the object is reserved in
// the ledger (a delayed deletion intent) before its bytes are written, and
// the transaction that points a row at it cancels the reservation. An object
// left behind by a failed write or a dead process is deleted once the
// reservation comes due; the object a new upload replaces is queued for
// deletion in the same transaction that stops referencing it.
package admingames

import (
	"context"
	"crypto/rand"
	"errors"
	"fmt"
	"log/slog"
	"net/http"
	"os"
	"strconv"
	"time"

	"github.com/jackc/pgx/v5"
	"github.com/jackc/pgx/v5/pgxpool"

	"github.com/zekurio/alloy/server/internal/db"
	"github.com/zekurio/alloy/server/internal/games"
	"github.com/zekurio/alloy/server/internal/httpx"
	"github.com/zekurio/alloy/server/internal/media"
	"github.com/zekurio/alloy/server/internal/storage"
)

// Options are the dependencies of a Store.
type Options struct {
	Pool    *pgxpool.Pool
	Games   *games.Service
	Storage *storage.Storage
	Media   *media.Tools
	// TempDir holds processed images until they are stored; "" uses the
	// system temporary directory.
	TempDir string
	Logger  *slog.Logger
	// Now stamps updated_at and the asset URL versions.
	Now func() time.Time
}

// Store writes admin game artwork.
type Store struct {
	pool    *pgxpool.Pool
	games   *games.Service
	storage *storage.Storage
	media   *media.Tools
	tempDir string
	log     *slog.Logger
	now     func() time.Time
}

// New builds a Store.
func New(opts Options) *Store {
	if opts.Logger == nil {
		opts.Logger = slog.Default()
	}
	if opts.Now == nil {
		opts.Now = time.Now
	}
	return &Store{
		pool:    opts.Pool,
		games:   opts.Games,
		storage: opts.Storage,
		media:   opts.Media,
		tempDir: opts.TempDir,
		log:     opts.Logger.With("scope", "admin-games"),
		now:     opts.Now,
	}
}

// Content types an artwork upload may declare.
var imageContentTypes = map[string]bool{
	media.ContentTypeJPEG: true,
	media.ContentTypePNG:  true,
	media.ContentTypeWebP: true,
}

// IsImageContentType reports whether an upload may declare contentType.
func IsImageContentType(contentType string) bool { return imageContentTypes[contentType] }

// Standardised output per role. Hero and grid are cropped to a fixed frame;
// logo and icon keep their aspect ratio and transparency.
func transform(role string) media.ImageTransform {
	switch role {
	case games.RoleHero:
		return media.GameHero
	case games.RoleGrid:
		return media.GameGrid
	case games.RoleLogo:
		return media.GameLogo
	default:
		return media.GameIcon
	}
}

// Only hero and grid get a BlurHash placeholder.
func hasBlurHash(role string) bool { return role == games.RoleHero || role == games.RoleGrid }

// InvalidImage is the 400 for an image that cannot be used.
func InvalidImage(message string) *httpx.Error {
	return httpx.NewError(http.StatusBadRequest, "invalid_image", message)
}

// Prepared is a processed image waiting to be stored. Close removes its
// temporary file.
type Prepared struct {
	Role     string
	path     string
	BlurHash *string
}

// Close removes the temporary file. It is safe on nil.
func (p *Prepared) Close() {
	if p != nil && p.path != "" {
		os.Remove(p.path) //nolint:errcheck
		p.path = ""
	}
}

// Upload is an uploaded image as received: a file on disk of size bytes,
// with the Content-Type the client declared.
type Upload struct {
	Path        string
	Size        int64
	ContentType string
}

// Prepare checks an upload and re-encodes it for role: non-empty
// (400 invalid_image), at most maxBytes (413), a declared JPEG, PNG or WebP
// type (415), and bytes that are a valid image of that type within the pixel
// cap (400 invalid_image). The image is EXIF-rotated, resized to the role's
// frame and written as WebP; hero and grid also get a BlurHash, whose
// failure only leaves it out.
func (s *Store) Prepare(ctx context.Context, role string, in Upload, maxBytes int64) (*Prepared, error) {
	if in.Size == 0 {
		return nil, InvalidImage(media.ErrEmptyImage.Error())
	}
	if in.Size > maxBytes {
		return nil, httpx.PayloadTooLarge("Image too large. Max " + formatMiB(maxBytes) + " MB")
	}
	if !imageContentTypes[in.ContentType] {
		return nil, httpx.UnsupportedMediaType("Unsupported image type")
	}
	header, err := media.ValidateImageFile(in.Path, in.ContentType, 0)
	if err != nil {
		if isValidationError(err) {
			return nil, InvalidImage(err.Error())
		}
		return nil, fmt.Errorf("validate %s image: %w", role, err)
	}

	out, err := os.CreateTemp(s.tempDir, "alloy-game-asset-*.webp")
	if err != nil {
		return nil, fmt.Errorf("create %s image file: %w", role, err)
	}
	out.Close()
	prepared := &Prepared{Role: role, path: out.Name()}
	if err := s.media.TransformImage(ctx, in.Path, header, prepared.path, transform(role)); err != nil {
		prepared.Close()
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
		s.log.Error("failed to process "+role+" image", "err", err)
		return nil, InvalidImage("Could not process image")
	}
	if hasBlurHash(role) {
		if hash, err := s.media.ImageBlurHash(ctx, prepared.path); err == nil {
			prepared.BlurHash = &hash
		}
	}
	return prepared, nil
}

func isValidationError(err error) bool {
	for _, target := range []error{
		media.ErrEmptyImage, media.ErrUnsupportedImage, media.ErrImageTypeMismatch,
		media.ErrImageDimensions, media.ErrImageTooLarge,
	} {
		if errors.Is(err, target) {
			return true
		}
	}
	return false
}

// formatMiB writes bytes in MiB the way JavaScript prints a number: no
// trailing zeros, so 10 MiB is "10" and 1.5 MiB "1.5".
func formatMiB(bytes int64) string {
	return strconv.FormatFloat(float64(bytes)/1024/1024, 'f', -1, 64)
}

// CustomGame is the metadata of a game being created.
type CustomGame struct {
	Name        string
	ReleaseDate *time.Time
	// Assets are the prepared images, at most one per role.
	Assets []*Prepared
}

// Create stores the artwork and inserts the game (source custom, no
// SteamGridDB id) with a free slug for its name, returning it as the admin
// list shows it. The objects are reserved before they are written and the
// insert adopts them, so an insert that fails, or a process that dies in
// between, leaves only objects the ledger deletes.
func (s *Store) Create(ctx context.Context, in CustomGame) (*games.ListItem, error) {
	gameID := NewUUID()
	attemptID := NewUUID()
	writes := make([]storage.ObjectRef, len(in.Assets))
	uploaded := make([]games.UploadedAsset, len(in.Assets))
	for i, asset := range in.Assets {
		key, err := storage.VersionedAssetKey(gameID, storage.AssetRole(asset.Role), NewUUID())
		if err != nil {
			return nil, err
		}
		writes[i] = storage.ObjectRef{Namespace: storage.NamespaceAssets, Key: key}
		uploaded[i] = games.UploadedAsset{Role: asset.Role, Key: key, BlurHash: asset.BlurHash}
	}

	err := s.storage.WithReservedWrites(ctx, writes, attemptID, func() error {
		for i, asset := range in.Assets {
			if _, err := s.storage.Assets.UploadFromFile(asset.path, writes[i].Key); err != nil {
				return fmt.Errorf("store %s image: %w", asset.Role, err)
			}
		}
		updatedAt := s.now()
		// A concurrent create can take the slug between the lookup and the
		// insert; the insert then runs again with the next free one.
		return games.WithAvailableSlug(ctx, s.pool, in.Name, games.SlugExclude{}, func(slug string) error {
			return db.Tx(ctx, s.pool, func(tx pgx.Tx) error {
				err := games.InsertCustom(ctx, tx, games.CustomGame{
					ID:          gameID,
					Name:        in.Name,
					Slug:        slug,
					ReleaseDate: in.ReleaseDate,
					Assets:      uploaded,
					UpdatedAt:   updatedAt,
				})
				if err != nil {
					return err
				}
				return storage.AdoptWrites(ctx, tx, writes)
			})
		})
	})
	if err != nil {
		return nil, err
	}
	return s.adminGame(ctx, gameID)
}

// Upload stores a prepared image and points the game's role at it, queueing
// the uploaded object it replaces for deletion. Hold no lock: Upload takes
// the game's artwork lock itself. An unknown game is a 404, and the object
// just written is then queued for deletion right away.
func (s *Store) Upload(ctx context.Context, gameID string, asset *Prepared) (*games.ListItem, error) {
	attemptID := NewUUID()
	key, err := storage.VersionedAssetKey(gameID, storage.AssetRole(asset.Role), attemptID)
	if err != nil {
		return nil, err
	}
	writes := []storage.ObjectRef{{Namespace: storage.NamespaceAssets, Key: key}}

	unlock, err := s.games.LockAsset(ctx, gameID)
	if err != nil {
		return nil, err
	}
	defer unlock()

	missing := false
	queued := 0
	err = s.storage.WithReservedWrites(ctx, writes, attemptID, func() error {
		if _, err := s.storage.Assets.UploadFromFile(asset.path, key); err != nil {
			return fmt.Errorf("store %s image: %w", asset.Role, err)
		}
		return db.Tx(ctx, s.pool, func(tx pgx.Tx) error {
			now := s.now()
			found, replaced, err := s.games.SetUploadedAsset(ctx, tx, gameID,
				games.UploadedAsset{Role: asset.Role, Key: key, BlurHash: asset.BlurHash}, now)
			if err != nil {
				return err
			}
			if !found {
				// The game went away while the image was processed. Nothing
				// will point at the object, so it goes now rather than when
				// its reservation comes due.
				intent := storage.PrewriteAssetDeletionIntent(key, attemptID, "game row missing after asset upload")
				intent.RunAt = now
				if _, err := storage.EnqueueDeletion(ctx, tx, intent); err != nil {
					return err
				}
				missing, queued = true, 1
				return nil
			}
			if err := storage.AdoptWrites(ctx, tx, writes); err != nil {
				return err
			}
			queued = replaced
			return nil
		})
	})
	if err != nil {
		return nil, err
	}
	// Woken only once the write fence is gone, which would otherwise defer
	// the deletions just queued.
	if queued > 0 {
		s.storage.Deletions.Wake()
	}
	if missing {
		return nil, httpx.NotFound("Unknown game")
	}
	return s.adminGame(ctx, gameID)
}

func (s *Store) adminGame(ctx context.Context, gameID string) (*games.ListItem, error) {
	item, err := s.games.AdminGame(ctx, s.pool, gameID)
	if err != nil {
		return nil, err
	}
	if item == nil {
		return nil, fmt.Errorf("game %s did not persist", gameID)
	}
	return item, nil
}

// NewUUID returns a random (version 4) UUID.
func NewUUID() string {
	var b [16]byte
	rand.Read(b[:]) //nolint:errcheck // never fails on supported platforms
	b[6] = b[6]&0x0f | 0x40
	b[8] = b[8]&0x3f | 0x80
	return fmt.Sprintf("%x-%x-%x-%x-%x", b[0:4], b[4:6], b[6:8], b[8:10], b[10:16])
}
