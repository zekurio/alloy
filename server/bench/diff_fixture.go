package main

import (
	"context"
	"encoding/json"
	"errors"
	"flag"
	"fmt"
	"os"
	"path/filepath"

	"github.com/jackc/pgx/v5"
)

// The differential checker runs on alloy_bench_seed plus a few rows that the
// benchmark seed has no reason to contain but that exercise edge cases of the
// read paths: a disabled author, uncategorised clips, a custom game, a game
// with only private clips, two games with the same name and count, exact
// ordering ties, LIKE metacharacters in titles, a mixed-case username, a
// trimmed clip, a ready clip without thumbnail, one without renditions, one
// whose bytes are missing, a thumbnail without WebP variants, and viewing
// history for two non-admin sessions. Everything uses fixed ids so both
// targets see identical rows.

const (
	fxDisabledUser  = "d1ff0000-0000-4000-8000-000000000001"
	fxMixedCaseUser = "d1ff0000-0000-4000-8000-000000000002"
	fxCustomGame    = "d1ff0000-0000-4000-8000-000000000101"
	fxEmptyGame     = "d1ff0000-0000-4000-8000-000000000102"
	fxTwinGameA     = "d1ff0000-0000-4000-8000-000000000103"
	fxTwinGameB     = "d1ff0000-0000-4000-8000-000000000104"

	fxDisabledToken = "diff-session-token-disabled-0123456789abcdef"
	fxMixedToken    = "diff-session-token-mixedcase-0123456789abcd"
)

// fixtureClip describes one extra clip. Unset fields copy the template clip
// (a ready public video from the seed), including its storage keys, so the
// media endpoints find real bytes without writing new files.
type fixtureClip struct {
	ID           string
	Title        string
	Description  string
	Author       string // user id or "u:<seed index>"
	GameID       string // "" keeps none; "template" keeps the template's
	GameSnapshot string
	Privacy      string
	Status       string
	MediaKind    string
	PublishedAt  string // SQL timestamp literal, "" for null
	ViewCount    int
	Renditions   bool
	Thumb        string // "template", "none", "nowebp"
	Source       string // "template", "missing"
	Cut          bool
	MentionUser  string // "u:<seed index>"
}

type fixtureMeta struct {
	Clips          map[string]string `json:"clips"`
	DisabledToken  string            `json:"disabled_token"`
	MixedToken     string            `json:"mixed_token"`
	DisabledUser   string            `json:"disabled_user"`
	MixedCaseUser  string            `json:"mixed_case_user"`
	CustomGameSlug string            `json:"custom_game_slug"`
	EmptyGameSlug  string            `json:"empty_game_slug"`
	TwinGameSlugs  []string          `json:"twin_game_slugs"`
	PrivateClips   []string          `json:"private_clips"`
	UnlistedClips  []string          `json:"unlisted_clips"`
	PendingClips   []string          `json:"pending_clips"`
	FailedClips    []string          `json:"failed_clips"`
	ImageClips     []string          `json:"image_clips"`
	PrivateOwner   map[string]string `json:"private_owner"`
}

