# Alloy

Alloy is a self-hosted Medal.tv alternative built as a React web app and a Hono
API server. The desktop recording client lives in a separate repository
(`alloy-desktop`, currently WIP).

Use package READMEs for subsystem-specific setup and conventions.
Refactor when it simplifies the requested change.
Leave unrelated working-tree changes alone.

## Repository map

- `packages/web`: React web app (Vite). `packages/ui`: shared components.
- `packages/server`: Hono API server, media pipeline, storage, queues.
- `packages/db`: Drizzle schema and migrations. `packages/api`: typed web API client.
- `packages/contracts`: web/server contracts and scalars.
- `packages/env`: env parsing and `.env` loading. `packages/logging`: logger.
  `packages/i18n`: English-keyed message catalogs.
- `scripts`: release and packaging tooling. `tools/oxlint`: custom lint rules.
  `nix`: package and NixOS module.

## Development

- Use Node 24 and `pnpm@11.24.0`, not npm, Yarn, or Bun. Prefer root scripts;
  use `pnpm --filter @alloy/<package> <script>` for package-specific work.
- Run `pnpm verify` before completing code changes. Unit tests have been
  removed; E2E testing is planned but not configured yet. Validate affected
  workflows manually until E2E coverage is available.
- For schema changes, generate migrations with a descriptive snake_case name,
  e.g. `pnpm db:generate --name session_tokens`, never Drizzle's random
  default. Never edit a migration's SQL after it merges; add a new one instead.
  The one exception is the 0.1.0 reset, which replaced the 0.0.x migrations
  with `0000_initial_schema`; the rule holds for every migration after it.
- For Nix changes, run `nix flake check`. Build `.#alloy` only when needed.

## Boundaries

- Keep shared web/server contracts and scalars in `packages/contracts`.
  Validate runtime inputs; use plain TypeScript types otherwise.

## Pull requests

Target `dev` and use it for diffs. Follow `.github/CONTRIBUTING.md` for conventions.
Attach before/after screenshots to UI PRs rather than committing them.
Use one `changelog:*` label, or `changelog:skip` when no release note is needed.
