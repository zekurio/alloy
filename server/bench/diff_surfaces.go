package main

import (
	"fmt"
	"net/http"
	"net/url"
	"sort"
	"strings"
	"sync"
	"time"
)

// Surface catalogue. Each surface pairs a legacy route
// (packages/server/src/routes) with its v1 operation (api/openapi.yaml) and
// maps both answers to one normalised form. What the mappings absorb is the
// wire change the spec makes on purpose:
//
//   - list envelopes: legacy bare arrays, {creators}, {games}, {tags},
//     {users} become {items, nextCursor}; legacy offset paging becomes
//     opaque cursors (api/README.md "Lists"). The walker follows each
//     side's own paging to exhaustion and compares the concatenation.
//   - error bodies: legacy {error:"..."} becomes {error:{code,message}}
//     (README "Errors"); only statuses are compared, and v1 error bodies are
//     checked for the envelope.
//   - stored asset URLs: /api/assets/... becomes /api/v1/assets/...
//     (README "Legacy aliases", migration 0004).
//   - new URL shapes for clip media (getClip* operations).
//
// Everything else that differs is a finding, unless a rule in
// knownDifferences (bottom of this file) records why it is judged
// intentional although the spec does not say so.

const pageLimitFeed = 50

// jsonHeaders are compared on a sample of JSON reads: caching and the media
// type are behaviour too.
var jsonHeaders = []string{"Cache-Control", "Vary", "Content-Type", "Access-Control-Allow-Origin", "Access-Control-Allow-Credentials"}

type viewer struct {
	Label string
	Token string
}

func (c *checker) viewers() []viewer {
	tok := func(i int) string { return c.sess.Tokens[i] }
	return []viewer{
		{"anonymous", ""},
		{"admin bench_user_000", tok(0)},
		{"bench_user_001", tok(1)},
		{"bench_user_003 (game history)", tok(3)},
		{"bench_user_005 (author history)", tok(5)},
		{"bench_user_010 (blocks 100)", tok(10)},
		{"disabled diff_disabled_user", c.fx.DisabledToken},
		{"Diff_MixedCase", c.fx.MixedToken},
	}
}

func (c *checker) runSurfaces() {
	jobs := []func(){}
	add := func(f func()) { jobs = append(jobs, f) }
	c.feedSurfaces(add)
	c.discoverySurfaces(add)
	c.profileSurfaces(add)
	c.clipDetailSurfaces(add)
	c.mediaSurfaces(add)
	c.accountSurfaces(add)
	c.adminSurfaces(add)

	// A small pool: the Node server is single-threaded, and a modest
	// overlap keeps the locked run short without starving it.
	work := make(chan func())
	var wg sync.WaitGroup
	for i := 0; i < 4; i++ {
		wg.Add(1)
		go func() {
			defer wg.Done()
			for f := range work {
				f()
			}
		}()
	}
	for _, f := range jobs {
		work <- f
	}
	close(work)
	wg.Wait()
}

// ---- mapping helpers -------------------------------------------------------

// fixAssetURLs rewrites legacy stored asset URLs to their v1 form.
func fixAssetURLs(v any) any {
	switch t := v.(type) {
	case map[string]any:
		out := make(map[string]any, len(t))
		for k, x := range t {
			out[k] = fixAssetURLs(x)
		}
		return out
	case []any:
		out := make([]any, len(t))
		for i, x := range t {
			out[i] = fixAssetURLs(x)
		}
		return out
	case string:
		if strings.Contains(t, "/api/assets/") {
			return strings.Replace(t, "/api/assets/", "/api/v1/assets/", 1)
		}
		return t
	}
	return v
}

func field(key string) func(any) any {
	return func(body any) any {
		if m, ok := body.(map[string]any); ok {
			return m[key]
		}
		return nil
	}
}

func str(m any, key string) string {
	if mm, ok := m.(map[string]any); ok {
		if s, ok := mm[key].(string); ok {
			return s
		}
		if v, ok := mm[key]; ok && v != nil {
			return compact(v)
		}
	}
	return ""
}

// q builds path?k=v&... in the given order, skipping empty values.
func q(path string, kv ...string) string {
	var parts []string
	for i := 0; i+1 < len(kv); i += 2 {
		if kv[i+1] == "" {
			continue
		}
		parts = append(parts, url.QueryEscape(kv[i])+"="+url.QueryEscape(kv[i+1]))
	}
	if len(parts) == 0 {
		return path
	}
	return path + "?" + strings.Join(parts, "&")
}

func idTie(keys ...string) func(any) string {
	return func(item any) string {
		parts := make([]string, len(keys))
		for i, k := range keys {
			parts[i] = str(item, k)
		}
		return strings.Join(parts, "\x00")
	}
}

// ---- feed ------------------------------------------------------------------

