package thresh

import (
	"io/fs"
	"os"
	"os/exec"
	"path/filepath"
	"strings"
	"testing"
)

// TestSetup: .thresh/thresh, the hooks and the settings that run them are
// what the init of the thresh .thresh/go.mod names writes, since that init
// alone writes them. Run over a copy of them, it writes nothing, and asks
// for no hook to be merged into the settings. So a hand edit, or a go.mod
// moved to another thresh without its init, fails here.
func TestSetup(t *testing.T) {
	dir := t.TempDir()
	copyTree(t, ".", filepath.Join(dir, ".thresh"))
	copyFile(t, filepath.Join("..", ".claude", "settings.json"), filepath.Join(dir, ".claude", "settings.json"))

	tool := exec.Command("go", "tool", "-n", "thresh")
	tool.Env = append(os.Environ(), "GOWORK=off")
	path, err := tool.Output()
	if err != nil {
		t.Fatalf("building the thresh .thresh/go.mod names: %v", err)
	}
	cmd := exec.Command(strings.TrimSpace(string(path)), "init", "--repo", dir)
	cmd.Env = append(os.Environ(), "GOWORK=off")
	out, err := cmd.CombinedOutput()
	if err != nil {
		t.Fatalf("thresh init: %v\n%s", err, out)
	}
	if strings.Contains(string(out), "wrote ") || strings.Contains(string(out), "Merge thresh's hooks") {
		t.Errorf("the thresh .thresh/go.mod names sets this repository up otherwise; run its init from the repository's root:\n%s", out)
	}
}

// copyTree copies the files under from to under to, with their modes.
func copyTree(t *testing.T, from, to string) {
	t.Helper()
	err := filepath.WalkDir(from, func(p string, d fs.DirEntry, err error) error {
		if err != nil || d.IsDir() {
			return err
		}
		rel, err := filepath.Rel(from, p)
		if err != nil {
			return err
		}
		copyFile(t, p, filepath.Join(to, rel))
		return nil
	})
	if err != nil {
		t.Fatal(err)
	}
}

// copyFile copies the file from to to, with its mode.
func copyFile(t *testing.T, from, to string) {
	t.Helper()
	data, err := os.ReadFile(from)
	if err != nil {
		t.Fatal(err)
	}
	info, err := os.Stat(from)
	if err != nil {
		t.Fatal(err)
	}
	if err := os.MkdirAll(filepath.Dir(to), 0o755); err != nil {
		t.Fatal(err)
	}
	if err := os.WriteFile(to, data, info.Mode().Perm()); err != nil {
		t.Fatal(err)
	}
}
