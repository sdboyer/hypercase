package hypercase

import (
	"errors"
	"flag"
	"os"
	"os/exec"
	"regexp"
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
// [Test] runs the test binary again, with -run naming its own test, and the
// child runs every input as Test would, under its subtest hypercase, and
// each T.Testing call under a subtest of the test's, testing/<case>, where
// <case> names the case as its subtest does. So TestCorpus/hypercase/sheet/twice/evaluate
// is the case of sheet/twice through evaluate, and
// TestCorpus/testing/sheet/twice/evaluate/f the test its T.Testing gives f.
// Test gives the child its -run and -skip patterns, with the element
// hypercase|testing in its subtests' place, so a pattern picks the same
// cases as in the binary's own process, and its -v, -short, -failfast,
// -fullpath and -parallel flags, and its time left as -timeout. The child's
// environment is the binary's, so an update writes in the child.
//
// Test writes the child's output to its own, and fails as the child's
// hypercase subtest does: where a case's T.Testing failed and a gap marks
// the case, the child's test fails, and Test doesn't. Where the child ends
// before its hypercase subtest does, as through os.Exit, a crash, or a
// panic in a goroutine or a subtest the code under test starts, Test fails
// and says so.
func ChildProcess() Option {
	return Option{apply: func(r *registrations) {
		if r.childProcess {
			refuse("Register was given hypercase.ChildProcess a second time. Register it once.")
		}
		r.childProcess = true
	}}
}

// childVerdictEnv names, in the child [ChildProcess] runs, the file where
// it writes its verdict: pass, or fail.
const childVerdictEnv = "HYPERCASE_CHILD_VERDICT"

// The names of the child's subtests of its test: the run's, and those of
// the tests T.Testing gives.
const (
	childRunName     = "hypercase"
	childTestingName = "testing"
)

// child is the child's test, while its run goes on: nil in the test
// binary's own process.
var child struct {
	mu   sync.Mutex
	root *testing.T
}

func childRoot() *testing.T {
	child.mu.Lock()
	defer child.mu.Unlock()
	return child.root
}

// runInChild runs the package's cases in the child: under t's subtest
// hypercase, while T.Testing gives its tests under t. It writes the
// verdict to the file verdict names, once the run's subtest has ended.
func runInChild(t *testing.T, verdict string) {
	t.Helper()
	child.mu.Lock()
	child.root = t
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
	if err := os.WriteFile(verdict, []byte(v), 0o666); err != nil {
		t.Fatalf("hypercase: the child can't write its verdict: %v", err)
	}
}

// runChild runs the package's cases in a child of the test binary, writes
// the child's output to t's, and fails t as the child's verdict says.
func runChild(t *testing.T) {
	t.Helper()
	verdict := t.TempDir() + string(os.PathSeparator) + "verdict"
	args, ok := childArgs(t)
	if !ok {
		t.Fatal("The test has no time left to run the child process that runs the package's cases. Give the test binary a longer -timeout.")
	}
	cmd := exec.Command(os.Args[0], args...)
	cmd.Env = append(os.Environ(), childVerdictEnv+"="+verdict)
	out := t.Output()
	cmd.Stdout, cmd.Stderr = out, out
	runErr := cmd.Run()
	data, readErr := os.ReadFile(verdict)
	switch {
	case readErr != nil:
		why := "it exited"
		var exit *exec.ExitError
		if errors.As(runErr, &exit) {
			why = "it ended, " + exit.String()
		} else if runErr != nil {
			why = "it couldn't run: " + runErr.Error()
		}
		t.Errorf("The child process that runs the package's cases ended before its run did: %s. Its output is above. Code that exits, as os.Exit does, or crashes, or panics in a goroutine or a subtest it starts, ends the child.", why)
	case string(data) == "fail":
		t.Error("The package's cases ran in a child process, and failed. Its output is above.")
	case runErr != nil:
		t.Log("The package's cases passed in a child process. Its tests that failed are those T.Testing gave cases that gaps mark.")
	}
}

// childArgs returns the flags of the child's test binary, from t and the
// flags of this one, or false where t has no time left to run it.
func childArgs(t *testing.T) ([]string, bool) {
	depth := len(strings.Split(t.Name(), "/"))
	args := []string{"-test.run=" + childPattern(t.Name(), flagValue("test.run")), "-test.count=1"}
	if skip := flagValue("test.skip"); skip != "" {
		if elems := splitPattern(skip); len(elems) > depth {
			args = append(args, "-test.skip="+strings.Join(insertChildElement(elems, depth), "/"))
		} else {
			args = append(args, "-test.skip="+skip)
		}
	}
	if testing.Verbose() {
		args = append(args, "-test.v")
	}
	if testing.Short() {
		args = append(args, "-test.short")
	}
	for _, name := range []string{"test.failfast", "test.fullpath", "test.parallel"} {
		if v := flagValue(name); v != "" {
			args = append(args, "-"+name+"="+v)
		}
	}
	if d, ok := t.Deadline(); ok {
		left := time.Until(d)
		left -= min(left/10, time.Minute)
		if left <= 0 {
			return nil, false
		}
		args = append(args, "-test.timeout="+left.String())
	}
	return args, true
}

// childPattern is the child's -run pattern: the test's name, each element
// anchored, then the element hypercase|testing, then the elements of the
// pattern run gives past the test's name, which pick its subtests.
func childPattern(name, run string) string {
	var elems []string
	for _, e := range strings.Split(name, "/") {
		elems = append(elems, "^"+regexp.QuoteMeta(e)+"$")
	}
	depth := len(elems)
	if r := splitPattern(run); run != "" && len(r) > depth {
		elems = append(elems, r[depth:]...)
	}
	return strings.Join(insertChildElement(elems, depth), "/")
}

// insertChildElement puts the element that matches the child's subtests,
// hypercase and testing, at depth in elems.
func insertChildElement(elems []string, depth int) []string {
	out := append([]string(nil), elems[:depth]...)
	out = append(out, "^(?:"+childRunName+"|"+childTestingName+")$")
	return append(out, elems[depth:]...)
}

// splitPattern splits a -run or -skip pattern into its elements, as testing
// does: at each slash outside brackets and parentheses, past an escaping
// backslash.
func splitPattern(s string) []string {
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
		case '/':
			if brackets == 0 && parens == 0 {
				elems = append(elems, s[start:i])
				start = i + 1
			}
		}
	}
	return append(elems, s[start:])
}

// flagValue is the value of the test binary's flag of that name, or ""
// where it has none.
func flagValue(name string) string {
	if f := flag.Lookup(name); f != nil {
		return f.Value.String()
	}
	return ""
}
