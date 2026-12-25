package view

import (
	"reflect"
	"slices"
	"strconv"
	"strings"
	"testing"
)

// outline is a Todo as lines a test compares: each list's kind and count,
// then each group's kind or issue, then each item, by address, or by input
// where it has none, with the tests a variant's change spans.
func outline(td *Todo) []string {
	var out []string
	for _, l := range td.Lists {
		out = append(out, l.Kind+" "+strconv.Itoa(l.N))
		for _, g := range l.Groups {
			head := "  " + g.Kind
			if g.Issue != nil {
				head = "  " + g.Issue.Text
			}
			out = append(out, head)
			for _, c := range g.Cases {
				id := c.Address
				if id == "" && c.Test != "" {
					id = c.Input + "#" + c.Test + " (no address)"
				} else if id == "" {
					id = c.Input + " (no address)"
				}
				if len(c.Tests) > 0 {
					id += " under " + strings.Join(c.Tests, ",")
				}
				out = append(out, "    "+id)
			}
		}
		for _, p := range l.Problems {
			out = append(out, "  "+p.Where)
		}
		for _, f := range l.Findings {
			out = append(out, "  "+f.Package+" "+f.Check)
		}
		for _, c := range l.Unplaced {
			out = append(out, "  "+c.Input+"#"+c.Test+" "+c.Rank)
		}
	}
	return out
}

// todoOf builds a model's matrix, stages and Todo, as the report does.
func todoOf(m *Model) *Todo {
	if m.Matrix == nil {
		m.Matrix = NewMatrix(m)
		m.AddStages()
	}
	m.Navigate()
	m.AddTodo()
	return m.Todo
}

// todoCase returns a Todo's case of an address, failing the test where
// it has none.
func todoCase(t *testing.T, td *Todo, address string) TodoCase {
	t.Helper()
	for _, l := range td.Lists {
		for _, g := range l.Groups {
			for _, c := range g.Cases {
				if c.Address == address {
					return c
				}
			}
		}
	}
	t.Fatalf("the to-do lists have no case %s", address)
	return TodoCase{}
}

// sheetsTodo is the sheets model with a case of each list: csv/prices's
// calc passed, and a gap marks it, a closed gap; divide's broken
// variant's resolve, where converting stopped, has a gap, which is
// misplaced; and known gaps on divide's evaluate, of #12, on empty's calc,
// of #3, and, as the model has it, on divide's looped variant's resolve,
// which links to no issue. Two problems: the misplaced gap's, and one of
// no case.
func sheetsTodo() *Model {
	m := sheets()
	link := func(words, issue string) Text {
		return Text{{Text: words + " Waits on "}, {Text: issue, URL: "https://example.com/" + strings.TrimPrefix(issue, "#")}, {Text: "."}}
	}
	prices := &m.Corpora[0].Rows[0]
	prices.Cases[2].Gap, prices.Cases[2].Fails, prices.Cases[2].Closed = link("calc should refuse the empty row.", "#2"), true, true
	broken := &m.Corpora[2].Rows[1]
	broken.Cases[1].Gap, broken.Cases[1].Misplaced = link("resolve should see the broken cell.", "#5"), true
	divide := &m.Corpora[2].Rows[0]
	divide.Cases[4].State, divide.Cases[4].Outcome, divide.Cases[4].KnownGap = "failed", "failed", true
	divide.Cases[4].Gap = link("evaluate should divide.", "#12")
	empty := &m.Corpora[2].Rows[4]
	empty.Cases[2].State, empty.Cases[2].Outcome, empty.Cases[2].KnownGap = "failed", "failed", true
	empty.Cases[2].Gap = link("calc should sum nothing to 0.", "#3")
	m.Problems = []Problem{
		{Where: "testdata/sheet/divide.txtar, gaps, line 1", Msg: "the line marks a case that ran nothing", Case: "sheet/divide/variant/broken#resolve/go"},
		{Where: "testdata/sheet/loop.txtar, out/calc/go/inputs", Msg: "a range names a section the archive doesn't hold"},
	}
	return m
}

