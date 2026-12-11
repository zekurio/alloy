package media

import (
	"context"
	"errors"
	"sync"
	"sync/atomic"
	"testing"
	"time"
)

func waitFor(t *testing.T, what string, cond func() bool) {
	t.Helper()
	deadline := time.Now().Add(5 * time.Second)
	for !cond() {
		if time.Now().After(deadline) {
			t.Fatalf("timed out waiting for %s", what)
		}
		time.Sleep(time.Millisecond)
	}
}

func TestKeyedWorkSharesOneRunPerKey(t *testing.T) {
	w := NewKeyedWork[int](2, 4)
	var starts atomic.Int32
	release := make(chan struct{})
	job := func(ctx context.Context) (int, error) {
		starts.Add(1)
		<-release
		return 42, nil
	}
	var wg sync.WaitGroup
	results := make([]int, 5)
	for i := range results {
		wg.Go(func() {
			v, err := w.Do(context.Background(), "k", job)
			if err != nil {
				t.Error(err)
			}
			results[i] = v
		})
	}
	waitFor(t, "callers to join", func() bool {
		w.mu.Lock()
		defer w.mu.Unlock()
		run := w.runs["k"]
		return run != nil && run.callers == 5
	})
	close(release)
	wg.Wait()
	if starts.Load() != 1 {
		t.Fatalf("job started %d times", starts.Load())
	}
	for _, v := range results {
		if v != 42 {
			t.Fatalf("results %v", results)
		}
	}
	w.mu.Lock()
	defer w.mu.Unlock()
	if len(w.runs) != 0 || w.running != 0 {
		t.Fatalf("leftover state: runs=%d running=%d", len(w.runs), w.running)
	}
}

func TestKeyedWorkBoundsConcurrencyAndWaiting(t *testing.T) {
	w := NewKeyedWork[string](1, 1)
	release := make(chan struct{})
	var active, peak atomic.Int32
	job := func(ctx context.Context) (string, error) {
		n := active.Add(1)
		for {
			p := peak.Load()
			if n <= p || peak.CompareAndSwap(p, n) {
				break
			}
		}
		defer active.Add(-1)
		select {
		case <-release:
			return "done", nil
		case <-ctx.Done():
			return "", ctx.Err()
		}
	}
	errs := make(chan error, 2)
	go func() { _, err := w.Do(context.Background(), "a", job); errs <- err }()
	waitFor(t, "first run", func() bool { return active.Load() == 1 })
	go func() { _, err := w.Do(context.Background(), "b", job); errs <- err }()
	waitFor(t, "second run to wait", func() bool {
		w.mu.Lock()
		defer w.mu.Unlock()
		return len(w.waiting) == 1
	})
	if _, err := w.Do(context.Background(), "c", job); !errors.Is(err, ErrBusy) {
		t.Fatalf("third key: %v, want ErrBusy", err)
	}
	// Joining an existing key is not new work, so it is never busy.
	joined := make(chan error, 1)
	go func() { _, err := w.Do(context.Background(), "b", job); joined <- err }()
	close(release)
	for range 2 {
		if err := <-errs; err != nil {
			t.Fatal(err)
		}
	}
	if err := <-joined; err != nil {
		t.Fatal(err)
	}
	if peak.Load() != 1 {
		t.Fatalf("peak concurrency %d", peak.Load())
	}
}

func TestKeyedWorkCancelsWhenLastCallerLeaves(t *testing.T) {
	w := NewKeyedWork[int](1, 1)
	jobCtx := make(chan context.Context, 1)
	job := func(ctx context.Context) (int, error) {
		jobCtx <- ctx
		<-ctx.Done()
		return 0, ctx.Err()
	}
	ctx1, cancel1 := context.WithCancel(context.Background())
	ctx2, cancel2 := context.WithCancel(context.Background())
	done1, done2 := make(chan error, 1), make(chan error, 1)
	go func() { _, err := w.Do(ctx1, "k", job); done1 <- err }()
	running := <-jobCtx
	go func() { _, err := w.Do(ctx2, "k", job); done2 <- err }()
	waitFor(t, "second caller", func() bool {
		w.mu.Lock()
		defer w.mu.Unlock()
		return w.runs["k"] != nil && w.runs["k"].callers == 2
	})

	cancel1()
	if err := <-done1; !errors.Is(err, context.Canceled) {
		t.Fatalf("first caller: %v", err)
	}
	if running.Err() != nil {
		t.Fatal("run cancelled while a caller remained")
	}
	cancel2()
	if err := <-done2; !errors.Is(err, context.Canceled) {
		t.Fatalf("second caller: %v", err)
	}
	waitFor(t, "run cancellation", func() bool { return running.Err() != nil })

	// A fresh call after the abandoned run starts a new one.
	result := make(chan int, 1)
	go func() {
		v, _ := w.Do(context.Background(), "k", func(context.Context) (int, error) { return 7, nil })
		result <- v
	}()
	select {
	case v := <-result:
		if v != 7 {
			t.Fatalf("got %d", v)
		}
	case <-time.After(5 * time.Second):
		t.Fatal("new run never started")
	}
}

func TestKeyedWorkAbandonedWaiterLeavesQueue(t *testing.T) {
	w := NewKeyedWork[int](1, 1)
	release := make(chan struct{})
	go w.Do(context.Background(), "busy", func(context.Context) (int, error) { <-release; return 1, nil })
	waitFor(t, "slot taken", func() bool {
		w.mu.Lock()
		defer w.mu.Unlock()
		return w.running == 1
	})
	var ran atomic.Bool
	ctx, cancel := context.WithCancel(context.Background())
	done := make(chan error, 1)
	go func() {
		_, err := w.Do(ctx, "waiter", func(context.Context) (int, error) { ran.Store(true); return 0, nil })
		done <- err
	}()
	waitFor(t, "waiter queued", func() bool {
		w.mu.Lock()
		defer w.mu.Unlock()
		return len(w.waiting) == 1
	})
	cancel()
	if err := <-done; !errors.Is(err, context.Canceled) {
		t.Fatalf("waiter: %v", err)
	}
	waitFor(t, "queue to empty", func() bool {
		w.mu.Lock()
		defer w.mu.Unlock()
		return len(w.waiting) == 0 && w.runs["waiter"] == nil
	})
	// The freed queue slot is usable again.
	go w.Do(context.Background(), "next", func(context.Context) (int, error) { return 0, nil })
	waitFor(t, "next queued", func() bool {
		w.mu.Lock()
		defer w.mu.Unlock()
		return len(w.waiting) == 1
	})
	close(release)
	waitFor(t, "drain", func() bool {
		w.mu.Lock()
		defer w.mu.Unlock()
		return w.running == 0 && len(w.runs) == 0
	})
	if ran.Load() {
		t.Fatal("abandoned waiter's job ran")
	}
}
