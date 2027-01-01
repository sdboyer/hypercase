package hypercase_test

import (
	"errors"
	"fmt"
	"io/fs"
	"maps"
	"regexp"
	"slices"
	"strings"

	"github.com/sdboyer/hypercase"
	"github.com/sdboyer/hypercase/decl"
	"github.com/sdboyer/jenny"
)

// Step 12's declarations: hypotheses over Cells, a small sheet whose cells
// are the files of its c/ tree, each a number or a formula that refers to
// other cells: c/A1 holding =B1*2 refers to B1. parse reads the cells,
// resolve refuses a sheet with a cycle or a reference to a missing cell,
// evaluate prints the cells of a sheet resolve accepts, and format prints
// the formulas. looped makes a variant whose first formula refers to its own
// cell. Each break is a registration whose code differs, as a change to the
// code under test would.

// Cells is the corpus type of testdata/cells/.
type Cells struct{ fs.FS }

// A hypParsed is a parsed sheet: each cell's text, and the cells each
// formula refers to.
type hypParsed struct {
	cells map[string]string
	refs  map[string][]string
}

// A hypResolved is a sheet resolve accepted.
type hypResolved struct{ *hypParsed }

// A hypError is an error of the sheet's, with its code.
type hypError struct{ code, msg string }

func (e *hypError) Error() string { return e.msg }

var hypProject = decl.Project{UpdateVar: fixtureUpdate, Codes: func(err error) []string {
	var e *hypError
	if errors.As(err, &e) {
		return []string{e.code}
	}
	return nil
}}

var hypCircular = decl.Property{Name: "circular", Description: "Some cell refers back to itself, directly or through other cells."}

// hypBreaks are the changes to the code under test a registration makes.
type hypBreaks struct {
	acceptCycles  bool // resolve accepts a sheet with a cycle
	dropProducts  bool // parse reads a reference that a * follows as a number, so it refers to nothing
	skipSelfRef   bool // format's probe says no to a sheet whose first formula refers only to its own cell
	predicateErrs bool // the predicate fails on a sheet with a cycle
}

var hypRef = regexp.MustCompile(`[A-Z][0-9]+\*?`)

func hypParse(b hypBreaks) hypercase.Morphism[Cells, *hypParsed] {
	return hypercase.Morphism[Cells, *hypParsed]{
		Name:        "parse",
		Description: "Reads each cell of the sheet, and the cells each formula refers to.",
		Outputs:     []decl.Output{{Pattern: "error.txt", Description: "Why some cell can't be read.", Inputs: decl.AllInputs}},
		Run: func(t *hypercase.T, in Cells) (*hypParsed, error) {
			p := &hypParsed{cells: map[string]string{}, refs: map[string][]string{}}
			entries, err := fs.ReadDir(in, "c")
			if err != nil {
				return nil, err
			}
			for _, e := range entries {
				data, err := fs.ReadFile(in, "c/"+e.Name())
				if err != nil {
					return nil, err
				}
				text := strings.TrimSpace(string(data))
				if strings.HasPrefix(text, "-") {
					// The bug a known gap marks: a negative number is valid.
					err := &hypError{"P101", e.Name() + `: unexpected "-"`}
					t.Errorf("can't read the sheet: %v", err)
					return nil, err
				}
				p.cells[e.Name()] = text
				if f, ok := strings.CutPrefix(text, "="); ok {
					for _, ref := range hypRef.FindAllString(f, -1) {
						if b.dropProducts && strings.HasSuffix(ref, "*") {
							continue
						}
						p.refs[e.Name()] = append(p.refs[e.Name()], strings.TrimSuffix(ref, "*"))
					}
				}
			}
			return p, nil
		},
	}
}

func hypResolve(b hypBreaks) hypercase.Morphism[*hypParsed, *hypResolved] {
	return hypercase.Morphism[*hypParsed, *hypResolved]{
		Name:        "resolve",
		Description: "Refuses a sheet with a cycle, or with a reference to a missing cell.",
		Outputs:     []decl.Output{{Pattern: "error.txt", Description: "Why the sheet's references can't be resolved.", Inputs: decl.AllInputs}},
		Run: func(t *hypercase.T, p *hypParsed) (*hypResolved, error) {
			if !b.acceptCycles && hypCycle(p) {
				return nil, &hypError{"S201", "a cell refers back to itself"}
			}
			for _, c := range slices.Sorted(maps.Keys(p.refs)) {
				for _, r := range p.refs[c] {
					if _, ok := p.cells[r]; !ok {
						return nil, &hypError{"S202", c + " refers to " + r + ", which the sheet lacks"}
					}
				}
			}
			return &hypResolved{p}, nil
		},
	}
}

