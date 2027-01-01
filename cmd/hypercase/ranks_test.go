package main

import (
	"fmt"
	"strings"
	"testing"

	"github.com/sdboyer/hypercase/internal/gittest"
	"github.com/sdboyer/hypercase/internal/registry"
)

// TestRanks: changed outcomes come first, then hypercases that disappeared,
// then hypercases whose other files changed under the same outcome, then hypercases
// whose inputs file alone changed, then hypercases that appeared. A hypercase exists
// where its outcome file does, a hypercase is listed once, at its first rank,
// and only the hypercases' files and inputs files are changes.
func TestRanks(t *testing.T) {
	t.Parallel()
	for _, tt := range rankCases() {
		t.Run(tt.name, func(t *testing.T) {
			t.Parallel()
			g := gittest.New(t)
			c := revisions(t, g, rankModule(tt.a), rankModule(tt.b))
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

// rankModule returns a module as module does, whose registry gives
// testdata/sheet/ a corpus type, with the perturbations doubled and t
// that the rank cases' variants are of, owned, so the package's update
// writes their variants' inputs.
func rankModule(archives map[string]string) map[string]string {
	files := module(archives)
	sheet := registry.TypeName{Spelling: "m.Sheet", Path: "example.com/m.Sheet"}
	reg := moduleRegistry()
	reg.Types = []registry.Type{{Dir: "sheet", Description: "A sheet.", Type: sheet, Perturbations: []registry.Perturbation{
		{Name: "doubled", Description: "Doubles A1.", Owned: true},
		{Name: "t", Description: "Changes A1.", Owned: true},
	}}}
	files[regPath(".")] = regIn(".", consuming(reg, sheet))
	return files
}

// rankCases are the cases of TestRanks.
func rankCases() []rankCase {
	const head = "An input.\n-- in/sheet/A1 --\n1\n"
	const noHypercase = "testdata/sheet/x.txtar, out/calc/: the archive commits files and no outcome file. A hypercase exists where its outcome file does, so the report shows no hypercase here."
	return []rankCase{
		{
			name: "unchanged",
			a:    map[string]string{"x": head + "-- out/calc/go/outcome --\npassed\n-- out/calc/go/stdout.txt --\n1\n"},
			b:    map[string]string{"x": head + "-- out/calc/go/outcome --\npassed\n-- out/calc/go/stdout.txt --\n1\n"},
			want: "",
		},
		{
			name: "the outcome alone",
			a:    map[string]string{"x": head + "-- out/calc/go/outcome --\npassed\n"},
			b:    map[string]string{"x": head + "-- out/calc/go/outcome --\nfailed\n"},
			want: "outcome changed\n  sheet/x calc/go: passed -> failed\n",
		},
		{
			name: "the outcome's detail",
			a:    map[string]string{"x": head + "-- out/calc/go/outcome --\npassed\ncodes S101\n"},
			b:    map[string]string{"x": head + "-- out/calc/go/outcome --\npassed\ncodes S101 S102\n"},
			want: "outcome changed\n  sheet/x calc/go: passed; codes S101 -> passed; codes S101 S102\n",
		},
		{
			name: "the outcome and files, ranked once",
			a:    map[string]string{"x": head + "-- out/calc/go/outcome --\npassed\n-- out/calc/go/stdout.txt --\n1\n"},
			b:    map[string]string{"x": head + "-- out/calc/go/error.txt --\nno\n-- out/calc/go/outcome --\nfailed\n"},
			want: "outcome changed\n  sheet/x calc/go: passed -> failed\n    error.txt added\n    stdout.txt removed\n",
		},
		{
			name: "files alone",
			a: map[string]string{"x": head + "-- out/calc/go/outcome --\npassed\n-- out/calc/go/stderr.txt --\nwarn\n" +
				"-- out/calc/go/stdout.txt --\n1\n-- out/calc/go/tables/a.csv --\n1\n"},
			b: map[string]string{"x": head + "-- out/calc/go/outcome --\npassed\n-- out/calc/go/stdout.txt --\n1\n" +
				"-- out/calc/go/tables/a.csv --\n2\n-- out/calc/go/values.txt --\nA1 1\n"},
			want: "bytes changed\n  sheet/x calc/go: passed\n    stderr.txt removed\n    tables/a.csv changed\n    values.txt added\n",
		},
		{
			// A hypercase exists where its outcome file does, so one that gains
			// its outcome appears, with every file it has.
			name: "an outcome file added",
			a:    map[string]string{"x": head + "-- out/calc/go/stdout.txt --\n1\n"},
			b:    map[string]string{"x": head + "-- out/calc/go/outcome --\npassed\n-- out/calc/go/stdout.txt --\n1\n"},
			want: "appeared\n  sheet/x calc/go: passed\n    stdout.txt added\n",
			text: [2]string{noHypercase, ""},
		},
		{
			name: "an outcome file removed",
			a:    map[string]string{"x": head + "-- out/calc/go/outcome --\npassed\n-- out/calc/go/stdout.txt --\n1\n"},
			b:    map[string]string{"x": head + "-- out/calc/go/stdout.txt --\n2\n"},
			want: "disappeared\n  sheet/x calc/go: passed\n    stdout.txt removed\n",
			text: [2]string{"", noHypercase},
		},
		{
			name: "files with no outcome file are no hypercase's",
			a:    map[string]string{"x": head + "-- out/calc/go/stdout.txt --\n1\n"},
			b:    map[string]string{"x": head + "-- out/calc/go/stdout.txt --\n2\n"},
			want: "",
			text: [2]string{noHypercase, noHypercase},
		},
		{
			name: "a perturbation's inputs are no hypercase's files",
			a:    map[string]string{"x": head + "-- perturbation/doubled/go/in/sheet/A1 --\n2\n-- perturbation/doubled/go/out/calc/go/outcome --\npassed\n"},
			b:    map[string]string{"x": head + "-- perturbation/doubled/go/delete --\nsheet/B1\n-- perturbation/doubled/go/in/sheet/A1 --\n3\n-- perturbation/doubled/go/out/calc/go/outcome --\npassed\n"},
			want: "",
		},
		{
			name: "a test's hypercase appears in an input",
			a:    map[string]string{"x": head + "-- out/calc/go/outcome --\npassed\n"},
			b:    map[string]string{"x": head + "-- out/calc/go/outcome --\npassed\n-- out/evaluate/go/outcome --\npassed\n-- out/evaluate/go/values.txt --\nA1 1\n"},
			want: "appeared\n  sheet/x evaluate/go: passed\n    values.txt added\n",
		},
		{
			name: "a variant's hypercase disappears",
			a: map[string]string{"x": head + "-- out/calc/go/outcome --\npassed\n" +
				"-- variant/two/about --\nA1 is 2.\n-- variant/two/in/sheet/A1 --\n2\n" +
				"-- variant/two/out/calc/go/outcome --\npassed\n-- variant/two/out/calc/go/stdout.txt --\n2\n"},
			b:    map[string]string{"x": head + "-- out/calc/go/outcome --\npassed\n"},
			want: "disappeared\n  sheet/x/variant/two calc/go: passed\n    stdout.txt removed\n",
		},
		{
			name: "a perturbation's hypercase changes",
			a:    map[string]string{"x": head + "-- perturbation/doubled/go/in/sheet/A1 --\n2\n-- perturbation/doubled/go/out/calc/go/outcome --\npassed\n"},
			b:    map[string]string{"x": head + "-- perturbation/doubled/go/in/sheet/A1 --\n2\n-- perturbation/doubled/go/out/calc/go/outcome --\nskipped no formulas\n"},
			want: "outcome changed\n  sheet/x/perturbation/doubled/go calc/go: passed -> skipped no formulas\n",
		},
		{
			name: "by rank, then input, then test",
			a: map[string]string{
				"a": head + "-- out/calc/go/outcome --\npassed\n-- out/calc/go/stdout.txt --\n1\n",
				"b": head + "-- out/calc/go/inputs --\nstdout.txt\n  in/sheet/A1\n-- out/calc/go/outcome --\npassed\n-- out/calc/go/stdout.txt --\n1\n",
				"m": head + "-- out/calc/go/outcome --\npassed\n-- out/evaluate/go/outcome --\npassed\n",
			},
			b: map[string]string{
				"a": head + "-- out/calc/go/outcome --\npassed\n-- out/calc/go/stdout.txt --\n2\n",
				"b": head + "-- out/calc/go/inputs --\nstdout.txt\n  in/sheet/A1:1-1\n-- out/calc/go/outcome --\npassed\n-- out/calc/go/stdout.txt --\n1\n",
				"m": head + "-- out/evaluate/go/outcome --\nfailed\n",
				"z": head + "-- out/evaluate/go/outcome --\npassed\n-- out/calc/go/outcome --\npassed\n",
			},
			want: "outcome changed\n  sheet/m evaluate/go: passed -> failed\n" +
				"disappeared\n  sheet/m calc/go: passed\n" +
				"bytes changed\n  sheet/a calc/go: passed\n    stdout.txt changed\n" +
				"ranges changed\n  sheet/b calc/go: passed\n    stdout.txt ranges changed\n      - in/sheet/A1\n      + in/sheet/A1:1-1\n" +
				"appeared\n  sheet/z calc/go: passed\n  sheet/z evaluate/go: passed\n",
		},
		{
			name: "an archive's inputs sit together",
			a:    map[string]string{},
			b: map[string]string{
				"x":     head + "-- out/calc/go/outcome --\npassed\n-- perturbation/t/go/in/sheet/A1 --\n2\n-- perturbation/t/go/out/calc/go/outcome --\npassed\n-- variant/v/in/sheet/A1 --\n3\n-- variant/v/out/calc/go/outcome --\npassed\n",
				"x-and": head + "-- out/calc/go/outcome --\npassed\n",
			},
			want: "appeared\n  sheet/x calc/go: passed\n  sheet/x/variant/v calc/go: passed\n  sheet/x/perturbation/t/go calc/go: passed\n  sheet/x-and calc/go: passed\n",
		},
		{
			name: "an input's description, inputs, flaws and gaps are no hypercase's files",
			a:    map[string]string{"x": head + "-- out/calc/go/outcome --\npassed\n"},
			b: map[string]string{"x": "Another description.\n-- in/sheet/A1 --\n2\n-- flaws --\ncircular\n" +
				"-- gaps --\ncalc/go Waits on sheets#1.\n-- out/calc/go/outcome --\npassed\n"},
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
		"go.mod":     "module example.com/m\n\ngo 1.27\n",
		"m_test.go":  "package m\n",
		regPath("."): regIn(".", productRegistry()),
	}
	for name, data := range archives {
		files["testdata/csv/"+name+".txtar"] = mapped(data)
	}
	return files
}

// productRegistry declares the file morphism import, which makes a sheet
// of a CSV, and the suite calc, which runs on sheets, the CSVs' among them.
func productRegistry() registry.Registry {
	csv := registry.Type{Dir: "csv", Description: "A CSV export.", Type: registry.TypeName{Spelling: "m.CSV", Path: "example.com/m.CSV"}}
	sheet := registry.Type{Dir: "sheet", Description: "A sheet.", Type: registry.TypeName{Spelling: "m.Sheet", Path: "example.com/m.Sheet"}}
	return registry.Registry{
		Update: mUpdate, RootPackage: true, Codes: true,
		Types: []registry.Type{csv, sheet},
		Morphisms: []registry.Morphism{{
			Name: "import", Description: "Imports the CSV as a sheet.", Input: csv.Type, Product: sheet.Type,
			Owned: true, File: true, Corpora: []string{"csv"}, Paths: []registry.Path{{Corpus: "csv"}},
			Outputs:      []registry.Output{{Pattern: "error.txt", Description: "Why the importer rejects the CSV.", Inputs: registry.InputsAll}},
			ProductFiles: []registry.Output{{Pattern: "sheet/*", Description: "One file per cell, as a sheet's in/sheet/ holds them.", Inputs: registry.InputsFunc}},
		}},
		Suites: []registry.Suite{{Name: "calc", Description: "Runs calc.", Consumes: sheet.Type, Corpora: []string{"csv", "sheet"},
			Paths: []registry.Path{{Corpus: "csv", Morphisms: []string{"import"}}, {Corpus: "sheet"}}, Probe: new(false)}},
	}
}

// TestProducts: a file morphism's product, under via/<morphism>/<lang>/, is
// files of the morphism's hypercase, each shown as via/<morphism>/<lang>/<path>,
// after the hypercase's own files. A change to the product alone ranks the
// morphism's hypercase bytes changed, and each hypercase past the morphism ranks on
// its own files. An inputs file names a product's file without the
// language, and the report shows each such name, of a file or of a range's
// section, as the archive names the section, in the hypercase's language, in a
// change and in a problem alike. problemsText is the problems section
// --format text writes, where text[i] is the problem at c[i], if any. The
// report lists b's problems before a's.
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

func TestProducts(t *testing.T) {
	t.Parallel()
	const head = "A CSV.\n-- in/csv/x.csv --\n4\n"
	const noHypercaseProduct = "testdata/csv/x.txtar, via/import/: the archive commits a product and no outcome file. A hypercase exists where its outcome file does, so the report shows no hypercase here."
	const noHypercaseFilesProduct = "testdata/csv/x.txtar, out/import/ and via/import/: the archive commits files and a product, and no outcome file. A hypercase exists where its outcome file does, so the report shows no hypercase here."
	passed := func(product string) string {
		return head + "-- via/import/go/sheet/A1 --\n" + product + "\n-- out/import/go/outcome --\npassed\n"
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
			a:    passed("4") + "-- out/calc/go/outcome --\npassed\n-- out/calc/go/stdout.txt --\n4\n",
			b:    passed("=2*2") + "-- out/calc/go/outcome --\npassed\n-- out/calc/go/stdout.txt --\n4\n",
			want: "bytes changed\n  csv/x import/go: passed\n    via/import/sheet/A1 changed\n",
		},
		{
			name: "the product and a hypercase past the morphism, each its own hypercase's",
			a:    passed("4") + "-- out/calc/go/outcome --\npassed\n-- out/calc/go/stdout.txt --\n4\n",
			b:    passed("5") + "-- out/calc/go/outcome --\npassed\n-- out/calc/go/stdout.txt --\n5\n",
			want: "bytes changed\n  csv/x calc/go: passed\n    stdout.txt changed\n  csv/x import/go: passed\n    via/import/sheet/A1 changed\n",
		},
		{
			name: "a product's files added and removed",
			a:    passed("4"),
			b:    head + "-- via/import/go/sheet/B1 --\n4\n-- out/import/go/outcome --\npassed\n",
			want: "bytes changed\n  csv/x import/go: passed\n    via/import/sheet/A1 removed\n    via/import/sheet/B1 added\n",
		},
		{
			name: "the outcome and the product, ranked once",
			a:    passed("4") + "-- out/calc/go/outcome --\npassed\n-- out/calc/go/stdout.txt --\n4\n",
			b: head + "-- out/calc/go/outcome --\nstopped import\n" +
				"-- out/import/go/error.txt --\nline 1: no\n-- out/import/go/outcome --\npassed\ncodes C101\n",
			want: "outcome changed\n  csv/x calc/go: passed -> stopped import\n    stdout.txt removed\n" +
				"  csv/x import/go: passed -> passed; codes C101\n    error.txt added\n    via/import/sheet/A1 removed\n",
		},
		{
			name: "the hypercase's own files, then its product's",
			a:    passed("4"),
			b:    passed("5") + "-- out/import/go/zz.txt --\nz\n",
			want: "bytes changed\n  csv/x import/go: passed\n    zz.txt added\n    via/import/sheet/A1 changed\n",
		},
		{
			name: "a variant's product and a perturbation's",
			a: passed("4") + "-- variant/v/in/csv/x.csv --\n5\n-- variant/v/via/import/go/sheet/A1 --\n5\n-- variant/v/out/import/go/outcome --\npassed\n" +
				"-- perturbation/t/go/in/csv/x.csv --\n6\n-- perturbation/t/go/via/import/go/sheet/A1 --\n6\n-- perturbation/t/go/out/import/go/outcome --\npassed\n",
			b: passed("4") + "-- variant/v/in/csv/x.csv --\n5\n-- variant/v/via/import/go/sheet/A1 --\n=2+3\n-- variant/v/out/import/go/outcome --\npassed\n" +
				"-- perturbation/t/go/in/csv/x.csv --\n6\n-- perturbation/t/go/via/import/go/sheet/A1 --\n=3+3\n-- perturbation/t/go/out/import/go/outcome --\npassed\n",
			want: "bytes changed\n  csv/x/variant/v import/go: passed\n    via/import/sheet/A1 changed\n  csv/x/perturbation/t/go import/go: passed\n    via/import/sheet/A1 changed\n",
		},
		{
			name: "a morphism's hypercase appears with its product",
			a:    head,
			b:    passed("4"),
			want: "appeared\n  csv/x import/go: passed\n    via/import/sheet/A1 added\n",
		},
		{
			// A product's file is mapped as via/<morphism>/<path>.
			name: "a product file's ranges alone",
			a:    passed("4") + "-- out/import/go/inputs --\nvia/import/sheet/A1\n  in/csv/x.csv\n",
			b:    passed("4") + "-- out/import/go/inputs --\nvia/import/sheet/A1\n  in/csv/x.csv:1-1\n",
			want: "ranges changed\n  csv/x import/go: passed\n    via/import/sheet/A1 ranges changed\n      - in/csv/x.csv\n      + in/csv/x.csv:1-1\n",
		},
		{
			name: "a product file the map doesn't name",
			a:    passed("4") + "-- out/import/go/inputs --\nvia/import/sheet/A1\n",
			b:    passed("4") + "-- out/import/go/inputs --\n",
			want: "ranges changed\n  csv/x import/go: passed\n",
			text: [2]string{"", "testdata/csv/x.txtar, out/import/inputs: the inputs file doesn't map via/import/sheet/A1, a file of the hypercase, so the report shows no ranges for it."},
		},
		{
			// A range into a product is shown as the inputs file names
			// its section, with no language.
			name: "a range into a product",
			a:    passed("4") + "-- out/calc/go/inputs --\nstdout.txt\n  via/import/sheet/A1\n-- out/calc/go/outcome --\npassed\n-- out/calc/go/stdout.txt --\n4\n",
			b:    passed("4") + "-- out/calc/go/inputs --\nstdout.txt\n  via/import/sheet/A1:1-1\n-- out/calc/go/outcome --\npassed\n-- out/calc/go/stdout.txt --\n4\n",
			want: "ranges changed\n  csv/x calc/go: passed\n    stdout.txt ranges changed\n      - via/import/sheet/A1\n      + via/import/sheet/A1:1-1\n",
		},
		{
			name: "a range into a product's file the archive doesn't hold",
			a:    passed("4") + "-- out/calc/go/inputs --\nstdout.txt\n  via/import/sheet/A1\n-- out/calc/go/outcome --\npassed\n-- out/calc/go/stdout.txt --\n4\n",
			b:    passed("4") + "-- out/calc/go/inputs --\nstdout.txt\n  via/import/sheet/B1\n-- out/calc/go/outcome --\npassed\n-- out/calc/go/stdout.txt --\n4\n",
			want: "ranges changed\n  csv/x calc/go: passed\n    stdout.txt ranges changed\n      - via/import/sheet/A1\n      + via/import/sheet/B1\n",
			text: [2]string{"", "testdata/csv/x.txtar, out/calc/inputs: the inputs file maps stdout.txt to via/import/sheet/B1, and the archive holds no section via/import/sheet/B1, so the report shows no lines of the range."},
		},
		{
			// A hypercase exists where its outcome file does, its product's
			// files included.
			name:    "a product with no outcome file is no hypercase's",
			a:       head + "-- via/import/go/sheet/A1 --\n4\n",
			b:       head + "-- via/import/go/sheet/A1 --\n5\n",
			want:    "",
			problem: "<code>testdata/csv/x.txtar, via/import/</code>: the archive commits a product and no outcome file.",
			text:    [2]string{noHypercaseProduct, noHypercaseProduct},
		},
		{
			name:    "nor are files and a product",
			a:       head + "-- out/import/go/error.txt --\nno\n-- via/import/go/sheet/A1 --\n4\n",
			b:       head + "-- out/import/go/error.txt --\nno\n-- via/import/go/sheet/A1 --\n5\n",
			want:    "",
			problem: "<code>testdata/csv/x.txtar, out/import/ and via/import/</code>: the archive commits files and a product, and no outcome file.",
			text:    [2]string{noHypercaseFilesProduct, noHypercaseFilesProduct},
		},
	} {
		t.Run(tt.name, func(t *testing.T) {
			t.Parallel()
			g := gittest.New(t)
			// csv's corpus type lists the perturbation t, owned, which a
			// hypercase's variant is of.
			reg := productRegistry()
			reg.Types[0].Perturbations = []registry.Perturbation{{Name: "t", Description: "Changes the CSV.", Owned: true}}
			var revs [2]map[string]string
			for i, x := range []string{tt.a, tt.b} {
				revs[i] = productModule(map[string]string{"x": x})
				revs[i][regPath(".")] = regIn(".", reg)
			}
			c := revisions(t, g, revs[0], revs[1])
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

// TestProductsOwnerMoved: a file under via/<morphism>/ in the harness
// directory of a package that owned a file morphism before another took
// it, which no update writes, takes nothing from the morphism's hypercase,
// where a registry declares the file morphism over the corpus: the report
// compares the product its owner's harness directory has, and says it
// leaves the other file out, with no word of the product.
func TestProductsOwnerMoved(t *testing.T) {
	t.Parallel()
	const x = "A CSV.\n-- in/csv/x.csv --\n4\n-- via/import/go/sheet/A1 --\nV\n-- out/import/go/outcome --\npassed\n"
	// b registers csv's corpus type and owns no morphism: it owned import
	// before the root package took it.
	other := productRegistry()
	other.RootPackage, other.Morphisms, other.Suites = false, nil, nil
	const left = "testdata/hypercase/go/b/csv/x.hypercase/via/import/sheet/A1"
	g := gittest.New(t)
	var c []string
	for i, v := range []string{"4", "5"} {
		files := productModule(map[string]string{"x": strings.ReplaceAll(x, "V", v)})
		files["b/b_test.go"] = "package b\n"
		files[regPath("b")] = regIn(".", other)
		// write removes the archive's packed file in each harness
		// directory before it moves the archive's files, so b's member goes
		// in after.
		write(t, g, files)
		write(t, g, map[string]string{left: "9\n"})
		c = append(c, g.Commit(fmt.Sprint("revision ", i)))
	}
	problem := left + ": no update writes the member, by what the registries say, so the report leaves it out. Delete it, or run hypercase strip, which removes it."
	want := problemsText(c, [2]string{problem, problem}) + "bytes changed\n  csv/x import/go: passed\n    via/import/sheet/A1 changed\n"
	if got := ok(t, g, "", "report", "--format", "text", c[0], c[1]); got != want {
		t.Errorf("got:\n%s\nwant:\n%s", got, want)
	}
}

// TestProductsLeftOut: at a revision whose registries declare a morphism
// as no file morphism, no update writes the morphism's product, so the
// report leaves out each file of it in a harness directory, and compares
// no product of its hypercase with the other revision's, either way round, nor
// the maps of its inputs file under via/<morphism>/: a product only one
// revision places is no change of its hypercase. The report says so, as a
// problem at that revision, on the page and in the plain text.
func TestProductsLeftOut(t *testing.T) {
	t.Parallel()
	const x = "A CSV.\n-- in/csv/x.csv --\n4\n-- via/import/go/sheet/A1 --\nV\n-- out/import/go/outcome --\npassed\n"
	plain := productRegistry()
	plain.Morphisms[0].File, plain.Morphisms[0].ProductFiles = false, nil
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
			mods[tt.at][regPath(".")] = regIn(".", plain)
			g := gittest.New(t)
			c := revisions(t, g, mods[0], mods[1])
			want := "problems\n  at " + c[tt.at] + "\n    testdata/hypercase/go/_top/csv/x.hypercase/via/import/sheet/A1: no update writes the member, by what the registries say, so the report leaves it out, and doesn't compare its hypercase's product. Delete it, or run hypercase strip, which removes it.\n"
			if got := ok(t, g, "", "report", "--format", "text", c[0], c[1]); got != want {
				t.Errorf("got:\n%s\nwant the problem, and no change:\n%s", got, want)
			}
			ps := section(t, ok(t, g, "", "report", c[0], c[1]), `<section id="problems">`, "</section>")
			holds(t, "the problems", ps, `<h3>At <span class="rev">`+c[tt.at]+`</span></h3>`,
				"<code>testdata/hypercase/go/_top/csv/x.hypercase/via/import/sheet/A1</code>: no update writes the member, by what the registries say, so the report leaves it out, and doesn&#39;t compare its hypercase&#39;s product. Delete it, or run hypercase strip, which removes it.</li>")
			lacks(t, "the problems", ps, `<h3>At <span class="rev">`+c[1-tt.at]+`</span></h3>`)
		})
	}
}
