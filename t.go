package hypercase

import (
	"bytes"
	"fmt"
	"io"
	"slices"
	"strings"
	"testing"

	"github.com/sdboyer/hypercase/decl"
	"github.com/sdboyer/jenny"
)

// A T is what a test receives for one case: the case's testing.TB, through
// which the test logs and fails as any Go test does, and the ways it writes
// the case's files and reads its input's properties.
//
// T overrides testing.TB's failure methods, Error, Errorf, Fatal, Fatalf,
// Fail and FailNow, and its Failed, so the framework decides what a
// failure means: a case whose test fails is a failed case, which fails its
// Go test unless a gaps line marks it, and on a frozen case is recorded
// and compared with what the case commits. Each message given to Error,
// Errorf, Fatal or Fatalf is the failure's text, in order. FailNow, and so
// Fatal and Fatalf, ends the test's run.
//
// T's Skip, Skipf and SkipNow fail the case: a probe decides which cases
// are for a suite, and a lift has no probe. Each ends the test's run.
//
// T.Run and T.Parallel panic: hypercase expands inputs and tests itself,
// so a subtest or a parallel run inside a case has no meaning. Code that
// goes around T to the testing.TB it embeds gets undefined behavior.
type T struct {
	testing.TB

	archive  string
	test     string // the test's name
	isLift   bool   // a lift's test
	stated   []string
	property func(name string) (decl.Property, bool) // nil for a lift another package owns

	files    []wrote
	stdout   bytes.Buffer
	stderr   bytes.Buffer
	err      error
	wroteErr bool
	failed   bool
	failures []string
	reads    map[string]bool
	calls    []jenny.Call
	faults   []tFault
}

// A tFault is a misuse of T: what was wrong, and what to do.
type tFault struct{ body, advice string }

// A wrote is one file a case's test wrote: its path under the test's
// directory, out/<test>/, and its bytes.
type wrote struct {
	path string
	data []byte
}

// newT is the T of one run of a test on a case: tb is the Go test it
// embeds, stated the properties the input states, and property finds a
// property the package registers, by name.
func newT(tb testing.TB, archive, test string, isLift bool, stated []string, property func(string) (decl.Property, bool)) *T {
	return &T{TB: tb, archive: archive, test: test, isLift: isLift, stated: stated, property: property, reads: map[string]bool{}}
}

// unwound is what FailNow and SkipNow panic with, to end the test's run:
// call recovers it, and records which ended it.
type unwound struct{ skip bool }

// fault records a misuse of T, which fails the case whether or not a gaps
// line marks it: the case has no outcome, and an update writes nothing for
// it. Each fault is recorded once.
func (t *T) fault(body, advice string) {
	if f := (tFault{body, advice}); !slices.Contains(t.faults, f) {
		t.faults = append(t.faults, f)
	}
}

// WriteFile writes a file of the case, at a slash path under the test's
// directory, out/<test>/. The test's Outputs declare it, and an update
// writes it as the case's golden. A lift writes its files as a suite's test
// does, a rendering of its product among them: they are its own case's,
// and never part of its product, which is what its Run returns.
func (t *T) WriteFile(path string, data []byte) {
	t.files = append(t.files, wrote{path: path, data: bytes.Clone(data)})
}

// WriteError writes the error the code under test returned, as the case's
// error.txt: through the project's RenderError, with the ranges of its
// inputs file from the project's Positions, where error.txt's declaration
// states decl.FromPositions, and the codes of its outcome from the
// project's Codes. Writing an error doesn't fail the test. A test writes
// at most one error, and never a nil one. A lift's error is the one its
// Run returns, so a lift calls none.
func (t *T) WriteError(err error) {
	switch {
	case t.isLift:
		t.fault(fmt.Sprintf("The lift %s called WriteError, and a lift's error is the one its Run returns.", t.test), "Fix the lift.")
	case err == nil:
		t.fault("The test called WriteError with a nil error.", "Fix the test: write the error the code under test returned, when it returned one.")
	case t.wroteErr:
		t.fault("The test called WriteError twice, and a case has one error.txt.", "Fix the test: write the error the code under test returned, once.")
	default:
		t.err, t.wroteErr = err, true
	}
}

// Stdout returns the writer of the case's stdout.txt. A lift writes no
// stdout.txt.
func (t *T) Stdout() io.Writer {
	if t.isLift {
		t.fault(fmt.Sprintf("The lift %s called Stdout, and a lift writes no stdout.txt.", t.test), "Fix the lift: what it writes to Stderr is its stderr.txt.")
		return io.Discard
	}
	return &t.stdout
}

// Stderr returns the writer of the case's stderr.txt.
func (t *T) Stderr() io.Writer { return &t.stderr }

// Archive returns the name of the case's archive.
func (t *T) Archive() string { return t.archive }

