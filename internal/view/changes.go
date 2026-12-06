package view

import "slices"

// Changes are what changed in a model's hypercases since another
// revision, its base: for each hypercase, at either revision, each variant
// whose standing in it, outcome, expectation, known gap, declined section,
// files or inputs file differ. Where either revision's registry couldn't
// record whether a perturbation declined the base (StandUnrecorded), the
// perturbation's standings that made no variant count as the same.
type Changes struct {
	Base Rev `json:"base"`
	// Hypercases are the hypercases with a change, in the head's order of
	// row groups, inputs and tests, then those only the base has, in its.
	Hypercases []HypercaseChange `json:"hypercases"`
	// Gone are the variants of the head's inputs that only the base has,
	// in the head's order of inputs, then the base's order of variants,
	// with a perturbation that made no variant at the base among them
	// (one that declined the base, one whose variant was missing, or one
	// of no recorded decline) where the head has no such perturbation. A
	// perturbation that made no variant at the head is no such variant:
	// the head has it.
	Gone []GoneVariant `json:"gone"`
	// Inputs and Tests are those the base has and the head doesn't: the
	// inputs by archive path, sorted, the tests by name.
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

// A GoneVariant is a variant of an input that only the base has, or a
// perturbation only the base has that made no variant there.
type GoneVariant struct {
	Archive string `json:"archive"`
	Case    string `json:"case"`
	Kind    string `json:"kind"`
	Name    string `json:"name,omitempty"`
}

// A MemberChange is one variant of a hypercase that changed.
type MemberChange struct {
	// Case is the variant, by Variant.Case, and Kind and Name its kind and
	// name, from whichever revision has it, the head first.
	Case string `json:"case"`
	Kind string `json:"kind"`
	Name string `json:"name,omitempty"`
	// From and To are its standing at the base and at the head: one of a
	// Member's standings but StandUnreached, or StandNone. FromOutcome and
	// ToOutcome are its outcome there, or "" where it has none.
	From        string `json:"from"`
	To          string `json:"to"`
	FromOutcome string `json:"fromOutcome"`
	ToOutcome   string `json:"toOutcome"`
	// Expected records that the properties it is expected to err for
	// differ, between FromExpected and ToExpected; Gap that its gaps
	// line's text differs, between FromGap and ToGap, each with its links.
	Expected     bool     `json:"expected"`
	FromExpected []string `json:"fromExpected"`
	ToExpected   []string `json:"toExpected"`
	Gap          bool     `json:"gap"`
	FromGap      Text     `json:"fromGap"`
	ToGap        Text     `json:"toGap"`
	// FromDeclined and ToDeclined are, where it is a perturbation that
	// declined the base, which a variant is only from registry format 10,
	// the reason its archive gives there. Declined records that it
	// declined the base at both and its declined section's bytes differ,
	// though the reasons, as text, can read alike.
	FromDeclined string `json:"fromDeclined"`
	ToDeclined   string `json:"toDeclined"`
	Declined     bool   `json:"declined"`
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
	// all are every section, those the loader dropped among them.
	all map[string]map[string]Section
}

// Compare returns what changed in head since base. A hypercase whose
// corpus doesn't reach its test is no hypercase there.
func Compare(base, head *Model) *Changes {
	ch := &Changes{Base: base.Rev, Hypercases: []HypercaseChange{}, Gone: []GoneVariant{}, Inputs: []string{}, Tests: []string{}}
	bm, hm := NewMatrix(base), NewMatrix(head)
	bs, hs := side{rows: rowsByCase(base), secs: sectionsOf(base), all: allSections(base)}, side{rows: rowsByCase(head), secs: sectionsOf(head), all: allSections(head)}
	type key struct{ corpus, archive, test string }
	type entry struct {
		key
		input *Input
		h     *Hypercase
	}
	collect := func(mx *Matrix) ([]entry, map[key]entry, map[string]*Input) {
		var list []entry
		byKey := map[key]entry{}
		inputs := map[string]*Input{}
		for gi := range mx.Rows {
			g := &mx.Rows[gi]
			for ii := range g.Inputs {
				in := &g.Inputs[ii]
				inputs[in.Archive] = in
				for hi := range in.Hypercases {
					if in.Hypercases[hi].Unreached != "" {
						continue
					}
					e := entry{key{in.Corpus, in.Archive, in.Hypercases[hi].Test}, in, &in.Hypercases[hi]}
					list = append(list, e)
					byKey[e.key] = e
				}
			}
		}
		return list, byKey, inputs
	}
	blist, bkeys, binputs := collect(bm)
	hlist, hkeys, hinputs := collect(hm)
	compare := func(k key, b, h side) {
		var variants []string
		seen := map[string]bool{}
		for _, s := range []side{h, b} {
			if s.input == nil {
				continue
			}
			for _, v := range s.input.Variants {
				if !seen[v.Case] {
					seen[v.Case] = true
					variants = append(variants, v.Case)
				}
			}
		}
		hc := HypercaseChange{Corpus: k.corpus, Archive: k.archive, Test: k.test, Members: []MemberChange{}}
		for _, c := range variants {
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
	for _, g := range hm.Rows {
		for _, in := range g.Inputs {
			bin := binputs[in.Archive]
			if bin == nil {
				continue
			}
			for _, v := range bin.Variants {
				if variantOf(&in, v.Case) < 0 {
					ch.Gone = append(ch.Gone, GoneVariant{Archive: in.Archive, Case: v.Case, Kind: v.Kind, Name: v.Name})
				}
			}
		}
	}
	htests := map[string]bool{}
	for _, t := range hm.Tests {
		htests[t] = true
	}
	for _, g := range bm.Rows {
		for _, in := range g.Inputs {
			if hinputs[in.Archive] == nil {
				ch.Inputs = append(ch.Inputs, in.Archive)
			}
		}
	}
	slices.Sort(ch.Inputs)
	for _, t := range bm.Tests {
		if !htests[t] {
			ch.Tests = append(ch.Tests, t)
		}
	}
	slices.Sort(ch.Tests)
	return ch
}

// noVariant reports whether a standing is a perturbation's that made no
// variant.
func noVariant(s string) bool {
	return s == StandDeclined || s == StandMissing || s == StandUnrecorded
}

// variantOf returns the index of a variant among an input's, or -1.
func variantOf(in *Input, c string) int {
	return slices.IndexFunc(in.Variants, func(v Variant) bool { return v.Case == c })
}

// standingOf is a variant's standing in one side's hypercase, and its row
// and cell there, where it has them.
func standingOf(s side, variant, test string) (string, *Row, *Cell) {
	if s.h == nil {
		return StandNone, nil, nil
	}
	i := variantOf(s.input, variant)
	if i < 0 {
		return StandNone, nil, nil
	}
	standing := s.h.Members[i].Standing
	row, ok := s.rows[variant]
	if !ok || noVariant(standing) {
		return standing, nil, nil
	}
	var cp *Cell
	if cell, ok := cellAt(row, test); ok {
		cp = &cell
	}
	return standing, &row, cp
}

func memberChange(variant, test string, b, h side) (MemberChange, bool) {
	from, brow, bcell := standingOf(b, variant, test)
	to, hrow, hcell := standingOf(h, variant, test)
	mc := MemberChange{Case: variant, From: from, To: to, FromExpected: []string{}, ToExpected: []string{}, FromGap: Text{}, ToGap: Text{}, Files: []string{}}
	for _, s := range []side{h, b} {
		if s.input == nil {
			continue
		}
		if i := variantOf(s.input, variant); i >= 0 {
			mc.Kind, mc.Name = s.input.Variants[i].Kind, s.input.Variants[i].Name
			break
		}
	}
	// A gaps line can mark a cell that doesn't exist, so a cell's gap is
	// compared whether it is present or not.
	if bcell != nil && bcell.Gap != nil {
		mc.FromGap = bcell.Gap
	}
	if hcell != nil && hcell.Gap != nil {
		mc.ToGap = hcell.Gap
	}
	if bcell != nil && bcell.Present {
		mc.FromOutcome = bcell.Outcome
		mc.FromExpected = slices.Clone(bcell.Expected)
	}
	if hcell != nil && hcell.Present {
		mc.ToOutcome = hcell.Outcome
		mc.ToExpected = slices.Clone(hcell.Expected)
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
	mc.Gap = plainText(mc.FromGap) != plainText(mc.ToGap)
	// A variant is declined only from registry format 10, which records
	// why.
	if from == StandDeclined {
		mc.FromDeclined = b.h.Members[variantOf(b.input, variant)].Reason
	}
	if to == StandDeclined {
		mc.ToDeclined = h.h.Members[variantOf(h.input, variant)].Reason
	}
	if from == StandDeclined && to == StandDeclined {
		// The reasons are text, in which different bytes that aren't UTF-8
		// read alike, so the sections' bytes are compared.
		name := PerturbationVariant + "/" + mc.Name + "/declined"
		bs, hs := b.secs[b.input.Archive][name], h.secs[h.input.Archive][name]
		mc.Declined = bs.Data != hs.Data || bs.Base64 != hs.Base64
	}
	if brow != nil && hrow != nil {
		mc.Files = changedFiles(test, *brow, *hrow, bcell, hcell, b.secs, h.secs)
		// The loader drops an inputs file beside a cell that didn't run,
		// which is still a file of the cell, so its bytes are compared.
		bin, bok := b.all[brow.Archive][brow.Prefix+"out/"+test+"/inputs"]
		hin, hok := h.all[hrow.Archive][hrow.Prefix+"out/"+test+"/inputs"]
		mc.Inputs = bok != hok || bin.Data != hin.Data || bin.Base64 != hin.Base64
	}
	// A perturbation with no recorded decline may have declined the base,
	// so against it, every standing of a perturbation that made no variant
	// is the same.
	same := from == to || noVariant(from) && noVariant(to) && (from == StandUnrecorded || to == StandUnrecorded)
	changed := !same || mc.FromOutcome != mc.ToOutcome || mc.Expected || mc.Gap || mc.Declined || len(mc.Files) > 0 || mc.Inputs
	return mc, changed
}

// changedFiles lists the sections of a cell's files, under out/<test>/
// and via/<test>/, whose bytes differ between two revisions, or that only
// one has. The outcome and inputs files are left out: the outcome is
// compared as an outcome, and the inputs file, which a cell that didn't
// run lists among its files, by MemberChange.Inputs.
func changedFiles(test string, brow, hrow Row, bcell, hcell *Cell, bsecs, hsecs map[string]map[string]Section) []string {
	names := map[string]bool{}
	add := func(row Row, cell *Cell) {
		if cell == nil {
			return
		}
		for _, f := range cell.Files {
			if f != "inputs" {
				names[row.Prefix+"out/"+test+"/"+f] = true
			}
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

// allSections indexes every section of a model's archives, by archive
// path and name, those the loader dropped among them.
func allSections(m *Model) map[string]map[string]Section {
	secs := map[string]map[string]Section{}
	for _, a := range m.Archives {
		s := map[string]Section{}
		for _, sec := range a.Sections {
			s[sec.Name] = sec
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
