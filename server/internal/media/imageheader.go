package media

import (
	"bytes"
	"encoding/binary"
	"errors"
	"io"
	"os"
)

// Image content types the pipeline accepts.
const (
	ContentTypeJPEG = "image/jpeg"
	ContentTypePNG  = "image/png"
	ContentTypeWebP = "image/webp"
)

// MaxImagePixels caps avatars, banners and game assets, checked from the
// header before any decode.
const MaxImagePixels = 24_000_000

// ImageHeader is what the header bytes say about an image.
type ImageHeader struct {
	// Width and Height are as stored, before EXIF orientation.
	Width       int
	Height      int
	ContentType string
	// Orientation is the EXIF orientation (1-8); 1 when absent or invalid.
	Orientation int
	// Animated is set for WebP with the animation flag and for APNG.
	Animated bool
}

// DisplayWidth and DisplayHeight are the dimensions after EXIF orientation.
func (h ImageHeader) DisplayWidth() int {
	if h.Orientation >= 5 {
		return h.Height
	}
	return h.Width
}

// DisplayHeight is the height after EXIF orientation.
func (h ImageHeader) DisplayHeight() int {
	if h.Orientation >= 5 {
		return h.Width
	}
	return h.Height
}

// Image validation errors. Their messages are the client-facing reasons the
// TypeScript server returned.
var (
	ErrEmptyImage        = errors.New("Empty image data")
	ErrUnsupportedImage  = errors.New("Unsupported or invalid image data")
	ErrImageTypeMismatch = errors.New("Image content type did not match bytes")
	ErrImageDimensions   = errors.New("Invalid image dimensions")
	ErrImageTooLarge     = errors.New("Image dimensions are too large")
)

// ValidateImage checks an image's header against the type the client
// declared and the pixel cap (MaxImagePixels when maxPixels <= 0).
func ValidateImage(r io.ReaderAt, size int64, expectedContentType string, maxPixels int64) (ImageHeader, error) {
	if size == 0 {
		return ImageHeader{}, ErrEmptyImage
	}
	header, ok := ParseImageHeader(r, size)
	if !ok {
		return ImageHeader{}, ErrUnsupportedImage
	}
	if header.ContentType != expectedContentType {
		return ImageHeader{}, ErrImageTypeMismatch
	}
	if header.Width < 1 || header.Height < 1 {
		return ImageHeader{}, ErrImageDimensions
	}
	if maxPixels <= 0 {
		maxPixels = MaxImagePixels
	}
	if int64(header.Width)*int64(header.Height) > maxPixels {
		return ImageHeader{}, ErrImageTooLarge
	}
	return header, nil
}

// ValidateImageFile is ValidateImage on a file.
func ValidateImageFile(path, expectedContentType string, maxPixels int64) (ImageHeader, error) {
	file, err := os.Open(path)
	if err != nil {
		return ImageHeader{}, err
	}
	defer file.Close()
	info, err := file.Stat()
	if err != nil {
		return ImageHeader{}, err
	}
	return ValidateImage(file, info.Size(), expectedContentType, maxPixels)
}

// ParseImageHeader identifies a JPEG, PNG or WebP image from its header and
// reads its dimensions, without decoding pixels. It reads only the header
// structures it walks, so a large file costs a few small reads.
func ParseImageHeader(r io.ReaderAt, size int64) (ImageHeader, bool) {
	rd := byteReader{r: r, size: size}
	for _, parse := range []func(byteReader) (ImageHeader, bool){parseJPEG, parsePNG, parseWebP} {
		if header, ok := parse(rd); ok {
			if header.Orientation < 1 || header.Orientation > 8 {
				header.Orientation = 1
			}
			return header, true
		}
	}
	return ImageHeader{}, false
}

// ParseImageBytes is ParseImageHeader on an in-memory buffer.
func ParseImageBytes(data []byte) (ImageHeader, bool) {
	return ParseImageHeader(bytes.NewReader(data), int64(len(data)))
}

// byteReader reads bounded slices of an io.ReaderAt.
type byteReader struct {
	r    io.ReaderAt
	size int64
}

