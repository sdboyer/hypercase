package registry

import (
	"errors"
	"fmt"
	"maps"
	"path"
	"slices"
	"strings"
	"testing"
	"testing/fstest"

	"github.com/sdboyer/hypercase/archive"
	"github.com/sdboyer/hypercase/internal/lang"
	"github.com/sdboyer/hypercase/internal/root"
)

// rust is a language other than Go, whose registries sit beside Go's in
// one corpus root.
const rust = "rust"

// declaredTree is a corpus root with five registries, of harnesses whose
// order, as root.CompareHarness orders them, is ., a, a-b, r and z, where a
// sort of their files' names would put a-b before a: four in Go and one,
// r's, in Rust. Each harness has a _test.go file.
//
//   - . owns the suite calc and the converter parse over the sheet corpus,
//     and the perturbation upper in Go, and lists the flaw circular and the
//     property loops.
//   - a uses parse, as . declares it, and the file converter import, from
//     sheet, and lists circular too, and sheet's type, whose perturbation
//     it doesn't own.
//   - a-b uses import from the csv corpus, whose type it declares.
//   - r, in Rust, owns a suite named calc over the corpus grid, whose
//     type it declares, named as Rust names a type, m::Grid, and owns
//     grid's perturbation upper.
//   - z declares the corpus loose, of a suite over the raw input view.
//
// dotRust, where a test gives one, is a Rust registry of ., beside Go's.
type declaredTree struct {
	dot, a, ab, r, z Registry
	dotRust          *Registry
}

func newDeclaredTree() *declaredTree {
	sheet := Type{Dir: "sheet", Description: "A sheet.", GoType: "example.com/m.Sheet",
		Perturbations: []Perturbation{{Name: "upper", Description: "Uppercases.", Gives: []string{}, Keeps: []string{"circular"}, Probe: true}}}
	owned := func(t Type) Type {
		t.Perturbations = slices.Clone(t.Perturbations)
		t.Perturbations[0].Owned = true
		return t
	}
	csv := Type{Dir: "csv", Description: "A CSV.", GoType: "example.com/m.CSV", Perturbations: []Perturbation{}}
	stdout := []Output{{Pattern: "stdout.txt", Description: "What it prints.", Inputs: InputsAll}}
	parse := Converter{Name: "parse", Description: "Parses.", Input: "example.com/m.Sheet", Product: "example.com/m.Graph",
		Corpora: []string{"sheet"}, Paths: []Path{{Corpus: "sheet", Converters: []string{}}}, Outputs: stdout, ProductFiles: []Output{}}
	ownedParse := parse
	ownedParse.Owned = true
	importer := Converter{Name: "import", Description: "Imports a CSV.", Input: "example.com/m.CSV", Product: "example.com/m.Sheet", File: true,
		Outputs: stdout, ProductFiles: []Output{{Pattern: "sheet/*", Description: "A cell.", Inputs: InputsFunc}}}
	fromSheet, fromCSV := importer, importer
	fromSheet.Corpora, fromSheet.Paths = []string{"sheet"}, []Path{{Corpus: "sheet", Converters: []string{}}}
	fromCSV.Corpora, fromCSV.Paths = []string{"csv"}, []Path{{Corpus: "csv", Converters: []string{}}}
	calc := Suite{Name: "calc", Description: "Runs calc.", Consumes: "example.com/m.Sheet", Corpora: []string{"sheet"},
		Paths: []Path{{Corpus: "sheet", Converters: []string{}}}, Probe: new(false), Outputs: stdout}
	base := func() Registry {
		return Registry{CorpusRoot: root.TopDir(), TestFiles: []string{"x_test.go"}, UpdateVar: "M_UPDATE_GOLDEN", Checks: []Check{}}
	}
	tr := &declaredTree{dot: base(), a: base(), ab: base(), r: base(), z: base()}
	tr.dot.RootPackage = true
	tr.dot.Flaws = []Flaw{{Name: "circular", Description: "A loop."}}
	tr.dot.Properties = []Property{{Name: "loops", Description: "It loops."}}
	tr.dot.Types = []Type{owned(sheet)}
	tr.dot.Suites = []Suite{calc}
	tr.dot.Converters = []Converter{ownedParse}
	tr.a.Flaws = []Flaw{{Name: "circular", Description: "A loop."}}
	tr.a.Types = []Type{sheet}
	tr.a.Converters = []Converter{parse, fromSheet}
	tr.ab.Types = []Type{csv}
	tr.ab.Converters = []Converter{fromCSV}
	grid := Type{Dir: "grid", Description: "A grid.", GoType: "m::Grid",
		Perturbations: []Perturbation{{Name: "upper", Description: "Uppercases.", Gives: []string{}, Keeps: []string{}, Probe: true}}}
	tr.r.Types = []Type{owned(grid)}
	rustCalc := calc
	rustCalc.Consumes, rustCalc.Corpora, rustCalc.Paths = "m::Grid", []string{"grid"}, []Path{{Corpus: "grid", Converters: []string{}}}
	tr.r.Suites = []Suite{rustCalc}
	tr.z.Suites = []Suite{{Name: "tally", Description: "Tallies.", Consumes: RawInput, Corpora: []string{"loose"},
		Paths: []Path{{Corpus: "loose", Converters: []string{}}}, Probe: new(false), Outputs: stdout}}
	return tr
}

