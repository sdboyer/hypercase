// walkthrough/sheets/step07/format/corpus_test.go
package format

import (
	"testing"

	"github.com/sdboyer/hypercase"
	"github.com/sdboyer/hypercase/decl"
	"github.com/sdboyer/hypercase/walkthrough/sheets/sheet"
	"github.com/sdboyer/hypercase/walkthrough/sheets/step07/sheetcorpus"
)

// doc:begin register
func init() {
	hypercase.Register(
		sheetcorpus.Project,
		hypercase.Root("step07"),
		sheetcorpus.Circular, sheetcorpus.Dangling,
		sheetcorpus.SheetType,
		hypercase.Use(sheetcorpus.Parse), // computed here; parse's sections are left alone
		hypercase.Own(format),
	)
}

// doc:end register

var format = hypercase.Suite[*sheet.Parsed]{
	Name:        "format",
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
