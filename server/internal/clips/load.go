package clips

import (
	"context"
	"fmt"
	"strconv"
	"strings"
	"time"

	"github.com/jackc/pgx/v5/pgtype"

	"github.com/zekurio/alloy/server/internal/auth"
	"github.com/zekurio/alloy/server/internal/blurhash"
	"github.com/zekurio/alloy/server/internal/db"
	"github.com/zekurio/alloy/server/internal/games"
	"github.com/zekurio/alloy/server/internal/httpx"
	"github.com/zekurio/alloy/server/internal/users"
)

// Store reads clips. It is safe for concurrent use.
type Store struct {
	q db.Querier
}

// NewStore builds a store on q, normally the process pool.
func NewStore(q db.Querier) *Store { return &Store{q: q} }

// clipColumns selects everything a Clip is built from, qualified with the
// aliases of clipFrom. Tags and renditions are scalar subqueries in the
// select list rather than lateral joins: Postgres postpones such costly
// output expressions past ORDER BY ... LIMIT, so a page only aggregates the
// rows it returns even when the order needs a sort. The rendition arrays
// share one ORDER BY (with name as a total tie-break) so their elements line
// up, and one record keeps them to a single index scan per clip.
const clipColumns = `c.media_kind, c.id, c.author_id, c.title, c.description, c.game, c.game_id,
	c.privacy, c.source_key, c.source_content_type, c.source_video_codec, c.source_audio_codec,
	c.source_codecs, c.source_size_bytes, c.source_duration_ms, c.waveform_key, c.cut_key,
	c.cut_codecs, c.duration_ms, c.width, c.height, c.thumb_key, c.thumb_blur_hash, c.view_count,
	c.trim_start_ms, c.trim_end_ms, c.status,
	(c.encode_request_id is not null or c.encode_run_id is not null),
	c.encode_progress, c.encode_stage, c.encode_tier, c.encode_tier_index, c.encode_tier_count,
	c.failure_reason, c.created_at, c.published_at, c.updated_at,
	u.username, u.display_name, u.image, u.disabled_at is not null,
	` + games.RefColumns + `,
	array(select t.tag from clip_tag t where t.clip_id = c.id order by t.tag),
	(select row(
		array_agg(r.name order by r.height desc, r.fps desc, r.name),
		array_agg(r.is_og order by r.height desc, r.fps desc, r.name),
		array_agg(r.height order by r.height desc, r.fps desc, r.name),
		array_agg(r.width order by r.height desc, r.fps desc, r.name),
		array_agg(r.fps order by r.height desc, r.fps desc, r.name),
		array_agg(r.storage_key order by r.height desc, r.fps desc, r.name),
		array_agg(r.codecs order by r.height desc, r.fps desc, r.name))
	 from clip_rendition r where r.clip_id = c.id)`

// mentionColumns aggregates a clip's mentioned users, by username, as
// parallel arrays. Only single-clip reads select it.
const mentionColumns = `(select row(
		array_agg(mu.id order by mu.username),
		array_agg(mu.username order by mu.username),
		array_agg(mu.display_name order by mu.username),
		array_agg(mu.image order by mu.username))
	 from clip_mention m join "user" mu on mu.id = m.mentioned_user_id
	 where m.clip_id = c.id)`

// clipFrom is the FROM clause every clip read shares. Listing conditions and
// orders refer to its aliases: c (clip), u (author), g (game).
const clipFrom = `from clip c
	join "user" u on u.id = c.author_id
	left join game g on g.id = c.game_id`

// clipRow holds one scanned row. A scanner reuses it across rows; pgx
// allocates fresh values for pointer fields on every scan, so the pointers
// copied into a Clip are never overwritten.
type clipRow struct {
	mediaKind, id, authorID, title     string
	description, game, gameID          *string
	privacy                            string
	sourceKey, sourceContentType       *string
	sourceVideoCodec, sourceAudioCodec *string
	sourceCodecs                       *string
	sourceSizeBytes                    *int64
	sourceDurationMs                   *int32
	waveformKey, cutKey, cutCodecs     *string
	durationMs, width, height          *int32
	thumbKey, thumbBlurHash            *string
	viewCount                          int32
	trimStartMs, trimEndMs             *int32
	status                             string
	encodeActive                       bool
	encodeProgress                     int32
	encodeStage, encodeTier            *string
	encodeTierIndex, encodeTierCount   *int32
	failureReason                      *string
	createdAt                          time.Time
	publishedAt                        *time.Time
	updatedAt                          time.Time
	authorUsername                     string
	authorDisplayName, authorImage     *string
	authorDisabled                     bool
	gameRef                            games.RefRow
	tags                               []string
	rNames                             []string
	rOG                                []bool
	rHeights, rWidths, rFPS            []int32
	rKeys, rCodecs                     []string
	mIDs, mUsernames                   []string
	mDisplayNames, mImages             []*string
	score                              float64
}

