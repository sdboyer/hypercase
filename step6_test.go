package hypercase_test

import (
	"bytes"
	"maps"
	"slices"
	"strings"
	"testing"

	"github.com/sdboyer/hypercase/archive"
)

// Step 6: corpus types and morphisms, over the ladder of
// fixtures_morphisms_test.go.

// hasSections checks an archive, merged with the files of its directory
// in the harness directories, has each section, with its bytes, and
// lacks each section whose name starts with one in lacking, but a hypercase's
// outcome, which every hypercase has, and the sections it holds: lacking
// out/evaluate/go/ says the hypercase has nothing but its outcome and what want
// names in it.
func (s *sandbox) hasSections(rel string, want map[string]string, lacking ...string) {
	s.t.Helper()
	a := s.merged(rel)
	data := a.Format()
	for name, body := range want {
		if !bytes.Contains(data, []byte("-- "+name+" --\n"+body)) {
			s.t.Errorf("%s lacks the section %s holding %q:\n%s", rel, name, body, data)
		}
	}
	for _, name := range lacking {
		for _, sec := range a.Sections {
			if _, wanted := want[sec.Name]; strings.HasPrefix(sec.Name, name) && !isOutcome(sec.Name) && !wanted {
				s.t.Errorf("%s holds %s, and shouldn't:\n%s", rel, name, data)
				break
			}
		}
	}
}

// isOutcome reports whether a section is a hypercase's outcome:
// out/<test>/<lang>/outcome, under an input's prefix.
func isOutcome(section string) bool {
	m, err := archive.ParseMember(section)
	return err == nil && m.Top() == archive.Out && m.Path() == archive.OutcomeFile
}

func TestLadder(t *testing.T) {
	t.Parallel()
	s := newSandbox(t, "ladder")
	s.passes(s.update("ladder"))
	for _, a := range []string{"fine", "stray", "loop", "both", "noisy"} {
		s.catInput("testdata/script/" + a + ".txtar")
	}
	// A morphism's hypercase records its function's error once, and its stderr.
	s.hasSections("testdata/script/stray.txtar", map[string]string{
		"out/parse/go/error.txt":  "D1: not a number or a formula: \"total\"\n",
		"out/parse/go/outcome":    "passed\nreads malformed\n",
		"out/calc/go/error.txt":   "D1: not a number or a formula: \"total\"\n",
		"out/evaluate/go/outcome": "stopped parse\n",
		"out/format/go/outcome":   "stopped parse\n",
		"out/resolve/go/outcome":  "stopped parse\n",
	}, "out/evaluate/go/", "out/format/go/", "out/resolve/go/")
	s.hasSections("testdata/script/loop.txtar", map[string]string{
		"out/resolve/go/error.txt": "A1 -> A1: cycle\n",
		"out/format/go/trail.txt":  "parse\n",
		"out/evaluate/go/outcome":  "stopped resolve\n",
		"out/parse/go/inputs":      "",
		"out/parse/go/outcome":     "passed\n",
	}, "out/evaluate/go/", "out/parse/go/")
	s.hasSections("testdata/script/both.txtar", map[string]string{"out/parse/go/error.txt": "D1: not a number\n", "out/resolve/go/outcome": "stopped parse\n"}, "out/resolve/go/")
	s.hasSections("testdata/script/noisy.txtar", map[string]string{"out/parse/go/stderr.txt": "parse: a warning\n"}, "out/parse/go/error.txt")
	// A morphism and a suite's run receive the archive's name.
	s.hasSections("testdata/script/fine.txtar", map[string]string{
		"out/parse/go/stderr.txt":     "archive: fine\n",
		"out/evaluate/go/archive.txt": "fine\n",
		"out/format/go/trail.txt":     "parse\n",
	})

	r := s.normal("ladder")
	s.passes(r)
	s.contains(r,
		"--- PASS: TestCorpus/script/stray/calc",
		"--- PASS: TestCorpus/script/stray/parse",
		"--- SKIP: TestCorpus/script/stray/evaluate",
		"script/stray: the input stopped at parse, on evaluate's path, where the morphism returned an error, so it has no product for the input, and testdata/script/stray.txtar, out/parse/error.txt, records the error.",
		"script/stray: the input stopped at parse, on format's path, where the morphism returned an error",
		"script/stray: the input stopped at parse, on resolve's path, where the morphism returned an error",
		"script/loop: the input stopped at resolve, on evaluate's path, where the morphism returned an error, so it has no product for the input, and testdata/script/loop.txtar, out/resolve/error.txt, records the error.",
		"--- PASS: TestCorpus/script/loop/format",
		"--- PASS: TestCorpus/script/loop/resolve",
		// The input stopped before it, so resolve's hypercase isn't checked for
		// the error both states.
		"script/both: the input stopped at parse, on resolve's path, where the morphism returned an error",
	)
	// The probe of a suite before which the input stopped isn't called.
	s.lacks(r, "evaluate's probe says no")
	s.done()
}

// TestHypercaseOrder: an input's hypercases run in test-name order, whatever order
// they were registered in, and each morphism's function runs once per
// input, when the first hypercase that needs its product runs.
func TestHypercaseOrder(t *testing.T) {
	t.Parallel()
	s := newSandbox(t, "ladder")
	s.passes(s.update("ladder"))
	hypercases := "--- PASS: TestCorpus/script/fine/calc\n--- PASS: TestCorpus/script/fine/evaluate\n--- PASS: TestCorpus/script/fine/format\n--- PASS: TestCorpus/script/fine/parse\n--- PASS: TestCorpus/script/fine/resolve\n"
	ran := "what ran, in order:\ncalc ran on fine\nparse ran on fine\nresolve ran on fine\nevaluate's probe ran\nevaluate ran on fine\nformat's probe ran\nformat ran on fine\n"
	for _, reg := range []string{"ladder", "ladder-shuffled"} {
		r := s.normal(reg, "-test.run=TestCorpus/script/fine/")
		s.passes(r)
		s.contains(r, ran, hypercases)
	}
	// The internal switch runs them in reverse.
	r := s.runEnv("", "ladder", []string{reverseEnv + "=1"}, "-test.run=TestCorpus/script/fine/")
	s.passes(r)
	s.contains(r, "what ran, in order:\nparse ran on fine\nresolve ran on fine\nformat's probe ran\nformat ran on fine\nevaluate's probe ran\nevaluate ran on fine\ncalc ran on fine\n",
		"--- PASS: TestCorpus/script/fine/resolve\n--- PASS: TestCorpus/script/fine/parse\n--- PASS: TestCorpus/script/fine/format\n--- PASS: TestCorpus/script/fine/evaluate\n--- PASS: TestCorpus/script/fine/calc\n")
	s.done()
}

