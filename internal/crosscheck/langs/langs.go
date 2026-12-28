// Package langs compares, across languages, what is one in every language
// that has it: a test of one name, which each language runs, so each of its
// cases commits the same files in every language, and a perturbation of one
// name, which makes the same variant of each input in every language. It is
// the cross-check hypercase has built in, which no registry lists. The
// root-package check fails a normal run on each difference it finds that no
// line of the input's differences section says is by design, and hypercase
// view shows each comparison's standing, both through this package, so the
// two agree on what it compares.
package langs

import (
	"bytes"
	"cmp"
	"maps"
	"slices"
	"strings"

	"github.com/sdboyer/hypercase/archive"
	"github.com/sdboyer/hypercase/internal/cases"
	"github.com/sdboyer/hypercase/internal/registry"
)

// A File is one file a side commits, by its top and its path: a case's
// out/<test>/<lang>/<path>, or its via/<test>/<lang>/<path>, a file
// converter's product; or a variant's in/<path>, or its delete or declined
// section, whose path is "".
type File struct{ Top, Path string }

// Compare orders files by their tops, then their paths.
func (f File) Compare(o File) int {
	return cmp.Or(strings.Compare(f.Top, o.Top), strings.Compare(f.Path, o.Path))
}

// A Side is one language's side of a comparison: a case, of its input and
// its test, or a perturbation's variant, of its input and the zero test.
type Side struct {
	Input archive.InputID
	Test  archive.TestID
	// Reg is the registry whose update writes the side: its test's
	// owner's, or its perturbation's.
	Reg registry.Reg
	// Files are what the side commits that the comparison compares: a
	// case's files under out/<test>/<lang>/, its outcome, its inputs file
	// and its declared outputs, and a file converter's product; or a
	// variant's in/ tree, and its delete or declined section.
	Files map[File][]byte
	// Written records that the language's update has written the side: a
	// case that commits a file, or a variant that commits a section, its
	// cases' sections among them.
	Written bool
	// Marked records that a gap marks the side's case, or its variant, or
	// the perturbation's variant the case is on, which says that language's
	// files are wrong, so the comparison leaves the side out.
	Marked bool
	// ByVariant records, of a case's side, that the gap that marks it is
	// its variant's: a gap marks the perturbation's variant the case is on,
	// and none marks the case.
	ByVariant bool
}

// compared reports whether the comparison compares the side: one written
// that no gap marks.
func (x Side) compared() bool { return x.Written && !x.Marked }

// Lang is the side's language: its test's, or its variant's.
func (x Side) Lang() string {
	if x.Test.IsZero() {
		return x.Input.Lang()
	}
	return x.Test.Lang()
}

// Section returns the member of the archive that is the side's file f.
func (x Side) Section(f File) archive.Member {
	switch f.Top {
	case archive.Out:
		return x.Input.Out(x.Test, f.Path)
	case archive.Via:
		return x.Input.Via(x.Test, f.Path)
	case archive.In:
		return x.Input.In(f.Path)
	}
	return x.Input.Section(f.Top)
}

// A Comparison is what two or more languages each have of one thing that
// they make alike: a test's cases of one input, each language's on the
// base, or on one hand-written variant, or on the variant its own
// perturbation of one name makes; or those variants themselves. Its Sides
// are each language's, in the order of their owners' registries.
type Comparison struct {
	Sides []Side
	// ByDesign are the lines of the input's differences section that name
	// two of a test's comparison's sides, each of which says that their
	// cases differ by design. A comparison of a perturbation's variants, or
	// of the cases on them, has none: only the base's differences section,
	// and each hand-written variant's, mark comparisons, of their own
	// input's cases.
	ByDesign []archive.Difference
}

// side returns the place in Sides of the side of the test id, or -1.
func (c Comparison) side(id archive.TestID) int {
	return slices.IndexFunc(c.Sides, func(x Side) bool { return x.Test == id })
}

// byDesign returns the line of ByDesign that says the cases of the sides at
// a and b differ by design, if one does: a line whose two sides the
// comparison compares, one of which commits the same files as a, and the
// other the same files as b. With three languages or more, a line so
// accepts the difference between any two sides that commit its own two
// sides' files, whichever side the comparison compares first.
func (c Comparison) byDesign(a, b int) (archive.Difference, bool) {
	same := func(i, j int) bool { return len(differing(c.Sides[i], c.Sides[j])) == 0 }
	for _, d := range c.ByDesign {
		i, j := c.side(d.Tests[0]), c.side(d.Tests[1])
		if i < 0 || j < 0 || !c.Sides[i].compared() || !c.Sides[j].compared() {
			continue
		}
		if same(i, a) && same(j, b) || same(i, b) && same(j, a) {
			return d, true
		}
	}
	return archive.Difference{}, false
}

// Exempt reports whether gaps leave the comparison none to compare: a gap
// marks one of its sides at least, which says that language's files are
// wrong, so the comparison leaves the side out, and fewer than two sides
// written remain that no gap marks.
func (c Comparison) Exempt() bool {
	n := 0
	for _, x := range c.Sides {
		if x.compared() {
			n++
		}
	}
	return n < 2 && slices.ContainsFunc(c.Sides, func(x Side) bool { return x.Marked })
}

