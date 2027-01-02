package hypercase

import (
	"io/fs"
	"path"
	"reflect"

	"github.com/sdboyer/hypercase/decl"
	"github.com/sdboyer/jenny"
)

// A Morphism is a value morphism: a test that makes, from each input of
// the type it consumes, a format's type or the product of another morphism,
// a Go value of the type it reaches, which the tests past it consume. It
// runs once per input, for whichever hypercase first needs its product, and its
// own hypercase is tested once, as every test's is. Its hypercase's files go under
// out/<Name>/<lang>/: error.txt when its Run returns an error, stderr.txt
// when it writes to t.Stderr, and each file it writes with t.WriteFile,
// such as a rendering of its product.
type Morphism[In, Out any] struct {
	// Name is the test's name, and names its directory,
	// out/<Name>/<lang>/. Morphisms and suites share one name space.
	Name string
	// Description says what the morphism does. It is required.
	Description string
	// Outputs declares the hypercase's files, error.txt, stderr.txt and those
	// Run writes with t.WriteFile, as a suite declares its outputs, each
	// with a description.
	Outputs []decl.Output
	// Run makes the product from the input. An error it returns means only
	// that the input has no product: it is the hypercase's error.txt, and
	// every test past the morphism is stopped there. Whether erring was
	// right is the morphism's own call, made through t, as a suite's test
	// makes it. A decl.InputFault says instead that the input can't be
	// judged at all, which fails the hypercase. A t.Fatal, or any other end
	// of its run but a return, is a fault, as a panic is: the input has no
	// product, and the morphism's hypercase fails. Its product is read-only
	// to the tests that read it.
	Run func(t *T, in In) (Out, error)
}

// A FileMorphism is a file morphism: a morphism whose product is files,
// the input view of the format Out. Its product is committed in the
// input's archive under via/<Name>/<lang>/, laid out as the type's in/
// would be: via/<Name>/<lang>/sheet/A1 is sheet/A1 in the view its readers
// get. A normal run gives the tests past it the committed product, and an
// update the product the morphism makes. The files its Run writes with
// t.WriteFile are its hypercase's, under out/<Name>/<lang>/, as a value
// morphism's are, and never part of the product.
type FileMorphism[In any, Out ~struct{ fs.FS }] struct {
	// Name is the test's name, and names its directory, out/<Name>/<lang>/,
	// and its product's, via/<Name>/<lang>/. Morphisms and suites share
	// one name space.
	Name string
	// Description says what the morphism does. It is required.
	Description string
	// Outputs declares the hypercase's files, error.txt, stderr.txt and those
	// Run writes with t.WriteFile, as a suite declares its outputs, each
	// with a description.
	Outputs []decl.Output
	// Product declares the product's files, by their paths in its input
	// view, as Outputs declares the hypercase's files: sheet/*. Each file is in a
	// tree, a top-level directory of the view, and the tree params is
	// reserved, as in every input view. A file no declaration matches fails
	// the morphism's hypercase, and so does one that two match.
	Product []decl.Output
	// Run makes the product's files from the input, by their paths in its
	// input view, through the jenny pipeline that makes them, which it
	// calls with GenerateWith(t.Calls, in): t.Calls records each call the
	// pipeline makes, and a Run that returns a product with no call
	// recorded, an empty one included, fails the morphism's hypercase. The
	// framework validates the files as a jenny FS does, and a file it
	// refuses fails the hypercase. An error Run returns means only that the
	// input has no product, as a value morphism's does.
	Run func(t *T, in In) (jenny.Files, error)
}

// morphismDecl is what Own and Use accept as a morphism.
type morphismDecl interface {
	morphism(owned bool) *morphism
}

func (l Morphism[In, Out]) morphism(owned bool) *morphism {
	e := &morphism{
		name:        l.Name,
		description: l.Description,
		outputs:     append([]decl.Output(nil), l.Outputs...),
		in:          reflect.TypeFor[In](),
		out:         reflect.TypeFor[Out](),
		owned:       owned,
	}
	if l.Run != nil {
		run := l.Run
		e.run = func(t *T, in any) (any, error) { return run(t, in.(In)) }
	}
	return e
}

func (l FileMorphism[In, Out]) morphism(owned bool) *morphism {
	e := &morphism{
		name:        l.Name,
		description: l.Description,
		outputs:     append([]decl.Output(nil), l.Outputs...),
		product:     append([]decl.Output(nil), l.Product...),
		in:          reflect.TypeFor[In](),
		out:         reflect.TypeFor[Out](),
		owned:       owned,
		file:        true,
	}
	if l.Run != nil {
		run := l.Run
		e.files = func(t *T, in any) (jenny.Files, error) { return run(t, in.(In)) }
	}
	return e
}

// A morphism is a registered Morphism or FileMorphism, owned or used.
type morphism struct {
	name        string
	description string
	outputs     []decl.Output
	in, out     reflect.Type
	owned       bool
	// run is a value morphism's Run, nil where it gives none.
	run func(t *T, in any) (any, error)
	// A file morphism's: its product is a format's type, whose input view
	// files makes, and whose files product declares.
	file    bool
	files   func(t *T, in any) (jenny.Files, error)
	product []decl.Output
}

// describe names the morphism, its kind, and the types it goes from and
// to, in a message.
func (l *morphism) describe() string {
	kind := "morphism"
	if l.file {
		kind = "file morphism"
	}
	return "the " + kind + " " + l.name + ", from " + l.in.String() + " to " + l.out.String()
}

// declaredProduct returns the patterns of a file morphism's product
// declarations that match a file's path in its product.
func (l *morphism) declaredProduct(p string) []string {
	var hit []string
	for _, o := range l.product {
		if ok, _ := path.Match(o.Pattern, p); ok {
			hit = append(hit, o.Pattern)
		}
	}
	return hit
}

// test is the morphism's test, in the package that owns it.
func (l *morphism) test() *aTest {
	return &aTest{
		name:        l.name,
		description: l.description,
		outputs:     l.outputs,
		consumes:    l.in,
		morphism:    l,
	}
}

var fsType = reflect.TypeFor[fs.FS]()

// isFormatTypeShape reports whether t is shaped as a format's type: a
// struct whose one field is an embedded fs.FS.
func isFormatTypeShape(t reflect.Type) bool {
	return t.Kind() == reflect.Struct && t.NumField() == 1 && t.Field(0).Anonymous && t.Field(0).Type == fsType
}
