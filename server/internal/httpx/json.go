package httpx

import (
	"encoding/json"
	"math"
	"reflect"
	"strconv"
	"sync"
	"time"
	"unicode/utf8"
)

// JSONAppender is a value that writes its own JSON. JSON, OK and Created
// use it instead of encoding/json's reflection, and so do Page and Items
// when their element type implements it (through a pointer to the element,
// so a pointer receiver works).
//
// AppendJSON appends the value's encoding to dst and returns the extended
// slice. The output must be byte for byte what encoding/json produces for
// the value with HTML escaping off, which is how JSON encodes: same key
// order, null versus absent, numbers and string escapes. AppendJSONString,
// AppendJSONFloat and AppendJSONTime produce those pieces; integers and
// booleans are strconv.AppendInt and strconv.AppendBool. A pointer receiver
// must write null for a nil receiver, as encoding/json does for a nil
// pointer.
//
// A struct that embeds a JSONAppender (say, a Page with an extra total
// field) inherits its AppendJSON through promotion, which would encode only
// the embedded value. Such types are encoded by encoding/json instead,
// which flattens the embedded fields as before; see ownAppender.
//
// It is not a json.Marshaler on purpose: encoding/json re-validates and
// compacts every MarshalJSON result, which costs more than its reflection.
type JSONAppender interface {
	AppendJSON(dst []byte) ([]byte, error)
}

// AppendJSONValue appends the JSON of v as JSON would encode it, without
// the trailing newline: through v's AppendJSON when it has one, else
// through encoding/json with HTML escaping off.
func AppendJSONValue(dst []byte, v any) ([]byte, error) {
	if a, ok := asAppender(v); ok {
		return a.AppendJSON(dst)
	}
	return appendReflect(dst, v)
}

// asAppender returns v as a JSONAppender when its AppendJSON is its own.
func asAppender(v any) (JSONAppender, bool) {
	a, ok := v.(JSONAppender)
	if !ok || !ownAppender(reflect.TypeOf(v)) {
		return nil, false
	}
	return a, true
}

var (
	appenderType = reflect.TypeFor[JSONAppender]()
	// ownAppenders caches ownAppender per reflect.Type.
	ownAppenders sync.Map
)

// ownAppender reports whether t (a JSONAppender) declares AppendJSON
// itself rather than promoting it from an embedded field. A type that
// embeds a JSONAppender and also declares its own AppendJSON counts as not
// owning it: it is encoded by reflection, which is correct, only slower.
func ownAppender(t reflect.Type) bool {
	if own, ok := ownAppenders.Load(t); ok {
		return own.(bool)
	}
	own := true
	s := t
	if s.Kind() == reflect.Pointer {
		s = s.Elem()
	}
	if s.Kind() == reflect.Struct {
		for i := range s.NumField() {
			f := s.Field(i)
			if f.Anonymous && (f.Type.Implements(appenderType) || reflect.PointerTo(f.Type).Implements(appenderType)) {
				own = false
				break
			}
		}
	}
	ownAppenders.Store(t, own)
	return own
}

// appendReflect appends v through encoding/json, without the newline.
func appendReflect(dst []byte, v any) ([]byte, error) {
	// Borrow the pooled encoder, pointed at dst, and give the buffer its own
	// array back so the pool keeps it.
	b := bufferPool.Get().(*jsonBuffer)
	own := b.data
	b.data = dst
	err := b.enc.Encode(v)
	out := b.data
	b.data = own
	bufferPool.Put(b)
	if err != nil {
		return dst, err
	}
	return out[:len(out)-1], nil // without Encode's newline
}

// jsonBuffer is a pooled response buffer with an encoding/json encoder
// that appends to it, for values that are not JSONAppenders.
type jsonBuffer struct {
	data []byte
	enc  *json.Encoder
}

var bufferPool = sync.Pool{New: func() any {
	b := new(jsonBuffer)
	b.enc = json.NewEncoder(b)
	b.enc.SetEscapeHTML(false)
	return b
}}

// Write is the encoder's destination.
func (b *jsonBuffer) Write(p []byte) (int, error) {
	b.data = append(b.data, p...)
	return len(p), nil
}

// appendSlice encodes a slice field of Page or Items: through the elements'
// AppendJSON when *T has its own, else not at all (ok false).
func appendSlice[T any](dst []byte, items []T) (out []byte, ok bool, err error) {
	if _, ok := asAppender((*T)(nil)); !ok {
		return dst, false, nil
	}
	if items == nil {
		return append(dst, "null"...), true, nil
	}
	dst = append(dst, '[')
	for i := range items {
		if i > 0 {
			dst = append(dst, ',')
		}
		if dst, err = any(&items[i]).(JSONAppender).AppendJSON(dst); err != nil {
			return dst, true, err
		}
	}
	return append(dst, ']'), true, nil
}