func (c *checker) feedSurfaces(add func(func())) {
	clipList := func(surface, label, nodePath, goPath string, v viewer, limit int) listCase {
		return listCase{
			Surface: surface, Case: label + " viewer=" + v.Label,
			Node:    reqSpec{Path: nodePath, Token: v.Token},
			Go:      reqSpec{Path: goPath, Token: v.Token},
			NodeP:   pager{Style: styleCursor, ItemsKey: "items", Limit: limit},
			GoP:     pager{Style: styleCursor, ItemsKey: "items", Limit: limit},
			MapNode: fixAssetURLs, SamePages: true,
		}
	}
	lim := fmt.Sprint(pageLimitFeed)
	for _, sort := range []string{"recent", "top", "recommended"} {
		for _, media := range []string{"video", "image", "all"} {
			viewers := c.viewers()
			if media != "video" || sort != "recommended" {
				// Only the recommended feed reads the viewer; one signed-in
				// viewer is enough to show the others do not.
				viewers = viewers[:2]
			}
			for _, v := range viewers {
				sort, media, v := sort, media, v
				add(func() {
					c.compareList(clipList("feed", "sort="+sort+" media="+media, q("/api/feed", "sort", sort, "media", media, "limit", lim), q("/api/v1/feed", "sort", sort, "media", media, "limit", lim), v, pageLimitFeed))
				})
			}
		}
	}
	gameID := c.gameIDBySlug("bench-game-07")
	authorID := c.userIDByName("bench_user_007")
	excl := c.data.ClipIDs[0]
	for _, sort := range []string{"recent", "top", "recommended"} {
		for _, tc := range []struct{ label, game, author string }{
			{"filter=game bench-game-07", gameID, ""},
			{"filter=game uncategorised", "00000000-0000-4000-8000-000000000000", ""},
			{"filter=game custom", "d1ff0000-0000-4000-8000-000000000101", ""},
			{"filter=game bench-game-07 author bench_user_007", gameID, authorID},
		} {
			sort, tc := sort, tc
			add(func() {
				np := q("/api/feed", "filter", "game", "gameId", tc.game, "authorId", tc.author, "sort", sort, "limit", "20")
				gp := q("/api/v1/feed", "filter", "game", "gameId", tc.game, "authorId", tc.author, "sort", sort, "limit", "20")
				c.compareList(clipList("feed", tc.label+" sort="+sort, np, gp, c.viewers()[4], 20))
			})
		}
		sort := sort
		add(func() {
			c.compareList(clipList("feed", "excludeClipId sort="+sort, q("/api/feed", "sort", sort, "excludeClipId", excl, "limit", "20"), q("/api/v1/feed", "sort", sort, "excludeClipId", excl, "limit", "20"), viewer{"anonymous", ""}, 20))
		})
		// authorId without filter=game is ignored.
		add(func() {
			c.compareList(clipList("feed", "authorId without filter sort="+sort, q("/api/feed", "sort", sort, "authorId", authorID, "limit", "50"), q("/api/v1/feed", "sort", sort, "authorId", authorID, "limit", "50"), viewer{"anonymous", ""}, 50))
		})
	}
	// Validation and cursor errors.
	for _, tc := range []struct{ label, query string }{
		{"filter=game without gameId", "filter=game"},
		{"limit=0", "limit=0"},
		{"limit=51", "limit=51"},
		{"bad sort", "sort=hot"},
		{"bad media", "media=gif"},
		{"garbage cursor", "cursor=not-a-cursor"},
		{"gameId not uuid", "filter=game&gameId=abc"},
	} {
		tc := tc
		add(func() {
			c.compareStatus(statusCase{Surface: "feed", Case: tc.label,
				Node: reqSpec{Path: "/api/feed?" + tc.query}, Go: reqSpec{Path: "/api/v1/feed?" + tc.query}})
		})
	}
	// A top cursor replayed on recent is invalid.
	add(func() { c.crossSortCursor() })

	// Chips.
	for _, media := range []string{"video", "image", "all"} {
		for _, v := range c.viewers() {
			media, v := media, v
			add(func() {
				c.compareList(listCase{
					Surface: "feed_chips", Case: "media=" + media + " viewer=" + v.Label,
					Node:    reqSpec{Path: q("/api/feed/chips", "media", media, "limit", "40"), Token: v.Token},
					Go:      reqSpec{Path: q("/api/v1/feed/chips", "media", media, "limit", "40"), Token: v.Token},
					NodeP:   pager{Style: styleSingle, ItemsKey: "games"},
					GoP:     pager{Style: styleSingle, ItemsKey: "items"},
					MapNode: fixAssetURLs,
				})
			})
		}
	}
}

func (c *checker) crossSortCursor() {
	surface := "feed"
	if !c.report.enabled(surface) {
		return
	}
	ne, ge, err := c.pair(surface, reqSpec{Path: "/api/feed?sort=top&limit=5"}, reqSpec{Path: "/api/v1/feed?sort=top&limit=5"})
	if err != nil {
		c.report.errorf("feed cross-sort cursor: %v", err)
		return
	}
	nb, _ := decodeJSON(ne.Body)
	gb, _ := decodeJSON(ge.Body)
	nc, gc := str(nb, "nextCursor"), str(gb, "nextCursor")
	c.compareStatus(statusCase{Surface: surface, Case: "top cursor replayed on sort=recent",
		Node: reqSpec{Path: "/api/feed?sort=recent&cursor=" + url.QueryEscape(nc)},
		Go:   reqSpec{Path: "/api/v1/feed?sort=recent&cursor=" + url.QueryEscape(gc)}})
}

// ---- discovery: search, tags, games, users --------------------------------

func searchRank(item any, needle string) string {
	n := strings.ToLower(needle)
	has := func(s string) bool { return s != "" && strings.Contains(strings.ToLower(s), n) }
	game := ""
	if m, ok := item.(map[string]any); ok {
		if g, ok := m["gameRef"].(map[string]any); ok {
			game, _ = g["name"].(string)
		}
	}
	switch {
	case has(str(item, "title")):
		return "0"
	case has(str(item, "authorUsername")):
		return "1"
	case has(game) || has(str(item, "game")):
		return "2"
	case has(str(item, "description")):
		return "3"
	}
	return "4"
}

