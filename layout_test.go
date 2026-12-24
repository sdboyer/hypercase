package hypercase_test

import (
	"fmt"
	"os"
	"path"
	"slices"
	"strings"
	"testing"

	"github.com/sdboyer/hypercase"
	"github.com/sdboyer/hypercase/internal/registry"
)

// layoutRegistrations are the declaration sets of the tests of where a
// run looks: echo over the module-root corpus, and over the corpus root
// x/other, with no root-package check, for a package away from the corpus
// root; and echo, with the root-package check, over the corpus root sub,
// and over the corpus root gone.
var layoutRegistrations = map[string]func(){
	"layout-echo":   func() { hypercase.Register(project, scriptType, own(echo)) },
	"layout-deep":   func() { hypercase.Register(project, hypercase.Root("x/other"), scriptType, own(echo)) },
	"layout-nested": func() { hypercase.Register(project, hypercase.Root("sub"), rootPkg, scriptType, own(echo)) },
	"layout-gone":   func() { hypercase.Register(project, hypercase.Root("gone"), rootPkg, scriptType, own(echo)) },
}

// TestRunSkippedPackage: a run refuses a package in a directory go test
// ./... skips, below testdata/, below one whose name starts with _ or .,
// or below vendor/, since no run of go test ./... would compare its
// registry with what it registers: an update writes no registry, and a
// normal run fails the same way, saying which directory go test ./...
// skips, and why.
func TestRunSkippedPackage(t *testing.T) {
	for _, tt := range []struct{ pkg, why string }{
		{"testdata/p", "go test ./... skips testdata, and testdata/p below it: it skips each directory named testdata"},
		{"_x", "go test ./... skips _x: it skips each directory whose name starts with . or _"},
		{"a/.x/p", "go test ./... skips a/.x, and a/.x/p below it: it skips each directory whose name starts with . or _"},
		{"vendor/v", "go test ./... skips vendor, and vendor/v below it: it skips each directory named vendor"},
	} {
		t.Run(tt.pkg, func(t *testing.T) {
			s := newSandbox(t, "basic")
			s.write(tt.pkg+"/corpus_test.go", []byte(packageTestFile), "a package with tests, in a directory go test ./... skips")
			const refusal = ", so no run of it would compare the package's registry with what the package registers. The run writes nothing.\nMove the package to a directory go test ./... looks in, or make its directory a module of its own, with a go.mod."
			before := s.snapshot()
			s.fails(s.run(tt.pkg, "layout-echo", true), tt.why+refusal)
			s.unchanged(before)
			s.fails(s.run(tt.pkg, "layout-echo", false), tt.why+refusal)
		})
	}
}

// TestRunPackageOwnModule: a package in a directory go test ./... skips
// runs once its directory is a module of its own, as the refusal of it
// says, and its update writes its registry under its corpus root, the
// root of its module.
func TestRunPackageOwnModule(t *testing.T) {
	s := newSandbox(t, "basic")
	s.write("testdata/p/corpus_test.go", []byte(packageTestFile), "a package with tests, below testdata/")
	s.write("testdata/p/go.mod", []byte("module example.com/p\n\ngo 1.27\n"), "the package's directory, a module of its own")
	s.write("testdata/p/testdata/script/twice.txtar", s.read("testdata/script/twice.txtar"), "an archive of the package's module")
	s.passes(s.run("testdata/p", "echo", true))
	if !s.exists("testdata/p/testdata/hypercase/go/..json") {
		t.Error("the update wrote no registry under the package's corpus root")
	}
}

// TestRunNestedCorpusRoot: a package may pass hypercase.Root a corpus
// root inside a module nested in its own. Its registry is under that
// corpus root, named by the package's path from it, .., where each reader
// of the corpus root finds it, whatever module the corpus root lies in.
// The update writes it there, and a normal run passes.
func TestRunNestedCorpusRoot(t *testing.T) {
	s := newSandbox(t, "basic")
	s.write("sub/go.mod", []byte("module example.com/sub\n\ngo 1.27\n"), "a module nested in the fixture's")
	s.write("sub/testdata/script/twice.txtar", s.read("testdata/script/twice.txtar"), "an archive under the corpus root sub")
	s.passes(s.update("layout-nested"))
	if !s.exists("sub/testdata/hypercase/go/...json") {
		t.Error("the update wrote no registry under the corpus root sub")
	}
	s.passes(s.normal("layout-nested"))
}