// fsys returns the tree, whose root is the repository's top, and the
// corpus root, the registries' packages in ., a, a-b, r and z.
func (tr *declaredTree) fsys() fstest.MapFS {
	test := &fstest.MapFile{Data: []byte("package x\n")}
	fsys := fstest.MapFS{}
	for _, g := range []struct {
		lang, dir string
		r         Registry
	}{{lang.Go, ".", tr.dot}, {lang.Go, "a", tr.a}, {lang.Go, "a-b", tr.ab}, {rust, "r", tr.r}, {lang.Go, "z", tr.z}} {
		fsys[path.Join(g.dir, "x_test.go")] = test
		fsys[PathOf(g.lang, dirAt(g.dir))] = &fstest.MapFile{Data: g.r.Marshal()}
	}
	if tr.dotRust != nil {
		fsys[PathOf(rust, root.TopDir())] = &fstest.MapFile{Data: tr.dotRust.Marshal()}
	}
	return fsys
}

// pkgsOf names the packages of registries, each by its language and its
// harness's directory, as "go a".
func pkgsOf(regs []Reg) []string {
	out := []string{}
	for _, g := range regs {
		out = append(out, g.Lang+" "+g.Package.Dir())
	}
	return out
}

// TestDeclare: the registries of a corpus root merge into one Declared, in
// one order: the registries, and the packages of each entry, by harness,
// as root.CompareHarness orders them, and by language for one harness, and
// every other list sorted by its key. Each entry gives its packages, and a
// perturbation its owner, by language and harness. A test is keyed by its name and the language of
// its registry, so a Go suite and a Rust suite of one name are two tests,
// and a perturbation's variant is keyed by language too, as
// perturbation/upper/rust. The Rust registry declares a corpus directory of
// its own: a Go and a Rust registry that declare one directory disagree on
// its type (TestDeclareDisagreements). A converter that packages only use
// takes its entry from its first user, and runs over every user's corpora,
// by every user's paths.
func TestDeclare(t *testing.T) {
	d, err := ReadDeclared(newDeclaredTree().fsys(), root.TopDir(), false)
	if err != nil {
		t.Fatal(err)
	}
	var regs []string
	for _, g := range d.Regs {
		regs = append(regs, g.Lang+" "+g.Package.Dir())
	}
	if want := []string{"go .", "go a", "go a-b", "rust r", "go z"}; !slices.Equal(regs, want) {
		t.Errorf("the registries are those of %q, want %q", regs, want)
	}
	if d.UpdateVar != "M_UPDATE_GOLDEN" {
		t.Errorf("the update variable is %q", d.UpdateVar)
	}

	var flaws []string
	for _, f := range d.Flaws {
		flaws = append(flaws, fmt.Sprintf("%s %q %q", f.Entry.Name, f.Entry.Description, pkgsOf(f.Packages)))
	}
	if want := []string{`circular "A loop." ["go ." "go a"]`}; !slices.Equal(flaws, want) {
		t.Errorf("the flaws are %q, want %q", flaws, want)
	}
	if f, ok := d.Flaw("circular"); !ok || f.Description != "A loop." {
		t.Errorf("Flaw(circular) = %v, %t", f, ok)
	}
	if _, ok := d.Flaw("dangling"); ok {
		t.Errorf("Flaw(dangling) finds a flaw no registry lists")
	}
	if p, ok := d.Property("loops"); !ok || p.Description != "It loops." || len(d.Properties) != 1 || !slices.Equal(pkgsOf(d.Properties[0].Packages), []string{"go ."}) {
		t.Errorf("the properties are %v", d.Properties)
	}

	var corpora []string
	for _, c := range d.Corpora {
		s := fmt.Sprintf("%s %q", c.Dir, pkgsOf(c.Packages))
		if c.Type != nil {
			s += " " + c.Type.GoType
			if c.Type.Perturbations != nil {
				s += " with perturbations"
			}
		}
		for _, p := range c.Perturbations {
			s += fmt.Sprintf("; %s, %q, owned by %s", p.ID, p.Entry.Description, pkgsOf([]Reg{p.Owner})[0])
		}
		corpora = append(corpora, s)
		if d.Corpus(c.Dir) != &d.Corpora[len(corpora)-1] {
			t.Errorf("Corpus(%s) isn't the corpus listed", c.Dir)
		}
	}
	if want := []string{
		`csv ["go a-b"] example.com/m.CSV`,
		`grid ["rust r"] m::Grid; perturbation/upper/rust, "Uppercases.", owned by rust r`,
		`loose ["go z"]`,
		`sheet ["go ." "go a"] example.com/m.Sheet; perturbation/upper/go, "Uppercases.", owned by go .`,
	}; !slices.Equal(corpora, want) {
		t.Errorf("the corpora are\n%s\nwant\n%s", strings.Join(corpora, "\n"), strings.Join(want, "\n"))
	}
	if d.Corpus("gone") != nil {
		t.Errorf("Corpus(gone) finds a corpus no registry declares")
	}

	var tests []string
	for i := range d.Tests {
		c := &d.Tests[i]
		owner := "no owner"
		if c.Owner != nil {
			owner = "owned by " + c.Owner.Package.Dir()
		}
		var uses []string
		for _, u := range c.Uses {
			uses = append(uses, u.Package.Dir())
		}
		var paths []string
		for _, p := range c.Paths() {
			paths = append(paths, p.Corpus+":"+strings.Join(p.Converters, ","))
		}
		entry := c.Converter
		desc := ""
		switch {
		case c.Suite != nil:
			desc = c.Suite.Description
		case entry != nil:
			desc = fmt.Sprintf("%s over %q", entry.Description, entry.Corpora)
		}
		tests = append(tests, fmt.Sprintf("%s %s, %s, used by %q, %s, over %q by %q", c.ID, c.Kind(), owner, uses, desc, c.Corpora(), paths))
		if d.Test(c.ID) != c {
			t.Errorf("Test(%s) isn't the test listed", c.ID)
		}
	}
	if want := []string{
		`calc/go suite, owned by ., used by [], Runs calc., over ["sheet"] by ["sheet:"]`,
		`calc/rust suite, owned by r, used by [], Runs calc., over ["grid"] by ["grid:"]`,
		`import/go converter, no owner, used by ["a" "a-b"], Imports a CSV. over ["sheet"], over ["csv" "sheet"] by ["csv:" "sheet:"]`,
		`parse/go converter, owned by ., used by ["a"], Parses. over ["sheet"], over ["sheet"] by ["sheet:"]`,
		`tally/go suite, owned by z, used by [], Tallies., over ["loose"] by ["loose:"]`,
	}; !slices.Equal(tests, want) {
		t.Errorf("the tests are\n%s\nwant\n%s", strings.Join(tests, "\n"), strings.Join(want, "\n"))
	}
	if d.Test(archive.NewTestID("calc", "c")) != nil {
		t.Errorf("Test(calc/c) finds a test no registry lists")
	}

	var owned []string
	for _, c := range d.Owned("sheet") {
		owned = append(owned, c.ID.String())
	}
	if want := []string{"calc/go", "parse/go"}; !slices.Equal(owned, want) || len(d.Owned("csv")) != 0 {
		t.Errorf("the tests owned over sheet are %q, want %q, and over csv %v, want none", owned, want, d.Owned("csv"))
	}
	if g := d.Owned("grid"); len(g) != 1 || g[0].ID != archive.NewTestID("calc", rust) {
		t.Errorf("the tests owned over grid are %v, want calc/rust alone", g)
	}
	for dir, want := range map[string]map[archive.TestID]bool{
		"sheet": {archive.NewTestID("calc", lang.Go): false, archive.NewTestID("import", lang.Go): true, archive.NewTestID("parse", lang.Go): false},
		"grid":  {archive.NewTestID("calc", rust): false},
		"csv":   {archive.NewTestID("import", lang.Go): true},
		"loose": {archive.NewTestID("tally", lang.Go): false},
		"gone":  {},
	} {
		if got := d.FileConverters(dir); !maps.Equal(got, want) {
			t.Errorf("FileConverters(%s) = %v, want %v", dir, got, want)
		}
	}
}

