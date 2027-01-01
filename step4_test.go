package hypercase_test

import (
	"maps"
	"strings"
	"testing"
)

// Step 4: errors and known gaps.

func TestExpectedError(t *testing.T) {
	t.Parallel()
	s := newSandbox(t, "expected")
	loop := s.read("testdata/script/loop.txtar")
	r := s.normal("judged")
	s.fails(r, "--- PASS: TestCorpus/script/loop/echo", "--- FAIL: TestCorpus/script/reworded/echo", "out/echo/error.txt differs (-golden +got):\n", "- A1 -> A1: cycle\n", "+ cycle: A1 -> A1\n")
	s.passes(s.update("judged"))
	// The update leaves the flaws section as it was, and so the archive.
	s.same("testdata/script/loop.txtar", loop)
	s.passes(s.normal("judged"))
	// With its files removed, an update writes the same files again.
	written := s.snapshot()
	s.remove(harnessDir(".")+"script/loop.hypercase", "remove the files of loop's hypercases")
	s.passes(s.update("judged"))
	s.unchanged(written)
	s.done()
}

// TestUnexpectedError: a test that fails on an error its input states
// nothing about fails its hypercase, and the update writes nothing for it.
func TestUnexpectedError(t *testing.T) {
	t.Parallel()
	s := newSandbox(t, "unexpected")
	want := "echo failed:\n  an error, and the input states none of circular, dangling: A1: unexpected \"-\"\nFix the code or the test."
	negative := s.read("testdata/script/negative.txtar")
	r := s.normal("judged")
	s.fails(r, want, "negative: A1 is a negative number", "out/echo/values.txt differs")
	s.lacks(r, "gaps")
	r = s.update("judged")
	s.fails(r, want+" An update writes nothing for this hypercase.")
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
	s.fails(s.normal("judged"), want, "out/echo/values.txt has no golden.")
	s.passes(s.update("judged"))
	s.catInput("testdata/script/loopy.txtar")
	if !s.exists(harnessDir(".") + "script/loopy.hypercase/out/echo/values.txt") {
		t.Error("the update didn't write the hypercase's outputs")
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
	s.contains(s.update("judged"), "testdata/script/lines.txtar has problems of form, so no test runs on it, and no update writes its files. The root-package check reports them.")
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
		"gaps, line 5: lines 4 and 5 both mark the hypercase of echo/go",
		`gaps, line 6: the line starts with "perturbation/Looped/go", which is not perturbation/<name>/<lang> for a perturbation's name`,
		"gaps, line 7: the line names perturbation/looped/go echo/go and has no text",
		`gaps, line 8: the line starts with "echo", which is not a test: one is written <name>/<lang>, a test's name and the language of the hypercase that runs it, as evaluate/go`,
		"testdata/script/empty.txtar has problems of form",
		"gaps: the section is empty",
	}
	s.fails(s.normal("judged"), want...)
	s.contains(s.update("judged"), "testdata/script/lines.txtar has problems of form, so no test runs on it, and no update writes its files. The root-package check reports them.")
	s.same("testdata/script/lines.txtar", lines)
	s.done()
}