// hypCycle reports whether some cell refers back to itself, directly or
// through other cells. A reference to a missing cell leads nowhere.
func hypCycle(p *hypParsed) bool {
	state := map[string]int{} // 1 visiting, 2 done
	var visit func(c string) bool
	visit = func(c string) bool {
		switch state[c] {
		case 1:
			return true
		case 2:
			return false
		}
		state[c] = 1
		for _, r := range p.refs[c] {
			if _, ok := p.cells[r]; ok && visit(r) {
				return true
			}
		}
		state[c] = 2
		return false
	}
	for _, c := range slices.Sorted(maps.Keys(p.cells)) {
		if visit(c) {
			return true
		}
	}
	return false
}

var hypEvaluate = hypercase.Suite[*hypResolved]{
	Name:        "evaluate",
	Description: "Prints each cell of a resolved sheet.",
	Outputs:     []decl.Output{{Pattern: "values.txt", Description: "Each cell and its text, one per line.", Inputs: decl.AllInputs}},
	Run: func(t *hypercase.T, r *hypResolved) {
		var b strings.Builder
		for _, c := range slices.Sorted(maps.Keys(r.cells)) {
			fmt.Fprintf(&b, "%s %s\n", c, r.cells[c])
		}
		t.WriteFile("values.txt", []byte(b.String()))
	},
}

// hypFormulas are the sheet's formula cells, in cell order.
func hypFormulas(p *hypParsed) []string {
	var fs []string
	for _, c := range slices.Sorted(maps.Keys(p.cells)) {
		if strings.HasPrefix(p.cells[c], "=") {
			fs = append(fs, c)
		}
	}
	return fs
}

func hypFormat(b hypBreaks) hypercase.Suite[*hypParsed] {
	return hypercase.Suite[*hypParsed]{
		Name:        "format",
		Description: "Prints each formula of the sheet.",
		Outputs:     []decl.Output{{Pattern: "formulas.txt", Description: "Each formula cell and its formula, one per line.", Inputs: decl.AllInputs}},
		Probe: func(p *hypParsed) (string, bool) {
			fs := hypFormulas(p)
			if len(fs) == 0 {
				return "no formulas", false
			}
			if b.skipSelfRef && slices.Equal(p.refs[fs[0]], []string{fs[0]}) {
				return "a cell refers to itself", false
			}
			return "", true
		},
		Run: func(t *hypercase.T, p *hypParsed) {
			var b strings.Builder
			for _, c := range hypFormulas(p) {
				fmt.Fprintf(&b, "%s %s\n", c, p.cells[c])
			}
			t.WriteFile("formulas.txt", []byte(b.String()))
		},
	}
}

// hypLooped replaces the first formula with a reference to its own cell.
var hypLooped = decl.Perturbation[Cells]{
	Name:        "looped",
	Description: "The first formula, in cell order, replaced by a reference to its own cell, so the sheet has a cycle.",
	Probe: func(base Cells) (string, bool) {
		if hypFirstFormula(base) == "" {
			return "no formula to loop", false
		}
		return "", true
	},
	Jenny: jenny.For[Cells]().New("looped", func(base Cells) (jenny.Files, error) {
		first := hypFirstFormula(base)
		entries, err := fs.ReadDir(base, "c")
		if err != nil {
			return nil, err
		}
		var out jenny.Files
		for _, e := range entries {
			data, err := fs.ReadFile(base, "c/"+e.Name())
			if err != nil {
				return nil, err
			}
			if e.Name() == first {
				data = []byte("=" + first + "\n")
			}
			out = append(out, jenny.NewFile("c/"+e.Name(), data))
		}
		return out, nil
	}),
}

// hypFirstFormula names the base's first formula cell, in cell order, or
// is "" for none.
func hypFirstFormula(base Cells) string {
	entries, err := fs.ReadDir(base, "c")
	if err != nil {
		return ""
	}
	for _, e := range entries {
		if data, err := fs.ReadFile(base, "c/"+e.Name()); err == nil && strings.HasPrefix(string(data), "=") {
			return e.Name()
		}
	}
	return ""
}

