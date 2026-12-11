package games

import (
	"context"
	"fmt"
	"strings"
	"time"

	"github.com/jackc/pgx/v5"

	"github.com/zekurio/alloy/server/internal/db"
	"github.com/zekurio/alloy/server/internal/httpx"
	"github.com/zekurio/alloy/server/internal/users"
)

// Media filters a listing counts by (the MediaFilter schema).
const (
	MediaAll   = "all"
	MediaVideo = "video"
	MediaImage = "image"
)

// IsMediaFilter reports whether media is a valid filter value.
func IsMediaFilter(media string) bool {
	return media == MediaAll || media == MediaVideo || media == MediaImage
}

// ListItem is a game with a clip count (the GameListItem schema, and the
// AdminGame schema where the count covers every attached clip).
type ListItem struct {
	Ref
	ClipCount int `json:"clipCount"`
}

// ProfileGame is a game on a user's profile (the ProfileGame schema).
type ProfileGame struct {
	ListItem
	LastClippedAt httpx.Time `json:"lastClippedAt"`
}

// Creator is an author with their clip count in one game (the GameCreator
// schema).
type Creator struct {
	users.Summary
	ClipCount int `json:"clipCount"`
}

// listedClipConditions is the SQL for a publicly listed clip (ready, public,
// author not disabled) of the media kind, for a query over clip c joined to
// "user" u. media must be a valid filter; it is inlined, never user text.
func listedClipConditions(media string) string {
	conditions := `c.status = 'ready' and c.privacy = 'public' and u.disabled_at is null`
	switch media {
	case MediaVideo, MediaImage:
		conditions += ` and c.media_kind = '` + media + `'`
	}
	return conditions
}

// countedClipConditions is listedClipConditions for a query over clip c
// alone, for counts. The author test is an anti-join against the (few)
// disabled users rather than a join to "user", so the count reads only
// clip_listed_game_idx, never clip rows or the user table per clip. Every
// clip has an author, so the two conditions select the same clips.
func countedClipConditions(media string) string {
	conditions := `c.status = 'ready' and c.privacy = 'public'
		and c.author_id not in (select du.id from "user" du where du.disabled_at is not null)`
	switch media {
	case MediaVideo, MediaImage:
		conditions += ` and c.media_kind = '` + media + `'`
	}
	return conditions
}

func checkMedia(media string) error {
	if !IsMediaFilter(media) {
		return fmt.Errorf("games: invalid media filter %q", media)
	}
	return nil
}

// ListGames is the games directory: games with publicly listed clips of the
// media kind, by clip count desc, name asc, id asc. When publicly listed
// clips without a game exist, the Uncategorised placeholder is position 0
// of the sequence, whatever its count. offset indexes that combined
// sequence; more reports whether anything follows the page.
func (s *Service) ListGames(ctx context.Context, media string, offset, limit int) (items []ListItem, more bool, err error) {
	if err := checkMedia(media); err != nil {
		return nil, false, err
	}
	rows, err := s.pool.Query(ctx,
		`with counts as (
			select c.game_id, count(*)::int as clip_count
			from clip c
			where `+countedClipConditions(media)+`
			group by c.game_id
		 )
		 select `+RefColumns+`, k.clip_count
		 from counts k
		 left join game g on g.id = k.game_id
		 order by (k.game_id is not null), k.clip_count desc, g.name asc, g.id asc
		 offset $1 limit $2`,
		offset, limit+1)
	if err != nil {
		return nil, false, fmt.Errorf("list games: %w", err)
	}
	items, err = collectListItems(rows, true)
	if err != nil {
		return nil, false, fmt.Errorf("list games: %w", err)
	}
	if len(items) > limit {
		return items[:limit], true, nil
	}
	return items, false, nil
}

