package clips

import (
	"context"
	"strconv"
	"strings"
	"time"
	"unicode"
	"unicode/utf16"

	"github.com/zekurio/alloy/server/internal/cursor"
	"github.com/zekurio/alloy/server/internal/httpx"
)

// MediaKind narrows a listing to one media kind; MediaAll adds nothing.
func MediaKind(w *Where, media string) {
	switch media {
	case MediaAll, "":
	case MediaVideo:
		w.And("c.media_kind = 'video'")
	case MediaImage:
		w.And("c.media_kind = 'image'")
	default:
		w.And("c.media_kind = " + w.Arg(media))
	}
}

// PublicListing adds the conditions every discovery surface (feed, search,
// tags, chips) shares: ready, public, by an enabled author, of the given
// media kind. "unlisted" is link-only and never satisfies it. The status
// and privacy values are literals so the planner can match the partial
// indexes built on them.
func PublicListing(w *Where, media string) {
	MediaKind(w, media)
	w.And("c.status = 'ready'")
	w.And("c.privacy = 'public'")
	w.And("u.disabled_at is null")
}

// HasTag restricts a listing to clips carrying the hashtag, through the
// indexed clip_tag table rather than a text scan. The tag is canonicalized,
// so "#Ace" and "ace" are the same; one with nothing usable left matches
// nothing.
func HasTag(w *Where, tag string) {
	normalized := SanitizeTag(tag)
	if normalized == "" {
		w.And("false")
		return
	}
	w.And("exists (select 1 from clip_tag t where t.clip_id = c.id and t.tag = " + w.Arg(normalized) + ")")
}

// TagMaxLength is the longest a hashtag may be, in UTF-16 code units, after
// sanitizing.
const TagMaxLength = 50

// TagsMax is the most hashtags one clip may carry.
const TagsMax = 10

// SanitizeTag canonicalizes a raw hashtag into its stored form: leading "#"
// dropped, anything but letters, numbers and "_" removed, lowercased, and
// truncated to TagMaxLength. It returns "" when nothing usable remains.
func SanitizeTag(value string) string {
	value = strings.TrimLeft(value, "#")
	var b strings.Builder
	units := 0
	for _, r := range strings.ToLower(strings.Map(func(r rune) rune {
		if r == '_' || unicode.IsLetter(r) || unicode.IsNumber(r) {
			return r
		}
		return -1
	}, value)) {
		n := utf16.RuneLen(r)
		if n < 0 {
			n = 1
		}
		if units+n > TagMaxLength {
			break
		}
		units += n
		b.WriteRune(r)
	}
	return b.String()
}

// NormalizeTags sanitizes, de-duplicates and caps raw hashtags into the list
// stored on a clip, keeping the order of first appearance.
func NormalizeTags(values []string) []string {
	tags := make([]string, 0, min(len(values), TagsMax))
	for _, value := range values {
		tag := SanitizeTag(value)
		if tag == "" {
			continue
		}
		dup := false
		for _, seen := range tags {
			if seen == tag {
				dup = true
				break
			}
		}
		if dup {
			continue
		}
		tags = append(tags, tag)
		if len(tags) >= TagsMax {
			break
		}
	}
	return tags
}

// ListingTime is a clip's position in profile listings: its publish stamp,
// or its upload time for owner uploads that were never published.
const ListingTime = "coalesce(c.published_at, c.created_at)"

// Profile listing orders (the sort parameter of listUserClips).
const (
	ProfileSortRecent = "recent"
	ProfileSortOldest = "oldest"
	ProfileSortViews  = "views"
)

// Sort is a keyset-paged listing order.
type Sort string

const (
	// SortRecent is publishedAt desc, then id asc.
	SortRecent Sort = "recent"
	// SortTop is all-time viewCount desc, then publishedAt desc, then id asc.
	SortTop Sort = "top"
)

// Profile cursors are distinct even when the public sort name is the same.
// Unpublished uploads participate in the profile order only.
const (
	profileRecent Sort = "profile:recent"
	profileOldest Sort = "profile:oldest"
	profileViews  Sort = "profile:views"
)

func (s Sort) profile() bool {
	return s == profileRecent || s == profileOldest || s == profileViews
}

func (s Sort) byViews() bool { return s == SortTop || s == profileViews }

