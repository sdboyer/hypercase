package main

import (
	"strings"
	"testing"

	"github.com/sdboyer/hypercase/internal/gittest"
	"github.com/sdboyer/hypercase/internal/registry"
)

// TestRanks: changed outcomes come first, then cases that disappeared,
// then cases whose other files changed under the same outcome, then cases
// whose inputs file alone changed, then cases that appeared. A case exists
// where its outcome file does, a case is listed once, at its first rank,
// and only the cases' files and inputs files are changes.
func TestRanks(t *testing.T) {
	t.Parallel()
	for _, tt := range rankCases() {
		t.Run(tt.name, func(t *testing.T) {
			t.Parallel()
			g := gittest.New(t)
			c := revisions(t, g, module(tt.a), module(tt.b))
			want := problemsText(c, tt.text) + tt.want
			if got := ok(t, g, "", "report", "--format", "text", c[0], c[1]); got != want {
				t.Errorf("got:\n%s\nwant:\n%s", got, want)
			}
		})
	}
}

// A rankCase is two revisions of the archives of module, and what the
// report ranks from the first to the second.
type rankCase struct {
	name string
	a, b map[string]string
	want string
	// text is the problem --format text writes at a and at b, if any.
	text [2]string
}

// rankCases are the cases of TestRanks.
func rankCases() []rankCase {
	const head = "An input.\n-- in/sheet/A1 --\n1\n"
	const noCase = "testdata/sheet/x.txtar, out/calc/: the case has files and no outcome file. A case exists where its outcome file does, so the report shows no case here."
	return []rankCase{
		{
			name: "unchanged",
			a:    map[string]string{"x": head + "-- out/calc/outcome --\npassed\n-- out/calc/stdout.txt --\n1\n"},
			b:    map[string]string{"x": head + "-- out/calc/outcome --\npassed\n-- out/calc/stdout.txt --\n1\n"},
			want: "",
		},
		{
			name: "the outcome alone",
			a:    map[string]string{"x": head + "-- out/calc/outcome --\npassed\n"},
			b:    map[string]string{"x": head + "-- out/calc/outcome --\nfailed\n"},
			want: "outcome changed\n  sheet/x calc: passed -> failed\n",
		},
		{
			name: "the outcome's detail",
			a:    map[string]string{"x": head + "-- out/calc/outcome --\npassed\ncodes S101\n"},
			b:    map[string]string{"x": head + "-- out/calc/outcome --\npassed\ncodes S101 S102\n"},
			want: "outcome changed\n  sheet/x calc: passed; codes S101 -> passed; codes S101 S102\n",
		},
		{
			name: "the outcome and files, ranked once",
			a:    map[string]string{"x": head + "-- out/calc/outcome --\npassed\n-- out/calc/stdout.txt --\n1\n"},
			b:    map[string]string{"x": head + "-- out/calc/error.txt --\nno\n-- out/calc/outcome --\nfailed\n"},
			want: "outcome changed\n  sheet/x calc: passed -> failed\n    error.txt added\n    stdout.txt removed\n",
		},
		{
			name: "files alone",
			a: map[string]string{"x": head + "-- out/calc/outcome --\npassed\n-- out/calc/stderr.txt --\nwarn\n" +
				"-- out/calc/stdout.txt --\n1\n-- out/calc/tables/a.csv --\n1\n"},
			b: map[string]string{"x": head + "-- out/calc/outcome --\npassed\n-- out/calc/stdout.txt --\n1\n" +
				"-- out/calc/tables/a.csv --\n2\n-- out/calc/values.txt --\nA1 1\n"},
			want: "bytes changed\n  sheet/x calc: passed\n    stderr.txt removed\n    tables/a.csv changed\n    values.txt added\n",
		},
		{
			// A case exists where its outcome file does, so one that gains
			// its outcome appears, with every file it has.
			name: "an outcome file added",
			a:    map[string]string{"x": head + "-- out/calc/stdout.txt --\n1\n"},
			b:    map[string]string{"x": head + "-- out/calc/outcome --\npassed\n-- out/calc/stdout.txt --\n1\n"},
			want: "appeared\n  sheet/x calc: passed\n    stdout.txt added\n",
			text: [2]string{noCase, ""},
		},
		{
			name: "an outcome file removed",
			a:    map[string]string{"x": head + "-- out/calc/outcome --\npassed\n-- out/calc/stdout.txt --\n1\n"},
			b:    map[string]string{"x": head + "-- out/calc/stdout.txt --\n2\n"},
			want: "disappeared\n  sheet/x calc: passed\n    stdout.txt removed\n",
			text: [2]string{"", noCase},
		},
		{
			name: "files with no outcome file are no case's",
			a:    map[string]string{"x": head + "-- out/calc/stdout.txt --\n1\n"},
			b:    map[string]string{"x": head + "-- out/calc/stdout.txt --\n2\n"},
			want: "",
			text: [2]string{noCase, noCase},
		},
		{
			name: "a perturbation's inputs are no case's files",
			a:    map[string]string{"x": head + "-- perturbation/doubled/in/sheet/A1 --\n2\n-- perturbation/doubled/out/calc/outcome --\npassed\n"},
			b:    map[string]string{"x": head + "-- perturbation/doubled/delete --\nsheet/B1\n-- perturbation/doubled/in/sheet/A1 --\n3\n-- perturbation/doubled/out/calc/outcome --\npassed\n"},
			want: "",
			text: [2]string{unlisted("sheet", "doubled"), unlisted("sheet", "doubled")},
		},
		{
			name: "a test's case appears in an input",
			a:    map[string]string{"x": head + "-- out/calc/outcome --\npassed\n"},
			b:    map[string]string{"x": head + "-- out/calc/outcome --\npassed\n-- out/evaluate/outcome --\npassed\n-- out/evaluate/values.txt --\nA1 1\n"},
			want: "appeared\n  sheet/x evaluate: passed\n    values.txt added\n",
		},
		{
			name: "a variant's case disappears",
			a: map[string]string{"x": head + "-- out/calc/outcome --\npassed\n" +
				"-- variant/two/about --\nA1 is 2.\n-- variant/two/in/sheet/A1 --\n2\n" +
				"-- variant/two/out/calc/outcome --\npassed\n-- variant/two/out/calc/stdout.txt --\n2\n"},
			b:    map[string]string{"x": head + "-- out/calc/outcome --\npassed\n"},
			want: "disappeared\n  sheet/x/variant/two calc: passed\n    stdout.txt removed\n",
		},
		{
			name: "a perturbation's case changes",
			a:    map[string]string{"x": head + "-- perturbation/doubled/in/sheet/A1 --\n2\n-- perturbation/doubled/out/calc/outcome --\npassed\n"},
			b:    map[string]string{"x": head + "-- perturbation/doubled/in/sheet/A1 --\n2\n-- perturbation/doubled/out/calc/outcome --\nskipped no formulas\n"},
			want: "outcome changed\n  sheet/x/perturbation/doubled calc: passed -> skipped no formulas\n",
			text: [2]string{unlisted("sheet", "doubled"), unlisted("sheet", "doubled")},
		},
		{
			name: "by rank, then input, then test",
			a: map[string]string{
				"a": head + "-- out/calc/outcome --\npassed\n-- out/calc/stdout.txt --\n1\n",
				"b": head + "-- out/calc/inputs --\nstdout.txt\n  in/sheet/A1\n-- out/calc/outcome --\npassed\n-- out/calc/stdout.txt --\n1\n",
				"m": head + "-- out/calc/outcome --\npassed\n-- out/evaluate/outcome --\npassed\n",
			},
			b: map[string]string{
				"a": head + "-- out/calc/outcome --\npassed\n-- out/calc/stdout.txt --\n2\n",
				"b": head + "-- out/calc/inputs --\nstdout.txt\n  in/sheet/A1:1-1\n-- out/calc/outcome --\npassed\n-- out/calc/stdout.txt --\n1\n",
				"m": head + "-- out/evaluate/outcome --\nfailed\n",
				"z": head + "-- out/evaluate/outcome --\npassed\n-- out/calc/outcome --\npassed\n",
			},
			want: "outcome changed\n  sheet/m evaluate: passed -> failed\n" +
				"disappeared\n  sheet/m calc: passed\n" +
				"bytes changed\n  sheet/a calc: passed\n    stdout.txt changed\n" +
				"ranges changed\n  sheet/b calc: passed\n    stdout.txt ranges changed\n      - in/sheet/A1\n      + in/sheet/A1:1-1\n" +
				"appeared\n  sheet/z calc: passed\n  sheet/z evaluate: passed\n",
		},
		{
			name: "an archive's inputs sit together",
			a:    map[string]string{},
			b: map[string]string{
				"x":     head + "-- out/calc/outcome --\npassed\n-- perturbation/t/in/sheet/A1 --\n2\n-- perturbation/t/out/calc/outcome --\npassed\n-- variant/v/in/sheet/A1 --\n3\n-- variant/v/out/calc/outcome --\npassed\n",
				"x-and": head + "-- out/calc/outcome --\npassed\n",
			},
			want: "appeared\n  sheet/x calc: passed\n  sheet/x/variant/v calc: passed\n  sheet/x/perturbation/t calc: passed\n  sheet/x-and calc: passed\n",
			text: [2]string{"", unlisted("sheet", "t")},
		},
		{
			name: "an input's description, inputs, flaws and gaps are no case's files",
			a:    map[string]string{"x": head + "-- out/calc/outcome --\npassed\n"},
			b: map[string]string{"x": "Another description.\n-- in/sheet/A1 --\n2\n-- flaws --\ncircular\n" +
				"-- gaps --\ncalc Waits on sheets#1.\n-- out/calc/outcome --\npassed\n"},
			want: "",
		},
	}
}

