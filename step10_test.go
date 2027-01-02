package hypercase_test

import (
	"encoding/json"
	"fmt"
	"maps"
	"slices"
	"strings"
	"testing"

	"github.com/sdboyer/hypercase/archive"
	"github.com/sdboyer/hypercase/internal/diff"
	"github.com/sdboyer/hypercase/internal/lang"
	"github.com/sdboyer/hypercase/internal/registry"
)

// Step 10: chaining, over the fixtures of fixtures_chain_test.go. The file
// morphism import makes a Script of each export, committed under
// via/import/go/.

const (
	prices = "testdata/export/prices.txtar"
	names  = "testdata/export/names.txtar"
)

// under returns the names of an archive's sections that start with prefix.
func (s *sandbox) under(rel, prefix string) []string {
	s.t.Helper()
	var got []string
	for _, sec := range s.merged(rel).Sections {
		if strings.HasPrefix(sec.Name, prefix) {
			got = append(got, sec.Name)
		}
	}
	return got
}

// move moves a section to before the first whose name starts with before.
func move(name, before string) func(a *archive.Archive) {
	return func(a *archive.Archive) {
		i := slices.IndexFunc(a.Sections, func(s archive.Section) bool { return s.Name == name })
		sec := a.Sections[i]
		a.Sections = slices.Delete(a.Sections, i, i+1)
		insert(sec.Name, string(sec.Data), before)(a)
	}
}

// TestChain: a file morphism's product is committed under
// via/<morphism>/<lang>/, which has nothing else, at every level of an
// input, and the morphism's own files stay under out/<morphism>/<lang>/.
// An input on which it errs has no via/<morphism>/<lang>/. A product may
// use any names, a hypercase's own files' included, and an empty one is
// committed as no section. The tests past the morphism run on the
// exports, suites over Script and *Graph alike, and those over Script and
// *Graph run on the scripts too.
func TestChain(t *testing.T) {
	t.Parallel()
	s := newSandbox(t, "chain")
	u := s.update("chain")
	s.passes(u)
	s.contains(u,
		"--- PASS: TestCorpus/export/prices/import",
		"--- PASS: TestCorpus/export/prices/evaluate",
		"--- PASS: TestCorpus/export/prices/list",
		"--- PASS: TestCorpus/script/plain/evaluate",
		"--- PASS: TestCorpus/script/plain/list",
		"--- PASS: TestCorpus/export/prices/variant/unclosed/import",
		"export/prices/variant/unclosed: the input stopped at import, on evaluate's path, where the morphism returned an error, so it has no product for the input.")
	s.catInput(prices)
	s.catInput(names)
	s.catInput("testdata/export/empty.txtar")
	s.cat("testdata/hypercase/go/_top/registry.json")

	if got, want := s.under(prices, "via/"), []string{"via/import/go/evaluate/out/values.txt", "via/import/go/quote/A1", "via/import/go/quote/B1"}; !slices.Equal(got, want) {
		t.Errorf("the base's via/ sections are %q, want %q", got, want)
	}
	s.hasSections(prices, map[string]string{
		"via/import/go/evaluate/out/values.txt":    "a1 3\nb1 6\n",
		"via/import/go/quote/B1":                   "=A1*2\n",
		"out/import/go/outcome":                    "passed\n",
		"out/import/go/inputs":                     "via/import/evaluate/out/values.txt\n  in/import/out/evaluate/out/values.txt\nvia/import/quote/A1\n  in/import/out/quote/A1\nvia/import/quote/B1\n  in/import/out/quote/B1\n",
		"out/evaluate/go/values.txt":               "a1 3\nb1 6\n",
		"variant/unclosed/out/import/go/error.txt": "import: line 1: unclosed quote\n",
		"variant/unclosed/out/import/go/outcome":   "passed\nreads unterminated\n",
		"variant/unclosed/out/evaluate/go/outcome": "stopped import\n",
		"variant/unclosed/out/list/go/outcome":     "stopped import\n",
	}, "variant/unclosed/via/", "out/import/go/", "via/import/go/outcome", "via/import/go/error.txt")
	// A hand-written variant's product is whole: the files equal to the
	// base's are there too, and its hypercases read it.
	if got, want := s.under(prices, "variant/doubled/via/"), []string{"variant/doubled/via/import/go/evaluate/out/values.txt", "variant/doubled/via/import/go/quote/A1", "variant/doubled/via/import/go/quote/B1"}; !slices.Equal(got, want) {
		t.Errorf("doubled's via/ sections are %q, want %q", got, want)
	}
	s.hasSections(prices, map[string]string{
		"variant/doubled/via/import/go/evaluate/out/values.txt":        "a1 6\nb1 12\n",
		"variant/doubled/via/import/go/quote/A1":                       "3\n",
		"variant/doubled/out/evaluate/go/values.txt":                   "a1 6\nb1 12\n",
		"perturbation/louder/go/via/import/go/evaluate/out/values.txt": "A1 3\nB1 6\n",
		"perturbation/louder/go/via/import/go/quote/A1":                "3\n",
		"perturbation/louder/go/out/evaluate/go/values.txt":            "A1 3\nB1 6\n",
	})
	s.hasSections(names, map[string]string{
		"via/import/go/inputs/x":        "a tree named inputs\n",
		"via/import/go/names/error.txt": "not an error\n",
		"via/import/go/names/outcome":   "not an outcome\n",
		"out/list/go/files.txt":         "3 files\ninputs/x \"a tree named inputs\\n\"\nnames/error.txt \"not an error\\n\"\nnames/outcome \"not an outcome\\n\"\n",
		// A product tree named inputs is no hypercase's inputs file, which maps it.
		"out/import/go/inputs": "via/import/inputs/x\n  in/import/out/inputs/x\nvia/import/names/error.txt\n  in/import/out/names/error.txt\nvia/import/names/outcome\n  in/import/out/names/outcome\n",
		"out/list/go/inputs":   "files.txt\n  via/import/inputs/x\n  via/import/names/error.txt\n  via/import/names/outcome\n",
	})
	s.hasSections("testdata/export/empty.txtar", map[string]string{
		"out/import/go/outcome": "passed\n",
		"out/list/go/files.txt": "0 files\n",
	}, "via/")
	s.hasSections("testdata/hypercase/go/_top/registry.json", map[string]string{})
	reg := string(s.read("testdata/hypercase/go/_top/registry.json"))
	for _, want := range []string{
		fmt.Sprintf(`"version": %d,`, registry.Version),
		"\"name\": \"import\",\n      \"description\": \"Imports the export as a script, as its import/ tree says.\",\n      \"input\": {\n        \"spelling\": \"hypercase_test.Export\",\n        \"path\": \"github.com/sdboyer/hypercase_test.Export\"\n      },\n      \"product\": {\n        \"spelling\": \"hypercase_test.Script\",\n        \"path\": \"github.com/sdboyer/hypercase_test.Script\"\n      },\n      \"owned\": true,\n      \"file\": true,",
		"\"productFiles\": [\n        {\n          \"pattern\": \"evaluate/*\",",
		"\"name\": \"parse\",\n      \"description\": \"Parses the script, as its parse/ tree says.\",\n      \"input\": {\n        \"spelling\": \"hypercase_test.Script\",\n        \"path\": \"github.com/sdboyer/hypercase_test.Script\"\n      },\n      \"product\": {\n        \"spelling\": \"*hypercase_test.Parsed\",\n        \"path\": \"*github.com/sdboyer/hypercase_test.Parsed\"\n      },\n      \"owned\": true,\n      \"file\": false,",
	} {
		if !strings.Contains(reg, want) {
			t.Errorf("the registry lacks %q:\n%s", want, reg)
		}
	}
	s.passes(s.normal("chain"))
	s.done()
}

// TestFileMorphismWriteFile: a file morphism writes files with WriteFile
// as a value morphism does, under out/<morphism>/<lang>/, as its Outputs
// declare them. They are its hypercase's own files, never part of its product:
// via/<morphism>/<lang>/ has only what its Run returns, and the tests past
// it read only that.
func TestFileMorphismWriteFile(t *testing.T) {
	t.Parallel()
	s := newSandbox(t, "chain")
	s.passes(s.update("chain"))
	s.edit(prices, "import writes a rendering", insert("in/import/write/render/trail", "imported\n", "via/"))
	s.passes(s.update("chain-writes"))
	s.hasSections(prices, map[string]string{
		"out/import/go/render/trail": "imported\n",
		"out/list/go/files.txt":      "3 files\nevaluate/out/values.txt \"a1 3\\nb1 6\\n\"\nquote/A1 \"3\\n\"\nquote/B1 \"=A1*2\\n\"\n",
	})
	if got, want := s.under(prices, "via/"), []string{"via/import/go/evaluate/out/values.txt", "via/import/go/quote/A1", "via/import/go/quote/B1"}; !slices.Equal(got, want) {
		t.Errorf("the base's via/ sections are %q, want %q", got, want)
	}
	if data, _ := s.merged(prices).Section("out/import/go/inputs"); !strings.Contains(string(data), "render/trail\n  in/import/write/render/trail\n") {
		t.Errorf("import's inputs file doesn't map render/trail to in/import/write/render/trail:\n%s", data)
	}
	s.passes(s.normal("chain-writes"))
	s.done()
}

// TestFileMorphismWriteUnderVia: a file morphism that writes a file
// under via/, as a pattern that matches paths there and elsewhere lets it,
// at the name an inputs file gives a file of its product, via/import/quote/A1,
// fails its hypercase on that file, before the hypercase's inputs are mapped. The
// update writes nothing for the hypercase.
func TestFileMorphismWriteUnderVia(t *testing.T) {
	t.Parallel()
	s := newSandbox(t, "chain")
	s.passes(s.update("chain"))
	s.edit(prices, "import writes a file at the name of one of its product's", insert("in/import/write/via/import/quote/A1", "3\n", "via/"))
	before := s.filesOf(prices)
	const wrote = "The test wrote a file at via/import/quote/A1, under via/, where an inputs file names a file morphism's product."
	s.fails(s.normal("chain-via-writes"), wrote)
	s.fails(s.update("chain-via-writes"), wrote)
	s.sameFiles(prices, before)
	s.done()
}

// TestChainExpectedErrors: a file morphism's test judges the morphism's
// error through its t, as a suite's test judges its code's, and the tests
// an input reaches through the morphism read its flaws, as any other test
// does. A morphism whose Run judges nothing passes whether it errs or not.
// A hypercase before which the input stopped runs nothing, so it has no
// verdict.
func TestChainExpectedErrors(t *testing.T) {
	t.Parallel()
	s := newSandbox(t, "chain")
	s.passes(s.update("chain"))
	clean := s.filesOf(prices)

	s.edit(prices, "unclosed states nothing", drop("variant/unclosed/flaws"))
	s.fails(s.normal("chain"), "export/prices/variant/unclosed: An unclosed quote, on which the importer errs.\nimport: Imports the export as a script, as its import/ tree says.\nimport failed:\n  an error, and the input states none of unterminated: import: line 1: unclosed quote\nFix the code or the test. An update writes nothing for this hypercase.")
	// chain-unjudged's import reads no flaw, and fails on no error.
	s.passes(s.update("chain-unjudged"))
	if got, _ := s.merged(prices).Section("variant/unclosed/out/import/go/outcome"); string(got) != "passed\n" {
		t.Errorf("chain-unjudged's update writes unclosed's import outcome %q, want %q", got, "passed\n")
	}
	s.restore(prices, clean, "restore it")
	s.passes(s.update("chain"))
	s.sameFiles(prices, clean)

	s.edit(prices, "the base states unterminated, and imports", insert("flaws", "unterminated\n", "via/"))
	s.fails(s.normal("chain"), "export/prices: One export of prices: import makes a script whose evaluate prints a1 and b1.\nimport: Imports the export as a script, as its import/ tree says.\nimport failed:\n  no error, and the input states one of unterminated\nFix the code or the test. An update writes nothing for this hypercase.")
	s.restore(prices, clean, "restore it")

	// looped's product has a cycle, which looped states: import doesn't
	// err, and resolve does, as its test expects.
	n := s.normal("chain")
	s.passes(n)
	s.contains(n, "--- PASS: TestCorpus/export/looped/import", "--- PASS: TestCorpus/export/looped/resolve")
	s.hasSections("testdata/export/looped.txtar", map[string]string{"out/resolve/go/error.txt": "A1 -> A1: cycle\n", "out/import/go/outcome": "passed\n"})
	s.edit("testdata/export/looped.txtar", "looped states nothing", drop("flaws"))
	s.fails(s.normal("chain"), "export/looped: import makes a script with a cycle, on which resolve errs, and the export states.\nresolve: Resolves the parsed script, as its resolve/ tree says.\nresolve failed:\n  an error, and the input states none of circular, dangling: A1 -> A1: cycle")

	// The input stops before unclosed's evaluate, so its hypercase runs
	// nothing: a gap that marks it marks a hypercase with no verdict.
	s.edit(prices, "a gap marks unclosed's evaluate", insert("variant/unclosed/gaps", "evaluate/go The importer reads a quote to the line's end. Waits on sheets#9.\n", "variant/unclosed/in/"))
	s.fails(s.normal("chain"), "variant/unclosed/gaps, line 1, marks the hypercase, and the input stopped at import, on evaluate's path, where the morphism has a committed error, variant/unclosed/out/import/error.txt, which a normal run reads, so the hypercase runs nothing.\nRemove the line, or fix the morphism or the input.")
	s.done()
}

// TestChainReadsCommitted: in a normal run, the tests past a file morphism
// read its committed product, as its committed outcome and error decide,
// so a change in what the morphism makes fails its own test alone. A hypercase
// before which the input stops at the committed outcome or error, or at a
// morphism that fails on the committed product, may run in the update, and
// its committed files are then no orphans.
func TestChainReadsCommitted(t *testing.T) {
	t.Parallel()
	s := newSandbox(t, "chain")
	s.passes(s.update("chain"))
	clean := s.filesOf(prices)

	s.edit(prices, "import makes other values", set("in/import/out/evaluate/out/values.txt", "a1 4\nb1 8\n"))
	r := s.normal("chain")
	s.fails(r,
		"--- FAIL: TestCorpus/export/prices/import",
		"via/import/evaluate/out/values.txt differs (-golden +got):\n- a1 3\n- b1 6\n+ a1 4\n+ b1 8\nIf the change is intended, run FIXTURE_UPDATE_GOLDEN=1 go test ./... and read the diff before committing.")
	s.contains(r, "--- PASS: TestCorpus/export/prices/evaluate", "--- PASS: TestCorpus/export/prices/list")
	s.restore(prices, clean, "restore it")

	// A committed error stops the input at the morphism, as the error it
	// records would, and so does a committed outcome that is neither passed
	// nor failed. import passes on prices now, so the update runs the hypercases
	// past it, and their committed files are no orphans: the advice keeps
	// them.
	keep := updateRuns("evaluate", "import")
	s.edit(prices, "import's hypercase has an error committed", insert("out/import/go/error.txt", "a stale error\n", "out/import/go/inputs"))
	s.fails(s.normal("chain"),
		"out/import/error.txt records an error, but the run has none.",
		"out/evaluate/outcome differs (-golden +got):\n- passed\n+ stopped import",
		"out/evaluate/values.txt is recorded, and the input stopped at import, on evaluate's path, where the morphism has a committed error, out/import/error.txt, which a normal run reads."+keep)
	s.restore(prices, clean, "restore it")
	for _, outcome := range []string{"panicked", "skipped by hand"} {
		s.edit(prices, "import's committed outcome is "+outcome, set("out/import/go/outcome", outcome+"\n"))
		s.fails(s.normal("chain"),
			"out/import/outcome differs (-golden +got):\n- "+outcome+"\n+ passed\nIf the change is intended",
			"out/evaluate/outcome differs (-golden +got):\n- passed\n+ stopped import",
			"out/evaluate/values.txt is recorded, and the input stopped at import, on evaluate's path, where the morphism has the committed outcome \""+outcome+"\", in out/import/outcome."+keep)
		s.restore(prices, clean, "restore it")
	}
	s.edit(prices, "import's hypercase has no committed outcome", drop("out/import/go/outcome"))
	s.fails(s.normal("chain"),
		"out/import/outcome has no golden.",
		"out/evaluate/outcome differs (-golden +got):\n- passed\n+ stopped import",
		"out/evaluate/values.txt is recorded, and the input stopped at import, on evaluate's path, where the morphism has no committed outcome, out/import/outcome, which a normal run reads."+keep)
	s.passes(s.update("chain"))
	s.sameFiles(prices, clean)

	// parse errs on the committed product, which import no longer makes,
	// and the update runs evaluate on what import makes now: the committed
	// files of evaluate's hypercase, where the input stops at parse, are no
	// orphans either.
	s.edit(prices, "the committed product has parse err", insert("via/import/go/parse/error", "a stale error\n", "via/import/go/quote/"))
	s.fails(s.normal("chain"),
		"via/import/parse/error is a file of import's committed product, which this run of import doesn't make.",
		"parse failed:\n  an error, and the input states none of malformed: a stale error\nFIXTURE_UPDATE_GOLDEN=1 go test ./... runs parse on another value than this run: it reruns import, whose committed outcome and product a normal run reads. Run it, fix what it reports, and read the diff before committing.",
		"out/evaluate/values.txt is recorded, and the input stopped at parse, on evaluate's path, where the morphism has no product for it."+keep)
	s.passes(s.update("chain"))
	s.sameFiles(prices, clean)
	s.done()
}

