package hypercase_test

import (
	"maps"
	"slices"
	"strings"
	"testing"
)

// Step 3: archives.

func TestMatchingGoldenPasses(t *testing.T) {
	t.Parallel()
	s := newSandbox(t, "basic")
	s.passes(s.normal("echo"))
	s.done()
}

func TestNewlineAndLineEndingDiffer(t *testing.T) {
	t.Parallel()
	s := newSandbox(t, "newline")
	r := s.normal("echo")
	s.fails(r,
		"--- FAIL: TestCorpus/script/extra-newline/echo",
		"--- FAIL: TestCorpus/script/line-ending/echo",
		`+ "A1 6\r"`)
	s.done()
}

func TestMissingGolden(t *testing.T) {
	t.Parallel()
	s := newSandbox(t, "missing-golden")
	before := s.read("testdata/script/twice.txtar")
	s.fails(s.normal("echo"), "out/echo/values.txt has no golden.", "Run FIXTURE_UPDATE_GOLDEN=1 go test ./... to write it")
	s.same("testdata/script/twice.txtar", before)
	s.passes(s.update("echo"))
	s.same("testdata/script/twice.txtar", before)
	s.catInput("testdata/script/twice.txtar")
	s.passes(s.normal("echo"))
	s.done()
}

func TestChangedOutput(t *testing.T) {
	t.Parallel()
	s := newSandbox(t, "changed")
	before := s.read("testdata/script/twice.txtar")
	r := s.normal("echo")
	s.fails(r, "out/echo/values.txt differs (-golden +got):", "- B1 3\n", "+ B1 3.0\n",
		"If the change is intended, run FIXTURE_UPDATE_GOLDEN=1 go test ./... and read the diff before committing.")
	// The message names the input and the test, with both descriptions.
	s.contains(r, "script/twice: A1 is twice B1, and the code now prints B1 as a decimal.\n", "echo: Does what the input's do/ tree says.\n")
	// The message reads the same in another process.
	if again := s.normal("echo"); again.out != r.out {
		t.Errorf("a second process printed another message:\n%s\nthen:\n%s", r.out, again.out)
	}
	s.passes(s.update("echo"))
	s.same("testdata/script/twice.txtar", before)
	s.catInput("testdata/script/twice.txtar")
	s.passes(s.normal("echo"))
	s.done()
}

// TestErrorIsWritten: the error a test writes is its hypercase's error.txt,
// which an update writes like any other output. The error fails nothing:
// what it means is the test's to decide.
func TestErrorIsWritten(t *testing.T) {
	t.Parallel()
	s := newSandbox(t, "error")
	s.fails(s.normal("echo"), "out/echo/values.txt differs", "out/echo/error.txt has no golden.")
	s.passes(s.update("echo"))
	s.catInput("testdata/script/negative.txtar")
	s.bytesAre(harnessDir(".")+"script/negative.hypercase/out/echo/error.txt", "A1: unexpected \"-\"\n")
	s.passes(s.normal("echo"))
	s.done()
}

// TestPanicFailsItsHypercase: a panic fails its hypercase, and the update
// writes nothing for it, unless a gap marks it. Then the update writes the
// panic in error.txt: its value, then the function it came from, by name
// alone, the same from any process. A panic that moves to another
// function, with the same value, makes the known gap's error.txt differ,
// so its gap fails, and no update rewrites it.
func TestPanicFailsItsHypercase(t *testing.T) {
	t.Parallel()
	s := newSandbox(t, "panic")
	r := s.normal("echo")
	s.fails(r, "--- FAIL: TestCorpus/script/boom/echo", "echo panicked: index out of range", "--- PASS: TestCorpus/script/calm/echo")
	boom := s.read("testdata/script/boom.txtar")
	s.fails(s.update("echo"), "echo panicked: index out of range\nFix the code. An update writes nothing for this hypercase.")
	s.same("testdata/script/boom.txtar", boom)
	// Marked as a known gap, the hypercase is written: its error.txt is the
	// panic's value, then the function it came from, with no stack, the
	// same from any process.
	marked := []byte(string(boom) + "-- gaps --\necho/go Panics on a panic tree. Waits on sheets#9.\n")
	s.write("testdata/script/boom.txtar", marked, "mark the hypercase as a known gap")
	s.passes(s.update("echo"))
	s.catInput("testdata/script/boom.txtar")
	boomDir := harnessDir(".") + "script/boom.hypercase"
	const recorded = "index out of range\nin github.com/sdboyer/hypercase_test.runSteered\n"
	s.bytesAre(boomDir+"/out/echo/error.txt", recorded)
	again := newSandbox(t, "panic")
	again.write("testdata/script/boom.txtar", marked, "mark the hypercase as a known gap")
	again.update("echo")
	if a, b := filesOf(s, boomDir), filesOf(again, boomDir); !maps.Equal(a, b) {
		t.Errorf("two processes wrote different files:\n%q\nand:\n%q", a, b)
	}
	s.passes(s.normal("echo"))
	// A gap whose error.txt has the panic's value alone, as hypercase
	// wrote it before error.txt named the function: the file differs
	// from the run's, so the gap fails, and the update leaves it.
	// Deleting the hypercase's files lets the update write them again.
	s.write(boomDir+"/out/echo/error.txt", []byte("index out of range\n"), "the panic's value alone")
	valueAlone := "Its committed files record today's behavior, and the run now produces different ones:\nout/echo/error.txt differs (-committed +got):\n  index out of range\n+ in github.com/sdboyer/hypercase_test.runSteered\n"
	s.fails(s.normal("echo"), "--- FAIL: TestCorpus/script/boom/echo", valueAlone)
	s.fails(s.update("echo"), "--- FAIL: TestCorpus/script/boom/echo", valueAlone)
	s.bytesAre(boomDir+"/out/echo/error.txt", "index out of range\n")
	for _, m := range slices.Sorted(maps.Keys(s.packed(boomDir))) {
		if strings.HasPrefix(m, "out/echo/") {
			s.remove(boomDir+"/"+m, "delete the hypercase's files")
		}
	}
	s.passes(s.update("echo"))
	s.bytesAre(boomDir+"/out/echo/error.txt", recorded)
	// The same value, panicked from another function: error.txt differs,
	// and the gap fails, in a normal run and in the update, which leaves
	// the file as it was.
	s.edit("testdata/script/boom.txtar", "move the panic to another function", seq(drop("in/do/panic"), insert("in/do/panic-deeper", "index out of range\n", "gaps")))
	moved := "Its committed files record today's behavior, and the run now produces different ones:\nout/echo/error.txt differs (-committed +got):\n  index out of range\n- in github.com/sdboyer/hypercase_test.runSteered\n+ in github.com/sdboyer/hypercase_test.panicDeeper"
	s.fails(s.normal("echo"), "--- FAIL: TestCorpus/script/boom/echo", moved)
	s.fails(s.update("echo"), "--- FAIL: TestCorpus/script/boom/echo", moved)
	s.bytesAre(boomDir+"/out/echo/error.txt", recorded)
	s.done()
}

