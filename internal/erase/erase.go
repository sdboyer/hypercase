// Package erase holds the type-erased forms of decl's generic
// declarations. decl builds them, and hypercase reads them, so decl's
// declarations need no exported method for the framework.
package erase

import (
	"io/fs"
	"reflect"

	"github.com/sdboyer/jenny"
)

// A Flaw mirrors decl.Flaw.
type Flaw struct {
	Name        string
	Description string
}

// A Format is a decl.Format with its type argument erased.
type Format struct {
	Dir         string
	Description string
	GoType      reflect.Type
	// New wraps an input view as a value of GoType.
	New           func(view fs.FS) any
	Perturbations []*Perturbation
}

// A Perturbation is a decl.Perturbation with its type argument erased.
type Perturbation struct {
	Name        string
	Description string
	Gives       []Flaw
	Keeps       []Flaw
	// GoType is the type of the format the perturbation is of.
	GoType reflect.Type
	// Probe calls the perturbation's Probe on a base's input view, or is nil
	// when it has none.
	Probe func(view fs.FS) (string, bool)
	// Generate runs the perturbation's jenny on a base's input view, or is nil
	// when it has none.
	Generate func(view fs.FS) (*jenny.FS, error)
}

// Of returns the erased form of a decl declaration, a *Format or a
// *Perturbation, and false for anything else. decl sets it when it is
// initialized.
var Of func(v any) (any, bool)
