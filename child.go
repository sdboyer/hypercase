package hypercase

import (
	"context"
	"errors"
	"flag"
	"os"
	"os/exec"
	"path/filepath"
	"regexp"
	"runtime"
	"slices"
	"strconv"
	"strings"
	"sync"
	"testing"
	"time"
)

// ChildProcess is the option that runs the package's cases in a child
// process of its test binary, where [T.Testing] can give code a
// *testing.T of its own: code that takes a *testing.T, such as an existing
// harness's functions, and calls its Run, Fatal or Skip. A failure of such
// a *testing.T can't be undone, so in the test binary's own process it
// would fail the run whatever the case's gaps say. In the child, it fails
// only the case.
//
// [Test] runs the test binary's file again, as os.Executable names it, with
// -run naming its own test, and the child runs every input as Test would,
// under its subtest hypercase, and each T.Testing call under a subtest of
// the test's, testing/<case>, where <case> names the case as its subtest
// does. So TestCorpus/hypercase/sheet/twice/evaluate is the case of
// sheet/twice through evaluate, and TestCorpus/testing/sheet/twice/evaluate/f
// the test its T.Testing gives f.
//
// Test gives the child its -run and -skip patterns, each alternative with
// the element hypercase in its subtests' place, so a pattern picks the same
// cases as in the binary's own process; the tests T.Testing gives run
// whichever cases a pattern picks. A name the child's output gives picks
// its case too: an alternative whose element past the test's name is the
// word hypercase also picks the cases that its elements past that word
// pick, and one whose element there is the word testing also picks the
// case of the test T.Testing gives that it names, or skips it in -skip. It
// gives the child its -v, -short, -fullpath and -parallel flags, and its
// GOMAXPROCS as -cpu. It gives it its time left as -timeout, less five
// seconds or half the time left, whichever is less, so that the child's
// time runs out first, and the child prints the tests it was running, as a
// test binary does; halfway through those last seconds, it stops the child
// (untested). It doesn't give -failfast, under which the failure of a test
// T.Testing gives, in a case a gap marks, would stop the cases after it. It
// gives -gocoverdir, so the child's coverage counters land beside the
// binary's (untested), and no profile's flag: a profile covers the
// binary's own process alone (untested). The child's environment is the
// binary's, so an update writes in the child, and go test's cache sees
// what the child reads, as the binary reads it once the child has run.
//
// Test writes the child's output to its own, and fails as the child's
// hypercase subtest does: where a case's T.Testing failed and a gap marks
// the case, the child's test fails, and Test doesn't. Where the child ends
// before its hypercase subtest does, as through os.Exit, a crash, or a
// panic in a goroutine or a subtest the code under test starts, or before
// it has written that subtest's verdict whole, Test fails and says so, and
// so it does where the child fails after its cases, as through a cleanup or
// TestMain (untested), while no test T.Testing gave failed. Where one did,
// the child's test fails, and its exit status, 1, is that of a failure
// after its cases too, so Test can't tell the two apart, and passes; a
// crash after the cases, whose status is another, fails it. As go test
// does, Test fails where a process the child started still holds the
// child's output five seconds after the child has exited.
//
// The child's output reaches go test -json as the output of Test's own
// test: it gives no event for the child's tests, a case's or one T.Testing
// gives (sdboyer/hypercase#303).
func ChildProcess() Option {
	return Option{apply: func(r *registrations) {
		if r.childProcess {
			refuse("Register was given hypercase.ChildProcess a second time. Register it once.")
		}
		r.childProcess = true
	}}
}

// childVerdictEnv names, in the child [ChildProcess] runs, the file where
// it writes its verdict: pass or fail, then how many of the tests T.Testing
// gave failed. The child unsets it as [Test] starts, so no process its
// cases start reads it.
const childVerdictEnv = "HYPERCASE_CHILD_VERDICT"

// The names of the child's subtests of its test: the run's, and those of
// the tests T.Testing gives.
const (
	childRunName     = "hypercase"
	childTestingName = "testing"
)

