package games

import (
	"context"
	"fmt"
	"regexp"
	"strconv"
	"strings"
	"sync"
	"time"

	"github.com/jackc/pgx/v5"

	"github.com/zekurio/alloy/server/internal/db"
	"github.com/zekurio/alloy/server/internal/httpx"
)

// AssetPathPrefix is the public path of uploaded game artwork; the stored
// URL is this prefix, the storage key and a version query.
const AssetPathPrefix = "/api/v1/assets/games/"

// AssetKeyPattern matches the storage key of an uploaded game asset:
// aa/bb/<game uuid>/<role>-<32 hex>.webp, sharded by the id's first bytes.
var AssetKeyPattern = regexp.MustCompile(
	`(?i)^[0-9a-f]{2}/[0-9a-f]{2}/[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}/(?:hero|grid|logo|icon)-[0-9a-f]{32}\.webp$`)

var assetVersionPattern = regexp.MustCompile(`^[0-9a-f]{32}\.webp$`)

// AssetImagePath is the stored URL of an uploaded asset: the key plus a
// version (updatedAt in base-36 milliseconds) so clients refetch after a
// change.
func AssetImagePath(key string, updatedAt time.Time) string {
	return AssetPathPrefix + key + "?v=" + strconv.FormatInt(updatedAt.UnixMilli(), 36)
}

// assetRoleKeyBase is the key prefix every version of one role of a game
// shares: aa/bb/<id>/<role>.
func assetRoleKeyBase(gameID, role string) string {
	hex := strings.ReplaceAll(gameID, "-", "")
	if len(hex) < 4 {
		return gameID + "/" + role
	}
	return hex[:2] + "/" + hex[2:4] + "/" + gameID + "/" + role
}

// StorageDeletion is a storage object to delete once the transaction that
// stops referencing it commits (the storage package's deletion ledger).
type StorageDeletion struct {
	Namespace  string // always "assets" for game artwork
	Key        string
	Reason     string
	SourceType string // "game-asset"
	SourceID   string // the game id
}

// DeletionQueue is what this package needs from the storage package's
// deletion ledger.
type DeletionQueue interface {
	// Enqueue records deletions in tx, so they commit or roll back with the
	// row change that orphaned the objects.
	Enqueue(ctx context.Context, tx pgx.Tx, deletions []StorageDeletion) error
	// Wake asks the deletion worker to look now. Called after commit.
	Wake()
}

// DeletionQueueFuncs adapts two functions to a DeletionQueue.
type DeletionQueueFuncs struct {
	EnqueueFunc func(ctx context.Context, tx pgx.Tx, deletions []StorageDeletion) error
	WakeFunc    func()
}

func (f DeletionQueueFuncs) Enqueue(ctx context.Context, tx pgx.Tx, deletions []StorageDeletion) error {
	return f.EnqueueFunc(ctx, tx, deletions)
}

func (f DeletionQueueFuncs) Wake() {
	if f.WakeFunc != nil {
		f.WakeFunc()
	}
}

// AssetDeletions returns the deletion of the uploaded object previousURL
// names, unless it is retainedKey. URLs that are not this game's uploaded
// artwork for role (SteamGridDB URLs, another game's or role's key, a key
// that is not <role>-<32 hex>.webp) yield none: only objects this server
// wrote for this slot are ever deleted.
func AssetDeletions(gameID, role string, previousURL *string, retainedKey, reason string) []StorageDeletion {
	key, ok := managedAssetKey(previousURL, gameID, role)
	if !ok || (retainedKey != "" && strings.EqualFold(key, retainedKey)) {
		return nil
	}
	return []StorageDeletion{{
		Namespace:  "assets",
		Key:        key,
		Reason:     reason,
		SourceType: "game-asset",
		SourceID:   gameID,
	}}
}

func managedAssetKey(publicURL *string, gameID, role string) (string, bool) {
	if publicURL == nil || *publicURL == "" {
		return "", false
	}
	base, _, _ := strings.Cut(*publicURL, "?")
	key, ok := strings.CutPrefix(base, AssetPathPrefix)
	if !ok {
		return "", false
	}
	roleBase := strings.ToLower(assetRoleKeyBase(gameID, role)) + "-"
	normalized := strings.ToLower(key)
	version, ok := strings.CutPrefix(normalized, roleBase)
	if !ok || !assetVersionPattern.MatchString(version) {
		return "", false
	}
	return key, true
}

// keyedMutex serialises work per key without a global lock on the path.
type keyedMutex struct {
	mu    sync.Mutex
	locks map[string]*keyedLock
}

