package server_test

import (
	"bytes"
	"net/http"
	"os"
	"path/filepath"
	"testing"

	"github.com/jackc/pgx/v5/pgxpool"

	"github.com/zekurio/alloy/server/internal/db"
	"github.com/zekurio/alloy/server/internal/testutil"
	"github.com/zekurio/alloy/server/migrations"
)

// Recreate the Node release's Drizzle records independently of the Go
// migrator. The SQL files are byte-identical to the ones in v0.1.8.
func installRelease018(t *testing.T, pool *pgxpool.Pool) {
	t.Helper()
	ctx := t.Context()
	if _, err := pool.Exec(ctx, `
		create schema drizzle;
		create table drizzle.__drizzle_migrations (id serial primary key, hash text not null, created_at bigint)`); err != nil {
		t.Fatal(err)
	}
	for _, entry := range []struct {
		file string
		when int64
	}{
		{"0000_initial_schema.sql", 1793220059334},
		{"0001_upload_ticket_cleanup_and_timestamptz.sql", 1794311261593},
		{"0002_recovery_key.sql", 1794421829117},
	} {
		sql, err := migrations.FS.ReadFile(entry.file)
		if err != nil {
			t.Fatal(err)
		}
		if _, err := pool.Exec(ctx, string(sql)); err != nil {
			t.Fatalf("install %s: %v", entry.file, err)
		}
		if _, err := pool.Exec(ctx, `
			insert into drizzle.__drizzle_migrations (hash, created_at)
			values (encode(sha256($1::bytea), 'hex'), $2)`, sql, entry.when); err != nil {
			t.Fatal(err)
		}
	}
}

func TestUpgradeFromRelease018(t *testing.T) {
	url := testutil.EmptyDatabaseURL(t)
	ctx := t.Context()
	pool, err := db.Open(ctx, url, 2)
	if err != nil {
		t.Fatal(err)
	}
	defer pool.Close()
	installRelease018(t, pool)

	const clipID = "abcde012-3456-4789-a012-3456789abcde"
	const key = "ab/cd/" + clipID + "/source-123456789abc"
	clips := t.TempDir()
	path := filepath.Join(clips, key)
	shot := readInput(t, "shot.png")
	if err := os.MkdirAll(filepath.Dir(path), 0o755); err != nil {
		t.Fatal(err)
	}
	if err := os.WriteFile(path, shot, 0o600); err != nil {
		t.Fatal(err)
	}

	var userID string
	if err := pool.QueryRow(ctx, `
		insert into "user" (username, role, image, banner)
		values ('upgraded', 'admin', '/api/assets/users/a.webp', 'https://cdn.example/banner.png')
		returning id`).Scan(&userID); err != nil {
		t.Fatal(err)
	}
	// v0.1.8 stored the unpadded base64url SHA-256 of the session cookie.
	if _, err := pool.Exec(ctx, `
		insert into auth_session (user_id, token_hash, client_kind, expires_at)
		values ($1, '0C4eLWoCh8OIshhrxyne4JxyW00DeWqnzaAaa4xHh-s', 'web', now() + interval '1 day')`, userID); err != nil {
		t.Fatal(err)
	}
	if _, err := pool.Exec(ctx, `
		insert into game (name, slug, source, hero_url)
		values ('Upgraded', 'upgraded', 'custom', '/api/assets/games/hero.webp')`); err != nil {
		t.Fatal(err)
	}
	if _, err := pool.Exec(ctx, `
		insert into clip (id, author_id, title, privacy, status, media_kind, source_key, source_content_type, source_size_bytes, width, height)
		values ($1, $2, 'Before upgrade', 'private', 'ready', 'image', $3, 'image/png', $4, 96, 64)`,
		clipID, userID, key, len(shot)); err != nil {
		t.Fatal(err)
	}

	x := startE2E(t, url, map[string]string{"ALLOY_STORAGE_FS_CLIPS_PATH": clips})
	owner := x.base.As(&http.Cookie{Name: "alloy_session", Value: "release-018-test", Path: "/"})
	if s := x.whoami(t, owner); s == nil || s.User.ID != userID || s.User.Role != "admin" {
		t.Fatalf("lost admin session after upgrade: %+v", s)
	}
	if clip := getClip(t, owner, clipID); clip.Title != "Before upgrade" || clip.Privacy != "private" || clip.AuthorID != userID {
		t.Fatalf("unexpected upgraded clip: %+v", clip)
	}
	for _, path := range []string{"/api/clips/" + clipID + "/source/file", "/api/v1/clips/" + clipID + "/media/source"} {
		x.browser().Get(path).Expect(t, 404)
		if !bytes.Equal(owner.Get(path).Expect(t, 200).Body, shot) {
			t.Fatalf("wrong source bytes at %s", path)
		}
	}

	var image, banner, hero string
	if err := pool.QueryRow(ctx, `
		select u.image, u.banner, g.hero_url from "user" u, game g where u.id = $1 and g.slug = 'upgraded'`,
		userID).Scan(&image, &banner, &hero); err != nil {
		t.Fatal(err)
	}
	if image != "/api/v1/assets/users/a.webp" || banner != "https://cdn.example/banner.png" || hero != "/api/v1/assets/games/hero.webp" {
		t.Fatalf("asset URLs after the upgrade: %q %q %q", image, banner, hero)
	}
	// The upgraded database must have the complete journal, in order, exactly once.
	raw, err := migrations.FS.ReadFile("meta/_journal.json")
	if err != nil {
		t.Fatal(err)
	}
	var complete bool
	if err := pool.QueryRow(ctx, `
		select array_agg(created_at order by id) = array(
			select (entry->>'when')::bigint from jsonb_array_elements($1::jsonb->'entries') entry
		) from drizzle.__drizzle_migrations`, raw).Scan(&complete); err != nil {
		t.Fatal(err)
	}
	if !complete {
		t.Fatal("upgraded migration history differs from the release journal")
	}
	if again, err := db.Migrate(ctx, url, migrations.FS); err != nil || len(again) != 0 {
		t.Fatalf("second run applied %v: %v", again, err)
	}
}
