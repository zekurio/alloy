package clipops

import (
	"context"
	"fmt"

	"github.com/zekurio/alloy/server/internal/auth"
	"github.com/zekurio/alloy/server/internal/db"
	"github.com/zekurio/alloy/server/internal/httpx"
)

// mutableClip is the part of a clip row the mutations decide on.
type mutableClip struct {
	ID               string
	AuthorID         string
	Status           string
	Privacy          string
	MediaKind        string
	SourceKey        *string
	SourceDurationMs *int32
	DurationMs       *int32
	TrimStartMs      *int32
	TrimEndMs        *int32
	CutKey           *string
	FailureReason    *string
}

// mutableRule says who may change a clip and in which statuses.
type mutableRule struct {
	allowAdmin bool
	// statuses, when set, are the only statuses the change accepts.
	statuses []string
}

// loadMutable reads the clip if viewer may change it: its author, or an
// admin when the rule allows. A missing clip is 404, someone else's 403, and
// a clip outside the rule's statuses 409 clip_state_conflict. viewer is the
// session's active account.
func loadMutable(ctx context.Context, q db.Querier, clipID string, viewer *auth.User, rule mutableRule) (*mutableClip, error) {
	var c mutableClip
	err := q.QueryRow(ctx, `
		select id, author_id, status, privacy, media_kind, source_key, source_duration_ms,
			duration_ms, trim_start_ms, trim_end_ms, cut_key, failure_reason
		from clip where id = $1`, clipID,
	).Scan(&c.ID, &c.AuthorID, &c.Status, &c.Privacy, &c.MediaKind, &c.SourceKey, &c.SourceDurationMs,
		&c.DurationMs, &c.TrimStartMs, &c.TrimEndMs, &c.CutKey, &c.FailureReason)
	if db.IsNoRows(err) {
		return nil, httpx.NotFound()
	}
	if err != nil {
		return nil, fmt.Errorf("load clip %s: %w", clipID, err)
	}
	if c.AuthorID != viewer.ID && !(rule.allowAdmin && viewer.IsAdmin()) {
		return nil, httpx.Forbidden()
	}
	if rule.statuses != nil {
		ok := false
		for _, status := range rule.statuses {
			ok = ok || status == c.Status
		}
		if !ok {
			return nil, errStateConflict(c.Status)
		}
	}
	return &c, nil
}

func errStateConflict(status string) *httpx.Error {
	return httpx.Conflict("Clip is already " + status).WithCode("clip_state_conflict")
}

func errBusy() *httpx.Error {
	return httpx.Conflict("Clip is already processing").WithCode("clip_busy")
}
