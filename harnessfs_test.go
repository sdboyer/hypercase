package hypercase

import (
	"io/fs"
	"strings"
	"testing"
	"testing/fstest"

	"github.com/sdboyer/hypercase/internal/lang"
)

// countingFS is a tree that counts each read of each name, by the read's
// kind and the name.
type countingFS struct {
	fsys   fstest.MapFS
	counts map[string]int
}

func (c countingFS) Open(name string) (fs.File, error) {
	c.counts["open "+name]++
	return c.fsys.Open(name)
}

func (c countingFS) Stat(name string) (fs.FileInfo, error) {
	c.counts["stat "+name]++
	return c.fsys.Stat(name)
}

func (c countingFS) Lstat(name string) (fs.FileInfo, error) {
	c.counts["lstat "+name]++
	return c.fsys.Lstat(name)
}

func (c countingFS) ReadLink(name string) (string, error) {
	c.counts["readlink "+name]++
	return c.fsys.ReadLink(name)
}

func (c countingFS) ReadDir(name string) ([]fs.DirEntry, error) {
	c.counts["readdir "+name]++
	return c.fsys.ReadDir(name)
}

func (c countingFS) ReadFile(name string) ([]byte, error) {
	c.counts["readfile "+name]++
	return c.fsys.ReadFile(name)
}

// TestHarnessFS shows what a run's reads of harness directories rest on:
// a harnessFS reads each archive's files in the run's own harness
// directory once, and an archive's directory that isn't there once too,
// gives each reader its own list of the files it read, and reads again
// what forget forgot. It reads each archive's files in another package's
// harness directory, here h2, whose name starts with the same letters,
// each time, so a read sees what that package's update wrote since.
func TestHarnessFS(t *testing.T) {
	tree := fstest.MapFS{
		"h/sheet/prices/out/parse/outcome":  {Data: []byte("ok\n")},
		"h2/sheet/prices/out/parse/outcome": {Data: []byte("other\n")},
	}
	counts := map[string]int{}
	h := newHarnessFS(countingFS{tree, counts}, "h")
	outcome := func(dir string) string {
		t.Helper()
		f, err := h.read(dir, lang.Go, "sheet", "prices")
		if err != nil {
			t.Fatal(err)
		}
		if len(f.Sections) != 1 || f.Sections[0].Name != "out/parse/go/outcome" {
			t.Fatalf("reading %s gave %v, not the one file out/parse/go/outcome", dir, f.Sections)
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
			// Above both archives' directories, so read once for each.
			want = 2
		}
		if n != want {
			t.Errorf("after three reads of each archive, the tree had %d reads of %s, not %d", n, name, want)
		}
	}
	if counts["lstat h/sheet/gone"] != 1 {
		t.Errorf("the archive with no directory had %d lstats, not one", counts["lstat h/sheet/gone"])
	}
	if counts["readfile h2/sheet/prices/out/parse/outcome"] != 3 {
		t.Errorf("the file of h2 had %d reads, not three", counts["readfile h2/sheet/prices/out/parse/outcome"])
	}

	f, err := h.read("h", lang.Go, "sheet", "prices")
	if err != nil {
		t.Fatal(err)
	}
	f.Sections[0].Data = []byte("XX")
	if got := outcome("h"); got != "ok\n" {
		t.Errorf("after a reader changed the list of files a read gave it, the next read gave %q, not %q", got, "ok\n")
	}

	tree["h/sheet/prices/out/parse/outcome"] = &fstest.MapFile{Data: []byte("new\n")}
	tree["h2/sheet/prices/out/parse/outcome"] = &fstest.MapFile{Data: []byte("new\n")}
	if got := outcome("h"); got != "ok\n" {
		t.Errorf("before forget, a read of h gave %q, not what the first read gave, %q", got, "ok\n")
	}
	if got := outcome("h2"); got != "new\n" {
		t.Errorf("before forget, a read of h2 gave %q, not the file's bytes now, %q", got, "new\n")
	}
	h.forget()
	if got := outcome("h"); got != "new\n" {
		t.Errorf("after forget, a read of h gave %q, not the file's bytes now, %q", got, "new\n")
	}
}
