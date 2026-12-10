// walkthrough/sheets/step04/evaluate_test.go
package step04

import (
	"io/fs"
	"testing"

	"github.com/sdboyer/hypercase"
	"github.com/sdboyer/hypercase/decl"
	"github.com/sdboyer/hypercase/walkthrough/sheets/sheet"
	"github.com/sdboyer/hypercase/walkthrough/sheets/step04/sheetcorpus"
)

// doc:begin suite
func init() {
	hypercase.Register(sheetcorpus.Project, hypercase.Root("step04"), hypercase.RootPackage(), sheetcorpus.Circular, evaluate)
}

var evaluate = hypercase.Suite[fs.FS]{
	Name:        "evaluate",
	Description: "Evaluates every cell of the sheet.",
	Corpus:      "sheet",
	Outputs: []decl.Output{
		{Pattern: "values.txt", Description: "Each cell's value, one per line, in cell order.", Inputs: sheetcorpus.Cells},
		{Pattern: "error.txt", Description: "Why the sheet can't be evaluated.", Inputs: decl.FromPositions},
	},
	Run: func(t *hypercase.T, in fs.FS) {
		values, err := sheet.Eval(in) // as in step 3
		if err != nil {
			if !t.Has(sheetcorpus.Circular) {
				t.Errorf("can't evaluate the sheet: %v", err)
			}
			t.WriteError(err)
			return
		}
		if t.Has(sheetcorpus.Circular) {
			t.Error("evaluated a circular sheet")
		}
		t.WriteFile("values.txt", values.Format())
	},
}

// doc:end suite

func TestCorpus(t *testing.T) { hypercase.Test(t) }