var cellsType = decl.Type[Cells]{
	Dir:           "cells",
	Description:   "A small sheet: one file per cell under in/c/, holding a number or a formula.",
	Perturbations: []decl.Perturbation[Cells]{hypLooped},
}

// hypPredicate classifies a sheet for circular from what parse made of it:
// P where its formulas make a cycle, neither where they make none and
// refer to a missing cell, and anti-P otherwise.
func hypPredicate(b hypBreaks) hypercase.Predicate[*hypParsed] {
	return hypercase.Predicate[*hypParsed]{
		Description: "P where the parsed formulas make a cycle; neither where they make none and refer to a missing cell; anti-P otherwise.",
		Classify: func(p *hypParsed) (hypercase.Polarity, error) {
			if hypCycle(p) {
				if b.predicateErrs {
					return 0, errors.New("can't follow the cycle")
				}
				return hypercase.P, nil
			}
			for _, rs := range p.refs {
				for _, r := range rs {
					if _, ok := p.cells[r]; !ok {
						return hypercase.Neither, nil
					}
				}
			}
			return hypercase.AntiP, nil
		},
	}
}

// hypPredictions are what circular predicts: resolve refuses a sheet
// with a cycle with S201 and accepts one without, evaluate is stopped at
// resolve on a sheet with a cycle, and format's outcome is the same over
// each pair.
var hypPredictions = []hypercase.Prediction{
	{Test: "resolve", P: "passed; codes S201", AntiP: "passed"},
	{Test: "evaluate", P: "stopped resolve"},
	{Test: "format", SameOutcome: true},
}

func hypCircularHypothesis(b hypBreaks) hypercase.Hypothesis {
	return hypercase.Hypothesis{
		Name:        "circular",
		Description: "resolve refuses a sheet with a cycle and accepts one without, evaluate is stopped at resolve on a sheet with a cycle, and format's outcome doesn't depend on whether a sheet has one.",
		Property:    hypCircular,
		Predicate:   hypPredicate(b),
		Predictions: hypPredictions,
	}
}

// hypStated is circular's claim, classified by statements alone.
var hypStated = hypercase.Hypothesis{
	Name:        "circular-stated",
	Description: "circular's claim about resolve and evaluate, over the inputs that state circular or anti circular.",
	Property:    hypCircular,
	Predictions: hypPredictions[:2],
}

// hypRowed is a property the inputs of testdata/rows/ state, a corpus
// only ./b tests, by hypCount.
var hypRowed = decl.Property{Name: "rowed", Description: "The input lists rows, one file each."}

// hypCount counts the files of an input of testdata/rows/, one per row,
// under in/rows/.
var hypCount = hypercase.Suite[fs.FS]{
	Name:        "count",
	Description: "Counts the input's rows.",
	Corpus:      "rows",
	Outputs:     []decl.Output{{Pattern: "count.txt", Description: "How many rows the input lists.", Inputs: decl.AllInputs}},
	Run: func(t *hypercase.T, in fs.FS) {
		rows, err := fs.ReadDir(in, "rows")
		if err != nil {
			t.Fatal(err)
		}
		t.WriteFile("count.txt", fmt.Appendf(nil, "%d\n", len(rows)))
	},
}

// hypFirstRowEmpty is a property no input states.
var hypFirstRowEmpty = decl.Property{Name: "first-row-empty", Description: "No cell is on the first row."}

// unsettledHypotheses registers circular, circular-stated, shown,
// shown-parsed and rowed, and what else is given.
func unsettledHypotheses(more ...any) {
	hypotheses(hypBreaks{}, append([]any{hypCircularHypothesis(hypBreaks{}), hypStated, hypRowed, hypercase.Hypothesis{
		Name:        "shown",
		Description: "show's outcome doesn't depend on whether a sheet has a cycle.",
		Property:    hypCircular,
		Predictions: []hypercase.Prediction{{Test: "show", SameOutcome: true}},
	}, hypercase.Hypothesis{
		Name:        "shown-parsed",
		Description: "A claim that show is stopped at parse on a sheet with a cycle, which show, passing, violates.",
		Property:    hypCircular,
		Predictions: []hypercase.Prediction{{Test: "show", P: "stopped parse"}},
	}, hypercase.Hypothesis{
		Name:        "rowed",
		Description: "count passes on an input that lists rows.",
		Property:    hypRowed,
		Predictions: []hypercase.Prediction{{Test: "count", P: "passed"}},
	}}, more...)...)
}

