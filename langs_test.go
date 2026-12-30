package hypercase_test

import (
	"fmt"
	"maps"
	"os"
	"path"
	"slices"
	"strings"
	"testing"

	"github.com/sdboyer/hypercase/archive"
	"github.com/sdboyer/hypercase/internal/gittest"
	"github.com/sdboyer/hypercase/internal/lang"
	"github.com/sdboyer/hypercase/internal/registry"
	"github.com/sdboyer/hypercase/internal/report"
	introot "github.com/sdboyer/hypercase/internal/root"
)

// The registries of two languages' hypercases under one corpus root. Each
// language's readers take every language's registries, from the
// repository's testdata/hypercase/: a registry is the registry.json of a
// harness directory there, testdata/hypercase/<language>/<package>/, whose
// path names its language and its package, and the registry its corpus
// root and the patterns of its package's test files. The fixture langs is
// a module, the top of its repository, whose root package runs echo over
// testdata/script/. Each test gives the module the other language's
// package, its registry and the files of its case of shout, as
// otherHarness writes them.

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

// otherFiles are the files of the other language's case of shout on the
// fixture's input, as its update writes them, by their paths below the
// archive's directory in its harness directory.
var otherFiles = map[string]string{
	"out/shout/inputs":     "values.txt\n  in/shout/out/values.txt\n",
	"out/shout/outcome":    "passed\n",
	"out/shout/values.txt": "A1 SIX\n",
}

// otherHarness gives dir the other language's harness of shout, its test
// file, its registry, with its root-package check registered or not, and
// the files of its case.
func (s *sandbox) otherHarness(dir string, root bool) {
	s.t.Helper()
	s.write(path.Join(dir, otherTestFile), []byte("// The other language's harness.\n"), "the test file of the other language's harness")
	s.write(s.registryOf(otherLang, dir), s.harnessRegistry(otherTestFiles, root).Marshal(), "the registry the other language's update writes for its harness")
	for _, p := range slices.Sorted(maps.Keys(otherFiles)) {
		s.write(path.Join(registry.DirOf(otherLang, s.pkgOf(dir)), "script", "twice", p), []byte(otherFiles[p]), "a file of the other language's case")
	}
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
	const otherStale = "testdata/hypercase/rust/r/registry.json is a registry, and its test file patterns, tests/[^.]*.rs and tests/[^.]*/main.rs, match no regular file, or link to one, in its package's directory, so no test compares it with what the package registers.\nDelete its harness directory, testdata/hypercase/rust/r/, or restore its package's tests."
	s.fails(s.normal("raw-pkg-a"), otherStale)
	s.write("b/corpus_test.go", []byte(packageTestFile), "a package b of the root package's language")
	s.passes(s.run("b", "raw-pkg-b", true))
	s.remove("b/corpus_test.go", "remove b's tests, and leave its registry")
	s.fails(s.normal("raw-pkg-a"), otherStale, untestedRefusal("testdata/hypercase/go/b/registry.json"))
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
// testdata/hypercase/ only, each the registry of the package its harness
// directory's name gives. A copy of the root package's registry, as c's, is c's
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
	s.write("testdata/hypercase/go/c/registry.json", root, "a copy of the root package's registry, as c's")
	s.fails(s.normal("raw-pkg-a"), "the registries of the module-root corpus disagree: the test echo/go is owned by . and ./c, each as a suite.")
	s.removeAll("testdata/hypercase/go/c", "remove the copy, and its harness directory")
	s.write("c/testdata/hypercase.json", root, "the copy, in c's own testdata/")
	s.write("n/r/"+otherTestFile, []byte("// The nested repository's package.\n"), "the test file of the other language's package r of a repository whose top is n")
	s.write("n/testdata/hypercase/rust/r/registry.json", s.read(s.registryOf(otherLang, "r")), "its registry, under n")
	s.passes(s.normal("raw-pkg-a"))
	s.done()
}

// TestLangsAnyLanguage: a registry's language is a name the readers don't
// interpret. They take a registry of a language neither port writes, py
// here, as any other, beside the files of its test's case in its harness
// directory. With the registry gone, the run refuses the harness
// directory, which no registry names.
func TestLangsAnyLanguage(t *testing.T) {
	t.Parallel()
	s := newSandbox(t, "langs")
	s.passes(s.update("raw-pkg-a"))
	s.otherHarness("r", true)
	s.write("p/test_shout.py", []byte("# The py harness.\n"), "the test file of a py harness")
	s.write(s.registryOf("py", "p"), s.harnessRegistry([]string{"test_*.py"}, true).Marshal(), "the registry py's update writes for it, its root package's")
	for _, p := range slices.Sorted(maps.Keys(otherFiles)) {
		s.write(path.Join(registry.DirOf("py", s.pkgOf("p")), "script", "twice", p), []byte(otherFiles[p]), "a file of py's case")
	}
	s.passes(s.normal("raw-pkg-a"))
	s.remove(s.registryOf("py", "p"), "remove py's registry")
	s.fails(s.normal("raw-pkg-a"), "testdata/hypercase/py/p can't be read: it has no registry.json, the package's registry, so the run can't tell what corpus root it names, or the update that writes it.\nDelete it, or run the update that writes its registry.json.")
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
	s.fails(s.run("r", "raw-pkg-b", false), fmt.Sprintf("testdata/hypercase/rust/r/registry.json can't be read: it holds format %d, and this hypercase reads format %d.\nRun the update of the rust package in r to write it.", registry.Format+1, registry.Format))
	s.write(s.registryOf(otherLang, "r"), []byte("{}\n"), "a damaged registry of the other language's harness in r")
	s.fails(s.run("r", "raw-pkg-b", false), "testdata/hypercase/rust/r/registry.json can't be read: it is not a registry: it holds no format version, so the run can't tell what corpus root it names, or the update that writes it.\nFix the file, or delete its harness directory, testdata/hypercase/rust/r/.")
	s.remove(s.registryOf(lang.Go, "r"), "remove r's registry")
	s.contains(s.run("r", "raw-pkg-b", true), updateRefusal("  testdata/hypercase/rust/r/registry.json: it is not a registry: it holds no format version"))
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
	s.removeAll(harnessDir("."), "and its harness directory, with its registry")
	s.fails(s.run("b", "raw-pkg-b", false), uncheckedRefusal("the module-root corpus", lang.Go))
	s.done()
}