// TestTodoLists: without a base, the lists are the cases the run fails,
// grouped by state; the closed gaps; the misplaced gaps, each with
// where its gap is; the cases with no outcome, then the perturbations
// whose variant is missing, each once; the problems that aren't a
// misplaced gap's; and the known gaps by issue, in natural order, those
// that link to none last. Each list is in the matrix's order, and a list
// with nothing in it is left out. A case with no outcome has no address,
// even where a gap marks it, as grid/wide's evaluate, since a page
// opens no case its member doesn't.
func TestTodoLists(t *testing.T) {
	t.Parallel()
	td := todoOf(sheetsTodo())
	want := []string{
		"failed 2",
		"  failed",
		"    sheet/loop#calc/go",
		"  panicked",
		"    sheet/loop#format/go",
		"closed 1",
		"  ",
		"    csv/prices#calc/go",
		"misplaced 1",
		"  ",
		"    sheet/divide/variant/broken#resolve/go",
		"nooutcome 5",
		"  nooutcome",
		"    grid/wide#evaluate/go (no address)",
		"  missing",
		"    sheet/divide/perturbation/spill/go (no address)",
		"    sheet/loop/perturbation/renamed/go (no address)",
		"    sheet/loop/perturbation/spill/go (no address)",
		"    sheet/empty/perturbation/spill/go (no address)",
		"problems 1",
		"  testdata/sheet/loop.txtar, out/calc/go/inputs",
		"gaps 3",
		"  #3",
		"    sheet/empty#calc/go",
		"  #12",
		"    sheet/divide#evaluate/go",
		"  ",
		"    sheet/divide/perturbation/looped/go#resolve/go",
	}
	if got := outline(td); !reflect.DeepEqual(got, want) {
		t.Errorf("the to-do lists\n got %q\nwant %q", got, want)
	}
	if c := todoCase(t, td, "sheet/divide/variant/broken#resolve/go"); c.Where != "testdata/sheet/divide.txtar, gaps, line 1" || c.Issue == nil || c.Issue.Text != "#5" || c.Standing != StandStopped {
		t.Errorf("the misplaced gap's case %+v, want its gap's place, its issue #5 and its standing stopped", c)
	}
	if c := todoCase(t, td, "csv/prices#calc/go"); c.Issue == nil || c.Issue.URL != "https://example.com/2" || c.Name != "csv/prices" || c.Kind != Base {
		t.Errorf("the closed gap's case %+v, want its issue #2, its input csv/prices and its base", c)
	}
}

