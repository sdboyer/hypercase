package hypercase_test

import (
	"bytes"
	"fmt"
	"os"
	"strings"
	"testing"

	"github.com/sdboyer/hypercase/archive"
	"github.com/sdboyer/hypercase/internal/lang"
	"github.com/sdboyer/hypercase/internal/revmap"
)

// Step 6: converters across packages, over the fixture shared-ladder. The
// root package, ., owns parse, resolve and evaluate, and ./b uses parse for
// its suite outline.

func TestUse(t *testing.T) {
	t.Parallel()
	s := newSandbox(t, "shared-ladder")
	s.passes(s.update("ladder-a"))
	s.passes(s.run("b", "ladder-b", true))
	s.cat("testdata/script/x.txtar")
	s.passes(s.normal("ladder-a"))
	s.passes(s.run("b", "ladder-b", false))

	// parse errs where no flaw says it should, so its test fails. Its owner
	// fails; b neither judges nor writes parse's case, drops what parse
	// writes to stderr, and converting stops at parse, before its case past
	// it.
	s.write("testdata/script/bad.txtar", []byte("parse errs on the script, and nothing says it should.\n-- in/parse/error --\nA1: not a number\n-- in/parse/stderr --\nparse: a warning\n-- in/outline/out/values.txt --\noutline 2\n"), "an input parse wrongly errs on")
	b := s.run("b", "ladder-b", true)
	s.passes(b)
	s.contains(b, "script/bad: converting stopped at parse, on outline's path, where the converter returned an error, so it has no product for the input.")
	s.hasSections("testdata/script/bad.txtar", map[string]string{"out/outline/go/outcome": "stopped parse\n"}, "out/")
	s.passes(s.run("b", "ladder-b", false))
	failed := "parse failed:\n  an error, and the input states none of malformed: A1: not a number"
	s.fails(s.normal("ladder-a"), failed)
	// The owner's update fails on the case too, and writes nothing for it,
	// only the outcomes of the cases past it.
	s.fails(s.update("ladder-a"), failed)
	s.hasSections("testdata/script/bad.txtar", map[string]string{"out/evaluate/go/outcome": "stopped parse\n", "out/resolve/go/outcome": "stopped parse\n"}, "out/parse/go/")
	if bytes.Contains(s.read("testdata/script/bad.txtar"), []byte("-- out/parse/")) {
		t.Error("the owner's update wrote parse's case, whose test fails")
	}
	s.done()
}

func TestRootCheckConverters(t *testing.T) {
	t.Parallel()
	s := newSandbox(t, "shared-ladder")
	s.passes(s.update("ladder-a"))
	s.passes(s.run("b", "ladder-b-owns", true))
	s.fails(s.normal("ladder-a"), disagree("the test parse/go is owned by . and ./b, each as a converter. Test names are unique per language per corpus root, and one package owns each test.", "Rename one of the converters, or remove one. Of . and ./b, which own the converter, one that only reads its product stops owning it by giving the converter to hypercase.Use in place of hypercase.Own."))

	s.passes(s.run("b", "ladder-b", true))
	s.passes(s.update("ladder-a-useonly"))
	s.fails(s.normal("ladder-a-useonly"), "the converter parse/go is used by . and ./b, and no package owns it, so its error is recorded nowhere.\nOwn the converter in one of them: give it to hypercase.Own in place of hypercase.Use.")

	// ., ./b and ./c own parse: one rename or removal leaves two owners.
	s.passes(s.update("ladder-a"))
	s.passes(s.run("b", "ladder-b-owns", true))
	s.write("c/corpus_test.go", []byte(packageTestFile), "a package c over the corpus")
	s.passes(s.run("c", "ladder-b-owns", true))
	s.fails(s.normal("ladder-a"), disagree("the test parse/go is owned by ., ./b and ./c, each as a converter. Test names are unique per language per corpus root, and one package owns each test.", "Rename or remove all but one of the converters. Of ., ./b and ./c, which own the converter, one that only reads its product stops owning it by giving the converter to hypercase.Use in place of hypercase.Own."))
	s.done()
}

