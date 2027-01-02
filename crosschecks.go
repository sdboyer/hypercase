package hypercase

import (
	"errors"
	"fmt"
	"maps"
	"slices"
	"strings"

	"github.com/sdboyer/hypercase/archive"
	"github.com/sdboyer/hypercase/internal/crosscheck"
	"github.com/sdboyer/hypercase/internal/diff"
)

// A CrossCheck says that two or more tests give the same result for every
// input. The hypercases of the cross-check's tests that share an input have
// addresses that differ only in the test, and the cross-check says that
// those hypercases commit the same files. A test of one name in two languages
// needs none: it is one test, whose hypercases the root-package check compares
// across the languages (see [RootPackage]).
//
// It gives its tests by name, or by pattern, where it pairs many tests at
// once. A pattern is a test's name in which one word is *, which stands
// for one or more words. The first pattern picks the tests: each test its
// pattern matches is paired with the test each other pattern names when its
// * stands for the same words. So *-iterative and * pair
// evaluate-iterative with evaluate, and every other test whose name ends in
// -iterative with its twin.
//
// The package that registers it, with [Register] or [Own], owns it, and
// [Test] checks it as the subtest checks/<Name>, once the package's hypercases
// have run, as it runs a corpus check. The cross-check reads the hypercases'
// committed files and runs no test, so its tests may be of any package
// under the corpus root.
//
// For each group of tests it pairs, the cross-check covers each input that
// at least one of the group's tests has a hypercase of, which is a hypercase with
// committed files. It fails where the hypercases of such an input differ, and
// where some of the group's tests have a hypercase of the input and others have
// none, and where one of its tests has no hypercase at all. A failing
// cross-check fails every run, updates included, but for a failure in the
// module's update that rests on a test another package registers: the
// update runs packages at once, so that package's update may yet write the
// files the cross-check compares, and the cross-check is skipped, with no
// findings written, until they settle.
//
// Its findings are a golden, checks/<Name>.txt in the package's harness
// directory, as a corpus check's are: for each group, the address of the
// first test's hypercase of each input the group agrees on, one per line.
type CrossCheck struct {
	// Name names the cross-check, and its findings' file, under the naming
	// rule. It is unique among the package's corpus checks, hypotheses and
	// cross-checks, whose findings share checks/ in the package's harness
	// directory.
	Name string
	// Description says what the tests have in common. It is required.
	Description string
	// Tests gives the tests the cross-check relates, two or more, each
	// once: all by name, or all by pattern.
	Tests []string
	// Files lists the files the cross-check compares, by their paths under
	// out/<test>/<lang>/, such as values.txt, each once. When it is empty, the
	// cross-check compares every file the hypercases commit, the outcome among
	// them.
	Files []string
}

// A crossCheck is a registered CrossCheck: its tests in the order
// declared, by name or by pattern, and the files it compares, sorted.
type crossCheck struct {
	tests, files []string
}

// addCrossCheck registers a cross-check the package owns, as a check of the
// framework's.
func (r *registrations) addCrossCheck(c CrossCheck) {
	switch {
	case !validName(c.Name):
		refuse(fmt.Sprintf("the cross-check name %q breaks the naming rule: %s. Rename the cross-check.", c.Name, nameRule))
	case len(c.Tests) < 2:
		refuse(fmt.Sprintf("the cross-check %s names fewer than two tests, so it has nothing to compare. Give it the name of each test whose hypercases commit the same files.", c.Name))
	}
	for i, t := range c.Tests {
		switch {
		case !validName(t) && !crosscheck.IsPattern(t):
			refuse(fmt.Sprintf("the cross-check %s gives the test %q, which is neither a test's name, which is %s, nor a pattern, which is a test's name in which one word is *. Give the test's name, or a pattern.", c.Name, t, nameRule))
		case slices.Contains(c.Tests[:i], t):
			refuse(fmt.Sprintf("the cross-check %s gives the test %s twice. Give each test once.", c.Name, t))
		case crosscheck.IsPattern(t) != crosscheck.IsPattern(c.Tests[0]):
			refuse(fmt.Sprintf("the cross-check %s gives %s and %s, one a test's name and the other a pattern. Give every test by name, or every test by pattern.", c.Name, c.Tests[0], t))
		}
	}
	if c.Tests[0] == crosscheck.Star {
		refuse(fmt.Sprintf("the cross-check %s gives * first. The first pattern picks the tests the cross-check pairs, and * picks every test, the tests the other patterns name among them, which have no partner. Give a pattern first that picks fewer tests.", c.Name))
	}
	for i, f := range c.Files {
		switch {
		case f == "":
			refuse(fmt.Sprintf("the cross-check %s lists a file with no name. Give each file it compares by its path under out/<test>/<lang>/.", c.Name))
		case slices.Contains(c.Files[:i], f):
			refuse(fmt.Sprintf("the cross-check %s lists the file %s twice. List each file it compares once.", c.Name, f))
		}
	}
	r.checkCheckName(c.Name, "cross-check")
	r.checks = append(r.checks, Check{Name: c.Name, Description: c.Description, crossCheck: &crossCheck{tests: slices.Clone(c.Tests), files: slices.Sorted(slices.Values(c.Files))}})
}