// child is the child's test, while its run goes on, and how many of the
// tests T.Testing gave have failed: a nil root in the test binary's own
// process.
var child struct {
	mu     sync.Mutex
	root   *testing.T
	failed int
}

func childRoot() *testing.T {
	child.mu.Lock()
	defer child.mu.Unlock()
	return child.root
}

// testingFailed counts a test T.Testing gave that failed.
func testingFailed() {
	child.mu.Lock()
	defer child.mu.Unlock()
	child.failed++
}

// runInChild runs the package's cases in the child: under t's subtest
// hypercase, while T.Testing gives its tests under t. It writes the
// verdict to the file verdict names, once the run's subtest has ended.
func runInChild(t *testing.T, verdict string) {
	t.Helper()
	child.mu.Lock()
	child.root, child.failed = t, 0
	child.mu.Unlock()
	defer func() {
		child.mu.Lock()
		child.root = nil
		child.mu.Unlock()
	}()
	ok := t.Run(childRunName, func(t *testing.T) { run(t) })
	v := "fail"
	if ok {
		v = "pass"
	}
	child.mu.Lock()
	v += " " + strconv.Itoa(child.failed)
	child.mu.Unlock()
	if err := os.WriteFile(verdict, []byte(v), 0o666); err != nil {
		t.Fatalf("hypercase: the child can't write its verdict: %v", err)
	}
}

// runChild runs the package's cases in a child of the test binary, writes
// the child's output to t's, and fails t as the child's verdict says.
func runChild(t *testing.T) {
	t.Helper()
	// The binary's own file, which a relative os.Args[0] names only from
	// the directory the binary started in.
	exe, err := os.Executable()
	if err != nil {
		t.Errorf("hypercase: the test binary can't find its own file, to run it again as the child process that runs the package's cases: %v", err)
		return
	}
	tmp := t.TempDir()
	verdict := filepath.Join(tmp, "verdict")
	args := childArgs(t)
	testlog := ""
	if flagValue("test.testlogfile") != "" {
		testlog = filepath.Join(tmp, "testlog")
		args = append(args, "-test.testlogfile="+testlog)
	}
	ctx := context.Background()
	if d, ok := t.Deadline(); ok {
		// The child's own -timeout ends it childMargin before the
		// binary's; this stops it halfway between, where that didn't.
		var cancel context.CancelFunc
		ctx, cancel = context.WithDeadline(ctx, d.Add(-childMargin(time.Until(d))/2))
		defer cancel()
	}
	cmd := exec.CommandContext(ctx, exe, args...)
	cmd.Env = append(os.Environ(), childVerdictEnv+"="+verdict)
	out := t.Output()
	cmd.Stdout, cmd.Stderr = out, out
	cmd.WaitDelay = childWait
	runErr := cmd.Run()
	if testlog != "" {
		replayTestLog(testlog)
	}
	data, readErr := os.ReadFile(verdict)
	v, n, ok := readVerdict(data)
	var exit *exec.ExitError
	switch {
	case readErr != nil || !ok:
		t.Errorf("The child process that runs the package's cases ended before its run did: %s. Its output is above. Code that exits, as os.Exit does, or crashes, or panics in a goroutine or a subtest it starts, ends the child.", childEnd(runErr))
	case v == "fail":
		t.Error("The package's cases ran in a child process, and failed. Its output is above.")
	case errors.Is(runErr, exec.ErrWaitDelay):
		t.Errorf("The package's cases passed in a child process, which exited, and a process it started still held its output %v later. Its output is above, up to then. Code that starts a process waits for it to end, or gives it output of its own.", childWait)
	case runErr != nil && (n == 0 || !errors.As(runErr, &exit) || exit.ExitCode() != 1):
		t.Errorf("The package's cases passed in a child process, which then failed: %s. Its output is above. A failure after the cases, as a cleanup's, fails the child, and so does a crash.", childEnd(runErr))
	case runErr != nil:
		t.Log("The package's cases passed in a child process. Its tests that failed are those T.Testing gave cases that gaps mark.")
	}
}

