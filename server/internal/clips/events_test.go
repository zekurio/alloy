package clips

import (
	"context"
	"sync"
	"testing"
	"time"

	"github.com/zekurio/alloy/server/internal/logx"
	"github.com/zekurio/alloy/server/internal/testutil"
)

func TestHubConcurrentPublishers(t *testing.T) {
	hub := NewHub(nil, logx.Discard())
	const publishers, perPublisher = 8, 400
	// In total the publishers send far more than SubscriberBuffer events;
	// they pause briefly every few events so readers that keep up never lag.
	var subs []*Subscription
	for i := 0; i < 3; i++ {
		subs = append(subs, hub.Subscribe("alice"))
	}
	bob := hub.Subscribe("bob")
	defer bob.Close()

	var readers sync.WaitGroup
	results := make([][]QueueProgress, len(subs))
	for i, sub := range subs {
		readers.Add(1)
		go func() {
			defer readers.Done()
			for event := range sub.Events() {
				results[i] = append(results[i], event.(QueueProgress))
				if len(results[i]) == publishers*perPublisher {
					return
				}
			}
		}()
	}

	var wg sync.WaitGroup
	for p := 0; p < publishers; p++ {
		wg.Add(1)
		go func() {
			defer wg.Done()
			for n := 0; n < perPublisher; n++ {
				hub.PublishProgress("alice", string(rune('a'+p)), n)
				if n%10 == 0 {
					time.Sleep(time.Millisecond)
				}
			}
		}()
	}
	wg.Wait()
	readers.Wait()

	for i, events := range results {
		if subs[i].Lagged() {
			t.Fatalf("subscriber %d lagged", i)
		}
		if len(events) != publishers*perPublisher {
			t.Fatalf("subscriber %d got %d events", i, len(events))
		}
		// Each publisher's events arrive in publish order.
		last := map[string]int{}
		for _, e := range events {
			if prev, ok := last[e.ID]; ok && e.EncodeProgress != prev+1 {
				t.Fatalf("subscriber %d: publisher %s jumped %d -> %d", i, e.ID, prev, e.EncodeProgress)
			}
			last[e.ID] = e.EncodeProgress
		}
	}
	select {
	case e := <-bob.Events():
		t.Fatalf("bob received alice's event %v", e)
	default:
	}
	for _, sub := range subs {
		sub.Close()
		sub.Close() // idempotent
	}
	hub.PublishRemove("alice", "x") // nobody left; must not panic
	if n := hub.total.Load(); n != 1 {
		t.Fatalf("total = %d, want 1", n)
	}
}

func TestHubStalledSubscriber(t *testing.T) {
	hub := NewHub(nil, logx.Discard())
	stalled := hub.Subscribe("alice")
	healthy := hub.Subscribe("alice")
	defer healthy.Close()

	const total = SubscriberBuffer * 3
	received := make(chan int, 1)
	go func() {
		n := 0
		for range healthy.Events() {
			n++
			if n == total {
				break
			}
		}
		received <- n
	}()

	done := make(chan struct{})
	go func() {
		defer close(done)
		for i := 0; i < total; i++ {
			hub.PublishProgress("alice", "c", i%100)
			if i%64 == 0 {
				time.Sleep(time.Millisecond)
			}
		}
	}()
	select {
	case <-done:
	case <-time.After(10 * time.Second):
		t.Fatal("a stalled subscriber blocked the publisher")
	}
	select {
	case n := <-received:
		if n != total {
			t.Fatalf("healthy subscriber got %d of %d", n, total)
		}
	case <-time.After(10 * time.Second):
		t.Fatal("healthy subscriber starved")
	}

	if !stalled.Lagged() {
		t.Fatal("stalled subscriber not marked lagged")
	}
	// The buffered events are still readable, then the channel is closed.
	n := 0
	for range stalled.Events() {
		n++
	}
	if n != SubscriberBuffer {
		t.Fatalf("stalled subscriber drained %d, want %d", n, SubscriberBuffer)
	}
	stalled.Close() // already removed by the hub; must not panic
	if healthy.Lagged() {
		t.Fatal("healthy subscriber lagged")
	}
}

func TestHubPublishUpsert(t *testing.T) {
	pool := testutil.DB(t)
	ctx := context.Background()
	counter := &countingQuerier{q: pool}
	hub := NewHub(counter, logx.Discard())
	author := testutil.CreateUser(t, pool, testutil.UserOptions{})
	active := insertClip(t, pool, seedClip{Author: author.ID, Title: "active", Status: StatusProcessing})
	dismissedIdle := insertClip(t, pool, seedClip{Author: author.ID, Title: "idle", Dismissed: true})

	// Nobody listens: no database reads.
	hub.PublishUpsert(ctx, author.ID, active)
	hub.PublishUpsertByID(ctx, active)
	if n := counter.count.Load(); n != 0 {
		t.Fatalf("publishing without subscribers ran %d queries", n)
	}

	sub := hub.Subscribe(author.ID)
	defer sub.Close()
	other := hub.Subscribe("00000000-0000-4000-8000-000000000001")
	defer other.Close()

	next := func() QueueEvent {
		t.Helper()
		select {
		case e := <-sub.Events():
			return e
		case <-time.After(5 * time.Second):
			t.Fatal("no event")
			return nil
		}
	}

	hub.PublishUpsert(ctx, author.ID, active)
	if e, ok := next().(QueueUpsert); !ok || e.Clip.ID != active || e.Clip.Status != StatusProcessing {
		t.Fatalf("upsert = %#v", e)
	}
	// A dismissed, idle clip has left the queue: the upsert becomes a remove.
	hub.PublishUpsert(ctx, author.ID, dismissedIdle)
	if e, ok := next().(QueueRemove); !ok || e.ID != dismissedIdle {
		t.Fatalf("dismissed upsert = %#v", e)
	}
	hub.PublishUpsertByID(ctx, active)
	if e, ok := next().(QueueUpsert); !ok || e.Clip.ID != active {
		t.Fatalf("upsert by id = %#v", e)
	}
	// A deleted clip publishes nothing by id.
	hub.PublishUpsertByID(ctx, "00000000-0000-4000-8000-0000000000ff")
	hub.PublishProgress(author.ID, active, 99)
	if e, ok := next().(QueueProgress); !ok || e.EncodeProgress != 99 {
		t.Fatalf("progress = %#v", e)
	}
	select {
	case e := <-other.Events():
		t.Fatalf("other user received %#v", e)
	default:
	}
}

// Lagged reports whether the hub dropped this subscription for falling
// behind.
func (s *Subscription) Lagged() bool { return s.lagged.Load() }
