# Alloy server

The API server, in Go. It implements `api/openapi.yaml` (conventions in
`api/README.md`), runs the media pipeline, and serves the built web app.

## Layout

```
cmd/alloy           main: load env, build the app, run until SIGTERM
migrations          embedded SQL migrations
internal/server     composition root: builds subsystems, registers routes
internal/env        deploy-time environment, parsed once at startup
internal/db         pool, migrations, transaction and error helpers
internal/httpx      route table, error model, JSON, middleware, rate limits
internal/logx       slog handler (pretty or LOG_FORMAT=json)
internal/work       wakeable serial worker shared by background subsystems
internal/auth       sessions, cookies, request authentication, sign-in flows
internal/config     admin-editable settings: env defaults + saved overrides
internal/storage    filesystem object store, deletion ledger, quotas
internal/media      ffmpeg/ffprobe, probing, image processing
internal/<domain>   domain logic and queries (clips, games, users, ...)
internal/api/<x>api HTTP handlers for one spec tag; depends on domain packages
internal/testutil   per-test Postgres databases and HTTP fixtures
```

Domain packages form a DAG and never import `internal/api/...` or
`internal/server`. Handlers live in `internal/api/<x>api`; each exposes
`New(Deps) *Handlers` and `(*Handlers).Register(*httpx.Router)`, and
`internal/server` wires them.

## Conventions

**Routes.** Register every operation with its spec `operationId`:

```go
r.Handle("getClip", "GET", "/clips/{clipId}", h.getClip, httpx.Use(h.sessions.BrowseGate(h.gated)))
```

A test compares the registered operations with `api/openapi.yaml`, so the
two cannot drift. Auth is per route: `sessions.Require()`, `RequireAny()`,
`RequireAdmin()`, and `BrowseGate` for operations marked `x-browse-gated`.
Body size defaults to 1 MiB; uploads pass `httpx.MaxBody`.

**Handlers** return an error instead of writing one. Return
`httpx.NotFound()`, `httpx.Conflict("...").WithCode("username_taken")` and
so on for API errors; any other error is logged and becomes a 500. Validate
with `httpx.NewValidator` / `httpx.NewQuery` so a client sees every issue.

**JSON.** Response structs are hand-written with `json` tags matching the
spec exactly. Timestamps are `httpx.Time`. Lists are `httpx.NewPage` or
`httpx.NewItems`; a nil slice must still encode as `[]`. PATCH bodies use
`httpx.Optional[T]` to tell an absent field from `null`.

**SQL.** Hand-written, next to the code that runs it, through pgx
(`pool.Query`, `pgx.CollectRows`). No ORM and no query builder. Take a
`db.Querier` when a function must work inside or outside a transaction; use
`db.Tx` for transactions. Every session is UTC. Table `user` needs quoting.
Multi-row reads are one query, not a loop.

**Concurrency.** One process owns request handling and the media queue, so
in-process locks and rate limiters are correct. Pass `context.Context` from
the request; background work gets its context from its worker.

**Errors and logs.** Wrap with `fmt.Errorf("...: %w", err)`. Log through
`slog` with a `scope` attribute (`log.With("scope", "queue")`).

**Dependencies.** The standard library first. A new module needs a reason;
cgo is off (`CGO_ENABLED=0`) and stays off. Image work goes through ffmpeg,
which the server needs anyway, rather than a native imaging library.

**Comments** say why, not what, and carry over the reasoning recorded in the
TypeScript server this was ported from when it still applies.

## Development

Everything runs inside the Nix dev shell, which provides Go, Postgres and
ffmpeg and starts a checkout-local database:

```sh
nix develop -c go build ./...          # from server/
nix develop -c go vet ./...
nix develop -c go test ./...
nix develop -c env CGO_ENABLED=1 go test -race ./...
nix develop -c go run ./cmd/alloy      # needs ALLOY_STEAMGRIDDB_API_KEY
```

Tests that need a database call `testutil.DB(t)`, which clones a migrated
template database per test and drops it afterwards. Handler tests build a
router with only their own package's routes and drive it over HTTP with
`testutil.Serve`.

Migrations are plain SQL in `migrations/`, listed in
`migrations/meta/_journal.json`. Add a file `NNNN_descriptive_name.sql` and
a journal entry whose `when` is the current Unix time in milliseconds
(later than every existing entry). Never edit a merged migration.