// hypotheses registers the sheet's code, as b breaks it, with the
// hypotheses given, or circular and circular-stated.
func hypotheses(b hypBreaks, hs ...any) {
	if len(hs) == 0 {
		hs = []any{hypCircularHypothesis(b), hypStated}
	}
	hypercase.Register(append([]any{hypProject, rootPkg, hypCircular, cellsType, own(hypParse(b), hypResolve(b), hypEvaluate, hypFormat(b), hypLooped)}, hs...)...)
}

// loopedFails returns the corpus type with looped's jenny failing on every
// base, and that looped.
func loopedFails() (decl.Type[Cells], decl.Perturbation[Cells]) {
	failing := hypLooped
	failing.Jenny = jenny.For[Cells]().New("looped", func(Cells) (jenny.Files, error) { return nil, errors.New("can't loop") })
	ty := cellsType
	ty.Perturbations = []decl.Perturbation[Cells]{failing}
	return ty, failing
}

// withPredictions is circular with the given predictions.
func withPredictions(ps ...hypercase.Prediction) hypercase.Hypothesis {
	h := hypCircularHypothesis(hypBreaks{})
	h.Predictions = ps
	return h
}

// hypothesisRegistrations are step 12's declaration sets, by name.
var hypothesisRegistrations = map[string]func(){
	"hyp":                 func() { hypotheses(hypBreaks{}) },
	"hyp-resolve-accepts": func() { hypotheses(hypBreaks{acceptCycles: true}) },
	"hyp-format-skips":    func() { hypotheses(hypBreaks{skipSelfRef: true}) },
	"hyp-parse-drops":     func() { hypotheses(hypBreaks{dropProducts: true}) },
	"hyp-predicate-errs":  func() { hypotheses(hypBreaks{predicateErrs: true}) },
	"hyp-predicate-panics": func() {
		h := hypCircularHypothesis(hypBreaks{})
		h.Predicate = hypercase.Predicate[*hypParsed]{Description: "Panics.", Classify: func(*hypParsed) (hypercase.Polarity, error) { panic("predicate boom") }}
		hypotheses(hypBreaks{}, h)
	},
	"hyp-predicate-no-polarity": func() {
		h := hypCircularHypothesis(hypBreaks{})
		h.Predicate = hypercase.Predicate[*hypParsed]{Description: "Gives none.", Classify: func(*hypParsed) (hypercase.Polarity, error) { return 0, nil }}
		hypotheses(hypBreaks{}, h)
	},
	// A predicate over the corpus type follows no morphism.
	"hyp-predicate-cells": func() {
		h := hypCircularHypothesis(hypBreaks{})
		h.Predicate = hypercase.Predicate[Cells]{Description: "As circular's predicate, from the references in the cells' text.", Classify: func(in Cells) (hypercase.Polarity, error) {
			p := &hypParsed{cells: map[string]string{}, refs: map[string][]string{}}
			entries, err := fs.ReadDir(in, "c")
			if err != nil {
				return 0, err
			}
			for _, e := range entries {
				data, err := fs.ReadFile(in, "c/"+e.Name())
				if err != nil {
					return 0, err
				}
				p.cells[e.Name()] = string(data)
				if f, ok := strings.CutPrefix(string(data), "="); ok {
					for _, ref := range hypRef.FindAllString(f, -1) {
						p.refs[e.Name()] = append(p.refs[e.Name()], strings.TrimSuffix(ref, "*"))
					}
				}
			}
			return hypPredicate(hypBreaks{}).Classify(p)
		}}
		hypotheses(hypBreaks{}, h)
	},
	// A predicate over a type nothing reaches.
	"hyp-predicate-unreached": func() {
		h := hypCircularHypothesis(hypBreaks{})
		h.Predicate = hypercase.Predicate[*hypError]{Description: "Unreached.", Classify: func(*hypError) (hypercase.Polarity, error) { return hypercase.P, nil }}
		hypotheses(hypBreaks{}, h)
	},
	// A perturbation whose jenny fails on every base, so each of its
	// variants' subtests ends before the predicate runs.
	"hyp-looped-fails": func() {
		ty, failing := loopedFails()
		hypercase.Register(hypProject, rootPkg, hypCircular, ty, own(hypParse(hypBreaks{}), hypResolve(hypBreaks{}), hypEvaluate, hypFormat(hypBreaks{}), failing), hypCircularHypothesis(hypBreaks{}), hypStated)
	},
	// circular and circular-stated, and three hypotheses whose faults
	// can rest on ./b's tests: shown and shown-parsed predict ./b's show,
	// and rowed classifies inputs of testdata/rows/, which only ./b's
	// count tests.
	"hyp-unsettled": func() { unsettledHypotheses() },
	// The same, and first-row-empty, which predicts show and classifies
	// no input, since no input states first-row-empty, and the corpus
	// type of testdata/grid/, which no test runs over, so that its
	// archives are inputs of no hypercase.
	"hyp-unsettled-none": func() {
		unsettledHypotheses(gridType, hypFirstRowEmpty, hypercase.Hypothesis{
			Name:        "first-row-empty",
			Description: "Moving a sheet down doesn't change show's outcome.",
			Property:    hypFirstRowEmpty,
			Predictions: []hypercase.Prediction{{Test: "show", SameOutcome: true}},
		})
	},
	// A predicate that panics, in a hypothesis that predicts a test no
	// registry has.
	"hyp-unknown-test-panics": func() {
		h := withPredictions(hypercase.Prediction{Test: "calc", P: "passed"})
		h.Predicate = hypercase.Predicate[*hypParsed]{Description: "Panics.", Classify: func(*hypParsed) (hypercase.Polarity, error) { panic("predicate boom") }}
		hypotheses(hypBreaks{}, h)
	},
	// What evaluation refuses.
	"hyp-unknown-test": func() { hypotheses(hypBreaks{}, withPredictions(hypercase.Prediction{Test: "calc", P: "passed"})) },
	"hyp-stopped-off-path": func() {
		hypotheses(hypBreaks{}, withPredictions(hypercase.Prediction{Test: "resolve", P: "stopped format", AntiP: "stopped format"}))
	},
	// A fault no other package can settle beside one another can.
	"hyp-mixed": func() {
		hypotheses(hypBreaks{}, withPredictions(hypercase.Prediction{Test: "calc", P: "passed"}, hypercase.Prediction{Test: "resolve", P: "stopped format"}))
	},
	// A test the package registers over a corpus with no archive, so no
	// hypercase is of it.
	"hyp-own-unknown": func() {
		hypotheses(hypBreaks{}, hypercase.Suite[fs.FS]{
			Name:        "tally",
			Description: "Tallies an input of testdata/tallies/, which holds none.",
			Corpus:      "tallies",
			Run:         func(*hypercase.T, fs.FS) {},
		}, withPredictions(hypercase.Prediction{Test: "tally", P: "passed"}))
	},
	"hyp-classifies-none": func() {
		hypercase.Register(hypProject, rootPkg, hypCircular, hypFirstRowEmpty, cellsType, own(hypParse(hypBreaks{}), hypResolve(hypBreaks{}), hypEvaluate, hypFormat(hypBreaks{}), hypLooped),
			hypercase.Hypothesis{Name: "first-row-empty", Description: "Moving a sheet down changes no outcome.", Property: hypFirstRowEmpty, Predictions: []hypercase.Prediction{{Test: "format", SameOutcome: true}}})
	},
	// What the run refuses once registration is over.
	"hyp-unregistered-property": func() {
		hypercase.Register(hypProject, rootPkg, cellsType, own(hypParse(hypBreaks{}), hypResolve(hypBreaks{}), hypEvaluate, hypFormat(hypBreaks{}), hypLooped), hypStated)
	},
	"hyp-other-description": func() {
		h := hypStated
		h.Property.Description = "A loop."
		hypotheses(hypBreaks{}, h)
	},
	"hyp-no-descriptions": func() {
		h := hypCircularHypothesis(hypBreaks{})
		h.Description = " "
		h.Predicate = hypercase.Predicate[*hypParsed]{Classify: hypPredicate(hypBreaks{}).Classify}
		bare := decl.Property{Name: "circular"}
		h.Property = bare
		hypercase.Register(hypProject, rootPkg, bare, cellsType, own(hypParse(hypBreaks{}), hypResolve(hypBreaks{}), hypEvaluate, hypFormat(hypBreaks{}), hypLooped), h)
	},
	// What registration refuses.
	"hyp-property-bad-name": func() {
		hypercase.Register(hypProject, rootPkg, decl.Property{Name: "Circular", Description: "A loop."})
	},
	"hyp-property-twice": func() { hypercase.Register(hypProject, rootPkg, hypCircular, hypCircular) },
	"hyp-bad-name": func() {
		h := hypStated
		h.Name = "Circular"
		hypotheses(hypBreaks{}, h)
	},
	"hyp-no-property": func() {
		h := hypStated
		h.Property = decl.Property{}
		hypotheses(hypBreaks{}, h)
	},
	"hyp-no-predictions": func() { hypotheses(hypBreaks{}, withPredictions()) },
	"hyp-no-classify": func() {
		h := hypStated
		h.Predicate = hypercase.Predicate[*hypParsed]{Description: "Classifies nothing."}
		hypotheses(hypBreaks{}, h)
	},
	"hyp-bad-test":      func() { hypotheses(hypBreaks{}, withPredictions(hypercase.Prediction{Test: "", P: "passed"})) },
	"hyp-test-twice":    func() { hypotheses(hypBreaks{}, withPredictions(hypPredictions[0], hypPredictions[0])) },
	"hyp-predicts-none": func() { hypotheses(hypBreaks{}, withPredictions(hypercase.Prediction{Test: "resolve"})) },
	"hyp-no-outcome":    func() { hypotheses(hypBreaks{}, withPredictions(hypercase.Prediction{Test: "resolve", P: "accepted"})) },
	"hyp-reads": func() {
		hypotheses(hypBreaks{}, withPredictions(hypercase.Prediction{Test: "resolve", AntiP: "passed; reads circular"}))
	},
	"hyp-contradicts": func() {
		hypotheses(hypBreaks{}, withPredictions(hypercase.Prediction{Test: "format", P: "passed", AntiP: "skipped no formulas", SameOutcome: true}))
	},
	"hyp-twice": func() { hypotheses(hypBreaks{}, hypStated, hypStated) },
	"hyp-check-and-hypothesis": func() {
		hypotheses(hypBreaks{}, hypStated, steeredCheck("circular-stated", nil, nil))
	},
	"hyp-two-predicates": func() {
		h := hypCircularHypothesis(hypBreaks{})
		h.Name = "loops"
		hypotheses(hypBreaks{}, hypCircularHypothesis(hypBreaks{}), h)
	},
	// A second package's hypothesis, with a predicate for circular, as
	// the root package's circular has.
	"hyp-b-predicate": func() {
		h := hypCircularHypothesis(hypBreaks{})
		h.Name = "loops"
		hypercase.Register(hypProject, hypCircular, cellsType, hypercase.Use(hypParse(hypBreaks{})), own(withName(hypFormat(hypBreaks{}), "show")), h)
	},
	// hyp-b-predicate, where looped, which the root package owns, fails on
	// every base, so this package skips its variants.
	"hyp-b-looped-fails": func() {
		h := hypCircularHypothesis(hypBreaks{})
		h.Name = "loops"
		ty, _ := loopedFails()
		hypercase.Register(hypProject, hypCircular, ty, hypercase.Use(hypParse(hypBreaks{})), own(withName(hypFormat(hypBreaks{}), "show")), h)
	},
	// The same, with no predicate, and circular described otherwise.
	"hyp-b-other-description": func() {
		other := decl.Property{Name: "circular", Description: "A loop."}
		h := hypCircularHypothesis(hypBreaks{})
		h.Name, h.Predicate, h.Property = "loops", nil, other
		hypercase.Register(hypProject, other, cellsType, hypercase.Use(hypParse(hypBreaks{})), own(withName(hypFormat(hypBreaks{}), "show")), h)
	},
	// The same, with no predicate.
	"hyp-b-stated": func() {
		h := hypCircularHypothesis(hypBreaks{})
		h.Name = "loops"
		h.Predicate = nil
		hypercase.Register(hypProject, hypCircular, cellsType, hypercase.Use(hypParse(hypBreaks{})), own(withName(hypFormat(hypBreaks{}), "show")), h)
	},
	// The same, and count, over testdata/rows/.
	"hyp-b-rows": func() {
		h := hypCircularHypothesis(hypBreaks{})
		h.Name = "loops"
		h.Predicate = nil
		hypercase.Register(hypProject, hypCircular, cellsType, hypercase.Use(hypParse(hypBreaks{})), own(withName(hypFormat(hypBreaks{}), "show")), hypCount, h)
	},
}