func fixtureClips() []fixtureClip {
	return []fixtureClip{
		{ID: "d1ff0000-0000-4000-8000-00000000c001", Title: "Diff disabled author clip", Author: fxDisabledUser, GameID: "template", Privacy: "public", PublishedAt: "2026-11-30 10:00:00+00", ViewCount: 99999, Renditions: true, Thumb: "template", Source: "template", MentionUser: "u:1"},
		{ID: "d1ff0000-0000-4000-8000-00000000c002", Title: "Diff disabled author unlisted", Author: fxDisabledUser, GameID: "template", Privacy: "unlisted", PublishedAt: "2026-11-30 10:05:00+00", ViewCount: 5, Renditions: true, Thumb: "template", Source: "template"},
		{ID: "d1ff0000-0000-4000-8000-00000000c003", Title: "Diff uncategorised one", Author: "u:3", Privacy: "public", PublishedAt: "2026-11-29 08:00:00+00", ViewCount: 321, Renditions: true, Thumb: "template", Source: "template"},
		{ID: "d1ff0000-0000-4000-8000-00000000c004", Title: "Diff uncategorised snapshot", Author: "u:4", GameSnapshot: "Diff Snapshot Game", Privacy: "public", PublishedAt: "2026-11-29 08:30:00+00", ViewCount: 322, Renditions: true, Thumb: "template", Source: "template"},
		{ID: "d1ff0000-0000-4000-8000-00000000c005", Title: "Diff custom game clip", Author: "u:5", GameID: fxCustomGame, Privacy: "public", PublishedAt: "2026-11-28 12:00:00+00", ViewCount: 50, Renditions: true, Thumb: "template", Source: "template"},
		{ID: "d1ff0000-0000-4000-8000-00000000c006", Title: "Diff custom game clip two", Author: "u:6", GameID: fxCustomGame, Privacy: "public", PublishedAt: "2026-11-28 12:00:00+00", ViewCount: 50, Renditions: true, Thumb: "template", Source: "template"},
		{ID: "d1ff0000-0000-4000-8000-00000000c007", Title: "Diff empty game private", Author: "u:2", GameID: fxEmptyGame, Privacy: "private", PublishedAt: "2026-11-27 12:00:00+00", ViewCount: 7, Renditions: true, Thumb: "template", Source: "template", MentionUser: "u:1"},
		{ID: "d1ff0000-0000-4000-8000-00000000c008", Title: "Diff twin game A", Author: "u:7", GameID: fxTwinGameA, Privacy: "public", PublishedAt: "2026-11-26 12:00:00+00", ViewCount: 11, Renditions: true, Thumb: "template", Source: "template"},
		{ID: "d1ff0000-0000-4000-8000-00000000c009", Title: "Diff twin game B", Author: "u:8", GameID: fxTwinGameB, Privacy: "public", PublishedAt: "2026-11-26 12:00:00+00", ViewCount: 11, Renditions: true, Thumb: "template", Source: "template"},
		{ID: "d1ff0000-0000-4000-8000-00000000c00a", Title: "Diff 100% clutch", Author: "u:9", GameID: "template", Privacy: "public", PublishedAt: "2026-11-25 12:00:00+00", ViewCount: 12, Renditions: true, Thumb: "template", Source: "template"},
		{ID: "d1ff0000-0000-4000-8000-00000000c00b", Title: "Diff under_score", Author: "u:9", GameID: "template", Privacy: "public", PublishedAt: "2026-11-25 12:00:00+00", ViewCount: 12, Renditions: true, Thumb: "template", Source: "template"},
		{ID: "d1ff0000-0000-4000-8000-00000000c00c", Title: "Diff MiXeD CaSe Title", Description: "Only the description mentions the zeppelin.", Author: fxMixedCaseUser, GameID: "template", Privacy: "public", PublishedAt: "2026-11-24 12:00:00+00", ViewCount: 13, Renditions: true, Thumb: "template", Source: "template"},
		{ID: "d1ff0000-0000-4000-8000-00000000c00d", Title: "Diff trimmed clip", Author: "u:1", GameID: "template", Privacy: "public", PublishedAt: "2026-11-23 12:00:00+00", ViewCount: 14, Renditions: true, Thumb: "template", Source: "template", Cut: true},
		{ID: "d1ff0000-0000-4000-8000-00000000c00e", Title: "Diff no thumbnail", Author: "u:1", GameID: "template", Privacy: "public", PublishedAt: "2026-11-22 12:00:00+00", ViewCount: 15, Renditions: true, Thumb: "none", Source: "template"},
		{ID: "d1ff0000-0000-4000-8000-00000000c00f", Title: "Diff no renditions", Author: "u:1", GameID: "template", Privacy: "public", PublishedAt: "2026-11-21 12:00:00+00", ViewCount: 16, Thumb: "template", Source: "template"},
		{ID: "d1ff0000-0000-4000-8000-00000000c010", Title: "Diff missing bytes", Author: "u:1", GameID: "template", Privacy: "public", PublishedAt: "2026-11-20 12:00:00+00", ViewCount: 17, Thumb: "nowebp", Source: "missing"},
		{ID: "d1ff0000-0000-4000-8000-00000000c011", Title: "Diff unlisted mention", Author: "u:2", GameID: "template", Privacy: "unlisted", PublishedAt: "2026-11-19 12:00:00+00", ViewCount: 18, Renditions: true, Thumb: "template", Source: "template", MentionUser: "u:1"},
		{ID: "d1ff0000-0000-4000-8000-00000000c012", Title: "Diff mixed case private", Author: fxMixedCaseUser, GameID: "template", Privacy: "private", PublishedAt: "2026-11-18 12:00:00+00", ViewCount: 19, Renditions: true, Thumb: "template", Source: "template"},
		{ID: "d1ff0000-0000-4000-8000-00000000c013", Title: "Diff mixed case pending", Author: fxMixedCaseUser, Privacy: "public", Status: "pending", Thumb: "none", Source: "none"},
	}
}

