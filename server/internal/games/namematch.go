package games

import (
	"strings"
	"unicode"

	"golang.org/x/text/unicode/norm"

	"github.com/zekurio/alloy/server/internal/httpx"
)

// uniqueLookupNames trims names, drops blank ones and de-duplicates them by
// exact key, keeping the first spelling, up to max names.
func uniqueLookupNames(names []string, max int) []string {
	seen := make(map[string]struct{}, len(names))
	out := make([]string, 0, min(len(names), max))
	for _, name := range names {
		trimmed := httpx.JSTrim(name)
		if trimmed == "" {
			continue
		}
		key := exactNameKey(trimmed)
		if _, dup := seen[key]; dup {
			continue
		}
		seen[key] = struct{}{}
		out = append(out, trimmed)
		if len(out) >= max {
			break
		}
	}
	return out
}

// exactNameKey compares names case-insensitively, ignoring surrounding
// whitespace.
func exactNameKey(name string) string {
	return strings.ToLower(httpx.JSTrim(name))
}

// normalizedNameKey compares names loosely: compatibility-normalized (NFKC),
// ™®© dropped, every run of characters that are not letters or digits turned
// into one space, lowercased. "DOOM: Eternal™" and "doom eternal" match.
func normalizedNameKey(name string) string {
	var b strings.Builder
	pendingSpace := false
	for _, r := range norm.NFKC.String(name) {
		switch {
		case r == '™' || r == '®' || r == '©':
			continue
		case unicode.IsLetter(r) || unicode.IsNumber(r):
			if pendingSpace && b.Len() > 0 {
				b.WriteByte(' ')
			}
			pendingSpace = false
			b.WriteRune(r)
		default:
			pendingSpace = true
		}
	}
	return strings.ToLower(b.String())
}
