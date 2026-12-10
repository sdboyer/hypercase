package archive

import (
	"bytes"
	"errors"
	"fmt"
	"io/fs"
	"os"
	"path/filepath"
	"slices"
	"sync"
	"sync/atomic"
	"testing"
	"time"

	"github.com/rogpeppe/go-internal/lockedfile"
	"github.com/sdboyer/hypercase/internal/hooks"
)

// modifyFixture writes the well-formed archive in a temp dir, and returns
// its path and its corpus root's lock path.
func modifyFixture(t *testing.T) (name, lock string) {
	t.Helper()
	dir := t.TempDir()
	name = filepath.Join(dir, "x.txtar")
	if err := os.WriteFile(name, []byte(wellFormed), 0o644); err != nil {
		t.Fatal(err)
	}
	return name, filepath.Join(dir, LockFile)
}

func scaled(a *Archive, _ []byte) (*Archive, error) {
	a.Sections[1].Data = []byte("serves: 8\n")
	return a, nil
}

// TestModifyHoldsTheLockAcrossTheRename: another update, B, that asks for
// the lock while Modify, A, holds it, gets it only after A's rename, and
// holds it on the file at the lock path, the one every later update opens.
func TestModifyHoldsTheLockAcrossTheRename(t *testing.T) {
	name, lock := modifyFixture(t)
	var (
		mu    sync.Mutex
		steps []string
	)
	record := func(s string) {
		mu.Lock()
		steps = append(steps, s)
		mu.Unlock()
	}
	held := make(chan *lockedfile.File, 1)
	hooks.Modify = func(step string) {
		record("A " + step)
		if step == "read" {
			go func() {
				f, err := lockedfile.OpenFile(lock, os.O_RDWR|os.O_CREATE, 0o666)
				if err != nil {
					t.Error(err)
				}
				record("B locked")
				held <- f
			}()
		}
	}
	err := Modify(lock, name, scaled)
	hooks.Modify = nil
	if err != nil {
		t.Fatal(err)
	}
	f := <-held
	if f == nil {
		return
	}
	defer f.Close()
	mu.Lock()
	got := slices.Clone(steps)
	mu.Unlock()
	if want := []string{"A lock", "A locked", "A read", "A renamed", "A unlock", "B locked"}; !slices.Equal(got, want) {
		t.Errorf("the steps ran in the order %q, not %q", got, want)
	}
	holds, err := f.Stat()
	if err != nil {
		t.Fatal(err)
	}
	atPath, err := os.Stat(lock)
	if err != nil {
		t.Fatal(err)
	}
	if !os.SameFile(holds, atPath) {
		t.Error("B holds the lock on a file that is no longer at the lock path")
	}
	if data, _ := os.ReadFile(name); !bytes.Contains(data, []byte("serves: 8\n")) {
		t.Errorf("A's write didn't land:\n%s", data)
	}
}

// TestModifyFailedWrite: a write that fails after its temp file is written
// leaves the archive as it was, with no temp file, and releases the lock,
// so the next update completes.
func TestModifyFailedWrite(t *testing.T) {
	name, lock := modifyFixture(t)
	hooks.AfterTemp = func(string) error { return errors.New("disk full") }
	err := Modify(lock, name, scaled)
	hooks.AfterTemp = nil
	if err == nil {
		t.Fatal("Modify succeeded, and its write failed")
	}
	if data, _ := os.ReadFile(name); string(data) != wellFormed {
		t.Errorf("a failed write changed the archive:\n%s", data)
	}
	entries, _ := os.ReadDir(filepath.Dir(name))
	for _, e := range entries {
		if IsTemp(e.Name()) {
			t.Errorf("a failed write left its temp file, %s", e.Name())
		}
	}
	if err := Modify(lock, name, scaled); err != nil {
		t.Fatalf("the next update failed: %v", err)
	}
	if data, _ := os.ReadFile(name); !bytes.Contains(data, []byte("serves: 8\n")) {
		t.Errorf("the next update didn't land:\n%s", data)
	}
}

