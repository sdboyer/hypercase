package hypercase_test

import (
	"encoding/json"
	"fmt"
	"io/fs"
	"maps"
	"os"
	"path"
	"path/filepath"
	"slices"
	"strings"

	"github.com/sdboyer/hypercase"
	"github.com/sdboyer/hypercase/archive"
	"github.com/sdboyer/hypercase/decl"
	"github.com/sdboyer/hypercase/internal/registry"
	introot "github.com/sdboyer/hypercase/internal/root"
	"github.com/sdboyer/hypercase/root"
	"github.com/sdboyer/jenny"
)

// The module trees of hypercase's own corpus, and the suites over them. A
// package's registry is written by the run, and read by the report, the
// view, hypercase strip and the root-package check, the readers. The suites
// check that the readers find each registry the run writes, and that the
// run and the readers agree on the corpus root each registry the readers
// take records.

// A ModuleTree is a Go module's directory tree, as it is on disk: the
// input view's one tree, module/.
type ModuleTree struct{ fs.FS }

// treeDir is the name of a ModuleTree's tree in its input view.
const treeDir = "module"

var moduleTreeType = decl.Type[ModuleTree]{
	Dir:           "module",
	Description:   "A Go module's directory tree, under in/module/: its go.mod, the test files that make its packages, their registries, and any module nested in it.",
	Perturbations: []decl.Perturbation[ModuleTree]{underscored, inTestdata, nestedModule},
}

var (
	skippedPackage = decl.Flaw{
		Name:        "skipped-package",
		Description: "A directory with a test file lies where go test ./... skips it: in or below a directory named testdata or vendor, or one whose name starts with . or _.",
	}
	invalidCorpusRoot = decl.Flaw{
		Name:        "invalid-corpus-root",
		Description: "A registry records a corpus root that isn't a slash path relative to the module root, such as sheets/.",
	}
	nestedCorpusRoot = decl.Flaw{
		Name:        "nested-corpus-root",
		Description: "A registry records a corpus root that lies inside a module nested in the registry's own module.",
	}
)

var (
	underscored = decl.Perturbation[ModuleTree]{
		Name:        "underscored",
		Description: "Every file of the tree but its go.mod moved under _x/, a directory go test ./... skips.",
		Gives:       []decl.Flaw{skippedPackage},
		Probe:       probePackages,
		Jenny: jenny.For[ModuleTree]().New("underscored", func(base ModuleTree) (jenny.Files, error) {
			return moveUnder(base, "_x", nil)
		}),
	}
	inTestdata = decl.Perturbation[ModuleTree]{
		Name:        "in-testdata",
		Description: "Every file of the tree but its go.mod moved under testdata/, a directory go test ./... skips.",
		Gives:       []decl.Flaw{skippedPackage},
		Probe:       probePackages,
		Jenny: jenny.For[ModuleTree]().New("in-testdata", func(base ModuleTree) (jenny.Files, error) {
			return moveUnder(base, "testdata", nil)
		}),
	}
	nestedModule = decl.Perturbation[ModuleTree]{
		Name:        "nested-module",
		Description: "Every file of the tree but its go.mod moved under inner/, with a go.mod of its own, so they make a module nested in the tree's.",
		Keeps:       []decl.Flaw{skippedPackage, invalidCorpusRoot, nestedCorpusRoot},
		Jenny: jenny.For[ModuleTree]().New("nested-module", func(base ModuleTree) (jenny.Files, error) {
			return moveUnder(base, "inner", map[string]string{"inner/go.mod": "module example.com/sheets/inner\n"})
		}),
	}
)

// probePackages declines a base with no test file, which has no package for
// a perturbation to move where go test ./... skips it.
func probePackages(base ModuleTree) (string, bool) {
	tree, err := fs.Sub(base, treeDir)
	if err != nil {
		return err.Error(), false
	}
	dirs, err := treeDirs(tree)
	if err != nil {
		return err.Error(), false
	}
	for _, d := range dirs {
		if hasTestFile(tree, d) {
			return "", true
		}
	}
	return "the tree has no test file, so no package to move", false
}

// moveUnder returns the base's input view with every file of its tree but
// the tree's go.mod moved under dir, a slash path in the tree, and extra's
// files, by their paths in the tree, added.
func moveUnder(base ModuleTree, dir string, extra map[string]string) (jenny.Files, error) {
	paths, err := archive.Paths(base)
	if err != nil {
		return nil, err
	}
	files := map[string][]byte{}
	for _, p := range paths {
		data, err := fs.ReadFile(base, p)
		if err != nil {
			return nil, err
		}
		if rel, ok := strings.CutPrefix(p, treeDir+"/"); ok && rel != "go.mod" {
			p = path.Join(treeDir, dir, rel)
		}
		files[p] = data
	}
	for p, data := range extra {
		files[path.Join(treeDir, p)] = []byte(data)
	}
	var out jenny.Files
	for _, p := range slices.Sorted(maps.Keys(files)) {
		out = append(out, jenny.NewFile(p, files[p]))
	}
	return out, nil
}

