package hypercase

import (
	"bytes"
	"errors"
	"fmt"
	"io/fs"
	"maps"
	"os"
	"path"
	"path/filepath"
	"runtime"
	"runtime/debug"
	"slices"
	"strings"
	"sync"
	"testing"

	"github.com/sdboyer/hypercase/archive"
	"github.com/sdboyer/hypercase/decl"
	"github.com/sdboyer/hypercase/internal/conflict"
	"github.com/sdboyer/hypercase/internal/diff"
	hcmarks "github.com/sdboyer/hypercase/internal/hypercases"
	"github.com/sdboyer/hypercase/internal/lang"
	"github.com/sdboyer/hypercase/internal/registry"
	introot "github.com/sdboyer/hypercase/internal/root"
	"github.com/sdboyer/hypercase/internal/rootlock"
	"github.com/sdboyer/hypercase/internal/subtree"
	"github.com/sdboyer/hypercase/internal/walk"
	"github.com/sdboyer/hypercase/root"
)

// Test runs every input through every test the package registered, as
// subtests of t: one per corpus, one per input within it, named for its
// archive, and one per hypercase within that, named for its test. So
// TestCorpus/recipe/pancakes/scale is the hypercase of the input
// recipe/pancakes through the test scale. In the package that registers [RootPackage], Test
// first runs the root-package check, on t itself.
//
// Test runs one corpus after another, an archive's inputs one after another,
// its base first, and an input's hypercases one after another. In a package that
// registers [ConcurrentInputs], it runs the archives of a corpus at once, as
// parallel subtests.
//
// Without the project's update variable, Test only reads: each output is
// compared with its golden, and the package's registry with its own. With
// it set to 1, Test writes them.
//
// A corpus's inputs are the archives in its directory, testdata/<corpus>/
// under the corpus root: each regular file <name>.txtar whose name follows
// the naming rule. Test passes over an entry whose name Go ignores, one
// starting with . or _, but a temp file a write left, and fails on any
// other entry before any hypercase runs or anything is written. An update
// passes over a temp file too, since another package's write may be in
// flight there.
//
// The package's registry is at the top of its git repository, the nearest
// directory, from the package's upward, with a .git, at registry.json in
// its harness directory, testdata/hypercase/go/<dir>/, named by the
// package's path from the top, each / written ~:
// testdata/hypercase/go/_top/registry.json for a package at the top, and
// testdata/hypercase/go/cmd~sheet/registry.json for one at cmd/sheet. It
// records the package's corpus root, by its path from the top, and the
// patterns of the package's test files, so that the report, the view,
// hypercase strip and the root-package check, in any language, read every
// registry of the repository from testdata/hypercase/, take those that name
// their corpus root, and tell whether each is stale without knowing Go.
// Test refuses, and writes nothing for, a package in no git repository, as
// a module download is in none, and a package whose corpus root is outside
// its repository, as in a repository nested in it. Only a run of go test
// ./... compares the registry with what the package registers, so Test
// refuses, and writes nothing for, a package in a directory go test ./...
// skips: in or below a directory named testdata or vendor, or one whose
// name starts with . or _, inside the package's module. It refuses, too, a
// package none of whose files match its test file pattern, as where its
// test binary runs in another directory, since every reader would refuse
// its registry as stale. A run finds its corpus root by its directory, and
// Test fails where none is there, saying where it looked.
func Test(t *testing.T) {
	t.Helper()
	reg.mu.Lock()
	reg.started = true
	reg.mu.Unlock()

	r, ok := newRunner(t)
	if !ok {
		return
	}
	r.checkDescriptions(t)
	r.checkStatements(t)
	if r.update && r.refuseLinks(t) {
		return
	}
	if !r.listCorpora(t) {
		return
	}
	r.checkRegistry(t)
	// The corpus root's registries, read once and merged once. Registries
	// that can't be read, or that disagree, fail a normal run. They fail
	// no update, and stop none from writing what its hypercases make, so an
	// update can still write a registry that ends them.
	declared, regErr := r.readDeclared()
	if regErr != nil {
		r.refuseRegistries(t, regErr)
	}
	r.setOwners(declared)
	if !r.update && declared != nil {
		r.requireRootCheck(t, declared)
	}
	if r.rootPackage {
		if r.update {
			t.Logf("The root-package check for %s runs in normal runs, so it runs after the update: go test ./...", r.rootName())
		} else if declared != nil {
			r.rootCheck(t, declared)
		}
	}
	r.runCorpora(t)
	r.appliesToNoInput(t)
	r.runChecks(t, declared, regErr)
}

// refuseRegistries reports err, why ReadDeclared refused the corpus
// root's registries: the registries a registry.Set can't take, or the
// disagreements of those it takes. A normal run fails, for each registry
// the set can't take, with what the registry is and how to end it, and
// for each disagreement, with what it is and how to end it. An update
// fails on none, as it fails on no hypothesis another package's update
// may yet settle: the module's update runs packages at once, and other
// packages' updates may yet write some of the registries. It logs each,
// and the normal run after it fails on each still there. An error that is
// neither fails either run.
func (r *runner) refuseRegistries(t *testing.T, err error) {
	t.Helper()
	var errs registry.SetErrors
	var ds registry.Disagreements
	switch {
	case errors.As(err, &ds) && r.update:
		whys := make([]string, len(ds))
		for i, d := range ds {
			whys[i] = "  " + strings.ReplaceAll(d.Fact, "\n", "\n  ")
		}
		t.Logf("The update fails on none of the disagreements of the registries of %s:\n%s\nThe module's update runs packages at once, and other packages' updates may yet write some of the registries. The normal run after it fails on each disagreement still there, and says how to end it: go test ./...", r.rootName(), strings.Join(whys, "\n"))
		return
	case errors.As(err, &ds):
		for _, d := range ds {
			t.Errorf("the registries of %s disagree: %s\n%s", r.rootName(), d.Fact, d.Fix)
		}
		return
	case !errors.As(err, &errs):
		t.Errorf("reading the registries of %s: %v", r.rootName(), err)
		return
	}
	if r.update {
		whys := make([]string, len(errs))
		for i, e := range errs {
			whys[i] = fmt.Sprintf("  %s: %v", r.inTop(e.Path), e.Err)
			if ce := (*conflict.Error)(nil); errors.As(e.Err, &ce) {
				whys[i] = "  " + (&conflict.Error{Path: r.inTop(e.Path), Offset: ce.Offset}).Error()
			}
		}
		t.Logf("The update fails on none of the registries the run refuses:\n%s\nThe module's update runs packages at once, and other packages' updates may yet write some of them. The normal run after it fails on each still refused, and says how to end it: go test ./...", strings.Join(whys, "\n"))
		return
	}
	for _, e := range errs {
		reg := r.inTop(e.Path)
		// dir is the harness directory of a refused registry, whose other
		// files go with it.
		dir := r.inTop(path.Dir(e.Path)) + "/"
		ce := (*conflict.Error)(nil)
		switch {
		case errors.As(e.Err, &ce):
			t.Errorf("%s has git's conflict markers at byte %d. %s", reg, ce.Offset, conflict.Procedure)
		case errors.As(e.Err, new(*registry.StaleError)):
			t.Errorf("%s is a registry, and %v.\nDelete its harness directory, %s, or restore its package's tests.", reg, e.Err, dir)
		case errors.As(e.Err, new(*registry.TempError)):
			t.Errorf("%s is a temp file left by a write that was cut short.\nDelete it.", reg)
		case errors.As(e.Err, new(*registry.LinkError)):
			t.Errorf("%s is a registry, and %v.\nDelete its harness directory, %s, and run its package's tests by the package's real path.", reg, e.Err, dir)
		case errors.As(e.Err, new(*registry.OutsideError)):
			t.Errorf("%s is a registry, and %v.\nDelete its harness directory, %s, and pass hypercase.Root, in its package, a corpus root in the package's repository.", reg, e.Err, dir)
		case errors.As(e.Err, new(*registry.RootError)):
			t.Errorf("%s is a registry, and %v.\nDelete its harness directory, %s, and pass hypercase.Root, in its package, the corpus root's real path, a directory of the package's repository.", reg, e.Err, dir)
		case errors.As(e.Err, new(*registry.NoRegistryError)) && e.Path == r.harness:
			// The package's own registry is missing, which checkRegistry
			// reports, with the update that writes it.
		case errors.As(e.Err, new(*registry.NoRegistryError)):
			t.Errorf("%s can't be read: %v, so the run can't tell what corpus root it names, or the update that writes it.\nDelete it, or run the update that writes its %s.", reg, e.Err, introot.RegistryFile)
		case e.Unowned && path.Base(e.Path) == introot.RegistryFile:
			t.Errorf("%s can't be read: %v, so the run can't tell what corpus root it names, or the update that writes it.\nFix the file, or delete its harness directory, %s.", reg, e.Err, dir)
		case e.Unowned:
			t.Errorf("%s can't be read: %v, so the run can't tell what corpus root it names, or the update that writes it.\nFix the file, or delete it.", reg, e.Err)
		case e.Lang == lang.Go && e.Package == r.pkgAt:
			t.Errorf("%s can't be read: %v.\nRun %s to write it.", reg, e.Err, r.updateCmd())
		default:
			t.Errorf("%s can't be read: %v.\nRun the update of the %s package in %s to write it.", reg, e.Err, e.Lang, r.inTop(e.Package.Dir()))
		}
	}
}

// refuseLinks reports whether the update refuses to run, and fails it
// when it does: when a walk of the corpus root's testdata/, as the
// root-package check walks it but into the directories it passes over
// too, finds a symbolic link there, testdata/ itself included, or can't
// finish, and likewise the package's harness directory, where the update
// writes, and each directory on the way to it from the repository's top.
// Every write the update makes would go through such a link, and the check
// runs in normal runs alone, so the update walks before it writes
// anything. A link made while the update runs is left to the next normal
// run's check.
//
// The check passes over the repository's registries, and leaves another
// corpus root to that root's check. The update's walk of testdata/ passes
// over the repository's testdata/hypercase/ alone, where it walks only the
// package's harness directory, so it refuses every link under this root's
// testdata/, some that no check reports among them: one in another corpus
// root's directory, outside that root's own testdata/.
func (r *runner) refuseLinks(t *testing.T) bool {
	t.Helper()
	td := r.abs(r.root.Testdata())
	// The repository's testdata/hypercase/, by its path under td, where td
	// is the repository's testdata/, the walk of td passes over.
	var registries string
	if a, err := os.Stat(td); err == nil {
		if b, err := os.Stat(filepath.Join(r.top, filepath.FromSlash(path.Dir(introot.Registries)))); err == nil && os.SameFile(a, b) {
			registries = filepath.Join(td, path.Base(introot.Registries))
		}
	}
	var links []string
	refused := func(dir string, err error) bool {
		t.Errorf("reading %s: %v, so the update wrote nothing.\nFix what failed, then run %s again.", r.rel(dir), err, r.updateCmd())
		return true
	}
	if _, err := os.Lstat(td); err == nil {
		found, err := walk.LinksOutside(td, registries)
		if err != nil {
			return refused(td, err)
		}
		links = append(links, found...)
	} else if !errors.Is(err, fs.ErrNotExist) {
		return refused(td, err)
	}
	// The harness directory, and each directory on the way to it, but one
	// the walk of testdata/ found already.
	dir := r.top
	for _, name := range strings.Split(r.harness, "/") {
		dir = filepath.Join(dir, name)
		fi, err := os.Lstat(dir)
		switch {
		case errors.Is(err, fs.ErrNotExist):
			dir = ""
		case err != nil:
			return refused(dir, err)
		case fi.Mode()&fs.ModeSymlink != 0:
			if !slices.Contains(links, dir) {
				links = append(links, dir)
			}
			dir = ""
		}
		if dir == "" {
			break
		}
	}
	if dir != "" {
		found, err := walk.Links(dir)
		if err != nil {
			return refused(dir, err)
		}
		links = append(links, found...)
	}
	if len(links) > 0 {
		slices.Sort(links)
		reason, it := walk.LinkReason(td, links, r.rel)
		t.Errorf("%s, so the update wrote nothing.\n"+walk.LinkFix+", then run %s again.", reason, it, r.updateCmd())
		return true
	}
	return false
}

// runner is one call of Test.
type runner struct {
	update      bool
	updateVar   string
	renderError func(in fs.FS, err error) []byte
	codes       func(err error) []string
	positions   func(in fs.FS, err error) []decl.Range
	issueLinks  []decl.IssueLink
	moduleRoot  string
	pkg         introot.Pkg
	pkgDir      string // the package's directory, on disk
	root        introot.CorpusRoot
	corpusRoot  string // the corpus root's directory, on disk
	// top is the top of the package's repository, on disk, where its
	// registry is, and pkgAt and rootAt are the package's directory and
	// the corpus root's, from there. updateAt is the directory, from
	// there, that the package's registry records its update is run in.
	top     string
	harness string // the package's harness directory, a slash path from top
	// harnessFS is the tree at top, which the run reads harness
	// directories from.
	harnessFS *harnessFS
	pkgAt     introot.RepoDir
	rootAt    introot.RepoDir
	updateAt  introot.RepoDir
	// others are the other corpus roots the repository's registries name,
	// on disk, which the archive walk of the corpus root's testdata/
	// passes over, as readDeclared reads them.
	others      []string
	rootPackage bool
	flaws       []decl.Flaw
	properties  []decl.Property
	types       []*corpusType
	morphisms   []*morphism // owned and used
	// owners are the packages that own the file morphisms and the
	// perturbations the package uses, as the corpus root's registries
	// record them, whose harness directories a run reads those files from.
	owners   owners
	tests    []*aTest                   // sorted by name
	plans    []*plan                    // one per corpus type and per suite's Corpus, by directory
	corpora  map[string][]string        // each morphism's and suite's corpus directories, sorted
	paths    map[string][]registry.Path // each morphism's and suite's path from each of its corpora, in their order
	stats    map[string]*testStats
	owned    map[*perturbation]bool    // the types' perturbations the package owns
	products map[*morphism]*corpusType // each file morphism's product's corpus type
	checks   []Check                   // corpus checks, hypotheses and cross-checks, sorted by name
	// predicateCorpora and predicatePaths are each hypothesis's
	// predicate's corpus directories, sorted, and its path from each, by
	// the hypothesis's name. classified is what each predicate said of each
	// input whose hypercases ran, by the hypothesis's name and then the input's.
	// ran holds the inputs whose subtests ran, by name: -run and -skip keep
	// the others from running.
	predicateCorpora map[string][]string
	predicatePaths   map[string][]registry.Path
	classified       map[string]map[string]classification
	ran              map[string]bool
	// concurrent records that the package registers ConcurrentInputs, so
	// each corpus's archives run at once. mu guards what their hypercases
	// change of the runner: the counts in stats, classified and ran.
	concurrent bool
	mu         *sync.Mutex
}

