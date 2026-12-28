package view

import (
	"reflect"
	"slices"
	"testing"

	"github.com/sdboyer/hypercase/archive"
)

// memberOf returns a hypercase's change of one variant, or nil.
func memberOf(ch *Changes, archive, test, variant string) *MemberChange {
	for _, h := range ch.Hypercases {
		if h.Archive != archive || h.Test != test {
			continue
		}
		for i := range h.Members {
			if h.Members[i].Input == variant {
				return &h.Members[i]
			}
		}
	}
	return nil
}

// TestCompareMarks: a change is failed where the run fails its case at the
// head, its test having failed or panicked on it, and no gap
// marks it; gap where a gap marks its case at one revision and not
// the other, on a case that exists or one that doesn't, or marks it and
// the change is more than the gap's words, as for a known gap; and
// passed otherwise, as for a case that failed at the base
// and passes at the head, and one that failed and is gone.
func TestCompareMarks(t *testing.T) {
	gap := func(m *Model, row, kase int, text string) {
		c := &m.Corpora[2].Rows[row].Cases[kase]
		c.Gap, c.KnownGap = nil, false
		if text != "" {
			c.Gap, c.KnownGap = Text{{Text: text}}, c.Present
		}
	}
	for _, tc := range []struct {
		name                 string
		base, head           func(*Model)
		changes              []CaseChange
		archive, test, cases string
		mark                 string
		kinds                []string
	}{
		{name: "failed", changes: ranked(KindBytes, "sheet/loop", "calc"),
			archive: loopA, test: "calc/go", cases: "sheet/loop", mark: MarkFailed, kinds: []string{KindBytes}},
		{name: "panicked", changes: ranked(KindBytes, "sheet/loop", "format"),
			archive: loopA, test: "format/go", cases: "sheet/loop", mark: MarkFailed, kinds: []string{KindBytes}},
		{name: "failed and a known gap", head: func(m *Model) {
			c := &m.Corpora[2].Rows[2].Cases[1]
			c.Outcome, c.State = "failed", "failed"
		}, changes: ranked(KindBytes, "sheet/divide/perturbation/looped/go", "resolve"),
			archive: divideA, test: "resolve/go", cases: "sheet/divide/perturbation/looped/go", mark: MarkGap, kinds: []string{KindBytes}},
		{name: "a known gap at both, the case changed", changes: ranked(KindOutcome, "sheet/divide/perturbation/looped/go", "resolve"),
			archive: divideA, test: "resolve/go", cases: "sheet/divide/perturbation/looped/go", mark: MarkGap, kinds: []string{KindOutcome}},
		{name: "a gap reworded alone", head: func(m *Model) { gap(m, 2, 1, "resolve misses the cycle (#10)") },
			archive: divideA, test: "resolve/go", cases: "sheet/divide/perturbation/looped/go", mark: MarkPassed, kinds: []string{KindGap}},
		{name: "a gap added", head: func(m *Model) { gap(m, 0, 0, "parse is slow (#11)") },
			archive: divideA, test: "parse/go", cases: "sheet/divide", mark: MarkGap, kinds: []string{KindGap}},
		{name: "a gap removed", head: func(m *Model) { gap(m, 2, 1, "") },
			archive: divideA, test: "resolve/go", cases: "sheet/divide/perturbation/looped/go", mark: MarkGap, kinds: []string{KindGap}},
		{name: "a gap on no case removed", head: func(m *Model) { m.Corpora[1].Rows[0].Cases[2].Gap = nil },
			archive: wideA, test: "evaluate/go", cases: "grid/wide", mark: MarkGap, kinds: []string{KindGap}},
		{name: "passed", changes: ranked(KindBytes, "csv/prices", "calc"),
			archive: pricesA, test: "calc/go", cases: "csv/prices", mark: MarkPassed, kinds: []string{KindBytes}},
		{name: "failed at the base alone", base: func(m *Model) {
			c := &m.Corpora[0].Rows[0].Cases[2]
			c.Outcome, c.State, c.Fails = "failed", "failed", true
		}, changes: ranked(KindBytes, "csv/prices", "calc"),
			archive: pricesA, test: "calc/go", cases: "csv/prices", mark: MarkPassed, kinds: []string{KindBytes}},
		{name: "failed and gone", head: func(m *Model) { m.Corpora[2].Rows = slices.Delete(m.Corpora[2].Rows, 3, 4) }, changes: ranked(KindDisappeared, "sheet/loop", "calc"),
			archive: loopA, test: "calc/go", cases: "sheet/loop", mark: MarkPassed, kinds: []string{KindDisappeared}},
	} {
		t.Run(tc.name, func(t *testing.T) {
			base, head := sheets(), sheets()
			if tc.base != nil {
				tc.base(base)
			}
			if tc.head != nil {
				tc.head(head)
			}
			m := memberOf(Compare(base, head, tc.changes), tc.archive, tc.test, tc.cases)
			if m == nil || m.Mark != tc.mark || !slices.Equal(m.Kinds, tc.kinds) {
				t.Errorf("%s under %s: %+v, want marked %s, of kinds %v", tc.cases, tc.test, m, tc.mark, tc.kinds)
			}
		})
	}
}

// TestCompareKinds: a member's kinds are the report's rank of its case,
// then the kinds the report ranks no case on, in Kinds' order; a standing
// that changed is a kind only where the report ranks no case of it.
func TestCompareKinds(t *testing.T) {
	head := sheets()
	c := &head.Corpora[2].Rows[3].Cases[2] // loop × calc
	c.Gap, c.KnownGap, c.Fails = Text{{Text: "calc misses the cycle (#12)"}}, true, false
	m := memberOf(Compare(sheets(), head, ranked(KindRanges, "sheet/loop", "calc")), loopA, "calc/go", "sheet/loop")
	if want := []string{KindRanges, KindGap}; m == nil || !slices.Equal(m.Kinds, want) {
		t.Errorf("loop under calc: %+v, want kinds %v", m, want)
	}
	// looped declined loop at the base, and runs on it at the head.
	head = sheets()
	head.Corpora[2].Rows = append(head.Corpora[2].Rows, Row{Input: "sheet/loop/perturbation/looped/go", ID: address("sheet/loop/perturbation/looped/go"), Archive: loopA, Prefix: "perturbation/looped/go/", Kind: PerturbationVariant, Name: "looped", Flaws: []Stated{}, Cases: []Case{
		goCase(Case{Test: "calc", Present: true, Outcome: "passed", State: "passed"}),
	}})
	head.Archives[1].Sections = head.Archives[1].Sections[:1]
	if m := memberOf(Compare(sheets(), head, nil), loopA, "calc/go", "sheet/loop/perturbation/looped/go"); m == nil || !slices.Equal(m.Kinds, []string{KindStanding}) {
		t.Errorf("looped under calc, ranked by no case: %+v, want standing changed", m)
	}
	if m := memberOf(Compare(sheets(), head, ranked(KindAppeared, "sheet/loop/perturbation/looped/go", "calc")), loopA, "calc/go", "sheet/loop/perturbation/looped/go"); m == nil || !slices.Equal(m.Kinds, []string{KindAppeared}) {
		t.Errorf("looped under calc, its case appeared: %+v, want appeared alone", m)
	}
}

