package view

import (
	"encoding/base64"
	"encoding/json"
	"maps"
	"reflect"
	"slices"
	"strings"
	"testing"

	"github.com/sdboyer/hypercase/archive"
	"github.com/sdboyer/hypercase/internal/lang"
	"github.com/sdboyer/hypercase/internal/registry"
)

// address is the address an input's name writes out, as a row's ID gives
// it in a model the loader builds, for a model a test writes by hand.
func address(input string) archive.HypercaseID {
	id, err := archive.ParseHypercaseID(input)
	if err != nil {
		panic(err)
	}
	return id
}

// goID is the ID the loader gives a test of the Go registries' name, and
// goName the test's Name, the ID's String.
func goID(name string) archive.TestID { return archive.NewTestID(name, lang.Go) }

func goName(name string) string { return goID(name).String() }

// goNames are the Names of tests of the Go registries' names.
func goNames(names ...string) []string {
	out := []string{}
	for _, n := range names {
		out = append(out, goName(n))
	}
	return out
}

// goTest is a test a test writes by hand, by its name, as the loader builds
// it from the Go registries: by its Name and ID, and with its paths'
// morphisms by theirs.
func goTest(c Test) Test {
	c.Name, c.ID = goName(c.Name), goID(c.Name)
	for i := range c.Paths {
		c.Paths[i].Morphisms = goNames(c.Paths[i].Morphisms...)
	}
	return c
}

// goHypercase is a hypercase a test writes by hand, by its test's name, as the
// loader builds it for a test of the Go registries.
func goHypercase(c Hypercase) Hypercase {
	c.Test, c.TestID = goName(c.Test), goID(c.Test)
	return c
}

// The archives of the sheets model.
const (
	pricesA = "testdata/csv/prices.txtar"
	divideA = "testdata/sheet/divide.txtar"
	loopA   = "testdata/sheet/loop.txtar"
	emptyA  = "testdata/sheet/empty.txtar"
	wideA   = "testdata/grid/wide.txtar"
)

// sheets is a model of a small sheets project. Its morphisms go from CSV
// to Sheet (import), Sheet to Parsed (parse), Parsed to Graph (resolve),
// and Grid to Graph (gridparse); calc consumes Sheet, format Parsed,
// evaluate Graph, and count the raw input view of the grid corpus. The csv
// corpus runs import, calc and parse alone. The sheet corpus's type has
// three perturbations: looped, which gives circular and keeps nothing;
// renamed, which keeps circular; and spill, which keeps dangling. divide
// has a hand-written variant, broken, and looped's variant; renamed
// declined it, as its declined section says, and spill's variant is
// missing: neither it nor a declined section is there. loop has only its
// base, and looped declined it. empty's base is malformed, so the input
// stops at parse, and looped and renamed declined it for one reason. The
// grid corpus's wide has a gap on an evaluate hypercase that doesn't exist. One
// package, sheets, owns the perturbations.
func sheets() *Model {
	hypercase := func(test, state, detail string) Hypercase {
		outcome := state
		if detail != "" {
			outcome += " " + detail
		}
		return goHypercase(Hypercase{Test: test, Present: true, Outcome: outcome, State: state, Detail: detail, Files: []string{}, Product: []string{}})
	}
	fails := func(c Hypercase) Hypercase { c.Fails = true; return c }
	known := func(c Hypercase, gap string) Hypercase { c.KnownGap, c.Gap = true, Text{{Text: gap}}; return c }
	withFiles := func(c Hypercase, files ...string) Hypercase { c.Files = files; return c }
	path := func(corpus string, morphisms ...string) Path {
		return Path{Corpus: corpus, Morphisms: append([]string{}, morphisms...)}
	}
	return &Model{
		Format:   12,
		Packages: []Package{{Dir: "sheets", Format: 12}},
		Types: []Type{
			{ID: "CSV", Corpus: "csv"}, {ID: "Grid", Corpus: "grid"}, {ID: "Sheet", Corpus: "sheet"},
			{ID: "Graph"}, {ID: "Parsed"}, {ID: "raw:grid", Corpus: "grid", Raw: true},
		},
		Tests: []Test{
			goTest(Test{Name: "calc", Kind: Suite, Consumes: "Sheet", Corpora: []string{"csv", "sheet"}, Paths: []Path{path("csv", "import"), path("sheet")}}),
			goTest(Test{Name: "count", Kind: Suite, Consumes: "raw:grid", Corpora: []string{"grid"}, Paths: []Path{path("grid")}}),
			goTest(Test{Name: "evaluate", Kind: Suite, Consumes: "Graph", Corpora: []string{"grid", "sheet"}, Paths: []Path{path("grid", "gridparse"), path("sheet", "resolve", "parse")}}),
			goTest(Test{Name: "format", Kind: Suite, Consumes: "Parsed", Corpora: []string{"sheet"}, Paths: []Path{path("sheet", "parse")}}),
			goTest(Test{Name: "gridparse", Kind: Morphism, From: "Grid", To: "Graph", Corpora: []string{"grid"}, Paths: []Path{path("grid")}}),
			goTest(Test{Name: "import", Kind: Morphism, From: "CSV", To: "Sheet", Corpora: []string{"csv"}, Paths: []Path{path("csv")}}),
			goTest(Test{Name: "parse", Kind: Morphism, From: "Sheet", To: "Parsed", Corpora: []string{"csv", "sheet"}, Paths: []Path{path("csv", "import"), path("sheet")}}),
			goTest(Test{Name: "resolve", Kind: Morphism, From: "Parsed", To: "Graph", Corpora: []string{"sheet"}, Paths: []Path{path("sheet", "parse")}}),
		},
		Corpora: []Corpus{
			{
				Name: "csv", Type: "CSV", Perturbations: []Perturbation{},
				Tests: goNames("import", "parse", "calc"),
				Rows: []Row{
					{Input: "csv/prices", ID: address("csv/prices"), Archive: pricesA, Kind: Base, Flaws: []Stated{}, Hypercases: []Hypercase{
						hypercase("import", "passed", ""), hypercase("parse", "passed", ""), hypercase("calc", "passed", ""),
					}},
				},
			},
			{
				Name: "grid", Type: "Grid", Perturbations: []Perturbation{},
				Tests: goNames("gridparse", "count", "evaluate"),
				Rows: []Row{
					{Input: "grid/wide", ID: address("grid/wide"), Archive: wideA, Kind: Base, Flaws: []Stated{}, Hypercases: []Hypercase{
						hypercase("gridparse", "passed", ""), hypercase("count", "passed", ""),
						goHypercase(Hypercase{Test: "evaluate", Gap: Text{{Text: "evaluate should run on wide (#4)"}}, Codes: []string{}, Files: []string{}, Product: []string{}}),
					}},
				},
			},
			{
				Name: "sheet", Type: "Sheet",
				Perturbations: []Perturbation{
					{Name: "looped", Gives: []string{"circular"}, Keeps: []string{}, Owner: "sheets", Lang: lang.Go},
					{Name: "renamed", Gives: []string{}, Keeps: []string{"circular"}, Probe: true, Owner: "sheets", Lang: lang.Go},
					{Name: "spill", Gives: []string{}, Keeps: []string{"dangling"}, Owner: "sheets", Lang: lang.Go},
				},
				Tests: goNames("parse", "resolve", "calc", "format", "evaluate"),
				Rows: []Row{
					{Input: "sheet/divide", ID: address("sheet/divide"), Archive: divideA, Kind: Base, Flaws: []Stated{}, Hypercases: []Hypercase{
						hypercase("parse", "passed", ""), hypercase("resolve", "passed", ""), hypercase("calc", "passed", ""),
						hypercase("format", "skipped", "no formulas"), hypercase("evaluate", "passed", ""),
					}},
					{Input: "sheet/divide/variant/broken", ID: address("sheet/divide/variant/broken"), Archive: divideA, Prefix: "variant/broken/", Kind: HandVariant, Name: "broken", Flaws: []Stated{{Name: "malformed"}}, Hypercases: []Hypercase{
						hypercase("parse", "passed", ""), hypercase("resolve", "stopped", "parse"), hypercase("calc", "passed", ""),
						hypercase("format", "stopped", "parse"), hypercase("evaluate", "stopped", "parse"),
					}},
					{Input: "sheet/divide/perturbation/looped/go", ID: address("sheet/divide/perturbation/looped/go"), Archive: divideA, Prefix: "perturbation/looped/go/", Kind: PerturbationVariant, Name: "looped", Flaws: []Stated{{Name: "circular", How: "given"}}, Hypercases: []Hypercase{
						hypercase("parse", "passed", ""), known(hypercase("resolve", "passed", ""), "resolve misses the cycle (#9)"), hypercase("calc", "passed", ""),
						withFiles(hypercase("format", "passed", ""), "formulas.txt"), hypercase("evaluate", "passed", ""),
					}},
					{Input: "sheet/loop", ID: address("sheet/loop"), Archive: loopA, Kind: Base, Flaws: []Stated{{Name: "circular"}, {Name: "dangling"}}, Hypercases: []Hypercase{
						hypercase("parse", "passed", ""), hypercase("resolve", "passed", ""), fails(hypercase("calc", "failed", "")),
						fails(hypercase("format", "panicked", "")), hypercase("evaluate", "stopped", "resolve"),
					}},
					{Input: "sheet/empty", ID: address("sheet/empty"), Archive: emptyA, Kind: Base, Flaws: []Stated{{Name: "malformed"}}, Hypercases: []Hypercase{
						hypercase("parse", "passed", ""), hypercase("resolve", "stopped", "parse"), hypercase("calc", "passed", ""),
						hypercase("format", "stopped", "parse"), hypercase("evaluate", "stopped", "parse"),
					}},
				},
			},
		},
		Archives: []Archive{
			{Path: divideA, Sections: []Section{
				{Name: "in/sheet/A1", Data: "=B1/C1\n"},
				{Name: "in/sheet/B1", Data: "4\n"},
				{Name: "variant/broken/in/sheet/C1", Data: "=\n"},
				{Name: "perturbation/looped/go/in/sheet/A1", Data: "=A1\n"},
				{Name: "perturbation/looped/go/delete", Data: "sheet/B1\n"},
				{Name: "perturbation/looped/go/out/format/go/formulas.txt", Data: "A1 =A1\n"},
				{Name: "perturbation/renamed/go/declined", Data: "A1048576 is on the last row, so it can't move down\n"},
			}},
			{Path: loopA, Sections: []Section{
				{Name: "in/sheet/A1", Data: "=A1\n"},
				{Name: "perturbation/looped/go/declined", Data: "the base states dangling, which looped neither gives nor keeps\n"},
			}},
			{Path: emptyA, Sections: []Section{
				{Name: "perturbation/looped/go/declined", Data: "the sheet has no cells\n"},
				{Name: "perturbation/renamed/go/declined", Data: "the sheet has no cells\n"},
			}},
		},
	}
}

// input returns the matrix's input of an archive.
func input(t *testing.T, m *Matrix, archive string) Input {
	t.Helper()
	for _, g := range m.Rows {
		for _, in := range g.Inputs {
			if in.Archive == archive {
				return in
			}
		}
	}
	t.Fatalf("no input of %s", archive)
	return Input{}
}

// kase returns an input's Case under a test.
func kase(t *testing.T, m *Matrix, archive, test string) Case {
	t.Helper()
	in := input(t, m, archive)
	i := slices.Index(m.Tests, test)
	if i < 0 || len(in.Cases) != len(m.Tests) {
		t.Fatalf("%s has %d Cases, and the matrix %d tests, %s among them at %d", archive, len(in.Cases), len(m.Tests), test, i)
	}
	return in.Cases[i]
}

