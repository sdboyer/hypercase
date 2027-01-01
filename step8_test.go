package hypercase_test

import (
	"bytes"
	"fmt"
	"maps"
	"reflect"
	"slices"
	"strings"
	"testing"

	"github.com/sdboyer/hypercase/archive"
	"github.com/sdboyer/hypercase/internal/lang"
	"github.com/sdboyer/hypercase/internal/registry"
)

// Step 8: outcomes, Codes, classifiers and corpus checks.

// TestOutcomes: every hypercase has an outcome, its test's verdict, whatever its
// state: passed or failed, with the codes the project's Codes gives the
// error the test wrote, sorted and each once, and the flaws the input
// states that the test read; panicked; and skipped with the probe's
// reason. A classifier adds a detail to a hypercase that ran and returned, from
// what it consumed and what the run produced.
func TestOutcomes(t *testing.T) {
	t.Parallel()
	s := newSandbox(t, "outcomes")
	s.passes(s.update("outcomes"))
	for _, c := range []struct{ name, outcome string }{
		{"passed", "passed\n"},
		{"codes", "passed\ncodes S1 S2\nreads circular\n"},
		{"no-codes", "passed\nreads circular\n"},
		{"panicked", "panicked\n"},
		{"skipped", "skipped the hypercase is for no one\n"},
		{"detail", "passed div-zero\n"},
		{"file-detail", "passed big\n"},
		{"error-detail", "passed saw-error\ncodes S1\nreads circular\n"},
	} {
		s.hasSections("testdata/script/"+c.name+".txtar", map[string]string{"out/echo/go/outcome": c.outcome})
	}
	s.hasSections("testdata/script/skipped.txtar", nil, "out/echo/go/")
	for _, name := range []string{"passed", "codes", "skipped", "error-detail"} {
		s.catInput("testdata/script/" + name + ".txtar")
	}
	// The registry records the classifier, and that the project gives
	// Codes.
	s.cat("testdata/hypercase/go/_top/registry.json")
	reg := string(s.read("testdata/hypercase/go/_top/registry.json"))
	for _, want := range []string{`"codes": true`, `"classifier": {`, `"name": "steered"`} {
		if !strings.Contains(reg, want) {
			t.Errorf("the registry doesn't hold %s:\n%s", want, reg)
		}
	}
	s.passes(s.normal("outcomes"))

	// The outcome is a golden.
	s.edit("testdata/script/codes.txtar", "record another code", set("out/echo/go/outcome", "passed\ncodes S1\nreads circular\n"))
	s.fails(s.normal("outcomes"), "script/codes: echo errs with two codes, one of them twice.\n    echo: Does what the input's do/ tree says.\n    out/echo/outcome differs (-golden +got):\n      passed\n    - codes S1\n    + codes S1 S2\n      reads circular")
	s.edit("testdata/script/skipped.txtar", "record another reason", set("out/echo/go/outcome", "skipped no reason\n"))
	s.fails(s.normal("outcomes"), "out/echo/outcome differs (-golden +got):\n    - skipped no reason\n    + skipped the hypercase is for no one")
	s.done()
}

// TestClassifierReadsVerdict: a classifier reads whether the hypercase's test
// failed, as it reads the error and the files: here, on a known gap,
// whose test fails, and on one whose test passes.
func TestClassifierReadsVerdict(t *testing.T) {
	t.Parallel()
	s := newSandbox(t, "outcomes")
	const failed, passed = "testdata/script/verdict-failed.txtar", "testdata/script/verdict-passed.txtar"
	s.write(failed, []byte("echo's test fails, where a known gap marks the hypercase.\n-- in/cl/failed --\nyes\n-- in/do/errorf --\nthe values are wrong\n-- gaps --\necho/go The values are wrong. Waits on sheets#9.\n"), "a known gap, whose classifier reads the verdict")
	s.write(passed, []byte("echo's test passes.\n-- in/cl/failed --\nyes\n"), "a hypercase whose classifier reads the verdict")
	s.passes(s.update("outcomes"))
	s.hasSections(failed, map[string]string{"out/echo/go/outcome": "failed saw-failure\n"})
	s.hasSections(passed, map[string]string{"out/echo/go/outcome": "passed saw-pass\n"})
	s.passes(s.normal("outcomes"))
	s.done()
}

// TestReadsStated: a hypercase's outcome lists the flaws its input states that
// its test read, and no other. So when echo, which reads circular, starts
// reading dangling too, the outcome of the sheet that states dangling
// changes, and no other hypercase's file does: not the circular sheet's, nor
// the one that states no flaw.
func TestReadsStated(t *testing.T) {
	t.Parallel()
	s := newSandbox(t, "empty")
	const loop, calm, both = "testdata/script/loop.txtar", "testdata/script/calm.txtar", "testdata/script/both.txtar"
	s.write(loop, []byte("A1 and B1 refer to each other.\n-- in/do/error --\nA1 -> B1 -> A1: cycle\n-- flaws --\ncircular\n"), "a circular sheet")
	s.write(calm, []byte("A1 is a number.\n-- in/do/out/values.txt --\nA1 1\n"), "a sheet that states no flaw")
	s.write(both, []byte("A1 refers to itself, and B1 to C1, which the sheet doesn't have.\n-- in/do/error --\nA1 -> A1: cycle\n-- flaws --\ncircular\ndangling\n"), "a sheet that states both flaws")
	s.passes(s.update("judged-circular"))
	s.hasSections(loop, map[string]string{"out/echo/go/outcome": "passed\nreads circular\n"})
	s.hasSections(calm, map[string]string{"out/echo/go/outcome": "passed\n"})
	s.hasSections(both, map[string]string{"out/echo/go/outcome": "passed\nreads circular\n"})
	before := map[string]*archive.Archive{loop: s.merged(loop), calm: s.merged(calm)}
	r := s.normal("judged")
	s.fails(r, "--- FAIL: TestCorpus/script/both/echo", "out/echo/outcome differs (-golden +got):\n      passed\n    - reads circular\n    + reads circular dangling")
	s.contains(r, "--- PASS: TestCorpus/script/loop/echo", "--- PASS: TestCorpus/script/calm/echo")
	s.passes(s.update("judged"))
	s.sameMerged(loop, before[loop])
	s.sameMerged(calm, before[calm])
	s.hasSections(both, map[string]string{"out/echo/go/outcome": "passed\nreads circular dangling\n"})
	s.passes(s.normal("judged"))
	s.done()
}

// TestKnownGapStaleReads records what happens to a known gap whose
// committed outcome lists a flaw its input doesn't state, as one committed
// when an outcome listed every flaw its test read may: its run's outcome
// differs in its reads alone, so the hypercase fails, and no update rewrites
// it. Once a person deletes the outcome, the next update adds it. #203
// asks whether an update should rewrite such an outcome itself.
func TestKnownGapStaleReads(t *testing.T) {
	t.Parallel()
	s := newSandbox(t, "empty")
	const negative = "testdata/script/negative.txtar"
	s.writeMerged(negative, []byte("A1 is a negative number, on which the code wrongly errs.\n-- in/do/error --\nA1: unexpected \"-\"\n-- gaps --\necho/go A negative number is valid, and evaluates to itself. Waits on sheets#3.\n-- out/echo/go/error.txt --\nA1: unexpected \"-\"\n-- out/echo/go/failure --\nan error, and the input states none of circular, dangling: A1: unexpected \"-\"\n-- out/echo/go/inputs --\nerror.txt\n-- out/echo/go/outcome --\nfailed\nreads circular dangling\n"), "a known gap whose outcome lists flaws its input doesn't state")
	stale := s.merged(negative)
	want := "out/echo/outcome differs (-committed +got):\n  failed\n- reads circular dangling\nIf the gap is closed, remove the line. If the wrong behavior changed shape, delete the hypercase's files."
	s.fails(s.update("judged"), want)
	s.sameMerged(negative, stale)
	s.fails(s.normal("judged"), want)
	s.edit(negative, "delete the known gap's outcome", drop("out/echo/go/outcome"))
	s.passes(s.update("judged"))
	s.hasSections(negative, map[string]string{"out/echo/go/outcome": "failed\n"})
	s.passes(s.normal("judged"))
	s.done()
}

