package hypercase

import (
	"io/fs"
	"path"
	"reflect"
	"slices"

	"github.com/sdboyer/hypercase/decl"
)

// A Suite is a test of the matrix: it covers a class of outputs, or one
// command. In is the type the suite consumes: a corpus type, for the raw
// trees, or a stage, the product of a value lift. The suite runs over every
// archive whose corpus type reaches In through the registered lifts, and
// its files for an input are that case's files, under out/<Name>/. A
// Suite[fs.FS] runs over the archives of the directory its Corpus names,
// on their raw input views, with no corpus type.
type Suite[In any] struct {
	// Name is the test's name, and names its directory, out/<Name>/. Test
	// names are unique per corpus root, lifts' and suites' together.
	Name string
	// Description says what the suite does. It is required.
	Description string
	// Corpus names the directory of the archives a Suite[fs.FS] runs over,
	// testdata/<Corpus>/ under the corpus root, which no corpus type
	// declares. A suite that consumes any other type names none: the type
	// says which archives it runs over.
	Corpus string
	// Probe decides whether an input is for the suite, from the value of the
	// type it consumes alone. When it says no, it gives the reason, one line
	// with no space at either end and no semicolon, as an outcome's detail
	// is, and the case is skipped: it runs nothing. A suite with no probe is
	// for every input. A probe says no only to an input the suite can never
	// apply to. An input the test gets wrong today is a known gap, a line in
	// its archive's gaps section.
	Probe func(in In) (why string, ok bool)
	// Outputs declares every file the suite's cases may write, stdout.txt,
	// stderr.txt and error.txt included. A file no declaration matches fails
	// its case, and so does one that two declarations match.
	Outputs []decl.Output
	// Run runs the test on one input, as a Go test does: it reads the
	// input's properties with t.Has, calls the code under test, and fails
	// with t.Error when the code did wrong. It writes the case's files with
	// t.WriteFile, the error the code returned with t.WriteError, and what
	// the code wrote with t.Stdout and t.Stderr, compared as stdout.txt and
	// stderr.txt. Whether the case passes is the test's call, made through
	// t.
	Run func(t *T, in In)
	// Classifier refines the outcomes of the suite's cases that ran and
	// returned. A suite with none leaves them unrefined.
	Classifier Classifier[In]
}

// column is a test with its type erased: a suite's, or a lift's.
type column struct {
	name        string
	description string
	corpus      string // a Suite[fs.FS]'s Corpus
	outputs     []decl.Output
	consumes    reflect.Type
	probe       func(in any) (string, bool)
	run         func(t *T, in any)
	classifier  *classifier // a suite's, or nil
	lift        *lift       // the column's lift, for a lift's column
}

// kind names what the column is, in a message.
func (c *column) kind() string {
	if c.lift != nil {
		return "lift"
	}
	return "suite"
}

// describe names the column and what it consumes, in a message.
func (c *column) describe() string {
	if c.lift != nil {
		return c.lift.describe()
	}
	if c.corpus != "" {
		return "the suite " + c.name + ", over the raw input views of testdata/" + c.corpus + "/"
	}
	return "the suite " + c.name + ", over " + c.consumes.String()
}

// declared returns the patterns of the column's output declarations that
// match a file's path.
func (c *column) declared(p string) []string {
	var hit []string
	for _, o := range c.outputs {
		if ok, _ := path.Match(o.Pattern, p); ok {
			hit = append(hit, o.Pattern)
		}
	}
	return hit
}

// columnDecl is what Own accepts as a suite.
type columnDecl interface {
	column() *column
}

func (s Suite[In]) column() *column {
	c := &column{
		name:        s.Name,
		description: s.Description,
		corpus:      s.Corpus,
		outputs:     slices.Clone(s.Outputs),
		consumes:    reflect.TypeFor[In](),
		classifier:  s.Classifier.erase(),
	}
	if s.Probe != nil {
		probe := s.Probe
		c.probe = func(in any) (string, bool) { return probe(in.(In)) }
	}
	if s.Run != nil {
		run := s.Run
		c.run = func(t *T, in any) { run(t, in.(In)) }
	}
	return c
}

// A corpusType is a registered decl.Type.
type corpusType struct {
	dir           string
	description   string
	goType        reflect.Type
	new           func(view fs.FS) any
	perturbations []*perturbation
}
