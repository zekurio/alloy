// Package instance holds the queries behind the public instance operations.
package instance

import (
	"context"
	"fmt"

	"github.com/jackc/pgx/v5"

	"github.com/zekurio/alloy/server/internal/clips"
	"github.com/zekurio/alloy/server/internal/db"
)

// LoginBackdropLimit is how many clips one backdrop request picks.
const LoginBackdropLimit = 32

// LoginBackdrop is a clip the login page shows as a backdrop (the
// LoginBackdropClip schema).
type LoginBackdrop struct {
	ID           string `json:"id"`
	ThumbVersion string `json:"thumbVersion"`
}

// LoginBackdrops picks a fresh random set of public, ready clips that have a
// thumbnail, by authors whose account is not disabled. The login page
// rotates through their thumbnails, loading each from the clip thumbnail
// endpoint; there is no server-side compositing or stored splash.
func LoginBackdrops(ctx context.Context, q db.Querier) ([]LoginBackdrop, error) {
	rows, err := q.Query(ctx,
		`select c.id::text, c.thumb_key
		 from clip c
		 join "user" u on u.id = c.author_id
		 where c.status = 'ready' and c.privacy = 'public'
		   and c.thumb_key is not null and u.disabled_at is null
		 order by random()
		 limit $1`, LoginBackdropLimit)
	if err != nil {
		return nil, fmt.Errorf("pick login backdrops: %w", err)
	}
	items, err := pgx.CollectRows(rows, func(row pgx.CollectableRow) (LoginBackdrop, error) {
		var id, thumbKey string
		if err := row.Scan(&id, &thumbKey); err != nil {
			return LoginBackdrop{}, err
		}
		return LoginBackdrop{ID: id, ThumbVersion: clips.AssetVersion(thumbKey)}, nil
	})
	if err != nil {
		return nil, fmt.Errorf("pick login backdrops: %w", err)
	}
	return items, nil
}