// TestRootCheckUsedPath: a package that uses a converter reaches it from
// each corpus by the path the converter's owner records. Here . owns parse
// and resolve, and ./b uses resolve, and reaches it through parse2, a copy
// of parse it owns, so the cases of resolve that ./b's cases past it are
// built through are cases no package writes, and the root-package check
// fails. The paths check finds resolve's case of the input built through
// parse, where ./b's evaluate case is built through parse2. The failure
// states the two ways the conflict ends, and applying either makes every
// run pass: ./b reaches resolve by .'s path, using parse in place of
// parse2, or . by ./b's, using parse2 in place of parse, and the cases of
// the copy given up, which no package writes then, are deleted. Until they
// are, the root-package check fails on them, as sections no registry
// claims.
func TestRootCheckUsedPath(t *testing.T) {
	t.Parallel()
	for _, tt := range []struct {
		name, a, b, test string
	}{
		{"b gives up parse2", "ladder-a-paths", "ladder-b-shared-producer", "parse2"},
		{"a gives up parse", "ladder-a-uses-producer", "ladder-b-producer", "parse"},
	} {
		t.Run(tt.name, func(t *testing.T) {
			t.Parallel()
			s := newSandbox(t, "shared-ladder")
			s.passes(s.run("b", "ladder-b-producer", true))
			s.passes(s.update("ladder-a-paths"))
			s.cat("testdata/checks/paths.txt")
			// A check that reads the cases sees the break, whatever the
			// root-package check says.
			const built = "script evaluate/go: resolve/go's case of script/x is built through parse/go, and the case through parse2/go past it\n"
			if !strings.Contains(string(s.read("testdata/checks/paths.txt")), built) {
				t.Errorf("the paths check finds no case built otherwise than the case past it")
			}
			r := s.normal("ladder-a-paths")
			s.fails(r, "the converter resolve/go is used by ./b on the path testdata/script/ → parse2 → resolve, and ., which owns it, runs it on the path testdata/script/ → parse → resolve, so no package writes the cases of resolve that ./b's cases past it are built through.\nA package that uses a converter reaches it from each corpus by the path the converter's owner does: either ./b reaches resolve from testdata/script/ by .'s path, or . by ./b's. Making a way true may need other registrations to change, such as a converter that would then close a cycle or give a type a second path. If they reach it alike already, a registry is stale: run FIXTURE_UPDATE_GOLDEN=1 go test ./..., which rewrites the registry of every package with tests.")
			if n := strings.Count(string(r.out), " is used by "); n != 1 {
				t.Errorf("the root-package check fails %d times on converters used otherwise than their owner reaches them, and should fail once", n)
			}
			s.passes(s.run("b", "ladder-b-producer", false))

			s.passes(s.run("b", tt.b, true))
			s.passes(s.update(tt.a))
			id := goTest(tt.test)
			s.fails(s.normal(tt.a), fmt.Sprintf("testdata/script/x.txtar: no registry claims %s and %s: no %s test named %s runs over the corpus script.", archive.InputID{}.Out(id, revmap.Name), archive.InputID{}.Out(id, archive.OutcomeFile), lang.Go, tt.test))
			s.edit("testdata/script/x.txtar", "delete the cases no package writes now", drop(archive.InputID{}.OutDir(id)))
			s.passes(s.update(tt.a))
			s.cat("testdata/checks/paths.txt")
			s.passes(s.normal(tt.a))
			s.passes(s.run("b", tt.b, false))
			s.done()
		})
	}
}