// TestModifyWritesNothing: Modify writes nothing when fn returns nil, an
// error, or the bytes it read.
func TestModifyWritesNothing(t *testing.T) {
	name, lock := modifyFixture(t)
	hooks.AfterTemp = func(string) error {
		t.Error("Modify wrote a temp file")
		return nil
	}
	defer func() { hooks.AfterTemp = nil }()
	if err := Modify(lock, name, func(*Archive, []byte) (*Archive, error) { return nil, nil }); err != nil {
		t.Error(err)
	}
	refused := errors.New("refused")
	if err := Modify(lock, name, func(*Archive, []byte) (*Archive, error) { return nil, refused }); !errors.Is(err, refused) {
		t.Errorf("Modify returned %v, not fn's error", err)
	}
	if err := Modify(lock, name, func(a *Archive, _ []byte) (*Archive, error) { return a, nil }); err != nil {
		t.Error(err)
	}
}

// TestRemoveFile: RemoveFile removes the file while it holds the lock, and
// another writer, B, that asks for the lock once it is held gets it only
// after the removal. A file already gone is no error.
func TestRemoveFile(t *testing.T) {
	name, lock := modifyFixture(t)
	var (
		mu    sync.Mutex
		steps []string
	)
	record := func(s string) {
		mu.Lock()
		steps = append(steps, s)
		mu.Unlock()
	}
	held := make(chan *lockedfile.File, 1)
	hooks.Modify = func(step string) {
		record("A " + step)
		if step == "locked" {
			go func() {
				f, err := lockedfile.OpenFile(lock, os.O_RDWR|os.O_CREATE, 0o666)
				if err != nil {
					t.Error(err)
				}
				_, statErr := os.Stat(name)
				record(fmt.Sprintf("B locked, the file gone: %v", errors.Is(statErr, fs.ErrNotExist)))
				held <- f
			}()
		}
	}
	err := RemoveFile(lock, name)
	hooks.Modify = nil
	if err != nil {
		t.Fatal(err)
	}
	if f := <-held; f != nil {
		f.Close()
	}
	mu.Lock()
	got := slices.Clone(steps)
	mu.Unlock()
	if want := []string{"A lock", "A locked", "A removed", "A unlock", "B locked, the file gone: true"}; !slices.Equal(got, want) {
		t.Errorf("the steps ran in the order %q, not %q", got, want)
	}
	if err := RemoveFile(lock, name); err != nil {
		t.Errorf("removing a file already gone: %v", err)
	}
}

// TestCreateFile: CreateFile writes a new file of mode 0644, through a
// temp file it doesn't leave. It refuses a name that exists, a file or a
// symbolic link whose target is missing, with an error that is
// fs.ErrExist, leaves what is there as it was, and writes no temp file.
func TestCreateFile(t *testing.T) {
	dir := t.TempDir()
	lock := filepath.Join(dir, LockFile)
	name := filepath.Join(dir, "new.txtar")
	if err := CreateFile(lock, name, []byte("An input.\n")); err != nil {
		t.Fatal(err)
	}
	if fi, err := os.Stat(name); err != nil {
		t.Fatal(err)
	} else if fi.Mode() != 0o644 {
		t.Errorf("a new file's mode is %v, not %v", fi.Mode(), fs.FileMode(0o644))
	}
	noTemps(t, dir)
	hooks.AfterTemp = func(string) error {
		t.Error("a refused CreateFile wrote a temp file")
		return nil
	}
	defer func() { hooks.AfterTemp = nil }()
	if err := CreateFile(lock, name, []byte("Another input.\n")); !errors.Is(err, fs.ErrExist) {
		t.Errorf("CreateFile over an existing file returned %v, not fs.ErrExist", err)
	}
	if data, _ := os.ReadFile(name); string(data) != "An input.\n" {
		t.Errorf("a refused CreateFile changed the file:\n%s", data)
	}
	dangling := filepath.Join(dir, "dangling.txtar")
	if err := os.Symlink("missing", dangling); err != nil {
		t.Skipf("making a symbolic link failed: %v", err)
	}
	if err := CreateFile(lock, dangling, []byte("An input.\n")); !errors.Is(err, fs.ErrExist) {
		t.Errorf("CreateFile over a symbolic link whose target is missing returned %v, not fs.ErrExist", err)
	}
	if target, err := os.Readlink(dangling); err != nil || target != "missing" {
		t.Errorf("a refused CreateFile replaced the symbolic link: %q, %v", target, err)
	}
	absentFile(t, filepath.Join(dir, "missing"))
	noTemps(t, dir)
}

