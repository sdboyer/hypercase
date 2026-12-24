package hypercase_test

import (
	"path"
	"testing"

	"github.com/sdboyer/hypercase/archive"
	"github.com/sdboyer/hypercase/internal/lang"
	"github.com/sdboyer/hypercase/internal/registry"
	introot "github.com/sdboyer/hypercase/internal/root"
)

// The registries of two languages' hypercases under one corpus root. Each
// language's readers take every language's registries, by what the
// registries record: where each sits, and the patterns of its harness's
// test files. The fixture langs is a module whose root package runs echo
// over testdata/script/, and whose archive has the sections of the other
// language's shout too. Each test gives the module the other language's
// harness, as otherHarness writes it.

// otherLang is the language of the other port's hypercase, whose
// registries the readers of a Go run take beside Go's.
const otherLang = "rust"

// otherTestFiles are the test file patterns the other port's run records,
// and otherTestFile, a file of its harness that the first matches.
var otherTestFiles = []string{"tests/[^.]*.rs", "tests/[^.]*/main.rs"}

const otherTestFile = "tests/corpus.rs"

// langsArchive is the fixture's one input.
const langsArchive = "testdata/script/twice.txtar"

// harnessRegistry returns the root package's registry, as the update
// wrote it, made the registry of the harness in dir of the language l,
// with the test file patterns given, and its root-package check
// registered or not: the update of that language's run of shout, over the
// module-root corpus, writes it so.
func (s *sandbox) harnessRegistry(dir, l string, testFiles []string, root bool) *registry.Registry {
	s.t.Helper()
	g, err := registry.Parse(s.read("testdata/hypercase.json"))
	if err != nil {
		s.t.Fatal(err)
	}
	if g.Harness, err = introot.ParsePkg(dir); err != nil {
		s.t.Fatal(err)
	}
	g.Lang, g.TestFiles, g.RootPackage = l, testFiles, root
	g.Suites[0].Name, g.Suites[0].Description = rawShout.Name, rawShout.Description
	return g
}

// otherHarness gives dir the other language's harness of shout, its test
// file and its registry, with its root-package check registered or not.
func (s *sandbox) otherHarness(dir string, root bool) {
	s.t.Helper()
	s.write(path.Join(dir, otherTestFile), []byte("// The other language's harness.\n"), "the test file of the other language's harness")
	s.write(path.Join(dir, "testdata", registry.Name), s.harnessRegistry(dir, otherLang, otherTestFiles, root).Marshal(), "the registry the other language's update writes for its harness")
}

// TestLangsTestFiles: a registry records its harness's test files as
// patterns, and a reader takes it while one of them matches a regular file
// in its package's directory, whatever its language. A test file added
// matches a pattern already, so it asks for no update. A registry none of
// whose patterns matches is stale, of either language: the root-package
// check refuses it, and says to delete it.
func TestLangsTestFiles(t *testing.T) {
	t.Parallel()
	s := newSandbox(t, "langs")
	s.passes(s.update("raw-pkg-a"))
	s.otherHarness("r", false)
	s.passes(s.normal("raw-pkg-a"))
	s.write("more_test.go", []byte(packageTestFile), "a second test file of the root package")
	s.write("r/tests/more/main.rs", []byte("// A second test of the other language's harness.\n"), "a second test file of the other language's harness")
	s.passes(s.normal("raw-pkg-a"))
	s.remove("r/"+otherTestFile, "remove the first test file of the other language's harness")
	s.passes(s.normal("raw-pkg-a"))
	s.remove("r/tests/more/main.rs", "remove the second")
	s.write("r/tests/.more.rs", []byte("// No test of the harness.\n"), "a file that no pattern of the harness's registry matches")
	const otherStale = "r/testdata/hypercase.json is a registry, and its test file patterns, tests/[^.]*.rs and tests/[^.]*/main.rs, match no regular file in its package's directory, so no test compares it with what the package registers.\nDelete it, or restore the package's tests."
	s.fails(s.normal("raw-pkg-a"), otherStale)
	s.write("b/corpus_test.go", []byte(packageTestFile), "a package b of the root package's language")
	s.passes(s.run("b", "raw-pkg-b", true))
	s.remove("b/corpus_test.go", "remove b's tests, and leave its registry")
	s.fails(s.normal("raw-pkg-a"), otherStale, untestedRefusal("b/testdata/hypercase.json"))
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
	s.otherHarness("r", false)
	s.link("corpus_test.go", "")
	s.passes(s.normal("raw-pkg-a"))
	s.link("r/"+otherTestFile, "")
	s.passes(s.normal("raw-pkg-a"))
	s.done()
}

