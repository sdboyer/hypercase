package view

import (
	"reflect"
	"testing"
)

// sheets is a model of a small sheets corpus: parse, a lift, then
// evaluate and format, two suites, over testdata/sheet/; looped gives
// circular and keeps nothing, renamed keeps circular and has a probe, and
// spill has neither and makes no variant; and a second corpus, grid,
// whose lift gridparse reaches the type evaluate consumes.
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
	path := func(corpus string, lifts ...string) []Path { return []Path{{Corpus: corpus, Lifts: lifts}} }
	return &Model{
		Columns: []Column{
			{Name: "evaluate", Kind: Suite, Paths: append(path("sheet", "parse"), path("grid", "gridparse")...)},
			{Name: "format", Kind: Suite, Paths: path("sheet", "parse")},
			{Name: "gridparse", Kind: Lift, Paths: path("grid")},
			{Name: "parse", Kind: Lift, Paths: path("sheet")},
		},
		Corpora: []Corpus{
			{
				Name: "sheet",
				Perturbations: []Perturbation{
					{Name: "looped", Gives: []string{"circular"}, Keeps: []string{}},
					{Name: "renamed", Gives: []string{}, Keeps: []string{"circular"}, Probe: true},
					{Name: "spill", Gives: []string{}, Keeps: []string{"dangling"}},
				},
				Columns: []string{"parse", "evaluate", "format"},
				Rows: []Row{
					{Case: "sheet/divide", Archive: "testdata/sheet/divide.txtar", Kind: Base, Properties: []Stated{}, Cells: []Cell{
						cell("parse", "accepted", ""), cell("evaluate", "accepted", ""), cell("format", "skipped", "no formulas"),
					}},
					{Case: "sheet/divide/variant/broken", Archive: "testdata/sheet/divide.txtar", Prefix: "variant/broken/", Kind: HandVariant, Name: "broken", Properties: []Stated{{Name: "malformed"}}, Cells: []Cell{
						expect(cell("parse", "rejected", ""), "malformed"), cell("evaluate", "stopped", "parse"), cell("format", "stopped", "parse"),
					}},
					{Case: "sheet/divide/perturbation/looped", Archive: "testdata/sheet/divide.txtar", Prefix: "perturbation/looped/", Kind: PerturbationVariant, Name: "looped", Properties: []Stated{{Name: "circular", How: "given"}}, Cells: []Cell{
						cell("parse", "accepted", ""), frozen(cell("evaluate", "accepted", ""), "evaluate misses the cycle (#9)"), withFiles(cell("format", "accepted", ""), "formulas.txt"),
					}},
					{Case: "sheet/loop", Archive: "testdata/sheet/loop.txtar", Kind: Base, Properties: []Stated{{Name: "circular"}, {Name: "dangling"}}, Cells: []Cell{
						cell("parse", "accepted", ""), unmet(expect(cell("evaluate", "accepted", ""), "circular")), cell("format", "panicked", ""),
					}},
					{Case: "sheet/empty", Archive: "testdata/sheet/empty.txtar", Kind: Base, Properties: []Stated{{Name: "malformed"}}, Cells: []Cell{
						expect(cell("parse", "rejected", ""), "malformed"), cell("evaluate", "stopped", "parse"), cell("format", "stopped", "parse"),
					}},
				},
			},
			{
				Name:    "grid",
				Columns: []string{"gridparse", "evaluate"},
				Rows: []Row{
					{Case: "grid/wide", Archive: "testdata/grid/wide.txtar", Kind: Base, Properties: []Stated{}, Cells: []Cell{
						cell("gridparse", "accepted", ""), cell("evaluate", "accepted", ""),
					}},
				},
			},
		},
		Archives: []Archive{
			{Path: "testdata/sheet/divide.txtar", Sections: []Section{{Name: "perturbation/looped/out/format/formulas.txt", Data: "A1 =B1/C1\n"}}},
		},
	}
}