// testStats counts a suite's hypercases, for the check that it applies to some
// input.
type testStats struct {
	total   int // the hypercases the suite has: its corpora's archives whose hypercases run
	ran     int // those that ran, which -run can make fewer
	applied int // those the suite's probe said were for it
}

func newRunner(t *testing.T) (*runner, bool) {
	t.Helper()
	reg.mu.Lock()
	project, flaws, properties, tests := reg.project, slices.Clone(reg.flaws), slices.Clone(reg.properties), slices.Clone(reg.tests)
	types, morphisms := slices.Clone(reg.types), slices.Clone(reg.morphisms)
	ownedPerturbations, checks := slices.Clone(reg.ownedPerturbations), slices.Clone(reg.checks)
	corpusRoot, rootSet, rootPackage, concurrent := reg.root, reg.rootSet, reg.rootPackage, reg.concurrentInputs
	reg.mu.Unlock()
	if project == nil {
		t.Errorf("the package registered no decl.Project.\nRegister the project, with its UpdateVar, from an init function.")
		return nil, false
	}
	r := &runner{
		updateVar:   project.UpdateVar,
		renderError: project.RenderError,
		codes:       project.Codes,
		positions:   project.Positions,
		issueLinks:  slices.Clone(project.IssueLinks),
		root:        corpusRoot,
		rootPackage: rootPackage,
		flaws:       flaws,
		properties:  properties,
		types:       types,
		morphisms:   morphisms,
		tests:       tests,
		checks:      checks,
		corpora:     map[string][]string{},
		paths:       map[string][]registry.Path{},
		stats:       map[string]*testStats{},

		predicateCorpora: map[string][]string{},
		predicatePaths:   map[string][]registry.Path{},
		classified:       map[string]map[string]classification{},
		ran:              map[string]bool{},
		concurrent:       concurrent,
		mu:               &sync.Mutex{},
	}
	slices.SortFunc(r.tests, func(a, b *aTest) int { return strings.Compare(a.name, b.name) })
	slices.SortFunc(r.checks, func(a, b Check) int { return strings.Compare(a.Name, b.Name) })
	for _, c := range r.tests {
		r.stats[c.name] = &testStats{}
	}
	switch v := os.Getenv(project.UpdateVar); v {
	case "":
	case "1":
		r.update = true
	default:
		t.Errorf("%s is set to %q.\nSet it to 1 to run an update, or unset it.", project.UpdateVar, v)
		return nil, false
	}
	wd, err := os.Getwd()
	if err != nil {
		t.Errorf("finding the package's directory: %v", err)
		return nil, false
	}
	corpus, err := root.Find(wd, r.root.String())
	if err != nil {
		t.Errorf("finding the module root: %v", err)
		return nil, false
	}
	r.moduleRoot, r.corpusRoot = corpus.Module(), corpus.Dir()
	if r.pkg, err = introot.PackageOf(os.DirFS(r.moduleRoot), r.rel(wd)); err != nil {
		t.Errorf("%v, so no run of it would compare the package's registry with what the package registers. The run writes nothing.\nMove the package to a directory go test ./... looks in, or make its directory a module of its own, with a go.mod.", err)
		return nil, false
	}
	r.pkgDir = r.abs(r.pkg.Dir())
	if !r.findRepo(t) || !r.findRoot(t) {
		return nil, false
	}
	switch link, err := registry.PackageLink(os.DirFS(r.top), r.pkgAt); {
	case err != nil:
		t.Errorf("reading the package's path from the top of its repository: %v", err)
		return nil, false
	case link != "":
		t.Errorf("every reader would refuse the package's registry: %v. The run writes nothing.\nRun the package's tests by its real path.", &registry.LinkError{Package: r.pkgAt, Link: link})
		return nil, false
	}
	switch re, err := registry.CheckRoot(os.DirFS(r.top), r.rootAt); {
	case err != nil:
		t.Errorf("reading the path of %s from the top of its repository: %v", r.rootName(), err)
		return nil, false
	case re != nil:
		t.Errorf("every reader would refuse the package's registry: %v. The run writes nothing.\nPass hypercase.Root the corpus root's real path, a directory of the package's repository.", re)
		return nil, false
	}
	// go test builds a package's test binary only where a file matches the
	// pattern, and runs it in the package's directory, so this refuses only
	// a test binary run in another directory. A reader matches the pattern
	// against the files of the package's directory, as this does, so the
	// readers accept each registry the run writes.
	testFiles := []string{introot.TestFiles}
	switch tested, err := registry.PackageTested(os.DirFS(r.top), r.pkgAt, testFiles); {
	case err != nil:
		t.Errorf("reading the package's test files: %v", err)
		return nil, false
	case !tested:
		t.Errorf("every reader would refuse the package's registry: %v. The run writes nothing.\nRun hypercase.Test from a test file those patterns cover.", &registry.StaleError{Patterns: testFiles})
		return nil, false
	}
	// A package elsewhere registers the check for the module-root corpus
	// where it names that corpus root explicitly, with hypercase.Root(".").
	if rootPackage && r.root == introot.ModuleRoot() && !rootSet && r.pkg.Dir() != "." {
		t.Errorf("the package registers the root-package check for the module-root corpus, and is not the module's root package, %s.\nRegister hypercase.RootPackage() in the module's root package, or pass this package's corpus root with hypercase.Root.", r.moduleRoot)
		return nil, false
	}
	related := r.checkRelations(t, ownedPerturbations)
	related = r.checkHypothesisRelations(t) && related
	return r, r.planPaths(t) && related
}

// checkRelations checks what relates two registrations, once
// initialization is over: each flaw a perturbation gives or keeps is
// registered, each perturbation the package owns is one a corpus type it
// registers lists, and each file morphism's product is a corpus type it
// registers.
func (r *runner) checkRelations(t *testing.T, ownedPerturbations []*perturbation) bool {
	t.Helper()
	ok := r.checkPerturbationRelations(t, ownedPerturbations)
	r.products = map[*morphism]*corpusType{}
	for _, l := range r.morphisms {
		if !l.file {
			continue
		}
		i := slices.IndexFunc(r.types, func(ct *corpusType) bool { return ct.goType == l.out })
		if i < 0 {
			t.Errorf("the file morphism %s's product, %s, is a corpus type the package doesn't register.\nRegister the corpus type, whose input view the morphism's product is.", l.name, l.out)
			ok = false
			continue
		}
		r.products[l] = r.types[i]
	}
	if !ok {
		t.Log("No test runs until the registrations agree.")
	}
	return ok
}

// checkRegistered checks that each flaw of one of a registration's
// lists is one the package registers, as it registers it: what names the
// registration, as "the perturbation circle", verb says what it does with
// the list's flaws, as "gives", and list names the list, as
// "circle's Gives".
func checkRegistered(t *testing.T, what, verb, list string, ps []decl.Flaw) bool {
	t.Helper()
	ok := true
	for _, p := range ps {
		q, found := reg.flaw(p.Name)
		switch {
		case !found:
			t.Errorf("%s %s %s, and the package registers no flaw of that name.\nRegister the flaw, or remove it from %s.", what, verb, p.Name, list)
			ok = false
		case q != p:
			t.Errorf("%s %s a flaw named %s, which the package registers with another description.\nKeep one declaration of %s, with one description: register it, and list it in %s.", what, verb, p.Name, p.Name, list)
			ok = false
		}
	}
	return ok
}

// flaw returns the flaw of a name the package registers.
func (r *runner) flaw(name string) (decl.Flaw, bool) {
	for _, p := range r.flaws {
		if p.Name == name {
			return p, true
		}
	}
	return decl.Flaw{}, false
}

// updateCmd is the command that runs an update.
func (r *runner) updateCmd() string {
	return r.updateVar + "=1 go test ./..."
}

// ownUpdate is the update the package's registry records: updateCmd, run
// in updateAt.
func (r *runner) ownUpdate() registry.Update {
	return registry.Update{Dir: r.updateAt, Command: r.updateCmd()}
}

// rel returns a path relative to the module root, with slashes, so a
// message reads the same wherever go test ran.
func (r *runner) rel(p string) string { return introot.Rel(r.moduleRoot, p) }

// underRoot returns rel, a slash path from the corpus root, on disk.
func (r *runner) underRoot(rel string) string {
	return filepath.Join(r.corpusRoot, filepath.FromSlash(rel))
}

// inRoot returns rel, a slash path from the corpus root, relative to the
// module root, as rel gives it.
func (r *runner) inRoot(rel string) string { return r.rel(r.underRoot(rel)) }

// rootFS returns the corpus root's directory as a file system, whose paths
// are slash paths from the corpus root.
func (r *runner) rootFS() fs.FS { return os.DirFS(r.corpusRoot) }

// findRepo reports whether the run finds the package's repository, where
// the package's registry is, at its top, the nearest directory with a
// .git from the package's directory upward, and the corpus root in it,
// and fails it where it doesn't: where the package is in no git
// repository, as a module download is in none; where the package's path
// from the top can't name a registry's file; and where the corpus root's
// repository, the nearest with a .git from the corpus root upward, isn't
// the package's, as where either is in a repository nested in the
// other's, so that no reader of the corpus root reads the package's
// registry. So no directory of the package's path from the top is the
// top of another repository, as every reader requires. It sets top, pkgAt
// and rootAt, and updateAt: the module root, where the module root is in
// the package's repository, and else, where the module root is above the
// top, the top, where go test ./... runs every package of the module in
// the repository.
func (r *runner) findRepo(t *testing.T) bool {
	t.Helper()
	top, rel, err := introot.RepoOnDisk(r.pkgDir)
	switch {
	case errors.As(err, new(*introot.NoRepoError)):
		t.Errorf("the run finds no repository of the package: %v. A repository's registries are at its top, the nearest directory with a .git, so the run writes nothing. A module download is in no repository, so a run from one finds none.\nRun the package's tests in a git checkout of its repository.", err)
		return false
	case err != nil:
		t.Errorf("finding the package's repository: %v", err)
		return false
	}
	if r.pkgAt, err = introot.ParsePackage(rel); err != nil {
		t.Errorf("the package's path from the top of its repository is %v, so no registry is named for it. The run writes nothing.\nRename the package's directory.", err)
		return false
	}
	r.top = top
	r.harness = registry.DirOf(lang.Go, r.pkgAt)
	r.harnessFS = newHarnessFS(os.DirFS(top), r.harness)
	ctop, crel, err := introot.RepoOnDisk(r.corpusRoot)
	if err != nil && !errors.As(err, new(*introot.NoRepoError)) {
		t.Errorf("finding the repository of %s: %v", r.rootName(), err)
		return false
	}
	if err != nil || ctop != top {
		t.Errorf("%s is outside the package's repository, whose top is %s, from the module root, as where either is in a repository nested in the other's, and the package's registry is at the top of the package's repository, where no reader of the corpus root reads it. The run writes nothing.\nPass hypercase.Root a corpus root in the package's repository.", r.rootName(), r.rel(top))
		return false
	}
	if r.rootAt, err = introot.ParseRepoDir(crel); err != nil {
		t.Errorf("finding %s in the package's repository: %v", r.rootName(), err)
		return false
	}
	mtop, mrel, err := introot.RepoOnDisk(r.moduleRoot)
	switch {
	case err != nil && !errors.As(err, new(*introot.NoRepoError)):
		t.Errorf("finding the repository of the module root: %v", err)
		return false
	case err != nil || mtop != top:
		r.updateAt = introot.TopDir()
	default:
		if r.updateAt, err = introot.ParseRepoDir(mrel); err != nil {
			t.Errorf("finding the module root in the package's repository: %v", err)
			return false
		}
	}
	return true
}

// findRoot reports whether the run finds its corpus root, and fails it,
// saying where it looked, where it doesn't: it finds the corpus root by
// its directory. An update writes the package's registry, which names the
// corpus root, and a normal run compares the package's registry with what
// the package registers, so where no registry names the corpus root yet,
// the normal run fails on the package's registry, and says to run the
// update.
func (r *runner) findRoot(t *testing.T) bool {
	t.Helper()
	if fi, err := os.Stat(r.corpusRoot); err != nil || !fi.IsDir() {
		t.Errorf("the run can't find %s, which the package passes to hypercase.Root: it looked for the directory %s, from the module root, and none is there, so it writes nothing.\nMake the directory, or pass hypercase.Root the corpus root's path from the module root.", r.rootName(), r.rel(r.corpusRoot))
		return false
	}
	return true
}

// readDeclared reads the corpus root's registries, as
// registry.ReadDeclared does, from the top of the package's repository,
// as a reader of the repository's tree reads them, and sets others. In an
// update, other packages' writes may be in flight there.
func (r *runner) readDeclared() (*registry.Declared, error) {
	d, err := registry.ReadDeclared(os.DirFS(r.top), r.rootAt, r.update)
	if err == nil {
		r.others = walk.Others(r.top, r.rootAt, d.Roots)
	}
	return d, err
}

// inTop returns rel, a slash path from the top of the package's
// repository, relative to the module root, as rel gives it.
func (r *runner) inTop(rel string) string {
	return r.rel(filepath.Join(r.top, filepath.FromSlash(rel)))
}

// abs returns rel, a slash path from the module root, on disk.
func (r *runner) abs(rel string) string { return filepath.Join(r.moduleRoot, filepath.FromSlash(rel)) }

// lockPath is the path of the corpus root's lock, on disk, which the run
// takes around the writes and reads of harness directories, as rootlock
// says.
func (r *runner) lockPath() string { return introot.LockIn(r.corpusRoot) }

// rootName names the corpus root in a message.
func (r *runner) rootName() string { return r.root.Named() }