// TestRootCheckConverterOwnerUntested: the run refuses a registry in a
// package with no _test.go file, though the root package uses a converter
// that only that registry owns. So the run says nothing of a test the
// registry and another package both own, and the root-package check, which
// would report the converter as owned by no package, doesn't run. With two such packages, the run
// refuses each registry. An update fails on neither: it logs each.
func TestRootCheckConverterOwnerUntested(t *testing.T) {
	t.Parallel()
	s := newSandbox(t, "shared-ladder")
	s.passes(s.update("ladder-a"))
	s.passes(s.run("b", "ladder-b-owns", true))
	s.fails(s.normal("ladder-a"), "the registries of the module-root corpus disagree: the test parse/go is owned by . and ./b, each as a converter.")

	s.remove("b/corpus_test.go", "remove b's tests, and leave its registry")
	refusedB := untestedRefusal("testdata/hypercase/go/b.json")
	r := s.normal("ladder-a")
	s.fails(r, refusedB)
	s.lacks(r, "the test parse/go is owned by", "no registry claims")

	// The root package uses parse, which only b's registry owns.
	loggedB := updateRefusal("testdata/hypercase/go/b.json: " + untestedWhy)
	r = s.update("ladder-a-useonly")
	s.passes(r)
	s.contains(r, loggedB)
	r = s.normal("ladder-a-useonly")
	s.fails(r, refusedB)
	s.lacks(r, "the converter parse/go is used by", "no registry claims")

	// A second package's registry owns parse too, and loses its tests.
	s.write("c/corpus_test.go", []byte(packageTestFile), "a package c over the corpus")
	r = s.run("c", "ladder-b-owns", true)
	s.passes(r)
	s.contains(r, loggedB)
	s.remove("c/corpus_test.go", "remove c's tests, and leave its registry")
	r = s.normal("ladder-a-useonly")
	s.fails(r, refusedB, untestedRefusal("testdata/hypercase/go/c.json"))
	s.lacks(r, "the converter parse/go is used by")
	s.done()
}

// TestRootCheckConverterUsedUntested: of a converter that only packages
// with no _test.go file use, the run refuses those packages' registries,
// and reports nothing beyond.
func TestRootCheckConverterUsedUntested(t *testing.T) {
	t.Parallel()
	s := newSandbox(t, "shared-ladder")
	s.edit("testdata/script/x.txtar", "remove the outcomes of the root package's converters, which it owns no longer", drop("out/"))
	// The root package registers no corpus type, and b uses parse, which
	// no package owns.
	s.passes(s.update("root-only"))
	s.passes(s.run("b", "ladder-b", true))
	s.fails(s.normal("root-only"), "the converter parse/go is used by ./b, and no package owns it, so its error is recorded nowhere.")

	s.remove("b/corpus_test.go", "remove b's tests, and leave its registry")
	r := s.normal("root-only")
	s.fails(r, untestedRefusal("testdata/hypercase/go/b.json"))
	s.lacks(r, "the converter parse", "no registry claims")
	s.done()
}

// TestRootCheckConverterSuiteName: converters share the suites' test names,
// so a suite named like a converter that another package uses collides with
// it, and is no owner of the converter, which no package then owns. The
// registries disagree: the disagreement names the converter's users in
// place of its owners, says that owning the converter would add a test of
// the name, and that removing the converter is dropping it from every
// user's hypercase.Use. The users together count as one test, so two of
// them leave the fix at one rename or removal. The root-package check,
// which would say no package owns the converter, doesn't run. A suite
// named like a converter another package owns is that test owned twice:
// the disagreement says which package owns it as which, and offers
// hypercase.Use to no one, since the converter's one owner is the owner it
// needs.
func TestRootCheckConverterSuiteName(t *testing.T) {
	t.Parallel()
	s := newSandbox(t, "shared-ladder")
	s.passes(s.update("ladder-a-useonly"))
	s.passes(s.run("b", "ladder-b-suite", true))
	r := s.normal("ladder-a-useonly")
	s.fails(r, disagree("the test parse/go is owned by ./b as a suite, and used by . as a converter. Converters share the suites' test names, which are unique per language per corpus root. No package owns the converter, and owning it would add a test of the name.", "Rename the suite or the converter, or remove one. To remove the converter, drop it from hypercase.Use in every package that uses it."))
	s.lacks(r, "the converter parse/go is used by", "Converters share the suites' test names, which are unique per language per corpus root, and one package owns each test.")

	// ./c uses the converter too.
	s.write("c/corpus_test.go", []byte(packageTestFile), "a package c over the corpus")
	s.passes(s.run("c", "ladder-b", true))
	r = s.normal("ladder-a-useonly")
	s.fails(r, disagree("the test parse/go is owned by ./b as a suite, and used by . and ./c, each as a converter. Converters share the suites' test names, which are unique per language per corpus root. No package owns the converter, and owning it would add a test of the name.", "Rename the suite or the converter, or remove one. To remove the converter, drop it from hypercase.Use in every package that uses it."))
	s.lacks(r, "all but one", "the converter parse/go is used by")

	// The root package owns parse, and its update fails on what b's suite
	// wrote under the same name.
	s.fails(s.update("ladder-a"), "out/parse/go/values.txt is an output the run no longer produces.")
	r = s.normal("ladder-a")
	s.fails(r, disagree("the test parse/go is owned by ./b as a suite, and by . as a converter. Converters share the suites' test names, which are unique per language per corpus root, and one package owns each test.", "Rename the suite or the converter, or remove one."))
	s.lacks(r, "hypercase.Use", "the converter parse/go is used by")
	s.done()
}