func TestFrameworkNamesFail(t *testing.T) {
	t.Parallel()
	s := newSandbox(t, "framework-names")
	before := s.read("testdata/script/names.txtar")
	r := s.normal("echo")
	for _, name := range []string{"error.txt", "inputs", "outcome", "stderr.txt", "stdout.txt"} {
		s.contains(r, "The test wrote a file at "+name+", a name the framework owns under out/echo/.")
	}
	// No update writes the hypercase, so no file of it is one to write.
	s.lacks(r, "has no golden")
	s.fails(s.update("echo"))
	s.same("testdata/script/names.txtar", before)
	s.done()
}

// TestUnwritableHypercase: a hypercase whose outputs an update won't write, for any
// of the reasons the run gives, fails on that reason first. A file of it
// with no golden isn't asked for, and one that differs from its golden
// says to fix the problems above first, and that an update writes nothing
// for the hypercase. An orphan is reported as in any other case.
func TestUnwritableHypercase(t *testing.T) {
	t.Parallel()
	s := newSandbox(t, "basic")
	s.remove("testdata/script/twice.txtar", "leave only the unwritable hypercases")
	causes := []struct{ name, comment, input, want string }{
		{"framework", "The run returns an output at a name the framework owns.", "-- in/do/out/outcome --\nx\n", "The test wrote a file at outcome, a name the framework owns under out/echo/."},
		{"doubled", "The run returns two outputs at one path.", "-- in/do/twice/b.txt --\nx\n", "The test wrote two files at b.txt."},
		{"up", "The run returns an output outside its hypercase's directory.", "-- in/do/up/b.txt --\nx\n", `The test wrote a file at "../b.txt", which is not a valid slash path under out/echo/.`},
		{"via", "The run returns an output under via/.", "-- in/do/out/via/echo/b.txt --\nx\n", "The test wrote a file at via/echo/b.txt, under via/, where an inputs file names a file morphism's product."},
		{"render", "RenderError panics on the run's error.", "-- in/do/error --\nboom\n-- in/render/panic --\nrender boom\n", "The project's RenderError panicked on echo's error: render boom"},
		{"render-nonl", "RenderError gives the run's error with no final newline.", "-- in/do/error --\nboom\n-- in/render/nonl --\n", `The project's RenderError returned "rendered: boom" for echo's error, which doesn't end with a newline.`},
		{"conflict", "The run returns c.txt, and c.txt/d below it.", "-- in/do/extranl/c.txt/d --\nx\n-- in/do/out/c.txt --\nx\n", "out/echo/c.txt can't be written: it is also the directory of out/echo/c.txt/d."},
		{"undeclared", "The run returns an output no declaration matches.", "-- in/do/out/notes.txt --\nx\n", "out/echo/notes.txt is not declared."},
		{"matched", "The run returns an output two declarations match.", "-- in/do/out/a.txt --\nx\n", "out/echo/a.txt matches two of echo's output declarations, ?.txt and a.txt."},
	}
	var want []string
	for _, c := range causes {
		s.write("testdata/script/"+c.name+".txtar", []byte(c.comment+"\n"+c.input+"-- in/do/out/values.txt --\nA1 6\n"), "a hypercase the run can't write, which also gives values.txt")
		want = append(want, "script/"+c.name+": "+c.comment+"\n    echo: Does what the input's do/ tree says.")
		want = append(want, c.want)
	}
	committed := map[string][]byte{}
	for _, c := range causes {
		committed[c.name] = s.read("testdata/script/" + c.name + ".txtar")
	}
	// The update writes the registry, and nothing for these hypercases.
	s.fails(s.update("unwritable"), want...)
	for _, c := range causes {
		s.same("testdata/script/"+c.name+".txtar", committed[c.name])
	}
	r := s.normal("unwritable")
	s.fails(r, want...)
	s.lacks(r, "has no golden")
	for _, c := range causes {
		s.edit("testdata/script/"+c.name+".txtar", "commit a values.txt the run no longer gives", set("out/echo/go/values.txt", "A1 7\n"))
		committed[c.name] = s.read("testdata/script/" + c.name + ".txtar")
	}
	differs := "out/echo/values.txt differs (-golden +got):\n- A1 7\n+ A1 6\nFix the problems above first. An update writes nothing for this hypercase."
	r = s.normal("unwritable")
	s.fails(r, want...)
	if n := strings.Count(flat(r.out), flat(differs)); n != len(causes) {
		t.Errorf("%d hypercases say their values.txt differs, and the update writes nothing for them, want %d:\n%s", n, len(causes), r.out)
	}
	s.lacks(r, "has no golden", "If the change is intended")
	s.fails(s.update("unwritable"), want...)
	for _, c := range causes {
		s.same("testdata/script/"+c.name+".txtar", committed[c.name])
	}
	// An orphan is still reported, in every run: no update removes a file,
	// so a person deletes it, whatever keeps the update from the hypercase.
	for _, c := range causes {
		s.edit("testdata/script/"+c.name+".txtar", "commit a file the run doesn't give", insert("out/echo/go/g.txt", "x\n", "out/echo/go/values.txt"))
		committed[c.name] = s.read("testdata/script/" + c.name + ".txtar")
	}
	orphan := "out/echo/g.txt is an output the run no longer produces."
	for _, update := range []bool{false, true} {
		r := s.run(".", "unwritable", update)
		s.fails(r, want...)
		if n := strings.Count(flat(r.out), orphan); n != len(causes) {
			t.Errorf("%d hypercases say g.txt is an output the run no longer produces, want %d:\n%s", n, len(causes), r.out)
		}
	}
	for _, c := range causes {
		s.same("testdata/script/"+c.name+".txtar", committed[c.name])
	}
	s.done()
}

