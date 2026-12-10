package media

import (
	"bytes"
	"context"
	"errors"
	"fmt"
	"math"
	"os"
	"strconv"
	"strings"
	"time"
)

// imageTimeout bounds one image job. Decoding and encoding a capped image
// takes well under a second; anything near this is a wedged process.
const imageTimeout = 60 * time.Second

// Fit is how an image is resized into a target box.
type Fit int

const (
	// FitFill stretches to exactly the target size.
	FitFill Fit = iota
	// FitCover scales to cover the box and crops the centre.
	FitCover
	// FitInside scales to fit inside the box keeping the aspect ratio,
	// never enlarging.
	FitInside
	// FitWidth bounds only the width, never enlarging; Height is ignored.
	FitWidth
)

// Format is an output image encoding.
type Format int

const (
	FormatWebP Format = iota
	FormatJPEG
	FormatPNG
)

// Default qualities, matching what sharp used for each format.
const (
	DefaultWebPQuality = 80
	DefaultJPEGQuality = 80
)

// ImageTransform describes one resize and encode.
type ImageTransform struct {
	Width  int
	Height int
	Fit    Fit
	Format Format
	// Quality is 1-100 for WebP and JPEG; zero uses the format default.
	Quality int
	// Background flattens transparency onto this opaque colour
	// ("0x111111"); empty keeps alpha where the format has it.
	Background string
}

// Standard targets for user and game assets.
var (
	// UserAvatar and UserBanner are stretched to an exact size, as the old
	// ImageMagick `WxH!` resize did.
	UserAvatar = ImageTransform{Width: 512, Height: 512, Fit: FitFill, Format: FormatWebP}
	UserBanner = ImageTransform{Width: 1500, Height: 375, Fit: FitFill, Format: FormatWebP}
	// Game hero and grid art are cropped to a fixed frame; logo and icon
	// keep their aspect ratio and transparency.
	GameHero = ImageTransform{Width: 1920, Height: 620, Fit: FitCover, Format: FormatWebP}
	GameGrid = ImageTransform{Width: 600, Height: 900, Fit: FitCover, Format: FormatWebP}
	GameLogo = ImageTransform{Width: 600, Height: 600, Fit: FitInside, Format: FormatWebP}
	GameIcon = ImageTransform{Width: 256, Height: 256, Fit: FitInside, Format: FormatWebP}
)

// scaleFilter resizes for a transform. Resizing uses Lanczos, as sharp did.
// Sizes are explicit expressions so an extreme aspect ratio never rounds a
// side down to zero.
func (tr ImageTransform) scaleFilter() string {
	switch tr.Fit {
	case FitCover:
		cover := fmt.Sprintf("max(%d/iw,%d/ih)", tr.Width, tr.Height)
		return fmt.Sprintf("scale=w='max(%d,ceil(iw*%s))':h='max(%d,ceil(ih*%s))':flags=lanczos,crop=%d:%d",
			tr.Width, cover, tr.Height, cover, tr.Width, tr.Height)
	case FitInside:
		return insideFilter(tr.Width, tr.Height)
	case FitWidth:
		return fmt.Sprintf("scale=w='min(%d,iw)':h='max(1,round(min(%d,iw)*ih/iw))':flags=lanczos", tr.Width, tr.Width)
	default:
		return fmt.Sprintf("scale=%d:%d:flags=lanczos", tr.Width, tr.Height)
	}
}

// insideFilter fits within w×h keeping the aspect ratio, never enlarging.
func insideFilter(w, h int) string {
	// k is the shrink factor: at most 1, so small images keep their size.
	k := fmt.Sprintf("min(1,min(%d/iw,%d/ih))", w, h)
	return fmt.Sprintf("scale=w='max(1,round(iw*%s))':h='max(1,round(ih*%s))':flags=lanczos", k, k)
}

// encoderArgs is the output encoder for a transform, writing one image.
func (tr ImageTransform) encoderArgs() []string {
	switch tr.Format {
	case FormatJPEG:
		q := tr.Quality
		if q == 0 {
			q = DefaultJPEGQuality
		}
		return []string{"-c:v", "mjpeg", "-pix_fmt", "yuvj420p", "-q:v", strconv.Itoa(jpegQScale(q)), "-f", "image2", "-update", "1"}
	case FormatPNG:
		return []string{"-c:v", "png", "-f", "image2", "-update", "1"}
	default:
		q := tr.Quality
		if q == 0 {
			q = DefaultWebPQuality
		}
		return []string{"-c:v", "libwebp", "-quality", strconv.Itoa(q), "-compression_level", "4", "-f", "webp"}
	}
}

// jpegQScale maps a libjpeg-style 1-100 quality onto ffmpeg's mjpeg
// quantiser scale. libjpeg scales its standard tables by S/100 with
// S = 5000/q below 50 and 200-2q above; ffmpeg's mjpeg encoder scales the
// same tables by qscale/8. Equal scaling gives qscale = 8·S/100. ffmpeg
// keeps qscale at 2 or above by default, so the very top qualities collapse
// to 2.
func jpegQScale(quality int) int {
	q := max(1, min(100, quality))
	var s float64
	if q < 50 {
		s = 5000 / float64(q)
	} else {
		s = float64(200 - 2*q)
	}
	return max(2, min(31, int(math.Round(8*s/100))))
}