// TestOutcomeFailures: a hypercase whose code, classifier or probe gives what
// an outcome can't hold fails, naming it, and so does a classifier or a
// Codes that fails or panics, whether or not a gap marks the hypercase.
// An update writes nothing for such a hypercase, nor asks for a golden it
// wouldn't write, and the hypercase's committed outcome, if any, is left, not
// reported as an orphan.
func TestOutcomeFailures(t *testing.T) {
	t.Parallel()
	s := newSandbox(t, "outcome-failures")
	want := []string{
		"script/bad-code: Codes gives a code with a space in it.\n    echo: Does what the input's do/ tree says.\n    The project's Codes gave echo's error a code an outcome can't hold: the code \"a b\" can't be held in an outcome: a code is not empty, and holds no space, semicolon, carriage return or newline.\n    Fix Codes. An update writes nothing for this hypercase.",
		"script/codes-panic: Codes panics on echo's error.\n    echo: Does what the input's do/ tree says.\n    The project's Codes panicked on echo's error: codes boom\n    Fix Codes. An update writes nothing for this hypercase.",
		"script/cl-error: The classifier fails.\n    echo: Does what the input's do/ tree says.\n    echo's classifier steered failed: no detail today\n    Fix the classifier. An update writes nothing for this hypercase.",
		"script/cl-panic: The classifier panics.\n    echo: Does what the input's do/ tree says.\n    echo's classifier steered panicked: classifier boom\n    Fix the classifier. An update writes nothing for this hypercase.",
		"script/cl-bad: The classifier gives a detail with a space at its start.\n    echo: Does what the input's do/ tree says.\n    echo's classifier steered gave a detail an outcome can't hold: \" padded\" can't be held in an outcome: it is one line, not empty, with no space at either end.\n    Fix the classifier. An update writes nothing for this hypercase.",
		"script/reason: echo's probe says no with a reason of two lines.\n    echo: Does what the input's do/ tree says.\n    echo's probe said the input isn't for it, with a reason an outcome can't hold: \"two\\nlines\" can't be held in an outcome: it is one line, not empty, with no space at either end.\n    Fix the probe. An update writes nothing for this hypercase.",
	}
	s.fails(s.update("outcomes"), want...)
	for _, name := range []string{"bad-code", "codes-panic", "cl-error", "cl-panic", "cl-bad", "reason"} {
		s.hasSections("testdata/script/"+name+".txtar", nil, "out/")
		if s.exists("testdata/script/"+name+".txtar") && strings.Contains(string(s.merged("testdata/script/"+name+".txtar").Format()), "-- out/") {
			t.Errorf("the update wrote to %s, whose hypercase failed", name)
		}
	}
	s.hasSections("testdata/script/fine.txtar", map[string]string{"out/echo/go/outcome": "passed\n"})
	r := s.normal("outcomes")
	s.fails(r, want...)
	// No update writes these hypercases, so no file of theirs is one to write,
	// and a file that differs from its golden says so.
	s.lacks(r, "has no golden")
	clPanic := s.merged("testdata/script/cl-panic.txtar")
	s.edit("testdata/script/cl-panic.txtar", "commit a values.txt the run no longer gives", set("out/echo/go/values.txt", "A1 7\n"))
	r = s.normal("outcomes")
	s.fails(r, "script/cl-panic: The classifier panics.\n    echo: Does what the input's do/ tree says.\n    echo's classifier steered panicked: classifier boom\n    Fix the classifier. An update writes nothing for this hypercase.\n    out/echo/values.txt differs (-golden +got):\n    - A1 7\n    + A1 6\n    Fix the problems above first. An update writes nothing for this hypercase.")
	s.lacks(r, "has no golden", "If the change is intended")
	s.restoreMerged("testdata/script/cl-panic.txtar", clPanic, "restore the hypercase")

	// A gap excuses none of these: each hypercase fails the same when
	// one marks it, and an update writes nothing for it.
	failing := []string{"bad-code", "codes-panic", "cl-error", "cl-panic", "cl-bad", "reason"}
	unmarked := map[string]*archive.Archive{}
	for _, name := range failing {
		p := "testdata/script/" + name + ".txtar"
		unmarked[name] = s.merged(p)
		s.edit(p, "mark the hypercase", insert("gaps", "echo/go The hypercase has an outcome. Waits on sheets#10.\n", "out/"))
	}
	for _, update := range []bool{false, true} {
		r := s.run(".", "outcomes", update)
		s.fails(r, want...)
		s.lacks(r, "has no golden", "marks the hypercase: \"", "If the change is intended")
	}
	for _, name := range failing {
		p := "testdata/script/" + name + ".txtar"
		s.hasSections(p, nil, "out/")
		s.restoreMerged(p, unmarked[name], "remove the line")
	}

	// Such a hypercase has no outcome to judge, so a committed one is no orphan,
	// whether or not a gap marks it, and the update leaves it.
	const clError = "testdata/script/cl-error.txtar"
	s.edit(clError, "commit the hypercase's files, as before the classifier failed", func(a *archive.Archive) {
		set("out/echo/go/outcome", "passed\n")(a)
		set("out/echo/go/values.txt", "A1 6\n")(a)
	})
	committed := s.merged(clError)
	clFails := "script/cl-error: The classifier fails.\n    echo: Does what the input's do/ tree says.\n    echo's classifier steered failed: no detail today\n    Fix the classifier. An update writes nothing for this hypercase."
	for _, update := range []bool{false, true} {
		r := s.run(".", "outcomes", update)
		s.fails(r, clFails)
		s.lacks(r, "out/echo/outcome is an output the run no longer produces", "has no golden")
	}
	s.sameMerged(clError, committed)
	s.edit(clError, "mark the hypercase with a gap", insert("gaps", "echo/go The classifier gives a detail. Waits on sheets#10.\n", "out/"))
	committed = s.merged(clError)
	for _, update := range []bool{false, true} {
		r := s.run(".", "outcomes", update)
		s.fails(r, clFails)
		s.lacks(r, "out/echo/outcome is no longer produced", "marks the hypercase: \"")
	}
	s.sameMerged(clError, committed)

	// A known gap no update writes still reports what its run makes that
	// differs from what it commits, and promises no write: its problems
	// keep an update from writing it, and so does the line that marks it.
	known := clFails + "\n    gaps, line 1, marks the hypercase: \"echo/go The classifier gives a detail. Waits on sheets#10.\"\n    Its committed files record today's behavior, and the run now produces different ones:\n"
	s.edit(clError, "commit a values.txt the run no longer gives", set("out/echo/go/values.txt", "A1 7\n"))
	committed = s.merged(clError)
	for _, update := range []bool{false, true} {
		r := s.run(".", "outcomes", update)
		s.fails(r, known+"    out/echo/values.txt differs (-committed +got):\n    - A1 7\n    + A1 6\n    Fix the problems above. An update writes nothing for this hypercase, as a gap marks it while it has committed files.")
		s.lacks(r, "the next update writes")
	}
	s.sameMerged(clError, committed)
	s.edit(clError, "commit only the known gap's outcome", drop("out/echo/go/values.txt"))
	committed = s.merged(clError)
	for _, update := range []bool{false, true} {
		r := s.run(".", "outcomes", update)
		s.fails(r, known+"    out/echo/values.txt is new\n    Fix the problems above. An update writes nothing for this hypercase, as a gap marks it while it has committed files.")
		s.lacks(r, "the next update writes")
	}
	s.sameMerged(clError, committed)
	s.edit(clError, "commit a file the run doesn't give, and the values.txt it does", func(a *archive.Archive) {
		insert("out/echo/go/g.txt", "x\n", "out/echo/go/outcome")(a)
		set("out/echo/go/values.txt", "A1 6\n")(a)
	})
	committed = s.merged(clError)
	for _, update := range []bool{false, true} {
		r := s.run(".", "outcomes", update)
		s.fails(r, known+"    out/echo/g.txt is no longer produced\n    Fix the problems above. An update writes nothing for this hypercase, as a gap marks it while it has committed files.")
		s.lacks(r, "the next update writes")
	}
	s.sameMerged(clError, committed)
	s.done()
}

