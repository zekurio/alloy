// Package migrations embeds the SQL migrations the server applies at startup.
//
// The files and meta/_journal.json keep the layout drizzle-kit wrote for
// releases up to 0.1.8, and internal/db records applied migrations in the
// same drizzle.__drizzle_migrations table, so an instance upgraded from one
// of them continues where it left off.
package migrations

import "embed"

//go:embed *.sql meta/_journal.json
var FS embed.FS