type scanner struct {
	row     clipRow
	targets []any
}

func newScanner(mentions, score bool) *scanner {
	s := &scanner{}
	r := &s.row
	s.targets = append(s.targets,
		&r.mediaKind, &r.id, &r.authorID, &r.title, &r.description, &r.game, &r.gameID,
		&r.privacy, &r.sourceKey, &r.sourceContentType, &r.sourceVideoCodec, &r.sourceAudioCodec,
		&r.sourceCodecs, &r.sourceSizeBytes, &r.sourceDurationMs, &r.waveformKey, &r.cutKey,
		&r.cutCodecs, &r.durationMs, &r.width, &r.height, &r.thumbKey, &r.thumbBlurHash, &r.viewCount,
		&r.trimStartMs, &r.trimEndMs, &r.status,
		&r.encodeActive,
		&r.encodeProgress, &r.encodeStage, &r.encodeTier, &r.encodeTierIndex, &r.encodeTierCount,
		&r.failureReason, &r.createdAt, &r.publishedAt, &r.updatedAt,
		&r.authorUsername, &r.authorDisplayName, &r.authorImage, &r.authorDisabled,
	)
	s.targets = append(s.targets, r.gameRef.ScanTargets()...)
	s.targets = append(s.targets, &r.tags,
		pgtype.CompositeFields{&r.rNames, &r.rOG, &r.rHeights, &r.rWidths, &r.rFPS, &r.rKeys, &r.rCodecs})
	if mentions {
		s.targets = append(s.targets,
			pgtype.CompositeFields{&r.mIDs, &r.mUsernames, &r.mDisplayNames, &r.mImages})
	}
	if score {
		s.targets = append(s.targets, &r.score)
	}
	return s
}

var thumbnailKey = "thumbnail"

// clip converts the scanned row into a Clip.
func (s *scanner) clip(withMentions bool) Clip {
	r := &s.row
	c := Clip{
		MediaKind:         r.mediaKind,
		ID:                r.id,
		AuthorID:          r.authorID,
		Title:             r.title,
		Description:       r.description,
		Game:              r.game,
		GameID:            r.gameID,
		Privacy:           r.privacy,
		SourceContentType: r.sourceContentType,
		SourceVideoCodec:  r.sourceVideoCodec,
		SourceAudioCodec:  r.sourceAudioCodec,
		SourceCodecs:      r.sourceCodecs,
		SourceSizeBytes:   r.sourceSizeBytes,
		SourceDurationMs:  r.sourceDurationMs,
		WaveformVersion:   assetVersionPtr(r.waveformKey),
		DurationMs:        r.durationMs,
		Width:             r.width,
		Height:            r.height,
		ViewCount:         r.viewCount,
		TrimStartMs:       r.trimStartMs,
		TrimEndMs:         r.trimEndMs,
		Status:            r.status,
		EncodeActive:      r.encodeActive,
		EncodeProgress:    r.encodeProgress,
		EncodeStage:       r.encodeStage,
		EncodeTier:        r.encodeTier,
		EncodeTierIndex:   r.encodeTierIndex,
		EncodeTierCount:   r.encodeTierCount,
		FailureReason:     r.failureReason,
		CreatedAt:         httpx.Time(r.createdAt),
		PublishedAt:       httpx.TimePtr(r.publishedAt),
		UpdatedAt:         httpx.Time(r.updatedAt),
		AuthorUsername:    r.authorUsername,
		AuthorDisplayName: r.authorDisplayName,
		AuthorImage:       r.authorImage,
		// The foreign key sets game_id to null when a game is deleted, and
		// the join reads the same snapshot, so a set game_id always finds
		// its row here.
		GameRef:         r.gameRef.Ref(),
		Tags:            r.tags,
		sourceKey:       r.sourceKey,
		cutKey:          r.cutKey,
		cutCodecs:       r.cutCodecs,
		thumbStorageKey: r.thumbKey,
		authorDisabled:  r.authorDisabled,
	}
	if c.Tags == nil {
		c.Tags = []string{}
	}
	// The playback version derives from the storage key, so it changes
	// exactly when a republish (trim, remux) swaps the bytes.
	if r.cutKey != nil {
		mp4 := "video/mp4"
		c.PlaybackContentType = &mp4
		c.SourceVersion = assetVersionPtr(r.cutKey)
	} else {
		c.PlaybackContentType = r.sourceContentType
		c.SourceVersion = assetVersionPtr(r.sourceKey)
	}
	if r.thumbKey != nil {
		c.ThumbKey = &thumbnailKey
		c.ThumbVersion = assetVersionPtr(r.thumbKey)
		c.ThumbBlurHash = blurhash.Normalize(r.thumbBlurHash)
	}
	c.Renditions = make([]Rendition, len(r.rNames))
	for i := range r.rNames {
		c.Renditions[i] = Rendition{
			Name:    r.rNames[i],
			Height:  r.rHeights[i],
			Width:   r.rWidths[i],
			FPS:     r.rFPS[i],
			Codecs:  r.rCodecs[i],
			Version: AssetVersion(r.rKeys[i]),
			og:      r.rOG[i],
			key:     r.rKeys[i],
		}
	}
	if withMentions {
		mentions := make([]users.Summary, len(r.mIDs))
		for i := range r.mIDs {
			mentions[i] = users.Summary{
				ID:          r.mIDs[i],
				Username:    r.mUsernames[i],
				DisplayName: r.mDisplayNames[i],
				Image:       r.mImages[i],
			}
		}
		c.Mentions = &mentions
	}
	return c
}