var packagesSuite = hypercase.Suite[ModuleTree]{
	Name:        "packages",
	Description: "For each directory of the tree, in the module the go command finds for it, whether the run would write a package's registry there, and whether the readers, the report, the view, hypercase strip and the root-package check, find a registry written there. It fails where the run writes a registry the readers don't find. The readers' walk knows no language, so they find registries in directories the run refuses too.",
	Outputs: []decl.Output{
		{Pattern: "dirs.txt", Description: "Each directory of the tree, its module, whether the run writes its registry and where, or why the run refuses it, and whether the readers find a registry there.", Inputs: decl.AllInputs},
	},
	Run: func(t *hypercase.T, in ModuleTree) {
		tree, err := fs.Sub(in, treeDir)
		if err != nil {
			t.Fatal(err)
		}
		files, err := treeFiles(tree)
		if err != nil {
			t.Fatal(err)
		}
		dirs, err := treeDirs(tree)
		if err != nil {
			t.Fatal(err)
		}
		var b strings.Builder
		var refused []string // the directories with a test file that the run refuses
		for _, d := range dirs {
			fmt.Fprintln(&b, d)
			m, ok := introot.FindModule(tree, d)
			if !ok {
				fmt.Fprintln(&b, "  no go.mod in it or above it, so it is in no module")
				continue
			}
			fmt.Fprintf(&b, "  in the module at %s\n", m)
			rel := relIn(m, d)
			// Where a registry of d's package lies, from the module root.
			at := path.Join(rel, "testdata", registry.Name)
			mod, err := fs.Sub(tree, m)
			if err != nil {
				t.Fatal(err)
			}
			pkg, refusal := introot.PackageOf(mod, rel)
			switch {
			case refusal != nil:
				fmt.Fprintf(&b, "  the run refuses it: %v\n", refusal)
				if hasTestFile(tree, d) {
					refused = append(refused, d)
				}
			case registry.PathOf(pkg) != at:
				t.Errorf("%s: the run writes its registry at %s, and the suite reads it at %s", d, path.Join(m, registry.PathOf(pkg)), path.Join(m, at))
			default:
				fmt.Fprintf(&b, "  the run writes its registry at %s\n", path.Join(m, at))
			}
			withRegistry := maps.Clone(files)
			withRegistry[path.Join(m, at)] = []byte("{}\n")
			readMod, err := fs.Sub(archive.NewFS(withRegistry), m)
			if err != nil {
				t.Fatal(err)
			}
			pkgs, err := registry.FindFS(readMod)
			if err != nil {
				t.Fatal(err)
			}
			found := slices.ContainsFunc(pkgs, func(p introot.Pkg) bool { return p.Dir() == rel })
			if found {
				fmt.Fprintf(&b, "  the readers find a registry at %s\n", path.Join(m, at))
			} else {
				fmt.Fprintf(&b, "  the readers find no registry at %s\n", path.Join(m, at))
			}
			if refusal == nil && !found {
				t.Errorf("%s: the run writes its registry at %s, and the readers don't find it", d, path.Join(m, at))
			}
		}
		switch has := t.Has(skippedPackage); {
		case has && len(refused) == 0:
			t.Errorf("the input states %s, and the run refuses no directory with a test file", skippedPackage.Name)
		case !has && len(refused) > 0:
			t.Errorf("the run refuses %s, with a test file, and the input states no %s", strings.Join(refused, ", "), skippedPackage.Name)
		}
		t.WriteFile("dirs.txt", []byte(b.String()))
	},
}

// A rootVerdict is what the run or the readers make of a registry's corpus
// root: they take it, as the corpus root at dir, a slash path in the tree,
// or refuse it at a step, for why.
type rootVerdict struct {
	step int // 0 takes it; 1 refuses its path; 2 refuses it where it lies
	dir  string
	why  string
}

func (v rootVerdict) String() string {
	if v.step == 0 {
		return "the corpus root at " + v.dir
	}
	return "refused: " + v.why
}