func (r *runner) checkDescriptions(t *testing.T) {
	t.Helper()
	for _, p := range r.flaws {
		if strings.TrimSpace(p.Description) == "" {
			t.Errorf("the flaw %s has no description.\nAdd one: it says what the fact about an input is, in prose.", p.Name)
		}
	}
	for _, ct := range r.types {
		if strings.TrimSpace(ct.description) == "" {
			t.Errorf("the corpus type %s, of testdata/%s/, has no description.\nAdd one: it says what the type's inputs are, in prose.", ct.goType, ct.dir)
		}
		for _, tr := range ct.perturbations {
			if strings.TrimSpace(tr.description) == "" {
				t.Errorf("the perturbation %s, of the corpus type %s, has no description.\nAdd one: it says what the perturbation changes, in prose, and it describes each variant the perturbation makes.", tr.name, ct.goType)
			}
		}
	}
	for _, l := range r.morphisms {
		if !l.owned {
			r.checkTestDescriptions(t, "morphism", l.name, l.description, l.outputs)
		}
		for _, o := range l.product {
			if strings.TrimSpace(o.Description) == "" {
				t.Errorf("the morphism %s declares the product file %s with no description.\nAdd one: it says what the files hold, in prose.", l.name, o.Pattern)
			}
		}
	}
	for _, c := range r.tests {
		r.checkTestDescriptions(t, c.kind(), c.name, c.description, c.outputs)
		if cl := c.classifier; cl != nil && strings.TrimSpace(cl.description) == "" {
			t.Errorf("the suite %s's classifier %s has no description.\nAdd one: it says what the classifier's details mean, in prose.", c.name, cl.name)
		}
	}
	for _, p := range r.properties {
		if strings.TrimSpace(p.Description) == "" {
			t.Errorf("the property %s has no description.\nAdd one: it says what the fact about an input is, in prose.", p.Name)
		}
	}
	for _, c := range r.checks {
		switch {
		case strings.TrimSpace(c.Description) != "":
		case c.hypothesis != nil:
			t.Errorf("the hypothesis %s has no description.\nAdd one: it says what the hypothesis claims, in prose.", c.Name)
		case c.crossCheck != nil:
			t.Errorf("the cross-check %s has no description.\nAdd one: it says what the cross-check's tests have in common, in prose.", c.Name)
		default:
			t.Errorf("the corpus check %s has no description.\nAdd one: it says what the check asserts, in prose.", c.Name)
		}
		if h := c.hypothesis; h != nil && h.predicate != nil && strings.TrimSpace(h.predicate.description) == "" {
			t.Errorf("the hypothesis %s's predicate has no description.\nAdd one: it says how the predicate classifies an input, in prose.", c.Name)
		}
	}
}

func (r *runner) checkTestDescriptions(t *testing.T, kind, name, description string, outputs []decl.Output) {
	t.Helper()
	if strings.TrimSpace(description) == "" {
		t.Errorf("the %s %s has no description.\nAdd one: it says what the %s does, in prose.", kind, name, kind)
	}
	for _, o := range outputs {
		if strings.TrimSpace(o.Description) == "" {
			t.Errorf("the %s %s declares the output %s with no description.\nAdd one: it says what the files hold, in prose.", kind, name, o.Pattern)
		}
	}
}

// requireRootCheck fails for each language of the corpus root's registries,
// merged as d, none of whose registries records the root-package check, as
// d.Unchecked finds them: nothing else reports what no test of that
// language owns, and a corpus root has a root package in each language
// whose tests run over it, so that each language's runs check it as a
// whole. A run of any language fails for each, as the report, the view,
// hypercase strip and snapshot.Create refuse the registries. Updates write
// registries, so only a normal run checks.
func (r *runner) requireRootCheck(t *testing.T, d *registry.Declared) {
	t.Helper()
	for _, e := range d.Unchecked() {
		t.Errorf("for %s, %v.\n%s", r.rootName(), e, e.Fix())
	}
}

// A plannedArchive is an archive whose hypercases run, with its variants.
type plannedArchive struct {
	name   string // the archive's name
	corpus string // its corpus's directory
	path   string
	data   []byte
	// a is the archive merged with the files of the package's harness
	// directory, and of those of the packages that own the file
	// morphisms and perturbations it uses, as readInput merges them; own
	// are the files of the package's own, by their members' names, as the
	// update found them before it wrote.
	a        *archive.Archive
	own      map[string][]byte
	base     archive.Base // read once, for the base's hypercases and the variants'
	variants []*plannedVariant
}

// inputs counts the archive's inputs whose hypercases run: its base, and each
// variant a perturbation doesn't decline or fail on.
func (pc plannedArchive) inputs() int {
	n := 1
	for _, v := range pc.variants {
		if v.runs() {
			n++
		}
	}
	return n
}

// reads reports whether the package reads the plan's corpus: whether its
// tests run over the corpus type, or its hypotheses' predicates classify
// its inputs, or it owns one of the type's perturbations.
func (r *runner) reads(p *plan) bool {
	return len(p.tests) > 0 || len(p.predicates) > 0 || slices.ContainsFunc(p.root.perturbations, func(tr *perturbation) bool { return r.owned[tr] })
}

// listCorpora lists the inputs of each corpus the package reads, with
// walk.Inputs, before any hypercase runs or anything is written, and reports
// whether it listed them all. It fails the run on the first entry of a
// corpus's directory that is no input. An update passes over a temp file
// a write leaves, since another package's write may be in flight there;
// a normal run fails on it. First, it fails the run on a symbolic link in
// place of testdata/ or of a corpus's directory, or anywhere in one, which
// a run would read through, in the words the root-package check, hypercase
// strip and an update give it.
func (r *runner) listCorpora(t *testing.T) bool {
	t.Helper()
	var read []*plan
	for _, p := range r.plans {
		if r.reads(p) {
			read = append(read, p)
		}
	}
	if len(read) == 0 {
		return true
	}
	td := r.abs(r.root.Testdata())
	var links []string
	if fi, err := os.Lstat(td); err == nil && fi.Mode()&fs.ModeSymlink != 0 {
		links = []string{td}
	}
	for _, p := range read {
		if links != nil && links[0] == td {
			break
		}
		dir := r.abs(r.root.Corpus(p.root.dir))
		if _, err := os.Lstat(dir); errors.Is(err, fs.ErrNotExist) {
			continue
		}
		found, err := walk.Links(dir)
		if err != nil {
			t.Errorf("reading %s: %v", r.rel(dir), err)
			return false
		}
		links = append(links, found...)
	}
	if len(links) > 0 {
		reason, it := walk.LinkReason(td, links, r.rel)
		t.Errorf("%s.\n"+walk.LinkFix+".", reason, it)
		return false
	}
	fsys := r.rootFS()
	for _, p := range read {
		dir := introot.Corpus(p.root.dir)
		inputs, err := walk.Inputs(fsys, dir, r.update)
		var e *walk.EntryError
		switch {
		case errors.As(err, &e) && e.Reason == "":
			t.Errorf("%s is a temp file left by a write that was cut short.\n%s.", r.inRoot(e.Path), e.Fix)
			return false
		case errors.As(err, &e):
			t.Errorf("%s is no archive a run reads: %s.\n%s.", r.inRoot(e.Path), e.Reason, e.Fix)
			return false
		case err != nil:
			t.Errorf("reading %s: %v", r.inRoot(dir), err)
			return false
		}
		p.inputs = inputs
	}
	return true
}

// runCorpora runs the inputs of each corpus the package reads, one corpus
// after another, and, in a package that registers ConcurrentInputs, a
// corpus's archives at once. It reads every archive first, outside the
// subtests, then finds the stale files of the package's harness
// directory, as staleFiles does, before any hypercase runs, then makes each
// perturbation's variants, so the count of each suite's hypercases doesn't
// depend on -run.
func (r *runner) runCorpora(t *testing.T) {
	t.Helper()
	read := map[*plan][]readArchive{}
	for _, p := range r.plans {
		if r.reads(p) {
			read[p] = r.readArchives(t, p)
		}
	}
	r.staleFiles(t, read)
	for _, p := range r.plans {
		if !r.reads(p) {
			continue
		}
		archives := r.planCorpus(t, p, read[p])
		for _, test := range p.tests {
			if test.morphism == nil {
				for _, pc := range archives {
					r.stats[test.name].total += pc.inputs()
				}
			}
		}
		t.Run(p.root.dir, func(t *testing.T) {
			for _, pc := range archives {
				t.Run(pc.name, func(t *testing.T) {
					if r.concurrent {
						t.Parallel()
					}
					r.runArchive(t, p, pc)
				})
			}
		})
	}
}

// A readArchive is an archive listCorpora listed, as readArchives read
// it: a, with formOK saying whether its check passed, or none where it
// couldn't be read.
type readArchive struct {
	name, path string
	data       []byte
	a          *archive.Archive
	formOK     bool
}

// readArchives reads the archives listCorpora listed in a corpus. One that
// can't be read fails the run.
func (r *runner) readArchives(t *testing.T, p *plan) []readArchive {
	t.Helper()
	var read []readArchive
	for _, in := range p.inputs {
		path := r.underRoot(in.Path)
		ra := readArchive{name: in.Name, path: path}
		data, err := os.ReadFile(path)
		if err != nil {
			t.Errorf("reading %s: %v", r.rel(path), err)
		} else {
			ra.data, ra.a = data, archive.Parse(data)
			ra.formOK = len(ra.a.Check()) == 0
		}
		read = append(read, ra)
	}
	return read
}

// planCorpus plans the archives of a corpus readArchives read, each merged
// with the files of the harness directories the package reads, as
// readInput merges them. One with problems of form is left out, with a
// line in the log: the root-package check reports it.
func (r *runner) planCorpus(t *testing.T, p *plan, read []readArchive) []plannedArchive {
	t.Helper()
	var archives []plannedArchive
	for _, ra := range read {
		switch {
		case ra.a == nil:
			continue
		case !ra.formOK:
			t.Logf("%s has problems of form, so no test runs on it, and no update writes its files. The root-package check reports them.", r.rel(ra.path))
			continue
		}
		a, own, err := r.readInput(p, ra.name, ra.a, ra.formOK)
		if err != nil {
			t.Errorf("reading the files of %s: %v", r.rel(ra.path), err)
			continue
		}
		base := a.Base()
		archives = append(archives, plannedArchive{name: ra.name, corpus: p.root.dir, path: ra.path, data: ra.data, a: a, own: own, base: base, variants: r.planVariants(p, a, base)})
	}
	return archives
}

// anInput is one input: an archive's base, or one of its variants.
type anInput struct {
	name    string // <corpus>/<archive>, then /variant/<name> or /perturbation/<name>/<lang> for a variant
	archive string // the archive's name
	path    string // the archive's file
	id      archive.InputID
	about   []byte // the input's description
	gapsAt  string // the section that holds the input's gaps
	a       *archive.Archive
	flaws   []string
	gaps    []archive.Gap // the lines that mark the input's hypercases
	// shared are, for a hand-written variant, the base's variant/* lines,
	// by test, and base is the base, whose failures they match.
	shared map[string]archive.Gap
	base   *anInput
	// judged records the tests whose hypercase of the input this run
	// judged, ran each whose test ran on an input it could judge, faulted
	// each whose run says its input can't be judged, failures the failure
	// of each whose test failed, panics each whose test panicked, byShared
	// each that a variant/* line of the base's marked, and byPanic each it
	// would have marked but that the hypercase's test panicked in this run,
	// by test.
	judged   map[string]bool
	ran      map[string]bool
	faulted  map[string]bool
	failures map[string][]byte
	panics   map[string]bool
	byShared map[string]bool
	byPanic  map[string]bool
	state    *inputState
	tr       *perturbation // the perturbation whose variant the input is, if any
}

// inputsAt names what to fix for the inputs to change: the input,
// or, for a perturbation's variant, which an update rewrites, the jenny that
// makes it.
func (c *anInput) inputsAt() string {
	if c.tr != nil {
		return c.tr.name + "'s jenny, which makes the variant"
	}
	return "the input"
}

// newInput makes an input of an archive, with no input view yet.
func (r *runner) newInput(p *plan, pc plannedArchive, id archive.InputID, about []byte, gapsAt string, flaws []string, gaps []archive.Gap) *anInput {
	return &anInput{
		name:     archive.NewHypercaseID(p.root.dir, pc.name, id, archive.TestID{}).String(),
		archive:  pc.name,
		path:     pc.path,
		id:       id,
		about:    about,
		gapsAt:   gapsAt,
		a:        pc.a,
		flaws:    flaws,
		gaps:     gaps,
		judged:   map[string]bool{},
		ran:      map[string]bool{},
		faulted:  map[string]bool{},
		failures: map[string][]byte{},
		panics:   map[string]bool{},
		byShared: map[string]bool{},
		byPanic:  map[string]bool{},
	}
}

// setView gives the input its view, and the values its hypercases read. tb is
// the input's Go test, which the T of each morphism's run on it embeds: it
// outlives each of the input's hypercases.
func (c *anInput) setView(r *runner, p *plan, from *origin, tb testing.TB) {
	c.state = &inputState{
		r:      r,
		c:      c,
		tb:     tb,
		plan:   p,
		root:   p.root.new(from.view),
		origin: from,
		runs:   map[*morphism]*morphismRun{},
		reads:  map[*morphism]*morphismRead{},
		update: r.update,
	}
}

// gap returns the input's own known gap that marks a test's hypercase, if any:
// a line of the input's gaps, or, for a perturbation's variant, one of the
// base's that names the perturbation.
func (c *anInput) gap(test string) (archive.Gap, bool) {
	for _, g := range c.gaps {
		if g.Test == testID(test) {
			return g, true
		}
	}
	return archive.Gap{}, false
}

// mark returns the known gap that marks a test's hypercase, if any, given
// out, the hypercase's run: the input's own, or, for a hand-written variant
// whose own gaps don't mark the hypercase, the base's variant/* line for
// the test, where the hypercase's test failed with the base's failure, byte
// for byte, and didn't panic. Where the hypercase's test didn't run, out
// being nil or holding no T, as where the input stopped before it or its
// probe skipped it, failed or panicked, or where its run said the input
// can't be judged, which the caller passes as nil, the hypercase's
// committed files and the base's say how they failed, as hypercases.Marks
// reads them, so that the run, like everything that reads the archive,
// takes the hypercase as marked.
func (c *anInput) mark(test string, out *called) (archive.Gap, bool) {
	if g, ok := c.gap(test); ok {
		return g, true
	}
	g, ok := c.shared[test]
	if !ok {
		return archive.Gap{}, false
	}
	if out == nil || out.t == nil {
		c.byPanic[test] = false
		want, ok := c.a.Section(c.base.outName(test, failureFile))
		return g, ok && hcmarks.CommitsFailure(c.a, c.id, testID(test), want)
	}
	want, ok := c.base.failure(test)
	shares := ok && out.t.failed && bytes.Equal(out.t.failure(), want)
	c.byPanic[test] = shares && out.panicked
	if !shares || out.panicked {
		return archive.Gap{}, false
	}
	return g, true
}

// failure returns the input's failure on a test, and reports whether it
// has one: what the test said where the input's hypercase's test ran in
// this run and failed, or the failure file the input commits for the
// hypercase where its test didn't run, as under a -run that leaves the
// hypercase out, or where the input stopped before it or its probe said no
// or panicked, or where its run said the input can't be judged. A
// hypercase whose committed files are its run's commits its run's failure.
func (c *anInput) failure(test string) ([]byte, bool) {
	if c.ran[test] {
		f, ok := c.failures[test]
		return f, ok
	}
	return c.a.Section(c.outName(test, failureFile))
}

