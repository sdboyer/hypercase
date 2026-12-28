package hypercase_test

import (
	"testing"
)

// TestTesting: in a package that registers ChildProcess, its cases run in
// a child process of the test binary, and T.Testing gives code a
// *testing.T of its own there. That test's failure fails the case, which a
// gap may mark, and so not the run; its skip fails the case as T.Skip does;
// f's panic fails its test; and code that exits ends the child, which the
// run reports. Testing returns once f's test has ended, its parallel
// subtests included, and an update writes from the child. Without the
// option, Testing is a misuse, and the option is registered once.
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
	s.hasSections("testdata/script/fails.txtar", map[string]string{"out/real/go/failure": failure + "\n"})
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
	s.done()
}
