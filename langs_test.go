package hypercase_test

import (
	"fmt"
	"path"
	"testing"

	"github.com/sdboyer/hypercase/archive"
	"github.com/sdboyer/hypercase/internal/lang"
	"github.com/sdboyer/hypercase/internal/registry"
	introot "github.com/sdboyer/hypercase/internal/root"
)

// The registries of two languages' hypercases under one corpus root. Each
// language's readers take every language's registries, from the
// repository's testdata/hypercase/: a registry's directory there names its
// language, its file's name its package, and the registry its corpus root
// and the patterns of its package's test files. The fixture langs is a
// module, the top of its repository, whose root package runs echo over
// testdata/script/, and whose archive has the sections of the other
// language's shout too. Each test gives the module the other language's
// package, as otherHarness writes it.

// otherLang is the language of the other port's hypercase, whose
// registries the readers of a Go run take beside Go's.
const otherLang = "rust"

// otherTestFiles are the test file patterns the other port's run records,
// and otherTestFile, a file of its harness that the first matches.
var otherTestFiles = []string{"tests/[^.]*.rs", "tests/[^.]*/main.rs"}

const otherTestFile = "tests/corpus.rs"

// otherUpdate is the command of the other port's update, which its
// registries record.
const otherUpdate = fixtureUpdate + "=1 cargo test --workspace"

// langsArchive is the fixture's one input.
const langsArchive = "testdata/script/twice.txtar"

// pkgOf returns the package in dir, a slash path from the module root,
// which is the top of the repository and the corpus root.
func (s *sandbox) pkgOf(dir string) introot.RepoDir {
	s.t.Helper()
	pkg, err := introot.ParsePackage(dir)
	if err != nil {
		s.t.Fatal(err)
	}
	return pkg
}

// registryOf returns the path, from the module root, of the registry of
// the language l of the package in dir.
func (s *sandbox) registryOf(l, dir string) string {
	s.t.Helper()
	return registry.PathOf(l, s.pkgOf(dir))
}

// harnessRegistry returns the root package's registry, as the update
// wrote it, with the test file patterns given, and its root-package check
// registered or not: the update of a run of shout, over the module-root
// corpus, writes it so for a package of any directory.
func (s *sandbox) harnessRegistry(testFiles []string, root bool) *registry.Registry {
	s.t.Helper()
	g, err := registry.Parse(s.read(s.registryOf(lang.Go, ".")))
	if err != nil {
		s.t.Fatal(err)
	}
	g.TestFiles, g.RootPackage = testFiles, root
	g.Update.Command = otherUpdate
	g.Suites[0].Name, g.Suites[0].Description = rawShout.Name, rawShout.Description
	return g
}

// otherHarness gives dir the other language's harness of shout, its test
// file and its registry, with its root-package check registered or not.
func (s *sandbox) otherHarness(dir string, root bool) {
	s.t.Helper()
	s.write(path.Join(dir, otherTestFile), []byte("// The other language's harness.\n"), "the test file of the other language's harness")
	s.write(s.registryOf(otherLang, dir), s.harnessRegistry(otherTestFiles, root).Marshal(), "the registry the other language's update writes for its harness")
}

// TestLangsTestFiles: a registry records its harness's test files as
// patterns, and a reader takes it while one of them matches a regular file
// in its harness's directory, whatever its language. A test file added
// matches a pattern already, so it asks for no update. A registry none of
// whose patterns matches is stale, of either language: the root-package
// check refuses it, and says to delete it.
func TestLangsTestFiles(t *testing.T) {
	t.Parallel()
	s := newSandbox(t, "langs")
	s.passes(s.update("raw-pkg-a"))
	s.otherHarness("r", true)
	s.passes(s.normal("raw-pkg-a"))
	s.write("more_test.go", []byte(packageTestFile), "a second test file of the root package")
	s.write("r/tests/more/main.rs", []byte("// A second test of the other language's harness.\n"), "a second test file of the other language's harness")
	s.passes(s.normal("raw-pkg-a"))
	s.remove("r/"+otherTestFile, "remove the first test file of the other language's harness")
	s.passes(s.normal("raw-pkg-a"))
	s.remove("r/tests/more/main.rs", "remove the second")
	s.write("r/tests/.more.rs", []byte("// No test of the harness.\n"), "a file that no pattern of the harness's registry matches")
	const otherStale = "testdata/hypercase/rust/r.json is a registry, and its test file patterns, tests/[^.]*.rs and tests/[^.]*/main.rs, match no regular file, or link to one, in its package's directory, so no test compares it with what the package registers.\nDelete it, or restore its package's tests."
	s.fails(s.normal("raw-pkg-a"), otherStale)
	s.write("b/corpus_test.go", []byte(packageTestFile), "a package b of the root package's language")
	s.passes(s.run("b", "raw-pkg-b", true))
	s.remove("b/corpus_test.go", "remove b's tests, and leave its registry")
	s.fails(s.normal("raw-pkg-a"), otherStale, untestedRefusal("testdata/hypercase/go/b.json"))
	s.done()
}

