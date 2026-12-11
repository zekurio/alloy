package media

import (
	"bytes"
	"encoding/binary"
	"errors"
	"path/filepath"
	"strconv"
	"testing"
)

func TestParseImageHeaderOnGeneratedImages(t *testing.T) {
	tools := testTools(t)
	dir := t.TempDir()
	cases := []struct {
		file   string
		args   []string
		ctype  string
		w, h   int
		anim   bool
		orient int
	}{
		{"a.jpg", []string{"-c:v", "mjpeg", "-pix_fmt", "yuvj420p"}, ContentTypeJPEG, 321, 123, false, 1},
		{"p.jpg", []string{"-c:v", "mjpeg", "-pix_fmt", "yuvj444p"}, ContentTypeJPEG, 64, 4000, false, 1},
		{"a.png", []string{"-c:v", "png"}, ContentTypePNG, 321, 123, false, 1},
		{"lossy.webp", []string{"-c:v", "libwebp"}, ContentTypeWebP, 321, 123, false, 1},
		{"lossless.webp", []string{"-c:v", "libwebp", "-lossless", "1"}, ContentTypeWebP, 321, 123, false, 1},
		{"alpha.webp", []string{"-c:v", "libwebp", "-pix_fmt", "yuva420p"}, ContentTypeWebP, 321, 123, false, 1},
		{"anim.webp", []string{"-c:v", "libwebp_anim", "-loop", "0"}, ContentTypeWebP, 321, 123, true, 1},
		{"anim.png", []string{"-c:v", "apng", "-f", "apng", "-plays", "0"}, ContentTypePNG, 321, 123, true, 1},
	}
	for _, tc := range cases {
		t.Run(tc.file, func(t *testing.T) {
			path := filepath.Join(dir, tc.file)
			frames := "1"
			if tc.anim {
				frames = "3"
			}
			args := []string{"-f", "lavfi", "-i", sizeSrc(tc.w, tc.h), "-frames:v", frames}
			args = append(args, tc.args...)
			if !tc.anim && tc.file != "a.png" {
				args = append(args, "-update", "1")
			}
			generate(t, tools, append(args, path)...)
			data := readFile(t, path)
			header, ok := ParseImageBytes(data)
			if !ok {
				t.Fatalf("not recognised (%d bytes, % x)", len(data), data[:min(32, len(data))])
			}
			want := ImageHeader{Width: tc.w, Height: tc.h, ContentType: tc.ctype, Orientation: tc.orient, Animated: tc.anim}
			if header != want {
				t.Fatalf("got %+v, want %+v", header, want)
			}
			// Every truncation must be rejected or still parse to the same
			// header; none may panic.
			for n := range len(data) {
				if got, ok := ParseImageBytes(data[:n]); ok && (got.Width != tc.w || got.Height != tc.h) {
					t.Fatalf("prefix %d parsed as %+v", n, got)
				}
			}
		})
	}
}

func sizeSrc(w, h int) string {
	return "testsrc2=s=" + strconv.Itoa(w+1) + "x" + strconv.Itoa(h+1) + ":r=10,scale=" + strconv.Itoa(w) + ":" + strconv.Itoa(h)
}

