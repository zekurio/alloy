package clips

import (
	"context"
	"strings"
	"testing"

	"github.com/zekurio/alloy/server/internal/testutil"
	"github.com/zekurio/alloy/server/internal/web/linkpreview"
)

func TestGameNameUncategorised(t *testing.T) {
	if got := (&Clip{}).GameName(); got != UncategorisedGameName {
		t.Fatalf("GameName = %q", got)
	}
}

// The link preview of a loaded clip must carry the same versions the Clip
// JSON advertises, or crawlers and the web app would request different URLs.
func TestPreviewClip(t *testing.T) {
	pool := testutil.DB(t)
	ctx := context.Background()
	store := NewStore(pool)
	author := testutil.CreateUser(t, pool, testutil.UserOptions{Username: "ann"})
	gameID := insertGame(t, pool, "Valorant", "valorant")

	id := insertClip(t, pool, seedClip{
		Author: author.ID, Title: `Ace "clutch"`, GameID: &gameID, Game: ptr("Valorant"),
		Codecs: ptr("hvc1"), CutKey: ptr("aa/bb/cut.mp4"), CutCodecs: ptr("avc1.640028,mp4a.40.2"),
		ThumbKey: ptr("aa/bb/thumb-1.jpg"), Width: ptr(int32(1920)), Height: ptr(int32(1080)),
	})
	insertRendition(t, pool, id, "1080p", 1080, 1920, 60, false, "avc1.640028")
	insertRendition(t, pool, id, "720p", 720, 1280, 30, true, "avc1.64001f")

	loaded, err := store.Embeddable(ctx, id)
	if err != nil || loaded == nil {
		t.Fatalf("Embeddable = %v, %v", loaded, err)
	}
	got, err := store.PreviewClip(ctx, id)
	if err != nil || got == nil {
		t.Fatalf("PreviewClip = %v, %v", got, err)
	}
	if got.ID != id || got.Title != loaded.Title || got.AuthorUsername != "ann" || got.MediaKind != MediaVideo ||
		got.Game == nil || got.Game.Slug != "valorant" || got.Game.Name != "Valorant" || got.GameText != "Valorant" ||
		got.Width != 1920 || got.Height != 1080 || got.CutKey != "aa/bb/cut.mp4" || got.CutCodecs != "avc1.640028,mp4a.40.2" ||
		got.SourceContentType != "video/mp4" || got.SourceCodecs != "hvc1" {
		t.Fatalf("PreviewClip = %+v", got)
	}
	if linkpreview.AssetVersion(got.ThumbKey) != *loaded.ThumbVersion {
		t.Errorf("thumb version %s != %s", linkpreview.AssetVersion(got.ThumbKey), *loaded.ThumbVersion)
	}
	if len(got.Renditions) != len(loaded.Renditions) {
		t.Fatalf("renditions = %+v", got.Renditions)
	}
	for i, r := range got.Renditions {
		want := loaded.Renditions[i]
		if r.Name != want.Name || r.OG != want.OG() || r.Width != int(want.Width) || r.Height != int(want.Height) ||
			linkpreview.AssetVersion(r.Key) != want.Version {
			t.Errorf("rendition %d = %+v, want %+v", i, r, want)
		}
	}

	const origin = "https://x.example"
	head := linkpreview.Head(got, origin)
	og := loaded.OGRendition()
	for _, want := range []string{
		`<meta property="og:url" content="https://x.example/games/valorant/clips/` + id + `" />`,
		`<meta property="og:image" content="` + origin + ThumbnailPath(id, *loaded.ThumbVersion) + `" />`,
		`<meta property="og:video" content="` + origin + RenditionPath(id, og.Name, og.Version) + `" />`,
		`<meta property="og:site_name" content="ann on alloy" />`,
	} {
		if !strings.Contains(head, want) {
			t.Errorf("head lacks %s\n%s", want, head)
		}
	}

	// Without an og rendition the decodable cut embeds, under the playback
	// version.
	plain := insertClip(t, pool, seedClip{
		Author: author.ID, Title: "plain", CutKey: ptr("aa/bb/cut2.mp4"), CutCodecs: ptr("avc1.640028"),
	})
	plainLoaded, _ := store.Embeddable(ctx, plain)
	plainPreview, _ := store.PreviewClip(ctx, plain)
	video := linkpreview.VideoOf(plainPreview, origin)
	if video == nil || video.URL != origin+SourcePath(plain, *plainLoaded.SourceVersion) {
		t.Errorf("VideoOf(cut) = %+v", video)
	}

	// Hidden clips and junk ids are nil without an error.
	private := insertClip(t, pool, seedClip{Author: author.ID, Title: "p", Privacy: PrivacyPrivate})
	for _, hidden := range []string{private, "not-a-uuid", "8d3c9a4e-0000-4000-8000-000000000000"} {
		if c, err := store.PreviewClip(ctx, hidden); c != nil || err != nil {
			t.Errorf("PreviewClip(%s) = %v, %v", hidden, c, err)
		}
	}
}