// TestNewMatrixOrder: rows grouped by corpus type and tests by the type
// each test consumes, both in morphism order, a staircase: depth first
// from each type no morphism reaches, by ID, so the chain CSV, Sheet,
// Parsed stays together, the grid corpus's raw input view comes just before
// its type, and Graph, which both chains reach, comes after both; in a test
// group, suites, then morphisms; each test with one variant, itself.
func TestNewMatrixOrder(t *testing.T) {
	m := NewMatrix(sheets())
	if want := []string{"CSV", "Sheet", "Parsed", "raw:grid", "Grid", "Graph"}; !reflect.DeepEqual(m.Order, want) {
		t.Errorf("morphism order %v, want %v", m.Order, want)
	}
	var groups [][]string
	for _, cg := range m.TestGroups {
		g := []string{cg.Type}
		for _, tt := range cg.Tests {
			g = append(g, tt.Name)
			if !reflect.DeepEqual(tt.Variants, []string{tt.Name}) {
				t.Errorf("%s's variants %v, want only itself", tt.Name, tt.Variants)
			}
			if want := []TestLang{{Lang: "go", Test: goName(tt.Name)}}; !reflect.DeepEqual(tt.Langs, want) {
				t.Errorf("%s's languages %v, want %v", tt.Name, tt.Langs, want)
			}
		}
		groups = append(groups, g)
	}
	want := [][]string{{"CSV", "import"}, {"Sheet", "calc", "parse"}, {"Parsed", "format", "resolve"}, {"raw:grid", "count"}, {"Grid", "gridparse"}, {"Graph", "evaluate"}}
	if !reflect.DeepEqual(groups, want) {
		t.Errorf("test groups %v, want %v", groups, want)
	}
	if want := []string{"import/go", "calc/go", "parse/go", "format/go", "resolve/go", "count/go", "gridparse/go", "evaluate/go"}; !reflect.DeepEqual(m.Tests, want) {
		t.Errorf("tests %v, want %v", m.Tests, want)
	}
	var rows []string
	for _, g := range m.Rows {
		rows = append(rows, g.Type)
		for _, in := range g.Inputs {
			rows = append(rows, in.Name)
		}
	}
	if want := []string{"CSV", "prices", "Sheet", "divide", "loop", "empty", "Grid", "wide"}; !reflect.DeepEqual(rows, want) {
		t.Errorf("row groups and inputs %v, want %v", rows, want)
	}
}

// TestNewMatrixOrderCycle: on a cycle of morphisms, which a run refuses
// but a registry can record, the types no walk from a root reaches come
// after the rest, and every type is in the order once.
func TestNewMatrixOrderCycle(t *testing.T) {
	m := &Model{
		Types: []Type{{ID: "A"}, {ID: "B"}, {ID: "R"}, {ID: "S"}},
		Tests: []Test{
			goTest(Test{Name: "ab", Kind: Morphism, From: "A", To: "B"}),
			goTest(Test{Name: "ba", Kind: Morphism, From: "B", To: "A"}),
			goTest(Test{Name: "rs", Kind: Morphism, From: "R", To: "S"}),
		},
	}
	if got, want := NewMatrix(m).Order, []string{"R", "S", "B", "A"}; !reflect.DeepEqual(got, want) {
		t.Errorf("morphism order %v, want %v", got, want)
	}
}

// TestNewMatrixReach: each row group's reach of each test group, the
// path axis of its Cases: whether its type reaches the group's, and
// the distinct paths the group's tests record from its corpora, none
// where no test runs over them.
func TestNewMatrixReach(t *testing.T) {
	m := NewMatrix(sheets())
	reaches := map[string][]Reach{}
	for _, g := range m.Rows {
		reaches[g.Type] = g.Reach
	}
	none := [][]string{}
	want := map[string][]Reach{
		"CSV": {{true, [][]string{{}}}, {true, [][]string{{"import"}}}, {true, none}, {false, none}, {false, none}, {true, none}},
		"Sheet": {{false, none}, {true, [][]string{{}}}, {true, [][]string{{"parse"}}}, {false, none}, {false, none},
			{true, [][]string{{"resolve", "parse"}}}},
		"Grid": {{false, none}, {false, none}, {false, none}, {true, [][]string{{}}}, {true, [][]string{{}}}, {true, [][]string{{"gridparse"}}}},
	}
	if !reflect.DeepEqual(reaches, want) {
		t.Errorf("reaches\n got %v\nwant %v", reaches, want)
	}
}

// inRust gives a model a Rust test of each name, as the loader builds it
// from the Rust registries: Go's test of the name, over the corpus sheet
// alone, its path from there through the Rust morphisms of the names Go's
// goes through, with a hypercase of each of the corpus's inputs, Go's hypercase of
// it, but those of the variants a Go perturbation makes, as a Rust test
// runs none.
func inRust(m *Model, names ...string) {
	rustID := func(id archive.TestID) archive.TestID { return archive.NewTestID(id.Name(), "rust") }
	byName := map[string]archive.TestID{}
	for _, c := range m.Tests {
		byName[c.Name] = c.ID
	}
	sheet := slices.IndexFunc(m.Corpora, func(c Corpus) bool { return c.Name == "sheet" })
	for _, name := range names {
		i := slices.IndexFunc(m.Tests, func(c Test) bool { return c.ID == goID(name) })
		c := m.Tests[i]
		c.ID = rustID(c.ID)
		c.Name, c.Corpora, c.Paths = c.ID.String(), []string{"sheet"}, []Path{}
		for _, p := range m.Tests[i].Paths {
			if p.Corpus != "sheet" {
				continue
			}
			morphisms := []string{}
			for _, l := range p.Morphisms {
				morphisms = append(morphisms, rustID(byName[l]).String())
			}
			c.Paths = append(c.Paths, Path{Corpus: "sheet", Morphisms: morphisms})
		}
		m.Tests = append(m.Tests, c)
		cp := &m.Corpora[sheet]
		cp.Tests = append(cp.Tests, c.Name)
		for ri := range cp.Rows {
			r := &cp.Rows[ri]
			if r.Kind == PerturbationVariant {
				continue
			}
			k := r.Hypercases[slices.IndexFunc(r.Hypercases, func(k Hypercase) bool { return k.TestID == goID(name) })]
			k.Test, k.TestID = c.Name, c.ID
			r.Hypercases = append(r.Hypercases, k)
		}
	}
}

// TestNewMatrixUnlisted: a test no registry lists, whose type the model
// doesn't know, is the language of the test of its name a registry lists
// in another language, in that test's group, as Rust's format, which only
// archives have, is Go's format's in Rust. One whose name no registry
// lists in any language is in the last group, whose type is "", as lint is.
func TestNewMatrixUnlisted(t *testing.T) {
	m := sheets()
	inRust(m, "format", "resolve")
	lint := archive.NewTestID("lint", "rust")
	rename := func(name *string, id *archive.TestID) {
		if *id == archive.NewTestID("resolve", "rust") {
			*name, *id = lint.String(), lint
		}
	}
	for i := range m.Tests {
		c := &m.Tests[i]
		if c.ID.Lang() != "rust" {
			continue
		}
		c.Kind, c.Consumes, c.From, c.To, c.Paths = "", "", "", "", nil
		rename(&c.Name, &c.ID)
	}
	for ci := range m.Corpora {
		cp := &m.Corpora[ci]
		for i, name := range cp.Tests {
			if name == "resolve/rust" {
				cp.Tests[i] = lint.String()
			}
		}
		for ri := range cp.Rows {
			for ki := range cp.Rows[ri].Hypercases {
				k := &cp.Rows[ri].Hypercases[ki]
				rename(&k.Test, &k.TestID)
			}
		}
	}
	mx := NewMatrix(m)
	var groups [][]string
	for _, g := range mx.TestGroups {
		group := []string{g.Type}
		for _, mt := range g.Tests {
			langs := []string{}
			for _, l := range mt.Langs {
				langs = append(langs, l.Lang+" "+l.Test)
			}
			group = append(group, mt.Name+": "+strings.Join(langs, ", "))
		}
		groups = append(groups, group)
	}
	want := [][]string{
		{"CSV", "import: go import/go"},
		{"Sheet", "calc: go calc/go", "parse: go parse/go"},
		{"Parsed", "format: go format/go, rust format/rust", "resolve: go resolve/go"},
		{"raw:grid", "count: go count/go"}, {"Grid", "gridparse: go gridparse/go"}, {"Graph", "evaluate: go evaluate/go"},
		{"", "lint: rust lint/rust"},
	}
	if !reflect.DeepEqual(groups, want) {
		t.Errorf("test groups\n got %q\nwant %q", groups, want)
	}
	if want := []string{"import/go", "calc/go", "parse/go", "format/go", "format/rust", "resolve/go", "count/go", "gridparse/go", "evaluate/go", "lint/rust"}; !slices.Equal(mx.Tests, want) {
		t.Errorf("tests %q, want %q", mx.Tests, want)
	}
}

// rawViews gives the sheets model m a test of count's name in each of
// languages, with a hypercase on each base and hand-written variant of the grid
// corpus, a suite over the raw input view of the grid corpus, as Go's count
// is: registries in which suites of one name run over the raw input views of
// different corpora are refused.
func rawViews(m *Model, languages ...string) {
	for _, l := range languages {
		id := archive.NewTestID("count", l)
		m.Tests = append(m.Tests, Test{Name: id.String(), ID: id, Kind: Suite, Consumes: registry.RawID("grid"), Corpora: []string{"grid"},
			Paths: []Path{{Corpus: "grid", Morphisms: []string{}}}})
		cp := &m.Corpora[slices.IndexFunc(m.Corpora, func(c Corpus) bool { return c.Name == "grid" })]
		cp.Tests = append(cp.Tests, id.String())
		for ri := range cp.Rows {
			if r := &cp.Rows[ri]; r.Kind != PerturbationVariant {
				r.Hypercases = append(r.Hypercases, Hypercase{Test: id.String(), TestID: id, Present: true, Outcome: "passed", State: "passed", Files: []string{}, Product: []string{}})
			}
		}
	}
}

// unlisted makes m's test of a name in a language one no registry lists, whose
// type the model doesn't know.
func unlisted(m *Model, name, l string) {
	i := slices.IndexFunc(m.Tests, func(c Test) bool { return c.ID == archive.NewTestID(name, l) })
	c := &m.Tests[i]
	c.Kind, c.Consumes, c.From, c.To, c.Paths = "", "", "", "", nil
}

// groupsOf is each test group of a matrix, its type, then each of its tests,
// with its test in each language.
func groupsOf(mx *Matrix) [][]string {
	var groups [][]string
	for _, g := range mx.TestGroups {
		group := []string{g.Type}
		for _, mt := range g.Tests {
			langs := []string{}
			for _, l := range mt.Langs {
				langs = append(langs, l.Lang+" "+l.Test)
			}
			group = append(group, mt.Name+": "+strings.Join(langs, ", "))
		}
		groups = append(groups, group)
	}
	return groups
}

// TestNewMatrixRawViews: a test's name relates no raw input views, and
// registries in which suites of one name run over the raw input views of
// different corpora are refused, as the view refuses them in
// TestRegistriesDisagreeRawViews, so every language's suite of one name over
// raw input views is over those of the same corpora, in one group: Go's,
// Rust's and zig's count over the raw input view of the grid corpus are one
// test of the matrix. A test no registry lists, which only archives have,
// stands as the listed tests of its name do, in their group, as zig's count
// does; and the tests of a name no registry lists in any language are one
// test of the matrix in the last group, as Go's and Rust's count are where
// only archives have them.
func TestNewMatrixRawViews(t *testing.T) {
	head := [][]string{
		{"CSV", "import: go import/go"},
		{"Sheet", "calc: go calc/go", "parse: go parse/go"},
		{"Parsed", "format: go format/go", "resolve: go resolve/go"},
	}
	tail := [][]string{{"Grid", "gridparse: go gridparse/go"}, {"Graph", "evaluate: go evaluate/go"}}
	for _, tt := range []struct {
		what     string
		unlisted []string // the languages of the tests of count no registry lists
		want     [][]string
	}{
		{"zig's count only archives have", []string{"zig"},
			slices.Concat(head, [][]string{{"raw:grid", "count: go count/go, rust count/rust, zig count/zig"}}, tail)},
		{"every count only archives have", []string{lang.Go, "rust", "zig"},
			slices.Concat(head, tail, [][]string{{"", "count: go count/go, rust count/rust, zig count/zig"}})},
	} {
		m := sheets()
		rawViews(m, "rust", "zig")
		for _, l := range tt.unlisted {
			unlisted(m, "count", l)
		}
		if got := groupsOf(NewMatrix(m)); !reflect.DeepEqual(got, tt.want) {
			t.Errorf("with %s, the test groups\n got %q\nwant %q", tt.what, got, tt.want)
		}
	}
}

