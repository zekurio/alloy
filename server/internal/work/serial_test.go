package work

import (
	"context"
	"errors"
	"sync/atomic"
	"testing"
	"time"
)

func TestSerialWorkerDrainsWakesAndStops(t *testing.T) {
	var pending atomic.Int32
	var ran atomic.Int32
	var failures atomic.Int32
	pending.Store(3)
	w := NewSerialWorker(SerialWorkerOptions{
		ReconcileInterval: time.Hour,
		ErrorRetry:        time.Millisecond,
		RunOne: func(ctx context.Context) (RunResult, error) {
			if pending.Load() == -1 {
				pending.Store(1)
				return RunResult{}, errors.New("store down")
			}
			if pending.Load() == 0 {
				return RunResult{}, nil
			}
			pending.Add(-1)
			ran.Add(1)
			return RunResult{Worked: true}, nil
		},
		OnError: func(error) { failures.Add(1) },
	})
	w.Start()
	w.Start() // no-op
	waitFor(t, func() bool { return ran.Load() == 3 })

	pending.Store(2)
	w.Wake()
	waitFor(t, func() bool { return ran.Load() == 5 })

	// A failure is reported and retried after ErrorRetry.
	pending.Store(-1)
	w.Wake()
	waitFor(t, func() bool { return failures.Load() == 1 && ran.Load() == 6 })

	w.Stop()
	w.Stop() // no-op
	pending.Store(1)
	w.Wake()
	time.Sleep(10 * time.Millisecond)
	if ran.Load() != 6 {
		t.Fatalf("worker ran after Stop")
	}
}

func TestSerialWorkerHonoursDeadline(t *testing.T) {
	due := time.Now().Add(30 * time.Millisecond)
	var ran atomic.Int32
	w := NewSerialWorker(SerialWorkerOptions{
		ReconcileInterval: time.Hour,
		RunOne: func(ctx context.Context) (RunResult, error) {
			if time.Now().Before(due) {
				return RunResult{NextRunAt: due}, nil
			}
			if ran.CompareAndSwap(0, 1) {
				return RunResult{Worked: true}, nil
			}
			return RunResult{}, nil
		},
	})
	w.Start()
	defer w.Stop()
	waitFor(t, func() bool { return ran.Load() == 1 })
}

func waitFor(t *testing.T, cond func() bool) {
	t.Helper()
	deadline := time.Now().Add(2 * time.Second)
	for !cond() {
		if time.Now().After(deadline) {
			t.Fatal("condition not reached")
		}
		time.Sleep(time.Millisecond)
	}
}
