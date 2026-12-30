package hypercase_test

import (
	"bytes"
	"fmt"
	"maps"
	"os"
	"path/filepath"
	"regexp"
	"slices"
	"strings"
	"testing"

	"github.com/sdboyer/hypercase/internal/diff"
)

// TestTesting: in a package that registers ChildProcess, its cases run in
// a child process of the test binary, and T.Testing gives code a
// *testing.T of its own there. That test's failure fails the case, which a
// gap may mark, and so not the run; its skip fails the case as T.Skip does;
// f's panic fails its test; and code that exits ends the child, which the
// run reports. Testing returns once f's test has ended, its parallel
// subtests included, and an update writes from the child. The child runs
// the cases the test binary's -run and -skip pick, under its -short, -cpu
// -timeout, -parallel and -fullpath, and not its -failfast; the cases' code doesn't see the
// variable that names the child's verdict file; a failure after the
// cases fails the parent, where no test T.Testing gave failed; a verdict
// the child left torn fails the parent as no verdict does; and the
// parent's test log holds what the child read. Without the option,
// Testing is a misuse, and the option is registered once.
func TestTesting(t *testing.T) {
	t.Parallel()
	s := newSandbox(t, "testing")

	// The option is registered once.
	r := s.normal("testing-twice")
	s.fails(r, "panic: hypercase: Register was given hypercase.ChildProcess a second time. Register it once.")
	s.lacks(r, "--- ")

	// The update runs in the child, and writes each case's files: f's
	// test passed, and Testing returned once its parallel subtests had
	// ended.
	s.passes(s.update("testing"))
	s.hasSections("testdata/script/passes.txtar", map[string]string{"out/real/go/values.txt": "passed: true\nsubtests ended: 0\n"})
	s.hasSections("testdata/script/parallel.txtar", map[string]string{"out/real/go/values.txt": "passed: true\nsubtests ended: 1\n"})
	s.passes(s.normal("testing"))

	// A -run pattern picks the same cases in the child as it would in the
	// binary's own process.
	r = s.normal("testing", "-test.run=^TestCorpus$/script/passes")
	s.passes(r)
	s.contains(r, "--- PASS: TestCorpus/hypercase/script/passes/real", "--- PASS: TestCorpus/testing/script/passes/real/f")
	s.lacks(r, "TestCorpus/hypercase/script/parallel")

	// Without ChildProcess, Testing is a misuse, which fails the case.
	s.fails(s.normal("testing-in-process"), "The test called T.Testing, and the package runs its cases in the test binary's own process, where a failure of a *testing.T fails the run whatever the case's gaps say.\nRegister hypercase.ChildProcess(), so the package's cases run in a child process, where T.Testing gives a *testing.T of its own.")

	// Where f's test fails, the case fails, and so does the run.
	failure := "The *testing.T that T.Testing gave, TestCorpus/testing/script/fails/real/f, failed. Its messages are in the child process's output."
	s.write("testdata/script/fails.txtar", []byte("f's test fails.\n-- in/real/fail --\nthe code under test did wrong\n"), "an input whose f fails")
	r = s.normal("testing")
	s.fails(r, "the code under test did wrong", failure, "The package's cases ran in a child process, and failed. Its output is above.")

	// A gap marks the case: its update commits the failure, and the run
	// passes, though the child's test fails.
	s.edit("testdata/script/fails.txtar", "a gap marks the case", set("gaps", "real/go f passes. Waits on sheets#1.\n"))
	s.passes(s.update("testing"))
	s.hasSections("testdata/script/fails.txtar", map[string]string{"out/real/go/failure": failure + "\n", "out/real/go/values.txt": "passed: false\nsubtests ended: 0\n"})
	r = s.normal("testing")
	s.passes(r)
	s.contains(r, "The package's cases passed in a child process. Its tests that failed are those T.Testing gave cases that gaps mark.")

	// f's panic fails its test, with the panic's value.
	s.write("testdata/script/panics.txtar", []byte("f panics.\n-- in/real/panic --\nthe code under test panicked\n"), "an input whose f panics")
	s.fails(s.normal("testing"), "f panicked: the code under test panicked",
		"The *testing.T that T.Testing gave, TestCorpus/testing/script/panics/real/f, failed.")
	s.remove("testdata/script/panics.txtar", "drop the input whose f panics")

	// Where f's test skips, the case fails as T.Skip fails it, gap or no
	// gap.
	s.write("testdata/script/skips.txtar", []byte("f's test skips.\n-- in/real/skip --\nnot for this input\n-- gaps --\nreal/go f passes. Waits on sheets#1.\n"), "an input whose f skips, which a gap marks")
	s.fails(s.normal("testing"), "The *testing.T that T.Testing gave, TestCorpus/testing/script/skips/real/f, skipped.\nA test can't skip a case: a probe decides which inputs are for a suite.")
	s.remove("testdata/script/skips.txtar", "drop the input whose f skips")

	// Code that exits ends the child, before its run ends.
	s.write("testdata/script/exits.txtar", []byte("f exits.\n-- in/real/exit --\n3\n"), "an input whose f exits")
	s.fails(s.normal("testing"), "The child process that runs the package's cases ended before its run did: it ended, exit status 3.")
	s.remove("testdata/script/exits.txtar", "drop the input whose f exits")

	// A panic in a subtest f starts crashes the child, as it would crash
	// the test binary. The run isn't recorded: the crash prints the stacks
	// of the child's goroutines.
	s.write("testdata/script/subtest-panics.txtar", []byte("A subtest f starts panics.\n-- in/real/subtest-panic --\nthe code under test panicked\n"), "an input where a subtest f starts panics")
	s.fails(s.exec(".", "testing", nil), "panic: the code under test panicked", "The child process that runs the package's cases ended before its run did: it ended, exit status 2.")
	s.remove("testdata/script/subtest-panics.txtar", "drop the input where a subtest f starts panics")

	// Each alternative of a -run pattern picks its cases in the child.
	r = s.normal("testing", "-test.run=^TestCorpus$/script/passes|^TestCorpus$/script/parallel")
	s.passes(r)
	s.contains(r, "--- PASS: TestCorpus/hypercase/script/passes/real", "--- PASS: TestCorpus/hypercase/script/parallel/real")
	s.lacks(r, "TestCorpus/hypercase/script/fails")

	// A -skip pattern leaves out the same cases in the child as it would
	// in the binary's own process.
	r = s.normal("testing", "-test.skip=^TestCorpus$/script/parallel")
	s.passes(r)
	s.contains(r, "--- PASS: TestCorpus/hypercase/script/passes/real")
	s.lacks(r, "TestCorpus/hypercase/script/parallel")

	// A -run pattern that picks a suite past a converter leaves in the
	// test T.Testing gives the converter, which names no suite.
	r = s.normal("testing", "-test.run=^TestCorpus$/script/passes/after")
	s.passes(r)
	s.contains(r, "--- PASS: TestCorpus/hypercase/script/passes/after", "--- PASS: TestCorpus/testing/script/passes/tested/f")

	// The child doesn't run under -failfast: a test T.Testing gave that
	// failed, which a gap marks, doesn't keep the later cases from
	// running.
	r = s.normal("testing", "-test.failfast")
	s.passes(r)
	s.contains(r, "--- PASS: TestCorpus/hypercase/script/passes/real")

	// The cases' code doesn't see the variable that names the child's
	// verdict file, so a test binary it starts isn't a child.
	s.write("testdata/script/env.txtar", []byte("f writes whether the child's verdict variable is set.\n-- in/real/env --\n1\n"), "an input whose f writes whether the variable is set")
	s.passes(s.update("testing", "-test.run=^TestCorpus$/script/env"))
	s.hasSections("testdata/script/env.txtar", map[string]string{"out/real/go/env.txt": verdictEnv + " set: false\n"})
	s.remove("testdata/script/env.txtar", "drop the input that writes whether the variable is set")
	s.remove(harnessDir(".")+"script/env.hypercase", "drop the files of its cases")

	// The child runs under the test binary's -short, its -cpu, as
	// GOMAXPROCS, its -timeout, its -parallel and its -fullpath. The run
	// under -fullpath isn't recorded: its messages name the lines that
	// gave them by their full paths.
	s.write("testdata/script/flags.txtar", []byte("f writes the flags its test runs under.\n-- in/real/flags --\n1\n"), "an input whose f writes its flags")
	flags := []string{"-test.run=^TestCorpus$/script/flags", "-test.short", "-test.cpu=3", "-test.timeout=1h", "-test.parallel=2"}
	s.passes(s.update("testing", flags...))
	s.hasSections("testdata/script/flags.txtar", map[string]string{"out/real/go/flags.txt": "short: true\nprocs: 3\ndeadline: true\nparallel: 2\nfullpath: false\n"})
	s.passes(s.exec(".", "testing", []string{fixtureUpdate + "=1"}, append(flags, "-test.fullpath")...))
	s.hasSections("testdata/script/flags.txtar", map[string]string{"out/real/go/flags.txt": "short: true\nprocs: 3\ndeadline: true\nparallel: 2\nfullpath: true\n"})
	s.remove("testdata/script/flags.txtar", "drop the input that writes its flags")
	s.remove(harnessDir(".")+"script/flags.hypercase", "drop the files of its cases")

	// A failure in the child after its cases fails the parent, where no
	// test T.Testing gave failed.
	s.fails(s.normal("testing-after", "-test.run=^TestCorpus$/script/passes"), "a check after the cases failed",
		"The package's cases passed in a child process, which then failed: it ended, exit status 1. Its output is above. A failure after the cases, as a cleanup's or TestMain's, fails the child.")
	// Where one did, which a gap marks, the parent can't tell a failure
	// after the cases from that test's, and passes.
	r = s.normal("testing-after")
	s.passes(r)
	s.contains(r, "a check after the cases failed", "The package's cases passed in a child process. Its tests that failed are those T.Testing gave cases that gaps mark.")

	// A verdict the child left torn, as a crash while it wrote the verdict
	// would leave it, is no verdict.
	s.fails(s.normal("testing-torn", "-test.run=^TestCorpus$/script/passes"), "The child process that runs the package's cases ended before its run did: it ended, exit status 2.")

	// The parent's test log, which go test caches its result by, holds
	// what the child read: the update variable, and the corpus's files.
	// The run isn't recorded: the log's path is outside the sandbox.
	testlog := filepath.Join(t.TempDir(), "testlog")
	s.passes(s.exec(".", "testing", nil, "-test.testlogfile="+testlog))
	data, err := os.ReadFile(testlog)
	if err != nil {
		t.Fatal(err)
	}
	log := string(data)
	for _, want := range []string{"\ngetenv " + fixtureUpdate + "\n", "passes.txtar\n"} {
		if !strings.Contains(log, want) {
			t.Errorf("the parent's test log doesn't hold %q, which the child read:\n%s", want, log)
		}
	}
	s.done()
}

