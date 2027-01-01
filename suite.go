package hypercase

import (
	"io/fs"
	"path"
	"reflect"
	"slices"

	"github.com/sdboyer/hypercase/archive"
	"github.com/sdboyer/hypercase/decl"
	"github.com/sdboyer/hypercase/internal/lang"
)

// A Suite is a test of the matrix: it covers a class of outputs, or one
// command. In is the type the suite consumes: a corpus type, for the raw
// trees, or a stage, the product of a value morphism. The suite runs over
// every archive whose corpus type reaches In through the registered
// morphisms, and its files for an input are that hypercase's files, under
// out/<Name>/<lang>/. A Suite[fs.FS] runs over the archives of the
// directory its Corpus names, on their raw input views, with no corpus
// type.
type Suite[In any] struct {
	// Name is the test's name, and names its directory, out/<Name>/<lang>/.
	// Test names are unique per language per corpus root, morphisms' and
	// suites' together.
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
	// is, and the hypercase is skipped: it runs nothing. A suite with no probe is
	// for every input. A probe says no only to an input the suite can never
	// apply to. An input the test gets wrong today is a known gap, a line in
	// its archive's gaps section.
	Probe func(in In) (why string, ok bool)
	// Outputs declares every file the suite's hypercases may write, stdout.txt,
	// stderr.txt and error.txt included. A file no declaration matches fails
	// its hypercase, and so does one that two declarations match.
	Outputs []decl.Output
	// Run runs the test on one input, as a Go test does: it reads the
	// input's flaws with t.Has, calls the code under test, and fails
	// with t.Error when the code did wrong. It writes the hypercase's files with
	// t.WriteFile, the error the code returned with t.WriteError, and what
	// the code wrote with t.Stdout and t.Stderr, compared as stdout.txt and
	// stderr.txt. Whether the hypercase passes is the test's call, made through
	// t.
	Run func(t *T, in In)
	// Classifier refines the outcomes of the suite's hypercases that ran and
	// returned. A suite with none leaves them unrefined.
	Classifier Classifier[In]
}

// testID names the test of the given name, as this hypercase runs it: in
// its language, lang.Go, which follows the test's name wherever an archive
// or a hypercase's address names the test, as out/<test>/<lang>/.
func testID(name string) archive.TestID { return archive.NewTestID(name, lang.Go) }

// ownGaps returns the lines of gaps that mark hypercases of this hypercase's
// tests, and the variants its perturbations make: those in its language,
// as archive.Gap.Lang gives it. A line in another language marks a hypercase
// that language's hypercase runs, or a variant it makes.
func ownGaps(gaps []archive.Gap) []archive.Gap {
	var own []archive.Gap
	for _, g := range gaps {
		if g.Lang() == lang.Go {
			own = append(own, g)
		}
	}
	return own
}

// aTest is a test with its type erased: a suite's, or a morphism's.
type aTest struct {
	name        string
	description string
	corpus      string // a Suite[fs.FS]'s Corpus
	outputs     []decl.Output
	consumes    reflect.Type
	probe       func(in any) (string, bool)
	run         func(t *T, in any)
	classifier  *classifier // a suite's, or nil
	morphism    *morphism   // the test's morphism, for a morphism's test
}

// kind names what the test is, in a message.
func (c *aTest) kind() string {
	if c.morphism != nil {
		return "morphism"
	}
	return "suite"
}

// describe names the test and what it consumes, in a message.
func (c *aTest) describe() string {
	if c.morphism != nil {
		return c.morphism.describe()
	}
	if c.corpus != "" {
		return "the suite " + c.name + ", over the raw input views of testdata/" + c.corpus + "/"
	}
	return "the suite " + c.name + ", over " + c.consumes.String()
}

// declared returns the patterns of the test's output declarations that
// match a file's path.
func (c *aTest) declared(p string) []string {
	var hit []string
	for _, o := range c.outputs {
		if ok, _ := path.Match(o.Pattern, p); ok {
			hit = append(hit, o.Pattern)
		}
	}
	return hit
}

// testDecl is what Own accepts as a suite.
type testDecl interface {
	test() *aTest
}

func (s Suite[In]) test() *aTest {
	c := &aTest{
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