func TestFailedTestWritesNothing(t *testing.T) {
	t.Parallel()
	s := newSandbox(t, "fatal")
	before := s.read("testdata/script/fatal.txtar")
	s.fails(s.normal("echo"), "the fixture's database won't start")
	s.fails(s.update("echo"), "echo failed:\n  the fixture's database won't start\nFix the code or the test. An update writes nothing for this hypercase.")
	s.same("testdata/script/fatal.txtar", before)
	s.done()
}

func TestNothingScrubsOutput(t *testing.T) {
	t.Parallel()
	s := newSandbox(t, "tempdir")
	s.passes(s.update("echo"))
	s.fails(s.normal("echo"), "out/echo/dir.txt differs")
	// The transcript can't hold the temp paths, which change on every run.
	s.transcript.Reset()
	s.note("an update, then a normal run that fails on dir.txt")
	s.done()
}

func TestOrphans(t *testing.T) {
	t.Parallel()
	s := newSandbox(t, "orphans")
	gone, quiet := s.read("testdata/script/gone.txtar"), s.read("testdata/script/quiet.txtar")
	want := []string{
		"out/echo/old.txt is an output the run no longer produces.",
		"out/echo/error.txt records an error, but the run has none.",
		"out/echo/stdout.txt records output, but the run wrote nothing to stdout.",
		"out/echo/stderr.txt records output, but the run wrote nothing to stderr.",
		"If not, delete the file by hand; FIXTURE_UPDATE_GOLDEN=1 go test ./... leaves it in place.",
	}
	// The files of a test the package doesn't own are a stale entry of
	// its harness directory: a normal run fails on them, and the update
	// deletes them. It leaves each orphan of a test the package owns.
	other := harnessDir(".") + "script/gone.hypercase/out/other/"
	stale := other + " is left by an update, and no update of the package writes it any longer: the package owns no test other over testdata/script/.\nRun FIXTURE_UPDATE_GOLDEN=1 go test ./... to delete it."
	s.fails(s.normal("echo"), append(want, stale)...)
	r := s.update("echo")
	s.fails(r, want...)
	s.lacks(r, stale)
	if s.exists(other) {
		t.Errorf("the update left %s, a stale entry", other)
	}
	for _, p := range []string{"gone.hypercase/out/echo/old.txt", "quiet.hypercase/out/echo/error.txt", "quiet.hypercase/out/echo/stdout.txt", "quiet.hypercase/out/echo/stderr.txt"} {
		if !s.exists(harnessDir(".") + "script/" + p) {
			t.Errorf("the update deleted %s, an orphan of a test the package owns", p)
		}
	}
	s.same("testdata/script/gone.txtar", gone)
	s.same("testdata/script/quiet.txtar", quiet)
	s.fails(s.normal("echo"), want...)
	s.done()
}

// TestRegeneration: an update over stale files writes the same files as
// one over none: stale.txtar and stripped.txtar have the same inputs, and
// only stale's files are there before the update.
func TestRegeneration(t *testing.T) {
	t.Parallel()
	s := newSandbox(t, "regen")
	s.passes(s.update("echo"))
	s.catInput("testdata/script/stale.txtar")
	if a, b := filesOf(s, harnessDir(".")+"script/stale.hypercase"), filesOf(s, harnessDir(".")+"script/stripped.hypercase"); !maps.Equal(a, b) {
		t.Errorf("updating stale goldens and updating none wrote different files:\n%q\nand:\n%q", a, b)
	}
	s.done()
}

