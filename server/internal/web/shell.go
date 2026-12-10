package web

import (
	"bytes"
	"crypto/rand"
	"encoding/base64"
	"strings"
	"sync"
)

// Markers the web build leaves in index.html for the server.
const (
	nonceMarker     = "__ALLOY_CSP_NONCE__"
	headOpenMarker  = "<!-- alloy:head -->"
	headCloseMarker = "<!-- /alloy:head -->"
	bootstrapMarker = "<!-- alloy:bootstrap -->"
)

type slot uint8

const (
	slotText slot = iota
	slotNonce
	slotHead
	slotBootstrap
)

type segment struct {
	slot slot
	text string // for slotText
}

// shellTemplate is index.html split once at startup at its injection points,
// so a request is a handful of writes instead of string replacement over the
// whole document. There are two splits because a clip head replaces the
// default metadata region, which removes whatever markers sat inside it.
type shellTemplate struct {
	plain    []segment
	withHead []segment
	size     int // bytes of literal text, to presize the response buffer
}

// compileShell reproduces, as a split, the legacy per-request steps: replace
// every nonce marker; then, with a clip head, replace the first
// head-open...head-close region (markers included, shortest match); then
// replace the first bootstrap marker of the result. Neither the nonce nor the
// escaped clip head can contain a marker, so applying the steps to the
// template ahead of time gives the same document.
func compileShell(html string) shellTemplate {
	t := shellTemplate{size: len(html)}
	t.plain = splitNonce(splitFirst([]segment{{text: html}}, bootstrapMarker, slotBootstrap))

	withHead := []segment{{text: html}}
	if start := strings.Index(html, headOpenMarker); start >= 0 {
		after := start + len(headOpenMarker)
		if end := strings.Index(html[after:], headCloseMarker); end >= 0 {
			end += after + len(headCloseMarker)
			withHead = []segment{{text: html[:start]}, {slot: slotHead}, {text: html[end:]}}
		}
	}
	t.withHead = splitNonce(splitFirst(withHead, bootstrapMarker, slotBootstrap))
	return t
}

// splitFirst replaces the first occurrence of marker in the text segments
// with s.
func splitFirst(segs []segment, marker string, s slot) []segment {
	for i, seg := range segs {
		if seg.slot != slotText {
			continue
		}
		at := strings.Index(seg.text, marker)
		if at < 0 {
			continue
		}
		out := append([]segment{}, segs[:i]...)
		out = append(out, segment{text: seg.text[:at]}, segment{slot: s}, segment{text: seg.text[at+len(marker):]})
		return append(out, segs[i+1:]...)
	}
	return segs
}

// splitNonce replaces every nonce marker and drops empty text segments.
func splitNonce(segs []segment) []segment {
	var out []segment
	for _, seg := range segs {
		if seg.slot != slotText {
			out = append(out, seg)
			continue
		}
		parts := strings.Split(seg.text, nonceMarker)
		for i, part := range parts {
			if i > 0 {
				out = append(out, segment{slot: slotNonce})
			}
			if part != "" {
				out = append(out, segment{text: part})
			}
		}
	}
	return out
}

// nonceLen is the length of 16 random bytes in padded standard base64.
const nonceLen = 24

// newNonce returns a fresh CSP nonce. Standard base64 needs no HTML escaping
// inside a double-quoted attribute.
func newNonce() string {
	var raw [16]byte
	rand.Read(raw[:]) //nolint:errcheck // never fails since Go 1.24
	return base64.StdEncoding.EncodeToString(raw[:])
}

var shellBuffers = sync.Pool{New: func() any { return new(bytes.Buffer) }}

// Don't keep unusually large buffers (a pathological config) in the pool.
const maxPooledBuffer = 1 << 20

// render writes the document for one request into buf. head is the clip head
// or empty; config is the compact public auth config JSON.
func (t *shellTemplate) render(buf *bytes.Buffer, nonce string, head []byte, config []byte) {
	segs := t.plain
	if len(head) > 0 {
		segs = t.withHead
	}
	buf.Grow(t.size + len(head) + len(config) + 128)
	for _, seg := range segs {
		switch seg.slot {
		case slotText:
			buf.WriteString(seg.text)
		case slotNonce:
			buf.WriteString(nonce)
		case slotHead:
			buf.Write(head)
		case slotBootstrap:
			// The web app reads the config once at boot and deletes it, which
			// saves a blocking config request on first paint.
			buf.WriteString(`<script nonce="`)
			buf.WriteString(nonce)
			buf.WriteString(`">globalThis.__ALLOY_PUBLIC_CONFIG__=`)
			buf.Write(AppendScriptJSON(buf.AvailableBuffer(), config))
			buf.WriteString(`</script>`)
		}
	}
}

// AppendScriptJSON appends JSON for use inside an inline <script>: every '<'
// becomes <, which blocks a </script> breakout, and U+2028 and U+2029
// become   and  , which are legal in JSON but were line terminators
// in JavaScript strings on older engines. Nothing else is changed; the input
// must be valid JSON.
func AppendScriptJSON(dst, json []byte) []byte {
	last := 0
	for i := 0; i < len(json); i++ {
		var repl string
		switch {
		case json[i] == '<':
			repl = `<`
		case json[i] == 0xE2 && i+2 < len(json) && json[i+1] == 0x80 && json[i+2] == 0xA8:
			repl = ` `
		case json[i] == 0xE2 && i+2 < len(json) && json[i+1] == 0x80 && json[i+2] == 0xA9:
			repl = ` `
		default:
			continue
		}
		dst = append(dst, json[last:i]...)
		dst = append(dst, repl...)
		if repl == `<` {
			last = i + 1
		} else {
			last = i + 3
			i += 2
		}
	}
	return append(dst, json[last:]...)
}