func TestKnownGaps(t *testing.T) {
	t.Parallel()
	s := newSandbox(t, "gaps")
	r := s.normal("judged")
	// A marked hypercase passes while its run reproduces its files and its test
	// still fails: one that errs wrongly, one that doesn't err though the
	// input states circular, and one whose test finds its output wrong.
	s.contains(r, "--- PASS: TestCorpus/script/negative/echo", "--- PASS: TestCorpus/script/missed-loop/echo", "--- PASS: TestCorpus/script/div-zero/echo")
	s.fails(r,
		"testdata/script/other-test.txtar: gaps, line 1, names format/go, and no go registry has a test named format over the corpus script.\nRegister the test, or remove the line.",
		"out/echo/values.txt has no golden.") // unwritten: a marked hypercase with no files is written like any other
	negative, divZero := s.read("testdata/script/negative.txtar"), s.read("testdata/script/div-zero.txtar")
	known := filesOf(s, harnessDir(".")+"script/out-of-place.hypercase")

	s.passes(s.update("judged"))
	s.same("testdata/script/negative.txtar", negative)
	s.same("testdata/script/div-zero.txtar", divZero)
	// The update never changes a known gap's files.
	if got := filesOf(s, harnessDir(".")+"script/out-of-place.hypercase"); !maps.Equal(got, known) {
		t.Errorf("the update changed the known gap's files:\n%q\nnot:\n%q", got, known)
	}
	// A marked hypercase with no committed files is written by an update, its
	// test's failure with it.
	s.catInput("testdata/script/unwritten.txtar")
	s.bytesAre(harnessDir(".")+"script/unwritten.hypercase/out/echo/values.txt", "A1 0.3333\n")
	s.bytesAre(harnessDir(".")+"script/unwritten.hypercase/out/echo/failure", "A1 is 0.3333, and should round to 0.33.\n")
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
		`gaps, line 1, marks the hypercase: "echo/go A negative number is valid, and evaluates to itself. Waits on sheets#3."`,
		"out/echo/error.txt differs (-committed +got):",
		"out/echo/values.txt differs (-committed +got):",
		"out/echo/c.txt is new",
		"If the gap is closed, remove the line. If the wrong behavior changed shape, delete the hypercase's files.",
	}
	s.fails(s.normal("judged", "-test.run=TestCorpus/script/(negative|div-zero|missed-loop)/"), want...)
	s.fails(s.update("judged", "-test.run=TestCorpus/script/(negative|div-zero|missed-loop)/"), want...)
	for _, e := range edits {
		s.same("testdata/script/"+e.name+".txtar", edited[e.name])
	}

	// A hypercase whose test now passes fails, saying the gap closed.
	s.write("testdata/script/negative.txtar", negative, "restore negative")
	s.write("testdata/script/negative.txtar", []byte(strings.Replace(string(negative), "-- in/do/error --\nA1: unexpected \"-\"\n", "", 1)), "the code stops erring")
	stopped := s.read("testdata/script/negative.txtar")
	s.fails(s.update("judged", "-test.run=TestCorpus/script/negative/"), "gaps, line 1, marks the hypercase, and its test passes.\nIf the gap is closed, remove the line.")
	s.same("testdata/script/negative.txtar", stopped)

	// The gap closed: with the line removed, a normal run says the update
	// removes the failure file, which is the verdict's, and leaves the
	// error.txt the code no longer writes to a person. The update writes
	// the hypercase.
	noGap := strings.Replace(string(stopped), "-- gaps --\necho/go A negative number is valid, and evaluates to itself. Waits on sheets#3.\n", "", 1)
	s.write("testdata/script/negative.txtar", []byte(noGap), "remove the gap")
	s.fails(s.normal("judged", "-test.run=TestCorpus/script/negative/"), "out/echo/error.txt records an error, but the run has none.", "out/echo/failure records a failure, and the test reported none.\nRun FIXTURE_UPDATE_GOLDEN=1 go test ./..., which removes it, and read the diff before committing.")
	r := s.update("judged", "-test.run=TestCorpus/script/negative/")
	s.fails(r, "out/echo/error.txt records an error, but the run has none.")
	s.lacks(r, "out/echo/failure")
	s.hasSections("testdata/script/negative.txtar", map[string]string{"out/echo/go/outcome": "passed\n"}, "out/echo/go/failure")
	s.note("the orphaned error.txt is a person's to remove")

	// The wrong behavior changed shape: with the files deleted and the line
	// kept, the next update writes them, and the hypercase is a known gap again.
	s.remove(harnessDir(".")+"script/div-zero.hypercase", "delete the known gap's files")
	s.passes(s.update("judged", "-test.run=TestCorpus/script/div-zero/"))
	s.catInput("testdata/script/div-zero.txtar")
	// The root-package check fails on the fixture's other archives, whatever -run selects.
	s.contains(s.normal("judged", "-test.run=TestCorpus/script/div-zero/"), "--- PASS: TestCorpus/script/div-zero/echo")
	s.done()
}

