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
	introot "github.com/sdboyer/hypercase/internal/root"
)

// layoutRegistrations are the declaration sets of the tests of where a
// run looks: echo over the module-root corpus, and over the corpus root
// x/other, with no root-package check, for a package away from the corpus
// root; and echo, with the root-package check, over the corpus root sub,
// and over the corpus root gone.
var layoutRegistrations = map[string]func(){
	"layout-echo":   func() { hypercase.Register(project, scriptFormat, own(echo)) },
	"layout-deep":   func() { hypercase.Register(project, hypercase.Root("x/other"), scriptFormat, own(echo)) },
	"layout-nested": func() { hypercase.Register(project, hypercase.Root("sub"), rootPkg, scriptFormat, own(echo)) },
	"layout-gone":   func() { hypercase.Register(project, hypercase.Root("gone"), rootPkg, scriptFormat, own(echo)) },
}

// namesRoot fails the test unless reg, a slash path from the sandbox's
// top, is a registry that records the corpus root root.
func (s *sandbox) namesRoot(reg, root string) {
	s.t.Helper()
	if !s.exists(reg) {
		s.t.Errorf("the update wrote no registry %s", reg)
		return
	}
	g, err := registry.Parse(s.read(reg))
	if err != nil {
		s.t.Fatal(err)
	}
	if got := g.CorpusRoot.Dir(); got != root {
		s.t.Errorf("%s records the corpus root %s, want %s", reg, got, root)
	}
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
// says, and its update writes its registry at the top of its repository,
// named by the package's path from there, recording its corpus root, the
// root of its module.
func TestRunPackageOwnModule(t *testing.T) {
	s := newSandbox(t, "basic")
	s.write("testdata/p/corpus_test.go", []byte(packageTestFile), "a package with tests, below testdata/")
	s.write("testdata/p/go.mod", []byte("module example.com/p\n\ngo 1.27\n"), "the package's directory, a module of its own")
	s.write("testdata/p/testdata/script/twice.txtar", s.read("testdata/script/twice.txtar"), "an archive of the package's module")
	s.passes(s.run("testdata/p", "echo", true))
	s.namesRoot("testdata/hypercase/go/testdata~p/registry.json", "testdata/p")
}

// TestRunTopNamedPackage: a run refuses a package at the top-level
// directory _top, here a module of its own, since _top is the name of the
// harness directory of the package at the top. An update writes nothing,
// and a normal run fails the same way. A package below _top runs, and its
// harness directory is named _top~p.
func TestRunTopNamedPackage(t *testing.T) {
	s := newSandbox(t, "basic")
	for _, dir := range []string{"_top", "_top/p"} {
		s.write(dir+"/corpus_test.go", []byte(packageTestFile), "a package with tests, in a module of its own")
		s.write(dir+"/go.mod", []byte("module example.com/top\n\ngo 1.27\n"), "the package's directory, a module of its own")
		s.write(dir+"/testdata/script/twice.txtar", s.read("testdata/script/twice.txtar"), "an archive of the package's module")
	}
	const refusal = "the package's path from the top of its repository is \"_top\", the name of the harness directory of the package at the repository's top, so no registry is named for it. The run writes nothing.\nRename the package's directory."
	before := s.snapshot()
	s.fails(s.run("_top", "echo", true), refusal)
	s.unchanged(before)
	s.fails(s.run("_top", "echo", false), refusal)
	s.passes(s.run("_top/p", "echo", true))
	s.namesRoot("testdata/hypercase/go/_top~p/registry.json", "_top/p")
}

// TestRunNestedCorpusRoot: a package may pass hypercase.Root a corpus
// root inside a module nested in its own. Its registry is at the top of
// the repository, as every registry is, named by the package's path from
// there, recording the corpus root sub, where each reader of the corpus
// root finds it, whatever module the corpus root lies in. The update
// writes it there, and a normal run passes.
func TestRunNestedCorpusRoot(t *testing.T) {
	s := newSandbox(t, "basic")
	s.write("sub/go.mod", []byte("module example.com/sub\n\ngo 1.27\n"), "a module nested in the fixture's")
	s.write("sub/testdata/script/twice.txtar", s.read("testdata/script/twice.txtar"), "an archive under the corpus root sub")
	s.passes(s.update("layout-nested"))
	s.namesRoot("testdata/hypercase/go/_top/registry.json", "sub")
	s.passes(s.normal("layout-nested"))
}

// TestRunNoRepository: a package in no git repository, no directory from
// it upward with a .git, has no top for its registry to be at, as in a
// module download. So the run refuses it, in an update and a normal run,
// writes nothing, and says to run the package's tests in a git checkout.
// With a .git at the top again, the update and a normal run pass.
func TestRunNoRepository(t *testing.T) {
	s := newSandbox(t, "basic")
	s.remove(".git", "the sandbox is a repository no more")
	const refusal = "the run finds no repository of the package: no directory, from $SANDBOX upward, has a .git, so it is in no git repository. A repository's registries are at its top, the nearest directory with a .git, so the run writes nothing. A module download is in no repository, so a run from one finds none.\nRun the package's tests in a git checkout of its repository."
	before := s.snapshot()
	s.fails(s.update("echo"), refusal)
	s.unchanged(before)
	if s.exists(".git") {
		t.Error("the refused update wrote .git, which no snapshot has")
	}
	s.fails(s.normal("echo"), refusal)
	s.write(".git/HEAD", []byte("ref: refs/heads/main\n"), "the sandbox is a repository again")
	s.passes(s.update("echo"))
	s.passes(s.normal("echo"))
}

// TestRunOtherRepository: a corpus root may lie in a git repository nested
// in the package's, as a submodule does. Every reader of the corpus root
// reads the registries at the top of that repository, and the package's
// registry is at the top of the package's, where none of them reads it.
// So the run refuses the package, in an update and a normal run, writes
// nothing, and says to pass a corpus root in the package's repository. The
// normal run refuses it so too where another hypercase wrote its registry.
// With the corpus root in the package's repository, the update writes the
// registry, and a normal run passes.
func TestRunOtherRepository(t *testing.T) {
	s := newSandbox(t, "basic")
	s.write("sub/.git", []byte("gitdir: ../.git/modules/sub\n"), "a git repository at sub, nested in the fixture's, as a submodule is")
	s.write("sub/testdata/script/twice.txtar", s.read("testdata/script/twice.txtar"), "an archive under the corpus root sub")
	const refusal = "the corpus root sub is outside the package's repository, whose top is ., from the module root, as where either is in a repository nested in the other's, and the package's registry is at the top of the package's repository, where no reader of the corpus root reads it. The run writes nothing.\nPass hypercase.Root a corpus root in the package's repository."
	before := s.snapshot()
	s.fails(s.update("layout-nested"), refusal)
	s.unchanged(before)
	s.write("testdata/hypercase/go/_top/registry.json", fmt.Appendf(nil, `{"version": %d, "corpusRoot": "sub", "testFiles": ["[^._]*_test.go"]}`+"\n", registry.Version), "a registry of the package, as another hypercase may have written it")
	s.fails(s.normal("layout-nested"), refusal)
	s.remove("sub/.git", "sub is a repository no more")
	s.passes(s.update("layout-nested"))
	s.passes(s.normal("layout-nested"))
}

// TestRunNestedRepository: a package may lie in a git repository nested in
// its corpus root's, as a submodule does. Its registry is at the top of its
// own repository, where no reader of the corpus root reads it, so the run
// refuses the package, in an update and a normal run, writes nothing, and
// says to pass a corpus root in the package's repository. A registry of
// the package at the top of the corpus root's repository, as another
// hypercase may have written it, has the package's test files on disk, and
// in no commit of that repository, which records only the nested
// repository's commit, so every reader refuses it, and the root package's
// normal run says what every reader says of it. With the package in the
// corpus root's repository, its update writes its registry, and a normal
// run passes.
func TestRunNestedRepository(t *testing.T) {
	s := newSandbox(t, "basic")
	s.write("sub/.git", []byte("gitdir: ../.git/modules/sub\n"), "a git repository at sub, nested in the fixture's, as a submodule is")
	s.write("sub/pkg/corpus_test.go", []byte(packageTestFile), "a package with tests, in sub")
	const nested = "testdata/hypercase/go/sub~pkg/registry.json"
	const refusal = "the module-root corpus is outside the package's repository, whose top is sub, from the module root, as where either is in a repository nested in the other's, and the package's registry is at the top of the package's repository, where no reader of the corpus root reads it. The run writes nothing.\nPass hypercase.Root a corpus root in the package's repository."
	before := s.snapshot()
	s.fails(s.run("sub/pkg", "pkg-b", true), refusal)
	s.unchanged(before)
	s.fails(s.run("sub/pkg", "pkg-b", false), refusal)
	s.write(nested, fmt.Appendf(nil, `{"version": %d, "corpusRoot": ".", "testFiles": ["[^._]*_test.go"]}`+"\n", registry.Version), "a registry of the package, as another hypercase may have written it")
	s.fails(s.normal("echo"), nested+" is a registry, and its package's directory, sub/pkg, is outside the tree it is read from, in the git repository sub nested in it, and no revision of the tree has that repository's files.\nDelete its harness directory, "+path.Dir(nested)+"/, and pass hypercase.Root, in its package, a corpus root in the package's repository.")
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
// package's registry is at the top of the package's repository, the
// nearest from the package's directory, so no directory of its path from
// there is another repository's. The run refuses each such package,
// naming the top of the package's repository, and writes nothing. A .git
// off the package's path, or above both, parts nothing, and the update
// writes the package's registry. The sandbox's top has its .git, above
// every other. The test checks each layout's refusal, or none, against
// the nearest .git of each.
func TestRunPackageRepository(t *testing.T) {
	// nearest is the nearest directory of gits, or the sandbox's top, from
	// dir upward.
	nearest := func(gits []string, dir string) string {
		for d := dir; d != "."; d = path.Dir(d) {
			if slices.Contains(gits, d) {
				return d
			}
		}
		return "."
	}
	rootNames := map[string]string{".": "the module-root corpus", "other": "the corpus root other", "x/other": "the corpus root x/other"}
	registrations := map[string]string{".": "pkg-b", "other": "pkg-b-other", "x/other": "layout-deep"}
	for _, tt := range []struct {
		root, pkg string
		gits      []string // the directories below the sandbox's top with a .git
		refused   bool     // whether the run refuses the package
	}{
		{".", "p", nil, false},
		{".", "p", []string{"p/x", "q"}, false},
		{".", "p", []string{"p"}, true},
		{".", "a/b/p", []string{"a/b"}, true},
		{".", "a/b/p", []string{"a", "a/b/p"}, true},
		{"other", ".", []string{"other"}, true},
		{"other", "p", nil, false},
		{"other", "p", []string{"p"}, true},
		{"other", "a/p", []string{"a"}, true},
		{"other", "p", []string{"other"}, true},
		{"other", "p", []string{"other", "p"}, true},
		{"other", "other/p", []string{"other"}, false},
		{"other", "other/p", []string{"other", "other/p"}, true},
		{"x/other", "p", []string{"x"}, true},
		{"x/other", "x/p", []string{"x"}, false},
		{"x/other", "x/p", []string{"x/other"}, true},
		{"x/other", "x/p", []string{"x/p"}, true},
	} {
		gits := strings.Join(tt.gits, ",")
		if gits == "" {
			gits = "none"
		}
		name := fmt.Sprintf("%s from %s with .git in %s", tt.pkg, tt.root, gits)
		t.Run(name, func(t *testing.T) {
			top := nearest(tt.gits, tt.pkg)
			if parted := top != nearest(tt.gits, tt.root); parted != tt.refused {
				t.Fatalf("the nearest .git of %s and of %s differ: %v, but the case wants the package refused: %v", tt.pkg, tt.root, parted, tt.refused)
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
			if !tt.refused {
				s.passes(r)
				return
			}
			s.fails(r, rootNames[tt.root]+" is outside the package's repository, whose top is "+top+", from the module root, as where either is in a repository nested in the other's, and the package's registry is at the top of the package's repository, where no reader of the corpus root reads it. The run writes nothing.\nPass hypercase.Root a corpus root in the package's repository.")
			s.unchanged(before)
		})
	}
}

// TestRunUpdateDir: a package's registry records the update that writes
// it: its command, and the directory to run it in, from the top of the
// package's repository, which is the module root where the module root is
// in the repository, and else the top. Here the package x/p and its corpus
// root x/other lie in a repository whose top is x, nested in the module,
// as a submodule with no go.mod of its own is, so the module root is above
// the top, and the registry records the top, where go test ./... runs
// every package of the module in the repository.
func TestRunUpdateDir(t *testing.T) {
	s := newSandbox(t, "basic")
	s.write("x/.git", []byte("gitdir: ../.git/modules/x\n"), "a git repository at x, nested in the fixture's, as a submodule is")
	s.write("x/other/testdata/script/twice.txtar", s.read("testdata/script/twice.txtar"), "an archive under the corpus root x/other")
	s.write("x/p/corpus_test.go", []byte(packageTestFile), "a package with tests, in x")
	s.passes(s.run("x/p", "layout-deep", true))
	g, err := registry.Parse(s.read("x/testdata/hypercase/go/p/registry.json"))
	if err != nil {
		t.Fatal(err)
	}
	if want := (registry.Update{Dir: introot.TopDir(), Command: fixtureUpdate + "=1 go test ./..."}); g.Update != want {
		t.Errorf("the registry records the update %+v, want %+v", g.Update, want)
	}
}

// TestRunUpdateDirNoRepository: where the module root is in no
// repository, as above the top of the package's repository where no
// directory has a .git, the registry records the top, as where the module
// root is in another repository. Here the package x/p and its corpus root
// x/other lie in a repository whose top is x, and no directory from the
// module root upward has a .git.
func TestRunUpdateDirNoRepository(t *testing.T) {
	s := newSandbox(t, "basic")
	s.remove(".git", "the module root is in no repository")
	s.write("x/.git/HEAD", []byte("ref: refs/heads/main\n"), "a git repository at x, in the module")
	s.write("x/other/testdata/script/twice.txtar", s.read("testdata/script/twice.txtar"), "an archive under the corpus root x/other")
	s.write("x/p/corpus_test.go", []byte(packageTestFile), "a package with tests, in x")
	s.passes(s.run("x/p", "layout-deep", true))
	g, err := registry.Parse(s.read("x/testdata/hypercase/go/p/registry.json"))
	if err != nil {
		t.Fatal(err)
	}
	if want := (registry.Update{Dir: introot.TopDir(), Command: fixtureUpdate + "=1 go test ./..."}); g.Update != want {
		t.Errorf("the registry records the update %+v, want %+v", g.Update, want)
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
	const why = "its package's path, link, goes through the symbolic link link, and a revision's tree has no files under a link, so only a reader of the files on disk would find the package's test files"
	const refusal = "every reader would refuse the package's registry: " + why + ". The run writes nothing.\nRun the package's tests by its real path."
	s.fails(s.runEnv("link", "pkg-b", []string{pwd, fixtureUpdate + "=1"}), refusal)
	if s.exists("testdata/hypercase/go/link/registry.json") {
		t.Error("the refused update wrote the registry named by the link's path")
	}
	s.fails(s.runEnv("link", "pkg-b", []string{pwd}), refusal)
	s.passes(s.run("real", "pkg-b", true))
	if !s.exists("testdata/hypercase/go/real/registry.json") {
		t.Error("the update by the package's real path wrote no registry")
	}
	s.passes(s.run("real", "pkg-b", false))
	s.write("testdata/hypercase/go/link/registry.json", fmt.Appendf(nil, `{"version": %d, "corpusRoot": ".", "testFiles": ["[^._]*_test.go"]}`+"\n", registry.Version), "a registry named by the link's path")
	s.fails(s.run("real", "pkg-b", false), "testdata/hypercase/go/link/registry.json is a registry, and "+why+".\nDelete its harness directory, testdata/hypercase/go/link/, and run its package's tests by the package's real path.")
}

// TestRunLinkedCorpusRoot: a corpus root reached through a symbolic link,
// as hypercase.Root("other") reaches one where other is a link, would have
// the package's registry name the link's path, which every reader refuses:
// a revision's tree has no files under a link, so only a reader of the
// files on disk would find the corpus root's inputs. So the run refuses
// the package, in an update and a normal run, writes nothing, and says to
// pass the corpus root's real path. A registry that names the link's path,
// as another hypercase may have written it, fails the root package's
// normal run, which says what every reader says of it.
func TestRunLinkedCorpusRoot(t *testing.T) {
	s := newSandbox(t, "basic")
	s.write("real/testdata/script/twice.txtar", s.read("testdata/script/twice.txtar"), "an archive under the directory real")
	if err := os.Symlink("real", s.path("other")); err != nil {
		t.Skipf("making a symbolic link failed: %v", err)
	}
	s.note("other is a symbolic link to real")
	s.write("p/corpus_test.go", []byte(packageTestFile), "a package with tests")
	const why = "its corpus root's path, other, goes through the symbolic link other, and a revision's tree has no files under a link, so only a reader of the files on disk would find the corpus root's inputs"
	const refusal = "every reader would refuse the package's registry: " + why + ". The run writes nothing.\nPass hypercase.Root the corpus root's real path, a directory of the package's repository."
	s.fails(s.run("p", "pkg-b-other", true), refusal)
	if s.exists("testdata/hypercase/go/p/registry.json") {
		t.Error("the refused update wrote the registry that names the link's path")
	}
	s.fails(s.run("p", "pkg-b-other", false), refusal)
	s.write("testdata/hypercase/go/p/registry.json", fmt.Appendf(nil, `{"version": %d, "corpusRoot": "other", "testFiles": ["[^._]*_test.go"]}`+"\n", registry.Version), "a registry that names the link's path, as another hypercase may have written it")
	s.fails(s.normal("echo"), "testdata/hypercase/go/p/registry.json is a registry, and "+why+".\nDelete its harness directory, testdata/hypercase/go/p/, and pass hypercase.Root, in its package, the corpus root's real path, a directory of the package's repository.")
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
	const refusal = "every reader would refuse the package's registry: its test file patterns, [^._]*_test.go, match no regular file, or link to one, in its package's directory, so no test compares it with what the package registers. The run writes nothing.\nRun hypercase.Test from a test file those patterns cover."
	before := s.snapshot()
	s.fails(s.run("p", "pkg-b", true), refusal)
	s.unchanged(before)
	s.fails(s.run("p", "pkg-b", false), refusal)
	s.write("p/corpus_test.go", []byte(packageTestFile), "the package's test file")
	s.passes(s.run("p", "pkg-b", true))
	if !s.exists("testdata/hypercase/go/p/registry.json") {
		t.Error("the update wrote no registry for the package with a test file")
	}
	s.passes(s.run("p", "pkg-b", false))
}

// TestRunNoCorpusRoot: a run that can't find its corpus root's directory
// fails, saying where it looked, and writes nothing, in an update and a
// normal run. Once the directory is there, a normal run fails on the
// package's registry, which records another corpus root, and says to run
// the update, which writes the package's registry. Then a normal run
// passes.
func TestRunNoCorpusRoot(t *testing.T) {
	s := newSandbox(t, "basic")
	const gone = "the run can't find the corpus root gone, which the package passes to hypercase.Root: it looked for the directory gone, from the module root, and none is there, so it writes nothing.\nMake the directory, or pass hypercase.Root the corpus root's path from the module root."
	before := s.snapshot()
	s.fails(s.update("layout-gone"), gone)
	s.unchanged(before)
	s.fails(s.normal("layout-gone"), gone)
	s.write("gone/testdata/script/twice.txtar", s.read("testdata/script/twice.txtar"), "the corpus root gone, new, with an archive")
	s.fails(s.normal("layout-gone"), "testdata/hypercase/go/_top/registry.json differs from what the package registers (-committed +registered):", `-   "corpusRoot": ".",`, `+   "corpusRoot": "gone",`, "Run FIXTURE_UPDATE_GOLDEN=1 go test ./... to write it")
	s.passes(s.update("layout-gone"))
	s.namesRoot("testdata/hypercase/go/_top/registry.json", "gone")
	s.passes(s.normal("layout-gone"))
}