// TestTwoOrders: the self-test corpus, updated in test-name order and in
// reverse, gives every hypercase the same bytes. A suite that changes the
// product it shares makes them differ.
func TestTwoOrders(t *testing.T) {
	t.Parallel()
	for _, fixture := range []string{"ladder", "morphism-errors", "render", "chain", "chain-past"} {
		reg := map[string]string{"ladder": "ladder", "morphism-errors": "ladder", "render": "ladder-render", "chain": "chain", "chain-past": "chain-past"}[fixture]
		forward, reverse := newSandbox(t, fixture), newSandbox(t, fixture)
		forward.update(reg)
		reverse.runEnv("", reg, []string{fixtureUpdate + "=1", reverseEnv + "=1"})
		if got, want := reverse.snapshot(), forward.snapshot(); !equalSnapshots(got, want) {
			t.Errorf("%s: the update in reverse order wrote other bytes than in test-name order", fixture)
		}
	}
	forward, reverse := newSandbox(t, "ladder"), newSandbox(t, "ladder")
	forward.update("ladder-mutate")
	reverse.runEnv("", "ladder-mutate", []string{fixtureUpdate + "=1", reverseEnv + "=1"})
	if equalSnapshots(reverse.snapshot(), forward.snapshot()) {
		t.Error("a suite that appends to the shared *Parsed should make the two orders differ")
	}
	if got := string(reverse.read("testdata/hypercase/go/_top/script/fine.hypercase/out/format/trail.txt")); got != "parse mutate\n" {
		t.Errorf("in reverse, format should see mutate's change:\n%s", got)
	}
}

func equalSnapshots(a, b map[string][]byte) bool {
	if len(a) != len(b) {
		return false
	}
	for k, v := range a {
		if w, ok := b[k]; !ok || !bytes.Equal(v, w) {
			return false
		}
	}
	return true
}

// TestMorphismErrors: a morphism's test judges its hypercase as a suite's
// does, and a hypercase before which the input stopped runs no test. The update
// writes no hypercase whose test fails or panics, but one a gap marks.
func TestMorphismErrors(t *testing.T) {
	t.Parallel()
	s := newSandbox(t, "morphism-errors")
	gapped := s.read("testdata/script/gapped.txtar")
	gappedFiles := s.filesOf("testdata/script/gapped.txtar")
	panicsGapped := s.filesOf("testdata/script/panics-gapped.txtar")
	orphan := s.filesOf("testdata/script/stopped-orphan.txtar")
	unstatedFiles, panicsFiles := s.filesOf("testdata/script/unstated.txtar"), s.filesOf("testdata/script/panics.txtar")
	unstated := "script/unstated: parse errs on a script that states nothing.\nparse: Parses the script, as its parse/ tree says.\nparse failed:\n  an error, and the input states none of malformed: A1: not a number\nFix the code or the test. An update writes nothing for this hypercase."
	quiet := "parse failed:\n  no error, and the input states one of malformed\nFix the code or the test. An update writes nothing for this hypercase."
	stoppedGap := "gaps, line 1, marks the hypercase, and the input stopped at resolve, on evaluate's path, where the morphism has no product for it, so the hypercase runs nothing.\nRemove the line, or fix the morphism or the input."
	stoppedOrphan := "out/evaluate/values.txt is recorded, and the input stopped at resolve, on evaluate's path, where the morphism has no product for it.\nIf the hypercase should run, fix the morphism or the input. If not, delete the file by hand; FIXTURE_UPDATE_GOLDEN=1 go test ./... leaves it in place."
	panics := "parse panicked: parse: boom\nFix the code. An update writes nothing for this hypercase."
	for _, update := range []bool{false, true} {
		r := s.run("", "ladder", update)
		s.fails(r, unstated, quiet, stoppedGap, stoppedOrphan, panics,
			"--- PASS: TestCorpus/script/gapped/parse",
			"--- PASS: TestCorpus/script/panics-gapped/parse",
			"script/panics: the input stopped at parse, on evaluate's path, where the morphism panicked on the input.")
		s.lacks(r, "--- FAIL: TestCorpus/script/gapped/", "--- FAIL: TestCorpus/script/panics-gapped/")
	}
	// The update writes nothing of the hypercases that fail or panic, keeps the
	// known gaps' files, and leaves the orphan of the hypercase before which
	// the input stopped in place.
	s.sameFiles("testdata/script/unstated.txtar", unstatedFiles)
	s.sameFiles("testdata/script/panics.txtar", panicsFiles)
	s.sameFiles("testdata/script/gapped.txtar", gappedFiles)
	s.sameFiles("testdata/script/panics-gapped.txtar", panicsGapped)
	s.sameFiles("testdata/script/stopped-orphan.txtar", orphan)

	// The known gap fails once its error text changes.
	s.write("testdata/script/gapped.txtar", bytes.Replace(gapped, []byte("-- in/parse/error --\nA1: wrongly an error\n"), []byte("-- in/parse/error --\nA1: wrongly an error, reworded\n"), 1), "parse's wrong error is reworded")
	for _, update := range []bool{false, true} {
		s.fails(s.run("", "ladder", update, "-test.run=TestCorpus/script/gapped/"), "gaps, line 1, marks the hypercase: \"")
	}
	s.done()
}

