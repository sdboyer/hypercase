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
	s.fails(r, "--- PASS: TestCorpus/script/loop/echo", "--- FAIL: TestCorpus/script/reworded/echo", "out/echo/error.txt differs (-golden +got):\n", "- A1 -> A1: cycle\n", "+ cycle: A1 -> A1\n")
	s.passes(s.update("judged"))
	// The update leaves the properties section as it was, and so the case.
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
	s.fails(r, want, "negative: A1 is a negative number", "out/echo/values.txt differs")
	s.lacks(r, "gaps")
	r = s.update("judged")
	s.fails(r, want+" An update writes nothing for this cell.")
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

// TestPropertyUnread: a property the input states and the test doesn't
// read changes nothing of the test's verdict.
func TestPropertyUnread(t *testing.T) {
	t.Parallel()
	s := newSandbox(t, "unread-property")
	s.fails(s.normal("judged"), "--- PASS: TestCorpus/script/calm/echo", "--- FAIL: TestCorpus/script/errs/echo", "echo failed:\n  an error, and the input states none of circular, dangling: D1: not a number")
	s.done()
}

// TestWrongPropertyPasses records a known weakness of a test that judges
// an error by the properties its input states: it tests that the code
// errs, not why. A case with a cycle that states dangling passes a test
// that fails on an error where neither is stated. #19 records this.
func TestWrongPropertyPasses(t *testing.T) {
	t.Parallel()
	s := newSandbox(t, "weakness")
	s.passes(s.normal("judged"))
	s.done()
}

func TestUnknownProperty(t *testing.T) {
	t.Parallel()
	s := newSandbox(t, "unknown-property")
	want := "testdata/script/loopy.txtar: properties states loopy, and no registry under the module-root corpus lists a property of that name.\nDeclare the property, or correct the line."
	s.fails(s.normal("judged"), want, "out/echo/values.txt has no golden.")
	s.passes(s.update("judged"))
	s.cat("testdata/script/loopy.txtar")
	if !bytes.Contains(s.read("testdata/script/loopy.txtar"), []byte("-- out/echo/values.txt --")) {
		t.Error("the update didn't write the case's outputs")
	}
	s.done()
}

func TestPropertiesForm(t *testing.T) {
	t.Parallel()
	s := newSandbox(t, "properties-form")
	lines, sections := s.read("testdata/script/lines.txtar"), s.read("testdata/script/sections.txtar")
	want := []string{
		"testdata/script/lines.txtar has problems of form",
		"properties, line 2: the line is blank",
		"properties, line 3: circular is stated twice, on lines 1 and 3",
		`properties, line 4: "Circular" is not one property's name`,
		`properties, line 5: "circular dangling" is not one property's name`,
		"testdata/script/sections.txtar has problems of form",
		"properties: the section is empty",
		"properties/x: properties is one section, with nothing below it",
		"gaps/x: gaps is one section, with nothing below it",
	}
	s.fails(s.normal("judged"), want...)
	s.contains(s.update("judged"), "testdata/script/lines.txtar has problems of form, so none of its cells run, and no update writes it. The root-package check reports them.")
	s.same("testdata/script/lines.txtar", lines)
	s.same("testdata/script/sections.txtar", sections)
	s.done()
}

