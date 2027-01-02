// Package decl holds the declarations a project makes to hypercase.
//
// It doesn't import testing, so a project's ordinary packages can hold what
// they declare, and its commands can use the declarations too.
package decl

import (
	"io/fs"
	"strings"

	"github.com/sdboyer/jenny"
)

// Project is what a project supplies to hypercase. Every package that
// registers with hypercase registers its project.
type Project struct {
	// UpdateVar names the environment variable that runs an update. Set to
	// 1, it makes go test write the goldens instead of comparing them. An
	// update is the whole module's, UpdateVar=1 go test ./..., and each
	// package's registry records where it runs: in the module root, or at
	// the top of the package's repository where the module root is outside
	// it. The packages whose updates run in one directory give their
	// projects one variable, as their registries record one command.
	UpdateVar string
	// RenderError renders an error that a test wrote with T.WriteError, or
	// that a morphism's Run returned, for the hypercase's error.txt. It
	// receives the hypercase's input view, so it can quote the input the
	// error points at, and what it returns ends with a newline. Without it,
	// error.txt is the error's text and a newline. A panic's error.txt is
	// never rendered: it is the panic's value, then the function the panic
	// came from, where hypercase finds one, on a line of its own, as
	// "in <function>". An InputFault is never rendered either: no run
	// writes an error.txt for its hypercase.
	RenderError func(in fs.FS, err error) []byte
	// Codes gives the codes of an error that a test wrote or a morphism
	// returned, for the codes line of the hypercase's outcome, sorted, each
	// once. A code is not empty, and has no space, semicolon, carriage
	// return or newline. Without Codes, an outcome has no codes line.
	Codes func(err error) []string
	// Positions finds where in the hypercase's input view an error that a test
	// wrote or a morphism returned points: the ranges of an error.txt
	// whose declaration states FromPositions. It receives that view, the
	// one RenderError receives, so it can read what turns a position into a
	// path in the view, such as a file that names the root the error's
	// positions are under. It may be called for such an error.txt on any
	// run of its hypercase, so it is a function of its arguments alone. Every
	// package that registers such a declaration, owned or used, supplies
	// it. A panic's error.txt has no error to give it, and so no ranges.
	Positions func(in fs.FS, err error) []Range
	// IssueLinks link the text that names an issue, in a gap or a
	// description, to the issue: one per issue tracker the project's gaps
	// name. The registry records them, and hypercase report reads
	// them from there.
	IssueLinks []IssueLink
}

// A Range is a span of lines in one file of a hypercase's input view: the view
// RenderError receives, the input's view with its variant's overlay laid
// over it, or, past a file morphism, the last one's product.
type Range struct {
	// Path is the file's slash path in the view: sheet/A1.
	Path string
	// Start and End are the span's first and last lines, counted from 1,
	// End included. Start and End both 0 is the whole file.
	Start, End int
}

// Inputs says where an output declaration's files come from, in the
// hypercase's input view: an InputsFunc, which maps each file to its ranges;
// AllInputs, which says each file depends on the whole view; or, on a
// declaration whose pattern is error.txt, FromPositions. Nothing else
// implements it.
type Inputs interface{ inputs() }

// An InputsFunc maps one output file, by its path under the test's
// directory, or, for a file morphism's product, by its path in the
// product, to the ranges of the hypercase's input view it comes from. It
// receives that view, the one RenderError receives, which past a file
// morphism is the last one's product; for a file morphism's own
// declarations, it is the morphism's input view. It is called for each
// file of each run of the hypercase, so it is a function of its arguments alone.
// An error.txt declaration takes no InputsFunc.
type InputsFunc func(in fs.FS, path string) ([]Range, error)

func (InputsFunc) inputs() {}

// inputsKind is the kind of AllInputs and FromPositions, which a
// declaration states in place of a function.
type inputsKind int

func (inputsKind) inputs() {}

const (
	// AllInputs states that each of the declaration's files depends on the
	// whole input view. It is the explicit escape from a map, and the
	// hypercase's inputs file says so of each file.
	AllInputs inputsKind = 1
	// FromPositions states that an error.txt's ranges are where the
	// project's Positions says the error points. Only a declaration whose
	// pattern is exactly error.txt states it.
	FromPositions inputsKind = 2
)

// An IssueLink links text that names an issue to the issue. Each match of
// Pattern, in a gap or a description, links to the URL that the
// template URL makes from it.
type IssueLink struct {
	// Pattern is a regular expression, in the syntax of package regexp,
	// that matches text naming an issue: sheets#(\d+).
	Pattern string
	// URL is the template of the issue's URL. It may use the expression's
	// groups, as regexp.Regexp.Expand does:
	// https://example.com/sheets/issues/$1.
	URL string
}

// A Format declares a format, the shape of the inputs of a directory of
// archives, and the Go type T bound to it. T wraps an input view,
// everything under its archive's in/, with the trees as its top-level
// directories. A test that consumes T receives the raw trees.
type Format[T ~struct{ fs.FS }] struct {
	// Dir names the directory of the format's archives, testdata/<Dir>/
	// under the corpus root. Nothing in an archive names its format.
	Dir string
	// Description says what the format's inputs are. It is required.
	Description string
	// Perturbations are the format's perturbations. Each makes a variant of
	// every archive's base it doesn't decline, so every package that runs
	// the format runs them. In each language, one package owns each, by
	// giving it to hypercase.Own, and writes and judges its variants'
	// inputs.
	Perturbations []Perturbation[T]
}

