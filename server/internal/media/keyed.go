package media

import (
	"context"
	"errors"
	"sync"
)

// ErrBusy is returned when a bounded media job queue is full: KeyedWork.Do's,
// or the image limiter's in front of every image job (see imagelimit.go).
// It is a temporary refusal; handlers answer it with a retryable status.
var ErrBusy = errors.New("too many media jobs are waiting")

// KeyedWork bounds media jobs that requests start directly, such as the
// poster route's frame grabs. The media queue bounds its own runs; work a
// request starts needs a ceiling too, or a burst of requests starts one
// ffmpeg each.
//
//   - At most concurrency jobs run at once and up to maxWaiting more wait.
//     Beyond that Do fails at once with ErrBusy, so no backlog builds up.
//   - Concurrent calls with one key share a single run and its result.
//   - A caller whose context ends stops waiting at once. The run is
//     cancelled when its last caller leaves, so a dropped request stops its
//     ffmpeg unless another request still wants the same result.
type KeyedWork[T any] struct {
	concurrency int
	maxWaiting  int

	mu      sync.Mutex
	running int
	waiting []*keyedRun[T]
	runs    map[string]*keyedRun[T]
}

type keyedRun[T any] struct {
	key     string
	ctx     context.Context
	cancel  context.CancelFunc
	job     func(context.Context) (T, error)
	callers int
	stop    func() bool // unregisters the waiting-queue cancellation hook
	done    chan struct{}
	value   T
	err     error
}

// NewKeyedWork builds a runner.
func NewKeyedWork[T any](concurrency, maxWaiting int) *KeyedWork[T] {
	return &KeyedWork[T]{
		concurrency: max(1, concurrency),
		maxWaiting:  max(0, maxWaiting),
		runs:        map[string]*keyedRun[T]{},
	}
}

// Do runs job under key, or joins the run already in progress for key. The
// job's context is cancelled when every caller has left.
func (w *KeyedWork[T]) Do(ctx context.Context, key string, job func(context.Context) (T, error)) (T, error) {
	var zero T
	if err := ctx.Err(); err != nil {
		return zero, err
	}
	w.mu.Lock()
	run := w.runs[key]
	// A run whose callers have all left is already stopping, and its
	// cancellation says nothing about the job, so it is not joined.
	if run == nil || run.ctx.Err() != nil {
		var err error
		if run, err = w.startLocked(key, job); err != nil {
			w.mu.Unlock()
			return zero, err
		}
	}
	run.callers++
	w.mu.Unlock()

	defer func() {
		w.mu.Lock()
		run.callers--
		last := run.callers == 0
		w.mu.Unlock()
		if last {
			run.cancel()
		}
	}()

	select {
	case <-run.done:
		return run.value, run.err
	case <-ctx.Done():
		return zero, ctx.Err()
	}
}

func (w *KeyedWork[T]) startLocked(key string, job func(context.Context) (T, error)) (*keyedRun[T], error) {
	ctx, cancel := context.WithCancel(context.Background())
	run := &keyedRun[T]{key: key, ctx: ctx, cancel: cancel, job: job, done: make(chan struct{})}
	switch {
	case w.running < w.concurrency:
		w.running++
		go w.exec(run)
	case len(w.waiting) >= w.maxWaiting:
		cancel()
		return nil, ErrBusy
	default:
		w.waiting = append(w.waiting, run)
		// A waiting run abandoned by its callers leaves the queue at once.
		run.stop = context.AfterFunc(ctx, func() {
			w.mu.Lock()
			removed := w.removeWaitingLocked(run)
			w.mu.Unlock()
			if removed {
				w.finish(run, *new(T), ctx.Err())
			}
		})
	}
	w.runs[key] = run
	return run, nil
}

func (w *KeyedWork[T]) removeWaitingLocked(run *keyedRun[T]) bool {
	for i, waiting := range w.waiting {
		if waiting == run {
			w.waiting = append(w.waiting[:i], w.waiting[i+1:]...)
			return true
		}
	}
	return false
}

func (w *KeyedWork[T]) exec(run *keyedRun[T]) {
	defer w.release()
	if err := run.ctx.Err(); err != nil {
		w.finish(run, *new(T), err)
		return
	}
	value, err := run.job(run.ctx)
	w.finish(run, value, err)
}

// release hands a finished job's slot straight to the next waiter.
func (w *KeyedWork[T]) release() {
	w.mu.Lock()
	defer w.mu.Unlock()
	if len(w.waiting) == 0 {
		w.running--
		return
	}
	next := w.waiting[0]
	w.waiting = w.waiting[1:]
	next.stop()
	go w.exec(next)
}

func (w *KeyedWork[T]) finish(run *keyedRun[T], value T, err error) {
	run.value, run.err = value, err
	w.mu.Lock()
	if w.runs[run.key] == run {
		delete(w.runs, run.key)
	}
	w.mu.Unlock()
	close(run.done)
	run.cancel()
}
