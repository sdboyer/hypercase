package hypercase_test

import (
	"testing"
)

// CrossChecks: assertions that tests commit the same files for every input.

// crossCheckClosing closes the note of a cross-check whose tests don't agree.
const crossCheckClosing = "Fix the code so that the tests agree, or change the cross-check.\nAn update writes no findings."

// TestCrossChecks: a cross-check is checked as the subtest checks/<name>, over the
// hypercases' committed files. Its findings are the inputs its tests agree on.
// Where the hypercases of an input differ in a file the cross-check compares, or one
// has the file and another lacks it, the cross-check fails every run, updates
// included, in a note that shows each difference, and an update writes the
// hypercases and no findings. A cross-check that lists files compares those alone; one
// that lists none compares every file, the inputs file among them. An
// input that only some of the cross-check's tests have a hypercase of fails it too,
// and so does a test that has no hypercase at all, or two: where no package
// registers it, an update skips the cross-check, and a normal run fails on
// it.
func TestCrossChecks(t *testing.T) {
	t.Parallel()
	s := newSandbox(t, "cross-checks")
	const values = "testdata/hypercase/go/_top/checks/same-values.txt"
	differ := "the cross-check same-values fails: echo and shout don't give the same files for 2 of the 3 inputs they have hypercases of.\n" +
		"script/differs: values.txt differs (-echo +shout):\n- A1 6\n+ A1 7\n" +
		"script/lacks: echo has values.txt, and shout has none.\n" + crossCheckClosing

	// The update writes the hypercases, and the findings of the cross-check whose
	// tests agree. The other cross-check fails it.
	r := s.update("cross-checks")
	s.fails(r, differ)
	s.contains(r, "--- PASS: TestCorpus/checks/same-files", "--- FAIL: TestCorpus/checks/same-values")
	s.hasSections("testdata/script/differs.txtar", map[string]string{"out/echo/go/values.txt": "A1 6\n", "out/shout/go/values.txt": "A1 7\n"})
	s.cat("testdata/hypercase/go/_top/checks/same-files.txt")
	if s.exists(values) {
		t.Errorf("the update wrote %s, the findings of a cross-check that fails", values)
	}

	// A normal run fails on the same cross-check, with the same note, and
	// writes nothing.
	before := s.snapshot()
	s.fails(s.normal("cross-checks"), differ)
	s.unchanged(before)
	s.note("a normal run gives the same note, and writes nothing")

	// A cross-check that lists no files compares every file. echo and shout
	// read different instructions, so their inputs files differ on every
	// input.
	r = s.update("cross-check-every-file")
	s.fails(r, "the cross-check same-values fails: echo and shout don't give the same files for 3 of the 3 inputs they have hypercases of.\n"+
		"script/agrees: inputs differs (-echo +shout):\n  values.txt\n-   in/do/out/values.txt\n+   in/shout/out/values.txt\n",
		"script/lacks: shout has b.txt, and echo has none.\n")

	// Once shout prints what echo prints, the cross-check's tests agree on
	// every input, and the update writes its findings.
	s.edit("testdata/script/differs.txtar", "shout now prints 6 for A1", set("in/shout/out/values.txt", "A1 6\n"))
	s.edit("testdata/script/lacks.txtar", "shout now prints a value for A1", set("in/shout/out/values.txt", "A1 6\n"))
	s.passes(s.update("cross-checks"))
	s.cat(values)
	s.passes(s.normal("cross-checks"))

	// An input that one of the cross-check's tests has no hypercase of fails the
	// cross-check, beside the hypercase that has no files.
	s.edit("testdata/script/agrees.txtar", "shout's hypercase of the input is not committed", drop("out/shout/go/"))
	s.fails(s.normal("cross-checks"), "the cross-check same-values fails: echo and shout don't give the same files for 1 of the 3 inputs they have hypercases of.\n"+
		"script/agrees: echo has a hypercase, and shout has none.\n"+crossCheckClosing)
	s.passes(s.update("cross-checks"))
	s.passes(s.normal("cross-checks"))

	// A test that has no hypercase at all fails the cross-check by its name. No
	// package registers it, so another package's update may yet write its
	// hypercases: the update skips the cross-check, and a normal run fails on
	// it.
	unknown := "it names the test nosuch, and no test of that name has a hypercase of an input under the corpus root.\nName a test that a package under the corpus root registers."
	r = s.update("cross-check-unknown-test")
	s.passes(r)
	s.contains(r, "--- SKIP: TestCorpus/checks/same-values", "the cross-check same-values can't be checked yet: "+unknown+crossCheckLater)
	s.fails(s.normal("cross-check-unknown-test"), "the cross-check same-values fails: "+unknown+"\nAn update writes no findings.")

	// So does a cross-check none of whose tests has a hypercase, which compares
	// nothing.
	s.fails(s.normal("cross-check-no-hypercases"), "the cross-check same-values fails: it names the tests nosuch and nothing, and no test of those names has a hypercase of an input under the corpus root.\nName tests that a package under the corpus root registers.\nAn update writes no findings.")
	s.done()
}