// orderChanges are changes of each mark and of more than one kind: failed
// in loop × calc, gap in divide × resolve, and met in divide × parse,
// prices × calc and divide × calc, the last two of one kind.
func orderChanges() []CaseChange {
	return slices.Concat(
		ranked(KindBytes, "csv/prices", "calc"),
		ranked(KindOutcome, "sheet/divide", "parse"),
		ranked(KindBytes, "sheet/divide", "calc"),
		ranked(KindBytes, "sheet/loop", "calc"),
		ranked(KindOutcome, "sheet/divide/perturbation/looped/go", "resolve"),
	)
}

// TestCompareOrder: hypercases are by mark, failed first, then by kind, in
// Kinds' order, ties in the head's order; a hypercase's mark and kind are
// its most significant member's.
func TestCompareOrder(t *testing.T) {
	ch := Compare(sheets(), sheets(), orderChanges())
	var got [][4]string
	for _, h := range ch.Hypercases {
		got = append(got, [4]string{h.Archive, h.Test, h.Mark, h.Kind})
	}
	want := [][4]string{
		{loopA, "calc/go", MarkFailed, KindBytes},
		{divideA, "resolve/go", MarkGap, KindOutcome},
		{divideA, "parse/go", MarkPassed, KindOutcome},
		{pricesA, "calc/go", MarkPassed, KindBytes},
		{divideA, "calc/go", MarkPassed, KindBytes},
	}
	if !reflect.DeepEqual(got, want) {
		t.Errorf("hypercases\n got %v\nwant %v", got, want)
	}
	// divide × calc's most significant member is its new known gap.
	changes := slices.Concat(ranked(KindBytes, "sheet/divide", "calc"), ranked(KindBytes, "sheet/divide/perturbation/looped/go", "calc"))
	head := sheets()
	head.Corpora[2].Rows[2].Cases[2].Gap = Text{{Text: "calc misses the cycle (#13)"}}
	head.Corpora[2].Rows[2].Cases[2].KnownGap = true
	for _, h := range Compare(sheets(), head, changes).Hypercases {
		if h.Archive == divideA && h.Test == "calc/go" && (h.Mark != MarkGap || h.Kind != KindBytes) {
			t.Errorf("divide × calc marked %s, of kind %s, want %s, %s", h.Mark, h.Kind, MarkGap, KindBytes)
		}
	}
}

// TestCompareSummary: a hypercase counts its members of each kind, in
// Kinds' order, and those that are a case at the head alone, at the base
// alone, at both and at neither.
func TestCompareSummary(t *testing.T) {
	base, head := sheets(), sheets()
	// divide's broken goes, and wide comes, in its place; at the head,
	// converting stops at parse on divide's base; looped declined divide at
	// the base, and runs on it at the head.
	head.Corpora[2].Rows[1] = Row{Input: "sheet/divide/variant/wide", ID: address("sheet/divide/variant/wide"), Archive: divideA, Prefix: "variant/wide/", Kind: HandVariant, Name: "wide", Flaws: []Stated{}, Cases: []Case{
		goCase(Case{Test: "resolve", Present: true, Outcome: "passed", State: "passed"}),
	}}
	head.Corpora[2].Rows[0].Cases[1] = goCase(Case{Test: "resolve", Present: true, Outcome: "stopped parse", State: "stopped", Detail: "parse"})
	base.Corpora[2].Rows = slices.Delete(base.Corpora[2].Rows, 2, 3)
	base.Archives[0].Sections = append(base.Archives[0].Sections, Section{Name: "perturbation/looped/go/declined", Data: "A1 already refers to itself\n"})
	changes := slices.Concat(
		ranked(KindOutcome, "sheet/divide", "resolve"),
		ranked(KindAppeared, "sheet/divide/variant/wide", "resolve"),
		ranked(KindDisappeared, "sheet/divide/variant/broken", "resolve"),
		ranked(KindAppeared, "sheet/divide/perturbation/looped/go", "resolve"),
	)
	for _, h := range Compare(base, head, changes).Hypercases {
		if h.Archive != divideA || h.Test != "resolve/go" {
			continue
		}
		// looped's gap, which marks its case at the head, is new.
		if want := []KindCount{{KindOutcome, 1}, {KindDisappeared, 1}, {KindAppeared, 2}, {KindGap, 1}}; !reflect.DeepEqual(h.Kinds, want) {
			t.Errorf("divide × resolve's kinds %+v, want %+v", h.Kinds, want)
		}
		// divide's base is a case at the base alone, wide and looped at the
		// head alone, and broken, stopped at the base, at neither.
		if got := [4]int{h.Added, h.Removed, h.Changed, h.Other}; got != [4]int{2, 1, 0, 1} {
			t.Errorf("divide × resolve's added, removed, changed and other %v, want [2 1 0 1]", got)
		}
		return
	}
	t.Errorf("divide × resolve has no change")
}

// TestCompareCounts: the changes count the hypercases of each mark, and
// the variants of each kind, each once over every hypercase, each in its
// order, a mark or a kind with none left out.
func TestCompareCounts(t *testing.T) {
	changes := slices.Concat(orderChanges(), ranked(KindBytes, "sheet/divide/perturbation/looped/go", "calc"), ranked(KindBytes, "csv/prices", "parse"))
	ch := Compare(sheets(), sheets(), changes)
	if want := []MarkCount{{MarkFailed, 1}, {MarkGap, 1}, {MarkPassed, 4}}; !reflect.DeepEqual(ch.Marks, want) {
		t.Errorf("marks %+v, want %+v", ch.Marks, want)
	}
	// divide × calc has two members of bytes changed, divide's base and
	// looped; prices' bytes changed under calc and parse, and it counts
	// once.
	if want := []KindCount{{KindOutcome, 2}, {KindBytes, 4}}; !reflect.DeepEqual(ch.Kinds, want) {
		t.Errorf("kinds %+v, want %+v", ch.Kinds, want)
	}
	if ch := Compare(sheets(), sheets(), nil); len(ch.Marks)+len(ch.Kinds) != 0 || ch.Marks == nil || ch.Kinds == nil {
		t.Errorf("with no change, marks %#v and kinds %#v, want both empty", ch.Marks, ch.Kinds)
	}
}

// TestCompareChanged: a member that is a case at both revisions counts as
// changed.
func TestCompareChanged(t *testing.T) {
	for _, h := range Compare(sheets(), sheets(), ranked(KindBytes, "sheet/divide", "calc")).Hypercases {
		if got := [4]int{h.Added, h.Removed, h.Changed, h.Other}; got != [4]int{0, 0, 1, 0} {
			t.Errorf("divide × calc's added, removed, changed and other %v, want [0 0 1 0]", got)
		}
	}
}

// layoutOf returns the row groups and the groups of tests of a layout, each
// as its type, its group and its members, by archive or by name, each
// with its mark.
func layoutOf(ch *Changes) (rows, tests [][]string) {
	for _, g := range ch.Rows {
		r := []string{g.Type, g.Mark}
		for _, in := range g.Inputs {
			r = append(r, in.Archive+" "+in.Mark)
		}
		rows = append(rows, r)
	}
	for _, g := range ch.TestGroups {
		c := []string{g.Type, g.Mark}
		for _, tt := range g.Tests {
			c = append(c, tt.Name+" "+tt.Mark)
		}
		tests = append(tests, c)
	}
	return rows, tests
}

