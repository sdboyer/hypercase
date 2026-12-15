package step12

import (
	"io/fs"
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
		hypercase.Root("tutorial/step12"),
		hypercase.RootPackage(),
		circular,
		sheetType,
		cellsType,
		hypercase.Own(parse, looped),
		evaluate,
		evaluateIterative,
		evaluatorsAgree,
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

var evaluateIterative = hypercase.Suite[Cells]{
	Name:        "evaluate-iterative",
	Description: "Evaluates every cell of the sheet with the second evaluator, which goes over the cells repeatedly.",
	Outputs:     evaluate.Outputs,
	Run:         evaluateWith(sheet.EvalCellsIterativeFS),
}

// evaluateWith returns the test body that evaluate and evaluate-iterative
// share. The body calls the given evaluator on the input.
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

// doc:begin cross-check
var evaluatorsAgree = hypercase.CrossCheck{
	Name:        "evaluators-agree",
	Description: "evaluate and evaluate-iterative commit the same files for every input.",
	Tests:       []string{"evaluate", "evaluate-iterative"},
}

// doc:end cross-check

func TestCorpus(t *testing.T) { hypercase.Test(t) }