// childWait is how long Test waits, once the child has exited, for a
// process the child started to let go of the child's output, as go test
// waits at least that long for a test binary's.
const childWait = 5 * time.Second

// childMargin is how long before the test binary's deadline the child's
// own deadline falls, given the time left: childWait, or half the time
// left where that is shorter. Ending first, the child prints which of its
// tests were running, as a test binary does when its time runs out.
func childMargin(left time.Duration) time.Duration {
	return min(childWait, left/2)
}

// readVerdict reads the verdict the child wrote: pass or fail, and how
// many of the tests T.Testing gave failed. It is false for anything else,
// as the part of a verdict a crash during its write leaves.
func readVerdict(data []byte) (verdict string, failed int, ok bool) {
	v, n, found := strings.Cut(string(data), " ")
	failed, err := strconv.Atoi(n)
	return v, failed, found && (v == "pass" || v == "fail") && err == nil && failed >= 0
}

// childEnd says how the child ended, from what running it returned.
func childEnd(err error) string {
	var exit *exec.ExitError
	switch {
	case errors.As(err, &exit):
		return "it ended, " + exit.String()
	case err != nil:
		return "it couldn't run: " + err.Error()
	}
	return "it exited"
}

// replayTestLog reads, in this process, what the test log the child wrote
// records it read: each environment variable, file and directory. go test
// caches a run's result by what the test binary's own test log records,
// and the binary runs no case, so this process reads them again for its
// log to record. A path the log gives relative to the child's directory is
// read relative to that directory, which a chdir line changes.
func replayTestLog(path string) {
	data, err := os.ReadFile(path)
	if err != nil {
		return
	}
	dir, err := os.Getwd()
	if err != nil {
		return
	}
	for line := range strings.SplitSeq(string(data), "\n") {
		op, name, ok := strings.Cut(line, " ")
		if !ok {
			continue
		}
		if op != "getenv" && !filepath.IsAbs(name) {
			name = filepath.Join(dir, name)
		}
		switch op {
		case "getenv":
			_ = os.Getenv(name)
		case "stat":
			_, _ = os.Stat(name)
		case "open":
			if f, err := os.Open(name); err == nil {
				f.Close()
			}
		case "chdir":
			dir = name
		}
	}
}

// childArgs returns the flags of the child's test binary, from t and the
// flags of this one.
func childArgs(t *testing.T) []string {
	args := []string{"-test.run=" + childRunPattern(t.Name(), flagValue("test.run")), "-test.count=1", "-test.cpu=" + strconv.Itoa(runtime.GOMAXPROCS(0))}
	if skip, ok := childSkipPattern(t.Name(), flagValue("test.skip")); ok {
		args = append(args, "-test.skip="+skip)
	}
	if testing.Verbose() {
		args = append(args, "-test.v")
	}
	if testing.Short() {
		args = append(args, "-test.short")
	}
	for _, name := range []string{"test.fullpath", "test.parallel", "test.gocoverdir"} {
		if v := flagValue(name); v != "" {
			args = append(args, "-"+name+"="+v)
		}
	}
	if d, ok := t.Deadline(); ok {
		if left := time.Until(d); left > 0 {
			args = append(args, "-test.timeout="+(left-childMargin(left)).String())
		}
	}
	return args
}

// childRunPattern is the child's -run pattern, alternatives for each of
// run's that picks the test, then one for the tests T.Testing gives. Each
// starts with the test's name, each element anchored. Those of run's go
// on with the element hypercase, then the elements past the test's name
// that pick its subtests, its cases, as childRests gives them. The last goes
// on with the element testing, and so picks every test T.Testing gives,
// which only the cases that run give.
func childRunPattern(name, run string) string {
	names := strings.Split(name, "/")
	var alts []string
	if run == "" {
		alts = append(alts, childAlternative(names, childRunName, nil))
	}
	for _, alt := range splitPattern(run) {
		if run != "" && picks(alt, names) {
			for _, rest := range childRests(alt[min(len(alt), len(names)):]) {
				alts = append(alts, childAlternative(names, childRunName, rest))
			}
		}
	}
	return strings.Join(append(alts, childAlternative(names, childTestingName, nil)), "|")
}

