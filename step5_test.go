package hypercase_test

import (
	"bytes"
	"strings"
	"testing"
)

// Step 5: suites and the matrix.

func TestTwoTests(t *testing.T) {
	t.Parallel()
	s := newSandbox(t, "two-tests")
	s.passes(s.normal("echo-shout"))
	// A change to what one test writes fails only its hypercase.
	twice := string(s.read("testdata/script/twice.txtar"))
	s.write("testdata/script/twice.txtar", []byte(strings.Replace(twice, "-- in/shout/out/values.txt --\nA1 SIX\n", "-- in/shout/out/values.txt --\nA1 SEVEN\n", 1)), "shout now prints SEVEN")
	s.fails(s.normal("echo-shout"), "--- PASS: TestCorpus/script/twice/echo", "--- FAIL: TestCorpus/script/twice/shout", "out/shout/values.txt differs")
	s.done()
}

func TestGapMarksOneHypercase(t *testing.T) {
	t.Parallel()
	s := newSandbox(t, "two-tests")
	marked := string(s.read("testdata/script/gap.txtar"))
	marked = strings.Replace(marked, "-- in/do/out/values.txt --\nA1 6\n", "-- in/do/out/values.txt --\nA1 7\n", 1)
	marked = strings.Replace(marked, "-- in/shout/out/values.txt --\nA1 SIX!\n", "-- in/shout/out/values.txt --\nA1 SEVEN!\n", 1)
	s.write("testdata/script/gap.txtar", []byte(marked), "both tests now print something else")
	want := []string{
		"--- FAIL: TestCorpus/script/gap/echo",
		"out/echo/values.txt differs (-golden +got):",
		"--- FAIL: TestCorpus/script/gap/shout",
		`gaps, line 1, marks the hypercase: "shout/go A1 is SIX, not SIX!. Waits on sheets#11."`,
	}
	s.fails(s.normal("echo-shout"), want...)
	// The update writes echo's hypercase, and leaves shout's as committed.
	s.fails(s.update("echo-shout"), `gaps, line 1, marks the hypercase: "shout/go A1 is SIX, not SIX!. Waits on sheets#11."`)
	s.catInput("testdata/script/gap.txtar")
	s.bytesAre(harnessDir(".")+"script/gap.hypercase/out/echo/values.txt", "A1 7\n")
	s.bytesAre(harnessDir(".")+"script/gap.hypercase/out/shout/values.txt", "A1 SIX!\n")
	r := s.normal("echo-shout")
	s.fails(r, "--- PASS: TestCorpus/script/gap/echo", "--- FAIL: TestCorpus/script/gap/shout")
	s.done()
}

func TestInputNames(t *testing.T) {
	t.Parallel()
	s := newSandbox(t, "two-corpora")
	// Two archives with one name in two corpora are two inputs.
	r := s.normal("two-corpora")
	s.passes(r)
	s.contains(r, "--- PASS: TestCorpus/script/twice/echo", "--- PASS: TestCorpus/other/twice/shout")
	s.lacks(r, "TestCorpus/script/twice/shout", "TestCorpus/other/twice/echo")
	s.done()
}