// TestNewMatrix: a row for each archive's base, with its siblings; a
// hypercase for each test its corpus reaches, holding only the cases its
// test ran, with the siblings it skipped and those a lift cut apart; the
// perturbations that made no variant, and why; and every test once, in the
// corpora's order.
func TestNewMatrix(t *testing.T) {
	m := NewMatrix(sheets())
	if want := []string{"parse", "evaluate", "format", "gridparse"}; !reflect.DeepEqual(m.Tests, want) {
		t.Errorf("tests %v, want %v", m.Tests, want)
	}
	if len(m.Blocks) != 2 || m.Blocks[0].Corpus != "sheet" || m.Blocks[1].Corpus != "grid" {
		t.Fatalf("blocks %+v, want sheet then grid", m.Blocks)
	}
	if want := []string{"gridparse", "evaluate"}; !reflect.DeepEqual(m.Blocks[1].Reaches, want) {
		t.Errorf("grid reaches %v, want %v", m.Blocks[1].Reaches, want)
	}
	sheet := m.Blocks[0]
	if len(sheet.Inputs) != 3 {
		t.Fatalf("%d inputs in sheet, want 3: one per archive", len(sheet.Inputs))
	}
	divide := sheet.Inputs[0]
	if divide.Name != "divide" || !reflect.DeepEqual(divide.Siblings, []string{"sheet/divide", "sheet/divide/variant/broken", "sheet/divide/perturbation/looped"}) {
		t.Errorf("divide is %q with siblings %v", divide.Name, divide.Siblings)
	}
	wantDeclined := []Declined{{Perturbation: "renamed", By: ByProbe}, {Perturbation: "spill", By: Unexplained}}
	if !reflect.DeepEqual(divide.Declined, wantDeclined) {
		t.Errorf("divide's declined %+v, want %+v", divide.Declined, wantDeclined)
	}
	loop := sheet.Inputs[1]
	wantDeclined = []Declined{{Perturbation: "looped", By: ByGate, Names: []string{"dangling"}}, {Perturbation: "renamed", By: ByGate, Names: []string{"dangling"}}, {Perturbation: "spill", By: ByGate, Names: []string{"circular"}}}
	if !reflect.DeepEqual(loop.Declined, wantDeclined) {
		t.Errorf("loop's declined %+v, want %+v: the gate names each property it neither gives nor keeps, and decides before the probe", loop.Declined, wantDeclined)
	}

	for _, tt := range []struct {
		input, test string
		want        Hypercase
	}{
		{"divide", "parse", Hypercase{Test: "parse", Paths: []Path{{Corpus: "sheet"}},
			Cases: []string{"sheet/divide", "sheet/divide/variant/broken", "sheet/divide/perturbation/looped"}, NA: []string{}, Cut: []Cut{}, NoOutcome: []string{}, Mark: MarkMet}},
		{"divide", "evaluate", Hypercase{Test: "evaluate", Paths: []Path{{Corpus: "sheet", Lifts: []string{"parse"}}},
			Cases: []string{"sheet/divide", "sheet/divide/perturbation/looped"}, NA: []string{}, Cut: []Cut{{Case: "sheet/divide/variant/broken", Lift: "parse"}}, NoOutcome: []string{}, Mark: MarkFrozen, Frozen: 1}},
		{"divide", "format", Hypercase{Test: "format", Paths: []Path{{Corpus: "sheet", Lifts: []string{"parse"}}},
			Cases: []string{"sheet/divide/perturbation/looped"}, NA: []string{"sheet/divide"}, Cut: []Cut{{Case: "sheet/divide/variant/broken", Lift: "parse"}}, NoOutcome: []string{}, Mark: MarkMet}},
		{"loop", "evaluate", Hypercase{Test: "evaluate", Paths: []Path{{Corpus: "sheet", Lifts: []string{"parse"}}},
			Cases: []string{"sheet/loop"}, NA: []string{}, Cut: []Cut{}, NoOutcome: []string{}, Mark: MarkUnmet, Unmet: 1}},
		{"loop", "format", Hypercase{Test: "format", Paths: []Path{{Corpus: "sheet", Lifts: []string{"parse"}}},
			Cases: []string{"sheet/loop"}, NA: []string{}, Cut: []Cut{}, NoOutcome: []string{}, Mark: MarkUnmet, Unmet: 1}},
		{"empty", "evaluate", Hypercase{Test: "evaluate", Paths: []Path{{Corpus: "sheet", Lifts: []string{"parse"}}},
			Cases: []string{}, NA: []string{}, Cut: []Cut{{Case: "sheet/empty", Lift: "parse"}}, NoOutcome: []string{}}},
	} {
		var got *Hypercase
		for _, in := range sheet.Inputs {
			if in.Name != tt.input {
				continue
			}
			for i := range in.Hypercases {
				if in.Hypercases[i].Test == tt.test {
					got = &in.Hypercases[i]
				}
			}
		}
		if got == nil {
			t.Errorf("%s has no hypercase under %s", tt.input, tt.test)
			continue
		}
		if !reflect.DeepEqual(*got, tt.want) {
			t.Errorf("%s × %s:\n got %+v\nwant %+v", tt.input, tt.test, *got, tt.want)
		}
	}
	grid := m.Blocks[1].Inputs[0].Hypercases[1]
	if want := []Path{{Corpus: "grid", Lifts: []string{"gridparse"}}}; grid.Test != "evaluate" || !reflect.DeepEqual(grid.Paths, want) {
		t.Errorf("wide × %s has paths %v, want only the grid corpus's, %v", grid.Test, grid.Paths, want)
	}
}