// TestLangsRootPackages: a corpus root has one root package in each
// language, so the root-package check of each runs once. A root package of
// the other language beside this one's is no second, and a second of the
// other language is refused, by the language whose registries register it.
// Each language's files are in its own harness directories: with the
// other language's registry gone, the run refuses its harness directory,
// which has the files of its case, and names no corpus root.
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
	s.removeAll(registry.DirOf(otherLang, s.pkgOf("q")), "remove the second, and its harness directory")
	s.remove(s.registryOf(otherLang, "r"), "remove the first's registry")
	s.fails(s.normal("raw-pkg-a"), "testdata/hypercase/rust/r can't be read: it has no registry.json, the package's registry, so the run can't tell what corpus root it names, or the update that writes it.\nDelete it, or run the update that writes its registry.json.")
	s.done()
}

// TestLangsApart: where each language's harness lies is free. In the
// fixture langs-apart, the Go harness is in go/, a module of its own, and
// the other language's in rust/, and each passes the directory above it,
// the fixture's root, as its corpus root. Go's update writes its
// registry, named by its package's path from the fixture's top, go, which
// records the update that writes it, run in go, the module's root. Until
// the other language's registry is there too, the run refuses its harness
// directory, which has the files of its case. With it, named rust, a
// normal run takes both, and passes.
// Where the two disagree, the fix names each registry's own update: Go's,
// in go, and the other language's, in rust. A suite of one name in both,
// over raw input views, runs over the same corpora in each: where the other
// language's harness runs echo too, over the raw input views of script and
// more, and Go's over script's alone, the normal run fails, naming each
// language's corpora.
func TestLangsApart(t *testing.T) {
	t.Parallel()
	s := newSandbox(t, "langs-apart")
	reg := s.registryOf(lang.Go, "go")
	s.remove(reg, "Go's registry, which its update writes")
	s.passes(s.run("go", "apart-go", true))
	if !s.exists(reg) {
		t.Fatalf("the update in go/ wrote no registry at %s", reg)
	}
	s.fails(s.run("go", "apart-go", false), "../testdata/hypercase/rust/rust can't be read: it has no registry.json, the package's registry, so the run can't tell what corpus root it names, or the update that writes it.\nDelete it, or run the update that writes its registry.json.")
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
	o, err := registry.Parse(s.read(reg))
	if err != nil {
		t.Fatal(err)
	}
	o.TestFiles = otherTestFiles
	o.Update = registry.Update{Dir: s.repoDir("rust"), Command: otherUpdate}
	shout, echo := o.Suites[0], o.Suites[0]
	shout.Name, shout.Description = rawShout.Name, rawShout.Description
	echo.Corpora = []string{"more", "script"}
	echo.Paths = append([]registry.Path{{Corpus: "more", Converters: []string{}}}, echo.Paths...)
	o.Suites = []registry.Suite{echo, shout}
	s.write(s.registryOf(otherLang, "rust"), o.Marshal(), "the other language's registry, whose harness runs echo too, over the raw input views of script and more, where Go's runs over script's alone")
	s.fails(s.run("go", "apart-go", false), "the suite echo runs over the raw input views of different corpora in different languages:\n  ./go in go: testdata/script/\n  ./rust in rust: testdata/more/ and testdata/script/\n")
	s.done()
}

// inLang returns the name of the language l's copy of a section, m, that
// the root package's update writes, and whether m is one: a section of a
// test of the root package's language, or of a variant its perturbation
// makes, in l.
func inLang(m archive.Member, l string) (string, bool) {
	in := m.Input()
	made := in.Kind() == archive.Perturbation && in.Lang() == lang.Go
	if made {
		in = archive.PerturbationID(in.Name(), l)
	}
	switch test := archive.NewTestID(m.Test().Name(), l); {
	case m.Top() == archive.Out && m.Test().Lang() == lang.Go:
		return in.Out(test, m.Path()).String(), true
	case m.Top() == archive.Via && m.Test().Lang() == lang.Go:
		return in.Via(test, m.Path()).String(), true
	case made && m.Top() == archive.In:
		return in.In(m.Path()).String(), true
	case made:
		return in.Section(m.Top()).String(), true
	}
	return "", false
}

// mirror gives dir the other language's harness, its test file and its
// registry, which registers what the root package does, and gives each
// archive of the corpus in corpus, a slash path from the module root, the
// other language's files in that harness directory: a copy, in the other
// language, of each file the root package's update wrote.
func (s *sandbox) mirror(dir, corpus string) {
	s.t.Helper()
	s.mirrorAs(otherLang, "the other language", dir, corpus)
}