// collectListItems scans RefColumns followed by a count. With
// uncategorised, a row without a game becomes the placeholder.
func collectListItems(rows pgx.Rows, uncategorised bool) ([]ListItem, error) {
	defer rows.Close()
	var items []ListItem
	for rows.Next() {
		var ref RefRow
		var item ListItem
		if err := rows.Scan(append(ref.ScanTargets(), &item.ClipCount)...); err != nil {
			return nil, err
		}
		if r := ref.Ref(); r != nil {
			item.Ref = *r
		} else if uncategorised {
			item.Ref = UncategorisedRef()
		} else {
			continue
		}
		items = append(items, item)
	}
	return items, rows.Err()
}

// GameDetail is the game page header (getGame): the game named by slug, or
// the Uncategorised placeholder, with its publicly listed clips of the
// media kind counted. Nil when no game has the slug. A due refresh starts in
// the background.
func (s *Service) GameDetail(ctx context.Context, slug, media string) (*ListItem, error) {
	if err := checkMedia(media); err != nil {
		return nil, err
	}
	if IsUncategorised(slug) {
		item := ListItem{Ref: UncategorisedRef()}
		err := s.pool.QueryRow(ctx,
			`select count(*)::int from clip c
			 where c.game_id is null and `+countedClipConditions(media)).Scan(&item.ClipCount)
		if err != nil {
			return nil, fmt.Errorf("count uncategorised clips: %w", err)
		}
		return &item, nil
	}
	var c cachedRow
	var count int
	err := s.pool.QueryRow(ctx,
		`select `+cachedColumns+`,
			(select count(*)::int from clip c
			 where c.game_id = g.id and `+countedClipConditions(media)+`)
		 from game g where g.slug = $1`, slug).
		Scan(append(c.scanTargets(), &count)...)
	if db.IsNoRows(err) {
		return nil, nil
	}
	if err != nil {
		return nil, fmt.Errorf("load game detail: %w", err)
	}
	s.maybeRefresh(&c)
	return &ListItem{Ref: *c.row.Ref(), ClipCount: count}, nil
}

// ListCreators returns the authors of publicly listed clips of the media
// kind in a game (UncategorisedID: clips without a game), by clip count
// desc, username asc, at most limit.
func (s *Service) ListCreators(ctx context.Context, gameID, media string, limit int) ([]Creator, error) {
	if err := checkMedia(media); err != nil {
		return nil, err
	}
	gameCondition := `c.game_id = $2`
	args := []any{limit, gameID}
	if gameID == UncategorisedID {
		gameCondition = `c.game_id is null`
		args = args[:1]
	} else if !httpx.IsUUID(gameID) {
		return []Creator{}, nil
	}
	rows, err := s.pool.Query(ctx,
		`select `+users.SummaryColumns+`, count(*)::int
		 from clip c
		 join "user" u on u.id = c.author_id
		 where `+gameCondition+` and `+listedClipConditions(media)+`
		 group by u.id
		 order by count(*) desc, u.username asc, u.id asc
		 limit $1`, args...)
	if err != nil {
		return nil, fmt.Errorf("list game creators: %w", err)
	}
	defer rows.Close()
	creators := []Creator{}
	for rows.Next() {
		var creator Creator
		if err := rows.Scan(append(creator.ScanTargets(), &creator.ClipCount)...); err != nil {
			return nil, fmt.Errorf("scan game creator: %w", err)
		}
		creators = append(creators, creator)
	}
	if err := rows.Err(); err != nil {
		return nil, fmt.Errorf("list game creators: %w", err)
	}
	return creators, nil
}

const localSearchLimit = 12

// SearchLocal is the game picker's search over this instance's catalogue
// (searchGames): every row, clips or not, whose name contains q
// case-insensitively, by name asc, id asc, at most 12. q must be trimmed.
func (s *Service) SearchLocal(ctx context.Context, q string) ([]Ref, error) {
	rows, err := s.pool.Query(ctx,
		`select `+RefColumns+` from game g where g.name ilike $1
		 order by g.name asc, g.id asc limit $2`,
		"%"+EscapeLike(q)+"%", localSearchLimit)
	if err != nil {
		return nil, fmt.Errorf("search games: %w", err)
	}
	defer rows.Close()
	refs := []Ref{}
	for rows.Next() {
		var row RefRow
		if err := rows.Scan(row.ScanTargets()...); err != nil {
			return nil, fmt.Errorf("scan game: %w", err)
		}
		refs = append(refs, *row.Ref())
	}
	if err := rows.Err(); err != nil {
		return nil, fmt.Errorf("search games: %w", err)
	}
	return refs, nil
}

