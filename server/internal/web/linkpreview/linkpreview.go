// Package linkpreview builds what link-preview crawlers read about a clip: the
// Open Graph, Twitter and oEmbed-discovery tags injected into a clip
// permalink page, and the provider line of the oEmbed document. It is pure:
// callers load the clip (as an anonymous visitor would see it) and pass it in.
//
// The clip.published webhook builds its thumbnail and video URLs with the
// same PosterURL and VideoOf, so crawlers and webhook receivers see the same
// v1 URLs.
package linkpreview

import (
	"crypto/sha256"
	"encoding/hex"
	"net/url"
	"strconv"
	"strings"
)

// UncategorisedSlug is the game segment of the permalink of a clip without a
// linked game.
const UncategorisedSlug = "uncategorised"

// Clip is the part of a clip a link preview needs. Only clips an anonymous
// visitor may see (ready, public or unlisted, author not disabled) should
// ever be turned into one. Empty strings stand for SQL NULL.
type Clip struct {
	ID             string
	Title          string
	AuthorUsername string
	// Game is the linked game, or nil.
	Game *Game
	// GameText is the clip's free-text game name, used for the accent colour
	// when there is no linked game.
	GameText string
	// MediaKind is "video" or "image".
	MediaKind string
	// Width and Height are the clip's dimensions; 0 when unknown.
	Width  int
	Height int
	// The storage keys below only feed the URL versions (see AssetVersion).
	ThumbKey          string
	SourceKey         string
	SourceContentType string
	SourceCodecs      string
	CutKey            string
	CutCodecs         string
	Renditions        []Rendition
}

// Game is the linked game of a clip.
type Game struct {
	Slug string
	Name string
}

// Rendition is one encoded rendition of a clip.
type Rendition struct {
	Name string
	// OG marks the rendition tier meant for social embeds.
	OG     bool
	Width  int
	Height int
	Key    string
}

// Video is the file a crawler should embed.
type Video struct {
	URL  string
	Type string
	// Width and Height are 0 when unknown.
	Width  int
	Height int
}

// Origin reduces a public server URL to scheme://host[:port]. Every absolute
// URL this package writes is that origin plus a path, so a path component in
// the configured URL is dropped.
func Origin(publicURL string) string {
	u, err := url.Parse(publicURL)
	if err != nil || u.Scheme == "" || u.Host == "" {
		return strings.TrimSuffix(publicURL, "/")
	}
	return u.Scheme + "://" + u.Host
}

// AssetVersion is the cache-busting version of a clip asset URL: the first 16
// hex characters of the SHA-256 of the storage key. Published assets live
// under run-scoped keys, so a key change is exactly a byte change.
func AssetVersion(key string) string {
	sum := sha256.Sum256([]byte(key))
	return hex.EncodeToString(sum[:8])
}

// Permalink is the canonical share URL of a clip: game-scoped, with the
// uncategorised group standing in for clips without a game.
func Permalink(c *Clip, origin string) string {
	slug := UncategorisedSlug
	if c.Game != nil {
		slug = c.Game.Slug
	}
	return origin + "/games/" + encodeURIComponent(slug) + "/clips/" + encodeURIComponent(c.ID)
}

// OEmbedURL is the oEmbed endpoint address for a permalink, as advertised by
// the discovery <link>.
func OEmbedURL(permalink, origin string) string {
	return origin + "/api/v1/oembed?url=" + formEncode(permalink)
}

// Provider is the small "username on alloy" line above an embed's title,
// linking to the uploader's profile. og:site_name and the oEmbed
// provider_name are the same string.
func Provider(username, origin string) (name, profileURL string) {
	return username + " on alloy", origin + "/u/" + encodeURIComponent(username)
}

// PosterURL is the full thumbnail JPEG of a clip, or "" without one.
func PosterURL(c *Clip, origin string) string {
	if c.ThumbKey == "" {
		return ""
	}
	return origin + "/api/v1/clips/" + c.ID + "/media/thumbnail?v=" + AssetVersion(c.ThumbKey)
}