func TestRenderError(t *testing.T) {
	t.Parallel()
	s := newSandbox(t, "render")
	before := map[string]map[string][]byte{}
	for _, a := range []string{"render-panic", "render-nonl"} {
		before[a] = s.filesOf("testdata/script/" + a + ".txtar")
	}
	for _, update := range []bool{true, false} {
		r := s.run("", "ladder-render", update)
		s.fails(r,
			"The project's RenderError panicked on parse's error: render: boom\nFix RenderError. An update writes nothing for this hypercase.",
			"The project's RenderError returned \"rendered: A1: not a number\" for parse's error, which doesn't end with a newline.\nIts output must end with a newline: fix RenderError. An update writes nothing for this hypercase.",
			"--- PASS: TestCorpus/script/quoted/parse",
			"--- PASS: TestCorpus/script/quoted-other/parse",
			"--- PASS: TestCorpus/script/suite-error/calc")
	}
	// RenderError gets each input's own view, renders suites' errors too,
	// and never a panic's.
	s.hasSections("testdata/script/quoted.txtar", map[string]string{"out/parse/go/error.txt": "rendered: A1: not a number\n  quote: A1 holds one\n"})
	s.hasSections("testdata/script/quoted-other.txtar", map[string]string{"out/parse/go/error.txt": "rendered: A1: not a number\n  quote: A1 holds two\n"})
	s.hasSections("testdata/script/suite-error.txtar", map[string]string{
		"out/calc/go/error.txt":  "rendered: D1: not a number\n",
		"out/parse/go/error.txt": "parse: boom\n",
	})
	for a, files := range before {
		s.sameFiles("testdata/script/"+a+".txtar", files)
	}
	s.done()
}

// TestInputFault: an error that is a decl.InputFault, itself or wrapped,
// says the hypercase's input can't be judged, whether a morphism returns it
// or a suite's test writes it. The hypercase fails with a note that quotes
// the error and says to fix the input, in every run, whatever flaws the
// input states and whether or not a gap marks it, and no note of the gap.
// The project's RenderError, Codes and Positions never receive the error,
// and the test's verdict on it, as whether it states a flaw, isn't
// reported: each test here fails on an error where the input states no flaw
// it reads. Nor are the files it wrote checked, and what it wrote to stdout
// and stderr is logged. The faults T records and the test's panic are
// reported. A reason of more than one line is indented under the note's
// first. The update writes nothing for the hypercase, and the hypercases
// past the morphism stop there, for the fault. A faulted hypercase's
// committed files stay as they are, and no note names them.
func TestInputFault(t *testing.T) {
	t.Parallel()
	s := newSandbox(t, "input-fault")
	const (
		noTree   = "parse says the input can't be judged: the view has no sheet/ tree\nFix the input. An update writes nothing for this hypercase."
		twoFiles = "calc says the input can't be judged: reading the view: the view has two index files\nFix the input."
	)
	faults := map[string][]string{
		"parse-fault":  {noTree},
		"calc-fault":   {twoFiles + " An update writes nothing for this hypercase."},
		"flawed-fault": {noTree},
		"gapped-fault": {noTree},
		"noisy-fault": {
			"calc says the input can't be judged: reading the view: the view has two index files\n  and no sheet/ tree\nFix the input.",
			"The test called Has with no flaw.",
			"calc panicked too: calc panics",
		},
	}
	faulted := map[string]string{"parse-fault": "parse", "calc-fault": "calc", "flawed-fault": "parse", "gapped-fault": "parse", "noisy-fault": "calc"}
	for _, update := range []bool{true, false} {
		r := s.run("", "ladder-input-fault", update)
		for _, a := range slices.Sorted(maps.Keys(faults)) {
			s.fails(r, append([]string{"script/" + a + ": "}, faults[a]...)...)
		}
		s.lacks(r, "The project's", "received the input's fault", "failed", "gaps, line 1, marks the hypercase", "a name the framework owns")
		for _, a := range []string{"parse-fault", "flawed-fault", "gapped-fault"} {
			s.contains(r, "script/"+a+": the input stopped at parse, on evaluate's path, where the morphism says the input can't be judged, so it has no product for the input.")
		}
		s.contains(r, "--- PASS: TestCorpus/script/parse-fault/calc", "--- PASS: TestCorpus/script/flawed-fault/calc", "--- PASS: TestCorpus/script/calc-fault/parse", "stack of the panic:", "calc wrote to stdout:", "read the view", "calc wrote to stderr:", "found index.txt and index.csv")
	}
	// The update wrote nothing for the faulted hypercases, and the rest as
	// on any input: the hypercases past parse stopped there.
	for _, a := range slices.Sorted(maps.Keys(faulted)) {
		rel := "testdata/script/" + a + ".txtar"
		s.catInput(rel)
		for _, sec := range s.merged(rel).Sections {
			if strings.HasPrefix(sec.Name, "out/"+faulted[a]+"/") {
				t.Errorf("%s holds %s, which the update should not write", rel, sec.Name)
			}
		}
	}
	s.hasSections("testdata/script/gapped-fault.txtar", map[string]string{
		"gaps":                    "parse/go A view with no sheet/ tree can't be judged. Waits on sheets#6.\n",
		"out/evaluate/go/outcome": "stopped parse\n",
	})

	// Files committed from before the fault stay, and no note names them:
	// once the input is fixed, the hypercase is judged against them. The
	// hypercases past parse stop for the fault, not for the committed
	// error.
	const parseFault = "testdata/script/parse-fault.txtar"
	s.edit(parseFault, "commit an outcome for parse's hypercase, as a run before the fault wrote it", insert("out/parse/go/outcome", "passed\n", ""))
	s.edit(parseFault, "commit an error for parse's hypercase, as a run before the fault wrote it", insert("out/parse/go/error.txt", "A1: unexpected \"-\"\n", ""))
	before := s.filesOf(parseFault)
	for _, update := range []bool{false, true} {
		r := s.run("", "ladder-input-fault", update)
		s.fails(r, "script/parse-fault: parse finds no tree it reads, which no flaw states.", noTree)
		s.contains(r, "script/parse-fault: the input stopped at parse, on evaluate's path, where the morphism says the input can't be judged, so it has no product for the input.")
		s.lacks(r, "out/parse/outcome", "out/parse/error.txt", "records the error")
	}
	s.sameFiles(parseFault, before)
	s.done()
}

