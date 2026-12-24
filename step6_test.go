package hypercase_test

import (
	"bytes"
	"strings"
	"testing"

	"github.com/sdboyer/hypercase/archive"
)

// Step 6: corpus types and converters, over the ladder of
// fixtures_converters_test.go.

// hasSections checks an archive holds each section, with its bytes, and
// lacks each section whose name starts with one in lacking, but a case's
// outcome, which every case has, and the sections it holds: lacking
// out/evaluate/go/ says the case has nothing but its outcome and what want
// names in it.
func (s *sandbox) hasSections(rel string, want map[string]string, lacking ...string) {
	s.t.Helper()
	data := s.read(rel)
	for name, body := range want {
		if !bytes.Contains(data, []byte("-- "+name+" --\n"+body)) {
			s.t.Errorf("%s lacks the section %s holding %q:\n%s", rel, name, body, data)
		}
	}
	for _, name := range lacking {
		for _, sec := range archive.Parse(data).Sections {
			if _, wanted := want[sec.Name]; strings.HasPrefix(sec.Name, name) && !isOutcome(sec.Name) && !wanted {
				s.t.Errorf("%s holds %s, and shouldn't:\n%s", rel, name, data)
				break
			}
		}
	}
}

// isOutcome reports whether a section is a case's outcome:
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
		s.cat("testdata/script/" + a + ".txtar")
	}
	// A converter's case records its function's error once, and its stderr.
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
	// A converter and a suite's run receive the archive's name.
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
		"script/stray: converting stopped at parse, on evaluate's path, where the converter returned an error, so it has no product for the input, and testdata/script/stray.txtar, out/parse/go/error.txt, records the error.",
		"script/stray: converting stopped at parse, on format's path, where the converter returned an error",
		"script/stray: converting stopped at parse, on resolve's path, where the converter returned an error",
		"script/loop: converting stopped at resolve, on evaluate's path, where the converter returned an error, so it has no product for the input, and testdata/script/loop.txtar, out/resolve/go/error.txt, records the error.",
		"--- PASS: TestCorpus/script/loop/format",
		"--- PASS: TestCorpus/script/loop/resolve",
		// Converting stopped before it, so resolve's case isn't checked for
		// the error both states.
		"script/both: converting stopped at parse, on resolve's path, where the converter returned an error",
	)
	// The probe of a suite before which converting stopped isn't called.
	s.lacks(r, "evaluate's probe says no")
	s.done()
}

// TestCaseOrder: an input's cases run in test-name order, whatever order
// they were registered in, and each converter's function runs once per
// input, when the first case that needs its product runs.
func TestCaseOrder(t *testing.T) {
	t.Parallel()
	s := newSandbox(t, "ladder")
	s.passes(s.update("ladder"))
	cases := "--- PASS: TestCorpus/script/fine/calc\n--- PASS: TestCorpus/script/fine/evaluate\n--- PASS: TestCorpus/script/fine/format\n--- PASS: TestCorpus/script/fine/parse\n--- PASS: TestCorpus/script/fine/resolve\n"
	ran := "what ran, in order:\ncalc ran on fine\nparse ran on fine\nresolve ran on fine\nevaluate's probe ran\nevaluate ran on fine\nformat's probe ran\nformat ran on fine\n"
	for _, reg := range []string{"ladder", "ladder-shuffled"} {
		r := s.normal(reg, "-test.run=TestCorpus/script/fine/")
		s.passes(r)
		s.contains(r, ran, cases)
	}
	// The internal switch runs them in reverse.
	r := s.runEnv("", "ladder", []string{reverseEnv + "=1"}, "-test.run=TestCorpus/script/fine/")
	s.passes(r)
	s.contains(r, "what ran, in order:\nparse ran on fine\nresolve ran on fine\nformat's probe ran\nformat ran on fine\nevaluate's probe ran\nevaluate ran on fine\ncalc ran on fine\n",
		"--- PASS: TestCorpus/script/fine/resolve\n--- PASS: TestCorpus/script/fine/parse\n--- PASS: TestCorpus/script/fine/format\n--- PASS: TestCorpus/script/fine/evaluate\n--- PASS: TestCorpus/script/fine/calc\n")
	s.done()
}

