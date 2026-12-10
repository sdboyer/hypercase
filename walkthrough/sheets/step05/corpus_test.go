// walkthrough/sheets/step05/corpus_test.go
package step05

import (
	"io/fs"
	"testing"

	"github.com/sdboyer/hypercase"
	"github.com/sdboyer/hypercase/decl"
	"github.com/sdboyer/hypercase/walkthrough/sheets/sheet"
	"github.com/sdboyer/hypercase/walkthrough/sheets/step05/sheetcorpus"
)

// doc:begin evaluate
func init() {
	hypercase.Register(
		sheetcorpus.Project,
		hypercase.Root("step05"),
		hypercase.RootPackage(),
		sheetcorpus.Malformed, sheetcorpus.Circular, sheetcorpus.Dangling,
		evaluate,
	)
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
		values, err := sheet.Eval(in)
		bad := t.Has(sheetcorpus.Malformed, sheetcorpus.Circular, sheetcorpus.Dangling)
		if err != nil {
			if !bad {
				t.Errorf("can't evaluate the sheet: %v", err)
			}
			t.WriteError(err)
			return
		}
		if bad {
			t.Error("evaluated a malformed, circular or dangling sheet")
		}
		t.WriteFile("values.txt", values.Format())
	},
}

func TestCorpus(t *testing.T) { hypercase.Test(t) }

// doc:end evaluate
