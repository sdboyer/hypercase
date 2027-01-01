package view

import (
	"fmt"
	"reflect"
	"slices"
	"strings"
	"testing"

	"github.com/sdboyer/hypercase/internal/lang"
)

// findModel is a model of a sheets project for Find: one corpus, sheet,
// whose tests are parse and calc, and whose type has one perturbation,
// looped. negative's two hypercases are known gaps whose text links sheets#3
// twice, and its hand-written variant doubled's parse is one too, marked
// by the base's variant/* line. twice's variant cycle states circular, and
// its description links sheets#7; looped's variant of twice states it as
// given, and spill's variant of twice is of a perturbation no registry
// lists. stray's parse records S101, and its calc no code. closed has a
// gap on a hypercase whose test passed, a closed gap, stopped one on a hypercase
// where the input stopped, a misplaced gap, and wide one on a hypercase that
// doesn't exist; each of those three links sheets#3. blank's calc says
// skipped under a test with no probe, which the run fails, and its gap
// names #12 in plain text, as a project with no issue link patterns
// writes it. The loader found one problem.
func findModel() *Model {
	link := func(n string) Segment {
		return Segment{Text: "sheets#" + n, URL: "https://example.com/sheets/issues/" + n}
	}
	gap := Text{{Text: "A negative number is valid. Waits on "}, link("3"), {Text: ", as "}, link("3"), {Text: " says."}}
	hc := func(input, test, outcome string, codes ...string) Hypercase {
		state, _, _ := strings.Cut(outcome, ";")
		state, _, _ = strings.Cut(state, " ")
		c := goHypercase(Hypercase{Test: test, Present: true, Outcome: outcome, State: state, Codes: append([]string{}, codes...), Reads: []string{}, Files: []string{}, Product: []string{}})
		c.Address = input + "#" + c.Test
		return c
	}
	known := func(c Hypercase, t Text) Hypercase { c.KnownGap, c.Gap = true, t; return c }
	row := func(input, kind, desc string, flaws []Stated, hypercases ...Hypercase) Row {
		r := Row{Input: input, ID: address(input), Archive: "testdata/" + strings.Join(strings.SplitN(input, "/", 3)[:2], "/") + ".txtar", Kind: kind, Flaws: flaws, Hypercases: hypercases}
		if desc != "" {
			r.Description = Text{{Text: desc}}
		}
		return r
	}
	cycle := row("sheet/twice/variant/cycle", HandVariant, "", []Stated{{Name: "circular"}},
		hc("sheet/twice/variant/cycle", "parse", "passed"),
		hc("sheet/twice/variant/cycle", "calc", "passed; codes S201; reads circular", "S201"))
	cycle.Description = Text{{Text: "B1 refers back to A1, so the sheet has a cycle; see "}, link("7"), {Text: "."}}
	closed := hc("sheet/closed", "calc", "passed")
	closed.Gap, closed.Closed, closed.Fails = Text{{Text: "calc fails on closed. Waits on "}, link("3")}, true, true
	stopped := hc("sheet/stopped", "calc", "stopped parse")
	stopped.Gap, stopped.Misplaced = Text{{Text: "calc fails on stopped. Waits on "}, link("3")}, true
	absent := goHypercase(Hypercase{Test: "calc", Gap: Text{{Text: "calc fails on wide. Waits on "}, link("3")}, Codes: []string{}})
	absent.Address = "sheet/wide#calc/go"
	doubled := known(hc("sheet/negative/variant/doubled", "parse", "failed; codes S101", "S101"), gap)
	doubled.Shared = true
	blank := hc("sheet/blank", "calc", "skipped no formulas")
	blank.Gap, blank.Fails = Text{{Text: "calc runs on every sheet. Waits on #12."}}, true
	return &Model{
		Root:     "sheets",
		Problems: []Problem{{Where: "testdata/sheet/twice.txtar, gaps, line 1", Msg: "a problem the loader found."}},
		Corpora: []Corpus{{
			Name: "sheet", Type: "Sheet", Tests: goNames("parse", "calc"),
			Perturbations: []Perturbation{{Name: "looped", Lang: lang.Go, Description: Text{{Text: "The first cell replaced by a reference to itself, so the sheet has a cycle."}}, Gives: []string{"circular"}, Keeps: []string{}}},
			Rows: []Row{
				row("sheet/blank", Base, "A sheet with no cells.", []Stated{}, blank),
				row("sheet/closed", Base, "A closed gap.", []Stated{}, closed),
				row("sheet/negative", Base, "A1 is a negative number.", []Stated{},
					known(hc("sheet/negative", "parse", "failed; codes S101", "S101"), gap),
					known(hc("sheet/negative", "calc", "failed; codes S101", "S101"), gap)),
				row("sheet/negative/variant/doubled", HandVariant, "B1 is twice A1.", []Stated{},
					doubled,
					hc("sheet/negative/variant/doubled", "calc", "passed")),
				row("sheet/stopped", Base, "A misplaced gap.", []Stated{}, stopped),
				row("sheet/stray", Base, "D1 holds a word.", []Stated{{Name: "malformed"}},
					hc("sheet/stray", "parse", "passed; codes S101; reads malformed", "S101"),
					hc("sheet/stray", "calc", "passed")),
				row("sheet/twice", Base, "A1 is twice B1.\nIts\tformula   is =B1*2.", []Stated{},
					hc("sheet/twice", "parse", "passed"),
					hc("sheet/twice", "calc", "passed")),
				cycle,
				row("sheet/twice/perturbation/looped/go", PerturbationVariant, "", []Stated{{Name: "circular", How: "given"}},
					hc("sheet/twice/perturbation/looped/go", "calc", "passed; codes S201; reads circular", "S201")),
				row("sheet/twice/perturbation/spill/go", PerturbationVariant, "", []Stated{},
					hc("sheet/twice/perturbation/spill/go", "calc", "passed")),
				row("sheet/wide", Base, "A gap on no hypercase.", []Stated{}, absent),
			},
		}},
	}
}

