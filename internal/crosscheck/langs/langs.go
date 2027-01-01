// Package langs compares, across languages, what is one in every language
// that has it: a test of one name, which each language runs, so on each
// variant its hypercases in every language commit the same files, and a
// perturbation of one name, which makes the same variant of each input in
// every language. It is the cross-check hypercase has built in, which no
// registry lists. The root-package check fails a normal run on each
// difference it finds, and hypercase view shows each comparison's standing,
// both through this package, so the two agree on what it compares.
package langs

import (
	"bytes"
	"cmp"
	"maps"
	"slices"
	"strings"

	"github.com/sdboyer/hypercase/archive"
	"github.com/sdboyer/hypercase/internal/hypercases"
	"github.com/sdboyer/hypercase/internal/registry"
)

// A File is one file a side commits, by its top and its path: a hypercase's
// out/<test>/<lang>/<path>, or its via/<test>/<lang>/<path>, a file
// morphism's product; or a variant's in/<path>, or its delete or declined
// section, whose path is "".
type File struct{ Top, Path string }

// Compare orders files by their tops, then their paths.
func (f File) Compare(o File) int {
	return cmp.Or(strings.Compare(f.Top, o.Top), strings.Compare(f.Path, o.Path))
}

// A Side is one language's side of a comparison: a hypercase, of its input and
// its test, or a perturbation's variant, of its input and the zero test.
type Side struct {
	Input archive.InputID
	Test  archive.TestID
	// Reg is the registry whose update writes the side: its test's
	// owner's, or its perturbation's.
	Reg registry.Reg
	// Files are what the side commits that the comparison compares: a
	// hypercase's files under out/<test>/<lang>/, its outcome, its inputs file
	// and its declared outputs, and a file morphism's product; or a
	// variant's in/ tree, and its delete or declined section.
	Files map[File][]byte
	// Written records that the language's update has written the side: a
	// hypercase that commits a file, or a variant that commits a section, its
	// hypercases' sections among them.
	Written bool
	// Marked records that a gap marks the side's hypercase, or its variant, or
	// the perturbation's variant the hypercase is on, which says that language's
	// files are wrong, so the comparison leaves the side out.
	Marked bool
	// ByVariant records, of a hypercase's side, that the gap that marks it is
	// its variant's: a gap marks the perturbation's variant the hypercase is on,
	// and none marks the hypercase.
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
// they make alike: a test's hypercases of one input, each language's on the
// base, or on one hand-written variant, or on the variant its own
// perturbation of one name makes; or those variants themselves. Its Sides
// are each language's, in the order of their owners' registries.
type Comparison struct {
	Sides []Side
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
}

// Differences returns how each side the comparison compares after the
// first differs from it, for each that does. It compares the sides written
// that no gap marks. A side not written isn't compared, as one whose
// language's update hasn't written it yet, which that language's normal run
// reports; nor is a side a gap marks, which says its files are wrong. An
// exempt comparison has none.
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
		if len(files) > 0 {
			out = append(out, Difference{Against: first, Of: i, Files: files})
		}
	}
	return out
}

// Closed returns the places in Sides of the variants a gap marks whose gap
// is closed, in a comparison of a perturbation's variants: each marked side
// that commits a file, where the sides written that no gap marks, of one at
// least, each commit the same files as it. Another marked side settles
// nothing, so two languages may mark the same wrong variant. A comparison of
// a test's hypercases has none, since a hypercase's own run judges its gap.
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
	for p, data := range hypercases.Committed(a, id.InDir()) {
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
// over the corpus, whose hypercases Compare compares.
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
// base, and one for each hand-written variant, of every language's hypercase of
// that input. A perturbation of one name that two languages list for the
// corpus's type has a comparison of the variants each language's makes of
// the base, and one for each test of one name that two of those languages
// run, of each language's hypercase on the variant its own perturbation makes.
// The tests come by name, and the perturbations by name, the variants'
// comparison before their hypercases'.
//
// A side is marked where a gap marks it, as [hypercases.Marks] reads the
// archive's gaps: a hypercase's where a gap marks the hypercase, or the
// perturbation's variant the hypercase is on, which says the variant is wrong,
// and with it what each of its hypercases commits; and a variant's where a gap
// marks the variant. A gap marks a variant only where the archive records
// it, as VariantFiles reads it, as a normal run and the loader judge it.
func Compare(d *registry.Declared, c *registry.Corpus, a *archive.Archive) []Comparison {
	tests := Tests(d, c)
	marks := hypercases.Marks(a)
	// mark reports whether a gap marks the hypercase of test on in, or, for the
	// zero test, the variant in; or marks in, a perturbation's variant the
	// archive records, and so each hypercase on it, which byVariant reports of a
	// hypercase no gap marks itself.
	mark := func(in archive.InputID, test archive.TestID) (marked, byVariant bool) {
		_, whole := marks[hypercases.Hypercase{Input: in}]
		whole = whole && len(VariantFiles(a, in)) > 0
		if test.IsZero() {
			return whole, false
		}
		_, own := marks[hypercases.Hypercase{Input: in, Test: test}]
		return own || whole, whole && !own
	}
	var out []Comparison
	// hypercasesOf adds the comparisons of the hypercases of each test that two
	// languages run, each language's on the input inputOf gives for it, if
	// any.
	hypercasesOf := func(inputOf func(lang string) (archive.InputID, bool)) {
		for _, name := range slices.Sorted(maps.Keys(tests)) {
			var sides []Side
			for _, t := range tests[name] {
				in, ok := inputOf(t.ID.Lang())
				if !ok {
					continue
				}
				x := Side{Input: in, Test: t.ID, Reg: *t.Owner, Files: map[File][]byte{}}
				x.Marked, x.ByVariant = mark(in, t.ID)
				for p, data := range hypercases.Committed(a, in.OutDir(t.ID)) {
					x.Files[File{archive.Out, p}] = data
				}
				if t.Morphism != nil && t.Morphism.File {
					for p, data := range hypercases.Committed(a, in.ViaDir(t.ID)) {
						x.Files[File{archive.Via, p}] = data
					}
				}
				x.Written = len(x.Files) > 0
				sides = append(sides, x)
			}
			if len(sides) > 1 {
				out = append(out, Comparison{Sides: sides})
			}
		}
	}
	every := func(in archive.InputID) func(string) (archive.InputID, bool) {
		return func(string) (archive.InputID, bool) { return in, true }
	}
	hypercasesOf(every(archive.InputID{}))
	for _, v := range a.Variants() {
		if v.ID.Kind() == archive.Variant {
			hypercasesOf(every(v.ID))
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
			x.Written = len(hypercases.Committed(a, q.ID.Prefix())) > 0
			sides = append(sides, x)
		}
		out = append(out, Comparison{Sides: sides})
		hypercasesOf(func(lang string) (archive.InputID, bool) {
			i := slices.IndexFunc(ps, func(q registry.CorpusPerturbation) bool { return q.ID.Lang() == lang })
			if i < 0 {
				return archive.InputID{}, false
			}
			return ps[i].ID, true
		})
	}
	return out
}