// TestClassifierRefusals: a classifier's name follows the naming rule, it
// has a Classify, and a description.
func TestClassifierRefusals(t *testing.T) {
	t.Parallel()
	s := newSandbox(t, "outcomes")
	for _, tt := range []struct{ reg, want string }{
		{"cl-bad-name", `panic: hypercase: the suite echo's classifier name "Steered" breaks the naming rule: lowercase ASCII letters and digits, in words joined by single hyphens, starting with a letter. Rename the classifier.`},
		{"cl-no-classify", "panic: hypercase: the suite echo's classifier steered has no Classify. Give it the function that gives a hypercase's detail."},
	} {
		r := s.normal(tt.reg)
		s.fails(r, tt.want)
		s.lacks(r, "--- ")
	}
	// The hypercases are written, so the run fails on the description alone.
	s.passes(s.update("outcomes"))
	s.fails(s.normal("cl-no-description"), "the suite echo's classifier steered has no description.\nAdd one: it says what the classifier's details mean, in prose.")
	s.done()
}

// TestKnownGapOutcome: a hypercase a gap marked before outcomes were
// written has none. A normal run fails on it, and says to run the update,
// which adds the outcome and changes nothing else, when the hypercase's other
// files match the run. A known gap whose files differ gains nothing, and
// fails as before, and so does one whose run fails in a way that keeps an
// update from writing a hypercase.
func TestKnownGapOutcome(t *testing.T) {
	t.Parallel()
	s := newSandbox(t, "gaps")
	const negative = "testdata/script/negative.txtar"
	before := s.merged(negative)
	s.edit(negative, "drop the known gap's outcome, as before outcomes were written", drop("out/echo/go/outcome"))
	s.fails(s.normal("judged"), "script/negative: A1 is a negative number, on which the code wrongly errs.\n    echo: Does what the input's do/ tree says.\n    gaps, line 1, marks the hypercase: \"echo/go A negative number is valid, and evaluates to itself. Waits on sheets#3.\"\n    Its committed files match the run, and it has no out/echo/outcome, which every hypercase that ran has.\n    Run FIXTURE_UPDATE_GOLDEN=1 go test ./... to add it. The update adds the outcome and changes nothing else.")
	s.passes(s.update("judged"))
	s.sameMerged(negative, before)

	s.edit(negative, "drop the outcome, and change the recorded error", func(a *archive.Archive) {
		drop("out/echo/go/outcome")(a)
		set("out/echo/go/error.txt", "A1: bad number\n")(a)
	})
	edited := s.merged(negative)
	want := "Its committed files record today's behavior, and the run now produces different ones:\n    out/echo/error.txt differs (-committed +got):"
	r := s.normal("judged")
	s.fails(r, want)
	s.lacks(r, "which every hypercase that ran has")
	s.fails(s.update("judged"), want)
	s.sameMerged(negative, edited)

	// A known gap whose run fails otherwise gains no outcome: an update
	// writes nothing for it, and no run says to add one.
	s.restoreMerged(negative, before, "restore the known gap")
	s.edit(negative, "drop the outcome, and give the run an undeclared output, committed too", func(a *archive.Archive) {
		drop("out/echo/go/outcome")(a)
		insert("in/do/out/zz.undeclared", "z\n", "gaps")(a)
		set("out/echo/go/zz.undeclared", "z\n")(a)
	})
	edited = s.merged(negative)
	undeclared := "out/echo/zz.undeclared is not declared.\n    Declare it in echo's Outputs, with a description, or fix the code. An update writes nothing for this hypercase."
	r = s.update("judged")
	s.fails(r, undeclared)
	s.lacks(r, "which every hypercase that ran has")
	s.sameMerged(negative, edited)
	r = s.normal("judged")
	s.fails(r, undeclared)
	s.lacks(r, "which every hypercase that ran has")
	s.done()
}

// TestKnownGapOutcomeCodes: a project that starts supplying Codes changes
// the outcome of each hypercase whose error Codes gives a code, a known gap
// included. The known gap fails, and the update writes nothing for it,
// until a person deletes its outcome: the next update adds it, and
// changes nothing else. A known gap whose error Codes gives no code keeps
// its outcome.
func TestKnownGapOutcomeCodes(t *testing.T) {
	t.Parallel()
	s := newSandbox(t, "gaps")
	const negative = "testdata/script/negative.txtar"
	original := s.merged(negative)
	s.removeArchive("testdata/script/other-test.txtar", "remove the input whose gap fails every normal run")
	s.edit(negative, "give the known gap an error that Codes, once supplied, gives the code S1", func(a *archive.Archive) {
		set("in/do/error", "codes S1\n")(a)
		set("out/echo/go/error.txt", "codes S1\n")(a)
		set("out/echo/go/failure", "an error, and the input states none of circular, dangling: codes S1\n")(a)
	})
	edited := s.merged(negative)
	s.passes(s.update("judged"))
	s.sameMerged(negative, edited)
	s.passes(s.normal("judged"))

	want := "Its committed files record today's behavior, and the run now produces different ones:\n    out/echo/outcome differs (-committed +got):"
	s.fails(s.update("judged-codes"), want)
	s.sameMerged(negative, edited)
	s.fails(s.normal("judged-codes"), want)

	s.edit(negative, "drop the known gap's outcome", drop("out/echo/go/outcome"))
	files := s.snapshot()
	s.setMember(files, s.harnessFile(negative, "out/echo/go/outcome"), []byte("failed\ncodes S1\n"))
	s.passes(s.update("judged-codes"))
	s.unchanged(files)
	s.passes(s.normal("judged-codes"))

	s.restoreMerged(negative, original, "restore the known gap, whose error Codes gives no code")
	s.passes(s.normal("judged-codes"))
	s.done()
}

// TestKnownGapVariantOutcome: the upgrade adds a missing outcome to a known
// gap of a hand-written variant, and of a perturbation's variant, as it does
// to a base's, and changes nothing else.
func TestKnownGapVariantOutcome(t *testing.T) {
	t.Parallel()
	s := newSandbox(t, "check-gaps")
	const loop = "testdata/script/loop.txtar"
	before := s.merged(loop)
	s.edit(loop, "drop the outcomes of the variants' known gaps, as before outcomes were written", func(a *archive.Archive) {
		drop("variant/neg/out/echo/go/outcome")(a)
		drop("perturbation/looped/go/out/echo/go/outcome")(a)
	})
	s.fails(s.normal("check-gaps"),
		"script/loop/variant/neg: A1 is a negative number, on which the code wrongly errs.\n    echo: Does what the input's do/ tree says.\n    variant/neg/gaps, line 1, marks the hypercase: \"echo/go A negative number is valid, and evaluates to itself. Waits on sheets#3.\"\n    Its committed files match the run, and it has no variant/neg/out/echo/outcome, which every hypercase that ran has.\n    Run FIXTURE_UPDATE_GOLDEN=1 go test ./... to add it. The update adds the outcome and changes nothing else.",
		"script/loop/perturbation/looped/go: Adds do/error and resolve/error, so echo and resolve err as on a cycle.\n    echo: Does what the input's do/ tree says.\n    gaps, line 1, marks the hypercase: \"perturbation/looped/go echo/go A cycle's error starts with the cell where it starts. Waits on sheets#4.\"\n    Its committed files match the run, and it has no perturbation/looped/out/echo/outcome, which every hypercase that ran has.\n    Run FIXTURE_UPDATE_GOLDEN=1 go test ./... to add it. The update adds the outcome and changes nothing else.")
	s.passes(s.update("check-gaps"))
	s.sameMerged(loop, before)
	s.passes(s.normal("check-gaps"))
	s.done()
}

