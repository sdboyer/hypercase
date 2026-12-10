package report

import (
	"maps"
	"slices"
	"strings"
)

// A Matrix is one corpus at B: its cases by its columns.
type Matrix struct {
	Corpus      string
	Description Text   // its corpus type's, or nil
	Tests       []Test // by name
	Rows        []Row  // by case
}

// A Column is one of a corpus's columns: each the registries at B claim
// over the corpus, and each that some cell or gaps line names.
type Test struct {
	Name        string
	Description Text // nil for a column no registry claims
}

// A Row is one case of a corpus.
type Row struct {
	Input       string
	Description Text
	Properties  []Property
	Cases       []Case // one per column, in the matrix's column order
}

// A Cell is one cell of the matrix.
type Case struct {
	Test string
	// Present says the cell exists: its outcome file does.
	Present bool
	// Outcome is its outcome, as the outcome file holds it less its
	// newline, and State its first word: each "" for a cell that isn't.
	Outcome, State string
	// Gap is the text of the gaps line that marks the cell, or nil. A cell
	// that a line marks and that exists is frozen.
	Gap    Text
	Frozen bool
	// Changed says the cell changed between A and B, and Change how.
	Changed bool
	Change  Rank
}

// matrices returns each corpus the registries at B declare, by name. props
// holds each property's description.
func matrices(b *snapshot, changes []Change, props map[string]string, links *linker) []Matrix {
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
		for k := range b.cases {
			if k.c.corpus == corpus {
				tests[k.test] = true
			}
		}
		for k := range b.gaps {
			if k.c.corpus == corpus {
				tests[k.test] = true
			}
		}
		for _, name := range slices.Sorted(maps.Keys(tests)) {
			test := Test{Name: name}
			if c, ok := b.test(corpus, name); ok {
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
				Properties:  b.properties(k, props, links),
			}
			for _, test := range m.Tests {
				ck := caseKey{c: k, test: test.Name}
				kase := Case{Test: test.Name}
				if c := b.cases[ck]; c != nil {
					kase.Present, kase.Outcome, kase.State = true, c.line, c.outcome.State
				}
				if text, ok := b.gaps[ck]; ok {
					kase.Gap = links.text(text)
					kase.Frozen = kase.Present
				}
				if r, ok := changed[[2]string{row.Input, test.Name}]; ok {
					kase.Changed, kase.Change = true, r
				}
				row.Cases = append(row.Cases, kase)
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