func (c *checker) discoverySurfaces(add func(func())) {
	queries := []string{
		"bench", "BENCH clip", "Clip 0042", "bench_user_017", "bench_user_1", "Bench Game 07",
		"zeppelin", "MiXeD", "mixedcase", "100%", "0% c", "%", "_", "r_s", "ch%u",
		"Snapshot", "description for clip 0007", "  padded clutch  ", "Ünïcode", "nothing-matches-this",
		"diff", "Diff Twin", "Custom",
	}
	for _, qs := range queries {
		for _, limit := range []string{"", "20"} {
			qs, limit := qs, limit
			add(func() { c.compareSearch(qs, limit) })
		}
	}
	for _, tc := range []struct{ label, query string }{
		{"empty q", "q="}, {"blank q", "q=%20%20"}, {"q too long", "q=" + strings.Repeat("a", 121)},
		{"limit=21", "q=bench&limit=21"}, {"no q", ""},
	} {
		tc := tc
		add(func() {
			c.compareStatus(statusCase{Surface: "search", Case: tc.label,
				Node: reqSpec{Path: "/api/search?" + tc.query}, Go: reqSpec{Path: "/api/v1/search?" + tc.query}})
		})
	}

	// listUsers (legacy /api/users/search).
	for _, qs := range []string{"bench_user_1", "BENCH_USER_10", "user_0", "_", "%", "mixed", "diff", "zzz", " bench_user_11 "} {
		for _, v := range c.viewers() {
			if v.Label != "anonymous" && v.Label != "bench_user_010 (blocks 100)" && v.Label != "admin bench_user_000" && !strings.HasPrefix(v.Label, "disabled") {
				continue
			}
			qs, v := qs, v
			add(func() {
				c.compareList(listCase{
					Surface: "users_search", Case: fmt.Sprintf("q=%q viewer=%s", qs, v.Label),
					Node:  reqSpec{Path: q("/api/users/search", "q", qs, "limit", "20"), Token: v.Token},
					Go:    reqSpec{Path: q("/api/v1/users", "q", qs, "limit", "20"), Token: v.Token},
					NodeP: pager{Style: styleSingle}, GoP: pager{Style: styleSingle, ItemsKey: "items"},
					MapNode: fixAssetURLs,
				})
			})
		}
	}

	add(func() {
		c.compareList(listCase{
			Surface: "users_search", Case: "default limit",
			Node:  reqSpec{Path: "/api/users/search?q=bench"},
			Go:    reqSpec{Path: "/api/v1/users?q=bench"},
			NodeP: pager{Style: styleSingle}, GoP: pager{Style: styleSingle, ItemsKey: "items"},
			MapNode: fixAssetURLs,
		})
		for _, bad := range []string{"q=", "q=%20", "q=" + strings.Repeat("a", 65), "q=a&limit=21"} {
			c.compareStatus(statusCase{Surface: "users_search", Case: bad,
				Node: reqSpec{Path: "/api/users/search?" + bad}, Go: reqSpec{Path: "/api/v1/users?" + bad}})
		}
	})

	// Tags.
	tags := append([]string{}, c.data.Tags...)
	tags = append(tags, "diff_fixture", "BENCH_TAG_01", "#bench_tag_02", "nosuchtag")
	for _, tag := range tags {
		for _, sort := range []string{"top", "recent"} {
			tag, sort := tag, sort
			esc := url.PathEscape(tag)
			add(func() {
				c.compareList(listCase{
					Surface: "tag_clips", Case: "tag=" + tag + " sort=" + sort,
					Node:    reqSpec{Path: q("/api/tags/"+esc+"/clips", "sort", sort, "limit", "40")},
					Go:      reqSpec{Path: q("/api/v1/tags/"+esc+"/clips", "sort", sort, "limit", "40")},
					NodeP:   pager{Style: styleCursor, ItemsKey: "items", Limit: 40},
					GoP:     pager{Style: styleCursor, ItemsKey: "items", Limit: 40},
					MapNode: fixAssetURLs, SamePages: true,
				})
			})
		}
		tag := tag
		add(func() {
			c.compareList(listCase{
				Surface: "tag_games", Case: "tag=" + tag,
				Node:    reqSpec{Path: "/api/tags/" + url.PathEscape(tag) + "/games"},
				Go:      reqSpec{Path: "/api/v1/tags/" + url.PathEscape(tag) + "/games"},
				NodeP:   pager{Style: styleSingle, ItemsKey: "games"},
				GoP:     pager{Style: styleSingle, ItemsKey: "items"},
				TopNode: field("clipCount"), TopGo: field("clipCount"),
				// Count desc, then name; the twin games share a name.
				Tie:     idTie("clipCount", "name"),
				MapNode: fixAssetURLs,
			})
		})
	}
	gameID := c.gameIDBySlug("bench-game-07")
	for _, tc := range []struct{ label, game string }{{"gameId bench-game-07", gameID}, {"gameId uncategorised placeholder", "00000000-0000-4000-8000-000000000000"}} {
		tc := tc
		add(func() {
			c.compareList(listCase{
				Surface: "tag_clips", Case: "tag=bench_tag_03 " + tc.label,
				Node:    reqSpec{Path: q("/api/tags/bench_tag_03/clips", "gameId", tc.game)},
				Go:      reqSpec{Path: q("/api/v1/tags/bench_tag_03/clips", "gameId", tc.game)},
				NodeP:   pager{Style: styleCursor, ItemsKey: "items", Limit: 50},
				GoP:     pager{Style: styleCursor, ItemsKey: "items", Limit: 50},
				MapNode: fixAssetURLs, SamePages: true,
			})
		})
	}
	for _, tc := range []string{"%21%21%21", "%23", strings.Repeat("a", 65)} {
		tc := tc
		add(func() {
			c.compareStatus(statusCase{Surface: "tag_clips", Case: "tag path " + tc,
				Node: reqSpec{Path: "/api/tags/" + tc + "/clips"}, Go: reqSpec{Path: "/api/v1/tags/" + tc + "/clips"}})
			c.compareStatus(statusCase{Surface: "tag_games", Case: "tag path " + tc,
				Node: reqSpec{Path: "/api/tags/" + tc + "/games"}, Go: reqSpec{Path: "/api/v1/tags/" + tc + "/games"}})
		})
	}
	for _, prefix := range []string{"bench", "bench_tag_1", "#BENCH_TAG_0", "b", "diff", "zzz", "!!!", "BENCH-TAG", "_"} {
		prefix := prefix
		add(func() {
			c.compareList(listCase{
				Surface: "tag_suggestions", Case: "q=" + prefix,
				Node:  reqSpec{Path: q("/api/tags", "q", prefix)},
				Go:    reqSpec{Path: q("/api/v1/tags", "q", prefix)},
				NodeP: pager{Style: styleSingle, ItemsKey: "tags"},
				GoP:   pager{Style: styleSingle, ItemsKey: "items"},
			})
		})
	}

	// Games directory, detail and creators.
	for _, media := range []string{"video", "image", "all"} {
		for _, limit := range []int{7, 100} {
			media, limit := media, limit
			add(func() {
				c.compareList(listCase{
					Surface: "games", Case: fmt.Sprintf("list media=%s limit=%d", media, limit),
					Node:  reqSpec{Path: q("/api/games", "media", media, "limit", fmt.Sprint(limit))},
					Go:    reqSpec{Path: q("/api/v1/games", "media", media, "limit", fmt.Sprint(limit))},
					NodeP: pager{Style: styleOffset, Limit: limit},
					GoP:   pager{Style: styleCursor, ItemsKey: "items", Limit: limit},
					// Legacy orders by count desc, name; equal pairs are left
					// to the database. The spec adds id asc.
					Tie:     idTie("clipCount", "name"),
					MapNode: fixAssetURLs, SamePages: true,
				})
			})
		}
	}
	slugs := append([]string{}, c.data.GameSlugs...)
	slugs = append(slugs, "uncategorised", "00000000-0000-4000-8000-000000000000", "diff-custom-game", "diff-empty-game", "diff-twin-a", "diff-twin-b", "no-such-game")
	for _, slug := range slugs {
		for _, media := range []string{"", "image", "all"} {
			if media != "" && !strings.HasPrefix(slug, "diff") && slug != "uncategorised" && slug != "bench-game-00" {
				continue
			}
			slug, media := slug, media
			add(func() {
				c.compareObject(objCase{Surface: "game_detail", Case: "slug=" + slug + " media=" + media,
					Node: reqSpec{Path: q("/api/games/"+slug, "media", media)}, Go: reqSpec{Path: q("/api/v1/games/"+slug, "media", media)},
					MapNode: fixAssetURLs, Headers: jsonHeaders})
				c.compareList(listCase{
					Surface: "game_creators", Case: "slug=" + slug + " media=" + media,
					Node:    reqSpec{Path: q("/api/games/"+slug+"/creators", "media", media, "limit", "24")},
					Go:      reqSpec{Path: q("/api/v1/games/"+slug+"/creators", "media", media, "limit", "24")},
					NodeP:   pager{Style: styleSingle, ItemsKey: "creators"},
					GoP:     pager{Style: styleSingle, ItemsKey: "items"},
					MapNode: fixAssetURLs,
				})
			})
		}
	}
	for _, slug := range []string{"Bench-Game-01", "bench_game", strings.Repeat("a", 65)} {
		slug := slug
		add(func() {
			c.compareStatus(statusCase{Surface: "game_detail", Case: "slug " + slug,
				Node: reqSpec{Path: "/api/games/" + slug}, Go: reqSpec{Path: "/api/v1/games/" + slug}})
		})
	}
	// Game clips are the feed with filter=game (covered under feed); the
	// game page also lists by tag, covered under tag_clips.
}

