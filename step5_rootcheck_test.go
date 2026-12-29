package hypercase_test

import (
	"fmt"
	"strings"
	"testing"

	"github.com/sdboyer/hypercase/archive"
	"github.com/sdboyer/hypercase/internal/lang"
	"github.com/sdboyer/hypercase/internal/registry"
	introot "github.com/sdboyer/hypercase/internal/root"
)

// Step 5: the root-package check, over the fixture shared.

func TestRootCheckRemovedSuite(t *testing.T) {
	t.Parallel()
	s := newSandbox(t, "shared")
	before := s.read(twice)
	s.passes(s.run("b", "pkg-b-gone", true))
	want := "testdata/script/twice.txtar: no registry claims out/shout/go/inputs, out/shout/go/outcome and out/shout/go/values.txt: no go test named shout runs over the corpus script.\nIf a test should write them, register the test. If not, run hypercase strip --root . --test shout/go at the module root. It removes shout/go's sections from every archive under the module-root corpus, but those of cases and variants a gap marks, and lists what it leaves. Then run FIXTURE_UPDATE_GOLDEN=1 go test ./... at the repository's top until nothing changes, and read what each run reports."
	s.fails(s.normal("pkg-a"), want)
	s.passes(s.update("pkg-a"))
	s.same(twice, before)
	r := s.normal("pkg-a")
	s.fails(r, want)
	// The command the message names, then the update, leave the check
	// passing.
	s.passes(s.strip(s.printedStrip(r, "--test", archive.NewTestID("shout", lang.Go).String())...))
	for _, r := range s.settle(childRun{"", "pkg-a", true}, childRun{"b", "pkg-b-gone", true}) {
		s.passes(r)
	}
	s.hasSections(twice, nil, "out/shout/go/")
	s.passes(s.normal("pkg-a"))
	s.done()
}

// TestRootCheckRemovedSuiteUpdates: the message names the update of each
// registry of the corpus root, after the root package's own, where they
// differ: here b's registry records the update of a module of its own in
// b.
func TestRootCheckRemovedSuiteUpdates(t *testing.T) {
	t.Parallel()
	s := newSandbox(t, "shared")
	s.passes(s.run("b", "pkg-b-gone", true))
	const reg = "testdata/hypercase/go/b/registry.json"
	g, err := registry.Parse(s.read(reg))
	if err != nil {
		t.Fatal(err)
	}
	g.Update = registry.Update{Dir: s.repoDir("b"), Command: "B_UPDATE_GOLDEN=1 go test ./..."}
	s.write(reg, g.Marshal(), "b's registry records another update, run in b")
	s.fails(s.normal("pkg-a"), "testdata/script/twice.txtar: no registry claims out/shout/go/inputs, out/shout/go/outcome and out/shout/go/values.txt: no go test named shout runs over the corpus script.\nIf a test should write them, register the test. If not, run hypercase strip --root . --test shout/go at the module root. It removes shout/go's sections from every archive under the module-root corpus, but those of cases and variants a gap marks, and lists what it leaves. Then run FIXTURE_UPDATE_GOLDEN=1 go test ./... at the repository's top and B_UPDATE_GOLDEN=1 go test ./... in b until nothing changes, and read what each run reports.")
	s.done()
}

// TestRootCheckRemovedSuiteRoot: under a corpus root other than the
// module root, the message names it with --root, as the module root sees
// it, and the command it names, run there, strips that corpus root alone.
func TestRootCheckRemovedSuiteRoot(t *testing.T) {
	t.Parallel()
	s := newSandbox(t, "shared")
	corp := "corp/testdata/script/twice.txtar"
	s.write(corp, s.read(twice), "a corpus under the root corp, whose package registers echo alone")
	s.passes(s.update("corp-a"))
	r := s.normal("corp-a")
	s.fails(r, corp+": no registry claims out/shout/go/inputs, out/shout/go/outcome and out/shout/go/values.txt: no go test named shout runs over the corpus script.\nIf a test should write them, register the test. If not, run hypercase strip --root corp --test shout/go at the module root.")
	before := s.read(twice)
	s.passes(s.strip(s.printedStrip(r, "--test", archive.NewTestID("shout", lang.Go).String())...))
	for _, r := range s.settle(childRun{"", "corp-a", true}) {
		s.passes(r)
	}
	s.hasSections(corp, nil, "out/shout/go/")
	s.same(twice, before)
	s.passes(s.normal("corp-a"))
	s.done()
}