// productModule returns a module whose corpus root is its root, with the
// registry productRegistry, in a package with a _test.go file, and the
// archives of the corpus csv given by name, each with the inputs files of
// mapped.
func productModule(archives map[string]string) map[string]string {
	files := map[string]string{
		"go.mod":                  "module example.com/m\n\ngo 1.27\n",
		"m_test.go":               "package m\n",
		"testdata/hypercase.json": string(productRegistry().Marshal()),
	}
	for name, data := range archives {
		files["testdata/csv/"+name+".txtar"] = mapped(data)
	}
	return files
}

// productRegistry declares the file converter import, which makes a sheet
// of a CSV, and the suite calc, which runs on sheets, the CSVs' among them.
func productRegistry() registry.Registry {
	csv := registry.Type{Dir: "csv", Description: "A CSV export.", GoType: "example.com/m.CSV"}
	sheet := registry.Type{Dir: "sheet", Description: "A sheet.", GoType: "example.com/m.Sheet"}
	return registry.Registry{
		UpdateVar: "M_UPDATE_GOLDEN", CorpusRoot: mustRoot("."), RootPackage: true, Codes: true,
		Types: []registry.Type{csv, sheet},
		Converters: []registry.Converter{{
			Name: "import", Description: "Imports the CSV as a sheet.", Input: csv.GoType, Product: sheet.GoType,
			Owned: true, File: true, Corpora: []string{"csv"}, Paths: []registry.Path{{Corpus: "csv"}},
			Outputs:      []registry.Output{{Pattern: "error.txt", Description: "Why the importer rejects the CSV.", Inputs: registry.InputsAll}},
			ProductFiles: []registry.Output{{Pattern: "sheet/*", Description: "One file per cell, as a sheet's in/sheet/ holds them.", Inputs: registry.InputsFunc}},
		}},
		Suites: []registry.Suite{{Name: "calc", Description: "Runs calc.", Consumes: sheet.GoType, Corpora: []string{"csv", "sheet"},
			Paths: []registry.Path{{Corpus: "csv", Converters: []string{"import"}}, {Corpus: "sheet"}}, Probe: new(false)}},
	}
}