// TestRunOtherRepository: a corpus root may lie in a git repository nested
// in the package's, as a submodule does. Every reader of the corpus root's
// registries reads them from the top of that repository, on disk as in the
// repository's tree, so the package, outside it, is outside the tree each
// reads, and each would refuse the package's registry, as one it can't
// tell the owner of. So the run refuses the package, in an update and a
// normal run, writes nothing, and says to pass a corpus root in the
// package's repository. The normal run refuses it so too where another
// hypercase wrote its registry. With the corpus root in the package's
// repository, the update writes the registry, and a normal run passes.
func TestRunOtherRepository(t *testing.T) {
	s := newSandbox(t, "basic")
	s.write("sub/.git", []byte("gitdir: ../.git/modules/sub\n"), "a git repository at sub, nested in the fixture's, as a submodule is")
	s.write("sub/testdata/script/twice.txtar", s.read("testdata/script/twice.txtar"), "an archive under the corpus root sub")
	const outside = "sub/testdata/hypercase/go/...json"
	const refusal = "every reader would refuse the package's registry: its harness's directory, .., is outside the tree it is read from, the corpus root's repository, sub. The run writes nothing.\nPass hypercase.Root a corpus root in the package's repository."
	before := s.snapshot()
	s.fails(s.update("layout-nested"), refusal)
	s.unchanged(before)
	s.write(outside, fmt.Appendf(nil, `{"format": %d, "harness": "..", "testFiles": ["[^._]*_test.go"]}`+"\n", registry.Format), "a registry of the package, as another hypercase may have written it")
	s.fails(s.normal("layout-nested"), refusal)
	s.remove("sub/.git", "sub is a repository no more")
	s.passes(s.update("layout-nested"))
	s.passes(s.normal("layout-nested"))
}

// TestRunNestedRepository: a package may lie in a git repository nested in
// its corpus root's, as a submodule does. Its test files are on disk, and
// in no commit of the corpus root's repository, which records only the
// nested repository's commit, so every reader of the corpus root's
// registries refuses the package's, as one it can't tell the owner of. So
// the run refuses the package, in an update and a normal run, writes
// nothing, and says to pass a corpus root in the package's repository. A
// registry of the package, as another hypercase may have written it, fails
// the root package's normal run, which says what every reader says of it.
// With the package in the corpus root's repository, its update writes its
// registry, and a normal run passes.
func TestRunNestedRepository(t *testing.T) {
	s := newSandbox(t, "basic")
	s.write("sub/.git", []byte("gitdir: ../.git/modules/sub\n"), "a git repository at sub, nested in the fixture's, as a submodule is")
	s.write("sub/pkg/corpus_test.go", []byte(packageTestFile), "a package with tests, in sub")
	const nested = "testdata/hypercase/go/sub~pkg.json"
	const why = "its harness's directory, sub/pkg, is outside the tree it is read from, in the git repository sub nested in it, and no revision of the tree has that repository's files"
	const refusal = "every reader would refuse the package's registry: " + why + ". The run writes nothing.\nPass hypercase.Root a corpus root in the package's repository."
	before := s.snapshot()
	s.fails(s.run("sub/pkg", "pkg-b", true), refusal)
	s.unchanged(before)
	s.fails(s.run("sub/pkg", "pkg-b", false), refusal)
	s.write(nested, fmt.Appendf(nil, `{"format": %d, "harness": "sub/pkg", "testFiles": ["[^._]*_test.go"]}`+"\n", registry.Format), "a registry of the package, as another hypercase may have written it")
	s.fails(s.normal("echo"), nested+" can't be read: "+why+", so the run can't tell whose registry it is, or the update that writes it.\nFix the file, or delete it.")
	s.remove("sub/.git", "sub is a repository no more")
	s.passes(s.run("sub/pkg", "pkg-b", true))
	s.passes(s.run("sub/pkg", "pkg-b", false))
}

