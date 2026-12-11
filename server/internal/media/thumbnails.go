package media

import (
	"context"
	"fmt"
	"path/filepath"
	"slices"
	"strconv"
	"strings"
)

// ThumbnailWidths are the WebP variant widths written next to every clip
// thumbnail.
var ThumbnailWidths = []int{320, 640, 1280}

const thumbnailVariantQuality = 75

// ThumbnailVariantKey is the storage key of one variant of a thumbnail.
func ThumbnailVariantKey(thumbKey string, width int) string {
	return thumbKey + ".w" + strconv.Itoa(width) + ".webp"
}

// ParseThumbnailWidth accepts exactly the decimal spelling of a variant
// width.
func ParseThumbnailWidth(value string) (int, bool) {
	for _, width := range ThumbnailWidths {
		if strconv.Itoa(width) == value {
			return width, true
		}
	}
	return 0, false
}

// ThumbnailVariant is one written variant file.
type ThumbnailVariant struct {
	Width int
	Path  string
}

// ThumbnailVariants writes the WebP variants of a thumbnail JPEG into outDir
// in one ffmpeg run, each bounded to its width without enlargement. Callers
// store the JPEG first and treat a failure here as best effort: the
// thumbnail route serves the JPEG for a missing variant, so it only costs
// bandwidth. Storage reserves the JPEG key; the deletion worker treats each
// variant as part of its thumbnail.
func (t *Tools) ThumbnailVariants(ctx context.Context, jpegPath, outDir string) ([]ThumbnailVariant, error) {
	header, err := ValidateImageFile(jpegPath, ContentTypeJPEG, blurHashMaxPixels)
	if err != nil {
		return nil, err
	}
	input, err := imageInputArgs(jpegPath, header)
	if err != nil {
		return nil, err
	}
	var graph strings.Builder
	fmt.Fprintf(&graph, "[0:v]%s", strings.Join(append(orientationFilters(header.Orientation), fmt.Sprintf("split=%d", len(ThumbnailWidths))), ","))
	for i := range ThumbnailWidths {
		fmt.Fprintf(&graph, "[in%d]", i)
	}
	for i, width := range ThumbnailWidths {
		tr := ImageTransform{Width: width, Fit: FitWidth}
		fmt.Fprintf(&graph, ";[in%d]%s[out%d]", i, tr.scaleFilter(), i)
	}
	args := append(slices.Clip(input), "-filter_complex", graph.String())
	variants := make([]ThumbnailVariant, len(ThumbnailWidths))
	webp := ImageTransform{Format: FormatWebP, Quality: thumbnailVariantQuality}
	base := strings.TrimSuffix(filepath.Base(jpegPath), filepath.Ext(jpegPath))
	for i, width := range ThumbnailWidths {
		path := filepath.Join(outDir, fmt.Sprintf("%s.w%d.webp", base, width))
		variants[i] = ThumbnailVariant{Width: width, Path: path}
		args = append(args, "-map", fmt.Sprintf("[out%d]", i), "-frames:v", "1")
		args = append(args, webp.encoderArgs()...)
		args = append(args, path)
	}
	if err := t.runFFmpegQuiet(ctx, args, imageTimeout, Process{}); err != nil {
		return nil, err
	}
	return variants, nil
}