// TestCompareLayout: row groups and groups of tests, and in each its inputs
// or its tests, are those with a change first, by their most significant
// change, then the rest, in the head's order; each counts its members
// with a change, the inputs and tests with none are counted, unchanged or
// unreached, and each input lists its variants with a change, by their
// most significant change, and counts the rest.
func TestCompareLayout(t *testing.T) {
	ch := Compare(sheets(), sheets(), orderChanges())
	rows, tests := layoutOf(ch)
	if want := [][]string{
		{"Sheet", MarkFailed, loopA + " " + MarkFailed, divideA + " " + MarkGap, emptyA + " "},
		{"CSV", MarkPassed, pricesA + " " + MarkPassed},
		{"Grid", "", wideA + " "},
	}; !reflect.DeepEqual(rows, want) {
		t.Errorf("rows\n got %v\nwant %v", rows, want)
	}
	if want := [][]string{
		{"Sheet", MarkFailed, "calc " + MarkFailed, "parse " + MarkPassed},
		{"Parsed", MarkGap, "resolve " + MarkGap, "format "},
		{"CSV", "", "import "}, {"raw:grid", "", "count "}, {"Grid", "", "gridparse "}, {"Graph", "", "evaluate "},
	}; !reflect.DeepEqual(tests, want) {
		t.Errorf("groups of tests\n got %v\nwant %v", tests, want)
	}
	if got := [2]int{ch.Rows[0].Changed, ch.TestGroups[1].Changed}; got != [2]int{2, 1} {
		t.Errorf("the Sheet row group's and the Parsed group of tests' changed %v, want [2 1]", got)
	}
	// wide, of grid, and count and gridparse, over grid alone, are what no
	// change reaches (TestCompareUnreached).
	if want := (Unchanged{Inputs: 1, Tests: 3}); ch.Unchanged != want {
		t.Errorf("unchanged %+v, want %+v", ch.Unchanged, want)
	}
	if want := (Unreached{Inputs: 1, Tests: 2}); ch.Unreached != want {
		t.Errorf("unreached %+v, want %+v", ch.Unreached, want)
	}
	// divide's looped, a known gap under resolve, comes before its base, met
	// under parse and calc.
	divide := ch.Rows[0].Inputs[1]
	if want := []string{"sheet/divide/perturbation/looped/go", "sheet/divide"}; !reflect.DeepEqual(divide.Variants, want) || divide.Unchanged != len(input(t, NewMatrix(sheets()), divideA).Variants)-2 {
		t.Errorf("divide's variants %v, %d unchanged, want %v, and the rest unchanged", divide.Variants, divide.Unchanged, want)
	}
	if ch.Rows[0].Group != 1 || ch.Rows[1].Group != 0 || ch.TestGroups[0].Group != 1 {
		t.Errorf("groups %d, %d and %d, want the head's matrix's 1, 0 and 1", ch.Rows[0].Group, ch.Rows[1].Group, ch.TestGroups[0].Group)
	}
	variants := func(ch *Changes) []string {
		for _, g := range ch.Rows {
			for _, in := range g.Inputs {
				if in.Archive == divideA {
					return in.Variants
				}
			}
		}
		return nil
	}
	// Of two variants whose changes are equally significant, the input's
	// first comes first.
	tie := Compare(sheets(), sheets(), slices.Concat(ranked(KindBytes, "sheet/divide/perturbation/looped/go", "calc"), ranked(KindBytes, "sheet/divide", "parse")))
	if got, want := variants(tie), []string{"sheet/divide", "sheet/divide/perturbation/looped/go"}; !reflect.DeepEqual(got, want) {
		t.Errorf("divide's variants of one kind and mark %v, want %v", got, want)
	}
	// A variant ranks by its most significant change, though it is a less
	// significant member of a more significant hypercase: looped, met under
	// calc, whose broken failed, and a known gap under resolve, comes before
	// the base, met under calc.
	head := sheets()
	head.Corpora[2].Rows[1].Cases[2].Fails = true
	most := Compare(sheets(), head, slices.Concat(
		ranked(KindBytes, "sheet/divide/variant/broken", "calc"), ranked(KindRanges, "sheet/divide/perturbation/looped/go", "calc"),
		ranked(KindBytes, "sheet/divide", "calc"), ranked(KindOutcome, "sheet/divide/perturbation/looped/go", "resolve"),
	))
	if got, want := variants(most), []string{"sheet/divide/variant/broken", "sheet/divide/perturbation/looped/go", "sheet/divide"}; !reflect.DeepEqual(got, want) {
		t.Errorf("divide's variants %v, want %v", got, want)
	}
}

// TestCompareUnreached: an input or a test at both revisions with no
// change is unreached where the change doesn't reach it: an input that no
// test with a change reaches, and a test that reaches no input with a
// change. Any other is unchanged, and where no hypercase changed, every
// one is. A change to prices under import, in the csv corpus alone,
// reaches calc and parse, which run over csv too, and no sheet or grid
// input, nor resolve, format, evaluate, count or gridparse, which don't.
// orderChanges's changes, of csv and sheet inputs, reach empty, format,
// import and evaluate, and not grid's wide, nor count or gridparse, which
// run over grid alone; a change to wide under count reaches those too.
func TestCompareUnreached(t *testing.T) {
	for _, tc := range []struct {
		name      string
		changes   []CaseChange
		unchanged Unchanged
		unreached Unreached
	}{
		{"csv alone", ranked(KindBytes, "csv/prices", "import"), Unchanged{Inputs: 0, Tests: 2}, Unreached{Inputs: 4, Tests: 5}},
		{"csv and sheet", orderChanges(), Unchanged{Inputs: 1, Tests: 3}, Unreached{Inputs: 1, Tests: 2}},
		{"csv, sheet and grid", slices.Concat(orderChanges(), ranked(KindBytes, "grid/wide", "count")), Unchanged{Inputs: 1, Tests: 4}, Unreached{}},
		{"no change", nil, Unchanged{Inputs: 5, Tests: 8}, Unreached{}},
	} {
		t.Run(tc.name, func(t *testing.T) {
			ch := Compare(sheets(), sheets(), tc.changes)
			if ch.Unchanged != tc.unchanged || ch.Unreached != tc.unreached {
				t.Errorf("unchanged %+v and unreached %+v, want %+v and %+v", ch.Unchanged, ch.Unreached, tc.unchanged, tc.unreached)
			}
		})
	}
}

// TestCompareUnreachedVariants: an input's variant with no change is
// unreached where no test with a change reaches its input at a revision
// that has the variant, and unchanged otherwise. Where the sheet corpus
// reaches no test at one revision, divide's spill, missing at both, is
// reached at the other, and so is renamed, which declined divide at both
// or only at the other; renamed, declining divide only where the corpus
// reaches no test, is unreached.
func TestCompareUnreachedVariants(t *testing.T) {
	// alone is the sheets model with the sheet corpus reaching no test.
	alone := func(m *Model) *Model {
		m.Corpora[2].Tests = []string{}
		return m
	}
	// without is the sheets model without renamed.
	without := func(m *Model) *Model {
		m.Corpora[2].Perturbations = slices.DeleteFunc(m.Corpora[2].Perturbations, func(tr Perturbation) bool { return tr.Name == "renamed" })
		m.Archives[0].Sections = slices.DeleteFunc(m.Archives[0].Sections, func(s Section) bool { return s.Name == "perturbation/renamed/go/declined" })
		return m
	}
	for _, tc := range []struct {
		name                 string
		base, head           *Model
		unchanged, unreached int
	}{
		{"reached at the base", sheets(), alone(without(sheets())), 2, 0},
		{"reached at the head", alone(without(sheets())), sheets(), 2, 0},
		{"renamed only where nothing is reached", without(sheets()), alone(sheets()), 1, 1},
	} {
		t.Run(tc.name, func(t *testing.T) {
			io, _ := laidOut(Compare(tc.base, tc.head, nil), divideA, "")
			if io == nil || len(io.Variants) != 3 || io.Unchanged != tc.unchanged || io.Unreached != tc.unreached {
				t.Errorf("divide %+v, want its base, broken and looped changed, %d unchanged and %d unreached", io, tc.unchanged, tc.unreached)
			}
		})
	}
}