// gapsOf names the section that holds a gap that marks the input's
// hypercases: the base's gaps for a variant/* gap, and the input's own
// otherwise.
func (c *anInput) gapsOf(g archive.Gap) string {
	if g.Variants {
		return baseGaps
	}
	return c.gapsAt
}

// gapAt names a gap in a message.
func (c *anInput) gapAt(g archive.Gap) string {
	return fmt.Sprintf("%s, line %d,", c.gapsOf(g), g.Line)
}

// baseGaps is the section of the base's gaps.
var baseGaps = archive.InputID{}.Section(archive.Gaps).String()

// outDir is the directory of a test's files in the input, which a
// message names them under: the start of their members' names in the
// archive's packed file in a harness directory, as out/<test>/ or
// perturbation/<name>/out/<test>/.
func (c *anInput) outDir(test string) string {
	return c.id.HarnessPrefix() + archive.Out + "/" + test + "/"
}

// out names one of a test's files in the input, in a message, by its
// member's name in the archive's packed file in a harness directory.
func (c *anInput) out(test, p string) string { return c.outDir(test) + p }

// outName is the name of one of a test's files in the input, the merged
// input's section of it.
func (c *anInput) outName(test, p string) string { return c.id.Out(testID(test), p).String() }

// viaDir is the directory of a file morphism's product in the input, in
// a message, as outDir names a test's.
func (c *anInput) viaDir(morphism string) string {
	return c.id.HarnessPrefix() + archive.Via + "/" + morphism + "/"
}

// via names one of a file morphism's product's files in the input, in a
// message, as out names a test's.
func (c *anInput) via(l *morphism, p string) string { return c.viaDir(l.name) + p }

// goldens returns a test's committed files, by path under its directory.
func (c *anInput) goldens(test string) map[string][]byte {
	return hcmarks.Committed(c.a, c.id.OutDir(testID(test)))
}

func (c *anInput) header() string {
	return c.name + ": " + indent(strings.TrimSpace(string(c.about)), "  ")
}

// reverseHypercases runs each input's hypercases in reverse test-name order. Only
// hypercase's own tests set it, to show that no hypercase's bytes depend on the
// hypercases before it.
var reverseHypercases bool

// runArchive runs an archive's inputs: its base's hypercases, then each variant's,
// as a subtest named for the variant. An update then writes what they made
// to the archive, at once.
func (r *runner) runArchive(t *testing.T, p *plan, pc plannedArchive) {
	var gaps, shared []archive.Gap
	for _, g := range ownGaps(pc.a.Gaps()) {
		switch {
		case g.Variants:
			shared = append(shared, g)
		case g.Perturbation.IsBase():
			gaps = append(gaps, g)
		}
	}
	base := r.newInput(p, pc, archive.InputID{}, pc.a.Comment, baseGaps, pc.a.Flaws(), gaps)
	r.setRan(base.name, true)
	// The view copies the base's files, so it is made here, where the
	// base's hypercases read it, and held no longer than they run.
	base.setView(r, p, baseOrigin(pc.base.View()), t)
	w := &archiveWrites{set: map[string][]byte{}}
	r.runHypercases(t, base, p.tests, w)
	r.classify(base)
	// The hand-written variants keep the base for its failures, which
	// need none of its state, so the view goes with it here.
	base.state = nil
	var hand []*anInput // the hand-written variants whose subtests ran
	for _, v := range pc.variants {
		t.Run(v.id.String(), func(t *testing.T) {
			if c := r.runVariant(t, p, pc, v, base, shared, w); v.id.Kind() == archive.Variant {
				hand = append(hand, c)
			}
		})
	}
	r.markedNone(t, p, pc, base, shared, hand)
	if r.update {
		r.write(t, pc, w)
	}
}

// markedNone fails the archive's test for each of the base's variant/*
// lines, shared, that marks no hypercase: the package runs the line's test,
// and this run judged every hand-written variant's hypercase of it, hand
// holding those whose subtests ran, and the line marked none. A run that
// leaves a hand-written variant's hypercase out, as -run can, doesn't judge
// the line.
func (r *runner) markedNone(t *testing.T, p *plan, pc plannedArchive, base *anInput, shared []archive.Gap, hand []*anInput) {
	t.Helper()
	n := 0
	for _, v := range pc.variants {
		if v.id.Kind() == archive.Variant {
			n++
		}
	}
	var ns notes
	for _, g := range shared {
		name := g.Test.Name()
		if !slices.ContainsFunc(p.tests, func(test *aTest) bool { return test.name == name }) || len(hand) < n {
			continue
		}
		judged, marked := true, false
		for _, c := range hand {
			judged = judged && c.judged[name]
			marked = marked || c.byShared[name]
		}
		if !judged || marked {
			continue
		}
		why, advice := fmt.Sprintf("no hand-written variant's hypercase of %s that the variant's own gaps don't mark fails with the base's failure", g.Test), "If no variant shares the base's gap, remove the line."
		_, failed := base.failure(name)
		switch {
		case failed && slices.ContainsFunc(hand, func(c *anInput) bool { return c.byPanic[name] }):
			why, advice = fmt.Sprintf("each hand-written variant's hypercase of %s that fails with the base's failure panicked too, and the line marks no hypercase that panicked", g.Test), "Fix what panics, or give each such variant a gap of its own, and remove this one."
		case failed && slices.ContainsFunc(hand, func(c *anInput) bool { _, own := c.gap(name); return c.faulted[name] && !own }):
			why, advice = fmt.Sprintf("no hand-written variant's hypercase of %s that the variant's own gaps don't mark fails with the base's failure, and some say their input can't be judged", g.Test), "Fix those variants' inputs. If no variant shares the base's gap then, remove the line."
		case failed:
		case !base.judged[name]:
			why, advice = fmt.Sprintf("the base's hypercase of %s commits no failure, and this run left it out", g.Test), "Run the base's hypercase too, to learn why."
		case base.faulted[name]:
			why, advice = fmt.Sprintf("the base's hypercase of %s says its input can't be judged, and commits no failure", g.Test), "Fix the base's input, or remove the line."
		case !base.ran[name]:
			why, advice = fmt.Sprintf("the base's hypercase of %s ran nothing, and commits no failure", g.Test), "Fix what keeps the base's hypercase from running, or remove the line."
		case base.panics[name]:
			why, advice = fmt.Sprintf("the base's hypercase of %s panicked without failing, and the line matches only a failure", g.Test), "Give each variant that panics as the base does a gap of its own, and remove this one."
		default:
			why, advice = fmt.Sprintf("the base's hypercase of %s has no failure", g.Test), "If the gap is closed, remove the line."
		}
		ns.add(aboutVariantsGap, fmt.Sprintf("%s marks the hypercase of %s in each hand-written variant whose failure is the base's, and it marks none: %s.", base.gapAt(g), g.Test, why), closing{advice: advice})
	}
	if len(ns) > 0 {
		report(t, base.header(), ns, r.variantStaging(base))
	}
}

// runHypercases runs an input's hypercases, one subtest each, named for its test, and
// adds what an update writes for them to w. It returns each hypercase's result,
// in the order of tests.
func (r *runner) runHypercases(t *testing.T, c *anInput, tests []*aTest, w *archiveWrites) []*hypercaseResult {
	results := make([]*hypercaseResult, len(tests))
	for i := range tests {
		results[i] = &hypercaseResult{}
	}
	order := make([]int, len(tests))
	for i := range order {
		order[i] = i
	}
	if reverseHypercases {
		slices.Reverse(order)
	}
	passed := make([]bool, len(tests))
	for _, i := range order {
		test, res := tests[i], results[i]
		passed[i] = t.Run(test.name, func(t *testing.T) { r.runHypercase(t, c, test, res) })
	}
	for i, test := range tests {
		if observe.hypercase != nil {
			observe.hypercase(c, test, results[i], !passed[i])
		}
		if res := results[i]; res.ran && res.writable {
			for p, data := range res.files {
				w.set[c.outName(test.name, p)] = data
			}
			if _, ok := res.files[failureFile]; !ok && !res.upgrade {
				w.verdicts = append(w.verdicts, c.outName(test.name, failureFile))
			}
			if res.via {
				w.replaceProduct(c.id, testID(test.morphism.name), res.product)
			}
		}
	}
	return results
}

// archiveWrites is what an update writes to one archive: the sections it
// sets, the perturbations whose inputs it replaces whole, the file
// morphisms' products it replaces whole, and the failure files of the
// hypercases it writes with none, which it removes.
type archiveWrites struct {
	set      map[string][]byte
	replace  []archive.InputID // perturbations' variants
	products []product         // the products it replaces
	verdicts []string          // failure files' sections
}

// A product is a file morphism's product in one input: the sections of
// the input's via/<morphism>/<lang>/.
type product struct {
	in       archive.InputID
	morphism archive.TestID
}

// replaceInputs replaces the inputs of a perturbation's variant, its in/
// and delete, and its declined section, with the given sections: a file it
// no longer makes is removed, and so is the declined section of a
// perturbation that makes its variant, or the inputs of one that declines
// the base.
func (w *archiveWrites) replaceInputs(variant archive.InputID, sections []archive.Section) {
	w.replace = append(w.replace, variant)
	for _, s := range sections {
		w.set[s.Name] = s.Data
	}
}

// replaceProduct replaces a file morphism's product in one input, the
// sections of its via/<morphism>/<lang>/, with the given files, by their
// paths in the product: a file it no longer makes is removed, and so is
// every file, for a morphism with no product.
func (w *archiveWrites) replaceProduct(in archive.InputID, morphism archive.TestID, files map[string][]byte) {
	w.products = append(w.products, product{in, morphism})
	for p, data := range files {
		w.set[in.Via(morphism, p).String()] = data
	}
}

// replaced reports whether a section, of an archive the check passes, is
// one of the inputs, products or failure files w replaces.
func (w *archiveWrites) replaced(section string) bool {
	if slices.Contains(w.verdicts, section) {
		return true
	}
	m, err := archive.ParseMember(section)
	if err != nil {
		return false
	}
	if m.Top() == archive.Via && slices.Contains(w.products, product{m.Input(), m.Test()}) {
		return true
	}
	in := m.Input()
	if in.Kind() != archive.Perturbation || !slices.Contains(w.replace, in) {
		return false
	}
	return m.Top() == archive.In || m.Top() == archive.Delete || m.Top() == archive.Declined
}

// write writes the members of one archive's hypercases that w gives in the
// archive's packed file in the package's harness directory,
// <corpus>/<archive>.hypercase: each whose bytes differ from those the
// plan read, and it removes each the plan read that it no longer writes,
// as subtree.Rewrite rewrites the file.
//
// It takes the corpus root's lock exclusively around the write, as
// rootlock says, so a run that reads the archive's packed file in the
// package's harness directory reads it before the write or after it.
//
// The hypercases ran on the archive the plan read, and outputs written beside
// other inputs would make an update that passed and a normal run that
// fails, so write first reads the archive again, under the lock, and
// writes nothing where its bytes differ. The packed file needs no such
// check, since only the package's own update writes it. snapshot writes
// archives under the lock, so none of its edits comes between that read
// and the write. A person's edit can, and goes unseen: the members
// written are of the archive before the edit, and the next normal run
// reports each the edit changes.
func (r *runner) write(t *testing.T, pc plannedArchive, w *archiveWrites) {
	t.Helper()
	next := map[string][]byte{}
	for name, data := range pc.own {
		if !w.replaced(name) {
			next[name] = data
		}
	}
	maps.Copy(next, w.set)
	set := map[string][]byte{}
	var remove []string
	for name, data := range next {
		if old, ok := pc.own[name]; !ok || !bytes.Equal(old, data) {
			set[harnessPath(name)] = data
		}
	}
	for name := range pc.own {
		if _, ok := next[name]; !ok {
			remove = append(remove, harnessPath(name))
		}
	}
	if len(set) == 0 && len(remove) == 0 {
		return
	}
	rel := r.rel(pc.path)
	release, err := rootlock.Exclusive(r.lockPath())
	if err != nil {
		t.Errorf("taking the lock of %s to write the files of %s: %v", r.rootName(), rel, err)
		return
	}
	defer release()
	data, err := os.ReadFile(pc.path)
	if err != nil {
		t.Errorf("reading %s again: %v", rel, err)
		return
	}
	if !bytes.Equal(data, pc.data) {
		t.Errorf("%s changed while the update ran: its bytes differ from those its hypercases ran on, so the update wrote nothing for it.\nRun %s again.", rel, r.updateCmd())
		return
	}
	file := filepath.Join(r.top, filepath.FromSlash(r.harness), filepath.FromSlash(subtree.PackedFile(pc.corpus, pc.name)))
	defer r.harnessFS.forget()
	err = subtree.Rewrite(file, func(m map[string][]byte) {
		for _, name := range remove {
			delete(m, name)
		}
		maps.Copy(m, set)
	})
	if err != nil {
		t.Errorf("writing the files of %s: %v", rel, err)
	}
}

// harnessPath is the name of the update-written section of the given name
// in its archive's packed file in a harness directory.
func harnessPath(name string) string {
	m, err := archive.ParseMember(name)
	if err != nil {
		panic(fmt.Sprintf("hypercase: the update writes %s, which the grammar refuses: %v", name, err))
	}
	return m.HarnessPath()
}

// hypercaseResult is what a hypercase leaves for its input's update.
type hypercaseResult struct {
	// fate is the hypercase's fate in this run, as updateFate words the
	// update's: stopped, skipped, failed by its probe, or run.
	fate     updateFate
	ran      bool
	writable bool              // whether an update writes the hypercase's files
	files    map[string][]byte // the hypercase's outputs, by path under out/<test>/<lang>/
	// upgrade records that files are only the framework's files a known
	// gap lacks, which an update adds, changing nothing the hypercase has.
	upgrade bool
	// onValue records that the hypercase ran on a value: its run, or its
	// morphism's, past its probe, if it has one. origin is the input view
	// the value comes from, or nil where the input stops on the hypercase's
	// path.
	onValue bool
	origin  *origin
	// via records that an update that writes the hypercase replaces its file
	// morphism's product, under via/<test>/<lang>/, with product: the files of
	// the product, by path in it, or none, for a morphism with no product.
	via     bool
	product map[string][]byte
}

// The names the framework owns directly under a test's directory.
const (
	errorFile   = "error.txt"
	stdoutFile  = "stdout.txt"
	stderrFile  = "stderr.txt"
	outcomeFile = archive.OutcomeFile
	inputsFile  = "inputs"
	failureFile = archive.FailureFile
)

var frameworkFiles = []string{errorFile, stdoutFile, stderrFile, outcomeFile, inputsFile, failureFile}

