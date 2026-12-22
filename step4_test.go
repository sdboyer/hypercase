package hypercase_test

import (
	"bytes"
	"strings"
	"testing"
)

// Step 4: errors and known gaps.

func TestExpectedError(t *testing.T) {
	t.Parallel()
	s := newSandbox(t, "expected")
	loop := s.read("testdata/script/loop.txtar")
	r := s.normal("judged")
	s.fails(r, "--- PASS: TestCorpus/script/loop/echo", "--- FAIL: TestCorpus/script/reworded/echo", "out/echo/go/error.txt differs (-golden +got):\n", "- A1 -> A1: cycle\n", "+ cycle: A1 -> A1\n")
	s.passes(s.update("judged"))
	// The update leaves the flaws section as it was, and so the case.
	s.same("testdata/script/loop.txtar", loop)
	s.passes(s.normal("judged"))
	// With its outputs stripped, an update writes the same archive again.
	s.write("testdata/script/loop.txtar", loop[:bytes.Index(loop, []byte("-- out/"))], "strip the outputs")
	s.passes(s.update("judged"))
	s.same("testdata/script/loop.txtar", loop)
	s.done()
}

// TestUnexpectedError: a test that fails on an error its input states
// nothing about fails its case, and the update writes nothing for it.
func TestUnexpectedError(t *testing.T) {
	t.Parallel()
	s := newSandbox(t, "unexpected")
	want := "echo failed:\n  an error, and the input states none of circular, dangling: A1: unexpected \"-\"\nFix the code or the test."
	negative := s.read("testdata/script/negative.txtar")
	r := s.normal("judged")
	s.fails(r, want, "negative: A1 is a negative number", "out/echo/go/values.txt differs")
	s.lacks(r, "gaps")
	r = s.update("judged")
	s.fails(r, want+" An update writes nothing for this case.")
	s.lacks(r, "gaps")
	s.same("testdata/script/negative.txtar", negative)
	s.fails(s.normal("judged"), want)
	s.done()
}

func TestMissingError(t *testing.T) {
	t.Parallel()
	s := newSandbox(t, "missing-error")
	want := []string{"echo failed:\n  no error, and the input states one of circular, dangling\nFix the code or the test."}
	r := s.normal("judged")
	s.fails(r, want...)
	s.lacks(r, "gaps")
	s.fails(s.update("judged"), want...)
	s.done()
}

// TestFlawUnread: a flaw the input states and the test doesn't
// read changes nothing of the test's verdict.
func TestFlawUnread(t *testing.T) {
	t.Parallel()
	s := newSandbox(t, "unread-flaw")
	s.fails(s.normal("judged"), "--- PASS: TestCorpus/script/calm/echo", "--- FAIL: TestCorpus/script/errs/echo", "echo failed:\n  an error, and the input states none of circular, dangling: D1: not a number")
	s.done()
}

// TestWrongFlawPasses records a known weakness of a test that judges
// an error by the flaws its input states: it tests that the code
// errs, not why. An input with a cycle that states dangling passes a test
// that fails on an error where neither is stated. #19 records this.
func TestWrongFlawPasses(t *testing.T) {
	t.Parallel()
	s := newSandbox(t, "weakness")
	s.passes(s.normal("judged"))
	s.done()
}

func TestUnknownFlaw(t *testing.T) {
	t.Parallel()
	s := newSandbox(t, "unknown-flaw")
	want := "testdata/script/loopy.txtar: flaws states loopy, and no registry under the module-root corpus lists a flaw of that name.\nDeclare the flaw, or correct the line."
	s.fails(s.normal("judged"), want, "out/echo/go/values.txt has no golden.")
	s.passes(s.update("judged"))
	s.cat("testdata/script/loopy.txtar")
	if !bytes.Contains(s.read("testdata/script/loopy.txtar"), []byte("-- out/echo/go/values.txt --")) {
		t.Error("the update didn't write the case's outputs")
	}
	s.done()
}