// childRests returns the elements of an alternative past the test's name
// that pick its cases in the child, as the elements below the child's
// subtest hypercase: rest itself, as in the binary's own process. Where
// rest starts with the word hypercase, as a name the child's output gives
// does, rest past it too. Where rest starts with the word testing, as the
// name of a test T.Testing gives does, rest past it, which names the case,
// and that less its last element where that is the word f, the subtest
// that runs f.
func childRests(rest []string) [][]string {
	rests := [][]string{rest}
	if len(rest) == 0 {
		return rests
	}
	switch rest[0] {
	case childRunName:
		rests = append(rests, rest[1:])
	case childTestingName:
		rests = append(rests, rest[1:])
		if n := len(rest); n > 1 && rest[n-1] == "f" {
			rests = append(rests, rest[1:n-1])
		}
	}
	return rests
}

// childSkipPattern is the child's -skip pattern, alternatives for each of
// skip's that skips subtests of the test: the test's name, each element
// anchored, then the element hypercase, then the alternative's elements
// past the test's name, as childRests gives them. So skipping a test
// T.Testing gives skips its case. The alternatives with fewer elements come
// first: testing skips a subtest only where the first alternative that
// matches its name has no more elements than the name, so a longer one
// first would keep a shorter one from skipping it. It is false where skip
// has no such alternative.
func childSkipPattern(name, skip string) (string, bool) {
	if skip == "" {
		return "", false
	}
	names := strings.Split(name, "/")
	var rests [][]string
	for _, alt := range splitPattern(skip) {
		if len(alt) > len(names) && picks(alt, names) {
			rests = append(rests, childRests(alt[len(names):])...)
		}
	}
	slices.SortStableFunc(rests, func(a, b []string) int { return len(a) - len(b) })
	var alts []string
	for _, rest := range rests {
		alts = append(alts, childAlternative(names, childRunName, rest))
	}
	return strings.Join(alts, "|"), len(alts) > 0
}

// childAlternative is one alternative of a child's pattern: the test's
// name, each element anchored, then the subtest's element, then rest.
func childAlternative(names []string, subtest string, rest []string) string {
	var elems []string
	for _, n := range names {
		elems = append(elems, "^"+regexp.QuoteMeta(n)+"$")
	}
	elems = append(elems, "^"+subtest+"$")
	return strings.Join(append(elems, rest...), "/")
}

// picks reports whether the elements of a pattern's alternative match the
// test's name, each its element, as far as both go.
func picks(alt, names []string) bool {
	for i := range min(len(alt), len(names)) {
		if ok, err := regexp.MatchString(alt[i], names[i]); err != nil || !ok {
			return false
		}
	}
	return true
}

// splitPattern splits a -run or -skip pattern as testing does: into its
// alternatives, at each | outside brackets and parentheses, and each
// alternative into its elements, at each slash there, past an escaping
// backslash.
func splitPattern(s string) [][]string {
	var alts [][]string
	var elems []string
	brackets, parens, start := 0, 0, 0
	for i := 0; i < len(s); i++ {
		switch s[i] {
		case '[':
			brackets++
		case ']':
			if brackets > 0 {
				brackets--
			}
		case '(':
			if brackets == 0 {
				parens++
			}
		case ')':
			if brackets == 0 {
				parens--
			}
		case '\\':
			i++
		case '/', '|':
			if brackets == 0 && parens == 0 {
				elems = append(elems, s[start:i])
				start = i + 1
				if s[i] == '|' {
					alts = append(alts, elems)
					elems = nil
				}
			}
		}
	}
	return append(alts, append(elems, s[start:]))
}

// flagValue is the value of the test binary's flag of that name, or ""
// where it has none.
func flagValue(name string) string {
	if f := flag.Lookup(name); f != nil {
		return f.Value.String()
	}
	return ""
}