// mirrorAs is mirror in the language l, which who names in the steps: it
// gives dir l's harness, whose test files and update are the other
// language's, and each archive of the corpus in corpus a copy, in l, of
// each file the root package's update wrote.
func (s *sandbox) mirrorAs(l, who, dir, corpus string) {
	s.t.Helper()
	g, err := registry.Parse(s.read(s.registryOf(lang.Go, ".")))
	if err != nil {
		s.t.Fatal(err)
	}
	g.TestFiles, g.Update.Command = otherTestFiles, otherUpdate
	s.write(path.Join(dir, otherTestFile), []byte("// The other language's harness.\n"), "the test file of "+who+"'s harness")
	s.write(s.registryOf(l, dir), g.Marshal(), "the registry "+who+"'s update writes for its harness")
	entries, err := os.ReadDir(s.path(corpus))
	if err != nil {
		s.t.Fatal(err)
	}
	for _, e := range entries {
		s.edit(path.Join(corpus, e.Name()), who+"'s sections, a copy of the root package's language's", func(a *archive.Archive) {
			for _, sec := range a.Sections {
				m, err := archive.ParseMember(sec.Name)
				if err != nil {
					s.t.Fatal(err)
				}
				if name, ok := inLang(m, l); ok {
					a.Sections = append(a.Sections, archive.Section{Name: name, Data: sec.Data})
				}
			}
			*a = *a.Place()
		})
	}
}