// TestChainPastAFailingMorphism: the input stops at a morphism that
// errs, before a file morphism past it and every hypercase past the file
// morphism, in an update and as the archive commits it.
func TestChainPastAFailingMorphism(t *testing.T) {
	t.Parallel()
	s := newSandbox(t, "chain-past")
	s.passes(s.update("chain-past"))
	s.catInput("testdata/export/stuck.txtar")
	s.hasSections("testdata/export/stuck.txtar", map[string]string{
		"out/unpack/go/error.txt": "line 1: unclosed quote\n",
		"out/unpack/go/outcome":   "passed\nreads unterminated\n",
		"out/repack/go/outcome":   "stopped unpack\n",
		"out/parse/go/outcome":    "stopped unpack\n",
		"out/resolve/go/outcome":  "stopped unpack\n",
		"out/evaluate/go/outcome": "stopped unpack\n",
		"out/list/go/outcome":     "stopped unpack\n",
	}, "via/", "out/repack/go/", "out/list/go/")
	s.hasSections("testdata/export/packed.txtar", map[string]string{"via/repack/go/evaluate/out/values.txt": "a1 3\n", "out/evaluate/go/values.txt": "a1 3\n"})
	n := s.normal("chain-past")
	s.passes(n)
	s.contains(n,
		"export/stuck: the input stopped at unpack, on repack's path, where the morphism returned an error, so it has no product for the input, and testdata/export/stuck.txtar, out/unpack/error.txt, records the error.",
		"export/stuck: the morphism repack, on evaluate's path, has the committed outcome \"stopped unpack\", in testdata/export/stuck.txtar, out/repack/outcome, which records that the input stopped at unpack.")

	// A file morphism before which the input newly stops has no product:
	// its committed one fails its test, and the update removes it.
	packed := "testdata/export/packed.txtar"
	s.edit(packed, "unpack now errs on packed, which says so", func(a *archive.Archive) {
		insert("flaws", "unterminated\n", "in/")(a)
		insert("in/unpack/error", "line 1: unclosed quote\n", "via/")(a)
	})
	stopped := "via/repack/evaluate/out/values.txt is recorded, and the input stopped at unpack, on repack's path, where the morphism has no product for it, so repack has no product in this run.\nRun FIXTURE_UPDATE_GOLDEN=1 go test ./..., which removes it, and read the diff before committing."
	s.fails(s.normal("chain-past"), stopped)
	s.fails(s.update("chain-past"), "out/evaluate/values.txt is recorded, and the input stopped at unpack, on evaluate's path, where the morphism has no product for it.")
	s.hasSections(packed, map[string]string{"out/repack/go/outcome": "stopped unpack\n", "out/evaluate/go/values.txt": "a1 3\n"}, "via/")
	s.done()
}

// TestChainUpdate: an update's hypercases past a file morphism read the product
// it makes, so one update moves the product and what is past it together,
// the normal run after it passes, and a second changes nothing.
func TestChainUpdate(t *testing.T) {
	t.Parallel()
	s := newSandbox(t, "chain")
	s.passes(s.update("chain"))
	s.edit(prices, "import makes other values", set("in/import/out/evaluate/out/values.txt", "a1 4\nb1 8\n"))
	s.passes(s.update("chain"))
	s.hasSections(prices, map[string]string{
		"via/import/go/evaluate/out/values.txt": "a1 4\nb1 8\n",
		"out/evaluate/go/values.txt":            "a1 4\nb1 8\n",
	})
	s.passes(s.normal("chain"))
	before := s.snapshot()
	s.passes(s.update("chain"))
	s.unchanged(before)
	s.done()
}

// TestChainTwice: a grid reaches Script through two file morphisms, export
// then import, each with its product under its via/. In a normal run, a
// committed outcome or error of export or import that stops the input
// before a hypercase past it may not be what the update does: the normal run
// runs export and import as the update does, so when export makes a product
// of the grid, the committed files of import's hypercase and list's are their
// own, which the update keeps, however many morphisms back the committed
// outcome stops the input before them; when export errs on it, the update
// removes import's product.
func TestChainTwice(t *testing.T) {
	t.Parallel()
	s := newSandbox(t, "chain-twice")
	const sheet = "testdata/grid/sheet.txtar"
	s.passes(s.update("chain-twice"))
	s.catInput(sheet)
	s.hasSections(sheet, map[string]string{
		"via/export/go/import/out/quote/A1": "3\n",
		"via/import/go/quote/A1":            "3\n",
		"out/export/go/outcome":             "passed\n",
		"out/import/go/outcome":             "passed\n",
	})
	s.passes(s.normal("chain-twice"))
	clean := s.filesOf(sheet)

	s.edit(sheet, "export's hypercase has no committed outcome", drop("out/export/go/outcome"))
	s.fails(s.normal("chain-twice"),
		"out/export/outcome has no golden.",
		"out/import/outcome differs (-golden +got):\n- passed\n+ stopped export",
		"via/import/quote/A1 is recorded, and the input stopped at export, on import's path, where the morphism has no committed outcome, out/export/outcome, which a normal run reads, so import has no product in this run."+updateRuns("import", "export"))
	s.passes(s.update("chain-twice"))
	s.sameFiles(sheet, clean)

	s.edit(sheet, "export now errs on the grid, which says so", func(a *archive.Archive) {
		insert("flaws", "unterminated\n", "in/")(a)
		insert("in/export/error", "line 1: unclosed quote\n", "in/export/out/")(a)
	})
	s.fails(s.update("chain-twice"), "out/list/files.txt is recorded, and the input stopped at export, on list's path, where the morphism has no product for it.")
	s.hasSections(sheet, map[string]string{"out/export/go/error.txt": "export: line 1: unclosed quote\n", "out/export/go/outcome": "passed\n", "out/import/go/outcome": "stopped export\n", "out/list/go/files.txt": "1 files\nquote/A1 \"3\\n\"\n"}, "via/")
	s.edit(sheet, "import's product back by hand", insert("via/import/go/quote/A1", "3\n", "out/"))
	stopsImport := "via/import/quote/A1 is recorded, and the input stopped at export, on import's path, where the morphism has a committed error, out/export/error.txt, which a normal run reads, so import has no product in this run."
	s.fails(s.normal("chain-twice"), stopsImport+"\nRun FIXTURE_UPDATE_GOLDEN=1 go test ./..., which removes it, and read the diff before committing.")

	// export makes a product of the grid again. The input stops before
	// import at export's committed error, and before list at import's
	// committed outcome, which records it stopped at export, and the update
	// runs both.
	s.edit(sheet, "export makes a product of the grid again", func(a *archive.Archive) {
		drop("flaws")(a)
		drop("in/export/error")(a)
	})
	s.fails(s.normal("chain-twice"),
		"out/export/error.txt records an error, but the run has none.",
		stopsImport+updateRuns("import", "export"),
		"out/list/files.txt is recorded, and the morphism import, on list's path, has the committed outcome \"stopped export\", in out/import/outcome, which records that the input stopped at export."+updateRuns("list", "import"))
	s.edit(sheet, "export's error deleted by hand, as its message says", drop("out/export/go/error.txt"))
	s.passes(s.update("chain-twice"))
	s.sameFiles(sheet, clean)

	// import's committed outcome is edited to name foo, which is no
	// morphism. The input stops before list at import, whose committed
	// outcome the run reads, and list's outcome and messages name foo, as
	// that outcome records: nothing checks the morphism it names against
	// the path (#100). The update reruns import.
	s.edit(sheet, "import's committed outcome names no morphism, by hand", set("out/import/go/outcome", "stopped foo\n"))
	s.fails(s.normal("chain-twice"),
		"out/import/outcome differs (-golden +got):\n- stopped foo\n+ passed\nIf the change is intended",
		"out/list/outcome differs (-golden +got):\n- passed\n+ stopped foo",
		"out/list/files.txt is recorded, and the morphism import, on list's path, has the committed outcome \"stopped foo\", in out/import/outcome, which records that the input stopped at foo."+updateRuns("list", "import"))
	s.passes(s.update("chain-twice"))
	s.sameFiles(sheet, clean)

	// import's committed outcome says blocked, which is no outcome's state.
	// It doesn't parse, so the input stops before list at import itself,
	// as list's outcome says, and the message quotes the committed outcome.
	// The update reruns import.
	s.edit(sheet, "import's committed outcome says blocked, by hand", set("out/import/go/outcome", "blocked export\n"))
	s.fails(s.normal("chain-twice"),
		"out/import/outcome differs (-golden +got):\n- blocked export\n+ passed\nIf the change is intended",
		"out/list/outcome differs (-golden +got):\n- passed\n+ stopped import",
		"out/list/files.txt is recorded, and the input stopped at import, on list's path, where the morphism has the committed outcome \"blocked export\", in out/import/outcome."+updateRuns("list", "import"))
	s.passes(s.update("chain-twice"))
	s.sameFiles(sheet, clean)
	s.done()
}

// updateRuns is the advice a normal run gives on the committed files of a
// hypercase before which it finds the input stopped, past a file morphism,
// when the update runs it.
func updateRuns(test, morphism string) string {
	return "\nFIXTURE_UPDATE_GOLDEN=1 go test ./... runs " + test + ": it reruns " + morphism + ", whose committed outcome and product a normal run reads. Delete nothing by hand before it has run."
}

// TestChainTwiceShared: a package that owns import but only uses export
// doesn't run export in a normal run, so it can't tell whether the update
// runs the hypercases past import before which the input stops at a committed
// outcome, and says to run the update before deleting their files. The
// update runs them.
func TestChainTwiceShared(t *testing.T) {
	t.Parallel()
	s := newSandbox(t, "chain-twice")
	const sheet = "testdata/grid/sheet.txtar"
	s.write("b/corpus_test.go", []byte(packageTestFile), "./b, which owns import and list, and uses export")
	update := func() {
		for _, r := range s.parallel(childRun{"", "chain-twice-a", true}, childRun{"b", "chain-twice-b", true}) {
			s.passes(r)
		}
	}
	// Until the root package's update runs, its registry owns import and
	// list, as ./b's does, so the first update runs it first. Run at once,
	// ./b's update would log the disagreement or not by which of them
	// reads or writes the registry first.
	s.passes(s.update("chain-twice-a"))
	s.passes(s.run("b", "chain-twice-b", true))
	s.passes(s.normal("chain-twice-a"))
	s.passes(s.run("b", "chain-twice-b", false))
	clean := s.filesOf(sheet)

	s.edit(sheet, "export now errs on the grid, which says so", func(a *archive.Archive) {
		insert("flaws", "unterminated\n", "in/")(a)
		insert("in/export/error", "line 1: unclosed quote\n", "in/export/out/")(a)
	})
	s.passes(s.update("chain-twice-a"))
	s.fails(s.run("b", "chain-twice-b", true), "out/list/files.txt is recorded, and the input stopped at export, on list's path, where the morphism has no product for it.\nIf the hypercase should run, fix the morphism or the input. If not, delete the file by hand; FIXTURE_UPDATE_GOLDEN=1 go test ./... leaves it in place.")
	s.hasSections(sheet, map[string]string{"out/export/go/error.txt": "export: line 1: unclosed quote\n", "out/export/go/outcome": "passed\n", "out/import/go/outcome": "stopped export\n", "out/list/go/files.txt": "1 files\nquote/A1 \"3\\n\"\n"}, "via/")

	s.edit(sheet, "export makes a product of the grid again", func(a *archive.Archive) {
		drop("flaws")(a)
		drop("in/export/error")(a)
	})
	b := s.run("b", "chain-twice-b", false)
	s.fails(b, "out/list/files.txt is recorded, and the morphism import, on list's path, has the committed outcome \"stopped export\", in out/import/outcome, which records that the input stopped at export.\nOnly the package that owns export runs it in a normal run, so this one can't tell what FIXTURE_UPDATE_GOLDEN=1 go test ./... does with list: a normal run reads export's committed outcome and product. Delete nothing by hand before it has run.")
	s.lacks(b, "export ran")
	s.edit(sheet, "export's error deleted by hand", drop("out/export/go/error.txt"))
	update()
	s.sameFiles(sheet, clean)
	s.done()
}

// TestChainTwiceStaleProduct: in a normal run, import runs on export's
// committed product, which may be stale, where the update reruns export and
// runs import on what it makes. So what the normal run finds wrong with
// import's hypercase may not be what the update finds: it says what the update
// does with import's hypercase, past export, of import's product, its files, its
// outcome and its error. Here export's committed product lacks the
// import/out/quote/A1 that export makes, so import makes no quote/A1; or
// has an import/error export doesn't make, so import errs on the grid. Each
// time the update reruns export, runs import as before, and changes
// nothing. When the input stops before import in the update, where export
// now errs on the grid, it removes import's product; when it writes nothing
// for export's hypercase, where export's test now fails, it writes nothing for
// import's either, and leaves the product.
func TestChainTwiceStaleProduct(t *testing.T) {
	t.Parallel()
	s := newSandbox(t, "chain-twice")
	const sheet = "testdata/grid/sheet.txtar"
	s.passes(s.update("chain-twice"))
	clean := s.filesOf(sheet)
	const reruns = "it reruns export, whose committed outcome and product a normal run reads"
	another := "FIXTURE_UPDATE_GOLDEN=1 go test ./... runs import on another value than this run: " + reruns + "."

	s.edit(sheet, "export's committed product lacks the import/out/quote/A1 export makes", drop("via/export/go/import/out/quote/A1"))
	r := s.normal("chain-twice")
	s.fails(r,
		"via/export/import/out/quote/A1 has no golden.",
		"via/import/quote/A1 is a file of import's committed product, which this run of import doesn't make.\n"+another+" Its run may still make the file: delete nothing by hand before it has run.")
	s.lacks(r, "fix import's jenny")
	s.passes(s.update("chain-twice"))
	s.sameFiles(sheet, clean)

	s.edit(sheet, "export's committed product has an import/error export doesn't make", insert("via/export/go/import/error", "stale\n", "via/export/go/import/out/"))
	r = s.normal("chain-twice")
	s.fails(r,
		"via/export/import/error is a file of export's committed product, which this run of export doesn't make.\nIf it should, fix export's jenny.",
		"import failed:\n  an error, and the input states none of unterminated: import: stale\n"+another+" Run it, fix what it reports, and read the diff before committing.",
		"via/import/quote/A1 is recorded, and import has no product for the input in this run.\n"+another+" Its run may still make the file: delete nothing by hand before it has run.")
	s.lacks(r, "Fix the code or the test", "fix import or the input", "If the change is intended")
	s.passes(s.update("chain-twice"))
	s.sameFiles(sheet, clean)

	s.edit(sheet, "export now errs on the grid, which says so, and import's committed product has a quote/Z9", func(a *archive.Archive) {
		insert("flaws", "unterminated\n", "in/")(a)
		insert("in/export/error", "line 1: unclosed quote\n", "in/export/out/")(a)
		insert("via/import/go/quote/Z9", "9\n", "out/")(a)
	})
	r = s.normal("chain-twice")
	s.fails(r,
		"import failed:\n  no error, and the input states one of unterminated\nFIXTURE_UPDATE_GOLDEN=1 go test ./... doesn't run import: "+reruns+", and the input stopped at export, on import's path, where the morphism has no product for it. Run it, fix what it reports, and read the diff before committing.",
		"via/import/quote/Z9 is a file of import's committed product, which this run of import doesn't make.\nFIXTURE_UPDATE_GOLDEN=1 go test ./... doesn't run import: "+reruns+", and the input stopped at export, on import's path, where the morphism has no product for it. It removes the file: read the diff before committing.",
		"out/list/files.txt differs (-golden +got):\n- 1 files\n+ 2 files\n  quote/A1 \"3\\n\"\n+ quote/Z9 \"9\\n\"\nFIXTURE_UPDATE_GOLDEN=1 go test ./... doesn't run list: "+reruns+", and the input stopped at export, on list's path, where the morphism has no product for it. Run it, fix what it reports, and read the diff before committing.")
	s.lacks(r, "Fix the code or the test")
	s.fails(s.update("chain-twice"), "out/list/files.txt is recorded, and the input stopped at export, on list's path, where the morphism has no product for it.")
	s.hasSections(sheet, map[string]string{"out/import/go/outcome": "stopped export\n"}, "via/")
	s.restore(sheet, clean, "restore it")

	s.edit(sheet, "export's test now fails on the grid, and import's committed product has a quote/Z9", func(a *archive.Archive) {
		insert("in/export/fail", "the generator's error\n", "in/export/out/")(a)
		insert("via/import/go/quote/Z9", "9\n", "out/")(a)
	})
	r = s.normal("chain-twice")
	s.fails(r, "via/import/quote/Z9 is a file of import's committed product, which this run of import doesn't make.\nFIXTURE_UPDATE_GOLDEN=1 go test ./... writes nothing for import: "+reruns+", and it writes nothing for the hypercase of the morphism export, on import's path. Fix what export's hypercase reports, and delete nothing by hand before FIXTURE_UPDATE_GOLDEN=1 go test ./... has run.")
	s.lacks(r, "which removes it")
	before := s.snapshot()
	s.fails(s.update("chain-twice"), "The hypercase of the morphism export, on import's path")
	s.unchanged(before)
	s.done()
}

