package view

import (
	"slices"
	"strings"
)

// A Matrix is the revision's hypercases: a row for each input, an
// archive's base, and a column for each test, every suite and lift. The
// cell where an input meets a test is a hypercase: the cases the test ran
// on the input's siblings, the base, its hand-written variants and its
// perturbations' variants. A hypercase holds only its own cases. A sibling
// that a lift on the test's path rejected is no case of it, and is listed
// as cut, with the lift, so a page can say why it is absent.
type Matrix struct {
	// Tests are every test that some corpus reaches: each corpus's
	// columns, in the corpora's order, each once.
	Tests  []string `json:"tests"`
	Blocks []Block  `json:"blocks"`
}

// A Block is one corpus's inputs, and the tests its type reaches. A test
// it doesn't reach has no hypercase in the block's rows.
type Block struct {
	Corpus  string   `json:"corpus"`
	Reaches []string `json:"reaches"`
	Inputs  []Input  `json:"inputs"`
}

// An Input is one archive's base, with its siblings and its hypercases.
type Input struct {
	// Archive is the archive's path, and Name its name.
	Archive string `json:"archive"`
	Name    string `json:"name"`
	// Siblings are the cases of the archive, by Row.Case, in the corpus's
	// row order: the base, then its hand-written variants, then its
	// perturbations' variants.
	Siblings []string `json:"siblings"`
	// Declined are the corpus type's perturbations that made no variant of
	// the base, by name.
	Declined []Declined `json:"declined"`
	// Hypercases are one for each test the block reaches, in its order.
	Hypercases []Hypercase `json:"hypercases"`
}

// The reasons a perturbation makes no variant of a base.
const (
	// ByGate is a base that states a property the perturbation neither gives
	// nor keeps.
	ByGate = "gate"
	// ByProbe is a base the perturbation's probe declines. No file records
	// the probe's reason.
	ByProbe = "probe"
	// Unexplained is a base with no variant of a perturbation that has no
	// probe, and whose gate passes it.
	Unexplained = "unexplained"
)

// A Declined perturbation is one that made no variant of a base.
type Declined struct {
	Perturbation string `json:"perturbation"`
	// By is ByGate, ByProbe or Unexplained.
	By string `json:"by"`
	// Names are the properties the base states that the perturbation neither
	// gives nor keeps, for ByGate.
	Names []string `json:"names,omitempty"`
}

// The marks of a hypercase, from its own cases alone.
const (
	// MarkUnmet is a hypercase with a case whose outcome contradicts its
	// expectation, or that panicked, and that no gaps line freezes.
	MarkUnmet = "unmet"
	// MarkFrozen is one with no unmet case and some frozen case.
	MarkFrozen = "frozen"
	// MarkMet is one whose every case meets its expectation.
	MarkMet = "met"
	// MarkUnknown is one with a case of a revision from before outcome
	// files, and none unmet or frozen.
	MarkUnknown = "unknown"
)

// A Hypercase is where one input meets one test.
type Hypercase struct {
	Test string `json:"test"`
	// Paths are the lifts the test's input passes through from the
	// block's corpus, as the test's Paths give them, nearest the test
	// first; nil before registry format 7, which records them. A run
	// allows one path today, so there is at most one.
	Paths []Path `json:"paths"`
	// Cases are the siblings the test ran, accepted, rejected or
	// panicked, by Row.Case, in sibling order.
	Cases []string `json:"cases"`
	// NA are the siblings the test's probe skipped: reached, and not for
	// the test.
	NA []string `json:"na"`
	// Cut are the siblings a lift on the path rejected, so no input of
	// theirs reaches the test.
	Cut []Cut `json:"cut"`
	// NoOutcome are the siblings with no outcome under the test, though
	// the corpus reaches it: a column no registry lists, or a gaps line
	// that marks a cell that doesn't exist.
	NoOutcome []string `json:"noOutcome"`
	// Mark is MarkUnmet, MarkFrozen, MarkMet or MarkUnknown, from Cases,
	// or "" when there is no case. Unmet and Frozen count them.
	Mark   string `json:"mark"`
	Unmet  int    `json:"unmet"`
	Frozen int    `json:"frozen"`
}

// A Cut sibling is one whose path ends at a lift that rejected it.
type Cut struct {
	Case string `json:"case"`
	Lift string `json:"lift"`
}