// TestNewMatrixLanguages: a test group's tests of one name, one in each
// language, are one test of the matrix, which names its test in each, by
// language; the matrix's Tests are each language's, those of one test of
// the matrix next to each other, and each input has a hypercase of each.
// The paths of a test's languages through morphisms of the same names are
// one path, each morphism by its name, as Rust's format goes from sheet
// through parse/rust and Go's through parse/go.
func TestNewMatrixLanguages(t *testing.T) {
	m := sheets()
	inRust(m, "format", "parse")
	mx := NewMatrix(m)
	var groups [][]string
	for _, g := range mx.TestGroups {
		group := []string{g.Type}
		for _, mt := range g.Tests {
			langs := []string{}
			for _, l := range mt.Langs {
				langs = append(langs, l.Lang+" "+l.Test)
			}
			group = append(group, mt.Name+": "+strings.Join(langs, ", "))
		}
		groups = append(groups, group)
	}
	want := [][]string{
		{"CSV", "import: go import/go"},
		{"Sheet", "calc: go calc/go", "parse: go parse/go, rust parse/rust"},
		{"Parsed", "format: go format/go, rust format/rust", "resolve: go resolve/go"},
		{"raw:grid", "count: go count/go"}, {"Grid", "gridparse: go gridparse/go"}, {"Graph", "evaluate: go evaluate/go"},
	}
	if !reflect.DeepEqual(groups, want) {
		t.Errorf("test groups\n got %q\nwant %q", groups, want)
	}
	if want := []string{"import/go", "calc/go", "parse/go", "parse/rust", "format/go", "format/rust", "resolve/go", "count/go", "gridparse/go", "evaluate/go"}; !slices.Equal(mx.Tests, want) {
		t.Errorf("tests %q, want %q", mx.Tests, want)
	}
	if h := kase(t, mx, divideA, "format/rust"); h.Unreached != "" || h.NA != 1 || h.Members[1].Standing != StandStopped {
		t.Errorf("divide × format/rust: %+v, want reached, the base skipped and the hand-written variant stopped, as Go's", h)
	}
	for _, g := range mx.Rows {
		if g.Type != "Sheet" {
			continue
		}
		var paths [][][]string
		for _, r := range g.Reach {
			paths = append(paths, r.Paths)
		}
		none := [][]string{}
		if want := [][][]string{none, {{}}, {{"parse"}}, none, none, {{"resolve", "parse"}}}; !reflect.DeepEqual(paths, want) {
			t.Errorf("Sheet's paths to each test group %q, want %q", paths, want)
		}
	}
}

// TestNewMatrixOwnVariants: a test has no member on a variant another
// language's perturbation makes, or would make, as its language runs no
// hypercase of it: Rust's format has none on divide's looped, renamed and spill
// variants, Go's. So its hypercase's standing, key and axes are of its own
// members alone: divide's under Rust's format, whose base and broken
// variant stopped at parse, stopped there, and empty's, of one member,
// expands nothing. The to-do lists list no Rust test with no outcome on a
// Go variant, and where Go's looped makes a variant it declined at the
// base, Rust's tests changed nowhere.
func TestNewMatrixOwnVariants(t *testing.T) {
	m := sheets()
	m.Corpora[2].Rows[0].Hypercases[3] = goHypercase(Hypercase{Test: "format", Present: true, Outcome: "stopped parse", State: "stopped", Detail: "parse", Files: []string{}, Product: []string{}})
	inRust(m, "format", "parse")
	mx := NewMatrix(m)
	path := []Path{{Corpus: "sheet", Morphisms: []string{"parse/rust"}}}
	stopped := func(archive string) *Member {
		return &Member{Standing: StandStopped, Reason: "parse", Key: mergeKey(StandStopped, "parse", archive)}
	}
	for _, tt := range []struct {
		archive string
		want    Case
	}{
		{divideA, Case{Test: "format/rust", Expands: []string{AxisVariants}, Paths: path,
			Members:  []*Member{stopped(divideA), stopped(divideA), nil, nil, nil},
			Standing: StandStopped, Reason: "parse", Key: mergeKey(StandStopped, "parse", divideA)}},
		{emptyA, Case{Test: "format/rust", Expands: []string{}, Paths: path,
			Members:  []*Member{stopped(emptyA), nil, nil, nil},
			Standing: StandStopped, Reason: "parse", Key: mergeKey(StandStopped, "parse", emptyA)}},
	} {
		if got := kase(t, mx, tt.archive, "format/rust"); !reflect.DeepEqual(got, tt.want) {
			t.Errorf("%s × format/rust:\n got %+v\nwant %+v", tt.archive, got, tt.want)
		}
	}
	// The JSON writes no member as null, as Rust's does.
	data, err := json.Marshal(kase(t, mx, emptyA, "format/rust"))
	if err != nil {
		t.Fatal(err)
	}
	if want := `{"test":"format/rust","paths":[{"corpus":"sheet","morphisms":["parse/rust"]}],"members":[{"standing":"stopped","reason":"parse","key":"stopped\u0000parse\u0000testdata/sheet/empty.txtar"},null,null,null],"hypercases":0,"na":0,"mark":"","failed":0,"gaps":0,"standing":"stopped","reason":"parse","key":"stopped\u0000parse\u0000testdata/sheet/empty.txtar","expands":[]}`; string(data) != want {
		t.Errorf("empty × format/rust's JSON\n got %s\nwant %s", data, want)
	}
	m.Matrix = mx
	m.AddStages()
	for _, l := range todoOf(m).Lists {
		for _, g := range l.Groups {
			for _, c := range g.Hypercases {
				if l.Kind == TodoNoOutcome && strings.HasSuffix(c.Test, "/rust") {
					t.Errorf("the to-do lists list %s × %s with no outcome", c.Input, c.Test)
				}
			}
		}
	}
	base, head := sheets(), sheets()
	inRust(base, "format", "parse")
	inRust(head, "format", "parse")
	base.Corpora[2].Rows = slices.Delete(base.Corpora[2].Rows, 2, 3)
	base.Archives[0].Sections = append(base.Archives[0].Sections, Section{Name: "perturbation/looped/go/declined", Data: "A1 already refers to itself\n"})
	ch := Compare(base, head, ranked(KindAppeared, "sheet/divide/perturbation/looped/go", "parse", "resolve", "calc", "format", "evaluate"))
	var changed []string
	for _, h := range ch.Cases {
		changed = append(changed, h.Test)
	}
	slices.Sort(changed)
	if want := goNames("calc", "evaluate", "format", "parse", "resolve"); !slices.Equal(changed, want) {
		t.Errorf("where Go's looped makes divide's variant, the hypercases that changed are %q, want %q", changed, want)
	}
}

// TestNewMatrixRefuses: NewMatrix panics on a model the loader never
// builds, rather than show it otherwise: one with a hypercase of a Rust test on
// Go's looped's variant, whose sections and gap line the archive's grammar
// refuses (archive's TestVariantProblems and TestBaseGapsWithPerturbations),
// one whose test's path names a morphism that is no test of the model,
// which a registry's check refuses (registry's TestParse), and one whose
// tests of one name consume two types, as Go's count over the raw input view
// of grid and Rust's over those of grid and sheet, which the registries'
// check refuses (registry's TestDeclareDisagreements).
func TestNewMatrixRefuses(t *testing.T) {
	for _, tt := range []struct {
		what string
		edit func(m *Model)
		want string
	}{
		{"a Rust test's hypercase on Go's variant", func(m *Model) {
			inRust(m, "format", "parse")
			looped := &m.Corpora[2].Rows[2]
			looped.Hypercases = append(looped.Hypercases, Hypercase{Test: "format/rust", TestID: archive.NewTestID("format", "rust"), Present: true, Outcome: "passed", State: "passed"})
		}, "view: sheet/divide/perturbation/looped/go has a hypercase of format/rust, a test of another language"},
		{"a path through no test", func(m *Model) {
			m.Tests[slices.IndexFunc(m.Tests, func(c Test) bool { return c.ID == goID("format") })].Paths[0].Morphisms = []string{"reparse/go"}
		}, "view: format/go's path from sheet names reparse/go, which is no test of the model"},
		{"tests of one name of two types", func(m *Model) {
			rawViews(m, "rust")
			m.Types = append(m.Types, Type{ID: registry.RawInput})
			c := &m.Tests[slices.IndexFunc(m.Tests, func(c Test) bool { return c.ID == archive.NewTestID("count", "rust") })]
			c.Consumes, c.Corpora = registry.RawInput, []string{"grid", "sheet"}
			c.Paths = append(c.Paths, Path{Corpus: "sheet", Morphisms: []string{}})
		}, "view: count/go consumes raw:grid and count/rust raw, though a test of one name consumes one type"},
	} {
		func() {
			defer func() {
				if got := recover(); got != tt.want {
					t.Errorf("%s: NewMatrix panics with %v, want %q", tt.what, got, tt.want)
				}
			}()
			m := sheets()
			tt.edit(m)
			NewMatrix(m)
		}()
	}
}

// TestNewMatrixTwoPaths: the path axis's extent is what the tests record,
// not one by assumption: two corpora of one type whose paths to a test
// differ give the pair two paths.
func TestNewMatrixTwoPaths(t *testing.T) {
	model := sheets()
	model.Corpora = append(model.Corpora, Corpus{Name: "sheet2", Type: "Sheet", Perturbations: []Perturbation{}, Tests: goNames("format"), Rows: []Row{}})
	model.Tests = append(model.Tests, goTest(Test{Name: "reparse", Kind: Morphism, From: "Sheet", To: "Parsed", Corpora: []string{"sheet2"}, Paths: []Path{{Corpus: "sheet2", Morphisms: []string{}}}}))
	for i := range model.Tests {
		if c := &model.Tests[i]; c.ID == goID("format") {
			c.Paths = append(c.Paths, Path{Corpus: "sheet2", Morphisms: goNames("reparse")})
		}
	}
	m := NewMatrix(model)
	for _, g := range m.Rows {
		if g.Type != "Sheet" {
			continue
		}
		if want := []string{"sheet", "sheet2"}; !reflect.DeepEqual(g.Corpora, want) {
			t.Errorf("Sheet's corpora %v, want %v", g.Corpora, want)
		}
		if want := [][]string{{"parse"}, {"reparse"}}; !reflect.DeepEqual(g.Reach[2].Paths, want) {
			t.Errorf("Sheet's paths to Parsed %v, want %v", g.Reach[2].Paths, want)
		}
	}
}

// expandsOf returns the axes each input and each of its Cases
// expands, as "input" and "input × test", each test's, as "test", and the
// matrix's, as "".
func expandsOf(m *Matrix) map[string][]string {
	out := map[string][]string{"": m.Expands}
	for _, cg := range m.TestGroups {
		for _, tt := range cg.Tests {
			out[tt.Name] = tt.Expands
		}
	}
	for _, g := range m.Rows {
		for _, in := range g.Inputs {
			out[in.Name] = in.Expands
			for i, h := range in.Cases {
				out[in.Name+" × "+m.Tests[i]] = h.Expands
			}
		}
	}
	return out
}

// TestNewMatrixExpands: a Case expands only its axes with more than
// one member: the variants of an input that has more than its base, the
// paths where its row group's type has more than one to the test's test
// group, and the variants of a test that has more than itself. An input
// expands what one of its Cases does, a test its variants where one of its
// Cases does, and the matrix each axis one Case does; so
// an axis of one member everywhere expands nowhere.
func TestNewMatrixExpands(t *testing.T) {
	v, vp, none := []string{AxisVariants}, []string{AxisVariants, AxisPaths}, []string{}
	two := sheets()
	two.Corpora = append(two.Corpora, Corpus{Name: "sheet2", Type: "Sheet", Perturbations: []Perturbation{}, Tests: goNames("format"), Rows: []Row{}})
	two.Tests = append(two.Tests, goTest(Test{Name: "reparse", Kind: Morphism, From: "Sheet", To: "Parsed", Corpora: []string{"sheet2"}, Paths: []Path{{Corpus: "sheet2", Morphisms: []string{}}}}))
	for i := range two.Tests {
		if c := &two.Tests[i]; c.ID == goID("format") {
			c.Paths = append(c.Paths, Path{Corpus: "sheet2", Morphisms: goNames("reparse")})
		}
	}
	bases := sheets()
	bases.Corpora = bases.Corpora[:2] // csv and grid, whose inputs have only their bases
	mutant := NewMatrix(sheets())
	for gi := range mutant.TestGroups {
		for ti := range mutant.TestGroups[gi].Tests {
			if tt := &mutant.TestGroups[gi].Tests[ti]; tt.Name == "calc" {
				tt.Variants = append(tt.Variants, "calc-mutant")
			}
		}
	}
	mutant.expand()
	for _, tt := range []struct {
		name string
		m    *Matrix
		want map[string][]string // the axes of these, by expandsOf's names
	}{
		{"one path to each group", NewMatrix(sheets()), map[string][]string{
			"": v, "calc": none, "format": none,
			"prices": none, "prices × calc/go": none, "prices × import/go": none, "wide": none, "wide × count/go": none,
			"divide": v, "divide × calc/go": v, "divide × format/go": v, "divide × import/go": v,
			"loop": v, "loop × format/go": v,
		}},
		{"two paths from Sheet to Parsed", NewMatrix(two), map[string][]string{
			"": vp, "format": none,
			"prices": none, "prices × format/go": none, "prices × calc/go": none,
			"divide": vp, "divide × calc/go": v, "divide × format/go": vp, "divide × resolve/go": vp, "divide × evaluate/go": v,
		}},
		{"inputs of only their bases", NewMatrix(bases), map[string][]string{
			"": none, "prices": none, "prices × calc/go": none, "wide": none, "wide × evaluate/go": none,
		}},
		{"a test of two variants", mutant, map[string][]string{
			"": {AxisVariants, AxisTestVariants}, "calc": {AxisTestVariants}, "format": none,
			"prices": none, "prices × calc/go": {AxisTestVariants}, "prices × parse/go": none,
			"divide": v, "divide × calc/go": {AxisVariants, AxisTestVariants}, "divide × format/go": v,
		}},
	} {
		got := expandsOf(tt.m)
		for _, k := range slices.Sorted(maps.Keys(tt.want)) {
			if g, ok := got[k]; !ok || !reflect.DeepEqual(g, tt.want[k]) {
				t.Errorf("%s: %q expands %q, want %q", tt.name, k, g, tt.want[k])
			}
		}
	}
}