// called is what one call of a test's function left: a test's run, a
// probe's or a classifier's.
type called struct {
	// t is the T of a test's run, nil for any other call.
	t          *T
	err        error // the error the test wrote, or a morphism returned
	panicked   bool
	panicValue any
	panicSite  string // the function the panic came from, as panicSite finds it
	stack      []byte
	inProbe    bool // the panic was the probe's
	noProduct  bool // a morphism returned neither a product nor an error
	// fatal and skipped record that the test's run ended through T's
	// FailNow, or its SkipNow; misused, through the panic of T.Run or
	// T.Parallel; goexit, only a morphism's, through a runtime.Goexit that
	// T didn't make.
	fatal, skipped, misused, goexit bool
}

// call runs fn, recovering a panic. A runtime.Goexit goes on through it.
func call(fn func(c *called)) (c *called) {
	c = &called{}
	returned := false
	defer func() {
		if returned {
			return
		}
		if v := recover(); v != nil {
			c.panicked, c.panicValue, c.panicSite, c.stack = true, v, panicSite(), debug.Stack()
		}
	}()
	fn(c)
	returned = true
	return c
}

// runT calls a test's run fn with its T, on a goroutine of its own, as
// testing runs a test, and records the T. T's FailNow and skips end the run
// through runtime.Goexit, which no recover in the code under test stops. It
// recovers a panic as call does. Once the run has ended, however it ended,
// runT cancels the T's Context and runs its cleanups, a suite's, last
// registered first, each on a goroutine of its own: a morphism registers
// its cleanups with its input's Go test. The first panic, the run's or a
// cleanup's, is the hypercase's; a later one, a fault. A misuse of T panics too,
// as T's own fault, which is no panic of the hypercase's. A runtime.Goexit that
// T didn't make, as the embedded testing.TB's FailNow makes, ends a
// morphism's run, as FailNow does, since a morphism's T embeds its
// input's Go test. A suite's, in its run or a cleanup, however the run
// ended, goes on through runT to the goroutine that called it, once the
// cleanups have run, and ends the Go test, which runT first fails with the
// failures and the faults T recorded, and to which it logs T's stderr,
// since no hypercase reports them. A cleanup's panic takes the place of a bare
// one, and is the hypercase's; one through the testing.TB, which has failed or
// skipped the Go test already, goes on, once the Go test reports the panic.
func runT(t *T, fn func(c *called)) *called {
	c := &called{t: t}
	e := goRun(func() { fn(c) })
	if t.cancel != nil {
		t.cancel()
	}
	t.mu.Lock()
	ended := t.ended
	t.mu.Unlock()
	goexit := e.exited && ended == notEnded
	for {
		t.mu.Lock()
		n := len(t.cleanups)
		if n == 0 {
			t.returned = true
			t.mu.Unlock()
			break
		}
		f := t.cleanups[n-1]
		t.cleanups = t.cleanups[:n-1]
		ends := t.ends
		t.mu.Unlock()
		ce := goRun(f)
		t.mu.Lock()
		goexit = goexit || ce.exited && t.ends == ends
		if ce.panicked && e.panicked {
			t.fault(fmt.Sprintf("A cleanup of %s's run panicked, after an earlier panic: %v", t.test, ce.value), "Fix the code.")
		}
		t.mu.Unlock()
		e.misused = e.misused || ce.misused
		if ce.panicked && !e.panicked {
			e.panicked, e.value, e.site, e.stack = true, ce.value, ce.site, ce.stack
		}
	}
	c.misused = e.misused
	c.panicked, c.panicValue, c.panicSite, c.stack = e.panicked, e.value, e.site, e.stack
	if e.exited {
		switch ended {
		case endedFatal:
			c.fatal = true
		case endedSkip:
			c.skipped = true
		}
	}
	// A Goexit through the embedded testing.TB has failed or skipped the
	// hypercase's Go test already, so it goes on even past a cleanup's panic,
	// which the Go test reports first.
	tbEnded := t.TB.Failed() || t.TB.Skipped()
	switch {
	case goexit && t.isMorphism:
		c.goexit = true
	case goexit && c.panicked && tbEnded:
		t.TB.Errorf("A cleanup of %s's run panicked: %v", t.test, c.panicValue)
		t.TB.Logf("stack of the panic:\n%s", c.stack)
		t.failRecords()
		runtime.Goexit()
	case goexit && !c.panicked:
		t.failRecords()
		runtime.Goexit()
	}
	if c.err == nil {
		c.err = t.err
	}
	return c
}

// A runEnd is how a function goRun ran ended, if not by returning.
type runEnd struct {
	exited   bool // through runtime.Goexit
	misused  bool // through the panic of T.Run or T.Parallel
	panicked bool // through another panic, recovered
	value    any
	site     string // the function the panic came from, as panicSite finds it
	stack    []byte
}

// goRun runs fn on a goroutine of its own, as testing runs a test, and
// reports how it ended.
func goRun(fn func()) (e runEnd) {
	done := make(chan struct{})
	go func() {
		defer close(done)
		returned := false
		defer func() {
			if returned {
				return
			}
			switch v := recover(); v.(type) {
			case nil:
				e.exited = true
			case misuse:
				e.misused = true
			default:
				e.panicked, e.value, e.site, e.stack = true, v, panicSite(), debug.Stack()
			}
		}()
		fn()
		returned = true
	}()
	<-done
	return e
}

// panicSite names the function a panic came from: the innermost frame
// below the runtime's gopanic that is outside the runtime, which raises
// the panics of Go's own operations, as a nil pointer's dereference or an
// index out of range, from frames of its own. It is called from the
// deferred function that recovers the panic, while the panicking frames
// are still on the stack. The name is the function's alone, with no file,
// line or address, so it reads the same on every machine, and an inlined
// function is named as if it weren't. A closure is named by the function
// it is written in, as enclosing names it. It returns "" where it finds no
// such frame.
func panicSite() string {
	pcs := make([]uintptr, 64)
	frames := runtime.CallersFrames(pcs[:runtime.Callers(1, pcs)])
	below := false
	for {
		f, more := frames.Next()
		switch {
		case f.Function == "runtime.gopanic":
			below = true
		case below && f.Function != "" && !inRuntime(f.Function):
			return enclosing(f.Function)
		}
		if !more {
			return ""
		}
	}
}

// inRuntime reports whether a function, named as runtime.Frame names it,
// is the runtime's: of the package runtime, or of one of the runtime's
// internal packages, under internal/runtime/. A package's path can start
// with runtime. too, as a domain's does, so a function of the package
// runtime is one with no / in its name before any type arguments, which
// can name a type of any package.
func inRuntime(function string) bool {
	if rest, ok := strings.CutPrefix(function, "runtime."); ok {
		name, _, _ := strings.Cut(rest, "[")
		return !strings.Contains(name, "/")
	}
	return strings.HasPrefix(function, "internal/runtime/")
}

// enclosing names the function a closure is written in, from the closure's
// name, and returns any other function's name as it is. The compiler names
// the first closure written in F F.func1, the first in a copy of F inlined
// into another function F.1, and a closure in a closure after both, so
// which name a closure has depends on what the compiler inlined. The body
// of a loop over a function in F is a function of its own, F-range1, and so
// is the call the compiler writes for F's second defer statement,
// F.deferwrap2, which the stack has where that call panics itself, as defer
// panic(v) does. A closure in a package-level variable's initializer is the
// package's init function's. A method named as a closure is, as T.func1, is
// read as a closure in T (#334).
func enclosing(function string) string {
	for {
		if i := strings.LastIndex(function, "-range"); i >= 0 && digits(function[i+len("-range"):]) {
			function = function[:i]
			continue
		}
		i := strings.LastIndexByte(function, '.')
		if i < 0 {
			return function
		}
		n := function[i+1:]
		for _, made := range []string{"func", "deferwrap"} {
			if rest, ok := strings.CutPrefix(n, made); ok {
				n = rest
				break
			}
		}
		// What remains names a function in a package, not the package
		// alone: a function may be named func1 itself.
		pkg := strings.LastIndexByte(function[:i], '/') + 1
		if !digits(n) || !strings.Contains(function[pkg:i], ".") {
			return function
		}
		function = function[:i]
	}
}

// digits reports whether s is one or more decimal digits.
func digits(s string) bool {
	return s != "" && strings.Trim(s, "0123456789") == ""
}

// panicError is a panicked hypercase's error.txt: the panic's value, as %v
// gives it, then the function it came from, on a line of its own, as
// "in <function>", where panicSite found one.
func panicError(out *called) []byte {
	data := fmt.Appendf(nil, "%v\n", out.panicValue)
	if out.panicSite != "" {
		data = fmt.Appendf(data, "in %s\n", out.panicSite)
	}
	return data
}

// none reports whether a morphism's run left no product: it panicked,
// returned an error, ended through FailNow, SkipNow or a runtime.Goexit
// that T didn't make, misused T through T.Run or T.Parallel, or returned
// neither a product nor an error.
func (c *called) none() bool {
	return c.panicked || c.err != nil || c.noProduct || c.fatal || c.skipped || c.misused || c.goexit
}

// inputFault reports whether the error a hypercase's test wrote, or its
// morphism returned, says the hypercase's input can't be judged: whether a
// *decl.InputFault is in its tree.
func inputFault(out *called) bool {
	var f *decl.InputFault
	return out.err != nil && errors.As(out.err, &f)
}

// setRan records whether an input's subtest ran, under the runner's lock.
func (r *runner) setRan(input string, ran bool) {
	r.mu.Lock()
	defer r.mu.Unlock()
	if ran {
		r.ran[input] = true
	} else {
		delete(r.ran, input)
	}
}

// tally adds a hypercase to one of a suite's counts, under the runner's lock:
// the hypercases of inputs that run at once count together.
func (r *runner) tally(n *int) {
	r.mu.Lock()
	defer r.mu.Unlock()
	*n++
}

func (r *runner) runHypercase(t *testing.T, c *anInput, test *aTest, res *hypercaseResult) {
	st := r.stats[test.name]
	r.tally(&st.ran)
	c.judged[test.name] = true
	header := c.header() + "\n" + test.name + ": " + test.description
	// A hypercase that runs nothing has no run to tell how it failed, so a
	// variant/* line marks it by its committed files.
	gap, marked := c.mark(test.name, nil)
	c.byShared[test.name] = marked && gap.Variants
	cf := c.committed(test)
	goldens := cf.goldens

	in, from, by := c.state.stage(test.consumes)
	res.origin = from
	if by != nil {
		r.tally(&st.applied)
		res.fate = updateFate{stop: by}
		if by.broken {
			// Only an update runs a file morphism past which it finds
			// this.
			var ns notes
			ns.add(aboutFault,
				fmt.Sprintf("The hypercase of the morphism %s, on %s's path, has a problem, which that hypercase reports, in the package that owns it. A normal run reads the committed product and outcome of %s, so this hypercase runs nothing.", by.morphism.name, test.name, by.morphism.name),
				closing{advice: fmt.Sprintf("Fix what %s's hypercase reports.", by.morphism.name), claims: claims{Unwritten: by.morphism.name}})
			report(t, header, ns, r.staging(c, test, res.fate, false, cf.markedWithFiles(marked), nil))
			return
		}
		r.stopped(t, c, header, test, by, gap, marked, cf, res)
		return
	}

	var out *called
	var lr *morphismRun
	if test.morphism != nil {
		// A morphism's hypercase records its function's one run on the input,
		// which an earlier hypercase may have made.
		lr = c.state.runMorphism(test.morphism, in)
		out = lr.out
	} else if test.probe != nil {
		var why string
		var ok bool
		p := call(func(*called) { why, ok = test.probe(in) })
		switch {
		case p.panicked:
			p.inProbe = true
			out = p
			res.fate = updateFate{fault: probePanics(test, p.panicValue), panicked: true}
		case !ok:
			if fault := probeFault(test, why); fault != "" {
				r.tally(&st.applied)
				res.fate = updateFate{fault: fault}
				r.probeFailed(t, c, header, test, why, marked, cf, res)
				return
			}
			res.fate = updateFate{skip: why}
			r.skipped(t, c, header, test, why, gap, marked, goldens, res)
			return
		}
	}
	r.tally(&st.applied)
	res.ran, res.onValue = true, true
	if out == nil {
		tt := c.state.newT(t, test.name, false)
		out = runT(tt, func(*called) { test.run(tt, in) })
	}
	// A run whose input can't be judged tells nothing of how the hypercase
	// fails: its committed files tell, as for a hypercase that ran nothing.
	fault := inputFault(out)
	c.faulted[test.name] = fault
	c.ran[test.name] = out.t != nil && !fault
	if out.t != nil && out.t.failed && !fault {
		c.failures[test.name] = out.t.failure()
	}
	c.panics[test.name] = out.panicked && !out.inProbe && !fault
	// A variant/* line of the base's marks the hypercase by how its test
	// failed, which only its run tells.
	marking := out
	if fault {
		marking = nil
	}
	gap, marked = c.mark(test.name, marking)
	c.byShared[test.name] = marked && gap.Variants
	markedWithFiles := cf.markedWithFiles(marked)
	// What the update does with the hypercase, which a normal run tells once,
	// when a closing first needs it.
	stg := r.staging(c, test, res.fate, true, markedWithFiles, nil)

	var ns notes
	fileMorphism := test.morphism != nil && test.morphism.file
	var files map[string][]byte
	var unjudged map[string]bool
	var writable bool
	if fileMorphism {
		// In an update, the hypercases past the morphism may have asked for the
		// verdict first, to learn whether the update writes this hypercase.
		v := c.state.morphismVerdict(test.morphism, lr, in, from)
		ns = append(ns, v.notes...)
		files, unjudged, writable = maps.Clone(v.files), maps.Clone(v.unjudged), v.writable
	} else {
		files, unjudged, writable = r.verdict(&ns, c, test, in, from, out, nil)
	}
	if fault {
		// The input can't be judged, as the verdict's note says: the
		// hypercase has nothing to compare, and a gap that marks it changes
		// nothing.
		report(t, header, ns, stg)
		if out.panicked {
			t.Logf("stack of the panic:\n%s", out.stack)
		}
		// No stdout.txt or stderr.txt is checked, so the log is where
		// what the test wrote to them shows, as a clue to what the input
		// lacks.
		if out.t != nil {
			if out.t.stdout.Len() > 0 {
				t.Logf("%s wrote to stdout:\n%s", test.name, strings.TrimSuffix(out.t.stdout.String(), "\n"))
			}
			if out.t.stderr.Len() > 0 {
				t.Logf("%s wrote to stderr:\n%s", test.name, strings.TrimSuffix(out.t.stderr.String(), "\n"))
			}
		}
		return
	}
	// A file morphism's hypercase includes its product. A fault of its jenny
	// leaves the product uncompared: the fault comes first.
	var product map[string][]byte
	held := true
	if fileMorphism {
		product, held = lr.product, len(lr.problems) == 0
	}

	// A gap on a hypercase whose test passes is closed, which its note
	// says, and no update writes the hypercase.
	closed := marked && outcomeState(files) == archive.Passed
	if markedWithFiles {
		// A gap marks the hypercase, which has committed files: they
		// record today's behavior, and no update writes to the hypercase, but
		// to add the framework's files of a hypercase marked before they were
		// written, when nothing else keeps an update from writing it.
		// couldWrite is true when nothing else does.
		couldWrite := writable
		writable = false
		missing := lacking(goldens)
		diffs := gapDiffs(func(p string) string { return c.out(test.name, p) }, goldens, files, unjudged)
		var productDiffs []string
		if fileMorphism && held {
			productDiffs = gapDiffs(func(p string) string { return c.via(test.morphism, p) }, cf.product, product, nil)
			diffs = append(diffs, productDiffs...)
		}
		// The upgrade adds the missing files the run made.
		var adds []string
		for _, p := range missing {
			if _, made := files[p]; made && !unjudged[p] {
				adds = append(adds, p)
			}
		}
		switch {
		case closed:
		case len(diffs) > 0:
			var cl closing
			cl.advice = "If the gap is closed, remove the line. If the wrong behavior changed shape, delete the hypercase's files."
			if fileMorphism {
				cl.advice = fmt.Sprintf("If the gap is closed, remove the line. If the wrong behavior changed shape, delete the hypercase's files and its product, under %s and %s.", c.outDir(test.name), c.viaDir(test.morphism.name))
			}
			if !couldWrite {
				cl = closing{"Fix the problems above.", claims{Nothing: true, MarkedWithFiles: true}}
			}
			// A normal run gives the hypercases past a file morphism what its
			// hypercase commits, and an update, which writes them unless it
			// writes nothing for the morphism's hypercase, what the morphism
			// makes now. They part when one outcome accepts and the other
			// doesn't, or when both accept and the products differ.
			if fileMorphism && couldWrite {
				was, is := givesProduct(goldens), givesProduct(files)
				cl.claims.PastFresh = was != is || is && len(productDiffs) > 0
			}
			ns.add(aboutKnownGap,
				fmt.Sprintf("%s marks the hypercase: %q\nIts committed files record today's behavior, and the run now produces different ones:\n%s", c.gapAt(gap), gap.Raw, strings.Join(diffs, "\n")),
				cl)
		case len(adds) == 0 || !couldWrite:
		case r.update:
			// The upgrade, the one write an update makes to a known gap:
			// it adds the framework's files the hypercase lacks, and changes
			// nothing the hypercase has.
			writable, res.upgrade = true, true
			upgrade := map[string][]byte{}
			for _, p := range adds {
				upgrade[p] = files[p]
			}
			files = upgrade
		default:
			var sections []string
			for _, p := range adds {
				sections = append(sections, c.out(test.name, p))
			}
			ns.add(aboutKnownGap,
				fmt.Sprintf("%s marks the hypercase: %q\nIts committed files match the run, and %s.", c.gapAt(gap), gap.Raw, lacks(sections)),
				closing{claims: claims{OnlyAdds: sections}})
		}
	} else {
		r.compare(&ns, c, test, files, goldens, unjudged, writable)
		if fileMorphism && held {
			r.compareProduct(&ns, c, test.morphism, out, product, cf.product, writable)
		}
	}
	if len(ns) > 0 {
		stg.outcome = files[outcomeFile]
		report(t, header, ns, stg)
		if out.panicked && !marked {
			t.Logf("stack of the panic:\n%s", out.stack)
		}
	}
	res.writable = writable
	res.files = files
	// An update writes a hypercase a gap marks while it has committed
	// files only to add the framework's files it lacks.
	res.via = fileMorphism && !markedWithFiles
	res.product = product
}

