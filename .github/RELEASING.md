# Releasing

Alloy has a single long-lived branch (`dev`) and a single release channel.
Releases are cut on demand by the **publish** workflow, tagged `vX.Y.Z`, and
named after the tag.

Server distribution is handled by the Nix flake package and NixOS module. We do
not attach server artifacts to GitHub Releases. The same Nix build is also
published as a container image (see [Container images](#container-images)).

## Cutting a release

Dispatch the **publish** workflow from the Actions tab (it only runs on
`dev`). Pick a `bump` of `patch`, `minor`, or `major`, or set an exact
`version` override. The workflow then:

1. Runs formatting, lint, and typecheck, then gofmt and `go vet` on the
   server, against the current `dev` head. The server's tests run in the
   **checks** workflow, not here.
2. Stamps the new version into `package.json` with
   `scripts/update-release-package-versions.mjs`.
3. Commits `chore: release vX.Y.Z` to `dev` and tags that commit `vX.Y.Z`
   (pushed atomically).
4. Builds and pushes the server container image tagged with the release
   version, then publishes the GitHub Release with categorized generated notes.
5. Moves the `latest` container image tag to the new release.

## Container images

The server image is built from the flake's `dockerImage` output and pushed to
`ghcr.io/zekurio/alloy` (the lowercased repository name). It exposes port 2552
and stores uploads in the `/data` volume. Three kinds of tag exist:

| Tag        | Pushed by                | Meaning                                                                                |
| ---------- | ------------------------ | -------------------------------------------------------------------------------------- |
| `X.Y.Z`    | **publish**, `image` job | The release `vX.Y.Z` (no `v` prefix). Built from the tagged commit; never overwritten. |
| `latest`   | **publish**, `promote`   | Points at the newest release. Moves only after the GitHub Release is published.        |
| `unstable` | **dev image** workflow   | The head of `dev`. Rebuilt on every merge that touches server inputs.                  |

`unstable` is not a release: it carries the version checked into `dev` (the
last release's version), so it is not a pinned or reproducible reference.
Docs-only merges do not rebuild it. Pin `X.Y.Z` (or an image digest) for
anything you want to stay put.

If a publish run fails after the `image` job, `X.Y.Z` can exist while
`latest` and the GitHub Release do not. Dispatching **publish** again converges
as described under [Recovery](#recovery).

## Changelog policy

The publish workflow asks GitHub for notes on the pull requests merged since
the last release, sorted into the categories in `.github/release.yml`. Give
each pull request one `changelog:*` label; `changelog:skip` excludes it from
release notes, and a pull request without a label is listed under "Other
changes". Commits pushed to `dev` without a pull request appear only in the
notes' "Full Changelog" comparison.

## Version policy

The checked-in version in `package.json` is the source of truth and always
matches the newest release tag. The publish workflow is the only thing that
bumps it. The server reports it in `GET /api/v1/instance`, the web app shows
it in its settings, and the Nix packages of the server and the web app and
the container image tag use it.

## Recovery

The workflow converges on finishing a pending release instead of duplicating
it:

- Preflight validation fails: nothing is committed or tagged. Fix `dev` and
  dispatch again.
- A run fails after the release commit and tag were pushed: dispatch again.
  Preflight detects that the checked-in version has no published release and
  rebuilds it from the exact tagged commit instead of bumping again.
- A release was published with bad notes: delete the release (keep or delete
  the tag), then dispatch again.
- Only `promote` failed: the release is published, so dispatching again would
  cut the next release. Re-run the failed job from the workflow run instead.
