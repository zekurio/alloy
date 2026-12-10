package clips

import (
	"crypto/sha256"
	"encoding/hex"
	"net/url"
	"strings"
)

// AssetVersion is the cache-busting version of a clip asset URL: the first
// 16 hex digits of the SHA-256 of its storage key. Published assets live
// under run-scoped keys, so a key change is exactly a byte change and the
// version never has to read the object.
func AssetVersion(key string) string {
	sum := sha256.Sum256([]byte(key))
	var out [16]byte
	hex.Encode(out[:], sum[:8])
	return string(out[:])
}

func assetVersionPtr(key *string) *string {
	if key == nil {
		return nil
	}
	v := AssetVersion(*key)
	return &v
}

// SourceIsBroadlyDecodable reports whether the plain <video> players of embed
// scrapers can be expected to decode a file with this RFC 6381 codec string:
// H.264 video and, when audio entries are present, AAC. A source with e.g.
// AC-3 audio would play silently, so embeds prefer the AAC og rendition.
func SourceIsBroadlyDecodable(codecs *string) bool {
	if codecs == nil || *codecs == "" {
		return false
	}
	for i, part := range strings.Split(*codecs, ",") {
		codec := strings.ToLower(strings.TrimSpace(part))
		if i == 0 {
			if !strings.HasPrefix(codec, "avc1.") {
				return false
			}
			continue
		}
		if !strings.HasPrefix(codec, "mp4a.40.") {
			return false
		}
	}
	return true
}

const mediaBase = "/api/v1/clips/"

// ThumbnailPath is the versioned path of a clip's full poster JPEG.
func ThumbnailPath(clipID, version string) string {
	return mediaBase + url.PathEscape(clipID) + "/media/thumbnail?v=" + url.QueryEscape(version)
}

// SourcePath is the versioned path of a clip's default playback bytes.
func SourcePath(clipID, version string) string {
	return mediaBase + url.PathEscape(clipID) + "/media/source?v=" + url.QueryEscape(version)
}

// RenditionPath is the versioned path of one rendition tier's MP4.
func RenditionPath(clipID, name, version string) string {
	return mediaBase + url.PathEscape(clipID) + "/media/renditions/" + url.PathEscape(name) +
		"?v=" + url.QueryEscape(version)
}

// MediaCacheControl is the Cache-Control of clip media bytes. Access can
// change without the bytes changing, so caches may keep them but must
// revalidate every reuse, letting the route apply the current policy.
func MediaCacheControl(privacy string) string {
	if privacy == PrivacyPublic {
		return "public, no-cache, must-revalidate"
	}
	return "private, no-cache, must-revalidate"
}

// ThumbnailCacheControl is the Cache-Control of a thumbnail. Unlike other
// media it is shared-cacheable only while the clip is both public and ready,
// since the thumbnail route also serves owners their in-flight uploads.
func ThumbnailCacheControl(privacy, status string) string {
	if privacy == PrivacyPublic && status == StatusReady {
		return MediaCacheControl(PrivacyPublic)
	}
	return MediaCacheControl(PrivacyPrivate)
}

// ThumbnailETag is the validator for a served thumbnail object key.
func ThumbnailETag(key string) string {
	return `"thumb1-` + AssetVersion(key) + `"`
}

// Asset is a stored object to serve: its storage key and content type.
type Asset struct {
	Key         string
	ContentType string
}

// ETag returns the validator for this asset under prefix: "src", "rnd",
// "orig" or "wfm".
func (a Asset) ETag(prefix string) string {
	return `"` + prefix + "-" + AssetVersion(a.Key) + `"`
}

// playbackAsset is the default playback file: the derived trim cut shadows
// the stored source, so trimmed-away footage never serves from a public
// endpoint.
func playbackAsset(sourceKey, sourceContentType, cutKey *string) (Asset, bool) {
	if cutKey != nil {
		return Asset{Key: *cutKey, ContentType: "video/mp4"}, true
	}
	if sourceKey != nil && sourceContentType != nil && *sourceContentType != "" {
		return Asset{Key: *sourceKey, ContentType: *sourceContentType}, true
	}
	return Asset{}, false
}

func extensionForContentType(contentType string) string {
	switch contentType {
	case "image/png":
		return "png"
	case "image/jpeg":
		return "jpg"
	case "image/webp":
		return "webp"
	case "video/mp4":
		return "mp4"
	}
	return "bin"
}

var filenameUnsafe = strings.NewReplacer(
	"/", "-", `\`, "-", "?", "-", "%", "-", "*", "-", ":", "-", "|", "-", `"`, "-", "<", "-", ">", "-",
)

// DownloadFilename is the attachment name of a clip download: its trimmed
// title with path and shell metacharacters replaced (or its id when that
// leaves nothing), plus an extension for the source content type.
func DownloadFilename(clipID, title string, sourceContentType *string) string {
	base := filenameUnsafe.Replace(strings.TrimSpace(title))
	if base == "" {
		base = clipID
	}
	contentType := ""
	if sourceContentType != nil {
		contentType = *sourceContentType
	}
	return base + "." + extensionForContentType(contentType)
}

// ContentDisposition builds an attachment header with an ASCII fallback name
// (each run of other characters becomes "_") and the exact UTF-8 name.
func ContentDisposition(filename string) string {
	var ascii strings.Builder
	inRun := false
	for i := 0; i < len(filename); i++ {
		b := filename[i]
		if b >= 'A' && b <= 'Z' || b >= 'a' && b <= 'z' || b >= '0' && b <= '9' || b == '.' || b == '_' || b == '-' {
			ascii.WriteByte(b)
			inRun = false
			continue
		}
		if !inRun {
			ascii.WriteByte('_')
			inRun = true
		}
	}
	return `attachment; filename="` + ascii.String() + `"; filename*=UTF-8''` + encodeURIComponent(filename)
}

// encodeURIComponent matches JavaScript's: everything but A-Z a-z 0-9 and
// - _ . ! ~ * ' ( ) is percent-encoded as UTF-8.
func encodeURIComponent(s string) string {
	const hexDigits = "0123456789ABCDEF"
	var b strings.Builder
	b.Grow(len(s))
	for i := 0; i < len(s); i++ {
		c := s[i]
		switch {
		case c >= 'A' && c <= 'Z', c >= 'a' && c <= 'z', c >= '0' && c <= '9',
			c == '-', c == '_', c == '.', c == '!', c == '~', c == '*', c == '\'', c == '(', c == ')':
			b.WriteByte(c)
		default:
			b.WriteByte('%')
			b.WriteByte(hexDigits[c>>4])
			b.WriteByte(hexDigits[c&15])
		}
	}
	return b.String()
}