// TestDeclareOneHarness: a Go and a Rust package of one harness, ., are
// two packages. Where both list a flaw, a property or a corpus alike, here
// loose, of suites over the raw input view, the entry gives both, each by
// its language, in the registries' order.
func TestDeclareOneHarness(t *testing.T) {
	t.Parallel()
	tr := newDeclaredTree()
	tr.dot.Suites = append(tr.dot.Suites, Suite{Name: "count", Description: "Counts.", Consumes: RawInput, Corpora: []string{"loose"},
		Paths: []Path{{Corpus: "loose", Converters: []string{}}}, Probe: new(false), Outputs: []Output{}})
	tr.dotRust = &Registry{CorpusRoot: root.TopDir(), TestFiles: []string{"x_test.go"}, UpdateVar: "M_UPDATE_GOLDEN", Checks: []Check{}, RootPackage: true,
		Flaws: tr.dot.Flaws, Properties: tr.dot.Properties,
		Suites: []Suite{{Name: "tally", Description: "Tallies.", Consumes: RawInput, Corpora: []string{"loose"},
			Paths: []Path{{Corpus: "loose", Converters: []string{}}}, Probe: new(false), Outputs: []Output{}}}}
	d, err := ReadDeclared(tr.fsys(), root.TopDir(), false)
	if err != nil {
		t.Fatal(err)
	}
	for _, tt := range []struct {
		what string
		got  []Reg
		want []string
	}{
		{"the flaw circular", d.Flaws[0].Packages, []string{"go .", "rust .", "go a"}},
		{"the property loops", d.Properties[0].Packages, []string{"go .", "rust ."}},
		{"the corpus loose", d.Corpus("loose").Packages, []string{"go .", "rust .", "go z"}},
	} {
		if got := pkgsOf(tt.got); !slices.Equal(got, tt.want) {
			t.Errorf("%s is listed by %q, want %q", tt.what, got, tt.want)
		}
	}
}

