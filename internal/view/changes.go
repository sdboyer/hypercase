package view

import (
	"slices"
)

// Changes are what changed in a model's hypercases since another
// revision, its base: for each hypercase, at either revision, each sibling
// whose standing in it, outcome, expectation, known gap or files differ.
type Changes struct {
	Base Rev `json:"base"`
	// Hypercases are the hypercases with a change, in the head's order of
	// corpora, inputs and tests, then those only the base has, in its.
	Hypercases []HypercaseChange `json:"hypercases"`
	// Inputs and Tests are those the base has and the head doesn't: the
	// inputs by archive path, the tests by name.
	Inputs []string `json:"inputs"`
	Tests  []string `json:"tests"`
}

// A HypercaseChange is one hypercase's changes.
type HypercaseChange struct {
	Corpus  string         `json:"corpus"`
	Archive string         `json:"archive"`
	Test    string         `json:"test"`
	Members []MemberChange `json:"members"`
}

// A sibling's standing in a hypercase.
const (
	// StandCase is a sibling the test ran.
	StandCase = "case"
	// StandNA is one the test's probe skipped.
	StandNA = "na"
	// StandCut is one a lift on the path rejected.
	StandCut = "cut"
	// StandNoOutcome is one with no outcome under the test.
	StandNoOutcome = "nooutcome"
	// StandNone is no such sibling, or no such hypercase: the archive, its
	// variant or the test doesn't exist at that revision, or the corpus
	// doesn't reach the test there.
	StandNone = "none"
)

// A MemberChange is one sibling of a hypercase that changed.
type MemberChange struct {
	// Case is the sibling, by Row.Case, and Kind and Name its kind and a
	// variant's name, from whichever revision has it, the head first.
	Case string `json:"case"`
	Kind string `json:"kind"`
	Name string `json:"name,omitempty"`
	// From and To are its standing at the base and at the head, and
	// FromOutcome and ToOutcome its outcome there, or "" where it has
	// none.
	From        string `json:"from"`
	To          string `json:"to"`
	FromOutcome string `json:"fromOutcome"`
	ToOutcome   string `json:"toOutcome"`
	// Expected records that the properties it is expected to err for
	// differ, between FromExpected and ToExpected; Gap that its gaps
	// line's text differs, between FromGap and ToGap.
	Expected     bool     `json:"expected"`
	FromExpected []string `json:"fromExpected"`
	ToExpected   []string `json:"toExpected"`
	Gap          bool     `json:"gap"`
	FromGap      string   `json:"fromGap"`
	ToGap        string   `json:"toGap"`
	// Files are its files under out/<test>/ and via/<test>/ whose bytes
	// differ, or that only one revision has, by section name, sorted.
	// Inputs records that its inputs file differs, or only one revision
	// has one: which input lines its files come from.
	Files  []string `json:"files"`
	Inputs bool     `json:"inputs"`
}

// A side is one revision's hypercase, its input and the model's rows and
// sections, for Compare.
type side struct {
	input *Input
	h     *Hypercase
	rows  map[string]Row
	secs  map[string]map[string]Section
}

// Compare returns what changed in head since base.
func Compare(base, head *Model) *Changes {
	ch := &Changes{Base: base.Rev, Hypercases: []HypercaseChange{}, Inputs: []string{}, Tests: []string{}}
	bm, hm := NewMatrix(base), NewMatrix(head)
	bs, hs := side{rows: rowsByCase(base), secs: sectionsOf(base)}, side{rows: rowsByCase(head), secs: sectionsOf(head)}
	type key struct{ corpus, archive, test string }
	type entry struct {
		key
		input *Input
		h     *Hypercase
	}
	collect := func(mx *Matrix) ([]entry, map[key]entry) {
		var list []entry
		byKey := map[key]entry{}
		for bi := range mx.Blocks {
			b := &mx.Blocks[bi]
			for ii := range b.Inputs {
				in := &b.Inputs[ii]
				for hi := range in.Hypercases {
					e := entry{key{b.Corpus, in.Archive, in.Hypercases[hi].Test}, in, &in.Hypercases[hi]}
					list = append(list, e)
					byKey[e.key] = e
				}
			}
		}
		return list, byKey
	}
	blist, bkeys := collect(bm)
	hlist, hkeys := collect(hm)
	compare := func(k key, b, h side) {
		var siblings []string
		seen := map[string]bool{}
		for _, s := range []side{h, b} {
			if s.input == nil {
				continue
			}
			for _, c := range s.input.Siblings {
				if !seen[c] {
					seen[c] = true
					siblings = append(siblings, c)
				}
			}
		}
		hc := HypercaseChange{Corpus: k.corpus, Archive: k.archive, Test: k.test, Members: []MemberChange{}}
		for _, c := range siblings {
			if mc, ok := memberChange(c, k.test, b, h); ok {
				hc.Members = append(hc.Members, mc)
			}
		}
		if len(hc.Members) > 0 {
			ch.Hypercases = append(ch.Hypercases, hc)
		}
	}
	for _, e := range hlist {
		h := hs
		h.input, h.h = e.input, e.h
		b := bs
		if be, ok := bkeys[e.key]; ok {
			b.input, b.h = be.input, be.h
		}
		compare(e.key, b, h)
	}
	for _, e := range blist {
		if _, ok := hkeys[e.key]; ok {
			continue
		}
		b := bs
		b.input, b.h = e.input, e.h
		compare(e.key, b, hs)
	}
	harchives, htests := map[string]bool{}, map[string]bool{}
	for _, b := range hm.Blocks {
		for _, in := range b.Inputs {
			harchives[in.Archive] = true
		}
	}
	for _, t := range hm.Tests {
		htests[t] = true
	}
	for _, b := range bm.Blocks {
		for _, in := range b.Inputs {
			if !harchives[in.Archive] {
				ch.Inputs = append(ch.Inputs, in.Archive)
			}
		}
	}
	for _, t := range bm.Tests {
		if !htests[t] {
			ch.Tests = append(ch.Tests, t)
		}
	}
	return ch
}