// TestKnownGapOutcomeStaleInputs: an update that rewrites a perturbation's
// stale inputs runs the variant's known gap on what the perturbation makes
// now, and adds its missing outcome when its files match that run. A hypercase
// whose files match only the old inputs gains nothing, and fails.
func TestKnownGapOutcomeStaleInputs(t *testing.T) {
	t.Parallel()
	s := newSandbox(t, "perturbations")
	s.passes(s.update("perturbations"))
	settled := s.merged(twice)
	// The known gap's test fails on what upper makes, which is in upper
	// case, as a person who marked it would have found.
	markGap := func(values string) func(*archive.Archive) {
		return func(a *archive.Archive) {
			insert("in/do/fail-on/echo", "SIX\n", "in/do/out/")(a)
			insert("gaps", "perturbation/upper/go echo/go The values are printed once. Waits on sheets#9.\n", "out/")(a)
			drop("perturbation/upper/go/out/echo/go/outcome")(a)
			set("perturbation/upper/go/out/echo/go/values.txt", values)(a)
			insert("perturbation/upper/go/out/echo/go/failure", "values.txt contains SIX\n", "perturbation/upper/go/out/echo/go/inputs")(a)
		}
	}
	const doubled = "A1 SIX\nA1 SIX\n"

	// upper's jenny now doubles what it uppercases, and the known gap
	// commits what the variant's hypercase gives on the doubled inputs.
	s.edit(twice, "mark upper's echo hypercase as a known gap as before outcomes were written, with the values the changed jenny's variant gives", markGap(doubled))
	s.passes(s.update("tr-jenny"))
	s.hasSections(twice, map[string]string{
		"perturbation/upper/go/in/do/out/values.txt":   doubled,
		"perturbation/upper/go/out/echo/go/outcome":    "failed\n",
		"perturbation/upper/go/out/echo/go/values.txt": doubled,
	})
	s.passes(s.normal("tr-jenny"))

	// The known gap commits what the old inputs gave.
	s.restoreMerged(twice, settled, "restore the settled archive")
	s.edit(twice, "mark upper's echo hypercase as a known gap as before outcomes were written, with the values the old inputs give", markGap("A1 SIX\n"))
	s.fails(s.update("tr-jenny"), "gaps, line 1, marks the hypercase: \"perturbation/upper/go echo/go The values are printed once. Waits on sheets#9.\"\n    Its committed files record today's behavior, and the run now produces different ones:\n    perturbation/upper/out/echo/values.txt differs (-committed +got):\n      A1 SIX\n    + A1 SIX")
	s.hasSections(twice, map[string]string{
		"perturbation/upper/go/in/do/out/values.txt":   doubled,
		"perturbation/upper/go/out/echo/go/values.txt": "A1 SIX\n",
	}, "perturbation/upper/go/out/echo/go/outcome")
	s.done()
}

// TestMarkedRanNothing: no update writes a skipped or stopped hypercase that a
// gap marks, with committed files, as for any marked hypercase with them:
// an update leaves its outcome as committed, though the hypercase now runs
// nothing.
func TestMarkedRanNothing(t *testing.T) {
	t.Parallel()
	t.Run("skipped", func(t *testing.T) {
		t.Parallel()
		s := newSandbox(t, "probes")
		for _, a := range []string{"marked", "no", "noreason", "panics", "stale"} {
			s.removeArchive("testdata/script/"+a+".txtar", "leave yes, which echo runs on")
		}
		const gapped = "testdata/script/gapped.txtar"
		s.writeMerged(gapped, []byte("The probe now says no to a hypercase a gap marks.\n-- in/do/probe --\nno formulas\n-- gaps --\necho/go A1 should be 7. Waits on sheets#13.\n-- out/echo/go/outcome --\npassed\n"), "a hypercase a gap marks, which the probe now skips")
		before := s.merged(gapped)
		skipped := "gaps, line 1, marks the hypercase, and echo's probe says the input isn't for it: no formulas\n    Remove the line, or fix the probe."
		s.fails(s.update("probe"), skipped)
		s.sameMerged(gapped, before)
		r := s.normal("probe")
		s.fails(r, skipped)
		s.lacks(r, "out/echo/outcome differs")
		s.done()
	})
	t.Run("stopped", func(t *testing.T) {
		t.Parallel()
		s := newSandbox(t, "perturbations")
		s.removeArchive("testdata/script/errs.txtar", "leave twice, whose inputs the morphisms run on as they should")
		s.removeArchive("testdata/script/garbled.txtar", "leave twice, whose inputs the morphisms run on as they should")
		s.passes(s.update("tr-ladder-eval"))
		s.edit(twice, "mark looped's stopped hypercase, and record another outcome for it", func(a *archive.Archive) {
			insert("gaps", "perturbation/looped/go evaluate/go Waits on sheets#9.\n", "out/")(a)
			set("perturbation/looped/go/out/evaluate/go/outcome", "passed\n")(a)
		})
		before := s.merged(twice)
		stopped := "gaps, line 1, marks the hypercase, and the input stopped at resolve, on evaluate's path, where the morphism has no product for it, so the hypercase runs nothing."
		s.fails(s.update("tr-ladder-eval"), stopped)
		s.sameMerged(twice, before)
		r := s.normal("tr-ladder-eval")
		s.fails(r, stopped)
		s.lacks(r, "perturbation/looped/out/evaluate/outcome differs")
		s.done()
	})
}

// TestOutcomeClash: a test's output under outcome/ is one no archive
// can hold beside the hypercase's outcome.
func TestOutcomeClash(t *testing.T) {
	t.Parallel()
	s := newSandbox(t, "file-dir")
	const clash = "testdata/script/clash.txtar"
	s.write(clash, []byte("echo writes a file under outcome/.\n-- in/do/out/outcome/x --\nx\n"), "a hypercase whose output is outcome/x")
	s.fails(s.update("nested"), "script/clash: echo writes a file under outcome/.\n    echo: Does what the input's do/ tree says.\n    out/echo/outcome can't be written: it is also the directory of out/echo/outcome/x.\n    Fix the code. An update writes nothing for this hypercase.")
	s.hasSections(clash, nil, "out/")
	s.done()
}

// TestVariantOutcomes: a variant's hypercases have outcomes too, under its
// prefix, and an error.txt where the code erred. A perturbation's variant
// the perturbation declines has no hypercases, so no outcome: the archive has
// its declined section alone.
func TestVariantOutcomes(t *testing.T) {
	t.Parallel()
	s := newSandbox(t, "perturbations")
	s.passes(s.update("perturbations"))
	s.hasSections(twice, map[string]string{
		"out/echo/go/outcome":                          "passed\n",
		"perturbation/looped/go/out/echo/go/error.txt": "A1 -> A1: cycle\n",
		"perturbation/looped/go/out/echo/go/outcome":   "passed\nreads circular\n",
		"perturbation/upper/go/out/echo/go/outcome":    "passed\n",
	})
	s.hasSections("testdata/script/errs.txtar", map[string]string{
		"perturbation/upper/go/out/echo/go/error.txt": "A1 -> A1: cycle\n",
		"perturbation/upper/go/out/echo/go/outcome":   "passed\nreads circular\n",
		"perturbation/looped/go/declined":             "the base's do/ tree already errs\n",
	}, "perturbation/looped/go/")
	s.done()
}

// TestStoppedPerturbationVariant: a stopped hypercase of a perturbation's variant
// says to fix the morphism or the perturbation's jenny, which makes the
// variant's inputs, where an input's says to fix the input.
func TestStoppedPerturbationVariant(t *testing.T) {
	t.Parallel()
	s := newSandbox(t, "perturbations")
	s.removeArchive("testdata/script/errs.txtar", "leave twice, whose inputs the morphisms run on as they should")
	s.removeArchive("testdata/script/garbled.txtar", "leave twice, whose inputs the morphisms run on as they should")
	s.passes(s.update("tr-ladder-eval"))
	s.hasSections(twice, map[string]string{"perturbation/looped/go/out/evaluate/go/outcome": "stopped resolve\n"})
	s.edit(twice, "mark looped's stopped hypercase, and record a file for it", func(a *archive.Archive) {
		insert("gaps", "perturbation/looped/go evaluate/go Waits on sheets#9.\n", "out/")(a)
		insert("perturbation/looped/go/out/evaluate/go/a.txt", "a\n", "perturbation/looped/go/out/evaluate/go/outcome")(a)
	})
	r := s.normal("tr-ladder-eval")
	s.fails(r,
		"gaps, line 1, marks the hypercase, and the input stopped at resolve, on evaluate's path, where the morphism has no product for it, so the hypercase runs nothing.\n    Remove the line, or fix the morphism or looped's jenny, which makes the variant.",
		"perturbation/looped/out/evaluate/a.txt is recorded, and the input stopped at resolve, on evaluate's path, where the morphism has no product for it.\n    If the hypercase should run, fix the morphism or looped's jenny, which makes the variant. If not, delete the file by hand;")
	s.lacks(r, "fix the morphism or the input")
	s.done()
}