// filesOf returns the files of the sandbox below dir, or the members of
// the packed file dir, by their paths below it.
func filesOf(s *sandbox, dir string) map[string]string {
	s.t.Helper()
	files := map[string]string{}
	for _, p := range s.filesUnder(dir) {
		files[strings.TrimPrefix(p, dir+"/")] = string(s.read(p))
	}
	return files
}

func TestDescriptions(t *testing.T) {
	t.Parallel()
	s := newSandbox(t, "descriptions")
	want := []string{
		"testdata/script/empty.txtar: the archive has no description",
		"testdata/script/blank.txtar: the archive has no description",
		`testdata/script/key-value.txtar: line 2 of the comment is a key: value line, and the comment is prose: "cells: 1"`,
	}
	s.fails(s.normal("echo"), want...)
	// An update writes the hypercases, and the root-package check, which reports
	// the descriptions, runs in the normal run after it.
	s.passes(s.update("echo"))
	for _, name := range []string{"empty", "blank", "key-value"} {
		s.bytesAre(harnessDir(".")+"script/"+name+".hypercase/out/echo/values.txt", "A1 6\n")
	}
	s.done()
}

func TestSuiteWithoutDescription(t *testing.T) {
	t.Parallel()
	s := newSandbox(t, "missing-golden")
	s.fails(s.update("echo-nodesc"), "the suite echo has no description.")
	s.catInput("testdata/script/twice.txtar")
	s.fails(s.normal("echo-nodesc"), "the suite echo has no description.")
	s.done()
}

func TestProblemsOfForm(t *testing.T) {
	t.Parallel()
	s := newSandbox(t, "form")
	names := []string{"duplicate", "paths", "products", "shape", "typo"}
	before := map[string][]byte{}
	for _, n := range names {
		before[n] = s.read("testdata/script/" + n + ".txtar")
	}
	want := []string{
		"testdata/script/typo.txtar has problems of form, so no test runs on it, and no update writes its files:\n",
		"ni/do/out/values.txt: ni is not one of the framework's top-level names",
		"via/A1: a product belongs under its morphism and the language of the hypercase that ran it, as via/<morphism>/<lang>/<tree>/<file>",
		"via/import/go/A1: a product's file belongs in a tree, as via/import/go/<tree>/<file>",
		"via/import/go/params/x: the tree name params is reserved in every input view, a product's included",
		"in/do/out/values.txt: the section appears twice",
		"in/../x: the name is not a valid slash path",
		"in//x: the name is not a valid slash path",
		"in/A1: an input belongs in a tree",
		"out/values.txt: an output belongs under its test",
		"in/do/out/values.txt: it is also the directory of in/do/out/values.txt/x",
	}
	r := s.normal("echo")
	s.fails(r, want...)
	s.lacks(r, "=== RUN   TestCorpus/script/typo/echo", "TestCorpus/script/typo/echo")
	// The package runs no hypercase of an archive with a problem of form, and
	// leaves the report to the root-package check.
	u := s.update("echo")
	s.passes(u)
	s.contains(u, "testdata/script/typo.txtar has problems of form, so no test runs on it, and no update writes its files. The root-package check reports them.")
	for _, n := range names {
		s.same("testdata/script/"+n+".txtar", before[n])
	}
	s.done()
}

// TestOutputsFileAndDirectory: a hypercase's files, the framework's included,
// can't hold a file that is also the directory of another, which no archive
// can hold.
func TestOutputsFileAndDirectory(t *testing.T) {
	t.Parallel()
	s := newSandbox(t, "file-dir")
	before := map[string][]byte{"stream": s.read("testdata/script/stream.txtar"), "outputs": s.read("testdata/script/outputs.txtar")}
	want := []string{
		"out/echo/stdout.txt can't be written: it is also the directory of out/echo/stdout.txt/a.\nFix the code. An update writes nothing for this hypercase.",
		"out/echo/a.txt can't be written: it is also the directory of out/echo/a.txt/b.\nFix the code. An update writes nothing for this hypercase.",
	}
	r := s.normal("nested")
	s.fails(r, want...)
	s.lacks(r, "has no golden")
	s.fails(s.update("nested"), want...)
	s.same("testdata/script/stream.txtar", before["stream"])
	s.same("testdata/script/outputs.txtar", before["outputs"])
	s.fails(s.normal("nested"), want...)
	s.done()
}

func TestRunCantSkip(t *testing.T) {
	t.Parallel()
	s := newSandbox(t, "skip")
	s.fails(s.normal("echo"), "--- FAIL: TestCorpus/script/skip/echo", "The test skipped its hypercase: not today.\nA test can't skip a hypercase: a probe decides which inputs are for a suite.")
	s.done()
}