// TestRootCheckConverterSuiteNameUntested: a suite named like a used
// converter, beside an owner of the converter with no _test.go file: the
// run refuses the owner's registry, and says nothing of the collision, or
// of the converter owned by no package. An update fails on the registry not at all: it logs it.
func TestRootCheckConverterSuiteNameUntested(t *testing.T) {
	t.Parallel()
	s := newSandbox(t, "shared-ladder")
	s.passes(s.update("ladder-a-useonly"))
	s.write("c/corpus_test.go", []byte(packageTestFile), "a package c over the corpus")
	s.passes(s.run("c", "ladder-b-owns", true))
	s.remove("c/corpus_test.go", "remove c's tests, and leave its registry")
	refusedC := untestedRefusal("testdata/hypercase/go/c.json")
	r := s.run("b", "ladder-b-suite", true)
	s.passes(r)
	s.contains(r, updateRefusal("testdata/hypercase/go/c.json: "+untestedWhy))
	r = s.normal("ladder-a-useonly")
	s.fails(r, refusedC)
	s.lacks(r, "Converters share the suites' test names", "the converter parse/go is used by")
	s.done()
}

// TestRootCheckConverterSuiteNameMany: a name that three or four tests hold
// fails once, naming each package's kind: a suite and two owners of the
// converter; two suites and one owner; two suites and a converter only
// used, whose user counts as one test; and two suites and two owners. One
// rename or removal leaves two tests of the name or more, so the fix is to
// rename or remove all but one. When two or more packages own the
// converter, they are named, and told that one that only reads its product
// stops owning it with hypercase.Use.
func TestRootCheckConverterSuiteNameMany(t *testing.T) {
	t.Parallel()
	s := newSandbox(t, "shared-ladder")
	s.passes(s.update("ladder-a"))
	s.write("c/corpus_test.go", []byte(packageTestFile), "a package c over the corpus")

	// ./b owns a suite named parse, and . and ./c own the converter.
	s.passes(s.run("b", "ladder-b-suite", true))
	s.fails(s.run("c", "ladder-b-owns", true), "out/parse/go/values.txt is an output the run no longer produces.")
	s.fails(s.normal("ladder-a"), disagree("the test parse/go is owned by ./b as a suite, and by . and ./c, each as a converter. Converters share the suites' test names, which are unique per language per corpus root, and one package owns each test.", "Rename or remove all but one of the tests. Of . and ./c, which own the converter, one that only reads its product stops owning it by giving the converter to hypercase.Use in place of hypercase.Own."))

	// ./b and ./c own suites named parse, and . owns the converter.
	s.passes(s.run("c", "ladder-b-suite", true))
	r := s.normal("ladder-a")
	s.fails(r, disagree("the test parse/go is owned by ./b and ./c, each as a suite, and by . as a converter. Converters share the suites' test names, which are unique per language per corpus root, and one package owns each test.", "Rename or remove all but one of the tests."))
	s.lacks(r, "hypercase.Use", "Test names are unique per language per corpus root, and one package owns each test.")

	// . uses the converter, which no package owns, and ./b and ./c own
	// suites of its name: the same failure, with the converter's user in
	// place of its owner.
	s.passes(s.update("ladder-a-useonly"))
	r = s.normal("ladder-a-useonly")
	s.fails(r, disagree("the test parse/go is owned by ./b and ./c, each as a suite, and used by . as a converter. Converters share the suites' test names, which are unique per language per corpus root. No package owns the converter, and owning it would add a test of the name.", "Rename or remove all but one of the suites and the converter. To remove the converter, drop it from hypercase.Use in every package that uses it."))
	s.lacks(r, "Test names are unique per language per corpus root, and one package owns each test.", "hypercase.Use in place of hypercase.Own", "the converter parse/go is used by")

	// ./b and ./c own suites named parse, and . and ./d own the converter.
	s.write("d/corpus_test.go", []byte(packageTestFile), "a package d over the corpus")
	s.fails(s.run("d", "ladder-b-owns", true), "out/parse/go/values.txt is an output the run no longer produces.")
	s.fails(s.update("ladder-a"), "out/parse/go/values.txt is an output the run no longer produces.")
	s.fails(s.normal("ladder-a"), disagree("the test parse/go is owned by ./b and ./c, each as a suite, and by . and ./d, each as a converter. Converters share the suites' test names, which are unique per language per corpus root, and one package owns each test.", "Rename or remove all but one of the tests. Of . and ./d, which own the converter, one that only reads its product stops owning it by giving the converter to hypercase.Use in place of hypercase.Own."))
	s.done()
}