// TestProducts: a file converter's product, under via/<converter>/, is
// files of the converter's case, each shown as via/<converter>/<path>,
// after the case's own files. A change to the product alone ranks the
// converter's case bytes changed, and each case past the converter ranks on
// its own files. problemsText is the problems section --format text writes,
// where text[i] is the problem at c[i], if any. The report lists b's
// problems before a's.
func problemsText(c []string, text [2]string) string {
	var s string
	for _, i := range []int{1, 0} {
		if text[i] != "" {
			s += "  at " + c[i] + "\n    " + text[i] + "\n"
		}
	}
	if s == "" {
		return ""
	}
	return "problems\n" + s
}

// unlisted is the problem of a perturbation's variant in testdata/<typ>/x.txtar
// whose perturbation no corpus type lists.
func unlisted(typ, perturbation string) string {
	return "testdata/" + typ + "/x.txtar, perturbation/" + perturbation + "/: no corpus type of testdata/" + typ + "/ lists the perturbation " + perturbation + ", so the report can't say what its variant states."
}

func TestProducts(t *testing.T) {
	t.Parallel()
	const head = "A CSV.\n-- in/csv/x.csv --\n4\n"
	const noCaseProduct = "testdata/csv/x.txtar, via/import/: the case has its product and no outcome file. A case exists where its outcome file does, so the report shows no case here."
	const noCaseFilesProduct = "testdata/csv/x.txtar, out/import/ and via/import/: the case has files and its product, and no outcome file. A case exists where its outcome file does, so the report shows no case here."
	passed := func(product string) string {
		return head + "-- via/import/sheet/A1 --\n" + product + "\n-- out/import/outcome --\npassed\n"
	}
	for _, tt := range []struct {
		name string
		a, b string
		want string
		// problem is what the page lists as b's problem, if anything.
		problem string
		// text is the problem --format text writes at a and at b, if any.
		text [2]string
	}{
		{
			name: "the product alone",
			a:    passed("4") + "-- out/calc/outcome --\npassed\n-- out/calc/stdout.txt --\n4\n",
			b:    passed("=2*2") + "-- out/calc/outcome --\npassed\n-- out/calc/stdout.txt --\n4\n",
			want: "bytes changed\n  csv/x import: passed\n    via/import/sheet/A1 changed\n",
		},
		{
			name: "the product and a case past the converter, each its own case's",
			a:    passed("4") + "-- out/calc/outcome --\npassed\n-- out/calc/stdout.txt --\n4\n",
			b:    passed("5") + "-- out/calc/outcome --\npassed\n-- out/calc/stdout.txt --\n5\n",
			want: "bytes changed\n  csv/x calc: passed\n    stdout.txt changed\n  csv/x import: passed\n    via/import/sheet/A1 changed\n",
		},
		{
			name: "a product's files added and removed",
			a:    passed("4"),
			b:    head + "-- via/import/sheet/B1 --\n4\n-- out/import/outcome --\npassed\n",
			want: "bytes changed\n  csv/x import: passed\n    via/import/sheet/A1 removed\n    via/import/sheet/B1 added\n",
		},
		{
			name: "the outcome and the product, ranked once",
			a:    passed("4") + "-- out/calc/outcome --\npassed\n-- out/calc/stdout.txt --\n4\n",
			b: head + "-- out/calc/outcome --\nstopped import\n" +
				"-- out/import/error.txt --\nline 1: no\n-- out/import/outcome --\npassed\ncodes C101\n",
			want: "outcome changed\n  csv/x calc: passed -> stopped import\n    stdout.txt removed\n" +
				"  csv/x import: passed -> passed; codes C101\n    error.txt added\n    via/import/sheet/A1 removed\n",
		},
		{
			name: "the case's own files, then its product's",
			a:    passed("4"),
			b:    passed("5") + "-- out/import/zz.txt --\nz\n",
			want: "bytes changed\n  csv/x import: passed\n    zz.txt added\n    via/import/sheet/A1 changed\n",
		},
		{
			name: "a variant's product and a perturbation's",
			a: passed("4") + "-- variant/v/in/csv/x.csv --\n5\n-- variant/v/via/import/sheet/A1 --\n5\n-- variant/v/out/import/outcome --\npassed\n" +
				"-- perturbation/t/in/csv/x.csv --\n6\n-- perturbation/t/via/import/sheet/A1 --\n6\n-- perturbation/t/out/import/outcome --\npassed\n",
			b: passed("4") + "-- variant/v/in/csv/x.csv --\n5\n-- variant/v/via/import/sheet/A1 --\n=2+3\n-- variant/v/out/import/outcome --\npassed\n" +
				"-- perturbation/t/in/csv/x.csv --\n6\n-- perturbation/t/via/import/sheet/A1 --\n=3+3\n-- perturbation/t/out/import/outcome --\npassed\n",
			want: "bytes changed\n  csv/x/variant/v import: passed\n    via/import/sheet/A1 changed\n  csv/x/perturbation/t import: passed\n    via/import/sheet/A1 changed\n",
			text: [2]string{unlisted("csv", "t"), unlisted("csv", "t")},
		},
		{
			name: "a converter's case appears with its product",
			a:    head,
			b:    passed("4"),
			want: "appeared\n  csv/x import: passed\n    via/import/sheet/A1 added\n",
		},
		{
			// A product's file is mapped as via/<converter>/<path>.
			name: "a product file's ranges alone",
			a:    passed("4") + "-- out/import/inputs --\nvia/import/sheet/A1\n  in/csv/x.csv\n",
			b:    passed("4") + "-- out/import/inputs --\nvia/import/sheet/A1\n  in/csv/x.csv:1-1\n",
			want: "ranges changed\n  csv/x import: passed\n    via/import/sheet/A1 ranges changed\n      - in/csv/x.csv\n      + in/csv/x.csv:1-1\n",
		},
		{
			name: "a product file the map doesn't name",
			a:    passed("4") + "-- out/import/inputs --\nvia/import/sheet/A1\n",
			b:    passed("4") + "-- out/import/inputs --\n",
			want: "ranges changed\n  csv/x import: passed\n",
			text: [2]string{"", "testdata/csv/x.txtar, out/import/inputs: the inputs file doesn't map via/import/sheet/A1, a file of the case, so the report shows no ranges for it."},
		},
		{
			// A case exists where its outcome file does, its product's
			// files included.
			name:    "a product with no outcome file is no case's",
			a:       head + "-- via/import/sheet/A1 --\n4\n",
			b:       head + "-- via/import/sheet/A1 --\n5\n",
			want:    "",
			problem: "<code>testdata/csv/x.txtar, via/import/</code>: the case has its product and no outcome file.",
			text:    [2]string{noCaseProduct, noCaseProduct},
		},
		{
			name:    "nor are files and a product",
			a:       head + "-- out/import/error.txt --\nno\n-- via/import/sheet/A1 --\n4\n",
			b:       head + "-- out/import/error.txt --\nno\n-- via/import/sheet/A1 --\n5\n",
			want:    "",
			problem: "<code>testdata/csv/x.txtar, out/import/ and via/import/</code>: the case has files and its product, and no outcome file.",
			text:    [2]string{noCaseFilesProduct, noCaseFilesProduct},
		},
	} {
		t.Run(tt.name, func(t *testing.T) {
			t.Parallel()
			g := gittest.New(t)
			c := revisions(t, g, productModule(map[string]string{"x": tt.a}), productModule(map[string]string{"x": tt.b}))
			want := problemsText(c, tt.text) + tt.want
			if got := ok(t, g, "", "report", "--format", "text", c[0], c[1]); got != want {
				t.Errorf("got:\n%s\nwant:\n%s", got, want)
			}
			if tt.problem != "" {
				ps := section(t, ok(t, g, "", "report", c[0], c[1]), `<section id="problems">`, "</section>")
				holds(t, "the problems", ps, `<h3>At <span class="rev">`+c[1]+`</span></h3>`, tt.problem)
			}
		})
	}
}

