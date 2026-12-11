package db_test

import (
	"context"
	"encoding/json"
	"io/fs"
	"slices"
	"testing"
	"testing/fstest"

	"github.com/zekurio/alloy/server/internal/db"
	"github.com/zekurio/alloy/server/internal/testutil"
	"github.com/zekurio/alloy/server/migrations"
)

func TestMigrateIsIdempotentAndDrizzleCompatible(t *testing.T) {
	url := testutil.DatabaseURL(t)
	ctx := context.Background()

	// The template was migrated already, so nothing is pending.
	applied, err := db.Migrate(ctx, url, migrations.FS)
	if err != nil {
		t.Fatal(err)
	}
	if len(applied) != 0 {
		t.Fatalf("re-applied %v", applied)
	}

	pool, err := db.Open(ctx, url, 2)
	if err != nil {
		t.Fatal(err)
	}
	defer pool.Close()

	// The first migration's bookkeeping row is exactly what drizzle wrote.
	var hash string
	var when int64
	if err := pool.QueryRow(ctx,
		`select hash, created_at from drizzle.__drizzle_migrations order by created_at limit 1`,
	).Scan(&hash, &when); err != nil {
		t.Fatal(err)
	}
	if hash != "71299edb868b2981d6937fda48b91ff2d03aa1f95681751a4a626c15273c3a20" || when != 1793220059334 {
		t.Fatalf("unexpected first migration record: %s %d", hash, when)
	}

	var zone string
	if err := pool.QueryRow(ctx, `show timezone`).Scan(&zone); err != nil || zone != "UTC" {
		t.Fatalf("session time zone %q: %v", zone, err)
	}
}

// typeScriptServerMigrations is how many migrations the last TypeScript
// server release shipped (0000 to 0003). An instance upgraded from it has
// exactly these recorded.
const typeScriptServerMigrations = 4

// A database the TypeScript server left behind must come up on this server:
// only the later migrations run, and they rewrite the asset URLs it stored.
func TestMigrateContinuesFromTypeScriptServerDatabase(t *testing.T) {
	url := testutil.DatabaseURL(t)
	ctx := context.Background()

	pool, err := db.Open(ctx, url, 2)
	if err != nil {
		t.Fatal(err)
	}
	defer pool.Close()

	// The clone is fully migrated; empty it and stop at the old server's
	// last migration instead.
	for _, statement := range []string{
		`drop schema public cascade`,
		`create schema public`,
		`drop schema drizzle cascade`,
	} {
		if _, err := pool.Exec(ctx, statement); err != nil {
			t.Fatalf("%s: %v", statement, err)
		}
	}
	old, later := splitMigrations(t, typeScriptServerMigrations)
	if _, err := db.Migrate(ctx, url, old); err != nil {
		t.Fatal(err)
	}
	var userID string
	if err := pool.QueryRow(ctx, `
		insert into "user" (username, image, banner)
		values ('upgraded', '/api/assets/avatars/a.webp', 'https://cdn.example/banner.png')
		returning id`,
	).Scan(&userID); err != nil {
		t.Fatal(err)
	}
	if _, err := pool.Exec(ctx, `
		insert into game (name, slug, source, hero_url)
		values ('Upgraded', 'upgraded', 'custom', '/api/assets/games/hero.webp')`,
	); err != nil {
		t.Fatal(err)
	}

	applied, err := db.Migrate(ctx, url, migrations.FS)
	if err != nil {
		t.Fatal(err)
	}
	if !slices.Equal(applied, later) {
		t.Fatalf("applied %v, want %v", applied, later)
	}
	if again, err := db.Migrate(ctx, url, migrations.FS); err != nil || len(again) != 0 {
		t.Fatalf("second run applied %v: %v", again, err)
	}

	var image, banner, hero string
	if err := pool.QueryRow(ctx,
		`select u.image, u.banner, g.hero_url from "user" u, game g where u.id = $1 and g.slug = 'upgraded'`,
		userID,
	).Scan(&image, &banner, &hero); err != nil {
		t.Fatal(err)
	}
	if image != "/api/v1/assets/avatars/a.webp" || banner != "https://cdn.example/banner.png" ||
		hero != "/api/v1/assets/games/hero.webp" {
		t.Fatalf("asset URLs after the upgrade: %q %q %q", image, banner, hero)
	}
}

// splitMigrations returns the embedded migrations cut down to the first n
// journal entries, and the tags of the entries after them.
func splitMigrations(t *testing.T, n int) (fs.FS, []string) {
	t.Helper()
	raw, err := fs.ReadFile(migrations.FS, "meta/_journal.json")
	if err != nil {
		t.Fatal(err)
	}
	var journal struct {
		Entries []json.RawMessage `json:"entries"`
	}
	if err := json.Unmarshal(raw, &journal); err != nil {
		t.Fatal(err)
	}
	if len(journal.Entries) <= n {
		t.Fatalf("journal has %d entries, want more than %d", len(journal.Entries), n)
	}
	tag := func(entry json.RawMessage) string {
		var parsed struct {
			Tag string `json:"tag"`
		}
		if err := json.Unmarshal(entry, &parsed); err != nil {
			t.Fatal(err)
		}
		return parsed.Tag
	}

	first := fstest.MapFS{}
	for _, entry := range journal.Entries[:n] {
		name := tag(entry) + ".sql"
		sql, err := fs.ReadFile(migrations.FS, name)
		if err != nil {
			t.Fatal(err)
		}
		first[name] = &fstest.MapFile{Data: sql}
	}
	cut, err := json.Marshal(map[string]any{"entries": journal.Entries[:n]})
	if err != nil {
		t.Fatal(err)
	}
	first["meta/_journal.json"] = &fstest.MapFile{Data: cut}

	var later []string
	for _, entry := range journal.Entries[n:] {
		later = append(later, tag(entry))
	}
	return first, later
}