// TestCompareVariantRows: an input's variants with no change fold by the
// row a page draws them in, and the fold counts the variants it folds.
// Here divide's perturbation looped made a variant in Rust too. Where
// calc's change in Go is divide's alone, looped's row folds, beside
// broken, renamed and spill, and counts its two variants: Go's unchanged,
// as the change reaches it, and Rust's unreached, as a perturbation's
// variant runs only its language's tests. Where Go's looped changed under
// calc too, looped's row shows, Rust's variant with it, and the fold
// counts the other three alone.
func TestCompareVariantRows(t *testing.T) {
	model := func() *Model {
		m := sheets()
		cp := &m.Corpora[slices.IndexFunc(m.Corpora, func(c Corpus) bool { return c.Name == "sheet" })]
		const in = "sheet/divide/perturbation/looped/rust"
		cp.Rows = append(cp.Rows, Row{Input: in, ID: address(in), Archive: divideA, Prefix: "perturbation/looped/rust/", Kind: PerturbationVariant, Name: "looped", Flaws: []Stated{{Name: "circular", How: "given"}}, Cases: []Case{}})
		return m
	}
	for _, tt := range []struct {
		name               string
		cases              []CaseChange
		variants           []string
		unchanged, unreach int
	}{
		{"divide alone", ranked(KindBytes, "sheet/divide", "calc"), []string{"sheet/divide"}, 4, 1},
		{"divide and Go's looped", append(ranked(KindBytes, "sheet/divide", "calc"), ranked(KindBytes, "sheet/divide/perturbation/looped/go", "calc")...), []string{"sheet/divide", "sheet/divide/perturbation/looped/go"}, 3, 0},
	} {
		io, _ := laidOut(Compare(model(), model(), tt.cases), divideA, "")
		if io == nil {
			t.Fatalf("%s: the layout has no input of %s", tt.name, divideA)
		}
		if !slices.Equal(io.Variants, tt.variants) || io.Unchanged != tt.unchanged || io.Unreached != tt.unreach {
			t.Errorf("%s: divide's variants that changed are %q, with %d unchanged and %d unreached in its folded rows; want %q, with %d and %d", tt.name, io.Variants, io.Unchanged, io.Unreached, tt.variants, tt.unchanged, tt.unreach)
		}
	}
}

// TestCompareLayoutGone: an input only the base has sits in the head's
// row group of its type, or in one of its own after the head's where the
// head has none, and so does a test only the base has, in a group of tests;
// a variant only the base has is among its input's variants with a
// change. The type nodes only the base has, which name those groups, are
// the changes' Types, by ID.
func TestCompareLayoutGone(t *testing.T) {
	head := sheets()
	head.Corpora[2].Rows = head.Corpora[2].Rows[:4] // empty goes
	head.Corpora = []Corpus{head.Corpora[0], head.Corpora[2]}
	head.Types = slices.DeleteFunc(head.Types, func(ty Type) bool { return ty.ID == "Grid" || ty.ID == "raw:grid" })
	head.Corpora[1].Rows = slices.Delete(head.Corpora[1].Rows, 1, 2) // and divide's broken
	head.Tests = slices.DeleteFunc(head.Tests, func(c Test) bool { return c.ID == goID("count") || c.ID == goID("gridparse") })
	all := []string{"parse", "resolve", "calc", "format", "evaluate"}
	changes := slices.Concat(
		ranked(KindDisappeared, "sheet/divide/variant/broken", all...),
		ranked(KindDisappeared, "sheet/empty", all...),
		ranked(KindDisappeared, "grid/wide", "gridparse", "count"),
	)
	ch := Compare(sheets(), head, changes)
	var grid, sheet *RowOrder
	for i := range ch.Rows {
		switch ch.Rows[i].Type {
		case "Grid":
			grid = &ch.Rows[i]
		case "Sheet":
			sheet = &ch.Rows[i]
		}
	}
	if grid == nil || grid.Group != -1 || len(grid.Inputs) != 1 || !grid.Inputs[0].Gone || grid.Inputs[0].Archive != wideA {
		t.Errorf("the Grid row group %+v, want one of its own, of wide, gone", grid)
	}
	if sheet == nil || !slices.ContainsFunc(sheet.Inputs, func(in InputOrder) bool { return in.Archive == emptyA && in.Gone }) {
		t.Errorf("the Sheet row group %+v, want empty among its inputs, gone", sheet)
	}
	if sheet != nil {
		for _, in := range sheet.Inputs {
			if in.Archive == divideA && !reflect.DeepEqual(in.Variants, []string{"sheet/divide/variant/broken"}) {
				t.Errorf("divide's variants with a change %v, want its gone broken", in.Variants)
			}
		}
	}
	var count *TestGroupOrder
	for i := range ch.TestGroups {
		if ch.TestGroups[i].Type == "raw:grid" {
			count = &ch.TestGroups[i]
		}
	}
	if count == nil || count.Group != -1 || len(count.Tests) != 1 || !reflect.DeepEqual(count.Tests[0], TestOrder{Name: "count", Langs: []TestLangOrder{{TestLang: TestLang{Lang: "go", Test: "count/go"}, Gone: true}}, Gone: true, Mark: MarkPassed, Kind: KindDisappeared}) {
		t.Errorf("the raw:grid group of tests %+v, want one of its own, of count, gone", count)
	}
	if last := ch.Rows[len(ch.Rows)-1]; last.Mark != "" {
		t.Errorf("the last row group %+v, want one with no change", last)
	}
	var gone []string
	for _, ty := range ch.Types {
		gone = append(gone, ty.ID)
	}
	if want := []string{"Grid", "raw:grid"}; !slices.Equal(gone, want) {
		t.Errorf("the type nodes only the base has are %q, want %q", gone, want)
	}
}

// quiet is the sheets model with a notes corpus that runs no test and a
// drafts corpus, whose lint runs over it, that has no input: an input and
// a test with no hypercase.
func quiet() *Model {
	m := sheets()
	m.Types = append(m.Types, Type{ID: "Notes", Corpus: "notes"}, Type{ID: "Drafts", Corpus: "drafts"})
	at := slices.IndexFunc(m.Tests, func(c Test) bool { return c.ID == goID("parse") })
	m.Tests = slices.Insert(m.Tests, at, goTest(Test{Name: "lint", Kind: Suite, Consumes: "Drafts", Corpora: []string{"drafts"}, Paths: []Path{{Corpus: "drafts", Converters: []string{}}}}))
	m.Corpora = append(m.Corpora,
		Corpus{Name: "notes", Type: "Notes", Perturbations: []Perturbation{}, Tests: []string{}, Rows: []Row{
			{Input: "notes/todo", ID: address("notes/todo"), Archive: todoA, Kind: Base, Flaws: []Stated{}, Cases: []Case{}},
		}},
		Corpus{Name: "drafts", Type: "Drafts", Perturbations: []Perturbation{}, Tests: goNames("lint"), Rows: []Row{}},
	)
	m.Archives = append(m.Archives, Archive{Path: todoA, Sections: []Section{}})
	return m
}