// crossCheckLater ends the note of a cross-check an update skips.
const crossCheckLater = "\nThe module's update runs packages at once, so another package's update may yet write the files it compares, and this update writes no findings for the cross-check. An update checks it once those files settle, and until then a normal run fails on it."

// TestCrossCheckUnsettled: the module's update runs packages at once, so
// a cross-check over a test another package registers may read that
// test's files before that package's update writes them. Where such a
// cross-check fails in an update, the update skips it and writes no
// findings for it; a normal run fails on it, and an update checks it once
// the other package has written its files. Here . registers echo and the
// cross-check same-values, and ./b registers shout.
func TestCrossCheckUnsettled(t *testing.T) {
	t.Parallel()
	s := newSandbox(t, "cross-checks-shared")
	const findings = "testdata/hypercase/go/_top/checks/same-values.txt"
	notWritten := func() {
		t.Helper()
		if s.exists(findings) {
			t.Errorf("the update wrote %s, though it skipped the cross-check", findings)
		}
	}

	// ./b's update hasn't written shout's hypercases yet.
	noShout := "it names the test shout, and no test of that name has a hypercase of an input under the corpus root.\nName a test that a package under the corpus root registers."
	r := s.update("cross-checks-a")
	s.passes(r)
	s.contains(r, "--- SKIP: TestCorpus/checks/same-values", "the cross-check same-values can't be checked yet: "+noShout+crossCheckLater)
	notWritten()
	s.fails(s.normal("cross-checks-a"), "the cross-check same-values fails: "+noShout+"\nAn update writes no findings.")
	s.passes(s.run("b", "cross-checks-b", true))
	s.passes(s.update("cross-checks-a"))
	s.cat(findings)
	s.passes(s.normal("cross-checks-a"))

	// A change moves both tests' values. .'s update has written echo's,
	// and ./b's hasn't yet written shout's, so the cross-check compares
	// echo's new values with shout's old ones.
	s.edit("testdata/script/agrees.txtar", "echo now prints 7 for A1", set("in/do/out/values.txt", "A1 7\n"))
	s.edit("testdata/script/agrees.txtar", "shout now prints 7 for A1", set("in/shout/out/values.txt", "A1 7\n"))
	differs := "echo and shout don't give the same files for 1 of the 1 inputs they have hypercases of.\nscript/agrees: values.txt differs (-echo +shout):\n- A1 7\n+ A1 6\nFix the code so that the tests agree, or change the cross-check."
	before := s.read(findings)
	r = s.update("cross-checks-a")
	s.passes(r)
	s.contains(r, "--- SKIP: TestCorpus/checks/same-values", "the cross-check same-values can't be checked yet: "+differs+crossCheckLater)
	if got := s.read(findings); string(got) != string(before) {
		t.Errorf("the update rewrote %s, though it skipped the cross-check:\n%s", findings, got)
	}
	s.fails(s.normal("cross-checks-a"), "the cross-check same-values fails: "+differs+"\nAn update writes no findings.")
	s.passes(s.run("b", "cross-checks-b", true))
	s.passes(s.update("cross-checks-a"))
	s.passes(s.normal("cross-checks-a"))
	s.done()
}

// TestCrossCheckPatterns: a cross-check by pattern pairs each test its first
// pattern matches with the test its other pattern names with the same
// words in place of the *, which stands for whole words: *-again pairs
// echo-again with echo and shout-again with shout, and pairs nothing with
// again. Its findings are the hypercase of each group's first test of each
// input the group agrees on. A test the patterns name that has no hypercase
// fails the cross-check by the pair, and so does a first pattern that
// matches no test; where no package registers those tests, an update
// skips the cross-check, and a normal run fails on it.
func TestCrossCheckPatterns(t *testing.T) {
	t.Parallel()
	s := newSandbox(t, "cross-checks")
	r := s.update("cross-check-patterns")
	s.passes(r)
	s.contains(r, "--- PASS: TestCorpus/checks/twins")
	s.cat("testdata/hypercase/go/_top/checks/twins.txt")
	s.passes(s.normal("cross-check-patterns"))

	// No package registers lone, nor a test *-twice matches, so another
	// package's update may yet write their hypercases: an update skips the
	// cross-check, and a normal run fails on it.
	for _, tt := range []struct{ reg, why string }{
		{"cross-check-pattern-no-partner", "it pairs lone-again with lone, and no test of that name has a hypercase of an input under the corpus root.\nGive patterns that name tests a package under the corpus root registers."},
		{"cross-check-pattern-no-match", "no test whose name *-twice matches has a hypercase of an input under the corpus root.\nGive a pattern that matches a test a package under the corpus root registers."},
	} {
		r := s.update(tt.reg)
		s.passes(r)
		s.contains(r, "--- SKIP: TestCorpus/checks/twins", "the cross-check twins can't be checked yet: "+tt.why+crossCheckLater)
		s.fails(s.normal(tt.reg), "the cross-check twins fails: "+tt.why+"\nAn update writes no findings.")
	}
	s.done()
}

