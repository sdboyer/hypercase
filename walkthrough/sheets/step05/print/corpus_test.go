// walkthrough/sheets/step05/print/corpus_test.go
package printSuite

import (
	"io/fs"
	"testing"

	"github.com/sdboyer/hypercase"
	"github.com/sdboyer/hypercase/decl"
	"github.com/sdboyer/hypercase/walkthrough/sheets/sheet"
	"github.com/sdboyer/hypercase/walkthrough/sheets/step05/sheetcorpus"
)

// doc:begin format
func init() {
	hypercase.Register(sheetcorpus.Project, hypercase.Root("step05"), sheetcorpus.Malformed, printSuite)
}

var printSuite = hypercase.Suite[fs.FS]{
	Name:        "print",
	Description: "Prints each formula back in canonical form.",
	Corpus:      "sheet",
	Probe: func(in fs.FS) (why string, ok bool) {
		if !sheet.HasFormula(in) {
			return "no formulas", false
		}
		return "", true
	},
	Outputs: []decl.Output{
		{Pattern: "formulas.txt", Description: "Each formula cell and its formula, in cell order.", Inputs: sheetcorpus.Formulas},
		{Pattern: "error.txt", Description: "Why the sheet doesn't parse.", Inputs: decl.FromPositions},
	},
	Run: func(t *hypercase.T, in fs.FS) {
		p, err := sheet.Parse(in)
		if err != nil {
			if !t.Has(sheetcorpus.Malformed) {
				t.Errorf("can't parse the sheet: %v", err)
			}
			t.WriteError(err)
			return
		}
		if t.Has(sheetcorpus.Malformed) {
			t.Error("parsed a malformed sheet")
		}
		t.WriteFile("formulas.txt", sheet.Format(p))
	},
}

// doc:end format

func TestCorpus(t *testing.T) { hypercase.Test(t) }