// TestLangsCompared: a test of one name in two languages is one test, so each
// of its cases commits the same files in both, as the root-package check of
// each language compares them. With the other language's harness registering
// what the root package does, and each archive committing the other language's
// sections as a copy of this one's, a normal run passes. The other language's
// echo described otherwise is refused. A file of the other language's case of a
// base, or of a hand-written variant, that differs from this one's fails the
// normal run, which names both cases, each file, and each language's update; an
// update passes, since the other language's update writes its files. A case a
// gap marks, in either language, isn't compared. A perturbation of one name in
// two languages is one perturbation: a file of the other language's case on the
// variant its upper makes that differs from this one's on the variant this
// language's upper makes fails the normal run, which offers no line of a
// differences section, since none marks the cases on a perturbation's
// variants, until a gap marks it. A file that one language's case commits and
// the other's doesn't fails the normal run. So does a variant of the other
// language's upper whose in/ tree differs from this one's, and a variant this
// language's looped makes that the other language's looped declines, until a
// gap marks the other language's variant. A
// variant a gap marks isn't compared, nor are the cases on it, but where it is
// the same as the variants no gap marks, the gap is closed, and the normal run
// fails; another marked variant closes no gap, so two languages may mark the
// same variant. A variant a language's update hasn't written isn't compared:
// the run of the language whose variant it is fails on it, and names its
// update. A gap that marks a variant the archive doesn't record, none of whose
// in/, delete and declined sections it commits, marks nothing, as the run
// judges it: where the variant's cases' sections stay, the run fails on the
// variant, which isn't written, and the root-package check compares it, as it
// compares a variant no gap marks.
func TestLangsCompared(t *testing.T) {
	t.Parallel()
	s := newSandbox(t, "perturbations")
	const twice = "testdata/script/twice.txtar"
	s.edit(twice, "a hand-written variant, doubled", insert("variant/doubled/about", "A1 is twice B1, which is doubled.\n", "variant/doubled/in/"))
	s.edit(twice, "doubled's value", set("variant/doubled/in/do/out/values.txt", "a1 twelve\n"))
	s.passes(s.update("perturbations"))
	s.mirror("r", "testdata/script")
	s.passes(s.normal("perturbations"))

	reg := s.registryOf(otherLang, "r")
	g, err := registry.Parse(s.read(reg))
	if err != nil {
		t.Fatal(err)
	}
	described := *g
	described.Suites = slices.Clone(g.Suites)
	described.Suites[0].Description = "Does what the input's do/ tree says, in the other language."
	s.write(reg, described.Marshal(), "the other language's echo, described otherwise")
	s.fails(s.normal("perturbations"), "the registries of the module-root corpus disagree: the test echo is declared otherwise in different languages, in description:")
	s.write(reg, g.Marshal(), "the other language's echo, described alike")

	s.edit(twice, "the other language's echo prints other values", func(a *archive.Archive) {
		set("out/echo/rust/values.txt", "a1 seven\n")(a)
		set("variant/doubled/out/echo/rust/values.txt", "a1 thirteen\n")(a)
	})
	updates := "go's is " + fixtureUpdate + "=1 go test ./... at the repository's top, and rust's is " + otherUpdate + " at the repository's top."
	s.fails(s.normal("perturbations"),
		"testdata/script/twice.txtar: script/twice#echo/go and script/twice#echo/rust commit different files.\nout/echo/go/values.txt and out/echo/rust/values.txt differ (-go +rust):\n- a1 six\n+ a1 seven\nA test of one name is one test, which each language runs, so each of its cases commits the same files in every language. Fix the code of the language whose files are wrong, then run that language's update: "+updates,
		"testdata/script/twice.txtar: script/twice/variant/doubled#echo/go and script/twice/variant/doubled#echo/rust commit different files.\nvariant/doubled/out/echo/go/values.txt and variant/doubled/out/echo/rust/values.txt differ (-go +rust):\n- a1 twelve\n+ a1 thirteen\n")
	s.passes(s.update("perturbations"))
	s.edit(twice, "gaps mark the other language's case of the base, and this one's of doubled, which errs now, and whose files go", func(a *archive.Archive) {
		insert("gaps", "echo/rust The other language's echo prints a1 six. Waits on sheets#9.\n", "out/")(a)
		insert("variant/doubled/gaps", "echo/go echo errs on no input. Waits on sheets#9.\n", "variant/doubled/in/")(a)
		set("variant/doubled/in/do/error", "A1: doubled\n")(a)
		drop("variant/doubled/out/echo/go/")(a)
	})
	s.passes(s.update("perturbations"))
	s.passes(s.normal("perturbations"))
	s.edit(twice, "the other language's upper's variant prints another value", set("perturbation/upper/rust/out/echo/rust/values.txt", "A1 SEVEN\n"))
	r := s.normal("perturbations")
	s.fails(r,
		"testdata/script/twice.txtar: script/twice/perturbation/upper/go#echo/go and script/twice/perturbation/upper/rust#echo/rust commit different files.\nperturbation/upper/go/out/echo/go/values.txt and perturbation/upper/rust/out/echo/rust/values.txt differ (-go +rust):\n- A1 SIX\n+ A1 SEVEN\nA test of one name is one test, which each language runs, so each of its cases commits the same files in every language. Fix the code of the language whose files are wrong, then run that language's update: "+updates)
	// The message offers no line: none accepts a difference between the
	// cases on perturbations' variants. Today's behavior, which
	// sdboyer/hypercase#305 tracks.
	s.lacks(r, "differ by design")
	s.edit(twice, "a gap marks the other language's case of its upper's variant", set("gaps", "echo/rust The other language's echo prints a1 six. Waits on sheets#9.\nperturbation/upper/rust echo/rust The other language's echo prints A1 SIX. Waits on sheets#9.\n"))
	s.passes(s.normal("perturbations"))
	s.edit(twice, "the gaps of the base are gone, the other language's upper's variant prints A1 SIX again, and the other language's case of the base commits no values.txt", func(a *archive.Archive) {
		drop("gaps")(a)
		set("perturbation/upper/rust/out/echo/rust/values.txt", "A1 SIX\n")(a)
		drop("out/echo/rust/values.txt")(a)
	})
	s.fails(s.normal("perturbations"),
		"testdata/script/twice.txtar: script/twice#echo/go and script/twice#echo/rust commit different files.\nout/echo/go/values.txt is committed, and out/echo/rust/values.txt isn't.\nA test of one name is one test")
	s.edit(twice, "the other language's case of the base commits values.txt again", func(a *archive.Archive) {
		set("out/echo/rust/values.txt", "a1 six\n")(a)
		*a = *a.Place()
	})
	s.passes(s.normal("perturbations"))

	variants := "A perturbation of one name is one perturbation, which each language runs, so it makes the same variant of each input in every language, or declines it alike. Fix the code of the language whose variant is wrong, then run that language's update: " + updates
	s.edit(twice, "the other language's upper makes another do/out/values.txt", set("perturbation/upper/rust/in/do/out/values.txt", "A1 SEVEN\n"))
	s.fails(s.normal("perturbations"),
		"testdata/script/twice.txtar: script/twice/perturbation/upper/go and script/twice/perturbation/upper/rust are different variants.\nperturbation/upper/go/in/do/out/values.txt and perturbation/upper/rust/in/do/out/values.txt differ (-go +rust):\n- A1 SIX\n+ A1 SEVEN\n"+variants)
	s.edit(twice, "the other language's upper makes this one's do/out/values.txt again", set("perturbation/upper/rust/in/do/out/values.txt", "A1 SIX\n"))
	s.passes(s.normal("perturbations"))
	s.edit(twice, "the other language's upper makes another do/out/values.txt, its echo prints it, and a gap marks its variant", func(a *archive.Archive) {
		set("perturbation/upper/rust/in/do/out/values.txt", "A1 SEVEN\n")(a)
		set("perturbation/upper/rust/out/echo/rust/values.txt", "A1 SEVEN\n")(a)
		insert("gaps", "perturbation/upper/rust * The other language's upper makes A1 SEVEN. Waits on sheets#12.\n", "out/")(a)
	})
	s.passes(s.normal("perturbations"))
	s.edit(twice, "the other language's upper makes this one's do/out/values.txt again, and the gap stays", set("perturbation/upper/rust/in/do/out/values.txt", "A1 SIX\n"))
	r = s.normal("perturbations")
	s.fails(r, "testdata/script/twice.txtar: gaps, line 1, marks script/twice/perturbation/upper/rust, which is the same variant as script/twice/perturbation/upper/go: the gap is closed.\nRemove the line.")
	s.lacks(r, "commit different files")
	s.edit(twice, "a gap marks this language's upper variant too, which is the same as the other's", set("gaps", "perturbation/upper/go * This language's upper makes A1 SIX, as the other's does. Waits on sheets#12.\nperturbation/upper/rust * The other language's upper makes A1 SEVEN. Waits on sheets#12.\n"))
	s.passes(s.normal("perturbations"))
	s.edit(twice, "the gap is gone, and the other language's echo prints A1 SIX again", func(a *archive.Archive) {
		drop("gaps")(a)
		set("perturbation/upper/rust/out/echo/rust/values.txt", "A1 SIX\n")(a)
	})
	s.passes(s.normal("perturbations"))
	made := s.merged(twice)
	s.edit(twice, "the other language's update hasn't written its looped variant", drop("perturbation/looped/rust/"))
	r = s.normal("perturbations")
	s.passes(r)
	s.lacks(r, "different variants")
	s.edit(twice, "the other language's looped declines the base", func(a *archive.Archive) {
		set("perturbation/looped/rust/declined", "the base's do/ tree already errs\n")(a)
		*a = *a.Place()
	})
	s.fails(s.normal("perturbations"),
		"testdata/script/twice.txtar: script/twice/perturbation/looped/go and script/twice/perturbation/looped/rust are different variants.\nperturbation/looped/rust/declined is committed, and perturbation/looped/go/declined isn't.\nperturbation/looped/go/in/do/error is committed, and perturbation/looped/rust/in/do/error isn't.\n")
	s.edit(twice, "a gap marks the other language's looped variant", insert("gaps", "perturbation/looped/rust * The other language's looped declines the base. Waits on sheets#11.\n", "out/"))
	r = s.normal("perturbations")
	s.passes(r)
	s.lacks(r, "different variants")
	s.restoreMerged(twice, made, "the other language's looped makes this one's variant again")
	s.passes(s.normal("perturbations"))
	s.edit(twice, "this language's update hasn't written its looped variant", drop("perturbation/looped/go/"))
	r = s.normal("perturbations")
	s.fails(r, "script/twice/perturbation/looped/go: Adds do/error and resolve/error, so echo and resolve err as on a cycle.\nlooped's variant of the base isn't written: its owner's harness directory has none of its inputs.\nRun "+fixtureUpdate+"=1 go test ./... to write them")
	s.lacks(r, "different variants")
	s.restoreMerged(twice, made, "this language's looped variant, written again")
	s.passes(s.normal("perturbations"))
	s.edit(twice, "a gap marks this language's looped variant, whose in/ tree goes, and the sections of its cases stay", func(a *archive.Archive) {
		insert("gaps", "perturbation/looped/go * This language's looped adds do/error. Waits on sheets#11.\n", "out/")(a)
		drop("perturbation/looped/go/in/")(a)
	})
	r = s.normal("perturbations")
	s.fails(r,
		"testdata/script/twice.txtar: script/twice/perturbation/looped/go and script/twice/perturbation/looped/rust are different variants.\nperturbation/looped/rust/in/do/error is committed, and perturbation/looped/go/in/do/error isn't.\nperturbation/looped/rust/in/resolve/error is committed, and perturbation/looped/go/in/resolve/error isn't.\n",
		"script/twice/perturbation/looped/go: Adds do/error and resolve/error, so echo and resolve err as on a cycle.\nlooped's variant of the base isn't written: its owner's harness directory has none of its inputs.\n")
	s.restoreMerged(twice, made, "this language's looped variant, written again, and its gap gone")
	s.passes(s.normal("perturbations"))
	s.done()
}

