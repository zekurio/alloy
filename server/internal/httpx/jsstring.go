package httpx

import "strings"

// jsWhitespace is the set String.prototype.trim removes: WhiteSpace and
// LineTerminator in ECMAScript. It is not unicode.IsSpace, which also
// matches U+0085 (NEL); JavaScript keeps that code point.
func jsWhitespace(r rune) bool {
	switch r {
	case '\t', '\n', '\v', '\f', '\r', ' ', 0x00a0, 0x1680, 0x2028, 0x2029,
		0x202f, 0x205f, 0x3000, 0xfeff:
		return true
	}
	return r >= 0x2000 && r <= 0x200a
}

// JSTrim trims s the way JavaScript's String.prototype.trim does: it removes
// U+0009 through U+000D, U+0020, U+00A0, U+1680, U+2000 through U+200A,
// U+2028, U+2029, U+202F, U+205F, U+3000 and U+FEFF from both ends and
// nothing else. In particular U+0085 (NEL) and U+200B (zero width space)
// are kept.
func JSTrim(s string) string { return strings.TrimFunc(s, jsWhitespace) }

// JSLength is the length of s in UTF-16 code units, as JavaScript's
// String.prototype.length counts it: one unit per rune up to U+FFFF and two
// per rune above. Each invalid UTF-8 byte counts as one unit, as the U+FFFD
// it decodes to.
func JSLength(s string) int {
	n := 0
	for _, r := range s {
		if r > 0xffff {
			n += 2
			continue
		}
		n++
	}
	return n
}
