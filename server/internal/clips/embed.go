package clips

import (
	"context"
	"strings"

	"github.com/zekurio/alloy/server/internal/web/linkpreview"
)

// UncategorisedGameName labels clips without a game.
const UncategorisedGameName = "Uncategorised"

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

// LinkPreview converts a clip into what link previews, oEmbed and webhook
// announcements are built from (package linkpreview, which owns permalinks,
// Open Graph tags, accent colours and the provider line). Only clips an
// anonymous visitor may see belong there; load them with Store.Embeddable.
func (c *Clip) LinkPreview() *linkpreview.Clip {
	out := &linkpreview.Clip{
		ID:                c.ID,
		Title:             c.Title,
		AuthorUsername:    c.AuthorUsername,
		GameText:          deref(c.Game),
		MediaKind:         c.MediaKind,
		ThumbKey:          deref(c.thumbStorageKey),
		SourceKey:         deref(c.sourceKey),
		SourceContentType: deref(c.SourceContentType),
		SourceCodecs:      deref(c.SourceCodecs),
		CutKey:            deref(c.cutKey),
		CutCodecs:         deref(c.cutCodecs),
	}
	if c.GameRef != nil {
		out.Game = &linkpreview.Game{Slug: c.GameRef.Slug, Name: c.GameRef.Name}
	}
	if c.Width != nil {
		out.Width = int(*c.Width)
	}
	if c.Height != nil {
		out.Height = int(*c.Height)
	}
	if len(c.Renditions) > 0 {
		out.Renditions = make([]linkpreview.Rendition, len(c.Renditions))
		for i := range c.Renditions {
			r := &c.Renditions[i]
			out.Renditions[i] = linkpreview.Rendition{
				Name: r.Name, OG: r.og, Width: int(r.Width), Height: int(r.Height), Key: r.key,
			}
		}
	}
	return out
}

// PreviewClip loads a clip for a permalink page's link-preview tags, as an
// anonymous visitor sees it, or nil. It makes *Store a web.ClipPreviews. id
// is the raw path segment; anything that is not a UUID is simply nil.
func (s *Store) PreviewClip(ctx context.Context, id string) (*linkpreview.Clip, error) {
	c, err := s.Embeddable(ctx, id)
	if err != nil || c == nil {
		return nil, err
	}
	return c.LinkPreview(), nil
}

func deref(s *string) string {
	if s == nil {
		return ""
	}
	return *s
}