// evaluateCrossCheck gives a cross-check's findings, for each group of tests
// it pairs, the address of the first test's hypercase of each input the group
// agrees on, or an error that lists each input a group doesn't: one whose
// hypercases differ, with each file that differs, and one that only some of the
// group's tests have a hypercase of. A test the cross-check pairs that has no
// hypercase of any input is an error of its own, and so is a first pattern that
// matches no test.
//
// own names the tests the package registers. The error is an
// *unsettledError where another package's update may yet settle every
// fault it names: each rests on a test the package doesn't register, whose
// registry and committed files that update may yet write. A fault that
// rests on the package's own tests alone is final, since the package wrote
// its hypercases before its checks run.
func evaluateCrossCheck(cl *crossCheck, hypercases []Hypercase, own []string) ([]string, error) {
	files := map[archive.HypercaseID]map[string]map[string][]byte{} // input → test → the hypercase's files
	var inputs []archive.HypercaseID                                // in the hypercases' order
	known := map[string]bool{}                                      // the tests that have a hypercase
	for _, c := range hypercases {
		if len(c.Files) == 0 {
			continue
		}
		in := archive.NewHypercaseID(c.Corpus, c.Archive, c.Input, archive.TestID{})
		if files[in] == nil {
			files[in] = map[string]map[string][]byte{}
			inputs = append(inputs, in)
		}
		files[in][c.Test.Name()] = c.Files
		known[c.Test.Name()] = true
	}
	foreign := func(t string) bool { return !slices.Contains(own, t) }
	groups := crosscheck.Pairs(cl.tests, slices.Sorted(maps.Keys(known)))
	if len(groups) == 0 {
		msg := fmt.Sprintf("no test whose name %s matches has a hypercase of an input under the corpus root.\nGive a pattern that matches a test a package under the corpus root registers.", cl.tests[0])
		return nil, crossCheckError(msg, len(crosscheck.Pairs(cl.tests, own)) == 0)
	}
	var findings, missing, blocks []string
	unsettled := true // whether every fault rests on a test of another package
	for _, g := range groups {
		var none []string // the group's tests that have no hypercase
		for _, t := range g {
			if !known[t] {
				none = append(none, t)
			}
		}
		if len(none) > 0 {
			unsettled = unsettled && !slices.ContainsFunc(none, func(t string) bool { return !foreign(t) })
			switch {
			case crosscheck.IsPattern(cl.tests[0]):
				missing = append(missing, fmt.Sprintf("it pairs %s with %s, and no test of %s has a hypercase of an input under the corpus root.\nGive patterns that name tests a package under the corpus root registers.", g[0], andList(none), thatThose(none)))
			case len(none) == 1:
				missing = append(missing, fmt.Sprintf("it names the test %s, and no test of that name has a hypercase of an input under the corpus root.\nName a test that a package under the corpus root registers.", none[0]))
			default:
				missing = append(missing, fmt.Sprintf("it names the tests %s, and no test of those names has a hypercase of an input under the corpus root.\nName tests that a package under the corpus root registers.", andList(none)))
			}
			continue
		}
		var ins []archive.HypercaseID // the inputs that some test of the group has a hypercase of
		for _, in := range inputs {
			if slices.ContainsFunc(g, func(t string) bool { _, ok := files[in][t]; return ok }) {
				ins = append(ins, in)
			}
		}
		var problems []string
		agree := 0
		for _, in := range ins {
			standing, detail := crosscheck.Compare(g, files[in], cl.files)
			switch standing {
			case crosscheck.Agrees:
				agree++
				findings = append(findings, archive.NewHypercaseID(in.Corpus(), in.Archive(), in.Input(), testID(g[0])).String())
			case crosscheck.Unpaired:
				var have []string
				for _, t := range g {
					if !slices.Contains(detail, t) {
						have = append(have, t)
					}
				}
				problems = append(problems, fmt.Sprintf("%s: %s %s a hypercase, and %s %s none.", in, andList(have), hasHave(have), andList(detail), hasHave(detail)))
			case crosscheck.Differs:
				first := g[0]
				for _, f := range detail {
					a, aok := files[in][first][f]
					for _, t := range g[1:] {
						b, bok := files[in][t][f]
						switch {
						case aok && !bok:
							problems = append(problems, fmt.Sprintf("%s: %s has %s, and %s has none.", in, first, f, t))
						case !aok && bok:
							problems = append(problems, fmt.Sprintf("%s: %s has %s, and %s has none.", in, t, f, first))
						case aok && bok && string(a) != string(b):
							problems = append(problems, fmt.Sprintf("%s: %s differs (-%s +%s):\n%s", in, f, first, t, strings.TrimSuffix(diff.Lines(a, b), "\n")))
						}
					}
				}
			}
		}
		if len(problems) > 0 {
			unsettled = unsettled && slices.ContainsFunc(g, foreign)
			blocks = append(blocks, fmt.Sprintf("%s don't give the same files for %d of the %d inputs they have hypercases of.\n%s", andList(g), len(ins)-agree, len(ins), strings.Join(problems, "\n")))
		}
	}
	if len(blocks) > 0 {
		missing = append(missing, strings.Join(blocks, "\n")+"\nFix the code so that the tests agree, or change the cross-check.")
	}
	if len(missing) > 0 {
		return nil, crossCheckError(strings.Join(missing, "\n"), unsettled)
	}
	return findings, nil
}

// crossCheckError is a cross-check's failure, msg: an *unsettledError
// where another package's update may yet settle it.
func crossCheckError(msg string, unsettled bool) error {
	if unsettled {
		return &unsettledError{clauses: []string{msg}}
	}
	return errors.New(msg)
}

// thatThose is how a message refers to the names of the tests named: that
// name for one, those names for more.
func thatThose(names []string) string {
	if len(names) == 1 {
		return "that name"
	}
	return "those names"
}

// hasHave is the verb for the tests named: has for one, have for more.
func hasHave(names []string) string {
	if len(names) == 1 {
		return "has"
	}
	return "have"
}
