package hypercase

import (
	"fmt"
	"path"
	"slices"
	"strings"

	"github.com/sdboyer/hypercase/internal/crosscheck"
	"github.com/sdboyer/hypercase/internal/diff"
)

// A CrossCheck says that two or more tests give the same result for every
// input. The cases of the cross-check's tests that share an input have
// addresses that differ only in the test, and the cross-check says that
// those cases commit the same files.
//
// The package that registers it, with [Register] or [Own], owns it, and
// [Test] checks it as the subtest checks/<Name>, once the package's cases
// have run, as it runs a corpus check. The cross-check reads the cases'
// committed files and runs no test, so its tests may be of any package
// under the corpus root.
//
// The cross-check covers each input that at least one of its tests has a
// case of, which is a case with committed files. It fails where the cases
// of such an input differ, and where some of its tests have a case of the
// input and others have none. A failing cross-check fails every run,
// updates included.
//
// Its findings are a golden, testdata/checks/<Name>.txt in the package's
// directory, as a corpus check's are: the address of each input the tests
// agree on, one per line.
type CrossCheck struct {
	// Name names the cross-check, and its findings' file, under the naming
	// rule. It is unique among the package's corpus checks, hypotheses and
	// cross-checks, whose findings share testdata/checks/.
	Name string
	// Description says what the tests have in common. It is required.
	Description string
	// Tests names the tests the cross-check relates, two or more, each
	// once.
	Tests []string
	// Files lists the files the cross-check compares, by their paths under
	// out/<test>/, such as values.txt, each once. When it is empty, the
	// cross-check compares every file the cases commit, the outcome among
	// them.
	Files []string
}

// A crossCheck is a registered CrossCheck: its tests in the order
// declared, and the files it compares, sorted.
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
		refuse(fmt.Sprintf("the cross-check %s names fewer than two tests, so it has nothing to compare. Give it the name of each test whose cases commit the same files.", c.Name))
	}
	for i, t := range c.Tests {
		switch {
		case !validName(t):
			refuse(fmt.Sprintf("the cross-check %s names the test %q, which is no test's name, which is %s. Name the test.", c.Name, t, nameRule))
		case slices.Contains(c.Tests[:i], t):
			refuse(fmt.Sprintf("the cross-check %s names the test %s twice. Name each test once.", c.Name, t))
		}
	}
	for i, f := range c.Files {
		switch {
		case f == "":
			refuse(fmt.Sprintf("the cross-check %s lists a file with no name. Give each file it compares by its path under out/<test>/.", c.Name))
		case slices.Contains(c.Files[:i], f):
			refuse(fmt.Sprintf("the cross-check %s lists the file %s twice. List each file it compares once.", c.Name, f))
		}
	}
	r.checkCheckName(c.Name, "cross-check")
	r.checks = append(r.checks, Check{Name: c.Name, Description: c.Description, crossCheck: &crossCheck{tests: slices.Clone(c.Tests), files: slices.Sorted(slices.Values(c.Files))}})
}

// evaluateCrossCheck gives a cross-check's findings, the address of each input its
// tests agree on, or an error that lists each input they don't: one whose
// cases differ, with each file that differs, and one that only some of the
// tests have a case of. A test of the cross-check that has no case of any input,
// where another has one, is an error of its own.
func evaluateCrossCheck(cl *crossCheck, cases []Case) ([]string, error) {
	files := map[string]map[string]map[string][]byte{} // input → test → the case's files
	var inputs []string                                // in the cases' order
	known := map[string]bool{}                         // the cross-check's tests that have a case
	for _, c := range cases {
		if !slices.Contains(cl.tests, c.Test) || len(c.Files) == 0 {
			continue
		}
		in := path.Join(c.Type, c.Archive, c.Input)
		if files[in] == nil {
			files[in] = map[string]map[string][]byte{}
			inputs = append(inputs, in)
		}
		files[in][c.Test] = c.Files
		known[c.Test] = true
	}
	if len(inputs) == 0 {
		return nil, nil
	}
	for _, t := range cl.tests {
		if !known[t] {
			return nil, fmt.Errorf("it names the test %s, and no test of that name has a case of an input under the corpus root.\nName a test that a package under the corpus root registers.", t)
		}
	}
	var findings, problems []string
	for _, in := range inputs {
		standing, detail := crosscheck.Compare(cl.tests, files[in], cl.files)
		switch standing {
		case crosscheck.Agrees:
			findings = append(findings, in)
		case crosscheck.Unpaired:
			var have []string
			for _, t := range cl.tests {
				if !slices.Contains(detail, t) {
					have = append(have, t)
				}
			}
			problems = append(problems, fmt.Sprintf("%s: %s %s a case, and %s %s none.", in, andList(have), hasHave(have), andList(detail), hasHave(detail)))
		case crosscheck.Differs:
			first := cl.tests[0]
			for _, f := range detail {
				a, aok := files[in][first][f]
				for _, t := range cl.tests[1:] {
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
		return nil, fmt.Errorf("%s don't give the same files for %d of the %d inputs they have cases of.\n%s\nFix the code so that the tests agree, or change the cross-check.", andList(cl.tests), len(inputs)-len(findings), len(inputs), strings.Join(problems, "\n"))
	}
	return findings, nil
}

// hasHave is the verb for the tests named: has for one, have for more.
func hasHave(names []string) string {
	if len(names) == 1 {
		return "has"
	}
	return "have"
}
