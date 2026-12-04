package report

import (
	"maps"
	"strings"

	"github.com/sdboyer/hypercase/archive"
	"github.com/sdboyer/hypercase/internal/diff"
	"github.com/sdboyer/hypercase/internal/view"
)

// viewChanges returns what changed from bs, the base's snapshot, to hs,
// the head's, as the view's model holds it: the cells' changes as the
// report ranks them, each placed in its hypercase by view.Compare, the
// corpus checks' findings changes, the base's problems, and the revision
// whose cells commit no inputs files, where the other's do, as the report
// gives each. bm and hm are the two snapshots' models, and registered
// records that a registry records the corpus root at the base.
func viewChanges(bs, hs *snapshot, bm, hm *view.Model, registered bool, links *linker) *view.Changes {
	// A property's description is the head's, or the base's where the
	// head lists no property of its name, as the report's is.
	props := maps.Clone(bs.props)
	maps.Copy(props, hs.props)
	prefixes := map[string]string{}
	for _, s := range []*snapshot{bs, hs} {
		for k := range s.cases {
			prefixes[k.String()] = k.prefix()
		}
	}
	var cells []view.CellChange
	for _, c := range changes(bs, hs, props, links) {
		cc := view.CellChange{Case: c.Case, Column: c.Column, Rank: c.Rank.String(), Files: []view.FileChange{}}
		for _, f := range c.Files {
			cc.Files = append(cc.Files, viewFile(f, prefixes[c.Case], c.Column))
		}
		cells = append(cells, cc)
	}
	ch := view.Compare(bm, hm, cells)
	for _, f := range findingsChanges(bs, hs, links) {
		ch.Findings = append(ch.Findings, view.FindingsChange{
			Package: f.Package, Check: f.Check, Description: list(viewText(f.Description)),
			Disappeared: list(f.Disappeared), Appeared: list(f.Appeared),
		})
	}
	for _, p := range bs.problems {
		ch.Problems = append(ch.Problems, view.Problem{Where: p.Where, Msg: p.Msg})
	}
	switch {
	// The base has no registries where it predates the project's use of
	// hypercase, and then no cells, and so no ranges to lack.
	case !bs.ranges && hs.ranges && registered:
		ch.Unranged = &view.Unranged{At: bs.rev.Name, Format: bs.format}
	case bs.ranges && !hs.ranges:
		ch.Unranged = &view.Unranged{At: hs.rev.Name, Format: hs.format}
	}
	return ch
}

// viewFile returns a changed file of a cell as the model holds it, with
// the archive section that holds it: under the case's prefix, its
// column's out/ directory's, or, for its product's, its via/ directory's.
func viewFile(f FileChange, prefix, column string) view.FileChange {
	section := prefix + archive.Out + "/" + column + "/" + f.Path
	if strings.HasPrefix(f.Path, archive.Via+"/") {
		section = prefix + f.Path
	}
	vf := view.FileChange{
		Path: f.Path, Section: section, How: f.How,
		Diff: viewDiff(f.Diff), Added: f.Added, Removed: f.Removed, Unaligned: f.Unaligned,
		Ranges: []view.Line{},
	}
	for _, r := range f.Ranges {
		vf.Ranges = append(vf.Ranges, view.Line{Kind: rangeClass(r), Text: string(r.Kind) + " " + r.Text})
	}
	if in := f.Inputs; in != nil {
		vi := &view.Inputs{Excerpts: []view.Excerpt{}}
		for i, m := range in.Maps {
			if m != nil {
				vi.Maps[i] = &view.InputsMap{At: m.At, All: m.All, Ranges: m.Ranges, Note: m.Note}
			}
		}
		for _, e := range in.Excerpts {
			ve := view.Excerpt{
				Section: e.Section, At: list(e.At), Lines: []view.Line{},
				Diff: viewDiff(e.Diff), Added: e.Added, Removed: e.Removed, Unaligned: e.Unaligned,
				DiffAt: e.DiffAt, Note: e.Note,
			}
			for _, l := range e.Lines {
				ve.Lines = append(ve.Lines, view.Line{Kind: excerptClass(l), Text: excerptText(l)})
			}
			vi.Excerpts = append(vi.Excerpts, ve)
		}
		if c := in.Cut; c != nil {
			vi.Cut = cutNote(c)
		}
		vf.Inputs = vi
	}
	return vf
}

// viewDiff returns a line diff as the report's page shows it.
func viewDiff(lines []diff.Line) []view.Line {
	out := []view.Line{}
	for _, l := range lines {
		class, text := diffLine(l)
		out = append(out, view.Line{Kind: class, Text: text})
	}
	return out
}
