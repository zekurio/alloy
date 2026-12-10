package clips

import (
	"strings"
	"testing"
)

// Golden values below come from running the legacy TypeScript functions.

func TestAssetVersion(t *testing.T) {
	if got := AssetVersion("clips/x/source.mp4"); got != "2b5d99bba783c9e1" {
		t.Fatalf("AssetVersion = %q", got)
	}
}

func TestAccentColor(t *testing.T) {
	cases := map[string]string{
		"":                 "#00b2de",
		"  ":               "#00b2de",
		"Valorant":         "#9390f8",
		"Counter-Strike 2": "#968ff7",
		"Élden Ring 😀":     "#4fb768",
		" Apex Legends ":   "#ed7470",
	}
	for name, want := range cases {
		if got := AccentColor(name); got != want {
			t.Errorf("AccentColor(%q) = %s, want %s", name, got, want)
		}
	}
}

func TestSanitizeTag(t *testing.T) {
	cases := map[string]string{
		"#Ace":                  "ace",
		"##ACE_1":               "ace_1",
		"héllo-wörld!":          "héllowörld",
		"  ":                    "",
		"#":                     "",
		strings.Repeat("a", 60): strings.Repeat("a", 50),
		"Straße":                "straße",
		"日本語タグ":                 "日本語タグ",
	}
	for in, want := range cases {
		if got := SanitizeTag(in); got != want {
			t.Errorf("SanitizeTag(%q) = %q, want %q", in, got, want)
		}
	}
	got := NormalizeTags([]string{"#Ace", "ace", "", "!!", "b", "c", "d", "e", "f", "g", "h", "i", "j", "k"})
	want := []string{"ace", "b", "c", "d", "e", "f", "g", "h", "i", "j"}
	if strings.Join(got, ",") != strings.Join(want, ",") {
		t.Errorf("NormalizeTags = %v", got)
	}
}

func TestDownloadNames(t *testing.T) {
	if got := ContentDisposition("My clip: ünïcode (1)*'.mp4"); got !=
		`attachment; filename="My_clip_n_code_1_.mp4"; filename*=UTF-8''My%20clip%3A%20%C3%BCn%C3%AFcode%20(1)*'.mp4` {
		t.Errorf("ContentDisposition = %s", got)
	}
	cases := []struct {
		title, contentType, want string
	}{
		{`  a/b\c?d%e*f:g|h"i<j>k  `, "video/mp4", "a-b-c-d-e-f-g-h-i-j-k.mp4"},
		{"   ", "image/png", "id-1.png"},
		{"shot", "image/jpeg", "shot.jpg"},
		{"shot", "image/webp", "shot.webp"},
		{"x", "video/webm", "x.bin"},
		{"x", "", "x.bin"},
	}
	for _, c := range cases {
		var ct *string
		if c.contentType != "" {
			ct = &c.contentType
		}
		if got := DownloadFilename("id-1", c.title, ct); got != c.want {
			t.Errorf("DownloadFilename(%q, %q) = %q, want %q", c.title, c.contentType, got, c.want)
		}
	}
}

func TestSourceIsBroadlyDecodable(t *testing.T) {
	cases := map[string]bool{
		"":                                false,
		"avc1.640028":                     true,
		"avc1.640028,mp4a.40.2":           true,
		" AVC1.640028 , MP4A.40.5":        true,
		"avc1.640028,ac-3":                false,
		"hvc1.1.6.L93.B0,mp4a.40.2":       false,
		"av01.0.08M.08":                   false,
		"avc1.640028,mp4a.40.2,mp4a.40.2": true,
	}
	for codecs, want := range cases {
		if got := SourceIsBroadlyDecodable(&codecs); got != want {
			t.Errorf("SourceIsBroadlyDecodable(%q) = %v", codecs, got)
		}
	}
	if SourceIsBroadlyDecodable(nil) {
		t.Error("nil codecs decodable")
	}
}