// TestNewMatrixNoPaths: a test no registry alone declares has no paths
// recorded, and its hypercases have nil ones, apart from a declared test
// that has no path from their corpus.
func TestNewMatrixNoPaths(t *testing.T) {
	model := sheets()
	for i := range model.Columns {
		model.Columns[i].Paths = nil
	}
	h := NewMatrix(model).Blocks[0].Inputs[0].Hypercases[1]
	if h.Paths != nil {
		t.Errorf("%s's paths %v without recorded paths, want nil", h.Test, h.Paths)
	}
}

// TestCompare: a sibling that appears, one a lift now cuts, an outcome,
// an expectation, a known gap and a file's bytes that change are each a
// member change of their hypercase, and a hypercase with none isn't
// listed; an input and a test only the base has are named.
func TestCompare(t *testing.T) {
	base, head := sheets(), sheets()
	sheet := &head.Corpora[0]
	// A new hand-written variant of divide.
	sheet.Rows = append(sheet.Rows[:2:2], append([]Row{{Case: "sheet/divide/variant/wide", Archive: "testdata/sheet/divide.txtar", Prefix: "variant/wide/", Kind: HandVariant, Name: "wide", Properties: []Stated{}, Cells: []Cell{
		{Column: "parse", Present: true, Outcome: "accepted", State: "accepted", Expected: []string{}},
		{Column: "evaluate", Present: true, Outcome: "accepted", State: "accepted", Expected: []string{}},
		{Column: "format", Present: true, Outcome: "accepted", State: "accepted", Expected: []string{}},
	}}}, sheet.Rows[2:]...)...)
	looped := &sheet.Rows[3]
	looped.Cells[1].Frozen, looped.Cells[1].Gap = false, nil                                                                // evaluate's gap goes
	looped.Cells[0] = Cell{Column: "parse", Present: true, Outcome: "rejected P1", State: "rejected", Expected: []string{}} // parse now rejects it
	looped.Cells[1] = Cell{Column: "evaluate", Present: true, Outcome: "stopped parse", State: "stopped", Detail: "parse", Expected: []string{}}
	loop := &sheet.Rows[4]
	loop.Cells[1].Expected = []string{}
	loop.Cells[1].Unmet = false
	head.Archives[0].Sections[0].Data = "A1 =B1/C1 \n"
	head.Archives = append(head.Archives, Archive{Path: "testdata/sheet/loop.txtar", Sections: []Section{{Name: "out/parse/inputs", Data: "1-2\n"}}})
	// empty goes, and so does gridparse's corpus.
	sheet.Rows = sheet.Rows[:5]
	head.Corpora = head.Corpora[:1]
	head.Columns = head.Columns[:2]
	head.Columns = append(head.Columns, base.Columns[3])

	ch := Compare(base, head)
	if want := []string{"testdata/sheet/empty.txtar", "testdata/grid/wide.txtar"}; !reflect.DeepEqual(ch.Inputs, want) {
		t.Errorf("inputs only the base has %v, want %v", ch.Inputs, want)
	}
	if want := []string{"gridparse"}; !reflect.DeepEqual(ch.Tests, want) {
		t.Errorf("tests only the base has %v, want %v", ch.Tests, want)
	}
	got := map[[2]string][]MemberChange{}
	for _, h := range ch.Hypercases {
		got[[2]string{h.Archive, h.Test}] = h.Members
	}
	member := func(archive, test, sibling string) *MemberChange {
		for _, m := range got[[2]string{archive, test}] {
			if m.Case == sibling {
				return &m
			}
		}
		return nil
	}
	const divide, loopA = "testdata/sheet/divide.txtar", "testdata/sheet/loop.txtar"
	if m := member(divide, "evaluate", "sheet/divide/variant/wide"); m == nil || m.From != StandNone || m.To != StandCase || m.ToOutcome != "accepted" {
		t.Errorf("the new variant under evaluate: %+v, want none → case, accepted", m)
	}
	if m := member(divide, "evaluate", "sheet/divide/perturbation/looped"); m == nil || m.From != StandCase || m.To != StandCut || !m.Gap || m.FromGap == "" || m.ToGap != "" {
		t.Errorf("looped under evaluate: %+v, want case → cut, its gap gone", m)
	}
	if m := member(divide, "parse", "sheet/divide/perturbation/looped"); m == nil || m.FromOutcome != "accepted" || m.ToOutcome != "rejected P1" || m.From != StandCase || m.To != StandCase {
		t.Errorf("looped under parse: %+v, want accepted → rejected P1", m)
	}
	if m := member(divide, "format", "sheet/divide/perturbation/looped"); m == nil || !reflect.DeepEqual(m.Files, []string{"perturbation/looped/out/format/formulas.txt"}) {
		t.Errorf("looped under format: %+v, want its formulas.txt changed", m)
	}
	if m := member(loopA, "evaluate", "sheet/loop"); m == nil || !m.Expected || !reflect.DeepEqual(m.FromExpected, []string{"circular"}) || len(m.ToExpected) != 0 {
		t.Errorf("loop under evaluate: %+v, want its expectation changed from circular to nothing", m)
	}
	if m := member("testdata/sheet/empty.txtar", "parse", "sheet/empty"); m == nil || m.From != StandCase || m.To != StandNone {
		t.Errorf("empty under parse: %+v, want case → none", m)
	}
	if m := member(loopA, "parse", "sheet/loop"); m == nil || !m.Inputs || len(m.Files) != 0 || m.FromOutcome != m.ToOutcome {
		t.Errorf("loop under parse: %+v, want only its inputs file changed", m)
	}
	if _, ok := got[[2]string{loopA, "format"}]; ok {
		t.Errorf("loop × format is listed, though nothing in it changed: %+v", got[[2]string{loopA, "format"}])
	}
	if same := Compare(base, sheets()); len(same.Hypercases)+len(same.Inputs)+len(same.Tests) != 0 {
		t.Errorf("a revision compared with itself changes %+v", same)
	}
}