var corpusRootsSuite = hypercase.Suite[ModuleTree]{
	Name:        "corpus-roots",
	Description: "For each registry the readers of each module find in the tree, whether they leave it out, as one that records its harness in another directory, and, for one they don't, whether the run would take the corpus root it records, by hypercase.Root and root.Find from the registry's package, and whether the readers take it, by registry.Peek and the module it lies in. It fails where they disagree.",
	Outputs: []decl.Output{
		{Pattern: "registries.txt", Description: "Each registry the readers of each module find in the tree, and the harness it records, where the readers leave it out for it, or else the corpus root it records, and whether the run and the readers each take it, with the corpus root's directory, or refuse it, and why.", Inputs: decl.AllInputs},
	},
	Run: func(t *hypercase.T, in ModuleTree) {
		tree, err := fs.Sub(in, treeDir)
		if err != nil {
			t.Fatal(err)
		}
		files, err := treeFiles(tree)
		if err != nil {
			t.Fatal(err)
		}
		dirs, err := treeDirs(tree)
		if err != nil {
			t.Fatal(err)
		}
		// root.Find reads the tree on disk.
		disk := t.TempDir()
		for p, data := range files {
			f := filepath.Join(disk, filepath.FromSlash(p))
			if err := os.MkdirAll(filepath.Dir(f), 0o755); err != nil {
				t.Fatal(err)
			}
			if err := os.WriteFile(f, data, 0o644); err != nil {
				t.Fatal(err)
			}
		}
		var b strings.Builder
		var refusedPath, refusedNested, found bool
		for _, m := range dirs {
			if !introot.IsModule(tree, m) {
				continue
			}
			mod, err := fs.Sub(tree, m)
			if err != nil {
				t.Fatal(err)
			}
			pkgs, err := registry.FindFS(mod)
			if err != nil {
				t.Fatal(err)
			}
			for _, pkg := range pkgs {
				found = true
				p := path.Join(m, registry.PathOf(pkg))
				data := files[p]
				if h, err := registry.Peek(data); err == nil && !h.At(pkg) {
					fmt.Fprintf(&b, "%s records the harness %s, and the readers of the module at %s find it in %s, so they leave it out\n", p, h.Harness.Dir(), m, pkg.Dir())
					continue
				}
				var head struct {
					CorpusRoot *string `json:"corpusRoot"`
				}
				if err := json.Unmarshal(data, &head); err != nil || head.CorpusRoot == nil {
					t.Errorf("%s records no corpus root as a string, and the suite compares what the run and the readers make of one", p)
					continue
				}
				given := *head.CorpusRoot

				var run rootVerdict
				if refusal := hypercase.RootRefusal(given); refusal != "" {
					run = rootVerdict{step: 1, why: refusal}
				} else if c, err := root.Find(filepath.Join(disk, filepath.FromSlash(path.Join(m, pkg.Dir()))), given); err != nil {
					run = rootVerdict{step: 2, why: err.Error()}
				} else {
					run = rootVerdict{dir: introot.Rel(disk, c.Dir())}
				}

				var readers rootVerdict
				if h, err := registry.Peek(data); err != nil {
					readers = rootVerdict{step: 1, why: err.Error()}
				} else if err := h.CorpusRoot.In(mod); err != nil {
					readers = rootVerdict{step: 2, why: err.Error()}
				} else {
					readers = rootVerdict{dir: path.Join(m, h.CorpusRoot.String())}
				}

				fmt.Fprintf(&b, "%s records the corpus root %q\n", p, given)
				fmt.Fprintf(&b, "  the run: %v\n", run)
				fmt.Fprintf(&b, "  the readers of the module at %s: %v\n", m, readers)
				if run.step != readers.step || run.dir != readers.dir {
					t.Errorf("%s: the run and the readers disagree on its corpus root:\n  the run: %v\n  the readers: %v", p, run, readers)
				}
				refusedPath = refusedPath || run.step == 1 || readers.step == 1
				refusedNested = refusedNested || run.step == 2 || readers.step == 2
			}
		}
		if !found {
			fmt.Fprintln(&b, "the readers find no registry in the tree")
		}
		for _, c := range []struct {
			flaw    decl.Flaw
			refused bool
			what    string
		}{
			{invalidCorpusRoot, refusedPath, "for its path"},
			{nestedCorpusRoot, refusedNested, "for the module it lies in"},
		} {
			switch has := t.Has(c.flaw); {
			case has && !c.refused:
				t.Errorf("the input states %s, and neither the run nor the readers refuse a corpus root %s", c.flaw.Name, c.what)
			case !has && c.refused:
				t.Errorf("a corpus root is refused %s, and the input states no %s", c.what, c.flaw.Name)
			}
		}
		t.WriteFile("registries.txt", []byte(b.String()))
	},
}

// treeFiles returns the files of a tree, by their slash paths in it.
func treeFiles(tree fs.FS) (map[string][]byte, error) {
	paths, err := archive.Paths(tree)
	if err != nil {
		return nil, err
	}
	files := map[string][]byte{}
	for _, p := range paths {
		if files[p], err = fs.ReadFile(tree, p); err != nil {
			return nil, err
		}
	}
	return files, nil
}

// treeDirs returns the directories of a tree, "." first, each before those
// below it, in lexical order.
func treeDirs(tree fs.FS) ([]string, error) {
	var dirs []string
	err := fs.WalkDir(tree, ".", func(p string, d fs.DirEntry, err error) error {
		if err == nil && d.IsDir() {
			dirs = append(dirs, p)
		}
		return err
	})
	return dirs, err
}

// hasTestFile reports whether the directory dir of a tree has a test file:
// a file whose name ends in _test.go, and that Go doesn't ignore.
func hasTestFile(tree fs.FS, dir string) bool {
	entries, err := fs.ReadDir(tree, dir)
	if err != nil {
		return false
	}
	for _, e := range entries {
		if e.Type().IsRegular() && strings.HasSuffix(e.Name(), "_test.go") && !introot.Ignored(e.Name()) {
			return true
		}
	}
	return false
}

// relIn returns dir, a slash path in a tree, relative to base, a directory
// at or above it.
func relIn(base, dir string) string {
	if base == "." {
		return dir
	}
	if dir == base {
		return "."
	}
	return strings.TrimPrefix(dir, base+"/")
}
