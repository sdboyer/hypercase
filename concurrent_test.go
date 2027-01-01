package hypercase_test

import (
	"bytes"
	"maps"
	"slices"
	"strings"
	"testing"

	"github.com/sdboyer/hypercase/internal/diff"
)

// messagesOf returns the messages a test gave, in an output byTest gives:
// the lines under its line === NAME  <test>, up to the next test's or the
// tree of results.
func messagesOf(out, test string) string {
	var b strings.Builder
	in := false
	for _, line := range strings.SplitAfter(out, "\n") {
		switch {
		case strings.HasPrefix(line, "=== NAME  "):
			in = strings.TrimSuffix(strings.TrimPrefix(line, "=== NAME  "), "\n") == test
		case strings.HasPrefix(strings.TrimLeft(line, " "), "--- "):
			in = false
		case in:
			b.WriteString(line)
		}
	}
	return b.String()
}

// TestConcurrentInputsMeet: a package that registers ConcurrentInputs runs
// a corpus's inputs at once. The hypercases of a and b each wait at a meeting
// until both have come, which they can only where their inputs run at once.
// Then a's hypercase fails, and each hypercase writes its values and its stderr: each
// hypercase's messages are its own, and the update writes b's hypercase, to b's
// directory in the harness directory alone, and nothing of a's, whose hypercase
// fails.
func TestConcurrentInputsMeet(t *testing.T) {
	t.Parallel()
	s := newSandbox(t, "concurrent-meet")
	a, b := s.read("testdata/script/a.txtar"), s.read("testdata/script/b.txtar")
	r := s.runByTest("concurrent-meet", false, "-test.parallel=2")
	s.fails(r, "a fails on purpose")
	own := func(r result) {
		t.Helper()
		if got := messagesOf(r.out, "TestCorpus/script/a/echo"); !strings.Contains(got, "a fails on purpose") {
			t.Errorf("a's hypercase doesn't say it fails:\n%s", got)
		}
		if got := messagesOf(r.out, "TestCorpus/script/b/echo"); strings.Contains(got, "a fails on purpose") || strings.Contains(got, "written by a") {
			t.Errorf("b's hypercase says what a's hypercase did:\n%s", got)
		}
	}
	own(r)
	r = s.runByTest("concurrent-meet", true, "-test.parallel=2")
	s.fails(r, "a fails on purpose")
	own(r)
	s.same("testdata/script/a.txtar", a)
	s.same("testdata/script/b.txtar", b)
	s.catInput("testdata/script/b.txtar")
	s.bytesAre(harnessDir(".")+"script/b.hypercase/out/echo/stderr.txt", "written by b\n")
	for _, p := range s.filesUnder(harnessDir(".") + "script/b.hypercase") {
		if bytes.Contains(s.read(p), []byte("written by a")) {
			t.Errorf("the update wrote what a's hypercase did to b's file %s", p)
		}
	}
	s.noneMatch("/script/a.hypercase/", "the update writes nothing of a's hypercase, which fails")
	r = s.runByTest("concurrent-meet", false, "-test.parallel=2")
	s.fails(r, "a fails on purpose")
	own(r)
	s.done()
}

// TestConcurrentInputsAsOneAtATime: a package that runs its inputs at once
// gives each hypercase the messages, and writes the files, that the package
// that runs them one at a time does, byte for byte, in normal runs and
// updates, and gives its run's own messages in the same order: the
// root-package check's before the hypercases, an update's note, and the corpus
// check's after them. The corpus's archives fail, write and are marked by
// gaps in each way the run tells apart, with hand-written variants and
// perturbations' variants, which run in order after their base.
func TestConcurrentInputsAsOneAtATime(t *testing.T) {
	t.Parallel()
	on, off := newSandbox(t, "concurrent"), newSandbox(t, "concurrent")
	update := []string{fixtureUpdate + "=1"}
	same := func(r, one result) {
		t.Helper()
		if r.out != one.out || r.code != one.code {
			t.Errorf("the run one at a time differs, by test (-at once +one at a time):\n%s", diff.Lines([]byte(r.out), []byte(one.out)))
		}
	}
	r := on.runByTest("concurrent", false)
	on.fails(r, "echo fails on purpose", "testdata/hypercase/go/_top/script/calm.hypercase/out/gone/ is left by an update, and no update of the package writes it any longer: the package owns no test gone over testdata/script/.", "out/echo/values.txt has no golden.")
	same(r, off.execByTest("one-at-a-time", nil))
	r = on.runByTest("concurrent", true)
	on.fails(r, "The root-package check for the module-root corpus runs in normal runs")
	same(r, off.execByTest("one-at-a-time", update))
	onFiles, offFiles := on.snapshot(), off.snapshot()
	for _, p := range slices.Sorted(maps.Keys(onFiles)) {
		if !bytes.Equal(onFiles[p], offFiles[p]) {
			t.Errorf("%s differs from what the update one at a time wrote (-at once +one at a time):\n%s", p, diff.Lines(onFiles[p], offFiles[p]))
		}
	}
	for _, p := range slices.Sorted(maps.Keys(offFiles)) {
		if _, ok := onFiles[p]; !ok {
			t.Errorf("the update one at a time wrote %s, and the update at once didn't", p)
		}
	}
	on.catInput("testdata/script/new.txtar")
	on.cat(harnessDir(".") + "checks/hypercases.txt")
	r = on.runByTest("concurrent", false)
	on.fails(r, "echo fails on purpose")
	same(r, off.execByTest("one-at-a-time", nil))
	on.note("The registration one-at-a-time, which runs the inputs one at a time, gives each run the same output, by test, and each update writes the same files.")
	on.done()
}

// TestConcurrentInputsTwice: a package registers ConcurrentInputs once.
func TestConcurrentInputsTwice(t *testing.T) {
	t.Parallel()
	s := newSandbox(t, "basic")
	s.fails(s.normal("concurrent-twice"), "panic: hypercase: Register was given hypercase.ConcurrentInputs a second time. Pass it once.")
	s.done()
}

// TestConcurrentInputsSetenv: Go's testing refuses t.Setenv and t.Chdir in
// a test with a parallel ancestor, and a package that registers
// ConcurrentInputs runs each archive's subtest in parallel. So there, a
// suite's t.Setenv or t.Chdir panics with testing's message, which the
// suites recover, failing their hypercases. The package that runs its inputs
// one at a time passes.
func TestConcurrentInputsSetenv(t *testing.T) {
	t.Parallel()
	s := newSandbox(t, "basic")
	s.passes(s.runByTest("one-at-a-time-env", true))
	s.passes(s.runByTest("one-at-a-time-env", false))
	r := s.runByTest("concurrent-env", false)
	s.fails(r, "Go's testing refused t.Setenv, with a panic that names t.Parallel.", "Go's testing refused t.Chdir, with a panic that names t.Parallel.")
	s.done()
}
