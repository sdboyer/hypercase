package view

import (
	"cmp"
	"slices"
	"strings"

	"github.com/sdboyer/hypercase/archive"
)

// A Todo is what a person has to do about the revision, or, given
// Changes, about the change: the lists a page shows a switch away from its
// matrix, in the order a person takes them up, each one only where it has
// something in it. A case
// is in one list at most, the first of these that takes it:
//
//   - TodoFailed, TodoClosed, TodoMisplaced and TodoNoOutcome, which the
//     run fails or refuses, or an update has yet to write, whatever
//     changed, TodoNoOutcome's missing variant taking every change of its
//     variant, under each test;
//   - TodoApprove, given Changes: every other case that changed;
//   - TodoGaps: every other known gap.
//
// No list has a member of a hypercase whose corpus doesn't reach its test
// (StandUnreached), which the matrix counts in none. A page shows them in
// Lists' order, which puts TodoApprove first.
type Todo struct {
	Lists []TodoList `json:"lists"`
}

// The kinds of a to-do list, in the order a page shows them.
const (
	// TodoApprove is, given Changes, the cases that changed and that no
	// list before it in the order of taking takes: those whose outputs are
	// new, changed or removed, which a person approves against what their
	// test received, then those with a change no output records. Its
	// groups are the kinds of change, in TodoKinds' order.
	TodoApprove = "approve"
	// TodoUnplaced is, given Changes, the report's changes of cases in no
	// hypercase (Changes.Unplaced), which a page opens no case of.
	TodoUnplaced = "unplaced"
	// TodoFindings is, given Changes, the corpus checks whose findings
	// changed, which a person approves as a case's outputs.
	TodoFindings = "findings"
	// TodoFailed is the cases the run fails as committed (Case.Fails) but
	// the closed gaps: grouped by their outcome's state, failed, panicked,
	// or skipped under a test with no probe.
	TodoFailed = "failed"
	// TodoClosed is the cases a gap marks whose test passed
	// (Case.Closed), and the perturbations' variants a gap marks that are
	// the same as the other languages' (Row.GapClosed), each with no test:
	// a gap that is closed, which the run fails until the gap is removed.
	TodoClosed = "closed"
	// TodoMisplaced is the cases a gap marks that ran nothing
	// (Case.Misplaced), which the run refuses.
	TodoMisplaced = "misplaced"
	// TodoNoOutcome is what an update has yet to write: the cases with no
	// outcome under a test their corpus reaches (StandNoOutcome), grouped
	// apart from the perturbations whose variant is missing (StandMissing),
	// each once, with no test.
	TodoNoOutcome = "nooutcome"
	// TodoProblems is what the loader found that it can't show as it is,
	// at the head, but for the misplaced gaps TodoMisplaced shows.
	TodoProblems = "problems"
	// TodoGaps is the known gaps no list before it takes, those that mark
	// a perturbation's variant itself each with no test, grouped by the
	// issue each gap names.
	TodoGaps = "gaps"
)

// TodoKinds are the kinds of change, as TodoApprove groups its cases: the
// new cases first, then those whose outputs changed, those removed, and
// those with a change no output records.
var TodoKinds = []string{KindAppeared, KindOutcome, KindBytes, KindRanges, KindDisappeared, KindGap, KindDeclined, KindStanding}

// The groups of TodoNoOutcome.
const (
	TodoGroupNoOutcome = StandNoOutcome
	TodoGroupMissing   = StandMissing
)

// A TodoList is one list of a Todo. A list of cases has its cases in
// Groups; TodoProblems has Problems instead, TodoFindings Findings, and
// TodoUnplaced Unplaced.
type TodoList struct {
	Kind string `json:"kind"`
	// N counts the list's items: its cases, its problems, its checks or
	// its changes.
	N        int              `json:"n"`
	Groups   []TodoGroup      `json:"groups,omitempty"`
	Problems []Problem        `json:"problems,omitempty"`
	Findings []FindingsChange `json:"findings,omitempty"`
	Unplaced []CaseChange     `json:"unplaced,omitempty"`
}