// TestRootCheckRemovedSuiteSpaced: a corpus root whose path has a space is
// quoted in the strip command the message names, so that a shell reads
// the path as one word.
func TestRootCheckRemovedSuiteSpaced(t *testing.T) {
	t.Parallel()
	s := newSandbox(t, "shared")
	corp := "my corp/testdata/script/twice.txtar"
	s.write(corp, s.read(twice), "a corpus under the root \"my corp\", whose package registers echo alone")
	s.passes(s.update("spaced-a"))
	s.fails(s.normal("spaced-a"), corp+": no registry claims out/shout/go/inputs, out/shout/go/outcome and out/shout/go/values.txt: no go test named shout runs over the corpus script.\nIf a test should write them, register the test. If not, run hypercase strip --root 'my corp' --test shout/go at the module root.")
	s.done()
}

// TestRootCheckRemovedSuiteMarked: a removed suite's sections, in a case
// a gap marks. Strip leaves a marked case's sections, so the message
// says to remove the gap before the strip. Strip run with the gap still
// there leaves the sections, and the check still fails on them; once the
// gap is gone, strip and the update leave the check passing.
func TestRootCheckRemovedSuiteMarked(t *testing.T) {
	t.Parallel()
	s := newSandbox(t, "shared")
	s.passes(s.run("b", "pkg-b-gone", true))
	s.edit(twice, "a gap marks shout's case", insert("gaps", "shout/go Prints A1 as SIX. Waits on sheets#15.\n", "out/"))
	const line = "testdata/script/twice.txtar: gaps, line 1, names shout/go, and no go registry has a test named shout over the corpus script.\nRegister the test, or remove the line."
	const want = "testdata/script/twice.txtar: no registry claims out/shout/go/inputs, out/shout/go/outcome and out/shout/go/values.txt: no go test named shout runs over the corpus script.\nIf a test should write them, register the test. If not, remove the gap on line 1 of gaps, which marks a case or a variant of theirs, so that strip removes them; then run hypercase strip --root . --test shout/go at the module root. It removes shout/go's sections from every archive under the module-root corpus, but those of cases and variants a gap marks, and lists what it leaves. Then run FIXTURE_UPDATE_GOLDEN=1 go test ./... at the repository's top until nothing changes, and read what each run reports."
	r := s.normal("pkg-a")
	s.fails(r, line, want)
	cmd := s.printedStrip(r, "--test", archive.NewTestID("shout", lang.Go).String())

	// Strip, with the gap still there, leaves the sections.
	r = s.strip(cmd...)
	s.passes(r)
	s.contains(r, "testdata/script/twice.txtar: left the case shout/go, which the gap on line 1 of gaps marks; hypercase strip --test shout/go --gaps strips it, and shout/go's other marked cases\n")
	s.fails(s.normal("pkg-a"), line, want)

	s.edit(twice, "remove the line, as the message says", drop("gaps"))
	s.passes(s.strip(cmd...))
	for _, r := range s.settle(childRun{"", "pkg-a", true}, childRun{"b", "pkg-b-gone", true}) {
		s.passes(r)
	}
	s.hasSections(twice, nil, "out/shout/go/")
	s.passes(s.normal("pkg-a"))
	s.done()
}