func (c *checker) compareSearch(qs, limit string) {
	surface := "search"
	if !c.report.enabled(surface) {
		return
	}
	c.report.countCase(surface)
	nr := reqSpec{Path: q("/api/search", "q", qs, "limit", limit)}
	gr := reqSpec{Path: q("/api/v1/search", "q", qs, "limit", limit)}
	ne, ge, err := c.pair(surface, nr, gr)
	base := finding{Surface: surface, Case: fmt.Sprintf("q=%q limit=%s", qs, limit), NodeReq: nr.String(), GoReq: gr.String()}
	if err != nil {
		c.report.errorf("search %s: %v", base.Case, err)
		return
	}
	if ne.Status != ge.Status || ne.Status != http.StatusOK {
		if ne.Status != ge.Status {
			f := base
			f.Kind = "status"
			f.Node, f.Go = fmt.Sprintf("%d %s", ne.Status, truncate(string(ne.Body), 200)), fmt.Sprintf("%d %s", ge.Status, truncate(string(ge.Body), 200))
			c.report.add(f)
		}
		return
	}
	nb, err1 := decodeJSON(ne.Body)
	gb, err2 := decodeJSON(ge.Body)
	if err1 != nil || err2 != nil {
		c.report.errorf("search %s: undecodable body", base.Case)
		return
	}
	lim := 8
	if limit != "" {
		lim = 20
	}
	needle := strings.TrimSpace(qs)
	groups := []struct {
		key string
		tie func(any) string
	}{
		// Clips: match rank, then publishedAt desc, "no further
		// tie-break" (spec), so equal (rank, publishedAt) runs are sets.
		{"clips", func(it any) string { return searchRank(it, needle) + "\x00" + str(it, "publishedAt") }},
		{"games", nil},
		{"users", nil},
	}
	for _, g := range groups {
		nItems, _ := field(g.key)(nb).([]any)
		gItems, _ := field(g.key)(gb).([]any)
		gbase := base
		gbase.Surface = "search." + g.key
		c.report.countCase(gbase.Surface)
		c.report.count(gbase.Surface, 1)
		// A truncated group may cut a tie run anywhere; drop that last run
		// from both sides before comparing membership.
		if g.tie != nil && len(nItems) == lim && len(nItems) > 0 {
			last := g.tie(nItems[len(nItems)-1])
			trim := func(items []any) []any {
				out := items[:0:0]
				for _, it := range items {
					if g.tie(it) != last {
						out = append(out, it)
					}
				}
				return out
			}
			nItems, gItems = trim(nItems), trim(gItems)
		}
		c.compareOrder(gbase, canonicalOrder(nItems, itemID, g.tie), canonicalOrder(gItems, itemID, g.tie))
		byID := map[string]any{}
		for _, it := range gItems {
			byID[itemID(it)] = it
		}
		for i, it := range nItems {
			gv, ok := byID[itemID(it)]
			if !ok {
				continue
			}
			var diffs []valueDiff
			diffValues("", "", fixAssetURLs(it), gv, compareOpts{}, &diffs)
			for _, d := range diffs {
				f := gbase
				f.Kind = "field"
				f.Field = d.Path
				f.Node = fmt.Sprintf("item %d (%s)%s = %s", i, itemID(it), d.At, compact(d.Node))
				f.Go = compact(d.Go)
				c.report.add(f)
			}
		}
	}
}

// ---- profiles --------------------------------------------------------------

func (c *checker) profileSurfaces(add func(func())) {
	names := []string{}
	for i := 0; i < 30; i++ {
		names = append(names, c.data.Usernames[i])
	}
	names = append(names, "BENCH_USER_002", "Bench_User_100", "diff_mixedcase", "Diff_MixedCase", "DIFF_MIXEDCASE",
		c.fx.DisabledUser, "me", "no_such_user", "bench_user_110")
	for _, name := range names {
		name := name
		add(func() {
			c.compareObject(objCase{Surface: "profile", Case: "username=" + name,
				Node: reqSpec{Path: "/api/users/" + url.PathEscape(name)}, Go: reqSpec{Path: "/api/v1/users/" + url.PathEscape(name)},
				MapNode: fixAssetURLs, Headers: jsonHeaders})
		})
	}
	relTargets := []string{"bench_user_000", "bench_user_001", "bench_user_003", "bench_user_100", "bench_user_110", "BENCH_USER_010", "Diff_MixedCase", c.fx.DisabledUser}
	for _, name := range relTargets {
		for _, v := range c.viewers() {
			name, v := name, v
			add(func() {
				c.compareObject(objCase{Surface: "profile_relationship", Case: "username=" + name + " viewer=" + v.Label,
					Node: reqSpec{Path: "/api/users/" + url.PathEscape(name) + "/viewer", Token: v.Token},
					Go:   reqSpec{Path: "/api/v1/users/" + url.PathEscape(name) + "/relationship", Token: v.Token}})
			})
		}
	}

	// Profile clips: owner vs other vs anonymous vs admin, every tab, sort
	// and media filter. Pages of 10 so boundaries are exercised.
	owners := []struct {
		name  string
		token string
	}{
		{"bench_user_001", c.sess.Tokens[1]},
		{"bench_user_002", c.sess.Tokens[2]},
		{"bench_user_000", c.sess.Tokens[0]},
		{"Diff_MixedCase", c.fx.MixedToken},
		{"bench_user_150", ""},
	}
	for _, o := range owners {
		viewers := []viewer{{"anonymous", ""}, {"other bench_user_005", c.sess.Tokens[5]}, {"admin bench_user_000", c.sess.Tokens[0]}}
		if o.token != "" {
			viewers = append(viewers, viewer{"owner", o.token})
		}
		for _, tab := range []string{"all", "tagged"} {
			for _, sort := range []string{"recent", "oldest", "views"} {
				for _, media := range []string{"all", "video", "image"} {
					if media != "all" && sort != "recent" {
						continue
					}
					for _, v := range viewers {
						o, tab, sort, media, v := o, tab, sort, media, v
						add(func() {
							c.compareList(listCase{
								Surface: "profile_clips", Case: fmt.Sprintf("user=%s tab=%s sort=%s media=%s viewer=%s", o.name, tab, sort, media, v.Label),
								Node:    reqSpec{Path: q("/api/users/"+o.name+"/media", "tab", tab, "sort", sort, "media", media, "limit", "10"), Token: v.Token},
								Go:      reqSpec{Path: q("/api/v1/users/"+o.name+"/clips", "tab", tab, "sort", sort, "media", media, "limit", "10"), Token: v.Token},
								NodeP:   pager{Style: styleOffset, Limit: 10},
								GoP:     pager{Style: styleCursor, ItemsKey: "items", Limit: 10},
								MapNode: fixAssetURLs, SamePages: true,
							})
						})
					}
				}
			}
		}
		o := o
		add(func() {
			game := c.firstGameOf(o.name)
			c.compareList(listCase{
				Surface: "profile_clips", Case: "user=" + o.name + " game=" + game,
				Node:    reqSpec{Path: q("/api/users/"+o.name+"/media", "game", game, "limit", "10")},
				Go:      reqSpec{Path: q("/api/v1/users/"+o.name+"/clips", "game", game, "limit", "10")},
				NodeP:   pager{Style: styleOffset, Limit: 10},
				GoP:     pager{Style: styleCursor, ItemsKey: "items", Limit: 10},
				MapNode: fixAssetURLs, SamePages: true,
			})
		})
		for _, v := range viewers {
			v := v
			add(func() {
				c.compareList(listCase{
					Surface: "profile_games", Case: "user=" + o.name + " viewer=" + v.Label,
					Node:    reqSpec{Path: q("/api/users/"+o.name+"/games", "limit", "5"), Token: v.Token},
					Go:      reqSpec{Path: q("/api/v1/users/"+o.name+"/games", "limit", "5"), Token: v.Token},
					NodeP:   pager{Style: styleOffset, Limit: 5},
					GoP:     pager{Style: styleCursor, ItemsKey: "items", Limit: 5},
					MapNode: fixAssetURLs, SamePages: true,
				})
			})
		}
	}
	for _, tc := range []struct{ label, node, goPath string }{
		{"disabled user clips", "/api/users/" + c.fx.DisabledUser + "/media", "/api/v1/users/" + c.fx.DisabledUser + "/clips"},
		{"unknown user clips", "/api/users/no_such_user/media", "/api/v1/users/no_such_user/clips"},
		{"unknown user games", "/api/users/no_such_user/games", "/api/v1/users/no_such_user/games"},
		{"bad sort", "/api/users/bench_user_001/media?sort=top", "/api/v1/users/bench_user_001/clips?sort=top"},
		{"limit 51", "/api/users/bench_user_001/media?limit=51", "/api/v1/users/bench_user_001/clips?limit=51"},
		{"games limit 49", "/api/users/bench_user_001/games?limit=49", "/api/v1/users/bench_user_001/games?limit=49"},
	} {
		tc := tc
		add(func() {
			c.compareStatus(statusCase{Surface: "profile_clips", Case: tc.label, Node: reqSpec{Path: tc.node}, Go: reqSpec{Path: tc.goPath}})
		})
	}
}