// foundOutline is what Find found, as lines a test compares: each gap's
// address, then each input's name, with the tests of the hypercases it lists
// after it.
func foundOutline(f Found) []string {
	out := []string{}
	for _, g := range f.Gaps {
		out = append(out, "gap "+g.Address)
	}
	for _, in := range f.Inputs {
		line := "input " + in.Input
		for _, c := range in.Hypercases {
			line += " " + c.Test
		}
		out = append(out, line)
	}
	return out
}

// TestFindQueries: what Find finds for each kind of filter, alone and
// together. Repeats of a filter ask for any of them, and filters of
// different kinds for all. Every gap is found, the closed, the misplaced
// and the one on a hypercase that doesn't exist among them. An input lists the
// hypercases that match the tests and codes, where the query asks for either,
// and is found only where one hypercase matches both. A perturbation's variant
// is described by its perturbation, where a registry lists it.
func TestFindQueries(t *testing.T) {
	t.Parallel()
	m := findModel()
	for _, tt := range []struct {
		name string
		q    Query
		want []string
	}{
		{"code", Query{Codes: []string{"S101"}}, []string{
			"gap sheet/negative#parse/go", "gap sheet/negative#calc/go", "gap sheet/negative/variant/doubled#parse/go",
			"input sheet/negative parse/go calc/go", "input sheet/negative/variant/doubled parse/go", "input sheet/stray parse/go",
		}},
		{"code in another case", Query{Codes: []string{"s101"}}, []string{
			"gap sheet/negative#parse/go", "gap sheet/negative#calc/go", "gap sheet/negative/variant/doubled#parse/go",
			"input sheet/negative parse/go calc/go", "input sheet/negative/variant/doubled parse/go", "input sheet/stray parse/go",
		}},
		{"either code", Query{Codes: []string{"S201", "S999", "S101"}}, []string{
			"gap sheet/negative#parse/go", "gap sheet/negative#calc/go", "gap sheet/negative/variant/doubled#parse/go",
			"input sheet/negative parse/go calc/go", "input sheet/negative/variant/doubled parse/go", "input sheet/stray parse/go",
			"input sheet/twice/variant/cycle calc/go", "input sheet/twice/perturbation/looped/go calc/go",
		}},
		{"test", Query{Tests: goNames("calc")}, []string{
			"gap sheet/blank#calc/go", "gap sheet/closed#calc/go", "gap sheet/negative#calc/go", "gap sheet/stopped#calc/go", "gap sheet/wide#calc/go",
			"input sheet/blank calc/go", "input sheet/closed calc/go", "input sheet/negative calc/go", "input sheet/negative/variant/doubled calc/go",
			"input sheet/stopped calc/go", "input sheet/stray calc/go", "input sheet/twice calc/go",
			"input sheet/twice/variant/cycle calc/go", "input sheet/twice/perturbation/looped/go calc/go",
			"input sheet/twice/perturbation/spill/go calc/go", "input sheet/wide calc/go",
		}},
		// One hypercase must match both: stray's parse records S101, and its
		// calc records none.
		{"test and code", Query{Tests: goNames("calc"), Codes: []string{"S101"}}, []string{
			"gap sheet/negative#calc/go", "input sheet/negative calc/go",
		}},
		{"issue by text", Query{Issues: []string{"sheets#3"}}, []string{
			"gap sheet/closed#calc/go", "gap sheet/negative#parse/go", "gap sheet/negative#calc/go",
			"gap sheet/negative/variant/doubled#parse/go", "gap sheet/stopped#calc/go", "gap sheet/wide#calc/go",
		}},
		// An issue's letters match in either case, in its text and its
		// URL.
		{"issue in another case", Query{Issues: []string{"SHEETS#7"}}, []string{"input sheet/twice/variant/cycle"}},
		{"URL in another case", Query{Issues: []string{"HTTPS://EXAMPLE.COM/sheets/issues/7"}}, []string{"input sheet/twice/variant/cycle"}},
		{"issue by URL", Query{Issues: []string{"https://example.com/sheets/issues/7"}}, []string{
			"input sheet/twice/variant/cycle",
		}},
		{"either issue", Query{Issues: []string{"sheets#7", "sheets#3"}}, []string{
			"gap sheet/closed#calc/go", "gap sheet/negative#parse/go", "gap sheet/negative#calc/go",
			"gap sheet/negative/variant/doubled#parse/go", "gap sheet/stopped#calc/go", "gap sheet/wide#calc/go",
			"input sheet/twice/variant/cycle",
		}},
		// A text names an issue in so many words too, with no letter or
		// digit next to it.
		{"issue in plain text", Query{Issues: []string{"#12"}}, []string{"gap sheet/blank#calc/go"}},
		{"part of an issue", Query{Issues: []string{"#1"}}, []string{}},
		{"issue's prefix", Query{Issues: []string{"sheets#"}}, []string{}},
		{"issue and code", Query{Issues: []string{"sheets#7"}, Codes: []string{"S201"}}, []string{
			"input sheet/twice/variant/cycle calc/go",
		}},
		// A word is in a gap's text, an address, an input's name or
		// description, or the name of a flaw it states, in any case.
		{"word in gap text and names", Query{Words: []string{"NEGATIVE"}}, []string{
			"gap sheet/negative#parse/go", "gap sheet/negative#calc/go", "gap sheet/negative/variant/doubled#parse/go",
			"input sheet/negative", "input sheet/negative/variant/doubled",
		}},
		{"word in perturbation's description", Query{Words: []string{"reference to itself"}}, []string{
			"input sheet/twice/perturbation/looped/go",
		}},
		{"word in flaws", Query{Words: []string{"malformed"}}, []string{"input sheet/stray"}},
		// A gap is found by its input's texts too.
		{"word in a gap's input", Query{Words: []string{"a closed gap"}}, []string{"gap sheet/closed#calc/go", "input sheet/closed"}},
		// A perturbation's variant whose perturbation no registry lists
		// has no description, and is found by its name.
		{"undeclared perturbation", Query{Words: []string{"spill"}}, []string{"input sheet/twice/perturbation/spill/go"}},
		{"word in outcome", Query{Words: []string{"S101"}}, []string{
			"gap sheet/negative#parse/go", "gap sheet/negative#calc/go", "gap sheet/negative/variant/doubled#parse/go",
		}},
		// White space runs match one space, either way.
		{"white space", Query{Words: []string{"its formula\n is"}}, []string{"input sheet/twice"}},
		// Every word must be in the item, each in one of its texts.
		{"words", Query{Words: []string{"cycle", "B1"}}, []string{"input sheet/twice/variant/cycle"}},
		{"phrase", Query{Words: []string{"cycle; see sheets#7"}}, []string{"input sheet/twice/variant/cycle"}},
		{"word spanning two texts", Query{Words: []string{"twice/variant/cycle B1"}}, []string{}},
		{"words and test", Query{Tests: goNames("parse"), Words: []string{"negative"}}, []string{
			"gap sheet/negative#parse/go", "gap sheet/negative/variant/doubled#parse/go",
			"input sheet/negative parse/go", "input sheet/negative/variant/doubled parse/go",
		}},
		{"nothing", Query{Codes: []string{"S999"}}, []string{}},
	} {
		t.Run(tt.name, func(t *testing.T) {
			t.Parallel()
			if got := foundOutline(m.Find(tt.q)); !slices.Equal(got, tt.want) {
				t.Errorf("Find(%+v) found\n%s\nwant\n%s", tt.q, strings.Join(got, "\n"), strings.Join(tt.want, "\n"))
			}
		})
	}
}

