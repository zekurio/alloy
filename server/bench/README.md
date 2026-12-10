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