// TestChainVariantAsUpdate: a normal run tells whether the update runs a
// hypercase before which it finds the input stopped, on a perturbation's
// variant, by staging the variant as the update does, on what the
// perturbation makes, where the normal run reads the committed inputs. Here
// louder's committed inputs differ from what it makes, each way: they have
// an import/error louder doesn't make, so the update runs list, before
// which the input stops at the committed error; or a stale delete hides
// the import/error louder makes, so the input stops before list in the
// update too, which writes the import/error.txt for which the normal run,
// on the committed inputs, finds no error.
func TestChainVariantAsUpdate(t *testing.T) {
	t.Parallel()
	s := newSandbox(t, "chain")
	s.passes(s.update("chain"))
	clean := s.filesOf(prices)

	s.edit(prices, "louder's committed inputs have an import/error louder doesn't make, and import's error is committed", func(a *archive.Archive) {
		insert("perturbation/louder/go/in/import/error", "line 1: unclosed quote\n", "perturbation/louder/go/in/import/out/")(a)
		insert("perturbation/louder/go/out/import/go/error.txt", "import: line 1: unclosed quote\n", "perturbation/louder/go/out/import/go/inputs")(a)
	})
	runs := "FIXTURE_UPDATE_GOLDEN=1 go test ./... runs list: it runs the variant on what louder makes now, where a normal run reads the variant's committed inputs, and it reruns import, whose committed outcome and product a normal run reads."
	// import runs on the committed inputs, and errs on them, where the
	// update runs it on what louder makes.
	runsImport := "FIXTURE_UPDATE_GOLDEN=1 go test ./... runs import on another value than this run: it runs the variant on what louder makes now, where a normal run reads the variant's committed inputs."
	s.fails(s.normal("chain"),
		"louder's variant of the base differs from its committed inputs:\nperturbation/louder/in/import/error is no longer made",
		"import failed:\n  an error, and the input states none of unterminated: import: line 1: unclosed quote\nThe variant states what louder gives, and each flaw it keeps that the base states. Here, that is nothing.\n"+runsImport+" Run it, fix what it reports, and read the diff before committing.",
		"perturbation/louder/via/import/quote/A1 is recorded, and import has no product for the input in this run.\n"+runsImport+" Its run may still make the file: delete nothing by hand before it has run.",
		"perturbation/louder/out/list/outcome differs (-golden +got):\n- passed\n+ stopped import\n"+runs+" What it writes for the hypercase, if anything, is its run's.",
		"perturbation/louder/out/list/files.txt is recorded, and the input stopped at import, on list's path, where the morphism has a committed error, perturbation/louder/out/import/error.txt, which a normal run reads.\n"+runs+" Delete nothing by hand before it has run.")
	s.edit(prices, "import's error deleted by hand", drop("perturbation/louder/go/out/import/go/error.txt"))
	s.passes(s.update("chain"))
	s.sameFiles(prices, clean)

	s.edit(prices, "import now errs on the base, which says so, and so louder's variant", func(a *archive.Archive) {
		insert("flaws", "unterminated\n", "in/")(a)
		insert("in/import/error", "line 2: unclosed quote\n", "in/import/out/")(a)
		insert("variant/doubled/flaws", "unterminated\n", "variant/doubled/in/")(a)
	})
	orphan := "perturbation/louder/out/list/files.txt is recorded, and the input stopped at import, on list's path, where the morphism "
	deleteByHand := "\nIf the hypercase should run, fix the morphism or louder's jenny, which makes the variant. If not, delete the file by hand; FIXTURE_UPDATE_GOLDEN=1 go test ./... leaves it in place."
	s.fails(s.update("chain"), orphan+"has no product for it."+deleteByHand)
	s.hasSections(prices, map[string]string{
		"perturbation/louder/go/out/import/go/error.txt": "import: line 2: unclosed quote\n",
		"perturbation/louder/go/out/import/go/outcome":   "passed\n",
		"perturbation/louder/go/out/list/go/outcome":     "stopped import\n",
	}, "perturbation/louder/go/delete", "perturbation/louder/go/in/import/error")
	s.edit(prices, "a stale delete hides the import/error louder makes", insert("perturbation/louder/go/delete", "import/error\n", "perturbation/louder/go/out/"))
	r := s.normal("chain")
	s.fails(r,
		"louder's variant of the base differs from its committed inputs:\nperturbation/louder/delete is no longer made",
		orphan+"has a committed error, perturbation/louder/out/import/error.txt, which a normal run reads."+deleteByHand,
		"import failed:\n  no error, and the input states one of unterminated\nThe variant states what louder gives, and each flaw it keeps that the base states. Here, that is unterminated.\n"+runsImport,
		"perturbation/louder/out/import/error.txt records an error, but the run has none.\n"+runsImport+" Its run may still write the file: delete nothing by hand before it has run.")
	s.lacks(r, "runs list")
	s.fails(s.update("chain"), orphan+"has no product for it."+deleteByHand)
	s.hasSections(prices, map[string]string{"perturbation/louder/go/out/import/go/error.txt": "import: line 2: unclosed quote\n"}, "perturbation/louder/go/delete")
	s.done()
}

// TestChainProbeAsUpdate: a normal run tells what the update does with a
// hypercase past a file morphism, before which it finds the input stopped or
// which it skips, by the test's probe too, on the value the update stages,
// and says it of the hypercase's outcome and its files. Here import's committed
// outcome or product is stale. import now makes evaluate/probe, so the
// update skips evaluate, and writes that outcome; or evaluate/probe-panic,
// so the update fails evaluate, whose probe panics, and writes nothing for
// it; or an evaluate/probe that gives no reason, or a reason of more than
// one line, so the update fails evaluate, and writes nothing for it. A
// stale evaluate/probe in the committed product skips evaluate in the
// normal run, or fails its probe there, and the update runs it; or, where
// import makes one too, it gives another reason than import's, and the
// update skips evaluate for import's, and writes that outcome.
func TestChainProbeAsUpdate(t *testing.T) {
	t.Parallel()
	s := newSandbox(t, "chain")
	s.passes(s.update("chain"))
	clean := s.filesOf(prices)
	const reruns = "it reruns import, whose committed outcome and product a normal run reads"

	s.edit(prices, "import's committed outcome is stale, and import now makes evaluate/probe", func(a *archive.Archive) {
		set("out/import/go/outcome", "panicked\n")(a)
		insert("in/import/out/evaluate/probe", "the script says evaluate is not for it\n", "in/import/out/quote/")(a)
	})
	const stopped = "the input stopped at import, on evaluate's path, where the morphism has the committed outcome \"panicked\", in out/import/outcome."
	skips := "FIXTURE_UPDATE_GOLDEN=1 go test ./... skips evaluate: " + reruns + ", and evaluate's probe says the input isn't for it: the script says evaluate is not for it"
	r := s.normal("chain")
	s.fails(r,
		"out/evaluate/outcome differs (-golden +got):\n- passed\n+ stopped import\n"+skips+"\nIt writes the outcome \"skipped the script says evaluate is not for it\", not this one.",
		"out/evaluate/values.txt is recorded, and "+stopped+"\n"+skips+"\nIf the suite should run on the input, fix the probe. If not, delete the file by hand; FIXTURE_UPDATE_GOLDEN=1 go test ./... leaves it in place.",
		"out/list/files.txt is recorded, and the input stopped at import, on list's path, where the morphism has the committed outcome \"panicked\", in out/import/outcome."+updateRuns("list", "import"))
	s.lacks(r, "runs evaluate")
	s.fails(s.update("chain"), "out/evaluate/values.txt is recorded, and evaluate's probe says the input isn't for it: the script says evaluate is not for it\nIf the suite should run on the input, fix the probe. If not, delete the file by hand; FIXTURE_UPDATE_GOLDEN=1 go test ./... leaves it in place.")
	s.hasSections(prices, map[string]string{"out/evaluate/go/outcome": "skipped the script says evaluate is not for it\n", "out/evaluate/go/values.txt": "a1 3\nb1 6\n"})
	s.restore(prices, clean, "restore it")

	s.edit(prices, "import's committed outcome is stale, and import now makes evaluate/probe-panic", func(a *archive.Archive) {
		set("out/import/go/outcome", "panicked\n")(a)
		insert("in/import/out/evaluate/probe-panic", "the probe gives up\n", "in/import/out/quote/")(a)
	})
	fails := "FIXTURE_UPDATE_GOLDEN=1 go test ./... fails evaluate: " + reruns + ", and evaluate's probe panics: the probe gives up. Fix the probe."
	r = s.normal("chain")
	s.fails(r,
		"out/evaluate/outcome differs (-golden +got):\n- passed\n+ stopped import\n"+fails+" It writes nothing for the hypercase.",
		"out/evaluate/values.txt is recorded, and "+stopped+"\n"+fails)
	s.lacks(r, "runs evaluate")
	s.fails(s.update("chain"), "evaluate's probe panicked: the probe gives up\nFix the probe.")
	s.hasSections(prices, map[string]string{"out/evaluate/go/outcome": "passed\n", "out/evaluate/go/values.txt": "a1 3\nb1 6\n"}, "out/evaluate/go/error.txt")
	s.restore(prices, clean, "restore it")

	// A probe that says no with no reason, or with one an outcome can't
	// hold, fails its hypercase, and the update writes nothing for it.
	for _, tt := range []struct{ what, probe, fault string }{
		{"no reason", "\n", "evaluate's probe says the input isn't for it, and gives no reason"},
		{"a reason an outcome can't hold", "one\ntwo\n", "evaluate's probe says the input isn't for it, with a reason an outcome can't hold: \"one\\ntwo\" can't be held in an outcome: it is one line, not empty, with no space at either end"},
	} {
		s.edit(prices, "import's committed outcome is stale, and import now makes an evaluate/probe that gives "+tt.what, func(a *archive.Archive) {
			set("out/import/go/outcome", "panicked\n")(a)
			insert("in/import/out/evaluate/probe", tt.probe, "in/import/out/quote/")(a)
		})
		fails := "FIXTURE_UPDATE_GOLDEN=1 go test ./... fails evaluate: " + reruns + ", and " + tt.fault + ". Fix the probe."
		r = s.normal("chain")
		s.fails(r,
			"out/evaluate/outcome differs (-golden +got):\n- passed\n+ stopped import\n"+fails+" It writes nothing for the hypercase.",
			"out/evaluate/values.txt is recorded, and "+stopped+"\n"+fails)
		s.lacks(r, "runs evaluate")
		s.fails(s.update("chain"), "evaluate's probe said the input isn't for it")
		s.hasSections(prices, map[string]string{"out/evaluate/go/outcome": "passed\n", "out/evaluate/go/values.txt": "a1 3\nb1 6\n"}, "out/evaluate/go/error.txt")
		s.restore(prices, clean, "restore it")
	}

	// A stale evaluate/probe in the committed product fails evaluate's
	// probe in the normal run, and the update runs evaluate.
	const badReason = "evaluate's probe said the input isn't for it, with a reason an outcome can't hold: \"one\\ntwo\" can't be held in an outcome: it is one line, not empty, with no space at either end."
	s.edit(prices, "import's committed product holds an evaluate/probe, which import doesn't make, with a reason an outcome can't hold", insert("via/import/go/evaluate/probe", "one\ntwo\n", "via/import/go/quote/"))
	r = s.normal("chain")
	s.fails(r,
		badReason+"\nFIXTURE_UPDATE_GOLDEN=1 go test ./... runs evaluate: "+reruns+". What it writes for the hypercase, if anything, is its run's.",
		"out/evaluate/values.txt is recorded, and evaluate's probe says the input isn't for it, with a reason an outcome can't hold: \"one\\ntwo\" can't be held in an outcome: it is one line, not empty, with no space at either end.\nFIXTURE_UPDATE_GOLDEN=1 go test ./... runs evaluate: "+reruns+". Delete nothing by hand before it has run.")
	s.lacks(r, "An update writes nothing for this hypercase")
	s.passes(s.update("chain"))
	s.sameFiles(prices, clean)
	s.edit(prices, "import's committed product holds an empty evaluate/probe, which import doesn't make, and evaluate's hypercase has no values.txt", func(a *archive.Archive) {
		insert("via/import/go/evaluate/probe", "\n", "via/import/go/quote/")(a)
		drop("out/evaluate/go/values.txt")(a)
	})
	r = s.normal("chain")
	s.fails(r, "evaluate's probe said the input isn't for it, and gave no reason.\nFIXTURE_UPDATE_GOLDEN=1 go test ./... runs evaluate: "+reruns+". What it writes for the hypercase, if anything, is its run's.")
	s.passes(s.update("chain"))
	s.sameFiles(prices, clean)
	// Where the update's probe fails the same way, it writes nothing for
	// the hypercase, as the normal run says.
	s.edit(prices, "import makes the evaluate/probe its committed product holds, with a reason an outcome can't hold", func(a *archive.Archive) {
		insert("in/import/out/evaluate/probe", "one\ntwo\n", "in/import/out/quote/")(a)
		insert("via/import/go/evaluate/probe", "one\ntwo\n", "via/import/go/quote/")(a)
	})
	r = s.normal("chain")
	s.fails(r, badReason+"\nFix the probe. An update writes nothing for this hypercase.")
	s.lacks(r, "runs evaluate")
	s.restore(prices, clean, "restore it")

	s.edit(prices, "import's committed product holds an evaluate/probe import doesn't make", insert("via/import/go/evaluate/probe", "a stale reason\n", "via/import/go/quote/"))
	runs := "FIXTURE_UPDATE_GOLDEN=1 go test ./... runs evaluate: " + reruns + "."
	r = s.normal("chain")
	s.fails(r,
		"via/import/evaluate/probe is a file of import's committed product, which this run of import doesn't make.",
		"out/evaluate/outcome differs (-golden +got):\n- passed\n+ skipped a stale reason\n"+runs+" What it writes for the hypercase, if anything, is its run's.",
		"out/evaluate/values.txt is recorded, and evaluate's probe says the input isn't for it: a stale reason\n"+runs+" Delete nothing by hand before it has run.")
	s.lacks(r, "delete the file by hand")
	s.passes(s.update("chain"))
	s.sameFiles(prices, clean)

	s.edit(prices, "import now makes evaluate/probe, and evaluate's hypercases have no values.txt or inputs", func(a *archive.Archive) {
		insert("in/import/out/evaluate/probe", "the new reason\n", "in/import/out/quote/")(a)
		for _, tree := range []string{"", "variant/doubled/", "perturbation/louder/go/"} {
			drop(tree + "out/evaluate/go/values.txt")(a)
			drop(tree + "out/evaluate/go/inputs")(a)
		}
	})
	s.passes(s.update("chain"))
	s.hasSections(prices, map[string]string{"out/evaluate/go/outcome": "skipped the new reason\n", "via/import/go/evaluate/probe": "the new reason\n"})
	probed := s.filesOf(prices)
	s.edit(prices, "import's committed product gives evaluate/probe another reason", set("via/import/go/evaluate/probe", "a stale reason\n"))
	r = s.normal("chain")
	s.fails(r, "out/evaluate/outcome differs (-golden +got):\n- skipped the new reason\n+ skipped a stale reason\nFIXTURE_UPDATE_GOLDEN=1 go test ./... skips evaluate: "+reruns+", and evaluate's probe says the input isn't for it: the new reason\nIt writes the outcome \"skipped the new reason\", not this one.")
	s.lacks(r, "+ skipped a stale reason\nIf the change is intended")
	s.passes(s.update("chain"))
	s.sameFiles(prices, probed)
	s.done()
}

