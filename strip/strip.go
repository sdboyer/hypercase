// Package strip removes update-written sections from archives: what an
// update writes, and never what a person writes. The command hypercase
// strip is built on it, and a project's own command can call it as that
// command does. A person runs it; no update does, and no package's tests
// run it as hypercase.Test runs them.
//
// It tells the sections apart by name alone, as [archive.HandWritten] does:
// it reads no registry and runs no Go. The sections of a case a gap marks,
// and the in/, delete and declined sections of a perturbation's variant a
// gap marks, are left in place unless the selection says to strip them
// too. Whether a via/<test>/<lang>/… section is part of a case turns on
// whether the test is a file converter, which no name tells, so the caller
// says what it knows in [Selection.FileConverters].
//
// The package doesn't import testing.
package strip

import (
	"fmt"
	"strings"

	"github.com/sdboyer/hypercase/archive"
	"github.com/sdboyer/hypercase/internal/cases"
	introot "github.com/sdboyer/hypercase/internal/root"
	"github.com/sdboyer/hypercase/internal/walk"
)

// A Selection says which update-written sections [Archive] removes. The
// zero Selection is every one, but those of cases and variants a gap
// marks.
type Selection struct {
	// Test limits it to the test's sections, in its language, at every
	// level: out/<test>/<lang>/… and via/<test>/<lang>/…, and the same
	// under each variant/<name>/ and perturbation/<name>/<lang>/. The zero
	// TestID is every test.
	Test archive.TestID
	// Perturbation limits it to the sections under a perturbation's
	// variant, perturbation/<name>/<lang>/: its in/…, its delete, its
	// declined, and its cases' sections. Given with Test, it limits it to
	// the test's sections under that variant. The base, the zero InputID,
	// is no limit by perturbation.
	Perturbation archive.InputID
	// Gaps strips the sections of cases and variants a gap marks too.
	Gaps bool
	// FileConverters says, of the tests over the archive's corpus that the
	// caller knows, in each language, which are file converters: true for
	// a file converter, false for any other test. A via/<test>/<lang>/…
	// section is a file converter's product, part of the converter's case,
	// and of no other test's. So a case a gap marks keeps its
	// via/<test>/<lang>/… unless FileConverters gives its test false, and
	// then that section is removed like one of no case. A test
	// FileConverters doesn't name may be a file converter, so its case
	// keeps its via/<test>/<lang>/… when a gap marks it. nil knows no test.
	FileConverters map[archive.TestID]bool
}

// Selects reports whether sel selects the named section: an
// update-written one within its limits, whether or not it is part of a
// case a gap marks.
func (sel Selection) Selects(section string) bool {
	m, err := archive.ParseMember(section)
	return err == nil && selected(m, sel)
}

// check reports a selection whose test has a name or a language that
// breaks the naming rule, or whose perturbation limit is no perturbation's
// variant.
func (sel Selection) check() error {
	if t := sel.Test; !t.IsZero() && !t.Valid() {
		return fmt.Errorf("the test %q is no test, which is a test's name and the language of the hypercase that runs it, <name>/<lang>, each %s. Give a test", t, archive.NameRule)
	}
	if p := sel.Perturbation; !p.IsBase() && (p.Kind() != archive.Perturbation || !archive.ValidName(p.Name()) || !archive.ValidName(p.Lang())) {
		return fmt.Errorf("the input %q is no perturbation's variant, which is the perturbation's name and the language of the hypercase that made it, %s/<name>/<lang>, each %s. Give a perturbation's variant", p, archive.Perturbation, archive.NameRule)
	}
	return nil
}

// A Result is what [Archive] did to one archive: the sections it removed,
// and the cases and variants a gap marks that it left.
type Result struct {
	// Removed are the sections removed, in archive order.
	Removed []string
	// Gaps are the cases and variants a gap marks that it left in place,
	// in the order of their first sections.
	Gaps []Gap
}

// A Gap is a case a gap marks, or a perturbation's variant a gap marks,
// left in place: one whose sections the selection would otherwise remove.
type Gap struct {
	// Input is the input whose case it is, or the variant, and Test the
	// case's test, or the zero TestID for a variant.
	Input archive.InputID
	Test  archive.TestID
	// Gaps is the section of the gap that marks the case: gaps, for the
	// base's cases, a perturbation's variant's and the variant itself, and
	// a hand-written variant's that a variant/* gap marks, or
	// variant/<name>/gaps, for a hand-written variant's that its own gap
	// marks. Line is the gap's line number in it.
	Gaps string
	Line int
	// Sections are the case's sections left, in archive order: its
	// out/<test>/<lang>/…, and its via/<test>/<lang>/… unless the
	// selection's FileConverters says the test is no file converter; or a
	// variant's in/…, delete and declined.
	Sections []string
}

// Plan returns what [Archive] removes from a, and the cases and variants a
// gap marks that it leaves, and writes nothing. It is meant for an archive
// [archive.Archive.Check] passes, the one kind Archive strips.
func Plan(a *archive.Archive, sel Selection) Result {
	marked := cases.Marks(a)
	var r Result
	gaps := map[cases.Case]int{} // each marked case's index in r.Gaps
	for _, s := range a.Sections {
		m, err := archive.ParseMember(s.Name)
		if err != nil || !selected(m, sel) {
			continue
		}
		if c, ok := cases.Of(m); ok && !sel.Gaps && cases.Part(m, sel.FileConverters) {
			if m, ok := marked[c]; ok {
				i, seen := gaps[c]
				if !seen {
					i = len(r.Gaps)
					gaps[c] = i
					r.Gaps = append(r.Gaps, Gap{Input: m.Input, Test: c.Test, Gaps: m.Gaps, Line: m.Line})
				}
				r.Gaps[i].Sections = append(r.Gaps[i].Sections, s.Name)
				continue
			}
		}
		r.Removed = append(r.Removed, s.Name)
	}
	return r
}