// TestFindItems: what Find says of each item it finds. A gap's
// issues are each link of its text once, and its Shared records the base's
// variant/* line. An input's description is its own, or its
// perturbation's, and its issues are its description's links. The model's
// problems come whatever the query.
func TestFindItems(t *testing.T) {
	t.Parallel()
	link := func(n string) Segment {
		return Segment{Text: "sheets#" + n, URL: "https://example.com/sheets/issues/" + n}
	}
	got := findModel().Find(Query{Codes: []string{"S101", "S201"}, Tests: goNames("parse", "calc")})
	want := Found{
		Root: "sheets",
		Gaps: []FoundGap{
			{Address: "sheet/negative#parse/go", Input: "sheet/negative", Test: "parse/go", Archive: "testdata/sheet/negative.txtar", Outcome: "failed; codes S101", Codes: []string{"S101"}, Gap: "A negative number is valid. Waits on sheets#3, as sheets#3 says.", Issues: []Segment{link("3")}, KnownGap: true},
			{Address: "sheet/negative#calc/go", Input: "sheet/negative", Test: "calc/go", Archive: "testdata/sheet/negative.txtar", Outcome: "failed; codes S101", Codes: []string{"S101"}, Gap: "A negative number is valid. Waits on sheets#3, as sheets#3 says.", Issues: []Segment{link("3")}, KnownGap: true},
			{Address: "sheet/negative/variant/doubled#parse/go", Input: "sheet/negative/variant/doubled", Test: "parse/go", Archive: "testdata/sheet/negative.txtar", Outcome: "failed; codes S101", Codes: []string{"S101"}, Gap: "A negative number is valid. Waits on sheets#3, as sheets#3 says.", Issues: []Segment{link("3")}, Shared: true, KnownGap: true},
		},
		Inputs: []FoundInput{
			{Input: "sheet/negative", Archive: "testdata/sheet/negative.txtar", Kind: Base, Description: "A1 is a negative number.", Issues: []Segment{}, Flaws: []Stated{}, Hypercases: []FoundHypercase{
				{Address: "sheet/negative#parse/go", Test: "parse/go", Outcome: "failed; codes S101", Codes: []string{"S101"}},
				{Address: "sheet/negative#calc/go", Test: "calc/go", Outcome: "failed; codes S101", Codes: []string{"S101"}},
			}},
			{Input: "sheet/negative/variant/doubled", Archive: "testdata/sheet/negative.txtar", Kind: HandVariant, Description: "B1 is twice A1.", Issues: []Segment{}, Flaws: []Stated{}, Hypercases: []FoundHypercase{
				{Address: "sheet/negative/variant/doubled#parse/go", Test: "parse/go", Outcome: "failed; codes S101", Codes: []string{"S101"}},
			}},
			{Input: "sheet/stray", Archive: "testdata/sheet/stray.txtar", Kind: Base, Description: "D1 holds a word.", Issues: []Segment{}, Flaws: []Stated{{Name: "malformed"}}, Hypercases: []FoundHypercase{
				{Address: "sheet/stray#parse/go", Test: "parse/go", Outcome: "passed; codes S101; reads malformed", Codes: []string{"S101"}},
			}},
			{Input: "sheet/twice/variant/cycle", Archive: "testdata/sheet/twice.txtar", Kind: HandVariant, Description: "B1 refers back to A1, so the sheet has a cycle; see sheets#7.", Issues: []Segment{link("7")}, Flaws: []Stated{{Name: "circular"}}, Hypercases: []FoundHypercase{
				{Address: "sheet/twice/variant/cycle#calc/go", Test: "calc/go", Outcome: "passed; codes S201; reads circular", Codes: []string{"S201"}},
			}},
			{Input: "sheet/twice/perturbation/looped/go", Archive: "testdata/sheet/twice.txtar", Kind: PerturbationVariant, Description: "The first cell replaced by a reference to itself, so the sheet has a cycle.", Issues: []Segment{}, Flaws: []Stated{{Name: "circular", How: "given"}}, Hypercases: []FoundHypercase{
				{Address: "sheet/twice/perturbation/looped/go#calc/go", Test: "calc/go", Outcome: "passed; codes S201; reads circular", Codes: []string{"S201"}},
			}},
		},
		Problems: []Problem{{Where: "testdata/sheet/twice.txtar, gaps, line 1", Msg: "a problem the loader found."}},
	}
	if !reflect.DeepEqual(got, want) {
		t.Errorf("Find found\n%+v\nwant\n%+v", got, want)
	}
}

