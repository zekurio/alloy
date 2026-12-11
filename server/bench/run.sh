#!/usr/bin/env bash
# Run one benchmark target end to end: clone the seeded template database,
# start the server, drive it, and stop it again.
set -euo pipefail

usage() {
  echo "usage: $0 <node|go> [extra args for 'go run ./bench run']" >&2
  exit 2
}

target="${1:-}"
[[ "$target" == "node" || "$target" == "go" ]] || usage
shift || true

root="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
bench_dir="$root/data/bench"
storage="${BENCH_STORAGE:-$bench_dir/storage}"
results="${BENCH_RESULTS:-$bench_dir/results-$target.json}"
log="$bench_dir/server-$target.log"
db="alloy_bench_$target"

if [[ -z "${DATABASE_URL:-}" ]]; then
  echo "DATABASE_URL is not set; run inside 'nix develop'" >&2
  exit 2
fi
if [[ ! -f "$storage/seed.json" ]]; then
  echo "missing seeded storage at $storage" >&2
  echo "run: nix develop -c bash -c 'cd server && go run ./bench seed --database-url \"\$DATABASE_URL\" --name alloy_bench_seed --storage ../data/bench/storage'" >&2
  exit 2
fi
mkdir -p "$bench_dir"

# Swap the database name in the admin URL but keep its query string, which in
# the dev shell carries the checkout-local Postgres socket path.
case "$DATABASE_URL" in
  *\?*) db_base="${DATABASE_URL%%\?*}"; db_query="?${DATABASE_URL#*\?}" ;;
  *) db_base="$DATABASE_URL"; db_query="" ;;
esac
db_prefix="${db_base%/*}"
if [[ "$db_prefix" == "$db_base" ]]; then
  echo "DATABASE_URL has no database name: $DATABASE_URL" >&2
  exit 2
fi
target_url="${db_prefix}/${db}${db_query}"

echo "fresh database $db from alloy_bench_seed"
psql "$DATABASE_URL" -v ON_ERROR_STOP=1 -q -c "drop database if exists \"$db\" with (force);" >/dev/null
if ! createdb --maintenance-db="$DATABASE_URL" -T alloy_bench_seed "$db"; then
  echo "could not clone alloy_bench_seed; run the seed command from server/bench/README.md first" >&2
  exit 2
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
port="$(find_port)"
[[ -n "$port" ]] || { echo "could not find a free port" >&2; exit 2; }

# The packaged Node baseline sets NODE_ENV=production, which refuses an http
# loopback PUBLIC_SERVER_URL. It still listens on http://127.0.0.1:$port; the
# public URL only feeds cookies, origins and setup checks.
if [[ "$target" == node ]]; then
  public_url="https://bench.local:$port"
else
  public_url="http://localhost:$port"
fi

env_args=(
  "DATABASE_URL=$target_url"
  "PORT=$port"
  "PUBLIC_SERVER_URL=$public_url"
  "ALLOY_STORAGE_FS_CLIPS_PATH=$storage/clips"
  "ALLOY_STORAGE_FS_THUMBNAILS_PATH=$storage/thumbnails"
  "ALLOY_STORAGE_FS_ASSETS_PATH=$storage/assets"
  "ALLOY_STEAMGRIDDB_API_KEY=bench"
  # Search asks SteamGridDB for games. Send that call to a closed local port
  # so it fails at once on both servers: the benchmark then measures the
  # server, not a round trip to a real service that answers 401.
  "HTTPS_PROXY=http://127.0.0.1:9"
  "HTTP_PROXY=http://127.0.0.1:9"
  "NO_PROXY=localhost,127.0.0.1"
  "NODE_USE_ENV_PROXY=1"
  "ALLOY_REQUIRE_AUTH_TO_BROWSE=false"
  "LOG_FORMAT=json"
)

build_dir=""
shell_pid=""
server_pid=""
cleanup() {
  for pid in "${server_pid:-}" "${shell_pid:-}"; do
    [[ -n "$pid" ]] || continue
    if kill -0 "$pid" 2>/dev/null; then
      kill -TERM "$pid" 2>/dev/null || true
    fi
  done
  if [[ -n "$shell_pid" ]]; then
    wait "$shell_pid" 2>/dev/null || true
  fi
  if [[ -n "$build_dir" ]]; then
    rm -rf "$build_dir"
  fi
}
trap cleanup EXIT INT TERM

if [[ "$target" == node ]]; then
  server_cmd="$root/data/bench/node-baseline/bin/alloy"
  if [[ ! -x "$server_cmd" ]]; then
    echo "missing $server_cmd" >&2
    echo "the production Node baseline is built separately; cannot run node target" >&2
    exit 2
  fi
else
  build_dir="$(mktemp -d "${TMPDIR:-/tmp}/alloy-bench.XXXXXX")"
  ( cd "$root/server" && go build -o "$build_dir/alloy" ./cmd/alloy )
  server_cmd="$build_dir/alloy"
fi

echo "starting $target server on port $port (log: $log)"
env -u ALLOY_SETUP_TOKEN "${env_args[@]}" "$server_cmd" >"$log" 2>&1 &
shell_pid=$!
server_pid=$shell_pid

ready=0
for _ in $(seq 1 150); do
  if ! kill -0 "$shell_pid" 2>/dev/null; then
    break
  fi
  if [[ "$target" == node && "$server_pid" == "$shell_pid" ]]; then
    child="$(pgrep -P "$shell_pid" | head -n1 || true)"
    if [[ -n "$child" ]]; then
      server_pid="$child"
    fi
  fi
  if curl -fsS --max-time 1 "http://127.0.0.1:$port/health" >/dev/null 2>&1; then
    ready=1
    break
  fi
  sleep 0.1
done
if [[ "$ready" -ne 1 ]]; then
  echo "server did not become healthy; last log lines:" >&2
  tail -n 80 "$log" >&2 || true
  exit 1
fi

set +e
( cd "$root/server" && go run ./bench run \
  --target "$target" \
  --base-url "http://127.0.0.1:$port" \
  --pid "$server_pid" \
  --storage "$storage" \
  --out "$results" \
  "$@" )
status=$?
set -e

cleanup
trap - EXIT INT TERM
exit "$status"
