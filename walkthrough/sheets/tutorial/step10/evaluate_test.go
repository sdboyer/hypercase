package step10

import (
	"bytes"
	"errors"
	"fmt"
	"io/fs"
	"maps"
	"path"
	"slices"
	"strings"
	"testing"

	"github.com/sdboyer/hypercase"
	"github.com/sdboyer/hypercase/decl"
	"github.com/sdboyer/hypercase/walkthrough/sheets/sheet"
	"github.com/sdboyer/hypercase/walkthrough/sheets/tutorial"
)

var circular = decl.Flaw{
	Name:        "circular",
	Description: "Some cell's formula refers back to itself, directly or through other cells.",
}

func init() {
	hypercase.Register(
		tutorial.Project,
		hypercase.Root("tutorial/step10"),
		hypercase.RootPackage(),
		circular,
		sheetType,
		cellsType,
		hypercase.Own(parse, looped),
		evaluate,
		byPasses,
		hypercase.Own(evaluatorsAgree),
	)
}

// doc:begin suites
var evaluate = hypercase.Suite[Cells]{
	Name:        "evaluate",
	Description: "Evaluates every cell of the sheet.",
	Outputs: []decl.Output{
		{Pattern: "table.txt", Description: "The evaluated sheet as a fixed-width ASCII table.", Inputs: decl.AllInputs},
		{Pattern: "error.txt", Description: "Why the sheet can't be evaluated.", Inputs: decl.AllInputs},
	},
	Run: evaluateWith(sheet.EvalCellsFS),
}

var byPasses = hypercase.Suite[Cells]{
	Name:        "by-passes",
	Description: "Evaluates every cell of the sheet with the second evaluator, which works in repeated passes.",
	Outputs:     evaluate.Outputs,
	Run:         evaluateWith(sheet.EvalCellsByPassesFS),
}

// evaluateWith returns the test body that evaluate and by-passes share. The
// body calls the given evaluator on the input.
func evaluateWith(eval func(fs.FS) ([]byte, error)) func(t *hypercase.T, in Cells) {
	return func(t *hypercase.T, in Cells) {
		out, err := eval(in)
		if err != nil {
			if !t.Has(circular) {
				t.Errorf("can't evaluate the sheet: %v", err)
			}
			t.WriteError(err)
			return
		}
		if t.Has(circular) {
			t.Error("evaluated a circular sheet")
		}
		t.WriteFile("table.txt", out)
	}
}

// doc:end suites

// doc:begin check
var evaluatorsAgree = hypercase.Check{
	Name:        "evaluators-agree",
	Description: "evaluate and by-passes produce the same output files for every input.",
	Run: func(cases []hypercase.Case) ([]string, error) {
		// Collect the output files of the two tests, grouped by input.
		byInput := map[string]map[string]map[string][]byte{}
		for _, c := range cases {
			if c.Test != evaluate.Name && c.Test != byPasses.Name {
				continue
			}
			input := path.Join(c.Type, c.Archive, c.Input)
			if byInput[input] == nil {
				byInput[input] = map[string]map[string][]byte{}
			}
			byInput[input][c.Test] = c.Files
		}

		// Compare the two tests' files for each input.
		var same, problems []string
		for _, input := range slices.Sorted(maps.Keys(byInput)) {
			first, hasFirst := byInput[input][evaluate.Name]
			second, hasSecond := byInput[input][byPasses.Name]
			if !hasFirst || !hasSecond {
				problems = append(problems, input+": only one of evaluate and by-passes has a case for this input")
				continue
			}
			names := map[string]bool{}
			for name := range first {
				names[name] = true
			}
			for name := range second {
				names[name] = true
			}
			differs := false
			for _, name := range slices.Sorted(maps.Keys(names)) {
				a, inFirst := first[name]
				b, inSecond := second[name]
				switch {
				case inFirst && inSecond && bytes.Equal(a, b):
				case inFirst && inSecond:
					problems = append(problems, fmt.Sprintf("%s: %s differs: evaluate has %q, by-passes has %q", input, name, a, b))
					differs = true
				case inFirst:
					problems = append(problems, fmt.Sprintf("%s: evaluate has %s, by-passes does not", input, name))
					differs = true
				default:
					problems = append(problems, fmt.Sprintf("%s: by-passes has %s, evaluate does not", input, name))
					differs = true
				}
			}
			if !differs {
				same = append(same, input)
			}
		}
		if len(problems) > 0 {
			return nil, errors.New(strings.Join(problems, "\n"))
		}
		return same, nil
	},
}

// doc:end check

func TestCorpus(t *testing.T) { hypercase.Test(t) }
