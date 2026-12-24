package registry

import (
	"errors"
	"fmt"
	"maps"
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

// declaredTree is a module whose corpus root, the module root, has five
// registries, in packages whose order as root.Packages walks them is .,
// a, a-b, r and z, where a path sort would put a-b before a: four in Go
// and one, r's, in Rust. A sixth records another corpus root. Each is in a
// package with a _test.go file.
//
//   - . owns the suite calc and the converter parse over the sheet corpus,
//     and the perturbation upper in Go, and lists the flaw circular and the
//     property loops.
//   - a uses parse, as . declares it, and the file converter import, from
//     sheet, and lists circular too, and sheet's type, whose perturbation
//     it doesn't own.
//   - a-b uses import from the csv corpus, whose type it declares.
//   - r, in Rust, owns a suite named calc and a converter named parse over
//     the corpus sheet, whose type it declares, by its Rust path, m::Sheet,
//     and owns its perturbation upper in Rust. parse makes the type named
//     Graph, which Go's parse makes by pointer, *example.com/m.Graph, and
//     Rust's by value, m::Graph. r declares the corpus grid too, of the
//     type m::Grid, whose perturbation upper it owns.
//   - z declares the corpus loose, of a suite over the raw input view.
type declaredTree struct {
	dot, a, ab, r, z, other Registry
}

func newDeclaredTree() *declaredTree {
	sheet := Type{Dir: "sheet", Description: "A sheet.", Type: TypeName{"Sheet", "example.com/m.Sheet"},
		Perturbations: []Perturbation{{Name: "upper", Description: "Uppercases.", Gives: []string{}, Keeps: []string{"circular"}, Probe: true}}}
	owned := func(t Type) Type {
		t.Perturbations = slices.Clone(t.Perturbations)
		t.Perturbations[0].Owned = true
		return t
	}
	csv := Type{Dir: "csv", Description: "A CSV.", Type: TypeName{"CSV", "example.com/m.CSV"}, Perturbations: []Perturbation{}}
	stdout := []Output{{Pattern: "stdout.txt", Description: "What it prints.", Inputs: InputsAll}}
	parse := Converter{Name: "parse", Description: "Parses.", Input: TypeName{"Sheet", "example.com/m.Sheet"}, Product: TypeName{"Graph", "*example.com/m.Graph"},
		Corpora: []string{"sheet"}, Paths: []Path{{Corpus: "sheet", Converters: []string{}}}, Outputs: stdout, ProductFiles: []Output{}}
	ownedParse := parse
	ownedParse.Owned = true
	importer := Converter{Name: "import", Description: "Imports a CSV.", Input: TypeName{"CSV", "example.com/m.CSV"}, Product: TypeName{"Sheet", "example.com/m.Sheet"}, File: true,
		Outputs: stdout, ProductFiles: []Output{{Pattern: "sheet/*", Description: "A cell.", Inputs: InputsFunc}}}
	fromSheet, fromCSV := importer, importer
	fromSheet.Corpora, fromSheet.Paths = []string{"sheet"}, []Path{{Corpus: "sheet", Converters: []string{}}}
	fromCSV.Corpora, fromCSV.Paths = []string{"csv"}, []Path{{Corpus: "csv", Converters: []string{}}}
	calc := Suite{Name: "calc", Description: "Runs calc.", Consumes: TypeName{"Sheet", "example.com/m.Sheet"}, Corpora: []string{"sheet"},
		Paths: []Path{{Corpus: "sheet", Converters: []string{}}}, Probe: new(false), Outputs: stdout}
	base := func(l, dir string) Registry {
		return Registry{Lang: l, Harness: pkgAt(dir), TestFiles: []string{"x_test.go"}, UpdateVar: "M_UPDATE_GOLDEN", CorpusRoot: root.ModuleRoot(), Checks: []Check{}}
	}
	tr := &declaredTree{dot: base(lang.Go, "."), a: base(lang.Go, "a"), ab: base(lang.Go, "a-b"), r: base(rust, "r"), z: base(lang.Go, "z"), other: base(lang.Go, "other")}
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
	grid := Type{Dir: "grid", Description: "A grid.", Type: TypeName{"Grid", "m::Grid"},
		Perturbations: []Perturbation{{Name: "upper", Description: "Uppercases.", Gives: []string{}, Keeps: []string{}, Probe: true}}}
	rustSheet := owned(sheet)
	rustSheet.Type.Path = "m::Sheet"
	tr.r.Types = []Type{owned(grid), rustSheet}
	rustCalc := calc
	rustCalc.Consumes.Path = "m::Sheet"
	tr.r.Suites = []Suite{rustCalc}
	rustParse := ownedParse
	rustParse.Input.Path, rustParse.Product.Path = "m::Sheet", "m::Graph"
	tr.r.Converters = []Converter{rustParse}
	tr.z.Suites = []Suite{{Name: "tally", Description: "Tallies.", Consumes: TypeName{RawInput, "io/fs.FS"}, Corpora: []string{"loose"},
		Paths: []Path{{Corpus: "loose", Converters: []string{}}}, Probe: new(false), Outputs: stdout}}
	tr.other.CorpusRoot = mustCorpusRoot("other")
	return tr
}

func mustCorpusRoot(s string) root.CorpusRoot {
	r, err := root.ParseCorpusRoot(s)
	if err != nil {
		panic(err)
	}
	return r
}

// fsys returns the tree's module.
func (tr *declaredTree) fsys() fstest.MapFS {
	test := &fstest.MapFile{Data: []byte("package x\n")}
	fsys := fstest.MapFS{"go.mod": {Data: []byte("module example.com/m\n")}}
	for dir, r := range map[string]Registry{".": tr.dot, "a": tr.a, "a-b": tr.ab, "r": tr.r, "z": tr.z, "other": tr.other} {
		pre := ""
		if dir != "." {
			pre = dir + "/"
		}
		fsys[pre+"x_test.go"] = test
		fsys[pre+"testdata/"+Name] = &fstest.MapFile{Data: r.Marshal()}
	}
	return fsys
}

func dirsOf(ps []root.Pkg) []string {
	out := []string{}
	for _, p := range ps {
		out = append(out, p.Dir())
	}
	return out
}

// TestDeclare: the registries of a corpus root merge into one Declared,
// in one order: the registries, and the packages of each entry, in their
// packages' order, as root.Packages walks them, and every other list
// sorted by its key. A test is keyed by its name and the language of its
// registry, so a Go suite and a Rust suite of one name are two tests, and
// a perturbation's variant is keyed by language too, as
// perturbation/upper/rust. A Go and a Rust registry that declare one
// corpus directory, by types of one name, declare one corpus, whose type
// is the first registry's. A converter that packages only use takes its
// entry from its first user, and runs over every user's corpora, by every
// user's paths. Each type the registries name is listed once, by its
// name, with its path in each language that names it: Go's parse makes
// Graph by pointer and Rust's by value, and both make Graph.
func TestDeclare(t *testing.T) {
	d, err := ReadDeclared(newDeclaredTree().fsys(), root.ModuleRoot())
	if err != nil {
		t.Fatal(err)
	}
	var regs []string
	for _, g := range d.Regs {
		regs = append(regs, g.Package.Dir())
	}
	if want := []string{".", "a", "a-b", "r", "z"}; !slices.Equal(regs, want) {
		t.Errorf("the registries are those of %q, want %q", regs, want)
	}
	if d.UpdateVar != "M_UPDATE_GOLDEN" || d.Root != root.ModuleRoot() || len(d.Others) != 1 || d.Others[0].String() != "other" {
		t.Errorf("the update variable is %q, the root %s and the others %v", d.UpdateVar, d.Root, d.Others)
	}

	var flaws []string
	for _, f := range d.Flaws {
		flaws = append(flaws, fmt.Sprintf("%s %q %q", f.Entry.Name, f.Entry.Description, dirsOf(f.Packages)))
	}
	if want := []string{`circular "A loop." ["." "a"]`}; !slices.Equal(flaws, want) {
		t.Errorf("the flaws are %q, want %q", flaws, want)
	}
	if f, ok := d.Flaw("circular"); !ok || f.Description != "A loop." {
		t.Errorf("Flaw(circular) = %v, %t", f, ok)
	}
	if _, ok := d.Flaw("dangling"); ok {
		t.Errorf("Flaw(dangling) finds a flaw no registry lists")
	}
	if p, ok := d.Property("loops"); !ok || p.Description != "It loops." || len(d.Properties) != 1 || !slices.Equal(dirsOf(d.Properties[0].Packages), []string{"."}) {
		t.Errorf("the properties are %v", d.Properties)
	}

	var corpora []string
	for _, c := range d.Corpora {
		s := fmt.Sprintf("%s %q", c.Dir, dirsOf(c.Packages))
		if c.Type != nil {
			s += " " + c.Type.Type.Path
			if c.Type.Perturbations != nil {
				s += " with perturbations"
			}
		}
		for _, p := range c.Perturbations {
			s += fmt.Sprintf("; %s, %q, owned by %s", p.ID, p.Entry.Description, p.Owner.Dir())
		}
		corpora = append(corpora, s)
		if d.Corpus(c.Dir) != &d.Corpora[len(corpora)-1] {
			t.Errorf("Corpus(%s) isn't the corpus listed", c.Dir)
		}
	}
	if want := []string{
		`csv ["a-b"] example.com/m.CSV`,
		`grid ["r"] m::Grid; perturbation/upper/rust, "Uppercases.", owned by r`,
		`loose ["z"]`,
		`sheet ["." "a" "r"] example.com/m.Sheet; perturbation/upper/go, "Uppercases.", owned by .; perturbation/upper/rust, "Uppercases.", owned by r`,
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
		`calc/rust suite, owned by r, used by [], Runs calc., over ["sheet"] by ["sheet:"]`,
		`import/go converter, no owner, used by ["a" "a-b"], Imports a CSV. over ["sheet"], over ["csv" "sheet"] by ["csv:" "sheet:"]`,
		`parse/go converter, owned by ., used by ["a"], Parses. over ["sheet"], over ["sheet"] by ["sheet:"]`,
		`parse/rust converter, owned by r, used by [], Parses. over ["sheet"], over ["sheet"] by ["sheet:"]`,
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
	if want := []string{"calc/go", "calc/rust", "parse/go", "parse/rust"}; !slices.Equal(owned, want) || len(d.Owned("csv")) != 0 || len(d.Owned("grid")) != 0 {
		t.Errorf("the tests owned over sheet are %q, want %q, and over csv %v and grid %v, want none", owned, want, d.Owned("csv"), d.Owned("grid"))
	}
	for dir, want := range map[string]map[archive.TestID]bool{
		"sheet": {archive.NewTestID("calc", lang.Go): false, archive.NewTestID("calc", rust): false, archive.NewTestID("import", lang.Go): true, archive.NewTestID("parse", lang.Go): false, archive.NewTestID("parse", rust): false},
		"grid":  {},
		"csv":   {archive.NewTestID("import", lang.Go): true},
		"loose": {archive.NewTestID("tally", lang.Go): false},
		"gone":  {},
	} {
		if got := d.FileConverters(dir); !maps.Equal(got, want) {
			t.Errorf("FileConverters(%s) = %v, want %v", dir, got, want)
		}
	}

	var types []string
	for _, n := range d.Types {
		s := n.Name
		for _, p := range n.Paths {
			s += fmt.Sprintf("; %s: %s", p.Lang, p.Path)
		}
		types = append(types, s)
		if !slices.Equal(d.Paths(n.Name), n.Paths) {
			t.Errorf("Paths(%s) = %v, want %v", n.Name, d.Paths(n.Name), n.Paths)
		}
	}
	if want := []string{
		"CSV; go: example.com/m.CSV",
		"Graph; go: *example.com/m.Graph; rust: m::Graph",
		"Grid; rust: m::Grid",
		"Sheet; go: example.com/m.Sheet; rust: m::Sheet",
		"fs.FS; go: io/fs.FS",
	}; !slices.Equal(types, want) {
		t.Errorf("the types are\n%s\nwant\n%s", strings.Join(types, "\n"), strings.Join(want, "\n"))
	}
	if d.Paths("Sheets") != nil {
		t.Errorf("Paths(Sheets) finds a type no registry names")
	}
}

// TestDeclareDisagreements: Declare refuses registries that disagree, with
// each disagreement, in the order it checks them, and what ends it: two
// update variables, alone; a name that registries of one language give
// two types, alone; a test, by its name and language, that more than one
// package claims; a corpus directory with two types; a perturbation, in
// one language, that no package of that language owns, or that two do; a
// flaw's, or a property's, two entries; a converter's entries that
// differ; and a test of one name whose languages name its types
// otherwise. Registries of two languages disagree on none of their tests'
// other fields, which are keyed by language, and on a corpus directory
// both declare only by its type's name, its description, or the raw input
// view in one of them alone. Each disagreement across languages names
// each language's full path.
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
			"they record different update variables: A_UPDATE, in a/testdata/hypercase.json and z/testdata/hypercase.json; M_UPDATE_GOLDEN, in testdata/hypercase.json, a-b/testdata/hypercase.json and r/testdata/hypercase.json.\nOne project's registries record its one update variable: give every package over the corpus root the same decl.Project, and run its update.",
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
			"the corpus directory csv has two different corpus types:\n  ./a-b: CSV (example.com/m.CSV): \"A CSV.\"\n  ./z: the raw input view, fs.FS, which a suite's Corpus names\nAn archive's directory gives its type.\nA suite that names the directory as its Corpus runs over its archives' raw input views, with no type. Make the suite consume the corpus type and remove its Corpus, or move one set of archives to another directory. If the code does one of these already, a registry is stale: run the project's update over the whole module, which rewrites the registry of every package with tests.",
			"the flaw circular has two different entries:\n  .: \"A loop.\"\n  ./a: \"Another loop.\"\nDeclare the flaw once, in a package the others import, and register that declaration. If they register one declaration already, a registry is stale: run the project's update over the whole module, which rewrites the registry of every package with tests.",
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
			"the corpus directory sheet has two different corpus types:\n  . and ./a: Sheet (example.com/m.Sheet): \"A sheet.\"; the perturbation upper: \"Uppercases.\", gives [], keeps [circular], with a probe\n  ./a-b: CSV (example.com/m.CSV): \"A CSV.\"\nAn archive's directory gives its type.\nDeclare the type once, in a package the others import, and register that declaration. " + stale,
		}},
		{"a corpus type and the raw input view", func(tr *declaredTree) {
			tr.z.Suites[0].Corpora, tr.z.Suites[0].Paths = []string{"csv"}, []Path{{Corpus: "csv", Converters: []string{}}}
		}, []string{
			"the corpus directory csv has two different corpus types:\n  ./a-b: CSV (example.com/m.CSV): \"A CSV.\"\n  ./z: the raw input view, fs.FS, which a suite's Corpus names\nAn archive's directory gives its type.\nA suite that names the directory as its Corpus runs over its archives' raw input views, with no type. Make the suite consume the corpus type and remove its Corpus, or move one set of archives to another directory. If the code does one of these already, a registry is stale: run M_UPDATE_GOLDEN=1 go test ./..., which rewrites the registry of every package with tests.",
		}},
		// Across languages, a corpus directory's type has one name and one
		// description, and is the raw input view in every language or in
		// none.
		{"a corpus type's names across languages", func(tr *declaredTree) {
			tr.r.Types[1].Type = TypeName{"Sheets", "m::Sheets"}
		}, []string{
			"the corpus directory sheet has corpus types of different names in different languages:\n  . and ./a, in go registries: Sheet (example.com/m.Sheet)\n  ./r, in a rust registry: Sheets (m::Sheets)\nAn archive's directory gives its type, which every language names alike.\nName the type alike in every language: a registry names a type by its own name, without its package's path and through any pointer. If the code names it alike already, a registry is stale: run M_UPDATE_GOLDEN=1 go test ./..., which rewrites the registry of every package with tests.",
		}},
		{"a corpus type's descriptions across languages", func(tr *declaredTree) {
			tr.r.Types[1].Description = "A sheet of formulas."
		}, []string{
			"the corpus type Sheet, of testdata/sheet/, has different descriptions in different languages:\n  . and ./a, in go registries, as example.com/m.Sheet: \"A sheet.\"\n  ./r, in a rust registry, as m::Sheet: \"A sheet of formulas.\"\nEvery language reads the same archives, so the type has one description.\nDescribe the type alike in every language. If the code describes it alike already, a registry is stale: run M_UPDATE_GOLDEN=1 go test ./..., which rewrites the registry of every package with tests.",
		}},
		{"a corpus type and the raw input view across languages", func(tr *declaredTree) {
			tr.r.Types = tr.r.Types[:1]
			tr.r.Suites = append(tr.r.Suites, Suite{Name: "count", Description: "Counts.", Consumes: TypeName{RawInput, "hypercase::archive::fs::View"}, Corpora: []string{"sheet"},
				Paths: []Path{{Corpus: "sheet", Converters: []string{}}}, Probe: new(false), Outputs: []Output{}})
		}, []string{
			"the corpus directory sheet has two different corpus types:\n  . and ./a, in go registries: Sheet (example.com/m.Sheet): \"A sheet.\"; the perturbation upper: \"Uppercases.\", gives [], keeps [circular], with a probe\n  ./r, in a rust registry: the raw input view, fs.FS, which a suite's Corpus names\nAn archive's directory gives its type.\nA suite that names the directory as its Corpus runs over its archives' raw input views, with no type. Make the suite consume the corpus type and remove its Corpus, or move one set of archives to another directory. If the code does one of these already, a registry is stale: run M_UPDATE_GOLDEN=1 go test ./..., which rewrites the registry of every package with tests.",
		}},
		// A suite, or a converter, of one name in two languages names
		// the types it goes between alike in each. A type with no name of
		// its own is named by its language's spelling.
		{"a suite's input across languages", func(tr *declaredTree) {
			tr.r.Suites[0].Consumes = TypeName{"Grid", "m::Grid"}
		}, []string{
			"the suite calc's input has different names in different languages:\n  ., in a go registry: Sheet (example.com/m.Sheet)\n  ./r, in a rust registry: Grid (m::Grid)\nA test of one name is one test, which each language runs, so its input has one name.\nName the type alike in every language: a registry names a type by its own name, without its package's path and through any pointer. If the code names it alike already, a registry is stale: run M_UPDATE_GOLDEN=1 go test ./..., which rewrites the registry of every package with tests.",
		}},
		{"a converter's input and product across languages", func(tr *declaredTree) {
			tr.r.Converters[0].Input = TypeName{"Grid", "m::Grid"}
			for _, l := range []*Converter{&tr.dot.Converters[0], &tr.a.Converters[0]} {
				l.Product = TypeName{"[]*Row", "[]*example.com/m.Row"}
			}
			tr.r.Converters[0].Product = TypeName{"Vec<Row>", "alloc::vec::Vec<m::Row>"}
		}, []string{
			"the converter parse's input has different names in different languages:\n  ., in a go registry: Sheet (example.com/m.Sheet)\n  ./r, in a rust registry: Grid (m::Grid)\nA test of one name is one test, which each language runs, so its input has one name.\nName the type alike in every language: a registry names a type by its own name, without its package's path and through any pointer. If the code names it alike already, a registry is stale: run M_UPDATE_GOLDEN=1 go test ./..., which rewrites the registry of every package with tests.",
			"the converter parse's product has different names in different languages:\n  ., in a go registry: []*Row ([]*example.com/m.Row)\n  ./r, in a rust registry: Vec<Row> (alloc::vec::Vec<m::Row>)\nA test of one name is one test, which each language runs, so its product has one name.\nName the type alike in every language: a registry names a type by its own name, without its package's path and through any pointer. A type with no name of its own, such as a slice, is named by its language's spelling of it: declare a named type in each language. A generic type is named with its type arguments, which each language spells its own way: declare a type that isn't generic in each language. If the code names it alike already, a registry is stale: run M_UPDATE_GOLDEN=1 go test ./..., which rewrites the registry of every package with tests.",
		}},
		// Today's refusal of a type that the languages spell their own ways,
		// though each names it: Go's string and Rust's String, and Go's
		// interface Reader and Rust's trait object of it, dyn Reader. Names
		// are compared exactly, until hypercase#238 says otherwise.
		{"a converter's product as Go's string and Rust's String", func(tr *declaredTree) {
			for _, l := range []*Converter{&tr.dot.Converters[0], &tr.a.Converters[0]} {
				l.Product = TypeName{"string", "string"}
			}
			tr.r.Converters[0].Product = TypeName{"String", "alloc::string::String"}
		}, []string{
			"the converter parse's product has different names in different languages:\n  ., in a go registry: string (string)\n  ./r, in a rust registry: String (alloc::string::String)\nA test of one name is one test, which each language runs, so its product has one name.\nName the type alike in every language: a registry names a type by its own name, without its package's path and through any pointer. If the code names it alike already, a registry is stale: run M_UPDATE_GOLDEN=1 go test ./..., which rewrites the registry of every package with tests.",
		}},
		{"a converter's product as Go's interface and Rust's trait object", func(tr *declaredTree) {
			for _, l := range []*Converter{&tr.dot.Converters[0], &tr.a.Converters[0]} {
				l.Product = TypeName{"Reader", "io.Reader"}
			}
			tr.r.Converters[0].Product = TypeName{"dyn Reader", "dyn m::Reader"}
		}, []string{
			"the converter parse's product has different names in different languages:\n  ., in a go registry: Reader (io.Reader)\n  ./r, in a rust registry: dyn Reader (dyn m::Reader)\nA test of one name is one test, which each language runs, so its product has one name.\nName the type alike in every language: a registry names a type by its own name, without its package's path and through any pointer. A type with no name of its own, such as a slice, is named by its language's spelling of it: declare a named type in each language. If the code names it alike already, a registry is stale: run M_UPDATE_GOLDEN=1 go test ./..., which rewrites the registry of every package with tests.",
		}},
		{"a converter's product as a generic type", func(tr *declaredTree) {
			for _, l := range []*Converter{&tr.dot.Converters[0], &tr.a.Converters[0]} {
				l.Product = TypeName{"Pair[int,string]", "example.com/m.Pair[int,string]"}
			}
			tr.r.Converters[0].Product = TypeName{"Pair<i64, String>", "m::Pair<i64, alloc::string::String>"}
		}, []string{
			"the converter parse's product has different names in different languages:\n  ., in a go registry: Pair[int,string] (example.com/m.Pair[int,string])\n  ./r, in a rust registry: Pair<i64, String> (m::Pair<i64, alloc::string::String>)\nA test of one name is one test, which each language runs, so its product has one name.\nName the type alike in every language: a registry names a type by its own name, without its package's path and through any pointer. A generic type is named with its type arguments, which each language spells its own way: declare a type that isn't generic in each language. If the code names it alike already, a registry is stale: run M_UPDATE_GOLDEN=1 go test ./..., which rewrites the registry of every package with tests.",
		}},
		// A test of one name is a suite in every language or a converter
		// in every one.
		{"a suite in one language and a converter in another", func(tr *declaredTree) {
			c := tr.r.Converters[0]
			c.Name = "calc"
			tr.r.Suites, tr.r.Converters = []Suite{}, append(tr.r.Converters, c)
		}, []string{
			"the test calc is a suite in some languages and a converter in others:\n  ., in a go registry: a suite\n  ./r, in a rust registry: a converter\nA test of one name is one test, which each language runs, so it is a suite in every language or a converter in every one.\nMake the test a suite in every language, or a converter in every one, or rename it in some. If the code does one of these already, a registry is stale: run M_UPDATE_GOLDEN=1 go test ./..., which rewrites the registry of every package with tests.",
		}},
		// Registries of one language name one type by each name, and
		// where they name more, that is what Declare gives.
		{"a name of two types in one language", func(tr *declaredTree) {
			tr.z.Types = []Type{{Dir: "book", Description: "A book.", Type: TypeName{"Sheet", "example.com/n.Sheet"}, Perturbations: []Perturbation{}}}
			tr.a.Flaws[0].Description = "Another loop."
		}, []string{
			"the name Sheet names different types in go registries:\n  ., ./a and ./a-b: example.com/m.Sheet\n  ./z: example.com/n.Sheet\nA registry names each type by its own name, without its package's path and through any pointer, as every language does, so a language has one type of each name.\nRename one of the types, or make them one type. If the code has one type of the name already, a registry is stale: run M_UPDATE_GOLDEN=1 go test ./..., which rewrites the registry of every package with tests.",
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
			"the flaw circular has two different entries:\n  . and ./z: \"A loop.\"\n  ./a: \"Another loop.\"\nDeclare the flaw once, in a package the others import, and register that declaration. " + stale,
		}},
		{"a property's entries", func(tr *declaredTree) {
			tr.r.Properties = []Property{{Name: "loops", Description: "It cycles."}}
		}, []string{
			"the property loops has two different entries:\n  .: \"It loops.\"\n  ./r: \"It cycles.\"\nDeclare the property once, in a package the others import, and register that declaration. " + stale,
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
			tr.ab.Types = append(tr.ab.Types, Type{Dir: "loose", Description: "Loose.", Type: TypeName{"Loose", "example.com/m.Loose"}, Perturbations: []Perturbation{}})
			tr.r.Types[0].Perturbations[0].Owned = false
			tr.z.Flaws = []Flaw{{Name: "circular", Description: "Loops."}}
			tr.z.Properties = []Property{{Name: "loops", Description: "Loops."}}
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
			d, err := ReadDeclared(tr.fsys(), root.ModuleRoot())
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

// TestNameKindOf: a type's own name, in any language, is an identifier, a
// generic type's name with its type arguments, or the spelling of a type
// with no name of its own. An identifier's characters are ASCII letters,
// digits and underscores, and any that isn't ASCII, as a letter or a mark
// of another script. Go's map[ starts a map, not a generic type's
// arguments.
func TestNameKindOf(t *testing.T) {
	for _, tt := range []struct {
		name string
		want nameKind
	}{
		{"Sheet", identName},
		{"string", identName},
		{"String", identName},
		{"क्षRow", identName},
		{"a‿b", identName},
		{"Pair[int,string]", genericName},
		{"Pair<i64, String>", genericName},
		{"Vec<Row>", genericName},
		{"map<Row>", genericName},
		{"[]*Row", unnamedName},
		{"[3]Row", unnamedName},
		{"map[string]*Template", unnamedName},
		{"func(int) string", unnamedName},
		{"<-chan Row", unnamedName},
		{"(Row, Col)", unnamedName},
		{"dyn Reader", unnamedName},
		{"fn(u8) -> u8", unnamedName},
	} {
		if got := nameKindOf(tt.name); got != tt.want {
			t.Errorf("nameKindOf(%q) = %d, want %d", tt.name, got, tt.want)
		}
	}
}