// TestCrossCheckPatternDiffers: where one group of a cross-check by
// pattern differs, the cross-check fails with that group's differences
// alone, and the group that agrees says nothing.
func TestCrossCheckPatternDiffers(t *testing.T) {
	t.Parallel()
	s := newSandbox(t, "cross-checks")
	r := s.update("cross-check-patterns-differ")
	s.fails(r, "the cross-check twins fails: shout-again and shout don't give the same files for 2 of the 3 inputs they have hypercases of.\n"+
		"script/differs: values.txt differs (-shout-again +shout):\n- A1 6\n+ A1 7\n"+
		"script/lacks: shout-again has values.txt, and shout has none.\n"+crossCheckClosing)
	s.lacks(r, "echo-again and echo")
	s.done()
}

// TestCrossCheckRefusals: a cross-check has a name under the naming rule, which no
// other corpus check, hypothesis or cross-check of its package has, two tests
// or more, each given once, all by a name under the naming rule or all by
// a pattern, a name with * for one of its words, and not * first, files
// each listed once by a path, and a description.
func TestCrossCheckRefusals(t *testing.T) {
	t.Parallel()
	s := newSandbox(t, "cross-checks")
	for _, tt := range []struct{ reg, want string }{
		{"cross-check-bad-name", `panic: hypercase: the cross-check name "Same" breaks the naming rule: lowercase ASCII letters and digits, in words joined by single hyphens, starting with a letter. Rename the cross-check.`},
		{"cross-check-one-test", "panic: hypercase: the cross-check same-values names fewer than two tests, so it has nothing to compare. Give it the name of each test whose hypercases commit the same files."},
		{"cross-check-bad-test", `panic: hypercase: the cross-check same-values gives the test "Shout", which is neither a test's name, which is lowercase ASCII letters and digits, in words joined by single hyphens, starting with a letter, nor a pattern, which is a test's name in which one word is *. Give the test's name, or a pattern.`},
		{"cross-check-bad-pattern", `panic: hypercase: the cross-check same-values gives the test "ech*", which is neither a test's name, which is lowercase ASCII letters and digits, in words joined by single hyphens, starting with a letter, nor a pattern, which is a test's name in which one word is *. Give the test's name, or a pattern.`},
		{"cross-check-name-and-pattern", "panic: hypercase: the cross-check same-values gives *-again and echo, one a test's name and the other a pattern. Give every test by name, or every test by pattern."},
		{"cross-check-star-first", "panic: hypercase: the cross-check same-values gives * first. The first pattern picks the tests the cross-check pairs, and * picks every test, the tests the other patterns name among them, which have no partner. Give a pattern first that picks fewer tests."},
		{"cross-check-test-twice", "panic: hypercase: the cross-check same-values gives the test echo twice. Give each test once."},
		{"cross-check-empty-file", "panic: hypercase: the cross-check same-values lists a file with no name. Give each file it compares by its path under out/<test>/<lang>/."},
		{"cross-check-file-twice", "panic: hypercase: the cross-check same-values lists the file values.txt twice. List each file it compares once."},
		{"cross-check-twice", "panic: hypercase: two cross-checks are named same-files. Cross-check names are unique per package; rename one."},
		{"cross-check-and-check", "panic: hypercase: a corpus check and a cross-check are named same-values. Their findings share checks/ in the package's harness directory, so a name is unique among a package's corpus checks, hypotheses and cross-checks; rename one."},
		{"check-and-cross-check", "panic: hypercase: a corpus check and a cross-check are named same-values. Their findings share checks/ in the package's harness directory, so a name is unique among a package's corpus checks, hypotheses and cross-checks; rename one."},
	} {
		r := s.normal(tt.reg)
		s.fails(r, tt.want)
		s.lacks(r, "--- ")
	}
	// The run fails on the description, and the cross-check is still checked.
	r := s.update("cross-check-no-description")
	s.fails(r, "the cross-check same-values has no description.\nAdd one: it says what the cross-check's tests have in common, in prose.")
	s.contains(r, "--- PASS: TestCorpus/checks/same-files")
	s.done()
}