// TestChainOutcomeAsUpdate: when a normal run finds the input stopped
// before a hypercase past a file morphism, and in the update it stops at
// another morphism, the normal run says what outcome the update writes.
// When the update runs the hypercase, it says that what the update writes is the
// run's, which may be nothing. Here import's committed outcome is stale,
// and import now makes a script on which resolve errs; or import's test now
// fails, so the update writes nothing for import's hypercase, nor for list's
// past it; or import makes a script on which evaluate's test fails, so the
// update writes nothing for evaluate's hypercase.
func TestChainOutcomeAsUpdate(t *testing.T) {
	t.Parallel()
	s := newSandbox(t, "chain")
	s.passes(s.update("chain"))
	const names = "testdata/export/names.txtar"
	const reruns = "it reruns import, whose committed outcome and product a normal run reads"
	clean := s.filesOf(names)

	s.edit(names, "import's committed outcome is stale, import now makes a script with a cycle, which the export states, and evaluate's inputs, which its stopped hypercase won't have, is deleted", func(a *archive.Archive) {
		set("out/import/go/outcome", "panicked\n")(a)
		drop("out/evaluate/go/inputs")(a)
		insert("flaws", "circular\n", "in/")(a)
		insert("in/import/out/resolve/error", "A1 -> A1: cycle\n", "out/")(a)
	})
	r := s.normal("chain")
	s.fails(r, "out/evaluate/outcome differs (-golden +got):\n- passed\n+ stopped import\nFIXTURE_UPDATE_GOLDEN=1 go test ./... doesn't run evaluate: "+reruns+", and the input stopped at resolve, on evaluate's path, where the morphism has no product for it. It writes the outcome \"stopped resolve\", not this one.")
	s.lacks(r, "runs evaluate")
	s.passes(s.update("chain"))
	s.hasSections(names, map[string]string{"out/evaluate/go/outcome": "stopped resolve\n", "out/resolve/go/outcome": "passed\n"})
	s.restore(names, clean, "restore it")

	s.edit(names, "import's committed outcome is stale, and import's test now fails on names", func(a *archive.Archive) {
		set("out/import/go/outcome", "panicked\n")(a)
		insert("in/import/fail", "the generator's error\n", "via/")(a)
	})
	nothing := "FIXTURE_UPDATE_GOLDEN=1 go test ./... writes nothing for list: " + reruns + ", and it writes nothing for the hypercase of the morphism import, on list's path."
	r = s.normal("chain")
	s.fails(r,
		"out/list/outcome differs (-golden +got):\n- passed\n+ stopped import\n"+nothing+" Fix what import's hypercase reports.",
		"out/list/files.txt is recorded, and the input stopped at import, on list's path, where the morphism has the committed outcome \"panicked\", in out/import/outcome.\n"+nothing+" Fix what import's hypercase reports, and delete nothing by hand before FIXTURE_UPDATE_GOLDEN=1 go test ./... has run.")
	s.lacks(r, "runs list")
	before := s.snapshot()
	s.fails(s.update("chain"), listHeldBack)
	s.unchanged(before)
	s.restore(names, clean, "restore it")

	s.edit(prices, "import's committed outcome is stale, and import now makes a script on which evaluate's test fails", func(a *archive.Archive) {
		set("out/import/go/outcome", "panicked\n")(a)
		insert("in/import/out/evaluate/fatal", "evaluate gives up\n", "in/import/out/quote/")(a)
	})
	s.fails(s.normal("chain"), "out/evaluate/outcome differs (-golden +got):\n- passed\n+ stopped import\nFIXTURE_UPDATE_GOLDEN=1 go test ./... runs evaluate: "+reruns+". What it writes for the hypercase, if anything, is its run's.")
	s.fails(s.update("chain"), "evaluate failed:\n  evaluate gives up\nFix the code or the test. An update writes nothing for this hypercase.")
	s.hasSections(prices, map[string]string{"out/import/go/outcome": "passed\n", "out/evaluate/go/outcome": "passed\n", "out/evaluate/go/values.txt": "a1 3\nb1 6\n"})
	s.done()
}

// TestChainOrphanAsUpdate: a hypercase past a file morphism that runs on a
// stale committed product, and no longer produces a file it commits, may
// write it in the update, which runs the hypercase on what the morphism makes:
// the normal run says to delete nothing by hand. When the committed product
// is what the morphism makes, the update's run is this run, and the file
// is an orphan.
func TestChainOrphanAsUpdate(t *testing.T) {
	t.Parallel()
	s := newSandbox(t, "chain")
	s.passes(s.update("chain"))
	clean := s.filesOf(prices)

	s.edit(prices, "import's committed product lacks evaluate/out/values.txt, which import makes", drop("via/import/go/evaluate/out/values.txt"))
	r := s.normal("chain")
	s.fails(r,
		"via/import/evaluate/out/values.txt has no golden.",
		"out/evaluate/values.txt is an output the run no longer produces.\nFIXTURE_UPDATE_GOLDEN=1 go test ./... runs evaluate on another value than this run: it reruns import, whose committed outcome and product a normal run reads. Its run may still write the file: delete nothing by hand before it has run.")
	s.lacks(r, "delete the file by hand")
	s.passes(s.update("chain"))
	s.sameFiles(prices, clean)

	s.edit(prices, "evaluate's hypercase commits a file evaluate doesn't make", insert("out/evaluate/go/stray.txt", "a stray\n", "out/evaluate/go/values.txt"))
	orphan := "out/evaluate/stray.txt is an output the run no longer produces.\nIf the run should still write it, fix the code. If not, delete the file by hand; FIXTURE_UPDATE_GOLDEN=1 go test ./... leaves it in place."
	r = s.normal("chain")
	s.fails(r, orphan)
	s.lacks(r, "runs evaluate on another value")
	s.fails(s.update("chain"), orphan)
	s.hasSections(prices, map[string]string{"out/evaluate/go/stray.txt": "a stray\n"})
	s.done()
}

// TestChainMorphismNowErrs: an update removes the product of a morphism
// that now errs, where the input stops before the hypercases past it, their
// committed files orphans that it leaves. A committed product beside an
// error fails the morphism's test.
func TestChainMorphismNowErrs(t *testing.T) {
	t.Parallel()
	s := newSandbox(t, "chain")
	s.passes(s.update("chain"))
	s.edit(names, "import now errs on names, which says so", func(a *archive.Archive) {
		insert("flaws", "unterminated\n", "in/")(a)
		insert("in/import/error", "line 2: unclosed quote\n", "in/import/out/")(a)
	})
	orphan := "out/list/files.txt is recorded, and the input stopped at import, on list's path, where the morphism "
	u := s.update("chain")
	s.fails(u, orphan+"has no product for it.\nIf the hypercase should run, fix the morphism or the input. If not, delete the file by hand; FIXTURE_UPDATE_GOLDEN=1 go test ./... leaves it in place.")
	s.catInput(names)
	s.hasSections(names, map[string]string{
		"out/import/go/error.txt": "import: line 2: unclosed quote\n",
		"out/list/go/outcome":     "stopped import\n",
		"out/list/go/files.txt":   "3 files\n",
	}, "via/")
	// The committed error is what import does now, so the files of the
	// hypercases past it are orphans, in a normal run as in the update.
	s.fails(s.normal("chain"), orphan+"has a committed error, out/import/error.txt, which a normal run reads.\nIf the hypercase should run, fix the morphism or the input. If not, delete the file by hand; FIXTURE_UPDATE_GOLDEN=1 go test ./... leaves it in place.")

	s.edit(names, "a product beside the error", insert("via/import/go/inputs/x", "a tree named inputs\n", "out/"))
	r := s.normal("chain")
	s.fails(r, "via/import/inputs/x is recorded, and import has no product for the input in this run.\nIf it should make one, fix import or the input. If not, run FIXTURE_UPDATE_GOLDEN=1 go test ./..., which removes it, and read the diff before committing.", orphan)
	s.fails(s.update("chain"), orphan)
	s.hasSections(names, map[string]string{}, "via/")
	s.done()
}

// TestChainInputFault: a file morphism that returns a decl.InputFault fails
// its hypercase with the note that the input can't be judged, as a suite's
// test that writes one does, and the update writes nothing for it: no
// outcome and no product. The hypercases past it are those past any
// morphism whose hypercase the update doesn't write: a normal run says the
// update writes nothing for them, and the update runs none of them. An
// export whose committed product and outcome are from before the fault
// keeps them, and a normal run runs the hypercases past the morphism on
// them. A fault joined with another error is the input's fault as a whole:
// the note quotes both, and the other error is judged by no flaw.
func TestChainInputFault(t *testing.T) {
	t.Parallel()
	s := newSandbox(t, "chain")
	s.passes(s.update("chain"))
	const (
		unread   = "testdata/export/unread.txtar"
		about    = "export/unread: import finds no sheet/ tree in the export, which no flaw states.\n"
		fault    = "import: Imports the export as a script, as its import/ tree says.\nimport says the input can't be judged: import: the export has no sheet/ tree\nFix the input. An update writes nothing for this hypercase."
		list     = "list: Lists the files of the script's input view, with their bytes.\n"
		unknown  = "out/list/outcome has no golden.\nFIXTURE_UPDATE_GOLDEN=1 go test ./... writes nothing for list: it reruns import, whose committed outcome and product a normal run reads, and it writes nothing for the hypercase of the morphism import, on list's path. Fix what import's hypercase reports."
		heldBack = "The hypercase of the morphism import, on list's path, has a problem, which that hypercase reports, in the package that owns it. A normal run reads the committed product and outcome of import, so this hypercase runs nothing.\nFix what import's hypercase reports. An update writes nothing for the hypercase of the morphism import, on list's path, nor for this hypercase."
	)
	s.write(unread, []byte("import finds no sheet/ tree in the export, which no flaw states.\n-- in/import/input-fault --\nthe export has no sheet/ tree\n"), "an export import can't judge")
	s.fails(s.normal("chain"), about+fault, about+list+unknown)
	s.fails(s.update("chain"), about+fault, about+list+heldBack)
	s.catInput(unread)
	for _, sec := range s.merged(unread).Sections {
		if strings.HasPrefix(sec.Name, "out/") || strings.HasPrefix(sec.Name, "via/") {
			t.Errorf("%s holds %s, which the update should not write", unread, sec.Name)
		}
	}

	const joined = "testdata/export/joined.txtar"
	aboutJoined := "export/joined: import finds an unclosed quote and no sheet/ tree in the export, and returns both errors, joined, which no flaw states.\n"
	s.write(joined, []byte(aboutJoined[len("export/joined: "):]+"-- in/import/error --\nthe export holds an unclosed quote\n-- in/import/input-fault --\nthe export has no sheet/ tree\n"), "an export import errs on and can't judge")
	joinedFault := "import says the input can't be judged: import: the export holds an unclosed quote\n  the export has no sheet/ tree\nFix the input. An update writes nothing for this hypercase."
	s.fails(s.normal("chain"), aboutJoined+"import: Imports the export as a script, as its import/ tree says.\n"+joinedFault)
	s.fails(s.update("chain"), aboutJoined+"import: Imports the export as a script, as its import/ tree says.\n"+joinedFault)
	s.catInput(joined)
	for _, sec := range s.merged(joined).Sections {
		if strings.HasPrefix(sec.Name, "out/") || strings.HasPrefix(sec.Name, "via/") {
			t.Errorf("%s holds %s, which the update should not write", joined, sec.Name)
		}
	}

	const empty = "testdata/export/empty.txtar"
	aboutEmpty := "export/empty: import makes no file of this export, so its product is empty, and list reads an empty view.\n"
	s.edit(empty, "import now can't judge empty", insert("in/import/input-fault", "the export has no sheet/ tree\n", ""))
	before := s.snapshot()
	r := s.normal("chain")
	s.fails(r, aboutEmpty+fault)
	s.contains(r, "--- PASS: TestCorpus/export/empty/list")
	s.fails(s.update("chain"), aboutEmpty+fault, aboutEmpty+list+heldBack)
	s.unchanged(before)
	s.done()
}

// TestChainSharedInputFault: a package that uses a file morphism it doesn't
// own judges the morphism's hypercase under a bare Project, whose verdict
// an input's fault leaves unwritable, as the owner's is, so its update
// writes none of the hypercases past the morphism, as the owner's doesn't,
// even where the input states the flaw the morphism reads.
func TestChainSharedInputFault(t *testing.T) {
	t.Parallel()
	s := newSandbox(t, "chain-shared")
	for _, r := range s.parallel(childRun{"", "chain-a", true}, childRun{"b", "chain-b", true}) {
		s.passes(r)
	}
	const about = "export/unread: import finds no sheet/ tree in the export, which states unterminated, the flaw import reads.\n"
	s.write("testdata/export/unread.txtar", []byte("import finds no sheet/ tree in the export, which states unterminated, the flaw import reads.\n-- flaws --\nunterminated\n-- in/import/input-fault --\nthe export has no sheet/ tree\n"), "an export import can't judge")
	s.write("testdata/hypercase/go/b/export/unread.hypercase/perturbation/louder/declined", []byte("the export makes no output of evaluate\n"), "louder declines it")
	before := s.snapshot()
	s.fails(s.run("b", "chain-b", true), about+"list: Lists the files of the script's input view, with their bytes.\nThe hypercase of the morphism import, on list's path, has a problem, which that hypercase reports, in the package that owns it.")
	s.fails(s.update("chain-a"), about+"import: Imports the export as a script, as its import/ tree says.\nimport says the input can't be judged: import: the export has no sheet/ tree")
	s.unchanged(before)
	s.done()
}

// TestChainDeclined: a perturbation that now declines a base has no variant,
// so import's owner's update removes the variant's product, which a normal
// run fails, as louder's owner's does its inputs.
func TestChainDeclined(t *testing.T) {
	t.Parallel()
	s := newSandbox(t, "chain")
	s.passes(s.update("chain"))
	s.edit(prices, "the base makes no output of evaluate, so louder declines it", drop("in/import/out/evaluate/"))
	s.fails(s.normal("chain"), "perturbation/louder/via/import/quote/A1 is recorded, and louder declines the base: the export makes no output of evaluate\nRun FIXTURE_UPDATE_GOLDEN=1 go test ./..., which removes it, and read the diff before committing.")
	s.fails(s.update("chain"), "perturbation/louder/out/evaluate/values.txt is recorded, and louder declines the base: the export makes no output of evaluate")
	s.hasSections(prices, map[string]string{"perturbation/louder/go/out/evaluate/go/values.txt": "A1 3\nB1 6\n"}, "perturbation/louder/go/via/", "perturbation/louder/go/in/")
	s.done()
}

// TestChainKnownGap: a gap that marks a file morphism's hypercase marks its
// product with its files. No update writes either; one whose product
// changed writes the hypercases past it from the new product, which then fail
// in normal runs until the known gap is resolved. Here import's test
// fails on names, which has no variant, where a file of the product
// contains "not an error".
func TestChainKnownGap(t *testing.T) {
	t.Parallel()
	s := newSandbox(t, "chain")
	const gapText = "import/go The importer names a file error.txt. Waits on sheets#9."
	s.edit(names, "a gap marks import's hypercase, whose test fails on names", func(a *archive.Archive) {
		insert("gaps", gapText+"\n", "in/")(a)
		insert("in/import/fail-on", "not an error\n", "in/import/out/")(a)
	})
	s.passes(s.update("chain"))
	s.hasSections(names, map[string]string{"out/import/go/failure": "names/error.txt contains not an error\n", "out/import/go/outcome": "failed\n"})
	s.passes(s.normal("chain"))
	marked := s.filesOf(names)
	s.passes(s.update("chain"))
	s.sameFiles(names, marked)

	s.edit(names, "import makes other bytes", set("in/import/out/inputs/x", "another tree named inputs\n"))
	changed := "gaps, line 1, marks the hypercase: \"" + gapText + "\"\nIts committed files record today's behavior, and the run now produces different ones:\nvia/import/inputs/x differs (-committed +got):\n- a tree named inputs\n+ another tree named inputs\nThe hypercases past import fail in normal runs until the known gap is resolved: an update writes them from what import makes now, and leaves the hypercase's committed outcome and product in place, which a normal run reads.\nIf the gap is closed, remove the line. If the wrong behavior changed shape, delete the hypercase's files and its product, under out/import/ and via/import/."
	n := s.normal("chain")
	s.fails(n, changed)
	s.contains(n, "--- PASS: TestCorpus/export/names/list")
	s.fails(s.update("chain"), changed)
	s.hasSections(names, map[string]string{
		"via/import/go/inputs/x": "a tree named inputs\n",
		"out/list/go/files.txt":  "3 files\ninputs/x \"another tree named inputs\\n\"\n",
	})
	s.fails(s.normal("chain"), changed, "--- FAIL: TestCorpus/export/names/list", "out/list/files.txt differs (-golden +got):\n  3 files\n- inputs/x \"another tree named inputs\\n\"\n+ inputs/x \"a tree named inputs\\n\"")

	s.edit(names, "the gap is closed", func(a *archive.Archive) {
		drop("gaps")(a)
		drop("in/import/fail-on")(a)
	})
	s.passes(s.update("chain"))
	s.hasSections(names, map[string]string{
		"via/import/go/inputs/x": "another tree named inputs\n",
		"out/list/go/files.txt":  "3 files\ninputs/x \"another tree named inputs\\n\"\n",
		"out/import/go/outcome":  "passed\n",
	}, "out/import/go/failure")
	s.passes(s.normal("chain"))
	s.done()
}