// TestInputFaultVariants: a base's variant/* line marks a hand-written
// variant's hypercase by how it fails, which a variant whose input can't be
// judged doesn't tell. Where the line marks no hypercase, and some variant
// says its input can't be judged, the line's note says so, and advises
// fixing those inputs before removing the line. A variant whose own gaps
// mark the hypercase doesn't count: the line can't mark it. A variant that
// fails otherwise, beside a base whose input can't be judged, is told the
// failure the base commits, as where the base's hypercase ran nothing.
func TestInputFaultVariants(t *testing.T) {
	t.Parallel()
	s := newSandbox(t, "input-fault")
	const shared = "testdata/script/shared.txtar"
	only := "-test.run=TestCorpus/script/shared/"
	s.write(shared, []byte(`calc errs on A1, which the input doesn't state, and its variants share the gap.
-- in/calc/error --
A1: unexpected "-"
-- gaps --
calc/go A negative number is valid. Waits on sheets#3.
variant/* calc/go A negative number is valid. Waits on sheets#3.
-- variant/unread/about --
calc can't judge the variant, whose view has two index files.
-- variant/unread/delete --
calc/error
-- variant/unread/in/calc/input-fault --
the view has two index files
`), "a base whose gap its variant would share, if calc could judge it")
	const faultedVariant = "and it marks none: no hand-written variant's hypercase of calc/go that the variant's own gaps don't mark fails with the base's failure, and some say their input can't be judged."
	r := s.update("ladder-input-fault", only)
	s.fails(r, "calc says the input can't be judged: reading the view: the view has two index files",
		faultedVariant, "Fix those variants' inputs. If no variant shares the base's gap then, remove the line.")
	s.lacks(r, "If no variant shares the base's gap, remove the line.")

	s.edit(shared, "the base's input can't be judged now, and a new variant errs otherwise", func(a *archive.Archive) {
		drop("in/calc/error")(a)
		insert("in/calc/input-fault", "the view has no sheet/ tree\n", "gaps")(a)
		drop("variant/unread/delete")(a)
		insert("variant/tripled/about", "B1 triples A1, and calc errs on B1, not as the base did.\n", "variant/unread/")(a)
		insert("variant/tripled/delete", "calc/input-fault\n", "variant/unread/")(a)
		insert("variant/tripled/in/calc/error", "B1: unexpected \"*\"\n", "variant/unread/")(a)
	})
	for _, update := range []bool{true, false} {
		r := s.run("", "ladder-input-fault", update, only)
		s.fails(r, "calc says the input can't be judged: reading the view: the view has no sheet/ tree",
			"gaps, line 2, marks the hypercase where it fails with the base's failure, which is:",
			"Fix the code or the test, or give the variant a gap of its own.",
			faultedVariant)
	}
	s.catInput(shared)
	for _, sec := range s.merged(shared).Sections {
		if strings.HasPrefix(sec.Name, "variant/unread/out/calc/") || strings.HasPrefix(sec.Name, "variant/tripled/out/calc/") {
			t.Errorf("%s holds %s, which the update should not write", shared, sec.Name)
		}
	}

	s.edit(shared, "a gap of unread's own marks its hypercase of calc", insert("variant/unread/gaps", "calc/go A view with two index files can't be judged. Waits on sheets#7.\n", "variant/unread/in/"))
	r = s.run("", "ladder-input-fault", false, only)
	s.fails(r, "and it marks none: no hand-written variant's hypercase of calc/go that the variant's own gaps don't mark fails with the base's failure.",
		"If no variant shares the base's gap, remove the line.")
	s.lacks(r, "some say their input can't be judged")
	s.done()
}

// TestInputFaultStoppedVariant: a hand-written variant whose hypercase of a
// base's variant/* line stops past a value morphism that says the
// variant's input can't be judged counts as any stopped hypercase, and the
// line's note advises removing the line, where fixing the input may let
// the line mark the hypercase (#333). This records today's note.
func TestInputFaultStoppedVariant(t *testing.T) {
	t.Parallel()
	s := newSandbox(t, "input-fault")
	const stalled = "testdata/script/stalled.txtar"
	s.write(stalled, []byte(`evaluate fails on A1, and its variant would share the gap, if parse could judge it.
-- in/evaluate/errorf --
A1 is negative
-- gaps --
evaluate/go A negative number is valid. Waits on sheets#3.
variant/* evaluate/go A negative number is valid. Waits on sheets#3.
-- variant/unparsed/about --
parse can't judge the variant, whose view has no sheet/ tree, so evaluate stops at parse.
-- variant/unparsed/in/parse/input-fault --
the view has no sheet/ tree
`), "a base whose gap its variant would share, if parse could judge it")
	r := s.update("ladder-input-fault", "-test.run=TestCorpus/script/stalled/")
	s.fails(r, "parse says the input can't be judged: the view has no sheet/ tree",
		"and it marks none: no hand-written variant's hypercase of evaluate/go that the variant's own gaps don't mark fails with the base's failure.",
		"If no variant shares the base's gap, remove the line.")
	s.done()
}

