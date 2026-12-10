package meapi_test

import (
	"bytes"
	"fmt"
	"log/slog"
	"net/http"
	"strings"
	"testing"
	"time"

	"github.com/zekurio/alloy/server/internal/api/meapi"
	"github.com/zekurio/alloy/server/internal/httpx"
	"github.com/zekurio/alloy/server/internal/httpx/httpxtest"
	"github.com/zekurio/alloy/server/internal/storage"
	"github.com/zekurio/alloy/server/internal/testutil"
)

const archivePath = "/api/v1/me/clips/archive"

// archiveServer serves the fixture's routes over small socket buffers with
// the given deadlines, and returns its address and the cookie header of a
// user who owns one clip with a large source file.
func archiveServer(t *testing.T, timeouts httpx.Timeouts) (*fixture, string, string) {
	t.Helper()
	f := newFixture(t, nil)
	user, _ := f.user(testutil.UserOptions{})
	id := f.insertClip(user.ID, "big", "", "", 0, time.Now().Add(-time.Minute))
	key := storage.ClipAssetDir(id) + "/source.mp4"
	if _, err := f.storage.Clips.Put(key, bytes.NewReader(bytes.Repeat([]byte("archive!"), 1<<20))); err != nil {
		t.Fatal(err)
	}
	f.exec(`update clip set source_key = $2, source_content_type = 'video/mp4' where id = $1`, id, key)
	handler := httpx.ObserveWithTimeouts(slog.New(slog.DiscardHandler), timeouts, f.sessions.Attach(f.router))
	addr := httpxtest.Serve(t, handler)
	return f, addr, "Cookie: " + testutil.SessionCookie(t, f.pool, user.ID).String()
}

// TestArchiveStalledReaderIsCutOff: a client that starts the archive and
// stops reading is cut off once the write deadline passes; the handler
// returns, closing the source file it was streaming.
func TestArchiveStalledReaderIsCutOff(t *testing.T) {
	timeouts := httpxtest.Fast()
	_, addr, cookie := archiveServer(t, timeouts)
	const handlerFrame = "accounts.(*Service).WriteClipsArchive"
	baseFiles := httpxtest.OpenFiles(t)

	conn := httpxtest.Dial(t, addr)
	start := time.Now()
	if status := httpxtest.Request(t, conn, archivePath, cookie); status != "HTTP/1.1 200 OK" {
		t.Fatalf("status %q", status)
	}
	httpxtest.Eventually(t, timeouts.WriteStall+5*time.Second, "the archive handler to return", func() (bool, string) {
		n := httpxtest.Goroutines(handlerFrame)
		return n == 0, fmt.Sprintf("%d handlers running", n)
	})
	if elapsed := time.Since(start); elapsed < timeouts.WriteStall {
		t.Errorf("cut off after %s, before the %s deadline", elapsed, timeouts.WriteStall)
	}
	httpxtest.Eventually(t, 5*time.Second, "the source file and server socket to close", func() (bool, string) {
		n := httpxtest.OpenFiles(t)
		return n <= baseFiles+1, fmt.Sprintf("%d open, %d before", n, baseFiles)
	})
}

// TestArchiveConcurrencyCap: one user may run MaxArchiveDownloadsPerUser
// archives at once; the next is refused with 429 and Retry-After until one
// ends.
func TestArchiveConcurrencyCap(t *testing.T) {
	timeouts := httpxtest.Fast()
	timeouts.WriteStall = time.Hour // the open downloads hold their slots
	_, addr, cookie := archiveServer(t, timeouts)

	var conns []interface{ Close() error }
	for range meapi.MaxArchiveDownloadsPerUser {
		conn := httpxtest.Dial(t, addr)
		if status := httpxtest.Request(t, conn, archivePath, cookie); status != "HTTP/1.1 200 OK" {
			t.Fatalf("status %q", status)
		}
		conns = append(conns, conn)
	}

	get := func() *http.Response {
		req, _ := http.NewRequest("GET", "http://"+addr+archivePath, nil)
		req.Header.Set("Cookie", strings.TrimPrefix(cookie, "Cookie: "))
		res, err := http.DefaultClient.Do(req)
		if err != nil {
			t.Fatal(err)
		}
		return res
	}
	res := get()
	var body bytes.Buffer
	body.ReadFrom(res.Body) //nolint:errcheck
	res.Body.Close()
	if res.StatusCode != http.StatusTooManyRequests || res.Header.Get("Retry-After") != "60" ||
		!strings.Contains(body.String(), `"code":"rate_limited"`) {
		t.Fatalf("over the cap: %d Retry-After %q %s", res.StatusCode, res.Header.Get("Retry-After"), body.String())
	}

	// A client that hangs up frees its slot.
	conns[0].Close()
	httpxtest.Eventually(t, 5*time.Second, "a slot to free", func() (bool, string) {
		res := get()
		res.Body.Close()
		return res.StatusCode == http.StatusOK, res.Status
	})
}