// TestLangsLeftOut: a reader takes a registry only where it sits at the
// harness it records. A copy of the root package's registry, in c, and
// the other language's registry of a project nested at n, which records
// its harness from n, each sit elsewhere, so the root-package check leaves
// them out, though each would be a second root package of its language.
// With its harness made c's, the copy is one, which the check refuses.
func TestLangsLeftOut(t *testing.T) {
	t.Parallel()
	s := newSandbox(t, "langs")
	s.passes(s.update("raw-pkg-a"))
	s.otherHarness("r", true)
	s.passes(s.normal("raw-pkg-a"))
	root := s.read("testdata/hypercase.json")
	s.write("c/corpus_test.go", []byte(packageTestFile), "tests in c")
	s.write("c/testdata/hypercase.json", root, "a copy of the root package's registry")
	s.write("n/r/"+otherTestFile, []byte("// The nested project's harness.\n"), "the test file of the other language's harness r of a project nested at n")
	s.write("n/r/testdata/hypercase.json", s.read("r/testdata/hypercase.json"), "its registry, which records its harness from n")
	s.passes(s.normal("raw-pkg-a"))
	c := s.harnessRegistry("c", lang.Go, []string{introot.TestFiles}, true)
	c.Suites = nil
	s.write("c/testdata/hypercase.json", c.Marshal(), "the copy, made c's own, with no suite")
	s.fails(s.normal("raw-pkg-a"), ". and ./c, each in a go registry, register the root-package check for the module-root corpus. It runs once per corpus root in each language.\nRegister it in one package of the language.")
	s.done()
}

// TestLangsWalk: the readers' walk knows no language. It goes into every
// directory but those named testdata and those whose names start with .,
// so it takes a registry in a directory a language's toolchain skips:
// _x/target/r, which go test ./... skips for _x, and cargo for target. It
// takes a registry of a language neither port writes, py here, as any
// other, and its test owns its sections. One in a directory the walk
// skips is none a reader takes, so its sections are no registry's.
func TestLangsWalk(t *testing.T) {
	t.Parallel()
	s := newSandbox(t, "langs")
	s.passes(s.update("raw-pkg-a"))
	s.otherHarness("_x/target/r", false)
	s.passes(s.normal("raw-pkg-a"))
	shout := archive.NewTestID(rawShout.Name, "py")
	s.edit(langsArchive, "the sections of py's shout", func(a *archive.Archive) {
		set(archive.InputID{}.Out(shout, "inputs").String(), "values.txt\n  in/shout/out/values.txt\n")(a)
		set(archive.InputID{}.Out(shout, archive.OutcomeFile).String(), "passed\n")(a)
		set(archive.InputID{}.Out(shout, "values.txt").String(), "A1 SIX\n")(a)
		*a = *a.Place()
	})
	s.write("p/test_shout.py", []byte("# The py harness.\n"), "the test file of a py harness")
	s.write("p/testdata/hypercase.json", s.harnessRegistry("p", "py", []string{"test_*.py"}, false).Marshal(), "the registry py's update writes for it")
	s.passes(s.normal("raw-pkg-a"))
	s.remove("p/testdata/hypercase.json", "move py's harness to .p, which the walk skips")
	s.write(".p/test_shout.py", []byte("# The py harness.\n"), "its test file")
	s.write(".p/testdata/hypercase.json", s.harnessRegistry(".p", "py", []string{"test_*.py"}, false).Marshal(), "its registry")
	s.fails(s.normal("raw-pkg-a"), "testdata/script/twice.txtar: no registry claims out/shout/py/inputs, out/shout/py/outcome and out/shout/py/values.txt: no py test named shout runs over the corpus script.")
	s.done()
}

