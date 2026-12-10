// walkthrough/sheets/step04/sheetcorpus/project.go
package sheetcorpus

import "github.com/sdboyer/hypercase/decl"

var Project = decl.Project{
	UpdateVar: "SHEETS_UPDATE_GOLDEN",
	Positions: positions,
}

// doc:begin flaws
var Circular = decl.Flaw{
	Name:        "circular",
	Description: "Some cell's formula refers back to itself, directly or through other cells.",
}

// doc:end flaws
