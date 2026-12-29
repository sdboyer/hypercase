package hypercase_test

import (
	"bytes"
	"cmp"
	"io/fs"
	"maps"
	"os"
	"path"
	"path/filepath"
	"strings"
	"testing"

	"github.com/sdboyer/hypercase/internal/diff"
	"github.com/sdboyer/hypercase/internal/gittest"
	"github.com/sdboyer/hypercase/internal/registry"
	"github.com/sdboyer/hypercase/internal/report"
	introot "github.com/sdboyer/hypercase/internal/root"
)

// TestFixtureRegistries checks that each fixture commits the module it runs
// as, its go.mod and its root package's test file, and checks each fixture
// package's committed registry against what its registration writes, so a
// test fails only on what it sets out to change. HYPERCASE_UPDATE_GOLDEN=1
// writes the registries.
func TestFixtureRegistries(t *testing.T) {
	t.Parallel()
	entries, err := os.ReadDir(filepath.Join("testdata", "fixtures"))
	if err != nil {
		t.Fatal(err)
	}
	for _, e := range entries {
		mod := cmp.Or(fixtureModules[e.Name()], ".")
		for _, f := range []string{"go.mod", "corpus_test.go"} {
			if fi, err := os.Stat(filepath.Join("testdata", "fixtures", e.Name(), mod, f)); err != nil || !fi.Mode().IsRegular() {
				t.Errorf("testdata/fixtures/%s commits no %s. A fixture is committed as the module it runs as. Copy go.mod and corpus_test.go from another fixture.", path.Join(e.Name(), mod), f)
			}
		}
		pkgs, ok := fixturePackages[e.Name()]
		if !ok {
			t.Errorf("testdata/fixtures/%s is not in fixturePackages. Add it, with its packages and their registrations.", e.Name())
			continue
		}
		for _, p := range pkgs {
			t.Run(e.Name()+"/"+p.dir, func(t *testing.T) {
				t.Parallel()
				s := newSandbox(t, e.Name())
				reg := goRegistry(t, p.dir)
				if err := os.Remove(s.path(reg)); err != nil && !os.IsNotExist(err) {
					t.Fatal(err)
				}
				s.run(p.dir, p.registration, true)
				got := s.read(reg)
				committed := filepath.Join("testdata", "fixtures", e.Name(), filepath.FromSlash(reg))
				if os.Getenv(transcriptsVar) == "1" {
					if err := os.MkdirAll(filepath.Dir(committed), 0o755); err != nil {
						t.Fatal(err)
					}
					if err := os.WriteFile(committed, got, 0o644); err != nil {
						t.Fatal(err)
					}
					return
				}
				want, err := os.ReadFile(committed)
				if err != nil {
					t.Fatalf("%v\nRun %s=1 go test ./... to write it.", err, transcriptsVar)
				}
				if !bytes.Equal(got, want) {
					t.Errorf("%s differs from what %s registers (-committed +registered):\n%s\nRun %s=1 go test ./... to write it.", committed, p.registration, diff.Lines(want, got), transcriptsVar)
				}
			})
		}
	}
}

// TestFixtureView: a fixture is a module of its own as committed, and the
// top of a repository's copy, with its registries in its own
// testdata/hypercase/. hypercase view runs in a fixture that is a
// repository of its own, as each fixture's sandbox is, and shows the
// fixture's corpus root. In place, inside an outer repository as
// hypercase's fixtures are, the fixture's directory is the top of another
// repository's copy, so the view, climbing from it toward the outer
// repository's corpus roots, refuses there and says so: whether or not a
// registry at the outer top names the top, which would have the fixture's
// directory in it, as hypercase's own does.
func TestFixtureView(t *testing.T) {
	t.Parallel()
	const at = "testdata/fixtures/basic"
	fixture := map[string]string{}
	err := fs.WalkDir(os.DirFS(filepath.FromSlash(at)), ".", func(p string, d fs.DirEntry, err error) error {
		if err != nil || d.IsDir() {
			return err
		}
		data, err := os.ReadFile(filepath.Join(filepath.FromSlash(at), filepath.FromSlash(p)))
		fixture[p] = string(data)
		return err
	})
	if err != nil {
		t.Fatal(err)
	}
	own := gittest.New(t)
	own.Write(fixture)
	m, err := report.BuildView(report.ViewOptions{Dir: own.Dir, Env: gittest.Env()})
	if err != nil {
		t.Fatalf("hypercase view in the fixture's own repository: %v", err)
	}
	if m.Root != "." || len(m.Corpora) == 0 {
		t.Errorf("hypercase view in the fixture's own repository shows the corpus root %q with %d corpora, want . with its corpora", m.Root, len(m.Corpora))
	}

	const want = at + " has a testdata/hypercase/ of its own, so it is the top of another repository, or of a copy of one, and no corpus root of this repository has it in it, at the working tree.\nRun the view in that repository, or name a corpus root of this one with --root, relative to the current directory."
	for _, tt := range []struct {
		name  string
		outer map[string]string
	}{
		{"no registry at the outer top", map[string]string{}},
		{"a registry at the outer top naming the top", map[string]string{
			"outer_test.go":                         "package outer_test\n",
			"testdata/hypercase/go/~/registry.json": string(registry.Registry{CorpusRoot: introot.TopDir(), TestFiles: []string{introot.TestFiles}, Update: registry.Update{Dir: introot.TopDir(), Command: fixtureUpdate + "=1 go test ./..."}}.Marshal()),
		}},
	} {
		t.Run(strings.ReplaceAll(tt.name, " ", "_"), func(t *testing.T) {
			t.Parallel()
			files := map[string]string{"go.mod": "module example.com/outer\n\ngo 1.27\n"}
			maps.Copy(files, tt.outer)
			for p, data := range fixture {
				files[path.Join(at, p)] = data
			}
			outer := gittest.New(t)
			outer.Write(files)
			for _, dir := range []string{at, at + "/testdata/script"} {
				_, err := report.BuildView(report.ViewOptions{Dir: filepath.Join(outer.Dir, filepath.FromSlash(dir)), Env: gittest.Env()})
				if err == nil || err.Error() != want {
					t.Errorf("hypercase view in %s, in place: %v, want the error %q", dir, err, want)
				}
			}
		})
	}
}