// A Perturbation makes a variant of an input from its base: one
// mechanical change, such as a cycle added, that makes a useful input from
// most bases of its format. An update writes the variant's in/ files,
// under perturbation/<Name>/<lang>/ in the base's archive, and every test
// runs on it. Where the perturbation declines the base, the update writes
// why instead, as perturbation/<Name>/<lang>/declined.
type Perturbation[T ~struct{ fs.FS }] struct {
	// Name names the perturbation, and its variant's sections,
	// perturbation/<Name>/<lang>/. Names are unique per format.
	Name string
	// Description says what the perturbation changes. It is required, and it
	// is the description of each variant the perturbation makes.
	Description string
	// Gives lists the flaws every variant has. A variant's
	// flaws are Gives, and each flaw of Keeps its base states.
	Gives []Flaw
	// Keeps lists the flaws a variant has when its base states them.
	// A base that states a flaw the perturbation neither gives nor keeps
	// is declined, with that as the reason.
	Keeps []Flaw
	// Probe decides from the base's input view alone whether the perturbation
	// makes a variant of it. When it says no, it gives the reason: one
	// line, not empty, with no space at either end, and not shaped like an
	// archive's section marker, such as "-- x --". A perturbation with no
	// probe makes a variant of every base it doesn't decline for its
	// flaws.
	Probe func(base T) (why string, ok bool)
	// Jenny makes the variant's input view from the base's: the files it
	// generates are the variant's whole input view, by their paths in it,
	// with the trees as their top-level directories. It is required.
	Jenny jenny.Jenny[T]
}

// A Flaw is a named fact about an input that the code under test should
// refuse it for, such as circular: a sheet in which some formula refers
// back to itself. An input states the flaws it has in its archive's flaws
// section, or, for an input whose right behavior is undecided, the flaw its
// pending decision would most likely need, and a test reads them with
// T.Has.
type Flaw struct {
	// Name is the flaw's name, as an input's flaws section states it.
	Name string
	// Description says what the fact is. It is required.
	Description string
}

// An InputFault is an error that says a hypercase's input can't be judged
// at all: its view lacks what the test reads, such as the sheet/ tree every
// sheet has, or holds two files where the test reads one. That is the
// input's fault, not a verdict of the code under test, and no flaw states
// it. A morphism's Run returns one, or a test writes one with T.WriteError,
// itself or wrapped, and hypercase finds it with errors.As. The hypercase
// then fails in every run, with the error's text, whether or not a gap
// marks it, and an update writes nothing for it. The faults T records in
// the same run, such as a call of Has with no flaw, and a panic are
// reported beside it. The test's failure and the files it wrote aren't
// checked: they come from an input that can't be judged. The project's
// RenderError, Codes and Positions never receive it.
//
// An error that joins one with other errors is the input's fault as a
// whole: the note quotes all their text, and none of them is rendered. Past
// a value morphism that returns one, the hypercases stop, as past any
// error. Past a file morphism, an update writes nothing for them, and a
// normal run runs them on the product and outcome the morphism's hypercase
// commits, or, where it commits none, fails them with a note that the
// update writes nothing for them. What the test wrote to stdout and stderr
// is logged, since no stdout.txt or stderr.txt is checked. The files a
// faulted hypercase commits stay as they are, and the hypercases and checks
// that read them go on reading them until the input is fixed.
type InputFault struct {
	// Err says what the input lacks: no sheet/ tree.
	Err error
}

// Error returns Err's text, or says there is none where the fault, or its
// Err, is nil, or the text is only space.
func (f *InputFault) Error() string {
	if f == nil || f.Err == nil || strings.TrimSpace(f.Err.Error()) == "" {
		return "no reason given"
	}
	return f.Err.Error()
}

// Unwrap returns Err, nil where the fault is.
func (f *InputFault) Unwrap() error {
	if f == nil {
		return nil
	}
	return f.Err
}

// A Property is a named fact about an input that a hypothesis classifies
// inputs by, such as circular: a sheet in which some formula refers back
// to itself. An input's polarity for it is P, anti-P or neither. An input
// states its polarity by hand in its archive's properties section, and a
// hypothesis's predicate may classify it too. No test reads a property:
// T.Has reads flaws, which are named apart from properties.
type Property struct {
	// Name is the property's name, as an input's properties section
	// states it.
	Name string
	// Description says what the fact is. It is required.
	Description string
}

// An Output declares a class of files a test writes under its directory,
// out/<test>/<lang>/. Every file a hypercase writes matches exactly one of its test's
// declarations: each file it writes with T.WriteFile, and stdout.txt,
// stderr.txt and error.txt, which the framework writes for it.
type Output struct {
	// Pattern matches the files' slash paths under the test's directory,
	// in the syntax of path.Match: values.txt, or tables/*.csv. A * doesn't
	// match a slash.
	Pattern string
	// Description says what the files hold. It is required.
	Description string
	// Inputs says where in the hypercase's input view the files come from: a
	// map, an InputsFunc; AllInputs; or, for error.txt, FromPositions or
	// AllInputs. It is required: a declaration that states none fails the
	// run. The hypercase's inputs file, out/<test>/<lang>/inputs, records what it
	// gives for each file.
	Inputs Inputs
}