// TestUnchecked: a language whose registries over the corpus root record
// no root-package check is unchecked, whatever other languages' record,
// and one of its registries that records it is enough. Each unchecked
// language is given once, in the languages' order, and its refusal says,
// in no language's own terms, how to end it.
func TestUnchecked(t *testing.T) {
	t.Parallel()
	reg := func(lang string, rootPackage bool) Reg {
		return Reg{Lang: lang, Package: root.HarnessOf(root.TopDir(), root.TopDir()), Registry: &Registry{RootPackage: rootPackage}}
	}
	for _, tt := range []struct {
		regs []Reg
		want []string
	}{
		{nil, nil},
		{[]Reg{reg("go", true), reg("go", false), reg("rust", true)}, nil},
		{[]Reg{reg("go", false), reg("go", true), reg("rust", false), reg("py", true), reg("rust", false)}, []string{"rust"}},
		{[]Reg{reg("rust", false), reg("go", false)}, []string{"go", "rust"}},
	} {
		var got []string
		for _, e := range (&Declared{Regs: tt.regs}).Unchecked() {
			got = append(got, e.Lang)
		}
		if !slices.Equal(got, tt.want) {
			t.Errorf("the unchecked languages of %+v are %q, want %q", tt.regs, got, tt.want)
		}
	}
	e := &RootCheckError{Lang: "rust"}
	const want = "no rust registry records a root-package check, so no run of that language reports what no test there owns. A corpus root has a root package in each language whose tests run over it\n" +
		"Register the root-package check in one rust package over the corpus root, then run that package's update, which records the check in its registry."
	if got := e.Error() + "\n" + e.Fix(); got != want {
		t.Errorf("the refusal of rust reads\n%s\nwant\n%s", got, want)
	}
}

