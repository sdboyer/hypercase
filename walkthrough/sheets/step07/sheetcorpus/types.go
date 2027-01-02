// walkthrough/sheets/step07/sheetcorpus/types.go
package sheetcorpus

import (
	"io/fs"

	"github.com/sdboyer/hypercase"
	"github.com/sdboyer/hypercase/decl"
	"github.com/sdboyer/hypercase/walkthrough/sheets/sheet"
	"github.com/sdboyer/jenny"
)

type Sheet struct{ fs.FS } // in/sheet/A1, in/sheet/B1, …

// doc:begin perturbations
var Looped = decl.Perturbation[Sheet]{
	Name:        "looped",
	Description: "The first cell in cell order, row by row then column by column, replaced by a reference to itself, so the sheet has a cycle.",
	Gives:       []decl.Flaw{Circular},
	Probe:       func(base Sheet) (why string, ok bool) { return sheet.Loopable(base) },
	Jenny: jenny.For[Sheet]().New("looped", func(base Sheet) (jenny.Files, error) {
		return view(sheet.Loop(base))
	}),
}

var Renamed = decl.Perturbation[Sheet]{
	Name:        "renamed",
	Description: "Every cell moved one row down, A1 to A2, with every reference rewritten to the moved cell.",
	Keeps:       []decl.Flaw{Circular, Dangling},
	Probe:       func(base Sheet) (why string, ok bool) { return sheet.Movable(base) },
	Jenny: jenny.For[Sheet]().New("renamed", func(base Sheet) (jenny.Files, error) {
		return view(sheet.MoveDown(base))
	}),
}

var SheetFormat = decl.Format[Sheet]{
	Dir:           "sheet",
	Description:   "A spreadsheet: one file per cell under in/sheet/, holding a number or a formula.",
	Perturbations: []decl.Perturbation[Sheet]{Looped, Renamed},
}

// view gives a sheet's every file as a perturbation's jenny returns them,
// by its path in the sheet's input view.
func view(fsys fs.FS, err error) (jenny.Files, error) {
	if err != nil {
		return nil, err
	}
	var files jenny.Files
	err = fs.WalkDir(fsys, ".", func(p string, d fs.DirEntry, err error) error {
		if err != nil || d.IsDir() {
			return err
		}
		data, err := fs.ReadFile(fsys, p)
		if err != nil {
			return err
		}
		files = append(files, jenny.NewFile(p, data))
		return nil
	})
	return files, err
}

// doc:end perturbations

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