// ---- clip detail -----------------------------------------------------------

func (c *checker) clipCases() []struct {
	label string
	id    string
	owner string
} {
	type cc = struct {
		label string
		id    string
		owner string
	}
	var out []cc
	for i := 0; i < 40; i++ {
		id := c.data.ClipIDs[i*len(c.data.ClipIDs)/40]
		out = append(out, cc{"public video", id, ""})
	}
	pick := func(label string, ids []string, n int) {
		for i := 0; i < n && i < len(ids); i++ {
			id := ids[i*len(ids)/n]
			out = append(out, cc{label, id, c.fx.PrivateOwner[id]})
		}
	}
	pick("unlisted", c.fx.UnlistedClips, 6)
	pick("private", c.fx.PrivateClips, 6)
	pick("pending", c.fx.PendingClips, 4)
	pick("failed", c.fx.FailedClips, 4)
	pick("image", c.fx.ImageClips, 6)
	titles := make([]string, 0, len(c.fx.Clips))
	for t := range c.fx.Clips {
		titles = append(titles, t)
	}
	sort.Strings(titles)
	for _, t := range titles {
		id := c.fx.Clips[t]
		owner := c.fx.PrivateOwner[id]
		out = append(out, cc{"fixture: " + t, id, owner})
	}
	// Owner sessions exist for bench_user_000-019 and the fixture users;
	// add clips owned by session holders so "owner" is exercised.
	extra := 0
	for _, id := range append(append([]string{}, c.fx.PendingClips...), c.fx.UnlistedClips...) {
		owner := c.fx.PrivateOwner[id]
		if c.tokenFor(owner) != "" && owner != "bench_user_000" {
			out = append(out, cc{"owned by a session holder", id, owner})
			extra++
			if extra == 8 {
				break
			}
		}
	}
	return out
}

func (c *checker) tokenFor(username string) string {
	for i, u := range c.sess.Users {
		if u == username {
			return c.sess.Tokens[i]
		}
	}
	switch username {
	case c.fx.DisabledUser:
		return c.fx.DisabledToken
	case c.fx.MixedCaseUser:
		return c.fx.MixedToken
	}
	return ""
}

func (c *checker) clipViewers(owner string) []viewer {
	vs := []viewer{{"anonymous", ""}, {"other bench_user_005", c.sess.Tokens[5]}, {"admin", c.sess.Tokens[0]}}
	if tok := c.tokenFor(owner); tok != "" && owner != "bench_user_000" && owner != "bench_user_005" {
		vs = append(vs, viewer{"owner " + owner, tok})
	}
	return vs
}

func (c *checker) clipDetailSurfaces(add func(func())) {
	for _, cc := range c.clipCases() {
		cc := cc
		for _, v := range c.clipViewers(cc.owner) {
			v := v
			add(func() {
				c.compareObject(objCase{Surface: "clip_detail", Case: cc.label + " viewer=" + v.Label,
					Node: reqSpec{Path: "/api/clips/" + cc.id, Token: v.Token}, Go: reqSpec{Path: "/api/v1/clips/" + cc.id, Token: v.Token},
					MapNode: fixAssetURLs, Headers: jsonHeaders})
			})
		}
	}
	// The disabled author's clips: the author's own (disabled) session is
	// not "owner" in the spec's sense.
	for _, id := range []string{"d1ff0000-0000-4000-8000-00000000c001", "d1ff0000-0000-4000-8000-00000000c002"} {
		id := id
		add(func() {
			c.compareObject(objCase{Surface: "clip_detail", Case: "disabled author's clip viewer=disabled author",
				Node: reqSpec{Path: "/api/clips/" + id, Token: c.fx.DisabledToken}, Go: reqSpec{Path: "/api/v1/clips/" + id, Token: c.fx.DisabledToken},
				MapNode: fixAssetURLs})
		})
	}
	for _, tc := range []struct{ label, id string }{
		{"unknown uuid", "00000000-0000-4000-8000-0000000000ff"},
		{"not a uuid", "not-a-uuid"},
		{"uppercase uuid", strings.ToUpper(c.data.ClipIDs[3])},
	} {
		tc := tc
		add(func() {
			c.compareObject(objCase{Surface: "clip_detail", Case: tc.label,
				Node: reqSpec{Path: "/api/clips/" + tc.id}, Go: reqSpec{Path: "/api/v1/clips/" + tc.id}, MapNode: fixAssetURLs})
		})
	}
}

// ---- media -----------------------------------------------------------------