func TestResolveTrimRange(t *testing.T) {
	cases := []struct {
		start, end, duration int64
		want                 TrimRange
	}{
		{0, 500, 10000, TrimRange{Kind: TrimInvalid, Reason: "The trimmed range is too short"}},
		{0, 10000, 10000, TrimRange{Kind: TrimFull}},
		{40, 9960, 10000, TrimRange{Kind: TrimFull}},
		{-100, 20000, 10000, TrimRange{Kind: TrimFull}},
		{1000, 5000, 10000, TrimRange{Kind: TrimPartial, StartMs: 1000, EndMs: 5000}},
		// A minimum-length trim that overshoots the tail by a few ms is kept.
		{9030, 10030, 10000, TrimRange{Kind: TrimPartial, StartMs: 9030, EndMs: 10000}},
		// ...but not once the clamped range falls short of the tolerance.
		{9100, 10100, 10000, TrimRange{Kind: TrimInvalid, Reason: "The trimmed range is too short"}},
	}
	for _, c := range cases {
		if got := ResolveTrimRange(c.start, c.end, c.duration); got != c.want {
			t.Errorf("ResolveTrimRange(%d, %d, %d) = %+v, want %+v", c.start, c.end, c.duration, got, c.want)
		}
	}
	if !TrimShowsFrame(false, 0, 0, 30000, 30000) || TrimShowsFrame(true, 1000, 2000, 2001, 30000) ||
		!TrimShowsFrame(true, 1000, 2000, 1000, 30000) {
		t.Error("TrimShowsFrame")
	}
}

func TestPermalinks(t *testing.T) {
	const origin = "https://clips.example.com"
	id := "0b8f8f4e-3a52-4f43-9d7c-6d2a5d1e4f10"
	paths := map[string]string{
		"/games/valorant/clips/" + id:            id,
		"/games/uncategorised/clips/" + id + "/": id,
		"/games/x/clips/" + id + "/extra":        "",
		"/library/clips/" + id:                   "",
		"/games//clips/" + id:                    "",
	}
	for path, want := range paths {
		if got := ClipIDFromPath(path); got != want {
			t.Errorf("ClipIDFromPath(%q) = %q, want %q", path, got, want)
		}
	}
	permalinks := map[string]string{
		origin + "/games/a/clips/" + id:                      id,
		"https://CLIPS.example.com:443/games/a/clips/" + id:  id,
		"/games/a/clips/" + id:                               id,
		origin + "/games/a/clips/" + id + "?t=3":             id,
		"https://evil.example/games/a/clips/" + id:           "",
		"http://clips.example.com/games/a/clips/" + id:       "",
		"https://clips.example.com:8443/games/a/clips/" + id: "",
		"//evil.example/games/a/clips/" + id:                 "",
		"::not a url":                                        "",
	}
	for value, want := range permalinks {
		if got := ClipIDFromPermalink(value, origin); got != want {
			t.Errorf("ClipIDFromPermalink(%q) = %q, want %q", value, got, want)
		}
	}
	slug := "valorant"
	if got := ShareURL(id, &slug, origin+"/"); got != origin+"/games/valorant/clips/"+id {
		t.Errorf("ShareURL = %s", got)
	}
	if got := ShareURL(id, nil, origin); got != origin+"/games/uncategorised/clips/"+id {
		t.Errorf("ShareURL uncategorised = %s", got)
	}
	if got := EmbedProvider("ann", origin); got.Name != "ann on alloy" || got.URL != origin+"/u/ann" {
		t.Errorf("EmbedProvider = %+v", got)
	}
}

func TestEmbedVideoSelection(t *testing.T) {
	const origin = "https://x.example"
	base := func() *Clip {
		return &Clip{
			ID: "c1", MediaKind: MediaVideo, Width: ptr(int32(1920)), Height: ptr(int32(1080)),
			SourceContentType: ptr("video/mp4"), SourceCodecs: ptr("avc1.640028,mp4a.40.2"),
			sourceKey: ptr("src"),
		}
	}

	c := base()
	c.Renditions = []Rendition{{Name: "1080p", Width: 1920, Height: 1080, Version: "v1"}, {Name: "720p", Width: 1280, Height: 720, Version: "v2", og: true}}
	v := c.EmbedVideo(origin)
	if v == nil || v.URL != origin+"/api/v1/clips/c1/media/renditions/720p?v=v2" || v.Type != "video/mp4" || *v.Width != 1280 {
		t.Fatalf("og rendition: %+v", v)
	}

	c = base()
	v = c.EmbedVideo(origin)
	if v == nil || v.URL != origin+"/api/v1/clips/c1/media/source?v="+AssetVersion("src") || v.Type != "video/mp4" {
		t.Fatalf("decodable source: %+v", v)
	}

	c = base()
	c.SourceCodecs = ptr("avc1.640028,ac-3")
	if v := c.EmbedVideo(origin); v != nil {
		t.Fatalf("AC-3 source embedded: %+v", v)
	}

	c = base()
	c.SourceContentType = ptr("video/quicktime")
	if v := c.EmbedVideo(origin); v != nil {
		t.Fatalf("quicktime source embedded: %+v", v)
	}

	// A trim cut stands in for the source, with its own codecs.
	c = base()
	c.SourceContentType = ptr("video/quicktime")
	c.SourceCodecs = ptr("hvc1")
	c.cutKey, c.cutCodecs = ptr("cut"), ptr("avc1.640028")
	v = c.EmbedVideo(origin)
	if v == nil || v.URL != origin+"/api/v1/clips/c1/media/source?v="+AssetVersion("cut") || v.Type != "video/mp4" {
		t.Fatalf("cut: %+v", v)
	}
}

