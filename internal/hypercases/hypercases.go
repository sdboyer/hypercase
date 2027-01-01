// Package hypercases reads an archive's hypercases from its sections' names, as
// hypercase strip reads them: the hypercase a section's name gives, whether the
// section is part of that hypercase, the sections a hypercase or a variant commits,
// and the hypercases the archive's gaps mark, which for a variant/* gap it reads
// from the failure files the archive commits. The root-package check reads
// them the same way, to say which gaps keep strip from removing a section,
// and so do the corpus checks and the report, to say which gap marks a
// hypercase. It doesn't import testing.
package hypercases

import (
	"bytes"
	"strings"

	"github.com/sdboyer/hypercase/archive"
)

// A Hypercase names a hypercase by its input and its test, in the language of the
// hypercase that ran it. A Hypercase with the zero Test names a perturbation's
// variant itself, whose in/, delete and declined sections a gap that names
// the variant, then *, marks.
type Hypercase struct {
	Input archive.InputID
	Test  archive.TestID
}

// Of returns the hypercase a section gives, by its member: that of a test's
// out/<test>/<lang>/… or via/<test>/<lang>/… in any input, or a
// perturbation's variant itself, with the zero Test, for the variant's
// in/…, delete or declined; and whether it gives one.
func Of(m archive.Member) (Hypercase, bool) {
	switch m.Top() {
	case archive.Out, archive.Via:
		return Hypercase{Input: m.Input(), Test: m.Test()}, true
	case archive.In, archive.Delete, archive.Declined:
		if m.Input().Kind() == archive.Perturbation {
			return Hypercase{Input: m.Input()}, true
		}
	}
	return Hypercase{}, false
}

// Part reports whether a section, by its member, one that gives a hypercase, is
// part of that hypercase. An out/<test>/<lang>/… is. A via/<test>/<lang>/… is
// a file morphism's product, part of the morphism's hypercase and of no other
// test's, so it is unless fileMorphisms gives its test false.
// fileMorphisms says, of the tests over the archive's corpus that the
// caller knows, in each language, which are file morphisms. A test it
// doesn't hold may be a file morphism, so a via/ of one is part of its
// hypercase; nil knows no test.
func Part(m archive.Member, fileMorphisms map[archive.TestID]bool) bool {
	return m.Top() != archive.Via || Product(m.Test(), fileMorphisms)
}

// Product reports whether a hypercase of test may have a product, its
// via/<test>/<lang>/… sections, as Part takes them: unless fileMorphisms
// gives test false.
func Product(test archive.TestID, fileMorphisms map[archive.TestID]bool) bool {
	file, known := fileMorphisms[test]
	return file || !known
}

// Committed returns the sections an archive commits under dir, by their
// paths below it: one test's out/<test>/<lang>/ or one file morphism's
// via/<morphism>/<lang>/ in an input, as [archive.InputID.OutDir] and
// [archive.InputID.ViaDir] write it, or a perturbation's variant's
// sections, under its prefix or its in/. It runs for each hypercase, often more
// than once, over every section of the archive, so it matches each name by
// the directory, and takes none apart.
func Committed(a *archive.Archive, dir string) map[string][]byte {
	files := map[string][]byte{}
	for _, s := range a.Sections {
		if p, ok := strings.CutPrefix(s.Name, dir); ok {
			files[p] = s.Data
		}
	}
	return files
}

// A Mark is the gap that marks a hypercase, or a perturbation's variant.
type Mark struct {
	// Input is the input whose hypercase it marks, or the variant it marks.
	Input archive.InputID
	// Gaps is the section that holds the gap: gaps, for the base's hypercases,
	// a perturbation's variant's, and a hand-written variant's that a
	// variant/* gap marks, or variant/<name>/gaps, for a hand-written
	// variant's that its own gap marks. Line is the gap's line number in it,
	// and Text its text: what is right, and the issue it waits on.
	Gaps string
	Line int
	Text string
}

// Marks returns the hypercases the archive's gaps mark, with the gap that marks
// each: the base's gaps mark the base's hypercases and, by entries that name a
// perturbation, its variant's, or the variant itself, for an entry whose test
// is *; a hand-written variant's gaps mark its own. A variant/* gap of the
// base's marks each hand-written variant's hypercase of its test that the variant's
// own gaps don't mark, and whose committed failure file is the base's hypercase's,
// byte for byte, as the run judges it where the hypercase's committed files are its
// run's, but for a hypercase whose committed outcome says panicked. A hypercase with no
// committed failure file has none to match, and neither has a base without one.
func Marks(a *archive.Archive) map[Hypercase]Mark {
	m := map[Hypercase]Mark{}
	var shared []archive.Gap
	baseGaps := archive.InputID{}.Section(archive.Gaps).String()
	for _, g := range a.Gaps() {
		c := Hypercase{Test: g.Test}
		switch {
		case g.Variants:
			shared = append(shared, g)
			continue
		case !g.Perturbation.IsBase():
			c.Input = g.Perturbation
		}
		m[c] = Mark{Input: c.Input, Gaps: baseGaps, Line: g.Line, Text: g.Text}
	}
	for _, v := range a.Variants() {
		if v.ID.Kind() != archive.Variant {
			continue
		}
		for _, g := range v.Gaps {
			m[Hypercase{v.ID, g.Test}] = Mark{Input: v.ID, Gaps: v.ID.Section(archive.Gaps).String(), Line: g.Line, Text: g.Text}
		}
		for _, g := range shared {
			c := Hypercase{v.ID, g.Test}
			if _, own := m[c]; own {
				continue
			}
			base, ok := a.Section(archive.InputID{}.Out(g.Test, archive.FailureFile).String())
			if ok && CommitsFailure(a, v.ID, g.Test, base) {
				m[c] = Mark{Input: v.ID, Gaps: baseGaps, Line: g.Line, Text: g.Text}
			}
		}
	}
	return m
}

// CommitsFailure reports whether the input commits, for its hypercase of test,
// a failure file that is want, byte for byte, and no outcome that says
// panicked: whether a variant/* line of the base's marks the hypercase, as the
// archive commits it, where the input's own gaps don't and want is the
// base's failure. The run reads a hypercase whose test didn't run the same way.
func CommitsFailure(a *archive.Archive, in archive.InputID, test archive.TestID, want []byte) bool {
	got, ok := a.Section(in.Out(test, archive.FailureFile).String())
	return ok && bytes.Equal(got, want) && !CommitsPanic(a, in, test)
}

// CommitsPanic reports whether the input commits, for its hypercase of test, an
// outcome that says panicked.
func CommitsPanic(a *archive.Archive, in archive.InputID, test archive.TestID) bool {
	data, ok := a.Section(in.Out(test, archive.OutcomeFile).String())
	if !ok {
		return false
	}
	o, err := archive.ParseOutcome(data)
	return err == nil && o.State == archive.Panicked
}
