package db_test

import (
	"context"
	"testing"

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
