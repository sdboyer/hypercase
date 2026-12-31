//go:build unix

package main

import (
	"os"
	"path/filepath"
	"syscall"
	"testing"

	"github.com/sdboyer/hypercase/internal/diff"
	"github.com/sdboyer/hypercase/internal/gittest"
)

// TestSectionsRefusesFIFO checks that sections refuses a named pipe in the
// archive's place in the run's words, rather than waiting on it for a
// writer that never comes.
func TestSectionsRefusesFIFO(t *testing.T) {
	t.Parallel()
	g := gittest.New(t)
	write(t, g, sectionsFiles())
	p := filepath.Join(g.Dir, "testdata/sheet/loop.txtar")
	if err := os.Remove(p); err != nil {
		t.Fatal(err)
	}
	if err := syscall.Mkfifo(p, 0o644); err != nil {
		t.Fatal(err)
	}
	r := hypercase(t, g, ".", "sections", "testdata/sheet/loop.txtar")
	const want = "hypercase sections: testdata/sheet/loop.txtar is no archive a run reads: it is not a regular file, and an archive is one.\nMove it out of the corpus's directory, or delete it.\n"
	if r.code != 1 || r.stdout != "" || r.stderr != want {
		t.Errorf("hypercase sections: exit %d, stdout %q, stderr (-want +got):\n%s", r.code, r.stdout, diff.Lines([]byte(want), []byte(r.stderr)))
	}
}