// TestStoppedStalePerturbationVariant: a normal run reads a perturbation's
// variant's committed inputs, and an update what the perturbation makes. When
// they differ, a hypercase before which the input stops on the committed inputs
// may be one the update runs: the normal run stages the variant as the
// update does, and when the update runs the hypercase, says so, of its outcome
// and its files (#44). Here upper's committed inputs hold a resolve/error
// that upper doesn't make.
func TestStoppedStalePerturbationVariant(t *testing.T) {
	t.Parallel()
	s := newSandbox(t, "perturbations")
	s.removeArchive("testdata/script/errs.txtar", "leave twice, whose inputs the morphisms run on as they should")
	s.removeArchive("testdata/script/garbled.txtar", "leave twice, whose inputs the morphisms run on as they should")
	s.edit(twice, "evaluate writes a file", set("in/evaluate/out/values.txt", "a1 six\n"))
	s.passes(s.update("tr-ladder-eval"))
	clean := s.merged(twice)
	s.edit(twice, "upper's committed inputs hold a resolve/error upper doesn't make", insert("perturbation/upper/go/in/resolve/error", "A1 -> A1: cycle\n", "perturbation/upper/go/out/"))
	why := "it runs the variant on what upper makes now, where a normal run reads the variant's committed inputs"
	r := s.normal("tr-ladder-eval")
	s.fails(r,
		"upper's variant of the base differs from its committed inputs:\nperturbation/upper/in/resolve/error is no longer made",
		"perturbation/upper/out/evaluate/outcome differs (-golden +got):\n- passed\n+ stopped resolve\nFIXTURE_UPDATE_GOLDEN=1 go test ./... runs evaluate: "+why+". What it writes for the hypercase, if anything, is its run's.",
		"perturbation/upper/out/evaluate/values.txt is recorded, and the input stopped at resolve, on evaluate's path, where the morphism has no product for it.\nFIXTURE_UPDATE_GOLDEN=1 go test ./... runs evaluate: "+why+". Delete nothing by hand before it has run.")
	s.lacks(r, "delete the file by hand")
	s.passes(s.update("tr-ladder-eval"))
	s.sameMerged(twice, clean)
	s.done()
}

// TestOrphanStalePerturbationVariant: as TestStoppedStalePerturbationVariant,
// for a hypercase that runs on the committed inputs, and no longer produces a
// file it commits, which its run on what the perturbation makes, in the
// update, still writes. Here a stale delete hides the evaluate/out/
// values.txt that upper's variant keeps from the base.
func TestOrphanStalePerturbationVariant(t *testing.T) {
	t.Parallel()
	s := newSandbox(t, "perturbations")
	s.removeArchive("testdata/script/errs.txtar", "leave twice, whose inputs the morphisms run on as they should")
	s.removeArchive("testdata/script/garbled.txtar", "leave twice, whose inputs the morphisms run on as they should")
	s.edit(twice, "evaluate writes a file", set("in/evaluate/out/values.txt", "a1 six\n"))
	s.passes(s.update("tr-ladder-eval"))
	clean := s.merged(twice)
	s.edit(twice, "a stale delete hides evaluate/out/values.txt from upper's variant", insert("perturbation/upper/go/delete", "evaluate/out/values.txt\n", "perturbation/upper/go/out/"))
	r := s.normal("tr-ladder-eval")
	s.fails(r,
		"upper's variant of the base differs from its committed inputs:\nperturbation/upper/delete is no longer made",
		"perturbation/upper/out/evaluate/values.txt is an output the run no longer produces.\nFIXTURE_UPDATE_GOLDEN=1 go test ./... runs evaluate on another value than this run: it runs the variant on what upper makes now, where a normal run reads the variant's committed inputs. Its run may still write the file: delete nothing by hand before it has run.")
	s.lacks(r, "delete the file by hand")
	s.passes(s.update("tr-ladder-eval"))
	s.sameMerged(twice, clean)
	s.done()
}

// TestOrphanSameViewPerturbationVariant: committed inputs that differ from
// what the perturbation makes only in a delete line naming a path the base
// lacks give the input view the perturbation makes, so the update runs each
// hypercase on the value the normal run does, and a file the hypercase no longer
// produces is its orphan in both. Here such a delete line sits beside a
// stray file in evaluate's hypercase of upper's variant.
func TestOrphanSameViewPerturbationVariant(t *testing.T) {
	t.Parallel()
	s := newSandbox(t, "perturbations")
	s.removeArchive("testdata/script/errs.txtar", "leave twice, whose inputs the morphisms run on as they should")
	s.removeArchive("testdata/script/garbled.txtar", "leave twice, whose inputs the morphisms run on as they should")
	s.edit(twice, "evaluate writes a file", set("in/evaluate/out/values.txt", "a1 six\n"))
	s.passes(s.update("tr-ladder-eval"))
	s.edit(twice, "upper's committed inputs delete a path the base lacks, and evaluate's hypercase of upper's variant commits a stray file", func(a *archive.Archive) {
		insert("perturbation/upper/go/delete", "nothing/here\n", "perturbation/upper/go/out/")(a)
		insert("perturbation/upper/go/out/evaluate/go/stray.txt", "a stray\n", "perturbation/upper/go/out/evaluate/go/values.txt")(a)
	})
	orphan := "perturbation/upper/out/evaluate/stray.txt is an output the run no longer produces.\nIf the run should still write it, fix the code. If not, delete the file by hand; FIXTURE_UPDATE_GOLDEN=1 go test ./... leaves it in place."
	r := s.normal("tr-ladder-eval")
	s.fails(r,
		"upper's variant of the base differs from its committed inputs:\nperturbation/upper/delete is no longer made",
		orphan)
	s.lacks(r, "on another value")
	s.fails(s.update("tr-ladder-eval"), orphan)
	s.hasSections(twice, map[string]string{"perturbation/upper/go/out/evaluate/go/stray.txt": "a stray\n"}, "perturbation/upper/go/delete")
	s.done()
}

// TestSkippedStalePerturbationVariant: as TestStoppedStalePerturbationVariant,
// for a hypercase whose probe says no on the committed inputs, where the
// update's probe reads what the perturbation makes. Here upper's committed
// inputs hold an evaluate/probe that upper doesn't make, so the normal
// run's probe says the input isn't for evaluate, and the update runs
// evaluate.
func TestSkippedStalePerturbationVariant(t *testing.T) {
	t.Parallel()
	s := newSandbox(t, "perturbations")
	s.removeArchive("testdata/script/errs.txtar", "leave twice, whose inputs the morphisms run on as they should")
	s.removeArchive("testdata/script/garbled.txtar", "leave twice, whose inputs the morphisms run on as they should")
	s.edit(twice, "evaluate writes a file", set("in/evaluate/out/values.txt", "a1 six\n"))
	s.passes(s.update("tr-ladder-eval"))
	clean := s.merged(twice)
	s.edit(twice, "upper's committed inputs hold an evaluate/probe upper doesn't make", insert("perturbation/upper/go/in/evaluate/probe", "a stale reason\n", "perturbation/upper/go/out/"))
	runs := "FIXTURE_UPDATE_GOLDEN=1 go test ./... runs evaluate: it runs the variant on what upper makes now, where a normal run reads the variant's committed inputs."
	r := s.normal("tr-ladder-eval")
	s.fails(r,
		"upper's variant of the base differs from its committed inputs:\nperturbation/upper/in/evaluate/probe is no longer made",
		"perturbation/upper/out/evaluate/outcome differs (-golden +got):\n- passed\n+ skipped a stale reason\n"+runs+" What it writes for the hypercase, if anything, is its run's.",
		"perturbation/upper/out/evaluate/values.txt is recorded, and evaluate's probe says the input isn't for it: a stale reason\n"+runs+" Delete nothing by hand before it has run.")
	s.lacks(r, "delete the file by hand")
	s.passes(s.update("tr-ladder-eval"))
	s.sameMerged(twice, clean)
	s.done()
}

