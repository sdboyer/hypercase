package step09

import (
	"io/fs"

	"github.com/sdboyer/hypercase"
	"github.com/sdboyer/hypercase/decl"
	"github.com/sdboyer/hypercase/walkthrough/sheets/sheet"
	"github.com/sdboyer/jenny"
)

type CSV struct{ fs.FS }

var csvType = decl.Type[CSV]{
	Dir:         "csv",
	Description: "A sheet exported as CSV: one file, in/csv/sheet.csv, with one record per row of the sheet.",
}

var importer = jenny.For[CSV]().New("import", func(in CSV) (jenny.Files, error) {
	return files(sheet.ImportCSV(in, "csv/sheet.csv"))
})

var importCSV = hypercase.FileLift[CSV, Sheet]{
	Name:        "import",
	Description: "Turns each CSV field into a cell: record 1's field 2 is B1.",
	Outputs: []decl.Output{
		{Pattern: "error.txt", Description: "Why the CSV can't be imported.", Inputs: decl.AllInputs},
	},
	Product: []decl.Output{
		{Pattern: "sheet/*", Description: "One file per cell, as in a sheet's in/sheet/.", Inputs: decl.AllInputs},
	},
	Run: func(t *hypercase.T, in CSV) (jenny.Files, error) {
		fl, err := importer.GenerateWith(t.Calls, in)
		if err != nil {
			t.Errorf("can't import the CSV: %v", err)
		}
		return fl, err
	},
}
