package auth

// Test hooks for the external test package, which can use testutil.

// SessionLookupSQL is the session lookup's select list and join.
const SessionLookupSQL = `select ` + sessionColumns + `, ` + UserColumns + `
	from auth_session s join "user" u on u.id = s.user_id where s.token_hash = $1`

// SessionRowScanner returns the fast decoder for the lookup's row.
func SessionRowScanner(d *SessionData) any { return sessionRow{d} }

// SessionRowTargets returns pgx scan targets for the same row.
func SessionRowTargets(d *SessionData) []any { return sessionRow{d}.targets() }