// TestRootCheckViaMarked: a via/ of no test, in a case a gap
// marks. No registry says the test is no file converter, so strip reads the
// via/ as part of the marked case and leaves it, and the message says to
// remove the gap before the strip, as for a removed suite's sections.
// Once the gap is gone, strip and the update leave the check passing.
func TestRootCheckViaMarked(t *testing.T) {
	t.Parallel()
	s := newSandbox(t, "shared")
	s.edit(twice, "a product no file converter makes, in a case a gap marks", func(a *archive.Archive) {
		insert("gaps", "nobody/go Writes A1's product. Waits on sheets#16.\n", "out/")(a)
		insert("via/nobody/go/script/A1", "3\n", "out/")(a)
	})
	const line = "testdata/script/twice.txtar: gaps, line 1, names nobody/go, and no go registry has a test named nobody over the corpus script.\nRegister the test, or remove the line."
	const want = "testdata/script/twice.txtar: no registry claims via/nobody/go/script/A1: no go file converter named nobody runs over the corpus script.\nIf a file converter should write them, register it. If not, remove the gap on line 1 of gaps, which marks a case or a variant of theirs, so that strip removes them; then run hypercase strip --root . --test nobody/go at the module root."
	r := s.normal("pkg-a")
	s.fails(r, line, want)
	cmd := s.printedStrip(r, "--test", archive.NewTestID("nobody", lang.Go).String())

	// Strip, with the gap still there, leaves the section.
	r = s.strip(cmd...)
	s.passes(r)
	s.contains(r, "testdata/script/twice.txtar: left the case nobody/go, which the gap on line 1 of gaps marks; ")
	s.fails(s.normal("pkg-a"), line, want)

	s.edit(twice, "remove the line, as the message says", drop("gaps"))
	s.passes(s.strip(cmd...))
	for _, r := range s.settle(childRun{"", "pkg-a", true}) {
		s.passes(r)
	}
	s.hasSections(twice, nil, "via/nobody/go/")
	s.passes(s.normal("pkg-a"))
	s.done()
}

// TestRootCheckTestTwice: a suite two packages own is one rename or
// removal from a unique name, and one three own is two. The registries
// disagree, which fails the normal run of every package over the corpus
// root, not only the root package's, and no update.
func TestRootCheckTestTwice(t *testing.T) {
	t.Parallel()
	s := newSandbox(t, "shared")
	s.passes(s.run("b", "pkg-b-echo", true))
	twice := disagree("the test echo/go is owned by . and ./b, each as a suite. Test names are unique per language per corpus root, and one package owns each test.", "Rename one of the suites, or remove one.")
	r := s.normal("pkg-a")
	s.fails(r, twice)
	s.lacks(r, "hypercase.Use")
	s.fails(s.run("b", "pkg-b-echo", false), twice)
	r = s.update("pkg-a")
	s.passes(r)
	s.contains(r, "The update fails on none of the disagreements of the registries of the module-root corpus:\n  the test echo/go is owned by . and ./b, each as a suite.")

	s.write("c/corpus_test.go", []byte(packageTestFile), "a package c over the corpus")
	s.run("c", "pkg-b-echo", true)
	r = s.normal("pkg-a")
	s.fails(r, disagree("the test echo/go is owned by ., ./b and ./c, each as a suite. Test names are unique per language per corpus root, and one package owns each test.", "Rename or remove all but one of the suites."))
	s.lacks(r, "hypercase.Use")
	s.done()
}

func TestRootCheckFlawEntries(t *testing.T) {
	t.Parallel()
	s := newSandbox(t, "shared")
	s.passes(s.update("pkg-a-circular"))
	s.passes(s.run("b", "pkg-b-circular", true))
	// One flaw declared once and registered by both is one flaw.
	s.passes(s.normal("pkg-a-circular"))
	s.passes(s.run("b", "pkg-b-loop", true))
	s.fails(s.normal("pkg-a-circular"), disagree("the flaw circular has two different entries:\n  . in go: \"Some cell's formula refers back to itself, directly or through other cells.\"\n  ./b in go: \"A loop.\"", "Declare the flaw once, in a package the others import, and register that declaration."+staleRegistry))
	s.done()
}

// disagree is what a normal run says of the module-root corpus's
// registries that disagree, as registry.Declare words it: what they
// disagree on, fact, and how to end it, fix.
func disagree(fact, fix string) string {
	return "the registries of the module-root corpus disagree: " + fact + "\n" + fix
}

// staleRegistry is what a disagreement adds to the fix of two registries'
// entries that differ: they may differ where the packages' code agrees, in
// a registry that is stale.
const staleRegistry = " If they register one declaration already, a registry is stale. Each registry's update rewrites it: run FIXTURE_UPDATE_GOLDEN=1 go test ./... at the repository's top."

// untestedRefusal is the run's refusal of the registry reg, by slash path
// from the module root, when its package holds no _test.go file.
func untestedRefusal(reg string) string {
	return reg + " is a registry, and " + untestedWhy + ".\nDelete it, or restore its package's tests."
}

