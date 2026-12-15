package hypercase_test

import (
	"testing"
)

// CrossChecks: assertions that tests commit the same files for every input.

// crossCheckClosing closes the note of a cross-check whose tests don't agree.
const crossCheckClosing = "Fix the code so that the tests agree, or change the cross-check.\nAn update writes no findings."

// TestCrossChecks: a cross-check is checked as the subtest checks/<name>, over the
// cases' committed files. Its findings are the inputs its tests agree on.
// Where the cases of an input differ in a file the cross-check compares, or one
// has the file and another lacks it, the cross-check fails every run, updates
// included, in a note that shows each difference, and an update writes the
// cases and no findings. A cross-check that lists files compares those alone; one
// that lists none compares every file, the inputs file among them. An
// input that only some of the cross-check's tests have a case of fails it too,
// and so does a test that has no case at all.
func TestCrossChecks(t *testing.T) {
	t.Parallel()
	s := newSandbox(t, "cross-checks")
	const values = "testdata/checks/same-values.txt"
	differ := "the cross-check same-values fails: echo and shout don't give the same files for 2 of the 3 inputs they have cases of.\n" +
		"script/differs: values.txt differs (-echo +shout):\n- A1 6\n+ A1 7\n" +
		"script/lacks: echo has values.txt, and shout has none.\n" + crossCheckClosing

	// The update writes the cases, and the findings of the cross-check whose
	// tests agree. The other cross-check fails it.
	r := s.update("cross-checks")
	s.fails(r, differ)
	s.contains(r, "--- PASS: TestCorpus/checks/same-files", "--- FAIL: TestCorpus/checks/same-values")
	s.hasSections("testdata/script/differs.txtar", map[string]string{"out/echo/values.txt": "A1 6\n", "out/shout/values.txt": "A1 7\n"})
	s.cat("testdata/checks/same-files.txt")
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
	s.fails(r, "the cross-check same-values fails: echo and shout don't give the same files for 3 of the 3 inputs they have cases of.\n"+
		"script/agrees: inputs differs (-echo +shout):\n  values.txt\n-   in/do/out/values.txt\n+   in/shout/out/values.txt\n",
		"script/lacks: shout has b.txt, and echo has none.\n")

	// Once shout prints what echo prints, the cross-check's tests agree on
	// every input, and the update writes its findings.
	s.edit("testdata/script/differs.txtar", "shout now prints 6 for A1", set("in/shout/out/values.txt", "A1 6\n"))
	s.edit("testdata/script/lacks.txtar", "shout now prints a value for A1", set("in/shout/out/values.txt", "A1 6\n"))
	s.passes(s.update("cross-checks"))
	s.cat(values)
	s.passes(s.normal("cross-checks"))

	// An input that one of the cross-check's tests has no case of fails the
	// cross-check, beside the case that has no files.
	s.edit("testdata/script/agrees.txtar", "shout's case of the input is not committed", drop("out/shout/"))
	s.fails(s.normal("cross-checks"), "the cross-check same-values fails: echo and shout don't give the same files for 1 of the 3 inputs they have cases of.\n"+
		"script/agrees: echo has a case, and shout has none.\n"+crossCheckClosing)
	s.passes(s.update("cross-checks"))
	s.passes(s.normal("cross-checks"))

	// A test that has no case at all fails the cross-check by its name.
	s.fails(s.update("cross-check-unknown-test"), "the cross-check same-values fails: it names the test nosuch, and no test of that name has a case of an input under the corpus root.\nName a test that a package under the corpus root registers.\nAn update writes no findings.")
	s.done()
}

// TestCrossCheckPatterns: a cross-check by pattern pairs each test its first
// pattern matches with the test its other pattern names with the same
// words in place of the *, which stands for whole words: *-again pairs
// echo-again with echo and shout-again with shout, and pairs nothing with
// again. Its findings are the case of each group's first test of each
// input the group agrees on. A test the patterns name that has no case
// fails the cross-check by the pair, and so does a first pattern that
// matches no test.
func TestCrossCheckPatterns(t *testing.T) {
	t.Parallel()
	s := newSandbox(t, "cross-checks")
	r := s.update("cross-check-patterns")
	s.passes(r)
	s.contains(r, "--- PASS: TestCorpus/checks/twins")
	s.cat("testdata/checks/twins.txt")
	s.passes(s.normal("cross-check-patterns"))

	s.fails(s.update("cross-check-pattern-no-partner"), "the cross-check twins fails: it pairs lone-again with lone, and no test of that name has a case of an input under the corpus root.\nGive patterns that name tests a package under the corpus root registers.\nAn update writes no findings.")
	s.fails(s.update("cross-check-pattern-no-match"), "the cross-check twins fails: no test whose name *-twice matches has a case of an input under the corpus root.\nGive a pattern that matches a test a package under the corpus root registers.\nAn update writes no findings.")
	s.done()
}

// TestCrossCheckPatternDiffers: where one group of a cross-check by
// pattern differs, the cross-check fails with that group's differences
// alone, and the group that agrees says nothing.
func TestCrossCheckPatternDiffers(t *testing.T) {
	t.Parallel()
	s := newSandbox(t, "cross-checks")
	r := s.update("cross-check-patterns-differ")
	s.fails(r, "the cross-check twins fails: shout-again and shout don't give the same files for 2 of the 3 inputs they have cases of.\n"+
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
		{"cross-check-one-test", "panic: hypercase: the cross-check same-values names fewer than two tests, so it has nothing to compare. Give it the name of each test whose cases commit the same files."},
		{"cross-check-bad-test", `panic: hypercase: the cross-check same-values gives the test "Shout", which is neither a test's name, which is lowercase ASCII letters and digits, in words joined by single hyphens, starting with a letter, nor a pattern, which is a test's name in which one word is *. Give the test's name, or a pattern.`},
		{"cross-check-bad-pattern", `panic: hypercase: the cross-check same-values gives the test "ech*", which is neither a test's name, which is lowercase ASCII letters and digits, in words joined by single hyphens, starting with a letter, nor a pattern, which is a test's name in which one word is *. Give the test's name, or a pattern.`},
		{"cross-check-name-and-pattern", "panic: hypercase: the cross-check same-values gives *-again and echo, one a test's name and the other a pattern. Give every test by name, or every test by pattern."},
		{"cross-check-star-first", "panic: hypercase: the cross-check same-values gives * first. The first pattern picks the tests the cross-check pairs, and * picks every test, the tests the other patterns name among them, which have no partner. Give a pattern first that picks fewer tests."},
		{"cross-check-test-twice", "panic: hypercase: the cross-check same-values gives the test echo twice. Give each test once."},
		{"cross-check-empty-file", "panic: hypercase: the cross-check same-values lists a file with no name. Give each file it compares by its path under out/<test>/."},
		{"cross-check-file-twice", "panic: hypercase: the cross-check same-values lists the file values.txt twice. List each file it compares once."},
		{"cross-check-twice", "panic: hypercase: two cross-checks are named same-files. Cross-check names are unique per package; rename one."},
		{"cross-check-and-check", "panic: hypercase: a corpus check and a cross-check are named same-values. Their findings share testdata/checks/, so a name is unique among a package's corpus checks, hypotheses and cross-checks; rename one."},
		{"check-and-cross-check", "panic: hypercase: a corpus check and a cross-check are named same-values. Their findings share testdata/checks/, so a name is unique among a package's corpus checks, hypotheses and cross-checks; rename one."},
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
