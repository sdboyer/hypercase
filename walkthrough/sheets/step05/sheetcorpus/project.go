// walkthrough/sheets/step05/sheetcorpus/project.go
package sheetcorpus

import "github.com/sdboyer/hypercase/decl"

var Project = decl.Project{
	UpdateVar: "SHEETS_UPDATE_GOLDEN",
	Positions: positions,
}

var Circular = decl.Flaw{
	Name:        "circular",
	Description: "Some cell's formula refers back to itself, directly or through other cells.",
}

// doc:begin flaws
var Malformed = decl.Flaw{
	Name:        "malformed",
	Description: "Some cell holds neither a number nor a formula.",
}

var Dangling = decl.Flaw{
	Name:        "dangling",
	Description: "Some formula refers to a cell the sheet doesn't have.",
}

// doc:end flaws