// selected reports whether sel selects a section, by its member: an
// update-written one, within the selection's limits.
func selected(m archive.Member, sel Selection) bool {
	if m.HandWritten() {
		return false
	}
	if !sel.Perturbation.IsBase() && m.Input() != sel.Perturbation {
		return false
	}
	if !sel.Test.IsZero() {
		if c, ok := cases.Of(m); !ok || c.Test != sel.Test {
			return false
		}
	}
	return true
}

// Archive removes from the archive at path every update-written section
// sel selects, under the corpus root's lock, and returns what it removed
// and the cases and variants a gap marks that it left. It takes the lock,
// reads the archive, writes what is left to a temp file in the archive's
// directory, through the archive package's read-back check, renames it over
// the archive, and only then releases the lock. The sections left keep
// their bytes and their order. An archive with nothing to remove isn't
// rewritten.
//
// It refuses, and writes nothing to, a path that isn't an archive of the
// corpus root (see [CheckPath]), and an archive with problems of form,
// which no update writes. A write that fails leaves the archive as it was,
// and removes its temp file.
func Archive(root, path string, sel Selection) (Result, error) {
	if err := sel.check(); err != nil {
		return Result{}, err
	}
	if err := CheckPath(root, path); err != nil {
		return Result{}, err
	}
	var r Result
	var refused error
	err := archive.Modify(lockPath(root), path, func(a *archive.Archive, _ []byte) (*archive.Archive, error) {
		if refused = CheckForm(a); refused != nil {
			return nil, refused
		}
		r = Plan(a, sel)
		if len(r.Removed) == 0 {
			return nil, nil
		}
		return without(a, r.Removed), nil
	})
	if err != nil {
		return Result{}, failed(err, refused)
	}
	return r, nil
}

// failed words an error of [archive.Modify]: a refusal as it is, and
// anything else as a failure that left the archive as it was.
func failed(err, refused error) error {
	if err == nil || err == refused {
		return err
	}
	return fmt.Errorf("stripping it failed, and the archive is as it was: %w. Fix what failed", err)
}

// Remove removes the named sections from the archive at path, under the
// corpus root's lock, as [Archive] writes. Each must be update-written by
// name: a hand-written name, one the archive lacks, and one named twice
// are each refused, naming it, and nothing is written. A section of a
// case a gap marks is removed like any other, since naming it is
// the choice. Like Archive, it refuses a path that isn't an archive of the
// corpus root, and an archive with problems of form.
func Remove(root, path string, names []string) error {
	if err := CheckPath(root, path); err != nil {
		return err
	}
	if len(names) == 0 {
		return nil
	}
	var refused error
	err := archive.Modify(lockPath(root), path, func(a *archive.Archive, _ []byte) (*archive.Archive, error) {
		if refused = CheckForm(a); refused != nil {
			return nil, refused
		}
		have := map[string]bool{}
		for _, s := range a.Sections {
			have[s.Name] = true
		}
		var why []string
		seen := map[string]bool{}
		for _, n := range names {
			switch {
			case seen[n]:
				why = append(why, n+" is named twice")
			case archive.HandWritten(n):
				why = append(why, n+" is hand-written, and only update-written sections are removed")
			case !have[n]:
				why = append(why, "the archive has no section "+n)
			}
			seen[n] = true
		}
		if len(why) > 0 {
			refused = fmt.Errorf("%s. Nothing was removed: name each update-written section to remove once", strings.Join(why, "; "))
			return nil, refused
		}
		return without(a, names), nil
	})
	return failed(err, refused)
}

// without returns the archive less the named sections, the rest in their
// order.
func without(a *archive.Archive, names []string) *archive.Archive {
	gone := map[string]bool{}
	for _, n := range names {
		gone[n] = true
	}
	next := &archive.Archive{Comment: a.Comment}
	for _, s := range a.Sections {
		if !gone[s.Name] {
			next.Sections = append(next.Sections, s)
		}
	}
	return next
}

// CheckForm reports why [Archive] and [Remove] refuse an archive for its
// form, or nil when they don't: an archive with problems of form, none of
// whose cases run, so that no update writes it, and no strip does either.
func CheckForm(a *archive.Archive) error {
	ps := a.Check()
	if len(ps) == 0 {
		return nil
	}
	var lines []string
	for _, p := range ps {
		lines = append(lines, p.String())
	}
	return fmt.Errorf("the archive has problems of form, so no update writes it: %s. Fix the archive by hand", strings.Join(lines, "; "))
}

// lockPath is the corpus root's lock file, which every update under the
// root takes around each read-modify-write of an archive.
func lockPath(dir string) string { return introot.LockIn(dir) }

// CheckPath reports why path is no archive of the corpus root, or nil
// when it is one: a file of a corpus's directory,
// testdata/<corpus>/<archive>.txtar under the root, where the corpus's
// directory is not testdata/checks/, the corpus checks' findings, and
// each name follows the naming rule. Only such an archive's cases run,
// so only it is one an update writes.
func CheckPath(root, path string) error {
	return walk.CheckPath(root, path)
}
