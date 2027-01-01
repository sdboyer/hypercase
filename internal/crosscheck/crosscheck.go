// Package crosscheck compares the committed files of the hypercases that a cross-check
// relates. A cross-check gives two or more tests, by name or by pattern, and
// says that, for every input, the hypercases of the tests it pairs commit the
// same files. The framework's run and hypercase view both pair tests and
// compare through this package, so they agree on what a cross-check means.
package crosscheck

import (
	"bytes"
	"maps"
	"slices"
	"strings"

	"github.com/sdboyer/hypercase/archive"
)

// Star is the word of a pattern that stands for one or more words of a
// test's name.
const Star = "*"

// IsPattern reports whether s is a pattern: a test's name in which one word
// is [Star], as in *-iterative. A test's name has no *, so a pattern names
// no test.
func IsPattern(s string) bool {
	pre, post, ok := strings.Cut(s, Star)
	return ok && (pre == "" || strings.HasSuffix(pre, "-")) && (post == "" || strings.HasPrefix(post, "-")) &&
		archive.ValidName(pre+"x"+post)
}

// match gives the words that a pattern's * stands for in a test's name,
// where the pattern matches the name. Each word of the pattern but its *
// is that word of the name, in order, and the * is one word of the name
// or more.
func match(pattern, name string) (string, bool) {
	pre, post, _ := strings.Cut(pattern, Star)
	if len(name) <= len(pre)+len(post) || !strings.HasPrefix(name, pre) || !strings.HasSuffix(name, post) {
		return "", false
	}
	words := name[len(pre) : len(name)-len(post)]
	return words, !strings.HasPrefix(words, "-") && !strings.HasSuffix(words, "-")
}

// Pairs gives the groups of tests a cross-check pairs, from its tests as it
// gives them, each a test's name or a pattern, and the tests there are. The
// hypercases of each group's tests of an input commit the same files.
//
// Where the tests given are names, they are one group, in the order given.
// Where they are patterns, the first picks the tests: each test of tests
// its pattern matches makes a group, with the test each other pattern
// names when its * stands for the same words, in the order given. So
// *-iterative and * pair evaluate-iterative with evaluate. A test the
// other patterns name is in its group whether or not tests has it. A group
// in which two patterns name the same test is left out, since it would
// compare a test with itself: a-* and *-a name a-a twice. The groups are
// in the order of tests.
func Pairs(given, tests []string) [][]string {
	if !IsPattern(given[0]) {
		return [][]string{slices.Clone(given)}
	}
	var out [][]string
	for _, t := range tests {
		words, ok := match(given[0], t)
		if !ok {
			continue
		}
		g := []string{t}
		for _, p := range given[1:] {
			g = append(g, strings.Replace(p, Star, words, 1))
		}
		if len(slices.Compact(slices.Sorted(slices.Values(g)))) < len(g) {
			continue
		}
		out = append(out, g)
	}
	return out
}

// The standings of a cross-check for one input.
const (
	// Agrees means every test of the cross-check has a hypercase of the input, and
	// the hypercases commit the same files.
	Agrees = "agrees"
	// Differs means every test of the cross-check has a hypercase of the input, and
	// some file is not the same in all of them.
	Differs = "differs"
	// Unpaired means some tests of the cross-check have a hypercase of the input and
	// others have none.
	Unpaired = "unpaired"
	// Exempt means gaps leave fewer than two hypercases to compare: a gap marks
	// the hypercase of one of the tests, or the perturbation's variant the hypercase
	// is on, which says that language's files are wrong, so the
	// cross-check leaves the hypercase out, and fewer than two hypercases written
	// remain that no gap marks. Only the cross-check hypercase has built
	// in, of a test's languages, has it.
	Exempt = "exempt"
)

// Compare gives a cross-check's standing for one input.
//
// tests are the cross-check's tests, in the cross-check's order. files holds, for each
// test that has a hypercase of the input, the files that hypercase commits, by path
// under out/<test>/<lang>/. At least one test has a hypercase. only lists the files
// the cross-check compares; when it is empty, the cross-check compares every file.
//
// For Differs, detail lists the files that are not the same in every hypercase,
// sorted. A file that one hypercase has and another lacks counts as different.
// For Unpaired, detail lists the tests that have no hypercase, in the cross-check's
// order. For Agrees, detail is nil.
func Compare(tests []string, files map[string]map[string][]byte, only []string) (standing string, detail []string) {
	for _, t := range tests {
		if _, ok := files[t]; !ok {
			detail = append(detail, t)
		}
	}
	if len(detail) > 0 {
		return Unpaired, detail
	}
	names := map[string]bool{}
	for _, name := range only {
		names[name] = true
	}
	if len(only) == 0 {
		for _, t := range tests {
			for name := range files[t] {
				names[name] = true
			}
		}
	}
	first := files[tests[0]]
	for _, name := range slices.Sorted(maps.Keys(names)) {
		want, has := first[name]
		for _, t := range tests[1:] {
			got, ok := files[t][name]
			if ok != has || !bytes.Equal(got, want) {
				detail = append(detail, name)
				break
			}
		}
	}
	if len(detail) > 0 {
		return Differs, detail
	}
	return Agrees, nil
}