// TestFindNoHypercasesAsked: an input found by its words or its issues alone
// lists no hypercase, and a query that asks nothing finds every gap and every
// input.
func TestFindNoHypercasesAsked(t *testing.T) {
	t.Parallel()
	m := findModel()
	for _, q := range []Query{{Words: []string{"cycle"}}, {Issues: []string{"sheets#7"}}} {
		for _, in := range m.Find(q).Inputs {
			if len(in.Hypercases) != 0 {
				t.Errorf("Find(%+v) lists the hypercases of %s: %+v", q, in.Input, in.Hypercases)
			}
		}
	}
	got := foundOutline(m.Find(Query{}))
	want := []string{
		"gap sheet/blank#calc/go", "gap sheet/closed#calc/go", "gap sheet/negative#parse/go", "gap sheet/negative#calc/go",
		"gap sheet/negative/variant/doubled#parse/go", "gap sheet/stopped#calc/go", "gap sheet/wide#calc/go",
		"input sheet/blank", "input sheet/closed", "input sheet/negative", "input sheet/negative/variant/doubled", "input sheet/stopped",
		"input sheet/stray", "input sheet/twice", "input sheet/twice/variant/cycle",
		"input sheet/twice/perturbation/looped/go", "input sheet/twice/perturbation/spill/go", "input sheet/wide",
	}
	if !slices.Equal(got, want) {
		t.Errorf("Find of an empty query found\n%s\nwant\n%s", strings.Join(got, "\n"), strings.Join(want, "\n"))
	}
}