// TestTodoVariantGaps: a gap that marks a perturbation's variant itself
// is an item of its own, with no test and no address, in the matrix's
// order: a known one with the known gaps, under the issue it names, as
// divide's looped variant's, and a closed one with the closed gaps, as
// loop's looped variant's, with its issue. One that marks a variant the
// archive doesn't record, as empty's looped variant's, is in neither.
func TestTodoVariantGaps(t *testing.T) {
	t.Parallel()
	m := sheetsTodo()
	link := func(words, issue string) Text {
		return Text{{Text: words + " Waits on "}, {Text: issue, URL: "https://example.com/" + strings.TrimPrefix(issue, "#")}, {Text: "."}}
	}
	rows := m.Corpora[2].Rows
	i := slices.IndexFunc(rows, func(r Row) bool { return r.Input == "sheet/divide/perturbation/looped/go" })
	if i < 0 {
		t.Fatal("the sheets model has no row of divide's looped variant")
	}
	rows[i].Gap = link("looped should make a cycle of A1 alone.", "#12")
	variant := func(archive, name string) Row {
		in := "sheet/" + name + "/perturbation/looped/go"
		return Row{Input: in, ID: address(in), Archive: archive, Prefix: "perturbation/looped/go/", Kind: PerturbationVariant, Name: "looped", Flaws: []Stated{}, Cases: []Case{}}
	}
	loop, empty := variant(loopA, "loop"), variant(emptyA, "empty")
	loop.Gap, loop.GapClosed = link("looped differs in the other language.", "#7"), true
	empty.Gap, empty.GapUnrecorded = link("looped should keep the empty sheet.", "#8"), true
	m.Corpora[2].Rows = append(rows, loop, empty)
	td := todoOf(m)
	var lists []string
	in := false
	for _, line := range outline(td) {
		if !strings.HasPrefix(line, " ") {
			in = strings.HasPrefix(line, TodoClosed+" ") || strings.HasPrefix(line, TodoGaps+" ")
		}
		if in {
			lists = append(lists, line)
		}
	}
	want := []string{
		"closed 2",
		"  ",
		"    csv/prices#calc/go",
		"    sheet/loop/perturbation/looped/go (no address)",
		"gaps 4",
		"  #3",
		"    sheet/empty#calc/go",
		"  #12",
		"    sheet/divide#evaluate/go",
		"    sheet/divide/perturbation/looped/go (no address)",
		"  ",
		"    sheet/divide/perturbation/looped/go#resolve/go",
	}
	if got := lists; !reflect.DeepEqual(got, want) {
		t.Errorf("the to-do lists\n got %q\nwant %q", got, want)
	}
	for _, l := range td.Lists {
		for _, g := range l.Groups {
			for _, c := range g.Cases {
				if c.Input == loop.Input && l.Kind == TodoClosed && (c.Issue == nil || c.Issue.Text != "#7" || c.Test != "" || c.Standing != StandNone) {
					t.Errorf("loop's looped variant's item is %+v, want its issue #7, no test and the standing none", c)
				}
			}
		}
	}
}

// TestTodoNothing: a revision whose run fails nothing, with no known gap,
// no problem and nothing for an update to write, has no lists.
func TestTodoNothing(t *testing.T) {
	t.Parallel()
	m := grid()
	for i := range m.Corpora[0].Rows {
		r := &m.Corpora[0].Rows[i]
		r.Cases = nil
		for _, test := range []string{"a", "b", "c"} {
			r.Cases = append(r.Cases, goCase(Case{Test: test, Present: true, Outcome: "passed", State: "passed", Codes: []string{}, Reads: []string{}, Files: []string{}, Product: []string{}}))
		}
	}
	if got := todoOf(m); len(got.Lists) != 0 {
		t.Errorf("the to-do lists %q, want none", outline(got))
	}
}

// TestTodoNav: each case a page opens has the cases before it and after
// it, across every list, in the lists' order; one with no address, as a
// missing variant or a case with no outcome, is passed over.
func TestTodoNav(t *testing.T) {
	t.Parallel()
	td := todoOf(sheetsTodo())
	var got [][3]string
	for _, l := range td.Lists {
		for _, g := range l.Groups {
			for _, c := range g.Cases {
				if c.Address != "" {
					got = append(got, [3]string{c.Prev, c.Address, c.Next})
				} else if c.Prev != "" || c.Next != "" {
					t.Errorf("%s, which a page doesn't open, has %q before it and %q after it", c.Input, c.Prev, c.Next)
				}
			}
		}
	}
	want := [][3]string{
		{"", "sheet/loop#calc/go", "sheet/loop#format/go"},
		{"sheet/loop#calc/go", "sheet/loop#format/go", "csv/prices#calc/go"},
		{"sheet/loop#format/go", "csv/prices#calc/go", "sheet/divide/variant/broken#resolve/go"},
		{"csv/prices#calc/go", "sheet/divide/variant/broken#resolve/go", "sheet/empty#calc/go"},
		{"sheet/divide/variant/broken#resolve/go", "sheet/empty#calc/go", "sheet/divide#evaluate/go"},
		{"sheet/empty#calc/go", "sheet/divide#evaluate/go", "sheet/divide/perturbation/looped/go#resolve/go"},
		{"sheet/divide#evaluate/go", "sheet/divide/perturbation/looped/go#resolve/go", ""},
	}
	if !reflect.DeepEqual(got, want) {
		t.Errorf("the cases before and after each\n got %q\nwant %q", got, want)
	}
}