func TestParseImageHeaderRejectsCorruptInput(t *testing.T) {
	pngHeader := func(w, h uint32) []byte {
		b := append([]byte{}, pngSignature...)
		b = binary.BigEndian.AppendUint32(b, 13)
		b = append(b, "IHDR"...)
		b = binary.BigEndian.AppendUint32(b, w)
		b = binary.BigEndian.AppendUint32(b, h)
		return append(b, 8, 6, 0, 0, 0, 0, 0, 0, 0)
	}
	bad := map[string][]byte{
		"empty":             {},
		"garbage":           []byte("not an image at all, sorry"),
		"jpeg soi only":     {0xff, 0xd8, 0xff},
		"jpeg bad marker":   append([]byte{0xff, 0xd8, 0x00, 0xe0}, make([]byte, 20)...),
		"jpeg short len":    append([]byte{0xff, 0xd8, 0xff, 0xe0, 0x00, 0x01}, make([]byte, 20)...),
		"jpeg len past end": append([]byte{0xff, 0xd8, 0xff, 0xe0, 0x40, 0x00}, make([]byte, 20)...),
		"jpeg sos first":    append([]byte{0xff, 0xd8, 0xff, 0xda, 0x00, 0x08}, make([]byte, 20)...),
		"png wrong chunk":   append(append([]byte{}, pngSignature...), []byte("\x00\x00\x00\x0dIHDX\x00\x00\x00\x01\x00\x00\x00\x01")...),
		"webp short":        []byte("RIFF\x00\x00\x00\x00WEBPVP8 "),
		"webp bad vp8 sync": append([]byte("RIFF\x00\x00\x00\x00WEBPVP8 \x00\x00\x00\x00"), make([]byte, 14)...),
		"webp bad vp8l sig": append([]byte("RIFF\x00\x00\x00\x00WEBPVP8L\x00\x00\x00\x00\x00"), make([]byte, 8)...),
		"webp unknown":      append([]byte("RIFF\x00\x00\x00\x00WEBPABCD"), make([]byte, 20)...),
	}
	for name, data := range bad {
		if header, ok := ParseImageBytes(data); ok {
			t.Errorf("%s parsed as %+v", name, header)
		}
	}

	if _, err := ValidateImage(bytes.NewReader(nil), 0, ContentTypePNG, 0); !errors.Is(err, ErrEmptyImage) {
		t.Errorf("empty: %v", err)
	}
	if _, err := ValidateImage(bytes.NewReader([]byte("xx")), 2, ContentTypePNG, 0); !errors.Is(err, ErrUnsupportedImage) {
		t.Errorf("garbage: %v", err)
	}
	huge := pngHeader(6000, 4001)
	if _, err := ValidateImage(bytes.NewReader(huge), int64(len(huge)), ContentTypePNG, 0); !errors.Is(err, ErrImageTooLarge) {
		t.Errorf("24M+ pixels: %v", err)
	}
	if _, err := ValidateImage(bytes.NewReader(huge), int64(len(huge)), ContentTypePNG, 64_000_000); err != nil {
		t.Errorf("raised cap: %v", err)
	}
	if _, err := ValidateImage(bytes.NewReader(huge), int64(len(huge)), ContentTypeJPEG, 0); !errors.Is(err, ErrImageTypeMismatch) {
		t.Errorf("mismatch: %v", err)
	}
	zero := pngHeader(0, 10)
	if _, err := ValidateImage(bytes.NewReader(zero), int64(len(zero)), ContentTypePNG, 0); !errors.Is(err, ErrImageDimensions) {
		t.Errorf("zero width: %v", err)
	}
}

func TestEXIFOrientationParsing(t *testing.T) {
	fixture := readFile(t, "testdata/orient6.jpg")
	header, ok := ParseImageBytes(fixture)
	if !ok || header.Orientation != 6 || header.Width != 64 || header.Height != 32 {
		t.Fatalf("fixture header %+v", header)
	}
	if header.DisplayWidth() != 32 || header.DisplayHeight() != 64 {
		t.Fatalf("display size %dx%d", header.DisplayWidth(), header.DisplayHeight())
	}

	// Big-endian TIFF, other tags first, invalid values.
	be := []byte("MM\x00\x2a\x00\x00\x00\x08\x00\x02" +
		"\x01\x00\x00\x03\x00\x00\x00\x01\x00\x10\x00\x00" +
		"\x01\x12\x00\x03\x00\x00\x00\x01\x00\x08\x00\x00" +
		"\x00\x00\x00\x00")
	if got := exifOrientation(be); got != 8 {
		t.Errorf("big-endian orientation %d", got)
	}
	for name, tiff := range map[string][]byte{
		"value 9":      tiffOrientation(9),
		"value 0":      tiffOrientation(0),
		"short":        []byte("II*\x00"),
		"bad magic":    []byte("II+\x00\x08\x00\x00\x00"),
		"ifd past end": []byte("II*\x00\xff\x00\x00\x00"),
		"truncated":    tiffOrientation(6)[:14],
	} {
		if got := exifOrientation(tiff); got != 0 {
			t.Errorf("%s -> %d", name, got)
		}
	}
}