// TestFindGapStates: a gap says whether it is a known gap, whether the
// run fails it, and whether it is closed or misplaced, as its hypercase does,
// and a gap on a hypercase that doesn't exist is none of them, with no outcome
// and no codes.
func TestFindGapStates(t *testing.T) {
	t.Parallel()
	got := findModel().Find(Query{Tests: goNames("calc")}).Gaps
	type state struct {
		address, outcome                string
		codes                           []string
		known, fails, closed, misplaced bool
	}
	var states []state
	for _, g := range got {
		states = append(states, state{g.Address, g.Outcome, g.Codes, g.KnownGap, g.Fails, g.Closed, g.Misplaced})
	}
	want := []state{
		{"sheet/blank#calc/go", "skipped no formulas", []string{}, false, true, false, false},
		{"sheet/closed#calc/go", "passed", []string{}, false, true, true, false},
		{"sheet/negative#calc/go", "failed; codes S101", []string{"S101"}, true, false, false, false},
		{"sheet/stopped#calc/go", "stopped parse", []string{}, false, false, false, true},
		{"sheet/wide#calc/go", "", []string{}, false, false, false, false},
	}
	if !reflect.DeepEqual(states, want) {
		t.Errorf("Find found the gaps\n%+v\nwant\n%+v", states, want)
	}
}