// EscapeLike escapes \, % and _ for a LIKE pattern (backslash is Postgres's
// default escape character).
func EscapeLike(s string) string {
	return likeEscaper.Replace(s)
}

var likeEscaper = strings.NewReplacer(`\`, `\\`, `%`, `\%`, `_`, `\_`)

// UserGames lists the games a user has authored ready clips in (videos and
// screenshots, no uncategorised entry) by the latest listing time among the
// counted clips desc, name asc, id asc. Others count only public clips;
// includePrivate (the owner or an admin) counts private and unlisted ones
// too. more reports whether anything follows the page.
func (s *Service) UserGames(ctx context.Context, userID string, includePrivate bool, offset, limit int) (items []ProfileGame, more bool, err error) {
	if !httpx.IsUUID(userID) {
		return []ProfileGame{}, false, nil
	}
	privacy := ` and c.privacy = 'public'`
	if includePrivate {
		privacy = ``
	}
	rows, err := s.pool.Query(ctx,
		`select `+RefColumns+`, count(c.id)::int,
			max(coalesce(c.published_at, c.created_at)) as last_clipped_at
		 from clip c
		 join "user" u on u.id = c.author_id
		 join game g on g.id = c.game_id
		 where c.author_id = $1 and c.status = 'ready' and u.disabled_at is null`+privacy+`
		 group by g.id
		 order by last_clipped_at desc, g.name asc, g.id asc
		 offset $2 limit $3`,
		userID, offset, limit+1)
	if err != nil {
		return nil, false, fmt.Errorf("list user games: %w", err)
	}
	defer rows.Close()
	items = []ProfileGame{}
	for rows.Next() {
		var ref RefRow
		var item ProfileGame
		var last time.Time
		if err := rows.Scan(append(ref.ScanTargets(), &item.ClipCount, &last)...); err != nil {
			return nil, false, fmt.Errorf("scan user game: %w", err)
		}
		item.Ref = *ref.Ref()
		item.LastClippedAt = httpx.Time(last)
		items = append(items, item)
	}
	if err := rows.Err(); err != nil {
		return nil, false, fmt.Errorf("list user games: %w", err)
	}
	if len(items) > limit {
		return items[:limit], true, nil
	}
	return items, false, nil
}

// ListAdmin lists every game for the admin page: custom games first, then by
// name asc, id asc, each with every attached clip counted whatever its
// status, privacy or author.
func (s *Service) ListAdmin(ctx context.Context) ([]ListItem, error) {
	rows, err := s.pool.Query(ctx,
		`select `+RefColumns+`, count(c.id)::int
		 from game g
		 left join clip c on c.game_id = g.id
		 group by g.id
		 order by g.source = 'custom' desc, g.name asc, g.id asc`)
	if err != nil {
		return nil, fmt.Errorf("list admin games: %w", err)
	}
	items, err := collectListItems(rows, false)
	if err != nil {
		return nil, fmt.Errorf("list admin games: %w", err)
	}
	if items == nil {
		items = []ListItem{}
	}
	return items, nil
}

// AdminGame is one game as the admin list shows it, or nil.
func (s *Service) AdminGame(ctx context.Context, q db.Querier, gameID string) (*ListItem, error) {
	if !httpx.IsUUID(gameID) {
		return nil, nil
	}
	rows, err := q.Query(ctx,
		`select `+RefColumns+`, count(c.id)::int
		 from game g
		 left join clip c on c.game_id = g.id
		 where g.id = $1
		 group by g.id`, gameID)
	if err != nil {
		return nil, fmt.Errorf("load admin game: %w", err)
	}
	items, err := collectListItems(rows, false)
	if err != nil {
		return nil, fmt.Errorf("load admin game: %w", err)
	}
	if len(items) == 0 {
		return nil, nil
	}
	return &items[0], nil
}
