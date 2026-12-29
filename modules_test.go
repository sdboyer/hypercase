package hypercase_test

import (
	"errors"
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
	"github.com/sdboyer/hypercase/internal/lang"
	"github.com/sdboyer/hypercase/internal/registry"
	introot "github.com/sdboyer/hypercase/internal/root"
	"github.com/sdboyer/hypercase/root"
	"github.com/sdboyer/jenny"
)

// The module trees of hypercase's own corpus, and the suites over them. A
// package's run writes its registry at the top of its repository, naming
// its corpus root, and the report, the view, hypercase strip and the
// root-package check, the readers, read the registries there that name a
// corpus root. The suites check that the readers take each registry the
// run writes, where the run writes it.

// A ModuleTree is a Go module's directory tree, as it is on disk, the top
// of a git repository: the input view's one tree, module/.
type ModuleTree struct{ fs.FS }

// treeDir is the name of a ModuleTree's tree in its input view.
const treeDir = "module"

var moduleTreeType = decl.Type[ModuleTree]{
	Dir:           "module",
	Description:   "A Go module's directory tree, under in/module/, the top of a git repository: its go.mod, the test files that make its packages, its registries in its testdata/hypercase/, and any module nested in it.",
	Perturbations: []decl.Perturbation[ModuleTree]{underscored, inTestdata, nestedModule},
}

var skippedPackage = decl.Flaw{
	Name:        "skipped-package",
	Description: "A directory with a test file lies where go test ./... skips it: in or below a directory named testdata or vendor, or one whose name starts with . or _.",
}