// Load reads one clip with its mentions, without any access check: for
// responses to the clip's owner after a change, or code that has already
// decided access. It returns nil when the clip does not exist. q may be a
// transaction.
func Load(ctx context.Context, q db.Querier, clipID string) (*Clip, error) {
	if !httpx.IsUUID(clipID) {
		return nil, nil
	}
	s := newScanner(true, false)
	err := q.QueryRow(ctx,
		`select `+clipColumns+`, `+mentionColumns+` `+clipFrom+` where c.id = $1`, clipID,
	).Scan(s.targets...)
	if db.IsNoRows(err) {
		return nil, nil
	}
	if err != nil {
		return nil, fmt.Errorf("load clip %s: %w", clipID, err)
	}
	c := s.clip(true)
	return &c, nil
}

// Get reads one clip with its mentions as viewer (nil when signed out) may
// see it under policy, in one query. A missing or hidden clip is a 404
// *httpx.Error. getClip uses PolicyMetadata.
func (s *Store) Get(ctx context.Context, clipID string, viewer *auth.User, policy Policy) (*Clip, Decision, error) {
	c, err := Load(ctx, s.q, clipID)
	if err != nil {
		return nil, Decision{}, err
	}
	if c == nil {
		return nil, Decision{}, httpx.NotFound()
	}
	decision, err := Evaluate(policy, viewer, c.subject())
	if err != nil {
		return nil, Decision{}, err
	}
	return c, decision, nil
}

// Embeddable reads a clip exactly as an anonymous visitor may see it, for
// link previews, oEmbed and webhook announcements: ready, public or
// unlisted, by an enabled author. It returns nil otherwise. The same Evaluate
// backs the API, so embeds and the API cannot drift on who may see what.
func (s *Store) Embeddable(ctx context.Context, clipID string) (*Clip, error) {
	c, err := Load(ctx, s.q, clipID)
	if err != nil || c == nil {
		return nil, err
	}
	if _, err := Evaluate(PolicyEngagement, nil, c.subject()); err != nil {
		return nil, nil
	}
	c.Mentions = nil
	return c, nil
}

// Where is a conjunction of SQL conditions over the aliases c, u and g (and
// any the query adds), with their positional arguments. Conditions refer to
// arguments through placeholders that Arg returns:
//
//	var w clips.Where
//	w.And("c.game_id = " + w.Arg(gameID))
type Where struct {
	conds []string
	args  []any
}

// Arg appends an argument and returns its placeholder ("$3").
func (w *Where) Arg(value any) string {
	w.args = append(w.args, value)
	return "$" + strconv.Itoa(len(w.args))
}

// And adds a condition.
func (w *Where) And(cond string) { w.conds = append(w.conds, cond) }

// SQL is the conditions joined with "and", or "true" when there are none.
func (w *Where) SQL() string {
	if len(w.conds) == 0 {
		return "true"
	}
	return "(" + strings.Join(w.conds, ") and (") + ")"
}

// Args returns the arguments in placeholder order.
func (w *Where) Args() []any { return w.args }

// Clone returns an independent copy, so a caller can reuse a base set of
// conditions for several queries.
func (w Where) Clone() Where {
	return Where{conds: append([]string(nil), w.conds...), args: append([]any(nil), w.args...)}
}

