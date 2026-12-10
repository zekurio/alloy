package clips

import (
	"strconv"

	"github.com/zekurio/alloy/server/internal/games"
	"github.com/zekurio/alloy/server/internal/httpx"
	"github.com/zekurio/alloy/server/internal/users"
)

// Clips are encoded by hand rather than through encoding/json's reflection,
// which was about a third of the CPU a listing request costs: a 24-clip page
// took about 150 µs to encode by reflection and about 55 µs here, with no
// allocations. httpx.JSON and httpx.Page use AppendJSON through
// httpx.JSONAppender, so handlers need nothing special.
//
// The output is byte for byte encoding/json's for the struct tags in
// types.go (and games.Ref, users.Summary). TestEncodeMatchesEncodingJSON
// builds values with every field set and with every field empty by
// reflection and fails when a field is added to one of these types without
// a line here.

// AppendJSON implements httpx.JSONAppender.
func (c *Clip) AppendJSON(dst []byte) ([]byte, error) {
	if c == nil {
		return append(dst, "null"...), nil
	}
	dst = append(dst, `{"mediaKind":`...)
	dst = httpx.AppendJSONString(dst, c.MediaKind)
	dst = append(dst, `,"id":`...)
	dst = httpx.AppendJSONString(dst, c.ID)
	dst = append(dst, `,"authorId":`...)
	dst = httpx.AppendJSONString(dst, c.AuthorID)
	dst = append(dst, `,"title":`...)
	dst = httpx.AppendJSONString(dst, c.Title)
	dst = append(dst, `,"description":`...)
	dst = appendStringPtr(dst, c.Description)
	dst = append(dst, `,"game":`...)
	dst = appendStringPtr(dst, c.Game)
	dst = append(dst, `,"gameId":`...)
	dst = appendStringPtr(dst, c.GameID)
	dst = append(dst, `,"privacy":`...)
	dst = httpx.AppendJSONString(dst, c.Privacy)
	dst = append(dst, `,"sourceContentType":`...)
	dst = appendStringPtr(dst, c.SourceContentType)
	dst = append(dst, `,"playbackContentType":`...)
	dst = appendStringPtr(dst, c.PlaybackContentType)
	dst = append(dst, `,"sourceVideoCodec":`...)
	dst = appendStringPtr(dst, c.SourceVideoCodec)
	dst = append(dst, `,"sourceAudioCodec":`...)
	dst = appendStringPtr(dst, c.SourceAudioCodec)
	dst = append(dst, `,"sourceCodecs":`...)
	dst = appendStringPtr(dst, c.SourceCodecs)
	dst = append(dst, `,"sourceSizeBytes":`...)
	if c.SourceSizeBytes == nil {
		dst = append(dst, "null"...)
	} else {
		dst = strconv.AppendInt(dst, *c.SourceSizeBytes, 10)
	}
	dst = append(dst, `,"sourceDurationMs":`...)
	dst = appendInt32Ptr(dst, c.SourceDurationMs)
	dst = append(dst, `,"sourceVersion":`...)
	dst = appendStringPtr(dst, c.SourceVersion)
	dst = append(dst, `,"waveformVersion":`...)
	dst = appendStringPtr(dst, c.WaveformVersion)
	dst = append(dst, `,"renditions":`...)
	dst = appendRenditions(dst, c.Renditions)
	dst = append(dst, `,"durationMs":`...)
	dst = appendInt32Ptr(dst, c.DurationMs)
	dst = append(dst, `,"width":`...)
	dst = appendInt32Ptr(dst, c.Width)
	dst = append(dst, `,"height":`...)
	dst = appendInt32Ptr(dst, c.Height)
	dst = append(dst, `,"thumbKey":`...)
	dst = appendStringPtr(dst, c.ThumbKey)
	dst = append(dst, `,"thumbVersion":`...)
	dst = appendStringPtr(dst, c.ThumbVersion)
	dst = append(dst, `,"thumbBlurHash":`...)
	dst = appendStringPtr(dst, c.ThumbBlurHash)
	dst = append(dst, `,"viewCount":`...)
	dst = strconv.AppendInt(dst, int64(c.ViewCount), 10)
	dst = append(dst, `,"trimStartMs":`...)
	dst = appendInt32Ptr(dst, c.TrimStartMs)
	dst = append(dst, `,"trimEndMs":`...)
	dst = appendInt32Ptr(dst, c.TrimEndMs)
	dst = append(dst, `,"status":`...)
	dst = httpx.AppendJSONString(dst, c.Status)
	dst = append(dst, `,"encodeActive":`...)
	dst = strconv.AppendBool(dst, c.EncodeActive)
	dst = append(dst, `,"encodeProgress":`...)
	dst = strconv.AppendInt(dst, int64(c.EncodeProgress), 10)
	dst = append(dst, `,"encodeStage":`...)
	dst = appendStringPtr(dst, c.EncodeStage)
	dst = append(dst, `,"encodeTier":`...)
	dst = appendStringPtr(dst, c.EncodeTier)
	dst = append(dst, `,"encodeTierIndex":`...)
	dst = appendInt32Ptr(dst, c.EncodeTierIndex)
	dst = append(dst, `,"encodeTierCount":`...)
	dst = appendInt32Ptr(dst, c.EncodeTierCount)
	dst = append(dst, `,"failureReason":`...)
	dst = appendStringPtr(dst, c.FailureReason)
	dst = append(dst, `,"createdAt":`...)
	dst = httpx.AppendJSONTime(dst, c.CreatedAt)
	dst = append(dst, `,"publishedAt":`...)
	dst = appendTimePtr(dst, c.PublishedAt)
	dst = append(dst, `,"updatedAt":`...)
	dst = httpx.AppendJSONTime(dst, c.UpdatedAt)
	dst = append(dst, `,"authorUsername":`...)
	dst = httpx.AppendJSONString(dst, c.AuthorUsername)
	dst = append(dst, `,"authorDisplayName":`...)
	dst = appendStringPtr(dst, c.AuthorDisplayName)
	dst = append(dst, `,"authorImage":`...)
	dst = appendStringPtr(dst, c.AuthorImage)
	dst = append(dst, `,"gameRef":`...)
	dst = appendGameRef(dst, c.GameRef)
	if c.Mentions != nil { // omitempty: absent in listings
		dst = append(dst, `,"mentions":`...)
		dst = appendMentions(dst, *c.Mentions)
	}
	dst = append(dst, `,"tags":`...)
	dst = appendStrings(dst, c.Tags)
	return append(dst, '}'), nil
}