// TestFindVariantGap: a gap that marks a perturbation's variant itself is
// found by the variant, its address and its row's input, with no test, no
// outcome and no codes, a known gap the run doesn't fail. A word finds it
// in the gap's text, the variant's address or one of its texts, and an
// issue in the gap's text; a query that asks for a test or a code doesn't,
// since it marks no hypercase. The variant's own hypercase's gap is found apart.
func TestFindVariantGap(t *testing.T) {
	t.Parallel()
	issue := Segment{Text: "sheets#11", URL: "https://example.com/sheets/issues/11"}
	calc := goHypercase(Hypercase{Test: "calc", Present: true, Outcome: "failed", State: "failed", Codes: []string{"S201"}, Reads: []string{}, Files: []string{}, Product: []string{}})
	calc.Address = "sheet/twice/perturbation/looped/go#calc/go"
	calc.KnownGap, calc.Gap = true, Text{{Text: "calc names the cycle."}}
	m := &Model{
		Root: "sheets",
		Corpora: []Corpus{{
			Name: "sheet", Type: "Sheet", Tests: goNames("calc"),
			Perturbations: []Perturbation{{Name: "looped", Lang: lang.Go, Description: Text{{Text: "A1 replaced by a reference to itself."}}, Gives: []string{"circular"}, Keeps: []string{}}},
			Rows: []Row{
				{Input: "sheet/twice", ID: address("sheet/twice"), Archive: "testdata/sheet/twice.txtar", Kind: Base, Description: Text{{Text: "A1 is twice B1."}}, Flaws: []Stated{}},
				{Input: "sheet/twice/perturbation/looped/go", ID: address("sheet/twice/perturbation/looped/go"), Archive: "testdata/sheet/twice.txtar", Kind: PerturbationVariant,
					Flaws: []Stated{{Name: "circular", How: "given"}}, Gap: Text{{Text: "looped declines a sheet of one formula. Waits on "}, issue, {Text: "."}}, Hypercases: []Hypercase{calc}},
			},
		}},
	}
	want := FoundGap{
		Address: "sheet/twice/perturbation/looped/go", Input: "sheet/twice/perturbation/looped/go", Archive: "testdata/sheet/twice.txtar",
		Codes: []string{}, Gap: "looped declines a sheet of one formula. Waits on sheets#11.", Issues: []Segment{issue}, Variant: true, KnownGap: true,
	}
	for _, q := range []Query{{Words: []string{"one formula"}}, {Issues: []string{"sheets#11"}}} {
		if got := m.Find(q).Gaps; len(got) != 1 || !reflect.DeepEqual(got[0], want) {
			t.Errorf("Find(%+v) found the gaps %+v, want %+v", q, got, want)
		}
	}
	// The variant's address and texts are its hypercase's input's too.
	for _, q := range []Query{{Words: []string{"perturbation/looped"}}, {Words: []string{"itself", "circular"}}} {
		if got := m.Find(q).Gaps; len(got) != 2 || !reflect.DeepEqual(got[0], want) || got[1].Address != calc.Address {
			t.Errorf("Find(%+v) found the gaps %+v, want %+v, then the gap of %s", q, got, want, calc.Address)
		}
	}
	for _, q := range []Query{{Tests: goNames("calc"), Words: []string{"one formula"}}, {Codes: []string{"S201"}, Issues: []string{"sheets#11"}}, {Words: []string{"two formulas"}}} {
		if got := m.Find(q).Gaps; len(got) != 0 {
			t.Errorf("Find(%+v) found the gaps %+v, want none", q, got)
		}
	}
	if got, want := foundOutline(m.Find(Query{Words: []string{"looped"}})), []string{"gap sheet/twice/perturbation/looped/go", "gap sheet/twice/perturbation/looped/go#calc/go", "input sheet/twice/perturbation/looped/go"}; !slices.Equal(got, want) {
		t.Errorf("Find of looped found\n%s\nwant\n%s", strings.Join(got, "\n"), strings.Join(want, "\n"))
	}
}

