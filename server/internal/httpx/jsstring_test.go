package httpx

import "testing"

// jsWhitespaceSet is String.prototype.trim's set, written out here so the
// test does not share the helper's table.
var jsWhitespaceSet = []rune{
	0x0009, 0x000a, 0x000b, 0x000c, 0x000d, 0x0020, 0x00a0, 0x1680,
	0x2000, 0x2001, 0x2002, 0x2003, 0x2004, 0x2005, 0x2006, 0x2007,
	0x2008, 0x2009, 0x200a, 0x2028, 0x2029, 0x202f, 0x205f, 0x3000,
	0xfeff,
}

func TestJSTrimTrimsEveryJSSpace(t *testing.T) {
	for _, r := range jsWhitespaceSet {
		one := string(r)
		if got := JSTrim(one + "x" + one); got != "x" {
			t.Errorf("JSTrim(%q) = %q, want %q", one+"x"+one, got, "x")
		}
		if got := JSTrim(one + "x"); got != "x" {
			t.Errorf("JSTrim(%q) = %q, want %q", one+"x", got, "x")
		}
		if got := JSTrim("x" + one); got != "x" {
			t.Errorf("JSTrim(%q) = %q, want %q", "x"+one, got, "x")
		}
	}
}

func TestJSTrimKeepsNonJSSpace(t *testing.T) {
	for _, r := range []rune{0x0085, 0x200b, 0x180e} {
		one := string(r)
		for _, in := range []string{one + "x" + one, one + "x", "x" + one, one} {
			if got := JSTrim(in); got != in {
				t.Errorf("JSTrim(%q) = %q, want it unchanged", in, got)
			}
		}
	}
}

func TestJSTrimCases(t *testing.T) {
	tests := []struct{ name, in, want string }{
		{"empty", "", ""},
		{"all whitespace", "\t\n\v\f\r \u00a0\u2028\u2029\ufeff", ""},
		{"inner whitespace kept", "\u3000 a \t b \u2000", "a \t b"},
		{"no whitespace", "clip", "clip"},
		{"only leading", "\n\nclip", "clip"},
		{"only trailing", "clip\t\t", "clip"},
	}
	for _, tt := range tests {
		t.Run(tt.name, func(t *testing.T) {
			if got := JSTrim(tt.in); got != tt.want {
				t.Errorf("JSTrim(%q) = %q, want %q", tt.in, got, tt.want)
			}
		})
	}
}

func TestJSLength(t *testing.T) {
	tests := []struct {
		name, in string
		want     int
	}{
		{"empty", "", 0},
		{"ascii", "alloy", 5},
		{"latin-1 supplement", "é", 1},
		{"emoji", "😀", 2},
		{"mixed", "aé😀", 4},
		{"invalid utf-8 byte", "\xff", 1},
		{"two emoji", "😀😀", 4},
	}
	for _, tt := range tests {
		t.Run(tt.name, func(t *testing.T) {
			if got := JSLength(tt.in); got != tt.want {
				t.Errorf("JSLength(%q) = %d, want %d", tt.in, got, tt.want)
			}
		})
	}
}
