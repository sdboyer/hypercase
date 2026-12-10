package report

import (
	"fmt"
	"maps"
	"slices"
	"strings"
	"testing"
	"testing/fstest"

	"github.com/sdboyer/hypercase/archive"
	"github.com/sdboyer/hypercase/internal/registry"
	"github.com/sdboyer/hypercase/internal/view"
)

// endStateColumns are columns of each kind a model holds: declared, as a
// suite or a lift, with or without error.txt among its outputs, with paths
// that hold lifts, paths that hold none, or none recorded, and, for a
// suite, with a probe or without one; claimed by two registries; and named
// only by cells.
func endStateColumns() []view.Column {
	var cols []view.Column
	for _, kind := range []struct {
		kind     string
		conflict bool
	}{{view.Suite, false}, {view.Lift, false}, {view.Suite, true}, {"", false}} {
		for _, outputs := range [][]view.Output{nil, {{Pattern: "error.txt"}}, {{Pattern: "*.txt"}}, {{Pattern: "values.txt"}}} {
			for _, paths := range [][]view.Path{nil, {{Corpus: "a", Lifts: []string{}}}, {{Corpus: "a", Lifts: []string{"r", "q", "p"}}, {Corpus: "b", Lifts: []string{"p"}}}} {
				probes := []*bool{nil}
				if kind.kind == view.Suite && !kind.conflict {
					probes = []*bool{new(true), new(false)}
				}
				for _, probe := range probes {
					cols = append(cols, view.Column{Name: "c", Kind: kind.kind, Conflict: kind.conflict, Outputs: outputs, Paths: paths, Probe: probe})
				}
			}
		}
	}
	return cols
}

// endStateCells are one case of each outcome a test's cases take: each
// state, passed and failed with no code, one and two, stopped at a lift on
// a path and by one on none, and passed with no code and with one twice
// over.
var endStateCells = []view.Cell{
	{State: archive.Passed},
	{State: archive.Passed},
	{State: archive.Passed, Codes: []string{"S1"}},
	{State: archive.Passed, Codes: []string{"S1"}},
	{State: archive.Failed, Codes: []string{"S1", "S2"}},
	{State: archive.Failed, Codes: []string{}},
	{State: archive.Stopped, Codes: []string{}, Detail: "p"},
	{State: archive.Stopped, Codes: []string{}, Detail: "z"},
	{State: archive.Skipped, Codes: []string{}, Detail: "no formulas"},
	{State: archive.Panicked, Codes: []string{}},
}