// TestTwoOrders: the self-test corpus, updated in test-name order and in
// reverse, gives every case the same bytes. A suite that changes the
// product it shares makes them differ.
func TestTwoOrders(t *testing.T) {
	t.Parallel()
	for _, fixture := range []string{"ladder", "converter-errors", "render", "chain", "chain-past"} {
		reg := map[string]string{"ladder": "ladder", "converter-errors": "ladder", "render": "ladder-render", "chain": "chain", "chain-past": "chain-past"}[fixture]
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
	if got := string(reverse.read("testdata/script/fine.txtar")); !strings.Contains(got, "-- out/format/go/trail.txt --\nparse mutate\n") {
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

// TestConverterErrors: a converter's test judges its case as a suite's
// does, and a case before which converting stopped runs no test. The update
// writes no case whose test fails or panics, but one a gap marks.
func TestConverterErrors(t *testing.T) {
	t.Parallel()
	s := newSandbox(t, "converter-errors")
	gapped := s.read("testdata/script/gapped.txtar")
	panicsGapped := s.read("testdata/script/panics-gapped.txtar")
	orphan := s.read("testdata/script/stopped-orphan.txtar")
	unstatedArchive, panicsArchive := s.read("testdata/script/unstated.txtar"), s.read("testdata/script/panics.txtar")
	unstated := "script/unstated: parse errs on a script that states nothing.\nparse: Parses the script, as its parse/ tree says.\nparse failed:\n  an error, and the input states none of malformed: A1: not a number\nFix the code or the test. An update writes nothing for this case."
	quiet := "parse failed:\n  no error, and the input states one of malformed\nFix the code or the test. An update writes nothing for this case."
	stoppedGap := "gaps, line 1, marks the case, and converting stopped at resolve, on evaluate's path, where the converter has no product for the input, so the case runs nothing.\nRemove the line, or fix the converter or the input."
	stoppedOrphan := "out/evaluate/go/values.txt is recorded, and converting stopped at resolve, on evaluate's path, where the converter has no product for the input.\nIf the case should run, fix the converter or the input. If not, delete the section by hand; FIXTURE_UPDATE_GOLDEN=1 go test ./... leaves it in place."
	panics := "parse panicked: parse: boom\nFix the code. An update writes nothing for this case."
	for _, update := range []bool{false, true} {
		r := s.run("", "ladder", update)
		s.fails(r, unstated, quiet, stoppedGap, stoppedOrphan, panics,
			"--- PASS: TestCorpus/script/gapped/parse",
			"--- PASS: TestCorpus/script/panics-gapped/parse",
			"script/panics: converting stopped at parse, on evaluate's path, where the converter panicked on the input.")
		s.lacks(r, "--- FAIL: TestCorpus/script/gapped/", "--- FAIL: TestCorpus/script/panics-gapped/")
	}
	// The update writes nothing of the cases that fail or panic, keeps the
	// known gaps' files, and leaves the orphan of the case before which
	// converting stopped in place.
	s.same("testdata/script/unstated.txtar", unstatedArchive)
	s.same("testdata/script/panics.txtar", panicsArchive)
	s.same("testdata/script/gapped.txtar", gapped)
	s.same("testdata/script/panics-gapped.txtar", panicsGapped)
	s.same("testdata/script/stopped-orphan.txtar", orphan)

	// The known gap fails once its error text changes.
	s.write("testdata/script/gapped.txtar", bytes.Replace(gapped, []byte("-- in/parse/error --\nA1: wrongly an error\n"), []byte("-- in/parse/error --\nA1: wrongly an error, reworded\n"), 1), "parse's wrong error is reworded")
	for _, update := range []bool{false, true} {
		s.fails(s.run("", "ladder", update, "-test.run=TestCorpus/script/gapped/"), "gaps, line 1, marks the case: \"")
	}
	s.done()
}

func TestRenderError(t *testing.T) {
	t.Parallel()
	s := newSandbox(t, "render")
	before := map[string][]byte{}
	for _, a := range []string{"render-panic", "render-nonl"} {
		before[a] = s.read("testdata/script/" + a + ".txtar")
	}
	for _, update := range []bool{true, false} {
		r := s.run("", "ladder-render", update)
		s.fails(r,
			"The project's RenderError panicked on parse's error: render: boom\nFix RenderError. An update writes nothing for this case.",
			"The project's RenderError returned \"rendered: A1: not a number\" for parse's error, which doesn't end with a newline.\nIts output must end with a newline: fix RenderError. An update writes nothing for this case.",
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
	for a, data := range before {
		s.same("testdata/script/"+a+".txtar", data)
	}
	s.done()
}

// TestPaths: there is exactly one path to each type a test consumes, or
// the run fails before any case runs.
func TestPaths(t *testing.T) {
	t.Parallel()
	s := newSandbox(t, "ladder")
	twoPaths := "from the corpus type hypercase_test.Script, of testdata/script/, *hypercase_test.Graph, which the suite evaluate consumes, is reached by 2 paths:\n  hypercase_test.Script → direct → *hypercase_test.Graph\n  hypercase_test.Script → parse → *hypercase_test.Parsed → resolve → *hypercase_test.Graph\nThere must be exactly one path to each type a test consumes. Remove a converter, or give the paths distinct product types."
	for _, reg := range []string{"two-paths", "split"} {
		r := s.normal(reg)
		s.fails(r, twoPaths, "No case runs until each type a test consumes is reached by one path.")
		s.lacks(r, "--- PASS: TestCorpus/")
	}
	s.passes(s.update("split-second"))
	// Under ladder, converting stops before the cases of evaluate that
	// direct let run, so their inputs files are orphans, for a person to
	// delete.
	for _, a := range []string{"both", "loop"} {
		s.edit("testdata/script/"+a+".txtar", "delete the inputs of evaluate's case, before which converting stops under ladder", drop("out/evaluate/go/inputs"))
	}
	s.passes(s.update("ladder"))
	r := s.normal("cycle")
	s.fails(r, "*hypercase_test.Graph, which the converter back and the suite evaluate consume, is reached through the cycle resolve, back, so by more than one path:\n  hypercase_test.Script → parse → *hypercase_test.Parsed → resolve → *hypercase_test.Graph")
	s.lacks(r, "--- PASS: TestCorpus/")
	s.fails(s.normal("unreached"), "the suite evaluate consumes *hypercase_test.Graph, which no registered corpus type reaches.\nRegister the converter that produces it, or the corpus type.")
	s.fails(s.normal("fs-converter"), "the converter parse-raw consumes fs.FS, which no corpus type is. A converter consumes a corpus type, for the raw trees, or a stage another converter reaches; only a suite runs over the raw input view, by naming a Corpus.\nDeclare a decl.Type for the archives' directory, and consume it.")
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
	s.cat("testdata/hypercase.json")
	s.done()
}

// TestConverterNoProduct: a converter that returns no product and no error
// fails at its own case, and converting stops there, before the tests over
// its product, whose type is an interface: a suite with a probe, and a
// converter. Its case fails whether or not a gap marks it: it has no
// outcome, so no verdict to mark.
func TestConverterNoProduct(t *testing.T) {
	t.Parallel()
	s := newSandbox(t, "no-product")
	none := s.read("testdata/script/none.txtar")
	marked := s.read("testdata/script/marked.txtar")
	const noProduct = "pick: Picks the script's view, as its pick/ tree says.\npick returned no product and no error, so the case has no outcome.\nFix the converter: it returns its product, or an error that says why the input has none. An update writes nothing for this case."
	want := []string{
		"script/none: pick returns no product.\n" + noProduct,
		"script/marked: pick returns no product, and a gap marks its case.\n" + noProduct,
		"--- FAIL: TestCorpus/script/marked/pick",
		"--- SKIP: TestCorpus/script/marked/walk",
		"script/none: converting stopped at pick, on walk's path, where the converter has no product for the input: it returned no product and no error.",
		"script/none: converting stopped at pick, on unpick's path, where the converter has no product for the input: it returned no product and no error.",
		"script/none: converting stopped at pick, on format's path, where the converter has no product for the input: it returned no product and no error.",
		"--- FAIL: TestCorpus/script/none/pick",
		"--- SKIP: TestCorpus/script/none/walk",
		"--- SKIP: TestCorpus/script/none/unpick",
		"--- SKIP: TestCorpus/script/none/format",
		"--- PASS: TestCorpus/script/some/walk",
		"--- PASS: TestCorpus/script/some/format",
	}
	s.fails(s.normal("picked"), want...)
	s.fails(s.update("picked"), want...)
	s.same("testdata/script/none.txtar", none)
	s.same("testdata/script/marked.txtar", marked)

	// A committed file makes the marked case a known gap, and it fails the
	// same.
	s.edit("testdata/script/marked.txtar", "commit an outcome for the marked case", insert("out/pick/go/outcome", "passed\n", "out/unpick/go/"))
	marked = s.read("testdata/script/marked.txtar")
	for _, update := range []bool{false, true} {
		r := s.run(".", "picked", update)
		s.fails(r, "script/marked: pick returns no product, and a gap marks its case.\n"+noProduct)
		s.lacks(r, "marks the case: \"", "out/pick/go/outcome is")
	}
	s.same("testdata/script/marked.txtar", marked)
	s.done()
}

// TestConverterWriteFile: a value converter writes files with WriteFile, a
// rendering of its product among them, as a suite's test does: they are its
// case's, under out/<converter>/<lang>/, its Outputs declare them, and a
// normal run compares each with its golden, apart from the product the
// tests past it read.
func TestConverterWriteFile(t *testing.T) {
	t.Parallel()
	s := newSandbox(t, "ladder")
	const fine = "testdata/script/fine.txtar"
	s.passes(s.update("ladder"))
	s.edit(fine, "parse writes a rendering", insert("in/parse/write/render/trail", "parsed\n", "out/"))
	s.fails(s.normal("ladder"), "out/parse/go/render/trail is not declared.\nDeclare it in parse's Outputs, with a description, or fix the code.")
	s.passes(s.update("ladder-writes"))
	s.hasSections(fine, map[string]string{
		"out/parse/go/render/trail": "parsed\n",
		"out/parse/go/inputs":       "render/trail\n  in/parse/write/render/trail\n",
		"out/parse/go/outcome":      "passed\n",
	})
	s.passes(s.normal("ladder-writes"))
	s.edit(fine, "parse writes another rendering", set("in/parse/write/render/trail", "reparsed\n"))
	r := s.normal("ladder-writes")
	s.fails(r, "--- FAIL: TestCorpus/script/fine/parse", "out/parse/go/render/trail differs (-golden +got):\n- parsed\n+ reparsed")
	s.contains(r, "--- PASS: TestCorpus/script/fine/format", "--- PASS: TestCorpus/script/fine/evaluate")
	s.done()
}

// TestConverterFatal: a converter whose Run ends through t.Fatal returns no
// product and no error, a fault of its case, whose message quotes what the
// converter said. An update writes nothing for the case, and converting
// stops at the converter for the cases past it. t.Fatal ends the run as
// testing.T's does, so a recover in the code under test doesn't stop it. A
// runtime.Goexit that T didn't make, as the testing.TB T embeds makes on
// FailNow, ends the converter's run alone, as t.Fatal does, and a failure
// with no message before it is said.
func TestConverterFatal(t *testing.T) {
	t.Parallel()
	s := newSandbox(t, "ladder")
	const fine = "testdata/script/fine.txtar"
	s.passes(s.update("ladder"))
	s.edit(fine, "parse ends its run through t.Fatal", insert("in/parse/fatal", "can't read the script\n", "out/"))
	const fault = "parse ended its run through FailNow, as t.Fatal does, so it returned no product and no error. It failed:\n  can't read the script\nFix the converter: it returns its product, or an error that says why the input has none. An update writes nothing for this case."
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
	s.fails(r, "--- FAIL: TestCorpus/script/fine/parse", "parse ended its run through a runtime.Goexit that T didn't make, as t.TB.FailNow and t.TB.SkipNow make, so it returned no product and no error.\nFix the converter: it returns its product, or an error that says why the input has none. An update writes nothing for this case.")
	s.contains(r, "--- PASS: TestCorpus/script/noisy/parse")
	// A converter that fails with no message, then ends through one, says
	// it failed.
	s.edit(fine, "parse fails with no message, then calls runtime.Goexit", insert("in/parse/fail", "yes\n", "out/"))
	s.fails(s.normal("ladder"), "--- FAIL: TestCorpus/script/fine/parse", "parse ended its run through a runtime.Goexit that T didn't make, as t.TB.FailNow and t.TB.SkipNow make, so it returned no product and no error. It failed, with no message.\nFix the converter: it returns its product, or an error that says why the input has none. An update writes nothing for this case.")
	// FailNow with no message is one fault: the failure it records is the
	// fault's.
	s.edit(fine, "parse calls t.FailNow", func(a *archive.Archive) {
		drop("in/parse/goexit")(a)
		drop("in/parse/fail")(a)
		insert("in/parse/failnow", "yes\n", "out/")(a)
	})
	r = s.normal("ladder")
	s.fails(r, "--- FAIL: TestCorpus/script/fine/parse", "parse ended its run through FailNow, as t.Fatal does, so it returned no product and no error.\nFix the converter: it returns its product, or an error that says why the input has none. An update writes nothing for this case.")
	s.lacks(r, "parse failed too")
	s.done()
}

// TestConverterCleanup: a converter's cleanups run when its input's Go test
// ends, once every case past the converter has read its product, with its
// Context, the input's Go test's, canceled just before. They come after the
// converter's verdict, so a failure from one panics, and says so. The panic
// fails the input's Go test, which reports it, and the other inputs run on.
func TestConverterCleanup(t *testing.T) {
	t.Parallel()
	s := newSandbox(t, "ladder")
	const fine = "testdata/script/fine.txtar"
	s.edit(fine, "parse registers a cleanup", insert("in/parse/cleanup", "yes\n", "out/"))
	r := s.update("ladder")
	s.fails(r, "--- FAIL: TestCorpus/script/fine\n", "A cleanup of the converter parse on fine panicked: hypercase: a failure came on the T of parse on fine after its run returned. Wait for the goroutines the run starts before it returns. A converter's cleanups run when its input's Go test ends, after the converter's verdict, so they call nothing of T's that writes.", "--- PASS: TestCorpus/script/fine/format", "--- PASS: TestCorpus/script/noisy/parse")
	s.contains(r, "calc ran on fine\nparse ran on fine\nparse's context in its run on fine: <nil>\nresolve ran on fine\nevaluate's probe ran\nevaluate ran on fine\nformat's probe ran\nformat ran on fine\nparse's cleanup ran on fine, its context: context canceled\ncalc ran on loop\n")
	s.done()
}

// TestConverterTMisuse: a converter's error is the one its Run returns, and
// a converter writes no stdout.txt, so a converter that calls WriteError or
// Stdout misuses T, a fault of its case. The update writes nothing for the
// case, and converting stops at the converter for the cases past it.
func TestConverterTMisuse(t *testing.T) {
	t.Parallel()
	s := newSandbox(t, "ladder")
	misuses := []struct{ name, instruction, want string }{
		{"write-error", "-- in/parse/write-error --\nA1: unexpected \"-\"\n", "The converter parse called WriteError, and a converter's error is the one its Run returns.\nFix the converter. An update writes nothing for this case."},
		{"stdout", "-- in/parse/stdout --\nparsed\n", "The converter parse called Stdout, and a converter writes no stdout.txt.\nFix the converter: what it writes to Stderr is its stderr.txt. An update writes nothing for this case."},
	}
	var want []string
	for _, m := range misuses {
		s.write("testdata/script/"+m.name+".txtar", []byte("A converter that misuses T: "+m.name+".\n"+m.instruction), "a case whose converter misuses T")
		want = append(want, "--- FAIL: TestCorpus/script/"+m.name+"/parse", m.want)
	}
	s.fails(s.update("ladder"), want...)
	for _, m := range misuses {
		s.hasSections("testdata/script/"+m.name+".txtar", nil, "out/parse/go/")
		if _, ok := archive.Parse(s.read("testdata/script/" + m.name + ".txtar")).Section("out/parse/go/outcome"); ok {
			t.Errorf("the update wrote parse's outcome for %s, whose converter misuses T", m.name)
		}
	}
	s.fails(s.normal("ladder"), want...)
	s.done()
}

func TestConverterRefusals(t *testing.T) {
	t.Parallel()
	s := newSandbox(t, "ladder")
	for _, tt := range []struct{ reg, want string }{
		{"fs-product", "panic: hypercase: the converter copy is a hypercase.Converter, and its product, hypercase_test.Other, is shaped as a corpus type, whose input view is files. Declare it as a hypercase.FileConverter, whose Run makes the product's files, or make the product a stage, a type that isn't a named fs.FS wrapper."},
		{"converter-no-run", "panic: hypercase: the converter parse has no Run. Give it the function that makes its product."},
		// A type reached through a pointer and the same type without one
		// are two types of one name.
		{"one-name-two-types", "panic: hypercase: the types *github.com/sdboyer/hypercase_test.Parsed, the product of the converter parse, and github.com/sdboyer/hypercase_test.Parsed, the product of the converter deref, have one name, Parsed. A registry names each type by its own name, without its package's path and through any pointer, as every language does, so a package's types have names of their own. Rename one of them, or make them one type."},
		// Two packages' types of one name are two types of one name in a
		// map too, and the refusal names each by its package's path.
		{"one-name-two-maps", "panic: hypercase: the types map[string]*text/template.Template, the product of the converter text-templates, and map[string]*html/template.Template, the product of the converter html-templates, have one name, map[string]*Template. A registry names each type by its own name, without its package's path and through any pointer, as every language does, so a package's types have names of their own. Rename one of them, or make them one type."},
		{"converter-stdout", "panic: hypercase: the converter parse declares the output stdout.txt, which a converter never writes: what it writes to t.Stderr is its stderr.txt. Remove the declaration."},
		{"converter-bad-name", `panic: hypercase: the converter name "Parse" breaks the naming rule`},
		{"checks-dir", "panic: hypercase: the corpus type hypercase_test.Script declares the directory checks, a name reserved for the findings of corpus checks. Name another directory."},
		{"type-twice", "panic: hypercase: the corpus type hypercase_test.Script is registered twice. Register it once."},
		{"type-two-dirs", "panic: hypercase: the corpus type hypercase_test.Script is declared twice, with the directories script and grid. A corpus type has one directory; register one declaration."},
		{"dir-twice", "panic: hypercase: two corpus types declare the directory script: hypercase_test.Script and hypercase_test.Grid. An archive's directory gives its type; declare another directory for one of them."},
		{"dir-twice-calls", "panic: hypercase: two corpus types declare the directory script: hypercase_test.Script and hypercase_test.Grid."},
		{"converter-suite-name", "panic: hypercase: two tests are named parse: the converter parse, from hypercase_test.Script to *hypercase_test.Parsed, and the suite parse, over hypercase_test.Script. Test names are unique; rename one."},
		{"converter-suite-name-calls", "panic: hypercase: two tests are named parse: the suite parse, over hypercase_test.Script, and the converter parse, from hypercase_test.Script to *hypercase_test.Parsed. Test names are unique; rename one."},
		{"two-converters-name", "panic: hypercase: two tests are named parse: the converter parse, from hypercase_test.Script to *hypercase_test.Parsed, and the converter parse, from hypercase_test.Grid to *hypercase_test.Parsed. Test names are unique; rename one."},
		{"own-and-use", "panic: hypercase: the converter parse is given to both hypercase.Own and hypercase.Use. A package owns a converter, or only uses it: pass it to one."},
		{"own-and-use-calls", "panic: hypercase: the converter parse is given to both hypercase.Own and hypercase.Use."},
		{"bare-converter", "panic: hypercase: Register was given the converter parse. Pass it to hypercase.Own, in the package that owns its test, or to hypercase.Use, in a package that only reads its product."},
		{"use-suite", "panic: hypercase: hypercase.Use was given the suite calc. It takes converters only: a package runs only its own suites. Register the suite, or give it to hypercase.Own, in the package that runs it."},
		{"own-other", "panic: hypercase: hypercase.Own was given a decl.Flaw. It takes the tests the package owns, hypercase.Suite, hypercase.Converter and hypercase.FileConverter values, the perturbations it owns, decl.Perturbation values, and the corpus checks, hypotheses and cross-checks it owns, hypercase.Check, hypercase.Hypothesis and hypercase.CrossCheck values."},
	} {
		r := s.normal(tt.reg)
		s.fails(r, tt.want)
		s.lacks(r, "--- ")
	}
	// A pattern that matches stdout.txt among others, as one for the
	// converter's renderings does, is accepted.
	s.lacks(s.normal("converter-txt"), "panic: hypercase")
	s.done()
}

// TestConverterRelations: a converter's test that no archive reaches is no
// failure; a suite's is. A converter's test that asks Has of a flaw the
// package doesn't register fails each case it runs on, and one registered
// in a later Register call is found.
func TestConverterRelations(t *testing.T) {
	t.Parallel()
	s := newSandbox(t, "no-archive")
	s.passes(s.normal("converter-only"))
	s.fails(s.update("calc-only"), "the suite calc applies to no input: its corpus, testdata/script/, holds no archive whose cases run.")
	s.cat("testdata/hypercase.json")
	s.write("testdata/script/fine.txtar", []byte("A script parse reads.\n"), "an archive parse runs on")
	s.passes(s.update("converter-only"))
	s.fails(s.normal("converter-reads-unregistered"), "--- FAIL: TestCorpus/script/fine/parse", "The test called Has with the flaw malformed, and the package registers no flaw of that name.\nRegister the flaw, or fix the test.")
	s.passes(s.normal("converter-reads-later"))
	s.done()
}

func TestConverterDescriptions(t *testing.T) {
	t.Parallel()
	s := newSandbox(t, "ladder")
	want := []string{
		"the corpus type hypercase_test.Script, of testdata/script/, has no description.\nAdd one: it says what the type's inputs are, in prose.",
		"the converter parse has no description.\nAdd one: it says what the converter does, in prose.",
		"the converter parse declares the output error.txt with no description.\nAdd one: it says what the files hold, in prose.",
	}
	s.fails(s.normal("converter-nodesc"), want...)
	// An update fails too, and still writes the outputs.
	s.fails(s.update("converter-nodesc"), want...)
	s.hasSections("testdata/script/stray.txtar", map[string]string{"out/parse/go/error.txt": "D1: not a number or a formula: \"total\"\n"})
	s.done()
}

// TestParamsReserved: an archive with an in/params/ tree is a problem of
// the archive itself.
func TestParamsReserved(t *testing.T) {
	t.Parallel()
	s := newSandbox(t, "params")
	r := s.normal("calc-only")
	s.fails(r, "testdata/script/params.txtar has problems of form, so none of its cases run, and no update writes it:\n  in/params/x: the tree name params is reserved: a test's parameters are fixed in Go, or derived from the archive's name, and an archive carries none\nFix the archive by hand.",
		"--- PASS: TestCorpus/script/fine/calc")
	s.lacks(r, "TestCorpus/script/params/")
	s.done()
}
