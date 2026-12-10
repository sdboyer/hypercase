// walkthrough/sheets/step05/cli/corpus_test.go
package cli

import (
	"io/fs"
	"testing"

	"github.com/sdboyer/hypercase"
	"github.com/sdboyer/hypercase/decl"
	"github.com/sdboyer/hypercase/walkthrough/sheets/sheet"
	"github.com/sdboyer/hypercase/walkthrough/sheets/step05/sheetcorpus"
)

// doc:begin calc
func init() {
	hypercase.Register(
		sheetcorpus.Project,
		hypercase.Root("step05"),
		sheetcorpus.Malformed, sheetcorpus.Circular, sheetcorpus.Dangling,
		calc,
	)
}

var calc = hypercase.Suite[fs.FS]{
	Name:        "calc",
	Description: "Runs the calc command on the sheet.",
	Corpus:      "sheet",
	Outputs: []decl.Output{
		{Pattern: "stdout.txt", Description: "The sheet's values as CSV, one row per line.", Inputs: decl.AllInputs},
		{Pattern: "stderr.txt", Description: "A warning for each cell that divides by zero.", Inputs: decl.AllInputs},
		{Pattern: "error.txt", Description: "Why calc failed.", Inputs: decl.FromPositions},
	},
	Run: func(t *hypercase.T, in fs.FS) {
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
