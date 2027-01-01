package report

import (
	"maps"
	"slices"
	"strings"

	"github.com/sdboyer/hypercase/archive"
)

// A Matrix is one corpus at B: its inputs by its tests.
type Matrix struct {
	Corpus      string
	Description Text   // its corpus type's, or nil
	Tests       []Test // by name
	Rows        []Row  // by input
}

// A Test is one of a corpus's tests: each the registries at B claim
// over the corpus, and each that some hypercase or gap names.
type Test struct {
	Name        string // written <name>/<lang>
	Description Text   // nil for a test no registry claims
	id          archive.TestID
}

// A Row is one input of a corpus.
type Row struct {
	Input       string
	Description Text
	Flaws       []Flaw
	// Gap is the gap that marks a perturbation's variant itself, or nil.
	Gap        *VariantGap
	Hypercases []Hypercase // one per test, in the matrix's test order
}

// A VariantGap is the gap that marks a perturbation's variant itself, at
// one revision: its text, and how the run judges it there. Closed records
// that the perturbation's variants in the other languages that commit
// sections and that no gap marks, of one at least, are the same as it, so
// the gap is closed, and the root-package check fails it until it is
// removed. Unrecorded records that the archive has none of the variant's
// in/, delete and declined sections, so the update writes the variant as
// though no gap marked it. A gap that is neither is a known gap.
type VariantGap struct {
	Text               Text
	Closed, Unrecorded bool
}

// Label names the gap as the report shows it: a closed gap, an
// unrecorded gap or a known gap.
func (g *VariantGap) Label() string {
	switch {
	case g.Closed:
		return "closed gap"
	case g.Unrecorded:
		return "unrecorded gap"
	}
	return "known gap"
}

// variantGap returns the gap that marks an input itself, or nil.
func (s *snapshot) variantGap(k inputKey, links *linker) *VariantGap {
	in := s.inputs[k]
	if in == nil || in.gap == "" {
		return nil
	}
	return &VariantGap{Text: links.text(in.gap), Closed: in.gapClosed, Unrecorded: in.gapUnrecorded}
}

// A Hypercase is one hypercase of the matrix.
type Hypercase struct {
	Test string
	// Present says the hypercase exists: its outcome file does.
	Present bool
	// Outcome is its outcome, as the outcome file holds it less its
	// newline, and State its first word: each "" for a hypercase that isn't.
	Outcome, State string
	// Gap is the text of the gap that marks the hypercase, or nil, and
	// Shared says the gap is a variant/* gap of the base's, which marks
	// the hypercase of a hand-written variant whose failure is the base's.
	Gap    Text
	Shared bool
	// Fails, Closed and KnownGap are how the run judges the hypercase as
	// committed (verdict): it fails the hypercase where its outcome says failed
	// or panicked and no gap marks it, where it says skipped under
	// a test that skips nothing, or where a gap marks it and it says
	// passed, a gap that is closed; a hypercase the run runs, and judges
	// failed, that a gap marks is a known gap. A gap on a hypercase
	// that ran nothing does neither.
	Fails, Closed, KnownGap bool
	// Changed says the hypercase changed between A and B, and Change how.
	Changed bool
	Change  Rank
}

// matrices returns each corpus the registries at B declare, by name. flaws
// holds each flaw's description.
func matrices(b *snapshot, changes []Change, flaws map[string]string, links *linker) []Matrix {
	changed := map[[2]string]Rank{}
	for _, ch := range changes {
		if ch.Rank != Disappeared {
			changed[[2]string{ch.Input, ch.Test}] = ch.Rank
		}
	}
	var out []Matrix
	for _, corpus := range slices.Sorted(maps.Keys(b.corpora())) {
		m := Matrix{Corpus: corpus, Description: links.text(b.types[corpus])}
		tests := b.testsOver(corpus)
		for k := range b.hypercases {
			if k.c.corpus == corpus {
				tests[k.test] = true
			}
		}
		for k := range b.gaps {
			if k.c.corpus == corpus {
				tests[k.test] = true
			}
		}
		for _, id := range slices.SortedFunc(maps.Keys(tests), archive.TestID.Compare) {
			test := Test{Name: id.String(), id: id}
			if c, ok := b.test(corpus, id); ok {
				test.Description = links.text(c.description)
			}
			m.Tests = append(m.Tests, test)
		}
		var inputs []inputKey
		for k := range b.inputs {
			if k.corpus == corpus {
				inputs = append(inputs, k)
			}
		}
		slices.SortFunc(inputs, inputKey.compare)
		for _, k := range inputs {
			row := Row{
				Input:       k.String(),
				Description: links.text(b.inputs[k].description),
				Flaws:       b.statedFlaws(k, flaws, links),
				Gap:         b.variantGap(k, links),
			}
			for _, test := range m.Tests {
				ck := hypercaseKey{c: k, test: test.id}
				hc := Hypercase{Test: test.Name}
				if c := b.hypercases[ck]; c != nil {
					hc.Present, hc.Outcome, hc.State = true, c.line, c.outcome.State
				}
				if text, ok := b.gaps[ck]; ok {
					hc.Gap, hc.Shared = links.text(text), b.shared[ck]
				}
				v := b.judge(ck)
				hc.Fails, hc.Closed, hc.KnownGap = v.fails, v.closed, v.knownGap
				if r, ok := changed[[2]string{row.Input, test.Name}]; ok {
					hc.Changed, hc.Change = true, r
				}
				row.Hypercases = append(row.Hypercases, hc)
			}
			m.Rows = append(m.Rows, row)
		}
		out = append(out, m)
	}
	return out
}

// class names a rank for the page's style sheet.
func (r Rank) class() string { return class(r.String()) }

// class names a rank, or how a file changed, for the page's style sheet:
// its words joined by hyphens.
func class(s string) string { return strings.ReplaceAll(s, " ", "-") }
