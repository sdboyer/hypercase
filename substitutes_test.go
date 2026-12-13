package hypercase_test

import (
	"strings"
	"testing"
)

// Substitutes: a suite's other implementations of what it tests.

// substituteClosing closes the note of a case whose substitute's files
// differ.
const substituteClosing = "Fix the code, or the substitute: a substitute gives the files its suite's test does, on every input. An update writes nothing for this case."

// TestSubstitutes: each case of a suite with a substitute runs the
// suite's test on its input, then the substitute's. The case's files are
// the test's, and it fails where the substitute's differ, in a note that
// shows each file that does: one that differs, one that only one of the
// runs wrote, the error, the failure and the outcome. What the
// substitute's run did wrong, where it has no outcome, follows. The two
// agree on a known gap where they fail alike. An update writes the cases
// whose substitute agrees, and nothing for the others.
func TestSubstitutes(t *testing.T) {
	t.Parallel()
	s := newSandbox(t, "substitutes")
	note := func(input, about, diffs string) string {
		return "script/" + input + ": " + about + "\necho: Does what the input's do/ tree says.\necho's substitute second gives other files than echo on the input:\n" + diffs + "\n" + substituteClosing
	}
	want := []string{
		note("differs", "echo prints 6 for A1, and its substitute 7.",
			"out/echo/values.txt differs (-echo +second):\n- A1 6\n+ A1 7\n  B1 3"),
		note("alone", "echo and its substitute each write files the other does not, one of them empty.",
			"out/echo/a.txt is echo's alone (-echo):\n- echo wrote this\nout/echo/b.txt is second's alone (+second):\n+ the substitute wrote this\nout/echo/e.txt is second's alone, and empty"),
		note("errs", "echo prints a value, where its substitute returns an error.",
			"out/echo/error.txt is second's alone (+second):\n+ A1: no value\nout/echo/values.txt is echo's alone (-echo):\n- A1 6"),
		note("fails", "echo passes, where the test of its substitute fails.",
			"out/echo/failure is second's alone (+second):\n+ A1 is 6, and should be 7.\nout/echo/outcome differs (-echo +second):\n- passed\n+ failed"),
		note("panics", "echo prints a value, where its substitute panics.",
			"out/echo/error.txt is second's alone (+second):\n+ substitute boom\nout/echo/outcome differs (-echo +second):\n- passed\n+ panicked\nout/echo/values.txt is echo's alone (-echo):\n- A1 6"),
		note("misuses", "echo prints a value, where its substitute prints it too and then starts a subtest, which no test may.",
			"out/echo/outcome is echo's alone (-echo):\n- passed\nThe run of second reported:\n  The test called T.Run(\"inner\"), and a case runs no subtests: hypercase expands inputs and tests itself."),
		note("gap-differs", "A1 divides by zero, where echo prints a number, which its test finds wrong, and its substitute the fault.",
			"out/echo/failure is echo's alone (-echo):\n- A1 is 0, and should be #DIV/0!.\nout/echo/outcome differs (-echo +second):\n- failed\n+ passed\nout/echo/values.txt differs (-echo +second):\n- A1 0\n+ A1 #DIV/0!"),
	}
	differing := []string{"differs", "alone", "errs", "fails", "panics", "misuses", "gap-differs"}
	wrote := func() {
		t.Helper()
		s.hasSections("testdata/script/agrees.txtar", map[string]string{"out/echo/values.txt": "A1 6\n", "out/echo/outcome": "passed\n"})
		s.hasSections("testdata/script/gap-agrees.txtar", map[string]string{"out/echo/values.txt": "A1 0\n", "out/echo/outcome": "failed\n", "out/echo/failure": "A1 is 0, and should be #DIV/0!.\n"})
		for _, name := range differing {
			if strings.Contains(string(s.read("testdata/script/"+name+".txtar")), "-- out/") {
				t.Errorf("the update wrote to %s, whose substitute's files differ", name)
			}
		}
	}

	r := s.update("substitutes")
	s.fails(r, want...)
	for _, name := range []string{"agrees", "gap-agrees"} {
		s.contains(r, "--- PASS: TestCorpus/script/"+name+"/echo")
	}
	wrote()
	s.cat("testdata/script/agrees.txtar")
	s.cat("testdata/script/gap-agrees.txtar")
	s.cat("testdata/script/differs.txtar")

	// A normal run fails on the same cases, with the same notes.
	before := s.snapshot()
	n := s.exec("", "substitutes", nil)
	s.fails(n, want...)
	s.unchanged(before)
	s.note("a normal run gives the same notes, and writes nothing")

	// Each of a suite's substitutes runs, and a note names the one whose
	// files differ.
	r = s.update("substitutes-two", "-test.run=TestCorpus/script/^(agrees|differs)$/")
	s.fails(r, want[0])
	s.lacks(r, "echo's substitute same")
	s.done()
}