// verdict is a hypercase's files, what it made and what the framework
// writes for it, with its outcome and its inputs file, the files left
// unjudged, and whether an update may write the hypercase, its gap aside.
// It adds what is wrong to ns. from is the hypercase's input view, and lr
// the run of a file morphism's hypercase, nil for any other test. A
// hypercase whose error says its input can't be judged has no files,
// whatever else its run did, and a note that says so, beside one for each
// fault of T and for the test's panic, if it had any.
func (r *runner) verdict(ns *notes, c *anInput, test *aTest, in any, from *origin, out *called, lr *morphismRun) (files map[string][]byte, unjudged map[string]bool, writable bool) {
	if inputFault(out) {
		ns.add(aboutFault, fmt.Sprintf("%s says the input can't be judged: %s", test.name, indent(strings.TrimSuffix(out.err.Error(), "\n"), "  ")), closing{"Fix the input.", claims{Nothing: true}})
		// The faults of T and the test's panic are the code's, whatever
		// the input. Its failure is its verdict on an input it can't
		// judge, which says nothing, and the files it wrote come from
		// that input, so none is checked.
		if out.t != nil {
			for _, f := range out.t.faults {
				ns.add(aboutFault, f.body, closing{f.advice, claims{Nothing: true}})
			}
		}
		if out.panicked {
			ns.add(aboutFault, fmt.Sprintf("%s panicked too: %v", test.name, out.panicValue), closing{"Fix the code.", claims{Nothing: true}})
		}
		return map[string][]byte{}, map[string]bool{}, false
	}
	files, unjudged, writable = r.outputs(ns, c, test, from.view, out)
	if o, ok := r.outcome(ns, test, in, out, files); ok {
		files[outcomeFile] = o.Format()
		if !r.judge(ns, c, test, o, out, unjudged) {
			writable = false
		}
	} else {
		// The hypercase has no outcome, so a committed one is no orphan.
		writable = false
		unjudged[outcomeFile] = true
	}
	data, ok, fault := r.mapInputs(ns, c, test, from, files, unjudged, out, lr)
	switch {
	case ok:
		files[inputsFile] = data
	case fault:
		writable = false
		unjudged[inputsFile] = true
	default:
		unjudged[inputsFile] = true
	}
	return files, unjudged, writable
}

// A morphismVerdict is a file morphism's hypercase's verdict on an input, and
// what the hypercase reports of it.
type morphismVerdict struct {
	files    map[string][]byte
	unjudged map[string]bool
	writable bool
	notes    notes
}

// morphismVerdict judges a file morphism's hypercase on the input once, from
// its one run, under the package's Project: the morphism's own hypercase
// reports it, and in the package that owns the morphism, an update runs
// the hypercases past the morphism only when it writes the morphism's hypercase,
// whose product they read. A fault of the jenny keeps the update from
// writing the hypercase. A package that only uses the morphism holds the hypercases
// past it back on the hypercase's verdict under a bare Project instead, which
// heldBack gives.
func (s *inputState) morphismVerdict(l *morphism, lr *morphismRun, in any, from *origin) *morphismVerdict {
	if lr.verdict == nil {
		lr.verdict = s.judgeMorphism(s.r, l, lr, in, from)
	}
	return lr.verdict
}

// judgeMorphism judges a file morphism's hypercase on the input, from its one
// run, as the runner r judges a hypercase.
func (s *inputState) judgeMorphism(r *runner, l *morphism, lr *morphismRun, in any, from *origin) *morphismVerdict {
	v := &morphismVerdict{}
	v.files, v.unjudged, v.writable = r.verdict(&v.notes, s.c, l.test(), in, from, lr.out, lr)
	if len(lr.problems) > 0 {
		v.notes = append(v.notes, lr.problems...)
		v.writable = false
	}
	return v
}

// bare is the runner as it judges a hypercase under a bare Project: one whose
// RenderError renders every error as an empty line, which gives no Codes,
// and whose Positions finds no range, so none of them fails a hypercase. What
// keeps an update from writing a hypercase under the bare Project keeps it from
// writing the hypercase, as the same declaration gives it, under any Project.
func (r *runner) bare() *runner {
	b := *r
	b.renderError = func(fs.FS, error) []byte { return []byte("\n") }
	b.codes = nil
	b.positions = func(fs.FS, error) []decl.Range { return nil }
	return &b
}

// hypercaseFiles is what an input commits for a test's hypercase: its files, by path
// under out/<test>/<lang>/, and a file morphism's product, by path under
// via/<test>/<lang>/, which is nil for any other test.
type hypercaseFiles struct{ goldens, product map[string][]byte }

// committed reads what the input commits for a test's hypercase.
func (c *anInput) committed(test *aTest) hypercaseFiles {
	cf := hypercaseFiles{goldens: c.goldens(test.name)}
	if test.morphism != nil && test.morphism.file {
		cf.product = c.product(test.morphism)
	}
	return cf
}

// markedWithFiles reports whether a gap marks the hypercase, as marked says, and
// the hypercase has committed files, a file morphism's product included.
func (cf hypercaseFiles) markedWithFiles(marked bool) bool {
	return marked && (len(cf.goldens) > 0 || len(cf.product) > 0)
}

// product returns a file morphism's committed product in the input, by
// path in it.
func (c *anInput) product(l *morphism) map[string][]byte {
	return hcmarks.Committed(c.a, c.id.ViaDir(testID(l.name)))
}

// judge judges a hypercase by its outcome, the test's verdict: a hypercase whose
// test failed or panicked fails its Go test, and no update writes it,
// unless a gap marks it, and a hypercase a gap marks whose test
// passes says its gap is closed, and no update writes it either. It
// reports whether an update may write the hypercase. A hypercase that fails leaves
// its outcome and failure unjudged: its note says what they hold.
func (r *runner) judge(ns *notes, c *anInput, test *aTest, o archive.Outcome, out *called, unjudged map[string]bool) bool {
	gap, marked := c.mark(test.name, out)
	switch {
	case marked && o.State == archive.Passed:
		cl := closing{"If the gap is closed, remove the line.", claims{Nothing: true}}
		if c.committed(test).markedWithFiles(marked) {
			cl.claims.MarkedWithFiles = true
		}
		ns.add(aboutClosed, fmt.Sprintf("%s marks the hypercase, and its test passes.", c.gapAt(gap)), cl)
		return false
	case marked:
		return true
	case o.State == archive.Panicked && out.inProbe:
		ns.add(aboutFault, fmt.Sprintf("%s's probe panicked: %v", test.name, out.panicValue), closing{"Fix the probe.", claims{Nothing: true}})
	case o.State == archive.Panicked:
		ns.add(aboutFault, fmt.Sprintf("%s panicked: %v", test.name, out.panicValue), closing{"Fix the code.", claims{Nothing: true}})
	case o.State == archive.Failed && len(out.t.failures) == 0:
		ns.add(aboutFault, fmt.Sprintf("%s failed, with no message.", test.name), closing{"Fix the code or the test.", claims{Nothing: true}})
	case o.State == archive.Failed:
		msg, advice := fmt.Sprintf("%s failed:\n  %s", test.name, indent(strings.TrimSuffix(string(out.t.failure()), "\n"), "  ")), "Fix the code or the test."
		if c.tr != nil && len(out.t.reads) > 0 {
			// The test read what the variant states, which the
			// perturbation gives and keeps, not the archive.
			stated := "nothing"
			if len(c.flaws) > 0 {
				stated = andList(c.flaws)
			}
			msg += fmt.Sprintf("\n%s Here, that is %s.", c.tr.states(), stated)
			advice = fmt.Sprintf("Fix the code or the test, or %s's jenny, Gives or Keeps.", c.tr.name)
		}
		if g, ok := c.shared[test.name]; ok {
			// The base's variant/* line marks the hypercase only where it fails
			// as the base's does.
			advice = "Fix the code or the test, or give the variant a gap of its own."
			switch want, ok := c.base.failure(test.name); {
			case ok:
				msg += fmt.Sprintf("\n%s marks the hypercase where it fails with the base's failure, which is:\n  %s", c.gapAt(g), indent(strings.TrimSuffix(string(want), "\n"), "  "))
			case c.base.faulted[test.name]:
				msg += fmt.Sprintf("\n%s marks the hypercase where it fails with the base's failure, and the base's hypercase says its input can't be judged, and commits none.", c.gapAt(g))
				advice = "Fix the base's input, or give the variant a gap of its own."
			default:
				msg += fmt.Sprintf("\n%s marks the hypercase where it fails with the base's failure, and the base's hypercase has none.", c.gapAt(g))
			}
		}
		ns.add(aboutFault, msg, closing{advice, claims{Nothing: true}})
	default:
		return true
	}
	unjudged[outcomeFile], unjudged[failureFile] = true, true
	return false
}

// outcomeState is the state of the outcome among a hypercase's files, or ""
// where they have none, or one that isn't an outcome.
func outcomeState(files map[string][]byte) string {
	o, err := archive.ParseOutcome(files[outcomeFile])
	if err != nil {
		return ""
	}
	return o.State
}

// givesProduct reports whether a file morphism's hypercase's files give the
// hypercases past it its product: its test ran and returned, passed or failed,
// with no error. No outcome, or data that isn't one, gives none.
func givesProduct(files map[string][]byte) bool {
	_, erred := files[errorFile]
	switch outcomeState(files) {
	case archive.Passed, archive.Failed:
		return !erred
	}
	return false
}

// ranFiles are the framework's files every hypercase that ran has: those the
// upgrade adds to a known gap that lacks them, when its committed files
// match its run.
var ranFiles = []string{outcomeFile, inputsFile}

// lacking returns the files of ranFiles that a hypercase's committed files
// lack, in the order of ranFiles.
func lacking(committed map[string][]byte) []string {
	var missing []string
	for _, p := range ranFiles {
		if _, ok := committed[p]; !ok {
			missing = append(missing, p)
		}
	}
	return missing
}

// lacks says, in a known gap's note, that the hypercase has none of the
// sections, the framework's files it lacks, and which hypercases have them.
func lacks(sections []string) string {
	return fmt.Sprintf("it has no %s, which every hypercase that ran has", strings.Join(sections, " or "))
}

// gapDiffs says how the files a known gap's run made, got, differ from its
// committed ones, each named by its path under dir: its files under
// out/<test>/<lang>/, or a file morphism's product under via/<morphism>/<lang>/. A path
// that unjudged holds is left out, and so is a framework file every hypercase
// that ran has, which the upgrade adds when the hypercase lacks it. No product
// file is one: each is in a tree.
func gapDiffs(section func(p string) string, committed, got map[string][]byte, unjudged map[string]bool) []string {
	var diffs []string
	for _, p := range slices.Sorted(maps.Keys(got)) {
		g, ok := committed[p]
		switch {
		case unjudged[p]:
		case !ok && slices.Contains(ranFiles, p):
		case !ok:
			diffs = append(diffs, fmt.Sprintf("%s is new", section(p)))
		case !bytes.Equal(g, got[p]):
			diffs = append(diffs, fmt.Sprintf("%s differs (-committed +got):\n%s", section(p), strings.TrimSuffix(diff.Lines(g, got[p]), "\n")))
		}
	}
	for _, p := range slices.Sorted(maps.Keys(committed)) {
		if _, ok := got[p]; !ok && !unjudged[p] {
			diffs = append(diffs, fmt.Sprintf("%s is no longer produced", section(p)))
		}
	}
	return diffs
}

