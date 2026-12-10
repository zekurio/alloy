#!/usr/bin/env bash
# Differential check: start the legacy Node server and the Go server on
# identical copies of the seeded database (plus the diff fixture rows), send
# both the same read requests, and report every difference the mappings in
# server/bench/diff*.go do not explain. Exits 1 when there are unexplained
# differences, 2 on setup errors.
#
# Run it from the repository root inside the dev shell:
#
#   nix develop -c server/bench/diff.sh [--only surface,surface] [--dump DIR] [--strict]
#
# It builds first and then takes /tmp/alloy-bench.lock itself for the part
# that touches the database and runs servers (about a minute and a half).
# Wrapping it in `flock /tmp/alloy-bench.lock` works too: an outer flock
# parent is detected and the inner lock skipped. DIFF_GO_REF=HEAD builds the
# Go server from a commit instead of the working tree; DIFF_GO_BIN uses a
# prebuilt binary.
set -euo pipefail

root="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
bench_dir="$root/data/bench"
storage="${BENCH_STORAGE:-$bench_dir/storage}"
report="${DIFF_REPORT:-$bench_dir/diff-report.json}"
node_cmd="$root/data/bench/node-baseline/bin/alloy"

if [[ -z "${DATABASE_URL:-}" ]]; then
  echo "DATABASE_URL is not set; run inside 'nix develop'" >&2
  exit 2
fi
if [[ ! -x "$node_cmd" ]]; then
  echo "missing $node_cmd (the production Node baseline is built separately)" >&2
  exit 2
fi
mkdir -p "$bench_dir"

case "$DATABASE_URL" in
  *\?*) db_base="${DATABASE_URL%%\?*}"; db_query="?${DATABASE_URL#*\?}" ;;
  *) db_base="$DATABASE_URL"; db_query="" ;;
esac
db_prefix="${db_base%/*}"
if [[ "$db_prefix" == "$db_base" ]]; then
  echo "DATABASE_URL has no database name: $DATABASE_URL" >&2
  exit 2
fi

build_dir="$(mktemp -d "${TMPDIR:-/tmp}/alloy-diff.XXXXXX")"
pids=()
cleanup() {
  for pid in "${pids[@]}"; do
    kill -TERM "$pid" 2>/dev/null || true
  done
  for pid in "${pids[@]}"; do
    wait "$pid" 2>/dev/null || true
  done
  rm -rf "$build_dir"
}
trap cleanup EXIT INT TERM

# The Go server under test is, in order of preference: a prebuilt binary
# (DIFF_GO_BIN), the server tree of a git ref (DIFF_GO_REF, e.g. HEAD, for
# when other agents' half-written packages break the working tree), or the
# working tree. The checker itself always builds from the working tree.
( cd "$root/server" && go build -o "$build_dir/bench" ./bench )
if [[ -n "${DIFF_GO_BIN:-}" ]]; then
  cp "$DIFF_GO_BIN" "$build_dir/alloy"
elif [[ -n "${DIFF_GO_REF:-}" ]]; then
  mkdir -p "$build_dir/src"
  git -C "$root" archive "$DIFF_GO_REF" server | tar -x -C "$build_dir/src"
  ( cd "$build_dir/src/server" && go build -o "$build_dir/alloy" ./cmd/alloy )
  echo "go server built from $DIFF_GO_REF ($(git -C "$root" rev-parse --short "$DIFF_GO_REF"))"
else
  ( cd "$root/server" && go build -o "$build_dir/alloy" ./cmd/alloy )
fi

lock=/tmp/alloy-bench.lock
if [[ -z "${DIFF_NO_LOCK:-}" && "$(ps -o comm= -p "$PPID" 2>/dev/null)" != "flock" ]]; then
  exec 9>"$lock"
  if ! flock -n 9; then
    echo "waiting for $lock (another benchmark is running)"
    flock 9
  fi
fi

# The seed is shared with run.sh; create it only when it is missing.
if [[ ! -f "$storage/seed.json" ]] ||
  [[ "$(psql "$DATABASE_URL" -Atc "select 1 from pg_database where datname = 'alloy_bench_seed'")" != 1 ]]; then
  echo "no benchmark seed; seeding alloy_bench_seed and $storage"
  "$build_dir/bench" seed --database-url "$DATABASE_URL" --name alloy_bench_seed --storage "$storage"
