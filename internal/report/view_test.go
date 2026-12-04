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
// suite, with a probe, without one, or with none recorded; claimed by two
// registries; and named only by cells.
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
					probes = append(probes, new(true), new(false))
				}
				for _, probe := range probes {
					cols = append(cols, view.Column{Name: "c", Kind: kind.kind, Conflict: kind.conflict, Outputs: outputs, Paths: paths, Probe: probe})
				}
			}
		}
	}
	return cols
}

// endStateCells are one cell of each outcome a column's cells take: each
// state, rejected with no code, one and two, stopped at a lift on a path
// and by one on none, and accepted and rejected twice over.
var endStateCells = []view.Cell{
	{State: archive.Accepted},
	{State: archive.Accepted},
	{State: archive.Rejected, Codes: []string{"S1"}},
	{State: archive.Rejected, Codes: []string{"S1"}},
	{State: archive.Rejected, Codes: []string{"S1", "S2"}},
	{State: archive.Rejected, Codes: []string{}},
	{State: archive.Stopped, Codes: []string{}, Detail: "p"},
	{State: archive.Stopped, Codes: []string{}, Detail: "z"},
	{State: archive.Skipped, Codes: []string{}, Detail: "no formulas"},
	{State: archive.Panicked, Codes: []string{}},
	{State: Unknown, Codes: []string{}},
}

// TestEndStatesGenerated: over each column of endStateColumns, whether its
// project supplies codes or not, and each subset of endStateCells, every
// cell reaches exactly one end state, which counts exactly the cells that
// reach it, and no two end states are one; the states come in the order
// accepted, rejected, stopped, skipped, panicked, unknown; every state the
// column's declaration predicts is listed, reached or not, on the basis
// the declaration gives it; and every state a cell reaches that it
// doesn't is unpredicted, or, for a column no registry alone declares,
// reached.
func TestEndStatesGenerated(t *testing.T) {
	t.Parallel()
	order := []string{archive.Accepted, archive.Rejected, archive.Stopped, archive.Skipped, archive.Panicked, Unknown}
	key := func(es view.EndState) string {
		return fmt.Sprintf("%s %q %s %v", es.State, es.Codes, es.Lift, es.NoCode)
	}
	reaches := func(es view.EndState, cell view.Cell) bool {
		return es.State == cell.State &&
			(cell.State != archive.Rejected || strings.Join(es.Codes, " ") == strings.Join(cell.Codes, " ")) &&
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
			m[key(view.EndState{State: archive.Accepted})] = view.Possible
			m[key(view.EndState{State: archive.Panicked})] = view.Possible
			if declaresError {
				m[key(view.EndState{State: archive.Rejected, NoCode: codes})] = view.Possible
			}
			for _, l := range onPaths {
				m[key(view.EndState{State: archive.Stopped, Lift: l})] = view.Possible
			}
			switch {
			case c.Kind != view.Suite:
			case c.Probe == nil:
				m[key(view.EndState{State: archive.Skipped})] = view.Unrecorded
			case *c.Probe:
				m[key(view.EndState{State: archive.Skipped})] = view.Possible
			}
			return m
		}
		// basis is the basis of a state some cell reaches that the
		// declaration doesn't list whatever the cells.
		basis := func(es view.EndState, codes bool) string {
			switch {
			case !declared, es.State == Unknown:
				return view.Reached
			case es.State == archive.Rejected && declaresError && codes:
				return view.Reached // a set of codes, which no registry lists
			case es.State == archive.Stopped && c.Paths == nil:
				return view.Reached // no paths recorded, before format 7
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
// model's, Column.NoProbe, which decides whether it is unmet and a case,
// agree on every column, over registries that declare it as an owned
// lift, a lift packages only use, a suite with a probe, one with none,
// and one of a format that records neither, alone or claimed by two, a
// suite that another registry uses as a lift, and over a column only a
// cell names.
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
		Lifts:  []registry.Lift{lift("owned", true), lift("used", false), lift("both", true), lift("twice", true), lift("ownedused", true)},
		Suites: []registry.Suite{suite("probed", new(true)), suite("unprobed", new(false)), suite("claimed", new(false)), suite("suiteused", new(true)), suite("suiteusedopen", new(false))},
	}
	b := &registry.Registry{
		Format: registry.Format,
		Types:  []registry.Type{{Dir: "sheet", Description: "A sheet."}},
		Lifts:  []registry.Lift{lift("twice", true), lift("ownedused", false), lift("usedtwice", false), lift("suiteused", false), lift("suiteusedopen", false)},
		Suites: []registry.Suite{suite("both", new(false)), suite("claimed", new(false))},
	}
	old := &registry.Registry{
		Format: registry.SuiteProbeFormat - 1,
		Types:  []registry.Type{{Dir: "sheet", Description: "A sheet."}},
		Lifts:  []registry.Lift{lift("usedtwice", false)},
		Suites: []registry.Suite{suite("unrecorded", nil)},
	}
	regs := []found{{path: "a/testdata/hypercase.json", reg: a}, {path: "b/testdata/hypercase.json", reg: b}, {path: "c/testdata/hypercase.json", reg: old}}
	tree := fstest.MapFS{"testdata/sheet/x.txtar": {Data: []byte("A sheet.\n-- in/sheet/A1 --\n1\n-- out/stray/outcome --\nskipped no formulas\n")}}
	s, err := load(command, true, Rev{Name: "a"}, tree, ".", regs)
	if err != nil {
		t.Fatal(err)
	}
	cols, _ := viewColumns(s, regs, func(string) view.Text { return nil })
	want := map[string]bool{
		"owned": true, "used": true, "ownedused": true, "usedtwice": true, "unprobed": true,
		"probed": false, "unrecorded": false, "both": false, "twice": false, "claimed": false,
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