// TestRootCheckCorpusTypes: two corpus types of one directory under one
// corpus root are registries that disagree, which fails the run. Once the
// package of one loses its tests, the run refuses its registry, and says
// nothing of the types. Under two roots, neither refuses: once b runs over
// the corpus root other, its update writes its registry there. The one it
// left under the module-root corpus is no update's to rewrite, and b still
// has tests, so it keeps the disagreement until it is deleted. What becomes
// of that registry waits on hypercase#245.
func TestRootCheckCorpusTypes(t *testing.T) {
	t.Parallel()
	s := newSandbox(t, "shared-ladder")
	s.passes(s.update("ladder-a"))
	s.passes(s.run("b", "ladder-b-grid", true))
	twoTypes := disagree("the corpus directory script has two different corpus types:\n  . in go: hypercase_test.Script (github.com/sdboyer/hypercase_test.Script): \"Trees of instructions, under in/<tree>/, that the fixtures' tests follow.\"\n  ./b in go: hypercase_test.Grid (github.com/sdboyer/hypercase_test.Grid): \"A grid, in the script directory.\"\nAn archive's directory gives its type.", "Declare the type once, in a package the others import, and register that declaration."+staleRegistry)
	s.fails(s.normal("ladder-a"), twoTypes)
	s.remove("b/corpus_test.go", "remove b's tests, and leave its registry")
	r := s.normal("ladder-a")
	s.fails(r, untestedRefusal("testdata/hypercase/go/b.json"))
	s.lacks(r, "two different corpus types")
	s.write("b/corpus_test.go", []byte(packageTestFile), "restore b's tests")
	if err := os.Mkdir(s.path("other"), 0o755); err != nil {
		t.Fatal(err)
	}
	s.note("other is a directory, the corpus root b's registration names")
	s.run("b", "ladder-b-grid-other", true)
	if !s.exists("other/testdata/hypercase/go/..~b.json") {
		t.Error("b's update wrote no registry under the corpus root other")
	}
	s.fails(s.normal("ladder-a"), twoTypes)
	s.remove("testdata/hypercase/go/b.json", "the registry b left under the module-root corpus, which it no longer runs over")
	s.lacks(s.normal("ladder-a"), "two different corpus types")
	s.done()
}