func TestProbes(t *testing.T) {
	t.Parallel()
	s := newSandbox(t, "probes")
	stale, no := s.read("testdata/script/stale.txtar"), s.read("testdata/script/no.txtar")
	want := []string{
		"--- PASS: TestCorpus/script/yes/echo",
		// A skipped hypercase isn't run, so its test can't fail: no states
		// circular, which echo's test reads, and echo didn't run to err.
		"--- SKIP: TestCorpus/script/no/echo",
		"echo's probe says the input isn't for it: already serves 4",
		"--- FAIL: TestCorpus/script/noreason/echo",
		"echo's probe said the input isn't for it, and gave no reason.\nFix the probe: when it says no, it says why.",
		"out/echo/values.txt is recorded, and echo's probe says the input isn't for it: no formulas\nIf the suite should run on the input, fix the probe. If not, delete the file by hand; FIXTURE_UPDATE_GOLDEN=1 go test ./... leaves it in place.",
		"gaps, line 1, marks the hypercase, and echo's probe says the input isn't for it: no formulas\nRemove the line, or fix the probe.",
		"echo's probe panicked: probe overflow\nFix the probe. An update writes nothing for this hypercase.",
	}
	panics := s.read("testdata/script/panics.txtar")
	s.fails(s.normal("probe"), want...)
	s.fails(s.update("probe"), want[1:]...)
	s.same("testdata/script/stale.txtar", stale)
	s.same("testdata/script/no.txtar", no)
	s.same("testdata/script/panics.txtar", panics)
	// Marked as a known gap, a panic in a probe is recorded like one in a
	// run, as error.txt.
	s.write("testdata/script/panics.txtar", append(panics, "-- gaps --\necho/go The probe reads every cell. Waits on sheets#13.\n"...), "mark the hypercase as a known gap")
	s.contains(s.update("probe"), "--- PASS: TestCorpus/script/panics/echo")
	s.catInput("testdata/script/panics.txtar")
	s.bytesAre(harnessDir(".")+"script/panics.hypercase/out/echo/error.txt", "probe overflow\nin github.com/sdboyer/hypercase_test.steeredProbe\n")
	s.contains(s.normal("probe"), "--- PASS: TestCorpus/script/panics/echo")
	s.done()
}

// TestProbeRegistry: the registry records whether each suite has a probe,
// so dropping a suite's probe changes what the package registers.
func TestProbeRegistry(t *testing.T) {
	t.Parallel()
	s := newSandbox(t, "probes")
	if !bytes.Contains(s.read("testdata/hypercase/go/_top/registry.json"), []byte("\n      \"probe\": true,\n")) {
		t.Error("the registry of a suite with a probe should record probe true")
	}
	s.fails(s.normal("probe-none", "-test.run=TestCorpus/script/yes$/"), "testdata/hypercase/go/_top/registry.json differs from what the package registers (-committed +registered):", `-       "probe": true,`, `+       "probe": false,`)
	s.passes(s.update("probe-none", "-test.run=TestCorpus/script/yes$/"))
	if !bytes.Contains(s.read("testdata/hypercase/go/_top/registry.json"), []byte("\n      \"probe\": false,\n")) {
		t.Error("the update should record probe false for a suite without a probe")
	}
	s.passes(s.normal("probe-none", "-test.run=TestCorpus/script/yes$/"))
	s.done()
}

// TestProbeSkipsTheCheck: without the probe, the test runs on the input the
// probe skipped, and fails it for not erring.
func TestProbeSkipsTheCheck(t *testing.T) {
	t.Parallel()
	s := newSandbox(t, "probes")
	s.fails(s.normal("probe-none", "-test.run=TestCorpus/script/no$/"), "--- FAIL: TestCorpus/script/no/echo", "echo failed:\n  no error, and the input states one of circular")
	s.done()
}

func TestAppliesToNoInput(t *testing.T) {
	t.Parallel()
	s := newSandbox(t, "no-input")
	want := "the suite echo applies to no input: its probe says no to every input of script.\nA suite that applies to no input checks nothing. Add an input it applies to, or fix the probe."
	s.fails(s.normal("probe"), "--- SKIP: TestCorpus/script/a/echo", "--- SKIP: TestCorpus/script/b/echo", want)
	s.fails(s.update("probe"), want)
	// With -run leaving a hypercase out, the verdict isn't given.
	r := s.normal("probe", "-test.run=TestCorpus/script/a/")
	s.passes(r)
	s.lacks(r, "applies to no input")

	empty := newSandbox(t, "empty-corpus")
	empty.fails(empty.normal("echo"), "the suite echo applies to no input: its corpus, testdata/script/, holds no archive whose hypercases run.\nA suite that applies to no input checks nothing. Add an input it applies to.")
	s.transcript.WriteString(empty.transcript.String())
	s.done()
}