// TestTMisuse: a test that runs a subtest or asks to run in parallel
// panics, through T, which runs neither; that, and one that writes a nil
// error, or two, or asks Has of no flaw, misuses T, a fault of its
// hypercase; and one that fails through Fail fails with no message, which says
// so. Each fails its hypercase, and the update writes nothing for it. A gap
// excuses no misuse of T. A test that fails and misuses T has its
// failure reported beside the misuse.
func TestTMisuse(t *testing.T) {
	t.Parallel()
	s := newSandbox(t, "basic")
	misuses := []struct{ name, instruction, want string }{
		{"subtest", "-- in/do/subtest --\nsub\n", "The test called T.Run(\"sub\"), and a hypercase runs no subtests: hypercase expands inputs and tests itself.\nFix the test. An update writes nothing for this hypercase."},
		{"subtest-marked", "-- gaps --\necho/go Runs a subtest, which no gap excuses.\n-- in/do/subtest --\nsub\n", "The test called T.Run(\"sub\"), and a hypercase runs no subtests: hypercase expands inputs and tests itself.\nFix the test. An update writes nothing for this hypercase."},
		{"parallel", "-- in/do/parallel --\nyes\n", "The test called T.Parallel, and hypercase decides which hypercases run at once: an input's hypercases run one after another, and a package runs its inputs at once with hypercase.ConcurrentInputs.\nFix the test. An update writes nothing for this hypercase."},
		{"nil-error", "-- in/do/nil-error --\nyes\n", "The test called WriteError with a nil error.\nFix the test: write the error the code under test returned, when it returned one. An update writes nothing for this hypercase."},
		{"error-twice", "-- in/do/error-twice --\nA1: unexpected \"-\"\n", "The test called WriteError twice, and a hypercase has one error.txt.\nFix the test: write the error the code under test returned, once. An update writes nothing for this hypercase."},
		{"has-none", "-- in/do/has-none --\nyes\n", "The test called Has with no flaw.\nFix the test: give Has the flaws it reads. An update writes nothing for this hypercase."},
		{"fail", "-- in/do/fail --\nyes\n", "echo failed, with no message.\nFix the code or the test. An update writes nothing for this hypercase."},
		{"fail-and-misuse", "-- in/do/errorf --\nwrong value\n-- in/do/has-none --\nyes\n", "The test called Has with no flaw.\nFix the test: give Has the flaws it reads. An update writes nothing for this hypercase.\necho failed too:\n  wrong value\nFix the code or the test. An update writes nothing for this hypercase."},
		{"fail-only-and-misuse", "-- in/do/fail --\nyes\n-- in/do/has-none --\nyes\n", "The test called Has with no flaw.\nFix the test: give Has the flaws it reads. An update writes nothing for this hypercase.\necho failed too, with no message.\nFix the code or the test. An update writes nothing for this hypercase."},
	}
	var want []string
	for _, m := range misuses {
		s.write("testdata/script/"+m.name+".txtar", []byte(misuseAbout(m.name)+m.instruction), "a hypercase whose test misuses T, or fails with no message")
		want = append(want, "--- FAIL: TestCorpus/script/"+m.name+"/echo", m.want)
	}
	s.fails(s.update("echo"), want...)
	for _, m := range misuses {
		s.same("testdata/script/"+m.name+".txtar", []byte(misuseAbout(m.name)+m.instruction))
	}
	s.fails(s.normal("echo"), want...)
	s.done()
}

// misuseAbout is the description of TestTMisuse's input of an instruction.
func misuseAbout(name string) string {
	switch name {
	case "fail":
		return "A test that fails with no message.\n"
	case "fail-and-misuse", "fail-only-and-misuse":
		return "A test that fails, and misuses T.\n"
	}
	return "A test that misuses T: " + name + ".\n"
}

// TestTConcurrent: a test may fail, read flaws and write to stderr
// from goroutines it starts, as with testing.T: T takes each call whole.
// A known gap records every failure, and its stderr.txt every write.
func TestTConcurrent(t *testing.T) {
	t.Parallel()
	s := newSandbox(t, "expected")
	const fanout = "testdata/script/fanout.txtar"
	s.write(fanout, []byte("A test that fans out to goroutines.\n-- gaps --\necho/go Passes, from every goroutine of its own. Waits on sheets#22.\n-- in/do/concurrent --\nraced\n"), "a hypercase whose test fails from goroutines")
	s.passes(s.update("judged"))
	s.hasSections(fanout, map[string]string{
		"out/echo/go/failure":    strings.Repeat("raced\n", 1024),
		"out/echo/go/stderr.txt": strings.Repeat(".\n", 1024),
		"out/echo/go/outcome":    "failed\n",
	})
	s.passes(s.normal("judged"))
	s.done()
}