// TestLangsLinkedTestFiles: a test file may be a symbolic link, which
// each toolchain compiles where it resolves to a regular file, and a
// pattern matches it by the link's name, whatever its language. With the
// root package's test file a link, and then the other language's
// harness's too, neither registry is stale.
func TestLangsLinkedTestFiles(t *testing.T) {
	t.Parallel()
	s := newSandbox(t, "langs")
	s.passes(s.update("raw-pkg-a"))
	s.otherHarness("r", true)
	s.link("corpus_test.go", "")
	s.passes(s.normal("raw-pkg-a"))
	s.link("r/"+otherTestFile, "")
	s.passes(s.normal("raw-pkg-a"))
	s.done()
}

// TestLangsNames: a reader takes the registries in the repository's
// testdata/hypercase/ only, each the registry of the package its file's
// name gives. A copy of the root package's registry, as c's, is c's
// registry, whose suites the root package's owns too, so the registries
// disagree. A registry anywhere else is none a reader takes: one in c's own
// testdata/, and the other language's registry in n's
// testdata/hypercase/, the registries of a repository whose top is n.
func TestLangsNames(t *testing.T) {
	t.Parallel()
	s := newSandbox(t, "langs")
	s.passes(s.update("raw-pkg-a"))
	s.otherHarness("r", true)
	s.passes(s.normal("raw-pkg-a"))
	root := s.read(s.registryOf(lang.Go, "."))
	s.write("c/corpus_test.go", []byte(packageTestFile), "tests in c")
	s.write("testdata/hypercase/go/c.json", root, "a copy of the root package's registry, as c's")
	s.fails(s.normal("raw-pkg-a"), "the registries of the module-root corpus disagree: the test echo/go is owned by . and ./c, each as a suite.")
	s.remove("testdata/hypercase/go/c.json", "remove the copy")
	s.write("c/testdata/hypercase.json", root, "the copy, in c's own testdata/")
	s.write("n/r/"+otherTestFile, []byte("// The nested repository's package.\n"), "the test file of the other language's package r of a repository whose top is n")
	s.write("n/testdata/hypercase/rust/r.json", s.read(s.registryOf(otherLang, "r")), "its registry, under n")
	s.passes(s.normal("raw-pkg-a"))
	s.done()
}

// TestLangsAnyLanguage: a registry's language is a name the readers don't
// interpret. They take a registry of a language neither port writes, py
// here, as any other, and its test owns its sections. With the registry
// gone, its sections are no registry's.
func TestLangsAnyLanguage(t *testing.T) {
	t.Parallel()
	s := newSandbox(t, "langs")
	s.passes(s.update("raw-pkg-a"))
	s.otherHarness("r", true)
	shout := archive.NewTestID(rawShout.Name, "py")
	s.edit(langsArchive, "the sections of py's shout", func(a *archive.Archive) {
		set(archive.InputID{}.Out(shout, "inputs").String(), "values.txt\n  in/shout/out/values.txt\n")(a)
		set(archive.InputID{}.Out(shout, archive.OutcomeFile).String(), "passed\n")(a)
		set(archive.InputID{}.Out(shout, "values.txt").String(), "A1 SIX\n")(a)
		*a = *a.Place()
	})
	s.write("p/test_shout.py", []byte("# The py harness.\n"), "the test file of a py harness")
	s.write(s.registryOf("py", "p"), s.harnessRegistry([]string{"test_*.py"}, true).Marshal(), "the registry py's update writes for it, its root package's")
	s.passes(s.normal("raw-pkg-a"))
	s.remove(s.registryOf("py", "p"), "remove py's registry")
	s.fails(s.normal("raw-pkg-a"), "testdata/script/twice.txtar: no registry claims out/shout/py/inputs, out/shout/py/outcome and out/shout/py/values.txt: no py test named shout runs over the corpus script.")
	s.done()
}

