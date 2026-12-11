// Package httpxtest helps test how handlers treat clients that stall: a
// server and a client with small socket buffers, so a client that stops
// reading blocks the server's writes after a few KiB instead of megabytes,
// and counters for the goroutines and descriptors a handler leaves behind.
package httpxtest

import (
	"bufio"
	"net"
	"net/http"
	"net/http/httptest"
	"os"
	"runtime"
	"strings"
	"syscall"
	"testing"
	"time"

	"github.com/zekurio/alloy/server/internal/httpx"
)

// smallBuffer is the socket buffer size asked for; the kernel doubles it
// and enforces a floor, which still leaves tens of KiB in flight at most.
const smallBuffer = 4 << 10

// Serve starts handler on loopback with small send buffers on every
// accepted connection and returns its address.
func Serve(t testing.TB, handler http.Handler) string {
	t.Helper()
	srv := httptest.NewUnstartedServer(handler)
	srv.Listener = smallListener{srv.Listener}
	srv.Start()
	t.Cleanup(srv.Close)
	return srv.Listener.Addr().String()
}

type smallListener struct{ net.Listener }

func (l smallListener) Accept() (net.Conn, error) {
	conn, err := l.Listener.Accept()
	if tcp, ok := conn.(*net.TCPConn); ok {
		tcp.SetWriteBuffer(smallBuffer) //nolint:errcheck // best effort; the test sends enough either way
	}
	return conn, err
}

// Dial opens a raw connection to addr with a small receive buffer, set
// before connecting so the advertised window starts small.
func Dial(t testing.TB, addr string) net.Conn {
	t.Helper()
	dialer := net.Dialer{Control: func(_, _ string, raw syscall.RawConn) error {
		var sockErr error
		err := raw.Control(func(fd uintptr) {
			sockErr = syscall.SetsockoptInt(int(fd), syscall.SOL_SOCKET, syscall.SO_RCVBUF, smallBuffer)
		})
		if err != nil {
			return err
		}
		return sockErr
	}}
	conn, err := dialer.Dial("tcp", addr)
	if err != nil {
		t.Fatalf("dial %s: %v", addr, err)
	}
	t.Cleanup(func() { conn.Close() })
	return conn
}

// Request writes a GET for path with the given extra header lines
// ("Name: value") and reads the response head, then stops reading. It
// returns the status line.
func Request(t testing.TB, conn net.Conn, path string, headers ...string) string {
	t.Helper()
	req := "GET " + path + " HTTP/1.1\r\nHost: test\r\n"
	for _, h := range headers {
		req += h + "\r\n"
	}
	if _, err := conn.Write([]byte(req + "\r\n")); err != nil {
		t.Fatalf("write request: %v", err)
	}
	// Byte by byte, so nothing past the head is consumed from the socket.
	conn.SetReadDeadline(time.Now().Add(10 * time.Second)) //nolint:errcheck
	defer conn.SetReadDeadline(time.Time{})                //nolint:errcheck
	r := bufio.NewReaderSize(oneByteReader{conn}, 16)
	status, err := r.ReadString('\n')
	if err != nil {
		t.Fatalf("read status: %v", err)
	}
	for {
		line, err := r.ReadString('\n')
		if err != nil {
			t.Fatalf("read headers: %v", err)
		}
		if line == "\r\n" {
			return strings.TrimSpace(status)
		}
	}
}

type oneByteReader struct{ c net.Conn }

func (o oneByteReader) Read(p []byte) (int, error) { return o.c.Read(p[:1]) }

// OpenFiles counts the process's open descriptors.
func OpenFiles(t testing.TB) int {
	t.Helper()
	entries, err := os.ReadDir("/proc/self/fd")
	if err != nil {
		t.Skipf("descriptor accounting reads /proc: %v", err)
	}
	return len(entries)
}

// Goroutines counts the goroutines whose stack mentions substr, a function
// name such as "mediaapi.serveRanged" or "net/http.(*conn).serve".
func Goroutines(substr string) int {
	buf := make([]byte, 1<<20)
	for {
		n := runtime.Stack(buf, true)
		if n < len(buf) {
			buf = buf[:n]
			break
		}
		buf = make([]byte, 2*len(buf))
	}
	count := 0
	for _, g := range strings.Split(string(buf), "\n\n") {
		if strings.Contains(g, substr) {
			count++
		}
	}
	return count
}

// Eventually polls cond until it holds or timeout passes.
func Eventually(t testing.TB, timeout time.Duration, what string, cond func() (bool, string)) {
	t.Helper()
	deadline := time.Now().Add(timeout)
	for {
		ok, detail := cond()
		if ok {
			return
		}
		if time.Now().After(deadline) {
			t.Fatalf("timed out after %s waiting for %s: %s", timeout, what, detail)
		}
		time.Sleep(10 * time.Millisecond)
	}
}

// Fast are deadlines short enough for tests to see them fire.
func Fast() httpx.Timeouts {
	return httpx.Timeouts{
		Body:       300 * time.Millisecond,
		BodyStall:  300 * time.Millisecond,
		BodyStep:   1 << 10,
		WriteStall: 300 * time.Millisecond,
		WriteStep:  16 << 10,
		Response:   5 * time.Second,
	}
}