// TestTCleanup: a test's cleanups run once its run has ended, however it
// ended, last registered first, before the hypercase's verdict is made, so a
// failure in one fails the hypercase, as with testing.T. A cleanup's FailNow
// ends only that cleanup, and the test's Context is canceled just before
// the cleanups run. The first panic, the run's or a cleanup's, is the
// hypercase's, and a later one a fault that names both. A misuse of T is a
// fault, and no panic of the hypercase's, so a cleanup's panic after one is
// the hypercase's. A runtime.Goexit that T didn't make, in a cleanup or
// through the testing.TB T embeds, ends the hypercase's Go test once the
// cleanups have run, however the run ended, failing it with the failures
// and the faults T recorded, though the TB skipped it, and logging T's
// stderr. A cleanup's panic takes the place of a bare one; one through
// the testing.TB goes on, once the Go test reports the panic, since the
// TB has failed the Go test already.
func TestTCleanup(t *testing.T) {
	t.Parallel()
	s := newSandbox(t, "basic")
	cases := []struct{ name, desc, body string }{
		{"leaky", "A test whose cleanup finds a leak.", "-- in/do/cleanup --\nleaked\n"},
		{"ordered", "A test with three cleanups.", "-- in/do/cleanup-order --\nyes\n"},
		{"timed", "A test whose cleanup reads its context.", "-- in/do/cleanup-context --\nyes\n"},
		{"fatal", "A test that calls Fatal after it registers a cleanup.\n-- gaps --\necho/go Passes, with no call to Fatal. Waits on sheets#17.", "-- in/do/cleanup-fatal --\nbroke\n"},
		{"panicky", "A test that panics after it registers a cleanup.\n-- gaps --\necho/go Passes, with no panic. Waits on sheets#18.", "-- in/do/cleanup-panic --\nboom\n"},
		{"stopper", "A test whose cleanup calls Fatal, before another cleanup.\n-- gaps --\necho/go Cleans up with no call to Fatal. Waits on sheets#19.", "-- in/do/cleanup-failnow --\nbroke in cleanup\n"},
		{"twopanics", "A test whose cleanup panics after the test panicked.", "-- in/do/cleanup-panics --\nboom\n"},
		{"exitpanic", "A test whose cleanup panics after another called runtime.Goexit.\n-- gaps --\necho/go Cleans up with no panic. Waits on sheets#20.", "-- in/do/cleanup-goexit-panic --\nboom\n"},
		{"tbexit", "A test whose cleanup panics after the test called the FailNow of the testing.TB T embeds.\n-- gaps --\necho/go Cleans up with no panic. Waits on sheets#21.", "-- in/do/cleanup-tb-failnow-panic --\nboom\n"},
		{"misusepanic", "A test whose cleanup panics after the test called T.Parallel.", "-- in/do/cleanup-panic-parallel --\nbang\n"},
		{"misusexit", "A test whose cleanup panics after the test called T.Parallel, before another cleanup calls runtime.Goexit.", "-- in/do/cleanup-goexit --\nyes\n-- in/do/cleanup-panic-parallel --\ncrash\n"},
		{"tbleak", "A test whose cleanups find a leak and panic, after the test called the FailNow of the testing.TB T embeds.", "-- in/do/cleanup --\nstale handle\n-- in/do/cleanup-tb-failnow-panic --\nboom\n"},
		{"tbskip", "A test that fails, then calls the SkipNow of the testing.TB T embeds.", "-- in/do/errorf --\nskipped too late\n-- in/do/tb-skipnow --\nyes\n"},
		{"tbskipped", "A test that calls the SkipNow of the testing.TB T embeds.", "-- in/do/tb-skipnow --\nyes\n"},
		{"tbpanic", "A test that panics, whose cleanup calls the FailNow of the testing.TB T embeds.", "-- in/do/cleanup-tb-failnow --\nyes\n-- in/do/panic --\nrun broke\n"},
	}
	for _, c := range cases {
		s.write("testdata/script/"+c.name+".txtar", []byte(c.desc+"\n"+c.body), "a hypercase whose test has cleanups")
	}
	r := s.update("echo")
	s.fails(r,
		"--- FAIL: TestCorpus/script/leaky/echo", "echo failed:\n  leaked\nFix the code or the test. An update writes nothing for this hypercase.",
		"--- FAIL: TestCorpus/script/twopanics/echo", "A cleanup of echo's run panicked, after an earlier panic: cleanup: boom\nFix the code. An update writes nothing for this hypercase.", "echo panicked too: boom\nFix the code.",
		"--- PASS: TestCorpus/script/exitpanic/echo",
		"--- FAIL: TestCorpus/script/tbexit/echo", "A cleanup of echo's run panicked: boom",
		"--- FAIL: TestCorpus/script/misusepanic/echo", "The test called T.Parallel", "echo panicked too: bang\nFix the code.",
		"--- FAIL: TestCorpus/script/misusexit/echo", "echo panicked too: crash\nFix the code.",
		"--- FAIL: TestCorpus/script/tbleak/echo", "echo failed:\nstale handle",
		"--- FAIL: TestCorpus/script/tbskip/echo", "echo failed:\nskipped too late",
	)
	s.lacks(r, "after an earlier panic: bang", "after an earlier panic: crash")
	// Today, a test that skips through the testing.TB skips its hypercase,
	// though a test can't skip one, and the run's panic past the
	// testing.TB's end is called a cleanup's (#116).
	s.contains(r, "--- SKIP: TestCorpus/script/tbskipped/echo", "A cleanup of echo's run panicked: run broke")
	if s.exists(harnessDir(".") + "script/tbexit.hypercase/out/echo/outcome") {
		t.Error("the update wrote an outcome for tbexit, whose Go test failed through the testing.TB's FailNow")
	}
	s.hasSections("testdata/script/ordered.txtar", map[string]string{"out/echo/go/stderr.txt": "cleanup 3\ncleanup 2\ncleanup 1\n", "out/echo/go/outcome": "passed\n"})
	s.hasSections("testdata/script/timed.txtar", map[string]string{"out/echo/go/stderr.txt": "run: <nil>\ncleanup: context canceled\n", "out/echo/go/outcome": "passed\n"})
	s.hasSections("testdata/script/fatal.txtar", map[string]string{"out/echo/go/stderr.txt": "cleaned up\n", "out/echo/go/failure": "broke\n", "out/echo/go/outcome": "failed\n"})
	s.hasSections("testdata/script/panicky.txtar", map[string]string{"out/echo/go/stderr.txt": "cleaned up\n", "out/echo/go/error.txt": "boom\n", "out/echo/go/outcome": "panicked\n"})
	s.hasSections("testdata/script/stopper.txtar", map[string]string{"out/echo/go/stderr.txt": "the next cleanup ran\n", "out/echo/go/failure": "broke in cleanup\n", "out/echo/go/outcome": "failed\n"})
	s.hasSections("testdata/script/exitpanic.txtar", map[string]string{"out/echo/go/error.txt": "boom\n", "out/echo/go/outcome": "panicked\n"})
	// A bare runtime.Goexit ends a Go test as testing reports it: by
	// ending the test binary.
	s.write("testdata/script/exits.txtar", []byte("A test whose cleanup calls runtime.Goexit.\n-- in/do/cleanup-goexit --\nyes\n"), "a hypercase whose test's cleanup calls runtime.Goexit")
	s.fails(s.normal("echo", "-test.run=TestCorpus/script/exits/"), "--- FAIL: TestCorpus/script/exits/echo", "panic: test executed panic(nil) or runtime.Goexit")
	// The Go test fails first with what T recorded, the run's failure and
	// a misuse of T, and logs its stderr.
	s.write("testdata/script/exitfailed.txtar", []byte("A test that fails, misuses T and writes to stderr and stdout, whose cleanup calls runtime.Goexit.\n-- in/do/cleanup-goexit --\nyes\n-- in/do/errorf --\nwrong value\n-- in/do/nil-error --\nyes\n-- in/do/stderr --\na diagnostic\n-- in/do/stdout --\na note\n"), "a hypercase whose test fails, and whose cleanup calls runtime.Goexit")
	r = s.normal("echo", "-test.run=TestCorpus/script/exitfailed/")
	s.fails(r, "--- FAIL: TestCorpus/script/exitfailed/echo", "echo failed:\nwrong value", "The test called WriteError with a nil error.", "echo wrote to stderr:\na diagnostic", "panic: test executed panic(nil) or runtime.Goexit")
	// Today, what the test wrote to stdout is lost on this path (#116).
	s.lacks(r, "a note")
	// Today, a cleanup's panic after the testing.TB failed the Go test,
	// with no FailNow, and another cleanup's runtime.Goexit, ends the test
	// binary, where the panic should be the hypercase's (#116).
	s.write("testdata/script/tbfailed.txtar", []byte("A test that fails through the testing.TB T embeds, whose cleanups call runtime.Goexit and panic.\n-- in/do/cleanup-goexit-panic --\nboom\n-- in/do/tb-errorf --\nfailed around T\n"), "a hypercase whose test fails through the testing.TB, and whose cleanups call runtime.Goexit and panic")
	s.fails(s.normal("echo", "-test.run=TestCorpus/script/tbfailed/"), "--- FAIL: TestCorpus/script/tbfailed/echo", "A cleanup of echo's run panicked: boom", "panic: test executed panic(nil) or runtime.Goexit")
	// A failure with no message is said.
	s.write("testdata/script/exitfail.txtar", []byte("A test that fails with no message, whose cleanup calls runtime.Goexit.\n-- in/do/cleanup-goexit --\nyes\n-- in/do/fail --\nyes\n"), "a hypercase whose test fails with no message, and whose cleanup calls runtime.Goexit")
	s.fails(s.normal("echo", "-test.run=TestCorpus/script/exitfail/"), "--- FAIL: TestCorpus/script/exitfail/echo", "echo failed, with no message.", "panic: test executed panic(nil) or runtime.Goexit")
	// So does one after the run ended through T's Fatal, or its Skip.
	for _, c := range []struct{ name, instruction string }{{"exitfatal", "cleanup-goexit-fatal"}, {"exitskip", "cleanup-goexit-skip"}} {
		s.write("testdata/script/"+c.name+".txtar", []byte("A test whose cleanup calls runtime.Goexit after its run ends through "+c.instruction+".\n-- in/do/"+c.instruction+" --\nended\n"), "a hypercase whose test's cleanup calls runtime.Goexit after the run ended")
		s.fails(s.normal("echo", "-test.run=TestCorpus/script/"+c.name+"/"), "--- FAIL: TestCorpus/script/"+c.name+"/echo", "panic: test executed panic(nil) or runtime.Goexit")
	}
	s.done()
}