func TestFlawsForm(t *testing.T) {
	t.Parallel()
	s := newSandbox(t, "flaws-form")
	lines, sections := s.read("testdata/script/lines.txtar"), s.read("testdata/script/sections.txtar")
	want := []string{
		"testdata/script/lines.txtar has problems of form",
		"flaws, line 2: the line is blank",
		"flaws, line 3: circular is stated twice, on lines 1 and 3",
		`flaws, line 4: "Circular" is not one flaw's name`,
		`flaws, line 5: "circular dangling" is not one flaw's name`,
		"testdata/script/sections.txtar has problems of form",
		"flaws: the section is empty",
		"flaws/x: flaws is one section, with nothing below it",
		"gaps/x: gaps is one section, with nothing below it",
	}
	s.fails(s.normal("judged"), want...)
	s.contains(s.update("judged"), "testdata/script/lines.txtar has problems of form, so none of its cases run, and no update writes it. The root-package check reports them.")
	s.same("testdata/script/lines.txtar", lines)
	s.same("testdata/script/sections.txtar", sections)
	s.done()
}

func TestGapsForm(t *testing.T) {
	t.Parallel()
	s := newSandbox(t, "gaps-form")
	lines := s.read("testdata/script/lines.txtar")
	want := []string{
		"gaps, line 1: the line names echo/go and has no text: say what is right, and the issue it waits on",
		"gaps, line 2: the test is followed by more than one space",
		"gaps, line 3: the line is blank",
		"gaps, line 5: lines 4 and 5 both mark the case of echo/go",
		`gaps, line 6: the line starts with "perturbation/Looped/go", which is not perturbation/<name>/<lang> for a perturbation's name`,
		"gaps, line 7: the line names perturbation/looped/go echo/go and has no text",
		`gaps, line 8: the line starts with "echo", which is not a test: one is written <name>/<lang>, a test's name and the language of the hypercase that runs it, as evaluate/go`,
		"testdata/script/empty.txtar has problems of form",
		"gaps: the section is empty",
	}
	s.fails(s.normal("judged"), want...)
	s.contains(s.update("judged"), "testdata/script/lines.txtar has problems of form, so none of its cases run, and no update writes it. The root-package check reports them.")
	s.same("testdata/script/lines.txtar", lines)
	s.done()
}

func TestKnownGaps(t *testing.T) {
	t.Parallel()
	s := newSandbox(t, "gaps")
	r := s.normal("judged")
	// A marked case passes while its run reproduces its files and its test
	// still fails: one that errs wrongly, one that doesn't err though the
	// input states circular, and one whose test finds its output wrong.
	s.contains(r, "--- PASS: TestCorpus/script/negative/echo", "--- PASS: TestCorpus/script/missed-loop/echo", "--- PASS: TestCorpus/script/div-zero/echo")
	s.fails(r,
		"testdata/script/other-test.txtar: gaps, line 1, names format/go, and no go registry has a test named format over the corpus script.\nRegister the test, or remove the line.",
		"testdata/script/out-of-place.txtar has update-written sections out of their place.",
		"out/echo/go/values.txt has no golden.") // unwritten: a marked case with no files is written like any other
	negative, divZero := s.read("testdata/script/negative.txtar"), s.read("testdata/script/div-zero.txtar")
	outOfPlace := s.read("testdata/script/out-of-place.txtar")

	s.passes(s.update("judged"))
	s.same("testdata/script/negative.txtar", negative)
	s.same("testdata/script/div-zero.txtar", divZero)
	// The update moves a known gap's sections into place, and never
	// changes their bytes.
	s.cat("testdata/script/out-of-place.txtar")
	if got := s.read("testdata/script/out-of-place.txtar"); bytes.Equal(got, outOfPlace) || !bytes.HasSuffix(got, []byte("-- out/echo/go/a.txt --\na\n-- out/echo/go/b.txt --\nb\n-- out/echo/go/failure --\nb.txt says b, and should say a.\n-- out/echo/go/inputs --\na.txt\n  in/do/out/a.txt\nb.txt\n  in/do/out/b.txt\n-- out/echo/go/outcome --\nfailed\n")) {
		t.Errorf("the update didn't put the known gap's sections in place, as they were")
	}
	// A marked case with no committed files is written by an update, its
	// test's failure with it.
	s.cat("testdata/script/unwritten.txtar")
	if got := s.read("testdata/script/unwritten.txtar"); !bytes.Contains(got, []byte("-- out/echo/go/values.txt --\nA1 0.3333\n")) ||
		!bytes.Contains(got, []byte("-- out/echo/go/failure --\nA1 is 0.3333, and should round to 0.33.\n")) {
		t.Error("the update didn't write the marked case that had no files")
	}
	s.done()
}

