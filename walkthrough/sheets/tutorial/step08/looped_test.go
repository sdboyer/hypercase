package step08

import (
	"github.com/sdboyer/hypercase/decl"
	"github.com/sdboyer/hypercase/walkthrough/sheets/sheet"
	"github.com/sdboyer/hypercase/walkthrough/sheets/tutorial"
	"github.com/sdboyer/jenny"
)

var looped = decl.Perturbation[Sheet]{
	Name:        "looped",
	Description: "The first cell, in cell order, replaced by a reference to itself, so the sheet has a cycle.",
	// Flaws that the perturbation introduces on every generated variant.
	Gives: []decl.Flaw{circular},
	// Reports whether the perturbation is applicable to this input.
	Probe: func(base Sheet) (why string, ok bool) { return sheet.LoopableTable(base) },
	// Generates the variant's modified input files.
	Jenny: jenny.For[Sheet]().New("looped", func(base Sheet) (jenny.Files, error) {
		return tutorial.Files(sheet.LoopTable(base))
	}),
}