// standingOf is a sibling's standing in one side's hypercase, and its row
// and cell there, where it has them.
func standingOf(s side, sibling, test string) (string, *Row, *Cell) {
	if s.h == nil || !slices.Contains(s.input.Siblings, sibling) {
		return StandNone, nil, nil
	}
	row := s.rows[sibling]
	cell, ok := cellAt(row, test)
	var cp *Cell
	if ok {
		cp = &cell
	}
	switch {
	case slices.Contains(s.h.Cases, sibling):
		return StandCase, &row, cp
	case slices.Contains(s.h.NA, sibling):
		return StandNA, &row, cp
	case slices.ContainsFunc(s.h.Cut, func(c Cut) bool { return c.Case == sibling }):
		return StandCut, &row, cp
	}
	return StandNoOutcome, &row, cp
}

func memberChange(sibling, test string, b, h side) (MemberChange, bool) {
	from, brow, bcell := standingOf(b, sibling, test)
	to, hrow, hcell := standingOf(h, sibling, test)
	mc := MemberChange{Case: sibling, From: from, To: to, FromExpected: []string{}, ToExpected: []string{}, Files: []string{}}
	switch {
	case hrow != nil:
		mc.Kind, mc.Name = hrow.Kind, hrow.Name
	case brow != nil:
		mc.Kind, mc.Name = brow.Kind, brow.Name
	}
	if bcell != nil && bcell.Present {
		mc.FromOutcome = bcell.Outcome
		mc.FromExpected = slices.Clone(bcell.Expected)
		mc.FromGap = plainText(bcell.Gap)
	}
	if hcell != nil && hcell.Present {
		mc.ToOutcome = hcell.Outcome
		mc.ToExpected = slices.Clone(hcell.Expected)
		mc.ToGap = plainText(hcell.Gap)
	}
	if mc.FromExpected == nil {
		mc.FromExpected = []string{}
	}
	if mc.ToExpected == nil {
		mc.ToExpected = []string{}
	}
	if from == StandCase && to == StandCase {
		mc.Expected = !slices.Equal(mc.FromExpected, mc.ToExpected)
	}
	mc.Gap = mc.FromGap != mc.ToGap
	if brow != nil && hrow != nil {
		mc.Files = changedFiles(test, *brow, *hrow, bcell, hcell, b.secs, h.secs)
		bin, bok := b.secs[brow.Archive][brow.Prefix+"out/"+test+"/inputs"]
		hin, hok := h.secs[hrow.Archive][hrow.Prefix+"out/"+test+"/inputs"]
		mc.Inputs = bok != hok || bin.Data != hin.Data
	}
	changed := from != to || mc.FromOutcome != mc.ToOutcome || mc.Expected || mc.Gap || len(mc.Files) > 0 || mc.Inputs
	return mc, changed
}

// changedFiles lists the sections of a cell's files, under out/<test>/
// and via/<test>/, whose bytes differ between two revisions, or that only
// one has. The outcome and inputs files are left out: the outcome is
// compared as an outcome, and the inputs file holds no output.
func changedFiles(test string, brow, hrow Row, bcell, hcell *Cell, bsecs, hsecs map[string]map[string]Section) []string {
	names := map[string]bool{}
	add := func(row Row, cell *Cell) {
		if cell == nil {
			return
		}
		for _, f := range cell.Files {
			names[row.Prefix+"out/"+test+"/"+f] = true
		}
		for _, f := range cell.Product {
			names[row.Prefix+"via/"+test+"/"+f] = true
		}
	}
	add(brow, bcell)
	add(hrow, hcell)
	var out []string
	for n := range names {
		bsec, bok := bsecs[brow.Archive][n]
		hsec, hok := hsecs[hrow.Archive][n]
		if bok != hok || bsec.Data != hsec.Data || bsec.Base64 != hsec.Base64 {
			out = append(out, n)
		}
	}
	slices.Sort(out)
	if out == nil {
		out = []string{}
	}
	return out
}

func rowsByCase(m *Model) map[string]Row {
	rows := map[string]Row{}
	for _, c := range m.Corpora {
		for _, r := range c.Rows {
			rows[r.Case] = r
		}
	}
	return rows
}

func sectionsOf(m *Model) map[string]map[string]Section {
	secs := map[string]map[string]Section{}
	for _, a := range m.Archives {
		s := map[string]Section{}
		for _, sec := range a.Sections {
			if !sec.Dropped {
				s[sec.Name] = sec
			}
		}
		secs[a.Path] = s
	}
	return secs
}

func plainText(t Text) string {
	var s string
	for _, seg := range t {
		s += seg.Text
	}
	return s
}