func (c *checker) mediaSurfaces(add func(func())) {
	for i, cc := range c.clipCases() {
		cc := cc
		viewers := c.clipViewers(cc.owner)
		// Public videos share one access path; the full range and
		// conditional matrix runs on every eighth, the rest get the plain
		// reads anonymously. Every other clip gets the full matrix for every
		// viewer.
		full := cc.label != "public video" || i%8 == 0
		if !full {
			viewers = viewers[:1]
		}
		for _, v := range viewers {
			v := v
			add(func() { c.mediaForClip(cc.label, cc.id, v, full) })
		}
	}
	add(func() {
		for _, tc := range []struct{ label, id string }{{"unknown uuid", "00000000-0000-4000-8000-0000000000ff"}, {"not a uuid", "nope"}} {
			for _, kind := range []string{"thumbnail", "source", "original", "rendition", "download"} {
				np, gp := mediaPaths(kind, tc.id, "720p")
				c.compareStatus(statusCase{Surface: "media_" + kind, Case: tc.label, Node: reqSpec{Path: np}, Go: reqSpec{Path: gp}})
			}
		}
	})
}

func mediaPaths(kind, id, rendition string) (string, string) {
	switch kind {
	case "thumbnail":
		return "/api/clips/" + id + "/thumbnail", "/api/v1/clips/" + id + "/media/thumbnail"
	case "source":
		return "/api/clips/" + id + "/source/file", "/api/v1/clips/" + id + "/media/source"
	case "original":
		return "/api/clips/" + id + "/original/file", "/api/v1/clips/" + id + "/media/original"
	case "rendition":
		return "/api/clips/" + id + "/rendition/" + rendition + "/file.mp4", "/api/v1/clips/" + id + "/media/renditions/" + rendition
	case "download":
		return "/api/clips/" + id + "/download", "/api/v1/clips/" + id + "/media/download"
	case "waveform":
		return "/api/clips/" + id + "/waveform/file.m4a", "/api/v1/clips/" + id + "/media/waveform"
	}
	return "", ""
}

func (c *checker) mediaForClip(label, id string, v viewer, full bool) {
	caseLabel := label + " viewer=" + v.Label
	r := func(path string, headers map[string]string) reqSpec {
		return reqSpec{Path: path, Token: v.Token, Headers: headers}
	}
	m := func(surface, suffix, np, gp string, headers map[string]string) (int, int) {
		return c.compareMedia(mediaCase{Surface: surface, Case: caseLabel + suffix, Node: r(np, headers), Go: r(gp, headers)})
	}
	// denied: both servers refused the plain read the same way, so the
	// matrix of variants would only repeat that status.
	denied := func(ns, gs int) bool { return ns >= 400 && ns == gs }
	// Thumbnails: every width and a few Accept values. The legacy route
	// does not negotiate on Accept; the check shows whether Go does.
	np, gp := mediaPaths("thumbnail", id, "")
	thumbDenied := denied(m("media_thumbnail", "", np, gp, nil))
	for _, w := range []string{"", "320", "640", "1280", "999"} {
		if thumbDenied {
			break
		}
		accepts := []string{""}
		if full && (w == "" || w == "320") {
			accepts = []string{"", "image/webp,image/*", "image/avif,image/webp,*/*", "image/jpeg"}
		}
		for _, a := range accepts {
			if w == "" && a == "" {
				continue // the plain read above
			}
			var h map[string]string
			if a != "" {
				h = map[string]string{"Accept": a}
			}
			suffix := ""
			nq, gq := np, gp
			if w != "" {
				nq, gq = np+"?w="+w, gp+"?w="+w
				suffix = " w=" + w
			}
			if a != "" {
				suffix += " accept=" + a
			}
			m("media_thumbnail", suffix, nq, gq, h)
		}
	}
	// Conditional thumbnail: the ETag Node sent, replayed to both.
	if ex, err := c.single("media_thumbnail", c.node, r(np+"?w=320", nil)); err == nil && !thumbDenied && ex.Header.Get("ETag") != "" {
		etag := ex.Header.Get("ETag")
		m("media_thumbnail", " w=320 If-None-Match=etag", np+"?w=320", gp+"?w=320", map[string]string{"If-None-Match": etag})
		m("media_thumbnail", " w=320 If-None-Match=W/etag", np+"?w=320", gp+"?w=320", map[string]string{"If-None-Match": "W/" + etag})
		m("media_thumbnail", " If-None-Match=*", np, gp, map[string]string{"If-None-Match": "*"})
	}
	c.compareMedia(mediaCase{Surface: "media_thumbnail", Case: caseLabel + " HEAD",
		Node: reqSpec{Method: http.MethodHead, Path: np, Token: v.Token}, Go: reqSpec{Method: http.MethodHead, Path: gp, Token: v.Token}})

	ranges := []string{"", "bytes=0-1023", "bytes=100-", "bytes=-500", "bytes=0-99999999", "bytes=99999999-", "bytes=5-2", "bytes=-0", "bytes=0-1,5-6", "items=0-5", " bytes=0-10 "}
	if !full {
		ranges = []string{"", "bytes=0-1023"}
	}
	for _, kind := range []string{"source", "rendition", "original"} {
		names := []string{""}
		if kind == "rendition" {
			names = []string{"720p", "1080p", "480p"}
		}
		for _, name := range names {
			np, gp := mediaPaths(kind, id, name)
			rs := ranges
			if name == "1080p" || name == "480p" {
				rs = []string{"", "bytes=0-1023"}
			}
			if denied(m("media_"+kind, " "+name, np, gp, nil)) {
				continue
			}
			for _, rg := range rs {
				if rg == "" {
					continue
				}
				m("media_"+kind, " "+name+" Range="+rg, np, gp, map[string]string{"Range": rg})
			}
			// Conditionals use Node's validators.
			if !full {
				continue
			}
			if ex, err := c.single("media_"+kind, c.node, r(np, nil)); err == nil && ex.Status == http.StatusOK {
				etag, lm := ex.Header.Get("ETag"), ex.Header.Get("Last-Modified")
				m("media_"+kind, " "+name+" If-None-Match=etag", np, gp, map[string]string{"If-None-Match": etag})
				m("media_"+kind, " "+name+" If-None-Match=other,etag", np, gp, map[string]string{"If-None-Match": `"other", ` + etag})
				m("media_"+kind, " "+name+" Range+If-Range=etag", np, gp, map[string]string{"Range": "bytes=0-99", "If-Range": etag})
				m("media_"+kind, " "+name+" Range+If-Range=Last-Modified", np, gp, map[string]string{"Range": "bytes=0-99", "If-Range": lm})
				m("media_"+kind, " "+name+" Range+If-Range=stale", np, gp, map[string]string{"Range": "bytes=0-99", "If-Range": `"stale"`})
				c.compareMedia(mediaCase{Surface: "media_" + kind, Case: caseLabel + " " + name + " HEAD",
					Node: reqSpec{Method: http.MethodHead, Path: np, Token: v.Token}, Go: reqSpec{Method: http.MethodHead, Path: gp, Token: v.Token}})
			}
		}
	}
	np, gp = mediaPaths("download", id, "")
	if !denied(m("media_download", "", np, gp, nil)) {
		m("media_download", " Range ignored", np, gp, map[string]string{"Range": "bytes=0-10"})
	}
	np, gp = mediaPaths("waveform", id, "")
	m("media_waveform", "", np, gp, nil)

	// Legacy aliases on the Go server answer exactly like the v1 operation;
	// compare them with Node's same URL.
	if !full {
		return
	}
	for _, kind := range []string{"thumbnail", "source", "rendition"} {
		np, _ := mediaPaths(kind, id, "720p")
		c.compareMedia(mediaCase{Surface: "legacy_alias", Case: caseLabel + " " + kind, Node: r(np, nil), Go: r(np, nil)})
		c.compareMedia(mediaCase{Surface: "legacy_alias", Case: caseLabel + " " + kind + " Range", Node: r(np, map[string]string{"Range": "bytes=10-20"}), Go: r(np, map[string]string{"Range": "bytes=10-20"})})
	}
}