// A Difference is how one side's files differ from another's.
type Difference struct {
	// Against and Of are the two sides, by their places in the
	// comparison's Sides: Against is the first side it compares, and Of one
	// it compares after it.
	Against, Of int
	// Files are those one of them commits and the other doesn't, and those
	// both commit whose bytes differ, by top, then path.
	Files []File
	// ByDesign is the line of the input's differences section that says the
	// two sides' cases differ by design, where one does, so the difference
	// fails no run; nil where none does.
	ByDesign *archive.Difference
}

// Differences returns how each side the comparison compares after the
// first differs from it, for each that does. It compares the sides written
// that no gap marks. A side not written isn't compared, as one whose
// language's update hasn't written it yet, which that language's normal run
// reports; nor is a side a gap marks, which says its files are wrong. An
// exempt comparison has none. A difference that a line of ByDesign accepts,
// as byDesign judges it, has that line, which says it is by design.
func (c Comparison) Differences() []Difference {
	first := slices.IndexFunc(c.Sides, Side.compared)
	if first < 0 {
		return nil
	}
	x := c.Sides[first]
	var out []Difference
	for i := first + 1; i < len(c.Sides); i++ {
		y := c.Sides[i]
		if !y.compared() {
			continue
		}
		if files := differing(x, y); len(files) > 0 {
			df := Difference{Against: first, Of: i, Files: files}
			if d, ok := c.byDesign(first, i); ok {
				df.ByDesign = &d
			}
			out = append(out, df)
		}
	}
	return out
}

// differing returns the files one of the sides x and y commits and the
// other doesn't, and those both commit whose bytes differ, by top, then
// path.
func differing(x, y Side) []File {
	keys := slices.Collect(maps.Keys(x.Files))
	for k := range y.Files {
		if _, ok := x.Files[k]; !ok {
			keys = append(keys, k)
		}
	}
	slices.SortFunc(keys, File.Compare)
	var files []File
	for _, k := range keys {
		xd, xok := x.Files[k]
		yd, yok := y.Files[k]
		if xok != yok || !bytes.Equal(xd, yd) {
			files = append(files, k)
		}
	}
	return files
}

// Stale returns the lines of ByDesign whose two sides the comparison
// compares, each written and marked by no gap, and commit the same files:
// the difference the line says is by design is gone, so the line fails the
// comparison. A line one of whose sides isn't compared is neither stale
// nor in force: that side's language's normal run reports a side not
// written, and a gap says a marked side's files are wrong.
func (c Comparison) Stale() []StaleLine {
	var out []StaleLine
	for _, d := range c.ByDesign {
		i, j := c.side(d.Tests[0]), c.side(d.Tests[1])
		if i < 0 || j < 0 || !c.Sides[i].compared() || !c.Sides[j].compared() {
			continue
		}
		if len(differing(c.Sides[i], c.Sides[j])) == 0 {
			out = append(out, StaleLine{Line: d, Sides: [2]int{i, j}})
		}
	}
	return out
}

// A StaleLine is a line of a comparison's ByDesign whose two sides commit
// the same files.
type StaleLine struct {
	Line archive.Difference
	// Sides are the places in the comparison's Sides of the line's two
	// cases, in the order the line names them.
	Sides [2]int
}

// Closed returns the places in Sides of the variants a gap marks whose gap
// is closed, in a comparison of a perturbation's variants: each marked side
// that commits a file, where the sides written that no gap marks, of one at
// least, each commit the same files as it. Another marked side settles
// nothing, so two languages may mark the same wrong variant. A comparison of
// a test's cases has none, since a case's own run judges its gap.
func (c Comparison) Closed() []int {
	var out []int
	for i, x := range c.Sides {
		if !x.Test.IsZero() || !x.Marked || len(x.Files) == 0 {
			continue
		}
		others, same := 0, true
		for _, y := range c.Sides {
			if y.Marked || !y.Written {
				continue
			}
			others++
			same = same && maps.EqualFunc(x.Files, y.Files, bytes.Equal)
		}
		if others > 0 && same {
			out = append(out, i)
		}
	}
	return out
}

// VariantFiles returns the files of the archive a that record the
// perturbation's variant id, which a comparison of its variants compares:
// its in/ tree, and its delete or declined section. A variant that has none
// of them is one the archive doesn't record.
func VariantFiles(a *archive.Archive, id archive.InputID) map[File][]byte {
	files := map[File][]byte{}
	for p, data := range cases.Committed(a, id.InDir()) {
		files[File{archive.In, p}] = data
	}
	for _, top := range []string{archive.Delete, archive.Declined} {
		if data, ok := a.Section(id.Section(top).String()); ok {
			files[File{top, ""}] = data
		}
	}
	return files
}