// TestLangsComparedProducts: a file converter's product is a file of each
// of its cases, so the root-package check compares it as it compares the
// case's outputs. With the other language's harness registering what the
// root package does, and each archive committing the other language's
// sections as a copy of this one's, a normal run passes. A file of the
// product of the other language's import that differs from this one's
// fails it.
func TestLangsComparedProducts(t *testing.T) {
	t.Parallel()
	s := newSandbox(t, "chain")
	s.passes(s.update("chain"))
	s.mirror("r", "testdata/export")
	s.passes(s.normal("chain"))
	s.edit("testdata/export/prices.txtar", "the other language's import quotes B1 otherwise", set("via/import/rust/quote/B1", "=A1*3\n"))
	s.fails(s.normal("chain"), "testdata/export/prices.txtar: export/prices#import/go and export/prices#import/rust commit different files.\nvia/import/go/quote/B1 and via/import/rust/quote/B1 differ (-go +rust):\n- =A1*2\n+ =A1*3\nA test of one name is one test")
	s.done()
}

// TestLangsByDesign: a line of an input's differences section says that two
// languages' cases of one test differ by design, and cites the document that
// says why, so the root-package check accepts the files they commit although
// they differ. With the other language's harness registering what the root
// package does, and each archive committing the other language's sections as
// a copy of this one's, a normal run passes. Where the other language's
// cases of the base and of the hand-written variant doubled print other
// values, the normal run fails on each, and says how to mark a difference by
// design. The base's line accepts the base's difference, and only the base's;
// doubled's own line accepts doubled's. An update passes with the lines in
// place. A line accepts any difference between its two cases, so where the
// other language's case of the base prints yet another value, the normal run
// passes still. The base's line doesn't reach the cases on upper's
// variants: where the other language's prints another value, the normal run
// fails, and offers no line. Where the other language's case of the base
// prints this one's value again, the base's line is stale, and the normal
// run fails on it, while the view shows the cases agree; but where a gap
// marks one of the two cases the line names, the comparison leaves that case
// out, and the line fails nothing. A line that
// names a test no registry has over the corpus fails the normal run, as a
// gap's does, and a line with no document is a problem of the archive's
// form.
func TestLangsByDesign(t *testing.T) {
	t.Parallel()
	s := newSandbox(t, "perturbations")
	const twice = "testdata/script/twice.txtar"
	s.edit(twice, "a hand-written variant, doubled", insert("variant/doubled/about", "A1 is twice B1, which is doubled.\n", "variant/doubled/in/"))
	s.edit(twice, "doubled's value", set("variant/doubled/in/do/out/values.txt", "a1 twelve\n"))
	s.passes(s.update("perturbations"))
	s.mirror("r", "testdata/script")
	s.passes(s.normal("perturbations"))

	s.edit(twice, "the other language's echo spells the values of the base and of doubled out", func(a *archive.Archive) {
		set("out/echo/rust/values.txt", "a1 six (6)\n")(a)
		set("variant/doubled/out/echo/rust/values.txt", "a1 twelve (12)\n")(a)
	})
	updates := "go's is " + fixtureUpdate + "=1 go test ./... at the repository's top, and rust's is " + otherUpdate + " at the repository's top."
	s.fails(s.normal("perturbations"),
		"testdata/script/twice.txtar: script/twice#echo/go and script/twice#echo/rust commit different files.\nout/echo/go/values.txt and out/echo/rust/values.txt differ (-go +rust):\n- a1 six\n+ a1 six (6)\nA test of one name is one test, which each language runs, so each of its cases commits the same files in every language. Fix the code of the language whose files are wrong, then run that language's update: "+updates+" If the cases differ by design, say so in a line of differences instead: echo/go echo/rust <doc> <why>, with the document that says why.",
		"testdata/script/twice.txtar: script/twice/variant/doubled#echo/go and script/twice/variant/doubled#echo/rust commit different files.\n",
		"If the cases differ by design, say so in a line of variant/doubled/differences instead: echo/go echo/rust <doc> <why>, with the document that says why.")

	s.edit(twice, "a line says the base's cases differ by design", insert("differences", "echo/go echo/rust docs/echo.md The other language's echo spells each value out after its words.\n", "out/"))
	r := s.normal("perturbations")
	s.fails(r, "testdata/script/twice.txtar: script/twice/variant/doubled#echo/go and script/twice/variant/doubled#echo/rust commit different files.\n")
	s.lacks(r, "script/twice#echo/go and script/twice#echo/rust commit different files")
	s.edit(twice, "doubled's own line says its cases differ by design", insert("variant/doubled/differences", "echo/rust echo/go docs/echo.md The other language's echo spells each value out after its words.\n", "variant/doubled/in/"))
	s.passes(s.normal("perturbations"))
	s.passes(s.update("perturbations"))
	s.passes(s.normal("perturbations"))
	s.edit(twice, "the other language's echo spells the base's value out otherwise", set("out/echo/rust/values.txt", "a1 SIX (6)\n"))
	s.passes(s.normal("perturbations"))
	// The base's line doesn't reach the cases on its perturbations'
	// variants, and the message offers no line: today's behavior, which
	// sdboyer/hypercase#305 tracks.
	s.edit(twice, "the other language's echo spells upper's value out", set("perturbation/upper/rust/out/echo/rust/values.txt", "A1 SIX (6)\n"))
	r = s.normal("perturbations")
	s.fails(r, "testdata/script/twice.txtar: script/twice/perturbation/upper/go#echo/go and script/twice/perturbation/upper/rust#echo/rust commit different files.\n")
	s.lacks(r, "differ by design")
	s.edit(twice, "the other language's echo prints upper's value as this one's does", set("perturbation/upper/rust/out/echo/rust/values.txt", "A1 SIX\n"))
	s.passes(s.normal("perturbations"))

	s.edit(twice, "the other language's echo prints the base's value as this one's does", set("out/echo/rust/values.txt", "a1 six\n"))
	s.fails(s.normal("perturbations"), "testdata/script/twice.txtar: differences, line 1, says script/twice#echo/go and script/twice#echo/rust differ by design, and they commit the same files: the difference is gone.\nRemove the line.")
	// The view shows the cases agree, though the run fails on the line:
	// today's behavior, which sdboyer/hypercase#304 tracks.
	if got := s.viewed("echo"); !slices.Contains(got, "script/twice script/twice agrees") {
		t.Errorf("hypercase view's built-in cross-check echo has the inputs\n%s\nwant script/twice script/twice agrees among them", strings.Join(got, "\n"))
	}
	// A gap on one of the line's cases suspends the line, and nothing
	// says the archive holds both: today's behavior, which
	// sdboyer/hypercase#307 tracks.
	s.edit(twice, "a gap marks the other language's case of the base", insert("gaps", "echo/rust The other language's echo prints a1 six. Waits on sheets#9.\n", "differences"))
	s.passes(s.normal("perturbations"))
	s.edit(twice, "the gap is gone, and the other language's echo spells the base's value out again", func(a *archive.Archive) {
		drop("gaps")(a)
		set("out/echo/rust/values.txt", "a1 six (6)\n")(a)
	})
	s.passes(s.normal("perturbations"))

	s.edit(twice, "the base's line names zig's echo too", set("differences", "echo/go echo/rust docs/echo.md The other language's echo spells each value out after its words.\necho/go echo/zig docs/echo.md Zig's echo spells each value out too.\n"))
	s.fails(s.normal("perturbations"), "testdata/script/twice.txtar: differences, line 2, names echo/zig, and no zig registry has a test named echo over the corpus script.\nRegister the test, or remove the line.")
	s.edit(twice, "the base's line cites no document", set("differences", "echo/go echo/rust\n"))
	s.fails(s.normal("perturbations"), "testdata/script/twice.txtar has problems of form, so none of its cases run, and no update writes its files:\n          differences, line 1: the line names echo/go and echo/rust and cites no document: after the two cases, cite the document that says why they differ, a URL or a slash path from the top of the repository, then say why\n")
	s.done()
}