// TestFindVariantGapStates: a gap that marks a perturbation's variant is
// found as its row judges it: a closed gap, which the run fails, where
// the row says GapClosed, and one the archive doesn't record where it
// says GapUnrecorded, each no known gap.
func TestFindVariantGapStates(t *testing.T) {
	t.Parallel()
	row := func(name string, closed, unrecorded bool) Row {
		in := "sheet/twice/perturbation/" + name + "/go"
		return Row{Input: in, ID: address(in), Archive: "testdata/sheet/twice.txtar", Kind: PerturbationVariant, Flaws: []Stated{},
			Gap: Text{{Text: name + " waits on sheets#11."}}, GapClosed: closed, GapUnrecorded: unrecorded}
	}
	m := &Model{
		Root: "sheets",
		Corpora: []Corpus{{
			Name: "sheet", Type: "Sheet", Tests: goNames("calc"),
			Rows: []Row{
				{Input: "sheet/twice", ID: address("sheet/twice"), Archive: "testdata/sheet/twice.txtar", Kind: Base, Flaws: []Stated{}},
				row("looped", false, false), row("renamed", false, true), row("upper", true, false),
			},
		}},
	}
	var got []string
	for _, g := range m.Find(Query{Words: []string{"sheets#11"}}).Gaps {
		got = append(got, fmt.Sprintf("%s known %t, fails %t, closed %t, unrecorded %t", g.Address, g.KnownGap, g.Fails, g.Closed, g.Unrecorded))
	}
	if want := []string{
		"sheet/twice/perturbation/looped/go known true, fails false, closed false, unrecorded false",
		"sheet/twice/perturbation/renamed/go known false, fails false, closed false, unrecorded true",
		"sheet/twice/perturbation/upper/go known false, fails true, closed true, unrecorded false",
	}; !slices.Equal(got, want) {
		t.Errorf("find found the gaps\n%s\nwant\n%s", strings.Join(got, "\n"), strings.Join(want, "\n"))
	}
}

// TestHoldsAlone: a text names an issue in its own words where no letter
// or digit is next to it, so any other character ends it, an underscore,
// a dash and a full stop among them, as find's docs say.
func TestHoldsAlone(t *testing.T) {
	t.Parallel()
	for _, tt := range []struct {
		s, sub string
		want   bool
	}{
		{"waits on sheets#3.", "sheets#3", true},
		{"sheets#3", "sheets#3", true},
		{"(sheets#3)", "sheets#3", true},
		{"sheets#31", "sheets#3", false},
		{"xsheets#3", "sheets#3", false},
		{"sheets#3é", "sheets#3", false},
		{"sheets#31 and sheets#3", "sheets#3", true},
		{"sheets#3_2", "sheets#3", true},
		{"sheets#3-followup", "sheets#3", true},
		{"sheets#3.1", "sheets#3", true},
		{"sheets#3", "", false},
	} {
		if got := holdsAlone(tt.s, tt.sub); got != tt.want {
			t.Errorf("holdsAlone(%q, %q) = %v, want %v", tt.s, tt.sub, got, tt.want)
		}
	}
}
