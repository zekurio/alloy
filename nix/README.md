# Nix packaging

`flake.nix` exposes the Linux server packages, container images, NixOS module,
and development shell. The Go server (`server/`) is packaged next to the Node
server until it replaces it: `.#alloy-server` and `.#serverDockerImage`
alongside `.#alloy` and `.#dockerImage`.

## Files

- `package.nix` fetches the workspace dependencies, builds the server and web
  app, and packages the server's runtime dependency closure. It uses Node 24
  for builds and the slim Node 24 package at runtime.
- `server-package.nix` builds the Go server with `buildGoModule`: a static
  binary (`CGO_ENABLED=0`) with the migrations embedded, the version from
  `package.json` stamped into `internal/server.Version`, and ffmpeg on its
  PATH (the same `ffmpegPackage` override as `package.nix`). It serves the
  API only; the web app in this tree speaks the legacy API.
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
  runs the Go server under the same unit and hardening.
- `module-security-test.nix` checks production-mode and HTTPS enforcement,
  including environment overrides, that `implementation` picks the
  package, and which sandbox options each implementation gets.
- `module-go-vm-test.nix` boots the module with `implementation = "go"` in
  a VM, uploads a clip through the API and waits for its renditions, so the
  Go sandbox is exercised by the server, Postgres and ffmpeg. It also gates
  the unit's `systemd-analyze security` exposure score.
- `dev-shell.nix` is the development shell (`nix develop`, or direnv through
  `.envrc`). It builds from the same nixpkgs as the packages.
- `dev-dotenv.sh` and `dev-postgres.sh` back its entry hook. The first creates
  `.env` from `.env.example` with generated local secrets. The second runs
  the repo-local Postgres from `data/postgres` on a Unix socket under
  `$XDG_RUNTIME_DIR`; the shell exposes it as `alloy-postgres start|stop`.

The top-level `pnpmConfigHook` uses the pnpm executable in `nativeBuildInputs`.
`fetchPnpmDeps` receives that same pinned package explicitly. Neither should
select nixpkgs' default pnpm independently.

## Updating pnpm or dependencies

Keep the exact pnpm version in `package.json`; `pnpm/action-setup` in the
workflows reads it from there. When changing it, update the
tarball hash in `pnpm.nix` too. A major-version change also requires reviewing
the Nix builder interface.

Install with the pinned pnpm and commit any intended lockfile changes. If the
dependency store changes, regenerate `pnpmDepsHash` in `package.nix`:

1. Temporarily set `pnpmDepsHash` to `""`.
2. Run `nix build .#alloy --print-build-logs` on an x86_64-linux builder.
3. Copy the reported `got: sha256-...` hash into `pnpmDepsHash`.
4. Rebuild with the real hash and run `nix flake check`.

Pinning pnpm does not pin nixpkgs' fetcher implementation, so a nixpkgs update
still needs a package build.

## Updating Go dependencies

After a change to `server/go.mod` or `server/go.sum`, regenerate `vendorHash`
in `server-package.nix` the same way as `pnpmDepsHash`: set it to `""`, run
`nix build .#alloy-server`, and copy the reported hash. The test check reuses
the package's vendored modules.

## Validation

```sh
pnpm verify
nix flake check
nix build .#alloy
nix build .#alloy-server
nix develop --command pg_isready
```

Entering the dev shell runs its hook, which creates `.env` and starts
Postgres; `pg_isready` then confirms it answers. The `nix` workflow does the
same.

On a non-Linux host, `nix flake check` skips the Linux checks. Use
`nix flake check --all-systems --no-build` to evaluate them, and a Linux
builder for the full check and package build. Evaluation alone does not
validate the dependency hash or offline install.
