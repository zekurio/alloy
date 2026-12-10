package games

import (
	"strings"
	"unicode"

	"golang.org/x/text/unicode/norm"
)

// uniqueLookupNames trims names, drops blank ones and de-duplicates them by
// exact key, keeping the first spelling, up to max names.
func uniqueLookupNames(names []string, max int) []string {
	seen := make(map[string]struct{}, len(names))
	out := make([]string, 0, min(len(names), max))
	for _, name := range names {
		trimmed := jsTrim(name)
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
	return strings.ToLower(jsTrim(name))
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

// jsTrim trims what JavaScript's String.prototype.trim trims: Unicode
// whitespace and the BOM, but not U+0085 (Go's unicode.IsSpace includes it).
func jsTrim(s string) string {
	return strings.TrimFunc(s, func(r rune) bool {
		return r == 0xFEFF || (r != '\u0085' && unicode.IsSpace(r))
	})
}