// TestNewMatrixNoPaths: where no test records paths, no reach of a test group whose tests run over
// the row group's corpora has paths, nor any Case; a reach of a group
// none of whose tests runs over them has none.
func TestNewMatrixNoPaths(t *testing.T) {
	model := sheets()
	for i := range model.Tests {
		model.Tests[i].Paths = nil
	}
	m := NewMatrix(model)
	over := map[[2]string]bool{} // a corpus type, a test group's type → a test of the group runs over a corpus of the type
	for _, c := range model.Tests {
		for _, corpus := range c.Corpora {
			for _, cp := range model.Corpora {
				if cp.Name == corpus {
					for _, cg := range m.TestGroups {
						if slices.ContainsFunc(cg.Tests, func(t MatrixTest) bool { return t.Name == c.ID.Name() }) {
							over[[2]string{cp.Type, cg.Type}] = true
						}
					}
				}
			}
		}
	}
	for _, g := range m.Rows {
		for ci, r := range g.Reach {
			if over[[2]string{g.Type, m.TestGroups[ci].Type}] {
				if r.Paths != nil {
					t.Errorf("%s reaches %s with paths %v without recorded paths, want nil", g.Type, m.TestGroups[ci].Type, r.Paths)
				}
			} else if r.Paths == nil || len(r.Paths) != 0 {
				t.Errorf("%s reaches %s with paths %#v, where no test runs over its corpora, want none", g.Type, m.TestGroups[ci].Type, r.Paths)
			}
		}
	}
	if h := kase(t, m, divideA, "evaluate/go"); h.Paths != nil {
		t.Errorf("divide × evaluate's paths %v without recorded paths, want nil", h.Paths)
	}
}

// TestNewMatrixReadsIDs: the view takes an input's corpus, archive and
// variant from the address the loader gives its row, as ID, and parses no
// name it is given. So a row whose name the address grammar refuses, by a
// model written by hand, still gives its input, its variant, its hypercase's
// address and its perturbation's missing variant, each by its ID.
func TestNewMatrixReadsIDs(t *testing.T) {
	const a = "testdata/Sheet/x.txtar"
	at := func(id archive.InputID) archive.HypercaseID {
		return archive.NewHypercaseID("Sheet", "x", id, archive.TestID{})
	}
	calc := goHypercase(Hypercase{Test: "calc", Present: true, Outcome: "passed", State: "passed", Codes: []string{}, Reads: []string{}, Files: []string{}, Product: []string{}})
	m := &Model{
		Types: []Type{{ID: "Sheet", Corpus: "Sheet"}},
		Tests: []Test{goTest(Test{Name: "calc", Kind: Suite, Consumes: "Sheet", Corpora: []string{"Sheet"}, Paths: []Path{{Corpus: "Sheet", Morphisms: []string{}}}})},
		Corpora: []Corpus{{
			Name: "Sheet", Type: "Sheet", Perturbations: []Perturbation{{Name: "looped", Gives: []string{}, Keeps: []string{}, Owner: "sheets", Lang: lang.Go}}, Tests: goNames("calc"),
			Rows: []Row{
				{Input: "Sheet/x", ID: at(archive.InputID{}), Archive: a, Kind: Base, Flaws: []Stated{}, Hypercases: []Hypercase{calc}},
				{Input: "Sheet/x/variant/v", ID: at(archive.VariantID("v")), Archive: a, Prefix: "variant/v/", Kind: HandVariant, Name: "v", Flaws: []Stated{}, Hypercases: []Hypercase{calc}},
			},
		}},
		Archives: []Archive{{Path: a, Sections: []Section{{Name: "in/sheet/A1", Data: "1\n"}, {Name: "variant/v/in/sheet/A1", Data: "2\n"}}}},
	}
	m.AddStages()
	in := input(t, NewMatrix(m), a)
	var got []string
	for _, v := range in.Variants {
		got = append(got, v.Input+" "+v.ID)
	}
	if want := []string{"Sheet/x ", "Sheet/x/variant/v variant/v", "Sheet/x/perturbation/looped/go perturbation/looped/go"}; in.Name != "x" || in.Address != "Sheet/x" || !slices.Equal(got, want) {
		t.Errorf("the input is %s, at %s, with the variants %q; want x, at Sheet/x, with %q", in.Name, in.Address, got, want)
	}
	if got := m.Corpora[0].Rows[1].Hypercases[0].Address; got != "Sheet/x/variant/v#calc/go" {
		t.Errorf("the variant's hypercase is at %q, want Sheet/x/variant/v#calc/go", got)
	}
}

// TestNewMatrixVariants: an input's variant axis is its base, its
// hand-written variants, then every perturbation of its type, by name,
// made, declined with the reason its declined section gives, or missing
// where the archive has neither, each with its perturbation's language;
// each variant's input view is the base's with its own in/ laid over it
// and its delete applied. The input's address is its base's.
func TestNewMatrixVariants(t *testing.T) {
	m := NewMatrix(sheets())
	divide := input(t, m, divideA)
	base := []InputFile{{Path: "sheet/A1", Section: "in/sheet/A1"}, {Path: "sheet/B1", Section: "in/sheet/B1"}}
	want := []Variant{
		{Input: "sheet/divide", id: address("sheet/divide"), Kind: Base, Files: base, Deleted: []string{}},
		{Input: "sheet/divide/variant/broken", id: address("sheet/divide/variant/broken"), ID: "variant/broken", Kind: HandVariant, Name: "broken", Files: append(slices.Clone(base), InputFile{Path: "sheet/C1", Section: "variant/broken/in/sheet/C1"}), Deleted: []string{}},
		{Input: "sheet/divide/perturbation/looped/go", id: address("sheet/divide/perturbation/looped/go"), ID: "perturbation/looped/go", Kind: PerturbationVariant, Name: "looped", Lang: lang.Go, Files: []InputFile{{Path: "sheet/A1", Section: "perturbation/looped/go/in/sheet/A1"}}, Deleted: []string{"sheet/B1"}},
		{Input: "sheet/divide/perturbation/renamed/go", id: address("sheet/divide/perturbation/renamed/go"), ID: "perturbation/renamed/go", Kind: PerturbationVariant, Name: "renamed", Lang: lang.Go, Declined: &Declined{Reason: "A1048576 is on the last row, so it can't move down"}, Files: []InputFile{}, Deleted: []string{}},
		{Input: "sheet/divide/perturbation/spill/go", id: address("sheet/divide/perturbation/spill/go"), ID: "perturbation/spill/go", Kind: PerturbationVariant, Name: "spill", Lang: lang.Go, Missing: true, Files: []InputFile{}, Deleted: []string{}},
	}
	if !reflect.DeepEqual(divide.Variants, want) {
		t.Errorf("divide's variants\n got %+v\nwant %+v", divide.Variants, want)
	}
	if divide.Name != "divide" || divide.Address != "sheet/divide" {
		t.Errorf("divide is named %q, at %q; want divide, at sheet/divide", divide.Name, divide.Address)
	}
	var loop []string
	for _, v := range input(t, m, loopA).Variants {
		reason := ""
		switch {
		case v.Declined != nil:
			reason = "declined: " + v.Declined.Reason
		case v.Missing:
			reason = "missing"
		}
		loop = append(loop, v.Input+" "+reason)
	}
	wantLoop := []string{"sheet/loop ", "sheet/loop/perturbation/looped/go declined: the base states dangling, which looped neither gives nor keeps",
		"sheet/loop/perturbation/renamed/go missing", "sheet/loop/perturbation/spill/go missing"}
	if !reflect.DeepEqual(loop, wantLoop) {
		t.Errorf("loop's variants %q, want %q", loop, wantLoop)
	}
}

// TestNewMatrixCases: each Case holds a member for each variant
// of its input: a hypercase, or why it is none, stopped at a morphism, skipped
// by the probe, declined, with no outcome, or unreached, by type or because
// the test doesn't run over the corpus; with the hypercases counted and marked,
// and the n/a counted apart; a variant with no outcome with the text of the
// gap that marks it; and each but a hypercase and an n/a, which a page opens,
// with a key of its standing and reason, so two perturbations that declined
// the base for one reason share one; a hypercase whose test failed or panicked
// marks its Case failed.
func TestNewMatrixCases(t *testing.T) {
	m := NewMatrix(sheets())
	const renamed = "A1048576 is on the last row, so it can't move down"
	declinedAt := func(archive string) []*Member {
		return []*Member{
			{Standing: StandDeclined, Reason: renamed, Key: mergeKey(StandDeclined, renamed, archive)},
			{Standing: StandMissing, Key: mergeKey(StandMissing, archive)},
		}
	}
	unreached := func(why, about string, n int) []*Member {
		var ms []*Member
		for range n {
			ms = append(ms, &Member{Standing: StandUnreached, Key: mergeKey(StandUnreached, why, about)})
		}
		return ms
	}
	vs := []string{AxisVariants} // the axes a sheet input's cases expand: its variants
	sheetPath := func(morphisms ...string) []Path {
		return []Path{{Corpus: "sheet", Morphisms: append([]string{}, morphisms...)}}
	}
	for _, tt := range []struct {
		archive, test string
		want          Case
	}{
		{divideA, "format/go", Case{Test: "format/go", Expands: vs, Paths: sheetPath("parse/go"),
			Members: append([]*Member{
				{Standing: StandNA, Reason: "no formulas", Opens: true},
				{Standing: StandStopped, Reason: "parse", Key: mergeKey(StandStopped, "parse", divideA)},
				{Standing: StandHypercase, Opens: true},
			}, declinedAt(divideA)...),
			Hypercases: 1, NA: 1, Mark: MarkPassed}},
		{divideA, "resolve/go", Case{Test: "resolve/go", Expands: vs, Paths: sheetPath("parse/go"), Hypercases: 2, Mark: MarkGap, Gaps: 1,
			Members: append([]*Member{{Standing: StandHypercase, Opens: true}, {Standing: StandStopped, Reason: "parse", Key: mergeKey(StandStopped, "parse", divideA)}, {Standing: StandHypercase, Opens: true}}, declinedAt(divideA)...)}},
		{divideA, "import/go", Case{Test: "import/go", Expands: vs, Unreached: ByType, Paths: []Path{}, Members: unreached(ByType, "Sheet", 5), Key: mergeKey(StandUnreached, ByType, "Sheet")}},
		{loopA, "calc/go", Case{Test: "calc/go", Expands: vs, Paths: sheetPath(),
			Members: []*Member{{Standing: StandHypercase, Opens: true},
				{Standing: StandDeclined, Reason: "the base states dangling, which looped neither gives nor keeps", Key: mergeKey(StandDeclined, "the base states dangling, which looped neither gives nor keeps", loopA)},
				{Standing: StandMissing, Key: mergeKey(StandMissing, loopA)},
				{Standing: StandMissing, Key: mergeKey(StandMissing, loopA)}},
			Hypercases: 1, Mark: MarkFailed, Failed: 1}},
		{loopA, "format/go", Case{Test: "format/go", Expands: vs, Paths: sheetPath("parse/go"),
			Members: []*Member{{Standing: StandHypercase, Opens: true},
				{Standing: StandDeclined, Reason: "the base states dangling, which looped neither gives nor keeps", Key: mergeKey(StandDeclined, "the base states dangling, which looped neither gives nor keeps", loopA)},
				{Standing: StandMissing, Key: mergeKey(StandMissing, loopA)},
				{Standing: StandMissing, Key: mergeKey(StandMissing, loopA)}},
			Hypercases: 1, Mark: MarkFailed, Failed: 1}},
		{emptyA, "evaluate/go", Case{Test: "evaluate/go", Expands: vs, Paths: sheetPath("resolve/go", "parse/go"),
			Members: []*Member{{Standing: StandStopped, Reason: "parse", Key: mergeKey(StandStopped, "parse", emptyA)},
				{Standing: StandDeclined, Reason: "the sheet has no cells", Key: mergeKey(StandDeclined, "the sheet has no cells", emptyA)},
				{Standing: StandDeclined, Reason: "the sheet has no cells", Key: mergeKey(StandDeclined, "the sheet has no cells", emptyA)},
				{Standing: StandMissing, Key: mergeKey(StandMissing, emptyA)}},
			Standing: StandStopped, Reason: "parse", Key: mergeKey(StandStopped, "parse", emptyA)}},
		{pricesA, "format/go", Case{Test: "format/go", Expands: []string{}, Unreached: NotRun, Paths: []Path{}, Members: unreached(NotRun, "csv", 1), Key: mergeKey(StandUnreached, NotRun, "csv")}},
		{pricesA, "count/go", Case{Test: "count/go", Expands: []string{}, Unreached: ByType, Paths: []Path{}, Members: unreached(ByType, "CSV", 1), Key: mergeKey(StandUnreached, ByType, "CSV")}},
		{wideA, "evaluate/go", Case{Test: "evaluate/go", Expands: []string{}, Paths: []Path{{Corpus: "grid", Morphisms: []string{"gridparse/go"}}},
			Members:  []*Member{{Standing: StandNoOutcome, Reason: "evaluate should run on wide (#4)", Key: mergeKey(StandNoOutcome, "evaluate should run on wide (#4)", wideA)}},
			Standing: StandNoOutcome, Reason: "evaluate should run on wide (#4)",
			Key: mergeKey(StandNoOutcome, "evaluate should run on wide (#4)", wideA)}},
	} {
		if got := kase(t, m, tt.archive, tt.test); !reflect.DeepEqual(got, tt.want) {
			t.Errorf("%s × %s:\n got %+v\nwant %+v", tt.archive, tt.test, got, tt.want)
		}
	}
}

