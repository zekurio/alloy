package clipsapi_test

import (
	"bufio"
	"context"
	"encoding/json"
	"fmt"
	"io"
	"net"
	"net/http"
	"runtime"
	"strings"
	"testing"
	"time"

	"github.com/zekurio/alloy/server/internal/clips"
	"github.com/zekurio/alloy/server/internal/spectest"
	"github.com/zekurio/alloy/server/internal/testutil"
)

const eventsPath = "/api/v1/me/clip-queue/events"

type sseEvent struct {
	name, data string
	raw        string
}

// stream is an open event stream read by a background goroutine.
type stream struct {
	res    *http.Response
	events chan sseEvent
	done   chan error
	cancel context.CancelFunc
}

func openStream(t *testing.T, client *testutil.Client) *stream {
	t.Helper()
	ctx, cancel := context.WithCancel(context.Background())
	t.Cleanup(cancel)
	req, err := http.NewRequestWithContext(ctx, http.MethodGet, client.BaseURL+eventsPath, nil)
	if err != nil {
		t.Fatal(err)
	}
	res, err := client.HTTP.Do(req)
	if err != nil {
		t.Fatal(err)
	}
	s := &stream{res: res, events: make(chan sseEvent, 16), done: make(chan error, 1), cancel: cancel}
	go func() {
		defer res.Body.Close()
		r := bufio.NewReader(res.Body)
		var ev sseEvent
		for {
			line, err := r.ReadString('\n')
			if err != nil {
				s.done <- err
				return
			}
			ev.raw += line
			switch {
			case line == "\n":
				s.events <- ev
				ev = sseEvent{}
			case strings.HasPrefix(line, "event: "):
				ev.name = strings.TrimSuffix(strings.TrimPrefix(line, "event: "), "\n")
			case strings.HasPrefix(line, "data:"):
				ev.data = strings.TrimSpace(strings.TrimPrefix(line, "data:"))
			default:
				s.done <- fmt.Errorf("unexpected line %q", line)
				return
			}
		}
	}()
	return s
}

func (s *stream) next(t *testing.T, within time.Duration) sseEvent {
	t.Helper()
	select {
	case ev := <-s.events:
		return ev
	case err := <-s.done:
		t.Fatalf("stream ended: %v", err)
	case <-time.After(within):
		t.Fatal("no event in time")
	}
	return sseEvent{}
}

func (s *stream) expectEnd(t *testing.T, within time.Duration) {
	t.Helper()
	for {
		select {
		case <-s.events:
		case err := <-s.done:
			if err != io.EOF {
				t.Fatalf("stream ended with %v, want EOF", err)
			}
			return
		case <-time.After(within):
			t.Fatal("stream did not end")
		}
	}
}

func TestStreamClipQueueEvents(t *testing.T) {
	const heartbeat = 300 * time.Millisecond
	f := newFixtureWith(t, heartbeat)
	user, client := f.user(testutil.UserOptions{})
	active := f.clip(clipSeed{Author: user.ID, Status: clips.StatusProcessing, Title: "active"})
	recent := f.clip(clipSeed{Author: user.ID, Title: "recent"})
	f.clip(clipSeed{Author: user.ID, Title: "dismissed", Dismissed: true})

	s := openStream(t, client)
	if s.res.StatusCode != 200 {
		t.Fatalf("status %d", s.res.StatusCode)
	}
	for name, want := range map[string]string{
		"Content-Type":      "text/event-stream",
		"Cache-Control":     "no-cache, no-transform",
		"X-Accel-Buffering": "no",
		"Content-Encoding":  "identity",
	} {
		if got := s.res.Header.Get(name); got != want {
			t.Errorf("%s = %q, want %q", name, got, want)
		}
	}

	snapshot := s.next(t, 2*time.Second)
	if snapshot.name != "snapshot" {
		t.Fatalf("first event %q", snapshot.name)
	}
	spectest.Check(t, &testutil.Response{Response: s.res, Body: []byte(snapshot.raw)}, "streamClipQueueEvents")
	var rows []clips.QueueClip
	if err := json.Unmarshal([]byte(snapshot.data), &rows); err != nil {
		t.Fatalf("snapshot data %q: %v", snapshot.data, err)
	}
	if len(rows) != 2 || rows[0].ID != active || rows[1].ID != recent {
		t.Fatalf("snapshot = %+v", rows)
	}

	f.hub.PublishUpsert(context.Background(), user.ID, recent)
	upsert := s.next(t, 2*time.Second)
	var up struct {
		Type string          `json:"type"`
		Clip clips.QueueClip `json:"clip"`
	}
	if err := json.Unmarshal([]byte(upsert.data), &up); err != nil || upsert.name != "upsert" ||
		up.Type != "upsert" || up.Clip.ID != recent || up.Clip.Title != "recent" {
		t.Fatalf("upsert event %+v (%v)", upsert, err)
	}

	f.hub.PublishProgress(user.ID, active, 42)
	progress := s.next(t, 2*time.Second)
	if progress.name != "progress" ||
		progress.data != fmt.Sprintf(`{"type":"progress","id":%q,"encodeProgress":42}`, active) {
		t.Fatalf("progress event %+v", progress)
	}

	f.hub.PublishRemove(user.ID, recent)
	remove := s.next(t, 2*time.Second)
	if remove.name != "remove" || remove.data != fmt.Sprintf(`{"type":"remove","id":%q}`, recent) {
		t.Fatalf("remove event %+v", remove)
	}

	start := time.Now()
	hb := s.next(t, 3*heartbeat)
	if hb.name != "heartbeat" || hb.data != "" || hb.raw != "event: heartbeat\ndata: \n\n" {
		t.Fatalf("heartbeat %+v", hb)
	}
	if waited := time.Since(start); waited < heartbeat/2 {
		t.Fatalf("heartbeat after %v", waited)
	}

	// Revoking the session ends the stream at the next check.
	f.exec(`delete from auth_session where user_id = $1`, user.ID)
	s.expectEnd(t, 4*heartbeat)
}