// TestRunPackageRepository: the run refuses a package whose repository
// isn't its corpus root's, where the nearest directory with a .git, from
// the package's directory upward, isn't the nearest from the corpus
// root's, wherever the .git that parts them lies: at the package's
// directory or one above it, below the corpus root or beside it, and at
// the corpus root's directory or one above it, below the package's. The
// run tells it by the readers' rules, as a harness outside the tree they
// read, or in a repository nested in it, and refuses each such package,
// in the words of the rule that finds it, and writes nothing. A .git off
// the package's path, or above both, parts nothing, and the update writes
// the package's registry. The test checks each layout's refusal, or none,
// against the nearest .git of each, so the readers' rules and that one
// agree on each.
func TestRunPackageRepository(t *testing.T) {
	// nearest is the nearest directory of gits from dir upward, or "" where
	// none is.
	nearest := func(gits []string, dir string) string {
		for d := dir; ; d = path.Dir(d) {
			if slices.Contains(gits, d) {
				return d
			}
			if d == "." {
				return ""
			}
		}
	}
	nested := func(harness, repo string) string {
		return fmt.Sprintf("its harness's directory, %s, is outside the tree it is read from, in the git repository %s nested in it, and no revision of the tree has that repository's files", harness, repo)
	}
	above := func(harness, top string) string {
		return fmt.Sprintf("its harness's directory, %s, is outside the tree it is read from, the corpus root's repository, %s", harness, top)
	}
	registrations := map[string]string{".": "pkg-b", "other": "pkg-b-other", "x/other": "layout-deep"}
	for _, tt := range []struct {
		root, pkg string
		gits      []string // the directories with a .git
		why       string   // why every reader would refuse the package's registry, or "" where none would
	}{
		{".", "p", nil, ""},
		{".", "p", []string{"."}, ""},
		{".", "p", []string{"p/x", "q"}, ""},
		{".", "p", []string{"p"}, nested("p", "p")},
		{".", "a/b/p", []string{"a/b"}, nested("a/b/p", "a/b")},
		{".", "a/b/p", []string{".", "a", "a/b/p"}, nested("a/b/p", "a")},
		{"other", ".", []string{"other"}, above("..", "other")},
		{"other", "p", []string{"."}, ""},
		{"other", "p", []string{"p"}, nested("../p", "../p")},
		{"other", "a/p", []string{"a"}, nested("../a/p", "../a")},
		{"other", "p", []string{"other"}, above("../p", "other")},
		{"other", "p", []string{".", "other", "p"}, above("../p", "other")},
		{"other", "other/p", []string{"other"}, ""},
		{"other", "other/p", []string{"other", "other/p"}, nested("p", "p")},
		{"x/other", "p", []string{"x"}, above("../../p", "x")},
		{"x/other", "x/p", []string{"x"}, ""},
		{"x/other", "x/p", []string{"x/other"}, above("../p", "x/other")},
		{"x/other", "x/p", []string{"x/p"}, nested("../p", "../p")},
	} {
		gits := strings.Join(tt.gits, ",")
		if gits == "" {
			gits = "none"
		}
		name := fmt.Sprintf("%s from %s with .git in %s", tt.pkg, tt.root, gits)
		t.Run(name, func(t *testing.T) {
			if parted := nearest(tt.gits, tt.pkg) != nearest(tt.gits, tt.root); parted != (tt.why != "") {
				t.Fatalf("the nearest .git of %s and of %s differ: %v, but the case wants the package refused: %v", tt.pkg, tt.root, parted, tt.why != "")
			}
			s := newSandbox(t, "basic")
			for _, g := range tt.gits {
				s.write(path.Join(g, ".git"), []byte("gitdir: .git/modules/x\n"), "a git repository's top, as a submodule's is")
			}
			if tt.root != "." {
				s.write(tt.root+"/testdata/script/twice.txtar", s.read("testdata/script/twice.txtar"), "an archive under the corpus root")
			}
			s.write(tt.pkg+"/corpus_test.go", []byte(packageTestFile), "a package with tests")
			before := s.snapshot()
			r := s.run(tt.pkg, registrations[tt.root], true)
			if tt.why == "" {
				s.passes(r)
				return
			}
			s.fails(r, "every reader would refuse the package's registry: "+tt.why+". The run writes nothing.\nPass hypercase.Root a corpus root in the package's repository.")
			s.unchanged(before)
		})
	}
}