// ranked returns the report's changes of an input's hypercases under tests, each
// of one rank and with no files.
func ranked(rank, c string, tests ...string) []HypercaseChange {
	var out []HypercaseChange
	for _, test := range tests {
		out = append(out, HypercaseChange{Input: c, Test: goName(test), Rank: rank, Files: []FileChange{}})
	}
	return out
}

// TestCompare: a variant that appears, a perturbation that no longer
// declines the base, a hypercase where the input now stops, whose known gap
// goes, an outcome, an expectation and an inputs file that change are each
// a member change of their Case, of the kinds the report ranks its hypercase
// on, and those it doesn't, and a Case with none isn't listed; a
// hand-written variant only the base has is gone, and an input and a test
// only the base has are named, with their types.
func TestCompare(t *testing.T) {
	base, head := sheets(), sheets()
	sheet := &head.Corpora[2]
	// A new hand-written variant of divide, in place of broken.
	sheet.Rows[1] = Row{Input: "sheet/divide/variant/wide", ID: address("sheet/divide/variant/wide"), Archive: divideA, Prefix: "variant/wide/", Kind: HandVariant, Name: "wide", Flaws: []Stated{}, Hypercases: []Hypercase{
		goHypercase(Hypercase{Test: "parse", Present: true, Outcome: "passed", State: "passed"}),
		goHypercase(Hypercase{Test: "resolve", Present: true, Outcome: "passed", State: "passed"}),
		goHypercase(Hypercase{Test: "calc", Present: true, Outcome: "passed", State: "passed"}),
		goHypercase(Hypercase{Test: "format", Present: true, Outcome: "passed", State: "passed"}),
		goHypercase(Hypercase{Test: "evaluate", Present: true, Outcome: "passed", State: "passed"}),
	}}
	looped := &sheet.Rows[2]
	looped.Hypercases[0] = goHypercase(Hypercase{Test: "parse", Present: true, Outcome: "passed; codes P1", State: "passed", Codes: []string{"P1"}}) // parse now errs on it
	looped.Hypercases[1] = goHypercase(Hypercase{Test: "resolve", Present: true, Outcome: "stopped parse", State: "stopped", Detail: "parse"})
	// empty goes, and so does the grid corpus, with its tests.
	sheet.Rows = sheet.Rows[:4]
	head.Corpora = []Corpus{head.Corpora[0], *sheet}
	head.Tests = slices.DeleteFunc(head.Tests, func(c Test) bool { return c.ID == goID("count") || c.ID == goID("gridparse") })
	// At the base, divide's looped variant doesn't exist: looped declined it.
	bsheet := &base.Corpora[2]
	bsheet.Rows = slices.Delete(bsheet.Rows, 2, 3)
	base.Archives[0].Sections = append(base.Archives[0].Sections, Section{Name: "perturbation/looped/go/declined", Data: "A1 already refers to itself\n"})
	// At the base, resolve ran on divide's base, with a known gap; at the
	// head, the input stops at parse.
	base.Corpora[2].Rows[0].Hypercases[1].Gap = Text{{Text: "resolve is slow on divide (#3)"}}
	sheet.Rows[0].Hypercases[1] = goHypercase(Hypercase{Test: "resolve", Present: true, Outcome: "stopped parse", State: "stopped", Detail: "parse"})
	all := []string{"parse", "resolve", "calc", "format", "evaluate"}
	changes := slices.Concat(
		ranked(KindOutcome, "sheet/divide", "resolve"),
		ranked(KindAppeared, "sheet/divide/variant/wide", all...),
		ranked(KindAppeared, "sheet/divide/perturbation/looped/go", all...),
		ranked(KindDisappeared, "sheet/divide/variant/broken", all...),
		ranked(KindDisappeared, "sheet/empty", all...),
		ranked(KindDisappeared, "grid/wide", "gridparse", "count"),
		ranked(KindRanges, "sheet/loop", "parse"),
	)

	ch := Compare(base, head, changes)
	if want := []GoneInput{
		{Corpus: "grid", Archive: wideA, Name: "wide", Address: "grid/wide", Type: "Grid", Variants: []GoneVariant{{Archive: wideA, Input: "grid/wide", Kind: Base}}},
		{Corpus: "sheet", Archive: emptyA, Name: "empty", Address: "sheet/empty", Type: "Sheet", Variants: []GoneVariant{{Archive: emptyA, Input: "sheet/empty", Kind: Base}, {Archive: emptyA, Input: "sheet/empty/perturbation/looped/go", ID: "perturbation/looped/go", Kind: PerturbationVariant, Name: "looped", Lang: lang.Go}, {Archive: emptyA, Input: "sheet/empty/perturbation/renamed/go", ID: "perturbation/renamed/go", Kind: PerturbationVariant, Name: "renamed", Lang: lang.Go}, {Archive: emptyA, Input: "sheet/empty/perturbation/spill/go", ID: "perturbation/spill/go", Kind: PerturbationVariant, Name: "spill", Lang: lang.Go}}},
	}; !reflect.DeepEqual(ch.Inputs, want) {
		t.Errorf("inputs only the base has\n got %+v\nwant %+v", ch.Inputs, want)
	}
	if want := []GoneTest{{Name: "count/go", Type: "raw:grid"}, {Name: "gridparse/go", Type: "Grid"}}; !reflect.DeepEqual(ch.Tests, want) {
		t.Errorf("tests only the base has %+v, want %+v", ch.Tests, want)
	}
	if want := []GoneVariant{{Archive: divideA, Input: "sheet/divide/variant/broken", ID: "variant/broken", Kind: HandVariant, Name: "broken"}}; !reflect.DeepEqual(ch.Gone, want) {
		t.Errorf("gone %+v, want %+v", ch.Gone, want)
	}
	if len(ch.Unplaced) != 0 {
		t.Errorf("unplaced %+v, want every hypercase's change in a member", ch.Unplaced)
	}
	got := map[[2]string][]MemberChange{}
	for _, h := range ch.Cases {
		got[[2]string{h.Archive, h.Test}] = h.Members
	}
	member := func(archive, test, variant string) *MemberChange {
		for _, m := range got[[2]string{archive, test}] {
			if m.Input == variant {
				return &m
			}
		}
		return nil
	}
	kinds := func(m *MemberChange, want ...string) bool { return m != nil && slices.Equal(m.Kinds, want) }
	if m := member(divideA, "evaluate/go", "sheet/divide/variant/wide"); m == nil || m.From != StandNone || m.To != StandHypercase || m.ToOutcome != "passed" || !kinds(m, KindAppeared) {
		t.Errorf("the new variant under evaluate: %+v, want none → hypercase, passed, appeared", m)
	}
	if m := member(divideA, "evaluate/go", "sheet/divide/variant/broken"); m == nil || m.From != StandStopped || m.To != StandNone || m.Kind != HandVariant || !kinds(m, KindDisappeared) {
		t.Errorf("the gone variant under evaluate: %+v, want stopped → none, disappeared", m)
	}
	if m := member(divideA, "resolve/go", "sheet/divide/perturbation/looped/go"); m == nil || m.From != StandDeclined || m.To != StandStopped || m.FromOutcome != "" || m.ToOutcome != "stopped parse" || !kinds(m, KindAppeared) || m.Kind != PerturbationVariant || m.Name != "looped" || m.Lang != lang.Go {
		t.Errorf("looped under resolve: %+v, want declined → stopped, appeared, Go's looped's variant", m)
	}
	if m := member(divideA, "resolve/go", "sheet/divide"); m == nil || m.From != StandHypercase || m.To != StandStopped || !m.Gap || plainText(m.FromGap) != "resolve is slow on divide (#3)" || plainText(m.ToGap) != "" ||
		!kinds(m, KindOutcome, KindGap) || m.Mark != MarkGap {
		t.Errorf("divide under resolve: %+v, want hypercase → stopped, outcome changed and its known gap gone, marked gap", m)
	}
	if m := member(emptyA, "parse/go", "sheet/empty"); m == nil || m.From != StandHypercase || m.To != StandNone || !kinds(m, KindDisappeared) {
		t.Errorf("empty under parse: %+v, want hypercase → none, disappeared", m)
	}
	if m := member(loopA, "parse/go", "sheet/loop"); m == nil || m.FromOutcome != m.ToOutcome || !kinds(m, KindRanges) {
		t.Errorf("loop under parse: %+v, want only its ranges changed", m)
	}
	if m := member(divideA, "parse/go", "sheet/divide/perturbation/looped/go"); m == nil || m.FromOutcome != "" || m.ToOutcome != "passed; codes P1" || !kinds(m, KindAppeared) {
		t.Errorf("looped under parse: %+v, want declined → passed with codes P1, appeared", m)
	}
	if _, ok := got[[2]string{loopA, "format/go"}]; ok {
		t.Errorf("loop × format is listed, though nothing in it changed: %+v", got[[2]string{loopA, "format/go"}])
	}
	if _, ok := got[[2]string{divideA, "import/go"}]; ok {
		t.Errorf("divide × import is listed, though sheet reaches import at neither revision")
	}

	// A hypercase whose outcome and files moved takes the report's rank and
	// files; one whose outcome text alone moved, which the report doesn't
	// rank, is no change.
	moved := sheets()
	moved.Corpora[2].Rows[2].Hypercases[0] = goHypercase(Hypercase{Test: "parse", Present: true, Outcome: "passed; codes P1", State: "passed", Codes: []string{"P1"}})
	moved.Corpora[2].Rows[0].Hypercases[0].Outcome = "passed again"
	files := []FileChange{{Path: "formulas.txt", Section: "perturbation/looped/go/out/format/go/formulas.txt", How: "changed", Diff: []Line{{Kind: LineDel, Text: "- A1 =A1"}, {Kind: LineAdd, Text: "+ A1 =A1 "}}, Added: 1, Removed: 1, Ranges: []Line{}}}
	ch = Compare(sheets(), moved, []HypercaseChange{
		{Input: "sheet/divide/perturbation/looped/go", Test: goName("format"), Rank: KindBytes, Files: files},
		{Input: "sheet/divide/perturbation/looped/go", Test: goName("parse"), Rank: KindOutcome, Files: []FileChange{}},
	})
	got = map[[2]string][]MemberChange{}
	for _, h := range ch.Cases {
		got[[2]string{h.Archive, h.Test}] = h.Members
	}
	if m := member(divideA, "format/go", "sheet/divide/perturbation/looped/go"); m == nil || !reflect.DeepEqual(m.Files, files) || !kinds(m, KindBytes) {
		t.Errorf("looped under format: %+v, want its formulas.txt changed, bytes changed", m)
	}
	if m := member(divideA, "parse/go", "sheet/divide/perturbation/looped/go"); m == nil || m.FromOutcome != "passed" || m.ToOutcome != "passed; codes P1" || m.From != StandHypercase || m.To != StandHypercase || !kinds(m, KindOutcome) {
		t.Errorf("looped under parse: %+v, want passed → passed with codes P1, outcome changed", m)
	}
	if m := member(divideA, "parse/go", "sheet/divide"); m != nil {
		t.Errorf("divide under parse: %+v, want no change where the report ranks none", m)
	}
	if same := Compare(base, base, nil); len(same.Cases)+len(same.Gone)+len(same.Inputs)+len(same.Tests)+len(same.NewInputs)+len(same.NewTests) != 0 {
		t.Errorf("a revision compared with itself changes %+v", same)
	}
}

