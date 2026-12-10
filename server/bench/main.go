// Command bench seeds a benchmark database and drives the legacy Node server
// or the Go server with the same workload, then compares the results.
package main

import (
	"context"
	"crypto/sha256"
	"encoding/base64"
	"encoding/hex"
	"fmt"
	"math/rand"
	"os"
	"path/filepath"
	"runtime"
	"strings"
)

const usage = `usage:
  go run ./bench seed --database-url <admin URL> --name alloy_bench_seed --storage <dir>
  go run ./bench run --target node|go --base-url <url> --pid <pid> --storage <dir> --out <file> [--duration 10s] [--warmup 2s] [--concurrency 64] [--only name,name]
  go run ./bench compare node.json go.json
  go run ./bench diff-prepare --database-url <admin URL> --storage <dir> [--template alloy_bench_seed] [--name alloy_diff_seed]
  go run ./bench diff --node-url <url> --go-url <url> --storage <dir> [--out report.json] [--only surface,surface] [--dump dir] [--strict]`

func main() {
	if len(os.Args) < 2 {
		fmt.Fprintln(os.Stderr, usage)
		os.Exit(2)
	}
	ctx := context.Background()
	var err error
	switch os.Args[1] {
	case "seed":
		err = runSeed(ctx, os.Args[2:])
	case "run":
		err = runBench(ctx, os.Args[2:])
	case "compare":
		err = runCompare(os.Args[2:])
	case "diff-prepare":
		err = runDiffPrepare(ctx, os.Args[2:])
	case "diff":
		err = runDiff(ctx, os.Args[2:])
	case "help", "-h", "--help":
		fmt.Println(usage)
		return
	default:
		fmt.Fprintf(os.Stderr, "unknown subcommand %q\n\n%s\n", os.Args[1], usage)
		os.Exit(2)
	}
	if err != nil {
		fmt.Fprintln(os.Stderr, "bench:", err)
		os.Exit(1)
	}
}

// migrationsDir locates server/migrations whether the command runs from the
// server directory or from the repository root.
func migrationsDir() (string, error) {
	_, file, _, ok := runtime.Caller(0)
	if !ok {
		return "", fmt.Errorf("cannot locate bench source")
	}
	dir := filepath.Join(filepath.Dir(file), "..", "migrations")
	if _, err := os.Stat(filepath.Join(dir, "meta", "_journal.json")); err == nil {
		return dir, nil
	}
	if _, err := os.Stat(filepath.Join("server", "migrations", "meta", "_journal.json")); err == nil {
		return filepath.Join("server", "migrations"), nil
	}
	return "", fmt.Errorf("cannot find migrations/meta/_journal.json")
}

// hashToken mirrors auth.HashToken: unpadded base64url SHA-256.
func hashToken(token string) string {
	sum := sha256.Sum256([]byte(token))
	return base64.RawURLEncoding.EncodeToString(sum[:])
}

func randomUUID(r *rand.Rand) string {
	var b [16]byte
	_, _ = r.Read(b[:])
	b[6] = (b[6] & 0x0f) | 0x40
	b[8] = (b[8] & 0x3f) | 0x80
	h := hex.EncodeToString(b[:])
	return h[0:8] + "-" + h[8:12] + "-" + h[12:16] + "-" + h[16:20] + "-" + h[20:32]
}

func clipAssetDir(id string) string {
	hexID := strings.ReplaceAll(id, "-", "")
	return hexID[:2] + "/" + hexID[2:4] + "/" + id
}

func clipStamp(id string) string {
	return strings.ReplaceAll(id, "-", "")[:12]
}