// untestedWhy is why the run refuses a registry in a package with no
// _test.go file.
const untestedWhy = "its test file patterns, [^._]*_test.go, match no regular file, or link to one, in its package's directory, so no test compares it with what the package registers"

// updateRefusal is what an update logs of the registries the run refuses,
// each given as its path, a colon and why.
func updateRefusal(regs ...string) string {
	return "The update fails on none of the registries the run refuses:\n" + strings.Join(regs, "\n") + "\nThe module's update runs packages at once, and other packages' updates may yet write some of them. The normal run after it fails on each still refused, and says how to end it: go test ./..."
}

// uncheckedRefusal is what a normal run says of the language l of the
// registries of the corpus root it names root, none of which records the
// root-package check.
func uncheckedRefusal(root, l string) string {
	return "for " + root + ", no " + l + " registry records a root-package check, so no run of that language reports what no test there owns. A corpus root has a root package in each language whose tests run over it.\nRegister the root-package check in one " + l + " package over the corpus root, then run that package's update, which records the check in its registry."
}

// skippedCheck is what the module-root corpus's corpus check name says in
// an update while the run refuses registries of the corpus root.
func skippedCheck(name string) string {
	return "the corpus check " + name + " can't read its cases yet: the run refuses registries of the module-root corpus, and says why of each.\nThe module's update runs packages at once, so other packages' updates may yet write some of them, and this update writes no findings for the check. An update runs it once the registries can be read, and until then a normal run fails on them."
}

// refusedCheck is what the module-root corpus's corpus check name says
// while a normal run refuses registries of the corpus root.
func refusedCheck(name string) string {
	return "the corpus check " + name + " can't read its cases: the run refuses registries of the module-root corpus, and says why of each. No check runs, and an update writes no findings."
}

// TestRootCheckStaleEntries: two registries whose entries of a corpus type
// or a flaw differ disagree, which fails a normal run, though the packages
// register one declaration, when one registry is stale, as after a hand
// edit. The fix says so, and names the update of each registry, which
// differ where one registry records another module's update, and the
// module's update, which rewrites the registries, ends it. Two registries
// whose updates run in one directory but record different commands
// disagree too, and the module's update ends that as well.
func TestRootCheckStaleEntries(t *testing.T) {
	t.Parallel()
	s := newSandbox(t, "shared")
	// The module's update, one package after the other, ./b's first, so
	// the root package's reads the registry ./b's rewrites. Run at once,
	// the root package's update would log the disagreement or not by
	// which of them reads or writes the registry first.
	update := func() {
		s.passes(s.run("b", "pkg-b-circular", true))
		s.passes(s.update("pkg-a-circular"))
	}
	update()
	s.passes(s.normal("pkg-a-circular"))
	const reg = "testdata/hypercase/go/b/registry.json"
	clean := s.read(reg)
	for _, tt := range []struct {
		what   string
		change func(g *registry.Registry)
		want   string
	}{
		{"the corpus type script's description", func(g *registry.Registry) { g.Types[0].Description = "Scripts." }, disagree("the corpus directory script has two different corpus types:\n  . in go: hypercase_test.Script (github.com/sdboyer/hypercase_test.Script): \"Trees of instructions, under in/<tree>/, that the fixtures' tests follow.\"\n  ./b in go: hypercase_test.Script (github.com/sdboyer/hypercase_test.Script): \"Scripts.\"\nAn archive's directory gives its type.", "Declare the type once, in a package the others import, and register that declaration."+staleRegistry)},
		{"the flaw circular's description", func(g *registry.Registry) { g.Flaws[0].Description = "A loop." }, disagree("the flaw circular has two different entries:\n  . in go: \"Some cell's formula refers back to itself, directly or through other cells.\"\n  ./b in go: \"A loop.\"", "Declare the flaw once, in a package the others import, and register that declaration."+staleRegistry)},
		// b's registry records another update, as a package of a module of
		// its own in b would, which the fix names beside the root
		// package's.
		{"update, and flaw circular's description", func(g *registry.Registry) {
			g.Update = registry.Update{Dir: s.repoDir("b"), Command: "B_UPDATE_GOLDEN=1 go test ./..."}
			g.Flaws[0].Description = "A loop."
		}, disagree("the flaw circular has two different entries:\n  . in go: \"Some cell's formula refers back to itself, directly or through other cells.\"\n  ./b in go: \"A loop.\"", "Declare the flaw once, in a package the others import, and register that declaration. If they register one declaration already, a registry is stale. Each registry's update rewrites it: run FIXTURE_UPDATE_GOLDEN=1 go test ./... at the repository's top and B_UPDATE_GOLDEN=1 go test ./... in b.")},
		// b's registry records another command for the update that runs
		// where the root package's does, as a package of the module given
		// another decl.Project would: each command's update would rewrite
		// only the registries that record it.
		{"update command, run where the root package's is", func(g *registry.Registry) {
			g.Update = registry.Update{Dir: introot.TopDir(), Command: "B_UPDATE_GOLDEN=1 go test ./..."}
		}, disagree("the go registries whose updates run at the repository's top record different commands: B_UPDATE_GOLDEN=1 go test ./..., in testdata/hypercase/go/b/registry.json; FIXTURE_UPDATE_GOLDEN=1 go test ./..., in testdata/hypercase/go/~/registry.json.", "Packages whose updates run in one directory have one update, which rewrites each of their registries: give them one decl.Project, and run its update.")},
	} {
		g, err := registry.Parse(clean)
		if err != nil {
			t.Fatal(err)
		}
		tt.change(g)
		s.write(reg, g.Marshal(), "b's registry records another "+tt.what+", which b's code doesn't")
		s.fails(s.normal("pkg-a-circular"), tt.want)
		update()
		s.same(reg, clean)
		s.passes(s.normal("pkg-a-circular"))
	}
	s.done()
}

