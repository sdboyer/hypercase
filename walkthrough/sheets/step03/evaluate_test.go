// walkthrough/sheets/step03/evaluate_test.go
package step03

import (
	"io/fs"
	"testing"

	"github.com/sdboyer/hypercase"
	"github.com/sdboyer/hypercase/decl"
	"github.com/sdboyer/hypercase/walkthrough/sheets/sheet"
	"github.com/sdboyer/hypercase/walkthrough/sheets/step03/sheetcorpus"
)

func init() {
	hypercase.Register(sheetcorpus.Project, hypercase.Root("step03"), hypercase.RootPackage(), evaluate)
}

var evaluate = hypercase.Suite[fs.FS]{
	Name:        "evaluate",
	Description: "Evaluates every cell of the sheet.",
	Corpus:      "sheet",
	Outputs: []decl.Output{
		{Pattern: "values.txt", Description: "Each cell's value, one per line, in cell order.", Inputs: sheetcorpus.Cells},
	},
	Run: func(t *hypercase.T, in fs.FS) {
		values, err := sheet.Eval(in) // the cells under sheet/
		if err != nil {
			t.Fatal(err)
		}
		t.WriteFile("values.txt", values.Format())
	},
}

func TestCorpus(t *testing.T) { hypercase.Test(t) }