// TestChecks: a corpus check reads every hypercase over the corpus root, from
// the committed files, whichever package owns the test, and its
// findings are a golden: sorted, each once, written by an update and
// compared by a normal run. No check sees what another changed.
func TestChecks(t *testing.T) {
	t.Parallel()
	s := newSandbox(t, "perturbations")
	s.write("b/corpus_test.go", []byte(packageTestFile), "a package b over the corpus")
	s.passes(s.update("tr-checks"))
	s.passes(s.run("b", "tr-b-checks", true))
	// A check reads what is committed when it runs: the root's ran before
	// b wrote its hypercases, and the next update settles it.
	s.fails(s.normal("tr-checks"), "testdata/hypercase/go/_top/checks/hypercases.txt, the corpus check hypercases's findings, differs (-golden +got):")
	s.passes(s.update("tr-checks"))
	s.passes(s.normal("tr-checks"))
	s.passes(s.run("b", "tr-b-checks", false))
	s.cat("testdata/hypercase/go/_top/checks/hypercases.txt")
	if root, b := s.read("testdata/hypercase/go/_top/checks/hypercases.txt"), s.read("testdata/hypercase/go/b/checks/hypercases.txt"); !bytes.Equal(root, b) {
		t.Errorf("two packages' hypercases checks found different hypercases:\n%s\n%s", root, b)
	}
	for _, f := range []struct{ name, want string }{
		{"unsorted", "a\nb\n"},
		{"alters", ""},
	} {
		if got := string(s.read("testdata/hypercase/go/_top/checks/" + f.name + ".txt")); got != f.want {
			t.Errorf("%s's findings are %q, want %q", f.name, got, f.want)
		}
	}

	// The findings are a golden.
	hypercases := s.read("testdata/hypercase/go/_top/checks/hypercases.txt")
	s.write("testdata/hypercase/go/_top/checks/hypercases.txt", append([]byte("a finding by hand\n"), hypercases...), "add a finding by hand")
	s.fails(s.normal("tr-checks"), "testdata/hypercase/go/_top/checks/hypercases.txt, the corpus check hypercases's findings, differs (-golden +got):\n    - a finding by hand")
	s.passes(s.update("tr-checks"))
	s.same("testdata/hypercase/go/_top/checks/hypercases.txt", hypercases)
	s.remove("testdata/hypercase/go/_top/checks/unsorted.txt", "remove a check's findings")
	s.fails(s.normal("tr-checks"), "testdata/hypercase/go/_top/checks/unsorted.txt, the corpus check unsorted's findings, has no golden.\n    Run FIXTURE_UPDATE_GOLDEN=1 go test ./... to write it, and read it before committing.")
	s.passes(s.update("tr-checks"))
	s.passes(s.normal("tr-checks"))

	// A findings file no check writes is a stale entry: it fails a normal
	// run, and an update deletes it.
	s.write("testdata/hypercase/go/_top/checks/gone.txt", []byte("x\n"), "leave the findings of a check that is gone")
	s.fails(s.normal("tr-checks"), "testdata/hypercase/go/_top/checks/gone.txt is left by an update, and no update of the package writes it any longer: the package registers no corpus check, hypothesis or cross-check gone.\n    Run FIXTURE_UPDATE_GOLDEN=1 go test ./... to delete it.")
	s.passes(s.update("tr-checks"))
	if s.exists("testdata/hypercase/go/_top/checks/gone.txt") {
		t.Error("the update left testdata/hypercase/go/_top/checks/gone.txt")
	}

	// A check reads committed files: a hand edit to an outcome moves the
	// findings, as well as failing the hypercase.
	s.edit(twice, "record another outcome by hand", set("out/echo/go/outcome", "passed\nreads circular\n"))
	r := s.normal("tr-checks")
	s.fails(r, "out/echo/outcome differs (-golden +got):", "testdata/hypercase/go/_top/checks/hypercases.txt, the corpus check hypercases's findings, differs (-golden +got):",
		"- script/twice echo/go: passed; the suite echo of .", "+ script/twice echo/go: passed; reads circular; the suite echo of .")
	s.passes(s.update("tr-checks"))
	s.passes(s.normal("tr-checks"))

	// An archive no check can read fails every check, and an update writes
	// no findings.
	findings := s.read("testdata/hypercase/go/_top/checks/hypercases.txt")
	s.write("testdata/script/broken.txtar", []byte("A section twice.\n-- in/do/out/values.txt --\nx\n-- in/do/out/values.txt --\ny\n"), "an archive with a problem of form")
	const unreadable = "can't read its hypercases: testdata/script/broken.txtar has problems of form:\n      in/do/out/values.txt: the section appears twice\n    Fix what the message names. No check runs, and an update writes no findings."
	r = s.update("tr-checks")
	s.fails(r, "the corpus check alters "+unreadable, "the corpus check hypercases "+unreadable, "the corpus check unsorted "+unreadable)
	s.same("testdata/hypercase/go/_top/checks/hypercases.txt", findings)
	s.removeArchive("testdata/script/broken.txtar", "remove the broken archive")

	// A declined section beside the variant's inputs records no decline:
	// the checks read the variant's hypercases as committed, and the owner's
	// run fails on the section.
	settled := s.merged(twice)
	s.edit(twice, "write a declined section beside looped's inputs", insert("perturbation/looped/go/declined", "x\n", "perturbation/looped/go/out/"))
	r = s.normal("tr-checks")
	s.fails(r, "perturbation/looped/declined is written, and looped doesn't decline the base: it makes its variant.")
	s.lacks(r, "the corpus check hypercases's findings, differs")
	s.same("testdata/hypercase/go/_top/checks/hypercases.txt", findings)
	s.restoreMerged(twice, settled, "remove the section")

	// The hypercases of a perturbation no corpus type lists are a stale entry
	// of the harness directory they are in: no check reads them, a normal
	// run fails on the entry, and an update deletes it.
	s.edit(twice, "leave the hypercases of a perturbation no corpus type lists", insert("perturbation/gone/go/out/echo/go/outcome", "passed\n", "perturbation/looped/go/"))
	r = s.normal("tr-checks")
	s.fails(r, "testdata/hypercase/go/_top/script/twice.hypercase/perturbation/gone/ is left by an update, and no update of the package writes it any longer: the corpus type of testdata/script/ lists no perturbation gone.")
	s.lacks(r, "can't read its hypercases", "the corpus check hypercases's findings, differs")
	s.passes(s.update("tr-checks"))
	s.same("testdata/hypercase/go/_top/checks/hypercases.txt", findings)
	s.hasSections(twice, nil, "perturbation/gone/")

	// A perturbation's variant whose flaws can't be known, one its
	// perturbation declines for the flaws the base states, where the
	// committed files record no decline, fails every check.
	s.edit(twice, "state a flaw each perturbation declines", insert("flaws", "malformed\n", "out/"))
	declined := "can't read its hypercases: testdata/script/twice.txtar: perturbation/looped/go has committed files, and looped declines the base: the base states malformed, which looped neither gives nor keeps. Its committed files don't record the decline: the update of the package that owns looped records it\n    Fix what the message names. No check runs, and an update writes no findings."
	s.fails(s.normal("tr-checks"), "the corpus check alters "+declined, "the corpus check hypercases "+declined, "the corpus check unsorted "+declined)
	s.same("testdata/hypercase/go/_top/checks/hypercases.txt", findings)
	// A declined section beside the variant's inputs records no decline
	// either, and the failure says so.
	unrecorded := s.merged(twice)
	s.edit(twice, "write a declined section beside looped's inputs", insert("perturbation/looped/go/declined", "the base states malformed, which looped neither gives nor keeps\n", "perturbation/looped/go/out/"))
	beside := "can't read its hypercases: testdata/script/twice.txtar: perturbation/looped/go has committed files, and looped declines the base: the base states malformed, which looped neither gives nor keeps. Its declined file sits beside the variant's inputs, so it records no decline: the update of the package that owns looped records it\n    Fix what the message names. No check runs, and an update writes no findings."
	s.fails(s.normal("tr-checks"), "the corpus check alters "+beside, "the corpus check hypercases "+beside, "the corpus check unsorted "+beside)
	s.same("testdata/hypercase/go/_top/checks/hypercases.txt", findings)
	s.restoreMerged(twice, unrecorded, "remove the section")
	// The update records each decline, so the checks read the hypercases, and
	// a variant whose decline the archive records has none: its hypercases'
	// sections are orphans, which the run fails on until a person deletes
	// them.
	r = s.update("tr-checks")
	s.fails(r, "perturbation/looped/out/echo/outcome is recorded, and looped declines the base: the base states malformed, which looped neither gives nor keeps")
	s.lacks(r, "can't read its hypercases")
	s.hasSections(twice, map[string]string{
		"perturbation/looped/go/declined": "the base states malformed, which looped neither gives nor keeps\n",
		"perturbation/upper/go/declined":  "the base states malformed, which upper neither gives nor keeps\n",
	})
	if hypercases := string(s.read("testdata/hypercase/go/_top/checks/hypercases.txt")); strings.Contains(hypercases, "script/twice/perturbation/") || !strings.Contains(hypercases, fmt.Sprintf("script/twice %s:", goTest("echo"))) {
		t.Errorf("the hypercases check should list twice's base hypercase, and none of its declined variants:\n%s", hypercases)
	}
	s.done()
}