// TestChainKnownGapOutcome: the hypercases past a file morphism's known gap
// part from normal runs whenever the morphism newly has a product or newly
// has none, as they do when its product changes: an update writes them from
// what the morphism does now, and a normal run reads what the hypercase
// commits. empty's product is empty, so only the morphism's error tells
// the two apart, in either direction. import's test fails on empty either
// way, through its import/errorf.
func TestChainKnownGapOutcome(t *testing.T) {
	t.Parallel()
	const empty = "testdata/export/empty.txtar"
	const note = "The hypercases past import fail in normal runs until the known gap is resolved: an update writes them from what import makes now, and leaves the hypercase's committed outcome and product in place, which a normal run reads."
	markGap := func(a *archive.Archive) {
		insert("gaps", "import/go The importer misreads quoted fields. Waits on sheets#9.\n", "in/")(a)
		insert("in/import/errorf", "the importer misreads quoted fields\n", "in/import/note")(a)
	}
	errs := func(a *archive.Archive) {
		insert("flaws", "unterminated\n", "in/")(a)
		insert("in/import/error", "line 1: unclosed quote\n", "in/import/errorf")(a)
	}

	t.Run("a product to an error", func(t *testing.T) {
		t.Parallel()
		s := newSandbox(t, "chain")
		s.edit(empty, "a gap marks import's hypercase, whose test fails on empty", markGap)
		s.passes(s.update("chain"))
		s.hasSections(empty, map[string]string{"out/import/go/failure": "the importer misreads quoted fields\n", "out/import/go/outcome": "failed\n", "out/list/go/outcome": "passed\n"})
		s.passes(s.normal("chain"))
		s.edit(empty, "import now errs on empty, which says so", errs)
		s.fails(s.normal("chain"), "out/import/error.txt is new\nout/import/inputs differs (-committed +got):\n+ error.txt", note)
		s.fails(s.update("chain"), note)
		s.hasSections(empty, map[string]string{"out/import/go/outcome": "failed\n", "out/list/go/outcome": "stopped import\n"}, "out/import/go/error.txt")
		s.fails(s.normal("chain"), note, "--- FAIL: TestCorpus/export/empty/list")
		s.done()
	})

	t.Run("an error to a product", func(t *testing.T) {
		t.Parallel()
		s := newSandbox(t, "chain")
		s.edit(empty, "a gap marks import's hypercase, whose test fails on empty, on which import errs, as it says", func(a *archive.Archive) {
			markGap(a)
			errs(a)
		})
		s.passes(s.update("chain"))
		s.hasSections(empty, map[string]string{"out/import/go/error.txt": "import: line 1: unclosed quote\n", "out/import/go/outcome": "failed\n", "out/list/go/outcome": "stopped import\n"})
		s.passes(s.normal("chain"))
		s.edit(empty, "import makes an empty product of empty again, which says nothing", func(a *archive.Archive) {
			drop("flaws")(a)
			a.Sections = slices.DeleteFunc(a.Sections, func(sec archive.Section) bool { return sec.Name == "in/import/error" })
		})
		s.fails(s.normal("chain"), note)
		s.fails(s.update("chain"), note)
		s.hasSections(empty, map[string]string{"out/import/go/error.txt": "import: line 1: unclosed quote\n", "out/import/go/outcome": "failed\n", "out/list/go/outcome": "passed\n"})
		s.fails(s.normal("chain"), note, "--- FAIL: TestCorpus/export/empty/list")
		s.done()
	})
}

// TestChainRenderError: past a file morphism, RenderError receives the
// morphism's product as the view: the one it makes in an update, and the
// one committed in a normal run.
func TestChainRenderError(t *testing.T) {
	t.Parallel()
	s := newSandbox(t, "chain-render")
	quoted := "testdata/export/quoted.txtar"
	s.passes(s.update("chain-render"))
	s.hasSections(quoted, map[string]string{"out/resolve/go/error.txt": "rendered: A1 -> A1: cycle\n  quote: the product's text\n"})
	s.passes(s.normal("chain-render"))
	s.edit(quoted, "the committed product's text differs", set("via/import/go/quote/text", "the committed text\n"))
	s.fails(s.normal("chain-render"), "out/resolve/error.txt differs (-golden +got):\nrendered: A1 -> A1: cycle\n-   quote: the product's text\n+   quote: the committed text")
	s.done()
}

// TestChainHeldBack: an update writes the hypercases past a file morphism only
// when it writes the morphism's hypercase, since a normal run reads what that
// hypercase commits. Here import now errs on quoted, and the renderer panics on
// its error, so no update writes import's hypercase, and its committed product
// and outcome stay: the hypercases past it run nothing, and the update writes
// nothing for them.
func TestChainHeldBack(t *testing.T) {
	t.Parallel()
	s := newSandbox(t, "chain-render")
	quoted := "testdata/export/quoted.txtar"
	s.passes(s.update("chain-render"))
	s.edit(quoted, "import now errs on quoted, which says so, and the renderer panics on its error", func(a *archive.Archive) {
		set("flaws", "circular\nunterminated\n")(a)
		insert("in/import/error", "line 1: unclosed quote\n", "in/quote/")(a)
		insert("in/render/panic", "the renderer panicked\n", "via/")(a)
	})
	before := s.snapshot()
	u := s.update("chain-render")
	s.fails(u, "The project's RenderError panicked on import's error: the renderer panicked\nFix RenderError. An update writes nothing for this hypercase.")
	for _, test := range []string{"evaluate", "parse", "resolve"} {
		s.fails(u, "The hypercase of the morphism import, on "+test+"'s path, has a problem, which that hypercase reports, in the package that owns it. A normal run reads the committed product and outcome of import, so this hypercase runs nothing.\nFix what import's hypercase reports.")
	}
	s.unchanged(before)
	s.done()
}

// TestChainKnownGapUnwritable: a file morphism's known gap whose run
// differs, and that an update couldn't write even with no gap, keeps the
// update from writing the hypercases past it, so it doesn't say an update writes
// them.
func TestChainKnownGapUnwritable(t *testing.T) {
	t.Parallel()
	s := newSandbox(t, "chain-render")
	quoted := "testdata/export/quoted.txtar"
	s.passes(s.update("chain-render"))
	s.edit(quoted, "a gap marks import's hypercase, import now errs on quoted, and the renderer panics on its error", func(a *archive.Archive) {
		insert("gaps", "import/go The importer reads quoted fields. Waits on sheets#9.\n", "in/")(a)
		insert("in/import/error", "line 1: unclosed quote\n", "in/quote/")(a)
		insert("in/render/panic", "the renderer panicked\n", "via/")(a)
	})
	before := s.snapshot()
	u := s.update("chain-render")
	s.fails(u, "via/import/resolve/error is no longer produced\nFix the problems above. An update writes nothing for this hypercase, as a gap marks it while it has committed files.",
		"The hypercase of the morphism import, on parse's path")
	s.lacks(u, "The hypercases past import fail in normal runs")
	s.unchanged(before)
	s.done()
}

// TestChainTwoPaths: from a format, a path through a file morphism
// counts, so a second path to a type a test consumes fails the run
// before any hypercase runs.
func TestChainTwoPaths(t *testing.T) {
	t.Parallel()
	s := newSandbox(t, "chain")
	r := s.normal("chain-two-paths")
	s.fails(r, "from the format hypercase_test.Export, of testdata/export/, *hypercase_test.Parsed, which the suite print consumes, is reached by 2 paths:\n  hypercase_test.Export → import → hypercase_test.Script → parse → *hypercase_test.Parsed\n  hypercase_test.Export → import-parse → *hypercase_test.Parsed",
		"No test runs until each type a test consumes is reached by one path.")
	s.lacks(r, "--- PASS: TestCorpus/", "--- FAIL: TestCorpus/export/")
	s.done()
}

// TestChainProductProblems: a product no harness directory can keep fails
// the morphism's hypercase, naming the file. A normal run's hypercases past the
// morphism read the committed product still; an update writes nothing for
// the morphism, nor for the hypercases past it, which fail.
func TestChainProductProblems(t *testing.T) {
	t.Parallel()
	s := newSandbox(t, "chain")
	s.passes(s.update("chain"))
	clean := s.filesOf(names)
	for _, tt := range []struct{ why, section, want string }{
		{"an undeclared file", "in/import/out/stray/x", "via/import/stray/x is not declared.\nDeclare it in import's Product, with a description, or fix import's jenny. An update writes nothing for this hypercase."},
		{"a file in the tree params", "in/import/out/params/x", "via/import/params/x: the tree name params is reserved in every input view, a product's included.\nFix import's jenny: what it makes is its product's input view, with the trees as its top-level directories. An update writes nothing for this hypercase."},
		{"a file outside any tree", "in/import/out/x", "via/import/x: a product's file belongs in a tree, as via/import/<tree>/<file>.\nFix import's jenny"},
		{"a file below a file", "in/import/nest/quote/x", "via/import/quote/x: it is also the directory of via/import/quote/x/below.\nFix import's jenny"},
	} {
		s.edit(names, "import makes "+tt.why, insert(tt.section, "x\n", "via/"))
		n := s.normal("chain")
		s.fails(n, "--- FAIL: TestCorpus/export/names/import", tt.want)
		s.contains(n, "--- PASS: TestCorpus/export/names/list")
		before := s.snapshot()
		s.fails(s.update("chain"), tt.want, listHeldBack)
		s.unchanged(before)
		s.restore(names, clean, "restore it")
	}
	s.done()
}

// TestChainProductOddNames: an update writes a product file whose name
// ends in a space, and a normal run passes then. It refuses one with a
// newline in its name, which no packed file can have as a member's name,
// naming the file quoted, and writes nothing for import's hypercase, nor for
// the hypercases past it.
func TestChainProductOddNames(t *testing.T) {
	t.Parallel()
	s := newSandbox(t, "chain")
	s.passes(s.update("chain"))
	clean := s.filesOf(names)
	s.edit(names, "import makes a name with a space after it", insert("in/import/space/quote/x", "x\n", "via/"))
	s.passes(s.update("chain"))
	s.bytesAre(harnessDir(".")+"export/names.hypercase/via/import/quote/x ", "x\n")
	s.passes(s.normal("chain"))
	s.restore(names, clean, "restore it")
	s.edit(names, "import makes a name with a newline", insert("in/import/newline/quote/x", "x\n", "via/"))
	before := s.snapshot()
	s.fails(s.update("chain"), `"via/import/quote/x\nx": a packed file can't have a member of that name: it has a newline, which would end the member's header.`+"\nFix import's jenny", listHeldBack)
	s.unchanged(before)
	s.done()
}

// listHeldBack is how an update fails names' list, which it holds back
// when it writes nothing for import's hypercase.
const listHeldBack = "export/names: import makes files named as a hypercase's own files are, which list reads.\nlist: Lists the files of the script's input view, with their bytes.\nThe hypercase of the morphism import, on list's path, has a problem, which that hypercase reports, in the package that owns it. A normal run reads the committed product and outcome of import, so this hypercase runs nothing.\nFix what import's hypercase reports."

// TestChainJennyFaults: a file morphism's jenny faults where its own check
// fails, as on two files at one path, or at paths that differ only by
// case, and where the Run returns files jenny refuses, as a tree that
// fails to render. A fault fails the morphism's hypercase whatever its test
// decides, and an update writes nothing for the hypercase, nor for the hypercases
// past it. An error the generator returns is no fault: it means only that
// the input has no product, and the test judges it.
func TestChainJennyFaults(t *testing.T) {
	t.Parallel()
	s := newSandbox(t, "chain")
	s.passes(s.update("chain"))
	clean := s.filesOf(names)
	check := "jenny's own check import failed on the input:\n  multiple files at path quote/x from jennies: 'import', 'import'\nFix the jenny pipeline. An update writes nothing for this hypercase."
	for _, tt := range []struct {
		why, section string
		errs         bool // jenny returns an error, which names states
		want         string
	}{
		{"two files at one path", "in/import/dup/quote/x", true, check},
		{"two files whose paths differ only by case", "in/import/case/quote/x", true, check},
		{"a tree that fails to render", "in/import/render/quote/x", false, "import's Run returned files that jenny refuses:\n  rendering quote/x from \"import\" failed: the tree won't render\nFix import's jenny pipeline. An update writes nothing for this hypercase."},
	} {
		s.edit(names, "import makes "+tt.why, func(a *archive.Archive) {
			if tt.errs {
				insert("flaws", "unterminated\n", "in/")(a)
			}
			insert(tt.section, "the generator's error\n", "via/")(a)
		})
		n := s.normal("chain")
		s.fails(n, "--- FAIL: TestCorpus/export/names/import", tt.want)
		s.lacks(n, "import failed:")
		s.contains(n, "--- PASS: TestCorpus/export/names/list")
		before := s.snapshot()
		s.fails(s.update("chain"), tt.want, listHeldBack)
		s.unchanged(before)
		s.restore(names, clean, "restore it")
	}
	// Errors the generator returns, joined, are the input's having no
	// product, which import's test expects where the input states
	// unterminated.
	s.edit(names, "names states unterminated, and import errs on it with two errors, joined", func(a *archive.Archive) {
		insert("flaws", "unterminated\n", "in/")(a)
		insert("in/import/error", "line 2: unclosed quote\n", "via/")(a)
		insert("in/import/fail", "the generator's error\n", "via/")(a)
	})
	s.fails(s.update("chain"), "out/list/files.txt is recorded, and the input stopped at import, on list's path, where the morphism has no product for it.")
	s.hasSections(names, map[string]string{"out/import/go/error.txt": "import: line 2: unclosed quote\nthe generator's error\n", "out/import/go/outcome": "passed\n"}, "via/")
	s.done()
}

// TestChainCodesThroughJenny: a file morphism's error is the one its
// generator returned, through the jenny's own wrapping, so the project's
// Codes finds it with errors.As.
func TestChainCodesThroughJenny(t *testing.T) {
	t.Parallel()
	s := newSandbox(t, "chain")
	coded := "testdata/export/coded.txtar"
	s.write(coded, []byte("import errs on the export with an error that has a code.\n-- flaws --\nunterminated\n-- in/import/coded --\nC101\n"), "an export import errs on with a *codedError")
	s.passes(s.update("chain-codes"))
	s.catInput(coded)
	s.hasSections(coded, map[string]string{
		"out/import/go/outcome":   "passed\ncodes C101\n",
		"out/import/go/error.txt": "import: an error with the code C101\n",
	}, "via/")
	s.passes(s.normal("chain-codes"))

	// Errors joined are one error, and Codes reaches the code through the
	// join.
	joined := "testdata/export/joined.txtar"
	s.write(joined, []byte("import errs on the export with two errors, joined, one with a code.\n-- flaws --\nunterminated\n-- in/import/coded --\nC101\n-- in/import/error --\nline 1: unclosed quote\n"), "an export import errs on with two errors, joined")
	s.passes(s.update("chain-codes"))
	s.hasSections(joined, map[string]string{
		"out/import/go/outcome":   "passed\ncodes C101\n",
		"out/import/go/error.txt": "import: line 1: unclosed quote\nan error with the code C101\n",
	}, "via/")
	s.passes(s.normal("chain-codes"))
	s.done()
}