// TestNewMatrixUntypedTest: a test whose type the model doesn't know, as
// for a test no registry lists that the sheet corpus's hypercases name, is
// unreached by a corpus that doesn't run it because it doesn't run there,
// not by type: no type is known to reach.
func TestNewMatrixUntypedTest(t *testing.T) {
	model := sheets()
	model.Tests = append(model.Tests, goTest(Test{Name: "orphan", Corpora: []string{"sheet"}}))
	model.Corpora[2].Tests = append(model.Corpora[2].Tests, goName("orphan"))
	m := NewMatrix(model)
	want := Case{Test: "orphan/go", Unreached: NotRun, Paths: []Path{}, Expands: []string{}, Members: []*Member{{Standing: StandUnreached, Key: mergeKey(StandUnreached, NotRun, "csv")}},
		Key: mergeKey(StandUnreached, NotRun, "csv")}
	if got := kase(t, m, pricesA, "orphan/go"); !reflect.DeepEqual(got, want) {
		t.Errorf("prices × orphan:\n got %+v\nwant %+v", got, want)
	}
}

// TestNewMatrixVariantView: a variant's input view is made as a run makes
// it: its in/ laid over the base's, then its delete section's lines
// removed, each as written, so a path it both writes and deletes is gone,
// and a line with a trailing space deletes nothing; Deleted are the base's
// paths the view lacks.
func TestNewMatrixVariantView(t *testing.T) {
	model := sheets()
	for i, s := range model.Archives[0].Sections {
		if s.Name == "perturbation/looped/go/delete" {
			model.Archives[0].Sections[i].Data = "sheet/B1 \nsheet/A1\n"
		}
	}
	looped := input(t, NewMatrix(model), divideA).Variants[2]
	if want := []InputFile{{Path: "sheet/B1", Section: "in/sheet/B1"}}; !reflect.DeepEqual(looped.Files, want) {
		t.Errorf("looped's input view %+v, want %+v", looped.Files, want)
	}
	if want := []string{"sheet/A1"}; !reflect.DeepEqual(looped.Deleted, want) {
		t.Errorf("looped deletes %q, want %q", looped.Deleted, want)
	}
	// A delete section that isn't UTF-8, held as base64, deletes the
	// lines that are.
	for i, s := range model.Archives[0].Sections {
		if s.Name == "perturbation/looped/go/delete" {
			model.Archives[0].Sections[i] = Section{Name: s.Name, Data: base64.StdEncoding.EncodeToString([]byte("sheet/B1\n\xff\n")), Base64: true}
		}
	}
	looped = input(t, NewMatrix(model), divideA).Variants[2]
	if want := []string{"sheet/B1"}; !reflect.DeepEqual(looped.Deleted, want) {
		t.Errorf("looped, with a delete section that isn't UTF-8, deletes %q, want %q", looped.Deleted, want)
	}
}

// TestCompareDeclinedReason: a perturbation that declines the base at both
// revisions, for a reason that changed, is a member change, with both
// reasons.
func TestCompareDeclinedReason(t *testing.T) {
	head := sheets()
	head.Archives[1].Sections[1].Data = "A1 already refers to itself\n"
	ch := Compare(sheets(), head, nil)
	var got []MemberChange
	for _, h := range ch.Cases {
		if h.Archive == loopA && h.Test == "calc/go" {
			got = h.Members
		}
	}
	if len(got) != 1 || got[0].Input != "sheet/loop/perturbation/looped/go" || got[0].From != StandDeclined || got[0].To != StandDeclined ||
		got[0].FromDeclined != "the base states dangling, which looped neither gives nor keeps" || got[0].ToDeclined != "A1 already refers to itself" {
		t.Errorf("loop × calc's changes %+v, want looped's declined reason changed", got)
	}
}

// TestNewMatrixRawInputSuite: a suite over the raw input view of more than
// one corpus, whose type is the raw input view itself, is reached by type
// from every corpus, since each has a raw input view; a corpus it doesn't
// run over doesn't reach it because it doesn't run there.
func TestNewMatrixRawInputSuite(t *testing.T) {
	model := sheets()
	model.Types = append(model.Types, Type{ID: registry.RawInput})
	model.Tests = append(model.Tests, goTest(Test{Name: "lint", Kind: Suite, Consumes: registry.RawInput, Corpora: []string{"csv", "sheet"}, Paths: []Path{{Corpus: "csv", Morphisms: []string{}}, {Corpus: "sheet", Morphisms: []string{}}}}))
	model.Corpora[0].Tests = append(model.Corpora[0].Tests, goName("lint"))
	model.Corpora[2].Tests = append(model.Corpora[2].Tests, goName("lint"))
	m := NewMatrix(model)
	ci := slices.IndexFunc(m.TestGroups, func(cg TestGroup) bool { return cg.Type == registry.RawInput })
	if ci < 0 {
		t.Fatalf("no test group of %s in %+v", registry.RawInput, m.TestGroups)
	}
	for _, g := range m.Rows {
		if !g.Reach[ci].ByType {
			t.Errorf("%s doesn't reach %s by type", g.Type, registry.RawInput)
		}
	}
	want := Case{Test: "lint/go", Unreached: NotRun, Paths: []Path{}, Expands: []string{}, Members: []*Member{{Standing: StandUnreached, Key: mergeKey(StandUnreached, NotRun, "grid")}},
		Key: mergeKey(StandUnreached, NotRun, "grid")}
	if got := kase(t, m, wideA, "lint/go"); !reflect.DeepEqual(got, want) {
		t.Errorf("wide × lint:\n got %+v\nwant %+v", got, want)
	}
	for _, a := range []string{pricesA, divideA} {
		if h := kase(t, m, a, "lint/go"); h.Unreached != "" {
			t.Errorf("%s × lint: unreached %q, want reached", a, h.Unreached)
		}
	}
}

// TestCompareGoneDeclined: a perturbation that declined the base at the
// base revision, and that the head's type no longer has, is gone, with its
// language, so the page has a row for its change.
func TestCompareGoneDeclined(t *testing.T) {
	head := sheets()
	sheet := &head.Corpora[2]
	sheet.Perturbations = slices.DeleteFunc(sheet.Perturbations, func(tr Perturbation) bool { return tr.Name == "renamed" })
	head.Archives[0].Sections = slices.DeleteFunc(head.Archives[0].Sections, func(s Section) bool { return s.Name == "perturbation/renamed/go/declined" })
	ch := Compare(sheets(), head, nil)
	var gone []GoneVariant
	for _, g := range ch.Gone {
		if g.Archive == divideA {
			gone = append(gone, g)
		}
	}
	if want := []GoneVariant{{Archive: divideA, Input: "sheet/divide/perturbation/renamed/go", ID: "perturbation/renamed/go", Kind: PerturbationVariant, Name: "renamed", Lang: lang.Go}}; !reflect.DeepEqual(gone, want) {
		t.Errorf("divide's gone variants %+v, want %+v", gone, want)
	}
}

// TestCompareDeclineAddedRemoved: a perturbation added where it declines
// an input, or removed where it declined one, changed its standing in each Case
// of the input, which no hypercase records; one removed is among its
// input's variants with a change.
func TestCompareDeclineAddedRemoved(t *testing.T) {
	without := sheets()
	sheet := &without.Corpora[2]
	sheet.Perturbations = slices.DeleteFunc(sheet.Perturbations, func(tr Perturbation) bool { return tr.Name == "renamed" })
	for i := range without.Archives {
		without.Archives[i].Sections = slices.DeleteFunc(without.Archives[i].Sections, func(s Section) bool { return s.Name == "perturbation/renamed/go/declined" })
	}
	const renamed = "sheet/divide/perturbation/renamed/go"
	for _, tc := range []struct {
		base, head *Model
		from, to   string
	}{
		{without, sheets(), StandNone, StandDeclined},
		{sheets(), without, StandDeclined, StandNone},
	} {
		ch := Compare(tc.base, tc.head, nil)
		for _, test := range []string{"parse/go", "calc/go", "evaluate/go"} {
			if m := memberOf(ch, divideA, test, renamed); m == nil || m.From != tc.from || m.To != tc.to || !slices.Equal(m.Kinds, []string{KindStanding}) {
				t.Errorf("%s → %s: renamed under %s %+v, want %s", tc.from, tc.to, test, m, KindStanding)
			}
		}
		if tc.to != StandNone {
			continue
		}
		for _, g := range ch.Rows {
			for _, in := range g.Inputs {
				if in.Archive == divideA && !slices.Contains(in.Variants, renamed) {
					t.Errorf("divide's variants with a change %v, want its gone renamed among them", in.Variants)
				}
			}
		}
	}
}

// TestCompareGoneUnchanged: a variant only the base has, with no change under
// any test, a perturbation that declined its input under tests the head's
// corpus doesn't reach, counts among its input's variants with no change.
func TestCompareGoneUnchanged(t *testing.T) {
	head := sheets()
	sheet := &head.Corpora[2]
	sheet.Tests = []string{} // sheet reaches no test at the head
	sheet.Perturbations = slices.DeleteFunc(sheet.Perturbations, func(tr Perturbation) bool { return tr.Name == "renamed" })
	head.Archives[0].Sections = slices.DeleteFunc(head.Archives[0].Sections, func(s Section) bool { return s.Name == "perturbation/renamed/go/declined" })
	ch := Compare(sheets(), head, nil)
	renamed := GoneVariant{Archive: divideA, Input: "sheet/divide/perturbation/renamed/go", ID: "perturbation/renamed/go", Kind: PerturbationVariant, Name: "renamed", Lang: lang.Go}
	if !slices.Contains(ch.Gone, renamed) {
		t.Fatalf("gone %+v, want divide's renamed", ch.Gone)
	}
	for _, g := range ch.Rows {
		for _, in := range g.Inputs {
			// spill, missing at both, and renamed, gone, changed nowhere.
			if in.Archive == divideA && (slices.Contains(in.Variants, renamed.Input) || in.Unchanged != 2) {
				t.Errorf("divide's variants with a change %v and %d with none, want renamed and spill among the second", in.Variants, in.Unchanged)
			}
		}
	}
}

// TestCompareGoneNoVariant: a perturbation that made no variant at the
// base, missing there or of no recorded decline, and that the head's type
// no longer has, is gone too.
func TestCompareGoneNoVariant(t *testing.T) {
	for _, owner := range []string{"sheets", ""} {
		base := sheets()
		base.Corpora[2].Perturbations[2].Owner = owner
		head := sheets()
		head.Corpora[2].Perturbations = slices.DeleteFunc(head.Corpora[2].Perturbations, func(tr Perturbation) bool { return tr.Name == "spill" })
		ch := Compare(base, head, nil)
		if !slices.Contains(ch.Gone, GoneVariant{Archive: divideA, Input: "sheet/divide/perturbation/spill/go", ID: "perturbation/spill/go", Kind: PerturbationVariant, Name: "spill", Lang: lang.Go}) {
			t.Errorf("spill owned by %q at the base: gone %+v, want divide's spill, which made no variant there", owner, ch.Gone)
		}
	}
}

