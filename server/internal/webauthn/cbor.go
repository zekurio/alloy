package webauthn

import (
	"encoding/binary"
	"errors"
	"math"
	"unicode/utf8"
)

// The legacy server decoded CBOR with tiny-cbor (through SimpleWebAuthn) and,
// for the credential public key and the extension data inside authenticator
// data, re-encoded the decoded value and advanced past the re-encoded length.
// The re-encoded bytes are what it stored as a passkey's public key. This file
// reproduces both halves exactly, so the bytes Go stores and the inputs Go
// accepts match the rows and behaviour of the legacy server. Values follow
// JavaScript semantics: every number is a float64, and integers beyond 2^53
// are refused.

// maxCBORDepth bounds nesting. Authenticator data and COSE keys nest at most
// three levels; the legacy decoder recursed until the JavaScript stack ran out.
const maxCBORDepth = 32

// maxSafeInteger is Number.MAX_SAFE_INTEGER.
const maxSafeInteger = 1<<53 - 1

var errCBOR = errors.New("malformed CBOR")

type cborKind uint8

const (
	cborNumber cborKind = iota
	cborBytes
	cborText
	cborArray
	cborMap
	cborTag
	cborBool
	cborNull
	cborUndefined
)

// cborValue is one decoded data item.
type cborValue struct {
	kind cborKind
	num  float64 // number; tag number for cborTag
	raw  []byte  // bytes, or the UTF-8 of a text string
	// items holds array elements, a tag's single wrapped value, or a map's
	// keys and values interleaved (key, value, key, value, ...).
	items []cborValue
	b     bool
}

func (v cborValue) text() (string, bool) {
	if v.kind != cborText {
		return "", false
	}
	return string(v.raw), true
}

// mapGet looks a key up the way a JavaScript Map with number and string keys
// does. ok is false when v is not a map or the key is absent.
func (v cborValue) mapGet(key cborValue) (cborValue, bool) {
	if v.kind != cborMap {
		return cborValue{}, false
	}
	for i := 0; i+1 < len(v.items); i += 2 {
		if sameKey(v.items[i], key) {
			return v.items[i+1], true
		}
	}
	return cborValue{}, false
}

func (v cborValue) getInt(key int) (cborValue, bool) {
	return v.mapGet(cborValue{kind: cborNumber, num: float64(key)})
}

func (v cborValue) getText(key string) (cborValue, bool) {
	return v.mapGet(cborValue{kind: cborText, raw: []byte(key)})
}

func (v cborValue) mapLen() int { return len(v.items) / 2 }

// sameKey is SameValueZero restricted to the key types tiny-cbor allows.
func sameKey(a, b cborValue) bool {
	if a.kind != b.kind {
		return false
	}
	switch a.kind {
	case cborNumber:
		if math.IsNaN(a.num) && math.IsNaN(b.num) {
			return true
		}
		return a.num == b.num
	case cborText:
		return string(a.raw) == string(b.raw)
	}
	return false
}

// truthy is JavaScript truthiness for a decoded value.
func (v cborValue) truthy() bool {
	switch v.kind {
	case cborNumber:
		return v.num != 0 && !math.IsNaN(v.num)
	case cborText:
		return len(v.raw) > 0
	case cborBool:
		return v.b
	case cborNull, cborUndefined:
		return false
	}
	// Byte strings, arrays, maps and tags are objects.
	return true
}

// decodeCBORFirst decodes the first data item of data and returns it with the
// number of bytes it occupied. Trailing bytes are ignored, as in tiny-cbor's
// decodePartialCBOR.
func decodeCBORFirst(data []byte) (cborValue, int, error) {
	if len(data) == 0 {
		return cborValue{}, 0, errCBOR
	}
	return decodeCBORItem(data, 0, 0)
}

// decodeCBORLength reads the argument of the head at data[index]. Like
// tiny-cbor it rejects indefinite lengths, an 8-bit argument below 24, any
// longer argument below 24, and 64-bit arguments beyond 2^53-1.
func decodeCBORLength(data []byte, argument byte, index int) (uint64, int, error) {
	if argument < 24 {
		return uint64(argument), 1, nil
	}
	rest := data[index+1:]
	var out uint64
	var size int
	switch argument {
	case 24:
		if len(rest) < 1 {
			return 0, 0, errCBOR
		}
		out, size = uint64(rest[0]), 2
	case 25:
		if len(rest) < 2 {
			return 0, 0, errCBOR
		}
		out, size = uint64(binary.BigEndian.Uint16(rest)), 3
	case 26:
		if len(rest) < 4 {
			return 0, 0, errCBOR
		}
		out, size = uint64(binary.BigEndian.Uint32(rest)), 5
	case 27:
		if len(rest) < 8 {
			return 0, 0, errCBOR
		}
		out, size = binary.BigEndian.Uint64(rest), 9
		if out > maxSafeInteger {
			return 0, 0, errCBOR
		}
	default:
		return 0, 0, errCBOR
	}
	if out < 24 {
		return 0, 0, errCBOR
	}
	return out, size, nil
}

