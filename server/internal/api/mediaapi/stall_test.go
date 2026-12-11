package mediaapi

import (
	"fmt"
	"log/slog"
	"testing"
	"time"

	"github.com/zekurio/alloy/server/internal/httpx"
	"github.com/zekurio/alloy/server/internal/httpx/httpxtest"
	"github.com/zekurio/alloy/server/internal/testutil"
)

// TestRenditionStalledReaderIsCutOff: a client that requests a large
// rendition, whole or as a range, and stops reading is cut off once the
// write deadline passes; the handler returns and releases the open file.
func TestRenditionStalledReaderIsCutOff(t *testing.T) {
	f := newFixture(t, false)
	c := f.clip(clipRow{})
	f.put(f.storage.Clips, f.rendition(c.ID, "720p", true), pattern(8<<20))

	timeouts := httpxtest.Fast()
	handler := httpx.ObserveWithTimeouts(slog.New(slog.DiscardHandler), timeouts,
		testutil.Sessions(f.pool).Attach(f.router))
	addr := httpxtest.Serve(t, handler)
	path := "/api/v1/clips/" + c.ID + "/media/renditions/720p"

	for _, tc := range []struct {
		name, status string
		headers      []string
	}{
		{"whole", "HTTP/1.1 200 OK", nil},
		{"range", "HTTP/1.1 206 Partial Content", []string{"Range: bytes=1000-"}},
	} {
		t.Run(tc.name, func(t *testing.T) {
			baseHandlers := httpxtest.Goroutines("mediaapi.serveRanged")
			baseFiles := httpxtest.OpenFiles(t)
			conn := httpxtest.Dial(t, addr)
			start := time.Now()
			if status := httpxtest.Request(t, conn, path, tc.headers...); status != tc.status {
				t.Fatalf("status %q, want %q", status, tc.status)
			}
			httpxtest.Eventually(t, timeouts.WriteStall+5*time.Second, "the handler to return", func() (bool, string) {
				n := httpxtest.Goroutines("mediaapi.serveRanged")
				return n <= baseHandlers, fmt.Sprintf("%d handlers running", n)
			})
			if elapsed := time.Since(start); elapsed < timeouts.WriteStall {
				t.Errorf("cut off after %s, before the %s deadline", elapsed, timeouts.WriteStall)
			}
			// Only the client end of the connection stays open.
			httpxtest.Eventually(t, 5*time.Second, "the rendition file and server socket to close", func() (bool, string) {
				n := httpxtest.OpenFiles(t)
				return n <= baseFiles+1, fmt.Sprintf("%d open, %d before", n, baseFiles)
			})
		})
	}
}
