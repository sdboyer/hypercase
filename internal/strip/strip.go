// Package strip decides which of an archive's files hypercase strip
// removes: the files updates write for the archive's hypercases, the members of
// its packed file in each harness directory of the corpus root's
// packages, testdata/hypercase/<lang>/<harness>/<corpus>/<archive>.hypercase
// at the top of the repository. The command hypercase strip is built on
// it. A person runs it; no update does, and no package's tests run it as
// hypercase.Test runs them.
//
// The files of a hypercase a gap marks, and the in/, delete and declined files
// of a perturbation's variant a gap marks, are left in place unless the
// selection says to remove them too. Plan reads which hypercases a gap marks
// from the archive merged with the files a reader reads, as a run reads
// the archive, and leaves a file only where a reader reads it: a file no
// update writes any longer is part of no hypercase.
//
// The package doesn't import testing.
package strip

import (
	"github.com/sdboyer/hypercase/archive"
	"github.com/sdboyer/hypercase/internal/hypercases"
)

// A Selection says which files [Plan] removes. The zero Selection is
// every one, but those of hypercases and variants a gap marks.
type Selection struct {
	// Test limits it to the test's files, at every level: out/<test>/… and
	// via/<test>/…, and the same under each variant/<name>/ and
	// perturbation/<name>/, in a harness directory of the test's language.
	// The zero TestID is every test.
	Test archive.TestID
	// Perturbation limits it to the files under a perturbation's variant,
	// perturbation/<name>/, in a harness directory of the variant's
	// language: its in/…, its delete, its declined, and its hypercases' files.
	// Given with Test, it limits it to the test's files under that
	// variant. The base, the zero InputID, is no limit by perturbation.
	Perturbation archive.InputID
	// Gaps removes the files of hypercases and variants a gap marks too.
	Gaps bool
}

// Selects reports whether sel selects the file of the member m, within its
// limits, whether or not it is part of a hypercase a gap marks.
func (sel Selection) Selects(m archive.Member) bool {
	if m.HandWritten() {
		return false
	}
	if !sel.Perturbation.IsBase() && m.Input() != sel.Perturbation {
		return false
	}
	if !sel.Test.IsZero() {
		if c, ok := hypercases.Of(m); !ok || c.Test != sel.Test {
			return false
		}
	}
	return true
}

// A File is a file of an archive's hypercases in a harness directory: a member
// of the archive's packed file there.
type File struct {
	// Path is its packed file's slash path from the top of the repository,
	// a slash and its name.
	Path string
	// Member is the member it is the file of, as
	// [archive.ParseHarnessPath] gives it for the language of its harness
	// directory.
	Member archive.Member
	// Read says whether a reader of the archive reads it: whether an update
	// of the package whose harness directory has it still writes it.
	Read bool
}

// A Result is what [Plan] removes of an archive's files, and the hypercases and
// variants a gap marks that it leaves.
type Result struct {
	// Removed are the paths of the files it removes, in the order of the
	// files given.
	Removed []string
	// Gaps are the hypercases and variants a gap marks that it leaves, in the
	// order of their first files.
	Gaps []Gap
}

// A Gap is a hypercase a gap marks, or a perturbation's variant a gap marks,
// left in place: one whose files the selection would otherwise remove.
type Gap struct {
	// Input is the input whose hypercase it is, or the variant, and Test the
	// hypercase's test, or the zero TestID for a variant.
	Input archive.InputID
	Test  archive.TestID
	// Gaps is the section of the gap that marks the hypercase: gaps, for the
	// base's hypercases, a perturbation's variant's and the variant itself, and
	// a hand-written variant's that a variant/* gap marks, or
	// variant/<name>/gaps, for a hand-written variant's that its own gap
	// marks. Line is the gap's line number in it.
	Gaps string
	Line int
	// Files are the paths of the hypercase's files left, in the order of the
	// files given: its out/<test>/… and, for a file morphism, its
	// via/<test>/…; or a variant's in/…, delete and declined.
	Files []string
}

// Plan returns which of files, the files of one archive's hypercases in the
// harness directories of its corpus root, sel removes, and the hypercases and
// variants a gap marks that it leaves, and writes nothing. a is the
// archive merged with the files that are read, as a run reads it, whose
// gaps, and the failure files a variant/* gap compares, say which hypercases a
// gap marks. A file that isn't read is part of no hypercase, so no gap leaves
// it.
func Plan(a *archive.Archive, files []File, sel Selection) Result {
	marked := hypercases.Marks(a)
	var r Result
	gaps := map[hypercases.Hypercase]int{} // each marked hypercase's index in r.Gaps
	for _, f := range files {
		if !sel.Selects(f.Member) {
			continue
		}
		if c, ok := hypercases.Of(f.Member); ok && f.Read && !sel.Gaps {
			if m, ok := marked[c]; ok {
				i, seen := gaps[c]
				if !seen {
					i = len(r.Gaps)
					gaps[c] = i
					r.Gaps = append(r.Gaps, Gap{Input: m.Input, Test: c.Test, Gaps: m.Gaps, Line: m.Line})
				}
				r.Gaps[i].Files = append(r.Gaps[i].Files, f.Path)
				continue
			}
		}
		r.Removed = append(r.Removed, f.Path)
	}
	return r
}