// VideoOf picks the file a social crawler should embed, or nil.
//
// Renditions win over the source: the og-flagged tier exists to power social
// embeds, and crawlers (Discord especially) give up on the multi-hundred-
// megabyte originals a capture card produces. The rendition embeds with
// whatever codec the ladder encoded; H.264 is the admin's ladder choice, not
// a constraint enforced here. The source is used only when it is already a
// verified broadly decodable file.
//
// It does not look at MediaKind; callers skip it for images.
func VideoOf(c *Clip, origin string) *Video {
	for i := range c.Renditions {
		r := &c.Renditions[i]
		if !r.OG {
			continue
		}
		return &Video{
			URL:    origin + "/api/v1/clips/" + c.ID + "/media/renditions/" + url.PathEscape(r.Name) + "?v=" + AssetVersion(r.Key),
			Type:   "video/mp4",
			Width:  r.Width,
			Height: r.Height,
		}
	}

	playbackKey, playbackCodecs := c.SourceKey, c.SourceCodecs
	if c.CutKey != "" {
		playbackKey, playbackCodecs = c.CutKey, c.CutCodecs
	}
	embeddableSource := c.SourceContentType == "video/mp4" || c.SourceContentType == "video/webm"
	if playbackKey == "" || !BroadlyDecodable(playbackCodecs) || (c.CutKey == "" && !embeddableSource) {
		return nil
	}
	contentType := "video/mp4"
	if c.CutKey == "" && c.SourceContentType != "" {
		contentType = c.SourceContentType
	}
	return &Video{
		URL:    origin + "/api/v1/clips/" + c.ID + "/media/source?v=" + AssetVersion(playbackKey),
		Type:   contentType,
		Width:  c.Width,
		Height: c.Height,
	}
}

// BroadlyDecodable reports whether an RFC 6381 codec list plays everywhere:
// H.264 video, optionally with AAC-LC audio.
func BroadlyDecodable(codecs string) bool {
	if codecs == "" {
		return false
	}
	for i, part := range strings.Split(codecs, ",") {
		part = strings.ToLower(strings.TrimSpace(part))
		if i == 0 {
			if !strings.HasPrefix(part, "avc1.") {
				return false
			}
		} else if !strings.HasPrefix(part, "mp4a.40.") {
			return false
		}
	}
	return true
}

// Head returns the tags that replace the default <head> metadata region of a
// clip permalink page. OpenGraph supplies the title and media; oEmbed supplies
// the uploader's profile link. No description tags are emitted.
func Head(c *Clip, origin string) string {
	return string(AppendHead(nil, c, origin))
}

const tagSeparator = "\n    "

// AppendHead appends Head to dst.
func AppendHead(dst []byte, c *Clip, origin string) []byte {
	permalink := Permalink(c, origin)
	providerName, _ := Provider(c.AuthorUsername, origin)
	poster := PosterURL(c, origin)
	var video *Video
	if c.MediaKind == "video" {
		video = VideoOf(c, origin)
	}
	gameName := c.GameText
	if c.Game != nil {
		gameName = c.Game.Name
	}

	dst = append(dst, "<title>"...)
	dst = AppendHTMLEscaped(dst, c.Title)
	dst = append(dst, " | alloy</title>"...)
	dst = append(dst, tagSeparator+`<link rel="alternate" type="application/json+oembed" href="`...)
	dst = AppendHTMLEscaped(dst, OEmbedURL(permalink, origin))
	dst = append(dst, `" />`...)
	dst = metaName(dst, "theme-color", AccentColor(gameName))
	dst = metaProperty(dst, "og:site_name", providerName)
	if video != nil {
		dst = metaProperty(dst, "og:type", "video.other")
	} else {
		dst = metaProperty(dst, "og:type", "website")
	}
	dst = metaProperty(dst, "og:url", permalink)
	dst = metaProperty(dst, "og:title", c.Title)
	if poster != "" {
		dst = metaProperty(dst, "og:image", poster)
	}
	if video != nil {
		dst = metaProperty(dst, "og:video", video.URL)
		dst = metaProperty(dst, "og:video:url", video.URL)
		if strings.HasPrefix(video.URL, "https:") {
			dst = metaProperty(dst, "og:video:secure_url", video.URL)
		}
		dst = metaProperty(dst, "og:video:type", video.Type)
		if video.Width != 0 {
			dst = metaProperty(dst, "og:video:width", strconv.Itoa(video.Width))
		}
		if video.Height != 0 {
			dst = metaProperty(dst, "og:video:height", strconv.Itoa(video.Height))
		}
	}
	if poster != "" {
		dst = metaName(dst, "twitter:card", "summary_large_image")
	} else {
		dst = metaName(dst, "twitter:card", "summary")
	}
	dst = metaName(dst, "twitter:title", c.Title)
	if poster != "" {
		dst = metaName(dst, "twitter:image", poster)
	}
	return dst
}