// TestLangsMarkedOfThree: where three languages run a test of one name, and
// list a perturbation of one name, a gap that marks one language's case, or
// its variant, leaves that side out, and the root-package check compares
// the other two. With the other language's harness and zig's each
// registering what the root package does, and each archive committing their
// sections as a copy of this one's, a normal run passes. Where a gap marks
// the other language's case of the base, and zig's echo prints another
// value, the normal run fails on this language's case and zig's, and the
// view shows the base's cases differ, the other language's left out. Where a
// gap marks the other language's variant of upper instead, and zig's upper
// makes another do/out/values.txt, the normal run fails on this language's
// variant and zig's, and the view shows the cases on the variants agree, the
// other language's left out by its variant's gap. Where no gap marks a case,
// and zig's echo spells the base's value out, the normal run fails on this
// language's case and zig's, until a line of the differences section says
// the other language's case and zig's differ by design: the other
// language's commits the same files as this one's, so the line accepts the
// difference between this one's and zig's. The view shows the base's cases
// differ still: today's behavior, which sdboyer/hypercase#304 tracks.
func TestLangsMarkedOfThree(t *testing.T) {
	t.Parallel()
	const zig = "zig"
	s := newSandbox(t, "perturbations")
	const twice = "testdata/script/twice.txtar"
	s.passes(s.update("perturbations"))
	s.mirror("r", "testdata/script")
	s.mirrorAs(zig, zig, "z", "testdata/script")
	s.passes(s.normal("perturbations"))
	const (
		base   = "script/twice script/twice script/twice"
		looped = "script/twice/perturbation/looped/go script/twice/perturbation/looped/rust script/twice/perturbation/looped/zig"
		upper  = "script/twice/perturbation/upper/go script/twice/perturbation/upper/rust script/twice/perturbation/upper/zig"
	)
	// want checks the inputs of twice, the archive the test changes.
	want := func(lines ...string) {
		t.Helper()
		got := slices.DeleteFunc(s.viewed("echo"), func(l string) bool { return !strings.HasPrefix(l, "script/twice") })
		if !slices.Equal(got, lines) {
			t.Errorf("hypercase view's built-in cross-check echo has the inputs of twice\n%s\nwant\n%s", strings.Join(got, "\n"), strings.Join(lines, "\n"))
		}
	}
	want(base+" agrees", looped+" agrees", upper+" agrees")

	updates := "go's is " + fixtureUpdate + "=1 go test ./... at the repository's top, and zig's is " + otherUpdate + " at the repository's top."
	s.edit(twice, "a gap marks the other language's case of the base, and zig's echo prints another value", func(a *archive.Archive) {
		insert("gaps", "echo/rust The other language's echo prints a1 six. Waits on sheets#9.\n", "out/")(a)
		set("out/echo/zig/values.txt", "a1 seven\n")(a)
	})
	s.fails(s.normal("perturbations"),
		"testdata/script/twice.txtar: script/twice#echo/go and script/twice#echo/zig commit different files.\nout/echo/go/values.txt and out/echo/zig/values.txt differ (-go +zig):\n- a1 six\n+ a1 seven\nA test of one name is one test, which each language runs, so each of its cases commits the same files in every language. Fix the code of the language whose files are wrong, then run that language's update: "+updates)
	want(base+" differs values.txt marked echo/rust", looped+" agrees", upper+" agrees")

	s.edit(twice, "zig's echo prints a1 six again, a gap marks the other language's variant of upper instead, and zig's upper makes another do/out/values.txt", func(a *archive.Archive) {
		set("out/echo/zig/values.txt", "a1 six\n")(a)
		set("gaps", "perturbation/upper/rust * The other language's upper makes A1 SIX. Waits on sheets#12.\n")(a)
		set("perturbation/upper/zig/in/do/out/values.txt", "A1 SEVEN\n")(a)
	})
	s.fails(s.normal("perturbations"),
		"testdata/script/twice.txtar: script/twice/perturbation/upper/go and script/twice/perturbation/upper/zig are different variants.\nperturbation/upper/go/in/do/out/values.txt and perturbation/upper/zig/in/do/out/values.txt differ (-go +zig):\n- A1 SIX\n+ A1 SEVEN\nA perturbation of one name is one perturbation, which each language runs, so it makes the same variant of each input in every language, or declines it alike. Fix the code of the language whose variant is wrong, then run that language's update: "+updates)
	want(base+" agrees", looped+" agrees", upper+" agrees marked echo/rust by its variant echo/rust")

	s.edit(twice, "zig's upper makes A1 SIX again, the gap is gone, and zig's echo spells the base's value out", func(a *archive.Archive) {
		set("perturbation/upper/zig/in/do/out/values.txt", "A1 SIX\n")(a)
		drop("gaps")(a)
		set("out/echo/zig/values.txt", "a1 six (6)\n")(a)
	})
	s.fails(s.normal("perturbations"),
		"testdata/script/twice.txtar: script/twice#echo/go and script/twice#echo/zig commit different files.\nout/echo/go/values.txt and out/echo/zig/values.txt differ (-go +zig):\n- a1 six\n+ a1 six (6)\nA test of one name is one test, which each language runs, so each of its cases commits the same files in every language. Fix the code of the language whose files are wrong, then run that language's update: "+updates+" If the cases differ by design, say so in a line of differences instead: echo/go echo/zig <doc> <why>, with the document that says why.")
	s.edit(twice, "a line says the other language's case of the base and zig's differ by design", insert("differences", "echo/rust echo/zig docs/echo.md Zig's echo spells each value out after its words.\n", "out/"))
	s.passes(s.normal("perturbations"))
	want(base+" differs values.txt", looped+" agrees", upper+" agrees")
	s.done()
}