// orientationFilters undo an EXIF orientation. Images are decoded with
// -noautorotate and these filters instead, so behaviour does not depend on
// whether the installed ffmpeg applies EXIF orientation itself (8.x does,
// older builds such as some jellyfin-ffmpeg releases do not).
func orientationFilters(orientation int) []string {
	switch orientation {
	case 2:
		return []string{"hflip"}
	case 3:
		return []string{"hflip", "vflip"}
	case 4:
		return []string{"vflip"}
	case 5:
		return []string{"transpose=0"}
	case 6:
		return []string{"transpose=1"}
	case 7:
		return []string{"transpose=3"}
	case 8:
		return []string{"transpose=2"}
	}
	return nil
}

var imageDemuxers = map[string]string{
	ContentTypeJPEG: "jpeg_pipe",
	ContentTypePNG:  "png_pipe",
	ContentTypeWebP: "webp_pipe",
}

// imageInputArgs decode one validated still image strictly. The demuxer is
// forced to the type the header parse found, so ffmpeg never probes an
// untrusted file as some other format (a playlist that opens URLs, say).
// -xerror with explode turns decoder warnings into failures, as sharp's
// failOn "warning" did, so a truncated file is rejected rather than padded
// with grey. max_pixels backs up the header's pixel check inside the
// decoder: a bitstream whose frame is larger than its header declared is
// refused. The headroom covers the decoders' aligned buffers.
func imageInputArgs(path string, header ImageHeader) ([]string, error) {
	demuxer, ok := imageDemuxers[header.ContentType]
	if !ok {
		return nil, ErrUnsupportedImage
	}
	maxPixels := min(int64(header.Width+decoderPadding)*int64(header.Height+decoderPadding), math.MaxInt32)
	return []string{
		"-xerror",
		"-noautorotate",
		"-err_detect", "explode",
		"-max_pixels", strconv.FormatInt(maxPixels, 10),
		"-f", demuxer,
		// The image demuxers open nothing besides the file; this keeps it so.
		"-protocol_whitelist", "file",
		"-i", "file:" + path,
	}, nil
}

// decoderPadding is the per-side slack max_pixels allows for decoder buffer
// alignment.
const decoderPadding = 256

// imageChain is the filter chain for a transform: orientation, resize and,
// with a background, flattening. It reads [0:v] and writes [out].
func imageChain(header ImageHeader, tr ImageTransform) string {
	chain := strings.Join(append(orientationFilters(header.Orientation), tr.scaleFilter()), ",")
	if tr.Background == "" {
		return "[0:v]" + chain + "[out]"
	}
	return "[0:v]" + chain + "," + flattenFilters(tr.Background) + "[out]"
}

// flattenFilters composite the frame onto an opaque colour. drawbox paints a
// copy of the frame, so the size never has to be known up front.
func flattenFilters(background string) string {
	return "format=rgba,split[fl_fg][fl_bg];[fl_bg]drawbox=c=" + background + "@1:t=fill:replace=1[fl_solid];" +
		"[fl_solid][fl_fg]overlay=format=auto,format=rgb24"
}

// TransformImage decodes the image at inPath (already validated; header is
// what ValidateImage returned), applies its EXIF orientation, resizes and
// encodes it to outPath.
func (t *Tools) TransformImage(ctx context.Context, inPath string, header ImageHeader, outPath string, tr ImageTransform) error {
	input, err := imageInputArgs(inPath, header)
	if err != nil {
		return err
	}
	args := append(input, "-filter_complex", imageChain(header, tr), "-map", "[out]", "-frames:v", "1")
	args = append(args, tr.encoderArgs()...)
	args = append(args, outPath)
	return t.runFFmpegQuiet(ctx, args, imageTimeout, Process{})
}

// rawImage is a small decoded sample in PAM form.
type rawImage struct {
	Width, Height, Depth int
	Pixels               []byte
}

// parsePAM reads a PAM (P7) image as ffmpeg's pam encoder writes it.
func parsePAM(data []byte) (rawImage, error) {
	var img rawImage
	rest := data
	first := true
	for {
		i := bytes.IndexByte(rest, '\n')
		if i < 0 {
			return rawImage{}, errors.New("truncated PAM header")
		}
		line := strings.TrimSpace(string(rest[:i]))
		rest = rest[i+1:]
		if first {
			if line != "P7" {
				return rawImage{}, errors.New("not a PAM image")
			}
			first = false
			continue
		}
		if line == "ENDHDR" {
			break
		}
		key, value, _ := strings.Cut(line, " ")
		n, _ := strconv.Atoi(strings.TrimSpace(value))
		switch key {
		case "WIDTH":
			img.Width = n
		case "HEIGHT":
			img.Height = n
		case "DEPTH":
			img.Depth = n
		case "MAXVAL":
			if n != 255 {
				return rawImage{}, errors.New("unsupported PAM depth")
			}
		}
	}
	if img.Width <= 0 || img.Height <= 0 || img.Depth <= 0 || img.Width > 4096 || img.Height > 4096 || img.Depth > 4 {
		return rawImage{}, errors.New("invalid PAM dimensions")
	}
	need := img.Width * img.Height * img.Depth
	if len(rest) < need {
		return rawImage{}, errors.New("truncated PAM pixels")
	}
	img.Pixels = rest[:need]
	return img, nil
}

func readPAMFile(path string) (rawImage, error) {
	info, err := os.Stat(path)
	if err != nil {
		return rawImage{}, err
	}
	// Samples are at most 128×128 RGBA plus a short header.
	if info.Size() > 1<<20 {
		return rawImage{}, errors.New("sample image too large")
	}
	data, err := os.ReadFile(path)
	if err != nil {
		return rawImage{}, err
	}
	return parsePAM(data)
}