// TestChecksVariantGapDecline: where a gap marks a perturbation's variant,
// the archive keeps the variant's committed inputs after the perturbation
// comes to decline the base for a flaw it states, and no update records
// the decline while the gap stands. The checks read the variant's hypercases as
// committed, and the run of the package that owns the perturbation fails on
// the change.
func TestChecksVariantGapDecline(t *testing.T) {
	t.Parallel()
	s := newSandbox(t, "perturbations")
	s.passes(s.update("tr-checks"))
	s.edit(twice, "gaps mark both variants, and the base states a flaw each perturbation declines", func(a *archive.Archive) {
		insert("gaps", "perturbation/looped/go * looped makes a variant of a malformed base. Waits on sheets#15.\nperturbation/upper/go * upper makes a variant of a malformed base. Waits on sheets#15.\n", "out/")(a)
		insert("flaws", "malformed\n", "out/")(a)
	})
	for _, update := range []bool{false, true} {
		r := s.run(".", "tr-checks", update)
		s.fails(r,
			"Its committed files record today's behavior, and looped now gives different ones:",
			"Its committed files record today's behavior, and upper now gives different ones:")
		s.lacks(r, "can't read its hypercases")
	}
	s.done()
}

// TestCheckGaps: a hypercase carries the text of the gap that marks it:
// the input's own, or for a perturbation's variant, the base's line that names
// the perturbation. The check's findings record every hypercase's gap, so no line
// reaches a hypercase it doesn't mark: not the base's, nor another perturbation's
// variant's. The framework exempts no known gap from a check, and a check
// that excuses a known gap passes while each hypercase that violates it is a
// known gap, and fails once a line is removed.
func TestCheckGaps(t *testing.T) {
	t.Parallel()
	s := newSandbox(t, "check-gaps")
	s.passes(s.normal("check-gaps"))
	s.cat("testdata/hypercase/go/_top/checks/located.txt")
	for _, tt := range []struct {
		archive, why string
		edit         func(*archive.Archive)
		hc           string
	}{
		{"negative", "remove the line that marks the base's hypercase", drop("gaps"), "script/negative echo/go"},
		{"loop", "remove the line that marks the hand-written variant's hypercase", drop("variant/neg/gaps"), "script/loop/variant/neg echo/go"},
		{"loop", "remove the base's line that marks looped's hypercase", drop("gaps"), "script/loop/perturbation/looped/go echo/go"},
	} {
		p := "testdata/script/" + tt.archive + ".txtar"
		before := s.read(p)
		s.edit(p, tt.why, tt.edit)
		s.fails(s.normal("check-gaps"), "the corpus check located fails: the error.txt of "+tt.hc+" starts with no cell\n    The hypercases violate what the check requires.")
		s.write(p, before, "restore the line")
	}
	s.passes(s.normal("check-gaps"))
	s.done()
}

// TestCheckSharedGaps: a hand-written variant's hypercase that a variant/* line
// of the base's marks carries the line's text, as a check sees it, and
// one the line doesn't mark carries none.
func TestCheckSharedGaps(t *testing.T) {
	t.Parallel()
	s := newSandbox(t, "check-gaps")
	const negative = "testdata/script/negative.txtar"
	s.edit(negative, "a variant that keeps the base's gap, which a variant/* line marks", func(a *archive.Archive) {
		set("gaps", "echo/go A negative number is valid, and evaluates to itself. Waits on sheets#3.\nvariant/* echo/go A negative number beside a formula is valid. Waits on sheets#3.\n")(a)
		insert("variant/doubled/about", "B1 doubles A1, and the code errs on A1 as on the base.\n", "perturbation/")(a)
		insert("variant/doubled/in/do/out/b.txt", "b1 is twice a1\n", "perturbation/")(a)
	})
	s.passes(s.update("check-gaps"))
	s.passes(s.normal("check-gaps"))
	s.cat("testdata/hypercase/go/_top/checks/located.txt")
	if got := string(s.read("testdata/hypercase/go/_top/checks/located.txt")); !strings.Contains(got, "script/negative/variant/doubled echo/go is a known gap: A negative number beside a formula is valid. Waits on sheets#3.\n") || strings.Contains(got, "variant/dangling") {
		t.Errorf("the findings don't give doubled's hypercase the variant/* line's text, and dangling's none:\n%s", got)
	}
	s.done()
}

// TestOtherLanguageSections: an archive may have files another
// language's hypercase writes, in that language's harness directory: its
// tests' outputs, and a perturbation's variant it made; and, in the
// archive, gaps lines that name its tests. The Go hypercase runs none of
// those hypercases: its looped variant reads its own inputs, not the Rust
// variant's, which differ. No gaps line of another language's tests marks
// a hypercase of its own: a variant/* line of Rust's echo leaves Go's echo hypercase
// of a hand-written variant that fails as the base's does unmarked, and
// failing. The update writes its own files, here none it hasn't, and
// leaves the others byte for byte. The Rust harness directory has no
// registry here, so every run refuses it, and the corpus checks don't run.
// How the hypercases of two languages share one corpus waits on
// hypercase#212.
func TestOtherLanguageSections(t *testing.T) {
	t.Parallel()
	s := newSandbox(t, "check-gaps")
	const loop, negative = "testdata/script/loop.txtar", "testdata/script/negative.txtar"
	echo, looped := archive.NewTestID("echo", "rust"), archive.PerturbationID("looped", "rust")
	base, neg, doubled := archive.InputID{}, archive.VariantID("neg"), archive.VariantID("doubled")
	rust := map[string]string{
		base.Out(echo, archive.OutcomeFile).String():   "passed\n",
		base.Out(echo, "values.txt").String():          "A1 one\n",
		neg.Out(echo, archive.OutcomeFile).String():    "failed\n",
		looped.In("do/error").String():                 "cycle: A1 -> A1\n",
		looped.Out(echo, archive.OutcomeFile).String(): "failed\nreads circular\n",
	}
	s.edit(loop, "files the Rust hypercase writes: echo's outputs, in the base and the hand-written variant, looped's variant, whose error differs from the Go one's, and gaps lines that name them", func(a *archive.Archive) {
		for name, data := range rust {
			set(name, data)(a)
		}
		set(neg.Section(archive.Gaps).String(), fmt.Sprintf("%s A negative number is valid, and evaluates to itself. Waits on sheets#3.\n%s A negative number is valid, and evaluates to itself. Waits on sheets#3.\n", goTest("echo"), echo))(a)
		set(base.Section(archive.Gaps).String(), fmt.Sprintf("%s %s A cycle's error starts with the cell where it starts. Waits on sheets#4.\n%s %s A cycle's error starts with the cell where it starts. Waits on sheets#4.\n", archive.PerturbationID("looped", lang.Go), goTest("echo"), looped, echo))(a)
		*a = *a.Place()
	})
	const sharedGaps = "%[1]s A negative number is valid, and evaluates to itself. Waits on sheets#3.\n%[2]s A negative number is valid, and evaluates to itself. Waits on sheets#3.\nvariant/* %[2]s A negative number beside a formula is valid. Waits on sheets#3.\n"
	s.edit(negative, "a variant that keeps the base's failure, and lines of Rust's echo, a variant/* line among them", func(a *archive.Archive) {
		set(base.Section(archive.Gaps).String(), fmt.Sprintf(sharedGaps, goTest("echo"), echo))(a)
		set(doubled.Section(archive.About).String(), "B1 doubles A1, and the code errs on A1 as on the base.\n")(a)
		set(doubled.In("do/out/b.txt").String(), "b1 is twice a1\n")(a)
		*a = *a.Place()
	})
	loopEdited, negativeEdited := s.merged(loop), s.merged(negative)
	s.fails(s.update("check-gaps"))
	s.sameMerged(loop, loopEdited)
	s.sameMerged(negative, negativeEdited)
	s.fails(s.normal("check-gaps"))
	s.done()
}

// testPaths returns the paths a registry records for its test of the
// given kind, suite or morphism, and name.
func (s *sandbox) testPaths(reg, kind, name string) []registry.Path {
	s.t.Helper()
	g, err := registry.Parse(s.read(reg))
	if err != nil {
		s.t.Fatal(err)
	}
	if kind == "morphism" {
		if i := slices.IndexFunc(g.Morphisms, func(l registry.Morphism) bool { return l.Name == name }); i >= 0 {
			return g.Morphisms[i].Paths
		}
	} else if i := slices.IndexFunc(g.Suites, func(c registry.Suite) bool { return c.Name == name }); i >= 0 {
		return g.Suites[i].Paths
	}
	s.t.Fatalf("%s records no %s %s", reg, kind, name)
	return nil
}