func TestKnownGapChanges(t *testing.T) {
	t.Parallel()
	s := newSandbox(t, "gaps")
	negative := s.read("testdata/script/negative.txtar")
	edits := []struct{ name, old, new, why string }{
		{"negative", "-- in/do/error --\nA1: unexpected \"-\"\n", "-- in/do/error --\nA1: bad number\n", "the code's error is worded differently"},
		{"div-zero", "-- in/do/out/values.txt --\nA1 0\n", "-- in/do/out/values.txt --\nA1 0.0\n", "the code's wrong output changes"},
		{"missed-loop", "-- in/do/out/values.txt --\n", "-- in/do/out/c.txt --\nx\n-- in/do/out/values.txt --\n", "the code writes a new file"},
	}
	for _, e := range edits {
		rel := "testdata/script/" + e.name + ".txtar"
		s.write(rel, []byte(strings.Replace(string(s.read(rel)), e.old, e.new, 1)), e.why)
	}
	edited := map[string][]byte{}
	for _, e := range edits {
		edited[e.name] = s.read("testdata/script/" + e.name + ".txtar")
	}
	want := []string{
		"--- FAIL: TestCorpus/script/negative/echo",
		"--- FAIL: TestCorpus/script/div-zero/echo",
		"--- FAIL: TestCorpus/script/missed-loop/echo",
		`gaps, line 1, marks the case: "echo/go A negative number is valid, and evaluates to itself. Waits on sheets#3."`,
		"out/echo/go/error.txt differs (-committed +got):",
		"out/echo/go/values.txt differs (-committed +got):",
		"out/echo/go/c.txt is new",
		"If the gap is closed, remove the line. If the wrong behavior changed shape, delete the case's files.",
	}
	s.fails(s.normal("judged", "-test.run=TestCorpus/script/(negative|div-zero|missed-loop)/"), want...)
	s.fails(s.update("judged", "-test.run=TestCorpus/script/(negative|div-zero|missed-loop)/"), want...)
	for _, e := range edits {
		s.same("testdata/script/"+e.name+".txtar", edited[e.name])
	}

	// A case whose test now passes fails, saying the gap closed.
	s.write("testdata/script/negative.txtar", negative, "restore negative")
	s.write("testdata/script/negative.txtar", []byte(strings.Replace(string(negative), "-- in/do/error --\nA1: unexpected \"-\"\n", "", 1)), "the code stops erring")
	stopped := s.read("testdata/script/negative.txtar")
	s.fails(s.update("judged", "-test.run=TestCorpus/script/negative/"), "gaps, line 1, marks the case, and its test passes.\nIf the gap is closed, remove the line.")
	s.same("testdata/script/negative.txtar", stopped)

	// The gap closed: with the line removed, a normal run says the update
	// removes the failure file, which is the verdict's, and leaves the
	// error.txt the code no longer writes to a person. The update writes
	// the case.
	noGap := strings.Replace(string(stopped), "-- gaps --\necho/go A negative number is valid, and evaluates to itself. Waits on sheets#3.\n", "", 1)
	s.write("testdata/script/negative.txtar", []byte(noGap), "remove the gap")
	s.fails(s.normal("judged", "-test.run=TestCorpus/script/negative/"), "out/echo/go/error.txt records an error, but the run has none.", "out/echo/go/failure records a failure, and the test reported none.\nRun FIXTURE_UPDATE_GOLDEN=1 go test ./..., which removes it, and read the diff before committing.")
	r := s.update("judged", "-test.run=TestCorpus/script/negative/")
	s.fails(r, "out/echo/go/error.txt records an error, but the run has none.")
	s.lacks(r, "out/echo/go/failure")
	s.hasSections("testdata/script/negative.txtar", map[string]string{"out/echo/go/outcome": "passed\n"}, "out/echo/go/failure")
	s.note("the orphaned error.txt is a person's to remove")

	// The wrong behavior changed shape: with the files deleted and the line
	// kept, the next update writes them, and the case is a known gap again.
	divZero := strings.Replace(string(edited["div-zero"]), "-- out/echo/go/failure --\nA1 is 0, and should be #DIV/0!.\n-- out/echo/go/inputs --\nvalues.txt\n  in/do/out/values.txt\n-- out/echo/go/outcome --\nfailed\n-- out/echo/go/values.txt --\nA1 0\n", "", 1)
	s.write("testdata/script/div-zero.txtar", []byte(divZero), "delete the known gap's files")
	s.passes(s.update("judged", "-test.run=TestCorpus/script/div-zero/"))
	s.cat("testdata/script/div-zero.txtar")
	// The root-package check fails on the fixture's other archives, whatever -run selects.
	s.contains(s.normal("judged", "-test.run=TestCorpus/script/div-zero/"), "--- PASS: TestCorpus/script/div-zero/echo")
	s.done()
}