func runDiffPrepare(ctx context.Context, args []string) error {
	fl := flag.NewFlagSet("diff-prepare", flag.ContinueOnError)
	databaseURL := fl.String("database-url", "", "admin database URL")
	template := fl.String("template", "alloy_bench_seed", "seeded template database")
	name := fl.String("name", "alloy_diff_seed", "database to create")
	storage := fl.String("storage", "", "storage root written by seed")
	if err := fl.Parse(args); err != nil {
		return err
	}
	if *databaseURL == "" || *storage == "" {
		return errors.New("diff-prepare needs --database-url and --storage")
	}
	admin, err := pgx.Connect(ctx, *databaseURL)
	if err != nil {
		return fmt.Errorf("connect admin database: %w", err)
	}
	quoted := pgx.Identifier{*name}.Sanitize()
	if _, err := admin.Exec(ctx, "drop database if exists "+quoted+" with (force)"); err != nil {
		admin.Close(ctx)
		return err
	}
	if _, err := admin.Exec(ctx, "create database "+quoted+" template "+pgx.Identifier{*template}.Sanitize()); err != nil {
		admin.Close(ctx)
		return fmt.Errorf("clone %s (run the seed command first): %w", *template, err)
	}
	admin.Close(ctx)

	conn, err := connectDatabase(ctx, *databaseURL, *name)
	if err != nil {
		return err
	}
	defer conn.Close(context.Background())
	meta, err := insertFixture(ctx, conn, *storage)
	if err != nil {
		return err
	}
	raw, err := json.MarshalIndent(meta, "", "  ")
	if err != nil {
		return err
	}
	out := filepath.Join(*storage, "diff-fixture.json")
	if err := os.WriteFile(out, append(raw, '\n'), 0o644); err != nil {
		return err
	}
	fmt.Printf("prepared %s from %s (%d fixture clips)\n", *name, *template, len(fixtureClips()))
	return nil
}