// TestTodoHandles: a case opens with its left handle on what its test
// received, the stage just before the test's first, and its right on its
// output, the test's last stage: a suite after a file converter, on the
// converter's product and its own files; a value converter on the input, or
// the variant; a file converter on the stage before its product and its own
// files, or its product where the first of its files that changed is the
// product's.
func TestTodoHandles(t *testing.T) {
	t.Parallel()
	m := layouts()
	m.Matrix = NewMatrix(m)
	m.AddStages()
	tt := &todoer{m: m, tests: testIDs(m), rows: rowsByInput(m)}
	for _, tc := range []struct {
		input, test string
		files       []FileChange
		l, r        string
	}{
		{"sheet/divide", "render", nil, "via/layout/go", "out/render/go"},
		{"sheet/divide", "parse", nil, "in", "out/parse/go"},
		{"sheet/divide/variant/wide", "parse", nil, "variant/wide", "out/parse/go"},
		{"sheet/divide/variant/wide", "format", nil, "out/parse/go", "out/format/go"},
		{"sheet/divide", "layout", nil, "out/parse/go", "out/layout/go"},
		{"sheet/divide", "layout", []FileChange{{Path: "error.txt"}}, "out/parse/go", "out/layout/go"},
		{"sheet/divide", "layout", []FileChange{{Path: "via/layout/go/grid.txt"}}, "out/parse/go", "via/layout/go"},
		// The report gives a case's own files before its product's.
		{"sheet/divide", "layout", []FileChange{{Path: "error.txt"}, {Path: "via/layout/go/grid.txt"}}, "out/parse/go", "out/layout/go"},
		{"sheet/divide/variant/wide", "render", nil, "", ""}, // no such case
	} {
		l, r := tt.judge(TodoCase{Input: tc.input, Test: goName(tc.test)}, tc.files)
		if l != tc.l || r != tc.r {
			t.Errorf("%s × %s with %v opens at %q, %q; want %q, %q", tc.input, tc.test, tc.files, l, r, tc.l, tc.r)
		}
	}
}

// TestTodoApprove: given a base, the cases that changed are to approve,
// grouped by their kind of change, the new cases first, each group in
// Changes' order; a case that changed and that the run fails is failing,
// not to approve; a perturbation's decline that changed is one item,
// under every test it changed in, in Changes' order, which opens no case; and the corpus
// checks whose findings changed are a list of their own, after.
func TestTodoApprove(t *testing.T) {
	t.Parallel()
	base, head := sheets(), sheets()
	// renamed declines divide for another reason.
	head.Archives[0].Sections[6].Data = "the base's last row is full\n"
	// Each case keeps its outcome; the report ranks some changed.
	changes := slices.Concat(
		[]CaseChange{{Input: "csv/prices", Test: goName("calc"), Rank: KindBytes, Files: []FileChange{{Path: "stdout.txt", How: "changed"}}}},
		ranked(KindOutcome, "sheet/loop", "calc"), // which the run fails
		ranked(KindAppeared, "sheet/divide", "parse"),
		ranked(KindRanges, "sheet/divide/perturbation/looped/go", "format"),
	)
	head.Changes = Compare(base, head, changes)
	head.Changes.Findings = []FindingsChange{{Package: "sheets", Check: "codes", Appeared: []string{"S9"}, Disappeared: []string{}}}
	td := todoOf(head)
	got := outline(td)
	want := []string{
		"approve 4",
		"  appeared",
		"    sheet/divide#parse/go",
		"  bytes changed",
		"    csv/prices#calc/go",
		"  ranges changed",
		"    sheet/divide/perturbation/looped/go#format/go",
		"  declined changed",
		"    sheet/divide/perturbation/renamed/go (no address) under format/go,parse/go,calc/go,resolve/go,evaluate/go",
		"findings 1",
		"  sheets codes",
		"failed 2",
		"  failed",
		"    sheet/loop#calc/go",
		"  panicked",
		"    sheet/loop#format/go",
	}
	if len(got) < len(want) || !reflect.DeepEqual(got[:len(want)], want) {
		t.Errorf("the to-do lists given a base\n got %q\nwant them to start %q", got, want)
	}
	if c := todoCase(t, td, "csv/prices#calc/go"); c.L != "out/import/go" || c.R != "out/calc/go" {
		t.Errorf("csv/prices × calc opens at %q, %q; want out/import, out/calc", c.L, c.R)
	}
}