// TestInputFaultSharedGap: a base's run that says its input can't be judged
// tells nothing of how its hypercase fails, so a variant/* line of its gaps
// marks each hand-written variant's hypercase by the failure the base
// commits, as where the base's hypercase ran nothing. Where the base
// commits none, the line's note, and the variant's, say that its input
// can't be judged.
func TestInputFaultSharedGap(t *testing.T) {
	t.Parallel()
	s := newSandbox(t, "input-fault")
	const shared = "testdata/script/shared.txtar"
	only := "-test.run=TestCorpus/script/shared/"
	s.write(shared, []byte(`calc errs on A1, which the input doesn't state, and its variant shares the gap.
-- in/calc/error --
A1: unexpected "-"
-- gaps --
calc/go A negative number is valid. Waits on sheets#3.
variant/* calc/go A negative number is valid. Waits on sheets#3.
-- variant/doubled/about --
B1 doubles A1, and calc errs on A1 as on the base.
-- variant/doubled/in/calc/out/b.txt --
b1 is twice a1
`), "a base whose gap its variant shares")
	s.passes(s.update("ladder-input-fault", only))
	s.edit(shared, "the base's input can't be judged now, and doubled errs as the base did", func(a *archive.Archive) {
		drop("in/calc/error")(a)
		insert("in/calc/input-fault", "the view has no sheet/ tree\n", "gaps")(a)
		insert("variant/doubled/delete", "calc/input-fault\n", "variant/doubled/in/")(a)
		insert("variant/doubled/in/calc/error", "A1: unexpected \"-\"\n", "variant/doubled/in/")(a)
	})
	before := s.filesOf(shared)
	for _, update := range []bool{false, true} {
		r := s.run("", "ladder-input-fault", update, only)
		s.fails(r, "calc says the input can't be judged: reading the view: the view has no sheet/ tree")
		s.contains(r, "--- PASS: TestCorpus/script/shared/variant/doubled/calc")
		s.lacks(r, "the base's failure")
	}
	s.sameFiles(shared, before)

	// With no committed failure, the base's faulted hypercase has none for
	// the variant/* line to match, and the line's note says why.
	s.edit(shared, "remove the base's committed failure, as though its input never could be judged", drop("out/calc/go/failure"))
	before = s.filesOf(shared)
	for _, update := range []bool{false, true} {
		r := s.run("", "ladder-input-fault", update, only)
		s.fails(r, "calc says the input can't be judged: reading the view: the view has no sheet/ tree",
			"and it marks none: the base's hypercase of calc/go says its input can't be judged, and commits no failure.",
			"Fix the base's input, or remove the line.",
			"gaps, line 2, marks the hypercase where it fails with the base's failure, and the base's hypercase says its input can't be judged, and commits none.",
			"Fix the base's input, or give the variant a gap of its own.")
		s.lacks(r, "ran nothing", "the base's hypercase has none")
	}
	s.sameFiles(shared, before)
	s.done()
}

// TestPaths: there is exactly one path to each type a test consumes, or
// the run fails before any hypercase runs.
func TestPaths(t *testing.T) {
	t.Parallel()
	s := newSandbox(t, "ladder")
	twoPaths := "from the corpus type hypercase_test.Script, of testdata/script/, *hypercase_test.Graph, which the suite evaluate consumes, is reached by 2 paths:\n  hypercase_test.Script → direct → *hypercase_test.Graph\n  hypercase_test.Script → parse → *hypercase_test.Parsed → resolve → *hypercase_test.Graph\nThere must be exactly one path to each type a test consumes. Remove a morphism, or give the paths distinct product types."
	for _, reg := range []string{"two-paths", "split"} {
		r := s.normal(reg)
		s.fails(r, twoPaths, "No test runs until each type a test consumes is reached by one path.")
		s.lacks(r, "--- PASS: TestCorpus/")
	}
	s.passes(s.update("split-second"))
	// Under ladder, the input stops before the hypercases of evaluate that
	// direct let run, so their inputs files are orphans, for a person to
	// delete.
	for _, a := range []string{"both", "loop"} {
		s.edit("testdata/script/"+a+".txtar", "delete the inputs of evaluate's hypercase, before which the input stops under ladder", drop("out/evaluate/go/inputs"))
	}
	s.passes(s.update("ladder"))
	r := s.normal("cycle")
	s.fails(r, "*hypercase_test.Graph, which the morphism back and the suite evaluate consume, is reached through the cycle resolve, back, so by more than one path:\n  hypercase_test.Script → parse → *hypercase_test.Parsed → resolve → *hypercase_test.Graph")
	s.lacks(r, "--- PASS: TestCorpus/")
	s.fails(s.normal("unreached"), "the suite evaluate consumes *hypercase_test.Graph, which no registered corpus type reaches.\nRegister the morphism that produces it, or the corpus type.")
	s.fails(s.normal("fs-morphism"), "the morphism parse-raw consumes fs.FS, which no corpus type is. A morphism consumes a corpus type, for the raw trees, or a stage another morphism reaches; only a suite runs over the raw input view, by naming a Corpus.\nDeclare a decl.Type for the archives' directory, and consume it.")
	s.done()
}

// TestTwoCorpusTypes: two corpus types may each reach one type by a path
// of their own, and a suite over it runs over both directories.
func TestTwoCorpusTypes(t *testing.T) {
	t.Parallel()
	s := newSandbox(t, "two-types")
	s.passes(s.update("two-types"))
	r := s.normal("two-types")
	s.passes(r)
	s.contains(r, "--- PASS: TestCorpus/grid/b/format", "--- PASS: TestCorpus/grid/b/grid-parse", "--- PASS: TestCorpus/script/a/format", "--- PASS: TestCorpus/script/a/parse")
	s.hasSections("testdata/grid/b.txtar", map[string]string{"out/format/go/trail.txt": "grid-parse\n"})
	s.cat("testdata/hypercase/go/_top/registry.json")
	s.done()
}

