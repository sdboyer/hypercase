// walkthrough/sheets/step06/cli/corpus_test.go
package cli

import (
	"testing"

	"github.com/sdboyer/hypercase"
	"github.com/sdboyer/hypercase/decl"
	"github.com/sdboyer/hypercase/walkthrough/sheets/sheet"
	"github.com/sdboyer/hypercase/walkthrough/sheets/step06/sheetcorpus"
)

func init() {
	hypercase.Register(
		sheetcorpus.Project,
		hypercase.Root("step06"),
		sheetcorpus.Malformed, sheetcorpus.Circular, sheetcorpus.Dangling,
		sheetcorpus.SheetFormat,
		hypercase.Own(calc),
	)
}

// doc:begin calc
var calc = hypercase.Suite[sheetcorpus.Sheet]{
	Name:        "calc",
	Description: "Runs the calc command on the sheet.",
	Outputs: []decl.Output{
		{Pattern: "stdout.txt", Description: "The sheet's values as CSV, one row per line.", Inputs: decl.AllInputs},
		{Pattern: "stderr.txt", Description: "A warning for each cell that divides by zero.", Inputs: decl.AllInputs},
		{Pattern: "error.txt", Description: "Why calc failed.", Inputs: decl.FromPositions},
	},
	Run: func(t *hypercase.T, in sheetcorpus.Sheet) {
		err := sheet.Calc(in, t.Stdout(), t.Stderr())
		if err != nil {
			t.WriteError(err)
		}
		switch bad := t.Has(sheetcorpus.Malformed, sheetcorpus.Circular, sheetcorpus.Dangling); {
		case err != nil && !bad:
			t.Errorf("calc failed: %v", err)
		case err == nil && bad:
			t.Error("calc ran a sheet it can't compute")
		}
	},
}

// doc:end calc

func TestCorpus(t *testing.T) { hypercase.Test(t) }