type keyedLock struct {
	ch   chan struct{}
	refs int
}

func (k *keyedMutex) lock(ctx context.Context, key string) (func(), error) {
	k.mu.Lock()
	if k.locks == nil {
		k.locks = make(map[string]*keyedLock)
	}
	entry := k.locks[key]
	if entry == nil {
		entry = &keyedLock{ch: make(chan struct{}, 1)}
		k.locks[key] = entry
	}
	entry.refs++
	k.mu.Unlock()

	release := func() {
		k.mu.Lock()
		entry.refs--
		if entry.refs == 0 {
			delete(k.locks, key)
		}
		k.mu.Unlock()
	}
	select {
	case entry.ch <- struct{}{}:
		return func() {
			<-entry.ch
			release()
		}, nil
	case <-ctx.Done():
		release()
		return nil, ctx.Err()
	}
}

// LockAsset serialises artwork changes of one game (uploads, URL swaps,
// removal, deletion) in this process, so two changes cannot both read the
// same previous object and one of them leak or double-delete it. Call the
// returned function to unlock.
func (s *Service) LockAsset(ctx context.Context, gameID string) (unlock func(), err error) {
	return s.assetLocks.lock(ctx, gameID)
}

// LockRef locks the game row for update in tx and returns it, or nil. The
// row lock also blocks the foreign-key check of a clip being attached.
func LockRef(ctx context.Context, tx pgx.Tx, gameID string) (*Ref, error) {
	if !httpx.IsUUID(gameID) {
		return nil, nil
	}
	var row RefRow
	err := tx.QueryRow(ctx, `select `+RefColumns+` from game g where g.id = $1 for update`, gameID).
		Scan(row.ScanTargets()...)
	if db.IsNoRows(err) {
		return nil, nil
	}
	if err != nil {
		return nil, fmt.Errorf("lock game: %w", err)
	}
	return row.Ref(), nil
}

// AssetURL returns the stored URL of one artwork role.
func (r *Ref) AssetURL(role string) *string {
	switch role {
	case RoleHero:
		return r.HeroURL
	case RoleGrid:
		return r.GridURL
	case RoleLogo:
		return r.LogoURL
	case RoleIcon:
		return r.IconURL
	}
	return nil
}

// assetColumn names the URL column of a role and its BlurHash column, if
// the role has one (only hero and grid get placeholders).
func assetColumn(role string) (urlColumn, blurColumn string) {
	switch role {
	case RoleHero:
		return "hero_url", "hero_blur_hash"
	case RoleGrid:
		return "grid_url", "grid_blur_hash"
	case RoleLogo:
		return "logo_url", ""
	case RoleIcon:
		return "icon_url", ""
	}
	panic("games: unknown asset role " + role)
}

func errUnknownGame() error { return httpx.NotFound("Unknown game") }

// UpdateInput is an admin edit of a game. Absent fields are untouched; a
// null asset URL or release date clears it.
type UpdateInput struct {
	Name        *string
	Slug        *string
	ReleaseDate httpx.Optional[time.Time]
	HeroURL     httpx.Optional[string]
	GridURL     httpx.Optional[string]
	LogoURL     httpx.Optional[string]
	IconURL     httpx.Optional[string]
}

func (in *UpdateInput) assetURL(role string) httpx.Optional[string] {
	switch role {
	case RoleHero:
		return in.HeroURL
	case RoleGrid:
		return in.GridURL
	case RoleLogo:
		return in.LogoURL
	default:
		return in.IconURL
	}
}

