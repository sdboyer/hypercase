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
	// input's flaws with t.Has, calls the code under test, and fails
	// with t.Error when the code did wrong. It writes the case's files with
	// t.WriteFile, the error the code returned with t.WriteError, and what
	// the code wrote with t.Stdout and t.Stderr, compared as stdout.txt and
	// stderr.txt. Whether the case passes is the test's call, made through
	// t.
	Run func(t *T, in In)
	// Classifier refines the outcomes of the suite's cases that ran and
	// returned. A suite with none leaves them unrefined.
	Classifier Classifier[In]
	// Substitutes are other implementations of what Run tests. Each case
	// of the suite runs every one of them on its input too, and fails
	// where one gives other files than Run. A suite with none has one
	// implementation, the one Run tests.
	Substitutes []Substitute[In]
}

// A Substitute is a second implementation of what a suite tests: a port
// of the code, or the code with one part of it replaced. Its Run is a
// test as the suite's is, written against the substitute, and each case
// of the suite runs both on its input. The case's files are those the
// suite's Run gives, and a substitute's run gives the same ones, byte
// for byte: what the test wrote, its error, its failure and its outcome.
// A case fails where a substitute's files differ, and no update writes
// it.
type Substitute[In any] struct {
	// Name names the substitute, under the naming rule. No two of a
	// suite's substitutes have one name.
	Name string
	// Description says what the substitute replaces, and with what. It is
	// required.
	Description string
	// Run runs the test on one input against the substitute, as the
	// suite's Run runs it against the code.
	Run func(t *T, in In)
}

// aTest is a test with its type erased: a suite's, or a lift's.
type aTest struct {
	name        string
	description string
	corpus      string // a Suite[fs.FS]'s Corpus
	outputs     []decl.Output
	consumes    reflect.Type
	probe       func(in any) (string, bool)
	run         func(t *T, in any)
	classifier  *classifier // a suite's, or nil
	lift        *lift       // the test's lift, for a lift's test
	substitutes []*substitute
}

// substitute is a suite's substitute, with its type erased.
type substitute struct {
	name        string
	description string
	run         func(t *T, in any)
}

// kind names what the test is, in a message.
func (c *aTest) kind() string {
	if c.lift != nil {
		return "lift"
	}
	return "suite"
}

// describe names the test and what it consumes, in a message.
func (c *aTest) describe() string {
	if c.lift != nil {
		return c.lift.describe()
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
	for _, sub := range s.Substitutes {
		e := &substitute{name: sub.Name, description: sub.Description}
		if sub.Run != nil {
			run := sub.Run
			e.run = func(t *T, in any) { run(t, in.(In)) }
		}
		c.substitutes = append(c.substitutes, e)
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
