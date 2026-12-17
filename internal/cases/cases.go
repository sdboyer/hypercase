// Package cases reads an archive's cases from its sections' names, as
// hypercase strip reads them: the case a section's name gives, whether the
// section is part of that case, and the cases the archive's gaps
// mark, which for a variant/* gap it reads from the failure files the
// archive commits. The root-package check reads them the same way, to say
// which gaps keep strip from removing a section, and so do the
// corpus checks and the report, to say which gap marks a case. It
// doesn't import testing.
package cases

import (
	"bytes"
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
// converter's product, part of the converter's case and of no other test's,
// so it is unless fileConverters gives its test false. fileConverters says,
// of the tests over the archive's corpus that the caller knows, which are
// file converters. A test it doesn't hold may be a file converter, so a
// via/ of one is part of its case; nil knows no test.
func Part(section string, fileConverters map[string]bool) bool {
	_, _, rest := archive.SplitInput(section)
	test, ok := strings.CutPrefix(rest, archive.Via+"/")
	if !ok {
		return true
	}
	test, _, _ = strings.Cut(test, "/")
	file, known := fileConverters[test]
	return file || !known
}

// A Mark is the gap that marks a case.
type Mark struct {
	// Input is "" for the base, or variant/<name> or perturbation/<name> for
	// one of its variants.
	Input string
	// Gaps is the section that holds the gap: gaps, for the base's cases,
	// a perturbation's variant's, and a hand-written variant's that a
	// variant/* gap marks, or variant/<name>/gaps, for a hand-written
	// variant's that its own gap marks. Line is the gap's line number in it,
	// and Text its text: what is right, and the issue it waits on.
	Gaps string
	Line int
	Text string
}

// Marks returns the cases the archive's gaps mark, with the gap
// that marks each: the base's gaps mark the base's cases and, by entries
// that name a perturbation, its variant's; a hand-written variant's gaps
// mark its own. A variant/* gap of the base's marks each hand-written
// variant's case of its test that the variant's own gaps don't mark, and
// whose committed failure file is the base's case's, byte for byte, as
// the run judges it where the case's committed files are its run's, but
// for a case whose committed outcome says panicked. A case with no
// committed failure file has none to match, and neither has a base
// without one.
func Marks(a *archive.Archive) map[Case]Mark {
	m := map[Case]Mark{}
	var shared []archive.Gap
	for _, g := range a.Gaps() {
		c, cs := Case{Test: g.Test}, ""
		switch {
		case g.Variants:
			shared = append(shared, g)
			continue
		case g.Perturbation != "":
			c.Kind, c.Name = archive.Perturbation, g.Perturbation
			cs = archive.Perturbation + "/" + g.Perturbation
		}
		m[c] = Mark{Input: cs, Gaps: archive.Gaps, Line: g.Line, Text: g.Text}
	}
	for _, v := range a.Variants() {
		if v.Kind != archive.Variant {
			continue
		}
		for _, g := range v.Gaps {
			m[Case{archive.Variant, v.Name, g.Test}] = Mark{Input: v.Input(), Gaps: v.Prefix() + archive.Gaps, Line: g.Line, Text: g.Text}
		}
		for _, g := range shared {
			c := Case{archive.Variant, v.Name, g.Test}
			if _, own := m[c]; own {
				continue
			}
			base, ok := a.Section(archive.Out + "/" + g.Test + "/" + archive.FailureFile)
			if ok && CommitsFailure(a, v.Prefix(), g.Test, base) {
				m[c] = Mark{Input: v.Input(), Gaps: archive.Gaps, Line: g.Line, Text: g.Text}
			}
		}
	}
	return m
}

// CommitsFailure reports whether the input whose sections' names start
// with prefix commits, for its case of test, a failure file that is want,
// byte for byte, and no outcome that says panicked: whether a variant/*
// line of the base's marks the case, as the archive commits it, where the
// input's own gaps don't and want is the base's failure. The run reads a
// case whose test didn't run the same way.
func CommitsFailure(a *archive.Archive, prefix, test string, want []byte) bool {
	got, ok := a.Section(prefix + archive.Out + "/" + test + "/" + archive.FailureFile)
	return ok && bytes.Equal(got, want) && !CommitsPanic(a, prefix, test)
}

// CommitsPanic reports whether the input whose sections' names start with
// prefix commits, for its case of test, an outcome that says panicked.
func CommitsPanic(a *archive.Archive, prefix, test string) bool {
	data, ok := a.Section(prefix + archive.Out + "/" + test + "/" + archive.OutcomeFile)
	if !ok {
		return false
	}
	o, err := archive.ParseOutcome(data)
	return err == nil && o.State == archive.Panicked
}