func insertFixture(ctx context.Context, conn *pgx.Conn, storage string) (fixtureMeta, error) {
	meta := fixtureMeta{
		Clips:          map[string]string{},
		DisabledToken:  fxDisabledToken,
		MixedToken:     fxMixedToken,
		DisabledUser:   "diff_disabled_user",
		MixedCaseUser:  "Diff_MixedCase",
		CustomGameSlug: "diff-custom-game",
		EmptyGameSlug:  "diff-empty-game",
		TwinGameSlugs:  []string{"diff-twin-a", "diff-twin-b"},
		PrivateOwner:   map[string]string{},
	}
	tx, err := conn.Begin(ctx)
	if err != nil {
		return meta, err
	}
	defer tx.Rollback(context.Background()) //nolint:errcheck

	// The template clip is the first ready public video by id; its keys are
	// reused below.
	var templateID, thumbKey, sourceKey string
	if err := tx.QueryRow(ctx, `select id::text, thumb_key, source_key from clip
		where media_kind = 'video' and status = 'ready' and privacy = 'public'
		order by id limit 1`).Scan(&templateID, &thumbKey, &sourceKey); err != nil {
		return meta, fmt.Errorf("pick template clip: %w", err)
	}
	var renditionKey string
	if err := tx.QueryRow(ctx, `select storage_key from clip_rendition where clip_id = $1 and name = '720p'`, templateID).Scan(&renditionKey); err != nil {
		return meta, fmt.Errorf("template rendition: %w", err)
	}
	// A thumbnail key with no .w<width>.webp siblings, for the JPEG fallback.
	noWebpKey := "diff-fixture/thumb-nowebp.jpg"
	if err := linkOrCopy(filepath.Join(storage, "thumbnails", filepath.FromSlash(thumbKey)), filepath.Join(storage, "thumbnails", filepath.FromSlash(noWebpKey))); err != nil {
		return meta, fmt.Errorf("link no-webp thumbnail: %w", err)
	}

	exec := func(sql string, args ...any) error {
		_, err := tx.Exec(ctx, sql, args...)
		return err
	}
	if err := exec(`insert into "user" (id, username, display_name, role, status, disabled_at, created_at, updated_at) values
		($1, 'diff_disabled_user', 'Diff Disabled', 'user', 'disabled', '2026-11-30 12:00:00+00', '2026-10-01 00:00:00+00', '2026-11-30 12:00:00+00'),
		($2, 'Diff_MixedCase', 'Ünïcode Näme', 'user', 'active', null, '2026-10-02 00:00:00+00', '2026-10-02 00:00:00+00')`,
		fxDisabledUser, fxMixedCaseUser); err != nil {
		return meta, fmt.Errorf("insert users: %w", err)
	}
	if err := exec(`insert into auth_session (id, token_hash, user_id, expires_at, ip_address, user_agent, created_at, updated_at, last_seen_at) values
		('d1ff0000-0000-4000-8000-00000000a001', $1, $2, '2076-12-01 00:00:00+00', '127.0.0.1', 'alloy-diff', '2026-12-01 12:00:00+00', '2026-12-01 12:00:00+00', '2026-12-01 12:00:00+00'),
		('d1ff0000-0000-4000-8000-00000000a002', $3, $4, '2076-12-01 00:00:00+00', '127.0.0.1', 'alloy-diff', '2026-12-01 12:00:00+00', '2026-12-01 12:00:00+00', '2026-12-01 12:00:00+00')`,
		hashToken(fxDisabledToken), fxDisabledUser, hashToken(fxMixedToken), fxMixedCaseUser); err != nil {
		return meta, fmt.Errorf("insert sessions: %w", err)
	}
	if err := exec(`insert into game (id, steamgriddb_id, source, name, slug, created_at, updated_at, refresh_after, refresh_failures) values
		($1, null, 'custom', 'Diff Custom Game', 'diff-custom-game', '2026-10-01 00:00:00+00', '2026-10-01 00:00:00+00', null, 0),
		($2, 990001, 'steamgriddb', 'Diff Empty Game', 'diff-empty-game', '2026-10-01 00:00:00+00', '2026-10-01 00:00:00+00', '2100-01-01 00:00:00+00', 0),
		($3, 990002, 'steamgriddb', 'Diff Twin Game', 'diff-twin-a', '2026-10-01 00:00:00+00', '2026-10-01 00:00:00+00', '2100-01-01 00:00:00+00', 0),
		($4, 990003, 'steamgriddb', 'Diff Twin Game', 'diff-twin-b', '2026-10-01 00:00:00+00', '2026-10-01 00:00:00+00', '2100-01-01 00:00:00+00', 0)`,
		fxCustomGame, fxEmptyGame, fxTwinGameA, fxTwinGameB); err != nil {
		return meta, fmt.Errorf("insert games: %w", err)
	}

	resolveUser := func(ref string) (string, error) {
		if len(ref) > 2 && ref[:2] == "u:" {
			var id string
			err := tx.QueryRow(ctx, `select id::text from "user" where username = 'bench_user_' || lpad($1, 3, '0')`, ref[2:]).Scan(&id)
			return id, err
		}
		return ref, nil
	}

	for _, fc := range fixtureClips() {
		author, err := resolveUser(fc.Author)
		if err != nil {
			return meta, fmt.Errorf("resolve %s: %w", fc.Author, err)
		}
		status := fc.Status
		if status == "" {
			status = "ready"
		}
		kind := fc.MediaKind
		if kind == "" {
			kind = "video"
		}
		var gameID, gameName any
		switch fc.GameID {
		case "template":
			if err := tx.QueryRow(ctx, `select game_id::text, game from clip where id = $1`, templateID).Scan(&gameID, &gameName); err != nil {
				return meta, err
			}
		case "":
			if fc.GameSnapshot != "" {
				gameName = fc.GameSnapshot
			}
		default:
			gameID = fc.GameID
			if err := tx.QueryRow(ctx, `select name from game where id = $1`, fc.GameID).Scan(&gameName); err != nil {
				return meta, err
			}
		}
		var description any
		if fc.Description != "" {
			description = fc.Description
		}
		var publishedAt any
		if fc.PublishedAt != "" {
			publishedAt = fc.PublishedAt
		}
		var thumb, blur any
		switch fc.Thumb {
		case "template":
			thumb, blur = thumbKey, thumbnailHash
		case "nowebp":
			thumb, blur = noWebpKey, thumbnailHash
		}
		// A ready video without thumbnail and without thumb_failed_at is
		// picked up by the media queue's thumbnail sweep on both servers,
		// which would rewrite the row mid-run. Marking the extraction as
		// failed is also what the pipeline does when no frame is usable.
		var thumbFailedAt any
		if thumb == nil && status == "ready" {
			thumbFailedAt = "2026-11-22 12:30:00+00"
		}
		var source any
		switch fc.Source {
		case "template":
			source = sourceKey
		case "missing":
			source = "diff-fixture/missing-source.mp4"
		}
		var cutKey, cutCodecs, trimStart, trimEnd any
		if fc.Cut {
			cutKey, cutCodecs, trimStart, trimEnd = renditionKey, "avc1.640028,mp4a.40.2", 100, 1500
		}
		// Copy the template row for every media column, then override.
		if err := exec(`insert into clip (
				id, media_kind, author_id, title, description, game, game_id, privacy,
				source_key, source_content_type, source_video_codec, source_audio_codec, source_codecs,
				source_size_bytes, source_duration_ms, source_fps, duration_ms, width, height,
				thumb_key, thumb_blur_hash, view_count, status, published_at, created_at, updated_at,
				encode_generation, cut_key, cut_codecs, trim_start_ms, trim_end_ms, thumb_failed_at)
			select $1, $2, $3, $4, $5, $6, $7, $8,
				$9::text, case when $9::text is null then null else source_content_type end,
				source_video_codec, source_audio_codec, source_codecs,
				source_size_bytes, source_duration_ms, source_fps, duration_ms, width, height,
				$10, $11, $12, $13, $14::timestamptz,
				coalesce($14::timestamptz, '2026-12-01 00:00:00+00') - interval '1 hour',
				coalesce($14::timestamptz, '2026-12-01 00:00:00+00') + interval '1 hour',
				1, $15, $16, $17, $18, $20::timestamptz
			from clip where id = $19`,
			fc.ID, kind, author, fc.Title, description, gameName, gameID, fc.Privacy,
			source, thumb, blur, fc.ViewCount, status, publishedAt,
			cutKey, cutCodecs, trimStart, trimEnd, templateID, thumbFailedAt); err != nil {
			return meta, fmt.Errorf("insert clip %s: %w", fc.Title, err)
		}
		if fc.Renditions {
			if err := exec(`insert into clip_rendition (id, clip_id, name, is_og, height, width, fps, storage_key, codecs, size_bytes, created_at)
				select gen_random_uuid(), $1, name, is_og, height, width, fps, storage_key, codecs, size_bytes, created_at
				from clip_rendition where clip_id = $2`, fc.ID, templateID); err != nil {
				return meta, fmt.Errorf("insert renditions %s: %w", fc.Title, err)
			}
		} else if fc.Source == "missing" {
			if err := exec(`insert into clip_rendition (id, clip_id, name, is_og, height, width, fps, storage_key, codecs, size_bytes, created_at)
				values (gen_random_uuid(), $1, '720p', true, 720, 1280, 30, 'diff-fixture/missing-720p.mp4', 'avc1.640028,mp4a.40.2', 1000, '2026-11-20 12:00:00+00')`, fc.ID); err != nil {
				return meta, err
			}
		}
		if err := exec(`insert into clip_tag (clip_id, tag) values ($1, 'diff_fixture')`, fc.ID); err != nil {
			return meta, err
		}
		if fc.MentionUser != "" {
			mentioned, err := resolveUser(fc.MentionUser)
			if err != nil {
				return meta, err
			}
			if err := exec(`insert into clip_mention (clip_id, mentioned_user_id) values ($1, $2)`, fc.ID, mentioned); err != nil {
				return meta, err
			}
		}
		meta.Clips[fc.Title] = fc.ID
	}

	// Viewing history for two non-admin sessions so the recommended feed and
	// the chips differ per viewer: user 5 watched clips by user 7, user 3
	// watched clips of bench-game-03.
	if err := exec(`insert into clip_view (clip_id, viewer_key, user_id, created_at)
		select c.id, 'user:' || v.id, v.id, '2026-11-15 00:00:00+00'
		from clip c join "user" a on a.id = c.author_id, "user" v
		where a.username = 'bench_user_007' and v.username = 'bench_user_005'
		  and c.status = 'ready' and c.privacy = 'public' and c.media_kind = 'video'`); err != nil {
		return meta, fmt.Errorf("insert views: %w", err)
	}
	if err := exec(`insert into clip_view (clip_id, viewer_key, user_id, created_at)
		select c.id, 'user:' || v.id, v.id, '2026-11-16 00:00:00+00'
		from clip c join game g on g.id = c.game_id, "user" v
		where g.slug = 'bench-game-03' and v.username = 'bench_user_003'
		  and c.status = 'ready' and c.privacy = 'public' and c.media_kind = 'video'
		order by c.id limit 25`); err != nil {
		return meta, fmt.Errorf("insert views: %w", err)
	}

	rows, err := tx.Query(ctx, `select c.id::text, c.privacy, c.status, c.media_kind, a.username from clip c join "user" a on a.id = c.author_id
		where (c.privacy <> 'public' or c.status <> 'ready' or c.media_kind = 'image') and a.disabled_at is null
		order by c.id`)
	if err != nil {
		return meta, err
	}
	for rows.Next() {
		var id, privacy, status, kind, owner string
		if err := rows.Scan(&id, &privacy, &status, &kind, &owner); err != nil {
			rows.Close()
			return meta, err
		}
		switch {
		case status == "pending":
			meta.PendingClips = append(meta.PendingClips, id)
		case status == "failed":
			meta.FailedClips = append(meta.FailedClips, id)
		case privacy == "private":
			meta.PrivateClips = append(meta.PrivateClips, id)
		case privacy == "unlisted":
			meta.UnlistedClips = append(meta.UnlistedClips, id)
		case kind == "image":
			meta.ImageClips = append(meta.ImageClips, id)
		}
		meta.PrivateOwner[id] = owner
	}
	rows.Close()
	if err := rows.Err(); err != nil {
		return meta, err
	}
	return meta, tx.Commit(ctx)
}