func TestGapsForm(t *testing.T) {
	t.Parallel()
	s := newSandbox(t, "gaps-form")
	lines := s.read("testdata/script/lines.txtar")
	want := []string{
		"gaps, line 1: the line names echo and has no text: say what is right, and the issue it waits on",
		"gaps, line 2: the column's name is followed by more than one space",
		"gaps, line 3: the line is blank",
		"gaps, line 5: lines 4 and 5 both mark the cell of echo",
		`gaps, line 6: the line starts with "perturbation/Looped", which is not perturbation/<name> for a perturbation's name`,
		"gaps, line 7: the line names perturbation/looped echo and has no text",
		"testdata/script/empty.txtar has problems of form",
		"gaps: the section is empty",
	}
	s.fails(s.normal("judged"), want...)
	s.contains(s.update("judged"), "testdata/script/lines.txtar has problems of form, so none of its cells run, and no update writes it. The root-package check reports them.")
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
		"testdata/script/other-column.txtar: gaps, line 1, names format, and no registry has a column of that name over the corpus script.\nRegister the column, or remove the line.",
		"testdata/script/out-of-place.txtar has update-written sections out of their place.",
		"out/echo/values.txt has no golden.") // unwritten: a marked cell with no files is written like any other
	negative, divZero := s.read("testdata/script/negative.txtar"), s.read("testdata/script/div-zero.txtar")
	outOfPlace := s.read("testdata/script/out-of-place.txtar")

	s.passes(s.update("judged"))
	s.same("testdata/script/negative.txtar", negative)
	s.same("testdata/script/div-zero.txtar", divZero)
	// The update moves a frozen cell's sections into place, and never
	// changes their bytes.
	s.cat("testdata/script/out-of-place.txtar")
	if got := s.read("testdata/script/out-of-place.txtar"); bytes.Equal(got, outOfPlace) || !bytes.HasSuffix(got, []byte("-- out/echo/a.txt --\na\n-- out/echo/b.txt --\nb\n-- out/echo/failure --\nb.txt says b, and should say a.\n-- out/echo/inputs --\na.txt\n  in/do/out/a.txt\nb.txt\n  in/do/out/b.txt\n-- out/echo/outcome --\nfailed\nreads circular dangling\n")) {
		t.Errorf("the update didn't put the frozen cell's sections in place, as they were")
	}
	// A marked case with no committed files is written by an update, its
	// test's failure with it.
	s.cat("testdata/script/unwritten.txtar")
	if got := s.read("testdata/script/unwritten.txtar"); !bytes.Contains(got, []byte("-- out/echo/values.txt --\nA1 0.3333\n")) ||
		!bytes.Contains(got, []byte("-- out/echo/failure --\nA1 is 0.3333, and should round to 0.33.\n")) {
		t.Error("the update didn't write the marked case that had no files")
	}
	s.done()
}

func TestFrozenCellChanges(t *testing.T) {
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
		`The cell is frozen by its known gap, gaps line 1: "echo A negative number is valid, and evaluates to itself. Waits on sheets#3."`,
		"out/echo/error.txt differs (-committed +got):",
		"out/echo/values.txt differs (-committed +got):",
		"out/echo/c.txt is new",
		"If the gap is closed, remove the line. If the wrong behavior changed shape, delete the cell's files.",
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
	s.fails(s.update("judged", "-test.run=TestCorpus/script/negative/"), "gaps, line 1, marks the cell, and its test passes.\nIf the gap is closed, remove the line.")
	s.same("testdata/script/negative.txtar", stopped)

	// The gap closed: with the line removed, a normal run says the update
	// removes the failure file, which is the verdict's, and leaves the
	// error.txt the code no longer writes to a person. The update writes
	// the case.
	noGap := strings.Replace(string(stopped), "-- gaps --\necho A negative number is valid, and evaluates to itself. Waits on sheets#3.\n", "", 1)
	s.write("testdata/script/negative.txtar", []byte(noGap), "remove the gaps line")
	s.fails(s.normal("judged", "-test.run=TestCorpus/script/negative/"), "out/echo/error.txt records an error, but the run has none.", "out/echo/failure records a failure, and the test reported none.\nRun FIXTURE_UPDATE_GOLDEN=1 go test ./..., which removes it, and read the diff before committing.")
	r := s.update("judged", "-test.run=TestCorpus/script/negative/")
	s.fails(r, "out/echo/error.txt records an error, but the run has none.")
	s.lacks(r, "out/echo/failure")
	s.hasSections("testdata/script/negative.txtar", map[string]string{"out/echo/outcome": "passed\nreads circular dangling\n"}, "out/echo/failure")
	s.note("the orphaned error.txt is a person's to remove")

	// The wrong behavior changed shape: with the files deleted and the line
	// kept, the next update writes them, and the cell is frozen again.
	divZero := strings.Replace(string(edited["div-zero"]), "-- out/echo/failure --\nA1 is 0, and should be #DIV/0!.\n-- out/echo/inputs --\nvalues.txt\n  in/do/out/values.txt\n-- out/echo/outcome --\nfailed\nreads circular dangling\n-- out/echo/values.txt --\nA1 0\n", "", 1)
	s.write("testdata/script/div-zero.txtar", []byte(divZero), "delete the frozen cell's files")
	s.passes(s.update("judged", "-test.run=TestCorpus/script/div-zero/"))
	s.cat("testdata/script/div-zero.txtar")
	// The root-package check fails on the fixture's other archives, whatever -run selects.
	s.contains(s.normal("judged", "-test.run=TestCorpus/script/div-zero/"), "--- PASS: TestCorpus/script/div-zero/echo")
	s.done()
}

