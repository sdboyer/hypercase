package step09

import (
	"io/fs"

	"github.com/sdboyer/hypercase"
	"github.com/sdboyer/hypercase/decl"
	"github.com/sdboyer/hypercase/walkthrough/sheets/sheet"
)

type Sheet struct{ fs.FS }

// doc:begin type
var sheetType = decl.Type[Sheet]{
	Dir:           "sheet",
	Description:   "A spreadsheet: one file per cell under in/sheet/, containing a number or a formula.",
	Perturbations: []decl.Perturbation[Sheet]{looped},
}

// doc:end type

var parse = hypercase.Lift[Sheet, *sheet.Parsed]{
	Name:        "parse",
	Description: "Parses every cell.",
	Outputs: []decl.Output{
		{Pattern: "error.txt", Description: "Why some cell can't be parsed.", Inputs: decl.AllInputs},
	},
	Run: func(t *hypercase.T, in Sheet) (*sheet.Parsed, error) {
		p, err := sheet.Parse(in)
		if err != nil {
			t.Errorf("can't parse the sheet: %v", err)
		}
		return p, err
	},
}
