// Package erase holds the type-erased forms of decl's generic
// declarations. decl builds them, and hypercase reads them, so decl's
// declarations need no exported method for the framework.
package erase

import (
	"io/fs"
	"reflect"

	"github.com/sdboyer/jenny"
)

// A Property mirrors decl.Property.
type Property struct {
	Name        string
	Description string
}

// A Type is a decl.Type with its type argument erased.
type Type struct {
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
	Gives       []Property
	Keeps       []Property
	// GoType is the corpus type the perturbation is of.
	GoType reflect.Type
	// Probe calls the perturbation's Probe on a base's input view, or is nil
	// when it has none.
	Probe func(view fs.FS) (string, bool)
	// Generate runs the perturbation's jenny on a base's input view, or is nil
	// when it has none.
	Generate func(view fs.FS) (*jenny.FS, error)
}

// Of returns the erased form of a decl declaration, a *Type or a
// *Perturbation, and false for anything else. decl sets it when it is
// initialized.
var Of func(v any) (any, bool)
