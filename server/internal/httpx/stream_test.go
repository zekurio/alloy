package httpx

import (
	"errors"
	"net/http"
	"net/http/httptest"
	"testing"
	"time"
)

type recordedDeadlines struct{ write time.Time }

func (*recordedDeadlines) SetReadDeadline(time.Time) error { return nil }

func (d *recordedDeadlines) SetWriteDeadline(t time.Time) error {
	d.write = t
	return nil
}

// stopDuringWrite calls stop once the bytes are written and before Write
// returns: the moment a Stop from another goroutine finds the stream still
// marked as writing although nothing is blocked any more.
type stopDuringWrite struct {
	*httptest.ResponseRecorder
	stop func()
	err  error
}

func (w *stopDuringWrite) Write(p []byte) (int, error) {
	n, _ := w.ResponseRecorder.Write(p)
	w.stop()
	return n, w.err
}

func TestStreamStopAtTheEndOfAWrite(t *testing.T) {
	failed := errors.New("write failed")
	for name, writeErr := range map[string]error{"write completed": nil, "write failed": failed} {
		t.Run(name, func(t *testing.T) {
			conn := &recordedDeadlines{}
			w := &stopDuringWrite{ResponseRecorder: httptest.NewRecorder(), err: writeErr}
			s := &Stream{w: w, rc: http.NewResponseController(w), conn: conn, stall: time.Minute}
			w.stop = s.Stop

			if err := s.WriteFlush([]byte("x")); !errors.Is(err, writeErr) {
				t.Fatalf("WriteFlush = %v, want %v", err, writeErr)
			}
			// net/http still writes the chunk that ends the response. After
			// a write that went through, the past deadline Stop set would
			// fail that chunk and cut the response short.
			if live := conn.write.After(time.Now()); live != (writeErr == nil) {
				t.Fatalf("write deadline %v after the write; live = %v", conn.write, live)
			}
			if _, err := s.Write([]byte("y")); !errors.Is(err, ErrStreamStopped) {
				t.Fatalf("Write after Stop = %v, want ErrStreamStopped", err)
			}
		})
	}
}
