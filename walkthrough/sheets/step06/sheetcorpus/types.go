// walkthrough/sheets/step06/sheetcorpus/types.go
package sheetcorpus

import (
	"io/fs"

	"github.com/sdboyer/hypercase"
	"github.com/sdboyer/hypercase/decl"
	"github.com/sdboyer/hypercase/walkthrough/sheets/sheet"
)

// doc:begin types
type Sheet struct{ fs.FS } // in/sheet/A1, in/sheet/B1, …

var SheetFormat = decl.Format[Sheet]{
	Dir:         "sheet", // testdata/sheet/*.txtar
	Description: "A spreadsheet: one file per cell under in/sheet/, holding a number or a formula.",
}

var Parse = hypercase.Morphism[Sheet, *sheet.Parsed]{
	Name:        "parse",
	Description: "Parses every cell.",
	Outputs: []decl.Output{
		{Pattern: "error.txt", Description: "The cell that is neither a number nor a formula.", Inputs: decl.FromPositions},
	},
	Run: func(t *hypercase.T, in Sheet) (*sheet.Parsed, error) {
		p, err := sheet.Parse(in)
		switch {
		case err != nil && !t.Has(Malformed):
			t.Errorf("can't parse the sheet: %v", err)
		case err == nil && t.Has(Malformed):
			t.Error("parsed a malformed sheet")
		}
		return p, err
	},
}

var Resolve = hypercase.Morphism[*sheet.Parsed, *sheet.Graph]{
	Name:        "resolve",
	Description: "Orders the cells so that each comes after the cells it refers to.",
	Outputs: []decl.Output{
		{Pattern: "error.txt", Description: "The cycle, or the reference to a missing cell.", Inputs: decl.FromPositions},
	},
	Run: func(t *hypercase.T, p *sheet.Parsed) (*sheet.Graph, error) {
		g, err := sheet.Resolve(p)
		switch {
		case err != nil && !t.Has(Circular, Dangling):
			t.Errorf("can't resolve the sheet: %v", err)
		case err == nil && t.Has(Circular, Dangling):
			t.Error("resolved a circular or dangling sheet")
		}
		return g, err
	},
}

// doc:end types