// TestStatementsOfAnotherPackage: a package checks its cases against the
// flaws an input states and the gaps naming its own tests, and
// leaves the rest to the package that registers them.
func TestStatementsOfAnotherPackage(t *testing.T) {
	t.Parallel()
	s := newSandbox(t, "shared")
	s.write("testdata/script/loop.txtar", []byte("A1 refers to itself, and only b's shout reads circular.\n-- in/do/out/values.txt --\nA1 0\n-- in/shout/error --\nA1 -> A1: cycle\n-- flaws --\ncircular\n-- out/echo/go/inputs --\nvalues.txt\n  in/do/out/values.txt\n-- out/echo/go/outcome --\npassed\n-- out/echo/go/values.txt --\nA1 0\n-- out/shout/go/error.txt --\nA1 -> A1: cycle\n-- out/shout/go/outcome --\npassed\nreads circular\n"), "an input that states a flaw only b registers")
	s.write("testdata/script/gapped.txtar", []byte("shout prints A1 wrongly, which its test finds, a known gap in b's case.\n-- in/do/out/values.txt --\nA1 6\n-- in/shout/errorf --\nA1 is not SIX.\n-- in/shout/out/values.txt --\nA1 SEVEN\n-- gaps --\nshout/go A1 is SIX. Waits on sheets#15.\n-- out/echo/go/inputs --\nvalues.txt\n  in/do/out/values.txt\n-- out/echo/go/outcome --\npassed\n-- out/echo/go/values.txt --\nA1 6\n-- out/shout/go/failure --\nA1 is not SIX.\n-- out/shout/go/outcome --\nfailed\n-- out/shout/go/values.txt --\nA1 SIX\n"), "a gap naming b's test, whose case now differs")
	// b's update writes loop's case, and fails on its known gap, as committed.
	s.fails(s.run("b", "pkg-b-circular", true), "marks the case: \"")
	s.cat("testdata/script/gapped.txtar")
	s.passes(s.normal("pkg-a"))
	s.fails(s.run("b", "pkg-b-circular", false), "--- PASS: TestCorpus/script/loop/shout", "--- FAIL: TestCorpus/script/gapped/shout", "marks the case: \"")
	s.done()
}

