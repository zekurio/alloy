# Nix packaging

`flake.nix` exposes the Linux server packages, container images, NixOS module,
and development shell. The Go server (`server/`) and the SolidJS web app
(`web/`) are packaged next to the Node server until they replace it:
`.#alloy-server`, `.#alloy-web` and `.#serverDockerImage` alongside `.#alloy`
and `.#dockerImage`.

## Files

- `pnpm-deps.nix` fetches the workspace's pnpm store from the lockfile. The
  flake passes the one fetch to both `package.nix` and `web-package.nix`.
- `package.nix` builds the Node server and the legacy React web app, and
  packages the server's runtime dependency closure. It uses Node 24 for
  builds and the slim Node 24 package at runtime.
- `web-package.nix` builds the SolidJS web app; the output is `web/dist`.
  The API client (`web/src/api/schema.gen.ts`) is committed, so `api/` is
  not a build input; regenerate it with `pnpm --filter @alloy/web-solid
  gen:api` after a spec change.
- `server-package.nix` builds the Go server with `buildGoModule`: a static
  binary (`CGO_ENABLED=0`) with the migrations embedded, the version from
  `package.json` stamped into `internal/server.Version`, and ffmpeg on its
  PATH (the same `ffmpegPackage` override as `package.nix`). The flake's
  `alloy-server` serves `alloy-web` through `WEB_DIST_DIR`;
  `.override { webDist = null; }` builds an API-only server.
- `server-tests.nix` is the `alloy-server-tests` check: `gofmt -l`,
  `go vet ./...` and `go test ./...` against a throwaway Postgres in the
  build sandbox, with ffmpeg on PATH so the media tests run.
- `pnpm.nix` reads the exact pnpm version from `package.json` and overrides
  the explicit `pnpm_11` builder. Both packaging and the development shell
  import it. Do not replace this builder with the moving `pkgs.pnpm` alias.
- `source.nix` excludes local state and generated artifacts from the build
  source, including nested workspace outputs.
- `module.nix` defines `services.alloy-server`, including PostgreSQL,
  storage, credentials, and systemd hardening. `implementation = "go"`
  runs the Go server and the SolidJS web app under the same unit and
  hardening. See [Second instance](#second-instance) to run it twice.
- `module-security-test.nix` checks production-mode and HTTPS enforcement,
  including environment overrides, that `implementation` picks the
  package, and which sandbox options each implementation gets.
- `module-go-vm-test.nix` boots the module with `implementation = "go"` in
  a VM, uploads a clip through the API and waits for its renditions, so the
  Go sandbox is exercised by the server, Postgres and ffmpeg. It also gates
  the unit's `systemd-analyze security` exposure score, and runs a second,
  named instance next to the first (see below).
- `dev-shell.nix` is the development shell (`nix develop`, or direnv through
  `.envrc`). It builds from the same nixpkgs as the packages.
- `dev-dotenv.sh` and `dev-postgres.sh` back its entry hook. The first creates
  `.env` from `.env.example` with generated local secrets. The second runs
  the repo-local Postgres from `data/postgres` on a Unix socket under
  `$XDG_RUNTIME_DIR`; the shell exposes it as `alloy-postgres start|stop`.

The top-level `pnpmConfigHook` uses the pnpm executable in `nativeBuildInputs`.
`fetchPnpmDeps` receives that same pinned package explicitly. Neither should
select nixpkgs' default pnpm independently.

## Second instance

`lib.nixosModule { name = "alloy-next"; }` returns the same module with its
options at `services.alloy-next` and its unit `alloy-next.service`;
`nixosModules.default` is `lib.nixosModule { name = "alloy-server"; }`.
The defaults do not follow the name, so a second instance must set its own
`user` and `group`, `port`, `stateDir` (the storage paths follow it unless
set), and `database.name` and `database.user`. With the local PostgreSQL,
`database.user` must equal `user` and, for `ensureDBOwnership`,
`database.name`; both instances must keep the same `database.host`.

```nix
imports = [ (alloy.lib.nixosModule { name = "alloy-next"; }) ];
services.alloy-next = {
  enable = true;
  implementation = "go";
  user = "alloy-next";
  group = "alloy-next";
  port = 2553;
  stateDir = "/var/lib/alloy-next";
  database.name = "alloy-next";
  database.user = "alloy-next";
  publicServerUrl = "https://next.alloy.example.com";
  environmentFile = "/run/secrets/alloy-next.env";
};
```

## Updating pnpm or dependencies

Keep the exact pnpm version in `package.json`; `pnpm/action-setup` in the
workflows reads it from there. When changing it, update the
tarball hash in `pnpm.nix` too. A major-version change also requires reviewing
the Nix builder interface.

Install with the pinned pnpm and commit any intended lockfile changes. If the
dependency store changes, regenerate `hash` in `pnpm-deps.nix`:

1. Temporarily set `hash` to `""`.
2. Run `nix build .#alloy --print-build-logs` on an x86_64-linux builder.
3. Copy the reported `got: sha256-...` hash into `hash`.
4. Rebuild with the real hash and run `nix flake check`.

A stale hash goes unnoticed while the old output is still in the store;
`nix build .#alloy.pnpmDeps --rebuild` refetches it and reports a mismatch.

Pinning pnpm does not pin nixpkgs' fetcher implementation, so a nixpkgs update
still needs a package build.

## Updating Go dependencies

After a change to `server/go.mod` or `server/go.sum`, regenerate `vendorHash`
in `server-package.nix` the same way as the pnpm `hash`: set it to `""`, run
`nix build .#alloy-server`, and copy the reported hash. The test check reuses
the package's vendored modules.

## Validation

```sh
pnpm verify
nix flake check
nix build .#alloy
nix build .#alloy-server
nix build .#alloy-web
nix develop --command pg_isready
```

Entering the dev shell runs its hook, which creates `.env` and starts
Postgres; `pg_isready` then confirms it answers. The `nix` workflow does the
same.

On a non-Linux host, `nix flake check` skips the Linux checks. Use
`nix flake check --all-systems --no-build` to evaluate them, and a Linux
builder for the full check and package build. Evaluation alone does not
validate the dependency hash or offline install.
