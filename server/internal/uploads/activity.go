package uploads

import (
	"context"
	"sync"
)

// activity is the per-clip upload gate: part writes hold it shared, so
// parts of one upload stream in parallel, while initiate, completion,
// cancellation, finalize, fail, expiry cleanup and clip deletion hold it
// exclusively. Clip ids are lowercase (from the database or a validated
// request), so the map keys on them as given.
type activity struct {
	mu    sync.Mutex
	locks map[string]*activityLock
}

type activityLock struct {
	rw   sync.RWMutex
	refs int
}

func (a *activity) acquire(clipID string) *activityLock {
	a.mu.Lock()
	defer a.mu.Unlock()
	if a.locks == nil {
		a.locks = make(map[string]*activityLock)
	}
	l := a.locks[clipID]
	if l == nil {
		l = &activityLock{}
		a.locks[clipID] = l
	}
	l.refs++
	return l
}

func (a *activity) release(clipID string, l *activityLock) {
	a.mu.Lock()
	defer a.mu.Unlock()
	l.refs--
	if l.refs == 0 {
		delete(a.locks, clipID)
	}
}

// WithUploadActivity runs fn holding the clip's upload gate shared. Upload
// part writes use it.
func (s *Service) WithUploadActivity(_ context.Context, clipID string, fn func() error) error {
	l := s.activity.acquire(clipID)
	defer s.activity.release(clipID, l)
	l.rw.RLock()
	defer l.rw.RUnlock()
	return fn()
}

// WithUploadActivityStopped runs fn holding the clip's upload gate
// exclusively: it waits for part writes in flight and keeps new ones out.
// Code that also stops media work takes that gate first, outside this one.
// Waiting is not cancellable, like the legacy gate; ctx is accepted so the
// method satisfies the media queue's and clip operations' interfaces.
func (s *Service) WithUploadActivityStopped(_ context.Context, clipID string, fn func() error) error {
	l := s.activity.acquire(clipID)
	defer s.activity.release(clipID, l)
	l.rw.Lock()
	defer l.rw.Unlock()
	return fn()
}
