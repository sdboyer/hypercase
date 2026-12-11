package step10

import (
	"testing"

	"github.com/sdboyer/hypercase"
	"github.com/sdboyer/hypercase/decl"
	"github.com/sdboyer/hypercase/walkthrough/sheets/sheet"
)

var project = decl.Project{UpdateVar: "SHEETS_UPDATE_GOLDEN"}

var circular = decl.Flaw{
	Name:        "circular",
	Description: "Some cell's formula refers back to itself, directly or through other cells.",
}

// doc:begin register
func init() {
	hypercase.Register(project, hypercase.Root("tutorial/step10"), hypercase.RootPackage(), circular, cyclic, sheetType, csvType, hypercase.Own(importCSV, parse, looped, parseIgnoresCycles), evaluate)
}

// doc:end register

var evaluate = hypercase.Suite[*sheet.Parsed]{
	Name:        "evaluate",
	Description: "Evaluates every cell of the sheet.",
	Outputs: []decl.Output{
		{Pattern: "values.txt", Description: "Each cell's value, one per line, in cell order.", Inputs: decl.AllInputs},
		{Pattern: "error.txt", Description: "Why the sheet can't be evaluated.", Inputs: decl.AllInputs},
	},
	Run: func(t *hypercase.T, in *sheet.Parsed) {
		g, err := sheet.Resolve(in)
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
		t.WriteFile("values.txt", g.Evaluate().Format())
	},
}

func TestCorpus(t *testing.T) { hypercase.Test(t) }