func decodeCBORItem(data []byte, index, depth int) (cborValue, int, error) {
	if index >= len(data) {
		return cborValue{}, 0, errCBOR
	}
	if depth > maxCBORDepth {
		return cborValue{}, 0, errCBOR
	}
	head := data[index]
	major, argument := head>>5, head&0x1f
	switch major {
	case 0, 1:
		n, size, err := decodeCBORLength(data, argument, index)
		if err != nil {
			return cborValue{}, 0, err
		}
		value := float64(n)
		if major == 1 {
			value = -value - 1
		}
		return cborValue{kind: cborNumber, num: value}, size, nil
	case 2, 3:
		n, size, err := decodeCBORLength(data, argument, index)
		if err != nil {
			return cborValue{}, 0, err
		}
		start := index + size
		// tiny-cbor silently truncated a string that ran past the end of
		// the input; a truncated item is refused here instead.
		if n > uint64(len(data)-start) {
			return cborValue{}, 0, errCBOR
		}
		raw := data[start : start+int(n)]
		if major == 3 {
			return cborValue{kind: cborText, raw: decodeUTF8Text(raw)}, size + int(n), nil
		}
		return cborValue{kind: cborBytes, raw: raw}, size + int(n), nil
	case 4, 5:
		n, size, err := decodeCBORLength(data, argument, index)
		if err != nil {
			return cborValue{}, 0, err
		}
		consumed := size
		kind := cborArray
		entries := n
		if major == 5 {
			kind = cborMap
		}
		// Every item takes at least one byte, so a length beyond the input
		// fails in the loop; never allocate by the declared length.
		var items []cborValue
		for i := uint64(0); i < entries; i++ {
			key, used, err := decodeCBORItem(data, index+consumed, depth+1)
			if err != nil {
				return cborValue{}, 0, err
			}
			consumed += used
			if kind == cborMap {
				// Keys are limited to strings and numbers and must be
				// unique, as tiny-cbor requires.
				if key.kind != cborText && key.kind != cborNumber {
					return cborValue{}, 0, errCBOR
				}
				for j := 0; j < len(items); j += 2 {
					if sameKey(items[j], key) {
						return cborValue{}, 0, errCBOR
					}
				}
				value, used, err := decodeCBORItem(data, index+consumed, depth+1)
				if err != nil {
					return cborValue{}, 0, err
				}
				consumed += used
				items = append(items, key, value)
				continue
			}
			items = append(items, key)
		}
		return cborValue{kind: kind, items: items}, consumed, nil
	case 6:
		n, size, err := decodeCBORLength(data, argument, index)
		if err != nil {
			return cborValue{}, 0, err
		}
		inner, used, err := decodeCBORItem(data, index+size, depth+1)
		if err != nil {
			return cborValue{}, 0, err
		}
		return cborValue{kind: cborTag, num: float64(n), items: []cborValue{inner}}, size + used, nil
	default: // 7
		rest := data[index+1:]
		switch argument {
		case 20:
			return cborValue{kind: cborBool}, 1, nil
		case 21:
			return cborValue{kind: cborBool, b: true}, 1, nil
		case 22:
			return cborValue{kind: cborNull}, 1, nil
		case 23:
			return cborValue{kind: cborUndefined}, 1, nil
		case 25:
			if len(rest) < 2 {
				return cborValue{}, 0, errCBOR
			}
			// tiny-cbor understands only these half-precision values.
			switch binary.BigEndian.Uint16(rest) {
			case 0x7c00:
				return cborValue{kind: cborNumber, num: math.Inf(1)}, 3, nil
			case 0x7e00:
				return cborValue{kind: cborNumber, num: math.NaN()}, 3, nil
			case 0xfc00:
				return cborValue{kind: cborNumber, num: math.Inf(-1)}, 3, nil
			}
			return cborValue{}, 0, errCBOR
		case 26:
			if len(rest) < 4 {
				return cborValue{}, 0, errCBOR
			}
			f := math.Float32frombits(binary.BigEndian.Uint32(rest))
			return cborValue{kind: cborNumber, num: float64(f)}, 5, nil
		case 27:
			if len(rest) < 8 {
				return cborValue{}, 0, errCBOR
			}
			f := math.Float64frombits(binary.BigEndian.Uint64(rest))
			return cborValue{kind: cborNumber, num: f}, 9, nil
		}
		return cborValue{}, 0, errCBOR
	}
}

// encodeCBOR re-encodes a decoded value the way tiny-cbor's encodeCBOR does.
func encodeCBOR(v cborValue) []byte {
	return appendCBOR(nil, v)
}

