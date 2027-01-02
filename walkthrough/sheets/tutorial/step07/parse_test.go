package step07

import (
	"io/fs"

	"github.com/sdboyer/hypercase"
	"github.com/sdboyer/hypercase/decl"
	"github.com/sdboyer/hypercase/walkthrough/sheets/sheet"
	"github.com/sdboyer/hypercase/walkthrough/sheets/tutorial"
	"github.com/sdboyer/jenny"
)

// Wrapping fs.FS in distinct types lets hypercase wire morphisms to tests.
type Sheet struct{ fs.FS }
type Cells struct{ fs.FS }

var sheetFormat = decl.Format[Sheet]{
	Dir:         "sheet",
	Description: "A spreadsheet as a fixed-width ASCII table in in/sheet/table.txt.",
}

var cellsFormat = decl.Format[Cells]{
	Dir:         "cells",
	Description: "Parsed spreadsheet cells, one file per cell under cells/.",
}

var parser = jenny.For[Sheet]().New("parse", func(in Sheet) (jenny.Files, error) {
	return tutorial.Files(sheet.ParseTableFS(in))
})

var parse = hypercase.FileMorphism[Sheet, Cells]{
	Name:        "parse",
	Description: "Parses the ASCII table into one file per non-empty cell.",
	Outputs: []decl.Output{
		{Pattern: "error.txt", Description: "Why the sheet can't be parsed.", Inputs: decl.AllInputs},
	},
	// Product declares the files this morphism passes to downstream tests.
	Product: []decl.Output{
		{Pattern: "cells/*", Description: "One file per non-empty cell.", Inputs: decl.AllInputs},
	},
	Run: func(t *hypercase.T, in Sheet) (jenny.Files, error) {
		fl, err := parser.GenerateWith(t.Calls, in)
		if err != nil {
			t.Errorf("can't parse the sheet: %v", err)
		}
		return fl, err
	},
}
