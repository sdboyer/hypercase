package hypercase

import (
	"io/fs"
	"path"
	"reflect"

	"github.com/sdboyer/hypercase/archive"
	"github.com/sdboyer/hypercase/decl"
	"github.com/sdboyer/jenny"
)

// A Converter is a value converter: a test that makes, from each input of
// the type it consumes, a corpus type or the product of another converter,
// a Go value of the type it reaches, which the tests past it consume. It
// runs once per input, for whichever case first needs its product, and its
// own case is tested once, as every test's is. Its case's files go under
// out/<Name>/: error.txt when its Run returns an error, stderr.txt when it
// writes to t.Stderr, and each file it writes with t.WriteFile, such as a
// rendering of its product.
type Converter[In, Out any] struct {
	// Name is the test's name, and names its directory, out/<Name>/.
	// Converters and suites share one name space.
	Name string
	// Description says what the converter does. It is required.
	Description string
	// Outputs declares the case's files, error.txt, stderr.txt and those
	// Run writes with t.WriteFile, as a suite declares its outputs, each
	// with a description.
	Outputs []decl.Output
	// Run makes the product from the input. An error it returns means only
	// that the input has no product: it is the case's error.txt, and every
	// test past the converter is stopped there. Whether erring was right is
	// the converter's own call, made through t, as a suite's test makes it.
	// A t.Fatal, or any other end of its run but a return, is a fault, as a
	// panic is: the input has no product, and the converter's case fails.
	// Its product is read-only to the tests that read it.
	Run func(t *T, in In) (Out, error)
}

// A FileConverter is a file converter: a converter whose product is files,
// the input view of the corpus type Out. Its product is committed in the
// input's archive under via/<Name>/, laid out as the type's in/ would be:
// via/<Name>/sheet/A1 is sheet/A1 in the view its readers get. A normal run
// gives the tests past it the committed product, and an update the product
// the converter makes. The files its Run writes with t.WriteFile are its
// case's, under out/<Name>/, as a value converter's are, and never part of
// the product.
type FileConverter[In any, Out ~struct{ fs.FS }] struct {
	// Name is the test's name, and names its directory, out/<Name>/, and its
	// product's, via/<Name>/. Converters and suites share one name space.
	Name string
	// Description says what the converter does. It is required.
	Description string
	// Outputs declares the case's files, error.txt, stderr.txt and those
	// Run writes with t.WriteFile, as a suite declares its outputs, each
	// with a description.
	Outputs []decl.Output
	// Product declares the product's files, by their paths in its input
	// view, as Outputs declares the case's files: sheet/*. Each file is in a
	// tree, a top-level directory of the view, and the tree params is
	// reserved, as in every input view. A file no declaration matches fails
	// the converter's case, and so does one that two match.
	Product []decl.Output
	// Run makes the product's files from the input, by their paths in its
	// input view, through the jenny pipeline that makes them, which it
	// calls with GenerateWith(t.Calls, in): t.Calls records each call the
	// pipeline makes, and a Run that returns a product with no call
	// recorded, an empty one included, fails the converter's case. The
	// framework validates the files as a jenny FS does, and a file it
	// refuses fails the case. An error Run returns means only that the
	// input has no product, as a value converter's does.
	Run func(t *T, in In) (jenny.Files, error)
}

// converterDecl is what Own and Use accept as a converter.
type converterDecl interface {
	converter(owned bool) *converter
}

func (l Converter[In, Out]) converter(owned bool) *converter {
	e := &converter{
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

func (l FileConverter[In, Out]) converter(owned bool) *converter {
	e := &converter{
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

// A converter is a registered Converter or FileConverter, owned or used.
type converter struct {
	name        string
	description string
	outputs     []decl.Output
	in, out     reflect.Type
	owned       bool
	// run is a value converter's Run, nil where it gives none.
	run func(t *T, in any) (any, error)
	// A file converter's: its product is a corpus type, whose input view
	// files makes, and whose files product declares.
	file    bool
	files   func(t *T, in any) (jenny.Files, error)
	product []decl.Output
}

// describe names the converter, its kind and what it converts, in a
// message.
func (l *converter) describe() string {
	kind := "converter"
	if l.file {
		kind = "file converter"
	}
	return "the " + kind + " " + l.name + ", from " + l.in.String() + " to " + l.out.String()
}

// viaDir is the prefix of a file converter's product's sections in an input
// whose sections start with prefix.
func (l *converter) viaDir(prefix string) string {
	return prefix + archive.Via + "/" + l.name + "/"
}

// declaredProduct returns the patterns of a file converter's product
// declarations that match a file's path in its product.
func (l *converter) declaredProduct(p string) []string {
	var hit []string
	for _, o := range l.product {
		if ok, _ := path.Match(o.Pattern, p); ok {
			hit = append(hit, o.Pattern)
		}
	}
	return hit
}

// test is the converter's test, in the package that owns it.
func (l *converter) test() *aTest {
	return &aTest{
		name:        l.name,
		description: l.description,
		outputs:     l.outputs,
		consumes:    l.in,
		converter:   l,
	}
}

var fsType = reflect.TypeFor[fs.FS]()

// isCorpusShape reports whether t is shaped as a corpus type: a struct
// whose one field is an embedded fs.FS.
func isCorpusShape(t reflect.Type) bool {
	return t.Kind() == reflect.Struct && t.NumField() == 1 && t.Field(0).Anonymous && t.Field(0).Type == fsType
}
