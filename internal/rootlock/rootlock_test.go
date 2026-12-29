package rootlock

import (
	"path/filepath"
	"slices"
	"sync"
	"testing"
	"time"
)

// TestLock shows what the reads and writes of harness directories rest
// on, within one process, as the threads of a run of inputs at once take
// the lock: readers share it, a writer waits for every reader to release
// it, and a reader waits for the writer. A wait is shown by the order the
// takers record, after a pause that gives a taker that doesn't wait the
// time to record first: a lock that works passes, however long the pause,
// and one that let the taker through fails, unless the taker took longer
// than the pause.
func TestLock(t *testing.T) {
	path := filepath.Join(t.TempDir(), "testdata", ".hypercase.lock")
	if _, err := Shared(path); err == nil {
		t.Fatal("Shared took the lock in a directory that is missing")
	}
	path = filepath.Join(t.TempDir(), ".hypercase.lock")

	var mu sync.Mutex
	var order []string
	record := func(s string) {
		mu.Lock()
		defer mu.Unlock()
		order = append(order, s)
	}
	take := func(f func(string) (func(), error)) func() {
		t.Helper()
		release, err := f(path)
		if err != nil {
			t.Fatal(err)
		}
		return release
	}
	// waiter takes the lock with f in a goroutine, records name once it
	// has it, and releases it; done closes then.
	waiter := func(f func(string) (func(), error), name string) (done chan struct{}) {
		done = make(chan struct{})
		go func() {
			defer close(done)
			release, err := f(path)
			if err != nil {
				t.Error(err)
				return
			}
			record(name)
			release()
		}()
		return done
	}

	first := take(Shared)
	second := make(chan func())
	go func() {
		release, err := Shared(path)
		if err != nil {
			t.Error(err)
		}
		second <- release
	}()
	select {
	case release := <-second:
		release()
	case <-time.After(time.Minute):
		t.Fatal("a second reader waited a minute for the first to release the lock")
	}

	w := waiter(Exclusive, "writer")
	time.Sleep(50 * time.Millisecond)
	record("reader releases")
	first()
	<-w

	writer := take(Exclusive)
	r := waiter(Shared, "reader")
	time.Sleep(50 * time.Millisecond)
	record("writer releases")
	writer()
	<-r

	if want := []string{"reader releases", "writer", "writer releases", "reader"}; !slices.Equal(order, want) {
		t.Errorf("the takers recorded %q, not %q", order, want)
	}
}
