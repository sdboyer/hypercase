package thresh

import (
	"bytes"
	"maps"
	"os"
	"path/filepath"
	"slices"
	"strings"
	"testing"

	"go.yaml.in/yaml/v3"
)

// seamPaths returns the paths of each seam thresh.yaml declares, by name.
func seamPaths(t *testing.T) map[string][]string {
	t.Helper()
	data, err := os.ReadFile("thresh.yaml")
	if err != nil {
		t.Fatal(err)
	}
	var file struct {
		Seams map[string]struct {
			Paths []string `yaml:"paths"`
		} `yaml:"seams"`
	}
	if err := yaml.Unmarshal(data, &file); err != nil {
		t.Fatal(err)
	}
	if len(file.Seams) == 0 {
		t.Fatal("thresh.yaml declares no seams")
	}
	paths := map[string][]string{}
	for name, s := range file.Seams {
		paths[name] = s.Paths
	}
	return paths
}

// TestSeamPaths: every path a seam names matches a file of the repository.
// Thresh matches a seam's paths against the files a change touches, and says
// nothing of a path that matches no file, so without this test a seam whose
// file moved would never tap again, and no check would fail.
func TestSeamPaths(t *testing.T) {
	t.Parallel()
	seams := seamPaths(t)
	for _, name := range slices.Sorted(maps.Keys(seams)) {
		for _, p := range seams[name] {
			m, err := filepath.Glob(filepath.Join("..", filepath.FromSlash(p)))
			if err != nil {
				t.Errorf("seam %s: path %s: %v", name, p, err)
			} else if len(m) == 0 {
				t.Errorf("seam %s names %s, which matches no file", name, p)
			}
		}
	}
}

// TestSeamsCover: the archive and view-model seams cover the files whose
// facts they are about, in both languages. The archive seam covers every
// source file of the archive package, since the grammar's names are declared
// across them. The view-model seam covers every file that writes JSON the
// page reads: each Go file of the view whose types carry json tags, and each
// Rust file of the view that uses serde's Serialize.
func TestSeamsCover(t *testing.T) {
	t.Parallel()
	seams := seamPaths(t)
	for _, c := range []struct {
		seam, dir, ext, test string
		has                  string // what a file must say to be covered; "" for every file
	}{
		{"archive", "archive", ".go", "_test.go", ""},
		{"archive", "rust/crates/hypercase/src/archive", ".rs", "_test.rs", ""},
		{"view-model", "internal/view", ".go", "_test.go", `json:"`},
		{"view-model", "rust/crates/hypercase/src/internal/view", ".rs", "_test.rs", "Serialize"},
	} {
		var found int
		err := filepath.WalkDir(filepath.Join("..", c.dir), func(path string, d os.DirEntry, err error) error {
			if err != nil {
				return err
			}
			name := d.Name()
			if d.IsDir() || !strings.HasSuffix(name, c.ext) || strings.HasSuffix(name, c.test) {
				return nil
			}
			if c.has != "" {
				data, err := os.ReadFile(path)
				if err != nil {
					return err
				}
				if !bytes.Contains(data, []byte(c.has)) {
					return nil
				}
			}
			found++
			rel, err := filepath.Rel("..", path)
			if err != nil {
				return err
			}
			rel = filepath.ToSlash(rel)
			if !slices.ContainsFunc(seams[c.seam], func(p string) bool {
				ok, _ := filepath.Match(p, rel)
				return ok
			}) {
				t.Errorf("seam %s doesn't cover %s", c.seam, rel)
			}
			return nil
		})
		if err != nil {
			t.Fatal(err)
		}
		if found == 0 {
			t.Errorf("%s has no file for seam %s to cover, so this test checks nothing there", c.dir, c.seam)
		}
	}
}
