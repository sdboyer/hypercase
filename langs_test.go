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

// The types of the fixture langs-types, as the other language's registries
// name them, by the path Go's registries give each: its name, which every
// language gives it alike, and its path in full, which is the other
// language's own. The other language makes parse's product by value, where
// Go makes it by pointer, spells rows's product, a slice, its own way, and
// spells the type arguments of pair's, a generic type, its own way.
var otherTypes = map[string]registry.TypeName{
	"github.com/sdboyer/hypercase_test.Script":           {Name: "Script", Path: "hypercase_selftest::fixtures::Script"},
	"*github.com/sdboyer/hypercase_test.Parsed":          {Name: "Parsed", Path: "hypercase_selftest::fixtures::converters::Parsed"},
	"[]*github.com/sdboyer/hypercase_test.Row":           {Name: "Vec<Row>", Path: "alloc::vec::Vec<hypercase_selftest::fixtures::converters::Row>"},
	"github.com/sdboyer/hypercase_test.Pair[int,string]": {Name: "Pair<i64, String>", Path: "hypercase_selftest::fixtures::converters::Pair<i64, alloc::string::String>"},
	"io/fs.FS": {Name: registry.RawInput, Path: "hypercase::archive::fs::View"},
	"github.com/sdboyer/hypercase_test.Scripts": {Name: "Scripts", Path: "hypercase_selftest::fixtures::Scripts"},
	"*github.com/sdboyer/hypercase_test.Graph":  {Name: "Graph", Path: "hypercase_selftest::fixtures::converters::Graph"},
	"github.com/sdboyer/hypercase_test.Grid":    {Name: "Grid", Path: "hypercase_selftest::fixtures::converters::Grid"},
}

// otherType is the type of the path p, a path of Go's, as the other
// language's registries name it.
func (s *sandbox) otherType(p string) registry.TypeName {
	s.t.Helper()
	n, ok := otherTypes[p]
	if !ok {
		s.t.Fatalf("the other language names no type of Go's path %s", p)
	}
	return n
}

// typesHarness gives dir the other language's harness of the tests the
// root package registers, its test file and its registry, which the other
// language's update writes: the root package's, made the other language's,
// as harnessRegistry makes it, with each type named as otherTypes names
// it, and edited by edit, which why says, where edit isn't nil.
func (s *sandbox) typesHarness(dir, why string, edit func(g *registry.Registry)) {
	s.t.Helper()
	g, err := registry.Parse(s.read("testdata/hypercase.json"))
	if err != nil {
		s.t.Fatal(err)
	}
	if g.Harness, err = introot.ParsePkg(dir); err != nil {
		s.t.Fatal(err)
	}
	g.Lang, g.TestFiles, g.RootPackage = otherLang, otherTestFiles, false
	for _, n := range g.TypeNames() {
		s.otherType(n.Path)
	}
	for i := range g.Types {
		g.Types[i].Type = s.otherType(g.Types[i].Type.Path)
	}
	for i := range g.Suites {
		g.Suites[i].Consumes = s.otherType(g.Suites[i].Consumes.Path)
	}
	for i := range g.Converters {
		g.Converters[i].Input = s.otherType(g.Converters[i].Input.Path)
		g.Converters[i].Product = s.otherType(g.Converters[i].Product.Path)
	}
	if edit != nil {
		edit(g)
	} else {
		why = "the registry the other language's update writes for its harness"
		s.write(path.Join(dir, otherTestFile), []byte("// The other language's harness.\n"), "the test file of the other language's harness")
	}
	s.write(path.Join(dir, "testdata", registry.Name), g.Marshal(), why)
}

