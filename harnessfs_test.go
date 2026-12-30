package hypercase

import (
	"io/fs"
	"maps"
	"strings"
	"sync"
	"testing"
	"testing/fstest"

	"github.com/sdboyer/hypercase/internal/lang"
	"github.com/sdboyer/hypercase/internal/subtree"
)

// countingFS is a tree that counts each read of each name, by the read's
// kind and the name, reads at once included.
type countingFS struct {
	fsys   fstest.MapFS
	mu     *sync.Mutex
	counts map[string]int
}

func (c countingFS) count(read string) {
	c.mu.Lock()
	defer c.mu.Unlock()
	c.counts[read]++
}

func (c countingFS) Open(name string) (fs.File, error) {
	c.count("open " + name)
	return c.fsys.Open(name)
}

func (c countingFS) Stat(name string) (fs.FileInfo, error) {
	c.count("stat " + name)
	return c.fsys.Stat(name)
}

func (c countingFS) Lstat(name string) (fs.FileInfo, error) {
	c.count("lstat " + name)
	return c.fsys.Lstat(name)
}

func (c countingFS) ReadLink(name string) (string, error) {
	c.count("readlink " + name)
	return c.fsys.ReadLink(name)
}

func (c countingFS) ReadDir(name string) ([]fs.DirEntry, error) {
	c.count("readdir " + name)
	return c.fsys.ReadDir(name)
}

func (c countingFS) ReadFile(name string) ([]byte, error) {
	c.count("readfile " + name)
	return c.fsys.ReadFile(name)
}

// packedOutcome is a packed file with the one member out/parse/outcome,
// whose bytes are data.
func packedOutcome(t *testing.T, data string) *fstest.MapFile {
	t.Helper()
	b, err := subtree.Pack(map[string][]byte{"out/parse/outcome": []byte(data)})
	if err != nil {
		t.Fatal(err)
	}
	return &fstest.MapFile{Data: b}
}

// TestHarnessFS shows what a run's reads of harness directories rest on:
// a harnessFS reads each archive's packed file in the run's own harness
// directory once, and a packed file that isn't there once too, gives each
// reader its own list of the members it read, and reads again what forget
// forgot. It reads each archive's packed file in another package's
// harness directory, here h2, whose name starts with the same letters,
// each time, so a read sees what that package's update wrote since.
func TestHarnessFS(t *testing.T) {
	tree := fstest.MapFS{
		"h/sheet/prices.hypercase":  packedOutcome(t, "ok\n"),
		"h2/sheet/prices.hypercase": packedOutcome(t, "other\n"),
	}
	counts := map[string]int{}
	h := newHarnessFS(countingFS{tree, &sync.Mutex{}, counts}, "h")
	outcome := func(dir string) string {
		t.Helper()
		f, err := h.read(dir, lang.Go, "sheet", "prices")
		if err != nil {
			t.Fatal(err)
		}
		if len(f.Sections) != 1 || f.Sections[0].Name != "out/parse/go/outcome" {
			t.Fatalf("reading %s gave %v, not the one member out/parse/go/outcome", dir, f.Sections)
		}
		return string(f.Sections[0].Data)
	}

	for range 3 {
		outcome("h")
		outcome("h2")
		if _, err := h.read("h", lang.Go, "sheet", "gone"); err != nil {
			t.Fatal(err)
		}
	}
	for name, n := range counts {
		want := 1
		switch {
		case strings.Contains(name+"/", " h2/"):
			want = 3
		case name == "lstat h" || name == "lstat h/sheet":
			// Above both archives' packed files, so read once for each.
			want = 2
		}
		if n != want {
			t.Errorf("after three reads of each archive, the tree had %d reads of %s, not %d", n, name, want)
		}
	}
	if counts["lstat h/sheet/gone.hypercase"] != 1 {
		t.Errorf("the archive with no packed file had %d lstats, not one", counts["lstat h/sheet/gone.hypercase"])
	}
	if counts["readfile h2/sheet/prices.hypercase"] != 3 {
		t.Errorf("the packed file of h2 had %d reads, not three", counts["readfile h2/sheet/prices.hypercase"])
	}

	f, err := h.read("h", lang.Go, "sheet", "prices")
	if err != nil {
		t.Fatal(err)
	}
	f.Sections[0].Data = []byte("XX")
	if got := outcome("h"); got != "ok\n" {
		t.Errorf("after a reader changed the list of members a read gave it, the next read gave %q, not %q", got, "ok\n")
	}

	tree["h/sheet/prices.hypercase"] = packedOutcome(t, "new\n")
	tree["h2/sheet/prices.hypercase"] = packedOutcome(t, "new\n")
	if got := outcome("h"); got != "ok\n" {
		t.Errorf("before forget, a read of h gave %q, not what the first read gave, %q", got, "ok\n")
	}
	if got := outcome("h2"); got != "new\n" {
		t.Errorf("before forget, a read of h2 gave %q, not the member's bytes now, %q", got, "new\n")
	}
	h.forget()
	if got := outcome("h"); got != "new\n" {
		t.Errorf("after forget, a read of h gave %q, not the member's bytes now, %q", got, "new\n")
	}
}

// TestHarnessFSPrefetch: prefetch reads the packed file of each archive
// it is given, there or not, in the run's own harness directory, so that
// the reads of them that follow read nothing more.
func TestHarnessFSPrefetch(t *testing.T) {
	tree := fstest.MapFS{}
	names := []string{"gone"}
	for _, name := range []string{"a", "b", "c", "d"} {
		tree["h/sheet/"+name+".hypercase"] = packedOutcome(t, name+"\n")
		names = append(names, name)
	}
	counts := map[string]int{}
	h := newHarnessFS(countingFS{tree, &sync.Mutex{}, counts}, "h")
	h.prefetch("sheet", names)
	for _, name := range names[1:] {
		if counts["readfile h/sheet/"+name+".hypercase"] != 1 {
			t.Errorf("prefetch read the packed file of %s %d times, not once", name, counts["readfile h/sheet/"+name+".hypercase"])
		}
	}
	before := maps.Clone(counts)
	for _, name := range names {
		f, err := h.read("h", lang.Go, "sheet", name)
		if err != nil {
			t.Fatal(err)
		}
		want := 1
		if name == "gone" {
			want = 0
		}
		if len(f.Sections) != want {
			t.Errorf("reading %s after prefetch gave %d members, not %d", name, len(f.Sections), want)
		}
	}
	if !maps.Equal(counts, before) {
		t.Errorf("the reads after prefetch read the tree again: %v, then %v", before, counts)
	}
}