// at reads n bytes at off, or fails when they are not all there.
func (b byteReader) at(off int64, n int) ([]byte, bool) {
	if off < 0 || n < 0 || off+int64(n) > b.size {
		return nil, false
	}
	buf := make([]byte, n)
	if got, _ := b.r.ReadAt(buf, off); got < n {
		return nil, false
	}
	return buf, true
}

// maxEXIFBytes bounds the EXIF block read for the orientation tag; the tag
// lives in IFD0 near the start.
const maxEXIFBytes = 64 * 1024

func parseJPEG(b byteReader) (ImageHeader, bool) {
	head, ok := b.at(0, 2)
	if !ok || b.size < 4 || head[0] != 0xff || head[1] != 0xd8 {
		return ImageHeader{}, false
	}
	orientation := 1
	offset := int64(2)
	for offset+9 < b.size {
		marker, ok := b.at(offset, 4)
		if !ok {
			return ImageHeader{}, false
		}
		if marker[0] != 0xff {
			return ImageHeader{}, false
		}
		code := marker[1]
		offset += 2
		if code == 0xd9 || code == 0xda {
			break
		}
		length := int64(binary.BigEndian.Uint16(marker[2:4]))
		if length < 2 || offset+length > b.size {
			return ImageHeader{}, false
		}
		if isStartOfFrame(code) {
			if length < 7 {
				return ImageHeader{}, false
			}
			frame, ok := b.at(offset+3, 4)
			if !ok {
				return ImageHeader{}, false
			}
			return ImageHeader{
				Width:       int(binary.BigEndian.Uint16(frame[2:4])),
				Height:      int(binary.BigEndian.Uint16(frame[0:2])),
				ContentType: ContentTypeJPEG,
				Orientation: orientation,
			}, true
		}
		if code == 0xe1 && length >= 8 {
			// APP1 may hold "Exif\0\0" followed by a TIFF block.
			segment, ok := b.at(offset+2, int(min(length-2, maxEXIFBytes)))
			if ok && bytes.HasPrefix(segment, []byte("Exif\x00\x00")) {
				if o := exifOrientation(segment[6:]); o != 0 {
					orientation = o
				}
			}
		}
		offset += length
	}
	return ImageHeader{}, false
}

func isStartOfFrame(code byte) bool {
	return (code >= 0xc0 && code <= 0xc3) ||
		(code >= 0xc5 && code <= 0xc7) ||
		(code >= 0xc9 && code <= 0xcb) ||
		(code >= 0xcd && code <= 0xcf)
}

var pngSignature = []byte{0x89, 'P', 'N', 'G', 0x0d, 0x0a, 0x1a, 0x0a}

// maxPNGChunks bounds the chunk walk that looks for eXIf and acTL.
const maxPNGChunks = 1024

func parsePNG(b byteReader) (ImageHeader, bool) {
	head, ok := b.at(0, 24)
	if !ok || !bytes.Equal(head[:8], pngSignature) || string(head[12:16]) != "IHDR" {
		return ImageHeader{}, false
	}
	header := ImageHeader{
		Width:       int(binary.BigEndian.Uint32(head[16:20])),
		Height:      int(binary.BigEndian.Uint32(head[20:24])),
		ContentType: ContentTypePNG,
		Orientation: 1,
	}
	// eXIf and acTL come before the image data. A chunk that runs past the
	// end only ends the walk; the decoder judges the rest.
	offset := int64(8)
	for range maxPNGChunks {
		chunk, ok := b.at(offset, 8)
		if !ok {
			break
		}
		length := int64(binary.BigEndian.Uint32(chunk[:4]))
		kind := string(chunk[4:8])
		if kind == "IDAT" || kind == "IEND" {
			break
		}
		switch kind {
		case "acTL":
			header.Animated = true
		case "eXIf":
			if data, ok := b.at(offset+8, int(min(length, maxEXIFBytes))); ok {
				if o := exifOrientation(data); o != 0 {
					header.Orientation = o
				}
			}
		}
		offset += 12 + length
	}
	return header, true
}

// maxRIFFChunks bounds the chunk walk that looks for a WebP EXIF chunk.
const maxRIFFChunks = 1024