// TestRootCheckArchives: the problems of an archive as a whole fail the
// root-package check alone, and no package's cases.
func TestRootCheckArchives(t *testing.T) {
	t.Parallel()
	s := newSandbox(t, "shared")
	data := string(s.read(twice))
	s.write("testdata/script/nameless.txtar", []byte(data[strings.Index(data, "-- "):]), "an archive with no description")
	s.write("testdata/script/loopy.txtar", []byte("An input that states a flaw nothing declares.\n-- in/do/out/values.txt --\nA1 6\n-- flaws --\nloopy\n-- gaps --\nformat/go A1 prints as =6. Waits on sheets#8.\n-- out/echo/go/inputs --\nvalues.txt\n  in/do/out/values.txt\n-- out/echo/go/outcome --\npassed\n-- out/echo/go/values.txt --\nA1 6\n-- out/shout/go/inputs --\n-- out/shout/go/outcome --\npassed\n"), "an input with a flaw and a gap nothing declares")
	s.write("testdata/script/typo.txtar", []byte("A section outside the closed set.\n-- ni/do/out/values.txt --\nA1 6\n"), "an archive with a problem of form")
	s.write("testdata/renamed/x.txtar", []byte("An archive of a corpus whose directory was renamed in Go.\n"), "an archive in a directory no registry declares")
	s.write("testdata/x.txtar", []byte("An archive directly in testdata/.\n"), "an archive directly in testdata/")
	typo := s.read("testdata/script/typo.txtar")
	b := s.run("b", "pkg-b", false)
	s.passes(b)
	s.contains(b, "testdata/script/typo.txtar has problems of form, so none of its cases run, and no update writes it. The root-package check reports them.")
	s.fails(s.normal("pkg-a"),
		"testdata/script/nameless.txtar: the archive has no description",
		"testdata/script/loopy.txtar: flaws states loopy, and no registry under the module-root corpus lists a flaw of that name.",
		"testdata/script/loopy.txtar: gaps, line 1, names format/go, and no go registry has a test named format over the corpus script.",
		"testdata/script/typo.txtar has problems of form, so none of its cases run, and no update writes it:\n  ni/do/out/values.txt: ni is not one of the framework's top-level names",
		"testdata/renamed/ holds archives, and no registry declares the directory: no corpus type has it as its Dir, and no suite names it as its Corpus.\nDeclare a decl.Type with that Dir, or move or delete the archives.",
		"testdata/ holds archives directly, and an archive belongs in a corpus's directory, testdata/<corpus>/.\nMove the archives into one, or delete them.",
		"--- PASS: TestCorpus/script/nameless/echo",
		"--- PASS: TestCorpus/script/loopy/echo")
	s.passes(s.run("b", "pkg-b", true))
	s.same("testdata/script/typo.txtar", typo)
	s.done()
}

// TestRootCheckDeclaredDirectory: a directory a registry declares, and
// that doesn't exist yet, is fine.
func TestRootCheckDeclaredDirectory(t *testing.T) {
	t.Parallel()
	s := newSandbox(t, "shared")
	s.run("b", "pkg-b-later", true)
	s.remove("testdata/script/twice.txtar", "")
	s.write(twice, []byte("A1 is twice B1, and only echo prints it.\n-- in/do/out/values.txt --\nA1 6\n-- out/echo/go/inputs --\nvalues.txt\n  in/do/out/values.txt\n-- out/echo/go/outcome --\npassed\n-- out/echo/go/values.txt --\nA1 6\n"), "")
	r := s.normal("pkg-a")
	s.passes(r)
	s.done()
}

// TestRootCheckNoTestdata: a corpus root with no testdata/ holds no
// archive, and the root-package check passes over it.
func TestRootCheckNoTestdata(t *testing.T) {
	t.Parallel()
	s := newSandbox(t, "shared")
	s.write("corp/README", []byte("A corpus root with no testdata/ yet.\n"), "a corpus root, corp, with no testdata/")
	s.passes(s.update("corp-root-only"))
	s.passes(s.normal("corp-root-only"))
	s.done()
}