// viewed returns the inputs of the cross-check hypercase view shows built in
// for the test name, as the view of the sandbox's working tree has them, each a
// line of its inputs, its standing, and its detail and its product's files that
// differ, then the tests whose case a gap marks, which it leaves out, and those
// of them whose variant's gap marks them, and notes them in the transcript. The
// first time, it makes the sandbox a git repository, which the view reads.
func (s *sandbox) viewed(name string) []string {
	s.t.Helper()
	if !s.exists(".git/HEAD") {
		s.git("init", "-q", "-b", "main", "--object-format=sha1")
	}
	m, err := report.BuildView(report.ViewOptions{Dir: s.dir, Env: gittest.Env()})
	if err != nil {
		s.t.Fatalf("hypercase view of the sandbox: %v", err)
	}
	var out []string
	for _, cl := range m.CrossChecks {
		if !cl.BuiltIn || cl.Name != name {
			continue
		}
		for _, g := range cl.Groups {
			for _, in := range g.Inputs {
				line := strings.TrimSpace(fmt.Sprintf("%s %s %s", strings.Join(in.Inputs, " "), in.Standing, strings.Join(append(in.Detail, in.Product...), ", ")))
				if len(in.Marked) > 0 {
					line += " marked " + strings.Join(in.Marked, ", ")
				}
				if len(in.ByVariant) > 0 {
					line += " by its variant " + strings.Join(in.ByVariant, ", ")
				}
				out = append(out, line)
			}
		}
	}
	s.note("hypercase view's built-in cross-check %s:\n%s", name, strings.Join(out, "\n"))
	return out
}