// TestUndecidedCase: a case whose test passes, and whose right behavior
// waits on a decision, takes a gap once its input states a flaw its
// test reads, and its files are written again; the gap then marks it as
// a known gap, and withdrawing the flaw closes the gap. A gap alone, or
// with a flaw no test reads, is closed at once, and one on the case's
// files from when it passed fails as a known gap that differs.
func TestUndecidedCase(t *testing.T) {
	t.Parallel()
	s := newSandbox(t, "gaps")
	const ghost = "testdata/script/ghost.txtar"
	const comment = "A1 doubles B1, which the sheet doesn't have, and the code reads B1 as 0.\n"
	const in = "-- in/do/out/values.txt --\nA1 0\n"
	const line = "-- gaps --\necho/go A reference to a missing cell is likely an error. Waits on sheets#5.\n"
	// The root-package check fails on the fixture's other archives,
	// whatever -run selects, so each run selects ghost's case and reads its
	// verdict.
	only := "-test.run=TestCorpus/script/ghost/"
	s.write(ghost, []byte(comment+in), "a case that passes, whose right behavior is undecided")
	s.contains(s.update("judged", only), "--- PASS: TestCorpus/script/ghost/echo")
	s.hasSections(ghost, map[string]string{"out/echo/go/outcome": "passed\n"}, "out/echo/go/failure")
	passed := string(s.read(ghost))
	if !strings.HasPrefix(passed, comment+in) {
		t.Fatalf("the update rewrote ghost's comment or input:\n%s", passed)
	}
	files := strings.TrimPrefix(passed, comment+in)

	closed := "gaps, line 1, marks the case, and its test passes.\nIf the gap is closed, remove the line."
	s.write(ghost, []byte(comment+in+line+files), "mark the case with a line alone")
	s.fails(s.normal("judged", only), closed)
	s.write(ghost, []byte(comment+in+"-- flaws --\nmalformed\n"+line+files), "state a flaw echo's test doesn't read")
	s.fails(s.normal("judged", only), closed)

	// A flaw the test reads fails the case, and the line marks it as a
	// known gap on the files from when it passed, which differ from its
	// run.
	stated := comment + in + "-- flaws --\ndangling\n" + line
	s.write(ghost, []byte(stated+files), "state the flaw the decision would most likely need")
	known := `gaps, line 1, marks the case: "echo/go A reference to a missing cell is likely an error. Waits on sheets#5."`
	s.fails(s.normal("judged", only), known)
	before := s.read(ghost)
	s.fails(s.update("judged", only), known)
	s.same(ghost, before)

	// With the case's files deleted, the update writes them, and the line
	// marks the case.
	s.write(ghost, []byte(stated), "delete the case's files")
	s.contains(s.update("judged", only), "--- PASS: TestCorpus/script/ghost/echo")
	s.hasSections(ghost, map[string]string{
		"out/echo/go/failure": "no error, and the input states one of circular, dangling\n",
		"out/echo/go/outcome": "failed\nreads dangling\n",
	})
	s.contains(s.normal("judged", only), "--- PASS: TestCorpus/script/ghost/echo")

	// The decision goes the other way: withdrawing the flaw closes the gap,
	// and with the line removed, the update writes the case as passed.
	written := string(s.read(ghost))
	if !strings.HasPrefix(written, stated) {
		t.Fatalf("the update rewrote ghost's hand-written sections:\n%s", written)
	}
	s.write(ghost, []byte(comment+in+line+strings.TrimPrefix(written, stated)), "withdraw the flaw")
	s.fails(s.normal("judged", only), closed)
	s.write(ghost, []byte(comment+in+strings.TrimPrefix(written, stated)), "remove the line")
	s.contains(s.update("judged", only), "--- PASS: TestCorpus/script/ghost/echo")
	s.hasSections(ghost, map[string]string{"out/echo/go/outcome": "passed\n"}, "out/echo/go/failure")
	s.contains(s.normal("judged", only), "--- PASS: TestCorpus/script/ghost/echo")
	s.done()
}