// OrderBy returns the ORDER BY list of a sort. Public listings always have a
// publish stamp and view_count is not null, so the NULLS placement never
// changes the result; it is chosen to match the indexes each order uses.
func (s Sort) OrderBy() string {
	switch s {
	case profileOldest:
		return ListingTime + " asc, c.id"
	case profileRecent:
		return ListingTime + " desc, c.id"
	case profileViews:
		return "c.view_count desc, " + ListingTime + " desc, c.id"
	case SortTop:
		return "c.view_count desc nulls last, c.published_at desc nulls last, c.id"
	}
	return "c.published_at desc, c.id"
}

// ListCursor is the position after the last row of a keyset page.
type ListCursor struct {
	Sort         Sort
	ListedAt     time.Time
	ID           string
	ViewCount    int64 // Only for view-count orders.
	legacyOffset *int
}

type listCursorPayload struct {
	V           int    `json:"v"`
	Sort        Sort   `json:"sort"`
	PublishedAt string `json:"publishedAt,omitempty"`
	ListedAt    string `json:"listedAt,omitempty"`
	ID          string `json:"id"`
	ViewCount   *int64 `json:"viewCount,omitempty"`
}

// ParseListCursor decodes a cursor for sort. An empty raw value is the first
// page (nil, nil). A malformed cursor, or one minted for the other sort, is
// httpx.InvalidCursor().
func ParseListCursor(raw string, sort Sort) (*ListCursor, error) {
	if raw == "" {
		return nil, nil
	}
	fields, err := cursor.Decode(raw)
	if err != nil {
		return nil, err
	}
	if _, legacy := fields["offset"]; sort.profile() && legacy && len(fields) == 1 {
		offset, err := fields.Offset()
		if err != nil {
			return nil, err
		}
		return &ListCursor{Sort: sort, legacyOffset: &offset}, nil
	}
	if err := fields.IntEquals("v", 1); err != nil {
		return nil, err
	}
	gotSort, err := fields.String("sort")
	if err != nil || Sort(gotSort) != sort {
		return nil, httpx.InvalidCursor()
	}
	stamp := "publishedAt"
	if sort.profile() {
		stamp = "listedAt"
	}
	listedAt, err := fields.Time(stamp)
	if err != nil {
		return nil, err
	}
	id, err := fields.String("id")
	if err != nil || !httpx.IsUUID(id) {
		return nil, httpx.InvalidCursor()
	}
	out := &ListCursor{Sort: sort, ListedAt: listedAt, ID: id}
	if sort.byViews() {
		if out.ViewCount, err = fields.NonNegativeInt("viewCount"); err != nil {
			return nil, err
		}
	}
	return out, nil
}

// Encode returns the opaque cursor.
func (c *ListCursor) Encode() string {
	payload := listCursorPayload{V: 1, Sort: c.Sort, ID: c.ID}
	if c.Sort.profile() {
		// created_at retains PostgreSQL microseconds, unlike the public JSON dates.
		payload.ListedAt = c.ListedAt.UTC().Format(time.RFC3339Nano)
	} else {
		payload.PublishedAt = httpx.Time(c.ListedAt).String()
	}
	if c.Sort.byViews() {
		viewCount := c.ViewCount
		payload.ViewCount = &viewCount
	}
	return cursor.Encode(payload)
}

// apply resumes after the exact sort tuple, even if its row has gone.
func (c *ListCursor) apply(q *Query) {
	if c == nil {
		return
	}
	if c.legacyOffset != nil {
		q.Offset = *c.legacyOffset
		return
	}
	w := &q.Where
	column, op := "c.published_at", " < "
	if c.Sort.profile() {
		column = ListingTime
	}
	if c.Sort == profileOldest {
		op = " > "
	}
	stamp := w.Arg(c.ListedAt)
	afterTime := column + op + stamp + " or (" + column + " = " + stamp + " and c.id > " + w.Arg(c.ID) + "::uuid)"
	if c.Sort.byViews() {
		views := w.Arg(c.ViewCount)
		w.And("c.view_count < " + views + " or (c.view_count = " + views + " and (" + afterTime + "))")
		return
	}
	w.And(afterTime)
}

func cursorAfter(clip *Clip, sort Sort) string {
	stamp := clip.PublishedAt
	if stamp == nil {
		if !sort.profile() {
			return ""
		}
		stamp = &clip.CreatedAt
	}
	c := ListCursor{Sort: sort, ListedAt: time.Time(*stamp), ID: clip.ID}
	if sort.byViews() {
		c.ViewCount = int64(clip.ViewCount)
	}
	return c.Encode()
}