// NewMatrix returns the matrix of a model's corpora, columns and rows.
func NewMatrix(m *Model) *Matrix {
	mx := &Matrix{Tests: []string{}, Blocks: []Block{}}
	cols := map[string]Column{}
	for _, c := range m.Columns {
		cols[c.Name] = c
	}
	seen := map[string]bool{}
	for _, corpus := range m.Corpora {
		for _, t := range corpus.Columns {
			if !seen[t] {
				seen[t] = true
				mx.Tests = append(mx.Tests, t)
			}
		}
		mx.Blocks = append(mx.Blocks, newBlock(corpus, cols))
	}
	return mx
}

func newBlock(corpus Corpus, cols map[string]Column) Block {
	b := Block{Corpus: corpus.Name, Reaches: slices.Clone(corpus.Columns), Inputs: []Input{}}
	if b.Reaches == nil {
		b.Reaches = []string{}
	}
	byArchive := map[string][]Row{}
	var order []string
	for _, r := range corpus.Rows {
		if _, ok := byArchive[r.Archive]; !ok {
			order = append(order, r.Archive)
		}
		byArchive[r.Archive] = append(byArchive[r.Archive], r)
	}
	for _, a := range order {
		b.Inputs = append(b.Inputs, newInput(corpus, byArchive[a], cols))
	}
	return b
}

func newInput(corpus Corpus, rows []Row, cols map[string]Column) Input {
	in := Input{Archive: rows[0].Archive, Siblings: []string{}, Declined: []Declined{}, Hypercases: []Hypercase{}}
	var base *Row
	made := map[string]bool{}
	for i, r := range rows {
		in.Siblings = append(in.Siblings, r.Case)
		switch r.Kind {
		case Base:
			base = &rows[i]
		case PerturbationVariant:
			made[r.Name] = true
		}
	}
	in.Name = archiveName(in.Archive)
	var stated []string
	if base != nil {
		for _, p := range base.Properties {
			if p.How == "" {
				stated = append(stated, p.Name)
			}
		}
	}
	for _, tr := range corpus.Perturbations {
		if made[tr.Name] || base == nil {
			continue
		}
		d := Declined{Perturbation: tr.Name}
		for _, p := range stated {
			if !slices.Contains(tr.Gives, p) && !slices.Contains(tr.Keeps, p) {
				d.Names = append(d.Names, p)
			}
		}
		switch {
		case len(d.Names) > 0:
			d.By = ByGate
		case tr.Probe:
			d.By = ByProbe
		default:
			d.By = Unexplained
		}
		in.Declined = append(in.Declined, d)
	}
	for _, t := range corpus.Columns {
		in.Hypercases = append(in.Hypercases, newHypercase(corpus.Name, t, rows, cols[t]))
	}
	return in
}

// archiveName is an archive's name: its path's last element, less .txtar.
func archiveName(p string) string {
	return strings.TrimSuffix(p[strings.LastIndex(p, "/")+1:], ".txtar")
}

func newHypercase(corpus, test string, rows []Row, col Column) Hypercase {
	h := Hypercase{Test: test, Cases: []string{}, NA: []string{}, Cut: []Cut{}, NoOutcome: []string{}}
	if col.Paths != nil {
		h.Paths = []Path{}
		for _, p := range col.Paths {
			if p.Corpus == corpus {
				h.Paths = append(h.Paths, p)
			}
		}
	}
	unknown := false
	for _, r := range rows {
		cell, ok := cellAt(r, test)
		switch {
		case !ok || !cell.Present:
			h.NoOutcome = append(h.NoOutcome, r.Case)
		case cell.State == "stopped":
			h.Cut = append(h.Cut, Cut{Case: r.Case, Lift: cell.Detail})
		case cell.State == "skipped":
			h.NA = append(h.NA, r.Case)
		default:
			h.Cases = append(h.Cases, r.Case)
			switch {
			case cell.Frozen:
				h.Frozen++
			case cell.Unmet || cell.State == "panicked":
				h.Unmet++
			case cell.State == "unknown":
				unknown = true
			}
		}
	}
	switch {
	case len(h.Cases) == 0:
	case h.Unmet > 0:
		h.Mark = MarkUnmet
	case h.Frozen > 0:
		h.Mark = MarkFrozen
	case unknown:
		h.Mark = MarkUnknown
	default:
		h.Mark = MarkMet
	}
	return h
}

func cellAt(r Row, column string) (Cell, bool) {
	for _, c := range r.Cells {
		if c.Column == column {
			return c, true
		}
	}
	return Cell{}, false
}