// TestChainCheck: a corpus check's Hypercase holds a file morphism's committed
// product, which it reads when the morphism now makes another.
func TestChainCheck(t *testing.T) {
	t.Parallel()
	s := newSandbox(t, "chain")
	s.passes(s.update("chain-check"))
	findings := "testdata/hypercase/go/_top/checks/products.txt"
	s.cat(findings)
	committed := s.read(findings)
	for _, want := range []string{
		fmt.Sprintf("export/prices %s evaluate/out/values.txt \"a1 3\\nb1 6\\n\"\n", goTest("import")),
		fmt.Sprintf("export/prices/variant/doubled %s evaluate/out/values.txt \"a1 6\\nb1 12\\n\"\n", goTest("import")),
		fmt.Sprintf("export/prices/%s %s quote/B1 \"=A1*2\\n\"\n", archive.PerturbationID("louder", lang.Go), goTest("import")),
		fmt.Sprintf("export/names %s names/outcome \"not an outcome\\n\"\n", goTest("import")),
	} {
		if !strings.Contains(string(committed), want) {
			t.Errorf("the findings lack %q:\n%s", want, committed)
		}
	}
	if strings.Contains(string(committed), fmt.Sprintf(" %s ", goTest("list"))) || strings.Contains(string(committed), fmt.Sprintf(" %s ", goTest("parse"))) {
		t.Errorf("a test that isn't a file morphism has a product:\n%s", committed)
	}
	s.edit(prices, "import makes other values", set("in/import/out/evaluate/out/values.txt", "a1 4\nb1 8\n"))
	r := s.normal("chain-check")
	s.fails(r, "--- FAIL: TestCorpus/export/prices/import")
	s.contains(r, "--- PASS: TestCorpus/checks/products")
	s.same(findings, committed)
	s.done()
}

// TestChainCheckPaths: a hypercase's path runs through a file morphism whose
// product is another format's type, on to the type of the hypercase's own
// format: an
// export's hypercase of evaluate is built through resolve, parse and import, and
// a script's, of the type import makes, through resolve and parse. Past two
// file morphisms, the path runs through both. The registry records each
// path, and a check reads it there.
func TestChainCheckPaths(t *testing.T) {
	t.Parallel()
	for _, tt := range []struct {
		name, fixture, registration string
		findings                    string
		paths                       map[string][]registry.Path
	}{
		{
			"through import", "chain", "chain-paths",
			"export evaluate/go: through resolve/go, parse/go, import/go\n" +
				"export import/go: through no morphism\n" +
				"export list/go: through import/go\n" +
				"export parse/go: through import/go\n" +
				"export resolve/go: through parse/go, import/go\n" +
				"script evaluate/go: through resolve/go, parse/go\n" +
				"script list/go: through no morphism\n" +
				"script parse/go: through no morphism\n" +
				"script resolve/go: through parse/go\n",
			map[string][]registry.Path{
				"suite evaluate":   {{Corpus: "export", Morphisms: []string{"resolve", "parse", "import"}}, {Corpus: "script", Morphisms: []string{"resolve", "parse"}}},
				"suite list":       {{Corpus: "export", Morphisms: []string{"import"}}, {Corpus: "script", Morphisms: []string{}}},
				"morphism import":  {{Corpus: "export", Morphisms: []string{}}},
				"morphism resolve": {{Corpus: "export", Morphisms: []string{"parse", "import"}}, {Corpus: "script", Morphisms: []string{"parse"}}},
			},
		},
		{
			"through export and import", "chain-twice", "chain-twice-paths",
			"grid export/go: through no morphism\n" +
				"grid import/go: through export/go\n" +
				"grid list/go: through import/go, export/go\n",
			map[string][]registry.Path{
				"suite list":      {{Corpus: "export", Morphisms: []string{"import"}}, {Corpus: "grid", Morphisms: []string{"import", "export"}}, {Corpus: "script", Morphisms: []string{}}},
				"morphism import": {{Corpus: "export", Morphisms: []string{}}, {Corpus: "grid", Morphisms: []string{"export"}}},
			},
		},
	} {
		t.Run(tt.name, func(t *testing.T) {
			t.Parallel()
			s := newSandbox(t, tt.fixture)
			s.passes(s.update(tt.registration))
			s.passes(s.normal(tt.registration))
			const findings = "testdata/hypercase/go/_top/checks/paths.txt"
			s.cat(findings)
			if got := string(s.read(findings)); got != tt.findings {
				t.Errorf("the hypercases' paths are\n%s\nwant\n%s", got, tt.findings)
			}
			s.wantPaths("testdata/hypercase/go/_top/registry.json", tt.paths)
			s.done()
		})
	}
}

// TestChainSharedCheckPaths: a check reads the path of each test over
// the corpus root from the registry of the package that owns it, so a
// hypercase of a test that another package runs through morphisms it only uses
// carries the path that package's registry records. A registry entry that
// doesn't give one path from each corpus its test runs over, in the
// order of its corpora, can't be read, and so can't one whose path names
// a morphism the registry doesn't list, or the test itself, whether the
// test is the package's or a morphism it uses, and so can't one whose
// inputs, for an output, name no statement of Inputs, or one
// registration refuses there, or one that lists a corpus check twice, or
// gives no list of them: a normal run refuses the registry, so no check
// reads hypercases, and the root-package check doesn't run. An update fails on
// the registry not at all: it logs it, and the check skips, and writes no
// findings. Each hand edit is written as the JSON it makes, not by
// Marshal, which would sort the paths.
func TestChainSharedCheckPaths(t *testing.T) {
	t.Parallel()
	s := newSandbox(t, "chain-shared")
	s.passes(s.update("chain-a-paths"))
	s.passes(s.run("b", "chain-b", true))
	s.passes(s.normal("chain-a-paths"))
	s.passes(s.run("b", "chain-b", false))
	const findings, reg = "testdata/hypercase/go/_top/checks/paths.txt", "testdata/hypercase/go/b/registry.json"
	s.cat(findings)
	const want = "export evaluate/go: through resolve/go, parse/go, import/go\n" +
		"export import/go: through no morphism\n" +
		"export list/go: through import/go\n" +
		"export parse/go: through import/go\n" +
		"export resolve/go: through parse/go, import/go\n"
	if got := string(s.read(findings)); got != want {
		t.Errorf("the hypercases' paths are\n%s\nwant\n%s", got, want)
	}
	s.wantPaths(reg, map[string][]registry.Path{
		"suite evaluate":   {{Corpus: "export", Morphisms: []string{"resolve", "parse", "import"}}, {Corpus: "script", Morphisms: []string{"resolve", "parse"}}},
		"morphism resolve": {{Corpus: "export", Morphisms: []string{"parse", "import"}}, {Corpus: "script", Morphisms: []string{"parse"}}},
	})

	clean := s.read(reg)
	edit := func(why string, change func(*registry.Registry)) {
		g, err := registry.Parse(clean)
		if err != nil {
			t.Fatal(err)
		}
		change(g)
		data, err := json.MarshalIndent(g, "", "  ")
		if err != nil {
			t.Fatal(err)
		}
		s.write(reg, append(data, '\n'), why)
	}
	evaluate := func(change func(*registry.Suite)) func(*registry.Registry) {
		return func(g *registry.Registry) {
			change(&g.Suites[slices.IndexFunc(g.Suites, func(c registry.Suite) bool { return c.Name == "evaluate" })])
		}
	}
	// refused checks that the root package's normal run refuses b's
	// registry, for why, so the corpus check reads no hypercases, and that the
	// findings stay as they were.
	refused := func(why string) {
		s.fails(s.normal("chain-a-paths"),
			"testdata/hypercase/go/b/registry.json can't be read: "+why+".\nRun the update of the go package in b to write it.",
			refusedCheck("paths"))
		s.same(findings, []byte(want))
	}
	const evaluateRuns = "the suite evaluate runs over testdata/export/ and testdata/script/, and has paths from "
	const rule = ", where a registry gives each test one path from each corpus it runs over, in the same order"
	edit("drop evaluate's path from export from b's registry, by hand", evaluate(func(c *registry.Suite) { c.Paths = c.Paths[1:] }))
	refused(evaluateRuns + "testdata/script/" + rule)
	up := s.update("chain-a-paths")
	s.passes(up)
	s.contains(up, updateRefusal("testdata/hypercase/go/b/registry.json: "+evaluateRuns+"testdata/script/"+rule), skippedCheck("paths"))
	s.same(findings, []byte(want))
	edit("give evaluate a second path from script in b's registry, by hand", evaluate(func(c *registry.Suite) { c.Paths[0].Corpus = "script" }))
	refused(evaluateRuns + "testdata/script/ and testdata/script/" + rule)
	edit("give evaluate no paths in b's registry, by hand", evaluate(func(c *registry.Suite) { c.Paths = nil }))
	refused(evaluateRuns + "none" + rule)
	edit("list evaluate's paths in the other order from its corpora in b's registry, by hand", evaluate(func(c *registry.Suite) { slices.Reverse(c.Paths) }))
	refused(evaluateRuns + "testdata/script/ and testdata/export/" + rule)
	edit("give evaluate a third path, from script, after its two in b's registry, by hand", evaluate(func(c *registry.Suite) { c.Paths = append(c.Paths, c.Paths[1]) }))
	refused(evaluateRuns + "testdata/export/, testdata/script/ and testdata/script/" + rule)
	edit("name a morphism b's registry doesn't list on evaluate's path from export, by hand", evaluate(func(c *registry.Suite) { c.Paths[0].Morphisms = []string{"resolve", "nosuch"} }))
	refused("the suite evaluate's path from testdata/export/ names nosuch, and the registry lists no morphism of that name, where every morphism on a test's path is one its package registers")
	edit("record evaluate's values.txt with inputs no declaration states in b's registry, by hand", evaluate(func(c *registry.Suite) {
		c.Outputs[slices.IndexFunc(c.Outputs, func(o registry.Output) bool { return o.Pattern == "values.txt" })].Inputs = "lines"
	}))
	refused(`the suite evaluate declares the output values.txt with inputs "lines", where a registry records "func", "positions", "all" or "none"`)
	edit("list the corpus check codes twice in b's registry, by hand", func(g *registry.Registry) {
		codes := registry.Check{Name: "codes", Description: "Lists the codes."}
		g.Checks = append(g.Checks, codes, codes)
	})
	refused("the registry lists the corpus check codes twice, where each corpus check a package registers has a name of its own")
	edit("give b's registry no list of corpus checks, by hand", func(g *registry.Registry) { g.Checks = nil })
	refused("the registry gives no list of corpus checks, where a registry lists each corpus check its package registers, and an empty list for none")

	// The morphisms b uses are held to the same rules as its tests.
	edit("drop the paths from export of the morphisms b uses, parse and resolve, from b's registry, by hand", func(g *registry.Registry) {
		for i, l := range g.Morphisms {
			if l.Name == "parse" || l.Name == "resolve" {
				g.Morphisms[i].Paths = slices.DeleteFunc(g.Morphisms[i].Paths, func(p registry.Path) bool { return p.Corpus == "export" })
			}
		}
	})
	refused("the morphism parse runs over testdata/export/ and testdata/script/, and has paths from testdata/script/" + rule)
	edit("name resolve on its own path from script in b's registry, by hand", func(g *registry.Registry) {
		l := &g.Morphisms[slices.IndexFunc(g.Morphisms, func(l registry.Morphism) bool { return l.Name == "resolve" })]
		l.Paths[1].Morphisms = []string{"resolve"}
	})
	refused("the morphism resolve's path from testdata/script/ names the morphism itself, where a test's path names the morphisms before it")
	s.same(findings, []byte(want))
	s.write(reg, clean, "restore it")
	s.passes(s.normal("chain-a-paths"))
	s.done()
}

// TestChainRootCheckUsedPath: a package that uses a morphism reaches it
// from each corpus by the path the morphism's owner records. Here . owns
// parse and resolve over script alone, and ./b, which uses them, reaches
// them from export too, through import, which it owns. No package writes
// the hypercases of parse and resolve that ./b's hypercases of export are built
// through, as the paths check finds, and the root-package check fails once
// for each morphism. Applying the first way each failure states, . running
// the morphism over export by ./b's path, makes every run pass: .
// registers export's format and uses import. A registry edited by hand
// back to the conflict brings the failures back, and the update, which they
// name where a registry is stale, ends them.
func TestChainRootCheckUsedPath(t *testing.T) {
	t.Parallel()
	s := newSandbox(t, "chain-shared")
	s.passes(s.run("b", "used-fewer-b", true))
	s.passes(s.update("used-fewer-a"))
	s.cat("testdata/hypercase/go/_top/checks/paths.txt")
	failures := []string{
		"the morphism parse/go is used by ./b on the path testdata/export/ → import → parse, and ., which owns it, doesn't run it over testdata/export/, so no package writes its hypercases of that corpus's inputs, which ./b's hypercases past it are built through.\nA package that uses a morphism reaches it from each corpus by the path the morphism's owner does: either . runs parse over testdata/export/ by that path, or ./b doesn't reach parse from testdata/export/. Making a way true may need other registrations to change, such as a morphism that would then close a cycle or give a type a second path. If one holds already, a registry is stale. Each registry's update rewrites it: run FIXTURE_UPDATE_GOLDEN=1 go test ./... at the repository's top.",
		"the morphism resolve/go is used by ./b on the path testdata/export/ → import → parse → resolve, and ., which owns it, doesn't run it over testdata/export/, so no package writes its hypercases of that corpus's inputs, which ./b's hypercases past it are built through.\nA package that uses a morphism reaches it from each corpus by the path the morphism's owner does: either . runs resolve over testdata/export/ by that path, or ./b doesn't reach resolve from testdata/export/. Making a way true may need other registrations to change, such as a morphism that would then close a cycle or give a type a second path. If one holds already, a registry is stale. Each registry's update rewrites it: run FIXTURE_UPDATE_GOLDEN=1 go test ./... at the repository's top.",
	}
	r := s.normal("used-fewer-a")
	s.fails(r, failures...)
	if n := strings.Count(string(r.out), " is used by "); n != len(failures) {
		t.Errorf("the root-package check fails %d times on morphisms used otherwise than their owner reaches them, and should fail %d times", n, len(failures))
	}
	s.passes(s.run("b", "used-fewer-b", false))

	// . registers export and uses import, so it runs parse and resolve over
	// export by ./b's path.
	s.passes(s.update("used-fewer-a-fixed"))
	s.cat("testdata/hypercase/go/_top/checks/paths.txt")
	s.passes(s.normal("used-fewer-a-fixed"))
	s.passes(s.run("b", "used-fewer-b", false))

	// .'s registry, edited by hand so that . runs parse and resolve over
	// script alone, though it registers what it takes to reach them from
	// export as ./b does: the failures are back, and the update ends them.
	clean := s.read("testdata/hypercase/go/_top/registry.json")
	g, err := registry.Parse(clean)
	if err != nil {
		t.Fatal(err)
	}
	for i, l := range g.Morphisms {
		if l.Name == "parse" || l.Name == "resolve" {
			g.Morphisms[i].Corpora = slices.DeleteFunc(l.Corpora, func(c string) bool { return c == "export" })
			g.Morphisms[i].Paths = slices.DeleteFunc(l.Paths, func(p registry.Path) bool { return p.Corpus == "export" })
		}
	}
	s.write("testdata/hypercase/go/_top/registry.json", g.Marshal(), "drop export from the corpora and paths of parse and resolve in .'s registry, by hand")
	s.fails(s.normal("used-fewer-a-fixed"), failures...)
	s.passes(s.update("used-fewer-a-fixed"))
	s.same("testdata/hypercase/go/_top/registry.json", clean)
	s.passes(s.normal("used-fewer-a-fixed"))
	s.passes(s.run("b", "used-fewer-b", false))
	s.done()
}

