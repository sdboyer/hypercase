// walkthrough/sheets/step10/print/corpus_test.go
package printSuite

import (
	"testing"

	"github.com/sdboyer/hypercase"
	"github.com/sdboyer/hypercase/decl"
	"github.com/sdboyer/hypercase/walkthrough/sheets/sheet"
	"github.com/sdboyer/hypercase/walkthrough/sheets/step10/sheetcorpus"
)

// doc:begin register
func init() {
	hypercase.Register(
		sheetcorpus.Project,
		hypercase.Root("step10"),
		sheetcorpus.Circular, sheetcorpus.Dangling,
		sheetcorpus.SheetFormat, sheetcorpus.CSVFormat,
		hypercase.Use(sheetcorpus.Import, sheetcorpus.Parse), // computed here; their sections are left alone
		hypercase.Own(printSuite),
	)
}

// doc:end register

var printSuite = hypercase.Suite[*sheet.Parsed]{
	Name:        "print",
	Description: "Prints each formula back in canonical form.",
	Probe: func(p *sheet.Parsed) (why string, ok bool) {
		if len(p.Formulas()) == 0 {
			return "no formulas", false
		}
		return "", true
	},
	Outputs: []decl.Output{
		{Pattern: "formulas.txt", Description: "Each formula cell and its formula, in cell order.", Inputs: sheetcorpus.Formulas},
	},
	Run: func(t *hypercase.T, p *sheet.Parsed) {
		t.WriteFile("formulas.txt", sheet.Format(p))
	},
}

func TestCorpus(t *testing.T) { hypercase.Test(t) }
