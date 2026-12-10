package clips

import (
	"fmt"
	"math"
	"net/url"
	"regexp"
	"strconv"
	"strings"
	"unicode"
	"unicode/utf16"
)

// UncategorisedGameSlug is the game segment of permalinks of clips without
// a game.
const UncategorisedGameSlug = "uncategorised"

// UncategorisedGameName labels clips without a game.
const UncategorisedGameName = "Uncategorised"

// Every clip permalink is scoped to its game or the uncategorised group.
var permalinkPattern = regexp.MustCompile(`^/games/[^/]+/clips/([^/]+)/?$`)

// ClipIDFromPath returns the clip id of a permalink path, verbatim, or "".
// The game segment is not checked: any slug selects the same clip.
func ClipIDFromPath(pathname string) string {
	m := permalinkPattern.FindStringSubmatch(pathname)
	if m == nil {
		return ""
	}
	return m[1]
}

// ClipIDFromPermalink resolves a full permalink (or a path, resolved against
// origin) to a clip id, rejecting anything that is not ours. The value comes
// from an untrusted oEmbed caller, so a foreign origin must never resolve to
// one of our clips.
func ClipIDFromPermalink(value, origin string) string {
	base, err := url.Parse(origin)
	if err != nil || base.Host == "" {
		return ""
	}
	ref, err := url.Parse(value)
	if err != nil {
		return ""
	}
	resolved := base.ResolveReference(ref)
	if originOf(resolved) != originOf(base) {
		return ""
	}
	return ClipIDFromPath(resolved.EscapedPath())
}

// originOf is the URL's origin as a browser serializes it: lowercase scheme
// and host, default port omitted.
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

// absolute joins origin (PUBLIC_SERVER_URL) and an absolute path.
func absolute(origin, path string) string {
	if u, err := url.Parse(origin); err == nil && u.Host != "" {
		return originOf(u) + path
	}
	return strings.TrimRight(origin, "/") + path
}

// ShareURL is the canonical public link of a clip:
// <origin>/games/<game slug or "uncategorised">/clips/<id>.
func ShareURL(clipID string, gameSlug *string, origin string) string {
	slug := UncategorisedGameSlug
	if gameSlug != nil {
		slug = *gameSlug
	}
	return absolute(origin, "/games/"+encodeURIComponent(slug)+"/clips/"+encodeURIComponent(clipID))
}

// Permalink is ShareURL for a loaded clip.
func (c *Clip) Permalink(origin string) string {
	var slug *string
	if c.GameRef != nil {
		slug = &c.GameRef.Slug
	}
	return ShareURL(c.ID, slug, origin)
}

// ProfileURL is the absolute URL of a user's profile page.
func ProfileURL(username, origin string) string {
	return absolute(origin, "/u/"+encodeURIComponent(username))
}

// GameName is the human label of the clip's game for announcements, from
// the name stored on the clip when the game was attached: that name (or
// "Game" when blank) for a clip with a game, else the free-text name or
// "Uncategorised".
func (c *Clip) GameName() string {
	name := ""
	if c.Game != nil {
		name = strings.TrimSpace(*c.Game)
	}
	switch {
	case name != "":
		return name
	case c.GameID != nil:
		return "Game"
	}
	return UncategorisedGameName
}

// EmbedVideo is the file a link preview embeds.
type EmbedVideo struct {
	URL    string
	Type   string
	Width  *int32
	Height *int32
}

// PosterURL is the absolute, versioned URL of the clip's full poster JPEG,
// or "" without a thumbnail.
func (c *Clip) PosterURL(origin string) string {
	if c.ThumbVersion == nil {
		return ""
	}
	return absolute(origin, ThumbnailPath(c.ID, *c.ThumbVersion))
}

// EmbedVideo picks the file a social crawler should embed, or nil.
//
// The og-flagged rendition wins over the source: it exists precisely to
// power social embeds, and crawlers (Discord especially) give up on the
// multi-hundred-megabyte originals a capture card produces. Its codec is the
// admin's ladder choice, not checked here. The playback file is used only
// when it is already broadly decodable: the trim cut, or a source whose
// container crawlers play (MP4 or WebM).
func (c *Clip) EmbedVideo(origin string) *EmbedVideo {
	if r := c.OGRendition(); r != nil {
		width, height := r.Width, r.Height
		return &EmbedVideo{
			URL:    absolute(origin, RenditionPath(c.ID, r.Name, r.Version)),
			Type:   "video/mp4",
			Width:  &width,
			Height: &height,
		}
	}
	embeddableSource := c.SourceContentType != nil &&
		(*c.SourceContentType == "video/mp4" || *c.SourceContentType == "video/webm")
	key, codecs := c.sourceKey, c.SourceCodecs
	if c.cutKey != nil {
		key, codecs = c.cutKey, c.cutCodecs
	}
	if key == nil || !SourceIsBroadlyDecodable(codecs) || (c.cutKey == nil && !embeddableSource) {
		return nil
	}
	contentType := "video/mp4"
	if c.cutKey == nil && c.SourceContentType != nil {
		contentType = *c.SourceContentType
	}
	return &EmbedVideo{
		URL:    absolute(origin, SourcePath(c.ID, AssetVersion(*key))),
		Type:   contentType,
		Width:  c.Width,
		Height: c.Height,
	}
}

// Embed accent colours: each game keeps a stable hue, clips without a game
// share one.
const (
	accentLightness = 0.7
	accentChroma    = 0.15
	accentNoGameHue = 220
)

// AccentColor is the theme colour of a clip's link preview for a game name.
func AccentColor(gameName string) string {
	name := strings.TrimFunc(gameName, func(r rune) bool { return unicode.IsSpace(r) || r == '\uFEFF' })
	hue := accentNoGameHue
	if name != "" {
		hue = int(stableHash(name) % 360)
	}
	return oklchToHex(accentLightness, accentChroma, float64(hue))
}