func TestRootCheckRegistries(t *testing.T) {
	t.Parallel()
	s := newSandbox(t, "shared")
	s.remove("b/corpus_test.go", "b's tests are deleted, and its registry left behind")
	untested := untestedRefusal("testdata/hypercase/go/b/registry.json")
	s.fails(s.normal("pkg-a"), untested)
	// Go ignores a file whose name starts with _ or ., so neither counts.
	s.write("b/_corpus_test.go", []byte(packageTestFile), "a test file Go ignores, by its leading _")
	s.write("b/.corpus_test.go", []byte(packageTestFile), "a test file Go ignores, by its leading .")
	s.fails(s.normal("pkg-a"), untested)
	s.remove("b/_corpus_test.go", "remove the file Go ignores")
	s.remove("b/.corpus_test.go", "remove the file Go ignores")
	// The check reads no build constraints, so a test file they exclude
	// still counts.
	s.write("b/x_test.go", []byte("//go:build ignore\n\npackage fixture\n"), "a test file a build constraint excludes")
	s.passes(s.normal("pkg-a"))
	s.remove("b/x_test.go", "remove the excluded file")
	s.write("b/corpus_test.go", []byte(packageTestFile), "restore b's tests")
	s.write("testdata/hypercase/go/b/registry.json", fmt.Appendf(nil, "{\n  \"format\": %d\n}\n", registry.Format+1), "a registry from a later hypercase")
	later := fmt.Sprintf("it holds format %d, and this hypercase reads format %d.\n", registry.Format+1, registry.Format)
	other := "testdata/hypercase/go/b/registry.json can't be read: " + later + "Run the update of the go package in b to write it."
	s.fails(s.normal("pkg-a"), other)
	own := "testdata/hypercase/go/~/registry.json"
	format := func(n int) string { return fmt.Sprintf(`"format": %d,`, n) }
	s.write(own, []byte(strings.Replace(string(s.read(own)), format(registry.Format), format(registry.Format+1), 1)), "the root package's own registry, from a later hypercase")
	s.fails(s.normal("pkg-a"), own+" can't be read: "+later+"Run FIXTURE_UPDATE_GOLDEN=1 go test ./... to write it.", other)
	s.done()
}

// repoDir returns dir, a slash path from the sandbox's top, as a directory
// of the repository.
func (s *sandbox) repoDir(dir string) introot.RepoDir {
	s.t.Helper()
	d, err := introot.ParseRepoDir(dir)
	if err != nil {
		s.t.Fatal(err)
	}
	return d
}

// TestRootCheckOtherRoots: the archives under another corpus root are
// that root's check's to read, so the root-package check of a corpus root
// passes over each directory below its testdata/ that a registry names as
// another corpus root, and over each with a testdata/hypercase/ of its
// own, the top of another repository, or of a copy of one, as each of
// hypercase's fixtures is. Archives under either, in a directory no
// registry of the module-root corpus declares, add no archive to the
// module-root corpus's check: its update and its normal run pass. Without
// the registry, the directory of the corpus root's archives is one no
// registry declares, and the normal run fails on it.
func TestRootCheckOtherRoots(t *testing.T) {
	t.Parallel()
	s := newSandbox(t, "shared")
	s.write("sib/corpus_test.go", []byte(packageTestFile), "a package over the corpus root testdata/sib")
	s.write("testdata/hypercase/go/sib/registry.json", registry.Registry{CorpusRoot: s.repoDir("testdata/sib"), TestFiles: []string{introot.TestFiles}, Update: registry.Update{Dir: introot.TopDir(), Command: fixtureUpdate + "=1 go test ./..."}}.Marshal(), "sib's registry, which names the corpus root testdata/sib")
	s.write("testdata/sib/testdata/script/twice.txtar", s.read(twice), "an archive under the corpus root testdata/sib")
	s.write("testdata/fx/testdata/hypercase/go/~/registry.json", registry.Registry{CorpusRoot: introot.TopDir(), TestFiles: []string{introot.TestFiles}, Update: registry.Update{Dir: introot.TopDir(), Command: fixtureUpdate + "=1 go test ./..."}}.Marshal(), "a registry at testdata/fx, so testdata/fx is the top of a repository's copy")
	s.write("testdata/fx/testdata/script/twice.txtar", s.read(twice), "an archive of the copy's corpus root")
	s.passes(s.update("pkg-a"))
	s.passes(s.normal("pkg-a"))
	s.passes(s.run("b", "pkg-b", false))
	s.remove("testdata/hypercase/go/sib/registry.json", "sib's registry is deleted")
	s.fails(s.normal("pkg-a"), "testdata/sib/testdata/script/ holds archives, and no registry declares the directory")
	s.done()
}