// TestTodoApproveTaken: given a base, a case that changed and that a list
// before approve takes is only in that list: a gap added to a case
// that passed is a closed gap, and one added to a case that ran nothing
// is misplaced.
func TestTodoApproveTaken(t *testing.T) {
	t.Parallel()
	base, head := sheets(), sheetsTodo()
	head.Changes = Compare(base, head, nil)
	td := todoOf(head)
	for _, l := range td.Lists {
		if l.Kind == TodoApprove {
			for _, g := range l.Groups {
				for _, c := range g.Cases {
					if c.Address == "csv/prices#calc/go" || c.Address == "sheet/divide/variant/broken#resolve/go" {
						t.Errorf("%s is to approve, and %s takes it", c.Address, map[string]string{"csv/prices#calc/go": TodoClosed, "sheet/divide/variant/broken#resolve/go": TodoMisplaced}[c.Address])
					}
				}
			}
		}
	}
	todoCase(t, td, "csv/prices#calc/go")
	todoCase(t, td, "sheet/divide/variant/broken#resolve/go")
}

// TestTodoUnplaced: given a base, the report's changes of cases in no
// hypercase are a list of their own, after the cases to approve, so a
// change that only they have still leaves something to do.
func TestTodoUnplaced(t *testing.T) {
	t.Parallel()
	base, head := sheets(), sheets()
	head.Changes = Compare(base, head, ranked(KindBytes, "sheet/ghost", "calc"))
	want := []string{
		"unplaced 1",
		"  sheet/ghost#calc/go " + KindBytes,
	}
	if got := outline(todoOf(head)); len(got) < len(want) || !reflect.DeepEqual(got[:len(want)], want) {
		t.Errorf("the to-do lists given a change in no hypercase\n got %q\nwant them to start %q", got, want)
	}
}

// TestTodoProblemsKept: the problems list leaves out only the problems of
// the gaps the misplaced list takes: a problem that names a case no
// list takes, as one in no hypercase, stays.
func TestTodoProblemsKept(t *testing.T) {
	t.Parallel()
	m := sheetsTodo()
	ghost := Problem{Where: "testdata/sheet/ghost.txtar, gaps, line 1", Msg: "the line marks a case that ran nothing", Case: "sheet/ghost#calc/go"}
	m.Problems = append(m.Problems, ghost)
	for _, l := range todoOf(m).Lists {
		if l.Kind != TodoProblems {
			continue
		}
		var got []string
		for _, p := range l.Problems {
			got = append(got, p.Where)
		}
		if want := []string{"testdata/sheet/loop.txtar, out/calc/go/inputs", ghost.Where}; !slices.Equal(got, want) {
			t.Errorf("the problems %q, want %q", got, want)
		}
		return
	}
	t.Errorf("the to-do lists have no problems")
}