// Tests returns the tests packages own over the corpus c, as the registries
// d declare them, by name, each name's in the order of their owners'
// registries. A name with two or more is a test that many languages run
// over the corpus, whose cases Compare compares.
func Tests(d *registry.Declared, c *registry.Corpus) map[string][]*registry.Test {
	order := map[registry.Reg]int{} // each registry's place in the registries' order
	for i, g := range d.Regs {
		order[g] = i
	}
	tests := map[string][]*registry.Test{}
	for _, t := range d.Owned(c.Dir) {
		tests[t.ID.Name()] = append(tests[t.ID.Name()], t)
	}
	for _, ts := range tests {
		slices.SortStableFunc(ts, func(a, b *registry.Test) int { return cmp.Compare(order[*a.Owner], order[*b.Owner]) })
	}
	return tests
}

// Compare returns the comparisons of the archive a, an input of the corpus
// c, as the registries d declare what runs over the corpus. A test of one
// name that two languages run over the corpus has a comparison for the
// base, and one for each hand-written variant, of every language's case of
// that input. A perturbation of one name that two languages list for the
// corpus's type has a comparison of the variants each language's makes of
// the base, and one for each test of one name that two of those languages
// run, of each language's case on the variant its own perturbation makes.
// The tests come by name, and the perturbations by name, the variants'
// comparison before their cases'.
//
// A side is marked where a gap marks it, as [cases.Marks] reads the
// archive's gaps: a case's where a gap marks the case, or the
// perturbation's variant the case is on, which says the variant is wrong,
// and with it what each of its cases commits; and a variant's where a gap
// marks the variant. A gap marks a variant only where the archive records
// it, as VariantFiles reads it, as a normal run and the loader judge it.
//
// A comparison of a test's cases on the base, or on a hand-written variant,
// has the lines of that input's differences section that name two of its
// sides, as ByDesign.
func Compare(d *registry.Declared, c *registry.Corpus, a *archive.Archive) []Comparison {
	tests := Tests(d, c)
	marks := cases.Marks(a)
	// mark reports whether a gap marks the case of test on in, or, for the
	// zero test, the variant in; or marks in, a perturbation's variant the
	// archive records, and so each case on it, which byVariant reports of a
	// case no gap marks itself.
	mark := func(in archive.InputID, test archive.TestID) (marked, byVariant bool) {
		_, whole := marks[cases.Case{Input: in}]
		whole = whole && len(VariantFiles(a, in)) > 0
		if test.IsZero() {
			return whole, false
		}
		_, own := marks[cases.Case{Input: in, Test: test}]
		return own || whole, whole && !own
	}
	var out []Comparison
	// casesOf adds the comparisons of the cases of each test that two
	// languages run, each language's on the input inputOf gives for it, if
	// any.
	casesOf := func(inputOf func(lang string) (archive.InputID, bool), differences []archive.Difference) {
		for _, name := range slices.Sorted(maps.Keys(tests)) {
			var sides []Side
			for _, t := range tests[name] {
				in, ok := inputOf(t.ID.Lang())
				if !ok {
					continue
				}
				x := Side{Input: in, Test: t.ID, Reg: *t.Owner, Files: map[File][]byte{}}
				x.Marked, x.ByVariant = mark(in, t.ID)
				for p, data := range cases.Committed(a, in.OutDir(t.ID)) {
					x.Files[File{archive.Out, p}] = data
				}
				if t.Converter != nil && t.Converter.File {
					for p, data := range cases.Committed(a, in.ViaDir(t.ID)) {
						x.Files[File{archive.Via, p}] = data
					}
				}
				x.Written = len(x.Files) > 0
				sides = append(sides, x)
			}
			if len(sides) < 2 {
				continue
			}
			cn := Comparison{Sides: sides}
			for _, l := range differences {
				if cn.side(l.Tests[0]) >= 0 && cn.side(l.Tests[1]) >= 0 {
					cn.ByDesign = append(cn.ByDesign, l)
				}
			}
			out = append(out, cn)
		}
	}
	every := func(in archive.InputID) func(string) (archive.InputID, bool) {
		return func(string) (archive.InputID, bool) { return in, true }
	}
	casesOf(every(archive.InputID{}), a.Differences())
	for _, v := range a.Variants() {
		if v.ID.Kind() == archive.Variant {
			casesOf(every(v.ID), v.Differences)
		}
	}
	perturbations := d.PerturbationLangs(c)
	for _, name := range slices.Sorted(maps.Keys(perturbations)) {
		ps := perturbations[name]
		if len(ps) < 2 {
			continue
		}
		var sides []Side
		for _, q := range ps {
			x := Side{Input: q.ID, Reg: q.Owner, Files: VariantFiles(a, q.ID)}
			x.Marked, _ = mark(q.ID, archive.TestID{})
			x.Written = len(cases.Committed(a, q.ID.Prefix())) > 0
			sides = append(sides, x)
		}
		out = append(out, Comparison{Sides: sides})
		casesOf(func(lang string) (archive.InputID, bool) {
			i := slices.IndexFunc(ps, func(q registry.CorpusPerturbation) bool { return q.ID.Lang() == lang })
			if i < 0 {
				return archive.InputID{}, false
			}
			return ps[i].ID, true
		}, nil)
	}
	return out
}
