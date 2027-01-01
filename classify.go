package hypercase

import (
	"bytes"
	"maps"
	"slices"
)

// A Classifier refines a suite's outcomes: it reads what a hypercase's run
// produced, and gives a detail that follows the outcome's state, as in
// passed div-zero. It can't change the state, and runs only on hypercases whose
// test ran and returned, passed or failed. A suite has at most one.
type Classifier[In any] struct {
	// Name names the classifier, under the naming rule.
	Name string
	// Description says what the classifier's details mean. It is required.
	Description string
	// Classify returns the hypercase's detail, or "" for none, from the value
	// the suite consumed and what its run produced. A detail is one line,
	// with no space at either end, and has no semicolon. An error, or a
	// panic, fails the hypercase, and an update then writes nothing for it.
	Classify func(in In, got Result) (string, error)
}

// A Result is what a hypercase's run produced, as a classifier reads it: the
// hypercase's files, the framework's among them, the error its test wrote, and
// whether its test failed.
type Result struct {
	files map[string][]byte
	// Err is the error the test wrote with T.WriteError, or nil where it
	// wrote none.
	Err error
	// Failed records that the test failed on the input.
	Failed bool
}

// File returns a copy of the hypercase's file at a path under out/<test>/<lang>/,
// such as values.txt or stdout.txt, or nil when the run produced none
// there.
func (r Result) File(path string) []byte {
	data, ok := r.files[path]
	if !ok {
		return nil
	}
	return append([]byte{}, data...)
}

// Paths returns the paths of the hypercase's files, sorted.
func (r Result) Paths() []string { return slices.Sorted(maps.Keys(r.files)) }

// classifier is a suite's classifier, with its type erased.
type classifier struct {
	name        string
	description string
	classify    func(in any, got Result) (string, error)
}

func (c Classifier[In]) erase() *classifier {
	if c.Name == "" && c.Description == "" && c.Classify == nil {
		return nil
	}
	e := &classifier{name: c.Name, description: c.Description}
	if c.Classify != nil {
		classify := c.Classify
		e.classify = func(in any, got Result) (string, error) { return classify(in.(In), got) }
	}
	return e
}

// newResult is a hypercase's result, from its files.
func newResult(files map[string][]byte, err error, failed bool) Result {
	r := Result{files: map[string][]byte{}, Err: err, Failed: failed}
	for p, data := range files {
		r.files[p] = bytes.Clone(data)
	}
	return r
}