// Update applies an admin edit and returns the game as the admin list shows
// it. Any edit moves the row to source custom, which stops SteamGridDB
// refreshes from overwriting it (the SteamGridDB id is kept). A slug is
// re-slugified and made unique ignoring this game's own. Hero and grid URLs
// get a BlurHash fetched before the row is locked; a failed fetch stores
// none. An uploaded object a URL replaces is queued for deletion. An unknown
// game is a 404 *httpx.Error.
func (s *Service) Update(ctx context.Context, gameID string, in UpdateInput) (*ListItem, error) {
	set := []string{"updated_at = $2", "source = 'custom'"}
	args := []any{gameID, s.now()}
	add := func(column string, value any) {
		args = append(args, value)
		set = append(set, column+" = $"+strconv.Itoa(len(args)))
	}

	hasAssetUpdate := false
	for _, role := range AssetRoles {
		value := in.assetURL(role)
		if !value.Set {
			continue
		}
		hasAssetUpdate = true
		urlColumn, blurColumn := assetColumn(role)
		add(urlColumn, value.Ptr())
		if blurColumn != "" {
			add(blurColumn, s.urlBlurHash(ctx, value.Ptr()))
		}
	}
	if in.Name != nil {
		add("name", *in.Name)
	}
	if in.Slug != nil {
		slug, err := AvailableSlug(ctx, s.pool, *in.Slug, SlugExclude{GameID: gameID})
		if err != nil {
			return nil, err
		}
		add("slug", slug)
	}
	if in.ReleaseDate.Set {
		add("release_date", in.ReleaseDate.Ptr())
	}

	if hasAssetUpdate {
		unlock, err := s.LockAsset(ctx, gameID)
		if err != nil {
			return nil, err
		}
		defer unlock()
	}

	queued := 0
	err := db.Tx(ctx, s.pool, func(tx pgx.Tx) error {
		locked, err := LockRef(ctx, tx, gameID)
		if err != nil {
			return err
		}
		if locked == nil {
			return errUnknownGame()
		}
		var deletions []StorageDeletion
		for _, role := range AssetRoles {
			if in.assetURL(role).Set {
				deletions = append(deletions, AssetDeletions(gameID, role, locked.AssetURL(role), "", role+" URL replaced")...)
			}
		}
		if _, err := tx.Exec(ctx, `update game set `+strings.Join(set, ", ")+` where id = $1`, args...); err != nil {
			return fmt.Errorf("update game: %w", err)
		}
		queued = len(deletions)
		return s.enqueueDeletions(ctx, tx, deletions)
	})
	if err != nil {
		return nil, err
	}
	if queued > 0 {
		s.deletions.Wake()
	}
	return s.adminGameAfterWrite(ctx, gameID)
}

// Delete removes a game no clip references (in any status) and queues its
// uploaded artwork for deletion: 404 for an unknown game, 409 game_has_clips
// otherwise. The check and the delete share one transaction with the row
// locked, which also blocks clips from being attached meanwhile.
func (s *Service) Delete(ctx context.Context, gameID string) error {
	unlock, err := s.LockAsset(ctx, gameID)
	if err != nil {
		return err
	}
	defer unlock()

	queued := 0
	err = db.Tx(ctx, s.pool, func(tx pgx.Tx) error {
		locked, err := LockRef(ctx, tx, gameID)
		if err != nil {
			return err
		}
		if locked == nil {
			return errUnknownGame()
		}
		var used bool
		if err := tx.QueryRow(ctx, `select exists (select 1 from clip where game_id = $1)`, gameID).Scan(&used); err != nil {
			return fmt.Errorf("check game clips: %w", err)
		}
		if used {
			return httpx.Conflict("Only games without clips can be deleted.").WithCode("game_has_clips")
		}
		var deletions []StorageDeletion
		for _, role := range AssetRoles {
			deletions = append(deletions, AssetDeletions(gameID, role, locked.AssetURL(role), "", "game deleted")...)
		}
		if err := s.enqueueDeletions(ctx, tx, deletions); err != nil {
			return err
		}
		if _, err := tx.Exec(ctx, `delete from game where id = $1`, gameID); err != nil {
			return fmt.Errorf("delete game: %w", err)
		}
		queued = len(deletions)
		return nil
	})
	if err != nil {
		return err
	}
	if queued > 0 {
		s.deletions.Wake()
	}
	return nil
}

// RemoveAsset clears one artwork role (moving the game to source custom)
// and queues the uploaded object it pointed at for deletion.
func (s *Service) RemoveAsset(ctx context.Context, gameID, role string) (*ListItem, error) {
	unlock, err := s.LockAsset(ctx, gameID)
	if err != nil {
		return nil, err
	}
	defer unlock()

	urlColumn, blurColumn := assetColumn(role)
	set := urlColumn + " = null"
	if blurColumn != "" {
		set += ", " + blurColumn + " = null"
	}
	queued := 0
	err = db.Tx(ctx, s.pool, func(tx pgx.Tx) error {
		locked, err := LockRef(ctx, tx, gameID)
		if err != nil {
			return err
		}
		if locked == nil {
			return errUnknownGame()
		}
		deletions := AssetDeletions(gameID, role, locked.AssetURL(role), "", role+" removed")
		if _, err := tx.Exec(ctx,
			`update game set `+set+`, updated_at = $2, source = 'custom' where id = $1`, gameID, s.now()); err != nil {
			return fmt.Errorf("clear game asset: %w", err)
		}
		queued = len(deletions)
		return s.enqueueDeletions(ctx, tx, deletions)
	})
	if err != nil {
		return nil, err
	}
	if queued > 0 {
		s.deletions.Wake()
	}
	return s.adminGameAfterWrite(ctx, gameID)
}