// AppendJSON makes a page of JSONAppender elements skip reflection; other
// pages go through encoding/json.
func (p Page[T]) AppendJSON(dst []byte) ([]byte, error) {
	start := len(dst)
	dst = append(dst, `{"items":`...)
	dst, ok, err := appendSlice(dst, p.Items)
	if err != nil {
		return dst[:start], err
	}
	if !ok {
		// encoding/json does not know AppendJSON, so this cannot recurse.
		return appendReflect(dst[:start], p)
	}
	dst = append(dst, `,"nextCursor":`...)
	if p.NextCursor == nil {
		dst = append(dst, "null"...)
	} else {
		dst = AppendJSONString(dst, *p.NextCursor)
	}
	return append(dst, '}'), nil
}

// AppendJSON is Page's, for lists that never page.
func (l Items[T]) AppendJSON(dst []byte) ([]byte, error) {
	start := len(dst)
	dst = append(dst, `{"items":`...)
	dst, ok, err := appendSlice(dst, l.Items)
	if err != nil {
		return dst[:start], err
	}
	if !ok {
		return appendReflect(dst[:start], l)
	}
	return append(dst, '}'), nil
}

// AppendJSONTime appends t as the JSON string Time encodes to.
func AppendJSONTime(dst []byte, t Time) []byte {
	dst = append(dst, '"')
	dst = time.Time(t).UTC().AppendFormat(dst, timeLayout)
	return append(dst, '"')
}

// jsonSafe marks the ASCII bytes a JSON string carries unescaped with HTML
// escaping off. Bytes from 0x80 are false: they start UTF-8 sequences,
// which need checking.
var jsonSafe = func() (safe [256]bool) {
	for b := 0x20; b < utf8.RuneSelf; b++ {
		safe[b] = b != '"' && b != '\\'
	}
	return safe
}()

const hexDigits = "0123456789abcdef"

// AppendJSONString appends s as a JSON string exactly as encoding/json
// writes it with HTML escaping off: quotes, backslashes and control
// characters escaped (\b, \f, \n, \r and \t short, the rest as \u00XX),
// U+2028 and U+2029 escaped, invalid UTF-8 replaced with \ufffd, and
// everything else, '<', '>' and '&' included, copied.
func AppendJSONString(dst []byte, s string) []byte {
	dst = append(dst, '"')
	start := 0
	for i := 0; i < len(s); {
		b := s[i]
		if jsonSafe[b] {
			i++
			continue
		}
		if b < utf8.RuneSelf {
			dst = append(dst, s[start:i]...)
			switch b {
			case '\\', '"':
				dst = append(dst, '\\', b)
			case '\b':
				dst = append(dst, '\\', 'b')
			case '\f':
				dst = append(dst, '\\', 'f')
			case '\n':
				dst = append(dst, '\\', 'n')
			case '\r':
				dst = append(dst, '\\', 'r')
			case '\t':
				dst = append(dst, '\\', 't')
			default:
				dst = append(dst, '\\', 'u', '0', '0', hexDigits[b>>4], hexDigits[b&0xF])
			}
			i++
			start = i
			continue
		}
		c, size := utf8.DecodeRuneInString(s[i:])
		if c == utf8.RuneError && size == 1 {
			dst = append(dst, s[start:i]...)
			dst = append(dst, `\ufffd`...)
			i++
			start = i
			continue
		}
		if c == '\u2028' || c == '\u2029' {
			dst = append(dst, s[start:i]...)
			dst = append(dst, '\\', 'u', '2', '0', '2', hexDigits[c&0xF])
			i += size
			start = i
			continue
		}
		i += size
	}
	dst = append(dst, s[start:]...)
	return append(dst, '"')
}

// AppendJSONFloat appends f as encoding/json writes a float of the given
// bit size (32 or 64): the shortest representation that round-trips, in
// exponent form only below 1e-6 or from 1e21 in magnitude. NaN and the
// infinities have no JSON form and are an error, as in encoding/json.
func AppendJSONFloat(dst []byte, f float64, bits int) ([]byte, error) {
	if math.IsInf(f, 0) || math.IsNaN(f) {
		return dst, &json.UnsupportedValueError{Str: strconv.FormatFloat(f, 'g', -1, bits)}
	}
	abs := math.Abs(f)
	format := byte('f')
	if abs != 0 {
		if bits == 64 && (abs < 1e-6 || abs >= 1e21) || bits == 32 && (float32(abs) < 1e-6 || float32(abs) >= 1e21) {
			format = 'e'
		}
	}
	dst = strconv.AppendFloat(dst, f, format, -1, bits)
	if format == 'e' {
		// 1e-07 becomes 1e-7, as encoding/json shortens it.
		if n := len(dst); n >= 4 && dst[n-4] == 'e' && dst[n-3] == '-' && dst[n-2] == '0' {
			dst[n-2] = dst[n-1]
			dst = dst[:n-1]
		}
	}
	return dst, nil
}