func TestDeclaredOutputs(t *testing.T) {
	t.Parallel()
	s := newSandbox(t, "outputs")
	before := map[string][]byte{}
	for _, n := range []string{"undeclared", "streams", "matched-twice"} {
		before[n] = s.read("testdata/script/" + n + ".txtar")
	}
	want := []string{
		"--- PASS: TestCorpus/script/declared/echo",
		"out/echo/notes.txt is not declared.\nDeclare it in echo's Outputs, with a description, or fix the code. An update writes nothing for this hypercase.",
		"out/echo/stdout.txt, which holds what the run wrote to stdout, is not declared.",
		"out/echo/stderr.txt, which holds what the run wrote to stderr, is not declared.",
		"out/echo/error.txt, which holds the error the test wrote, is not declared.",
		"out/echo/a.txt matches two of echo's output declarations, ?.txt and a.txt.\nChange the patterns so that one declaration matches each file. An update writes nothing for this hypercase.",
	}
	r := s.normal("narrow")
	s.fails(r, want...)
	// An undeclared file isn't compared, so it has no golden to miss.
	s.lacks(r, "has no golden")
	s.fails(s.update("narrow"), want[1:]...)
	for n, data := range before {
		s.same("testdata/script/"+n+".txtar", data)
	}
	s.done()
}

func TestOutputWithoutDescription(t *testing.T) {
	t.Parallel()
	s := newSandbox(t, "missing-golden")
	want := "the suite echo declares the output values.txt with no description.\nAdd one: it says what the files hold, in prose."
	s.fails(s.update("output-nodesc"), want)
	s.catInput("testdata/script/twice.txtar")
	if !s.exists(harnessDir(".") + "script/twice.hypercase/out/echo/values.txt") {
		t.Error("the update didn't write outputs")
	}
	s.fails(s.normal("output-nodesc"), want)
	s.done()
}

func TestSuiteRefusals(t *testing.T) {
	t.Parallel()
	s := newSandbox(t, "basic")
	for _, tt := range []struct{ reg, want string }{
		{"bad-pattern", `panic: hypercase: the suite echo declares an output with the pattern "values[.txt", which is not a pattern of slash paths under out/echo/ in the syntax of path.Match.`},
		{"bad-pattern-path", `panic: hypercase: the suite echo declares an output with the pattern "../values.txt", which is not a pattern`},
		{"via-pattern", `panic: hypercase: the suite echo declares an output with the pattern "via/echo/values.txt", under via/, where an inputs file names a file morphism's product. Declare the output outside via/.`},
		{"via-class", `panic: hypercase: the suite echo declares an output with the pattern "[v]ia/echo/*", under via/, where an inputs file names a file morphism's product. Declare the output outside via/.`},
		{"corpus-set", `panic: hypercase: the suite echo consumes hypercase_test.Script and names the Corpus "script". Only a suite over the raw input view, fs.FS, names a Corpus: the type a suite consumes says which archives it runs over. Remove Corpus.`},
		{"bad-dir", `panic: hypercase: the corpus type hypercase_test.Script declares the directory "Script", which breaks the naming rule`},
		{"two-roots", `panic: hypercase: Register was given hypercase.Root a second time, with "b".`},
		{"bad-root", `panic: hypercase: hypercase.Root was given "/abs", which is not a clean slash path relative to the module root, such as walkthrough/step05, or .. for the directory above it. Pass the corpus root's path.`},
		{"two-root-packages", "panic: hypercase: Register was given hypercase.RootPackage a second time."},
	} {
		r := s.normal(tt.reg)
		s.fails(r, tt.want)
		s.lacks(r, "--- ")
	}
	s.done()
}