// A TodoGroup is cases of one list that share what the list groups them
// by, in the head's matrix's order, or, in TodoApprove, in the order of
// Changes' hypercases.
type TodoGroup struct {
	// Kind is the group's: in TodoApprove, its cases' kind of change; in
	// TodoFailed, their outcome's state; in TodoNoOutcome,
	// TodoGroupNoOutcome or TodoGroupMissing; and "" in any other list.
	Kind string `json:"kind,omitempty"`
	// Issue is, in TodoGaps, the issue the group's gaps name: the
	// first link of each gap's text. It is nil for the group of gaps
	// that link to none, which comes last, and in any other list.
	Issue *Segment   `json:"issue,omitempty"`
	Cases []TodoCase `json:"cases"`
}

// A TodoCase is one case of a to-do list, or, in TodoNoOutcome's group
// TodoGroupMissing, one perturbation's missing variant, or, in TodoClosed
// and TodoGaps, one perturbation's variant a gap marks.
type TodoCase struct {
	// Archive is its archive's path, and Name the archive's input's name,
	// its base's Row.Input.
	Archive string `json:"archive"`
	Name    string `json:"name"`
	// Input is its variant, by Row.Input, and Kind and Variant the
	// variant's kind and name, from whichever revision has it, the head
	// first; id is the address Input writes out.
	Input   string `json:"input"`
	id      archive.CaseID
	Kind    string `json:"kind"`
	Variant string `json:"variant,omitempty"`
	// Test is its test, or "" for a missing variant, a variant a gap
	// marks, and a change of a perturbation that made no variant at either
	// revision, whose Tests are the tests whose hypercases it changed in
	// with its kind of change, in Changes' order: the change is the
	// variant's, the same under each, so it is one item for each kind of
	// change.
	Test  string   `json:"test,omitempty"`
	Tests []string `json:"tests,omitempty"`
	// Address is the case's, as Case.Address names it, where a page opens
	// it: where its member opens (Member.Opens), or, in TodoApprove, where
	// it changed. It is "" where none does, as for a missing variant, a
	// variant a gap marks and a case with no outcome.
	Address string `json:"address,omitempty"`
	// Key names the item uniquely in the Todo, for a page to keep what it
	// shows of it by: its address, or, where it has none, its list's kind,
	// its group's kind, its input and its test.
	Key string `json:"key"`
	// L and R are the stages a page's handles open the case at, by ID: its
	// test's immediate input and its output. Its immediate input is what
	// its test received, the stage just before the test's first on the
	// case's first path. Its output is the test's stage that holds the
	// first of its files that changed since the base, or else the test's
	// last: a file converter's own files, after its product. Both are ""
	// where the head has no stages of the case.
	L string `json:"l,omitempty"`
	R string `json:"r,omitempty"`
	// Prev and Next are the addresses of the cases a page opens before
	// it and after it, in the order of the lists a page shows, then of
	// their groups and cases, each "" at the end.
	Prev string `json:"prev,omitempty"`
	Next string `json:"next,omitempty"`
	// Standing is its standing in its hypercase at the head, as
	// Member.Standing gives it, or StandNone where the head lacks the
	// case's variant or its hypercase, as for a variant a gap marks, which
	// is in none.
	Standing string `json:"standing"`
	// Where is, in TodoMisplaced, where its gap is, as the loader's
	// problem names it.
	Where string `json:"where,omitempty"`
	// Issue is, in TodoClosed and TodoMisplaced, the issue its gap
	// names, the first link of its text, or nil where it links to none.
	Issue *Segment `json:"issue,omitempty"`
}