// TestLangsOneDirectory: a directory may have a harness of each language,
// whose registries are files in their languages' directories. A package
// in r, beside the other language's harness, writes its registry, and
// its runs pass. A registry of the other language that the run can't read
// fails the normal run, which names it, and the update of the other
// language's package that writes it, where it can tell that package, and
// the update logs it and writes the package's registry still.
func TestLangsOneDirectory(t *testing.T) {
	t.Parallel()
	s := newSandbox(t, "langs")
	s.passes(s.update("raw-pkg-a"))
	s.otherHarness("r", true)
	s.write("r/corpus_test.go", []byte(packageTestFile), "tests of the root package's language in r, beside the other language's harness")
	s.passes(s.run("r", "raw-pkg-b", true))
	if !s.exists(s.registryOf(lang.Go, "r")) {
		s.t.Fatal("the update in r wrote no registry")
	}
	s.passes(s.run("r", "raw-pkg-b", false))
	s.write(s.registryOf(otherLang, "r"), fmt.Appendf(nil, "{\n  \"format\": %d\n}\n", registry.Format+1), "a registry of the other language's harness in r, from a later hypercase")
	s.fails(s.run("r", "raw-pkg-b", false), fmt.Sprintf("testdata/hypercase/rust/r.json can't be read: it holds format %d, and this hypercase reads format %d.\nRun the update of the rust package in r to write it.", registry.Format+1, registry.Format))
	s.write(s.registryOf(otherLang, "r"), []byte("{}\n"), "a damaged registry of the other language's harness in r")
	s.fails(s.run("r", "raw-pkg-b", false), "testdata/hypercase/rust/r.json can't be read: it is not a registry: it holds no format version, so the run can't tell what corpus root it names, or the update that writes it.\nFix the file, or delete it.")
	s.remove(s.registryOf(lang.Go, "r"), "remove r's registry")
	s.contains(s.run("r", "raw-pkg-b", true), updateRefusal("  testdata/hypercase/rust/r.json: it is not a registry: it holds no format version"))
	if !s.exists(s.registryOf(lang.Go, "r")) {
		s.t.Fatal("the update in r wrote no registry")
	}
	s.done()
}

// TestLangsRootCheckRequired: a corpus root has a root package in each
// language whose tests run over it, so that each language's runs check
// the corpus root as a whole. A language with registries over the corpus
// root and no root package fails the normal run of every package, of any
// language: with the other language's harness r registering no
// root-package check, the root package's run and b's fail, naming the
// other language. With r's check registered, they pass. A root package of
// the other language is none of this one's: with the root package of this
// language gone, b's normal run fails, naming this one.
func TestLangsRootCheckRequired(t *testing.T) {
	t.Parallel()
	s := newSandbox(t, "langs")
	s.passes(s.update("raw-pkg-a"))
	s.otherHarness("r", false)
	s.write("b/corpus_test.go", []byte(packageTestFile), "a package b of the root package's language")
	s.passes(s.run("b", "raw-pkg-b", true))
	other := uncheckedRefusal("the module-root corpus", otherLang)
	s.fails(s.normal("raw-pkg-a"), other)
	s.fails(s.run("b", "raw-pkg-b", false), other)
	s.otherHarness("r", true)
	s.passes(s.normal("raw-pkg-a"))
	s.passes(s.run("b", "raw-pkg-b", false))
	s.remove("corpus_test.go", "remove the root package's tests")
	s.remove(s.registryOf(lang.Go, "."), "and its registry")
	s.fails(s.run("b", "raw-pkg-b", false), uncheckedRefusal("the module-root corpus", lang.Go))
	s.done()
}

