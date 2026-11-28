# Contributing to Alloy

Thanks for your interest in improving Alloy. This guide covers the workflow
for getting a change from idea to merged PR. For a tour of the codebase, see
the repository map in [AGENTS.md](../AGENTS.md).

## Before You Start

- Bug reports and feature requests go through the
  [issue templates](https://github.com/zekurio/alloy/issues/new/choose).
- For anything beyond a small fix, open an issue first so the approach can be
  discussed before you invest time in it.
- Security issues must be reported privately; see [SECURITY.md](SECURITY.md).

## Development Setup

Nix users get the complete toolchain (Node, pnpm, PostgreSQL, ffmpeg, Rust) plus a repo-local Postgres from the flake's dev shell:

```bash
nix develop        # or `direnv allow` to enter it on `cd`
pnpm install
pnpm dev
```

For non-Nix setups, install Node 24 and pnpm 11 (the repo pins
`pnpm@11.24.0` via `packageManager`, so `corepack enable` is enough), provide
a local PostgreSQL database, and copy the env template:

```bash
pnpm install
cp .env.example .env
pnpm dev
```

`pnpm dev` pushes the Drizzle schema and starts the API server plus the Vite
web app. `pnpm dev:all` also starts the native desktop app (see
[`packages/desktop`](../packages/desktop/README.md#run)), which needs a Rust
toolchain. The recorder sidecar (`packages/desktop/recorder`) records on
Windows and Linux.

Never use npm, yarn, or Bun in this repo.

## Branches and Commits

- `dev` is the only long-lived branch; feature branches target `dev`.
  Releases are tagged from `dev` by maintainers (see
  [RELEASING.md](RELEASING.md)).
- Keep branch names short and hyphen-separated: `session-recovery`,
  `fix/scroll-state`. A prefix such as `fix/` or `feat/` is optional.
- Commits and PR titles use conventional commit style: `type(scope): summary`
  with types `feat`, `fix`, `perf`, `docs`, `chore`, `refactor`, or `test`, e.g.
  `fix(web): keep scroll position on feed refresh`.

## Code Style

Formatting is oxfmt and linting is oxlint (not Prettier/ESLint); TypeScript is
strict ESM.
Don't hand-format. Run the root commands:

```bash
pnpm fmt        # format
pnpm lint       # lint (type-aware; no-console is an error)
pnpm typecheck  # tsc --noEmit across packages
```

Unit tests have been removed in preparation for E2E testing. Until the E2E
suite is available, manually validate affected workflows and describe that
validation in the PR. Native integration tests and the Nix security test remain.

## Submitting a PR

1. Make sure `pnpm verify` passes (fmt check, lint, and typecheck).
2. Open the PR against `dev` and fill in the pull request template, including
   how you verified the change.
3. The PR gets one `changelog:*` label, which picks its section in the
   release notes, or `changelog:skip` when it needs no release note. A
   maintainer adds it if you can't.
4. CI runs formatting, lint, typecheck, and a server/web build. Changes that
   touch Nix files, the lockfile, or the root manifests also run a Nix flake
   check, which also enters the development shell. Desktop changes
   additionally check the Rust crates on Windows and Linux and build the
   Windows installer. Every PR builds the Nix desktop package, unless Cachix
   already has that exact build.

Releases are tagged from `dev` by maintainers; see
[RELEASING.md](RELEASING.md) for the release process.
