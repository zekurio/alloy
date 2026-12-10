package clipsapi_test

import (
	"fmt"
	"net/http"
	"runtime"
	"strings"
	"testing"
	"time"

	"github.com/zekurio/alloy/server/internal/clips"
	"github.com/zekurio/alloy/server/internal/httpx/httpxtest"
	"github.com/zekurio/alloy/server/internal/testutil"
)

// streamFrame matches the handler's own frame, not its watcher goroutine's.
const streamFrame = "clipsapi.(*API).streamClipQueueEvents("

// blockedInWrite reports whether a stream handler is blocked writing to its
// connection.
func blockedInWrite() bool {
	buf := make([]byte, 1<<20)
	buf = buf[:runtime.Stack(buf, true)]
	for _, g := range strings.Split(string(buf), "\n\n") {
		if strings.Contains(g, streamFrame) && strings.Contains(g, "waitWrite") {
			return true
		}
	}
	return false
}

// stalledStream opens the event stream on a raw connection with small
// buffers and stops reading after the response head.
func stalledStream(t *testing.T, f *fixture, addr, userID string) {
	t.Helper()
	conn := httpxtest.Dial(t, addr)
	cookie := "Cookie: " + testutil.SessionCookie(t, f.pool, userID).String()
	if status := httpxtest.Request(t, conn, eventsPath, cookie); status != "HTTP/1.1 200 OK" {
		t.Fatalf("status %q", status)
	}
}

// TestStreamStalledReaderIsCutOff: a client that opens the stream and stops
// reading is cut off when a write does not get through within the write
// deadline; the handler returns and its descriptors are released.
func TestStreamStalledReaderIsCutOff(t *testing.T) {
	timeouts := httpxtest.Fast()
	f := newFixtureOpts(t, fixtureOptions{heartbeat: time.Hour, timeouts: &timeouts})
	user := testutil.CreateUser(t, f.pool, testutil.UserOptions{})
	// A snapshot far larger than the socket buffers, so its write blocks.
	for i := range 150 {
		f.clip(clipSeed{Author: user.ID, Status: clips.StatusProcessing,
			Title: fmt.Sprintf("%03d %s", i, strings.Repeat("long title ", 9))})
	}
	addr := httpxtest.Serve(t, f.handler)
	baseFiles := httpxtest.OpenFiles(t)

	start := time.Now()
	stalledStream(t, f, addr, user.ID)
	httpxtest.Eventually(t, timeouts.WriteStall+5*time.Second, "the stream handler to return", func() (bool, string) {
		n := httpxtest.Goroutines(streamFrame)
		return n == 0, fmt.Sprintf("%d streams running", n)
	})
	if elapsed := time.Since(start); elapsed < timeouts.WriteStall {
		t.Errorf("cut off after %s, before the %s deadline", elapsed, timeouts.WriteStall)
	}
	httpxtest.Eventually(t, 5*time.Second, "the server socket to close", func() (bool, string) {
		n := httpxtest.OpenFiles(t)
		return n <= baseFiles+1, fmt.Sprintf("%d open, %d before", n, baseFiles)
	})
}

// TestStreamDroppedSubscriptionEndsBlockedWrite: when the hub drops a
// subscriber that fell behind because its client stopped reading, the
// write it is blocked in ends at once, without waiting for the deadline.
func TestStreamDroppedSubscriptionEndsBlockedWrite(t *testing.T) {
	timeouts := httpxtest.Fast()
	timeouts.WriteStall = time.Hour
	f := newFixtureOpts(t, fixtureOptions{heartbeat: time.Hour, timeouts: &timeouts})
	user := testutil.CreateUser(t, f.pool, testutil.UserOptions{})
	addr := httpxtest.Serve(t, f.handler)

	stalledStream(t, f, addr, user.ID)
	httpxtest.Eventually(t, 5*time.Second, "the stream to subscribe", func() (bool, string) {
		return httpxtest.Goroutines(streamFrame) > 0, ""
	})
	// Fill the socket buffers until the handler blocks in a write, a few
	// events at a time so its queue stays short of the drop.
	const clipID = "00000000-0000-0000-0000-000000000000"
	httpxtest.Eventually(t, 5*time.Second, "the stream to block writing", func() (bool, string) {
		for i := range 8 {
			f.hub.PublishProgress(user.ID, clipID, i)
		}
		time.Sleep(time.Millisecond)
		return blockedInWrite(), ""
	})
	// Now overflow its queue: the hub drops it.
	start := time.Now()
	for i := range clips.SubscriberBuffer + 1 {
		f.hub.PublishProgress(user.ID, clipID, i%100)
	}
	httpxtest.Eventually(t, 3*time.Second, "the stream handler to return", func() (bool, string) {
		n := httpxtest.Goroutines(streamFrame)
		return n == 0, fmt.Sprintf("%d streams running", n)
	})
	t.Logf("the dropped stream ended %s after publishing began", time.Since(start).Round(time.Millisecond))
}

// TestStreamConcurrencyCap: a user may hold the configured number of open
// streams; the next is refused with 429 rate_limited and Retry-After, while
// other users are unaffected.
func TestStreamConcurrencyCap(t *testing.T) {
	timeouts := httpxtest.Fast()
	timeouts.WriteStall = time.Hour
	f := newFixtureOpts(t, fixtureOptions{heartbeat: time.Hour, maxStreams: 2, timeouts: &timeouts})
	_, client := f.user(testutil.UserOptions{})
	_, otherClient := f.user(testutil.UserOptions{})

	first := openStream(t, client)
	first.next(t, 2*time.Second)
	second := openStream(t, client)
	second.next(t, 2*time.Second)

	res := client.Get(eventsPath)
	if res.StatusCode != http.StatusTooManyRequests || res.Header.Get("Retry-After") != "30" || res.ErrorCode() != "rate_limited" {
		t.Fatalf("over the cap: %d Retry-After %q %s", res.StatusCode, res.Header.Get("Retry-After"), res.Body)
	}
	other := openStream(t, otherClient)
	other.next(t, 2*time.Second)

	// Closing a stream frees its slot.
	first.cancel()
	httpxtest.Eventually(t, 5*time.Second, "the slot to free", func() (bool, string) {
		n := httpxtest.Goroutines(streamFrame)
		return n == 2, fmt.Sprintf("%d streams open", n)
	})
	third := openStream(t, client)
	third.next(t, 2*time.Second)
}