// ---- session, account and instance reads -----------------------------------

func (c *checker) accountSurfaces(add func(func())) {
	sessionOpts := compareOpts{
		// Seeded sessions last saw activity at seed time; the first request
		// of a run moves lastSeenAt/expiresAt/updatedAt to "now" on each
		// server separately, seconds apart.
		TimeTolerance: map[string]time.Duration{
			".session.lastSeenAt": 10 * time.Minute, ".session.expiresAt": 10 * time.Minute, ".session.updatedAt": 10 * time.Minute,
		},
	}
	tokens := []viewer{{"no cookie", ""}, {"unknown token", "not-a-real-session-token"}}
	tokens = append(tokens, c.viewers()[1:]...)
	for _, v := range tokens {
		v := v
		add(func() {
			c.compareObject(objCase{Surface: "session", Case: "viewer=" + v.Label,
				Node: reqSpec{Path: "/api/auth/session", Token: v.Token}, Go: reqSpec{Path: "/api/v1/auth/session", Token: v.Token},
				MapNode: fixAssetURLs, Opts: sessionOpts, Headers: []string{"Set-Cookie", "Cache-Control"}})
		})
	}
	add(func() {
		c.compareObject(objCase{Surface: "auth_config", Case: "public auth config",
			Node: reqSpec{Path: "/api/auth-config"}, Go: reqSpec{Path: "/api/v1/instance/auth"}, Headers: jsonHeaders})
		c.compareObject(objCase{Surface: "instance", Case: "server info",
			Node: reqSpec{Path: "/api/server-info"}, Go: reqSpec{Path: "/api/v1/instance"}, Headers: []string{"Cache-Control"}})
		c.compareObject(objCase{Surface: "setup", Case: "setup status",
			Node: reqSpec{Path: "/api/setup/status"}, Go: reqSpec{Path: "/api/v1/setup"}})
		// Backdrops are random per request: compare status, headers and
		// the shape (count) only.
		c.compareObject(objCase{Surface: "login_backdrops", Case: "backdrops",
			Node: reqSpec{Path: "/api/auth-config/backdrops"}, Go: reqSpec{Path: "/api/v1/instance/login-backdrops"},
			MapNode: func(b any) any { l, _ := field("clips")(b).([]any); return len(l) },
			MapGo:   func(b any) any { l, _ := field("items")(b).([]any); return len(l) },
			Headers: []string{"Cache-Control"}})
	})
	// CORS: the same reads with an Origin header, same-site (the public
	// URL), untrusted, and for media too.
	for _, origin := range []string{"https://alloy-diff.local", "https://elsewhere.example"} {
		origin := origin
		h := map[string]string{"Origin": origin}
		add(func() {
			for _, p := range [][2]string{
				{"/api/clips/" + c.data.ClipIDs[1], "/api/v1/clips/" + c.data.ClipIDs[1]},
				{"/api/feed?limit=3", "/api/v1/feed?limit=3"},
				{"/api/auth-config", "/api/v1/instance/auth"},
			} {
				c.compareObject(objCase{Surface: "cors", Case: "origin=" + origin,
					Node: reqSpec{Path: p[0], Headers: h}, Go: reqSpec{Path: p[1], Headers: h},
					MapNode: fixAssetURLs, Headers: jsonHeaders})
			}
			for _, kind := range []string{"thumbnail", "source", "rendition"} {
				np, gp := mediaPaths(kind, c.data.ClipIDs[1], "720p")
				c.compareMedia(mediaCase{Surface: "cors", Case: kind + " origin=" + origin,
					Node: reqSpec{Path: np, Headers: h}, Go: reqSpec{Path: gp, Headers: h}})
			}
		})
	}
	for _, v := range c.viewers() {
		v := v
		add(func() {
			c.compareObject(objCase{Surface: "me_storage", Case: "viewer=" + v.Label,
				Node: reqSpec{Path: "/api/users/me/storage", Token: v.Token}, Go: reqSpec{Path: "/api/v1/me/storage", Token: v.Token}})
		})
	}
	// oEmbed: public, unlisted, private, pending, a non-clip URL.
	ids := []string{c.data.ClipIDs[0], c.data.ClipIDs[100]}
	if len(c.fx.UnlistedClips) > 0 {
		ids = append(ids, c.fx.UnlistedClips[0])
	}
	if len(c.fx.PrivateClips) > 0 {
		ids = append(ids, c.fx.PrivateClips[0])
	}
	if len(c.fx.PendingClips) > 0 {
		ids = append(ids, c.fx.PendingClips[0])
	}
	ids = append(ids, "d1ff0000-0000-4000-8000-00000000c001")
	urls := []string{}
	for _, id := range ids {
		urls = append(urls, "https://alloy-diff.local/games/x/clips/"+id, "/games/whatever/clips/"+id+"/")
	}
	urls = append(urls, "https://evil.example/games/x/clips/"+ids[0], "/clips/"+ids[0], "/games/x/clips/not-a-uuid")
	for _, u := range urls {
		u := u
		add(func() {
			c.compareObject(objCase{Surface: "oembed", Case: "url=" + u,
				Node: reqSpec{Path: q("/api/oembed", "url", u)}, Go: reqSpec{Path: q("/api/v1/oembed", "url", u)},
				Headers: []string{"Cache-Control", "Content-Type"}})
		})
	}
	add(func() {
		c.compareStatus(statusCase{Surface: "oembed", Case: "format=xml",
			Node: reqSpec{Path: q("/api/oembed", "url", urls[0], "format", "xml")}, Go: reqSpec{Path: q("/api/v1/oembed", "url", urls[0], "format", "xml")}})
	})
}

// ---- admin -----------------------------------------------------------------

