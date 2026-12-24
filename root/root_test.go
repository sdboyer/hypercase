package root

import (
	"os"
	"path/filepath"
	"testing"
)

// TestFind: the corpus root is the package's corpus root, relative to the
// module root found from the directory: Find returns both, and the path
// as passed. The corpus root may lie outside the module, as ../corp does.
// A path that isn't a clean slash path relative to the module root is
// refused, and so is a directory in no module.
func TestFind(t *testing.T) {
	dir := t.TempDir()
	deep := filepath.Join(dir, "a", "b")
	if err := os.MkdirAll(deep, 0o755); err != nil {
		t.Fatal(err)
	}
	if err := os.WriteFile(filepath.Join(dir, "go.mod"), []byte("module x\n"), 0o644); err != nil {
		t.Fatal(err)
	}
	for rel, want := range map[string]string{".": dir, "corp": filepath.Join(dir, "corp"), "a/corp": filepath.Join(dir, "a", "corp"), "../corp": filepath.Join(filepath.Dir(dir), "corp")} {
		c, err := Find(deep, rel)
		if err != nil {
			t.Fatal(err)
		}
		if got := c.Dir(); mustEval(t, filepath.Dir(got)) != mustEval(t, filepath.Dir(want)) || filepath.Base(got) != filepath.Base(want) {
			t.Errorf("Find(%s, %q).Dir() = %s, want %s", deep, rel, got, want)
		}
		if got := c.Module(); mustEval(t, got) != mustEval(t, dir) {
			t.Errorf("Find(%s, %q).Module() = %s, want %s", deep, rel, got, dir)
		}
		if got := c.Rel(); got != rel {
			t.Errorf("Find(%s, %q).Rel() = %q", deep, rel, got)
		}
	}
	for _, rel := range []string{"/corp", "corp/", "./corp", "a/../corp", ""} {
		if _, err := Find(deep, rel); err == nil {
			t.Errorf("Find accepted the corpus root %q", rel)
		}
	}
	if _, err := Find(t.TempDir(), "."); err == nil {
		t.Error("Find found a corpus root outside any module")
	}
}

// TestFindNested: a corpus root may lie inside a module nested in the
// package's: Find returns it, relative to the package's module root.
func TestFindNested(t *testing.T) {
	dir := t.TempDir()
	for _, f := range []string{"go.mod", "a/x_test.go", "sub/go.mod", "sub/c/testdata/sheet/x.txtar"} {
		p := filepath.Join(dir, filepath.FromSlash(f))
		if err := os.MkdirAll(filepath.Dir(p), 0o755); err != nil {
			t.Fatal(err)
		}
		if err := os.WriteFile(p, []byte("module x\n"), 0o644); err != nil {
			t.Fatal(err)
		}
	}
	for _, rel := range []string{"sub", "sub/c"} {
		c, err := Find(filepath.Join(dir, "a"), rel)
		if err != nil {
			t.Fatalf("Find(a, %s): %v", rel, err)
		}
		if got := c.Module(); mustEval(t, got) != mustEval(t, dir) {
			t.Errorf("Find(a, %s).Module() = %s, want %s", rel, got, dir)
		}
		if got, want := mustEval(t, c.Dir()), mustEval(t, filepath.Join(dir, filepath.FromSlash(rel))); got != want {
			t.Errorf("Find(a, %s).Dir() = %s, want %s", rel, got, want)
		}
	}
}

func mustEval(t *testing.T, p string) string {
	t.Helper()
	e, err := filepath.EvalSymlinks(p)
	if err != nil {
		t.Fatal(err)
	}
	return e
}
