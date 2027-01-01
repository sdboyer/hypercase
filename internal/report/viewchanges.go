package report

import (
	"maps"
	"strings"

	"github.com/sdboyer/hypercase/archive"
	"github.com/sdboyer/hypercase/internal/diff"
	"github.com/sdboyer/hypercase/internal/view"
)

// viewChanges returns what changed from bs, the base's snapshot, to hs,
// the head's, as the view's model has it: the hypercases' changes as the
// report ranks them, each placed in its Case by view.Compare, the
// corpus checks' findings changes and the base's problems, as its model
// gives them. bm and hm are the two snapshots' models.
func viewChanges(bs, hs *snapshot, bm, hm *view.Model, links *linker) *view.Changes {
	// A flaw's description is the head's, or the base's where the head
	// lists no flaw of its name, as the report's is.
	flaws := maps.Clone(bs.flaws)
	maps.Copy(flaws, hs.flaws)
	ins := map[string]archive.InputID{}
	for _, s := range []*snapshot{bs, hs} {
		for k := range s.inputs {
			ins[k.String()] = k.in
		}
	}
	var hypercases []view.HypercaseChange
	for _, c := range changes(bs, hs, flaws, links) {
		hc := view.HypercaseChange{Input: c.Input, Test: c.Test, Rank: c.Rank.String(), Files: []view.FileChange{}, Inputs: c.Inputs}
		for _, f := range c.Files {
			hc.Files = append(hc.Files, viewFile(f, ins[c.Input], c.testID))
		}
		hypercases = append(hypercases, hc)
	}
	ch := view.Compare(bm, hm, hypercases)
	hm.AddSince(bm)
	for _, f := range findingsChanges(bs, hs, links) {
		ch.Findings = append(ch.Findings, view.FindingsChange{
			Package: f.Package, Check: f.Check, Description: list(viewText(f.Description)),
			Disappeared: list(f.Disappeared), Appeared: list(f.Appeared),
		})
	}
	ch.Problems = append(ch.Problems, bm.Problems...)
	return ch
}

// viewFile returns a changed file of a hypercase of the input in as the model
// has it, with the archive section that contains it: the input's
// out/<test>/<lang>/ member of it, or, for its product's, its
// via/<test>/<lang>/ member. A product's file's path is under
// via/<test>/, as an inputs file maps it.
func viewFile(f FileChange, in archive.InputID, test archive.TestID) view.FileChange {
	section := in.Out(test, f.Path).String()
	if f.Product {
		section = in.Via(test, strings.TrimPrefix(f.Path, productPrefix(test))).String()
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