func metaName(dst []byte, name, content string) []byte {
	dst = append(dst, tagSeparator+`<meta name="`...)
	dst = append(dst, name...)
	dst = append(dst, `" content="`...)
	dst = AppendHTMLEscaped(dst, content)
	return append(dst, `" />`...)
}

func metaProperty(dst []byte, property, content string) []byte {
	dst = append(dst, tagSeparator+`<meta property="`...)
	dst = append(dst, property...)
	dst = append(dst, `" content="`...)
	dst = AppendHTMLEscaped(dst, content)
	return append(dst, `" />`...)
}

// ClipIDFromPath returns the clip id of a permalink path
// (^/games/[^/]+/clips/([^/]+)/?$), verbatim and undecoded, or "". The game
// segment is not checked: any slug selects the same clip.
func ClipIDFromPath(path string) string {
	rest, ok := strings.CutPrefix(path, "/games/")
	if !ok {
		return ""
	}
	slash := strings.IndexByte(rest, '/')
	if slash <= 0 {
		return ""
	}
	rest, ok = strings.CutPrefix(rest[slash:], "/clips/")
	if !ok {
		return ""
	}
	rest = strings.TrimSuffix(rest, "/")
	if rest == "" || strings.IndexByte(rest, '/') >= 0 {
		return ""
	}
	return rest
}

// ClipIDFromPermalink resolves a full or origin-relative permalink to a clip
// id, or "". The value comes from an untrusted oEmbed caller, so a foreign
// origin must never resolve to one of our clips. Query and fragment are
// ignored.
func ClipIDFromPermalink(value, origin string) string {
	base, err := url.Parse(origin)
	if err != nil {
		return ""
	}
	ref, err := url.Parse(value)
	if err != nil {
		return ""
	}
	u := base.ResolveReference(ref)
	if base.Host == "" || originOf(u) != originOf(base) {
		return ""
	}
	return ClipIDFromPath(u.EscapedPath())
}

// originOf is a URL's origin as a browser serializes it: lowercase scheme and
// host, default port omitted, so https://x:443 and https://X are one origin
// (the legacy check compared URL.origin).
func originOf(u *url.URL) string {
	scheme := strings.ToLower(u.Scheme)
	host := strings.ToLower(u.Hostname())
	port := u.Port()
	if (scheme == "http" && port == "80") || (scheme == "https" && port == "443") {
		port = ""
	}
	if strings.Contains(host, ":") {
		host = "[" + host + "]"
	}
	if port != "" {
		host += ":" + port
	}
	return scheme + "://" + host
}

// encodeURIComponent matches JavaScript's: everything but A-Z a-z 0-9 and
// -_.!~*'() is percent-encoded as UTF-8.
func encodeURIComponent(s string) string {
	return percentEncode(s, func(c byte) bool {
		return isAlnum(c) || strings.IndexByte("-_.!~*'()", c) >= 0
	}, false)
}

// formEncode matches URLSearchParams (application/x-www-form-urlencoded):
// A-Z a-z 0-9 and *-._ stay, a space becomes '+', the rest is
// percent-encoded. url.QueryEscape differs on '*' and '~'.
func formEncode(s string) string {
	return percentEncode(s, func(c byte) bool {
		return isAlnum(c) || strings.IndexByte("*-._", c) >= 0
	}, true)
}

func isAlnum(c byte) bool {
	return 'a' <= c && c <= 'z' || 'A' <= c && c <= 'Z' || '0' <= c && c <= '9'
}

func percentEncode(s string, keep func(byte) bool, spaceAsPlus bool) string {
	const hexDigits = "0123456789ABCDEF"
	n := 0
	for i := 0; i < len(s); i++ {
		if !keep(s[i]) && !(spaceAsPlus && s[i] == ' ') {
			n++
		}
	}
	if n == 0 {
		return s
	}
	var b strings.Builder
	b.Grow(len(s) + 2*n)
	for i := 0; i < len(s); i++ {
		c := s[i]
		switch {
		case keep(c):
			b.WriteByte(c)
		case spaceAsPlus && c == ' ':
			b.WriteByte('+')
		default:
			b.WriteByte('%')
			b.WriteByte(hexDigits[c>>4])
			b.WriteByte(hexDigits[c&15])
		}
	}
	return b.String()
}