// TestEndStatesGenerated: over each test of endStateColumns, whether its
// project supplies codes or not, and each subset of endStateCells, every
// case reaches exactly one end state, which counts exactly the cases that
// reach it, and no two end states are one; the states come in the order
// archive.States gives; every state the test's declaration predicts is
// listed, reached or not, on the basis the declaration gives it; and every
// state a case reaches that it doesn't is unpredicted, or, for a test no
// registry alone declares, reached.
func TestEndStatesGenerated(t *testing.T) {
	t.Parallel()
	order := archive.States
	key := func(es view.EndState) string {
		return fmt.Sprintf("%s %q %s", es.State, es.Codes, es.Lift)
	}
	reaches := func(es view.EndState, cell view.Cell) bool {
		return es.State == cell.State &&
			strings.Join(es.Codes, " ") == strings.Join(cell.Codes, " ") &&
			(cell.State != archive.Stopped || es.Lift == cell.Detail)
	}
	for _, c := range endStateColumns() {
		declared := c.Kind != "" && !c.Conflict
		declaresError := slices.ContainsFunc(c.Outputs, func(o view.Output) bool { return o.Pattern == "error.txt" || o.Pattern == "*.txt" })
		var onPaths []string
		for _, p := range c.Paths {
			onPaths = append(onPaths, p.Lifts...)
		}
		// predicted is the basis the declaration gives each state it
		// predicts, by key, whether a cell reaches it or not.
		predicted := func(codes bool) map[string]string {
			m := map[string]string{}
			if !declared {
				return m
			}
			m[key(view.EndState{State: archive.Passed})] = view.Possible
			m[key(view.EndState{State: archive.Failed})] = view.Possible
			m[key(view.EndState{State: archive.Panicked})] = view.Possible
			for _, l := range onPaths {
				m[key(view.EndState{State: archive.Stopped, Lift: l})] = view.Possible
			}
			if c.Kind == view.Suite && *c.Probe {
				m[key(view.EndState{State: archive.Skipped})] = view.Possible
			}
			return m
		}
		// basis is the basis of a state some cell reaches that the
		// declaration doesn't list whatever the cells.
		basis := func(es view.EndState, codes bool) string {
			switch {
			case !declared:
				return view.Reached
			case (es.State == archive.Passed || es.State == archive.Failed) && len(es.Codes) > 0 && declaresError && codes:
				return view.Reached // a set of codes, which no registry lists
			}
			return view.Unpredicted
		}
		for _, codes := range []bool{false, true} {
			for subset := range 1 << len(endStateCells) {
				var cells []view.Cell
				for i, cell := range endStateCells {
					if subset&(1<<i) != 0 {
						cells = append(cells, cell)
					}
				}
				name := fmt.Sprintf("column %+v, codes %v, cells %v", c, codes, cells)
				got := endStates(&c, cells, codes)
				for _, cell := range cells {
					if n := len(slices.DeleteFunc(slices.Clone(got), func(es view.EndState) bool { return !reaches(es, cell) })); n != 1 {
						t.Fatalf("%s: the cell %+v reaches %d end states of %+v", name, cell, n, got)
					}
				}
				want := predicted(codes)
				seen := map[string]bool{}
				for i, es := range got {
					k := key(es)
					if seen[k] {
						t.Fatalf("%s: %s is listed twice: %+v", name, k, got)
					}
					seen[k] = true
					n := 0
					for _, cell := range cells {
						if reaches(es, cell) {
							n++
						}
					}
					if es.Cells != n {
						t.Fatalf("%s: %s counts %d cells, and %d reach it", name, k, es.Cells, n)
					}
					if i > 0 && slices.Index(order, es.State) < slices.Index(order, got[i-1].State) {
						t.Fatalf("%s: %s comes after %s", name, es.State, got[i-1].State)
					}
					b, ok := want[k]
					if !ok {
						b = basis(es, codes)
						if n == 0 {
							t.Fatalf("%s: %s, which the column doesn't predict, is listed with no cell", name, k)
						}
					}
					if es.Basis != b {
						t.Fatalf("%s: %s's basis is %s, want %s", name, k, es.Basis, b)
					}
				}
				for k := range want {
					if !seen[k] {
						t.Fatalf("%s: %s, which the column predicts, isn't listed: %+v", name, k, got)
					}
				}
			}
		}
	}
}

// TestConflictKind: a column two registries claim takes its kind from
// the first claim, a suite or a lift its registry owns, not from a lift
// that registry only uses.
func TestConflictKind(t *testing.T) {
	sheet := []string{"sheet"}
	paths := []registry.Path{{Corpus: "sheet"}}
	lift := func(name string, owned bool) registry.Lift {
		return registry.Lift{Name: name, Description: "Lifts.", Input: "a.In", Product: "a.Out", Owned: owned, Corpora: sheet, Paths: paths}
	}
	suite := func(name string) registry.Suite {
		return registry.Suite{Name: name, Description: "Runs.", Consumes: registry.RawInput, Corpora: sheet, Paths: paths, Probe: new(true)}
	}
	a := &registry.Registry{
		Format: registry.Format,
		Types:  []registry.Type{{Dir: "sheet", Description: "A sheet."}},
		Lifts:  []registry.Lift{lift("mixed", false), lift("lifted", true)},
		Suites: []registry.Suite{suite("mixed")},
	}
	b := &registry.Registry{
		Format: registry.Format,
		Types:  []registry.Type{{Dir: "sheet", Description: "A sheet."}},
		Lifts:  []registry.Lift{lift("mixed", true)},
		Suites: []registry.Suite{suite("lifted")},
	}
	regs := []found{{path: "a/testdata/hypercase.json", reg: a}, {path: "b/testdata/hypercase.json", reg: b}}
	tree := fstest.MapFS{"testdata/sheet/x.txtar": {Data: []byte("A sheet.\n-- in/sheet/A1 --\n1\n")}}
	s, err := load(command, true, Rev{Name: "a"}, tree, ".", regs)
	if err != nil {
		t.Fatal(err)
	}
	cols, _ := viewColumns(s, regs, func(string) view.Text { return nil })
	for name, want := range map[string]string{"mixed": view.Suite, "lifted": view.Lift} {
		if c := cols[name]; !c.Conflict || c.Kind != want {
			t.Errorf("%s: conflict %v, kind %s; want in conflict, a %s", name, c.Conflict, c.Kind, want)
		}
	}
}

