// Package migrations embeds the SQL migrations the server applies at startup.
//
// The files and meta/_journal.json keep the layout drizzle-kit wrote for the
// TypeScript server, and internal/db records applied migrations in the same
// drizzle.__drizzle_migrations table, so an existing instance continues from
// where the old server left off.
package migrations

import "embed"

//go:embed *.sql meta/_journal.json
var FS embed.FS