// TestChainRootCheckUsedUnowned: ./b uses parse and resolve, which .
// owns over script alone, and reaches them from export through import,
// which no package owns. The root-package check fails over import, which
// no package owns, and over parse and resolve, from export; import, with
// no owner, has no path to compare with ./b's. Where . registers export
// and owns import, it runs parse and resolve over export by ./b's path,
// which ends every failure.
func TestChainRootCheckUsedUnowned(t *testing.T) {
	t.Parallel()
	s := newSandbox(t, "chain-shared")
	s.passes(s.run("b", "used-unowned-b", true))
	s.passes(s.update("used-fewer-a"))
	r := s.normal("used-fewer-a")
	s.fails(r,
		"the morphism import/go is used by ./b, and no package owns it, so its error is recorded nowhere.",
		"the morphism parse/go is used by ./b on the path testdata/export/ → import → parse, and ., which owns it, doesn't run it over testdata/export/, so no package writes its hypercases of that corpus's inputs, which ./b's hypercases past it are built through.\nA package that uses a morphism reaches it from each corpus by the path the morphism's owner does: either . runs parse over testdata/export/ by that path, or ./b doesn't reach parse from testdata/export/. Making a way true may need other registrations to change, such as a morphism that would then close a cycle or give a type a second path. If one holds already, a registry is stale. Each registry's update rewrites it: run FIXTURE_UPDATE_GOLDEN=1 go test ./... at the repository's top.",
		"the morphism resolve/go is used by ./b on the path testdata/export/ → import → parse → resolve, and ., which owns it, doesn't run it over testdata/export/, so no package writes its hypercases of that corpus's inputs, which ./b's hypercases past it are built through.\nA package that uses a morphism reaches it from each corpus by the path the morphism's owner does: either . runs resolve over testdata/export/ by that path, or ./b doesn't reach resolve from testdata/export/. Making a way true may need other registrations to change, such as a morphism that would then close a cycle or give a type a second path. If one holds already, a registry is stale. Each registry's update rewrites it: run FIXTURE_UPDATE_GOLDEN=1 go test ./... at the repository's top.")
	if n := strings.Count(string(r.out), " is used by "); n != 3 {
		t.Errorf("the root-package check fails %d times on used morphisms, and should fail 3 times: once for import, and once for each of parse and resolve", n)
	}

	// . registers export and owns import.
	s.passes(s.update("used-unowned-a-fixed"))
	s.passes(s.run("b", "used-unowned-b", true))
	s.passes(s.normal("used-unowned-a-fixed"))
	s.passes(s.run("b", "used-unowned-b", false))
	s.done()
}

// TestUpdateUnreadableUntested: ./b's tests are removed, and its registry,
// edited by hand, gives its morphisms no paths, so it can't be read. A
// normal run refuses it as a registry in a package with no _test.go file,
// which it tells before it parses the registry, and says to delete it,
// and the root package's corpus check reads no hypercases. An update fails on
// it not at all, twice: it logs it, and the corpus check skips. Once the
// registry is deleted, the run fails on ./b's harness directory, which has
// no registry then, and once it is deleted too, every run passes.
// Where the package has tests, the refusal gives the parse's failure and
// says to run the update, as TestChainSharedCheckPaths shows.
func TestUpdateUnreadableUntested(t *testing.T) {
	t.Parallel()
	s := newSandbox(t, "shared-ladder")
	s.passes(s.run("b", "ladder-b-shared-producer", true))
	s.passes(s.update("ladder-a-paths"))
	s.passes(s.normal("ladder-a-paths"))
	s.remove("b/corpus_test.go", "remove b's tests, and leave its registry")
	g, err := registry.Parse(s.read("testdata/hypercase/go/b/registry.json"))
	if err != nil {
		t.Fatal(err)
	}
	for i := range g.Morphisms {
		g.Morphisms[i].Paths = nil
	}
	s.write("testdata/hypercase/go/b/registry.json", g.Marshal(), "drop the paths of b's morphisms, by hand")
	refused, check := untestedRefusal("testdata/hypercase/go/b/registry.json"), refusedCheck("paths")
	r := s.normal("ladder-a-paths")
	s.fails(r, refused, check)
	s.lacks(r, "has paths from none")
	for range 2 {
		up := s.update("ladder-a-paths")
		s.passes(up)
		s.contains(up, updateRefusal("testdata/hypercase/go/b/registry.json: "+untestedWhy), skippedCheck("paths"))
	}
	s.removeAll("testdata/hypercase/go/b", "delete b's harness directory, as the message says")
	s.passes(s.update("ladder-a-paths"))
	s.passes(s.normal("ladder-a-paths"))
	s.done()
}

// TestUpdateMalformedPaths: over the strip fixture, the registries of
// both packages give parse, which . owns and ./b uses, no path from
// export, as edited by hand, so neither can be read. The update walks for
// symbolic links before it writes anything, the package's own registry
// included, and before a corpus check reads a registry, so with a link in
// place of testdata/export it refuses the link and leaves both registries
// as they were. Without the link, the root package's update rewrites its
// own registry, and logs ./b's, which only ./b's update rewrites, and
// passes, as its corpus check hypercases skips. After ./b's update it passes
// too: the root package's update passes whether ./b's runs before it or
// after, as the module's update, which runs them at once, may order them.
// Then every run passes.
func TestUpdateMalformedPaths(t *testing.T) {
	t.Parallel()
	s := newSandbox(t, "strip")
	s.settle(stripModule...)
	const regA, regB = "testdata/hypercase/go/_top/registry.json", "testdata/hypercase/go/b/registry.json"
	cleanA, cleanB := s.read(regA), s.read(regB)
	for _, reg := range []string{regA, regB} {
		g, err := registry.Parse(s.read(reg))
		if err != nil {
			t.Fatal(err)
		}
		l := &g.Morphisms[slices.IndexFunc(g.Morphisms, func(l registry.Morphism) bool { return l.Name == "parse" })]
		l.Paths = slices.DeleteFunc(l.Paths, func(p registry.Path) bool { return p.Corpus == "export" })
		s.write(reg, g.Marshal(), "drop parse's path from export, by hand")
	}
	const why = "the morphism parse runs over testdata/export/ and testdata/script/, and has paths from testdata/script/, where a registry gives each test one path from each corpus it runs over, in the same order"
	s.remove("testdata/.hypercase.lock", "the lock, which the update takes to write the files of an archive's hypercases")
	before := s.snapshot()
	s.link("testdata/export", "")
	s.fails(s.update("strip-a"), "testdata/ holds no symbolic links: testdata/export is one, so the update wrote nothing.\nRemove it, or replace it with a copy of what it names, if it names anything, then run FIXTURE_UPDATE_GOLDEN=1 go test ./... again.")
	s.unlink("testdata/export")
	s.unchanged(before)

	up := s.update("strip-a")
	s.passes(up)
	s.contains(up, updateRefusal(regB+": "+why), skippedCheck("hypercases"))
	s.same(regA, cleanA)
	s.passes(s.run("b", "strip-b", true))
	s.same(regB, cleanB)
	s.passes(s.update("strip-a"))
	s.passes(s.normal("strip-a"))
	s.passes(s.run("b", "strip-b", false))
	s.done()
}

// TestChainRootCheck: in a package's harness directory, a product,
// via/<morphism>/, of no file morphism the package owns over the corpus
// is a stale entry, which the package's run reports by its path from the
// top, as it does a variant's.
func TestChainRootCheck(t *testing.T) {
	t.Parallel()
	s := newSandbox(t, "chain")
	s.passes(s.update("chain"))
	s.edit(prices, "products no file morphism makes", func(a *archive.Archive) {
		insert("via/nobody/go/quote/A1", "3\n", "out/")(a)
		insert("via/parse/go/quote/A1", "3\n", "out/")(a)
		insert("variant/doubled/via/nobody/go/quote/A1", "3\n", "variant/doubled/out/")(a)
	})
	r := s.normal("chain")
	s.fails(r,
		"testdata/hypercase/go/_top/export/prices.hypercase/via/nobody/ is left by an update, and no update of the package writes it any longer: the package owns no file morphism nobody over testdata/export/.\nRun FIXTURE_UPDATE_GOLDEN=1 go test ./... to delete it.",
		"testdata/hypercase/go/_top/export/prices.hypercase/variant/doubled/via/nobody/ is left by an update, and no update of the package writes it any longer: the package owns no file morphism nobody over testdata/export/.",
		"testdata/hypercase/go/_top/export/prices.hypercase/via/parse/ is left by an update, and no update of the package writes it any longer: the package owns no file morphism parse over testdata/export/.")
	s.contains(r, "--- PASS: TestCorpus/export/prices/import")
	s.done()
}

// TestSameViewUnownedPerturbation: in a package that doesn't own a perturbation,
// committed inputs that differ from what the perturbation makes only in a
// delete line naming a path the base lacks give the input view the
// perturbation makes, so a hypercase of the variant that fails, fails for its own
// reason, and the run doesn't put the failure down to the inputs. Here the
// root package, which doesn't own louder, runs parse on louder's variant,
// whose committed outcome is stale.
func TestSameViewUnownedPerturbation(t *testing.T) {
	t.Parallel()
	s := newSandbox(t, "chain-shared")
	prices := "testdata/export/prices.txtar"
	s.passes(s.update("chain-a"))
	s.passes(s.run("b", "chain-b", true))
	s.edit(prices, "louder's committed inputs delete a path the base lacks, and parse's hypercase of louder's variant commits a stale outcome", func(a *archive.Archive) {
		insert("perturbation/louder/go/delete", "nothing/here\n", "perturbation/louder/go/via/")(a)
		set("perturbation/louder/go/out/parse/go/outcome", "panicked\n")(a)
	})
	r := s.normal("chain-a")
	s.fails(r, "perturbation/louder/out/parse/outcome differs (-golden +got):\n- panicked\n+ passed\nIf the change is intended, run FIXTURE_UPDATE_GOLDEN=1 go test ./... and read the diff before committing.")
	s.lacks(r, "A hypercase of the variant failed, and the archive's inputs", "on another value")
	s.done()
}

// TestChainShared: across packages. The root package owns import, parse
// and resolve; ./b uses them, and owns evaluate, list and the perturbation
// louder. A package that only uses a file morphism reads its committed
// product in a normal run, and doesn't run it; its update runs it, and
// writes only its own sections. import's owner writes its product in
// louder's variant, and louder's owner the variant's inputs.
func TestChainShared(t *testing.T) {
	t.Parallel()
	s := newSandbox(t, "chain-shared")
	prices := "testdata/export/prices.txtar"
	s.passes(s.update("chain-a"))
	s.hasSections(prices, map[string]string{
		"via/import/go/quote/B1": "=A1*2\n",
		"perturbation/louder/go/via/import/go/evaluate/out/values.txt": "A1 3\n",
	}, "perturbation/louder/go/in/", "out/evaluate/go/", "out/list/go/", "perturbation/louder/go/out/list/go/")
	b := s.run("b", "chain-b", true)
	s.passes(b)
	s.contains(b, "import ran")
	s.hasSections(prices, map[string]string{
		"perturbation/louder/go/in/import/out/evaluate/out/values.txt": "A1 3\n",
		"out/list/go/files.txt": "3 files\nevaluate/out/values.txt \"a1 3\\n\"\nquote/A1 \"3\\n\"\nquote/B1 \"=A1*2\\n\"\n",
	})
	s.catInput(prices)
	s.passes(s.normal("chain-a"))
	b = s.run("b", "chain-b", false)
	s.passes(b)
	s.lacks(b, "import ran")
	clean := s.filesOf(prices)

	// Committed bytes that differ from what import makes fail its owner's
	// test, and b's hypercases read them.
	s.edit(prices, "the committed product differs", set("via/import/go/quote/B1", "=A1*3\n"))
	s.fails(s.normal("chain-a"), "via/import/quote/B1 differs (-golden +got):\n- =A1*3\n+ =A1*2")
	b = s.run("b", "chain-b", false)
	s.fails(b, "out/list/files.txt differs (-golden +got):", "- quote/B1 \"=A1*2\\n\"\n+ quote/B1 \"=A1*3\\n\"")
	s.lacks(b, "import ran")
	s.restore(prices, clean, "restore it")

	// b doesn't run import in a normal run, so it can't tell whether import
	// makes a product of prices now, and its advice keeps the files of its
	// hypercases before which the input stops at import's missing outcome.
	s.edit(prices, "import's hypercase has no committed outcome", drop("out/import/go/outcome"))
	b = s.run("b", "chain-b", false)
	s.fails(b, "out/list/files.txt is recorded, and the input stopped at import, on list's path, where the morphism has no committed outcome, out/import/outcome, which a normal run reads.\nOnly the package that owns import runs it in a normal run, so this one can't tell what FIXTURE_UPDATE_GOLDEN=1 go test ./... does with list: a normal run reads import's committed outcome and product. Delete nothing by hand before it has run.")
	s.lacks(b, "import ran")
	s.restore(prices, clean, "restore it")

	// import stops making quote/B1. Its owner's test fails, naming the
	// file, and the module's update removes it.
	s.edit(prices, "import no longer makes quote/B1", drop("in/import/out/quote/B1"))
	s.fails(s.normal("chain-a"), "via/import/quote/B1 is a file of import's committed product, which this run of import doesn't make.\nIf it should, fix import's jenny. If not, run FIXTURE_UPDATE_GOLDEN=1 go test ./..., which removes it, and read the diff before committing.")
	before := s.filesText(prices)
	for _, r := range s.parallel(childRun{"", "chain-a", true}, childRun{"b", "chain-b", true}) {
		s.passes(r)
	}
	after := s.filesText(prices)
	s.note("the update's diff:\n%s", diff.Lines(before, after))
	s.hasSections(prices, map[string]string{}, "via/import/go/quote/B1", "perturbation/louder/go/via/import/go/quote/B1")
	s.passes(s.normal("chain-a"))
	s.passes(s.run("b", "chain-b", false))
	s.done()
}

// TestChainSharedProjects: in an update, a package that only uses a file
// morphism keeps from writing the hypercases past it only on what keeps the
// morphism's hypercase unwritten under any Project: its own Project doesn't
// judge the morphism's hypercase, and the owner's may differ. So what the
// owner's Project alone does to the morphism's hypercase, the using package's
// update can't follow. TestChainUsedMorphismReads: a package that uses a
// file morphism another package owns needn't register the flaws the
// morphism reads: the owner checks them, and the user's hypercases past the
// morphism run.
func TestChainUsedMorphismReads(t *testing.T) {
	t.Parallel()
	s := newSandbox(t, "chain-shared")
	// ./b's update runs first: the paths check of . reads ./b's registry,
	// which ./b's update rewrites.
	s.passes(s.run("b", "used-unregistered-b", true))
	s.passes(s.update("used-unowned-a-fixed"))
	s.passes(s.normal("used-unowned-a-fixed"))
	r := s.run("b", "used-unregistered-b", false)
	s.passes(r)
	s.contains(r, "--- PASS: TestCorpus/export/prices/evaluate")
	s.done()
}