func (c *checker) adminSurfaces(add func(func())) {
	admin := c.sess.Tokens[0]
	for _, search := range []string{"", "bench_user_1", "BENCH_USER_01", "%", "_", "mixed", "diff", "zzz", " bench "} {
		search := search
		add(func() {
			c.compareList(listCase{
				Surface: "admin_users", Case: fmt.Sprintf("search=%q", search),
				Node:    reqSpec{Path: q("/api/admin/users", "limit", "37", "search", search), Token: admin},
				Go:      reqSpec{Path: q("/api/v1/admin/users", "limit", "37", "search", search), Token: admin},
				NodeP:   pager{Style: styleCursor, ItemsKey: "users", Limit: 37},
				GoP:     pager{Style: styleCursor, ItemsKey: "items", Limit: 37},
				TopNode: field("total"), TopGo: field("total"),
				MapNode: fixAssetURLs, SamePages: true,
			})
		})
	}
	for _, v := range []viewer{{"anonymous", ""}, {"non-admin", c.sess.Tokens[1]}, {"disabled", c.fx.DisabledToken}} {
		v := v
		add(func() {
			c.compareStatus(statusCase{Surface: "admin_users", Case: "viewer=" + v.Label,
				Node: reqSpec{Path: "/api/admin/users", Token: v.Token}, Go: reqSpec{Path: "/api/v1/admin/users", Token: v.Token}})
			c.compareStatus(statusCase{Surface: "admin_games", Case: "viewer=" + v.Label,
				Node: reqSpec{Path: "/api/admin/games", Token: v.Token}, Go: reqSpec{Path: "/api/v1/admin/games", Token: v.Token}})
		})
	}
	add(func() {
		c.compareStatus(statusCase{Surface: "admin_users", Case: "limit=101",
			Node: reqSpec{Path: "/api/admin/users?limit=101", Token: admin}, Go: reqSpec{Path: "/api/v1/admin/users?limit=101", Token: admin}})
		c.compareStatus(statusCase{Surface: "admin_users", Case: "garbage cursor",
			Node: reqSpec{Path: "/api/admin/users?cursor=zzz", Token: admin}, Go: reqSpec{Path: "/api/v1/admin/users?cursor=zzz", Token: admin}})
		c.compareList(listCase{
			Surface: "admin_games", Case: "all games",
			Node:  reqSpec{Path: "/api/admin/games", Token: admin},
			Go:    reqSpec{Path: "/api/v1/admin/games", Token: admin},
			NodeP: pager{Style: styleSingle}, GoP: pager{Style: styleSingle, ItemsKey: "items"},
			// Custom games first, then name; equal names are left to the
			// database by both.
			Tie:     idTie("source", "name"),
			MapNode: fixAssetURLs,
		})
	})
}

// ---- lookups ---------------------------------------------------------------

var lookupMu sync.Mutex
var lookupCache = map[string]string{}

// lookup answers a small question from the Node server once (game id by
// slug, user id by name, first game slug of a user).
func (c *checker) lookup(key string, f func() string) string {
	lookupMu.Lock()
	defer lookupMu.Unlock()
	if v, ok := lookupCache[key]; ok {
		return v
	}
	v := f()
	lookupCache[key] = v
	return v
}

func (c *checker) gameIDBySlug(slug string) string {
	return c.lookup("game:"+slug, func() string {
		ex, err := c.node.do(c.ctx, reqSpec{Path: "/api/games/" + slug})
		if err != nil {
			return ""
		}
		b, _ := decodeJSON(ex.Body)
		return str(b, "id")
	})
}

func (c *checker) userIDByName(name string) string {
	return c.lookup("user:"+name, func() string {
		ex, err := c.node.do(c.ctx, reqSpec{Path: "/api/users/" + name})
		if err != nil {
			return ""
		}
		b, _ := decodeJSON(ex.Body)
		u, _ := field("user")(b).(map[string]any)
		return str(u, "id")
	})
}

func (c *checker) firstGameOf(name string) string {
	return c.lookup("firstgame:"+name, func() string {
		ex, err := c.node.do(c.ctx, reqSpec{Path: "/api/users/" + name + "/games?limit=1"})
		if err != nil {
			return ""
		}
		b, _ := decodeJSON(ex.Body)
		if arr, ok := b.([]any); ok && len(arr) > 0 {
			return str(arr[0], "slug")
		}
		return "bench-game-01"
	})
}

// ---- differences judged intentional ---------------------------------------

type knownDiffRule struct {
	// Stated: the spec says so (an intended wire change the mappings
	// cannot express); otherwise a judgement, reported separately.
	Stated  bool
	Surface string // prefix match; "" matches all
	Kind    string
	Field   string // exact; "" matches all
	// NodeHas and GoHas, when set, must appear in that side's value.
	NodeHas string
	GoHas   string
	// ReqLacks, when set, must not appear in the Go request.
	ReqLacks string
	Reason   string
}

func (r knownDiffRule) match(f finding) bool {
	if r.Surface != "" && !strings.HasPrefix(f.Surface, r.Surface) {
		return false
	}
	if r.Kind != "" && r.Kind != f.Kind {
		return false
	}
	if r.Field != "" && r.Field != f.Field {
		return false
	}
	if r.NodeHas != "" && !strings.Contains(f.Node, r.NodeHas) {
		return false
	}
	if r.GoHas != "" && !strings.Contains(f.Go, r.GoHas) {
		return false
	}
	if r.ReqLacks != "" && strings.Contains(f.GoReq, r.ReqLacks) {
		return false
	}
	return true
}

func knownDifferences() []knownDiffRule {
	return []knownDiffRule{
		{Stated: true, Surface: "oembed", Kind: "status", NodeHas: "500 ", GoHas: "404 ",
			Reason: "getOEmbed: an id segment that is not a UUID is 404 (legacy crashed with 500)"},
		{Stated: true, Kind: "header", Field: "Vary", NodeHas: "Origin", ReqLacks: "[Origin:",
			Reason: "web-serving.md: Vary: Origin only on responses to requests that carry Origin (legacy hono cors adds it to every response)"},
		{Stated: true, Kind: "header", Field: "Access-Control-Allow-Credentials", NodeHas: "true", GoHas: "<absent>",
			Reason: "web-serving.md: CORS headers only for a trusted Origin (legacy hono cors sends Allow-Credentials on every response, inert without Allow-Origin)"},
		{Surface: "instance", Kind: "field", Field: ".version",
			Reason: "build stamp: the Node baseline is a release build, the Go binary is built from source without a version"},
		{Surface: "", Kind: "header", Field: "Content-Type", NodeHas: "application/json", GoHas: "application/json; charset=utf-8",
			Reason: "charset parameter on JSON responses; same media type and encoding"},
		{Surface: "admin_users", Kind: "status", NodeHas: "200 ", GoHas: "invalid_cursor",
			Reason: "listAdminUsers rejects an undecodable cursor with 400 invalid_cursor like every other list (README error table); legacy silently restarted at page one. The operation text does not say so."},
	}
}
