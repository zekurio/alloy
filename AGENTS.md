# Alloy

Alloy is a self-hosted Medal.tv alternative: a React web app, a Hono server,
and a native Rust desktop app built on GPUI, with a Rust OBS recorder for
Windows and Linux.

Use package READMEs for subsystem-specific setup and conventions.
Refactor when it simplifies the requested change; preserve compatibility
across independently released components.
Leave unrelated working-tree changes alone.

## Repository map

- `packages/web`: React web app (Vite). `packages/ui`: shared components.
- `packages/server`: Hono API server, media pipeline, storage, queues.
- `packages/db`: Drizzle schema and migrations. `packages/api`: typed web API client.
- `packages/contracts`: web/server contracts and scalars.
- `packages/env`: env parsing and `.env` loading. `packages/logging`: logger.
  `packages/i18n`: English-keyed message catalogs, shared by the web and
  desktop apps.
- `packages/desktop`: the desktop app. `app` (`alloy-app`, binary `alloy`) is
  the GPUI client: it reimplements the web UI against the HTTP API and runs
  `host` (`alloy-host`), the capture runtime, in-process. `recorder`
  (`alloy-recorder`, binary `alloy-agent`) is the OBS sidecar, `protocol`
  (`alloy-protocol`) holds shared sidecar wire types, `game-detection`
  (`alloy-game-detection`) matches processes against the server-delivered game
  catalog, and `update-signer` signs release installers. `scripts` and `nsis`
  stage the recorder and its runtimes, build the app, and package the Windows
  installer.
- `scripts`: release tooling. `tools/oxlint`: custom lint rules. `nix`: package
  and NixOS module.

## Development

- Use Node 24 and `pnpm@11.24.0`, not npm, Yarn, or Bun. Prefer root scripts;
  use `pnpm --filter @alloy/<package> <script>` for package-specific work.
- Run `pnpm verify` before completing code changes. Unit tests have been
  removed; E2E testing is planned but not configured yet. Validate affected
  workflows manually until E2E coverage is available.
- For Rust changes, run these checks from the repo root:
  `cargo fmt --all --check` and
  `cargo clippy --workspace --all-targets --locked -- -D warnings`.
  The crates build and record on Linux and Windows; only Windows builds the
  installer.
- For schema changes, generate migrations with a descriptive snake_case name,
  e.g. `pnpm db:generate --name session_tokens`, never Drizzle's random
  default. Never edit a migration's SQL after it merges; add a new one instead.
  The one exception is the 0.1.0 reset, which replaced the 0.0.x migrations
  with `0000_initial_schema`; the rule holds for every migration after it.
- For Nix changes, run `nix flake check`. Build `.#alloy` only when needed.

## Boundaries

- Keep shared web/server contracts and scalars in `packages/contracts`.
  Validate runtime inputs; use plain TypeScript types otherwise.
- Keep OBS in the recorder process. Define sidecar wire types once in
  `packages/desktop/protocol/src/types.rs` and import them in the app, host,
  and recorder.
- The desktop app mirrors the web UI: match its structure, copy, and states,
  and use the web's English strings as i18n keys. After changing a catalog,
  regenerate the desktop's copy with
  `pnpm --filter @alloy/i18n exec tsx ../desktop/app/scripts/generate-catalogs.ts`.
- Native operations must validate their inputs. Derive native download
  targets from the selected server and a validated clip ID, never free text.
- The desktop app requires the server's exact HTTP contract, read from
  `/api/server-info`. HTTP contract 1 may change in place while desktop and
  server deploy together; version breaking changes once independent
  deployments exist.

## Pull requests

Target `dev` and use it for diffs. Follow `.github/CONTRIBUTING.md` for conventions.
Attach before/after screenshots to UI PRs rather than committing them.
Use one `changelog:*` label, or `changelog:skip` when no release note is needed.