func parseWebP(b byteReader) (ImageHeader, bool) {
	head, ok := b.at(0, 16)
	if !ok || string(head[0:4]) != "RIFF" || string(head[8:12]) != "WEBP" {
		return ImageHeader{}, false
	}
	switch string(head[12:16]) {
	case "VP8X":
		d, ok := b.at(0, 30)
		if !ok {
			return ImageHeader{}, false
		}
		flags := d[20]
		header := ImageHeader{
			Width:       1 + int(uint24LE(d[24:27])),
			Height:      1 + int(uint24LE(d[27:30])),
			ContentType: ContentTypeWebP,
			Orientation: 1,
			Animated:    flags&0x02 != 0,
		}
		if flags&0x08 != 0 {
			header.Orientation = webpEXIFOrientation(b)
		}
		return header, true
	case "VP8 ":
		d, ok := b.at(0, 30)
		if !ok || d[23] != 0x9d || d[24] != 0x01 || d[25] != 0x2a {
			return ImageHeader{}, false
		}
		return ImageHeader{
			Width:       int(binary.LittleEndian.Uint16(d[26:28]) & 0x3fff),
			Height:      int(binary.LittleEndian.Uint16(d[28:30]) & 0x3fff),
			ContentType: ContentTypeWebP,
			Orientation: 1,
		}, true
	case "VP8L":
		d, ok := b.at(0, 25)
		if !ok || d[20] != 0x2f {
			return ImageHeader{}, false
		}
		b0, b1, b2, b3 := int(d[21]), int(d[22]), int(d[23]), int(d[24])
		return ImageHeader{
			Width:       1 + ((b1&0x3f)<<8 | b0),
			Height:      1 + ((b3&0x0f)<<10 | b2<<2 | (b1&0xc0)>>6),
			ContentType: ContentTypeWebP,
			Orientation: 1,
		}, true
	}
	return ImageHeader{}, false
}

// webpEXIFOrientation finds the EXIF chunk of an extended WebP, which
// usually follows the image data, by walking chunk headers only.
func webpEXIFOrientation(b byteReader) int {
	offset := int64(12)
	for range maxRIFFChunks {
		chunk, ok := b.at(offset, 8)
		if !ok {
			return 1
		}
		length := int64(binary.LittleEndian.Uint32(chunk[4:8]))
		if string(chunk[:4]) == "EXIF" {
			data, ok := b.at(offset+8, int(min(length, maxEXIFBytes)))
			if !ok {
				return 1
			}
			// Some writers keep the JPEG-style prefix.
			data = bytes.TrimPrefix(data, []byte("Exif\x00\x00"))
			if o := exifOrientation(data); o != 0 {
				return o
			}
			return 1
		}
		offset += 8 + length + length&1
	}
	return 1
}

// exifOrientation reads the Orientation tag (0x0112) from IFD0 of a TIFF
// block, or 0 when it is missing or malformed.
func exifOrientation(tiff []byte) int {
	if len(tiff) < 8 {
		return 0
	}
	var order binary.ByteOrder
	switch string(tiff[:2]) {
	case "II":
		order = binary.LittleEndian
	case "MM":
		order = binary.BigEndian
	default:
		return 0
	}
	if order.Uint16(tiff[2:4]) != 42 {
		return 0
	}
	ifd := int64(order.Uint32(tiff[4:8]))
	if ifd+2 > int64(len(tiff)) {
		return 0
	}
	count := int64(order.Uint16(tiff[ifd : ifd+2]))
	for i := range count {
		entry := ifd + 2 + i*12
		if entry+12 > int64(len(tiff)) {
			return 0
		}
		e := tiff[entry : entry+12]
		if order.Uint16(e[0:2]) != 0x0112 {
			continue
		}
		// SHORT, count 1: the value sits in the first two bytes of the
		// value field.
		if order.Uint16(e[2:4]) != 3 || order.Uint32(e[4:8]) != 1 {
			return 0
		}
		o := int(order.Uint16(e[8:10]))
		if o < 1 || o > 8 {
			return 0
		}
		return o
	}
	return 0
}

func uint24LE(b []byte) uint32 {
	return uint32(b[0]) | uint32(b[1])<<8 | uint32(b[2])<<16
}
