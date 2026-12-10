package clips

import (
	"context"
	"fmt"

	"github.com/zekurio/alloy/server/internal/auth"
	"github.com/zekurio/alloy/server/internal/db"
	"github.com/zekurio/alloy/server/internal/httpx"
)

// Policy names what a caller wants to do with a clip. Privacy rules are the
// same for every policy; what differs is whether a clip that is not ready
// yet is readable by its owner and admins.
type Policy uint8

const (
	// PolicyMetadata reads the clip's JSON (getClip). Owners and admins may
	// read clips in any status.
	PolicyMetadata Policy = iota
	// PolicyEngagement records a view, and gates embeds and link previews:
	// ready clips only, for everyone.
	PolicyEngagement
	// PolicyStream serves playback bytes: ready clips only, for everyone.
	// Its not-ready denial says "Clip not ready".
	PolicyStream
	// PolicyOwnerAsset serves thumbnails, downloads, and the owner-only
	// original and waveform. Owners and admins may read clips in any status.
	PolicyOwnerAsset
)

func (p Policy) ownerMayReadUnready() bool {
	return p == PolicyMetadata || p == PolicyOwnerAsset
}

func (p Policy) notReadyMessage() string {
	if p == PolicyStream {
		return "Clip not ready"
	}
	return "Not found"
}

// Decision is a granted access: whether the viewer is the clip's owner or an
// admin. Both require an active account.
type Decision struct {
	IsOwner bool
	IsAdmin bool
}

// Subject is what a policy needs to know about a clip.
type Subject struct {
	AuthorID       string
	Privacy        string
	Status         string
	AuthorDisabled bool
}

// Evaluate applies a policy. Public clips are discoverable, unlisted clips
// are reachable by anyone with the id, and private clips are owner/admin
// only. A disabled author's clips are hidden from everyone else. Readiness
// stays policy specific so owners can still manage in-flight uploads.
// viewer is the session's account, nil when signed out; a disabled account
// counts as no owner or admin rights. Every denial is a 404, so a client
// cannot probe for clips it may not see. Blocks are not considered.
func Evaluate(policy Policy, viewer *auth.User, subject Subject) (Decision, error) {
	active := viewer != nil && viewer.Active()
	isOwner := active && viewer.ID == subject.AuthorID
	isAdmin := active && viewer.IsAdmin()
	bypass := isOwner || isAdmin

	if subject.AuthorDisabled && !bypass {
		return Decision{}, httpx.NotFound()
	}
	if subject.Privacy == PrivacyPrivate && !bypass {
		return Decision{}, httpx.NotFound()
	}
	if subject.Status != StatusReady && !(policy.ownerMayReadUnready() && bypass) {
		return Decision{}, httpx.NotFound(policy.notReadyMessage())
	}
	return Decision{IsOwner: isOwner, IsAdmin: isAdmin}, nil
}

// subject returns the policy inputs of a loaded clip.
func (c *Clip) subject() Subject {
	return Subject{AuthorID: c.AuthorID, Privacy: c.Privacy, Status: c.Status, AuthorDisabled: c.authorDisabled}
}

// Media is the server-side view of a clip that media routes serve from,
// with the viewer's granted access.
type Media struct {
	ID                string
	AuthorID          string
	Title             string
	MediaKind         string
	Privacy           string
	Status            string
	SourceKey         *string
	SourceContentType *string
	CutKey            *string
	CutCodecs         *string
	WaveformKey       *string
	ThumbKey          *string
	Decision
}

// CanManage reports whether the viewer owns the clip or is an admin; the
// original and waveform routes serve only them.
func (m *Media) CanManage() bool { return m.IsOwner || m.IsAdmin }

// Playback returns the default playback file: the trim cut when there is
// one, else the stored source. ok is false while nothing is committed.
func (m *Media) Playback() (Asset, bool) {
	return playbackAsset(m.SourceKey, m.SourceContentType, m.CutKey)
}

// Original returns the uncut stored source, which the owner's trim editor
// needs to expand a previous cut.
func (m *Media) Original() (Asset, bool) {
	if m.SourceKey == nil || m.SourceContentType == nil || *m.SourceContentType == "" {
		return Asset{}, false
	}
	return Asset{Key: *m.SourceKey, ContentType: *m.SourceContentType}, true
}

// Waveform returns the compact uncut source audio for the trim editor.
func (m *Media) Waveform() (Asset, bool) {
	if m.WaveformKey == nil {
		return Asset{}, false
	}
	return Asset{Key: *m.WaveformKey, ContentType: "audio/mp4"}, true
}

// CacheControl is the Cache-Control for this clip's playback bytes,
// downloads and renditions.
func (m *Media) CacheControl() string { return MediaCacheControl(m.Privacy) }

// ThumbnailCacheControl is the Cache-Control for this clip's thumbnail.
func (m *Media) ThumbnailCacheControl() string { return ThumbnailCacheControl(m.Privacy, m.Status) }