// Has reports whether the input states any of the properties given, and
// records that the test read each: the case's outcome lists the properties
// its test read. Each is a property the package registers, as it registers
// it. A package that uses a lift another package owns needn't register
// what the lift reads: the owner's run checks it.
func (t *T) Has(properties ...decl.Property) bool {
	if len(properties) == 0 {
		t.fault("The test called Has with no property.", "Fix the test: give Has the properties it reads.")
		return false
	}
	has := false
	for _, p := range properties {
		switch q, ok := t.lookup(p); {
		case !ok:
			t.fault(fmt.Sprintf("The test called Has with the property %s, and the package registers no property of that name.", p.Name), "Register the property, or fix the test.")
			continue
		case q != p:
			t.fault(fmt.Sprintf("The test called Has with a property named %s, which the package registers with another description.", p.Name), fmt.Sprintf("Keep one declaration of %s, with one description: register it, and give it to Has.", p.Name))
			continue
		}
		t.reads[p.Name] = true
		has = has || slices.Contains(t.stated, p.Name)
	}
	return has
}

// Calls records one call a jenny made, as jenny.Jenny.GenerateWith reports
// it: a file lift's Run passes it to GenerateWith, as the observer of the
// pipeline that makes its product. A call of kind jenny.Check, a check of
// jenny's own that failed, fails the case whether or not a gaps line marks
// it. A test that observes one call itself wraps Calls:
//
//	func(c jenny.Call) { t.Calls(c); ... }
func (t *T) Calls(c jenny.Call) {
	t.calls = append(t.calls, c)
	if c.Kind == jenny.Check {
		t.fault(fmt.Sprintf("jenny's own check %s failed on the case:\n  %s", c.Name, strings.ReplaceAll(fmt.Sprint(c.Err), "\n", "\n  ")), "Fix the jenny pipeline.")
	}
}

// Error records a failure of the test, with the text fmt.Sprintln gives
// args, less its newline.
func (t *T) Error(args ...any) { t.fail(fmt.Sprintln(args...)) }

// Errorf records a failure of the test, with the text fmt.Sprintf gives.
func (t *T) Errorf(format string, args ...any) { t.fail(fmt.Sprintf(format, args...)) }

// Fail records a failure of the test, with no text.
func (t *T) Fail() { t.failed = true }

// FailNow records a failure of the test, with no text, and ends its run.
func (t *T) FailNow() {
	t.failed = true
	panic(unwound{})
}

// Fatal is Error, then FailNow.
func (t *T) Fatal(args ...any) {
	t.Error(args...)
	t.FailNow()
}

// Fatalf is Errorf, then FailNow.
func (t *T) Fatalf(format string, args ...any) {
	t.Errorf(format, args...)
	t.FailNow()
}

// Failed reports whether the test failed on the case.
func (t *T) Failed() bool { return t.failed }

// Skip fails the case, and ends the test's run.
func (t *T) Skip(args ...any) { t.skip(fmt.Sprintln(args...)) }

// Skipf fails the case, and ends the test's run.
func (t *T) Skipf(format string, args ...any) { t.skip(fmt.Sprintf(format, args...)) }

// SkipNow fails the case, and ends the test's run.
func (t *T) SkipNow() { t.skip("") }

// Run panics: a case runs no subtests.
func (t *T) Run(name string, f func(t *T)) bool {
	panic(fmt.Sprintf("hypercase: T.Run(%q) was called. A case runs no subtests: hypercase expands inputs and tests itself.", name))
}

// Parallel panics: a case doesn't run in parallel.
func (t *T) Parallel() {
	panic("hypercase: T.Parallel was called. A case doesn't run in parallel: hypercase runs each case's tests itself.")
}

func (t *T) fail(msg string) {
	t.failed = true
	t.failures = append(t.failures, strings.TrimSuffix(msg, "\n"))
}

func (t *T) skip(msg string) {
	why := "A test can't skip a case: a probe decides which cases are for a suite."
	if t.isLift {
		why = "A lift can't skip a case: a lift runs on every input of the type it consumes."
	}
	if msg = strings.TrimSuffix(msg, "\n"); msg != "" {
		msg = ": " + msg
	}
	t.fault(fmt.Sprintf("The test skipped its case%s.", msg), why)
	panic(unwound{skip: true})
}

// failure is the text of the test's failure, its failure file: each
// message, ending with a newline.
func (t *T) failure() []byte {
	var b []byte
	for _, m := range t.failures {
		b = append(b, m...)
		b = append(b, '\n')
	}
	return b
}

// lookup finds a property the package registers, by the name of p; p
// itself, for a lift another package owns.
func (t *T) lookup(p decl.Property) (decl.Property, bool) {
	if t.property == nil {
		return p, true
	}
	return t.property(p.Name)
}

// read returns the properties the test read, sorted.
func (t *T) read() []string {
	var names []string
	for n := range t.reads {
		names = append(names, n)
	}
	slices.Sort(names)
	return names
}