// TestProductsLeftOut: a revision whose registries declare no file
// converter of a via/<converter>/ section's name leaves the section out,
// and the report compares no product of its case with the other revision's,
// either way round, so a product only one revision places is no change of
// its case. The report says so, as a problem at that revision, on the page
// and in the plain text.
func TestProductsLeftOut(t *testing.T) {
	t.Parallel()
	const x = "A CSV.\n-- in/csv/x.csv --\n4\n-- via/import/sheet/A1 --\nV\n-- out/import/outcome --\npassed\n"
	plain := productRegistry()
	plain.Converters[0].File, plain.Converters[0].ProductFiles = false, nil
	for _, tt := range []struct {
		name string
		at   int // the revision that leaves the product out
	}{{"at a", 0}, {"at b", 1}} {
		t.Run(tt.name, func(t *testing.T) {
			t.Parallel()
			mods := []map[string]string{
				productModule(map[string]string{"x": strings.ReplaceAll(x, "V", "4")}),
				productModule(map[string]string{"x": strings.ReplaceAll(x, "V", "5")}),
			}
			mods[tt.at]["testdata/hypercase.json"] = string(plain.Marshal())
			g := gittest.New(t)
			c := revisions(t, g, mods[0], mods[1])
			want := "problems\n  at " + c[tt.at] + "\n    testdata/csv/x.txtar, via/import/sheet/A1: the section is a product of import, and no registry declares a file converter of that name over testdata/csv/, so the report leaves it out, and doesn't compare its case's product.\n"
			if got := ok(t, g, "", "report", "--format", "text", c[0], c[1]); got != want {
				t.Errorf("got:\n%s\nwant the problem, and no change:\n%s", got, want)
			}
			ps := section(t, ok(t, g, "", "report", c[0], c[1]), `<section id="problems">`, "</section>")
			holds(t, "the problems", ps, `<h3>At <span class="rev">`+c[tt.at]+`</span></h3>`,
				"<code>testdata/csv/x.txtar, via/import/sheet/A1</code>: the section is a product of import, and no registry declares a file converter of that name over testdata/csv/, so the report leaves it out, and doesn&#39;t compare its case&#39;s product.</li>")
			lacks(t, "the problems", ps, `<h3>At <span class="rev">`+c[1-tt.at]+`</span></h3>`)
		})
	}
}
