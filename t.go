package hypercase

import (
	"bytes"
	"context"
	"fmt"
	"io"
	"runtime"
	"runtime/debug"
	"slices"
	"strings"
	"sync"
	"testing"

	"github.com/sdboyer/hypercase/decl"
	"github.com/sdboyer/jenny"
)

// A T is what a test receives for one case: the case's testing.TB, through
// which the test logs and fails as any Go test does, and the ways it writes
// the case's files and reads its input's flaws.
//
// T overrides testing.TB's failure methods, Error, Errorf, Fatal, Fatalf,
// Fail and FailNow, its Failed, its Cleanup and its Context, so the
// framework decides what a failure means: a case whose test fails is a
// failed case, which fails its Go test unless a gap marks it, and on
// a known gap is recorded and compared with what the case commits. Each
// message given to Error, Errorf, Fatal or Fatalf is the failure's text,
// in order. FailNow, and so Fatal and Fatalf, ends the test's run through
// runtime.Goexit, as testing.T's does, so no recover in the code under
// test stops it.
//
// T's Skip, Skipf and SkipNow fail the case: a probe decides which inputs
// are for a suite, and a converter has no probe. Each ends the test's run.
//
// T.Run and T.Parallel panic, and fail the case whether or not a gap
// marks it: hypercase expands inputs and tests itself, and decides which
// cases run at once, so a subtest or a parallel run inside a case has no
// meaning. A package runs its inputs at once with [ConcurrentInputs].
// Called on a goroutine the run starts, the panic, as any there, ends the
// test binary. Code that goes around T to the testing.TB it embeds gets
// undefined behavior. Code that needs a *testing.T of its own, subtests
// and all, gets one from [T.Testing], in a package that registers
// [ChildProcess].
//
// Setenv and Chdir are the embedded testing.TB's. Under
// [ConcurrentInputs], each archive's subtest runs in parallel, and Go's
// testing refuses both in a test below one that does, so each panics with
// testing's message, which fails the case as any panic does.
//
// As with testing.T, a test may call T's methods from goroutines it
// starts, but FailNow, Fatal, Fatalf and the skips only from the
// goroutine that runs it: elsewhere, each ends only its own goroutine.
// Failures and writes from several goroutines are recorded in the order
// they come, so on a known gap, whose failure and files are compared,
// the test orders them. The run's goroutines finish before it returns, and
// a suite's cleanups run then: once they have, a call of T's that writes
// panics. Cleanup says when a converter's run.
type T struct {
	testing.TB

	archive     string
	test        string // the test's name
	isConverter bool   // a converter's test
	stated      []string
	flaw        func(name string) (decl.Flaw, bool) // nil for a converter another package owns

	// ctx is a suite's Context, which cancel cancels just before its
	// cleanups run. A converter has neither: its Context is its input's Go
	// test's, which runs its cleanups.
	ctx    context.Context
	cancel context.CancelFunc

	// mu guards what follows, which the run's goroutines may change.
	mu       sync.Mutex
	returned bool   // the run returned, so T takes no more
	ended    ending // how T first ended the run, through FailNow or a skip
	ends     int    // how many times T ended a run or a cleanup's
	files    []wrote
	cleanups []func()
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
// directory, out/<test>/<lang>/, and its bytes.
type wrote struct {
	path string
	data []byte
}

// newT is the T of one run of a test on an input: tb is the Go test it
// embeds, stated the flaws the input states, and flaw finds a
// flaw the package registers, by name.
func newT(tb testing.TB, archive, test string, isConverter bool, stated []string, flaw func(string) (decl.Flaw, bool)) *T {
	t := &T{TB: tb, archive: archive, test: test, isConverter: isConverter, stated: stated, flaw: flaw, reads: map[string]bool{}}
	if !isConverter {
		t.ctx, t.cancel = context.WithCancel(tb.Context())
	}
	return t
}

// An ending is how T ended a test's run, through runtime.Goexit.
type ending int

const (
	notEnded ending = iota
	endedFatal
	endedSkip
)

// misuse is what T.Run and T.Parallel panic with, once the fault is
// recorded: runT recovers it, and the fault fails the case.
type misuse string

func (m misuse) Error() string { return string(m) }

// lock locks t for what writes, a call from the run's goroutine or one it
// started. Once the run has returned, its case's files and verdict are
// made, so what comes then panics, as testing.T's log does after its test.
func (t *T) lock(what string) {
	t.mu.Lock()
	if t.returned {
		t.mu.Unlock()
		msg := fmt.Sprintf("hypercase: %s came on the T of %s on %s after its run returned. Wait for the goroutines the run starts before it returns.", what, t.test, t.archive)
		if t.isConverter {
			msg += " A converter's cleanups run when its input's Go test ends, after the converter's verdict, so they call nothing of T's that writes."
		}
		panic(msg)
	}
}

// fault records a misuse of T, which fails the case whether or not a gap
// marks it: the case has no outcome, and an update writes nothing for
// it. Each fault is recorded once. The caller has locked t.mu.
func (t *T) fault(body, advice string) {
	if f := (tFault{body, advice}); !slices.Contains(t.faults, f) {
		t.faults = append(t.faults, f)
	}
}

// WriteFile writes a file of the case, at a slash path under the test's
// directory, out/<test>/ in the archive's packed file in the package's
// harness directory. The test's Outputs declare it, and an update writes
// it as the case's golden. A converter writes its files as a suite's test
// does, a rendering of its product among them: they are its own case's,
// and never part of its product, which is what its Run returns.
func (t *T) WriteFile(path string, data []byte) {
	t.lock("a call of WriteFile")
	defer t.mu.Unlock()
	t.files = append(t.files, wrote{path: path, data: bytes.Clone(data)})
}

// WriteError writes the error the code under test returned, as the case's
// error.txt: through the project's RenderError, with the ranges of its
// inputs file from the project's Positions, where error.txt's declaration
// states decl.FromPositions, and the codes of its outcome from the
// project's Codes. Writing an error doesn't fail the test. A test writes at
// most one error, and never a nil one. A converter's error is the one its
// Run returns, so a converter calls none.
func (t *T) WriteError(err error) {
	t.lock("a call of WriteError")
	defer t.mu.Unlock()
	switch {
	case t.isConverter:
		t.fault(fmt.Sprintf("The converter %s called WriteError, and a converter's error is the one its Run returns.", t.test), "Fix the converter.")
	case err == nil:
		t.fault("The test called WriteError with a nil error.", "Fix the test: write the error the code under test returned, when it returned one.")
	case t.wroteErr:
		t.fault("The test called WriteError twice, and a case has one error.txt.", "Fix the test: write the error the code under test returned, once.")
	default:
		t.err, t.wroteErr = err, true
	}
}

// Stdout returns the writer of the case's stdout.txt. A converter writes no
// stdout.txt.
func (t *T) Stdout() io.Writer {
	t.lock("a call of Stdout")
	defer t.mu.Unlock()
	if t.isConverter {
		t.fault(fmt.Sprintf("The converter %s called Stdout, and a converter writes no stdout.txt.", t.test), "Fix the converter: what it writes to Stderr is its stderr.txt.")
		return io.Discard
	}
	return tWriter{t, &t.stdout, "a write to Stdout"}
}

// Stderr returns the writer of the case's stderr.txt.
func (t *T) Stderr() io.Writer { return tWriter{t, &t.stderr, "a write to Stderr"} }

// A tWriter writes to one of T's buffers, under its lock.
type tWriter struct {
	t    *T
	buf  *bytes.Buffer
	what string
}

func (w tWriter) Write(p []byte) (int, error) {
	w.t.lock(w.what)
	defer w.t.mu.Unlock()
	return w.buf.Write(p)
}

// Archive returns the name of the case's archive.
func (t *T) Archive() string { return t.archive }

// Has reports whether the input states any of the flaws given, and records
// that the test read each: the case's outcome lists those of the flaws its
// test read that the input states. Each is a flaw the package registers,
// as it registers it. A package that uses a converter another package owns
// needn't register what the converter reads: the owner's run checks it.
// Registration can't see what a test reads, so a call of Has is checked as
// it runs: one that no input's run reaches is never checked.
func (t *T) Has(flaws ...decl.Flaw) bool {
	t.lock("a call of Has")
	defer t.mu.Unlock()
	if len(flaws) == 0 {
		t.fault("The test called Has with no flaw.", "Fix the test: give Has the flaws it reads.")
		return false
	}
	has := false
	for _, p := range flaws {
		switch q, ok := t.lookup(p); {
		case !ok:
			t.fault(fmt.Sprintf("The test called Has with the flaw %s, and the package registers no flaw of that name.", p.Name), "Register the flaw, or fix the test.")
			continue
		case q != p:
			t.fault(fmt.Sprintf("The test called Has with a flaw named %s, which the package registers with another description.", p.Name), fmt.Sprintf("Keep one declaration of %s, with one description: register it, and give it to Has.", p.Name))
			continue
		}
		t.reads[p.Name] = true
		has = has || slices.Contains(t.stated, p.Name)
	}
	return has
}

// Calls records one call a jenny made, as jenny.Jenny.GenerateWith reports
// it: a file converter's Run passes it to GenerateWith, as the observer of
// the pipeline that makes its product. A call of kind jenny.Check, a check
// of jenny's own that failed, fails the case whether or not a gap marks it.
// A test that observes one call itself wraps Calls:
//
//	func(c jenny.Call) { t.Calls(c); ... }
func (t *T) Calls(c jenny.Call) {
	t.lock("a call of Calls")
	defer t.mu.Unlock()
	t.calls = append(t.calls, c)
	if c.Kind == jenny.Check {
		t.fault(fmt.Sprintf("jenny's own check %s failed on the input:\n  %s", c.Name, strings.ReplaceAll(fmt.Sprint(c.Err), "\n", "\n  ")), "Fix the jenny pipeline.")
	}
}

// Error records a failure of the test, with the text fmt.Sprintln gives
// args, less its newline.
func (t *T) Error(args ...any) { t.fail(fmt.Sprintln(args...)) }

// Errorf records a failure of the test, with the text fmt.Sprintf gives.
func (t *T) Errorf(format string, args ...any) { t.fail(fmt.Sprintf(format, args...)) }

// Fail records a failure of the test, with no text.
func (t *T) Fail() {
	t.lock("a call of Fail")
	defer t.mu.Unlock()
	t.failed = true
}

// FailNow records a failure of the test, with no text, and ends its run.
func (t *T) FailNow() {
	t.lock("a call of FailNow")
	t.failed = true
	t.end(endedFatal)
}

// end records how T ends the run, or a cleanup, and ends it. The caller
// has locked t.mu, which end unlocks.
func (t *T) end(e ending) {
	if t.ended == notEnded {
		t.ended = e
	}
	t.ends++
	t.mu.Unlock()
	runtime.Goexit()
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

// Cleanup registers a function to call when the test's run ends, however
// it ends, last registered first, as testing.T's does. A suite's cleanup
// runs before the case's files and verdict are made, so it may fail the
// case. Its FailNow ends only that cleanup, and the rest run.
//
// A converter's cleanups run when its input's Go test ends, after every
// case of the input, since the cases past the converter read its product.
// They come after the converter's verdict, so they call nothing of T's that
// writes: such a call panics. A panic in one, that one or any other, fails
// the input's Go test, which reports it, and the rest run.
func (t *T) Cleanup(f func()) {
	t.lock("a call of Cleanup")
	defer t.mu.Unlock()
	if t.isConverter {
		t.TB.Cleanup(func() {
			defer func() {
				if v := recover(); v != nil {
					t.TB.Errorf("A cleanup of the converter %s on %s panicked: %v", t.test, t.archive, v)
					t.TB.Logf("stack of the panic:\n%s", debug.Stack())
				}
			}()
			f()
		})
		return
	}
	t.cleanups = append(t.cleanups, f)
}

// Context returns a context canceled just before the test's cleanups run,
// as testing.T's is. A converter's is its input's Go test's, which runs the
// converter's cleanups.
func (t *T) Context() context.Context {
	if t.isConverter {
		return t.TB.Context()
	}
	return t.ctx
}

// Failed reports whether the test failed on the input.
func (t *T) Failed() bool {
	t.mu.Lock()
	defer t.mu.Unlock()
	return t.failed
}

// Skip fails the case, and ends the test's run.
func (t *T) Skip(args ...any) { t.skip(fmt.Sprintln(args...)) }

// Skipf fails the case, and ends the test's run.
func (t *T) Skipf(format string, args ...any) { t.skip(fmt.Sprintf(format, args...)) }

// SkipNow fails the case, and ends the test's run.
func (t *T) SkipNow() { t.skip("") }

// Run panics, and fails the case: a case runs no subtests.
func (t *T) Run(name string, f func(t *T)) bool {
	t.misuse("Run", fmt.Sprintf("The test called T.Run(%q), and a case runs no subtests: hypercase expands inputs and tests itself.", name))
	return false
}

// Parallel panics, and fails the case: an input's cases run one after
// another, and a package runs its inputs at once with [ConcurrentInputs].
func (t *T) Parallel() {
	t.misuse("Parallel", "The test called T.Parallel, and hypercase decides which cases run at once: an input's cases run one after another, and a package runs its inputs at once with hypercase.ConcurrentInputs.")
}

// Testing runs f with a *testing.T of its own, for code that needs one,
// such as an existing harness's functions that take a *testing.T and call
// its Run, Fatal or Skip, and reports whether that test passed. It returns
// once f has returned and every subtest f started has ended, those that
// call t.Parallel included. The test runs in the child process
// [ChildProcess] runs, as testing/<case>/f below the Go test that called
// [Test], not below the case's own subtest, as that option says: in a
// package that doesn't register it, Testing panics and fails the case
// whether or not a gap marks it, as T.Run does. No test above f's runs in
// parallel, so Go's testing lets f's call Setenv and Chdir, and under
// [ConcurrentInputs] the change reaches the cases of the other inputs
// running at once (sdboyer/hypercase#302).
//
// Where f's test fails, the case fails, as through t.Error, with a
// failure that names the test and nothing else: f's messages, which name
// the lines of code that gave them, are in the child's output, not in the
// case's failure, which a gap's case commits. A panic of f's own is a
// failure of its test, which gives the panic's value and stack. Where f's
// test skips, and doesn't fail, the case fails as T.Skip fails it, and
// Testing ends the run. So, as with T.Skip, a test calls Testing only from
// the goroutine that runs it.
//
// A panic in a goroutine or a subtest f starts ends the child, as it ends
// any test binary, and so does os.Exit: the run fails, and says so.
func (t *T) Testing(f func(t *testing.T)) bool {
	t.lock("a call of Testing")
	root := childRoot()
	if root == nil {
		t.fault("The test called T.Testing, and the package runs its cases in the test binary's own process, where a failure of a *testing.T fails the run whatever the case's gaps say.",
			"Register hypercase.ChildProcess(), so the package's cases run in a child process, where T.Testing gives a *testing.T of its own.")
		t.mu.Unlock()
		panic(misuse("hypercase: The test called T.Testing, and the package doesn't register hypercase.ChildProcess()."))
	}
	t.mu.Unlock()
	name := strings.TrimPrefix(t.TB.Name(), root.Name()+"/"+childRunName+"/")
	if t.isConverter {
		// A converter's T embeds its input's Go test.
		name += "/" + t.test
	}
	var ft *testing.T
	root.Run(childTestingName+"/"+name, func(st *testing.T) {
		// f runs one level down, so that a t.Parallel of f's ends
		// before this subtest, and so before Testing, returns.
		st.Run("f", func(tt *testing.T) {
			ft = tt
			defer func() {
				if v := recover(); v != nil {
					tt.Errorf("f panicked: %v", v)
					tt.Logf("stack of the panic:\n%s", debug.Stack())
				}
			}()
			f(tt)
		})
	})
	switch {
	case ft == nil:
		// testing.T.Run returns without running f where the child's
		// flags say not to, as -failfast would after a failure. The
		// flags Test gives the child never do.
		t.fail("T.Testing's test, " + root.Name() + "/" + childTestingName + "/" + name + "/f, didn't run.")
		return false
	case ft.Failed():
		testingFailed()
		t.fail("The *testing.T that T.Testing gave, " + ft.Name() + ", failed. Its messages are in the child process's output.")
		return false
	case ft.Skipped():
		t.lock("a skip")
		t.fault("The *testing.T that T.Testing gave, "+ft.Name()+", skipped.", skipWhy(t.isConverter))
		t.end(endedSkip)
	}
	return true
}

// skipWhy says why a test's run can't skip its case, a converter's or a
// suite's.
func skipWhy(isConverter bool) string {
	if isConverter {
		return "A converter can't skip a case: a converter runs on every input of the type it consumes."
	}
	return "A test can't skip a case: a probe decides which inputs are for a suite."
}

// misuse records the fault of a call T has no meaning for, and panics.
func (t *T) misuse(method, body string) {
	t.lock("a call of " + method)
	t.fault(body, "Fix the test.")
	t.mu.Unlock()
	panic(misuse("hypercase: " + body))
}

// failRecords fails the case's Go test with the failures and the faults
// T recorded, and logs its stderr to it, which no case reports where a
// runtime.Goexit T didn't make ends the Go test. A Go test the embedded
// testing.TB skipped fails too, as testing.T's does once it fails.
func (t *T) failRecords() {
	t.mu.Lock()
	defer t.mu.Unlock()
	switch {
	case len(t.failures) > 0:
		t.TB.Errorf("%s failed:\n%s", t.test, strings.TrimSuffix(string(t.failure()), "\n"))
	case t.failed:
		t.TB.Errorf("%s failed, with no message.", t.test)
	}
	for _, f := range t.faults {
		t.TB.Errorf("%s misused T: %s\n%s", t.test, f.body, f.advice)
	}
	if t.stderr.Len() > 0 {
		t.TB.Logf("%s wrote to stderr:\n%s", t.test, strings.TrimSuffix(t.stderr.String(), "\n"))
	}
}

func (t *T) fail(msg string) {
	t.lock("a failure")
	defer t.mu.Unlock()
	t.failed = true
	t.failures = append(t.failures, strings.TrimSuffix(msg, "\n"))
}

func (t *T) skip(msg string) {
	why := skipWhy(t.isConverter)
	if msg = strings.TrimSuffix(msg, "\n"); msg != "" {
		msg = ": " + msg
	}
	t.lock("a skip")
	t.fault(fmt.Sprintf("The test skipped its case%s.", msg), why)
	t.end(endedSkip)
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

// lookup finds a flaw the package registers, by the name of p; p
// itself, for a converter another package owns.
func (t *T) lookup(p decl.Flaw) (decl.Flaw, bool) {
	if t.flaw == nil {
		return p, true
	}
	return t.flaw(p.Name)
}

// read returns the flaws the input states that the test read, sorted,
// which the case's outcome lists. Has reports absent each flaw the input
// doesn't state, so the outcome leaves out the test's reading one, and
// doesn't change when the test starts or stops reading it.
func (t *T) read() []string {
	var names []string
	for n := range t.reads {
		if slices.Contains(t.stated, n) {
			names = append(names, n)
		}
	}
	slices.Sort(names)
	return names
}