// DownloadFilename is the attachment name for this clip's download.
func (m *Media) DownloadFilename() string {
	return DownloadFilename(m.ID, m.Title, m.SourceContentType)
}

// MediaRendition is one committed rendition with its storage key.
type MediaRendition struct {
	Name   string
	OG     bool
	Height int32
	Width  int32
	FPS    int32
	Key    string
	Codecs string
}

// Asset returns the rendition's MP4.
func (r *MediaRendition) Asset() Asset { return Asset{Key: r.Key, ContentType: "video/mp4"} }

const mediaColumns = `c.id, c.author_id, c.title, c.media_kind, c.privacy, c.status,
	c.source_key, c.source_content_type, c.cut_key, c.cut_codecs, c.waveform_key, c.thumb_key,
	u.disabled_at is not null`

func mediaTargets(m *Media, authorDisabled *bool) []any {
	return []any{
		&m.ID, &m.AuthorID, &m.Title, &m.MediaKind, &m.Privacy, &m.Status,
		&m.SourceKey, &m.SourceContentType, &m.CutKey, &m.CutCodecs, &m.WaveformKey, &m.ThumbKey,
		authorDisabled,
	}
}

// Access loads the clip's media row and applies policy for viewer (nil when
// signed out) in one query. A missing or hidden clip is a 404 *httpx.Error.
func (s *Store) Access(ctx context.Context, clipID string, viewer *auth.User, policy Policy) (*Media, error) {
	if !httpx.IsUUID(clipID) {
		return nil, httpx.NotFound()
	}
	var m Media
	var authorDisabled bool
	err := s.q.QueryRow(ctx,
		`select `+mediaColumns+`
		 from clip c join "user" u on u.id = c.author_id
		 where c.id = $1`, clipID,
	).Scan(mediaTargets(&m, &authorDisabled)...)
	if db.IsNoRows(err) {
		return nil, httpx.NotFound()
	}
	if err != nil {
		return nil, fmt.Errorf("load clip media %s: %w", clipID, err)
	}
	decision, err := Evaluate(policy, viewer, Subject{
		AuthorID: m.AuthorID, Privacy: m.Privacy, Status: m.Status, AuthorDisabled: authorDisabled,
	})
	if err != nil {
		return nil, err
	}
	m.Decision = decision
	return &m, nil
}

// AccessRendition is Access plus the named rendition, in one query. A clip
// the viewer may see without that rendition is a 404 "Rendition
// unavailable".
func (s *Store) AccessRendition(ctx context.Context, clipID, name string, viewer *auth.User, policy Policy) (*Media, *MediaRendition, error) {
	if !httpx.IsUUID(clipID) {
		return nil, nil, httpx.NotFound()
	}
	var m Media
	var authorDisabled bool
	var r struct {
		Name               *string
		OG                 *bool
		Height, Width, FPS *int32
		Key, Codecs        *string
	}
	targets := append(mediaTargets(&m, &authorDisabled), &r.Name, &r.OG, &r.Height, &r.Width, &r.FPS, &r.Key, &r.Codecs)
	err := s.q.QueryRow(ctx,
		`select `+mediaColumns+`, r.name, r.is_og, r.height, r.width, r.fps, r.storage_key, r.codecs
		 from clip c join "user" u on u.id = c.author_id
		 left join clip_rendition r on r.clip_id = c.id and r.name = $2
		 where c.id = $1`, clipID, name,
	).Scan(targets...)
	if db.IsNoRows(err) {
		return nil, nil, httpx.NotFound()
	}
	if err != nil {
		return nil, nil, fmt.Errorf("load clip rendition %s/%s: %w", clipID, name, err)
	}
	decision, err := Evaluate(policy, viewer, Subject{
		AuthorID: m.AuthorID, Privacy: m.Privacy, Status: m.Status, AuthorDisabled: authorDisabled,
	})
	if err != nil {
		return nil, nil, err
	}
	m.Decision = decision
	if r.Name == nil {
		return &m, nil, httpx.NotFound("Rendition unavailable")
	}
	return &m, &MediaRendition{
		Name: *r.Name, OG: *r.OG, Height: *r.Height, Width: *r.Width, FPS: *r.FPS, Key: *r.Key, Codecs: *r.Codecs,
	}, nil
}

// Renditions returns a clip's committed renditions, highest tier first
// (height, then fps, then name for a stable order).
func Renditions(ctx context.Context, q db.Querier, clipID string) ([]MediaRendition, error) {
	rows, err := q.Query(ctx,
		`select name, is_og, height, width, fps, storage_key, codecs
		 from clip_rendition where clip_id = $1
		 order by height desc, fps desc, name`, clipID)
	if err != nil {
		return nil, fmt.Errorf("list renditions of %s: %w", clipID, err)
	}
	defer rows.Close()
	var out []MediaRendition
	for rows.Next() {
		var r MediaRendition
		if err := rows.Scan(&r.Name, &r.OG, &r.Height, &r.Width, &r.FPS, &r.Key, &r.Codecs); err != nil {
			return nil, err
		}
		out = append(out, r)
	}
	return out, rows.Err()
}