const todoA = "testdata/notes/todo.txtar"

// laidOut returns the input and the test a Changes lays out by archive
// and by the test's name, as evaluate, or nil.
func laidOut(ch *Changes, archive, test string) (*InputOrder, *TestOrder) {
	var io *InputOrder
	var to *TestOrder
	for _, g := range ch.Rows {
		for i := range g.Inputs {
			if g.Inputs[i].Archive == archive {
				io = &g.Inputs[i]
			}
		}
	}
	for _, g := range ch.TestGroups {
		for i := range g.Tests {
			if g.Tests[i].Name == test {
				to = &g.Tests[i]
			}
		}
	}
	return io, to
}

// TestCompareGoneQuiet: an input only the base has with no hypercase that
// changed, and a test only the base has likewise, are gone, never
// unchanged: each keeps its place in the layout, and neither counts among
// the inputs and the tests with no change.
func TestCompareGoneQuiet(t *testing.T) {
	ch := Compare(quiet(), sheets(), nil)
	if len(ch.Hypercases) != 0 {
		t.Errorf("hypercases %+v, want none: neither todo nor lint has one", ch.Hypercases)
	}
	if want := Compare(sheets(), sheets(), nil).Unchanged; ch.Unchanged != want {
		t.Errorf("unchanged %+v, want %+v, the head's alone", ch.Unchanged, want)
	}
	todo, lint := laidOut(ch, todoA, "lint")
	if todo == nil || !todo.Gone || todo.New || todo.Mark != "" {
		t.Errorf("todo %+v, want it laid out, gone, with no change", todo)
	}
	if lint == nil || !lint.Gone || lint.New || lint.Mark != "" {
		t.Errorf("lint %+v, want it laid out, gone, with no change", lint)
	}
}

// TestCompareNewQuiet: an input only the head has with no hypercase that
// changed, and a test only the head has likewise, are new, never
// unchanged: each is marked new in the layout, and neither counts among
// the inputs and the tests with no change.
func TestCompareNewQuiet(t *testing.T) {
	ch := Compare(sheets(), quiet(), nil)
	if len(ch.Hypercases) != 0 {
		t.Errorf("hypercases %+v, want none: neither todo nor lint has one", ch.Hypercases)
	}
	if want := Compare(sheets(), sheets(), nil).Unchanged; ch.Unchanged != want {
		t.Errorf("unchanged %+v, want %+v, the base's alone", ch.Unchanged, want)
	}
	if !reflect.DeepEqual(ch.NewInputs, []string{todoA}) || !reflect.DeepEqual(ch.NewTests, []string{"lint/go"}) {
		t.Errorf("new inputs %v and tests %v, want [%s] and [lint/go]", ch.NewInputs, ch.NewTests, todoA)
	}
	todo, lint := laidOut(ch, todoA, "lint")
	if todo == nil || !todo.New || todo.Gone || todo.Mark != "" {
		t.Errorf("todo %+v, want it laid out, new, with no change", todo)
	}
	if lint == nil || !lint.New || lint.Gone || lint.Mark != "" {
		t.Errorf("lint %+v, want it laid out, new, with no change", lint)
	}
	// What both revisions have is new to neither.
	for _, g := range ch.Rows {
		for _, io := range g.Inputs {
			if io.New != (io.Archive == todoA) {
				t.Errorf("input %s new %v", io.Archive, io.New)
			}
		}
	}
	for _, g := range ch.TestGroups {
		for _, to := range g.Tests {
			if to.New != (to.Name == "lint") {
				t.Errorf("test %s new %v", to.Name, to.New)
			}
		}
	}
}

// TestCompareTestsByName: the tests only the base has, and those only the
// head has, are each in the order of their names, then their languages, as
// the matrix's are: lint before lint-x, though lint/go sorts after
// lint-x/go as a string.
func TestCompareTestsByName(t *testing.T) {
	lints := quiet()
	at := slices.IndexFunc(lints.Tests, func(c Test) bool { return c.ID == goID("lint") })
	lints.Tests = slices.Insert(lints.Tests, at+1, goTest(Test{Name: "lint-x", Kind: Suite, Consumes: "Drafts", Corpora: []string{"drafts"}, Paths: []Path{{Corpus: "drafts", Converters: []string{}}}}))
	lints.Corpora[len(lints.Corpora)-1].Tests = goNames("lint", "lint-x")
	want := goNames("lint", "lint-x")
	var gone []string
	for _, g := range Compare(lints, sheets(), nil).Tests {
		gone = append(gone, g.Name)
	}
	if !slices.Equal(gone, want) {
		t.Errorf("tests only the base has %q, want %q", gone, want)
	}
	if got := Compare(sheets(), lints, nil).NewTests; !slices.Equal(got, want) {
		t.Errorf("tests only the head has %q, want %q", got, want)
	}
}

// TestCompareReportOnly: what a case records changes only as the report
// ranks it: an outcome and an inputs file that differ between the
// revisions are no change where the report ranks none, though the view
// sees them differ.
func TestCompareReportOnly(t *testing.T) {
	base := sheets()
	row := &base.Corpora[2].Rows[0]                                                // sheet/divide
	row.Cases[2].Outcome, row.Cases[2].Codes = "passed\ncodes P1", []string{"P1"}  // calc
	row.Cases[0].Inputs = []Map{{Path: "graph.txt", All: true, Ranges: []Range{}}} // parse
	ch := Compare(base, sheets(), nil)
	for _, test := range []string{"calc/go", "parse/go"} {
		if m := memberOf(ch, divideA, test, "sheet/divide"); m != nil {
			t.Errorf("divide × %s: %+v, want no change, as the report ranks none", test, m)
		}
	}
	ch = Compare(base, sheets(), ranked(KindOutcome, "sheet/divide", "calc"))
	if m := memberOf(ch, divideA, "calc/go", "sheet/divide"); m == nil || !slices.Equal(m.Kinds, []string{KindOutcome}) {
		t.Errorf("divide × calc, ranked: %+v, want outcome changed", m)
	}
}

// TestCompareMarkNotRun: a case that ran nothing is never failed, as a
// hypercase's mark counts its cases alone. A gap added to a case
// where converting stopped is misplaced, a problem with the archive and no
// known gap, so it is neither failed nor gap, but passed, and the
// change says it is misplaced; and a case whose converting now stops, with
// a file left beside it, which the run fails, is passed.
func TestCompareMarkNotRun(t *testing.T) {
	head := sheets()
	kase := &head.Corpora[2].Rows[1].Cases[1] // sheet/divide/variant/broken × resolve, stopped at parse
	kase.Gap, kase.Misplaced = Text{{Text: "resolve should run on broken (#12)"}}, true
	ch := Compare(sheets(), head, nil)
	if m := memberOf(ch, divideA, "resolve/go", "sheet/divide/variant/broken"); m == nil || m.Mark != MarkPassed || !slices.Equal(m.Kinds, []string{KindGap}) || !m.ToMisplaced || m.FromMisplaced {
		t.Errorf("broken × resolve: %+v, want passed, its gap changed, and misplaced at the head", m)
	}
	head = sheets()
	kase = &head.Corpora[2].Rows[0].Cases[1] // sheet/divide × resolve, passed at the base
	kase.Outcome, kase.State, kase.Detail, kase.Files = "stopped parse", "stopped", "parse", []string{"stdout.txt"}
	ch = Compare(sheets(), head, ranked(KindOutcome, "sheet/divide", "resolve"))
	if m := memberOf(ch, divideA, "resolve/go", "sheet/divide"); m == nil || m.Mark != MarkPassed || m.To != StandStopped {
		t.Errorf("divide × resolve: %+v, want passed, stopped", m)
	}
}