// AddTodo gives the model its Todo, from its matrix, its rows, its
// problems and its Changes. It needs the matrix and the rows' stages.
func (m *Model) AddTodo() {
	t := &todoer{m: m, tests: testIDs(m), taken: map[[2]string]bool{}, missing: map[string]bool{}, misplaced: map[string]bool{}, lists: map[string]*TodoList{}, rows: rowsByInput(m), names: map[string]string{}}
	if m.Changes != nil {
		t.tests = m.Changes.tests
		for _, gi := range m.Changes.Inputs {
			t.names[gi.Archive] = gi.Address
		}
	}
	for _, g := range m.Matrix.Rows {
		for _, in := range g.Inputs {
			t.names[in.Archive] = in.Address
		}
	}
	var gaps []TodoCase
	for _, g := range m.Matrix.Rows {
		for _, in := range g.Inputs {
			for vi, v := range in.Variants {
				if v.Missing {
					t.add(TodoNoOutcome, TodoGroupMissing, nil, nil, t.newCase(&in, vi, "", Member{Standing: StandMissing}))
					t.missing[v.Input] = true
				}
				// A gap that marks a perturbation's variant itself is an
				// item of its own, with no test: a closed one, or a known
				// one. One that marks a variant the archive doesn't record
				// is neither.
				if row, ok := t.rows[v.Input]; ok && row.Gap != nil {
					tc := t.newCase(&in, vi, "", Member{Standing: StandNone})
					switch {
					case row.GapClosed:
						tc.Issue = issueOf(row.Gap)
						t.add(TodoClosed, "", nil, nil, tc)
					case !row.GapUnrecorded:
						gaps = append(gaps, tc)
					}
				}
				for ti, test := range m.Matrix.Tests {
					mb := in.Hypercases[ti].Members[vi]
					if mb == nil {
						continue
					}
					row, hasRow := t.rows[v.Input]
					kase, hasCase := caseAt(row, test)
					tc := t.newCase(&in, vi, test, *mb)
					switch {
					case mb.Standing == StandUnreached:
					case mb.Standing == StandNoOutcome:
						t.add(TodoNoOutcome, TodoGroupNoOutcome, nil, nil, tc)
					case !hasRow || !hasCase || !kase.Present:
					case kase.Misplaced:
						tc.Where, tc.Issue = t.where(kase.Address), issueOf(kase.Gap)
						t.misplaced[kase.Address] = true
						t.add(TodoMisplaced, "", nil, nil, tc)
					case kase.Closed:
						tc.Issue = issueOf(kase.Gap)
						t.add(TodoClosed, "", nil, nil, tc)
					case kase.Fails:
						t.add(TodoFailed, kase.State, nil, nil, tc)
					case kase.KnownGap:
						gaps = append(gaps, tc)
					}
				}
			}
		}
	}
	if ch := m.Changes; ch != nil {
		// A variant's change, as one, under every test it changed under.
		type change struct{ archive, input, kind string }
		under := map[change][]string{}
		for _, hc := range ch.Hypercases {
			for _, mc := range hc.Members {
				if ofVariant(mc) {
					k := change{hc.Archive, mc.Input, mc.Kinds[0]}
					under[k] = append(under[k], hc.Test)
				}
			}
		}
		added := map[change]bool{}
		for _, hc := range ch.Hypercases {
			for _, mc := range hc.Members {
				if t.taken[[2]string{mc.Input, hc.Test}] || t.missing[mc.Input] {
					continue
				}
				tc := t.changedCase(hc, mc)
				if ofVariant(mc) {
					k := change{hc.Archive, mc.Input, mc.Kinds[0]}
					if added[k] {
						continue
					}
					added[k] = true
					tc.Test, tc.Tests, tc.Address = "", under[k], ""
				}
				t.add(TodoApprove, mc.Kinds[0], nil, mc.Files, tc)
			}
		}
		if len(ch.Unplaced) > 0 {
			t.list(TodoUnplaced).Unplaced = ch.Unplaced
		}
		if len(ch.Findings) > 0 {
			t.list(TodoFindings).Findings = ch.Findings
		}
	}
	for _, tc := range gaps {
		if t.taken[[2]string{tc.Input, tc.Test}] {
			continue
		}
		gap := t.rows[tc.Input].Gap
		if tc.Test != "" {
			kase, _ := caseAt(t.rows[tc.Input], tc.Test)
			gap = kase.Gap
		}
		t.add(TodoGaps, "", issueOf(gap), nil, tc)
	}
	for _, p := range m.Problems {
		if !t.misplaced[p.Case] {
			l := t.list(TodoProblems)
			l.Problems = append(l.Problems, p)
		}
	}
	m.Todo = t.done()
}

