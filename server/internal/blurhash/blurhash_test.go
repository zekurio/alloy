package blurhash

import "testing"

func gradient(w, h int) []byte {
	d := make([]byte, w*h*4)
	for y := 0; y < h; y++ {
		for x := 0; x < w; x++ {
			i := (y*w + x) * 4
			d[i] = byte(x * 255 / (w - 1))
			d[i+1] = byte(y * 255 / (h - 1))
			d[i+2] = byte((x * y) % 256)
			d[i+3] = 255
		}
	}
	return d
}

// The expected hashes come from the JavaScript `blurhash` package the
// TypeScript server used, on the same synthetic image.
func TestEncodeMatchesReference(t *testing.T) {
	cases := []struct {
		w, h, cx, cy int
		want         string
	}{
		{32, 32, 4, 4, "UEHetA2}|UO%ujRho4aRhNf,fWf-vzS7o5av"},
		{64, 36, 5, 3, "MGHVCs2*|WKGsPumR#n}aejuhPfgfSfmfU"},
		{20, 45, 3, 6, "lGHoEv3I]1qHRPjxhOf-fWrCS8jwfxfofMs+SQjo"},
		{8, 8, 1, 1, "00I5XA"},
	}
	for _, tc := range cases {
		got := Encode(gradient(tc.w, tc.h), tc.w, tc.h, tc.cx, tc.cy)
		if got != tc.want {
			t.Errorf("%dx%d %dx%d: got %q, want %q", tc.w, tc.h, tc.cx, tc.cy, got, tc.want)
		}
		if !IsValid(got) {
			t.Errorf("%q reported invalid", got)
		}
	}
}

func TestValidationAndComponents(t *testing.T) {
	for _, bad := range []string{"", "short", "UEHetA2}|UO%ujRho4aRhNf,fWf-vzS7o5a", "UEHetA2}|UO%ujRho4aRhNf,fWf-vzS7o5a!"} {
		if IsValid(bad) {
			t.Errorf("%q reported valid", bad)
		}
	}
	if Normalize(nil) != nil {
		t.Error("nil normalized to a value")
	}
	if x, y := Components(1920, 1080); x != 6 || y != 4 {
		t.Errorf("16:9 components %d,%d", x, y)
	}
	if x, y := Components(0, 10); x != 1 || y != 1 {
		t.Errorf("degenerate components %d,%d", x, y)
	}
}
