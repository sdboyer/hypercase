// Package cases reads an archive's cases from its sections' names, as
// hypercase strip reads them: the case a section's name gives, whether the
// section is part of that case, and the cases the archive's gaps lines
// mark. The root-package check reads them the same way, to say which gaps
// lines keep strip from removing a section. It doesn't import testing.
package cases

import (
	"strings"

	"github.com/sdboyer/hypercase/archive"
)

// A Case names a case by its input and its test. Kind and Name are "" for
// the base's cases.
type Case struct{ Kind, Name, Test string }

// Of returns the case the named section's name gives, that of a test's
// out/<test>/… or via/<test>/… in any input, and whether it gives one.
func Of(section string) (Case, bool) {
	kind, name, rest := archive.SplitInput(section)
	top, below, ok := strings.Cut(rest, "/")
	if !ok || (top != archive.Out && top != archive.Via) {
		return Case{}, false
	}
	test, _, _ := strings.Cut(below, "/")
	return Case{kind, name, test}, true
}

// Part reports whether the named section, one whose name gives a case, is
// part of that case. An out/<test>/… is. A via/<test>/… is a file
// lift's product, part of the lift's case and of no other test's, so it
// is unless fileLifts gives its test false. fileLifts says, of the
// tests over the archive's corpus that the caller knows, which are file
// lifts. A test it doesn't hold may be a file lift, so a via/ of one is
// part of its case; nil knows no test.
func Part(section string, fileLifts map[string]bool) bool {
	_, _, rest := archive.SplitInput(section)
	test, ok := strings.CutPrefix(rest, archive.Via+"/")
	if !ok {
		return true
	}
	test, _, _ = strings.Cut(test, "/")
	file, known := fileLifts[test]
	return file || !known
}

// A Mark is the gaps line that marks a case.
type Mark struct {
	// Input is "" for the base, or variant/<name> or perturbation/<name> for
	// one of its variants.
	Input string
	// Gaps is the section that holds the line: gaps, for the base's cases
	// and a perturbation's variant's, or variant/<name>/gaps, for a
	// hand-written variant's. Line is the line's number in it.
	Gaps string
	Line int
}

// Marks returns the cases the archive's gaps lines mark, with the line
// that marks each: the base's gaps mark the base's cases and, by lines
// that name a perturbation, its variant's; a hand-written variant's gaps
// mark its own.
func Marks(a *archive.Archive) map[Case]Mark {
	m := map[Case]Mark{}
	for _, g := range a.Gaps() {
		c, cs := Case{Test: g.Test}, ""
		if g.Perturbation != "" {
			c.Kind, c.Name = archive.Perturbation, g.Perturbation
			cs = archive.Perturbation + "/" + g.Perturbation
		}
		m[c] = Mark{Input: cs, Gaps: archive.Gaps, Line: g.Line}
	}
	for _, v := range a.Variants() {
		if v.Kind != archive.Variant {
			continue
		}
		for _, g := range v.Gaps {
			m[Case{archive.Variant, v.Name, g.Test}] = Mark{Input: v.Input(), Gaps: v.Prefix() + archive.Gaps, Line: g.Line}
		}
	}
	return m
}