func appendCBORHead(out []byte, major byte, n uint64) []byte {
	m := major << 5
	switch {
	case n <= 23:
		return append(out, m|byte(n))
	case n <= 0xff:
		return append(out, m|24, byte(n))
	case n <= 0xffff:
		return binary.BigEndian.AppendUint16(append(out, m|25), uint16(n))
	case n <= 0xffffffff:
		return binary.BigEndian.AppendUint32(append(out, m|26), uint32(n))
	default:
		return binary.BigEndian.AppendUint64(append(out, m|27), n)
	}
}

func appendCBOR(out []byte, v cborValue) []byte {
	switch v.kind {
	case cborNumber:
		return appendCBORNumber(out, v.num)
	case cborBytes:
		return append(appendCBORHead(out, 2, uint64(len(v.raw))), v.raw...)
	case cborText:
		// tiny-cbor wrote the JavaScript string length (UTF-16 code units)
		// as the header, followed by the UTF-8 bytes. The two differ for
		// non-ASCII text, which made the legacy parser misread whatever
		// followed; keep that, so the same inputs are refused.
		return append(appendCBORHead(out, 3, uint64(utf16Len(v.raw))), v.raw...)
	case cborArray:
		out = appendCBORHead(out, 4, uint64(len(v.items)))
		for _, item := range v.items {
			out = appendCBOR(out, item)
		}
		return out
	case cborMap:
		out = appendCBORHead(out, 5, uint64(v.mapLen()))
		for _, item := range v.items {
			out = appendCBOR(out, item)
		}
		return out
	case cborTag:
		out = appendCBORHead(out, 6, uint64(v.num))
		return appendCBOR(out, v.items[0])
	case cborBool:
		if v.b {
			return append(out, 0xf5)
		}
		return append(out, 0xf4)
	case cborNull:
		return append(out, 0xf6)
	default:
		return append(out, 0xf7)
	}
}

func appendCBORNumber(out []byte, n float64) []byte {
	// Number.isSafeInteger, then the sign test `data < 0` (false for -0).
	if n == math.Trunc(n) && math.Abs(n) <= maxSafeInteger {
		if n < 0 {
			return appendCBORHead(out, 1, uint64(-n)-1)
		}
		return appendCBORHead(out, 0, uint64(n))
	}
	if f := float32(n); float64(f) == n || math.IsInf(n, 0) || math.IsNaN(n) {
		bits := math.Float32bits(f)
		if math.IsNaN(n) {
			bits = 0x7fc00000 // DataView.setFloat32 writes the canonical NaN
		}
		return binary.BigEndian.AppendUint32(append(out, 0xfa), bits)
	}
	return binary.BigEndian.AppendUint64(append(out, 0xfb), math.Float64bits(n))
}

func utf16Len(s []byte) int {
	n := 0
	for len(s) > 0 {
		r, size := utf8.DecodeRune(s)
		s = s[size:]
		if r >= 0x10000 {
			n += 2
		} else {
			n++
		}
	}
	return n
}

// decodeUTF8Text is TextDecoder.decode as tiny-cbor called it: a leading
// byte order mark is dropped and each maximal invalid subsequence becomes
// U+FFFD (WHATWG Encoding, UTF-8 decoder). The result is valid UTF-8; it is
// what a JavaScript string compared and re-encoded.
func decodeUTF8Text(in []byte) []byte {
	if len(in) >= 3 && in[0] == 0xef && in[1] == 0xbb && in[2] == 0xbf {
		in = in[3:]
	}
	if utf8.Valid(in) {
		return in
	}
	out := make([]byte, 0, len(in)+8)
	var cp rune
	needed, seen := 0, 0
	lower, upper := byte(0x80), byte(0xbf)
	for i := 0; i < len(in); i++ {
		b := in[i]
		if needed == 0 {
			switch {
			case b <= 0x7f:
				out = append(out, b)
			case b >= 0xc2 && b <= 0xdf:
				needed, cp = 1, rune(b&0x1f)
			case b >= 0xe0 && b <= 0xef:
				if b == 0xe0 {
					lower = 0xa0
				} else if b == 0xed {
					upper = 0x9f
				}
				needed, cp = 2, rune(b&0x0f)
			case b >= 0xf0 && b <= 0xf4:
				if b == 0xf0 {
					lower = 0x90
				} else if b == 0xf4 {
					upper = 0x8f
				}
				needed, cp = 3, rune(b&0x07)
			default:
				out = utf8.AppendRune(out, utf8.RuneError)
			}
			continue
		}
		if b < lower || b > upper {
			cp, needed, seen = 0, 0, 0
			lower, upper = 0x80, 0xbf
			out = utf8.AppendRune(out, utf8.RuneError)
			i-- // reprocess this byte
			continue
		}
		lower, upper = 0x80, 0xbf
		cp = cp<<6 | rune(b&0x3f)
		seen++
		if seen == needed {
			out = utf8.AppendRune(out, cp)
			cp, needed, seen = 0, 0, 0
		}
	}
	if needed != 0 {
		out = utf8.AppendRune(out, utf8.RuneError)
	}
	return out
}