// TestNewMatrixVariantRows: each variant of the matrix's inputs is made,
// as a perturbation that declined the base, whose variant is missing or
// that has no recorded decline isn't, exactly where the model has a row of
// it, and each row of the model is a variant of the matrix. A page reads a
// variant's hypercases and its input view from its row, and opens a variant it
// finds made by that alone. Here the sheets model has a base, a
// hand-written variant, a perturbation's variant, one that declined the
// base and one whose variant is missing; then one with no recorded
// decline; then a made one beside a declined section.
func TestNewMatrixVariantRows(t *testing.T) {
	t.Parallel()
	unowned := sheets()
	unowned.Corpora[2].Perturbations[2].Owner = ""
	beside := sheets()
	beside.Archives[0].Sections = append(beside.Archives[0].Sections, Section{Name: "perturbation/looped/go/declined", Data: "the sheet divides\n"})
	for _, tt := range []struct {
		name  string
		model *Model
		kinds []string
	}{
		{"sheets", sheets(), []string{"base", "declined", "hand", "made", "missing"}},
		{"spill owned by no package", unowned, []string{"base", "declined", "hand", "made", "missing", "unrecorded"}},
		{"looped beside a declined section", beside, []string{"base", "declined", "hand", "made", "missing"}},
	} {
		rows := rowsByInput(tt.model)
		seen := map[string]bool{}
		kinds := map[string]bool{}
		for _, g := range NewMatrix(tt.model).Rows {
			for _, in := range g.Inputs {
				for _, v := range in.Variants {
					made := v.Declined == nil && !v.Missing && !v.Unrecorded
					_, row := rows[v.Input]
					if made != row {
						t.Errorf("%s: %s is made %v, and has a row %v", tt.name, v.Input, made, row)
					}
					seen[v.Input] = true
					switch {
					case v.Declined != nil:
						kinds["declined"] = true
					case v.Missing:
						kinds["missing"] = true
					case v.Unrecorded:
						kinds["unrecorded"] = true
					case v.Kind == PerturbationVariant:
						kinds["made"] = true
					case v.Kind == HandVariant:
						kinds["hand"] = true
					default:
						kinds["base"] = true
					}
				}
			}
		}
		for input := range rows {
			if !seen[input] {
				t.Errorf("%s: the model has a row of %s, and the matrix no variant of it", tt.name, input)
			}
		}
		if got := slices.Sorted(maps.Keys(kinds)); !slices.Equal(got, tt.kinds) {
			t.Errorf("%s: the matrix has variants %q, and the test needs %q", tt.name, got, tt.kinds)
		}
	}
}

// TestNewMatrixNoOwner: a perturbation with no variant that no package
// owns has no recorded decline, since only its owner's update writes one.
func TestNewMatrixNoOwner(t *testing.T) {
	model := sheets()
	model.Corpora[2].Perturbations[2].Owner = ""
	if spill := input(t, NewMatrix(model), divideA).Variants[4]; spill.Missing || !spill.Unrecorded {
		t.Errorf("spill, owned by no package: %+v, want no recorded decline", spill)
	}
}

// TestNewMatrixDeclinedNotUTF8: a declined reason that isn't UTF-8, which
// the model holds as base64, is its text, each run of bytes that isn't
// UTF-8 shown as one U+FFFD.
func TestNewMatrixDeclinedNotUTF8(t *testing.T) {
	model := sheets()
	for i, s := range model.Archives[0].Sections {
		if s.Name == "perturbation/renamed/go/declined" {
			model.Archives[0].Sections[i] = Section{Name: s.Name, Data: "bWFnaWMgiVBORwo=", Base64: true} // "magic \x89PNG\n"
		}
	}
	if got := input(t, NewMatrix(model), divideA).Variants[3].Declined; got == nil || got.Reason != "magic �PNG" {
		t.Errorf("renamed's decline %+v, want the reason magic �PNG", got)
	}
}

// TestNewMatrixOrderRaw: a corpus's raw input view comes just before its
// corpus type, even where a type no morphism reaches sorts after the view
// and reaches the corpus type through morphisms.
func TestNewMatrixOrderRaw(t *testing.T) {
	m := &Model{
		Types: []Type{{ID: "x.CSV", Corpus: "csv"}, {ID: "x.Sheet", Corpus: "sheet"}, {ID: "raw:sheet", Corpus: "sheet", Raw: true}},
		Tests: []Test{
			goTest(Test{Name: "import", Kind: Morphism, From: "x.CSV", To: "x.Sheet"}),
			goTest(Test{Name: "lint", Kind: Suite, Consumes: "raw:sheet"}),
		},
		Corpora: []Corpus{{Name: "csv", Type: "x.CSV"}, {Name: "sheet", Type: "x.Sheet"}},
	}
	if got, want := NewMatrix(m).Order, []string{"x.CSV", "raw:sheet", "x.Sheet"}; !reflect.DeepEqual(got, want) {
		t.Errorf("morphism order %v, want %v", got, want)
	}
	// The view leaves its corpus type a root, which sorts by its own ID
	// among the roots, before raw: and after it.
	m = &Model{
		Types:   []Type{{ID: "example.com/a.A", Corpus: "a"}, {ID: "m.M", Corpus: "m"}, {ID: "zz.Z", Corpus: "z"}, {ID: "raw:a", Corpus: "a", Raw: true}},
		Tests:   []Test{goTest(Test{Name: "lint", Kind: Suite, Consumes: "raw:a"})},
		Corpora: []Corpus{{Name: "a", Type: "example.com/a.A"}, {Name: "m", Type: "m.M"}, {Name: "z", Type: "zz.Z"}},
	}
	if got, want := NewMatrix(m).Order, []string{"raw:a", "example.com/a.A", "m.M", "zz.Z"}; !reflect.DeepEqual(got, want) {
		t.Errorf("morphism order %v, want %v", got, want)
	}
}

// TestNewMatrixEmpty: a model with no types has an empty morphism order, a
// list in its JSON as every list of the model is.
func TestNewMatrixEmpty(t *testing.T) {
	data, err := json.Marshal(NewMatrix(&Model{}))
	if err != nil {
		t.Fatal(err)
	}
	if want := `{"order":[],"testGroups":[],"tests":[],"rows":[],"expands":[]}`; string(data) != want {
		t.Errorf("an empty model's matrix %s, want %s", data, want)
	}
}

// TestCompareDeclinedBytes: a declined reason whose bytes changed is a
// member change, though its bytes that aren't UTF-8 read alike as text.
func TestCompareDeclinedBytes(t *testing.T) {
	model := func(reason string) *Model {
		m := sheets()
		for i, s := range m.Archives[0].Sections {
			if s.Name == "perturbation/renamed/go/declined" {
				m.Archives[0].Sections[i] = Section{Name: s.Name, Data: base64.StdEncoding.EncodeToString([]byte(reason)), Base64: true}
			}
		}
		return m
	}
	var got []MemberChange
	for _, h := range Compare(model("starts with \xff\xfe\n"), model("starts with \xfe\n"), nil).Cases {
		if h.Archive == divideA && h.Test == "calc/go" {
			got = h.Members
		}
	}
	if len(got) != 1 || got[0].Input != "sheet/divide/perturbation/renamed/go" || !got[0].Declined || got[0].FromDeclined != got[0].ToDeclined {
		t.Errorf("divide × calc's changes %+v, want renamed's declined section changed, its text alike", got)
	}
}

// TestCompareNowDeclined: a perturbation that made a variant at the base
// and declines the base at the head is a member change from a hypercase to
// declined, with the head's reason.
func TestCompareNowDeclined(t *testing.T) {
	base := sheets()
	base.Corpora[2].Rows = append(base.Corpora[2].Rows, Row{Input: "sheet/loop/perturbation/looped/go", ID: address("sheet/loop/perturbation/looped/go"), Archive: loopA, Prefix: "perturbation/looped/go/", Kind: PerturbationVariant, Name: "looped", Flaws: []Stated{}, Hypercases: []Hypercase{
		goHypercase(Hypercase{Test: "calc", Present: true, Outcome: "passed", State: "passed"}),
	}})
	base.Archives[1].Sections = base.Archives[1].Sections[:1]
	var got *MemberChange
	for _, h := range Compare(base, sheets(), nil).Cases {
		for _, m := range h.Members {
			if h.Archive == loopA && h.Test == "calc/go" && m.Input == "sheet/loop/perturbation/looped/go" {
				got = &m
			}
		}
	}
	if got == nil || got.From != StandHypercase || got.To != StandDeclined || got.FromOutcome != "passed" || got.ToDeclined != "the base states dangling, which looped neither gives nor keeps" {
		t.Errorf("looped under calc: %+v, want hypercase → declined", got)
	}
}

// TestCompareGaps: a gap whose text changed is a member change, on a
// hypercase that exists and on one it marks that doesn't, with its links; one
// whose links alone changed is none.
func TestCompareGaps(t *testing.T) {
	head := sheets()
	head.Corpora[2].Rows[2].Hypercases[1].Gap = Text{{Text: "resolve misses the cycle ("}, {Text: "#10", URL: "https://example.com/sheets/issues/10"}, {Text: ")"}}
	head.Corpora[1].Rows[0].Hypercases[2].Gap = Text{{Text: "evaluate should run on wide (#5)"}}
	got := map[string]MemberChange{}
	for _, h := range Compare(sheets(), head, nil).Cases {
		for _, m := range h.Members {
			got[m.Input+" "+h.Test] = m
		}
	}
	for k, want := range map[string][2]string{
		"sheet/divide/perturbation/looped/go resolve/go": {"resolve misses the cycle (#9)", "resolve misses the cycle (#10)"},
		"grid/wide evaluate/go":                          {"evaluate should run on wide (#4)", "evaluate should run on wide (#5)"},
	} {
		if m, ok := got[k]; !ok || !m.Gap || plainText(m.FromGap) != want[0] || plainText(m.ToGap) != want[1] {
			t.Errorf("%s: %+v, want its known gap changed from %q to %q", k, m, want[0], want[1])
		}
	}
	if m := got["sheet/divide/perturbation/looped/go resolve/go"]; len(m.ToGap) != 3 || m.ToGap[1].URL != "https://example.com/sheets/issues/10" {
		t.Errorf("looped under resolve: its gap now %+v, want it with its link", m.ToGap)
	}
	head = sheets()
	head.Corpora[2].Rows[2].Hypercases[1].Gap = Text{{Text: "resolve misses the cycle ("}, {Text: "#9", URL: "https://example.com/sheets/issues/9"}, {Text: ")"}}
	if ch := Compare(sheets(), head, nil); len(ch.Cases) != 0 {
		t.Errorf("a gap whose links alone changed: %+v, want no change", ch.Cases)
	}
}

// TestCompareUnrecorded: against a base where no package owns the
// perturbations, so no archive records a decline, a perturbation the head
// records as declined, or as missing, is no change, and neither is its
// reason.
func TestCompareUnrecorded(t *testing.T) {
	base := sheets()
	for i := range base.Archives {
		base.Archives[i].Sections = slices.DeleteFunc(base.Archives[i].Sections, func(s Section) bool { return strings.HasSuffix(s.Name, "/declined") })
	}
	for i := range base.Corpora[2].Perturbations {
		base.Corpora[2].Perturbations[i].Owner = ""
	}
	if ch := Compare(base, sheets(), nil); len(ch.Cases)+len(ch.Gone) != 0 {
		t.Errorf("owned at the head alone, with no other change, changes %+v, want none", ch)
	}
	if ch := Compare(sheets(), base, nil); len(ch.Cases)+len(ch.Gone) != 0 {
		t.Errorf("owned at the base alone, with no other change, changes %+v, want none", ch)
	}
}

// TestCompareMissingDeclined: where both revisions record declines, a
// perturbation missing at the base that declined the base at the head
// changed standing.
func TestCompareMissingDeclined(t *testing.T) {
	base := sheets()
	for i := range base.Archives {
		base.Archives[i].Sections = slices.DeleteFunc(base.Archives[i].Sections, func(s Section) bool { return strings.HasSuffix(s.Name, "/declined") })
	}
	ch := Compare(base, sheets(), nil)
	found := false
	for _, h := range ch.Cases {
		for _, m := range h.Members {
			found = found || m.From == StandMissing && m.To == StandDeclined
		}
	}
	if !found {
		t.Errorf("declined sections added change %+v, want a perturbation missing at the base and declined at the head", ch.Cases)
	}
}

// TestNoProbe: a test a registry declares with no probe is a morphism, or
// a suite of a registry that records it has none; one with a probe, one of
// a registry that doesn't say, and one no registry lists aren't.
func TestNoProbe(t *testing.T) {
	yes, no := true, false
	for _, tt := range []struct {
		test Test
		want bool
	}{
		{Test{Kind: Morphism}, true},
		{Test{Kind: Suite, Probe: &no}, true},
		{Test{Kind: Suite, Probe: &yes}, false},
		{Test{Kind: Suite}, false},
		{Test{}, false},
	} {
		if got := tt.test.NoProbe(); got != tt.want {
			t.Errorf("%+v: NoProbe %v, want %v", tt.test, got, tt.want)
		}
	}
}