func (r *Rendition) appendJSON(dst []byte) []byte {
	dst = append(dst, `{"name":`...)
	dst = httpx.AppendJSONString(dst, r.Name)
	dst = append(dst, `,"height":`...)
	dst = strconv.AppendInt(dst, int64(r.Height), 10)
	dst = append(dst, `,"width":`...)
	dst = strconv.AppendInt(dst, int64(r.Width), 10)
	dst = append(dst, `,"fps":`...)
	dst = strconv.AppendInt(dst, int64(r.FPS), 10)
	dst = append(dst, `,"codecs":`...)
	dst = httpx.AppendJSONString(dst, r.Codecs)
	dst = append(dst, `,"version":`...)
	dst = httpx.AppendJSONString(dst, r.Version)
	return append(dst, '}')
}

func appendRenditions(dst []byte, rs []Rendition) []byte {
	if rs == nil {
		return append(dst, "null"...)
	}
	dst = append(dst, '[')
	for i := range rs {
		if i > 0 {
			dst = append(dst, ',')
		}
		dst = rs[i].appendJSON(dst)
	}
	return append(dst, ']')
}

// appendGameRef writes the games.Ref schema.
func appendGameRef(dst []byte, g *games.Ref) []byte {
	if g == nil {
		return append(dst, "null"...)
	}
	dst = append(dst, `{"id":`...)
	dst = httpx.AppendJSONString(dst, g.ID)
	dst = append(dst, `,"steamgriddbId":`...)
	dst = appendInt32Ptr(dst, g.SteamGridDBID)
	dst = append(dst, `,"source":`...)
	dst = httpx.AppendJSONString(dst, g.Source)
	dst = append(dst, `,"name":`...)
	dst = httpx.AppendJSONString(dst, g.Name)
	dst = append(dst, `,"slug":`...)
	dst = httpx.AppendJSONString(dst, g.Slug)
	dst = append(dst, `,"releaseDate":`...)
	dst = appendTimePtr(dst, g.ReleaseDate)
	dst = append(dst, `,"heroUrl":`...)
	dst = appendStringPtr(dst, g.HeroURL)
	dst = append(dst, `,"heroBlurHash":`...)
	dst = appendStringPtr(dst, g.HeroBlurHash)
	dst = append(dst, `,"gridUrl":`...)
	dst = appendStringPtr(dst, g.GridURL)
	dst = append(dst, `,"gridBlurHash":`...)
	dst = appendStringPtr(dst, g.GridBlurHash)
	dst = append(dst, `,"logoUrl":`...)
	dst = appendStringPtr(dst, g.LogoURL)
	dst = append(dst, `,"iconUrl":`...)
	dst = appendStringPtr(dst, g.IconURL)
	return append(dst, '}')
}

// appendMentions writes a list of the users.Summary schema.
func appendMentions(dst []byte, ms []users.Summary) []byte {
	if ms == nil {
		return append(dst, "null"...)
	}
	dst = append(dst, '[')
	for i := range ms {
		if i > 0 {
			dst = append(dst, ',')
		}
		m := &ms[i]
		dst = append(dst, `{"id":`...)
		dst = httpx.AppendJSONString(dst, m.ID)
		dst = append(dst, `,"username":`...)
		dst = httpx.AppendJSONString(dst, m.Username)
		dst = append(dst, `,"displayName":`...)
		dst = appendStringPtr(dst, m.DisplayName)
		dst = append(dst, `,"image":`...)
		dst = appendStringPtr(dst, m.Image)
		dst = append(dst, '}')
	}
	return append(dst, ']')
}

func appendStrings(dst []byte, ss []string) []byte {
	if ss == nil {
		return append(dst, "null"...)
	}
	dst = append(dst, '[')
	for i, s := range ss {
		if i > 0 {
			dst = append(dst, ',')
		}
		dst = httpx.AppendJSONString(dst, s)
	}
	return append(dst, ']')
}

func appendStringPtr(dst []byte, s *string) []byte {
	if s == nil {
		return append(dst, "null"...)
	}
	return httpx.AppendJSONString(dst, *s)
}

func appendInt32Ptr(dst []byte, n *int32) []byte {
	if n == nil {
		return append(dst, "null"...)
	}
	return strconv.AppendInt(dst, int64(*n), 10)
}

func appendTimePtr(dst []byte, t *httpx.Time) []byte {
	if t == nil {
		return append(dst, "null"...)
	}
	return httpx.AppendJSONTime(dst, *t)
}