// TestCompareGapBesideDecline: a perturbation with a row is one that
// made a variant, whatever its declined section says, so a gap on
// its row's case is read at either revision: a gap still in the
// archive never reads as removed. One that made no variant has no row,
// and no case a gap can mark.
func TestCompareGapBesideDecline(t *testing.T) {
	head := sheets()
	for i := range head.Archives {
		if head.Archives[i].Path == divideA {
			head.Archives[i].Sections = append(head.Archives[i].Sections, Section{Name: "perturbation/looped/go/declined", Data: "the sheet divides\n"})
		}
	}
	row := &head.Corpora[2].Rows[2] // sheet/divide/perturbation/looped/go
	row.Cases = []Case{goCase(Case{Test: "resolve", Gap: Text{{Text: "resolve misses the cycle (#9)"}}, Codes: []string{}, Files: []string{}, Product: []string{}})}
	ch := Compare(sheets(), head, ranked(KindDisappeared, "sheet/divide/perturbation/looped/go", "resolve"))
	m := memberOf(ch, divideA, "resolve/go", "sheet/divide/perturbation/looped/go")
	if m == nil || m.To != StandNoOutcome || slices.Contains(m.Kinds, KindGap) || plainText(m.ToGap) != "resolve misses the cycle (#9)" {
		t.Errorf("looped × resolve: %+v, want no outcome, its gap the same", m)
	}
}

// TestCompareMarkUndeclared: under a test no registry lists, a
// change is marked by its case's verdict, as under any other: the
// outcome is the test's own, whoever declares it.
func TestCompareMarkUndeclared(t *testing.T) {
	head := sheets()
	for i, c := range head.Tests {
		if c.ID == goID("calc") {
			head.Tests[i].Kind = ""
		}
	}
	if h := hypercase(t, NewMatrix(head), divideA, "calc/go"); h.Mark != MarkPassed {
		t.Fatalf("divide × calc with calc declared by no registry: mark %q, want %q", h.Mark, MarkPassed)
	}
	ch := Compare(sheets(), head, ranked(KindBytes, "sheet/divide", "calc"))
	if m := memberOf(ch, divideA, "calc/go", "sheet/divide"); m == nil || m.Mark != MarkPassed {
		t.Errorf("divide × calc: %+v, want passed", m)
	}
	c := &head.Corpora[2].Rows[0].Cases[2]
	c.Outcome, c.State, c.Fails = "failed", "failed", true
	if h := hypercase(t, NewMatrix(head), divideA, "calc/go"); h.Mark != MarkFailed {
		t.Errorf("divide × calc failed, with calc declared by no registry: mark %q, want %q", h.Mark, MarkFailed)
	}
}

// TestCompareUnplaced: a change of a case in no hypercase, of a
// case neither revision has or under a test its corpus doesn't reach, is
// unplaced.
func TestCompareUnplaced(t *testing.T) {
	changes := slices.Concat(ranked(KindBytes, "sheet/ghost", "calc"), ranked(KindBytes, "csv/prices", "resolve"), ranked(KindBytes, "csv/prices", "calc"))
	ch := Compare(sheets(), sheets(), changes)
	if want := changes[:2]; !reflect.DeepEqual(ch.Unplaced, want) {
		t.Errorf("unplaced %+v, want %+v", ch.Unplaced, want)
	}
}

// TestCompareNoVariantAlone: a perturbation that made no variant at one
// revision, of an input the other doesn't have, is no case at either,
// and is no change, whether it declined the input or its variant is
// missing; the input's base, which appeared, is.
func TestCompareNoVariantAlone(t *testing.T) {
	base := sheets()
	base.Corpora[2].Rows = slices.DeleteFunc(base.Corpora[2].Rows, func(r Row) bool { return r.Archive == loopA })
	base.Archives = slices.DeleteFunc(base.Archives, func(a Archive) bool { return a.Path == loopA })
	all := []string{"parse", "resolve", "calc", "format", "evaluate"}
	for _, pair := range [][2]*Model{{base, sheets()}, {sheets(), base}} {
		rank := KindAppeared
		if pair[1] == base {
			rank = KindDisappeared
		}
		ch := Compare(pair[0], pair[1], ranked(rank, "sheet/loop", all...))
		for _, v := range []string{"sheet/loop/perturbation/looped/go", "sheet/loop/perturbation/spill/go"} {
			if m := memberOf(ch, loopA, "calc/go", v); m != nil {
				t.Errorf("%s, of loop, which only one revision has: %+v, want no change", v, m)
			}
		}
		if m := memberOf(ch, loopA, "calc/go", "sheet/loop"); m == nil || !slices.Equal(m.Kinds, []string{rank}) {
			t.Errorf("loop's base: %+v, want %s", m, rank)
		}
	}
}

// TestCompareNoVariantUnreached: a perturbation that made no variant at
// one revision, in a hypercase of a test that doesn't reach the input
// from its corpus at the other, is no case at either, and is no change;
// the input's base, which appeared, is.
func TestCompareNoVariantUnreached(t *testing.T) {
	// At base, evaluate runs over grid alone.
	base := sheets()
	ev := slices.IndexFunc(base.Tests, func(c Test) bool { return c.ID == goID("evaluate") })
	base.Tests[ev].Corpora = []string{"grid"}
	base.Tests[ev].Paths = base.Tests[ev].Paths[:1]
	sheet := &base.Corpora[2]
	sheet.Tests = slices.DeleteFunc(slices.Clone(sheet.Tests), func(c string) bool { return c == goName("evaluate") })
	for i := range sheet.Rows {
		sheet.Rows[i].Cases = slices.DeleteFunc(slices.Clone(sheet.Rows[i].Cases), func(c Case) bool { return c.TestID == goID("evaluate") })
	}
	var h *Hypercase
	for _, g := range NewMatrix(base).Rows {
		for _, in := range g.Inputs {
			for i := range in.Hypercases {
				if in.Archive == loopA && in.Hypercases[i].Test == "evaluate/go" {
					h = &in.Hypercases[i]
				}
			}
		}
	}
	if h == nil || h.Unreached == "" {
		t.Fatalf("loop × evaluate at base: %+v, want unreached", h)
	}
	for _, pair := range [][2]*Model{{base, sheets()}, {sheets(), base}} {
		rank := KindAppeared
		if pair[1] == base {
			rank = KindDisappeared
		}
		ch := Compare(pair[0], pair[1], ranked(rank, "sheet/loop", "evaluate"))
		for _, v := range []string{"sheet/loop/perturbation/looped/go", "sheet/loop/perturbation/spill/go"} {
			if m := memberOf(ch, loopA, "evaluate/go", v); m != nil {
				t.Errorf("%s, under evaluate, which reaches loop at only one revision: %+v, want no change", v, m)
			}
		}
		if m := memberOf(ch, loopA, "evaluate/go", "sheet/loop"); m == nil || !slices.Equal(m.Kinds, []string{rank}) {
			t.Errorf("loop's base: %+v, want %s", m, rank)
		}
	}
}