// TestRunLinkedPackage: a package reached through a symbolic link, as go
// test ./link runs a package whose directory link is one, would have its
// registry named by the link's path, which every reader refuses: a
// revision's tree has no files under a link. So the run refuses the
// package, in an update and a normal run, writes nothing, and says to run
// it by its real path. By its real path, its update writes its registry,
// and a normal run passes. A registry named by the link's path, as another
// hypercase may have written it, fails the normal run, which says what
// every reader says of it.
func TestRunLinkedPackage(t *testing.T) {
	s := newSandbox(t, "basic")
	s.write("real/corpus_test.go", []byte(packageTestFile), "a package with tests")
	if err := os.Symlink("real", s.path("link")); err != nil {
		t.Skipf("making a symbolic link failed: %v", err)
	}
	s.note("link is a symbolic link to real")
	// The child's working directory is the link's target, unless PWD names
	// the link, as go test sets it.
	pwd := "PWD=" + s.path("link")
	const why = "its harness's path, link, goes through the symbolic link link, and a revision's tree has no files under a link, so only a reader of the files on disk would find the harness's test files"
	const refusal = "every reader would refuse the package's registry: " + why + ". The run writes nothing.\nRun the package's tests by its real path."
	s.fails(s.runEnv("link", "pkg-b", []string{pwd, fixtureUpdate + "=1"}), refusal)
	if s.exists("testdata/hypercase/go/link.json") {
		t.Error("the refused update wrote the registry named by the link's path")
	}
	s.fails(s.runEnv("link", "pkg-b", []string{pwd}), refusal)
	s.passes(s.run("real", "pkg-b", true))
	if !s.exists("testdata/hypercase/go/real.json") {
		t.Error("the update by the package's real path wrote no registry")
	}
	s.passes(s.run("real", "pkg-b", false))
	s.write("testdata/hypercase/go/link.json", fmt.Appendf(nil, `{"format": %d, "harness": "link", "testFiles": ["[^._]*_test.go"]}`+"\n", registry.Format), "a registry named by the link's path")
	s.fails(s.run("real", "pkg-b", false), "testdata/hypercase/go/link.json is a registry, and "+why+".\nDelete it, and run its harness's tests by the harness's real path.")
}

// TestRunNoTestFile: a run refuses a package none of whose files its
// registry's test file pattern matches, since every reader would refuse
// the registry as stale: go test builds no test binary for such a
// package, but a package's test binary may run in another package's
// directory. The update writes nothing, and a normal run fails the same
// way, naming the pattern. With a test file in the directory, the update
// writes the registry, and a normal run passes.
func TestRunNoTestFile(t *testing.T) {
	s := newSandbox(t, "basic")
	s.write("p/doc.go", []byte("package p\n"), "a package with no test file")
	const refusal = "every reader would refuse the package's registry: its test file patterns, [^._]*_test.go, match no regular file, or link to one, in its harness's directory, so no test compares it with what the harness registers. The run writes nothing.\nRun hypercase.Test from a test file those patterns cover."
	before := s.snapshot()
	s.fails(s.run("p", "pkg-b", true), refusal)
	s.unchanged(before)
	s.fails(s.run("p", "pkg-b", false), refusal)
	s.write("p/corpus_test.go", []byte(packageTestFile), "the package's test file")
	s.passes(s.run("p", "pkg-b", true))
	if !s.exists("testdata/hypercase/go/p.json") {
		t.Error("the update wrote no registry for the package with a test file")
	}
	s.passes(s.run("p", "pkg-b", false))
}

// TestRunNoCorpusRoot: a run that can't find its corpus root fails,
// saying where it looked, and writes nothing. An update looks for the
// directory the package passes to hypercase.Root. A normal run reads the
// corpus root's registries, so it looks for the corpus root's
// testdata/hypercase/, and says to run the update where the corpus root
// is new, which writes the package's registry there. Then a normal run
// passes.
func TestRunNoCorpusRoot(t *testing.T) {
	s := newSandbox(t, "basic")
	before := s.snapshot()
	s.fails(s.update("layout-gone"), "the run can't find the corpus root gone, which the package passes to hypercase.Root: it looked for the directory gone, from the module root, and none is there, so it writes nothing. A module download has no files outside its module, so a run from one finds no corpus root outside it.\nMake the directory, or pass hypercase.Root the corpus root's path from the module root.")
	s.unchanged(before)
	s.fails(s.normal("layout-gone"), "the run can't find the corpus root gone: it looked for gone/testdata/hypercase/, from the module root, the directory of the corpus root's registries, and none is there. A module download has no files outside its module, so a run from one finds no corpus root outside it.\nIf the corpus root is new, run FIXTURE_UPDATE_GOLDEN=1 go test ./... to write the package's registry there.")
	s.write("gone/testdata/script/twice.txtar", s.read("testdata/script/twice.txtar"), "the corpus root gone, new, with an archive")
	s.fails(s.normal("layout-gone"), "the run can't find the corpus root gone: it looked for gone/testdata/hypercase/, from the module root")
	s.passes(s.update("layout-gone"))
	if !s.exists("gone/testdata/hypercase/go/...json") {
		t.Error("the update wrote no registry under the corpus root gone")
	}
	s.passes(s.normal("layout-gone"))
}
