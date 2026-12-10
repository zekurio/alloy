package clips

import (
	"context"
	"sync/atomic"
	"testing"
	"time"

	"github.com/jackc/pgx/v5"
	"github.com/jackc/pgx/v5/pgconn"
	"github.com/jackc/pgx/v5/pgxpool"

	"github.com/zekurio/alloy/server/internal/db"
)

// seedClip describes a clip row to insert. Zero values give a ready, public
// video clip with a source, published an hour ago.
type seedClip struct {
	Author      string
	Title       string
	Privacy     string
	Status      string
	MediaKind   string
	GameID      *string
	Game        *string
	ViewCount   int
	PublishedAt *time.Time
	CreatedAt   *time.Time
	Unpublished bool
	SourceKey   *string
	ContentType *string
	CutKey      *string
	CutCodecs   *string
	Codecs      *string
	ThumbKey    *string
	BlurHash    *string
	Waveform    *string
	Dismissed   bool
	EncodeRun   bool
	Width       *int32
	Height      *int32
}

func ptr[T any](v T) *T { return &v }

func insertClip(t testing.TB, pool *pgxpool.Pool, c seedClip) string {
	t.Helper()
	if c.Title == "" {
		c.Title = "clip"
	}
	if c.Privacy == "" {
		c.Privacy = PrivacyPublic
	}
	if c.Status == "" {
		c.Status = StatusReady
	}
	if c.MediaKind == "" {
		c.MediaKind = MediaVideo
	}
	if c.SourceKey == nil {
		c.SourceKey = ptr("clips/" + c.Title + "/source.mp4")
	}
	if c.ContentType == nil {
		c.ContentType = ptr("video/mp4")
	}
	created := time.Now().Add(-2 * time.Hour)
	if c.CreatedAt != nil {
		created = *c.CreatedAt
	}
	var published *time.Time
	if !c.Unpublished {
		published = c.PublishedAt
		if published == nil {
			p := time.Now().Add(-time.Hour).Truncate(time.Millisecond)
			published = &p
		}
	}
	var dismissed *time.Time
	if c.Dismissed {
		now := time.Now()
		dismissed = &now
	}
	var runID *string
	if c.EncodeRun {
		runID = ptr("6f1c6f43-6c1d-4e83-9d43-6f6a5b6c7d8e")
	}
	var durationMs *int32
	if c.MediaKind == MediaVideo {
		durationMs = ptr(int32(30000))
	}
	var id string
	err := pool.QueryRow(context.Background(), `
		insert into clip (author_id, title, privacy, status, media_kind, game_id, game, view_count,
			published_at, created_at, updated_at, source_key, source_content_type, cut_key, cut_codecs,
			source_codecs, thumb_key, thumb_blur_hash, waveform_key, queue_dismissed_at, encode_run_id,
			width, height, duration_ms, source_size_bytes)
		values ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $10, $11, $12, $13, $14, $15, $16, $17, $18,
			$19, $20, $21, $22, $23, 1234)
		returning id`,
		c.Author, c.Title, c.Privacy, c.Status, c.MediaKind, c.GameID, c.Game, c.ViewCount,
		published, created, c.SourceKey, c.ContentType, c.CutKey, c.CutCodecs,
		c.Codecs, c.ThumbKey, c.BlurHash, c.Waveform, dismissed, runID,
		c.Width, c.Height, durationMs,
	).Scan(&id)
	if err != nil {
		t.Fatalf("insert clip: %v", err)
	}
	return id
}

func insertGame(t testing.TB, pool *pgxpool.Pool, name, slug string) string {
	t.Helper()
	var id string
	err := pool.QueryRow(context.Background(), `
		insert into game (steamgriddb_id, source, name, slug, hero_url, hero_blur_hash, grid_url)
		values (4242, 'steamgriddb', $1, $2, 'https://cdn.example/hero.png', 'not-a-blurhash',
			'https://cdn.example/grid.png')
		returning id`, name, slug).Scan(&id)
	if err != nil {
		t.Fatalf("insert game: %v", err)
	}
	return id
}

func insertRendition(t testing.TB, pool *pgxpool.Pool, clipID, name string, height, width, fps int, og bool, codecs string) {
	t.Helper()
	_, err := pool.Exec(context.Background(), `
		insert into clip_rendition (clip_id, name, is_og, height, width, fps, storage_key, codecs, size_bytes)
		values ($1, $2, $3, $4, $5, $6, $7, $8, 100)`,
		clipID, name, og, height, width, fps, "renditions/"+clipID+"/"+name+".mp4", codecs)
	if err != nil {
		t.Fatalf("insert rendition: %v", err)
	}
}

func insertTags(t testing.TB, pool *pgxpool.Pool, clipID string, tags ...string) {
	t.Helper()
	for _, tag := range tags {
		if _, err := pool.Exec(context.Background(),
			`insert into clip_tag (clip_id, tag) values ($1, $2)`, clipID, tag); err != nil {
			t.Fatalf("insert tag: %v", err)
		}
	}
}

func insertMention(t testing.TB, pool *pgxpool.Pool, clipID, userID string) {
	t.Helper()
	if _, err := pool.Exec(context.Background(),
		`insert into clip_mention (clip_id, mentioned_user_id) values ($1, $2)`, clipID, userID); err != nil {
		t.Fatalf("insert mention: %v", err)
	}
}

// countingQuerier counts the statements sent through it.
type countingQuerier struct {
	q     db.Querier
	count atomic.Int64
}

func (c *countingQuerier) Exec(ctx context.Context, sql string, args ...any) (pgconn.CommandTag, error) {
	c.count.Add(1)
	return c.q.Exec(ctx, sql, args...)
}

func (c *countingQuerier) Query(ctx context.Context, sql string, args ...any) (pgx.Rows, error) {
	c.count.Add(1)
	return c.q.Query(ctx, sql, args...)
}

func (c *countingQuerier) QueryRow(ctx context.Context, sql string, args ...any) pgx.Row {
	c.count.Add(1)
	return c.q.QueryRow(ctx, sql, args...)
}