// TestNewMatrixNoProbeSkipped: a hypercase whose outcome says skipped in a
// test with no probe is a hypercase the run fails, not n/a; in one whose
// registry doesn't say, it is n/a.
func TestNewMatrixNoProbeSkipped(t *testing.T) {
	model := sheets()
	for i, c := range model.Corpora[2].Rows[0].Hypercases {
		if c.TestID == goID("parse") {
			model.Corpora[2].Rows[0].Hypercases[i].State, model.Corpora[2].Rows[0].Hypercases[i].Detail, model.Corpora[2].Rows[0].Hypercases[i].Fails = "skipped", "no formulas", true
		}
	}
	h := kase(t, NewMatrix(model), divideA, "parse/go")
	if m := h.Members[0]; m.Standing != StandHypercase || !m.Opens || h.NA != 0 || h.Failed != 1 || h.Mark != MarkFailed {
		t.Errorf("divide × parse, its base skipped under a morphism: %+v, want a hypercase the run fails", h)
	}
	model = sheets()
	for i, c := range model.Corpora[2].Rows[0].Hypercases {
		if c.TestID == goID("calc") {
			model.Corpora[2].Rows[0].Hypercases[i].State, model.Corpora[2].Rows[0].Hypercases[i].Detail = "skipped", "no formulas"
		}
	}
	if h := kase(t, NewMatrix(model), divideA, "calc/go"); h.Members[0].Standing != StandNA || h.NA != 1 {
		t.Errorf("divide × calc, its base skipped under a suite whose registry records no probe: %+v, want n/a", h)
	}
}

// TestNewMatrixMixedPaths: where one test of a test group records no
// paths, and runs over a row group's corpus, the group's paths from it aren't known, whatever the
// group's other tests record; where no test of the group runs over the
// corpora, the group has no path from them.
func TestNewMatrixMixedPaths(t *testing.T) {
	model := sheets()
	for i, c := range model.Tests {
		if c.ID == goID("resolve") {
			model.Tests[i].Corpora, model.Tests[i].Paths = []string{"csv", "sheet"}, nil
		}
	}
	model.Corpora[0].Tests = append(model.Corpora[0].Tests, goName("resolve"))
	mx := NewMatrix(model)
	parsed := slices.IndexFunc(mx.TestGroups, func(g TestGroup) bool { return g.Type == "Parsed" })
	for _, g := range mx.Rows {
		got := g.Reach[parsed].Paths
		switch g.Type {
		case "CSV", "Sheet":
			if got != nil {
				t.Errorf("%s's paths to Parsed %v, want nil: resolve runs over it and records none", g.Type, got)
			}
		case "Grid":
			if got == nil || len(got) != 0 {
				t.Errorf("Grid's paths to Parsed %#v, want none: no test of the group runs over grid", got)
			}
		}
	}
}

// TestNewMatrixStrayGap: a gap in one input's archive under a test
// that doesn't run over its corpus, or that no registry lists, reaches
// that input alone; the corpus's other inputs stay unreached. The loader
// gives a test no registry lists the corpora its hypercases and gaps
// name.
func TestNewMatrixStrayGap(t *testing.T) {
	model := sheets()
	sheet := &model.Corpora[2]
	sheet.Tests = append(sheet.Tests, goName("import"))
	sheet.Rows[0].Hypercases = append(sheet.Rows[0].Hypercases, goHypercase(Hypercase{Test: "import", Gap: Text{{Text: "import should read a sheet too (#7)"}}, Codes: []string{}, Files: []string{}, Product: []string{}}))
	mx := NewMatrix(model)
	if h := kase(t, mx, divideA, "import/go"); h.Unreached != "" || h.Members[0].Standing != StandNoOutcome || h.Members[0].Reason != "import should read a sheet too (#7)" {
		t.Errorf("divide × import: %+v, want reached, its base with no outcome and the known gap", h)
	}
	for _, a := range []string{loopA, emptyA} {
		if h := kase(t, mx, a, "import/go"); h.Unreached != ByType {
			t.Errorf("%s × import: unreached %q, want %q", a, h.Unreached, ByType)
		}
	}

	model = sheets()
	model.Tests = append(model.Tests, goTest(Test{Name: "evalute", Corpora: []string{"sheet"}}))
	sheet = &model.Corpora[2]
	sheet.Tests = append(sheet.Tests, goName("evalute"))
	sheet.Rows[0].Hypercases = append(sheet.Rows[0].Hypercases, goHypercase(Hypercase{Test: "evalute", Gap: Text{{Text: "a mistyped test"}}, Codes: []string{}, Files: []string{}, Product: []string{}}))
	mx = NewMatrix(model)
	// It runs over no corpus, so it has no path from one, known or not.
	if h := kase(t, mx, divideA, "evalute/go"); h.Unreached != "" || h.Members[0].Standing != StandNoOutcome || h.Paths == nil || len(h.Paths) != 0 {
		t.Errorf("divide × evalute: %+v, want reached, its base with no outcome, and no path", h)
	}
	gi := slices.IndexFunc(mx.TestGroups, func(g TestGroup) bool {
		return slices.ContainsFunc(g.Tests, func(t MatrixTest) bool { return t.Name == "evalute" })
	})
	ri := slices.IndexFunc(mx.Rows, func(g RowGroup) bool { return g.Type == "Sheet" })
	if r := mx.Rows[ri].Reach[gi]; r.Paths == nil || len(r.Paths) != 0 {
		t.Errorf("the Sheet group's reach of evalute's group: %+v, want no path", r)
	}
	for _, a := range []string{loopA, emptyA} {
		if h := kase(t, mx, a, "evalute/go"); h.Unreached != NotRun {
			t.Errorf("%s × evalute: unreached %q, want %q", a, h.Unreached, NotRun)
		}
	}
}

// TestNewMatrixOpens: a page opens an input's hypercase, one the probe skipped,
// and a stopped one that a gap marks or that holds files, each
// apart; other stopped hypercases show as one.
func TestNewMatrixOpens(t *testing.T) {
	model := sheets()
	sheet := &model.Corpora[2]
	for i, c := range sheet.Rows[0].Hypercases {
		if c.TestID == goID("format") {
			sheet.Rows[0].Hypercases[i].Gap, sheet.Rows[0].Hypercases[i].KnownGap = Text{{Text: "the probe should not skip divide (#9)"}}, true
		}
	}
	for i, c := range sheet.Rows[1].Hypercases {
		if c.TestID == goID("evaluate") {
			sheet.Rows[1].Hypercases[i].Gap = Text{{Text: "evaluate should see the broken cell (#9)"}}
		}
		if c.TestID == goID("resolve") {
			sheet.Rows[1].Hypercases[i].Files = []string{"stray.txt"}
		}
		if c.TestID == goID("format") {
			sheet.Rows[1].Hypercases[i].Product = []string{"graph.txt"}
		}
	}
	for i, c := range sheet.Rows[2].Hypercases {
		if c.TestID == goID("format") {
			sheet.Rows[2].Hypercases[i].State, sheet.Rows[2].Hypercases[i].Detail = "skipped", "no formulas"
		}
	}
	for i, c := range sheet.Rows[3].Hypercases {
		if c.TestID == goID("format") {
			sheet.Rows[3].Hypercases[i].State, sheet.Rows[3].Hypercases[i].Detail = "skipped", "no formulas"
		}
	}
	for i, c := range sheet.Rows[4].Hypercases {
		if c.TestID == goID("evaluate") {
			sheet.Rows[4].Hypercases[i].Gap = Text{{Text: "evaluate should see the empty sheet (#9)"}}
		}
	}
	mx := NewMatrix(model)
	for _, tt := range []struct {
		test  string
		i     int
		opens bool
	}{{"format/go", 0, true}, {"format/go", 1, true}, {"format/go", 2, true}, {"evaluate/go", 1, true}, {"resolve/go", 1, true}, {"calc/go", 0, true}} {
		m := kase(t, mx, divideA, tt.test).Members[tt.i]
		if m.Opens != tt.opens || (m.Opens && m.Key != "") || (!m.Opens && m.Key == "") {
			t.Errorf("divide × %s, variant %d: %+v, want opens %v, with a key only where it doesn't", tt.test, tt.i, m, tt.opens)
		}
	}
	if m := kase(t, mx, loopA, "evaluate/go").Members[0]; m.Standing != StandStopped || m.Opens || m.Key == "" {
		t.Errorf("loop × evaluate's base: %+v, want stopped, with a key", m)
	}
	// A Case with no hypercase whose variants a page opens has no key, and
	// the standing they share, if they share one.
	if h := kase(t, mx, emptyA, "evaluate/go"); !h.Members[0].Opens || h.Key != "" || h.Standing != StandStopped || h.Reason != "parse" {
		t.Errorf("empty × evaluate, its base stopped at parse with a gap: %+v, want no key, and stopped at parse", h)
	}
	if h := kase(t, mx, loopA, "format/go"); h.Key != "" || h.Standing != StandNA || h.Reason != "no formulas" {
		t.Errorf("loop × format, its one variant that exists skipped: %+v, want no key, and n/a for no formulas", h)
	}
	if h := kase(t, mx, divideA, "format/go"); h.Hypercases != 0 || h.Key != "" || h.Standing != "" || h.Reason != "" {
		t.Errorf("divide × format, of two variants skipped and one stopped: %+v, want no hypercase, no key, and no standing", h)
	}
}

// TestNewMatrixUnrecordedKey: perturbations of no recorded decline, which
// no package owns, show as one.
func TestNewMatrixUnrecordedKey(t *testing.T) {
	model := sheets()
	for i := range model.Archives {
		model.Archives[i].Sections = slices.DeleteFunc(model.Archives[i].Sections, func(s Section) bool { return strings.HasSuffix(s.Name, "/declined") })
	}
	model.Corpora[2].Perturbations[1].Owner = ""
	model.Corpora[2].Perturbations[2].Owner = ""
	h := kase(t, NewMatrix(model), divideA, "parse/go")
	renamed, spill := h.Members[3], h.Members[4]
	if renamed.Standing != StandUnrecorded || spill.Standing != StandUnrecorded || renamed.Key != spill.Key {
		t.Errorf("renamed and spill, owned by no package: %+v and %+v, want of no recorded decline, with one key", renamed, spill)
	}
}

// TestNewMatrixPartialPaths: a test over two corpora that records a path
// from one alone leaves its paths from the other unknown, for its row
// group and for its Cases there.
func TestNewMatrixPartialPaths(t *testing.T) {
	model := sheets()
	for i, c := range model.Tests {
		if c.ID == goID("resolve") {
			model.Tests[i].Corpora = []string{"csv", "sheet"}
			model.Tests[i].Paths = []Path{{Corpus: "csv", Morphisms: goNames("parse", "import")}}
		}
	}
	model.Corpora[0].Tests = append(model.Corpora[0].Tests, goName("resolve"))
	mx := NewMatrix(model)
	parsed := slices.IndexFunc(mx.TestGroups, func(g TestGroup) bool { return g.Type == "Parsed" })
	for _, g := range mx.Rows {
		if g.Type == "Sheet" && g.Reach[parsed].Paths != nil {
			t.Errorf("Sheet's paths to Parsed %v, want nil: resolve runs over sheet and records no path from it", g.Reach[parsed].Paths)
		}
	}
	if h := kase(t, mx, divideA, "resolve/go"); h.Paths != nil {
		t.Errorf("divide × resolve's paths %#v, want nil", h.Paths)
	}
	if h := kase(t, mx, pricesA, "resolve/go"); len(h.Paths) != 1 {
		t.Errorf("prices × resolve's paths %#v, want its one", h.Paths)
	}
}

// TestCompareGoneTests: the tests only the base has are by name, whatever
// their order in its matrix, each with the type it consumes there.
func TestCompareGoneTests(t *testing.T) {
	head := sheets()
	head.Tests = slices.DeleteFunc(head.Tests, func(c Test) bool { return c.ID == goID("gridparse") || c.ID == goID("evaluate") })
	for i := range head.Corpora {
		head.Corpora[i].Tests = slices.DeleteFunc(head.Corpora[i].Tests, func(c string) bool { return c == goName("gridparse") || c == goName("evaluate") })
	}
	if got, want := Compare(sheets(), head, nil).Tests, []GoneTest{{Name: "evaluate/go", Type: "Graph"}, {Name: "gridparse/go", Type: "Grid"}}; !reflect.DeepEqual(got, want) {
		t.Errorf("tests only the base has %v, want %v", got, want)
	}
}

// TestNewMatrixUndeclaredMark: a hypercase under a test no registry lists is
// marked by its verdict, as any hypercase is.
func TestNewMatrixUndeclaredMark(t *testing.T) {
	model := sheets()
	model.Tests = append(model.Tests, goTest(Test{Name: "ghost", Corpora: []string{"csv"}}))
	model.Corpora[0].Tests = append(model.Corpora[0].Tests, goName("ghost"))
	model.Corpora[0].Rows[0].Hypercases = append(model.Corpora[0].Rows[0].Hypercases, goHypercase(Hypercase{Test: "ghost", Present: true, Outcome: "failed", State: "failed", Fails: true, Files: []string{}, Product: []string{}}))
	if h := kase(t, NewMatrix(model), pricesA, "ghost/go"); h.Hypercases != 1 || h.Mark != MarkFailed {
		t.Errorf("prices × ghost: %d hypercases, marked %q, want 1, %q", h.Hypercases, h.Mark, MarkFailed)
	}
}
