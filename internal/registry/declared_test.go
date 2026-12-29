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
// Each Go registry records goUpdate, and r's records rustUpdate. dotRust,
// where a test gives one, is a Rust registry of ., beside Go's.
type declaredTree struct {
	dot, a, ab, r, z Registry
	dotRust          *Registry
}

// rawGo and rawRust are the raw input view as a suite's input records it
// in Go and in Rust.
var (
	rawGo   = TypeName{RawInput, "io/fs.FS"}
	rawRust = TypeName{RawInput, "hypercase::archive::fs::View"}
)

// goUpdate and rustUpdate are the updates the tree's Go and Rust
// registries record, each run at the repository's top, where the module
// root and the workspace root are.
var (
	goUpdate   = Update{Dir: root.TopDir(), Command: "M_UPDATE_GOLDEN=1 go test ./..."}
	rustUpdate = Update{Dir: root.TopDir(), Command: "M_UPDATE_GOLDEN=1 cargo test --workspace"}
)

func newDeclaredTree() *declaredTree {
	sheet := Type{Dir: "sheet", Description: "A sheet.", Type: TypeName{"m.Sheet", "example.com/m.Sheet"},
		Perturbations: []Perturbation{{Name: "upper", Description: "Uppercases.", Gives: []string{}, Keeps: []string{"circular"}, Probe: true}}}
	owned := func(t Type) Type {
		t.Perturbations = slices.Clone(t.Perturbations)
		t.Perturbations[0].Owned = true
		return t
	}
	csv := Type{Dir: "csv", Description: "A CSV.", Type: TypeName{"m.CSV", "example.com/m.CSV"}, Perturbations: []Perturbation{}}
	stdout := []Output{{Pattern: "stdout.txt", Description: "What it prints.", Inputs: InputsAll}}
	parse := Converter{Name: "parse", Description: "Parses.", Input: TypeName{"m.Sheet", "example.com/m.Sheet"}, Product: TypeName{"m.Graph", "example.com/m.Graph"},
		Corpora: []string{"sheet"}, Paths: []Path{{Corpus: "sheet", Converters: []string{}}}, Outputs: stdout, ProductFiles: []Output{}}
	ownedParse := parse
	ownedParse.Owned = true
	importer := Converter{Name: "import", Description: "Imports a CSV.", Input: TypeName{"m.CSV", "example.com/m.CSV"}, Product: TypeName{"m.Sheet", "example.com/m.Sheet"}, File: true,
		Outputs: stdout, ProductFiles: []Output{{Pattern: "sheet/*", Description: "A cell.", Inputs: InputsFunc}}}
	fromSheet, fromCSV := importer, importer
	fromSheet.Corpora, fromSheet.Paths = []string{"sheet"}, []Path{{Corpus: "sheet", Converters: []string{}}}
	fromCSV.Corpora, fromCSV.Paths = []string{"csv"}, []Path{{Corpus: "csv", Converters: []string{}}}
	calc := Suite{Name: "calc", Description: "Runs calc.", Consumes: TypeName{"m.Sheet", "example.com/m.Sheet"}, Corpora: []string{"sheet"},
		Paths: []Path{{Corpus: "sheet", Converters: []string{}}}, Probe: new(false), Outputs: stdout}
	base := func() Registry {
		return Registry{CorpusRoot: root.TopDir(), TestFiles: []string{"x_test.go"}, Update: goUpdate, Checks: []Check{}}
	}
	tr := &declaredTree{dot: base(), a: base(), ab: base(), r: base(), z: base()}
	tr.r.Update = rustUpdate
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
	grid := Type{Dir: "grid", Description: "A grid.", Type: TypeName{"m::Grid", "m::Grid"},
		Perturbations: []Perturbation{{Name: "upper", Description: "Uppercases.", Gives: []string{}, Keeps: []string{}, Probe: true}}}
	tr.r.Types = []Type{owned(grid)}
	rustCalc := calc
	rustCalc.Consumes, rustCalc.Corpora, rustCalc.Paths = TypeName{"m::Grid", "m::Grid"}, []string{"grid"}, []Path{{Corpus: "grid", Converters: []string{}}}
	tr.r.Suites = []Suite{rustCalc}
	tr.z.Suites = []Suite{{Name: "tally", Description: "Tallies.", Consumes: rawGo, Corpora: []string{"loose"},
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
// perturbation its owner, by language and harness. A test is keyed by its
// name and the language of its registry, so a Go suite and a Rust suite of
// one name are two tests, and a perturbation's variant is keyed by language
// too, as perturbation/upper/rust. The Rust registry declares a corpus
// directory of its own, grid, whose type its calc consumes, so the name
// calc relates grid's type to sheet's, which Go's calc consumes: the two
// are one type node, and the raw input view of loose is another. A
// converter that packages only use takes its entry from its first user,
// and runs over every user's corpora, by every user's paths.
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
	if got, want := Updates(d.Regs), []Update{goUpdate, rustUpdate}; !slices.Equal(got, want) {
		t.Errorf("the registries record the updates %v, want %v", got, want)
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
		for _, lt := range c.Types {
			s += fmt.Sprintf(" %s %s", lt.Lang, lt.Type)
		}
		if c.Description != "" {
			s += fmt.Sprintf(" %q", c.Description)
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
		`csv ["go a-b"] go m.CSV (example.com/m.CSV) "A CSV."`,
		`grid ["rust r"] rust m::Grid (m::Grid) "A grid."; perturbation/upper/rust, "Uppercases.", owned by rust r`,
		`loose ["go z"]`,
		`sheet ["go ." "go a"] go m.Sheet (example.com/m.Sheet) "A sheet."; perturbation/upper/go, "Uppercases.", owned by go .`,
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

	var types []string
	for i := range d.Types {
		types = append(types, nodeOf(&d.Types[i]))
	}
	if want := []string{
		"go:example.com/m.CSV, go m.CSV (example.com/m.CSV)",
		"go:example.com/m.Graph, go m.Graph (example.com/m.Graph)",
		"go:example.com/m.Sheet, go m.Sheet (example.com/m.Sheet), rust m::Grid (m::Grid)",
		`raw:loose, raw of "loose", go raw (io/fs.FS)`,
	}; !slices.Equal(types, want) {
		t.Errorf("the type nodes are\n%s\nwant\n%s", strings.Join(types, "\n"), strings.Join(want, "\n"))
	}
	test := func(name, l string) *Test { return d.Test(archive.NewTestID(name, l)) }
	for _, tt := range []struct {
		what string
		got  *TypeNode
		want string
	}{
		{"calc/go's input", d.InputType(test("calc", lang.Go)), "go:example.com/m.Sheet"},
		{"calc/rust's input", d.InputType(test("calc", rust)), "go:example.com/m.Sheet"},
		{"import/go's input", d.InputType(test("import", lang.Go)), "go:example.com/m.CSV"},
		{"import/go's product", d.ProductType(test("import", lang.Go)), "go:example.com/m.Sheet"},
		{"parse/go's product", d.ProductType(test("parse", lang.Go)), "go:example.com/m.Graph"},
		{"tally/go's input", d.InputType(test("tally", lang.Go)), "raw:loose"},
		{"grid's type", d.CorpusType(d.Corpus("grid")), "go:example.com/m.Sheet"},
		{"csv's type", d.CorpusType(d.Corpus("csv")), "go:example.com/m.CSV"},
	} {
		if tt.got.ID != tt.want {
			t.Errorf("%s is the node %s, want %s", tt.what, tt.got.ID, tt.want)
		}
	}
	if n := d.CorpusType(d.Corpus("loose")); n != nil {
		t.Errorf("loose, the corpus of a suite over the raw input view, has the type node %s", n.ID)
	}
}

// nodeOf writes a type node as a test compares it: its ID, the directory
// of a raw input view, and its type in each language.
func nodeOf(n *TypeNode) string {
	s := n.ID
	if n.Raw {
		s += fmt.Sprintf(", raw of %q", n.Corpus)
	}
	for _, lt := range n.Types {
		s += fmt.Sprintf(", %s %s", lt.Lang, lt.Type)
	}
	return s
}

// TestDeclareRelates: names the project gives relate types of different
// languages as one type node, however each language spells its type, and
// nothing relates types by their names: types of two Go packages, spelled
// alike, are two nodes, each with its spelling. Each node gives its type
// in each language, as the language spells it, and its full path, and its
// ID is the full path of its type in the first of its languages.
func TestDeclareRelates(t *testing.T) {
	t.Parallel()
	converter := func(name string, in, out TypeName) Converter {
		return Converter{Name: name, Description: "Converts.", Input: in, Product: out, Owned: true,
			Corpora: []string{}, Paths: []Path{}, Outputs: []Output{}, ProductFiles: []Output{}}
	}
	goSheet, rustGrid := TypeName{"m.Sheet", "example.com/m.Sheet"}, TypeName{"m::Grid", "m::Grid"}
	for _, tt := range []struct {
		name string
		edit func(tr *declaredTree)
		test string // a test in both languages, whose product, or else input, is want
		want string
	}{
		{"a generic type in each language, through a converter's name", func(tr *declaredTree) {
			tr.dot.Converters = append(tr.dot.Converters, converter("pair", goSheet, TypeName{"m.Pair[int,string]", "example.com/m.Pair[int,string]"}))
			tr.r.Converters = append(tr.r.Converters, converter("pair", rustGrid, TypeName{"m::Pair<i64, String>", "m::Pair<i64, alloc::string::String>"}))
		}, "pair", "go:example.com/m.Pair[int,string], go m.Pair[int,string] (example.com/m.Pair[int,string]), rust m::Pair<i64, String> (m::Pair<i64, alloc::string::String>)"},
		{"Go's *Parsed and Rust's Box<Parsed>, through a converter's name", func(tr *declaredTree) {
			tr.dot.Converters = append(tr.dot.Converters, converter("resolve", goSheet, TypeName{"*m.Parsed", "*example.com/m.Parsed"}))
			tr.r.Converters = append(tr.r.Converters, converter("resolve", rustGrid, TypeName{"Box<m::Parsed>", "alloc::boxed::Box<m::Parsed>"}))
		}, "resolve", "go:*example.com/m.Parsed, go *m.Parsed (*example.com/m.Parsed), rust Box<m::Parsed> (alloc::boxed::Box<m::Parsed>)"},
		{"Go's string and Rust's String, through a suite's input", func(tr *declaredTree) {
			echo := Suite{Name: "echo", Description: "Echoes.", Consumes: TypeName{"string", "string"}, Corpora: []string{}, Paths: []Path{}, Probe: new(false), Outputs: []Output{}}
			tr.dot.Suites = append(tr.dot.Suites, echo)
			echo.Consumes = TypeName{"String", "alloc::string::String"}
			tr.r.Suites = append(tr.r.Suites, echo)
		}, "echo", "go:string, go string (string), rust String (alloc::string::String)"},
	} {
		t.Run(strings.ReplaceAll(tt.name, " ", "_"), func(t *testing.T) {
			tr := newDeclaredTree()
			tt.edit(tr)
			d, err := ReadDeclared(tr.fsys(), root.TopDir(), false)
			if err != nil {
				t.Fatal(err)
			}
			typeOf := func(l string) *TypeNode {
				c := d.Test(archive.NewTestID(tt.test, l))
				if c.Converter != nil {
					return d.ProductType(c)
				}
				return d.InputType(c)
			}
			if g, r := typeOf(lang.Go), typeOf(rust); g != r || nodeOf(g) != tt.want {
				t.Errorf("%s/go's type is the node %s, and %s/rust's %s, want both %s", tt.test, nodeOf(g), tt.test, nodeOf(r), tt.want)
			}
		})
	}

	// Two Go packages' types of one name, one of which the name parse
	// relates to Rust's m::Parsed.
	tr := newDeclaredTree()
	a, b := TypeName{"sheet.Parsed", "example.com/a/sheet.Parsed"}, TypeName{"sheet.Parsed", "example.com/b/sheet.Parsed"}
	tr.dot.Converters[0].Product, tr.a.Converters[0].Product = a, a
	tr.dot.Converters = append(tr.dot.Converters, converter("reparse", goSheet, b))
	parse := converter("parse", rustGrid, TypeName{"m::Parsed", "m::Parsed"})
	parse.Description, parse.Outputs = "Parses.", tr.dot.Converters[0].Outputs
	tr.r.Converters = append(tr.r.Converters, parse)
	d, err := ReadDeclared(tr.fsys(), root.TopDir(), false)
	if err != nil {
		t.Fatal(err)
	}
	for _, tt := range []struct{ test, want string }{
		{"parse", "go:example.com/a/sheet.Parsed, go sheet.Parsed (example.com/a/sheet.Parsed), rust m::Parsed (m::Parsed)"},
		{"reparse", "go:example.com/b/sheet.Parsed, go sheet.Parsed (example.com/b/sheet.Parsed)"},
	} {
		if got := nodeOf(d.ProductType(d.Test(archive.NewTestID(tt.test, lang.Go)))); got != tt.want {
			t.Errorf("%s/go's product is the node %s, want %s", tt.test, got, tt.want)
		}
	}
}

// TestDeclareRawInputs: the raw input view of a corpus directory is one
// type in every language, and so are the raw input views of other than one
// corpus, the node RawInput, whatever the names of the suites that run over
// them: each suite over raw input views consumes the node of the views it
// runs over. Go's tally runs over loose, and so does Rust's tally, which is
// the same test, while Rust's count runs over other corpora.
func TestDeclareRawInputs(t *testing.T) {
	t.Parallel()
	const goLoose = `raw:loose, raw of "loose", go raw (io/fs.FS)`
	for _, tt := range []struct {
		name    string   // Rust's suite's
		corpora []string // its corpora
		want    string   // the node it consumes
		goWant  string   // the node Go's tally consumes
	}{
		{"tally", []string{"loose"}, goLoose + `, rust raw (hypercase::archive::fs::View)`, goLoose + `, rust raw (hypercase::archive::fs::View)`},
		{"count", []string{"loose", "more"}, `raw, raw of "", rust raw (hypercase::archive::fs::View)`, goLoose},
		{"count", []string{"heap"}, `raw:heap, raw of "heap", rust raw (hypercase::archive::fs::View)`, goLoose},
	} {
		t.Run(tt.name+"_"+strings.Join(tt.corpora, "_"), func(t *testing.T) {
			tr := newDeclaredTree()
			tr.r.Suites = append(tr.r.Suites, rawSuite(tr, tt.name, tt.corpora...))
			d, err := ReadDeclared(tr.fsys(), root.TopDir(), false)
			if err != nil {
				t.Fatal(err)
			}
			if got := nodeOf(d.InputType(d.Test(archive.NewTestID("tally", lang.Go)))); got != tt.goWant {
				t.Errorf("tally/go consumes the node %s, want %s", got, tt.goWant)
			}
			if got := nodeOf(d.InputType(d.Test(archive.NewTestID(tt.name, rust)))); got != tt.want {
				t.Errorf("%s/rust consumes the node %s, want %s", tt.name, got, tt.want)
			}
		})
	}
}

// rawSuite is a Rust suite of a name over the raw input views of corpora,
// declared as z's tally, Go's, is.
func rawSuite(tr *declaredTree, name string, corpora ...string) Suite {
	s := Suite{Name: name, Description: tr.z.Suites[0].Description, Consumes: rawRust, Corpora: corpora, Paths: []Path{}, Probe: new(false), Outputs: tr.z.Suites[0].Outputs}
	for _, c := range corpora {
		s.Paths = append(s.Paths, Path{Corpus: c, Converters: []string{}})
	}
	return s
}

// TestDeclareOneHarness: a Go and a Rust package of one harness, ., are
// two packages. Where both list a flaw, a property or a corpus alike, here
// loose, of suites over the raw input view, the entry gives both, each by
// its language, in the registries' order. The raw input view of loose is
// one type node, with its type in each language.
func TestDeclareOneHarness(t *testing.T) {
	t.Parallel()
	tr := newDeclaredTree()
	tr.dot.Suites = append(tr.dot.Suites, Suite{Name: "count", Description: "Counts.", Consumes: rawGo, Corpora: []string{"loose"},
		Paths: []Path{{Corpus: "loose", Converters: []string{}}}, Probe: new(false), Outputs: []Output{}})
	tr.dotRust = &Registry{CorpusRoot: root.TopDir(), TestFiles: []string{"x_test.go"}, Update: rustUpdate, Checks: []Check{}, RootPackage: true,
		Flaws: tr.dot.Flaws, Properties: tr.dot.Properties,
		Suites: []Suite{{Name: "tally", Description: "Tallies.", Consumes: rawRust, Corpora: []string{"loose"},
			Paths: []Path{{Corpus: "loose", Converters: []string{}}}, Probe: new(false), Outputs: tr.z.Suites[0].Outputs}}}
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
	n := d.InputType(d.Test(archive.NewTestID("tally", rust)))
	if got, want := nodeOf(n), `raw:loose, raw of "loose", go raw (io/fs.FS), rust raw (hypercase::archive::fs::View)`; got != want || d.InputType(d.Test(archive.NewTestID("count", lang.Go))) != n {
		t.Errorf("tally/rust consumes the node %s, want %s, which count/go consumes too", got, want)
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
// each disagreement, in the order it checks them, and what ends it: the
// registries of one language whose updates run in one directory but record
// two commands, which are then its only disagreements; a test,
// by its name and language, that more than one package registers; a corpus
// directory with two types in one language, the raw input view in one
// language and a type in another, or a type with two descriptions; a
// perturbation, in one language, that no package of that language owns, or
// that two do; a flaw's, or a property's, two entries; a converter's entries
// that differ; a type of one language spelled two ways; a test that is a
// suite in one language and a converter in another; a suite of one name over
// the raw input views of different corpora in different languages; and names
// the project gives that relate two types of one language. Registries of two
// languages disagree on none of their tests, which are keyed by language. Each
// line of a flaw's, a property's or a corpus directory's entries names its
// packages' languages, and where the entries are of more than one language, as
// a Go and a Rust package of one harness give them, the fix declares the entry
// alike in each language. Each fix that says to run an update names the update
// of each registry the disagreement names, once: Go's and Rust's, of a
// disagreement between the two languages, and each of two Go modules'.
// Registries whose updates run in different directories, or are of different
// languages, disagree on nothing for it.
func TestDeclareDisagreements(t *testing.T) {
	const (
		stale     = "If they register one declaration already, a registry is stale. Each registry's update rewrites it: "
		goRun     = "run M_UPDATE_GOLDEN=1 go test ./... at the repository's top."
		bothRun   = "run M_UPDATE_GOLDEN=1 go test ./... at the repository's top and M_UPDATE_GOLDEN=1 cargo test --workspace at the repository's top."
		goStale   = stale + goRun
		bothStale = stale + bothRun
		// declaredAlike ends the disagreement of a test that two languages
		// declare otherwise.
		declaredAlike = "A test of one name is one test, which each language runs, so every language declares it alike: its description, and each of its outputs.\nDeclare the test alike in every language. If the code declares it alike already, a registry is stale. Each registry's update rewrites it: " + bothRun
		// rawAlike ends the disagreement of a suite that Rust's ./r runs
		// over the raw input views of other corpora than Go's ./z does.
		rawAlike = "A test of one name is one test, which each language runs, so it has one input. The input of a suite over raw input views is the corpora it reads, as a typed suite's is its type, so it runs over the same corpora in every language.\nMake the suites run over the same corpora in every language, or rename one of them. If the code does one of these already, a registry is stale. Each registry's update rewrites it: run M_UPDATE_GOLDEN=1 cargo test --workspace at the repository's top and M_UPDATE_GOLDEN=1 go test ./... at the repository's top."
	)
	for _, tt := range []struct {
		name string
		edit func(tr *declaredTree)
		want []string
	}{
		// a and z record updates of other modules, which differ from each
		// other's and from the rest, and the flaw's fix names each once.
		{"updates of other modules", func(tr *declaredTree) {
			tr.a.Update = Update{Dir: dirAt("a"), Command: "A_UPDATE=1 go test ./..."}
			tr.z.Update = Update{Dir: dirAt("z/y"), Command: "M_UPDATE_GOLDEN=1 go test ./..."}
			tr.z.Flaws = []Flaw{{Name: "circular", Description: "Another loop."}}
		}, []string{
			"the flaw circular has two different entries:\n  . and ./a in go: \"A loop.\"\n  ./z in go: \"Another loop.\"\nDeclare the flaw once, in a package the others import, and register that declaration. " + stale + "run M_UPDATE_GOLDEN=1 go test ./... at the repository's top, A_UPDATE=1 go test ./... in a and M_UPDATE_GOLDEN=1 go test ./... in z/y.",
		}},
		// a's update runs where .'s does, and a-b's where z's does, each
		// pair with two commands, and those are the only disagreements:
		// z's flaw goes unreported. r's Rust update runs where .'s Go one
		// does, with another command, as an update of each language does.
		{"two commands of one directory", func(tr *declaredTree) {
			tr.a.Update = Update{Dir: root.TopDir(), Command: "A_UPDATE=1 go test ./..."}
			tr.ab.Update = Update{Dir: dirAt("a"), Command: "B_UPDATE=1 go test ./..."}
			tr.z.Update = Update{Dir: dirAt("a"), Command: "Z_UPDATE=1 go test ./..."}
			tr.z.Flaws = []Flaw{{Name: "circular", Description: "Another loop."}}
		}, []string{
			"the go registries whose updates run at the repository's top record different commands: A_UPDATE=1 go test ./..., in testdata/hypercase/go/a/registry.json; M_UPDATE_GOLDEN=1 go test ./..., in testdata/hypercase/go/_top/registry.json.\nPackages whose updates run in one directory have one update, which rewrites each of their registries: give them one decl.Project, and run its update.",
			"the go registries whose updates run in a record different commands: B_UPDATE=1 go test ./..., in testdata/hypercase/go/a-b/registry.json; Z_UPDATE=1 go test ./..., in testdata/hypercase/go/z/registry.json.\nPackages whose updates run in one directory have one update, which rewrites each of their registries: give them one decl.Project, and run its update.",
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
			"the corpus directory sheet has two different corpus types:\n  . and ./a in go: m.Sheet (example.com/m.Sheet): \"A sheet.\"; the perturbation upper: \"Uppercases.\", gives [], keeps [circular], with a probe\n  ./a-b in go: m.CSV (example.com/m.CSV): \"A CSV.\"\nAn archive's directory gives its type.\nDeclare the type once, in a package the others import, and register that declaration. " + goStale,
		}},
		{"a corpus type and the raw input view", func(tr *declaredTree) {
			tr.z.Suites[0].Corpora, tr.z.Suites[0].Paths = []string{"csv"}, []Path{{Corpus: "csv", Converters: []string{}}}
		}, []string{
			"the corpus directory csv has two different corpus types:\n  ./a-b in go: m.CSV (example.com/m.CSV): \"A CSV.\"\n  ./z in go: the raw input view, raw, which a suite's Corpus names\nAn archive's directory gives its type.\nA suite that names the directory as its Corpus runs over its archives' raw input views, with no type. Make the suite consume the corpus type and remove its Corpus, or move one set of archives to another directory. If the code does one of these already, a registry is stale. Each registry's update rewrites it: " + goRun,
		}},
		// The directory sheet relates its Rust type to Go's m.Sheet, which
		// the name calc relates to Rust's m::Grid.
		{"a directory and a suite that relate two Rust types", func(tr *declaredTree) {
			sheet := tr.dot.Types[0]
			sheet.Type = TypeName{"m::Sheet", "m::Sheet"}
			tr.r.Types = append(tr.r.Types, sheet)
		}, []string{
			"names the project gives relate more than one type of one language: in rust, m::Grid (m::Grid) and m::Sheet (m::Sheet).\n  the corpus directory sheet: m.Sheet (example.com/m.Sheet) in go, m::Sheet (m::Sheet) in rust\n  the suite calc's input: m.Sheet (example.com/m.Sheet) in go, m::Grid (m::Grid) in rust\nA corpus directory relates its type in each language, a test's name its input in each language unless all of them are raw input views, and a converter's name its product too, and the types related to one type are one type, so they relate at most one type of each language.\nGive these directories and tests one type in each language, or rename one of them. If the code does one of these already, a registry is stale. Each registry's update rewrites it: " + bothRun,
		}},
		// The directory grid relates Go's m.Grid to Rust's m::Grid, which
		// the name calc relates to Go's m.Sheet.
		{"a directory and a suite that relate two Go types", func(tr *declaredTree) {
			tr.ab.Types = append(tr.ab.Types, Type{Dir: "grid", Description: "A grid.", Type: TypeName{"m.Grid", "example.com/m.Grid"}, Perturbations: []Perturbation{}})
		}, []string{
			"names the project gives relate more than one type of one language: in go, m.Grid (example.com/m.Grid) and m.Sheet (example.com/m.Sheet).\n  the corpus directory grid: m.Grid (example.com/m.Grid) in go, m::Grid (m::Grid) in rust\n  the suite calc's input: m.Sheet (example.com/m.Sheet) in go, m::Grid (m::Grid) in rust\n",
		}},
		// Relations chain: parse's product relates Go's m.Graph to Rust's
		// m::Grid, which calc relates to Go's m.Sheet, which parse's input
		// relates to Rust's m::Text.
		{"a chain through a converter's product", func(tr *declaredTree) {
			tr.r.Converters = []Converter{{Name: "parse", Description: "Parses.", Input: TypeName{"m::Text", "m::Text"}, Product: TypeName{"m::Grid", "m::Grid"}, Owned: true,
				Corpora: []string{}, Paths: []Path{}, Outputs: tr.dot.Converters[0].Outputs, ProductFiles: []Output{}}}
		}, []string{
			"names the project gives relate more than one type of one language: in go, m.Graph (example.com/m.Graph) and m.Sheet (example.com/m.Sheet); in rust, m::Grid (m::Grid) and m::Text (m::Text).\n  the suite calc's input: m.Sheet (example.com/m.Sheet) in go, m::Grid (m::Grid) in rust\n  the converter parse's input: m.Sheet (example.com/m.Sheet) in go, m::Text (m::Text) in rust\n  the converter parse's product: m.Graph (example.com/m.Graph) in go, m::Grid (m::Grid) in rust\n",
		}},
		// The raw input view of a directory is a type of every language:
		// the name tally relates the raw input view of loose, which Go's
		// tally consumes, to Rust's m::Grid.
		{"a suite over the raw input view in one language and a type in another", func(tr *declaredTree) {
			tally := tr.r.Suites[0]
			tally.Name, tally.Description = "tally", "Tallies."
			tr.r.Suites = append(tr.r.Suites, tally)
		}, []string{
			"names the project gives relate more than one type of one language: in go, the raw input view of testdata/loose/ and m.Sheet (example.com/m.Sheet); in rust, the raw input view of testdata/loose/ and m::Grid (m::Grid).\n  the suite calc's input: m.Sheet (example.com/m.Sheet) in go, m::Grid (m::Grid) in rust\n  the suite tally's input: the raw input view of testdata/loose/ in go, m::Grid (m::Grid) in rust\n",
		}},
		// Go's tally runs over the raw input view of two corpora, which the
		// name tally relates to Rust's m::Grid.
		{"a suite over the raw input view of two corpora in one language and a type in another", func(tr *declaredTree) {
			tr.z.Suites[0].Corpora = []string{"loose", "more"}
			tr.z.Suites[0].Paths = append(tr.z.Suites[0].Paths, Path{Corpus: "more", Converters: []string{}})
			tally := tr.r.Suites[0]
			tally.Name, tally.Description = "tally", "Tallies."
			tr.r.Suites = append(tr.r.Suites, tally)
		}, []string{
			"names the project gives relate more than one type of one language: in go, the raw input view of other than one corpus and m.Sheet (example.com/m.Sheet); in rust, the raw input view of other than one corpus and m::Grid (m::Grid).\n  the suite calc's input: m.Sheet (example.com/m.Sheet) in go, m::Grid (m::Grid) in rust\n  the suite tally's input: the raw input view of other than one corpus in go, m::Grid (m::Grid) in rust\n",
		}},
		{"a directory of the raw input view in one language and a type in another", func(tr *declaredTree) {
			tr.r.Types = append(tr.r.Types, Type{Dir: "loose", Description: "Loose.", Type: TypeName{"m::Loose", "m::Loose"}, Perturbations: []Perturbation{}})
		}, []string{
			"the corpus directory loose has two different corpus types:\n  ./r in rust: m::Loose (m::Loose): \"Loose.\"\n  ./z in go: the raw input view, raw, which a suite's Corpus names\nAn archive's directory gives its type.\nA suite that names the directory as its Corpus runs over its archives' raw input views, with no type.",
		}},
		{"a corpus type's descriptions in two languages", func(tr *declaredTree) {
			tr.r.Types = append(tr.r.Types, Type{Dir: "csv", Description: "A Rust CSV.", Type: TypeName{"m::CSV", "m::CSV"}, Perturbations: []Perturbation{}})
		}, []string{
			"the corpus type of testdata/csv/ has different descriptions in different languages:\n  ./a-b in go, as m.CSV (example.com/m.CSV): \"A CSV.\"\n  ./r in rust, as m::CSV (m::CSV): \"A Rust CSV.\"\nEvery language reads the same archives, so the type has one description.\nDescribe the type alike in every language. If the code describes it alike already, a registry is stale. Each registry's update rewrites it: " + bothRun,
		}},
		{"a type spelled two ways", func(tr *declaredTree) {
			sum := tr.z.Suites[0]
			sum.Name, sum.Consumes = "sum", TypeName{"n.Sheet", "example.com/m.Sheet"}
			tr.z.Suites = append(tr.z.Suites, sum)
		}, []string{
			"the go type example.com/m.Sheet has different spellings:\n  ., ./a and ./a-b in go: m.Sheet\n  ./z in go: n.Sheet\nA language spells each of its types one way.\nA registry is stale. Each registry's update rewrites it: " + goRun,
		}},
		{"a suite in Go and a converter in Rust", func(tr *declaredTree) {
			tr.r.Suites = nil
			tr.r.Converters = []Converter{{Name: "calc", Description: "Calculates.", Input: TypeName{"m::Grid", "m::Grid"}, Product: TypeName{"m::Sum", "m::Sum"}, Owned: true,
				Corpora: []string{"grid"}, Paths: []Path{{Corpus: "grid", Converters: []string{}}}, Outputs: []Output{}, ProductFiles: []Output{}}}
		}, []string{
			"the test calc is a suite in some languages and a converter in others:\n  . in go: a suite\n  ./r in rust: a converter\nA test of one name is one test, which each language runs, so it is a suite in every language or a converter in every one.\nMake the test a suite in every language, or a converter in every one, or rename it in some. If the code does one of these already, a registry is stale. Each registry's update rewrites it: " + bothRun,
		}},
		{"a suite's descriptions in two languages", func(tr *declaredTree) {
			tr.r.Suites[0].Description = "Runs Rust's calc."
		}, []string{
			"the test calc is declared otherwise in different languages, in description:\n  description:\n    . in go: \"Runs calc.\"\n    ./r in rust: \"Runs Rust's calc.\"\n" + declaredAlike,
		}},
		{"a suite's outputs in two languages", func(tr *declaredTree) {
			tr.r.Suites[0].Outputs = []Output{{Pattern: "stdout.txt", Description: "What Rust's calc prints.", Inputs: InputsAll}}
		}, []string{
			"the test calc is declared otherwise in different languages, in outputs:\n  outputs:\n    . in go: stdout.txt \"What it prints.\" (inputs: all)\n    ./r in rust: stdout.txt \"What Rust's calc prints.\" (inputs: all)\n" + declaredAlike,
		}},
		{"a suite's description and outputs in two languages", func(tr *declaredTree) {
			tr.r.Suites[0].Description = "Runs Rust's calc."
			tr.r.Suites[0].Outputs = []Output{}
		}, []string{
			"the test calc is declared otherwise in different languages, in description and outputs:\n  description:\n    . in go: \"Runs calc.\"\n    ./r in rust: \"Runs Rust's calc.\"\n  outputs:\n    . in go: stdout.txt \"What it prints.\" (inputs: all)\n    ./r in rust: none\n" + declaredAlike,
		}},
		{"a converter's description and outputs in two languages", func(tr *declaredTree) {
			tr.r.Converters = []Converter{{Name: "parse", Description: "Parses in Rust.", Input: TypeName{"m::Grid", "m::Grid"}, Product: TypeName{"m::Graph", "m::Graph"}, Owned: true,
				Corpora: []string{}, Paths: []Path{}, Outputs: []Output{}, ProductFiles: []Output{}}}
		}, []string{
			"the test parse is declared otherwise in different languages, in description and outputs:\n  description:\n    . in go: \"Parses.\"\n    ./r in rust: \"Parses in Rust.\"\n  outputs:\n    . in go: stdout.txt \"What it prints.\" (inputs: all)\n    ./r in rust: none\n" + declaredAlike,
		}},
		{"a file converter's product files in two languages", func(tr *declaredTree) {
			tr.r.Converters = []Converter{{Name: "import", Description: "Imports a CSV.", Input: TypeName{"m::CSV", "m::CSV"}, Product: TypeName{"m::Grid", "m::Grid"}, File: true, Owned: true,
				Corpora: []string{}, Paths: []Path{}, Outputs: tr.ab.Converters[0].Outputs, ProductFiles: []Output{}}}
		}, []string{
			"the test import is declared otherwise in different languages, in productFiles:\n  productFiles:\n    ./a and ./a-b in go: sheet/* \"A cell.\" (inputs: func)\n    ./r in rust: none\n" + declaredAlike,
		}},
		// Go's tally runs over the raw input view of loose, and Rust's over
		// those of loose and more, or of heap: a name relates no raw input
		// views, so each would be a test of its own.
		{"a suite over the raw input views of more corpora in another language", func(tr *declaredTree) {
			tr.r.Suites = append(tr.r.Suites, rawSuite(tr, "tally", "loose", "more"))
		}, []string{
			"the suite tally runs over the raw input views of different corpora in different languages:\n  ./r in rust: testdata/loose/ and testdata/more/\n  ./z in go: testdata/loose/\n" + rawAlike,
		}},
		{"a suite over the raw input views of other corpora in another language", func(tr *declaredTree) {
			tr.r.Suites = append(tr.r.Suites, rawSuite(tr, "tally", "heap"))
		}, []string{
			"the suite tally runs over the raw input views of different corpora in different languages:\n  ./r in rust: testdata/heap/\n  ./z in go: testdata/loose/\n" + rawAlike,
		}},
		// Go's tally runs over the raw input views of loose and more, and
		// Rust's over those of heap and loose. The type graph keys both by
		// one node, RawInput, but the corpora a suite over raw input views
		// reads are its input, so these are two inputs.
		{"a suite over the raw input views of as many other corpora in another language", func(tr *declaredTree) {
			tr.z.Suites[0].Corpora = []string{"loose", "more"}
			tr.z.Suites[0].Paths = append(tr.z.Suites[0].Paths, Path{Corpus: "more", Converters: []string{}})
			tr.r.Suites = append(tr.r.Suites, rawSuite(tr, "tally", "heap", "loose"))
		}, []string{
			"the suite tally runs over the raw input views of different corpora in different languages:\n  ./r in rust: testdata/heap/ and testdata/loose/\n  ./z in go: testdata/loose/ and testdata/more/\n" + rawAlike,
		}},
		{"a perturbation's gives in two languages", func(tr *declaredTree) {
			tr.r.Types = append(tr.r.Types, Type{Dir: "sheet", Description: "A sheet.", Type: TypeName{"m::Grid", "m::Grid"},
				Perturbations: []Perturbation{{Name: "upper", Description: "Uppercases.", Gives: []string{"circular"}, Keeps: []string{"circular"}, Probe: true, Owned: true}}})
		}, []string{
			"the perturbation upper, of testdata/sheet/, is declared otherwise in different languages, in gives:\n  gives:\n    . in go: none\n    ./r in rust: circular\nA perturbation of one name is one perturbation",
		}},
		{"a perturbation's description and flaws in two languages", func(tr *declaredTree) {
			tr.r.Types = append(tr.r.Types, Type{Dir: "sheet", Description: "A sheet.", Type: TypeName{"m::Grid", "m::Grid"},
				Perturbations: []Perturbation{{Name: "upper", Description: "Uppercases in Rust.", Gives: []string{}, Keeps: []string{}, Probe: true, Owned: true}}})
		}, []string{
			"the perturbation upper, of testdata/sheet/, is declared otherwise in different languages, in description and keeps:\n  description:\n    . in go: \"Uppercases.\"\n    ./r in rust: \"Uppercases in Rust.\"\n  keeps:\n    . in go: circular\n    ./r in rust: none\nA perturbation of one name is one perturbation, which each language runs, so every language declares it alike: its description, and the flaws it gives and keeps.\nDeclare the perturbation alike in every language. If the code declares it alike already, a registry is stale. Each registry's update rewrites it: " + bothRun,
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
			"the flaw circular has two different entries:\n  . and ./z in go: \"A loop.\"\n  ./a in go: \"Another loop.\"\nDeclare the flaw once, in a package the others import, and register that declaration. " + goStale,
		}},
		{"a property's entries", func(tr *declaredTree) {
			tr.r.Properties = []Property{{Name: "loops", Description: "It cycles."}}
		}, []string{
			"the property loops has two different entries:\n  . in go: \"It loops.\"\n  ./r in rust: \"It cycles.\"\nDeclare the property alike in each language: once in each language, in a package its other packages import, with the same description in every language, and register each declaration. " + bothStale,
		}},
		{"a flaw of a Go and a Rust package of one harness", func(tr *declaredTree) {
			tr.dotRust = &Registry{CorpusRoot: root.TopDir(), TestFiles: []string{"x_test.go"}, Update: rustUpdate, Checks: []Check{}, RootPackage: true,
				Flaws: []Flaw{{Name: "circular", Description: "Rust's loop."}}}
		}, []string{
			"the flaw circular has two different entries:\n  . and ./a in go: \"A loop.\"\n  . in rust: \"Rust's loop.\"\nDeclare the flaw alike in each language: once in each language, in a package its other packages import, with the same description in every language, and register each declaration. " + bothStale,
		}},
		{"a converter's entries", func(tr *declaredTree) {
			tr.a.Converters[0].Description = "Parses, as a says."
			tr.ab.Converters[0].File = false
			tr.ab.Converters[0].ProductFiles = []Output{}
		}, []string{
			"the registries that own or use the converter import/go differ in file and productFiles:\n  file:\n    ./a: true\n    ./a-b: false\n  productFiles:\n    ./a: sheet/* \"A cell.\" (inputs: func)\n    ./a-b: none\nEvery package that owns or uses a converter registers one declaration of it: a package that only uses a file converter tells by its own declaration whether an update writes the converter's case, and so the cases past it. Declare the converter once, in a package the others import, and register that declaration. " + goStale,
			"the registries that own or use the converter parse/go differ in description:\n  description:\n    .: \"Parses.\"\n    ./a: \"Parses, as a says.\"\nEvery package that owns or uses a converter registers one declaration of it: a package that only uses a converter runs its own declaration of it to stage the cases past it, and the converter's case, which the package that owns it writes, records what the owner's declaration does. Declare the converter once, in a package the others import, and register that declaration. " + goStale,
		}},
		{"each in turn", func(tr *declaredTree) {
			tr.a.Converters[0].Owned = true
			tr.ab.Types = append(tr.ab.Types, Type{Dir: "loose", Description: "Loose.", Type: TypeName{"m.Loose", "example.com/m.Loose"}, Perturbations: []Perturbation{}})
			tr.r.Types[0].Perturbations[0].Owned = false
			tr.z.Flaws = []Flaw{{Name: "circular", Description: "Loops."}}
			tr.z.Properties = []Property{{Name: "loops", Description: "Loops."}}
			tr.r.Converters = []Converter{{Name: "parse", Description: "Parses.", Input: TypeName{"m::Grid", "m::Grid"}, Product: TypeName{"m::Graph", "m::Graph"}, Owned: true, Corpora: []string{}, Paths: []Path{}, Outputs: []Output{}, ProductFiles: []Output{}}}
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
