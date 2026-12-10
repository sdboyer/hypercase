package step10

import (
	"github.com/sdboyer/hypercase"
	"github.com/sdboyer/hypercase/decl"
)

var cyclic = decl.Property{
	Name:        "cyclic",
	Description: "Some cell's formula refers back to itself, directly or through other cells.",
}

var parseIgnoresCycles = hypercase.Hypothesis{
	Name:        "parse-ignores-cycles",
	Description: "parse accepts a sheet with a cycle as it accepts one without: finding a cycle is evaluate's work.",
	Property:    cyclic,
	Predictions: []hypercase.Prediction{
		{Test: "parse", P: "passed", AntiP: "passed"},
	},
}
