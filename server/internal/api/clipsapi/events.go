package clipsapi

import (
	"encoding/json"
	"net/http"
	"time"

	"github.com/zekurio/alloy/server/internal/auth"
	"github.com/zekurio/alloy/server/internal/clips"
)

var heartbeatEvent = []byte("event: heartbeat\ndata: \n\n")

// streamClipQueueEvents is the Server-Sent Events stream of the caller's
// upload queue: a snapshot, then the hub's events as they happen, with a
// heartbeat after every quiet interval.
//
// The stream holds no database connection while it waits: the snapshot and
// each session check borrow one from the pool briefly. It ends on client
// disconnect, server shutdown, a session that is no longer active, a failed
// session check, a write error, or a subscription the hub dropped for
// falling behind. Every case leaves the client to reconnect and take the
// next snapshot as authoritative.
func (a *API) streamClipQueueEvents(w http.ResponseWriter, r *http.Request) error {
	ctx := r.Context()
	viewer := auth.Viewer(ctx)
	userID, sessionID := viewer.User.ID, viewer.Session.ID

	// Subscribe before reading the snapshot, so events that happen while it
	// is read are held and sent after it rather than lost.
	sub := a.hub.Subscribe(userID)
	defer sub.Close()
	snapshot, err := clips.QueueSnapshot(ctx, a.pool, userID)
	if err != nil {
		return err
	}

	header := w.Header()
	header.Set("Content-Type", "text/event-stream")
	header.Set("Cache-Control", "no-cache, no-transform")
	header.Set("X-Accel-Buffering", "no")
	header.Set("Content-Encoding", "identity")
	w.WriteHeader(http.StatusOK)
	if r.Method == http.MethodHead {
		return nil
	}
	stream := &sseWriter{w: w, rc: http.NewResponseController(w)}
	if err := stream.event("snapshot", snapshot); err != nil {
		return nil
	}
	snapshot = nil

	timer := time.NewTimer(a.heartbeat)
	defer timer.Stop()
	// The stream authenticates only when it opens. Look the session up again
	// once per interval, busy or idle, so a revoked or expired session stops
	// receiving events; the reconnect then gets a 401.
	checkedAt := time.Now()
	for {
		select {
		case <-ctx.Done():
			return nil
		case <-a.shutdown:
			return nil
		case event, ok := <-sub.Events():
			if !ok {
				return nil
			}
			if err := stream.event(event.Name(), event); err != nil {
				return nil
			}
			timer.Reset(a.heartbeat)
		case <-timer.C:
			if err := stream.write(heartbeatEvent); err != nil {
				return nil
			}
			timer.Reset(a.heartbeat)
		}
		if time.Since(checkedAt) < a.heartbeat {
			continue
		}
		checkedAt = time.Now()
		active, err := a.sessions.IsActive(ctx, sessionID)
		if err != nil {
			// Ending is safe: the reconnect authenticates from scratch.
			if ctx.Err() == nil {
				a.log.WarnContext(ctx, "event stream session check failed", "err", err)
			}
			return nil
		}
		if !active {
			return nil
		}
	}
}

// sseWriter frames and flushes events. Each message is one event line and
// one data line; JSON never contains a raw newline.
type sseWriter struct {
	w  http.ResponseWriter
	rc *http.ResponseController
}

func (s *sseWriter) event(name string, payload any) error {
	data, err := json.Marshal(payload)
	if err != nil {
		return err
	}
	buf := make([]byte, 0, len("event: \ndata: \n\n")+len(name)+len(data))
	buf = append(buf, "event: "...)
	buf = append(buf, name...)
	buf = append(buf, "\ndata: "...)
	buf = append(buf, data...)
	buf = append(buf, "\n\n"...)
	return s.write(buf)
}

func (s *sseWriter) write(b []byte) error {
	if _, err := s.w.Write(b); err != nil {
		return err
	}
	return s.rc.Flush()
}