// A todoer builds a model's Todo.
type todoer struct {
	m *Model
	// tests are the tests of the model, and of the base it compares, by
	// name, as testIDs gives them.
	tests map[string]archive.TestID
	rows  map[string]Row
	// names are the inputs' names, by archive, the head's first.
	names map[string]string
	// taken are the cases some list takes, by input and test, missing the
	// variants TodoNoOutcome takes, and misplaced the addresses of the
	// cases TodoMisplaced takes.
	taken     map[[2]string]bool
	missing   map[string]bool
	misplaced map[string]bool
	lists     map[string]*TodoList
}

// list returns a list of the Todo, making it where it has none.
func (t *todoer) list(kind string) *TodoList {
	l, ok := t.lists[kind]
	if !ok {
		l = &TodoList{Kind: kind}
		t.lists[kind] = l
	}
	return l
}

// add adds a case to a list, in its group of a kind and an issue, with
// its handles, from its files that changed since the base.
func (t *todoer) add(kind, group string, issue *Segment, files []FileChange, tc TodoCase) {
	tc.L, tc.R = t.judge(tc, files)
	tc.Key = tc.Address
	if tc.Key == "" {
		tc.Key = kind + " " + group + " " + caseAddress(tc.id, t.tests[tc.Test])
	}
	l := t.list(kind)
	i := slices.IndexFunc(l.Groups, func(g TodoGroup) bool { return g.Kind == group && issueURL(g.Issue) == issueURL(issue) })
	if i < 0 {
		i = len(l.Groups)
		l.Groups = append(l.Groups, TodoGroup{Kind: group, Issue: issue, Cases: []TodoCase{}})
	}
	l.Groups[i].Cases = append(l.Groups[i].Cases, tc)
	if tc.Test != "" {
		t.taken[[2]string{tc.Input, tc.Test}] = true
	}
}

// newCase returns the to-do case of an input's variant and a test, its
// member in their hypercase.
func (t *todoer) newCase(in *Input, vi int, test string, mb Member) TodoCase {
	v := in.Variants[vi]
	tc := TodoCase{Archive: in.Archive, Name: in.Address, Input: v.Input, id: v.id, Kind: v.Kind, Variant: v.Name, Test: test, Standing: mb.Standing}
	if row, ok := t.rows[v.Input]; ok && test != "" && mb.Opens {
		if kase, ok := caseAt(row, test); ok {
			tc.Address = kase.Address
		}
	}
	return tc
}

// changedCase returns the to-do case of a hypercase's member that changed.
func (t *todoer) changedCase(hc HypercaseChange, mc MemberChange) TodoCase {
	tc := TodoCase{Archive: hc.Archive, Name: t.names[hc.Archive], Input: mc.Input, id: mc.id, Kind: mc.Kind, Variant: mc.Name, Test: hc.Test, Standing: mc.To}
	// A page opens a change whether the head has its case or only the
	// base does.
	tc.Address = mc.Address
	return tc
}

// ofVariant reports whether a member's change is its variant's alone: a
// perturbation's that made no variant at either revision, or that only
// one revision has, which no case records.
func ofVariant(mc MemberChange) bool {
	none := func(s string) bool { return noVariant(s) || s == StandNone }
	return none(mc.From) && none(mc.To)
}

// where returns where the gap that marks a case is, as the problem
// the loader found with it names it, or "".
func (t *todoer) where(address string) string {
	for _, p := range t.m.Problems {
		if p.Case == address {
			return p.Where
		}
	}
	return ""
}

// judge returns the stages a case opens at, as TodoCase's L and R say,
// from its files that changed since the base, or "" for each where the
// head has no stages of it.
func (t *todoer) judge(tc TodoCase, files []FileChange) (l, r string) {
	row, ok := t.rows[tc.Input]
	if !ok || tc.Test == "" {
		return "", ""
	}
	kase, ok := caseAt(row, tc.Test)
	if !ok || len(kase.Paths) == 0 {
		return "", ""
	}
	p := kase.Paths[0]
	test := t.tests[tc.Test]
	product, own := productStage(test), ownStage(test)
	first := slices.Index(p, own)
	if i := slices.Index(p, product); i >= 0 {
		first = i
	}
	if first < 1 {
		return "", ""
	}
	r = p[len(p)-1]
	// A product's changed files are named by the base's via/ names.
	if len(files) > 0 && strings.HasPrefix(files[0].Path, archive.InputID{}.ViaDir(test)) && slices.Contains(p, product) {
		r = product
	}
	return p[first-1], r
}