// TestLangsViewed: hypercase view shows the cross-check hypercase has
// built in for a test of one name in two languages, through the comparison
// the root-package check makes, so it says what a normal run says. With
// the other language's harness registering what the root package does, and
// each archive committing the other language's sections as a copy of this
// one's, a normal run passes, and echo's cases agree on the base, on the
// hand-written variant doubled and on each perturbation's variants, each
// language's on its own. Where the other language's cases of the base and
// of doubled print other values, the normal run fails on each, and the view
// shows each input's cases differ in values.txt. Where gaps mark the other
// language's case of the base and this one's of doubled, the normal run
// passes, and the view shows each exempt, with the test whose gap exempts
// it. Where the other language's case of its upper's variant prints another
// value, the normal run fails, and the view shows the two variants' cases
// differ. Where the other language's update hasn't written its looped
// variant, the normal run passes, and the view shows looped's variants'
// cases unpaired, with the other language's test, which has no case.
func TestLangsViewed(t *testing.T) {
	t.Parallel()
	s := newSandbox(t, "perturbations")
	const twice = "testdata/script/twice.txtar"
	s.edit(twice, "a hand-written variant, doubled", insert("variant/doubled/about", "A1 is twice B1, which is doubled.\n", "variant/doubled/in/"))
	s.edit(twice, "doubled's value", set("variant/doubled/in/do/out/values.txt", "a1 twelve\n"))
	s.passes(s.update("perturbations"))
	s.mirror("r", "testdata/script")
	s.passes(s.normal("perturbations"))
	const (
		base    = "script/twice script/twice"
		doubled = "script/twice/variant/doubled script/twice/variant/doubled"
		looped  = "script/twice/perturbation/looped/go script/twice/perturbation/looped/rust"
		upper   = "script/twice/perturbation/upper/go script/twice/perturbation/upper/rust"
	)
	// want checks the inputs of twice, the archive the test changes.
	want := func(lines ...string) {
		t.Helper()
		got := slices.DeleteFunc(s.viewed("echo"), func(l string) bool { return !strings.HasPrefix(l, "script/twice") })
		if !slices.Equal(got, lines) {
			t.Errorf("hypercase view's built-in cross-check echo has the inputs of twice\n%s\nwant\n%s", strings.Join(got, "\n"), strings.Join(lines, "\n"))
		}
	}
	want(base+" agrees", doubled+" agrees", looped+" agrees", upper+" agrees")

	s.edit(twice, "the other language's echo prints other values", func(a *archive.Archive) {
		set("out/echo/rust/values.txt", "a1 seven\n")(a)
		set("variant/doubled/out/echo/rust/values.txt", "a1 thirteen\n")(a)
	})
	s.fails(s.normal("perturbations"),
		"testdata/script/twice.txtar: script/twice#echo/go and script/twice#echo/rust commit different files.\nout/echo/go/values.txt and out/echo/rust/values.txt differ (-go +rust):\n",
		"testdata/script/twice.txtar: script/twice/variant/doubled#echo/go and script/twice/variant/doubled#echo/rust commit different files.\nvariant/doubled/out/echo/go/values.txt and variant/doubled/out/echo/rust/values.txt differ (-go +rust):\n")
	want(base+" differs values.txt", doubled+" differs values.txt", looped+" agrees", upper+" agrees")

	s.edit(twice, "gaps mark the other language's case of the base, and this one's of doubled, which errs now, and whose files go", func(a *archive.Archive) {
		insert("gaps", "echo/rust The other language's echo prints a1 six. Waits on sheets#9.\n", "out/")(a)
		insert("variant/doubled/gaps", "echo/go echo errs on no input. Waits on sheets#9.\n", "variant/doubled/in/")(a)
		set("variant/doubled/in/do/error", "A1: doubled\n")(a)
		drop("variant/doubled/out/echo/go/")(a)
	})
	s.passes(s.update("perturbations"))
	s.passes(s.normal("perturbations"))
	want(base+" exempt echo/rust", doubled+" exempt echo/go", looped+" agrees", upper+" agrees")

	s.edit(twice, "the other language's upper's variant prints another value", set("perturbation/upper/rust/out/echo/rust/values.txt", "A1 SEVEN\n"))
	s.fails(s.normal("perturbations"),
		"testdata/script/twice.txtar: script/twice/perturbation/upper/go#echo/go and script/twice/perturbation/upper/rust#echo/rust commit different files.\nperturbation/upper/go/out/echo/go/values.txt and perturbation/upper/rust/out/echo/rust/values.txt differ (-go +rust):\n")
	want(base+" exempt echo/rust", doubled+" exempt echo/go", looped+" agrees", upper+" differs values.txt")

	s.edit(twice, "the other language's upper's variant prints A1 SIX again, and the other language's update hasn't written its looped variant", func(a *archive.Archive) {
		set("perturbation/upper/rust/out/echo/rust/values.txt", "A1 SIX\n")(a)
		drop("perturbation/looped/rust/")(a)
	})
	s.passes(s.normal("perturbations"))
	want(base+" exempt echo/rust", doubled+" exempt echo/go", looped+" unpaired echo/rust", upper+" agrees")
	s.done()
}