// ListProfilePage includes unpublished uploads, ordered by creation time
// until they have a publication time.
func (s *Store) ListProfilePage(ctx context.Context, where Where, order, rawCursor string, limit int) (httpx.Page[Clip], error) {
	sort := profileRecent
	switch order {
	case ProfileSortOldest:
		sort = profileOldest
	case ProfileSortViews:
		sort = profileViews
	}
	return s.ListPage(ctx, where, sort, rawCursor, limit)
}

// ListPage runs a keyset-paged listing: where (already holding the caller's
// filters, e.g. PublicListing) plus the cursor's predicate, ordered by sort,
// one page of limit clips. rawCursor is the client's cursor ("" for the
// first page); a bad one is httpx.InvalidCursor(). The feed and tag pages
// use it.
func (s *Store) ListPage(ctx context.Context, where Where, sort Sort, rawCursor string, limit int) (httpx.Page[Clip], error) {
	after, err := ParseListCursor(rawCursor, sort)
	if err != nil {
		return httpx.Page[Clip]{}, err
	}
	q := Query{Where: where.Clone(), OrderBy: sort.OrderBy(), Limit: limit + 1}
	after.apply(&q)
	rows, err := s.List(ctx, &q)
	if err != nil {
		return httpx.Page[Clip]{}, err
	}
	next := ""
	if len(rows) > limit {
		rows = rows[:limit]
		next = cursorAfter(&rows[len(rows)-1], sort)
	}
	return httpx.NewPage(rows, next), nil
}

// RecommendedCursor is the position after the last row of a recommended
// page. AsOf is frozen by the first page and reused by every later one, so
// clips published or views recorded after it do not reshuffle the list.
type RecommendedCursor struct {
	Score       float64
	PublishedAt time.Time
	ID          string
	AsOf        time.Time
}

type recommendedCursorPayload struct {
	Score       float64 `json:"score"`
	PublishedAt string  `json:"publishedAt"`
	ID          string  `json:"id"`
	AsOf        string  `json:"asOf"`
}

// ParseRecommendedCursor decodes a recommended-feed cursor; "" is the first
// page (nil, nil).
func ParseRecommendedCursor(raw string) (*RecommendedCursor, error) {
	if raw == "" {
		return nil, nil
	}
	fields, err := cursor.Decode(raw)
	if err != nil {
		return nil, err
	}
	var out RecommendedCursor
	if out.Score, err = fields.Float("score"); err != nil {
		return nil, err
	}
	if out.PublishedAt, err = fields.Time("publishedAt"); err != nil {
		return nil, err
	}
	if out.ID, err = fields.String("id"); err != nil || !httpx.IsUUID(out.ID) {
		return nil, httpx.InvalidCursor()
	}
	if out.AsOf, err = fields.Time("asOf"); err != nil {
		return nil, err
	}
	return &out, nil
}

// Encode returns the opaque cursor.
func (c *RecommendedCursor) Encode() string {
	return cursor.Encode(recommendedCursorPayload{
		Score:       c.Score,
		PublishedAt: httpx.Time(c.PublishedAt).String(),
		ID:          c.ID,
		AsOf:        httpx.Time(c.AsOf).String(),
	})
}

// scoreTolerance is the absolute tolerance for resuming at a score: the
// score is recomputed on every page and floating point need not reproduce
// the cursor's value bit for bit.
const scoreTolerance = "0.000000000001"