// TestCompareLanguagesReach: an input a test reaches in one of its
// languages is reached by a test with a change wherever the test changed
// in any language, so it folds as unchanged, not unreached. Here calc runs
// over csv and sheet in Go, and over sheet alone in Rust, and only Rust's
// calc changed, on divide: csv's inputs are unchanged, as calc reaches
// them in Go, and grid's, which no language of calc reaches, unreached.
func TestCompareLanguagesReach(t *testing.T) {
	base, head := sheets(), sheets()
	inRust(base, "calc")
	inRust(head, "calc")
	ch := Compare(base, head, []CaseChange{{Input: "sheet/divide", Test: archive.NewTestID("calc", "rust").String(), Rank: KindBytes, Files: []FileChange{}}})
	csv, grid := 0, 0
	for _, c := range head.Corpora {
		switch c.Name {
		case "csv":
			csv = len(slices.DeleteFunc(slices.Clone(c.Rows), func(r Row) bool { return r.Kind != Base }))
		case "grid":
			grid = len(slices.DeleteFunc(slices.Clone(c.Rows), func(r Row) bool { return r.Kind != Base }))
		}
	}
	if csv == 0 || grid == 0 {
		t.Fatalf("csv has %d inputs and grid %d, want some of each", csv, grid)
	}
	// sheet's inputs but divide are unchanged too: calc reaches them in
	// both languages.
	sheet := len(slices.DeleteFunc(slices.Clone(head.Corpora[slices.IndexFunc(head.Corpora, func(c Corpus) bool { return c.Name == "sheet" })].Rows), func(r Row) bool { return r.Kind != Base })) - 1
	if got, want := ch.Unchanged.Inputs, csv+sheet; got != want {
		t.Errorf("unchanged inputs %d, want %d: csv's %d and sheet's %d but divide", got, want, csv, sheet)
	}
	if got, want := ch.Unreached.Inputs, grid; got != want {
		t.Errorf("unreached inputs %d, want grid's %d", got, want)
	}
}

// TestCompareLanguagesRegrouped: given a base, a language's test only the
// base has is a language of the head's test of its name, in whichever
// group the head has it, and counts as one test with it. Here the base has
// lint/rust, which no registry lists, so no language's registry gives lint
// a type and it is in the group with no type, and the head has no
// lint/rust, but lint/go, which Go's registry lists as a suite of Sheet,
// as calc is. Each copies calc's cases on the sheet corpus's inputs.
func TestCompareLanguagesRegrouped(t *testing.T) {
	base, head := sheets(), sheets()
	lint := func(m *Model, id archive.TestID, listed bool) {
		c := m.Tests[slices.IndexFunc(m.Tests, func(c Test) bool { return c.ID == goID("calc") })]
		c.ID, c.Name = id, id.String()
		if !listed {
			c.Kind, c.Consumes, c.From, c.To, c.Paths = "", "", "", "", nil
		}
		m.Tests = append(m.Tests, c)
		cp := &m.Corpora[slices.IndexFunc(m.Corpora, func(c Corpus) bool { return c.Name == "sheet" })]
		cp.Tests = append(cp.Tests, c.Name)
		for ri := range cp.Rows {
			r := &cp.Rows[ri]
			if r.Kind == PerturbationVariant && id.Lang() == "rust" {
				continue
			}
			k := r.Cases[slices.IndexFunc(r.Cases, func(k Case) bool { return k.TestID == goID("calc") })]
			k.Test, k.TestID = c.Name, c.ID
			r.Cases = append(r.Cases, k)
		}
	}
	lint(base, archive.NewTestID("lint", "rust"), false)
	lint(head, goID("lint"), true)
	ch := Compare(base, head, nil)
	type at struct {
		typ string
		to  TestOrder
	}
	var lints []at
	for _, g := range ch.TestGroups {
		for _, to := range g.Tests {
			if to.Name == "lint" {
				lints = append(lints, at{g.Type, to})
			}
		}
	}
	if len(lints) == 0 {
		t.Fatalf("the layout has no test named lint")
	}
	want := []at{{"Sheet", TestOrder{Name: "lint", Langs: []TestLangOrder{
		{TestLang: TestLang{Lang: "go", Test: "lint/go"}, New: true},
		{TestLang: TestLang{Lang: "rust", Test: "lint/rust"}, Gone: true},
	}, Mark: lints[0].to.Mark, Kind: lints[0].to.Kind}}}
	if !reflect.DeepEqual(lints, want) {
		t.Errorf("the layout's tests named lint are\n%+v\nwant\n%+v", lints, want)
	}
	archives := map[string]bool{}
	for _, hc := range ch.Hypercases {
		archives[hc.Archive] = true
	}
	n := 0
	for _, m := range ch.Marks {
		n += m.N
	}
	if n != len(archives) || n == 0 {
		t.Errorf("the marks count %d hypercases, want one for each of the %d inputs whose lint changed", n, len(archives))
	}
}

// TestCompareLanguages: given a base, a test of one name is one test of
// the layout, with its test in each language either revision has; a
// language the head alone has is new, and one the base alone has gone,
// and the test itself is neither while another language is at both. Its
// change is its most significant in any language, and the marks count an
// input's hypercase of it once, whichever of its languages changed: here
// divide × parse changed in Go and in Rust, and counts once.
func TestCompareLanguages(t *testing.T) {
	base, head := sheets(), sheets()
	inRust(base, "format", "parse", "resolve")
	inRust(head, "calc", "format", "parse")
	rustRanked := func(rank, c, test string) CaseChange {
		return CaseChange{Input: c, Test: archive.NewTestID(test, "rust").String(), Rank: rank, Files: []FileChange{}}
	}
	ch := Compare(base, head, slices.Concat(
		ranked(KindBytes, "sheet/divide", "parse"),
		[]CaseChange{rustRanked(KindBytes, "sheet/divide", "parse"), rustRanked(KindBytes, "sheet/loop", "format")},
	))
	lane := func(l, test string, gone, new bool) TestLangOrder {
		return TestLangOrder{TestLang: TestLang{Lang: l, Test: test}, Gone: gone, New: new}
	}
	want := map[string][]TestOrder{
		"Parsed": {
			{Name: "format", Langs: []TestLangOrder{lane("go", "format/go", false, false), lane("rust", "format/rust", false, false)}, Mark: MarkFailed, Kind: KindBytes},
			{Name: "resolve", Langs: []TestLangOrder{lane("go", "resolve/go", false, false), lane("rust", "resolve/rust", true, false)}, Mark: MarkPassed, Kind: KindStanding},
		},
		"Sheet": {
			{Name: "calc", Langs: []TestLangOrder{lane("go", "calc/go", false, false), lane("rust", "calc/rust", false, true)}, Mark: MarkFailed, Kind: KindStanding},
			{Name: "parse", Langs: []TestLangOrder{lane("go", "parse/go", false, false), lane("rust", "parse/rust", false, false)}, Mark: MarkPassed, Kind: KindBytes},
		},
	}
	for _, g := range ch.TestGroups {
		if w, ok := want[g.Type]; ok && !reflect.DeepEqual(g.Tests, w) {
			t.Errorf("the %s group's tests\n got %+v\nwant %+v", g.Type, g.Tests, w)
		}
	}
	if !reflect.DeepEqual(ch.Tests, []GoneTest{{Name: "resolve/rust", Type: "Parsed"}}) || !reflect.DeepEqual(ch.NewTests, []string{"calc/rust"}) {
		t.Errorf("gone tests %+v and new tests %v, want resolve/rust gone and calc/rust new", ch.Tests, ch.NewTests)
	}
	// loop × format and loop × calc failed; divide × parse, divide × calc,
	// empty × calc, and resolve's three hypercases passed.
	if want := []MarkCount{{MarkFailed, 2}, {MarkPassed, 6}}; !reflect.DeepEqual(ch.Marks, want) {
		t.Errorf("marks %+v, want %+v", ch.Marks, want)
	}
}