// TestTRunOffGoroutine records what T.Run does on a goroutine the run
// starts: its panic, as any there, ends the test binary. A deferred call
// there that lets the run go on races the panic, since the test binary's
// os.Exit waits for no panicking goroutine: when the panic isn't printed
// first, the binary exits 1, with the hypercase failed on T's report of the
// call.
func TestTRunOffGoroutine(t *testing.T) {
	t.Parallel()
	s := newSandbox(t, "basic")
	s.write("testdata/script/fanned.txtar", []byte("A test that runs a subtest from a goroutine of its own.\n-- in/do/subtest-go --\nsub\n"), "a hypercase whose test calls T.Run from a goroutine")
	s.fails(s.normal("echo"), `panic: hypercase: The test called T.Run("sub"), and a hypercase runs no subtests: hypercase expands inputs and tests itself.`)
	s.write("testdata/script/stalled.txtar", []byte("A test that runs a subtest from a goroutine of its own, whose deferred calls let the run go on as the panic unwinds, then stall.\n-- in/do/subtest-go-stalled --\nsub\n"), "a hypercase whose goroutine lets the run go on past T.Run's panic")
	r := s.normal("echo", "-test.run=TestCorpus/script/stalled/")
	s.fails(r, "--- FAIL: TestCorpus/script/stalled/echo", "The test called T.Run(\"sub\"), and a hypercase runs no subtests: hypercase expands inputs and tests itself.\nFix the test. An update writes nothing for this hypercase.")
	s.lacks(r, "panic: ")
	s.done()
}