// TestViewMisplacedGaps: a gaps line that marks a case that ran nothing,
// one the probe skipped or one where lifting stopped, is misplaced, not a
// known gap: its cell is misplaced and not frozen, and the model has a
// problem of it, at the line, saying why the case ran nothing. One that
// marks a case its test failed on freezes it.
func TestViewMisplacedGaps(t *testing.T) {
	sheet := []string{"sheet"}
	suite := func(name string, lifts ...string) registry.Suite {
		return registry.Suite{Name: name, Description: "Runs.", Consumes: "a.Parsed", Corpora: sheet, Paths: []registry.Path{{Corpus: "sheet", Lifts: lifts}}, Probe: new(true)}
	}
	reg := &registry.Registry{
		Format: registry.Format,
		Types:  []registry.Type{{Dir: "sheet", Description: "A sheet.", GoType: "a.Sheet"}},
		Lifts:  []registry.Lift{{Name: "parse", Description: "Parses.", Input: "a.Sheet", Product: "a.Parsed", Owned: true, Corpora: sheet, Paths: []registry.Path{{Corpus: "sheet"}}}},
		Suites: []registry.Suite{suite("calc", "parse"), suite("format", "parse"), suite("evaluate", "parse")},
	}
	regs := []found{{path: "testdata/hypercase.json", reg: reg}}
	const x = "A sheet.\n-- in/sheet/A1 --\n1\n" +
		"-- gaps --\ncalc calc should take a sheet with no formulas\nformat format should run where parse fails\nevaluate evaluate is wrong\n" +
		"-- out/calc/outcome --\nskipped no formulas\n" +
		"-- out/evaluate/failure --\nwrong\n-- out/evaluate/inputs --\n-- out/evaluate/outcome --\nfailed\n" +
		"-- out/format/outcome --\nstopped parse\n"
	s, err := load(viewCommand, false, Rev{Name: "a"}, fstest.MapFS{"testdata/sheet/x.txtar": {Data: []byte(x)}}, ".", regs)
	if err != nil {
		t.Fatal(err)
	}
	m := newModel(s, regs, s.linker())
	want := map[string][2]bool{"calc": {true, false}, "format": {true, false}, "evaluate": {false, true}} // misplaced, frozen
	for _, c := range m.Corpora[0].Rows[0].Cells {
		if w := want[c.Column]; c.Misplaced != w[0] || c.Frozen != w[1] {
			t.Errorf("%s: misplaced %v, frozen %v; want %v, %v", c.Column, c.Misplaced, c.Frozen, w[0], w[1])
		}
	}
	for _, p := range []view.Problem{
		{Where: "testdata/sheet/x.txtar, gaps, line 1", Msg: "the line marks sheet/x under calc, and calc's probe skipped it: no formulas, so the case ran nothing. A gaps line marks a case whose test fails, so the run refuses this one."},
		{Where: "testdata/sheet/x.txtar, gaps, line 2", Msg: "the line marks sheet/x under format, and lifting stopped at parse, so the case ran nothing. A gaps line marks a case whose test fails, so the run refuses this one."},
	} {
		if !slices.Contains(m.Problems, p) {
			t.Errorf("no problem %+v among %+v", p, m.Problems)
		}
	}
	for _, p := range m.Problems {
		if strings.Contains(p.Where, "line 3") {
			t.Errorf("a problem of the line on a case that ran: %+v", p)
		}
	}
}