fi

"$build_dir/bench" diff-prepare --database-url "$DATABASE_URL" --template alloy_bench_seed \
  --name alloy_diff_seed --storage "$storage"
for target in node go; do
  db="alloy_diff_$target"
  psql "$DATABASE_URL" -v ON_ERROR_STOP=1 -q -c "drop database if exists \"$db\" with (force);" >/dev/null
  createdb --maintenance-db="$DATABASE_URL" -T alloy_diff_seed "$db"
done
# Self-test hook: plant a difference in the Go copy only and check that the
# report catches it, e.g.
#   DIFF_MUTATE_GO_SQL="update clip set view_count = view_count + 1 where ..."
if [[ -n "${DIFF_MUTATE_GO_SQL:-}" ]]; then
  echo "mutating alloy_diff_go: $DIFF_MUTATE_GO_SQL"
  psql "${db_prefix}/alloy_diff_go${db_query}" -v ON_ERROR_STOP=1 -q -c "$DIFF_MUTATE_GO_SQL"
fi

find_port() {
  local port
  for _ in $(seq 1 100); do
    port=$((20000 + RANDOM % 25000))
    if ! (exec 3<>"/dev/tcp/127.0.0.1/$port") 2>/dev/null; then
      echo "$port"
      return 0
    fi
  done
  return 1
}

# Both servers get the same https public URL: the Node production build
# refuses an http loopback one, and identical values keep cookies (Secure),
# absolute URLs and origin checks comparable. They still listen on plain
# http on 127.0.0.1.
public_url="https://alloy-diff.local"

start() {
  local target="$1" cmd="$2" port="$3"
  env -u ALLOY_SETUP_TOKEN \
    "DATABASE_URL=${db_prefix}/alloy_diff_${target}${db_query}" \
    "PORT=$port" \
    "PUBLIC_SERVER_URL=$public_url" \
    "ALLOY_STORAGE_FS_CLIPS_PATH=$storage/clips" \
    "ALLOY_STORAGE_FS_THUMBNAILS_PATH=$storage/thumbnails" \
    "ALLOY_STORAGE_FS_ASSETS_PATH=$storage/assets" \
    "ALLOY_STEAMGRIDDB_API_KEY=bench" \
    "HTTPS_PROXY=http://127.0.0.1:9" \
    "HTTP_PROXY=http://127.0.0.1:9" \
    "NO_PROXY=localhost,127.0.0.1" \
    "NODE_USE_ENV_PROXY=1" \
    "ALLOY_REQUIRE_AUTH_TO_BROWSE=false" \
    "LOG_FORMAT=json" \
    "$cmd" >"$bench_dir/diff-server-$target.log" 2>&1 &
  pids+=("$!")
}

wait_healthy() {
  local target="$1" port="$2" pid="$3"
  for _ in $(seq 1 200); do
    if ! kill -0 "$pid" 2>/dev/null; then
      break
    fi
    if curl -fsS --max-time 1 "http://127.0.0.1:$port/health" >/dev/null 2>&1; then
      return 0
    fi
    sleep 0.1
  done
  echo "$target server did not become healthy; last log lines:" >&2
  tail -n 60 "$bench_dir/diff-server-$target.log" >&2 || true
  exit 2
}

node_port="$(find_port)"
go_port="$(find_port)"
while [[ "$go_port" == "$node_port" ]]; do go_port="$(find_port)"; done
start node "$node_cmd" "$node_port"
start go "$build_dir/alloy" "$go_port"
wait_healthy node "$node_port" "${pids[0]}"
wait_healthy go "$go_port" "${pids[1]}"
echo "node on :$node_port, go on :$go_port"

set +e
"$build_dir/bench" diff \
  --node-url "http://127.0.0.1:$node_port" \
  --go-url "http://127.0.0.1:$go_port" \
  --storage "$storage" \
  --out "$report" \
  "$@"
status=$?
set -e
exit "$status"