// countsOf is each test of a layout named count, by its group's type, with its
// languages, each marked gone or new where it is, and whether it has a change.
func countsOf(ch *Changes) []string {
	var out []string
	for _, g := range ch.TestGroups {
		for _, to := range g.Tests {
			if to.Name != "count" {
				continue
			}
			s := g.Type + ":"
			for _, l := range to.Langs {
				s += " " + l.Lang
				if l.Gone {
					s += " gone"
				}
				if l.New {
					s += " new"
				}
			}
			if to.Mark != "" {
				s += " changed"
			}
			out = append(out, s)
		}
	}
	return out
}

// TestCompareRawViews: given a base, a test of the layout is a test of the
// head's matrix, by its group and its name, as the page's is, though another
// group has a test of its name. Here Go's count is over the raw input view of
// the grid corpus and Rust's over that of the grid and sheet corpora, in two
// groups, as TestNewMatrixRawViews shows. Where both changed on wide, each is a
// hypercase of its own, and each test of count has its change. Where only Go's
// changed, the sheet corpus's inputs, which of the two only Rust's reaches, are
// unreached. A language's test only the base has is a language of the head's
// test of its name in the base's group of it, where the head has one there, as
// zig's count over the raw input view of the grid corpus is Go's count's; one
// whose group the head has no test of its name in, while it has one in two
// groups, is a test of its own, in the base's group, as zig's count no registry
// lists, in the last group, is.
func TestCompareRawViews(t *testing.T) {
	model := func(languages ...string) *Model {
		m := sheets()
		rawViews(m, languages...)
		return m
	}
	rustCount := CaseChange{Input: "grid/wide", Test: archive.NewTestID("count", "rust").String(), Rank: KindBytes, Files: []FileChange{}}
	ch := Compare(model("rust"), model("rust"), append(ranked(KindBytes, "grid/wide", "count"), rustCount))
	if got, want := countsOf(ch), []string{"raw:grid: go changed", "raw: rust changed"}; !slices.Equal(got, want) {
		t.Errorf("where Go's and Rust's count changed on wide, the layout's tests named count are %q, want %q", got, want)
	}
	n := 0
	for _, m := range ch.Marks {
		n += m.N
	}
	if n != 2 {
		t.Errorf("where Go's and Rust's count changed on wide, the marks count %d hypercases, want 2", n)
	}

	ch = Compare(model("rust"), model("rust"), ranked(KindBytes, "grid/wide", "count"))
	if ch.Unchanged.Inputs != 0 || ch.Unreached.Inputs != 4 {
		t.Errorf("where Go's count alone changed on wide, %d inputs are unchanged and %d unreached, want none unchanged and the other 4 unreached", ch.Unchanged.Inputs, ch.Unreached.Inputs)
	}

	listedZig := model("rust")
	zig := listedZig.Tests[slices.IndexFunc(listedZig.Tests, func(c Test) bool { return c.ID == goID("count") })]
	zig.ID = archive.NewTestID("count", "zig")
	zig.Name = zig.ID.String()
	listedZig.Tests = append(listedZig.Tests, zig)
	grid := &listedZig.Corpora[slices.IndexFunc(listedZig.Corpora, func(c Corpus) bool { return c.Name == "grid" })]
	grid.Tests = append(grid.Tests, zig.Name)
	grid.Rows[0].Cases = append(grid.Rows[0].Cases, Case{Test: zig.Name, TestID: zig.ID, Present: true, Outcome: "passed", State: "passed", Files: []string{}, Product: []string{}})
	unlistedZig := model("rust", "zig")
	unlisted(unlistedZig, "count", "zig")
	for _, tt := range []struct {
		what string
		base *Model
		want []string
	}{
		{"zig's count over the raw input view of the grid corpus", listedZig, []string{"raw:grid: go zig gone changed", "raw: rust"}},
		{"zig's count no registry lists", unlistedZig, []string{": zig gone changed", "raw:grid: go", "raw: rust"}},
	} {
		if got := countsOf(Compare(tt.base, model("rust"), nil)); !slices.Equal(got, tt.want) {
			t.Errorf("where the base alone has %s, the layout's tests named count are %q, want %q", tt.what, got, tt.want)
		}
	}
}

// TestCompareOtherLanguagesVariants: given a base, an input's variant counts
// unchanged only where a test with a change runs on it, and a test runs on a
// perturbation's variant only in the perturbation's language. Here only Rust
// runs audit, which changed on divide alone, and divide has Go's perturbations'
// variants: its hand-written variant is unchanged, and the variants Go's
// looped, renamed and spill make or would make unreached.
func TestCompareOtherLanguagesVariants(t *testing.T) {
	model := func() *Model {
		m := sheets()
		calc := m.Tests[slices.IndexFunc(m.Tests, func(c Test) bool { return c.ID == goID("calc") })]
		audit := calc
		audit.ID = archive.NewTestID("audit", "rust")
		audit.Name, audit.Corpora, audit.Paths = audit.ID.String(), []string{"sheet"}, []Path{{Corpus: "sheet", Converters: []string{}}}
		m.Tests = append(m.Tests, audit)
		cp := &m.Corpora[slices.IndexFunc(m.Corpora, func(c Corpus) bool { return c.Name == "sheet" })]
		cp.Tests = append(cp.Tests, audit.Name)
		for ri := range cp.Rows {
			if r := &cp.Rows[ri]; r.Kind != PerturbationVariant {
				k := r.Cases[slices.IndexFunc(r.Cases, func(k Case) bool { return k.TestID == goID("calc") })]
				k.Test, k.TestID = audit.Name, audit.ID
				r.Cases = append(r.Cases, k)
			}
		}
		return m
	}
	ch := Compare(model(), model(), []CaseChange{{Input: "sheet/divide", Test: archive.NewTestID("audit", "rust").String(), Rank: KindBytes, Files: []FileChange{}}})
	io, _ := laidOut(ch, divideA, "audit")
	if io == nil {
		t.Fatalf("the layout has no input of %s", divideA)
	}
	if !slices.Equal(io.Variants, []string{"sheet/divide"}) || io.Unchanged != 1 || io.Unreached != 3 {
		t.Errorf("divide's variants that changed are %q, with %d unchanged and %d unreached, want sheet/divide, with 1 unchanged and 3 unreached", io.Variants, io.Unchanged, io.Unreached)
	}
}