// TestSnapshotNoProbe: a column skips nothing where one registry alone
// claims it with no probe, as a lift or as a suite whose registry records
// none, or where it is a lift no registry owns; not where two registries
// claim it, the first claim has a probe, or no registry declares it.
func TestSnapshotNoProbe(t *testing.T) {
	s := &snapshot{
		columns: map[string]*column{
			"lift":     {noProbe: true, registries: []string{"a"}},
			"probed":   {registries: []string{"a"}},
			"conflict": {noProbe: true, conflict: true, registries: []string{"a", "b"}},
		},
		usedLifts: map[string]bool{"used": true},
	}
	for name, want := range map[string]bool{"lift": true, "probed": false, "conflict": false, "used": true, "nobody": false} {
		if got := s.noProbe(name); got != want {
			t.Errorf("noProbe(%q) = %v, want %v", name, got, want)
		}
	}
	skipped := &cellAt{known: true, outcome: archive.Outcome{State: archive.Skipped}}
	if !s.runs(cellKey{column: "lift"}, skipped) || s.runs(cellKey{column: "probed"}, skipped) {
		t.Error("a skipped cell runs in a column that skips nothing alone")
	}
}

// TestNoProbeAgrees: the loader's rule of which columns skip nothing,
// which decides the files and inputs maps of a skipped cell, and the
// model's, Column.NoProbe, which decides whether the run fails it as a case,
// agree on every column, over registries that declare it as an owned
// lift, a lift packages only use, a suite with a probe and one with none,
// alone or claimed by two, a suite that another registry uses as a lift,
// and over a column only a cell names.
func TestNoProbeAgrees(t *testing.T) {
	sheet := []string{"sheet"}
	paths := []registry.Path{{Corpus: "sheet"}}
	lift := func(name string, owned bool) registry.Lift {
		return registry.Lift{Name: name, Description: "Lifts.", Input: "a.In", Product: "a.Out", Owned: owned, Corpora: sheet, Paths: paths}
	}
	suite := func(name string, probe *bool) registry.Suite {
		return registry.Suite{Name: name, Description: "Runs.", Consumes: registry.RawInput, Corpora: sheet, Paths: paths, Probe: probe}
	}
	a := &registry.Registry{
		Format: registry.Format,
		Types:  []registry.Type{{Dir: "sheet", Description: "A sheet."}},
		Lifts:  []registry.Lift{lift("owned", true), lift("used", false), lift("both", true), lift("twice", true), lift("ownedused", true), lift("usedtwice", false)},
		Suites: []registry.Suite{suite("probed", new(true)), suite("unprobed", new(false)), suite("claimed", new(false)), suite("suiteused", new(true)), suite("suiteusedopen", new(false))},
	}
	b := &registry.Registry{
		Format: registry.Format,
		Types:  []registry.Type{{Dir: "sheet", Description: "A sheet."}},
		Lifts:  []registry.Lift{lift("twice", true), lift("ownedused", false), lift("usedtwice", false), lift("suiteused", false), lift("suiteusedopen", false)},
		Suites: []registry.Suite{suite("both", new(false)), suite("claimed", new(false))},
	}
	regs := []found{{path: "a/testdata/hypercase.json", reg: a}, {path: "b/testdata/hypercase.json", reg: b}}
	tree := fstest.MapFS{"testdata/sheet/x.txtar": {Data: []byte("A sheet.\n-- in/sheet/A1 --\n1\n-- out/stray/outcome --\nskipped no formulas\n")}}
	s, err := load(command, true, Rev{Name: "a"}, tree, ".", regs)
	if err != nil {
		t.Fatal(err)
	}
	cols, _ := viewColumns(s, regs, func(string) view.Text { return nil })
	want := map[string]bool{
		"owned": true, "used": true, "ownedused": true, "usedtwice": true, "unprobed": true,
		"probed": false, "both": false, "twice": false, "claimed": false,
		"suiteused": false, "suiteusedopen": true, "stray": false,
	}
	if len(cols) != len(want) {
		t.Fatalf("the columns are %v, want %v", slices.Sorted(maps.Keys(cols)), slices.Sorted(maps.Keys(want)))
	}
	for name, c := range cols {
		if c.NoProbe() != s.noProbe(name) || c.NoProbe() != want[name] {
			t.Errorf("%s: the model's NoProbe is %v and the loader's %v, want %v", name, c.NoProbe(), s.noProbe(name), want[name])
		}
	}
}