// TestDeclareDisagreements: Declare refuses registries that disagree, with
// each disagreement, in the order it checks them, and what ends it: two
// update variables, alone; a test, by its name and language, that more
// than one package claims; a corpus directory with two types; a
// perturbation, in one language, that no package of that language owns,
// or that two do; a flaw's, or a property's, two entries; and a
// converter's entries that differ. Registries of two languages disagree
// on none of their tests, which are keyed by language, but do on a corpus
// directory both declare, since each names its type as its language does.
// Each line of a flaw's, a property's or a corpus directory's entries names
// its packages' languages, and where the entries are of more than one
// language, as a Go and a Rust package of one harness give them, the fix
// declares the entry alike in each language.
func TestDeclareDisagreements(t *testing.T) {
	const stale = "If they register one declaration already, a registry is stale: run M_UPDATE_GOLDEN=1 go test ./..., which rewrites the registry of every package with tests."
	for _, tt := range []struct {
		name string
		edit func(tr *declaredTree)
		want []string
	}{
		{"update variables", func(tr *declaredTree) {
			tr.a.UpdateVar, tr.z.UpdateVar = "A_UPDATE", "A_UPDATE"
			tr.dot.Flaws[0].Description = "Another loop."
		}, []string{
			"they record different update variables: A_UPDATE, in testdata/hypercase/go/a.json and testdata/hypercase/go/z.json; M_UPDATE_GOLDEN, in testdata/hypercase/go/..json, testdata/hypercase/go/a-b.json and testdata/hypercase/rust/r.json.\nOne project's registries record its one update variable: give every package over the corpus root the same decl.Project, and run its update.",
		}},
		// Where no registry records an update variable, the fix names the
		// project's update, with no command, as strip does.
		{"no update variable", func(tr *declaredTree) {
			for _, r := range []*Registry{&tr.dot, &tr.a, &tr.ab, &tr.r, &tr.z} {
				r.UpdateVar = ""
			}
			tr.z.Suites[0].Corpora, tr.z.Suites[0].Paths = []string{"csv"}, []Path{{Corpus: "csv", Converters: []string{}}}
			tr.a.Flaws[0].Description = "Another loop."
		}, []string{
			"the corpus directory csv has two different corpus types:\n  ./a-b in go: example.com/m.CSV: \"A CSV.\"\n  ./z in go: the raw input view, fs.FS, which a suite's Corpus names\nAn archive's directory gives its type.\nA suite that names the directory as its Corpus runs over its archives' raw input views, with no type. Make the suite consume the corpus type and remove its Corpus, or move one set of archives to another directory. If the code does one of these already, a registry is stale: run the project's update over the whole module, which rewrites the registry of every package with tests.",
			"the flaw circular has two different entries:\n  . in go: \"A loop.\"\n  ./a in go: \"Another loop.\"\nDeclare the flaw once, in a package the others import, and register that declaration. If they register one declaration already, a registry is stale: run the project's update over the whole module, which rewrites the registry of every package with tests.",
		}},
		{"a suite two packages own", func(tr *declaredTree) {
			tr.z.Suites = append(tr.z.Suites, tr.dot.Suites[0])
			tr.z.Suites[1].Corpora, tr.z.Suites[1].Paths = []string{"loose"}, []Path{{Corpus: "loose", Converters: []string{}}}
		}, []string{
			"the test calc/go is owned by . and ./z, each as a suite. Test names are unique per language per corpus root, and one package owns each test.\nRename one of the suites, or remove one.",
		}},
		{"a converter two packages own", func(tr *declaredTree) {
			tr.a.Converters[0].Owned = true
		}, []string{
			"the test parse/go is owned by . and ./a, each as a converter. Test names are unique per language per corpus root, and one package owns each test.\nRename one of the converters, or remove one. Of . and ./a, which own the converter, one that only reads its product stops owning it by giving the converter to hypercase.Use in place of hypercase.Own.",
		}},
		{"a suite and the converter its users use", func(tr *declaredTree) {
			s := tr.z.Suites[0]
			s.Name = "import"
			tr.z.Suites = append(tr.z.Suites, s)
		}, []string{
			"the test import/go is owned by ./z as a suite, and used by ./a and ./a-b, each as a converter. Converters share the suites' test names, which are unique per language per corpus root. No package owns the converter, and owning it would add a test of the name.\nRename the suite or the converter, or remove one. To remove the converter, drop it from hypercase.Use in every package that uses it.",
		}},
		{"two corpus types", func(tr *declaredTree) {
			tr.ab.Types[0].Dir = "sheet"
			tr.ab.Converters[0].Corpora, tr.ab.Converters[0].Paths = []string{"sheet"}, []Path{{Corpus: "sheet", Converters: []string{}}}
		}, []string{
			"the corpus directory sheet has two different corpus types:\n  . and ./a in go: example.com/m.Sheet: \"A sheet.\"; the perturbation upper: \"Uppercases.\", gives [], keeps [circular], with a probe\n  ./a-b in go: example.com/m.CSV: \"A CSV.\"\nAn archive's directory gives its type.\nDeclare the type once, in a package the others import, and register that declaration. " + stale,
		}},
		{"a corpus type and the raw input view", func(tr *declaredTree) {
			tr.z.Suites[0].Corpora, tr.z.Suites[0].Paths = []string{"csv"}, []Path{{Corpus: "csv", Converters: []string{}}}
		}, []string{
			"the corpus directory csv has two different corpus types:\n  ./a-b in go: example.com/m.CSV: \"A CSV.\"\n  ./z in go: the raw input view, fs.FS, which a suite's Corpus names\nAn archive's directory gives its type.\nA suite that names the directory as its Corpus runs over its archives' raw input views, with no type. Make the suite consume the corpus type and remove its Corpus, or move one set of archives to another directory. If the code does one of these already, a registry is stale: run M_UPDATE_GOLDEN=1 go test ./..., which rewrites the registry of every package with tests.",
		}},
		// A Go registry and a Rust registry that declare one corpus
		// directory name its type as each language does, so they
		// disagree on it. hypercase#212 decides how a directory's type is
		// keyed across languages; this is the refusal until then.
		{"a corpus directory of a Go and a Rust registry", func(tr *declaredTree) {
			sheet := tr.dot.Types[0]
			sheet.GoType = "m::Sheet"
			tr.r.Types = append(tr.r.Types, sheet)
		}, []string{
			"the corpus directory sheet has two different corpus types:\n  . and ./a in go: example.com/m.Sheet: \"A sheet.\"; the perturbation upper: \"Uppercases.\", gives [], keeps [circular], with a probe\n  ./r in rust: m::Sheet: \"A sheet.\"; the perturbation upper: \"Uppercases.\", gives [], keeps [circular], with a probe\nAn archive's directory gives its type.\nDeclare the type once, in a package the others import, and register that declaration. " + stale,
		}},
		{"a perturbation no package owns", func(tr *declaredTree) {
			tr.r.Types[0].Perturbations[0].Owned = false
		}, []string{
			"the perturbation upper/rust, of testdata/grid/, is owned by no package, so nothing writes its variants' inputs, or judges them against what it makes.\nGive it to hypercase.Own in one package that registers its corpus type.",
		}},
		{"a perturbation two packages of its language own", func(tr *declaredTree) {
			tr.a.Types[0].Perturbations[0].Owned = true
		}, []string{
			"the perturbation upper/go, of testdata/sheet/, is owned by . and ./a. One package owns each perturbation.\nOwn it in one of them.",
		}},
		{"a flaw's entries", func(tr *declaredTree) {
			tr.a.Flaws[0].Description = "Another loop."
			tr.z.Flaws = []Flaw{{Name: "circular", Description: "A loop."}}
		}, []string{
			"the flaw circular has two different entries:\n  . and ./z in go: \"A loop.\"\n  ./a in go: \"Another loop.\"\nDeclare the flaw once, in a package the others import, and register that declaration. " + stale,
		}},
		{"a property's entries", func(tr *declaredTree) {
			tr.r.Properties = []Property{{Name: "loops", Description: "It cycles."}}
		}, []string{
			"the property loops has two different entries:\n  . in go: \"It loops.\"\n  ./r in rust: \"It cycles.\"\nDeclare the property alike in each language: once in each language, in a package its other packages import, with the same description in every language, and register each declaration. " + stale,
		}},
		{"a flaw of a Go and a Rust package of one harness", func(tr *declaredTree) {
			tr.dotRust = &Registry{CorpusRoot: root.TopDir(), TestFiles: []string{"x_test.go"}, UpdateVar: "M_UPDATE_GOLDEN", Checks: []Check{}, RootPackage: true,
				Flaws: []Flaw{{Name: "circular", Description: "Rust's loop."}}}
		}, []string{
			"the flaw circular has two different entries:\n  . and ./a in go: \"A loop.\"\n  . in rust: \"Rust's loop.\"\nDeclare the flaw alike in each language: once in each language, in a package its other packages import, with the same description in every language, and register each declaration. " + stale,
		}},
		{"a converter's entries", func(tr *declaredTree) {
			tr.a.Converters[0].Description = "Parses, as a says."
			tr.ab.Converters[0].File = false
			tr.ab.Converters[0].ProductFiles = []Output{}
		}, []string{
			"the registries that own or use the converter import/go differ in file and productFiles:\n  file:\n    ./a: true\n    ./a-b: false\n  productFiles:\n    ./a: sheet/* \"A cell.\" (inputs: func)\n    ./a-b: none\nEvery package that owns or uses a converter registers one declaration of it: a package that only uses a file converter tells by its own declaration whether an update writes the converter's case, and so the cases past it. Declare the converter once, in a package the others import, and register that declaration. " + stale,
			"the registries that own or use the converter parse/go differ in description:\n  description:\n    .: \"Parses.\"\n    ./a: \"Parses, as a says.\"\nEvery package that owns or uses a converter registers one declaration of it: a package that only uses a converter runs its own declaration of it to stage the cases past it, and the converter's case, which the package that owns it writes, records what the owner's declaration does. Declare the converter once, in a package the others import, and register that declaration. " + stale,
		}},
		{"each in turn", func(tr *declaredTree) {
			tr.a.Converters[0].Owned = true
			tr.ab.Types = append(tr.ab.Types, Type{Dir: "loose", Description: "Loose.", GoType: "example.com/m.Loose", Perturbations: []Perturbation{}})
			tr.r.Types[0].Perturbations[0].Owned = false
			tr.z.Flaws = []Flaw{{Name: "circular", Description: "Loops."}}
			tr.z.Properties = []Property{{Name: "loops", Description: "Loops."}}
			tr.r.Converters = []Converter{{Name: "parse", Description: "Parses.", Input: "x", Product: "y", Owned: true, Corpora: []string{}, Paths: []Path{}, Outputs: []Output{}, ProductFiles: []Output{}}}
		}, []string{
			"the test parse/go is owned by . and ./a, each as a converter.",
			"the corpus directory loose has two different corpus types:",
			"the perturbation upper/rust, of testdata/grid/, is owned by no package",
			"the flaw circular has two different entries:",
			"the property loops has two different entries:",
		}},
	} {
		t.Run(strings.ReplaceAll(tt.name, " ", "_"), func(t *testing.T) {
			tr := newDeclaredTree()
			tt.edit(tr)
			d, err := ReadDeclared(tr.fsys(), root.TopDir(), false)
			var es Disagreements
			if d != nil || !errors.As(err, &es) {
				t.Fatalf("ReadDeclared gave %v and the error %v, want the disagreements alone", d, err)
			}
			var got []string
			for _, e := range es {
				got = append(got, e.Error())
			}
			if len(got) != len(tt.want) {
				t.Fatalf("the disagreements are\n%s\nwant %d:\n%s", strings.Join(got, "\n\n"), len(tt.want), strings.Join(tt.want, "\n\n"))
			}
			for i, w := range tt.want {
				if !strings.HasPrefix(got[i], w) {
					t.Errorf("disagreement %d is\n%s\nwant one that starts\n%s", i, got[i], w)
				}
				if e := es[i]; e.Error() != e.Fact+"\n"+e.Fix || e.Fact == "" || e.Fix == "" {
					t.Errorf("disagreement %d's fact %q and fix %q aren't what it says, %q", i, e.Fact, e.Fix, e.Error())
				}
			}
			if err.Error() != strings.Join(got, "\n") {
				t.Errorf("the disagreements say %q, want each in turn", err.Error())
			}
		})
	}
}