// framing matches a line of go test -v that says when a test runs, the
// child's that a run relays as well as its own.
var framing = regexp.MustCompile(`^\s*=== (RUN|PAUSE|CONT|NAME) `)

// unordered is a run's output less the lines that say when a test runs,
// framing's, and with its other lines sorted: what a run whose tests run at
// once gives, whatever order they run in.
func unordered(out string) string {
	var lines []string
	for _, l := range strings.SplitAfter(out, "\n") {
		if !framing.MatchString(l) {
			lines = append(lines, l)
		}
	}
	slices.Sort(lines)
	return strings.Join(lines, "")
}

// TestTestingConcurrentInputs: in a package that registers ChildProcess
// and ConcurrentInputs, the child runs a corpus's archives at once, and the
// tests T.Testing gives their cases run at once too: the f's of a and b
// each wait at a meeting until both have come. Under -parallel 1, and above
// it, each such test runs, and its result reaches its case: a failure fails
// the case, which a gap marks, and Testing returns once an f that calls
// t.Parallel has ended. The run ends, and gives the tests the results and
// the messages, and its update writes the files, that the package that
// runs its inputs one at a time gives and writes, but for the order of the
// child's lines and those that say when its tests ran.
func TestTestingConcurrentInputs(t *testing.T) {
	t.Parallel()
	update := []string{fixtureUpdate + "=1"}

	// The f's of a and b meet, so the update passes only where the tests
	// T.Testing gives a's and b's cases run at once.
	s := newSandbox(t, "testing")
	meets := "f waits at a meeting until the f of %s has come.\n-- in/real/meet --\nab 2\n"
	s.write("testdata/script/a.txtar", fmt.Appendf(nil, meets, "b"), "an input whose f meets b's")
	s.write("testdata/script/b.txtar", fmt.Appendf(nil, meets, "a"), "an input whose f meets a's")
	r := s.exec(".", "testing-concurrent", update, "-test.parallel=2")
	s.passes(r)
	s.contains(r, "--- PASS: TestCorpus/testing/script/a/real/f", "--- PASS: TestCorpus/testing/script/b/real/f")
	s.note("FIXTURE_UPDATE_GOLDEN=1 go test -parallel=2, with testing-concurrent, passes: the f's of a and b met. Its output isn't recorded: the child's lines come in the order its tests ran.")
	s.catInput("testdata/script/a.txtar")
	s.catInput("testdata/script/b.txtar")

	// The run at once, under -parallel 1 and above it, and the run one at
	// a time, of the fixture's inputs, one whose f fails, which a gap
	// marks, and then one whose f fails, which none does.
	gapped := "f's test fails, which a gap marks.\n-- in/real/fail --\nthe code under test did wrong\n-- gaps --\nreal/go f passes. Waits on sheets#1.\n"
	broken := "f's test fails.\n-- in/real/fail --\nthe code under test did wrong\n"
	failure := "The *testing.T that T.Testing gave, TestCorpus/testing/script/gapped/real/f, failed. Its messages are in the child process's output."
	for _, parallel := range []string{"1", "4"} {
		on, off := newSandbox(t, "testing"), newSandbox(t, "testing")
		flag := "-test.parallel=" + parallel
		same := func(r, one result) {
			t.Helper()
			if got, want := unordered(r.out), unordered(one.out); got != want || r.code != one.code {
				t.Errorf("under %s, the run one at a time differs, up to the order of its lines (-at once +one at a time):\n%s", flag, diff.Lines([]byte(got), []byte(want)))
			}
		}
		for _, sb := range []*sandbox{on, off} {
			sb.write("testdata/script/gapped.txtar", []byte(gapped), "an input whose f fails, which a gap marks")
		}
		r := on.exec(".", "testing-concurrent", update, flag)
		on.passes(r)
		same(r, off.exec(".", "testing", update, flag))
		on.hasSections("testdata/script/gapped.txtar", map[string]string{"out/real/go/failure": failure + "\n", "out/real/go/values.txt": "passed: false\nsubtests ended: 0\n"})
		on.hasSections("testdata/script/parallel.txtar", map[string]string{"out/real/go/values.txt": "passed: true\nsubtests ended: 1\n"})
		onFiles, offFiles := on.snapshot(), off.snapshot()
		for _, p := range slices.Sorted(maps.Keys(onFiles)) {
			if !bytes.Equal(onFiles[p], offFiles[p]) {
				t.Errorf("under %s, %s differs from what the update one at a time wrote (-at once +one at a time):\n%s", flag, p, diff.Lines(onFiles[p], offFiles[p]))
			}
		}
		for _, p := range slices.Sorted(maps.Keys(offFiles)) {
			if _, ok := onFiles[p]; !ok {
				t.Errorf("under %s, the update one at a time wrote %s, and the update at once didn't", flag, p)
			}
		}
		r = on.exec(".", "testing-concurrent", nil, flag)
		on.passes(r)
		on.contains(r, "The package's cases passed in a child process. Its tests that failed are those T.Testing gave cases that gaps mark.")
		same(r, off.exec(".", "testing", nil, flag))
		for _, sb := range []*sandbox{on, off} {
			sb.write("testdata/script/broken.txtar", []byte(broken), "an input whose f fails, which no gap marks")
		}
		r = on.exec(".", "testing-concurrent", nil, flag)
		on.fails(r, "The *testing.T that T.Testing gave, TestCorpus/testing/script/broken/real/f, failed.", "The package's cases ran in a child process, and failed. Its output is above.")
		same(r, off.exec(".", "testing", nil, flag))
		s.note("Under -parallel=%s, testing-concurrent, and testing, which runs the inputs one at a time, give each run the same results and messages, up to their order, and each update writes the same files: with an input whose f fails, which a gap marks, then one whose f fails, which none does.", parallel)
	}
	s.done()
}