// TestCreateFileConcurrent: of eight CreateFiles of one name at once,
// exactly one writes the file, and each of the others gets fs.ErrExist.
// Each waits at its "locked" step until all eight have reached it, or for
// a moment, so CreateFiles that held the lock together would all look for
// the file before any wrote it. Under the lock, no two are ever there
// together, and the wait changes nothing.
func TestCreateFileConcurrent(t *testing.T) {
	dir := t.TempDir()
	lock := filepath.Join(dir, LockFile)
	name := filepath.Join(dir, "new.txtar")
	const n = 8
	var arrived atomic.Int32
	all := make(chan struct{})
	hooks.Modify = func(step string) {
		if step != "locked" {
			return
		}
		if arrived.Add(1) == n {
			close(all)
		}
		select {
		case <-all:
		case <-time.After(20 * time.Millisecond):
		}
	}
	defer func() { hooks.Modify = nil }()
	errs := make([]error, n)
	var wg sync.WaitGroup
	for i := range errs {
		wg.Go(func() { errs[i] = CreateFile(lock, name, fmt.Appendf(nil, "writer %d\n", i)) })
	}
	wg.Wait()
	won := -1
	for i, err := range errs {
		switch {
		case err == nil && won >= 0:
			t.Errorf("writers %d and %d both created the file", won, i)
		case err == nil:
			won = i
		case !errors.Is(err, fs.ErrExist):
			t.Errorf("writer %d failed otherwise than with fs.ErrExist: %v", i, err)
		}
	}
	if won < 0 {
		t.Fatal("no writer created the file")
	}
	if data, _ := os.ReadFile(name); string(data) != fmt.Sprintf("writer %d\n", won) {
		t.Errorf("the file holds %q, not what writer %d wrote", data, won)
	}
	noTemps(t, dir)
}

// TestCreateFileHoldsTheLock: CreateFile, A, looks for the file and
// writes it while it holds the lock. Another writer, B, that asks for the
// lock once A's temp file is written gets it only after A's rename and
// unlock, and finds the file there. A's hook waits for B to take the lock,
// or for a moment, so a CreateFile that wrote without the lock would have
// B take it before A's rename.
func TestCreateFileHoldsTheLock(t *testing.T) {
	dir := t.TempDir()
	lock := filepath.Join(dir, LockFile)
	name := filepath.Join(dir, "new.txtar")
	var (
		mu    sync.Mutex
		steps []string
	)
	record := func(s string) {
		mu.Lock()
		steps = append(steps, s)
		mu.Unlock()
	}
	hooks.Modify = func(step string) { record("A " + step) }
	bLocked := make(chan struct{})
	held := make(chan *lockedfile.File, 1)
	hooks.AfterTemp = func(string) error {
		record("A wrote its temp file")
		go func() {
			f, err := lockedfile.OpenFile(lock, os.O_RDWR|os.O_CREATE, 0o666)
			if err != nil {
				t.Error(err)
			}
			_, statErr := os.Stat(name)
			record(fmt.Sprintf("B locked, the file there: %v", statErr == nil))
			close(bLocked)
			held <- f
		}()
		select {
		case <-bLocked:
		case <-time.After(50 * time.Millisecond):
		}
		return nil
	}
	err := CreateFile(lock, name, []byte("An input.\n"))
	hooks.Modify, hooks.AfterTemp = nil, nil
	if err != nil {
		t.Fatal(err)
	}
	mu.Lock()
	wrote := slices.Contains(steps, "A wrote its temp file")
	mu.Unlock()
	if !wrote {
		t.Fatal("CreateFile wrote no temp file, so B never asked for the lock")
	}
	if f := <-held; f != nil {
		f.Close()
	}
	mu.Lock()
	got := slices.Clone(steps)
	mu.Unlock()
	if want := []string{"A lock", "A locked", "A wrote its temp file", "A renamed", "A unlock", "B locked, the file there: true"}; !slices.Equal(got, want) {
		t.Errorf("the steps ran in the order %q, not %q", got, want)
	}
}