// stableHash is the 32-bit string hash the web app also uses for per-game
// colours, over UTF-16 code units: h = h*31 + unit.
func stableHash(s string) uint32 {
	var h uint32
	for _, unit := range utf16.Encode([]rune(s)) {
		h = h*31 + uint32(unit)
	}
	return h
}

// oklchToHex converts an OKLCH colour to sRGB hex, through OKLab and linear
// sRGB with Björn Ottosson's matrices, clipping out-of-gamut channels.
func oklchToHex(lightness, chroma, hueDegrees float64) string {
	hue := hueDegrees * math.Pi / 180
	a := chroma * math.Cos(hue)
	b := chroma * math.Sin(hue)
	l := math.Pow(lightness+0.3963377774*a+0.2158037573*b, 3)
	m := math.Pow(lightness-0.1055613458*a-0.0638541728*b, 3)
	s := math.Pow(lightness-0.0894841775*a-1.291485548*b, 3)
	channels := [3]float64{
		4.0767416621*l - 3.3077115913*m + 0.2309699292*s,
		-1.2684380046*l + 2.6097574011*m - 0.3413193965*s,
		-0.0041960863*l - 0.7034186147*m + 1.707614701*s,
	}
	out := "#"
	for _, channel := range channels {
		srgb := 12.92 * channel
		if channel > 0.0031308 {
			srgb = 1.055*math.Pow(channel, 1/2.4) - 0.055
		}
		// JavaScript's Math.round rounds halves up.
		byteValue := int(math.Floor(math.Min(1, math.Max(0, srgb))*255 + 0.5))
		out += fmt.Sprintf("%02x", byteValue)
	}
	return out
}

// Provider is the small line above a link preview's title, linking to the
// uploader. Its name is also the oEmbed provider_name.
type Provider struct {
	Name string
	URL  string
}

// EmbedProvider returns the uploader line for a clip by username.
func EmbedProvider(username, origin string) Provider {
	return Provider{Name: username + " on alloy", URL: ProfileURL(username, origin)}
}

// OpenGraph is the link-preview metadata of a clip permalink page.
type OpenGraph struct {
	Title      string
	Permalink  string
	OEmbedURL  string
	ThemeColor string
	Provider   Provider
	// PosterURL is "" without a thumbnail.
	PosterURL string
	// Video is nil when nothing embeddable exists; screenshots never have
	// one.
	Video *EmbedVideo
}

// OpenGraph builds the permalink metadata of an embeddable clip (see
// Store.Embeddable).
func (c *Clip) OpenGraph(origin string) OpenGraph {
	permalink := c.Permalink(origin)
	gameName := ""
	if c.GameRef != nil {
		gameName = c.GameRef.Name
	} else if c.Game != nil {
		gameName = *c.Game
	}
	og := OpenGraph{
		Title:      c.Title,
		Permalink:  permalink,
		OEmbedURL:  absolute(origin, "/api/v1/oembed?"+url.Values{"url": {permalink}}.Encode()),
		ThemeColor: AccentColor(gameName),
		Provider:   EmbedProvider(c.AuthorUsername, origin),
		PosterURL:  c.PosterURL(origin),
	}
	if c.MediaKind == MediaVideo {
		og.Video = c.EmbedVideo(origin)
	}
	return og
}

var attrEscaper = strings.NewReplacer("&", "&amp;", "<", "&lt;", ">", "&gt;", `"`, "&quot;")

// HeadHTML renders the tags injected into the app shell's <head> for
// crawlers, joined with "\n    ". Values are HTML-escaped (the single quote
// is not).
func (og OpenGraph) HeadHTML() string {
	tags := make([]string, 0, 17)
	metaName := func(name, content string) {
		tags = append(tags, `<meta name="`+name+`" content="`+attrEscaper.Replace(content)+`" />`)
	}
	metaProperty := func(property, content string) {
		tags = append(tags, `<meta property="`+property+`" content="`+attrEscaper.Replace(content)+`" />`)
	}
	tags = append(tags,
		"<title>"+attrEscaper.Replace(og.Title)+" | alloy</title>",
		`<link rel="alternate" type="application/json+oembed" href="`+attrEscaper.Replace(og.OEmbedURL)+`" />`,
	)
	metaName("theme-color", og.ThemeColor)
	metaProperty("og:site_name", og.Provider.Name)
	if og.Video != nil {
		metaProperty("og:type", "video.other")
	} else {
		metaProperty("og:type", "website")
	}
	metaProperty("og:url", og.Permalink)
	metaProperty("og:title", og.Title)
	if og.PosterURL != "" {
		metaProperty("og:image", og.PosterURL)
	}
	if v := og.Video; v != nil {
		metaProperty("og:video", v.URL)
		metaProperty("og:video:url", v.URL)
		if strings.HasPrefix(v.URL, "https:") {
			metaProperty("og:video:secure_url", v.URL)
		}
		metaProperty("og:video:type", v.Type)
		if v.Width != nil && *v.Width != 0 {
			metaProperty("og:video:width", strconv.Itoa(int(*v.Width)))
		}
		if v.Height != nil && *v.Height != 0 {
			metaProperty("og:video:height", strconv.Itoa(int(*v.Height)))
		}
	}
	if og.PosterURL != "" {
		metaName("twitter:card", "summary_large_image")
	} else {
		metaName("twitter:card", "summary")
	}
	metaName("twitter:title", og.Title)
	if og.PosterURL != "" {
		metaName("twitter:image", og.PosterURL)
	}
	return strings.Join(tags, "\n    ")
}