// TestTodoKeys: every item has a key no other item has, its address
// where it has one: two changes of one perturbation's variant in two
// groups, which have no address, among them.
func TestTodoKeys(t *testing.T) {
	t.Parallel()
	base, head := sheets(), sheets()
	head.Archives[0].Sections[6].Data = "the base's last row is full\n"
	head.Changes = Compare(base, head, nil)
	// renamed's change under evaluate is of another kind.
	for i, hc := range head.Changes.Hypercases {
		for j, mc := range hc.Members {
			if hc.Test == "evaluate/go" && mc.Input == "sheet/divide/perturbation/renamed/go" {
				head.Changes.Hypercases[i].Members[j].Kinds = []string{KindStanding}
			}
		}
	}
	for _, m := range []*Model{sheetsTodo(), head} {
		td := todoOf(m)
		keys := map[string]bool{}
		renamed := 0
		for _, l := range td.Lists {
			for _, g := range l.Groups {
				for _, c := range g.Cases {
					if c.Key == "" || keys[c.Key] || c.Address != "" && c.Key != c.Address {
						t.Errorf("%s#%s in %s has the key %q, want one of its own, its address %q where it has one", c.Input, c.Test, l.Kind, c.Key, c.Address)
					}
					keys[c.Key] = true
					if c.Input == "sheet/divide/perturbation/renamed/go" && l.Kind == TodoApprove {
						renamed++
					}
				}
			}
		}
		if m == head && renamed != 2 {
			t.Errorf("renamed's change is %d items, want 2, one for each kind", renamed)
		}
	}
}

// TestTodoMissingTakes: a perturbation whose variant is missing takes
// every change of its variant, which is no case to approve. Its item, of
// no case, is keyed by its list, its group and the variant's address.
func TestTodoMissingTakes(t *testing.T) {
	t.Parallel()
	const spill = "sheet/divide/perturbation/spill/go"
	base, head := sheets(), sheetsTodo()
	head.Changes = Compare(base, head, ranked(KindDisappeared, spill, "calc", "parse"))
	td := todoOf(head)
	for _, l := range td.Lists {
		for _, g := range l.Groups {
			for _, c := range g.Cases {
				switch {
				case c.Input != spill:
				case l.Kind != TodoNoOutcome || g.Kind != TodoGroupMissing:
					t.Errorf("spill's variant, missing, is in %s %s too, under %q", l.Kind, g.Kind, c.Test)
				case c.Key != l.Kind+" "+g.Kind+" "+spill:
					t.Errorf("spill's variant, missing, has the key %q, want %q", c.Key, l.Kind+" "+g.Kind+" "+spill)
				}
			}
		}
	}
}

// TestTodoUnreached: a case of a hypercase whose corpus doesn't reach its
// test is in no list, though it failed, as the matrix counts it in none.
func TestTodoUnreached(t *testing.T) {
	t.Parallel()
	m := sheetsTodo()
	wide := &m.Corpora[1].Rows[0]
	if wide.Input != "grid/wide" || slices.Contains(m.Corpora[1].Tests, "calc/go") {
		t.Fatalf("the test needs grid/wide, of a corpus that doesn't reach calc; the fixture has %s", wide.Input)
	}
	wide.Cases = append(wide.Cases, goCase(Case{Test: "calc", Present: true, Outcome: "failed", State: "failed", Fails: true, Address: "grid/wide#calc/go", Codes: []string{}, Reads: []string{}, Files: []string{}, Product: []string{}}))
	td := todoOf(m)
	for _, l := range td.Lists {
		for _, g := range l.Groups {
			for _, c := range g.Cases {
				if c.Input == "grid/wide" && c.Test == "calc/go" {
					t.Errorf("grid/wide × calc, unreached, is in %s", l.Kind)
				}
			}
		}
	}
}

// TestNatural: runs of digits compare by value, the rest as bytes.
func TestNatural(t *testing.T) {
	t.Parallel()
	for _, tc := range []struct {
		a, b string
		want int
	}{
		{"sheets#3", "sheets#12", -1},
		{"sheets#12", "sheets#3", 1},
		{"sheets#3", "sheets#3", 0},
		{"a#3", "b#1", -1},
		{"sheets#3", "sheets#3a", -1},
		{"#007", "#7", -1},                                      // the same value, so by bytes
		{"#99999999999999999999", "#100000000000000000000", -1}, // past uint64
		{"#100000000000000000000", "#99999999999999999999", 1},
		{"#0100000000000000000000", "#99999999999999999999", 1},
	} {
		if got := natural(tc.a, tc.b); got != tc.want {
			t.Errorf("natural(%q, %q) = %d, want %d", tc.a, tc.b, got, tc.want)
		}
	}
}