// TestMorphismNoProduct: a morphism that returns no product and no error
// fails at its own hypercase, and the input stops there, before the tests over
// its product, whose type is an interface: a suite with a probe, and a
// morphism. Its hypercase fails whether or not a gap marks it: it has no
// outcome, so no verdict to mark.
func TestMorphismNoProduct(t *testing.T) {
	t.Parallel()
	s := newSandbox(t, "no-product")
	none := s.filesOf("testdata/script/none.txtar")
	marked := s.filesOf("testdata/script/marked.txtar")
	const noProduct = "pick: Picks the script's view, as its pick/ tree says.\npick returned no product and no error, so the hypercase has no outcome.\nFix the morphism: it returns its product, or an error that says why the input has none. An update writes nothing for this hypercase."
	want := []string{
		"script/none: pick returns no product.\n" + noProduct,
		"script/marked: pick returns no product, and a gap marks its hypercase.\n" + noProduct,
		"--- FAIL: TestCorpus/script/marked/pick",
		"--- SKIP: TestCorpus/script/marked/walk",
		"script/none: the input stopped at pick, on walk's path, where the morphism has no product for the input: it returned no product and no error.",
		"script/none: the input stopped at pick, on unpick's path, where the morphism has no product for the input: it returned no product and no error.",
		"script/none: the input stopped at pick, on format's path, where the morphism has no product for the input: it returned no product and no error.",
		"--- FAIL: TestCorpus/script/none/pick",
		"--- SKIP: TestCorpus/script/none/walk",
		"--- SKIP: TestCorpus/script/none/unpick",
		"--- SKIP: TestCorpus/script/none/format",
		"--- PASS: TestCorpus/script/some/walk",
		"--- PASS: TestCorpus/script/some/format",
	}
	s.fails(s.normal("picked"), want...)
	s.fails(s.update("picked"), want...)
	s.sameFiles("testdata/script/none.txtar", none)
	s.sameFiles("testdata/script/marked.txtar", marked)

	// A committed file makes the marked hypercase a known gap, and it fails the
	// same.
	s.edit("testdata/script/marked.txtar", "commit an outcome for the marked hypercase", insert("out/pick/go/outcome", "passed\n", "out/unpick/go/"))
	marked = s.filesOf("testdata/script/marked.txtar")
	for _, update := range []bool{false, true} {
		r := s.run(".", "picked", update)
		s.fails(r, "script/marked: pick returns no product, and a gap marks its hypercase.\n"+noProduct)
		s.lacks(r, "marks the hypercase: \"", "out/pick/outcome is")
	}
	s.sameFiles("testdata/script/marked.txtar", marked)
	s.done()
}

// TestMorphismWriteFile: a value morphism writes files with WriteFile, a
// rendering of its product among them, as a suite's test does: they are its
// hypercase's, under out/<morphism>/<lang>/, its Outputs declare them, and a
// normal run compares each with its golden, apart from the product the
// tests past it read.
func TestMorphismWriteFile(t *testing.T) {
	t.Parallel()
	s := newSandbox(t, "ladder")
	const fine = "testdata/script/fine.txtar"
	s.passes(s.update("ladder"))
	s.edit(fine, "parse writes a rendering", insert("in/parse/write/render/trail", "parsed\n", "out/"))
	s.fails(s.normal("ladder"), "out/parse/render/trail is not declared.\nDeclare it in parse's Outputs, with a description, or fix the code.")
	s.passes(s.update("ladder-writes"))
	s.hasSections(fine, map[string]string{
		"out/parse/go/render/trail": "parsed\n",
		"out/parse/go/inputs":       "render/trail\n  in/parse/write/render/trail\n",
		"out/parse/go/outcome":      "passed\n",
	})
	s.passes(s.normal("ladder-writes"))
	s.edit(fine, "parse writes another rendering", set("in/parse/write/render/trail", "reparsed\n"))
	r := s.normal("ladder-writes")
	s.fails(r, "--- FAIL: TestCorpus/script/fine/parse", "out/parse/render/trail differs (-golden +got):\n- parsed\n+ reparsed")
	s.contains(r, "--- PASS: TestCorpus/script/fine/format", "--- PASS: TestCorpus/script/fine/evaluate")
	s.done()
}

