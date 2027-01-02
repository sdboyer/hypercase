// walkthrough/sheets/step12/corpus_test.go
package step12

import (
	"bytes"
	"fmt"
	"maps"
	"slices"
	"strings"
	"testing"

	"github.com/sdboyer/hypercase"
	"github.com/sdboyer/hypercase/decl"
	"github.com/sdboyer/hypercase/walkthrough/sheets/sheet"
	"github.com/sdboyer/hypercase/walkthrough/sheets/step12/sheetcorpus"
)

// doc:begin register
func init() {
	hypercase.Register(
		sheetcorpus.Project,
		hypercase.Root("step12"),
		hypercase.RootPackage(),
		sheetcorpus.Malformed, sheetcorpus.Circular, sheetcorpus.Dangling,
		sheetcorpus.Unterminated, sheetcorpus.StrayQuote, sheetcorpus.OutOfRange,
		sheetcorpus.SheetFormat, sheetcorpus.CSVFormat,
		hypercase.Own(sheetcorpus.Import, sheetcorpus.Parse, sheetcorpus.Resolve, evaluate),
		hypercase.Own(sheetcorpus.Looped, sheetcorpus.Renamed),
		hypercase.Own(codes),
		cyclic, hypercase.Own(circular),
	)
}

// doc:end register

var evaluate = hypercase.Suite[*sheet.Graph]{
	Name:        "evaluate",
	Description: "Evaluates every cell of the sheet.",
	Outputs: []decl.Output{
		{Pattern: "values.txt", Description: "Each cell's value, one per line, in cell order.", Inputs: sheetcorpus.Cells},
	},
	Run: func(t *hypercase.T, g *sheet.Graph) {
		t.WriteFile("values.txt", g.Evaluate().Format())
	},
	Classifier: hypercase.Classifier[*sheet.Graph]{
		Name:        "div-zero",
		Description: "Adds div-zero when some cell divides by zero.",
		Classify: func(g *sheet.Graph, got hypercase.Result) (string, error) {
			if bytes.Contains(got.File("values.txt"), []byte("#DIV/0!")) {
				return "div-zero", nil
			}
			return "", nil
		},
	},
}

var codes = hypercase.Check{
	Name:        "codes",
	Description: "Every code the formula evaluator and the CSV importer define is the code of some hypercase's error.",
	Run: func(hypercases []hypercase.Hypercase) ([]string, error) {
		seen := map[string]bool{}
		for _, c := range hypercases {
			for _, code := range c.Outcome.Codes { // empty unless the hypercase's test wrote an error
				seen[code] = true
			}
		}
		var found, missing []string
		for _, code := range slices.Concat(sheet.Codes, sheet.CSVCodes) {
			if seen[code] {
				found = append(found, code)
			} else {
				missing = append(missing, code)
			}
		}
		if len(missing) > 0 {
			return nil, fmt.Errorf("no hypercase's error has %s", strings.Join(missing, ", "))
		}
		return found, nil
	},
}

// doc:begin hypothesis
var cyclic = decl.Property{
	Name:        "cyclic",
	Description: "Some cell's formula refers back to itself, directly or through other cells.",
}

var circular = hypercase.Hypothesis{
	Name:        "circular",
	Description: "resolve refuses a sheet with a cycle and accepts one without, evaluate is stopped at resolve on a sheet with a cycle, and print's outcome doesn't depend on whether a sheet has one.",
	Property:    cyclic,
	Predicate:   hasCycle,
	Predictions: []hypercase.Prediction{
		{Test: "resolve", P: "passed; codes S201", AntiP: "passed"},
		{Test: "evaluate", P: "stopped resolve"},
		{Test: "print", SameOutcome: true},
	},
}

// doc:end hypothesis

// doc:begin predicate
var hasCycle = hypercase.Predicate[*sheet.Parsed]{
	Description: "Neither where a formula refers to a missing cell, which resolve reports before any cycle; P where the formulas make a cycle; anti-P otherwise.",
	Classify: func(p *sheet.Parsed) (hypercase.Polarity, error) {
		refs := p.Refs()
		for _, rs := range refs {
			for _, r := range rs {
				if _, ok := refs[r]; !ok {
					return hypercase.Neither, nil
				}
			}
		}
		state := map[string]int{} // 1 while a cell's references are visited, 2 after
		var onCycle func(c string) bool
		onCycle = func(c string) bool {
			if state[c] != 0 {
				return state[c] == 1
			}
			state[c] = 1
			for _, r := range refs[c] {
				if onCycle(r) {
					return true
				}
			}
			state[c] = 2
			return false
		}
		for _, c := range slices.Sorted(maps.Keys(refs)) {
			if onCycle(c) {
				return hypercase.P, nil
			}
		}
		return hypercase.AntiP, nil
	},
}

// doc:end predicate

func TestCorpus(t *testing.T) { hypercase.Test(t) }
