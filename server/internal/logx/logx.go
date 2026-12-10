// Package logx is the server's slog handler. It prints one line per record,
//
//	2026-01-31T12:00:00.000Z INFO  [queue] message key=value
//
// or, with LOG_FORMAT=json, one JSON object per line with ts, level, scope
// and msg first. The "scope" attribute names the subsystem; create scoped
// loggers with logger.With("scope", "queue").
package logx

import (
	"context"
	"encoding/json"
	"fmt"
	"io"
	"log/slog"
	"os"
	"strconv"
	"strings"
	"sync"
	"time"
)

const timeLayout = "2006-01-02T15:04:05.000Z"

// New builds the process logger. INFO goes to stdout, WARN and ERROR to
// stderr.
func New(jsonFormat bool) *slog.Logger {
	return slog.New(&handler{
		json:   jsonFormat,
		out:    os.Stdout,
		errOut: os.Stderr,
		mu:     &sync.Mutex{},
	})
}

// NewWriter builds a logger that writes every level to w, for tests.
func NewWriter(w io.Writer, jsonFormat bool) *slog.Logger {
	return slog.New(&handler{json: jsonFormat, out: w, errOut: w, mu: &sync.Mutex{}})
}

// Discard drops every record.
func Discard() *slog.Logger {
	return slog.New(slog.DiscardHandler)
}

type handler struct {
	json   bool
	out    io.Writer
	errOut io.Writer
	mu     *sync.Mutex
	scope  string
	attrs  []slog.Attr
}

func (h *handler) Enabled(_ context.Context, level slog.Level) bool {
	return level >= slog.LevelInfo
}

func (h *handler) WithAttrs(attrs []slog.Attr) slog.Handler {
	clone := *h
	clone.attrs = append([]slog.Attr{}, h.attrs...)
	for _, attr := range attrs {
		if attr.Key == "scope" {
			clone.scope = attr.Value.String()
			continue
		}
		clone.attrs = append(clone.attrs, attr)
	}
	return &clone
}

// WithGroup is not used by the server; groups are flattened.
func (h *handler) WithGroup(string) slog.Handler { return h }

func levelName(level slog.Level) string {
	switch {
	case level >= slog.LevelError:
		return "ERROR"
	case level >= slog.LevelWarn:
		return "WARN"
	}
	return "INFO"
}

func (h *handler) Handle(_ context.Context, record slog.Record) error {
	scope := h.scope
	attrs := make([]slog.Attr, 0, len(h.attrs)+record.NumAttrs())
	attrs = append(attrs, h.attrs...)
	record.Attrs(func(attr slog.Attr) bool {
		if attr.Key == "scope" {
			scope = attr.Value.String()
		} else {
			attrs = append(attrs, attr)
		}
		return true
	})

	message := record.Message
	// The access log carries its fields as attributes and no message; render
	// it as "GET /path 200 12ms" like every other line a human reads.
	if message == "" && scope == "http" {
		message, attrs = accessLine(attrs)
	}

	timestamp := record.Time
	if timestamp.IsZero() {
		timestamp = time.Now()
	}
	level := levelName(record.Level)

	var line []byte
	if h.json {
		line = jsonLine(timestamp, level, scope, message, attrs)
	} else {
		line = textLine(timestamp, level, scope, message, attrs)
	}

	out := h.out
	if record.Level >= slog.LevelWarn {
		out = h.errOut
	}
	h.mu.Lock()
	defer h.mu.Unlock()
	_, err := out.Write(line)
	return err
}

func accessLine(attrs []slog.Attr) (string, []slog.Attr) {
	var method, path, status, ms string
	rest := attrs[:0:0]
	for _, attr := range attrs {
		switch attr.Key {
		case "method":
			method = attr.Value.String()
		case "path":
			path = attr.Value.String()
		case "status":
			status = attr.Value.String()
		case "ms":
			ms = attr.Value.String()
		default:
			rest = append(rest, attr)
		}
	}
	return method + " " + path + " " + status + " " + ms + "ms", rest
}

func attrText(value slog.Value) string {
	value = value.Resolve()
	switch value.Kind() {
	case slog.KindString:
		return value.String()
	case slog.KindAny:
		if err, ok := value.Any().(error); ok {
			return err.Error()
		}
		return fmt.Sprintf("%+v", value.Any())
	default:
		return value.String()
	}
}

func textLine(timestamp time.Time, level, scope, message string, attrs []slog.Attr) []byte {
	buf := make([]byte, 0, 160)
	buf = timestamp.UTC().AppendFormat(buf, timeLayout)
	buf = append(buf, ' ')
	buf = append(buf, level...)
	for i := len(level); i < 5; i++ {
		buf = append(buf, ' ')
	}
	if scope != "" {
		buf = append(buf, " ["...)
		buf = append(buf, scope...)
		buf = append(buf, ']')
	}
	buf = append(buf, ' ')
	buf = append(buf, message...)
	for _, attr := range attrs {
		text := attrText(attr.Value)
		buf = append(buf, ' ')
		buf = append(buf, attr.Key...)
		buf = append(buf, '=')
		if text == "" || strings.ContainsAny(text, " \t\n=\"") {
			buf = strconv.AppendQuote(buf, text)
		} else {
			buf = append(buf, text...)
		}
	}
	return append(buf, '\n')
}

func jsonLine(timestamp time.Time, level, scope, message string, attrs []slog.Attr) []byte {
	buf := make([]byte, 0, 200)
	buf = append(buf, `{"ts":"`...)
	buf = timestamp.UTC().AppendFormat(buf, timeLayout)
	buf = append(buf, `","level":"`...)
	buf = append(buf, level...)
	buf = append(buf, '"')
	if scope != "" {
		buf = append(buf, `,"scope":`...)
		buf = appendJSONString(buf, scope)
	}
	buf = append(buf, `,"msg":`...)
	buf = appendJSONString(buf, message)
	for _, attr := range attrs {
		switch attr.Key {
		case "ts", "level", "scope", "msg":
			continue
		}
		buf = append(buf, ',')
		buf = appendJSONString(buf, attr.Key)
		buf = append(buf, ':')
		value := attr.Value.Resolve()
		switch value.Kind() {
		case slog.KindInt64:
			buf = strconv.AppendInt(buf, value.Int64(), 10)
		case slog.KindUint64:
			buf = strconv.AppendUint(buf, value.Uint64(), 10)
		case slog.KindBool:
			buf = strconv.AppendBool(buf, value.Bool())
		case slog.KindFloat64:
			buf = strconv.AppendFloat(buf, value.Float64(), 'g', -1, 64)
		default:
			buf = appendJSONString(buf, attrText(value))
		}
	}
	return append(buf, '}', '\n')
}

func appendJSONString(buf []byte, s string) []byte {
	encoded, err := json.Marshal(s)
	if err != nil {
		return append(buf, `""`...)
	}
	return append(buf, encoded...)
}