// TestLangsWriteRefused: a directory has one language's registry. A run
// whose package's directory has the registry of another language's
// hypercase refuses it, saying whose it is, and writes nothing, update or
// not. A registry whose head the run can't read may be another language's
// too, so the run refuses it the same way, and says to delete it if it is
// the package's own, damaged.
func TestLangsWriteRefused(t *testing.T) {
	t.Parallel()
	s := newSandbox(t, "langs")
	s.passes(s.update("raw-pkg-a"))
	s.otherHarness("r", false)
	s.write("r/corpus_test.go", []byte(packageTestFile), "tests of the root package's language in r, beside the other language's harness")
	const refusal = "r/testdata/hypercase.json is a rust registry, and a directory has one language's registry, so the run writes nothing.\nMove the package, or the rust harness, to a directory of its own."
	before := s.snapshot()
	s.fails(s.run("r", "raw-pkg-b", true), refusal)
	s.unchanged(before)
	s.fails(s.run("r", "raw-pkg-b", false), refusal)
	s.write("r/testdata/hypercase.json", []byte("{}\n"), "a damaged registry in r, which names no corpus root")
	const damaged = "r/testdata/hypercase.json can't be read: it is not a registry: it names no corpus root. The run can't tell which language's hypercase wrote it, so it writes nothing.\nIf it is the package's own registry, damaged, delete it, then run FIXTURE_UPDATE_GOLDEN=1 go test ./... to write it again."
	before = s.snapshot()
	s.fails(s.run("r", "raw-pkg-b", true), damaged)
	s.unchanged(before)
	s.fails(s.run("r", "raw-pkg-b", false), damaged)
	s.done()
}

// TestLangsRootCheckRequired: a run of a language over a corpus root needs
// a root package of its own language there, so that each language's runs
// check the corpus root as a whole. A root package of the other language
// is none of this one's: with the root package of this language gone,
// b's normal run fails, though the other language's harness registers
// the root-package check.
func TestLangsRootCheckRequired(t *testing.T) {
	t.Parallel()
	s := newSandbox(t, "langs")
	s.passes(s.update("raw-pkg-a"))
	s.otherHarness("r", true)
	s.write("b/corpus_test.go", []byte(packageTestFile), "a package b of the root package's language")
	s.passes(s.run("b", "raw-pkg-b", true))
	s.passes(s.run("b", "raw-pkg-b", false))
	s.remove("corpus_test.go", "remove the root package's tests")
	s.remove("testdata/hypercase.json", "and its registry")
	s.fails(s.run("b", "raw-pkg-b", false), "no go registry records a root-package check for the module-root corpus, so no run of this language reports what no test there owns. A corpus root has a root package in each language whose tests run over it.\nRegister hypercase.RootPackage() in one package over it, then run FIXTURE_UPDATE_GOLDEN=1 go test ./... to record it in the package's registry.")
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
	q := s.harnessRegistry("q", otherLang, otherTestFiles, true)
	q.Suites = nil
	s.write("q/"+otherTestFile, []byte("// The other language's harness.\n"), "the test file of a second harness of the other language")
	s.write("q/testdata/hypercase.json", q.Marshal(), "its registry, with no suite")
	s.fails(s.normal("raw-pkg-a"), "./q and ./r, each in a rust registry, register the root-package check for the module-root corpus. It runs once per corpus root in each language.\nRegister it in one package of the language.")
	s.remove("q/testdata/hypercase.json", "remove the second")
	s.remove("r/testdata/hypercase.json", "remove the first")
	s.fails(s.normal("raw-pkg-a"), "testdata/script/twice.txtar: no registry claims out/shout/rust/inputs, out/shout/rust/outcome and out/shout/rust/values.txt: no rust test named shout runs over the corpus script.")
	s.done()
}