// Query is a clip listing: which clips, in what order, how many. The SQL is
//
//	[with <With>] select <clip columns> from clip c join "user" u ...
//	left join game g ... <Joins> where <Where> order by <OrderBy>
//	limit <Limit> offset <Offset>
type Query struct {
	Where Where
	// With holds common table expressions, without the "with" keyword.
	With string
	// Joins adds joins after the standard ones. They must not multiply rows.
	Joins string
	// OrderBy is the ORDER BY list, without the keywords. It must end in a
	// unique tie-break (c.id) for keyset paging to be stable.
	OrderBy string
	// Limit caps the rows; 0 means no limit.
	Limit int
	// Offset skips rows.
	Offset int
	// Score is an optional expression of type double precision, selected
	// per row and returned by ListScored, for keyset cursors on computed
	// orders.
	Score string
}

func (q *Query) sql(score bool) string {
	var b strings.Builder
	b.Grow(len(clipColumns) + 1024)
	if q.With != "" {
		b.WriteString("with ")
		b.WriteString(q.With)
		b.WriteByte('\n')
	}
	b.WriteString("select ")
	b.WriteString(clipColumns)
	if score {
		// Selected verbatim, so an ORDER BY repeating the expression sorts
		// on this output column instead of computing it twice.
		b.WriteString(", ")
		b.WriteString(q.Score)
	}
	b.WriteByte('\n')
	if q.Offset > 0 && !score {
		// Output expressions are computed for the rows OFFSET skips too, so
		// a deep page would aggregate tags and renditions for every skipped
		// clip. Page through ids first (ARRAY keeps the subquery's order),
		// then build only the page's rows.
		b.WriteString("from unnest(array(select c.id ")
		q.writeFiltered(&b)
		b.WriteString(")) with ordinality as page(id, ord)\n")
		b.WriteString(`join clip c on c.id = page.id
	join "user" u on u.id = c.author_id
	left join game g on g.id = c.game_id
order by page.ord`)
		return b.String()
	}
	q.writeFiltered(&b)
	return b.String()
}

// writeFiltered writes FROM through OFFSET.
func (q *Query) writeFiltered(b *strings.Builder) {
	b.WriteString(clipFrom)
	if q.Joins != "" {
		b.WriteByte('\n')
		b.WriteString(q.Joins)
	}
	b.WriteString("\nwhere ")
	b.WriteString(q.Where.SQL())
	if q.OrderBy != "" {
		b.WriteString("\norder by ")
		b.WriteString(q.OrderBy)
	}
	if q.Limit > 0 {
		b.WriteString("\nlimit ")
		b.WriteString(strconv.Itoa(q.Limit))
	}
	if q.Offset > 0 {
		b.WriteString(" offset ")
		b.WriteString(strconv.Itoa(q.Offset))
	}
}

// List runs a listing and returns its clips (without mentions) in order.
// The whole page is one statement.
func (s *Store) List(ctx context.Context, q *Query) ([]Clip, error) {
	out, _, err := s.list(ctx, q, false)
	return out, err
}

// ListScored is List that also returns each row's Score expression.
func (s *Store) ListScored(ctx context.Context, q *Query) ([]Clip, []float64, error) {
	if q.Score == "" {
		return nil, nil, fmt.Errorf("clips: ListScored without a Score expression")
	}
	return s.list(ctx, q, true)
}

func (s *Store) list(ctx context.Context, q *Query, score bool) ([]Clip, []float64, error) {
	rows, err := s.q.Query(ctx, q.sql(score), q.Where.args...)
	if err != nil {
		return nil, nil, fmt.Errorf("list clips: %w", err)
	}
	defer rows.Close()
	sc := newScanner(false, score)
	capacity := q.Limit
	if capacity <= 0 || capacity > 256 {
		capacity = 16
	}
	out := make([]Clip, 0, capacity)
	var scores []float64
	for rows.Next() {
		if err := rows.Scan(sc.targets...); err != nil {
			return nil, nil, fmt.Errorf("scan clip: %w", err)
		}
		out = append(out, sc.clip(false))
		if score {
			scores = append(scores, sc.row.score)
		}
	}
	if err := rows.Err(); err != nil {
		return nil, nil, fmt.Errorf("list clips: %w", err)
	}
	return out, scores, nil
}

// ListByIDs returns the clips with these ids, in the order given, skipping
// ids that do not exist. It applies no visibility rule; add conditions to
// where (which may be nil) for that.
func (s *Store) ListByIDs(ctx context.Context, ids []string, where *Where) ([]Clip, error) {
	if len(ids) == 0 {
		return []Clip{}, nil
	}
	q := Query{}
	if where != nil {
		q.Where = where.Clone()
	}
	p := q.Where.Arg(ids)
	q.Where.And("c.id = any(" + p + "::uuid[])")
	q.OrderBy = "array_position(" + p + "::uuid[], c.id)"
	return s.List(ctx, &q)
}
