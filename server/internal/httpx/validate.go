package httpx

import (
	"crypto/rand"
	"encoding/hex"
	"net/http"
	"strconv"
	"strings"
)

// Validator collects the issues of one request part and turns them into a
// single validation_failed error, so a client sees every problem at once.
//
//	v := httpx.NewValidator("request body")
//	v.Check(len(body.Title) <= 100, "title", "Must be at most 100 characters")
//	if err := v.Err(); err != nil { return err }
type Validator struct {
	where  string
	issues []Issue
}

// NewValidator starts a validator for "request body", "query parameters" or
// "path parameters".
func NewValidator(where string) *Validator {
	return &Validator{where: where}
}

// Check records an issue when ok is false and returns ok.
func (v *Validator) Check(ok bool, path, message string) bool {
	if !ok {
		v.issues = append(v.issues, Issue{Path: path, Message: message})
	}
	return ok
}

// Add records an issue unconditionally.
func (v *Validator) Add(path, message string) {
	v.issues = append(v.issues, Issue{Path: path, Message: message})
}

// Err returns the validation error, or nil when nothing failed.
func (v *Validator) Err() error {
	if len(v.issues) == 0 {
		return nil
	}
	return ValidationFailed(v.where, v.issues...)
}

// IsUUID reports whether s is a canonical 8-4-4-4-12 uuid in either case.
// It runs on every request with an id in its path, so it checks bytes
// rather than running a regular expression.
func IsUUID(s string) bool {
	if len(s) != 36 {
		return false
	}
	for i := 0; i < 36; i++ {
		c := s[i]
		switch i {
		case 8, 13, 18, 23:
			if c != '-' {
				return false
			}
		default:
			if !('0' <= c && c <= '9' || 'a' <= c && c <= 'f' || 'A' <= c && c <= 'F') {
				return false
			}
		}
	}
	return true
}

// NewUUID returns a random version 4 uuid in its lowercase canonical form.
func NewUUID() string {
	var b [16]byte
	rand.Read(b[:]) //nolint:errcheck // never fails on supported platforms
	b[6] = b[6]&0x0f | 0x40
	b[8] = b[8]&0x3f | 0x80
	var out [36]byte
	hex.Encode(out[0:8], b[0:4])
	out[8] = '-'
	hex.Encode(out[9:13], b[4:6])
	out[13] = '-'
	hex.Encode(out[14:18], b[6:8])
	out[18] = '-'
	hex.Encode(out[19:23], b[8:10])
	out[23] = '-'
	hex.Encode(out[24:36], b[10:16])
	return string(out[:])
}

// PathUUID reads a uuid path parameter, lowercased. Postgres returns uuids
// lowercase, and in-process locks and maps key on the string, so an uppercase
// id from a request must not reach them as is. A malformed id is a 400.
func PathUUID(r *http.Request, name string) (string, error) {
	value := r.PathValue(name)
	if !IsUUID(value) {
		return "", ValidationFailed("path parameters", Issue{Path: name, Message: "Expected a UUID"})
	}
	return strings.ToLower(value), nil
}

// Query reads typed query parameters and collects their issues.
type Query struct {
	values map[string][]string
	v      *Validator
}

// NewQuery parses the request's query string.
func NewQuery(r *http.Request) *Query {
	return &Query{values: r.URL.Query(), v: NewValidator("query parameters")}
}

// Err returns the validation error for everything read so far.
func (q *Query) Err() error { return q.v.Err() }

// Validator exposes the underlying validator for cross-field rules.
func (q *Query) Validator() *Validator { return q.v }

// Has reports whether the parameter was sent with a non-empty value.
func (q *Query) Has(name string) bool {
	values := q.values[name]
	return len(values) > 0 && values[0] != ""
}

// String returns the parameter, or fallback when absent or empty.
func (q *Query) String(name, fallback string) string {
	if q.Has(name) {
		return q.values[name][0]
	}
	return fallback
}

// Int reads an integer within [low, high], or fallback when absent.
func (q *Query) Int(name string, fallback, low, high int) int {
	if !q.Has(name) {
		return fallback
	}
	value, err := strconv.Atoi(strings.TrimSpace(q.values[name][0]))
	if err != nil {
		q.v.Add(name, "Expected an integer")
		return fallback
	}
	if value < low || value > high {
		q.v.Add(name, "Must be between "+strconv.Itoa(low)+" and "+strconv.Itoa(high))
		return fallback
	}
	return value
}

// Limit reads the conventional `limit` parameter.
func (q *Query) Limit(fallback, max int) int {
	return q.Int("limit", fallback, 1, max)
}

// Enum reads a parameter that must be one of allowed, or fallback when
// absent.
func (q *Query) Enum(name, fallback string, allowed ...string) string {
	if !q.Has(name) {
		return fallback
	}
	value := q.values[name][0]
	for _, candidate := range allowed {
		if value == candidate {
			return value
		}
	}
	q.v.Add(name, "Must be one of: "+strings.Join(allowed, ", "))
	return fallback
}