// skipped finishes a hypercase whose probe said the input isn't for its test.
// The hypercase runs nothing: its outcome is its one file, and its other
// committed files are orphans, which an update leaves in place, but for a
// failure file, which an update that writes the outcome removes.
func (r *runner) skipped(t *testing.T, c *anInput, header string, test *aTest, why string, gap archive.Gap, marked bool, goldens map[string][]byte, res *hypercaseResult) {
	var ns notes
	markedWithFiles := marked && len(goldens) > 0
	if marked {
		ns.add(aboutGap, fmt.Sprintf("%s marks the hypercase, and %s's probe says the input isn't for it: %s", c.gapAt(gap), test.name, why), closing{advice: "Remove the line, or fix the probe."})
	}
	o := archive.Outcome{State: archive.Skipped, Detail: why}
	r.ranNothing(&ns, c, test, o, markedWithFiles, goldens, res)
	for _, p := range slices.Sorted(maps.Keys(goldens)) {
		switch {
		case p == outcomeFile:
		case p == failureFile && !markedWithFiles:
			if !r.update {
				ns.addFile(aboutOrphan, c.out(test.name, p),
					fmt.Sprintf("%s records a failure, and %s's probe says the input isn't for it: %s", c.out(test.name, p), test.name, why),
					closing{claims: claims{Removes: c.out(test.name, p)}})
			}
		default:
			ns.addFile(aboutOrphan, c.out(test.name, p),
				fmt.Sprintf("%s is recorded, and %s's probe says the input isn't for it: %s", c.out(test.name, p), test.name, why),
				closing{"If the suite should run on the input, fix the probe. If not, delete the file by hand;", claims{Leaves: c.out(test.name, p)}})
		}
	}
	if len(ns) > 0 {
		report(t, header, ns, r.staging(c, test, res.fate, false, markedWithFiles, o.Format()))
		return
	}
	t.Skipf("%s: %s's probe says the input isn't for it: %s", c.name, test.name, why)
}

// probeFailed finishes a hypercase whose probe said the input isn't for its
// test with no reason, or with one an outcome can't hold. The hypercase has
// no outcome, and an update writes nothing for it. When the update does
// otherwise with the hypercase, as it may past a file morphism, or on a
// perturbation's variant whose committed inputs give another input view than
// the one the perturbation makes, where the probe reads another value, a
// normal run says so of the hypercase's committed files too.
func (r *runner) probeFailed(t *testing.T, c *anInput, header string, test *aTest, why string, marked bool, cf hypercaseFiles, res *hypercaseResult) {
	stg := r.staging(c, test, res.fate, false, cf.markedWithFiles(marked), nil)
	var ns notes
	if strings.TrimSpace(why) == "" {
		ns.add(aboutProbeFault, fmt.Sprintf("%s's probe said the input isn't for it, and gave no reason.", test.name), closing{advice: "Fix the probe: when it says no, it says why."})
	} else {
		ns.add(aboutProbeFault, fmt.Sprintf("%s's probe said the input isn't for it, with a reason an outcome can't hold: %v.", test.name, archive.CheckDetail(why)), closing{"Fix the probe.", claims{Nothing: true}})
	}
	if !r.update && stg.differs() {
		for _, p := range slices.Sorted(maps.Keys(cf.goldens)) {
			if p != outcomeFile {
				ns.addFile(aboutOrphan, c.out(test.name, p), fmt.Sprintf("%s is recorded, and %s.", c.out(test.name, p), res.fate.fault), closing{claims: claims{Nothing: true, Leaves: c.out(test.name, p)}})
			}
		}
	}
	report(t, header, ns, stg)
}

// stopped finishes a hypercase before which the input stopped, at a morphism
// on its path that has no product for the input, in this run or as the
// archive commits it. The hypercase runs nothing: its outcome is its one file,
// and its other committed files are orphans, which an update leaves in
// place, but for a failure file, which an update that writes the outcome
// removes. A file morphism before which the input stopped has no product,
// so its owner's update removes the committed one, which other hypercases read.
func (r *runner) stopped(t *testing.T, c *anInput, header string, test *aTest, b *stoppage, gap archive.Gap, marked bool, cf hypercaseFiles, res *hypercaseResult) {
	var ns notes
	why := b.why(test)
	goldens := cf.goldens
	if marked {
		ns.add(aboutGap, fmt.Sprintf("%s marks the hypercase, and %s, so the hypercase runs nothing.", c.gapAt(gap), why), closing{advice: fmt.Sprintf("Remove the line, or fix the morphism or %s.", c.inputsAt())})
	}
	markedWithFiles := cf.markedWithFiles(marked)
	o := archive.Outcome{State: archive.Stopped, Detail: b.failed}
	r.ranNothing(&ns, c, test, o, markedWithFiles, goldens, res)
	for _, p := range slices.Sorted(maps.Keys(goldens)) {
		switch {
		case p == outcomeFile:
		case p == failureFile && !markedWithFiles:
			if !r.update {
				ns.addFile(aboutOrphan, c.out(test.name, p),
					fmt.Sprintf("%s records a failure, and %s.", c.out(test.name, p), why),
					closing{claims: claims{Removes: c.out(test.name, p)}})
			}
		default:
			ns.addFile(aboutOrphan, c.out(test.name, p),
				fmt.Sprintf("%s is recorded, and %s.", c.out(test.name, p), why),
				closing{fmt.Sprintf("If the hypercase should run, fix the morphism or %s. If not, delete the file by hand;", c.inputsAt()), claims{Leaves: c.out(test.name, p)}})
		}
	}
	if test.morphism != nil && test.morphism.file && !markedWithFiles {
		res.via = true
		if !r.update {
			for _, p := range slices.Sorted(maps.Keys(cf.product)) {
				at := c.via(test.morphism, p)
				ns.addFile(aboutProductOrphan, at,
					fmt.Sprintf("%s is recorded, and %s, so %s has no product in this run.", at, why, test.name),
					closing{claims: claims{Removes: at}})
			}
		}
	}
	if len(ns) > 0 {
		report(t, header, ns, r.staging(c, test, res.fate, false, markedWithFiles, o.Format()))
		return
	}
	switch {
	case b.missing:
		t.Skipf("%s: the input stopped at %s, on %s's path, where %s holds no %s, the morphism's outcome, which the hypercases past it read in a normal run.", c.name, b.morphism.name, test.name, r.rel(c.path), b.outcome)
	case b.outcome != "" && b.failed != b.morphism.name:
		t.Skipf("%s: the morphism %s, on %s's path, has the committed outcome %q, in %s, %s, which records that the input stopped at %s.", c.name, b.morphism.name, test.name, b.committed, r.rel(c.path), b.outcome, b.failed)
	case b.erred != "":
		t.Skipf("%s: the input stopped at %s, on %s's path, where %s, %s, records the morphism's error.", c.name, b.morphism.name, test.name, r.rel(c.path), b.erred)
	case b.outcome != "":
		t.Skipf("%s: the input stopped at %s, on %s's path, where %s, %s, records the morphism's outcome as %q.", c.name, b.morphism.name, test.name, r.rel(c.path), b.outcome, b.committed)
	case c.state.runs[b.morphism].out.noProduct:
		t.Skipf("%s: the input stopped at %s, on %s's path, where the morphism has no product for the input: it returned no product and no error.", c.name, b.failed, test.name)
	case c.state.runs[b.morphism].out.fatal || c.state.runs[b.morphism].out.skipped || c.state.runs[b.morphism].out.goexit:
		t.Skipf("%s: the input stopped at %s, on %s's path, where the morphism has no product for the input: its run ended before it returned.", c.name, b.failed, test.name)
	case c.state.runs[b.morphism].out.panicked || c.state.runs[b.morphism].out.misused:
		t.Skipf("%s: the input stopped at %s, on %s's path, where the morphism panicked on the input.", c.name, b.failed, test.name)
	case inputFault(c.state.runs[b.morphism].out):
		t.Skipf("%s: the input stopped at %s, on %s's path, where the morphism says the input can't be judged, so it has no product for the input.", c.name, b.failed, test.name)
	case !r.update && hasSection(c.a, c.outName(b.failed, errorFile)):
		// An update's archive may be another package's to write, in its
		// own update, which go test ./... runs at once: only a normal run
		// reads what it commits.
		t.Skipf("%s: the input stopped at %s, on %s's path, where the morphism returned an error, so it has no product for the input, and %s, %s, records the error.", c.name, b.failed, test.name, r.rel(c.path), c.out(b.failed, errorFile))
	default:
		t.Skipf("%s: the input stopped at %s, on %s's path, where the morphism returned an error, so it has no product for the input.", c.name, b.failed, test.name)
	}
}

// why says, in a message about a hypercase, where the input stopped before it,
// and why. Where a file morphism's committed outcome says the input
// stopped at another morphism, it says that the outcome records so, naming
// the morphism the hypercase's outcome names, which nothing checks against the
// path (#100).
func (b *stoppage) why(test *aTest) string {
	switch {
	case b.missing:
		return fmt.Sprintf("the input stopped at %s, on %s's path, where the morphism has no committed outcome, %s, which a normal run reads", b.morphism.name, test.name, b.outcome)
	case b.outcome != "" && b.failed != b.morphism.name:
		return fmt.Sprintf("the morphism %s, on %s's path, has the committed outcome %q, in %s, which records that the input stopped at %s", b.morphism.name, test.name, b.committed, b.outcome, b.failed)
	case b.erred != "":
		return fmt.Sprintf("the input stopped at %s, on %s's path, where the morphism has a committed error, %s, which a normal run reads", b.morphism.name, test.name, b.erred)
	case b.outcome != "":
		return fmt.Sprintf("the input stopped at %s, on %s's path, where the morphism has the committed outcome %q, in %s", b.morphism.name, test.name, b.committed, b.outcome)
	}
	return fmt.Sprintf("the input stopped at %s, on %s's path, where the morphism has no product for it", b.failed, test.name)
}

// ranNothing records the outcome of a hypercase that ran nothing, its one file:
// a normal run compares it with its golden, and an update writes it. A
// hypercase a gap marks that has committed files keeps them as they are:
// its gap fails it already, and since the run made none of its files but
// the outcome, the upgrade that adds a missing outcome to a known gap whose
// files match the run's doesn't apply.
func (r *runner) ranNothing(ns *notes, c *anInput, test *aTest, o archive.Outcome, markedWithFiles bool, goldens map[string][]byte, res *hypercaseResult) {
	data := o.Format()
	res.ran, res.writable, res.files = true, true, map[string][]byte{outcomeFile: data}
	if markedWithFiles {
		res.writable = false
		return
	}
	if r.update {
		return
	}
	u := r.updateCmd()
	switch g, ok := goldens[outcomeFile]; {
	case !ok:
		ns.addFile(aboutOutcome, c.out(test.name, outcomeFile), fmt.Sprintf("%s has no golden.", c.out(test.name, outcomeFile)), closing{claims: claims{Writes: c.out(test.name, outcomeFile)}})
	case !bytes.Equal(g, data):
		ns.addFile(aboutOutcome, c.out(test.name, outcomeFile), fmt.Sprintf("%s differs (-golden +got):\n%s", c.out(test.name, outcomeFile), strings.TrimSuffix(diff.Lines(g, data), "\n")), closing{advice: fmt.Sprintf("If the change is intended, run %s and read the diff before committing.", u)})
	}
}

// outcome is a hypercase's outcome, from what its run did, which its test's
// classifier, if any, refines: panicked, or the test's verdict, passed or
// failed, with the codes of the error it wrote and the flaws its input
// states that it read. It reports a misuse of T, a code, a classifier or a
// detail that fails, a morphism whose run ended through FailNow or a
// runtime.Goexit that T didn't make, and a morphism that returned neither
// a product nor an error; the hypercase then has no outcome, and an update
// writes nothing for it.
// Each fails the hypercase whether or not a gap marks it: the gap marks the
// test's verdict as known to be wrong, and such a hypercase has none. The test's
// panic and its failure, if it panicked or failed, are then reported too,
// which no other note shows.
func (r *runner) outcome(ns *notes, test *aTest, in any, out *called, files map[string][]byte) (o archive.Outcome, ok bool) {
	quoted := false // a note covers the test's failure
	defer func() {
		switch {
		case ok || quoted || out.t == nil || !out.t.failed:
		case len(out.t.failures) == 0:
			ns.add(aboutFault, fmt.Sprintf("%s failed too, with no message.", test.name), closing{"Fix the code or the test.", claims{Nothing: true}})
		default:
			ns.add(aboutFault, fmt.Sprintf("%s failed too:\n  %s", test.name, indent(strings.TrimSuffix(string(out.t.failure()), "\n"), "  ")), closing{"Fix the code or the test.", claims{Nothing: true}})
		}
	}()
	if out.t != nil {
		for _, f := range out.t.faults {
			ns.add(aboutFault, f.body, closing{f.advice, claims{Nothing: true}})
		}
		if len(out.t.faults) > 0 {
			if out.panicked {
				ns.add(aboutFault, fmt.Sprintf("%s panicked too: %v", test.name, out.panicValue), closing{"Fix the code.", claims{Nothing: true}})
			}
			return o, false
		}
		o.Reads = out.t.read()
	}
	switch {
	case out.panicked:
		o.State = archive.Panicked
		return o, true
	case out.fatal || out.goexit:
		// Only a morphism's: a suite's test that ends through FailNow
		// failed, and a Goexit T didn't make ends a suite's Go test.
		if test.morphism != nil {
			msg := fmt.Sprintf("%s ended its run through FailNow, as t.Fatal does, so it returned no product and no error.", test.name)
			if out.goexit {
				msg = fmt.Sprintf("%s ended its run through a runtime.Goexit that T didn't make, as t.TB.FailNow and t.TB.SkipNow make, so it returned no product and no error.", test.name)
			}
			switch {
			case out.t != nil && len(out.t.failures) > 0:
				msg += fmt.Sprintf(" It failed:\n  %s", indent(strings.TrimSuffix(string(out.t.failure()), "\n"), "  "))
			case out.goexit && out.t != nil && out.t.failed:
				// FailNow fails with no message itself, which its
				// words say; a Goexit doesn't.
				msg += " It failed, with no message."
			}
			quoted = true
			ns.add(aboutFault, msg, closing{"Fix the morphism: it returns its product, or an error that says why the input has none.", claims{Nothing: true}})
			return o, false
		}
	case out.noProduct:
		ns.add(aboutFault, fmt.Sprintf("%s returned no product and no error, so the hypercase has no outcome.", test.name), closing{"Fix the morphism: it returns its product, or an error that says why the input has none.", claims{Nothing: true}})
		return o, false
	}
	o.State = archive.Passed
	if out.t != nil && out.t.failed {
		o.State = archive.Failed
	}
	if out.err != nil {
		codes, ok := r.errorCodes(ns, test, out.err)
		if !ok {
			return o, false
		}
		o.Codes = codes
	}
	cl := test.classifier
	if cl == nil {
		return o, true
	}
	var detail string
	var err error
	p := call(func(*called) { detail, err = cl.classify(in, newResult(files, out.err, out.t.failed)) })
	switch {
	case p.panicked:
		ns.add(aboutFault, fmt.Sprintf("%s's classifier %s panicked: %v", test.name, cl.name, p.panicValue), closing{"Fix the classifier.", claims{Nothing: true}})
		return o, false
	case err != nil:
		ns.add(aboutFault, fmt.Sprintf("%s's classifier %s failed: %v", test.name, cl.name, err), closing{"Fix the classifier.", claims{Nothing: true}})
		return o, false
	case detail == "":
	default:
		if err := archive.CheckDetail(detail); err != nil {
			ns.add(aboutFault, fmt.Sprintf("%s's classifier %s gave a detail an outcome can't hold: %v.", test.name, cl.name, err), closing{"Fix the classifier.", claims{Nothing: true}})
			return o, false
		}
		o.Detail = detail
	}
	return o, true
}

