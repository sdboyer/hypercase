package view

import (
	"encoding/base64"
	"encoding/json"
	"maps"
	"reflect"
	"slices"
	"strings"
	"testing"

	"github.com/sdboyer/hypercase/internal/registry"
)

// The archives of the sheets model.
const (
	pricesA = "testdata/csv/prices.txtar"
	divideA = "testdata/sheet/divide.txtar"
	loopA   = "testdata/sheet/loop.txtar"
	emptyA  = "testdata/sheet/empty.txtar"
	wideA   = "testdata/grid/wide.txtar"
)

// sheets is a model of a small sheets project. Its lifts go from CSV to
// Sheet (import), Sheet to Parsed (parse), Parsed to Graph (resolve), and
// Grid to Graph (gridparse); calc consumes Sheet, format Parsed, evaluate
// Graph, and count the raw input view of the grid corpus. The csv corpus
// runs import, calc and parse alone. The sheet corpus's type has three
// perturbations: looped, which gives circular and keeps nothing; renamed,
// which keeps circular; and spill, which keeps dangling. divide has a
// hand-written variant, broken, and looped's variant; renamed declined it,
// as its declined section says, and spill's variant is missing: neither it
// nor a declined section is there. loop has only its base, and looped
// declined it. empty's base is malformed, so lifting stops at parse, and looped
// and renamed declined it for one reason.
// The grid corpus's wide has a gaps line on an evaluate cell that doesn't
// exist. One package, sheets, at registry format 10, owns the
// perturbations.
func sheets() *Model {
	cell := func(col, state, detail string) Cell {
		outcome := state
		if detail != "" {
			outcome += " " + detail
		}
		return Cell{Column: col, Present: true, Outcome: outcome, State: state, Detail: detail, Expected: []string{}, Files: []string{}, Product: []string{}}
	}
	expect := func(c Cell, props ...string) Cell { c.Expected = props; return c }
	unmet := func(c Cell) Cell { c.Unmet = true; return c }
	frozen := func(c Cell, gap string) Cell { c.Frozen, c.Gap = true, Text{{Text: gap}}; return c }
	withFiles := func(c Cell, files ...string) Cell { c.Files = files; return c }
	path := func(corpus string, lifts ...string) Path {
		return Path{Corpus: corpus, Lifts: append([]string{}, lifts...)}
	}
	return &Model{
		Format:   10,
		Packages: []Package{{Dir: "sheets", Format: 10}},
		Types: []Type{
			{ID: "CSV", Corpus: "csv"}, {ID: "Grid", Corpus: "grid"}, {ID: "Sheet", Corpus: "sheet"},
			{ID: "Graph"}, {ID: "Parsed"}, {ID: "raw:grid", Corpus: "grid", Raw: true},
		},
		Columns: []Column{
			{Name: "calc", Kind: Suite, Consumes: "Sheet", Corpora: []string{"csv", "sheet"}, Paths: []Path{path("csv", "import"), path("sheet")}},
			{Name: "count", Kind: Suite, Consumes: "raw:grid", Corpora: []string{"grid"}, Paths: []Path{path("grid")}},
			{Name: "evaluate", Kind: Suite, Consumes: "Graph", Corpora: []string{"grid", "sheet"}, Paths: []Path{path("grid", "gridparse"), path("sheet", "resolve", "parse")}},
			{Name: "format", Kind: Suite, Consumes: "Parsed", Corpora: []string{"sheet"}, Paths: []Path{path("sheet", "parse")}},
			{Name: "gridparse", Kind: Lift, From: "Grid", To: "Graph", Corpora: []string{"grid"}, Paths: []Path{path("grid")}},
			{Name: "import", Kind: Lift, From: "CSV", To: "Sheet", Corpora: []string{"csv"}, Paths: []Path{path("csv")}},
			{Name: "parse", Kind: Lift, From: "Sheet", To: "Parsed", Corpora: []string{"csv", "sheet"}, Paths: []Path{path("csv", "import"), path("sheet")}},
			{Name: "resolve", Kind: Lift, From: "Parsed", To: "Graph", Corpora: []string{"sheet"}, Paths: []Path{path("sheet", "parse")}},
		},
		Corpora: []Corpus{
			{
				Name: "csv", Type: "CSV", Perturbations: []Perturbation{},
				Columns: []string{"import", "parse", "calc"},
				Rows: []Row{
					{Case: "csv/prices", Archive: pricesA, Kind: Base, Properties: []Stated{}, Cells: []Cell{
						cell("import", "accepted", ""), cell("parse", "accepted", ""), cell("calc", "accepted", ""),
					}},
				},
			},
			{
				Name: "grid", Type: "Grid", Perturbations: []Perturbation{},
				Columns: []string{"gridparse", "count", "evaluate"},
				Rows: []Row{
					{Case: "grid/wide", Archive: wideA, Kind: Base, Properties: []Stated{}, Cells: []Cell{
						cell("gridparse", "accepted", ""), cell("count", "accepted", ""),
						{Column: "evaluate", Gap: Text{{Text: "evaluate should run on wide (#4)"}}, Codes: []string{}, Expected: []string{}, Files: []string{}, Product: []string{}},
					}},
				},
			},
			{
				Name: "sheet", Type: "Sheet",
				Perturbations: []Perturbation{
					{Name: "looped", Gives: []string{"circular"}, Keeps: []string{}, Owner: "sheets"},
					{Name: "renamed", Gives: []string{}, Keeps: []string{"circular"}, Probe: true, Owner: "sheets"},
					{Name: "spill", Gives: []string{}, Keeps: []string{"dangling"}, Owner: "sheets"},
				},
				Columns: []string{"parse", "resolve", "calc", "format", "evaluate"},
				Rows: []Row{
					{Case: "sheet/divide", Archive: divideA, Kind: Base, Properties: []Stated{}, Cells: []Cell{
						cell("parse", "accepted", ""), cell("resolve", "accepted", ""), cell("calc", "accepted", ""),
						cell("format", "skipped", "no formulas"), cell("evaluate", "accepted", ""),
					}},
					{Case: "sheet/divide/variant/broken", Archive: divideA, Prefix: "variant/broken/", Kind: HandVariant, Name: "broken", Properties: []Stated{{Name: "malformed"}}, Cells: []Cell{
						expect(cell("parse", "rejected", ""), "malformed"), cell("resolve", "stopped", "parse"), expect(cell("calc", "rejected", ""), "malformed"),
						cell("format", "stopped", "parse"), cell("evaluate", "stopped", "parse"),
					}},
					{Case: "sheet/divide/perturbation/looped", Archive: divideA, Prefix: "perturbation/looped/", Kind: PerturbationVariant, Name: "looped", Properties: []Stated{{Name: "circular", How: "given"}}, Cells: []Cell{
						cell("parse", "accepted", ""), frozen(cell("resolve", "accepted", ""), "resolve misses the cycle (#9)"), cell("calc", "accepted", ""),
						withFiles(cell("format", "accepted", ""), "formulas.txt"), cell("evaluate", "accepted", ""),
					}},
					{Case: "sheet/loop", Archive: loopA, Kind: Base, Properties: []Stated{{Name: "circular"}, {Name: "dangling"}}, Cells: []Cell{
						cell("parse", "accepted", ""), expect(cell("resolve", "rejected", ""), "circular"), unmet(expect(cell("calc", "accepted", ""), "circular")),
						cell("format", "panicked", ""), cell("evaluate", "stopped", "resolve"),
					}},
					{Case: "sheet/empty", Archive: emptyA, Kind: Base, Properties: []Stated{{Name: "malformed"}}, Cells: []Cell{
						expect(cell("parse", "rejected", ""), "malformed"), cell("resolve", "stopped", "parse"), expect(cell("calc", "rejected", ""), "malformed"),
						cell("format", "stopped", "parse"), cell("evaluate", "stopped", "parse"),
					}},
				},
			},
		},
		Archives: []Archive{
			{Path: divideA, Sections: []Section{
				{Name: "in/sheet/A1", Data: "=B1/C1\n"},
				{Name: "in/sheet/B1", Data: "4\n"},
				{Name: "variant/broken/in/sheet/C1", Data: "=\n"},
				{Name: "perturbation/looped/in/sheet/A1", Data: "=A1\n"},
				{Name: "perturbation/looped/delete", Data: "sheet/B1\n"},
				{Name: "perturbation/looped/out/format/formulas.txt", Data: "A1 =A1\n"},
				{Name: "perturbation/renamed/declined", Data: "A1048576 is on the last row, so it can't move down\n"},
			}},
			{Path: loopA, Sections: []Section{
				{Name: "in/sheet/A1", Data: "=A1\n"},
				{Name: "perturbation/looped/declined", Data: "the base states dangling, which looped neither gives nor keeps\n"},
			}},
			{Path: emptyA, Sections: []Section{
				{Name: "perturbation/looped/declined", Data: "the sheet has no cells\n"},
				{Name: "perturbation/renamed/declined", Data: "the sheet has no cells\n"},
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

// hypercase returns an input's hypercase under a test.
func hypercase(t *testing.T, m *Matrix, archive, test string) Hypercase {
	t.Helper()
	in := input(t, m, archive)
	i := slices.Index(m.Tests, test)
	if i < 0 || len(in.Hypercases) != len(m.Tests) {
		t.Fatalf("%s has %d hypercases, and the matrix %d tests, %s among them at %d", archive, len(in.Hypercases), len(m.Tests), test, i)
	}
	return in.Hypercases[i]
}

// TestNewMatrixOrder: rows grouped by corpus type and columns by the type
// each test consumes, both in lift order, a staircase: depth first from
// each type no lift reaches, by ID, so the chain CSV, Sheet, Parsed stays
// together, the grid corpus's raw input view comes just before its type,
// and Graph, which both chains reach, comes after both; in a column group,
// suites, then lifts; each test with one variant, itself.
func TestNewMatrixOrder(t *testing.T) {
	m := NewMatrix(sheets())
	if want := []string{"CSV", "Sheet", "Parsed", "raw:grid", "Grid", "Graph"}; !reflect.DeepEqual(m.Order, want) {
		t.Errorf("lift order %v, want %v", m.Order, want)
	}
	var groups [][]string
	for _, cg := range m.Columns {
		g := []string{cg.Type}
		for _, tt := range cg.Tests {
			g = append(g, tt.Name)
			if !reflect.DeepEqual(tt.Variants, []string{tt.Name}) {
				t.Errorf("%s's variants %v, want only itself", tt.Name, tt.Variants)
			}
		}
		groups = append(groups, g)
	}
	want := [][]string{{"CSV", "import"}, {"Sheet", "calc", "parse"}, {"Parsed", "format", "resolve"}, {"raw:grid", "count"}, {"Grid", "gridparse"}, {"Graph", "evaluate"}}
	if !reflect.DeepEqual(groups, want) {
		t.Errorf("column groups %v, want %v", groups, want)
	}
	if want := []string{"import", "calc", "parse", "format", "resolve", "count", "gridparse", "evaluate"}; !reflect.DeepEqual(m.Tests, want) {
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

// TestNewMatrixOrderCycle: on a cycle of lifts, which a run refuses but a
// registry can record, the types no walk from a root reaches come after
// the rest, and every type is in the order once.
func TestNewMatrixOrderCycle(t *testing.T) {
	m := &Model{
		Types: []Type{{ID: "A"}, {ID: "B"}, {ID: "R"}, {ID: "S"}},
		Columns: []Column{
			{Name: "ab", Kind: Lift, From: "A", To: "B"},
			{Name: "ba", Kind: Lift, From: "B", To: "A"},
			{Name: "rs", Kind: Lift, From: "R", To: "S"},
		},
	}
	if got, want := NewMatrix(m).Order, []string{"R", "S", "B", "A"}; !reflect.DeepEqual(got, want) {
		t.Errorf("lift order %v, want %v", got, want)
	}
}

// TestNewMatrixReach: each row group's reach of each column group, the
// path axis of its hypercases: whether its type reaches the group's, and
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

// TestNewMatrixTwoPaths: the path axis's extent is what the tests record,
// not one by assumption: two corpora of one type whose paths to a test
// differ give the pair two paths.
func TestNewMatrixTwoPaths(t *testing.T) {
	model := sheets()
	model.Corpora = append(model.Corpora, Corpus{Name: "sheet2", Type: "Sheet", Perturbations: []Perturbation{}, Columns: []string{"format"}, Rows: []Row{}})
	for i := range model.Columns {
		if c := &model.Columns[i]; c.Name == "format" {
			c.Paths = append(c.Paths, Path{Corpus: "sheet2", Lifts: []string{"reparse"}})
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

// expandsOf returns the axes each input and each of its hypercases
// expands, as "input" and "input × test", each test's, as "test", and the
// matrix's, as "".
func expandsOf(m *Matrix) map[string][]string {
	out := map[string][]string{"": m.Expands}
	for _, cg := range m.Columns {
		for _, tt := range cg.Tests {
			out[tt.Name] = tt.Expands
		}
	}
	for _, g := range m.Rows {
		for _, in := range g.Inputs {
			out[in.Name] = in.Expands
			for i, h := range in.Hypercases {
				out[in.Name+" × "+m.Tests[i]] = h.Expands
			}
		}
	}
	return out
}

// TestNewMatrixExpands: a hypercase expands only its axes with more than
// one member: the variants of an input that has more than its base, the
// paths where its row group's type has more than one to the test's column
// group, and the variants of a test that has more than itself. An input
// expands what one of its hypercases does, a test its variants where one
// of its hypercases does, and the matrix each axis one hypercase does; so
// an axis of one member everywhere expands nowhere.
func TestNewMatrixExpands(t *testing.T) {
	v, vp, none := []string{AxisVariants}, []string{AxisVariants, AxisPaths}, []string{}
	two := sheets()
	two.Corpora = append(two.Corpora, Corpus{Name: "sheet2", Type: "Sheet", Perturbations: []Perturbation{}, Columns: []string{"format"}, Rows: []Row{}})
	for i := range two.Columns {
		if c := &two.Columns[i]; c.Name == "format" {
			c.Paths = append(c.Paths, Path{Corpus: "sheet2", Lifts: []string{"reparse"}})
		}
	}
	bases := sheets()
	bases.Corpora = bases.Corpora[:2] // csv and grid, whose inputs have only their bases
	mutant := NewMatrix(sheets())
	for gi := range mutant.Columns {
		for ti := range mutant.Columns[gi].Tests {
			if tt := &mutant.Columns[gi].Tests[ti]; tt.Name == "calc" {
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
			"prices": none, "prices × calc": none, "prices × import": none, "wide": none, "wide × count": none,
			"divide": v, "divide × calc": v, "divide × format": v, "divide × import": v,
			"loop": v, "loop × format": v,
		}},
		{"two paths from Sheet to Parsed", NewMatrix(two), map[string][]string{
			"": vp, "format": none,
			"prices": none, "prices × format": none, "prices × calc": none,
			"divide": vp, "divide × calc": v, "divide × format": vp, "divide × resolve": vp, "divide × evaluate": v,
		}},
		{"inputs of only their bases", NewMatrix(bases), map[string][]string{
			"": none, "prices": none, "prices × calc": none, "wide": none, "wide × evaluate": none,
		}},
		{"a test of two variants", mutant, map[string][]string{
			"": {AxisVariants, AxisTestVariants}, "calc": {AxisTestVariants}, "format": none,
			"prices": none, "prices × calc": {AxisTestVariants}, "prices × parse": none,
			"divide": v, "divide × calc": {AxisVariants, AxisTestVariants}, "divide × format": v,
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

// TestNewMatrixNoPaths: before registry format 7, no test records paths,
// so no reach of a column group whose tests run over the row group's
// corpora has paths, nor any hypercase; a reach of a group none of whose
// tests runs over them has none.
func TestNewMatrixNoPaths(t *testing.T) {
	model := sheets()
	for i := range model.Columns {
		model.Columns[i].Paths = nil
	}
	m := NewMatrix(model)
	over := map[[2]string]bool{} // a corpus type, a column group's type → a test of the group runs over a corpus of the type
	for _, c := range model.Columns {
		for _, corpus := range c.Corpora {
			for _, cp := range model.Corpora {
				if cp.Name == corpus {
					for _, cg := range m.Columns {
						if slices.ContainsFunc(cg.Tests, func(t Test) bool { return t.Name == c.Name }) {
							over[[2]string{cp.Type, cg.Type}] = true
						}
					}
				}
			}
		}
	}
	for _, g := range m.Rows {
		for ci, r := range g.Reach {
			if over[[2]string{g.Type, m.Columns[ci].Type}] {
				if r.Paths != nil {
					t.Errorf("%s reaches %s with paths %v without recorded paths, want nil", g.Type, m.Columns[ci].Type, r.Paths)
				}
			} else if r.Paths == nil || len(r.Paths) != 0 {
				t.Errorf("%s reaches %s with paths %#v, where no test runs over its corpora, want none", g.Type, m.Columns[ci].Type, r.Paths)
			}
		}
	}
	if h := hypercase(t, m, divideA, "evaluate"); h.Paths != nil {
		t.Errorf("divide × evaluate's paths %v without recorded paths, want nil", h.Paths)
	}
}

// TestNewMatrixVariants: an input's variant axis is its base, its
// hand-written variants, then every perturbation of its type, by name,
// made, declined with the reason its declined section gives, or missing
// where the archive has neither; each variant's input view is the base's
// with its own in/ laid over it and its delete applied.
func TestNewMatrixVariants(t *testing.T) {
	m := NewMatrix(sheets())
	divide := input(t, m, divideA)
	base := []InputFile{{Path: "sheet/A1", Section: "in/sheet/A1"}, {Path: "sheet/B1", Section: "in/sheet/B1"}}
	want := []Variant{
		{Case: "sheet/divide", Kind: Base, Input: base, Deleted: []string{}},
		{Case: "sheet/divide/variant/broken", Kind: HandVariant, Name: "broken", Input: append(slices.Clone(base), InputFile{Path: "sheet/C1", Section: "variant/broken/in/sheet/C1"}), Deleted: []string{}},
		{Case: "sheet/divide/perturbation/looped", Kind: PerturbationVariant, Name: "looped", Input: []InputFile{{Path: "sheet/A1", Section: "perturbation/looped/in/sheet/A1"}}, Deleted: []string{"sheet/B1"}},
		{Case: "sheet/divide/perturbation/renamed", Kind: PerturbationVariant, Name: "renamed", Declined: &Declined{Reason: "A1048576 is on the last row, so it can't move down"}, Input: []InputFile{}, Deleted: []string{}},
		{Case: "sheet/divide/perturbation/spill", Kind: PerturbationVariant, Name: "spill", Missing: true, Input: []InputFile{}, Deleted: []string{}},
	}
	if !reflect.DeepEqual(divide.Variants, want) {
		t.Errorf("divide's variants\n got %+v\nwant %+v", divide.Variants, want)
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
		loop = append(loop, v.Case+" "+reason)
	}
	wantLoop := []string{"sheet/loop ", "sheet/loop/perturbation/looped declined: the base states dangling, which looped neither gives nor keeps",
		"sheet/loop/perturbation/renamed missing", "sheet/loop/perturbation/spill missing"}
	if !reflect.DeepEqual(loop, wantLoop) {
		t.Errorf("loop's variants %q, want %q", loop, wantLoop)
	}
}

// TestNewMatrixHypercases: each hypercase holds a member for each variant
// of its input: a case, or why it is none, stopped at a lift, skipped by the
// probe, declined, with no outcome, or unreached, by type or because the
// test doesn't run over the corpus; with the cases counted and marked, and
// the n/a counted apart; a variant with no outcome with the text of the
// gaps line that marks it; and each but a case and an n/a, which a page
// opens, with a key of its standing and reason, so two perturbations that
// declined the base for one reason share one; a panicked case marks its
// hypercase unmet.
func TestNewMatrixHypercases(t *testing.T) {
	m := NewMatrix(sheets())
	const renamed = "A1048576 is on the last row, so it can't move down"
	declinedAt := func(archive string) []Member {
		return []Member{
			{Standing: StandDeclined, Reason: renamed, Key: mergeKey(StandDeclined, renamed, archive)},
			{Standing: StandMissing, Key: mergeKey(StandMissing, archive)},
		}
	}
	unreached := func(why, about string, n int) []Member {
		var ms []Member
		for range n {
			ms = append(ms, Member{Standing: StandUnreached, Key: mergeKey(StandUnreached, why, about)})
		}
		return ms
	}
	vs := []string{AxisVariants} // the axes a sheet input's hypercases expand: its variants
	sheetPath := func(lifts ...string) []Path { return []Path{{Corpus: "sheet", Lifts: append([]string{}, lifts...)}} }
	for _, tt := range []struct {
		archive, test string
		want          Hypercase
	}{
		{divideA, "format", Hypercase{Test: "format", Expands: vs, Paths: sheetPath("parse"),
			Members: append([]Member{
				{Standing: StandNA, Reason: "no formulas", Opens: true},
				{Standing: StandStopped, Reason: "parse", Key: mergeKey(StandStopped, "parse", divideA)},
				{Standing: StandCase, Opens: true},
			}, declinedAt(divideA)...),
			Cases: 1, NA: 1, Mark: MarkMet}},
		{divideA, "resolve", Hypercase{Test: "resolve", Expands: vs, Paths: sheetPath("parse"), Cases: 2, Mark: MarkFrozen, Frozen: 1,
			Members: append([]Member{{Standing: StandCase, Opens: true}, {Standing: StandStopped, Reason: "parse", Key: mergeKey(StandStopped, "parse", divideA)}, {Standing: StandCase, Opens: true}}, declinedAt(divideA)...)}},
		{divideA, "import", Hypercase{Test: "import", Expands: vs, Unreached: ByType, Paths: []Path{}, Members: unreached(ByType, "Sheet", 5), Key: mergeKey(StandUnreached, ByType, "Sheet")}},
		{loopA, "calc", Hypercase{Test: "calc", Expands: vs, Paths: sheetPath(),
			Members: []Member{{Standing: StandCase, Opens: true},
				{Standing: StandDeclined, Reason: "the base states dangling, which looped neither gives nor keeps", Key: mergeKey(StandDeclined, "the base states dangling, which looped neither gives nor keeps", loopA)},
				{Standing: StandMissing, Key: mergeKey(StandMissing, loopA)},
				{Standing: StandMissing, Key: mergeKey(StandMissing, loopA)}},
			Cases: 1, Mark: MarkUnmet, Unmet: 1}},
		{loopA, "format", Hypercase{Test: "format", Expands: vs, Paths: sheetPath("parse"),
			Members: []Member{{Standing: StandCase, Opens: true},
				{Standing: StandDeclined, Reason: "the base states dangling, which looped neither gives nor keeps", Key: mergeKey(StandDeclined, "the base states dangling, which looped neither gives nor keeps", loopA)},
				{Standing: StandMissing, Key: mergeKey(StandMissing, loopA)},
				{Standing: StandMissing, Key: mergeKey(StandMissing, loopA)}},
			Cases: 1, Mark: MarkUnmet, Unmet: 1}},
		{emptyA, "evaluate", Hypercase{Test: "evaluate", Expands: vs, Paths: sheetPath("resolve", "parse"),
			Members: []Member{{Standing: StandStopped, Reason: "parse", Key: mergeKey(StandStopped, "parse", emptyA)},
				{Standing: StandDeclined, Reason: "the sheet has no cells", Key: mergeKey(StandDeclined, "the sheet has no cells", emptyA)},
				{Standing: StandDeclined, Reason: "the sheet has no cells", Key: mergeKey(StandDeclined, "the sheet has no cells", emptyA)},
				{Standing: StandMissing, Key: mergeKey(StandMissing, emptyA)}},
			Standing: StandStopped, Reason: "parse", Key: mergeKey(StandStopped, "parse", emptyA)}},
		{pricesA, "format", Hypercase{Test: "format", Expands: []string{}, Unreached: NotRun, Paths: []Path{}, Members: unreached(NotRun, "csv", 1), Key: mergeKey(StandUnreached, NotRun, "csv")}},
		{pricesA, "count", Hypercase{Test: "count", Expands: []string{}, Unreached: ByType, Paths: []Path{}, Members: unreached(ByType, "CSV", 1), Key: mergeKey(StandUnreached, ByType, "CSV")}},
		{wideA, "evaluate", Hypercase{Test: "evaluate", Expands: []string{}, Paths: []Path{{Corpus: "grid", Lifts: []string{"gridparse"}}},
			Members:  []Member{{Standing: StandNoOutcome, Reason: "evaluate should run on wide (#4)", Key: mergeKey(StandNoOutcome, "evaluate should run on wide (#4)", wideA)}},
			Standing: StandNoOutcome, Reason: "evaluate should run on wide (#4)",
			Key: mergeKey(StandNoOutcome, "evaluate should run on wide (#4)", wideA)}},
	} {
		if got := hypercase(t, m, tt.archive, tt.test); !reflect.DeepEqual(got, tt.want) {
			t.Errorf("%s × %s:\n got %+v\nwant %+v", tt.archive, tt.test, got, tt.want)
		}
	}
}

// ranked returns the report's changes of a case's cells under tests, each
// of one rank and with no files.
func ranked(rank, c string, tests ...string) []CellChange {
	var out []CellChange
	for _, test := range tests {
		out = append(out, CellChange{Case: c, Column: test, Rank: rank, Files: []FileChange{}})
	}
	return out
}

// TestCompare: a variant that appears, a perturbation that no longer
// declines the base, a case where lifting now stops, whose known gap goes,
// an outcome, an expectation and an inputs file that change are each a
// member change of their hypercase, of the kinds the report ranks its cell
// on, and those it doesn't, and a hypercase with none isn't listed; a
// hand-written variant only the base has is gone, and an input and a test
// only the base has are named, with their types.
func TestCompare(t *testing.T) {
	base, head := sheets(), sheets()
	sheet := &head.Corpora[2]
	// A new hand-written variant of divide, in place of broken.
	sheet.Rows[1] = Row{Case: "sheet/divide/variant/wide", Archive: divideA, Prefix: "variant/wide/", Kind: HandVariant, Name: "wide", Properties: []Stated{}, Cells: []Cell{
		{Column: "parse", Present: true, Outcome: "accepted", State: "accepted", Expected: []string{}},
		{Column: "resolve", Present: true, Outcome: "accepted", State: "accepted", Expected: []string{}},
		{Column: "calc", Present: true, Outcome: "accepted", State: "accepted", Expected: []string{}},
		{Column: "format", Present: true, Outcome: "accepted", State: "accepted", Expected: []string{}},
		{Column: "evaluate", Present: true, Outcome: "accepted", State: "accepted", Expected: []string{}},
	}}
	looped := &sheet.Rows[2]
	looped.Cells[0] = Cell{Column: "parse", Present: true, Outcome: "rejected P1", State: "rejected", Expected: []string{}} // parse now rejects it
	looped.Cells[1] = Cell{Column: "resolve", Present: true, Outcome: "stopped parse", State: "stopped", Detail: "parse", Expected: []string{}}
	loop := &sheet.Rows[3]
	loop.Cells[2].Expected = []string{}
	loop.Cells[2].Unmet = false
	// empty goes, and so does the grid corpus, with its tests.
	sheet.Rows = sheet.Rows[:4]
	head.Corpora = []Corpus{head.Corpora[0], *sheet}
	head.Columns = slices.DeleteFunc(head.Columns, func(c Column) bool { return c.Name == "count" || c.Name == "gridparse" })
	// At the base, divide's looped variant doesn't exist: looped declined it.
	bsheet := &base.Corpora[2]
	bsheet.Rows = slices.Delete(bsheet.Rows, 2, 3)
	base.Archives[0].Sections = append(base.Archives[0].Sections, Section{Name: "perturbation/looped/declined", Data: "A1 already refers to itself\n"})
	// At the base, resolve ran on divide's base, with a known gap; at the
	// head, lifting stops at parse.
	base.Corpora[2].Rows[0].Cells[1].Gap = Text{{Text: "resolve is slow on divide (#3)"}}
	sheet.Rows[0].Cells[1] = Cell{Column: "resolve", Present: true, Outcome: "stopped parse", State: "stopped", Detail: "parse", Expected: []string{}}
	all := []string{"parse", "resolve", "calc", "format", "evaluate"}
	cells := slices.Concat(
		ranked(KindOutcome, "sheet/divide", "resolve"),
		ranked(KindAppeared, "sheet/divide/variant/wide", all...),
		ranked(KindAppeared, "sheet/divide/perturbation/looped", all...),
		ranked(KindDisappeared, "sheet/divide/variant/broken", all...),
		ranked(KindDisappeared, "sheet/empty", all...),
		ranked(KindDisappeared, "grid/wide", "gridparse", "count"),
		ranked(KindRanges, "sheet/loop", "parse"),
	)

	ch := Compare(base, head, cells)
	if want := []GoneInput{
		{Corpus: "grid", Archive: wideA, Name: "wide", Type: "Grid", Variants: []GoneVariant{{Archive: wideA, Case: "grid/wide", Kind: Base}}},
		{Corpus: "sheet", Archive: emptyA, Name: "empty", Type: "Sheet", Variants: []GoneVariant{{Archive: emptyA, Case: "sheet/empty", Kind: Base}, {Archive: emptyA, Case: "sheet/empty/perturbation/looped", Kind: PerturbationVariant, Name: "looped"}, {Archive: emptyA, Case: "sheet/empty/perturbation/renamed", Kind: PerturbationVariant, Name: "renamed"}, {Archive: emptyA, Case: "sheet/empty/perturbation/spill", Kind: PerturbationVariant, Name: "spill"}}},
	}; !reflect.DeepEqual(ch.Inputs, want) {
		t.Errorf("inputs only the base has\n got %+v\nwant %+v", ch.Inputs, want)
	}
	if want := []GoneTest{{Name: "count", Type: "raw:grid"}, {Name: "gridparse", Type: "Grid"}}; !reflect.DeepEqual(ch.Tests, want) {
		t.Errorf("tests only the base has %+v, want %+v", ch.Tests, want)
	}
	if want := []GoneVariant{{Archive: divideA, Case: "sheet/divide/variant/broken", Kind: HandVariant, Name: "broken"}}; !reflect.DeepEqual(ch.Gone, want) {
		t.Errorf("gone %+v, want %+v", ch.Gone, want)
	}
	if len(ch.Unplaced) != 0 {
		t.Errorf("unplaced %+v, want every cell's change in a member", ch.Unplaced)
	}
	got := map[[2]string][]MemberChange{}
	for _, h := range ch.Hypercases {
		got[[2]string{h.Archive, h.Test}] = h.Members
	}
	member := func(archive, test, variant string) *MemberChange {
		for _, m := range got[[2]string{archive, test}] {
			if m.Case == variant {
				return &m
			}
		}
		return nil
	}
	kinds := func(m *MemberChange, want ...string) bool { return m != nil && slices.Equal(m.Kinds, want) }
	if m := member(divideA, "evaluate", "sheet/divide/variant/wide"); m == nil || m.From != StandNone || m.To != StandCase || m.ToOutcome != "accepted" || !kinds(m, KindAppeared) {
		t.Errorf("the new variant under evaluate: %+v, want none → case, accepted, appeared", m)
	}
	if m := member(divideA, "evaluate", "sheet/divide/variant/broken"); m == nil || m.From != StandStopped || m.To != StandNone || m.Kind != HandVariant || !kinds(m, KindDisappeared) {
		t.Errorf("the gone variant under evaluate: %+v, want stopped → none, disappeared", m)
	}
	if m := member(divideA, "resolve", "sheet/divide/perturbation/looped"); m == nil || m.From != StandDeclined || m.To != StandStopped || m.FromOutcome != "" || m.ToOutcome != "stopped parse" || !kinds(m, KindAppeared) {
		t.Errorf("looped under resolve: %+v, want declined → stopped, appeared", m)
	}
	if m := member(divideA, "resolve", "sheet/divide"); m == nil || m.From != StandCase || m.To != StandStopped || !m.Gap || plainText(m.FromGap) != "resolve is slow on divide (#3)" || plainText(m.ToGap) != "" ||
		!kinds(m, KindOutcome, KindGap) || m.Mark != MarkFrozen {
		t.Errorf("divide under resolve: %+v, want case → stopped, outcome changed and its known gap gone, frozen", m)
	}
	if m := member(loopA, "calc", "sheet/loop"); m == nil || !m.Expected || !reflect.DeepEqual(m.FromExpected, []string{"circular"}) || len(m.ToExpected) != 0 || !kinds(m, KindExpected) || m.Mark != MarkMet {
		t.Errorf("loop under calc: %+v, want its expectation changed from circular to nothing, met", m)
	}
	if m := member(emptyA, "parse", "sheet/empty"); m == nil || m.From != StandCase || m.To != StandNone || !kinds(m, KindDisappeared) {
		t.Errorf("empty under parse: %+v, want case → none, disappeared", m)
	}
	if m := member(loopA, "parse", "sheet/loop"); m == nil || m.FromOutcome != m.ToOutcome || !kinds(m, KindRanges) {
		t.Errorf("loop under parse: %+v, want only its ranges changed", m)
	}
	if m := member(divideA, "parse", "sheet/divide/perturbation/looped"); m == nil || m.FromOutcome != "" || m.ToOutcome != "rejected P1" || !kinds(m, KindAppeared) {
		t.Errorf("looped under parse: %+v, want declined → rejected P1, appeared", m)
	}
	if _, ok := got[[2]string{loopA, "format"}]; ok {
		t.Errorf("loop × format is listed, though nothing in it changed: %+v", got[[2]string{loopA, "format"}])
	}
	if _, ok := got[[2]string{divideA, "import"}]; ok {
		t.Errorf("divide × import is listed, though sheet reaches import at neither revision")
	}

	// A cell whose outcome and files moved takes the report's rank and
	// files; one whose outcome text alone moved, which the report doesn't
	// rank, is no change.
	moved := sheets()
	moved.Corpora[2].Rows[2].Cells[0] = Cell{Column: "parse", Present: true, Outcome: "rejected P1", State: "rejected", Expected: []string{}}
	moved.Corpora[2].Rows[0].Cells[0].Outcome = "accepted again"
	files := []FileChange{{Path: "formulas.txt", Section: "perturbation/looped/out/format/formulas.txt", How: "changed", Diff: []Line{{Kind: LineDel, Text: "- A1 =A1"}, {Kind: LineAdd, Text: "+ A1 =A1 "}}, Added: 1, Removed: 1, Ranges: []Line{}}}
	ch = Compare(sheets(), moved, []CellChange{
		{Case: "sheet/divide/perturbation/looped", Column: "format", Rank: KindBytes, Files: files},
		{Case: "sheet/divide/perturbation/looped", Column: "parse", Rank: KindOutcome, Files: []FileChange{}},
	})
	got = map[[2]string][]MemberChange{}
	for _, h := range ch.Hypercases {
		got[[2]string{h.Archive, h.Test}] = h.Members
	}
	if m := member(divideA, "format", "sheet/divide/perturbation/looped"); m == nil || !reflect.DeepEqual(m.Files, files) || !kinds(m, KindBytes) {
		t.Errorf("looped under format: %+v, want its formulas.txt changed, bytes changed", m)
	}
	if m := member(divideA, "parse", "sheet/divide/perturbation/looped"); m == nil || m.FromOutcome != "accepted" || m.ToOutcome != "rejected P1" || m.From != StandCase || m.To != StandCase || !kinds(m, KindOutcome) {
		t.Errorf("looped under parse: %+v, want accepted → rejected P1, outcome changed", m)
	}
	if m := member(divideA, "parse", "sheet/divide"); m != nil {
		t.Errorf("divide under parse: %+v, want no change where the report ranks none", m)
	}
	if same := Compare(base, base, nil); len(same.Hypercases)+len(same.Gone)+len(same.Inputs)+len(same.Tests)+len(same.NewInputs)+len(same.NewTests) != 0 {
		t.Errorf("a revision compared with itself changes %+v", same)
	}
}

// TestNewMatrixUntypedTest: a test whose type the model doesn't know, as
// for a column no registry lists that the sheet corpus's cells name, is
// unreached by a corpus that doesn't run it because it doesn't run there,
// not by type: no type is known to reach.
func TestNewMatrixUntypedTest(t *testing.T) {
	model := sheets()
	model.Columns = append(model.Columns, Column{Name: "orphan", Corpora: []string{"sheet"}})
	model.Corpora[2].Columns = append(model.Corpora[2].Columns, "orphan")
	m := NewMatrix(model)
	want := Hypercase{Test: "orphan", Unreached: NotRun, Paths: []Path{}, Expands: []string{}, Members: []Member{{Standing: StandUnreached, Key: mergeKey(StandUnreached, NotRun, "csv")}},
		Key: mergeKey(StandUnreached, NotRun, "csv")}
	if got := hypercase(t, m, pricesA, "orphan"); !reflect.DeepEqual(got, want) {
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
		if s.Name == "perturbation/looped/delete" {
			model.Archives[0].Sections[i].Data = "sheet/B1 \nsheet/A1\n"
		}
	}
	looped := input(t, NewMatrix(model), divideA).Variants[2]
	if want := []InputFile{{Path: "sheet/B1", Section: "in/sheet/B1"}}; !reflect.DeepEqual(looped.Input, want) {
		t.Errorf("looped's input view %+v, want %+v", looped.Input, want)
	}
	if want := []string{"sheet/A1"}; !reflect.DeepEqual(looped.Deleted, want) {
		t.Errorf("looped deletes %q, want %q", looped.Deleted, want)
	}
	// A delete section that isn't UTF-8, held as base64, deletes the
	// lines that are.
	for i, s := range model.Archives[0].Sections {
		if s.Name == "perturbation/looped/delete" {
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
	for _, h := range ch.Hypercases {
		if h.Archive == loopA && h.Test == "calc" {
			got = h.Members
		}
	}
	if len(got) != 1 || got[0].Case != "sheet/loop/perturbation/looped" || got[0].From != StandDeclined || got[0].To != StandDeclined ||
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
	model.Columns = append(model.Columns, Column{Name: "lint", Kind: Suite, Consumes: registry.RawInput, Corpora: []string{"csv", "sheet"}, Paths: []Path{{Corpus: "csv", Lifts: []string{}}, {Corpus: "sheet", Lifts: []string{}}}})
	model.Corpora[0].Columns = append(model.Corpora[0].Columns, "lint")
	model.Corpora[2].Columns = append(model.Corpora[2].Columns, "lint")
	m := NewMatrix(model)
	ci := slices.IndexFunc(m.Columns, func(cg ColumnGroup) bool { return cg.Type == registry.RawInput })
	if ci < 0 {
		t.Fatalf("no column group of %s in %+v", registry.RawInput, m.Columns)
	}
	for _, g := range m.Rows {
		if !g.Reach[ci].ByType {
			t.Errorf("%s doesn't reach %s by type", g.Type, registry.RawInput)
		}
	}
	want := Hypercase{Test: "lint", Unreached: NotRun, Paths: []Path{}, Expands: []string{}, Members: []Member{{Standing: StandUnreached, Key: mergeKey(StandUnreached, NotRun, "grid")}},
		Key: mergeKey(StandUnreached, NotRun, "grid")}
	if got := hypercase(t, m, wideA, "lint"); !reflect.DeepEqual(got, want) {
		t.Errorf("wide × lint:\n got %+v\nwant %+v", got, want)
	}
	for _, a := range []string{pricesA, divideA} {
		if h := hypercase(t, m, a, "lint"); h.Unreached != "" {
			t.Errorf("%s × lint: unreached %q, want reached", a, h.Unreached)
		}
	}
}

// TestCompareGoneDeclined: a perturbation that declined the base at the
// base revision, and that the head's type no longer has, is gone, so the
// page has a row for its change.
func TestCompareGoneDeclined(t *testing.T) {
	head := sheets()
	sheet := &head.Corpora[2]
	sheet.Perturbations = slices.DeleteFunc(sheet.Perturbations, func(tr Perturbation) bool { return tr.Name == "renamed" })
	head.Archives[0].Sections = slices.DeleteFunc(head.Archives[0].Sections, func(s Section) bool { return s.Name == "perturbation/renamed/declined" })
	ch := Compare(sheets(), head, nil)
	var gone []GoneVariant
	for _, g := range ch.Gone {
		if g.Archive == divideA {
			gone = append(gone, g)
		}
	}
	if want := []GoneVariant{{Archive: divideA, Case: "sheet/divide/perturbation/renamed", Kind: PerturbationVariant, Name: "renamed"}}; !reflect.DeepEqual(gone, want) {
		t.Errorf("divide's gone variants %+v, want %+v", gone, want)
	}
}

// TestCompareDeclineAddedRemoved: a perturbation added where it declines
// an input, or removed where it declined one, changed its standing in each
// hypercase of the input, which no cell records; one removed is among its
// input's variants with a change.
func TestCompareDeclineAddedRemoved(t *testing.T) {
	without := sheets()
	sheet := &without.Corpora[2]
	sheet.Perturbations = slices.DeleteFunc(sheet.Perturbations, func(tr Perturbation) bool { return tr.Name == "renamed" })
	for i := range without.Archives {
		without.Archives[i].Sections = slices.DeleteFunc(without.Archives[i].Sections, func(s Section) bool { return s.Name == "perturbation/renamed/declined" })
	}
	const renamed = "sheet/divide/perturbation/renamed"
	for _, tc := range []struct {
		base, head *Model
		from, to   string
	}{
		{without, sheets(), StandNone, StandDeclined},
		{sheets(), without, StandDeclined, StandNone},
	} {
		ch := Compare(tc.base, tc.head, nil)
		for _, test := range []string{"parse", "calc", "evaluate"} {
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

// TestCompareGoneUnchanged: a variant only the base has that changed in no
// hypercase, a perturbation that declined its input in hypercases the head
// doesn't have, counts among its input's variants with no change.
func TestCompareGoneUnchanged(t *testing.T) {
	head := sheets()
	sheet := &head.Corpora[2]
	sheet.Columns = []string{} // sheet reaches no test at the head
	sheet.Perturbations = slices.DeleteFunc(sheet.Perturbations, func(tr Perturbation) bool { return tr.Name == "renamed" })
	head.Archives[0].Sections = slices.DeleteFunc(head.Archives[0].Sections, func(s Section) bool { return s.Name == "perturbation/renamed/declined" })
	ch := Compare(sheets(), head, nil)
	renamed := GoneVariant{Archive: divideA, Case: "sheet/divide/perturbation/renamed", Kind: PerturbationVariant, Name: "renamed"}
	if !slices.Contains(ch.Gone, renamed) {
		t.Fatalf("gone %+v, want divide's renamed", ch.Gone)
	}
	for _, g := range ch.Rows {
		for _, in := range g.Inputs {
			// spill, missing at both, and renamed, gone, changed nowhere.
			if in.Archive == divideA && (slices.Contains(in.Variants, renamed.Case) || in.Unchanged != 2) {
				t.Errorf("divide's variants with a change %v and %d with none, want renamed and spill among the second", in.Variants, in.Unchanged)
			}
		}
	}
}

// TestCompareGoneNoVariant: a perturbation that made no variant at the
// base, missing there or of no recorded decline, and that the head's type
// no longer has, is gone too.
func TestCompareGoneNoVariant(t *testing.T) {
	for _, format := range []int{10, 9} {
		base := sheets()
		base.Format, base.Packages[0].Format = format, format
		head := sheets()
		head.Corpora[2].Perturbations = slices.DeleteFunc(head.Corpora[2].Perturbations, func(tr Perturbation) bool { return tr.Name == "spill" })
		ch := Compare(base, head, nil)
		if !slices.Contains(ch.Gone, GoneVariant{Archive: divideA, Case: "sheet/divide/perturbation/spill", Kind: PerturbationVariant, Name: "spill"}) {
			t.Errorf("base at format %d: gone %+v, want divide's spill, which made no variant there", format, ch.Gone)
		}
	}
}

// TestNewMatrixDeclinedFormat: before registry format 10 no archive
// records a decline, so a declined section there, which the loader names
// a problem, gives no reason, and a perturbation with no variant has no
// recorded decline.
func TestNewMatrixDeclinedFormat(t *testing.T) {
	model := sheets()
	model.Format, model.Packages[0].Format = 9, 9
	in := input(t, NewMatrix(model), divideA)
	for _, v := range in.Variants[3:] {
		if v.Declined != nil || v.Missing || !v.Unrecorded {
			t.Errorf("%s at format 9: %+v, want no recorded decline", v.Name, v)
		}
	}
	if got := hypercase(t, NewMatrix(model), divideA, "parse").Members[4].Standing; got != StandUnrecorded {
		t.Errorf("spill under parse at format 9: %s, want %s", got, StandUnrecorded)
	}
}

// TestNewMatrixOwnerFormat: whether a perturbation with no variant
// recorded a decline is its owner's registry's format, which its update
// writes, whatever the newest registry's: of a revision committed partway
// through an upgrade, and of a perturbation no package owns.
func TestNewMatrixOwnerFormat(t *testing.T) {
	model := sheets()
	model.Packages = []Package{{Dir: "cli", Format: 10}, {Dir: "sheets", Format: 9}}
	if spill := input(t, NewMatrix(model), divideA).Variants[4]; spill.Missing || !spill.Unrecorded {
		t.Errorf("spill, owned at format 9 beside a registry at 10: %+v, want no recorded decline", spill)
	}
	model = sheets()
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
		if s.Name == "perturbation/renamed/declined" {
			model.Archives[0].Sections[i] = Section{Name: s.Name, Data: "bWFnaWMgiVBORwo=", Base64: true} // "magic \x89PNG\n"
		}
	}
	if got := input(t, NewMatrix(model), divideA).Variants[3].Declined; got == nil || got.Reason != "magic �PNG" {
		t.Errorf("renamed's decline %+v, want the reason magic �PNG", got)
	}
}

// TestNewMatrixOrderRaw: a corpus's raw input view comes just before its
// corpus type, even where a type no lift reaches sorts after the view and
// reaches the corpus type through lifts.
func TestNewMatrixOrderRaw(t *testing.T) {
	m := &Model{
		Types: []Type{{ID: "x.CSV", Corpus: "csv"}, {ID: "x.Sheet", Corpus: "sheet"}, {ID: "raw:sheet", Corpus: "sheet", Raw: true}},
		Columns: []Column{
			{Name: "import", Kind: Lift, From: "x.CSV", To: "x.Sheet"},
			{Name: "lint", Kind: Suite, Consumes: "raw:sheet"},
		},
		Corpora: []Corpus{{Name: "csv", Type: "x.CSV"}, {Name: "sheet", Type: "x.Sheet"}},
	}
	if got, want := NewMatrix(m).Order, []string{"x.CSV", "raw:sheet", "x.Sheet"}; !reflect.DeepEqual(got, want) {
		t.Errorf("lift order %v, want %v", got, want)
	}
	// The view leaves its corpus type a root, which sorts by its own ID
	// among the roots, before raw: and after it.
	m = &Model{
		Types:   []Type{{ID: "example.com/a.A", Corpus: "a"}, {ID: "m.M", Corpus: "m"}, {ID: "zz.Z", Corpus: "z"}, {ID: "raw:a", Corpus: "a", Raw: true}},
		Columns: []Column{{Name: "lint", Kind: Suite, Consumes: "raw:a"}},
		Corpora: []Corpus{{Name: "a", Type: "example.com/a.A"}, {Name: "m", Type: "m.M"}, {Name: "z", Type: "zz.Z"}},
	}
	if got, want := NewMatrix(m).Order, []string{"raw:a", "example.com/a.A", "m.M", "zz.Z"}; !reflect.DeepEqual(got, want) {
		t.Errorf("lift order %v, want %v", got, want)
	}
}

// TestNewMatrixEmpty: a model with no types has an empty lift order, a
// list in its JSON as every list of the model is.
func TestNewMatrixEmpty(t *testing.T) {
	data, err := json.Marshal(NewMatrix(&Model{}))
	if err != nil {
		t.Fatal(err)
	}
	if want := `{"order":[],"columns":[],"tests":[],"rows":[],"expands":[]}`; string(data) != want {
		t.Errorf("an empty model's matrix %s, want %s", data, want)
	}
}

// TestNewMatrixConflict: a column that two registries claim, with the
// kind of either, may be a lift, of which the model has no types, so what
// the corpora it runs over reach past it isn't known: a test such a corpus
// doesn't run is not run there, not unreached by type, and its type's row
// group may reach every column group of a known type. The column expects
// nothing, so its cases' expectations aren't known.
func TestNewMatrixConflict(t *testing.T) {
	for _, kind := range []string{Lift, Suite} {
		model := sheets()
		for i, c := range model.Columns {
			if c.Name == "parse" {
				model.Columns[i] = Column{Name: "parse", Kind: kind, Conflict: true, Corpora: []string{"csv", "sheet"}}
			}
		}
		m := NewMatrix(model)
		if h := hypercase(t, m, pricesA, "format"); h.Unreached != NotRun {
			t.Errorf("parse a conflicted %s: prices × format is unreached %q, want %q", kind, h.Unreached, NotRun)
		}
		if h := hypercase(t, m, divideA, "parse"); h.Mark != MarkUnknown {
			t.Errorf("parse a conflicted %s: divide × parse is marked %q, want %q", kind, h.Mark, MarkUnknown)
		}
	}
	model := sheets()
	for i, c := range model.Columns {
		if c.Name == "parse" {
			model.Columns[i] = Column{Name: "parse", Kind: Lift, Conflict: true, Corpora: []string{"csv", "sheet"}}
		}
	}
	m := NewMatrix(model)
	for _, g := range m.Rows {
		if g.Type != "CSV" && g.Type != "Sheet" {
			continue
		}
		for i, r := range g.Reach {
			if m.Columns[i].Type != "" && !r.ByType {
				t.Errorf("%s doesn't reach %s by type, though what it reaches past parse isn't known", g.Type, m.Columns[i].Type)
			}
		}
	}
	if h := hypercase(t, m, wideA, "calc"); h.Unreached != ByType {
		t.Errorf("wide × calc is unreached %q, want %q: parse doesn't run over grid", h.Unreached, ByType)
	}
}

// TestCompareDeclinedBytes: a declined reason whose bytes changed is a
// member change, though its bytes that aren't UTF-8 read alike as text.
func TestCompareDeclinedBytes(t *testing.T) {
	model := func(reason string) *Model {
		m := sheets()
		for i, s := range m.Archives[0].Sections {
			if s.Name == "perturbation/renamed/declined" {
				m.Archives[0].Sections[i] = Section{Name: s.Name, Data: base64.StdEncoding.EncodeToString([]byte(reason)), Base64: true}
			}
		}
		return m
	}
	var got []MemberChange
	for _, h := range Compare(model("starts with \xff\xfe\n"), model("starts with \xfe\n"), nil).Hypercases {
		if h.Archive == divideA && h.Test == "calc" {
			got = h.Members
		}
	}
	if len(got) != 1 || got[0].Case != "sheet/divide/perturbation/renamed" || !got[0].Declined || got[0].FromDeclined != got[0].ToDeclined {
		t.Errorf("divide × calc's changes %+v, want renamed's declined section changed, its text alike", got)
	}
}

// TestCompareNowDeclined: a perturbation that made a variant at the base
// and declines the base at the head is a member change from a case to
// declined, with the head's reason.
func TestCompareNowDeclined(t *testing.T) {
	base := sheets()
	base.Corpora[2].Rows = append(base.Corpora[2].Rows, Row{Case: "sheet/loop/perturbation/looped", Archive: loopA, Prefix: "perturbation/looped/", Kind: PerturbationVariant, Name: "looped", Properties: []Stated{}, Cells: []Cell{
		{Column: "calc", Present: true, Outcome: "accepted", State: "accepted", Expected: []string{}},
	}})
	base.Archives[1].Sections = base.Archives[1].Sections[:1]
	var got *MemberChange
	for _, h := range Compare(base, sheets(), nil).Hypercases {
		for _, m := range h.Members {
			if h.Archive == loopA && h.Test == "calc" && m.Case == "sheet/loop/perturbation/looped" {
				got = &m
			}
		}
	}
	if got == nil || got.From != StandCase || got.To != StandDeclined || got.FromOutcome != "accepted" || got.ToDeclined != "the base states dangling, which looped neither gives nor keeps" {
		t.Errorf("looped under calc: %+v, want case → declined", got)
	}
}

// TestCompareGaps: a gaps line whose text changed is a member change, on a
// cell that exists and on one it marks that doesn't, with its links; one
// whose links alone changed is none.
func TestCompareGaps(t *testing.T) {
	head := sheets()
	head.Corpora[2].Rows[2].Cells[1].Gap = Text{{Text: "resolve misses the cycle ("}, {Text: "#10", URL: "https://example.com/sheets/issues/10"}, {Text: ")"}}
	head.Corpora[1].Rows[0].Cells[2].Gap = Text{{Text: "evaluate should run on wide (#5)"}}
	got := map[string]MemberChange{}
	for _, h := range Compare(sheets(), head, nil).Hypercases {
		for _, m := range h.Members {
			got[m.Case+" "+h.Test] = m
		}
	}
	for k, want := range map[string][2]string{
		"sheet/divide/perturbation/looped resolve": {"resolve misses the cycle (#9)", "resolve misses the cycle (#10)"},
		"grid/wide evaluate":                       {"evaluate should run on wide (#4)", "evaluate should run on wide (#5)"},
	} {
		if m, ok := got[k]; !ok || !m.Gap || plainText(m.FromGap) != want[0] || plainText(m.ToGap) != want[1] {
			t.Errorf("%s: %+v, want its known gap changed from %q to %q", k, m, want[0], want[1])
		}
	}
	if m := got["sheet/divide/perturbation/looped resolve"]; len(m.ToGap) != 3 || m.ToGap[1].URL != "https://example.com/sheets/issues/10" {
		t.Errorf("looped under resolve: its gap now %+v, want it with its link", m.ToGap)
	}
	head = sheets()
	head.Corpora[2].Rows[2].Cells[1].Gap = Text{{Text: "resolve misses the cycle ("}, {Text: "#9", URL: "https://example.com/sheets/issues/9"}, {Text: ")"}}
	if ch := Compare(sheets(), head, nil); len(ch.Hypercases) != 0 {
		t.Errorf("a gaps line whose links alone changed: %+v, want no change", ch.Hypercases)
	}
}

// TestCompareDeclinedFormat: against a base from before registry format
// 10, which records no decline, a perturbation the head records as
// declined, or as missing, is no change, and neither is its reason.
func TestCompareDeclinedFormat(t *testing.T) {
	base := sheets()
	base.Format, base.Packages[0].Format = 9, 9
	if ch := Compare(base, sheets(), nil); len(ch.Hypercases)+len(ch.Gone) != 0 {
		t.Errorf("format 9 to 10, with no other change, changes %+v, want none", ch)
	}
	if ch := Compare(sheets(), base, nil); len(ch.Hypercases)+len(ch.Gone) != 0 {
		t.Errorf("format 10 to 9, with no other change, changes %+v, want none", ch)
	}
}

// TestComparePartialFormat: against a base committed partway through an
// upgrade to format 10, with another package's registry at 10 and the
// perturbations' owner's still at 9, which wrote no declined section, the
// declines the owner's update then records are no change.
func TestComparePartialFormat(t *testing.T) {
	base := sheets()
	base.Packages = []Package{{Dir: "cli", Format: 10}, {Dir: "sheets", Format: 9}}
	for i := range base.Archives {
		base.Archives[i].Sections = slices.DeleteFunc(base.Archives[i].Sections, func(s Section) bool { return strings.HasSuffix(s.Name, "/declined") })
	}
	head := sheets()
	head.Packages = []Package{{Dir: "cli", Format: 10}, {Dir: "sheets", Format: 10}}
	if ch := Compare(base, head, nil); len(ch.Hypercases)+len(ch.Gone) != 0 {
		t.Errorf("the owner's upgrade to format 10 changes %+v, want none", ch.Hypercases)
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
	for _, h := range ch.Hypercases {
		for _, m := range h.Members {
			found = found || m.From == StandMissing && m.To == StandDeclined
		}
	}
	if !found {
		t.Errorf("declined sections added at format 10 change %+v, want a perturbation missing at the base and declined at the head", ch.Hypercases)
	}
}

// TestColumnNoProbe: a column a registry declares alone with no probe is
// a lift, or a suite of a registry that records it has none; one with a
// probe, one of a registry that doesn't say, and one two registries claim
// aren't.
func TestColumnNoProbe(t *testing.T) {
	yes, no := true, false
	for _, tt := range []struct {
		col  Column
		want bool
	}{
		{Column{Kind: Lift}, true},
		{Column{Kind: Suite, Probe: &no}, true},
		{Column{Kind: Suite, Probe: &yes}, false},
		{Column{Kind: Suite}, false},
		{Column{Kind: Lift, Conflict: true}, false},
		{Column{}, false},
	} {
		if got := tt.col.NoProbe(); got != tt.want {
			t.Errorf("%+v: NoProbe %v, want %v", tt.col, got, tt.want)
		}
	}
}

// TestNewMatrixNoProbeSkipped: a cell whose outcome says skipped in a
// column with no probe is a case the run fails, not n/a; in one whose
// registry doesn't say, it is n/a.
func TestNewMatrixNoProbeSkipped(t *testing.T) {
	model := sheets()
	for i, c := range model.Corpora[2].Rows[0].Cells {
		if c.Column == "parse" {
			model.Corpora[2].Rows[0].Cells[i].State, model.Corpora[2].Rows[0].Cells[i].Detail, model.Corpora[2].Rows[0].Cells[i].Unmet = "skipped", "no formulas", true
		}
	}
	h := hypercase(t, NewMatrix(model), divideA, "parse")
	if m := h.Members[0]; m.Standing != StandCase || !m.Opens || h.NA != 0 || h.Unmet != 1 || h.Mark != MarkUnmet {
		t.Errorf("divide × parse, its base skipped under a lift: %+v, want an unmet case", h)
	}
	model = sheets()
	for i, c := range model.Corpora[2].Rows[0].Cells {
		if c.Column == "calc" {
			model.Corpora[2].Rows[0].Cells[i].State, model.Corpora[2].Rows[0].Cells[i].Detail = "skipped", "no formulas"
		}
	}
	if h := hypercase(t, NewMatrix(model), divideA, "calc"); h.Members[0].Standing != StandNA || h.NA != 1 {
		t.Errorf("divide × calc, its base skipped under a suite whose registry records no probe: %+v, want n/a", h)
	}
}

// TestNewMatrixMixedPaths: where one test of a column group records no
// paths, as a registry before format 7 doesn't, and runs over a row
// group's corpus, the group's paths from it aren't known, whatever the
// group's other tests record; where no test of the group runs over the
// corpora, the group has no path from them.
func TestNewMatrixMixedPaths(t *testing.T) {
	model := sheets()
	for i, c := range model.Columns {
		if c.Name == "resolve" {
			model.Columns[i].Corpora, model.Columns[i].Paths = []string{"csv", "sheet"}, nil
		}
	}
	model.Corpora[0].Columns = append(model.Corpora[0].Columns, "resolve")
	mx := NewMatrix(model)
	parsed := slices.IndexFunc(mx.Columns, func(g ColumnGroup) bool { return g.Type == "Parsed" })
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

// TestNewMatrixStrayGap: a gaps line in one input's archive under a test
// that doesn't run over its corpus, or that no registry lists, reaches
// that input alone; the corpus's other inputs stay unreached. The loader
// gives a column no registry lists the corpora its cells and gaps lines
// name.
func TestNewMatrixStrayGap(t *testing.T) {
	model := sheets()
	sheet := &model.Corpora[2]
	sheet.Columns = append(sheet.Columns, "import")
	sheet.Rows[0].Cells = append(sheet.Rows[0].Cells, Cell{Column: "import", Gap: Text{{Text: "import should read a sheet too (#7)"}}, Codes: []string{}, Expected: []string{}, Files: []string{}, Product: []string{}})
	mx := NewMatrix(model)
	if h := hypercase(t, mx, divideA, "import"); h.Unreached != "" || h.Members[0].Standing != StandNoOutcome || h.Members[0].Reason != "import should read a sheet too (#7)" {
		t.Errorf("divide × import: %+v, want reached, its base with no outcome and the known gap", h)
	}
	for _, a := range []string{loopA, emptyA} {
		if h := hypercase(t, mx, a, "import"); h.Unreached != ByType {
			t.Errorf("%s × import: unreached %q, want %q", a, h.Unreached, ByType)
		}
	}

	model = sheets()
	model.Columns = append(model.Columns, Column{Name: "evalute", Corpora: []string{"sheet"}})
	sheet = &model.Corpora[2]
	sheet.Columns = append(sheet.Columns, "evalute")
	sheet.Rows[0].Cells = append(sheet.Rows[0].Cells, Cell{Column: "evalute", Gap: Text{{Text: "a mistyped test"}}, Codes: []string{}, Expected: []string{}, Files: []string{}, Product: []string{}})
	mx = NewMatrix(model)
	// It runs over no corpus, so it has no path from one, known or not.
	if h := hypercase(t, mx, divideA, "evalute"); h.Unreached != "" || h.Members[0].Standing != StandNoOutcome || h.Paths == nil || len(h.Paths) != 0 {
		t.Errorf("divide × evalute: %+v, want reached, its base with no outcome, and no path", h)
	}
	gi := slices.IndexFunc(mx.Columns, func(g ColumnGroup) bool {
		return slices.ContainsFunc(g.Tests, func(t Test) bool { return t.Name == "evalute" })
	})
	ri := slices.IndexFunc(mx.Rows, func(g RowGroup) bool { return g.Type == "Sheet" })
	if r := mx.Rows[ri].Reach[gi]; r.Paths == nil || len(r.Paths) != 0 {
		t.Errorf("the Sheet group's reach of evalute's group: %+v, want no path", r)
	}
	for _, a := range []string{loopA, emptyA} {
		if h := hypercase(t, mx, a, "evalute"); h.Unreached != NotRun {
			t.Errorf("%s × evalute: unreached %q, want %q", a, h.Unreached, NotRun)
		}
	}
}

// TestNewMatrixOpens: a page opens a case's cell, one the probe skipped,
// and a stopped one that a gaps line marks or that holds files, each
// apart; other stopped cells show as one.
func TestNewMatrixOpens(t *testing.T) {
	model := sheets()
	sheet := &model.Corpora[2]
	for i, c := range sheet.Rows[0].Cells {
		if c.Column == "format" {
			sheet.Rows[0].Cells[i].Gap, sheet.Rows[0].Cells[i].Frozen = Text{{Text: "the probe should not skip divide (#9)"}}, true
		}
	}
	for i, c := range sheet.Rows[1].Cells {
		if c.Column == "evaluate" {
			sheet.Rows[1].Cells[i].Gap = Text{{Text: "evaluate should see the broken cell (#9)"}}
		}
		if c.Column == "resolve" {
			sheet.Rows[1].Cells[i].Files = []string{"stray.txt"}
		}
		if c.Column == "format" {
			sheet.Rows[1].Cells[i].Product = []string{"graph.txt"}
		}
	}
	for i, c := range sheet.Rows[2].Cells {
		if c.Column == "format" {
			sheet.Rows[2].Cells[i].State, sheet.Rows[2].Cells[i].Detail = "skipped", "no formulas"
		}
	}
	for i, c := range sheet.Rows[3].Cells {
		if c.Column == "format" {
			sheet.Rows[3].Cells[i].State, sheet.Rows[3].Cells[i].Detail = "skipped", "no formulas"
		}
	}
	for i, c := range sheet.Rows[4].Cells {
		if c.Column == "evaluate" {
			sheet.Rows[4].Cells[i].Gap = Text{{Text: "evaluate should see the empty sheet (#9)"}}
		}
	}
	mx := NewMatrix(model)
	for _, tt := range []struct {
		test  string
		i     int
		opens bool
	}{{"format", 0, true}, {"format", 1, true}, {"format", 2, true}, {"evaluate", 1, true}, {"resolve", 1, true}, {"calc", 0, true}} {
		m := hypercase(t, mx, divideA, tt.test).Members[tt.i]
		if m.Opens != tt.opens || (m.Opens && m.Key != "") || (!m.Opens && m.Key == "") {
			t.Errorf("divide × %s, variant %d: %+v, want opens %v, with a key only where it doesn't", tt.test, tt.i, m, tt.opens)
		}
	}
	if m := hypercase(t, mx, loopA, "evaluate").Members[0]; m.Standing != StandStopped || m.Opens || m.Key == "" {
		t.Errorf("loop × evaluate's base: %+v, want stopped, with a key", m)
	}
	// A hypercase of no case whose variants a page opens has no key, and
	// the standing they share, if they share one.
	if h := hypercase(t, mx, emptyA, "evaluate"); !h.Members[0].Opens || h.Key != "" || h.Standing != StandStopped || h.Reason != "parse" {
		t.Errorf("empty × evaluate, its base stopped at parse with a gaps line: %+v, want no key, and stopped at parse", h)
	}
	if h := hypercase(t, mx, loopA, "format"); h.Key != "" || h.Standing != StandNA || h.Reason != "no formulas" {
		t.Errorf("loop × format, its one variant that exists skipped: %+v, want no key, and n/a for no formulas", h)
	}
	if h := hypercase(t, mx, divideA, "format"); h.Cases != 0 || h.Key != "" || h.Standing != "" || h.Reason != "" {
		t.Errorf("divide × format, of two variants skipped and one stopped: %+v, want no case, no key, and no standing", h)
	}
}

// TestNewMatrixUnrecordedOwners: perturbations of no recorded decline
// show as one only where one owner's registry is the reason for both,
// since the page names the owner.
func TestNewMatrixUnrecordedOwners(t *testing.T) {
	for _, renamedOwner := range []string{"cli", ""} {
		model := sheets()
		model.Format = 9
		model.Packages = []Package{{Dir: "cli", Format: 9}, {Dir: "sheets", Format: 9}}
		model.Corpora[2].Perturbations[1].Owner = renamedOwner
		h := hypercase(t, NewMatrix(model), divideA, "parse")
		renamed, spill := h.Members[3], h.Members[4]
		if renamed.Standing != StandUnrecorded || spill.Standing != StandUnrecorded || renamed.Key == spill.Key {
			t.Errorf("renamed, owned by %q, and spill, by sheets: %+v and %+v, want of no recorded decline, with different keys", renamedOwner, renamed, spill)
		}
	}
	model := sheets()
	model.Format, model.Packages[0].Format = 9, 9
	if h := hypercase(t, NewMatrix(model), divideA, "parse"); h.Members[3].Key != h.Members[4].Key {
		t.Errorf("renamed and spill, both owned by sheets: keys %q and %q, want one", h.Members[3].Key, h.Members[4].Key)
	}
}

// TestNewMatrixPartialPaths: a test over two corpora that records a path
// from one alone leaves its paths from the other unknown, for its row
// group and for its hypercases there.
func TestNewMatrixPartialPaths(t *testing.T) {
	model := sheets()
	for i, c := range model.Columns {
		if c.Name == "resolve" {
			model.Columns[i].Corpora = []string{"csv", "sheet"}
			model.Columns[i].Paths = []Path{{Corpus: "csv", Lifts: []string{"parse", "import"}}}
		}
	}
	model.Corpora[0].Columns = append(model.Corpora[0].Columns, "resolve")
	mx := NewMatrix(model)
	parsed := slices.IndexFunc(mx.Columns, func(g ColumnGroup) bool { return g.Type == "Parsed" })
	for _, g := range mx.Rows {
		if g.Type == "Sheet" && g.Reach[parsed].Paths != nil {
			t.Errorf("Sheet's paths to Parsed %v, want nil: resolve runs over sheet and records no path from it", g.Reach[parsed].Paths)
		}
	}
	if h := hypercase(t, mx, divideA, "resolve"); h.Paths != nil {
		t.Errorf("divide × resolve's paths %#v, want nil", h.Paths)
	}
	if h := hypercase(t, mx, pricesA, "resolve"); len(h.Paths) != 1 {
		t.Errorf("prices × resolve's paths %#v, want its one", h.Paths)
	}
}

// TestNewMatrixConflictTypeless: a column two registries claim over one
// corpus with no type leaves what another such corpus reaches known.
func TestNewMatrixConflictTypeless(t *testing.T) {
	m := &Model{
		Types: []Type{{ID: "Sheet", Corpus: "sheet"}},
		Columns: []Column{
			{Name: "calc", Kind: Suite, Consumes: "Sheet", Corpora: []string{"sheet"}},
			{Name: "dup", Kind: Suite, Conflict: true, Corpora: []string{"z1"}},
		},
		Corpora: []Corpus{
			{Name: "sheet", Type: "Sheet", Columns: []string{"calc"}, Rows: []Row{{Case: "sheet/a", Archive: "testdata/sheet/a.txtar", Kind: Base}}},
			{Name: "z1", Columns: []string{"dup"}, Rows: []Row{{Case: "z1/b", Archive: "testdata/z1/b.txtar", Kind: Base}}},
			{Name: "z2", Rows: []Row{{Case: "z2/c", Archive: "testdata/z2/c.txtar", Kind: Base}}},
		},
	}
	mx := NewMatrix(m)
	for archive, want := range map[string]string{"testdata/z1/b.txtar": NotRun, "testdata/z2/c.txtar": ByType} {
		if got := hypercase(t, mx, archive, "calc").Unreached; got != want {
			t.Errorf("%s × calc: unreached %q, want %q", archive, got, want)
		}
	}
}

// TestCompareGoneTests: the tests only the base has are by name, whatever
// their order in its matrix, each with the type it consumes there.
func TestCompareGoneTests(t *testing.T) {
	head := sheets()
	head.Columns = slices.DeleteFunc(head.Columns, func(c Column) bool { return c.Name == "gridparse" || c.Name == "evaluate" })
	for i := range head.Corpora {
		head.Corpora[i].Columns = slices.DeleteFunc(head.Corpora[i].Columns, func(c string) bool { return c == "gridparse" || c == "evaluate" })
	}
	if got, want := Compare(sheets(), head, nil).Tests, []GoneTest{{Name: "evaluate", Type: "Graph"}, {Name: "gridparse", Type: "Grid"}}; !reflect.DeepEqual(got, want) {
		t.Errorf("tests only the base has %v, want %v", got, want)
	}
}

// TestNewMatrixUndeclaredMark: a case under a column no registry lists,
// which expects nothing, isn't known to meet its expectation.
func TestNewMatrixUndeclaredMark(t *testing.T) {
	model := sheets()
	model.Columns = append(model.Columns, Column{Name: "ghost", Corpora: []string{"csv"}})
	model.Corpora[0].Columns = append(model.Corpora[0].Columns, "ghost")
	model.Corpora[0].Rows[0].Cells = append(model.Corpora[0].Rows[0].Cells, Cell{Column: "ghost", Present: true, Outcome: "rejected", State: "rejected", Expected: []string{}, Files: []string{}, Product: []string{}})
	if h := hypercase(t, NewMatrix(model), pricesA, "ghost"); h.Cases != 1 || h.Mark != MarkUnknown {
		t.Errorf("prices × ghost: %d cases, marked %q, want 1, %q", h.Cases, h.Mark, MarkUnknown)
	}
}
