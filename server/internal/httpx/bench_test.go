package httpx

import (
	"net/http"
	"regexp"
	"testing"
	"time"
)

type benchWriter struct {
	header http.Header
	status int
}

func (w *benchWriter) Header() http.Header         { return w.header }
func (w *benchWriter) WriteHeader(status int)      { w.status = status }
func (w *benchWriter) Write(b []byte) (int, error) { return len(b), nil }

// A session-sized body: a handful of strings, nullables and timestamps.
type benchBody struct {
	ID          string  `json:"id"`
	Username    string  `json:"username"`
	DisplayName *string `json:"displayName"`
	Image       *string `json:"image"`
	Role        string  `json:"role"`
	CreatedAt   Time    `json:"createdAt"`
	UpdatedAt   Time    `json:"updatedAt"`
	ExpiresAt   Time    `json:"expiresAt"`
	LastSeenAt  *Time   `json:"lastSeenAt"`
}

func BenchmarkJSON(b *testing.B) {
	name := "Display Name"
	now := Time(time.Date(2026, 1, 31, 12, 0, 0, 123e6, time.UTC))
	body := benchBody{ID: "0e19dadd-934b-44e2-b1ce-ce7374c5760e", Username: "bench_user_000", DisplayName: &name,
		Role: "user", CreatedAt: now, UpdatedAt: now, ExpiresAt: now, LastSeenAt: &now}
	w := &benchWriter{}
	b.ReportAllocs()
	for b.Loop() {
		w.header = make(http.Header)
		if err := OK(w, body); err != nil {
			b.Fatal(err)
		}
	}
}

func TestIsUUIDMatchesPattern(t *testing.T) {
	pattern := regexp.MustCompile(`^[0-9a-fA-F]{8}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{12}$`)
	inputs := []string{
		"", "0e19dadd-934b-44e2-b1ce-ce7374c5760e", "0E19DADD-934B-44E2-B1CE-CE7374C5760E",
		"0e19dadd-934b-44e2-b1ce-ce7374c5760", "0e19dadd-934b-44e2-b1ce-ce7374c5760eX",
		"0e19dadd0934b-44e2-b1ce-ce7374c5760e", "ge19dadd-934b-44e2-b1ce-ce7374c5760e",
		"0e19dadd-934b-44e2-b1ce-ce7374c5760\n", "{e19dadd-934b-44e2-b1ce-ce7374c5760e}",
		"0e19dadd-934b-44e2-b1ce-ce7374c576é", "------------------------------------",
	}
	for _, in := range inputs {
		if got, want := IsUUID(in), pattern.MatchString(in); got != want {
			t.Errorf("IsUUID(%q) = %v, pattern says %v", in, got, want)
		}
	}
}