// TestRootCheckOtherRootsFormat: a registry of another corpus root is in
// the repository's one directory of registries, which every reader reads
// whole, so one in a format this hypercase doesn't read, an older one or a
// newer one, fails the normal run over the module-root corpus as one of
// its own would, and names the update that writes it, sib's.
func TestRootCheckOtherRootsFormat(t *testing.T) {
	t.Parallel()
	s := newSandbox(t, "shared")
	s.write("sib/corpus_test.go", []byte(packageTestFile), "a package over the corpus root sib")
	s.write("sib/README", []byte("The corpus root sib.\n"), "the corpus root sib")
	for _, tt := range []struct {
		why    string
		format int
		data   string
	}{
		{"its registry, in format 1", 1, `{"format": 1, "updateVar": "FIXTURE_UPDATE_GOLDEN", "corpusRoot": "sib", "rootPackage": true,` +
			` "suites": [{"name": "calc", "description": "Runs calc.", "corpus": "sheet", "outputs": [], "rejects": []}]}` + "\n"},
		{"its registry, from a later hypercase", registry.Format + 1, fmt.Sprintf(`{"format": %d, "corpusRoot": "sib", "a field of a later hypercase": {}}`+"\n", registry.Format+1)},
	} {
		s.write("testdata/hypercase/go/sib/registry.json", []byte(tt.data), tt.why)
		want := fmt.Sprintf("testdata/hypercase/go/sib/registry.json can't be read: it holds format %d, and this hypercase reads format %d.\nRun the update of the go package in sib to write it.", tt.format, registry.Format)
		s.fails(s.normal("pkg-a"), want)
		s.fails(s.run("b", "pkg-b", false), want)
	}
	s.done()
}

// TestRootCheckRequired: every package's normal run over a corpus root
// fails while no registry of its language records a root-package check
// for it. A package's update over another corpus root rewrites its one
// registry, and leaves none that names the corpus root it left.
func TestRootCheckRequired(t *testing.T) {
	t.Parallel()
	s := newSandbox(t, "shared")
	want := uncheckedRefusal("the module-root corpus", lang.Go)
	s.passes(s.update("pkg-a-noroot"))
	s.fails(s.normal("pkg-a-noroot"), want)
	s.fails(s.run("b", "pkg-b", false), want)
	s.passes(s.run("b", "pkg-b", true))

	// A package over another corpus root needs that root's check.
	s.write("other/testdata/script/twice.txtar", s.read(twice), "a corpus under the root other")
	s.passes(s.update("pkg-a"))
	s.passes(s.run("b", "pkg-b-other", true))
	s.fails(s.run("b", "pkg-b-other", false), uncheckedRefusal("the corpus root other", lang.Go))
	// b's update rewrote its one registry to name the corpus root other,
	// and left nothing that names the module-root corpus. a's root has its
	// check, and what it reports is b's sections, which no test over it
	// claims.
	s.namesRoot("testdata/hypercase/go/b/registry.json", "other")
	r := s.normal("pkg-a")
	s.fails(r, "no registry claims out/shout/go/inputs, out/shout/go/outcome and out/shout/go/values.txt")
	s.lacks(r, "no go registry records a root-package check")
	s.done()
}

// TestRootCheckStale: a registry that records the root-package check, in a
// package with no tests, records a check that no test runs, so every
// other package's normal run refuses it, as any registry of the corpus
// root in a package with no tests.
func TestRootCheckStale(t *testing.T) {
	t.Parallel()
	s := newSandbox(t, "shared")
	s.passes(s.normal("pkg-a"))
	s.passes(s.run("b", "pkg-b", false))
	s.remove("corpus_test.go", "the root package's tests are deleted, and its registry left behind")
	r := s.run("b", "pkg-b", false)
	s.fails(r, untestedRefusal("testdata/hypercase/go/~/registry.json"))
	s.lacks(r, "root-package check")
	s.done()
}

func TestTwoRootPackages(t *testing.T) {
	t.Parallel()
	s := newSandbox(t, "shared")
	s.write("corp/testdata/script/twice.txtar", s.read(twice), "a corpus under the root corp")
	s.passes(s.update("corp-a"))
	s.passes(s.run("b", "corp-b", true))
	s.fails(s.normal("corp-a"), ". and ./b, each in a go registry, register the root-package check for the corpus root corp. It runs once per corpus root in each language.\nRegister it in one package of the language.")
	s.done()
}
