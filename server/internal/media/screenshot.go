package media

import (
	"context"
	"errors"
	"fmt"
	"os"
	"path/filepath"
	"strings"
)

const (
	screenshotThumbSize    = 960
	screenshotThumbQuality = 85
	screenshotBackground   = "0x111111"
)

// ScreenshotLimits are the admin-configured screenshot bounds.
type ScreenshotLimits struct {
	MaxBytes  int64
	MaxPixels int64
}

// Screenshot is a processed screenshot upload.
type Screenshot struct {
	// PNGPath is the full-resolution, orientation-corrected PNG that is
	// stored as the clip's source (content type image/png).
	PNGPath  string
	PNGBytes int64
	Width    int
	Height   int
	// ThumbnailPath is a JPEG at most 960px on its long side, flattened
	// onto a dark background.
	ThumbnailPath string
	BlurHash      string
}

// ErrAnimatedImage rejects animated screenshots.
var ErrAnimatedImage = errors.New("Animated images are not supported")

// PrepareScreenshot decodes a screenshot upload before it is published:
// headers and client-reported dimensions are only hints. It checks size,
// type, pixel count and animation from the header, then one ffmpeg run
// writes the oriented full-size PNG, the thumbnail and the BlurHash sample
// into outDir.
func (t *Tools) PrepareScreenshot(ctx context.Context, inPath, contentType, outDir string, limits ScreenshotLimits) (*Screenshot, error) {
	info, err := os.Stat(inPath)
	if err != nil {
		return nil, err
	}
	if info.Size() > limits.MaxBytes {
		return nil, fmt.Errorf("Screenshot exceeds %s MiB", jsNumber(float64(limits.MaxBytes)/1024/1024))
	}
	header, err := ValidateImageFile(inPath, contentType, limits.MaxPixels)
	if err != nil {
		return nil, err
	}
	if header.Animated && header.ContentType == ContentTypeWebP {
		// sharp read an APNG as its default image, so only animated WebP is
		// refused; the png demuxer likewise decodes only the default image.
		return nil, ErrAnimatedImage
	}
	input, err := imageInputArgs(inPath, header)
	if err != nil {
		return nil, err
	}

	pngPath := filepath.Join(outDir, "screenshot.png")
	thumbPath := filepath.Join(outDir, "screenshot-thumb.jpg")
	blurPath := filepath.Join(outDir, "screenshot-blur.pam")
	defer os.Remove(blurPath)

	orient := strings.Join(append(orientationFilters(header.Orientation), "split[full][t]"), ",")
	graph := "[0:v]" + orient + ";[t]" + insideFilter(screenshotThumbSize, screenshotThumbSize) + "," +
		flattenFilters(screenshotBackground) + ",split[thumb][b];[b]" + blurHashSampleChain() + "[blur]"
	jpeg := ImageTransform{Format: FormatJPEG, Quality: screenshotThumbQuality}
	png := ImageTransform{Format: FormatPNG}
	args := append(input, "-filter_complex", graph, "-map", "[full]", "-frames:v", "1")
	args = append(args, png.encoderArgs()...)
	args = append(args, pngPath, "-map", "[thumb]", "-frames:v", "1")
	args = append(args, jpeg.encoderArgs()...)
	args = append(args, thumbPath,
		"-map", "[blur]", "-frames:v", "1", "-c:v", "pam", "-f", "image2", "-update", "1", blurPath)
	if err := t.runFFmpegQuiet(ctx, args, imageTimeout, Process{}); err != nil {
		return nil, err
	}

	pngInfo, err := os.Stat(pngPath)
	if err != nil {
		return nil, err
	}
	if pngInfo.Size() > limits.MaxBytes {
		return nil, fmt.Errorf("Processed screenshot exceeds %s MiB", jsNumber(float64(limits.MaxBytes)/1024/1024))
	}
	sample, err := readPAMFile(blurPath)
	if err != nil {
		return nil, fmt.Errorf("screenshot blurhash sample: %w", err)
	}
	hash, err := blurHashFromSample(sample)
	if err != nil {
		return nil, err
	}
	return &Screenshot{
		PNGPath:       pngPath,
		PNGBytes:      pngInfo.Size(),
		Width:         header.DisplayWidth(),
		Height:        header.DisplayHeight(),
		ThumbnailPath: thumbPath,
		BlurHash:      hash,
	}, nil
}