// TestUndecidedHypercase: a hypercase whose test passes, and whose right behavior
// waits on a decision, takes a gap once its input states a flaw its
// test reads, and its files are written again; the gap then marks it as
// a known gap, and withdrawing the flaw closes the gap. A gap alone, or
// with a flaw no test reads, is closed at once, and one on the hypercase's
// files from when it passed fails as a known gap that differs.
func TestUndecidedHypercase(t *testing.T) {
	t.Parallel()
	s := newSandbox(t, "gaps")
	const ghost = "testdata/script/ghost.txtar"
	const comment = "A1 doubles B1, which the sheet doesn't have, and the code reads B1 as 0.\n"
	const in = "-- in/do/out/values.txt --\nA1 0\n"
	const line = "-- gaps --\necho/go A reference to a missing cell is likely an error. Waits on sheets#5.\n"
	// The root-package check fails on the fixture's other archives,
	// whatever -run selects, so each run selects ghost's hypercase and reads its
	// verdict.
	only := "-test.run=TestCorpus/script/ghost/"
	s.write(ghost, []byte(comment+in), "a hypercase that passes, whose right behavior is undecided")
	s.contains(s.update("judged", only), "--- PASS: TestCorpus/script/ghost/echo")
	s.hasSections(ghost, map[string]string{"out/echo/go/outcome": "passed\n"}, "out/echo/go/failure")
	s.bytesAre(ghost, comment+in)
	ghostFile := harnessDir(".") + "script/ghost.hypercase"

	closed := "gaps, line 1, marks the hypercase, and its test passes.\nIf the gap is closed, remove the line."
	s.write(ghost, []byte(comment+in+line), "mark the hypercase with a line alone")
	s.fails(s.normal("judged", only), closed)
	s.write(ghost, []byte(comment+in+"-- flaws --\nmalformed\n"+line), "state a flaw echo's test doesn't read")
	s.fails(s.normal("judged", only), closed)

	// A flaw the test reads fails the hypercase, and the line marks it as a
	// known gap on the files from when it passed, which differ from its
	// run.
	stated := comment + in + "-- flaws --\ndangling\n" + line
	s.write(ghost, []byte(stated), "state the flaw the decision would most likely need")
	known := `gaps, line 1, marks the hypercase: "echo/go A reference to a missing cell is likely an error. Waits on sheets#5."`
	s.fails(s.normal("judged", only), known)
	before := filesOf(s, ghostFile)
	s.fails(s.update("judged", only), known)
	if got := filesOf(s, ghostFile); !maps.Equal(got, before) {
		t.Errorf("the update changed the files of a known gap that differs:\n%q\nnot:\n%q", got, before)
	}

	// With the hypercase's files deleted, the update writes them, and the line
	// marks the hypercase.
	s.remove(ghostFile, "delete the hypercase's files")
	s.contains(s.update("judged", only), "--- PASS: TestCorpus/script/ghost/echo")
	s.hasSections(ghost, map[string]string{
		"out/echo/go/failure": "no error, and the input states one of circular, dangling\n",
		"out/echo/go/outcome": "failed\nreads dangling\n",
	})
	s.contains(s.normal("judged", only), "--- PASS: TestCorpus/script/ghost/echo")

	// The decision goes the other way: withdrawing the flaw closes the gap,
	// and with the line removed, the update writes the hypercase as passed.
	s.bytesAre(ghost, stated)
	s.write(ghost, []byte(comment+in+line), "withdraw the flaw")
	s.fails(s.normal("judged", only), closed)
	s.write(ghost, []byte(comment+in), "remove the line")
	s.contains(s.update("judged", only), "--- PASS: TestCorpus/script/ghost/echo")
	s.hasSections(ghost, map[string]string{"out/echo/go/outcome": "passed\n"}, "out/echo/go/failure")
	s.contains(s.normal("judged", only), "--- PASS: TestCorpus/script/ghost/echo")
	s.done()
}

func TestPanicIsNeverExpected(t *testing.T) {
	t.Parallel()
	s := newSandbox(t, "panic-states")
	// A panic fails its hypercase though the input states a flaw the test
	// reads, and the update writes nothing for it.
	want := "echo panicked: stack overflow\nFix the code. An update writes nothing for this hypercase."
	loop := s.read("testdata/script/loop.txtar")
	s.fails(s.normal("judged"), want)
	s.fails(s.update("judged"), want)
	s.same("testdata/script/loop.txtar", loop)
	// With a gap, the update writes the hypercase, and it passes while its
	// error.txt matches.
	marked := string(loop) + "-- gaps --\necho/go A cycle is an error, not a crash. Waits on sheets#9.\n"
	s.write("testdata/script/loop.txtar", []byte(marked), "mark the hypercase as a known gap")
	s.passes(s.update("judged"))
	s.catInput("testdata/script/loop.txtar")
	s.bytesAre(harnessDir(".")+"script/loop.hypercase/out/echo/error.txt", "stack overflow\nin github.com/sdboyer/hypercase_test.runSteered\n")
	s.passes(s.normal("judged"))
	s.done()
}

// TestHasRelations: a test that asks Has of a flaw the package doesn't
// register, or registers with another description, fails its hypercase, and no
// update writes it. Only a call that runs is checked: a test whose call
// of Has with an unregistered flaw runs on one input fails that hypercase
// alone.
func TestHasRelations(t *testing.T) {
	t.Parallel()
	s := newSandbox(t, "expected")
	loop := s.read("testdata/script/loop.txtar")
	unregistered := "The test called Has with the flaw circular, and the package registers no flaw of that name.\nRegister the flaw, or fix the test. An update writes nothing for this hypercase."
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
	if !s.exists(harnessDir(".") + "script/loopy.hypercase/out/echo/values.txt") {
		t.Error("the update didn't write outputs")
	}
	s.fails(s.normal("flaw-nodesc"), want)
	s.done()
}