// TestMorphismFatal: a morphism whose Run ends through t.Fatal returns no
// product and no error, a fault of its hypercase, whose message quotes what the
// morphism said. An update writes nothing for the hypercase, and the input
// stops at the morphism for the hypercases past it. t.Fatal ends the run as
// testing.T's does, so a recover in the code under test doesn't stop it. A
// runtime.Goexit that T didn't make, as the testing.TB T embeds makes on
// FailNow, ends the morphism's run alone, as t.Fatal does, and a failure
// with no message before it is said.
func TestMorphismFatal(t *testing.T) {
	t.Parallel()
	s := newSandbox(t, "ladder")
	const fine = "testdata/script/fine.txtar"
	s.passes(s.update("ladder"))
	s.edit(fine, "parse ends its run through t.Fatal", insert("in/parse/fatal", "can't read the script\n", "out/"))
	const fault = "parse ended its run through FailNow, as t.Fatal does, so it returned no product and no error. It failed:\n  can't read the script\nFix the morphism: it returns its product, or an error that says why the input has none. An update writes nothing for this hypercase."
	s.fails(s.update("ladder"), "--- FAIL: TestCorpus/script/fine/parse", fault)
	s.hasSections(fine, map[string]string{
		"out/parse/go/outcome":   "passed\n",
		"out/format/go/outcome":  "stopped parse\n",
		"out/resolve/go/outcome": "stopped parse\n",
	})
	s.fails(s.normal("ladder"), "--- FAIL: TestCorpus/script/fine/parse", fault)
	s.edit(fine, "parse calls t.Fatal under a recover", func(a *archive.Archive) {
		drop("in/parse/fatal")(a)
		insert("in/parse/recover-fatal", "can't read the script\n", "out/")(a)
	})
	s.fails(s.normal("ladder"), "--- FAIL: TestCorpus/script/fine/parse", fault)
	s.edit(fine, "parse calls runtime.Goexit", func(a *archive.Archive) {
		drop("in/parse/recover-fatal")(a)
		insert("in/parse/goexit", "yes\n", "out/")(a)
	})
	r := s.normal("ladder")
	s.fails(r, "--- FAIL: TestCorpus/script/fine/parse", "parse ended its run through a runtime.Goexit that T didn't make, as t.TB.FailNow and t.TB.SkipNow make, so it returned no product and no error.\nFix the morphism: it returns its product, or an error that says why the input has none. An update writes nothing for this hypercase.")
	s.contains(r, "--- PASS: TestCorpus/script/noisy/parse")
	// A morphism that fails with no message, then ends through one, says
	// it failed.
	s.edit(fine, "parse fails with no message, then calls runtime.Goexit", insert("in/parse/fail", "yes\n", "out/"))
	s.fails(s.normal("ladder"), "--- FAIL: TestCorpus/script/fine/parse", "parse ended its run through a runtime.Goexit that T didn't make, as t.TB.FailNow and t.TB.SkipNow make, so it returned no product and no error. It failed, with no message.\nFix the morphism: it returns its product, or an error that says why the input has none. An update writes nothing for this hypercase.")
	// FailNow with no message is one fault: the failure it records is the
	// fault's.
	s.edit(fine, "parse calls t.FailNow", func(a *archive.Archive) {
		drop("in/parse/goexit")(a)
		drop("in/parse/fail")(a)
		insert("in/parse/failnow", "yes\n", "out/")(a)
	})
	r = s.normal("ladder")
	s.fails(r, "--- FAIL: TestCorpus/script/fine/parse", "parse ended its run through FailNow, as t.Fatal does, so it returned no product and no error.\nFix the morphism: it returns its product, or an error that says why the input has none. An update writes nothing for this hypercase.")
	s.lacks(r, "parse failed too")
	s.done()
}

// TestMorphismCleanup: a morphism's cleanups run when its input's Go test
// ends, once every hypercase past the morphism has read its product, with its
// Context, the input's Go test's, canceled just before. They come after the
// morphism's verdict, so a failure from one panics, and says so. The panic
// fails the input's Go test, which reports it, and the other inputs run on.
func TestMorphismCleanup(t *testing.T) {
	t.Parallel()
	s := newSandbox(t, "ladder")
	const fine = "testdata/script/fine.txtar"
	s.edit(fine, "parse registers a cleanup", insert("in/parse/cleanup", "yes\n", "out/"))
	r := s.update("ladder")
	s.fails(r, "--- FAIL: TestCorpus/script/fine\n", "A cleanup of the morphism parse on fine panicked: hypercase: a failure came on the T of parse on fine after its run returned. Wait for the goroutines the run starts before it returns. A morphism's cleanups run when its input's Go test ends, after the morphism's verdict, so they call nothing of T's that writes.", "--- PASS: TestCorpus/script/fine/format", "--- PASS: TestCorpus/script/noisy/parse")
	s.contains(r, "calc ran on fine\nparse ran on fine\nparse's context in its run on fine: <nil>\nresolve ran on fine\nevaluate's probe ran\nevaluate ran on fine\nformat's probe ran\nformat ran on fine\nparse's cleanup ran on fine, its context: context canceled\ncalc ran on loop\n")
	s.done()
}

// TestMorphismTMisuse: a morphism's error is the one its Run returns, and
// a morphism writes no stdout.txt, so a morphism that calls WriteError or
// Stdout misuses T, a fault of its hypercase. The update writes nothing for the
// hypercase, and the input stops at the morphism for the hypercases past it.
func TestMorphismTMisuse(t *testing.T) {
	t.Parallel()
	s := newSandbox(t, "ladder")
	misuses := []struct{ name, instruction, want string }{
		{"write-error", "-- in/parse/write-error --\nA1: unexpected \"-\"\n", "The morphism parse called WriteError, and a morphism's error is the one its Run returns.\nFix the morphism. An update writes nothing for this hypercase."},
		{"stdout", "-- in/parse/stdout --\nparsed\n", "The morphism parse called Stdout, and a morphism writes no stdout.txt.\nFix the morphism: what it writes to Stderr is its stderr.txt. An update writes nothing for this hypercase."},
	}
	var want []string
	for _, m := range misuses {
		s.write("testdata/script/"+m.name+".txtar", []byte("A morphism that misuses T: "+m.name+".\n"+m.instruction), "a hypercase whose morphism misuses T")
		want = append(want, "--- FAIL: TestCorpus/script/"+m.name+"/parse", m.want)
	}
	s.fails(s.update("ladder"), want...)
	for _, m := range misuses {
		s.hasSections("testdata/script/"+m.name+".txtar", nil, "out/parse/go/")
		if _, ok := s.merged("testdata/script/" + m.name + ".txtar").Section("out/parse/go/outcome"); ok {
			t.Errorf("the update wrote parse's outcome for %s, whose morphism misuses T", m.name)
		}
	}
	s.fails(s.normal("ladder"), want...)
	s.done()
}