func TestPanicIsNeverExpected(t *testing.T) {
	t.Parallel()
	s := newSandbox(t, "panic-states")
	// A panic fails its case though the input states a flaw the test
	// reads, and the update writes nothing for it.
	want := "echo panicked: stack overflow\nFix the code. An update writes nothing for this case."
	loop := s.read("testdata/script/loop.txtar")
	s.fails(s.normal("judged"), want)
	s.fails(s.update("judged"), want)
	s.same("testdata/script/loop.txtar", loop)
	// With a gap, the update writes the case, and it passes while its
	// error.txt matches.
	marked := string(loop) + "-- gaps --\necho/go A cycle is an error, not a crash. Waits on sheets#9.\n"
	s.write("testdata/script/loop.txtar", []byte(marked), "mark the case as a known gap")
	s.passes(s.update("judged"))
	s.cat("testdata/script/loop.txtar")
	if !bytes.Contains(s.read("testdata/script/loop.txtar"), []byte("-- out/echo/go/error.txt --\nstack overflow\n")) {
		t.Error("the update didn't write the panic's value as error.txt")
	}
	s.passes(s.normal("judged"))
	s.done()
}

// TestHasRelations: a test that asks Has of a flaw the package doesn't
// register, or registers with another description, fails its case, and no
// update writes it. Only a call that runs is checked: a test whose call
// of Has with an unregistered flaw runs on one input fails that case
// alone.
func TestHasRelations(t *testing.T) {
	t.Parallel()
	s := newSandbox(t, "expected")
	loop := s.read("testdata/script/loop.txtar")
	unregistered := "The test called Has with the flaw circular, and the package registers no flaw of that name.\nRegister the flaw, or fix the test. An update writes nothing for this case."
	s.fails(s.normal("has-unregistered"), "--- FAIL: TestCorpus/script/loop/echo", unregistered)
	s.fails(s.update("has-unregistered"), unregistered)
	s.same("testdata/script/loop.txtar", loop)
	s.fails(s.normal("has-other-description"), "The test called Has with a flaw named circular, which the package registers with another description.\nKeep one declaration of circular, with one description: register it, and give it to Has.")
	// A flaw registered in a later Register call, as from a file
	// initialized after the suite's, is accepted.
	s.contains(s.normal("has-registered-later"), "--- PASS: TestCorpus/script/loop/echo")
	s.edit("testdata/script/loop.txtar", "echo asks Has of an unregistered flaw on loop alone", insert("in/do/has", "typo\n", "out/"))
	r := s.update("judged")
	s.fails(r, "--- FAIL: TestCorpus/script/loop/echo", "The test called Has with the flaw typo, and the package registers no flaw of that name.")
	s.contains(r, "--- PASS: TestCorpus/script/reworded/echo")
	s.done()
}

func TestFlawRefusals(t *testing.T) {
	t.Parallel()
	s := newSandbox(t, "expected")
	for _, tt := range []struct{ reg, want string }{
		{"two-flaws", "panic: hypercase: two flaws are named circular. Register each flaw once."},
		{"bad-flaw-name", `panic: hypercase: the flaw name "Circular" breaks the naming rule`},
	} {
		s.fails(s.normal(tt.reg), tt.want)
	}
	s.done()
}

func TestFlawWithoutDescription(t *testing.T) {
	t.Parallel()
	s := newSandbox(t, "unknown-flaw")
	want := "the flaw circular has no description."
	s.fails(s.update("flaw-nodesc"), want)
	if !bytes.Contains(s.read("testdata/script/loopy.txtar"), []byte("-- out/echo/go/values.txt --")) {
		t.Error("the update didn't write outputs")
	}
	s.fails(s.normal("flaw-nodesc"), want)
	s.done()
}