var (
	underscored = decl.Perturbation[ModuleTree]{
		Name:        "underscored",
		Description: "Every file of the tree but its go.mod, its registries and any file named .git moved under _x/, a directory go test ./... skips, and each registry renamed for its package's new path, naming its corpus root's.",
		Gives:       []decl.Flaw{skippedPackage},
		Probe:       probePackages,
		Jenny: jenny.For[ModuleTree]().New("underscored", func(base ModuleTree) (jenny.Files, error) {
			return moveUnder(base, "_x", nil)
		}),
	}
	inTestdata = decl.Perturbation[ModuleTree]{
		Name:        "in-testdata",
		Description: "Every file of the tree but its go.mod, its registries and any file named .git moved under testdata/, a directory go test ./... skips, and each registry renamed for its package's new path, naming its corpus root's.",
		Gives:       []decl.Flaw{skippedPackage},
		Probe:       probePackages,
		Jenny: jenny.For[ModuleTree]().New("in-testdata", func(base ModuleTree) (jenny.Files, error) {
			return moveUnder(base, "testdata", nil)
		}),
	}
	nestedModule = decl.Perturbation[ModuleTree]{
		Name:        "nested-module",
		Description: "Every file of the tree but its go.mod, its registries and any file named .git moved under inner/, with a go.mod of its own, so they make a module nested in the tree's, and each registry renamed for its package's new path, naming its corpus root's.",
		Keeps:       []decl.Flaw{skippedPackage},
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
// the tree's go.mod and its registries moved under dir, a slash path in
// the tree, and extra's files, by their paths in the tree, added. Each
// registry stays in the tree's testdata/hypercase/, renamed for its
// package's path under dir, and names its corpus root's path under dir.
// A file named .git, a nested repository's, is left out: the variant's
// inputs are files in a harness directory, and git commits no file of
// that name.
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
		rel, ok := strings.CutPrefix(p, treeDir+"/")
		switch l, pkg, reg := registryFile(rel); {
		case path.Base(rel) == ".git":
			continue
		case !ok || rel == "go.mod":
		case reg:
			if p, data, err = moveRegistry(l, pkg, data, dir); err != nil {
				return nil, err
			}
		default:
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

// registryFile reports whether rel, a slash path in a tree, is a
// registry's file there, testdata/hypercase/<lang>/<harness>/registry.json,
// in its package's harness directory, and gives its language and its
// package.
func registryFile(rel string) (l string, pkg introot.RepoDir, ok bool) {
	in, ok := strings.CutPrefix(rel, introot.Registries+"/")
	if !ok {
		return "", introot.RepoDir{}, false
	}
	parts := strings.Split(in, "/")
	if len(parts) != 3 || parts[2] != introot.RegistryFile {
		return "", introot.RepoDir{}, false
	}
	pkg, ok = introot.PackageOfHarnessDir(parts[1])
	return parts[0], pkg, ok
}

// moveRegistry returns the registry data, of the language l and the
// package pkg, with its package and its corpus root moved under dir: its
// path in the input view, and what it records.
func moveRegistry(l string, pkg introot.RepoDir, data []byte, dir string) (string, []byte, error) {
	g, err := registry.Parse(data)
	if err != nil {
		return "", nil, fmt.Errorf("the registry of %s: %w", pkg, err)
	}
	if g.CorpusRoot, err = introot.ParseRepoDir(path.Join(dir, g.CorpusRoot.Dir())); err != nil {
		return "", nil, err
	}
	moved, err := introot.ParsePackage(path.Join(dir, pkg.Dir()))
	if err != nil {
		return "", nil, err
	}
	return path.Join(treeDir, registry.PathOf(l, moved)), g.Marshal(), nil
}

var packagesSuite = hypercase.Suite[ModuleTree]{
	Name:        "packages",
	Description: "For each directory of the tree, in the module the go command finds for it, whether the run would take a package there, and, over its module root and each corpus root at or above it that a registry of the tree names, where the run writes the package's registry and whether the readers of that corpus root take a registry written there. It fails where the run takes a package with a test file whose registry the readers refuse. The readers know no language, so they take registries of directories the run refuses too.",
	Outputs: []decl.Output{
		{Pattern: "dirs.txt", Description: "Each directory of the tree, its module, why the run refuses a package there, if it does, and over each corpus root, where the run writes its registry, or why it names none, and whether the readers take a registry written there, or why they refuse it.", Inputs: decl.AllInputs},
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
		named := namedRoots(registries(t, tree))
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
			mod, err := fs.Sub(tree, m)
			if err != nil {
				t.Fatal(err)
			}
			_, refusal := introot.PackageOf(mod, relIn(m, d))
			if refusal != nil {
				fmt.Fprintf(&b, "  the run refuses it: %v\n", refusal)
				if hasTestFile(tree, d) {
					refused = append(refused, d)
				}
			}
			pkg, err := introot.ParsePackage(d)
			for _, c := range rootsOf(named, m, d) {
				if err != nil {
					fmt.Fprintf(&b, "  over the corpus root %s, the run names no registry for it: %v\n", c, err)
					continue
				}
				at := registry.PathOf(lang.Go, pkg)
				withRegistry := maps.Clone(files)
				withRegistry[at] = registry.Registry{CorpusRoot: dirOf(t, c), TestFiles: []string{introot.TestFiles}, Update: registry.Update{Dir: dirOf(t, m), Command: treeUpdate}}.Marshal()
				took, why := readersTake(archive.NewFS(withRegistry), dirOf(t, c), at)
				fmt.Fprintf(&b, "  over the corpus root %s, the run writes its registry at %s, and the readers %s\n", c, at, why)
				if refusal == nil && hasTestFile(tree, d) && !took {
					t.Errorf("%s: the run writes its registry at %s, and the readers refuse it", d, at)
				}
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

// registries returns the files of a tree's testdata/hypercase/, by slash
// path from there.
func registries(t *hypercase.T, tree fs.FS) map[string][]byte {
	fi, err := fs.Stat(tree, introot.Registries)
	if err != nil || !fi.IsDir() {
		return nil
	}
	regs, err := treeFiles(mustSub(t, tree, introot.Registries))
	if err != nil {
		t.Fatal(err)
	}
	return regs
}

// namedRoots returns the corpus roots the registries regs name, by their
// heads, each once, in order, whatever else the readers make of them.
func namedRoots(regs map[string][]byte) []introot.RepoDir {
	var roots []introot.RepoDir
	for _, data := range regs {
		if h, err := registry.Peek(data); err == nil && !slices.Contains(roots, h.CorpusRoot) {
			roots = append(roots, h.CorpusRoot)
		}
	}
	slices.SortFunc(roots, func(a, b introot.RepoDir) int { return compareDirs(a.Dir(), b.Dir()) })
	return roots
}

// rootsOf returns the corpus roots over which the suite writes the
// registry of the package in d, a slash path in a tree: its module root
// m, and each corpus root at or above d that a registry of the tree names,
// among named, in the order treeDirs gives.
func rootsOf(named []introot.RepoDir, m, d string) []string {
	roots := []string{m}
	for c := d; ; c = path.Dir(c) {
		if slices.ContainsFunc(named, func(r introot.RepoDir) bool { return r.Dir() == c }) && !slices.Contains(roots, c) {
			roots = append(roots, c)
		}
		if c == "." {
			break
		}
	}
	slices.SortFunc(roots, compareDirs)
	return roots
}

// treeUpdate is the command of the update that writes the registries of
// a tree's packages.
const treeUpdate = "SHEETS_UPDATE_GOLDEN=1 go test ./..."

// dirOf is the directory dir of a tree, a slash path from its top, as a
// directory of the repository.
func dirOf(t *hypercase.T, dir string) introot.RepoDir {
	d, err := introot.ParseRepoDir(dir)
	if err != nil {
		t.Fatal(err)
	}
	return d
}

// compareDirs orders slash paths in a tree as treeDirs does: "." first,
// then by name.
func compareDirs(a, b string) int {
	switch {
	case a == b:
		return 0
	case a == ".":
		return -1
	case b == ".":
		return 1
	}
	return strings.Compare(a, b)
}

// readersTake reports whether the readers of the corpus root c take the
// registry p, a slash path from fsys's root, the top of the repository,
// and says what they make of it: that they take it, or why they refuse it.
func readersTake(fsys fs.FS, c introot.RepoDir, p string) (bool, string) {
	_, err := registry.ReadSet(fsys, c, false)
	var errs registry.SetErrors
	switch {
	case err == nil:
		return true, "take it"
	case !errors.As(err, &errs):
		return false, fmt.Sprintf("can't read the corpus root: %v", err)
	}
	for _, e := range errs {
		if e.Path == p {
			return false, fmt.Sprintf("refuse it: %v", e.Err)
		}
	}
	return true, "take it"
}

var corpusRootsSuite = hypercase.Suite[ModuleTree]{
	Name:        "corpus-roots",
	Description: "For each registry in the tree's testdata/hypercase/, whether the readers of the corpus root it names take it, where the run of its package, passing the corpus root to hypercase.Root, would write it, and the corpus root a command run in the package's directory finds. It fails where the readers take a registry the run would write elsewhere.",
	Outputs: []decl.Output{
		{Pattern: "registries.txt", Description: "Each registry of the tree, the corpus root it names, or why that can't be told, whether the readers take it, or why they refuse it, where the run of its package would write it, or why it writes none, and the corpus root a command run in the package's directory finds.", Inputs: decl.AllInputs},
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
		// A command finds its corpus root only where every reader takes
		// the tree's registries.
		found, findErr := registry.ReadRoots(tree)
		if findErr != nil && !errors.As(findErr, new(registry.SetErrors)) {
			t.Fatal(findErr)
		}
		regs := registries(t, tree)
		var b strings.Builder
		for _, rel := range slices.Sorted(maps.Keys(regs)) {
			p := path.Join(introot.Registries, rel)
			h, err := registry.Peek(regs[rel])
			if err != nil {
				fmt.Fprintf(&b, "%s, whose corpus root can't be told: %v\n", p, err)
				continue
			}
			c := h.CorpusRoot
			took, why := readersTake(tree, c, p)
			fmt.Fprintf(&b, "%s, of the corpus root %s\n", p, c)
			fmt.Fprintf(&b, "  the readers %s\n", why)
			l, pkg, ok := registryFile(p)
			switch {
			case !ok:
				fmt.Fprintln(&b, "  its name gives no package")
				continue
			case l != lang.Go:
				fmt.Fprintf(&b, "  it is a %s registry, which no Go run writes\n", l)
				continue
			}
			d := pkg.Dir()
			if fi, err := fs.Stat(tree, d); err != nil || !fi.IsDir() {
				fmt.Fprintf(&b, "  its package's directory, %s, is no directory of the tree\n", d)
				continue
			}
			run := runWrites(disk, tree, c.Dir(), d)
			fmt.Fprintf(&b, "  the run of the package at %s %s\n", d, run.say)
			if took && run.at != p {
				t.Errorf("%s: the readers take it, and the run of its package %s", p, run.say)
			}
			if findErr != nil {
				fmt.Fprintf(&b, "  a command run at %s finds no corpus root: the readers refuse a registry of the tree\n", d)
			} else if cr, ok, err := introot.NearestRoot(tree, found, pkg); err != nil {
				fmt.Fprintf(&b, "  a command run at %s finds no corpus root: %v\n", d, err)
			} else if ok {
				fmt.Fprintf(&b, "  a command run at %s finds the corpus root %s\n", d, cr)
			} else {
				fmt.Fprintf(&b, "  a command run at %s finds no corpus root\n", d)
			}
		}
		if len(regs) == 0 {
			fmt.Fprintln(&b, "the tree has no registry")
		}
		t.WriteFile("registries.txt", []byte(b.String()))
	},
}

// A runWrite is where the run of a package writes its registry, at, a
// slash path in the tree, empty where it writes none, and what the suite
// says of it.
type runWrite struct{ at, say string }

// runWrites returns where the run of the package in d, a slash path in
// tree, which disk has a copy of, writes its registry when it passes the
// corpus root c to hypercase.Root, as its path from the top of the
// repository, the tree's top.
func runWrites(disk string, tree fs.FS, c, d string) runWrite {
	m, ok := introot.FindModule(tree, d)
	if !ok {
		return runWrite{say: "writes none: it is in no module"}
	}
	given := introot.Rel(m, c)
	if refusal := hypercase.RootRefusal(given); refusal != "" {
		return runWrite{say: fmt.Sprintf("writes none: it refuses %q, the corpus root's path from the module at %s: %s", given, m, refusal)}
	}
	corpus, err := root.Find(filepath.Join(disk, filepath.FromSlash(d)), given)
	if err != nil {
		return runWrite{say: "writes none: " + err.Error()}
	}
	if corpus.Dir() != filepath.Join(disk, filepath.FromSlash(c)) {
		return runWrite{say: fmt.Sprintf("writes none: root.Find finds the corpus root at %s", introot.Rel(disk, corpus.Dir()))}
	}
	cd, err := introot.ParseRepoDir(c)
	if err != nil {
		return runWrite{say: "writes none: " + err.Error()}
	}
	switch re, err := registry.CheckRoot(tree, cd); {
	case err != nil:
		return runWrite{say: "writes none: " + err.Error()}
	case re != nil:
		return runWrite{say: "writes none: every reader would refuse its registry: " + re.Error()}
	}
	pkg, err := introot.ParsePackage(d)
	if err != nil {
		return runWrite{say: "writes none: " + err.Error()}
	}
	at := registry.PathOf(lang.Go, pkg)
	return runWrite{at: at, say: fmt.Sprintf("passes %q to hypercase.Root, and writes its registry at %s", given, at)}
}

// mustSub returns the directory dir of a tree as a tree of its own.
func mustSub(t *hypercase.T, tree fs.FS, dir string) fs.FS {
	sub, err := fs.Sub(tree, dir)
	if err != nil {
		t.Fatal(err)
	}
	return sub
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