func TestMorphismRefusals(t *testing.T) {
	t.Parallel()
	s := newSandbox(t, "ladder")
	for _, tt := range []struct{ reg, want string }{
		{"fs-product", "panic: hypercase: the morphism copy is a hypercase.Morphism, and its product, hypercase_test.Other, is shaped as a corpus type, whose input view is files. Declare it as a hypercase.FileMorphism, whose Run makes the product's files, or make the product a stage, a type that isn't a named fs.FS wrapper."},
		{"morphism-no-run", "panic: hypercase: the morphism parse has no Run. Give it the function that makes its product."},
		{"morphism-stdout", "panic: hypercase: the morphism parse declares the output stdout.txt, which a morphism never writes: what it writes to t.Stderr is its stderr.txt. Remove the declaration."},
		{"morphism-via", `panic: hypercase: the morphism import declares an output with the pattern "via/import/parse/*", under via/, where an inputs file names a file morphism's product. Declare the output outside via/.`},
		{"morphism-bad-name", `panic: hypercase: the morphism name "Parse" breaks the naming rule`},
		{"checks-dir", "panic: hypercase: the corpus type hypercase_test.Script declares the directory checks, a name reserved for corpus checks' findings. Name another directory."},
		{"hypercase-dir", "panic: hypercase: the corpus type hypercase_test.Script declares the directory hypercase, a name reserved for the repository's registries. Name another directory."},
		{"type-twice", "panic: hypercase: the corpus type hypercase_test.Script is registered twice. Register it once."},
		{"type-two-dirs", "panic: hypercase: the corpus type hypercase_test.Script is declared twice, with the directories script and grid. A corpus type has one directory; register one declaration."},
		{"dir-twice", "panic: hypercase: two corpus types declare the directory script: hypercase_test.Script and hypercase_test.Grid. An archive's directory gives its type; declare another directory for one of them."},
		{"dir-twice-calls", "panic: hypercase: two corpus types declare the directory script: hypercase_test.Script and hypercase_test.Grid."},
		{"morphism-suite-name", "panic: hypercase: two tests are named parse: the morphism parse, from hypercase_test.Script to *hypercase_test.Parsed, and the suite parse, over hypercase_test.Script. Test names are unique; rename one."},
		{"morphism-suite-name-calls", "panic: hypercase: two tests are named parse: the suite parse, over hypercase_test.Script, and the morphism parse, from hypercase_test.Script to *hypercase_test.Parsed. Test names are unique; rename one."},
		{"two-morphisms-name", "panic: hypercase: two tests are named parse: the morphism parse, from hypercase_test.Script to *hypercase_test.Parsed, and the morphism parse, from hypercase_test.Grid to *hypercase_test.Parsed. Test names are unique; rename one."},
		{"own-and-use", "panic: hypercase: the morphism parse is given to both hypercase.Own and hypercase.Use. A package owns a morphism, or only uses it: pass it to one."},
		{"own-and-use-calls", "panic: hypercase: the morphism parse is given to both hypercase.Own and hypercase.Use."},
		{"bare-morphism", "panic: hypercase: Register was given the morphism parse. Pass it to hypercase.Own, in the package that owns its test, or to hypercase.Use, in a package that only reads its product."},
		{"use-suite", "panic: hypercase: hypercase.Use was given the suite calc. It takes morphisms only: a package runs only its own suites. Register the suite, or give it to hypercase.Own, in the package that runs it."},
		{"own-other", "panic: hypercase: hypercase.Own was given a decl.Flaw. It takes the tests the package owns, hypercase.Suite, hypercase.Morphism and hypercase.FileMorphism values, the perturbations it owns, decl.Perturbation values, and the corpus checks, hypotheses and cross-checks it owns, hypercase.Check, hypercase.Hypothesis and hypercase.CrossCheck values."},
	} {
		r := s.normal(tt.reg)
		s.fails(r, tt.want)
		s.lacks(r, "--- ")
	}
	// A pattern that matches stdout.txt among others, as one for the
	// morphism's renderings does, is accepted.
	s.lacks(s.normal("morphism-txt"), "panic: hypercase")
	s.done()
}

// TestMorphismRelations: a morphism's test that no archive reaches is no
// failure; a suite's is. A morphism's test that asks Has of a flaw the
// package doesn't register fails each hypercase it runs on, and one registered
// in a later Register call is found.
func TestMorphismRelations(t *testing.T) {
	t.Parallel()
	s := newSandbox(t, "no-archive")
	s.passes(s.normal("morphism-only"))
	s.fails(s.update("calc-only"), "the suite calc applies to no input: its corpus, testdata/script/, holds no archive whose hypercases run.")
	s.cat("testdata/hypercase/go/_top/registry.json")
	s.write("testdata/script/fine.txtar", []byte("A script parse reads.\n"), "an archive parse runs on")
	s.passes(s.update("morphism-only"))
	s.fails(s.normal("morphism-reads-unregistered"), "--- FAIL: TestCorpus/script/fine/parse", "The test called Has with the flaw malformed, and the package registers no flaw of that name.\nRegister the flaw, or fix the test.")
	s.passes(s.normal("morphism-reads-later"))
	s.done()
}

func TestMorphismDescriptions(t *testing.T) {
	t.Parallel()
	s := newSandbox(t, "ladder")
	want := []string{
		"the corpus type hypercase_test.Script, of testdata/script/, has no description.\nAdd one: it says what the type's inputs are, in prose.",
		"the morphism parse has no description.\nAdd one: it says what the morphism does, in prose.",
		"the morphism parse declares the output error.txt with no description.\nAdd one: it says what the files hold, in prose.",
	}
	s.fails(s.normal("morphism-nodesc"), want...)
	// An update fails too, and still writes the outputs.
	s.fails(s.update("morphism-nodesc"), want...)
	s.hasSections("testdata/script/stray.txtar", map[string]string{"out/parse/go/error.txt": "D1: not a number or a formula: \"total\"\n"})
	s.done()
}

// TestParamsReserved: an archive with an in/params/ tree is a problem of
// the archive itself.
func TestParamsReserved(t *testing.T) {
	t.Parallel()
	s := newSandbox(t, "params")
	r := s.normal("calc-only")
	s.fails(r, "testdata/script/params.txtar has problems of form, so no test runs on it, and no update writes its files:\n  in/params/x: the tree name params is reserved: a test's parameters are fixed in Go, or derived from the archive's name, and an archive carries none\nFix the archive by hand.",
		"--- PASS: TestCorpus/script/fine/calc")
	s.lacks(r, "TestCorpus/script/params/")
	s.done()
}