// done returns the Todo of the lists, in the order a page shows them,
// with each list's count and each case's Prev and Next.
func (t *todoer) done() *Todo {
	td := &Todo{Lists: []TodoList{}}
	for _, kind := range []string{TodoApprove, TodoUnplaced, TodoFindings, TodoFailed, TodoClosed, TodoMisplaced, TodoNoOutcome, TodoProblems, TodoGaps} {
		l, ok := t.lists[kind]
		if !ok {
			continue
		}
		if order, ok := groupOrder[kind]; ok {
			slices.SortStableFunc(l.Groups, func(a, b TodoGroup) int {
				return slices.Index(order, a.Kind) - slices.Index(order, b.Kind)
			})
		}
		if kind == TodoGaps {
			sortIssues(l.Groups)
		}
		l.N = len(l.Problems) + len(l.Findings) + len(l.Unplaced)
		for _, g := range l.Groups {
			l.N += len(g.Cases)
		}
		td.Lists = append(td.Lists, *l)
	}
	var order []*TodoCase
	for li := range td.Lists {
		for gi := range td.Lists[li].Groups {
			g := &td.Lists[li].Groups[gi]
			for ci := range g.Cases {
				if g.Cases[ci].Address != "" {
					order = append(order, &g.Cases[ci])
				}
			}
		}
	}
	for i, tc := range order {
		if i > 0 {
			tc.Prev = order[i-1].Address
		}
		if i+1 < len(order) {
			tc.Next = order[i+1].Address
		}
	}
	return td
}

// groupOrder is the order of each list's groups, where they have one.
var groupOrder = map[string][]string{
	TodoApprove:   TodoKinds,
	TodoFailed:    {"failed", "panicked", "skipped"},
	TodoNoOutcome: {TodoGroupNoOutcome, TodoGroupMissing},
}

// issueURL is an issue's URL, or "" for none.
func issueURL(s *Segment) string {
	if s == nil {
		return ""
	}
	return s.URL
}

// issueOf returns the first link of a gap's text, or nil where it
// has none.
func issueOf(gap Text) *Segment {
	for _, s := range gap {
		if s.URL != "" {
			return &Segment{Text: s.Text, URL: s.URL}
		}
	}
	return nil
}

// sortIssues sorts the groups of known gaps by their issue's text in
// natural order, numbers by value, then by URL, the group of gaps
// that link to none last.
func sortIssues(groups []TodoGroup) {
	slices.SortStableFunc(groups, func(a, b TodoGroup) int {
		switch {
		case a.Issue == nil && b.Issue == nil:
			return 0
		case a.Issue == nil:
			return 1
		case b.Issue == nil:
			return -1
		}
		if c := natural(a.Issue.Text, b.Issue.Text); c != 0 {
			return c
		}
		return strings.Compare(a.Issue.URL, b.Issue.URL)
	})
}

// natural compares two strings run by run, a run of digits with another
// by value, of any length, so sheets#3 comes before sheets#12; runs of the
// same value, as 007 and 7, and other runs compare as bytes.
func natural(a, b string) int {
	for a != "" && b != "" {
		ra, rest := run(a)
		rb, restB := run(b)
		if digit(ra[0]) && digit(rb[0]) {
			va, vb := strings.TrimLeft(ra, "0"), strings.TrimLeft(rb, "0")
			if c := cmp.Compare(len(va), len(vb)); c != 0 {
				return c
			}
			if c := strings.Compare(va, vb); c != 0 {
				return c
			}
		}
		if c := strings.Compare(ra, rb); c != 0 {
			return c
		}
		a, b = rest, restB
	}
	return strings.Compare(a, b)
}

// digit reports whether a byte is an ASCII digit.
func digit(c byte) bool { return '0' <= c && c <= '9' }

// run splits a string's first run of digits, or of other bytes, from the
// rest.
func run(s string) (string, string) {
	i := 1
	for i < len(s) && digit(s[i]) == digit(s[0]) {
		i++
	}
	return s[:i], s[i:]
}