// UploadedAsset is artwork already written to storage under Key.
type UploadedAsset struct {
	Role     string
	Key      string
	BlurHash *string // hero and grid only
}

// SetUploadedAsset points one role at a freshly stored object inside tx:
// it locks the row, swaps the URL (versioned by updatedAt), moves the game
// to source custom and queues the object it replaces for deletion. found is
// false when the game no longer exists; the caller then disposes of its
// upload. queued tells the caller to wake the deletion worker after commit
// (and after its storage write fence is gone). Hold LockAsset around the
// whole upload.
func (s *Service) SetUploadedAsset(ctx context.Context, tx pgx.Tx, gameID string, asset UploadedAsset, updatedAt time.Time) (found bool, queued int, err error) {
	locked, err := LockRef(ctx, tx, gameID)
	if err != nil || locked == nil {
		return false, 0, err
	}
	urlColumn, blurColumn := assetColumn(asset.Role)
	set := urlColumn + " = $3"
	args := []any{gameID, updatedAt, AssetImagePath(asset.Key, updatedAt)}
	if blurColumn != "" {
		set += ", " + blurColumn + " = $4"
		args = append(args, asset.BlurHash)
	}
	if _, err := tx.Exec(ctx,
		`update game set `+set+`, updated_at = $2, source = 'custom' where id = $1`, args...); err != nil {
		return false, 0, fmt.Errorf("set game asset: %w", err)
	}
	deletions := AssetDeletions(gameID, asset.Role, locked.AssetURL(asset.Role), asset.Key, asset.Role+" replaced")
	if err := s.enqueueDeletions(ctx, tx, deletions); err != nil {
		return false, 0, err
	}
	return true, len(deletions), nil
}

// CustomGame is an admin-created game with its already stored artwork.
type CustomGame struct {
	ID          string
	Name        string
	Slug        string // from AvailableSlug
	ReleaseDate *time.Time
	Assets      []UploadedAsset
	UpdatedAt   time.Time
}

// InsertCustom inserts an admin-created game (source custom, no SteamGridDB
// id) inside tx, with its artwork URLs versioned by UpdatedAt.
func InsertCustom(ctx context.Context, tx pgx.Tx, game CustomGame) error {
	columns := []string{"id", "source", "name", "slug", "release_date", "updated_at"}
	args := []any{game.ID, SourceCustom, game.Name, game.Slug, game.ReleaseDate, game.UpdatedAt}
	for _, asset := range game.Assets {
		urlColumn, blurColumn := assetColumn(asset.Role)
		columns = append(columns, urlColumn)
		args = append(args, AssetImagePath(asset.Key, game.UpdatedAt))
		if blurColumn != "" {
			columns = append(columns, blurColumn)
			args = append(args, asset.BlurHash)
		}
	}
	placeholders := make([]string, len(args))
	for i := range args {
		placeholders[i] = "$" + strconv.Itoa(i+1)
	}
	_, err := tx.Exec(ctx, `insert into game (`+strings.Join(columns, ", ")+`) values (`+strings.Join(placeholders, ", ")+`)`, args...)
	if err != nil {
		return fmt.Errorf("insert custom game: %w", err)
	}
	return nil
}

func (s *Service) enqueueDeletions(ctx context.Context, tx pgx.Tx, deletions []StorageDeletion) error {
	if len(deletions) == 0 {
		return nil
	}
	if s.deletions == nil {
		return fmt.Errorf("games: no deletion queue configured")
	}
	if err := s.deletions.Enqueue(ctx, tx, deletions); err != nil {
		return fmt.Errorf("enqueue game asset deletions: %w", err)
	}
	return nil
}

func (s *Service) adminGameAfterWrite(ctx context.Context, gameID string) (*ListItem, error) {
	item, err := s.AdminGame(ctx, s.pool, gameID)
	if err != nil {
		return nil, err
	}
	if item == nil {
		return nil, fmt.Errorf("game %s did not persist", gameID)
	}
	return item, nil
}

// urlBlurHash computes the placeholder of an admin-supplied artwork URL.
// The admin chose the URL, so any http(s) origin is fetched; a failure
// stores none.
func (s *Service) urlBlurHash(ctx context.Context, imageURL *string) *string {
	if imageURL == nil || *imageURL == "" || s.blurHash == nil {
		return nil
	}
	hash, err := s.blurHash(ctx, *imageURL)
	if err != nil {
		s.log.Warn("failed to compute blurhash", "url", *imageURL, "err", err)
		return nil
	}
	return &hash
}