// wantPaths checks the paths a registry records for each test, by its
// kind and name, as "<kind> <name>".
func (s *sandbox) wantPaths(reg string, want map[string][]registry.Path) {
	s.t.Helper()
	for _, test := range slices.Sorted(maps.Keys(want)) {
		kind, name, _ := strings.Cut(test, " ")
		if got := s.testPaths(reg, kind, name); !reflect.DeepEqual(got, want[test]) {
			s.t.Errorf("%s records the paths of the %s as %+v, want %+v", reg, test, got, want[test])
		}
	}
}

// TestCheckPaths: a hypercase carries the path of morphisms its test's input
// passes through from the hypercase's corpus type, nearest the test first,
// and none for a test that consumes its corpus type. The update records
// a test's path from each of its corpora in its registry entry, which a
// normal run compares like a golden, and a check reads the path there, as
// the registry commits it. So a test over two corpus types has a path
// from each, and each of its hypercases the one from the hypercase's corpus type. No
// check sees a path another changed.
func TestCheckPaths(t *testing.T) {
	t.Parallel()
	s := newSandbox(t, "two-types")
	s.passes(s.update("two-types-paths"))
	s.passes(s.normal("two-types-paths"))
	const reg, findings = "testdata/hypercase/go/_top/registry.json", "testdata/hypercase/go/_top/checks/paths.txt"
	s.cat(findings)
	const want = "grid format/go: through grid-parse/go\ngrid grid-parse/go: through no morphism\nscript format/go: through parse/go\nscript parse/go: through no morphism\n"
	if got := string(s.read(findings)); got != want {
		t.Errorf("the hypercases' paths are\n%s\nwant\n%s", got, want)
	}
	if got := string(s.read("testdata/hypercase/go/_top/checks/alters-paths.txt")); got != "" {
		t.Errorf("alters-paths found %q, want nothing", got)
	}
	s.wantPaths(reg, map[string][]registry.Path{
		"suite format":        {{Corpus: "grid", Morphisms: []string{"grid-parse"}}, {Corpus: "script", Morphisms: []string{"parse"}}},
		"morphism grid-parse": {{Corpus: "grid", Morphisms: []string{}}},
		"morphism parse":      {{Corpus: "script", Morphisms: []string{}}},
	})

	// A path the registry records by hand fails a normal run, which
	// compares the registry like a golden, and the check reads it: format's
	// hypercases of a script are built through grid-parse, which has none.
	clean := s.read(reg)
	g, err := registry.Parse(clean)
	if err != nil {
		t.Fatal(err)
	}
	g.Suites[slices.IndexFunc(g.Suites, func(c registry.Suite) bool { return c.Name == "format" })].Paths[1].Morphisms = []string{"grid-parse"}
	s.write(reg, g.Marshal(), "record format's path from script as grid-parse's, by hand")
	s.fails(s.normal("two-types-paths"),
		"testdata/hypercase/go/_top/registry.json differs from what the package registers (-committed +registered):",
		"-             \"grid-parse\"\n+             \"parse\"",
		"testdata/hypercase/go/_top/checks/paths.txt, the corpus check paths's findings, differs (-golden +got):",
		"- script format/go: through parse/go\n+ script format/go: grid-parse/go has no hypercase of script/a\n+ script format/go: through grid-parse/go")
	s.write(reg, clean, "restore it")
	s.passes(s.normal("two-types-paths"))
	s.done()
}

// TestCheckPathGaps: a check that makes a page of evaluate's hypercases leaves
// out, by each hypercase's Path, a hypercase built through a morphism's hypercase that a
// gap marks, as well as a hypercase a gap marks. The gap marks the morphism's
// hypercase, whose test fails, and the morphism's product still reaches
// evaluate's hypercase, which runs on it. A gap on a test off evaluate's path
// leaves nothing out, and nor does a gap on another hypercase.
func TestCheckPathGaps(t *testing.T) {
	t.Parallel()
	s := newSandbox(t, "ladder")
	gapped := func(name string, tests ...string) {
		var gaps, fails strings.Builder
		for _, c := range tests {
			fmt.Fprintf(&gaps, "%s The script is one %s should treat otherwise. Waits on sheets#5.\n", archive.NewTestID(c, lang.Go), c)
			fails.WriteString("-- in/" + c + "/errorf --\n" + c + " treats the script wrongly\n")
		}
		s.write("testdata/script/"+name+".txtar", []byte("A script whose hypercases of "+strings.Join(tests, " and ")+" a gap marks, and whose tests fail on it.\n"+fails.String()+"-- in/evaluate/out/values.txt --\nevaluate 1\n-- gaps --\n"+gaps.String()),
			"a script whose hypercases of "+strings.Join(tests, " and ")+" a gap marks, and whose tests fail on it")
	}
	for _, c := range []string{"parse", "resolve", "evaluate", "format", "calc"} {
		gapped("gapped-"+c, c)
	}
	gapped("gapped-both", "parse", "resolve")
	s.passes(s.update("ladder-page"))
	s.passes(s.normal("ladder-page"))
	const findings = "testdata/hypercase/go/_top/checks/page.txt"
	s.cat(findings)
	const want = "script/fine: shown\n" +
		"script/gapped-both: left out, built through the known gaps of resolve/go, parse/go\n" +
		"script/gapped-calc: shown\n" +
		"script/gapped-evaluate: left out, a known gap\n" +
		"script/gapped-format: shown\n" +
		"script/gapped-parse: left out, built through the known gaps of parse/go\n" +
		"script/gapped-resolve: left out, built through the known gaps of resolve/go\n" +
		"script/noisy: shown\n"
	if got := string(s.read(findings)); got != want {
		t.Errorf("the page is\n%s\nwant\n%s", got, want)
	}
	s.done()
}

// TestCheckFailures: a check that errs or panics, or gives a finding that
// is empty or holds a newline, fails every run, and an update writes no
// findings for it. A check that finds nothing writes an empty file.
func TestCheckFailures(t *testing.T) {
	t.Parallel()
	s := newSandbox(t, "basic")
	for _, tt := range []struct{ reg, check, want string }{
		{"check-error", "fails", "the corpus check fails fails: no hypercase failed\n    The hypercases violate what the check requires. Fix the code or the corpus, or the check. An update writes no findings."},
		{"check-panic", "boom", "the corpus check boom panicked: check boom\n    Fix the check. An update writes no findings."},
		{"check-newline", "lines", "the corpus check lines gave a finding that holds a newline: \"one\\ntwo\".\n    Fix the check: a finding is one line. An update writes no findings."},
		{"check-empty", "empty", "the corpus check empty gave an empty finding.\n    Fix the check: a finding says something, on one line. An update writes no findings."},
	} {
		s.fails(s.update(tt.reg), tt.want, "--- FAIL: TestCorpus/checks/"+tt.check)
		if s.exists("testdata/hypercase/go/_top/checks/" + tt.check + ".txt") {
			t.Errorf("%s's update wrote findings", tt.reg)
		}
		s.fails(s.normal(tt.reg), tt.want)
	}
	s.passes(s.update("check-none"))
	if got := string(s.read("testdata/hypercase/go/_top/checks/none.txt")); got != "" {
		t.Errorf("none's findings are %q, want an empty file", got)
	}
	s.passes(s.normal("check-none"))
	s.done()
}

// TestCheckRefusals: a check's name follows the naming rule, and is the
// only one of its name in the package; it has a Run, and a description.
func TestCheckRefusals(t *testing.T) {
	t.Parallel()
	s := newSandbox(t, "basic")
	for _, tt := range []struct{ reg, want string }{
		{"check-bad-name", `panic: hypercase: the corpus check name "Hypercases" breaks the naming rule: lowercase ASCII letters and digits, in words joined by single hyphens, starting with a letter. Rename the check.`},
		{"check-no-run", "panic: hypercase: the corpus check idle has no Run. Give it the function that reads the hypercases and gives its findings."},
		{"check-twice", "panic: hypercase: two corpus checks are named none. Check names are unique per package; rename one."},
	} {
		r := s.normal(tt.reg)
		s.fails(r, tt.want)
		s.lacks(r, "--- ")
	}
	s.fails(s.normal("check-no-description"), "the corpus check none has no description.\nAdd one: it says what the check asserts, in prose.")
	s.done()
}