func TestPanicIsNeverExpected(t *testing.T) {
	t.Parallel()
	s := newSandbox(t, "panic-states")
	// A panic fails its case though the input states a property the test
	// reads, and the update writes nothing for it.
	want := "echo panicked: stack overflow\nFix the code. An update writes nothing for this cell."
	loop := s.read("testdata/script/loop.txtar")
	s.fails(s.normal("judged"), want)
	s.fails(s.update("judged"), want)
	s.same("testdata/script/loop.txtar", loop)
	// With a gaps line, the update writes the case, and it passes while its
	// error.txt matches.
	marked := string(loop) + "-- gaps --\necho A cycle is an error, not a crash. Waits on sheets#9.\n"
	s.write("testdata/script/loop.txtar", []byte(marked), "mark the cell as a known gap")
	s.passes(s.update("judged"))
	s.cat("testdata/script/loop.txtar")
	if !bytes.Contains(s.read("testdata/script/loop.txtar"), []byte("-- out/echo/error.txt --\nstack overflow\n")) {
		t.Error("the update didn't write the panic's value as error.txt")
	}
	s.passes(s.normal("judged"))
	s.done()
}

// TestHasRelations: a test that asks Has of a property the package doesn't
// register, or registers with another description, fails its case, and no
// update writes it. Only a call that runs is checked: a test whose call
// of Has with an unregistered property runs on one input fails that case
// alone.
func TestHasRelations(t *testing.T) {
	t.Parallel()
	s := newSandbox(t, "expected")
	loop := s.read("testdata/script/loop.txtar")
	unregistered := "The test called Has with the property circular, and the package registers no property of that name.\nRegister the property, or fix the test. An update writes nothing for this cell."
	s.fails(s.normal("has-unregistered"), "--- FAIL: TestCorpus/script/loop/echo", unregistered)
	s.fails(s.update("has-unregistered"), unregistered)
	s.same("testdata/script/loop.txtar", loop)
	s.fails(s.normal("has-other-description"), "The test called Has with a property named circular, which the package registers with another description.\nKeep one declaration of circular, with one description: register it, and give it to Has.")
	// A property registered in a later Register call, as from a file
	// initialized after the suite's, is accepted.
	s.contains(s.normal("has-registered-later"), "--- PASS: TestCorpus/script/loop/echo")
	s.edit("testdata/script/loop.txtar", "echo asks Has of an unregistered property on loop alone", insert("in/do/has", "typo\n", "out/"))
	r := s.update("judged")
	s.fails(r, "--- FAIL: TestCorpus/script/loop/echo", "The test called Has with the property typo, and the package registers no property of that name.")
	s.contains(r, "--- PASS: TestCorpus/script/reworded/echo")
	s.done()
}

func TestPropertyRefusals(t *testing.T) {
	t.Parallel()
	s := newSandbox(t, "expected")
	for _, tt := range []struct{ reg, want string }{
		{"two-properties", "panic: hypercase: two properties are named circular. Register each property once."},
		{"bad-property-name", `panic: hypercase: the property name "Circular" breaks the naming rule`},
	} {
		s.fails(s.normal(tt.reg), tt.want)
	}
	s.done()
}

func TestPropertyWithoutDescription(t *testing.T) {
	t.Parallel()
	s := newSandbox(t, "unknown-property")
	want := "the property circular has no description."
	s.fails(s.update("property-nodesc"), want)
	if !bytes.Contains(s.read("testdata/script/loopy.txtar"), []byte("-- out/echo/values.txt --")) {
		t.Error("the update didn't write outputs")
	}
	s.fails(s.normal("property-nodesc"), want)
	s.done()
}
