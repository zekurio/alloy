package httpx

import (
	"math"
	"net/http"
	"sync"
	"time"
)

// RateLimiter is a fixed-window counter per key. It is in-memory on purpose:
// one server process owns request handling (the media queue assumes the
// same), so there is nothing to share it with.
type RateLimiter struct {
	window time.Duration
	max    int

	mu      sync.Mutex
	buckets map[string]*rateBucket
	sweepAt time.Time
	now     func() time.Time
}

type rateBucket struct {
	count   int
	resetAt time.Time
}

// NewRateLimiter allows max requests per window for each key.
func NewRateLimiter(window time.Duration, max int) *RateLimiter {
	return &RateLimiter{
		window:  window,
		max:     max,
		buckets: map[string]*rateBucket{},
		now:     time.Now,
	}
}

// Allow counts one request for key. When the key is over its limit it returns
// false and the seconds until the window resets (at least 1).
func (l *RateLimiter) Allow(key string) (ok bool, retryAfterSec int) {
	now := l.now()
	l.mu.Lock()
	defer l.mu.Unlock()

	// Expired buckets are swept inline, at most once per window (or minute).
	if now.After(l.sweepAt) {
		for k, bucket := range l.buckets {
			if !bucket.resetAt.After(now) {
				delete(l.buckets, k)
			}
		}
		l.sweepAt = now.Add(min(l.window, time.Minute))
	}

	bucket := l.buckets[key]
	if bucket == nil || !bucket.resetAt.After(now) {
		bucket = &rateBucket{resetAt: now.Add(l.window)}
		l.buckets[key] = bucket
	}
	bucket.count++
	if bucket.count > l.max {
		retry := int(math.Ceil(bucket.resetAt.Sub(now).Seconds()))
		return false, max(1, retry)
	}
	return true, 0
}

// Limit is middleware that counts each request against the limiter under
// key(r). An empty key (for example, an unknown client address) is not
// limited. Several routes may share one limiter to share its buckets.
func (l *RateLimiter) Limit(key func(r *http.Request) string) Middleware {
	return func(next HandlerFunc) HandlerFunc {
		return func(w http.ResponseWriter, r *http.Request) error {
			if k := key(r); k != "" {
				if ok, retryAfter := l.Allow(k); !ok {
					return TooManyRequests(retryAfter)
				}
			}
			return next(w, r)
		}
	}
}
