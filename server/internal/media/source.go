package media

// Content types accepted for clip sources.
const (
	ContentTypeMP4  = "video/mp4"
	ContentTypeJPEG = "image/jpeg"
	ContentTypePNG  = "image/png"
	ContentTypeWebP = "image/webp"
)

// SourceExtension returns the file extension including the dot, or an
// empty string for unsupported uploads.
func SourceExtension(contentType string) string {
	switch contentType {
	case ContentTypeJPEG:
		return ".jpg"
	case ContentTypePNG:
		return ".png"
	case ContentTypeWebP:
		return ".webp"
	case ContentTypeMP4:
		return ".mp4"
	}
	return ""
}