// TestTAfterReturn: a goroutine of the test's that calls T once the run
// has returned panics, as testing.T does, since the hypercase's files and
// verdict are made: what it says names the test and the archive.
func TestTAfterReturn(t *testing.T) {
	t.Parallel()
	s := newSandbox(t, "basic")
	s.write("testdata/script/straggler.txtar", []byte("A test whose goroutine outlives its run.\n-- in/do/late --\ntoo late\n"), "a hypercase whose test leaves a goroutine running")
	r := s.update("echo")
	s.passes(r)
	s.contains(r, "hypercase: a failure came on the T of echo on straggler after its run returned. Wait for the goroutines the run starts before it returns.")
	s.done()
}

// TestLeftoverTempFile: a temp file beside an archive, left by a write
// that was cut short, fails a normal run before any hypercase runs. Other
// packages' writes are in flight during an update, so an update passes
// over it.
func TestLeftoverTempFile(t *testing.T) {
	t.Parallel()
	s := newSandbox(t, "temp-left")
	want := "testdata/script/.hypercase-tmp-twice.txtar-1234 is a temp file left by a write that was cut short.\nDelete it."
	r := s.normal("echo")
	s.fails(r, want)
	s.lacks(r, "TestCorpus/script/twice/echo")
	s.passes(s.update("echo"))
	s.done()
}

// TestArchiveNameRule: an archive whose name breaks the naming rule fails
// the run before any hypercase runs, in a normal run and in an update, which
// writes nothing, whether or not the package registers the root-package
// check.
func TestArchiveNameRule(t *testing.T) {
	t.Parallel()
	s := newSandbox(t, "basic")
	s.write("testdata/script/Twice.txtar", []byte("An archive whose name breaks the naming rule.\n-- in/do/out/values.txt --\nA1 6\n"), "an archive whose name breaks the naming rule")
	const want = `testdata/script/Twice.txtar is no archive a run reads: the archive's name, "Twice", breaks the naming rule: lowercase ASCII letters and digits, in words joined by single hyphens, starting with a letter, so no test runs on it, and no update writes its files.` + "\nRename the archive."
	s.fails(s.normal("echo"), want)
	before := s.snapshot()
	s.fails(s.update("no-root-check"), want)
	s.unchanged(before)
	s.done()
}

// TestRunListsCorpora: the run lists the inputs of each corpus it reads
// before any hypercase runs or anything is written. It passes over an entry
// whose name Go ignores, macOS's .DS_Store and a directory of drafts,
// _drafts/. A file that is no archive fails it, and so does a directory,
// in a normal run and in an update, which writes nothing.
func TestRunListsCorpora(t *testing.T) {
	t.Parallel()
	s := newSandbox(t, "basic")
	s.write("testdata/script/.DS_Store", []byte("Finder's settings.\n"), "a file whose name Go ignores")
	s.write("testdata/script/_drafts/draft.txtar", []byte("A draft.\n"), "a directory whose name Go ignores")
	s.passes(s.normal("echo"))
	for _, tt := range []struct{ entry, why, want string }{
		{"testdata/script/notes.md", "a file that is no archive", "testdata/script/notes.md is no archive a run reads: an archive's file name ends in .txtar, and notes.md doesn't.\nIf it is an archive, give its name the extension .txtar. If not, move it out of the corpus's directory, or delete it."},
		{"testdata/script/old/twice.txtar", "a directory, with an archive in it", "testdata/script/old is no archive a run reads: it is a directory, and an archive is a regular file directly in its corpus's directory.\nMove it out of the corpus's directory, or delete it."},
	} {
		s.write(tt.entry, []byte("An archive, or notes.\n"), tt.why)
		r := s.normal("echo")
		s.fails(r, tt.want)
		s.lacks(r, "TestCorpus/script/")
		before := s.snapshot()
		s.fails(s.update("echo"), tt.want)
		s.unchanged(before)
		s.remove(tt.entry, "the entry removed again")
	}
	s.done()
}

func TestRunSelectsOneHypercase(t *testing.T) {
	t.Parallel()
	s := newSandbox(t, "panic")
	r := s.normal("echo", "-test.run=TestCorpus/script/calm/echo")
	s.passes(r)
	s.lacks(r, "boom")
	s.done()
}

func TestUpdateVarValue(t *testing.T) {
	t.Parallel()
	s := newSandbox(t, "basic")
	r := s.runEnv("", "echo", []string{fixtureUpdate + "=yes"})
	s.fails(r, `FIXTURE_UPDATE_GOLDEN is set to "yes".`, "Set it to 1 to run an update, or unset it.")
	s.done()
}

func TestRegistrationRefusals(t *testing.T) {
	t.Parallel()
	s := newSandbox(t, "basic")
	for _, tt := range []struct{ reg, want string }{
		{"bad-name", `panic: hypercase: the suite name "Echo" breaks the naming rule`},
		{"two-names", "panic: hypercase: two tests are named echo: the suite echo, over hypercase_test.Script, and the suite echo, over hypercase_test.Script. Test names are unique; rename one."},
		{"no-run", "panic: hypercase: the suite echo has no Run."},
		{"two-projects", "panic: hypercase: Register was given a decl.Project a second time."},
		{"unknown", "panic: hypercase: Register was given a int, which is nothing hypercase registers."},
	} {
		r := s.normal(tt.reg)
		s.fails(r, tt.want)
		s.lacks(r, "--- ")
		// The refusal doesn't depend on -run.
		s.fails(s.normal(tt.reg, "-test.run=^$"), tt.want)
	}
	s.fails(s.normal("late"), "Register was called after a test started.")
	s.fails(s.normal("no-project"), "the package registered no decl.Project.")
	s.done()
}
