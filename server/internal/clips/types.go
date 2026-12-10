// Package clips is the clip read model: how a clip row becomes the Clip JSON
// of the API, who may see which clip, the building blocks every clip listing
// shares, and the in-process upload-queue event hub.
//
// A page of clips with their renditions, tags, game and author is one SQL
// statement: tags and renditions are aggregated per row by scalar subqueries
// that Postgres evaluates only for the rows that survive ORDER BY/LIMIT.
package clips

import (
	"github.com/zekurio/alloy/server/internal/games"
	"github.com/zekurio/alloy/server/internal/httpx"
	"github.com/zekurio/alloy/server/internal/users"
)

// Values of the clip.privacy column.
const (
	PrivacyPublic   = "public"
	PrivacyUnlisted = "unlisted"
	PrivacyPrivate  = "private"
)

// Values of the clip.status column.
const (
	StatusPending    = "pending"
	StatusProcessing = "processing"
	StatusReady      = "ready"
	StatusFailed     = "failed"
)

// Values of clip.media_kind, and the MediaFilter "all".
const (
	MediaVideo = "video"
	MediaImage = "image"
	MediaAll   = "all"
)

// Clip is the Clip schema. Every field is always encoded except Mentions,
// which only single-clip responses carry.
type Clip struct {
	MediaKind           string      `json:"mediaKind"`
	ID                  string      `json:"id"`
	AuthorID            string      `json:"authorId"`
	Title               string      `json:"title"`
	Description         *string     `json:"description"`
	Game                *string     `json:"game"`
	GameID              *string     `json:"gameId"`
	Privacy             string      `json:"privacy"`
	SourceContentType   *string     `json:"sourceContentType"`
	PlaybackContentType *string     `json:"playbackContentType"`
	SourceVideoCodec    *string     `json:"sourceVideoCodec"`
	SourceAudioCodec    *string     `json:"sourceAudioCodec"`
	SourceCodecs        *string     `json:"sourceCodecs"`
	SourceSizeBytes     *int64      `json:"sourceSizeBytes"`
	SourceDurationMs    *int32      `json:"sourceDurationMs"`
	SourceVersion       *string     `json:"sourceVersion"`
	WaveformVersion     *string     `json:"waveformVersion"`
	Renditions          []Rendition `json:"renditions"`
	DurationMs          *int32      `json:"durationMs"`
	Width               *int32      `json:"width"`
	Height              *int32      `json:"height"`
	// ThumbKey is "thumbnail" when the clip has one: the storage key itself
	// never leaves the server.
	ThumbKey          *string     `json:"thumbKey"`
	ThumbVersion      *string     `json:"thumbVersion"`
	ThumbBlurHash     *string     `json:"thumbBlurHash"`
	ViewCount         int32       `json:"viewCount"`
	TrimStartMs       *int32      `json:"trimStartMs"`
	TrimEndMs         *int32      `json:"trimEndMs"`
	Status            string      `json:"status"`
	EncodeActive      bool        `json:"encodeActive"`
	EncodeProgress    int32       `json:"encodeProgress"`
	EncodeStage       *string     `json:"encodeStage"`
	EncodeTier        *string     `json:"encodeTier"`
	EncodeTierIndex   *int32      `json:"encodeTierIndex"`
	EncodeTierCount   *int32      `json:"encodeTierCount"`
	FailureReason     *string     `json:"failureReason"`
	CreatedAt         httpx.Time  `json:"createdAt"`
	PublishedAt       *httpx.Time `json:"publishedAt"`
	UpdatedAt         httpx.Time  `json:"updatedAt"`
	AuthorUsername    string      `json:"authorUsername"`
	AuthorDisplayName *string     `json:"authorDisplayName"`
	AuthorImage       *string     `json:"authorImage"`
	GameRef           *games.Ref  `json:"gameRef"`
	// Mentions is nil in listings (omitted) and non-nil, possibly empty, in
	// single-clip responses.
	Mentions *[]users.Summary `json:"mentions,omitempty"`
	Tags     []string         `json:"tags"`

	// Server-only state the embed and access helpers need.
	sourceKey       *string
	cutKey          *string
	cutCodecs       *string
	thumbStorageKey *string
	authorDisabled  bool
}

// Rendition is the ClipRendition schema.
type Rendition struct {
	Name    string `json:"name"`
	Height  int32  `json:"height"`
	Width   int32  `json:"width"`
	FPS     int32  `json:"fps"`
	Codecs  string `json:"codecs"`
	Version string `json:"version"`

	og  bool
	key string // storage key, for link previews (see Clip.LinkPreview)
}

// OG reports whether this tier is the one link previews embed.
func (r *Rendition) OG() bool { return r.og }

// OGRendition returns the tier flagged for link previews, or nil.
func (c *Clip) OGRendition() *Rendition {
	for i := range c.Renditions {
		if c.Renditions[i].og {
			return &c.Renditions[i]
		}
	}
	return nil
}

// AuthorDisabled reports whether the clip's author account is disabled.
func (c *Clip) AuthorDisabled() bool { return c.authorDisabled }

// QueueClip is the QueueClip schema: a clip as the upload queue shows it.
type QueueClip struct {
	ID              string     `json:"id"`
	Title           string     `json:"title"`
	Status          string     `json:"status"`
	EncodeActive    bool       `json:"encodeActive"`
	EncodeProgress  int32      `json:"encodeProgress"`
	EncodeStage     *string    `json:"encodeStage"`
	EncodeTier      *string    `json:"encodeTier"`
	EncodeTierIndex *int32     `json:"encodeTierIndex"`
	EncodeTierCount *int32     `json:"encodeTierCount"`
	FailureReason   *string    `json:"failureReason"`
	HasThumb        bool       `json:"hasThumb"`
	ThumbVersion    *string    `json:"thumbVersion"`
	ThumbBlurHash   *string    `json:"thumbBlurHash"`
	CreatedAt       httpx.Time `json:"createdAt"`
	UpdatedAt       httpx.Time `json:"updatedAt"`
	GameID          *string    `json:"gameId"`
	GameSlug        *string    `json:"gameSlug"`
}