// ListRecommended runs the per-viewer recommended feed over where (the
// caller's filters, e.g. PublicListing plus a game). The rank is a hot score,
// views decayed by age since publishing measured at the frozen asOf,
// boosted by the viewer's affinity to the author and the game:
//
//	(1 + viewCount) / (hoursSincePublished + 2)^1.5
//	  * (1 + min(2, ln(1 + authorViews)) + 0.5 * min(2, ln(1 + gameViews)))
//
// authorViews and gameViews count the viewer's qualified views recorded at
// or before asOf on publicly listed video clips by other authors. Clips
// without a game get no game boost: the history's null-game bucket never
// equals a null game_id. Signed out (viewerID ""), both counts are zero.
// now is used as asOf on the first page.
func (s *Store) ListRecommended(ctx context.Context, where Where, viewerID, rawCursor string, limit int, now time.Time) (httpx.Page[Clip], error) {
	after, err := ParseRecommendedCursor(rawCursor)
	if err != nil {
		return httpx.Page[Clip]{}, err
	}
	asOf := now
	if after != nil {
		asOf = after.AsOf
	}
	// Millisecond precision, like the cursor that carries it forward.
	asOf = asOf.UTC().Truncate(time.Millisecond)

	w := where.Clone()
	var viewer any
	if viewerID != "" {
		viewer = viewerID
	}
	viewerArg := w.Arg(viewer)
	asOfArg := w.Arg(asOf)

	// Qualified views are unique per viewer and clip (a signed-in view's key
	// is "user:<id>" and (clip_id, viewer_key) is the key of clip_view), so
	// the history reads preferences straight from clip_view through its
	// (user_id, clip_id) index, with no separate preference store to
	// maintain, and may look its clips up by id: probing clip's key for each
	// viewed clip beats hashing every visible clip, which a join planned for
	// an unknown viewer did. Each boost is computed once per author or game
	// rather than once per candidate clip.
	var history Where
	PublicListing(&history, MediaVideo)
	with := `viewer_history as (
		select c.author_id, c.game_id
		from clip c
		join "user" u on u.id = c.author_id
		where c.id = any(array(
			select v.clip_id from clip_view v
			where v.user_id = ` + viewerArg + `::uuid and v.created_at <= ` + asOfArg + `::timestamptz
		  ))
		  and c.author_id <> ` + viewerArg + `::uuid and ` + history.SQL() + `
	),
	author_boost as (
		select author_id, least(2.0::float8, ln(1.0::float8 + count(*)::float8)) as boost
		from viewer_history group by author_id
	),
	game_boost as (
		select game_id, least(2.0::float8, ln(1.0::float8 + count(*)::float8)) as boost
		from viewer_history group by game_id
	)`
	// Everything is cast to float8: with bare literals Postgres evaluates
	// power() and ln() in numeric for every candidate row, which made this
	// query about twenty times slower. A clip with no history for its
	// author or game gets ln(1 + 0) = 0, which is what the coalesce supplies.
	score := `((1.0::float8 + c.view_count)
		/ power(extract(epoch from (` + asOfArg + `::timestamptz - c.published_at))::float8 / 3600.0::float8 + 2.0::float8, 1.5::float8)
		* (1.0::float8 + coalesce(ab.boost, 0.0::float8) + 0.5::float8 * coalesce(gb.boost, 0.0::float8)))`

	w.And("c.published_at <= " + asOfArg + "::timestamptz")
	if after != nil {
		scoreArg := w.Arg(after.Score)
		published := w.Arg(after.PublishedAt)
		w.And(score + " < " + scoreArg +
			" or (abs(" + score + " - " + scoreArg + ") < " + scoreTolerance +
			" and (c.published_at < " + published +
			" or (c.published_at = " + published + " and c.id > " + w.Arg(after.ID) + "::uuid)))")
	}
	// Every visible clip is a candidate and is scored, so the ranking runs
	// over narrow rows (id, score, publish stamp) and only the page's rows
	// are then built. The game join stays so the caller's conditions may
	// refer to g; Postgres drops it when they do not. The page re-sorts on
	// the same keys, so its order is the ranking's.
	q := Query{
		With: with + `,
	ranked as (
		select c.id, c.published_at, ` + score + ` as score
		from clip c
		join "user" u on u.id = c.author_id
		left join game g on g.id = c.game_id
		left join author_boost ab on ab.author_id = c.author_id
		left join game_boost gb on gb.game_id = c.game_id
		where ` + w.SQL() + `
		order by score desc, c.published_at desc, c.id
		limit ` + strconv.Itoa(limit+1) + `
	)`,
		Joins:   "join ranked rk on rk.id = c.id",
		Score:   "rk.score",
		OrderBy: "rk.score desc, rk.published_at desc, c.id",
	}
	q.Where.args = w.args

	rows, scores, err := s.ListScored(ctx, &q)
	if err != nil {
		return httpx.Page[Clip]{}, err
	}
	next := ""
	if len(rows) > limit {
		rows = rows[:limit]
		tail := &rows[limit-1]
		publishedAt := time.Time(tail.CreatedAt)
		if tail.PublishedAt != nil {
			publishedAt = time.Time(*tail.PublishedAt)
		}
		next = (&RecommendedCursor{
			Score: scores[limit-1], PublishedAt: publishedAt, ID: tail.ID, AsOf: asOf,
		}).Encode()
	}
	return httpx.NewPage(rows, next), nil
}