func TestRegistry(t *testing.T) {
	t.Parallel()
	s := newSandbox(t, "basic")
	s.passes(s.normal("echo"))
	s.cat("testdata/hypercase/go/_top/registry.json")
	// A new suite changes what the package registers.
	s.fails(s.normal("echo-shout"), "testdata/hypercase/go/_top/registry.json differs from what the package registers (-committed +registered):", `+       "name": "shout",`, "Run FIXTURE_UPDATE_GOLDEN=1 go test ./... to write it, and read the diff before committing.")
	s.passes(s.update("echo-shout"))
	s.passes(s.normal("echo-shout"))
	full := s.read("testdata/hypercase/go/_top/registry.json")

	s.remove("testdata/hypercase/go/_top/registry.json", "the registry is lost")
	lost := s.normal("echo-shout")
	s.fails(lost, "testdata/hypercase/go/_top/registry.json is missing. It records what the package registers, for tools and for the root-package check.\nRun FIXTURE_UPDATE_GOLDEN=1 go test ./... to write it.")
	s.lacks(lost, "testdata/hypercase/go/_top can't be read")
	// The registry holds what was registered, whichever hypercases -run selects.
	s.passes(s.update("echo-shout", "-test.run=TestCorpus/script/twice/shout"))
	s.same("testdata/hypercase/go/_top/registry.json", full)

	// A harness directory with no registry, such as one whose first
	// registry write was cut short, fails a normal run, where no write
	// runs. An update passes over it, since it may be another package's
	// write still running.
	s.write("testdata/hypercase/go/b/.hypercase-tmp-registry.json-99", []byte("{\n"), "a write of b's registry, killed after b was removed")
	s.fails(s.normal("echo-shout"), "testdata/hypercase/go/b can't be read: it has no registry.json, the package's registry, only a temp file a write of it left, so the run can't tell what corpus root it names, or the update that writes it.\nDelete it, or run the update that writes its registry.json.")
	s.passes(s.update("echo-shout"))
	s.removeAll("testdata/hypercase/go/b", "b's directory is deleted")
	// A temp file beside the package's own registry fails every run.
	s.write("testdata/hypercase/go/_top/.hypercase-tmp-registry.json-99", []byte("{\n"), "a write of the registry was killed")
	want := "testdata/hypercase/go/_top/.hypercase-tmp-registry.json-99 is a temp file left by a write that was cut short.\nDelete it."
	s.fails(s.normal("echo-shout"), want)
	s.fails(s.update("echo-shout"), want)
	s.remove("testdata/hypercase/go/_top/.hypercase-tmp-registry.json-99", "the temp file is deleted")

	// A corpus check changes what the package registers too: the registry
	// lists each by name, with its description, sorted by name.
	s.fails(s.normal("echo-shout-checks"), "testdata/hypercase/go/_top/registry.json differs from what the package registers (-committed +registered):",
		"+       \"name\": \"hypercases\",\n        +       \"description\": \"Lists every hypercase,", "+       \"name\": \"none\",\n        +       \"description\": \"Gives the findings it was declared with.\"")
	s.passes(s.update("echo-shout-checks"))
	s.passes(s.normal("echo-shout-checks"))
	s.cat("testdata/hypercase/go/_top/registry.json")
	s.done()
}

// TestModuleRootCheckPlace: the module-root corpus's check runs in the
// module's root package, or in a package elsewhere that names the module
// root with hypercase.Root("."). b, which registers the check and names no
// corpus root, is refused. Once the root package registers no check, b
// registers it, naming the module root, and its runs pass, and so does
// the root package's.
func TestModuleRootCheckPlace(t *testing.T) {
	t.Parallel()
	s := newSandbox(t, "shared")
	s.fails(s.run("b", "pkg-b-root", false), "the package registers the root-package check for the module-root corpus, and is not the module's root package")
	s.passes(s.update("pkg-a-noroot"))
	s.passes(s.run("b", "pkg-b-root-named", true))
	s.passes(s.run("b", "pkg-b-root-named", false))
	s.passes(s.normal("pkg-a-noroot"))
	s.done()
}