// TestSubstituteChange: where the code changes what a case's test gives,
// and the substitute still gives what it did, the case fails on the
// substitute, and on its golden, which no update writes until the two
// agree again.
func TestSubstituteChange(t *testing.T) {
	t.Parallel()
	s := newSandbox(t, "substitute-change")
	const sheet = "testdata/script/sheet.txtar"
	s.passes(s.update("substitutes"))
	s.passes(s.normal("substitutes"))
	s.cat(sheet)

	s.edit(sheet, "the code now gives 8 for A1", set("in/do/out/values.txt", "A1 8\n"))
	differs := "echo's substitute second gives other files than echo on the input:\nout/echo/values.txt differs (-echo +second):\n- A1 8\n+ A1 6\n" + substituteClosing
	golden := "out/echo/values.txt differs (-golden +got):\n- A1 6\n+ A1 8\n"
	s.fails(s.normal("substitutes"), differs, golden+"Fix the problems above first. An update writes nothing for this case.")
	before := s.read(sheet)
	s.fails(s.update("substitutes"), differs)
	s.same(sheet, before)

	s.edit(sheet, "the substitute gives 8 too", set("in/sub/out/values.txt", "A1 8\n"))
	r := s.normal("substitutes")
	s.fails(r, golden+"If the change is intended, run FIXTURE_UPDATE_GOLDEN=1 go test ./... and read the diff before committing.")
	s.lacks(r, "echo's substitute")
	s.passes(s.update("substitutes"))
	s.hasSections(sheet, map[string]string{"out/echo/values.txt": "A1 8\n"})
	s.passes(s.normal("substitutes"))
	s.done()
}

// TestSubstituteRefusals: a substitute has a name under the naming rule,
// which no other of its suite's has, a Run, and a description.
func TestSubstituteRefusals(t *testing.T) {
	t.Parallel()
	s := newSandbox(t, "substitute-change")
	for _, tt := range []struct{ reg, want string }{
		{"sub-bad-name", `panic: hypercase: the suite echo's substitute name "Second" breaks the naming rule: lowercase ASCII letters and digits, in words joined by single hyphens, starting with a letter. Rename the substitute.`},
		{"sub-no-run", "panic: hypercase: the suite echo's substitute second has no Run. Give it the function that runs a case against the substitute."},
		{"sub-twice", "panic: hypercase: two of the suite echo's substitutes are named same. Give each its own name."},
	} {
		r := s.normal(tt.reg)
		s.fails(r, tt.want)
		s.lacks(r, "--- ")
	}
	// The cases are written, so the run fails on the description alone.
	s.passes(s.update("substitutes"))
	r := s.normal("sub-no-description")
	s.fails(r, "the suite echo's substitute second has no description.\nAdd one: it says what the substitute replaces, and with what, in prose.")
	s.contains(r, "--- PASS: TestCorpus/script/sheet/echo")
	s.done()
}