func TestHeadHTML(t *testing.T) {
	const origin = "https://x.example"
	c := &Clip{
		ID: "c1", MediaKind: MediaVideo, Title: `Ace "clutch" <3 & 'more'`, AuthorUsername: "ann",
		ThumbVersion: ptr("abcdef0123456789"), Game: ptr("Valorant"),
		Renditions: []Rendition{{Name: "720p", Width: 1280, Height: 720, Version: "v2", og: true}},
	}
	got := c.OpenGraph(origin)
	head := got.HeadHTML()
	want := strings.Join([]string{
		`<title>Ace &quot;clutch&quot; &lt;3 &amp; 'more' | alloy</title>`,
		`<link rel="alternate" type="application/json+oembed" href="https://x.example/api/v1/oembed?url=https%3A%2F%2Fx.example%2Fgames%2Funcategorised%2Fclips%2Fc1" />`,
		`<meta name="theme-color" content="#9390f8" />`,
		`<meta property="og:site_name" content="ann on alloy" />`,
		`<meta property="og:type" content="video.other" />`,
		`<meta property="og:url" content="https://x.example/games/uncategorised/clips/c1" />`,
		`<meta property="og:title" content="Ace &quot;clutch&quot; &lt;3 &amp; 'more'" />`,
		`<meta property="og:image" content="https://x.example/api/v1/clips/c1/media/thumbnail?v=abcdef0123456789" />`,
		`<meta property="og:video" content="https://x.example/api/v1/clips/c1/media/renditions/720p?v=v2" />`,
		`<meta property="og:video:url" content="https://x.example/api/v1/clips/c1/media/renditions/720p?v=v2" />`,
		`<meta property="og:video:secure_url" content="https://x.example/api/v1/clips/c1/media/renditions/720p?v=v2" />`,
		`<meta property="og:video:type" content="video/mp4" />`,
		`<meta property="og:video:width" content="1280" />`,
		`<meta property="og:video:height" content="720" />`,
		`<meta name="twitter:card" content="summary_large_image" />`,
		`<meta name="twitter:title" content="Ace &quot;clutch&quot; &lt;3 &amp; 'more'" />`,
		`<meta name="twitter:image" content="https://x.example/api/v1/clips/c1/media/thumbnail?v=abcdef0123456789" />`,
	}, "\n    ")
	if head != want {
		t.Fatalf("HeadHTML:\n%s\nwant:\n%s", head, want)
	}

	// A screenshot without a thumbnail: no video, summary card.
	shot := &Clip{ID: "c2", MediaKind: MediaImage, Title: "s", AuthorUsername: "ann",
		Renditions: c.Renditions}
	head = shot.OpenGraph(origin).HeadHTML()
	if strings.Contains(head, "og:video") || strings.Contains(head, "og:image") ||
		!strings.Contains(head, `og:type" content="website"`) || !strings.Contains(head, `twitter:card" content="summary"`) {
		t.Fatalf("screenshot head:\n%s", head)
	}
}

func TestGameName(t *testing.T) {
	cases := []struct {
		gameID, game *string
		want         string
	}{
		{nil, nil, "Uncategorised"},
		{nil, ptr("  Tetris "), "Tetris"},
		{ptr("g"), ptr(" "), "Game"},
		{ptr("g"), ptr("Valorant"), "Valorant"},
	}
	for _, c := range cases {
		clip := Clip{GameID: c.gameID, Game: c.game}
		if got := clip.GameName(); got != c.want {
			t.Errorf("GameName(%v, %v) = %q, want %q", c.gameID, c.game, got, c.want)
		}
	}
}