func TestStreamClipQueueEventsEnds(t *testing.T) {
	f := newFixtureWith(t, time.Hour)
	user, client := f.user(testutil.UserOptions{})
	_, disabledClient := f.user(testutil.UserOptions{Status: "disabled"})

	expectError(t, f.anon().Get(eventsPath), 401, "unauthorized", "streamClipQueueEvents")
	expectError(t, disabledClient.Get(eventsPath), 403, "forbidden", "streamClipQueueEvents")

	// A client that goes away releases its subscription: publishing to the
	// user stops reading the database once nobody listens.
	s := openStream(t, client)
	s.next(t, 2*time.Second)
	clipID := f.clip(clipSeed{Author: user.ID})
	if n := f.statements(func() { f.hub.PublishUpsert(context.Background(), user.ID, clipID) }); n != 1 {
		t.Fatalf("publish with a listener ran %d statements", n)
	}
	s.next(t, 2*time.Second)
	s.cancel()
	deadline := time.Now().Add(2 * time.Second)
	for f.statements(func() { f.hub.PublishUpsert(context.Background(), user.ID, clipID) }) != 0 {
		if time.Now().After(deadline) {
			t.Fatal("subscription still open after the client left")
		}
		time.Sleep(10 * time.Millisecond)
	}

	// Server shutdown ends open streams.
	s = openStream(t, client)
	s.next(t, 2*time.Second)
	close(f.shutdown)
	s.expectEnd(t, 2*time.Second)
}

// TestIdleStreamMemory measures what one idle stream costs the process:
// heap and goroutine stacks, server and (minimal, raw TCP) client together.
func TestIdleStreamMemory(t *testing.T) {
	if testing.Short() {
		t.Skip("memory measurement")
	}
	const streams = 300
	f := newFixtureOpts(t, fixtureOptions{heartbeat: time.Hour, maxStreams: streams + 1})
	user := testutil.CreateUser(t, f.pool, testutil.UserOptions{})
	cookie := testutil.SessionCookie(t, f.pool, user.ID)
	for range 5 {
		f.clip(clipSeed{Author: user.ID, Status: clips.StatusProcessing})
	}
	addr := strings.TrimPrefix(f.client.BaseURL, "http://")
	request := "GET " + eventsPath + " HTTP/1.1\r\nHost: " + addr + "\r\nCookie: " + cookie.String() + "\r\n\r\n"
	open := func() net.Conn {
		conn, err := net.Dial("tcp", addr)
		if err != nil {
			t.Fatal(err)
		}
		if _, err := io.WriteString(conn, request); err != nil {
			t.Fatal(err)
		}
		// Read through the end of the snapshot frame.
		buf := make([]byte, 64<<10)
		var got []byte
		for !strings.Contains(string(got), "event: snapshot\ndata: ") || !strings.HasSuffix(string(got), "\n\n\r\n") && !strings.HasSuffix(string(got), "\n\n") {
			n, err := conn.Read(buf)
			if err != nil {
				t.Fatalf("read snapshot: %v (%q)", err, got)
			}
			got = append(got, buf[:n]...)
		}
		return conn
	}
	open().Close() // warm up pools and lazy initialization

	measure := func() uint64 {
		var m runtime.MemStats
		for range 4 {
			runtime.GC()
		}
		runtime.ReadMemStats(&m)
		t.Logf("heap %d stack %d goroutines %d", m.HeapInuse, m.StackInuse, runtime.NumGoroutine())
		return m.HeapInuse + m.StackInuse
	}
	before := measure()
	conns := make([]net.Conn, streams)
	for i := range conns {
		conns[i] = open()
	}
	after := measure()
	for _, c := range conns {
		c.Close()
	}
	perStream := (int64(after) - int64(before)) / streams
	t.Logf("idle event stream: ~%d bytes each (heap+stack, %d streams)", perStream, streams)
	if perStream > 64<<10 {
		t.Errorf("idle stream costs %d bytes, want under 64 KiB", perStream)
	}
}