// TestLangsRootPackages: a corpus root has one root package in each
// language, so the root-package check of each runs once. A root package of
// the other language beside this one's is no second, and a second of the
// other language is refused, by the language whose registries register it.
// Each language's sections are its own tests': with the other language's
// harness gone, its sections are no registry's.
func TestLangsRootPackages(t *testing.T) {
	t.Parallel()
	s := newSandbox(t, "langs")
	s.passes(s.update("raw-pkg-a"))
	s.otherHarness("r", true)
	s.passes(s.normal("raw-pkg-a"))
	q := s.harnessRegistry(otherTestFiles, true)
	q.Suites = nil
	s.write("q/"+otherTestFile, []byte("// The other language's harness.\n"), "the test file of a second harness of the other language")
	s.write(s.registryOf(otherLang, "q"), q.Marshal(), "its registry, with no suite")
	s.fails(s.normal("raw-pkg-a"), "./q and ./r, each in a rust registry, register the root-package check for the module-root corpus. It runs once per corpus root in each language.\nRegister it in one package of the language.")
	s.remove(s.registryOf(otherLang, "q"), "remove the second")
	s.remove(s.registryOf(otherLang, "r"), "remove the first")
	s.fails(s.normal("raw-pkg-a"), "testdata/script/twice.txtar: no registry claims out/shout/rust/inputs, out/shout/rust/outcome and out/shout/rust/values.txt: no rust test named shout runs over the corpus script.")
	s.done()
}

// TestLangsApart: where each language's harness lies is free. In the
// fixture langs-apart, the Go harness is in go/, a module of its own, and
// the other language's in rust/, and each passes the directory above it,
// the fixture's root, as its corpus root. Go's update writes its
// registry, named by its package's path from the fixture's top, go, which
// records the update that writes it, run in go, the module's root. Until
// the other language's registry is there too, its sections are no
// registry's. With it, named rust, a normal run takes both, and passes.
// Where the two disagree, the fix names each registry's own update: Go's,
// in go, and the other language's, in rust.
func TestLangsApart(t *testing.T) {
	t.Parallel()
	s := newSandbox(t, "langs-apart")
	reg := s.registryOf(lang.Go, "go")
	s.remove(reg, "Go's registry, which its update writes")
	s.passes(s.run("go", "apart-go", true))
	if !s.exists(reg) {
		t.Fatalf("the update in go/ wrote no registry at %s", reg)
	}
	s.fails(s.run("go", "apart-go", false), "testdata/script/twice.txtar: no registry claims out/shout/rust/inputs, out/shout/rust/outcome and out/shout/rust/values.txt: no rust test named shout runs over the corpus script.")
	g, err := registry.Parse(s.read(reg))
	if err != nil {
		t.Fatal(err)
	}
	if want := (registry.Update{Dir: s.repoDir("go"), Command: fixtureUpdate + "=1 go test ./..."}); g.Update != want {
		t.Errorf("Go's registry records the update %+v, want %+v", g.Update, want)
	}
	g.TestFiles = otherTestFiles
	g.Update = registry.Update{Dir: s.repoDir("rust"), Command: otherUpdate}
	g.Suites[0].Name, g.Suites[0].Description = rawShout.Name, rawShout.Description
	s.write(s.registryOf(otherLang, "rust"), g.Marshal(), "the registry the other language's update writes for its harness in rust/")
	s.passes(s.run("go", "apart-go", false))
	script := registry.TypeName{Spelling: "script::Script", Path: "script::Script"}
	g.Types = []registry.Type{{Dir: "script", Description: "Scripts.", Type: script, Perturbations: []registry.Perturbation{}}}
	g.Suites[0].Consumes = script
	s.write(s.registryOf(otherLang, "rust"), g.Marshal(), "the other language's registry, whose suite consumes the corpus type of script, where Go's suite reads its raw input views")
	s.fails(s.run("go", "apart-go", false), "If the code does one of these already, a registry is stale. Each registry's update rewrites it: run "+fixtureUpdate+"=1 go test ./... in go and "+otherUpdate+" in rust.")
	s.done()
}