// TestLangsTypes: registries of every language name a type by its own
// name, through any pointer, and by its path in full beside it, which is
// its language's own. The fixture langs-types registers a corpus type,
// Script, the converter parse over it, to *Parsed, and the suite format
// over *Parsed, and the other language's harness registers them too, as
// its update would: by its own paths, and Parsed by value. The readers of
// each language take both, and the corpus root's registries agree on each
// type. Across languages, a reader refuses a corpus directory whose types'
// names differ, or whose type has different descriptions, or is the raw
// input view in one language and a corpus type in the other; and a suite
// or a converter of one name whose types' names differ. Each refusal
// names each language's path in full.
func TestLangsTypes(t *testing.T) {
	t.Parallel()
	s := newSandbox(t, "langs-types")
	s.passes(s.update("langs-types"))
	s.typesHarness("r", "", nil)
	s.passes(s.normal("langs-types"))
	const fix = "If the code names it alike already, a registry is stale: run FIXTURE_UPDATE_GOLDEN=1 go test ./..., which rewrites the registry of every package with tests."
	for _, tt := range []struct {
		why  string
		edit func(g *registry.Registry)
		want []string
	}{
		{"names script's type Scripts", func(g *registry.Registry) {
			g.Types[0].Type = s.otherType("github.com/sdboyer/hypercase_test.Scripts")
		}, []string{"the corpus directory script has corpus types of different names in different languages:\n  ., in a go registry: Script (github.com/sdboyer/hypercase_test.Script)\n  ./r, in a rust registry: Scripts (hypercase_selftest::fixtures::Scripts)\nAn archive's directory gives its type, which every language names alike.\nName the type alike in every language: a registry names a type by its own name, without its package's path and through any pointer. " + fix}},
		{"describes script's type otherwise", func(g *registry.Registry) {
			g.Types[0].Description = "Scripts, in the other language."
		}, []string{"the corpus type Script, of testdata/script/, has different descriptions in different languages:\n  ., in a go registry, as github.com/sdboyer/hypercase_test.Script: \"Trees of instructions, under in/<tree>/, that the fixtures' tests follow.\"\n  ./r, in a rust registry, as hypercase_selftest::fixtures::Script: \"Scripts, in the other language.\"\nEvery language reads the same archives, so the type has one description.\nDescribe the type alike in every language. If the code describes it alike already, a registry is stale: run FIXTURE_UPDATE_GOLDEN=1 go test ./..., which rewrites the registry of every package with tests."}},
		{"runs a suite over script's raw input view, and declares no corpus type", func(g *registry.Registry) {
			g.Types, g.Converters = nil, nil
			g.Suites = []registry.Suite{{Name: "count", Description: "Counts the script's files.", Consumes: s.otherType("io/fs.FS"), Corpora: []string{"script"}, Paths: []registry.Path{{Corpus: "script", Converters: []string{}}}, Probe: new(false), Outputs: []registry.Output{}}}
		}, []string{"the corpus directory script has two different corpus types:\n  ., in a go registry: Script (github.com/sdboyer/hypercase_test.Script): \"Trees of instructions, under in/<tree>/, that the fixtures' tests follow.\"\n  ./r, in a rust registry: the raw input view, fs.FS, which a suite's Corpus names\nAn archive's directory gives its type."}},
		{"gives format the input Graph", func(g *registry.Registry) {
			g.Suites[0].Consumes = s.otherType("*github.com/sdboyer/hypercase_test.Graph")
		}, []string{"the suite format's input has different names in different languages:\n  ., in a go registry: Parsed (*github.com/sdboyer/hypercase_test.Parsed)\n  ./r, in a rust registry: Graph (hypercase_selftest::fixtures::converters::Graph)\nA test of one name is one test, which each language runs, so its input has one name."}},
		{"gives parse the input Grid and the product Graph", func(g *registry.Registry) {
			g.Converters[0].Input = s.otherType("github.com/sdboyer/hypercase_test.Grid")
			g.Converters[0].Product = s.otherType("*github.com/sdboyer/hypercase_test.Graph")
		}, []string{
			"the converter parse's input has different names in different languages:\n  ., in a go registry: Script (github.com/sdboyer/hypercase_test.Script)\n  ./r, in a rust registry: Grid (hypercase_selftest::fixtures::converters::Grid)\nA test of one name is one test, which each language runs, so its input has one name.",
			"the converter parse's product has different names in different languages:\n  ., in a go registry: Parsed (*github.com/sdboyer/hypercase_test.Parsed)\n  ./r, in a rust registry: Graph (hypercase_selftest::fixtures::converters::Graph)\nA test of one name is one test, which each language runs, so its product has one name.",
		}},
	} {
		s.typesHarness("r", "the other language's registry, which "+tt.why, tt.edit)
		s.fails(s.normal("langs-types"), tt.want...)
	}
	s.done()
}

// TestLangsTypeUnnamed: a type with no name of its own, such as a slice, is
// named by its language's spelling of it, with what qualifies each type
// in it left out: rows makes []*Row in Go, and Vec<Row> in the other
// language. For a converter both languages run, the names differ, and a
// reader refuses them, as for any type whose names differ.
func TestLangsTypeUnnamed(t *testing.T) {
	t.Parallel()
	s := newSandbox(t, "langs-types")
	s.passes(s.update("langs-types-rows"))
	s.typesHarness("r", "", nil)
	s.fails(s.normal("langs-types-rows"), "the converter rows's product has different names in different languages:\n  ., in a go registry: []*Row ([]*github.com/sdboyer/hypercase_test.Row)\n  ./r, in a rust registry: Vec<Row> (alloc::vec::Vec<hypercase_selftest::fixtures::converters::Row>)\nA test of one name is one test, which each language runs, so its product has one name.\nName the type alike in every language: a registry names a type by its own name, without its package's path and through any pointer. A type with no name of its own, such as a slice, is named by its language's spelling of it: declare a named type in each language. A generic type is named with its type arguments, which each language spells its own way: declare a type that isn't generic in each language.")
	s.done()
}

// TestLangsTypeGeneric: a generic type is named with its type arguments,
// which each language spells its own way: pair makes Pair[int,string] in
// Go, and Pair<i64, String> in the other language. For a converter both
// languages run, the names differ, and a reader refuses them, as for any
// type whose names differ, and says to declare a type that isn't generic.
func TestLangsTypeGeneric(t *testing.T) {
	t.Parallel()
	s := newSandbox(t, "langs-types")
	s.passes(s.update("langs-types-pair"))
	s.typesHarness("r", "", nil)
	s.fails(s.normal("langs-types-pair"), "the converter pair's product has different names in different languages:\n  ., in a go registry: Pair[int,string] (github.com/sdboyer/hypercase_test.Pair[int,string])\n  ./r, in a rust registry: Pair<i64, String> (hypercase_selftest::fixtures::converters::Pair<i64, alloc::string::String>)\nA test of one name is one test, which each language runs, so its product has one name.\nName the type alike in every language: a registry names a type by its own name, without its package's path and through any pointer. A generic type is named with its type arguments, which each language spells its own way: declare a type that isn't generic in each language. If the code names it alike already, a registry is stale: run FIXTURE_UPDATE_GOLDEN=1 go test ./..., which rewrites the registry of every package with tests.")
	s.done()
}