// TestCreateFileCutShort: a CreateFile cut short once its temp file is
// written, here by a panic in the hook, which no cleanup undoes, leaves no
// file at the name, only the temp file, which IsTemp recognizes. Its lock
// is released, as a process's exit releases it, and the next CreateFile
// writes the file.
func TestCreateFileCutShort(t *testing.T) {
	dir := t.TempDir()
	lock := filepath.Join(dir, LockFile)
	name := filepath.Join(dir, "new.txtar")
	hooks.AfterTemp = func(string) error { panic("the process dies") }
	func() {
		defer func() { recover() }()
		CreateFile(lock, name, []byte("An input.\n"))
	}()
	hooks.AfterTemp = nil
	absentFile(t, name)
	entries, err := os.ReadDir(dir)
	if err != nil {
		t.Fatal(err)
	}
	var left []string
	for _, e := range entries {
		if e.Name() != LockFile {
			left = append(left, e.Name())
		}
	}
	if len(left) != 1 || !IsTemp(left[0]) {
		t.Errorf("a cut-short CreateFile left %q, not one temp file", left)
	}
	if err := CreateFile(lock, name, []byte("An input.\n")); err != nil {
		t.Fatalf("the next CreateFile failed: %v", err)
	}
	if data, _ := os.ReadFile(name); string(data) != "An input.\n" {
		t.Errorf("the next CreateFile wrote:\n%s", data)
	}
}

// TestCreateFileOutsideWriter: the lock orders CreateFile only with what
// takes it. A file that a writer taking no lock puts at the name after
// CreateFile looked for it, here from the hook once the temp file is
// written, is replaced, and CreateFile returns no error.
func TestCreateFileOutsideWriter(t *testing.T) {
	dir := t.TempDir()
	lock := filepath.Join(dir, LockFile)
	name := filepath.Join(dir, "new.txtar")
	hooks.AfterTemp = func(string) error { return os.WriteFile(name, []byte("A person's input.\n"), 0o644) }
	err := CreateFile(lock, name, []byte("An input.\n"))
	hooks.AfterTemp = nil
	if err != nil {
		t.Fatal(err)
	}
	if data, _ := os.ReadFile(name); string(data) != "An input.\n" {
		t.Errorf("the file holds %q, not what CreateFile wrote", data)
	}
	noTemps(t, dir)
}

// noTemps fails the test if dir holds a temp file.
func noTemps(t *testing.T, dir string) {
	t.Helper()
	entries, err := os.ReadDir(dir)
	if err != nil {
		t.Fatal(err)
	}
	for _, e := range entries {
		if IsTemp(e.Name()) {
			t.Errorf("%s holds the temp file %s", dir, e.Name())
		}
	}
}

// absentFile fails the test if anything is at name.
func absentFile(t *testing.T, name string) {
	t.Helper()
	if _, err := os.Lstat(name); !errors.Is(err, fs.ErrNotExist) {
		t.Errorf("%s is there: %v", name, err)
	}
}
