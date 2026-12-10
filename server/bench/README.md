# Benchmark harness

Same HTTP workload against the legacy Node server and the Go server, comparing
throughput, latency, CPU and resident memory. Everything runs in `nix develop`.

## Seed

From `server/`:

```sh
nix develop -c go run ./bench seed --database-url "$DATABASE_URL" --name alloy_bench_seed --storage ../data/bench/storage
```

Recreates `alloy_bench_seed`, applies migrations 0000-0003, inserts deterministic
rows, and generates real MP4/JPEG/WebP media plus `seed.json` and
`sessions.json`. `data/bench/` is git-ignored.

## Run a target

From the repository root, in the dev shell:

```sh
server/bench/run.sh node --duration 10s
server/bench/run.sh go --duration 10s
```

Each run clones `alloy_bench_seed` to `alloy_bench_<target>`, starts that server
on a free port, waits for `/health`, benchmarks every scenario, and writes
`data/bench/results-<target>.json`. Flags: `--only name,name`, `--concurrency 64`,
`--warmup 2s`, `--duration 10s`. The database and server log are kept; the next
run recreates the database. `run.sh node` needs `data/bench/node-baseline/bin/alloy`
and exits 2 if missing. `run.sh go` builds `server/cmd/alloy` in a temp directory.

## Compare

```sh
(cd server && go run ./bench compare ../data/bench/results-node.json ../data/bench/results-go.json)
```

Scenarios that fail the one-request verify pass are reported and skipped with the failing status and body.

## Differential check

```sh
nix develop -c server/bench/diff.sh [--only feed,search] [--dump DIR] [--strict]
```

Sends the same read requests to the legacy Node server and the Go server and
reports every place where the Go answer differs in substance. It builds both
binaries, then takes `/tmp/alloy-bench.lock` itself (an outer
`flock /tmp/alloy-bench.lock` is detected) for about a minute and a half:
`diff-prepare` clones `alloy_bench_seed` to `alloy_diff_seed` and adds fixture
rows (disabled author, uncategorised clips, custom and empty games, two games
with one name, ordering ties, `%`/`_` in titles, a mixed-case username, a
trimmed clip, clips without thumbnail, renditions or bytes, viewing history),
clones that to `alloy_diff_node` and `alloy_diff_go`, starts both servers with
the same `https` public URL, compares, and stops them. The seed is created
first when it is missing.

Each surface in `diff_surfaces.go` pairs a legacy route with its v1 operation.
Listings are walked to exhaustion on each side with that side's own paging
(legacy offsets, v1 cursors) and compared as ordered id lists, page sizes and
per-item fields; runs whose legacy order the database decides (equal sort keys
without a tie-break) compare as sets. Media compares status, `Content-Type`,
`Content-Length`, `Content-Range`, `ETag`, `Cache-Control`, `Last-Modified`,
`Accept-Ranges`, `Content-Disposition`, CORS headers and a hash of the body,
for full, ranged, conditional and `HEAD` requests. Wire changes the spec makes
on purpose (envelopes, error bodies, asset URL prefix, cookie paths) are
mapped away; differences the spec states but a mapping cannot express, and
differences judged intentional without spec text, are rules in
`knownDifferences`. The report prints requests per surface, then
spec-stated, judged-intentional and unexplained groups with the request on
both sides and both answers; `data/bench/diff-report.json` has the same.

Exit status: 0 when every difference is explained, 1 when some are not
(`--strict` also fails on judged-intentional ones), 2 on setup errors.

- `DIFF_GO_REF=HEAD` builds the Go server from a commit, for when the working
  tree does not compile; `DIFF_GO_BIN=path` uses a prebuilt binary.
- `DIFF_MUTATE_GO_SQL='update clip set view_count = 0 where ...'` runs SQL on
  the Go copy only, to check that the checker notices a planted difference.
- `--dump DIR` writes every exchange (request, status, headers, body or body
  hash) to `DIR`.