func TestChainSharedProjects(t *testing.T) {
	t.Parallel()

	// b's renderer panics on import's error, and import's owner's doesn't:
	// the update writes import's hypercase, and b's hypercases past it.
	t.Run("the renderer of the user panics", func(t *testing.T) {
		t.Parallel()
		s := newSandbox(t, "chain-shared")
		const quoted = "testdata/export/quoted.txtar"
		s.write(quoted, []byte("import errs on the export, and projectRender panics on its error.\n-- flaws --\nunterminated\n-- in/import/error --\nline 1: unclosed quote\n-- in/render/panic --\nthe renderer panicked\n"), "an export import errs on, on whose error projectRender panics")
		for _, r := range s.parallel(childRun{"", "chain-a", true}, childRun{"b", "chain-b-render", true}) {
			s.passes(r)
		}
		s.hasSections(quoted, map[string]string{
			"out/import/go/outcome":   "passed\n",
			"out/import/go/error.txt": "import: line 1: unclosed quote\n",
			"out/evaluate/go/outcome": "stopped import\n",
			"out/list/go/outcome":     "stopped import\n",
		})
		s.passes(s.normal("chain-a"))
		s.passes(s.run("b", "chain-b-render", false))
		s.done()
	})

	// import's owner's renderer panics on its error, and b's doesn't: no
	// update writes import's hypercase, which keeps its committed product and no
	// error, and b's update writes its hypercases past import as stopped at it,
	// which b's normal run then contradicts, reading the committed product.
	t.Run("the renderer of the owner panics", func(t *testing.T) {
		t.Parallel()
		s := newSandbox(t, "chain-shared")
		const prices = "testdata/export/prices.txtar"
		for _, r := range s.parallel(childRun{"", "chain-a-render", true}, childRun{"b", "chain-b", true}) {
			s.passes(r)
		}
		s.edit(prices, "import now errs on prices, which says so, and projectRender panics on its error", func(a *archive.Archive) {
			insert("flaws", "unterminated\n", "in/")(a)
			insert("in/import/error", "line 1: unclosed quote\n", "in/import/out/")(a)
			insert("in/render/panic", "the renderer panicked\n", "via/")(a)
		})
		s.fails(s.update("chain-a-render"),
			"The project's RenderError panicked on import's error: the renderer panicked\nFix RenderError. An update writes nothing for this hypercase.",
			"The hypercase of the morphism import, on parse's path")
		s.fails(s.run("b", "chain-b", true), "out/list/files.txt is recorded, and the input stopped at import, on list's path, where the morphism has no product for it.")
		s.hasSections(prices, map[string]string{
			"out/import/go/outcome":   "passed\n",
			"out/evaluate/go/outcome": "stopped import\n",
			"out/list/go/outcome":     "stopped import\n",
		})
		s.fails(s.run("b", "chain-b", false), "out/list/outcome differs (-golden +got):\n- stopped import\n+ passed")

		// Once the owner's update writes import's hypercase, b's normal run reads
		// its error, and passes.
		s.edit(prices, "projectRender no longer panics, and the hypercases' orphans are deleted by hand", func(a *archive.Archive) {
			drop("in/render/panic")(a)
			for _, tree := range []string{"", "perturbation/louder/go/"} {
				for _, f := range []string{"parse/go/inputs", "resolve/go/inputs", "evaluate/go/values.txt", "evaluate/go/inputs", "list/go/files.txt", "list/go/inputs"} {
					drop(tree + "out/" + f)(a)
				}
			}
		})
		for _, r := range s.parallel(childRun{"", "chain-a-render", true}, childRun{"b", "chain-b", true}) {
			s.passes(r)
		}
		s.hasSections(prices, map[string]string{"out/import/go/error.txt": "rendered: import: line 1: unclosed quote\n", "out/import/go/outcome": "passed\n", "out/list/go/outcome": "stopped import\n"}, "via/import/go/")
		s.passes(s.normal("chain-a-render"))
		s.passes(s.run("b", "chain-b", false))
		s.done()
	})

	// import's test fails on one export, and import makes a file its Product
	// doesn't declare of another: no Project's update writes import's hypercase
	// on either, so b's update writes none of the hypercases past it, as the
	// owner's doesn't.
	t.Run("a failing test or an undeclared product file", func(t *testing.T) {
		t.Parallel()
		s := newSandbox(t, "chain-shared")
		for _, r := range s.parallel(childRun{"", "chain-a", true}, childRun{"b", "chain-b", true}) {
			s.passes(r)
		}
		// louder declines both exports, which make no output of evaluate,
		// and b's harness directory records it, as b, louder's owner, writes
		// it.
		const declined = "the export makes no output of evaluate\n"
		s.write("testdata/export/faulty.txtar", []byte("import errs on the export, which states nothing, so its test fails.\n-- in/import/fail --\nthe generator's error\n"), "an export on which import's test fails")
		s.write("testdata/hypercase/go/b/export/faulty.hypercase/perturbation/louder/declined", []byte(declined), "louder declines it")
		s.write("testdata/export/stray.txtar", []byte("import makes a file its Product doesn't declare.\n-- in/import/out/stray/x --\nx\n"), "an export of which import makes an undeclared file")
		s.write("testdata/hypercase/go/b/export/stray.hypercase/perturbation/louder/declined", []byte(declined), "louder declines it")
		before := s.snapshot()
		heldBack := func(name, about, test, desc string) string {
			return "export/" + name + ": " + about + "\n" + test + ": " + desc + "\nThe hypercase of the morphism import, on " + test + "'s path, has a problem, which that hypercase reports, in the package that owns it."
		}
		const (
			faultyAbout = "import errs on the export, which states nothing, so its test fails."
			strayAbout  = "import makes a file its Product doesn't declare."
			listDesc    = "Lists the files of the script's input view, with their bytes."
		)
		s.fails(s.run("b", "chain-b", true), heldBack("faulty", faultyAbout, "list", listDesc), heldBack("stray", strayAbout, "list", listDesc))
		s.fails(s.update("chain-a"),
			"import failed:\n  an error, and the input states none of unterminated: import: the generator's error",
			"via/import/stray/x is not declared.",
			"The hypercase of the morphism import, on parse's path")
		s.unchanged(before)
		s.done()
	})
}

// TestChainMorphismEntries: the registries disagree when those that own
// or use a morphism record it differently, which fails the normal run once
// per morphism, naming the packages and each field that differs. A package
// that only uses a file morphism tells by its own declaration whether an
// update writes the morphism's hypercase, and so the hypercases past it, and one
// that uses any morphism stages the hypercases past it by its own declaration,
// so it must declare the morphism as the owner does. A registry in a
// package with no _test.go file isn't compared.
func TestChainMorphismEntries(t *testing.T) {
	t.Parallel()
	const breakage = "the registries of the module-root corpus disagree: the registries that own or use the morphism import/go differ in "
	const fix = "\nEvery package that owns or uses a morphism registers one declaration of it: a package that only uses a file morphism tells by its own declaration whether an update writes the morphism's hypercase, and so the hypercases past it. Declare the morphism once, in a package the others import, and register that declaration." + staleRegistry

	// ./b uses a copy of import that declares no outputs, so its update
	// writes none of the hypercases past import, on an error.txt it doesn't
	// declare, where the owner's update writes import's hypercase.
	t.Run("a copy with no outputs", func(t *testing.T) {
		t.Parallel()
		s := newSandbox(t, "chain-shared")
		const quoted = "testdata/export/quoted.txtar"
		s.write(quoted, []byte("import errs on the export.\n-- flaws --\nunterminated\n-- in/import/error --\nline 1: unclosed quote\n"), "an export import errs on")
		// The owner's update runs first. Run at once, it would log the
		// disagreement or not by whether ./b's update had rewritten ./b's
		// registry when it read it.
		s.passes(s.update("chain-a"))
		s.fails(s.run("b", "chain-b-nooutputs", true), "The hypercase of the morphism import, on list's path, has a problem, which that hypercase reports, in the package that owns it.")
		s.hasSections(quoted, map[string]string{"out/import/go/outcome": "passed\n"}, "out/list/go/", "out/evaluate/go/")
		s.fails(s.normal("chain-a"), breakage+"outputs:\n  outputs:\n    .: error.txt \"Why the importer errs on the export.\" (inputs: positions)\n    ./b: none"+fix)
		s.done()
	})

	// Each field of b's entry, changed in its registry by hand, outputs and
	// productFiles each by a declaration's description or presence and by
	// what one states in Inputs, then two at once, and an ordinary
	// morphism's. The module's update rewrites the stale registry.
	t.Run("each field", func(t *testing.T) {
		t.Parallel()
		s := newSandbox(t, "chain-shared")
		// The module's update, one package after the other, ./b's first,
		// so the owner's reads the registry ./b's rewrites. Run at once,
		// the owner's update would log the disagreement or not by which of
		// them reads or writes the registry first.
		update := func() {
			s.passes(s.run("b", "chain-b", true))
			s.passes(s.update("chain-a"))
		}
		update()
		s.passes(s.normal("chain-a"))
		const reg = "testdata/hypercase/go/b/registry.json"
		clean := s.read(reg)
		edit := func(morphism, why string, change func(l *registry.Morphism)) result {
			g, err := registry.Parse(clean)
			if err != nil {
				t.Fatal(err)
			}
			i := slices.IndexFunc(g.Morphisms, func(l registry.Morphism) bool { return l.Name == morphism })
			change(&g.Morphisms[i])
			s.write(reg, g.Marshal(), why)
			return s.normal("chain-a")
		}
		description := func(l *registry.Morphism) { l.Description = "Imports the export." }
		// products shows import's product declarations, the first, evaluate/*,
		// stating first.
		products := func(first string) string {
			return "evaluate/* \"What evaluate does, as a script's evaluate/ tree says.\" (inputs: " + first + "), evaluate/out/* \"An output evaluate returns.\" (inputs: func), inputs/* \"A tree named as a hypercase's inputs file is.\" (inputs: func), list/* \"What list does, as a script's list/ tree says.\" (inputs: func), names/* \"Files named as a hypercase's own files are.\" (inputs: func), parse/* \"What parse does, as a script's parse/ tree says.\" (inputs: func), quote/* \"What a renderer of errors quotes.\" (inputs: func), resolve/* \"What resolve does, as a script's resolve/ tree says.\" (inputs: func)"
		}
		for _, tt := range []struct {
			field  string
			change func(l *registry.Morphism)
			want   string
		}{
			{"description", description, "description:\n  .: \"Imports the export as a script, as its import/ tree says.\"\n  ./b: \"Imports the export.\""},
			{"input", func(l *registry.Morphism) {
				l.Input = registry.TypeName{Spelling: "hypercase_test.Grid", Path: "github.com/sdboyer/hypercase_test.Grid"}
			}, "input:\n  .: hypercase_test.Export (github.com/sdboyer/hypercase_test.Export)\n  ./b: hypercase_test.Grid (github.com/sdboyer/hypercase_test.Grid)"},
			{"product", func(l *registry.Morphism) {
				l.Product = registry.TypeName{Spelling: "*hypercase_test.Parsed", Path: "*github.com/sdboyer/hypercase_test.Parsed"}
			}, "product:\n  .: hypercase_test.Script (github.com/sdboyer/hypercase_test.Script)\n  ./b: *hypercase_test.Parsed (*github.com/sdboyer/hypercase_test.Parsed)"},
			{"file", func(l *registry.Morphism) { l.File = false }, "file:\n  .: true\n  ./b: false"},
			{"outputs", func(l *registry.Morphism) { l.Outputs[0].Description = "Why." }, "outputs:\n  .: error.txt \"Why the importer errs on the export.\" (inputs: positions)\n  ./b: error.txt \"Why.\" (inputs: positions)"},
			{"outputs", func(l *registry.Morphism) { l.Outputs[0].Inputs = registry.InputsAll }, "outputs:\n  .: error.txt \"Why the importer errs on the export.\" (inputs: positions)\n  ./b: error.txt \"Why the importer errs on the export.\" (inputs: all)"},
			{"productFiles", func(l *registry.Morphism) { l.ProductFiles = l.ProductFiles[:1] }, "productFiles:\n  .: " + products("func") + "\n  ./b: evaluate/* \"What evaluate does, as a script's evaluate/ tree says.\" (inputs: func)"},
			{"productFiles", func(l *registry.Morphism) { l.ProductFiles[0].Inputs = registry.InputsAll }, "productFiles:\n  .: " + products("func") + "\n  ./b: " + products("all")},
		} {
			r := edit("import", "b's registry records another "+tt.field+" for import", tt.change)
			s.fails(r, breakage+tt.field+":\n"+tt.want+fix)
			if n := strings.Count(r.out, breakage); n != 1 {
				t.Errorf("%s: the check reports import %d times, want once:\n%s", tt.field, n, r.out)
			}
		}

		// Two fields that differ give one error, which names both.
		r := edit("import", "b's registry records another description and other outputs for import", func(l *registry.Morphism) {
			description(l)
			l.Outputs[0].Description = "Why."
		})
		s.fails(r, breakage+"description and outputs:\n  description:\n    .: \"Imports the export as a script, as its import/ tree says.\"\n    ./b: \"Imports the export.\"\n  outputs:\n    .: error.txt \"Why the importer errs on the export.\" (inputs: positions)\n    ./b: error.txt \"Why.\" (inputs: positions)"+fix)
		if n := strings.Count(r.out, breakage); n != 1 {
			t.Errorf("two fields: the check reports import %d times, want once:\n%s", n, r.out)
		}

		// parse is an ordinary morphism: ./b stages the hypercases past it by
		// its own declaration.
		s.fails(edit("parse", "b's registry records another description for parse", func(l *registry.Morphism) { l.Description = "Parses." }),
			"the registries of the module-root corpus disagree: the registries that own or use the morphism parse/go differ in description:\n  description:\n    .: \"Parses the script, as its parse/ tree says.\"\n    ./b: \"Parses.\"\nEvery package that owns or uses a morphism registers one declaration of it: a package that only uses a morphism runs its own declaration of it to stage the hypercases past it, and the morphism's hypercase, which the package that owns it writes, records what the owner's declaration does. Declare the morphism once, in a package the others import, and register that declaration."+staleRegistry)

		// The packages register one declaration of each morphism, so the
		// registry is stale, and the module's update rewrites it.
		update()
		s.same(reg, clean)
		s.passes(s.normal("chain-a"))
		s.done()
	})

	// ./b has no _test.go file, so no test runs what its registry records:
	// the run refuses the registry, and doesn't compare its entry of import
	// with the owner's.
	t.Run("an untested package", func(t *testing.T) {
		t.Parallel()
		s := newSandbox(t, "chain-shared")
		for _, r := range s.parallel(childRun{"", "chain-a", true}, childRun{"b", "chain-b", true}) {
			s.passes(r)
		}
		const reg = "testdata/hypercase/go/b/registry.json"
		g, err := registry.Parse(s.read(reg))
		if err != nil {
			t.Fatal(err)
		}
		i := slices.IndexFunc(g.Morphisms, func(l registry.Morphism) bool { return l.Name == "import" })
		g.Morphisms[i].Description = "Imports the export."
		s.write(reg, g.Marshal(), "b's registry records another description for import")
		s.remove("b/corpus_test.go", "remove b's tests, and leave its registry")
		r := s.normal("chain-a")
		s.fails(r, untestedRefusal("testdata/hypercase/go/b/registry.json"))
		s.lacks(r, "the registries that own or use the morphism")
		s.done()
	})
}

// TestFileMorphismUncalled: a file morphism whose Run returns its product
// with no call of its jenny pipeline recorded, as one that calls Generate
// rather than GenerateWith(t.Calls, in) does, fails its hypercase, which jenny's
// own checks then can't watch, and so does one whose product is empty. The
// update writes nothing for the hypercase.
func TestFileMorphismUncalled(t *testing.T) {
	t.Parallel()
	s := newSandbox(t, "chain")
	s.passes(s.update("chain"))
	const prices = "testdata/export/prices.txtar"
	// import's hypercase of the base: its outcome and its product.
	importHypercase := func() map[string]string {
		m := map[string]string{}
		for _, sec := range s.merged(prices).Sections {
			if strings.HasPrefix(sec.Name, "out/import/go/") || strings.HasPrefix(sec.Name, "via/import/go/") {
				m[sec.Name] = string(sec.Data)
			}
		}
		return m
	}
	before := importHypercase()
	want := "import's Run returned its product, and recorded no call of the jenny pipeline that makes it.\nFix import's Run: call the pipeline with GenerateWith(t.Calls, in), so the hypercase records each call it makes. An update writes nothing for this hypercase."
	s.fails(s.update("chain-uncalled"), "--- FAIL: TestCorpus/export/prices/import", want)
	if after := importHypercase(); !maps.Equal(after, before) {
		t.Errorf("the update rewrote import's hypercase:\n%v\nwas:\n%v", after, before)
	}
	s.fails(s.normal("chain-uncalled"), "--- FAIL: TestCorpus/export/prices/import", want)
	s.fails(s.normal("chain-uncalled-empty"), "--- FAIL: TestCorpus/export/prices/import", want)
	s.done()
}

// TestFileMorphismRefusals: a file morphism has a Run, and declares its
// product's files, each in a tree other than params. A value morphism's
// product isn't shaped as a format's type.
func TestFileMorphismRefusals(t *testing.T) {
	t.Parallel()
	s := newSandbox(t, "chain")
	for _, tt := range []struct{ reg, want string }{
		{"file-value-morphism", "panic: hypercase: the morphism import is a hypercase.Morphism, and its product, hypercase_test.Script, is shaped as a format's type, whose input view is files. Declare it as a hypercase.FileMorphism, whose Run makes the product's files, or make the product a stage, a type that isn't a named fs.FS wrapper."},
		{"file-no-run", "panic: hypercase: the file morphism import has no Run. Give it the function that makes its product's files."},
		{"file-no-product", "panic: hypercase: the file morphism import declares no Product. Declare the product's files in Product, each with a pattern and a description, as a suite declares its outputs."},
		{"file-product-flat", `panic: hypercase: the morphism import declares a product file with the pattern "*", which matches only files outside any tree. A product's file is in a tree, a top-level directory of its input view, as sheet/A1 is: fix the pattern.`},
		{"file-product-params", `panic: hypercase: the morphism import declares a product file with the pattern "params/*", in the tree params, which every input view reserves. Fix the pattern.`},
		{"file-product-pattern", `panic: hypercase: the morphism import declares a product file with the pattern "parse/[", which is not a pattern of slash paths in its product's input view, in the syntax of path.Match. Fix the pattern.`},
	} {
		r := s.normal(tt.reg)
		s.fails(r, tt.want)
		s.lacks(r, "--- ")
	}
	s.fails(s.normal("file-unregistered"), "the file morphism import's product, hypercase_test.Script, is the type of a format the package doesn't register.\nRegister the format, whose input view the morphism's product is.")
	s.fails(s.normal("file-product-nodesc"), "the morphism import declares the product file parse/* with no description.\nAdd one: it says what the files hold, in prose.")
	s.done()
}