// errorCodes gives an error's codes, through the project's Codes: sorted,
// each once. It reports a Codes that panics, or gives a code an outcome
// can't hold.
func (r *runner) errorCodes(ns *notes, test *aTest, err error) ([]string, bool) {
	if r.codes == nil {
		return nil, true
	}
	var codes []string
	p := call(func(*called) { codes = r.codes(err) })
	if p.panicked {
		ns.add(aboutFault, fmt.Sprintf("The project's Codes panicked on %s's error: %v", test.name, p.panicValue), closing{"Fix Codes.", claims{Nothing: true}})
		return nil, false
	}
	for _, code := range codes {
		if err := archive.CheckCode(code); err != nil {
			ns.add(aboutFault, fmt.Sprintf("The project's Codes gave %s's error a code an outcome can't hold: %v.", test.name, err), closing{"Fix Codes.", claims{Nothing: true}})
			return nil, false
		}
	}
	codes = slices.Compact(slices.Sorted(slices.Values(codes)))
	if len(codes) == 0 {
		return nil, true
	}
	return codes, true
}

// outputs collects a hypercase's files: what its function returned, and what the
// framework writes for it. It reports outputs whose shape is wrong or that
// no declaration matches, which are left unjudged, and whether an update
// may write the hypercase. view is the hypercase's input view, which a renderer of
// the error reads.
func (r *runner) outputs(ns *notes, c *anInput, test *aTest, view fs.FS, out *called) (files map[string][]byte, unjudged map[string]bool, writable bool) {
	files, unjudged, writable = map[string][]byte{}, map[string]bool{}, true
	if t := out.t; t != nil {
		for _, f := range t.files {
			switch {
			case !fs.ValidPath(f.path) || f.path == ".":
				ns.add(aboutFault, fmt.Sprintf("The test wrote a file at %q, which is not a valid slash path under %s.", f.path, c.outDir(test.name)), closing{"Fix the test.", claims{Nothing: true}})
				writable = false
			case slices.Contains(frameworkFiles, f.path):
				ns.add(aboutFault, fmt.Sprintf("The test wrote a file at %s, a name the framework owns under %s.", f.path, c.outDir(test.name)), closing{"Rename the file.", claims{Nothing: true}})
				writable = false
			case strings.HasPrefix(f.path, archive.Via+"/"):
				ns.add(aboutFault, fmt.Sprintf("The test wrote a file at %s, under via/, where an inputs file names a file morphism's product.", f.path), closing{"Write the file outside via/.", claims{Nothing: true}})
				writable = false
			case files[f.path] != nil:
				ns.add(aboutFault, fmt.Sprintf("The test wrote two files at %s.", f.path), closing{"Fix the test.", claims{Nothing: true}})
				writable = false
			default:
				files[f.path] = bytes.Clone(f.data)
				if files[f.path] == nil {
					files[f.path] = []byte{}
				}
			}
		}
		if t.stdout.Len() > 0 {
			files[stdoutFile] = t.stdout.Bytes()
		}
		if t.stderr.Len() > 0 {
			files[stderrFile] = t.stderr.Bytes()
		}
		if t.failed {
			files[failureFile] = t.failure()
		}
	}
	switch {
	case out.panicked:
		files[errorFile] = panicError(out)
	case out.err != nil:
		data, ok := r.render(ns, test, view, out.err)
		files[errorFile] = data
		if !ok {
			writable = false
			unjudged[errorFile] = true
		}
	}
	var names []string
	for _, p := range append(slices.Clone(ranFiles), failureFile) { // every hypercase that ran has them, and a failed one its failure
		names = append(names, c.out(test.name, p))
	}
	for _, p := range slices.Sorted(maps.Keys(files)) {
		names = append(names, c.out(test.name, p))
	}
	for _, p := range append(archive.Conflicts(names), archive.Unpackable(names)...) {
		ns.add(aboutFault, fmt.Sprintf("%s can't be written: %s.", p.Section, p.Msg), closing{"Fix the code.", claims{Nothing: true}})
		writable = false
	}
	for _, p := range slices.Sorted(maps.Keys(files)) {
		if unjudged[p] || p == failureFile {
			continue
		}
		switch hit := test.declared(p); len(hit) {
		case 0:
			ns.add(aboutFault, fmt.Sprintf("%s%s is not declared.", c.out(test.name, p), holds(p)), closing{fmt.Sprintf("Declare it in %s's Outputs, with a description, or fix the code.", test.name), claims{Nothing: true}})
			writable = false
			unjudged[p] = true
		case 1:
		default:
			ns.add(aboutFault, fmt.Sprintf("%s matches two of %s's output declarations, %s and %s.", c.out(test.name, p), test.name, hit[0], hit[1]), closing{"Change the patterns so that one declaration matches each file.", claims{Nothing: true}})
			writable = false
			unjudged[p] = true
		}
	}
	return files, unjudged, writable
}

// render renders an error a test's function returned, for error.txt:
// through the project's RenderError, which receives the hypercase's input view,
// or as the error's text. It reports a RenderError that panics, or whose
// bytes don't end with a newline.
func (r *runner) render(ns *notes, test *aTest, view fs.FS, err error) ([]byte, bool) {
	if r.renderError == nil {
		return []byte(err.Error() + "\n"), true
	}
	var data []byte
	p := call(func(*called) { data = r.renderError(view, err) })
	switch {
	case p.panicked:
		ns.add(aboutFault, fmt.Sprintf("The project's RenderError panicked on %s's error: %v", test.name, p.panicValue), closing{"Fix RenderError.", claims{Nothing: true}})
		return []byte{}, false
	case !bytes.HasSuffix(data, []byte("\n")):
		ns.add(aboutFault, fmt.Sprintf("The project's RenderError returned %q for %s's error, which doesn't end with a newline.", data, test.name), closing{"Its output must end with a newline: fix RenderError.", claims{Nothing: true}})
		return []byte{}, false
	}
	return bytes.Clone(data), true
}

// holds says what a file the framework writes holds.
func holds(p string) string {
	switch p {
	case errorFile:
		return ", which holds the error the test wrote,"
	case stdoutFile:
		return ", which holds what the run wrote to stdout,"
	case stderrFile:
		return ", which holds what the run wrote to stderr,"
	}
	return ""
}

// compare compares a hypercase's files with its goldens, and reports orphans.
// In a hypercase no update writes, a file with no golden isn't reported, and
// one that differs says the hypercase's problems come first.
func (r *runner) compare(ns *notes, c *anInput, test *aTest, files, goldens map[string][]byte, unjudged map[string]bool, writable bool) {
	if !r.update {
		for _, p := range slices.Sorted(maps.Keys(files)) {
			if !unjudged[p] {
				kind := aboutFile
				if p == outcomeFile {
					kind = aboutOutcome
				}
				g, ok := goldens[p]
				r.compareFile(ns, kind, c.out(test.name, p), g, ok, files[p], writable)
			}
		}
	}
	for _, p := range slices.Sorted(maps.Keys(goldens)) {
		if _, ok := files[p]; ok || unjudged[p] {
			continue
		}
		var what string
		switch p {
		case errorFile:
			what = "records an error, but the run has none"
		case stdoutFile:
			what = "records output, but the run wrote nothing to stdout"
		case stderrFile:
			what = "records output, but the run wrote nothing to stderr"
		case failureFile:
			// A failure file is the verdict's, as the outcome is, so an
			// update that writes the hypercase removes it.
			if r.update {
				continue
			}
			cl := closing{claims: claims{Removes: c.out(test.name, p)}}
			if !writable {
				cl = closing{"Fix the problems above first.", claims{Nothing: true}}
			}
			ns.addFile(aboutOrphan, c.out(test.name, p), fmt.Sprintf("%s records a failure, and the test reported none.", c.out(test.name, p)), cl)
			continue
		default:
			what = "is an output the run no longer produces"
		}
		ns.addFile(aboutOrphan, c.out(test.name, p), fmt.Sprintf("%s %s.", c.out(test.name, p), what), closing{"If the run should still write it, fix the code. If not, delete the file by hand;", claims{Leaves: c.out(test.name, p)}})
	}
}

// compareFile compares one file a hypercase made with its golden, in a normal
// run, as a note of the given kind: name is its section, and ok says
// whether the input commits it. In a hypercase no update writes, a file with no
// golden isn't one to write, so it isn't reported, and one that differs
// says the hypercase's problems come first.
func (r *runner) compareFile(ns *notes, kind noteKind, name string, golden []byte, ok bool, got []byte, writable bool) {
	u := r.updateCmd()
	switch {
	case !ok && !writable:
	case !ok:
		ns.addFile(kind, name, fmt.Sprintf("%s has no golden.", name), closing{claims: claims{Writes: name}})
	case !bytes.Equal(golden, got) && !writable:
		ns.addFile(kind, name, fmt.Sprintf("%s differs (-golden +got):\n%s", name, strings.TrimSuffix(diff.Lines(golden, got), "\n")), closing{"Fix the problems above first.", claims{Nothing: true}})
	case !bytes.Equal(golden, got):
		ns.addFile(kind, name, fmt.Sprintf("%s differs (-golden +got):\n%s", name, strings.TrimSuffix(diff.Lines(golden, got), "\n")), closing{advice: fmt.Sprintf("If the change is intended, run %s and read the diff before committing.", u)})
	}
}

// compareProduct compares a file morphism's product with the one the input
// commits, under via/<morphism>/<lang>/, in a normal run, as compare does a
// hypercase's files with its goldens. An update that writes the morphism's hypercase
// replaces the committed product whole, so a committed file the morphism
// doesn't make is no orphan: the update removes it.
func (r *runner) compareProduct(ns *notes, c *anInput, l *morphism, out *called, product, committed map[string][]byte, writable bool) {
	if r.update {
		return
	}
	for _, p := range slices.Sorted(maps.Keys(product)) {
		g, ok := committed[p]
		r.compareFile(ns, aboutFile, c.via(l, p), g, ok, product[p], writable)
	}
	failed := out.none()
	for _, p := range slices.Sorted(maps.Keys(committed)) {
		if _, ok := product[p]; ok {
			continue
		}
		at := c.via(l, p)
		should := fmt.Sprintf("If it should, fix %s's jenny.", l.name)
		if failed {
			should = fmt.Sprintf("If it should make one, fix %s or %s.", l.name, c.inputsAt())
		}
		cl := closing{should + " If not,", claims{Removes: at}}
		if !writable {
			cl = closing{should + " If not, fix the problems above first.", claims{Nothing: true}}
		}
		if failed {
			ns.addFile(aboutProductOrphan, at,
				fmt.Sprintf("%s is recorded, and %s has no product for the input in this run.", at, l.name),
				cl)
			continue
		}
		ns.addFile(aboutProductOrphan, at,
			fmt.Sprintf("%s is a file of %s's committed product, which this run of %s doesn't make.", at, l.name, l.name),
			cl)
	}
}

// appliesToNoInput fails each suite that applies to no input: one whose
// corpora hold no archive whose hypercases run, or whose probe said no to every
// input. The verdict needs every one of the suite's hypercases to have run, so
// under a -run that leaves some out, it isn't given. A morphism's test
// that no archive reaches is no failure: a morphism is declared with its
// type, often before the type's first archive.
func (r *runner) appliesToNoInput(t *testing.T) {
	t.Helper()
	for _, c := range r.tests {
		if c.morphism != nil {
			continue
		}
		st := r.stats[c.name]
		switch {
		case st.ran < st.total || st.applied > 0:
		case st.total == 0:
			var dirs []string
			for _, d := range r.corpora[c.name] {
				dirs = append(dirs, r.root.Corpus(d)+"/")
			}
			what := "its corpus, " + andList(dirs) + ", holds"
			if len(dirs) > 1 {
				what = "its corpora, " + andList(dirs) + ", hold"
			}
			t.Errorf("the suite %s applies to no input: %s no archive whose hypercases run.\nA suite that applies to no input checks nothing. Add an input it applies to.", c.name, what)
		default:
			t.Errorf("the suite %s applies to no input: its probe says no to every input of %s.\nA suite that applies to no input checks nothing. Add an input it applies to, or fix the probe.", c.name, andList(r.corpora[c.name]))
		}
	}
}

func andList(items []string) string {
	switch len(items) {
	case 0:
		return ""
	case 1:
		return items[0]
	}
	return strings.Join(items[:len(items)-1], ", ") + " and " + items[len(items)-1]
}

func indent(s, prefix string) string {
	return strings.ReplaceAll(s, "\n", "\n"+prefix)
}

func problemList(ps []archive.Problem) string {
	lines := make([]string, len(ps))
	for i, p := range ps {
		lines[i] = "  " + p.String()
	}
	return strings.Join(lines, "\n")
}

func problemLines(ps []archive.Problem) string {
	lines := make([]string, len(ps))
	for i, p := range ps {
		lines[i] = p.String()
	}
	return strings.Join(lines, "\n")
}
