package strip

import (
	"fmt"
	"slices"
	"testing"

	"github.com/sdboyer/hypercase/archive"
	"github.com/sdboyer/hypercase/internal/lang"
)

// tricky is an archive built to trick a selection that reads names
// loosely: a tree named out, a path through a directory named via,
// hand-written variants named out, perturbation and via, and a
// perturbation named in, beside ordinary update-written sections at every
// level, as a reader merges them with the archive.
const tricky = `A1 is twice B1, with names that read like an update's.
-- in/out/A1 --
=B1*2
-- in/sheet/via/B1 --
3
-- flaws --
circular
-- out/evaluate/go/outcome --
accepted
-- out/evaluate/go/values.txt --
A1 6
-- variant/out/about --
A variant named out, whose A1 is three times B1.
-- variant/out/in/out/A1 --
=B1*3
-- variant/out/out/evaluate/go/outcome --
accepted
-- variant/perturbation/about --
A variant named perturbation, with no A1.
-- variant/perturbation/delete --
out/A1
-- variant/perturbation/out/evaluate/go/outcome --
accepted
-- variant/via/about --
A variant named via, whose B1 is four.
-- variant/via/flaws --
circular
-- variant/via/in/sheet/via/B1 --
4
-- variant/via/via/import/go/sheet/A1 --
4
-- variant/via/out/import/go/outcome --
accepted
-- perturbation/in/go/in/sheet/A1 --
=A1
-- perturbation/in/go/delete --
out/A1
-- perturbation/in/go/declined --
the base states dangling, which in neither gives nor keeps
-- perturbation/in/go/via/import/go/sheet/A1 --
=A1
-- perturbation/in/go/out/evaluate/go/outcome --
stopped resolve
`

// dir is the directory of the fixtures' archive in a harness directory.
const dir = "testdata/hypercase/go/_top/sheet/tricky/"

// filesOf returns the files of a's update-written sections, as a harness
// directory of Go keeps them, each read or not as read says.
func filesOf(a *archive.Archive, read bool) []File {
	var fs []File
	for _, s := range a.Sections {
		if m, err := archive.ParseMember(s.Name); err == nil && !m.HandWritten() {
			fs = append(fs, File{Path: dir + m.HarnessPath(), Member: m, Read: read})
		}
	}
	return fs
}

// paths gives each name, an update-written member's, as the path of its
// file in the fixtures' harness directory.
func paths(names ...string) []string {
	var ps []string
	for _, n := range names {
		m, err := archive.ParseMember(n)
		if err != nil {
			panic(err)
		}
		ps = append(ps, dir+m.HarnessPath())
	}
	return ps
}

// TestSelects: a selection selects exactly the update-written members
// within its limits, by their parts, of an archive built to trick it, and
// no hand-written member: every one with no limit, a test's out/ and via/
// at every level with a test, everything under a perturbation's variant,
// its in/, delete and declined among them, with a perturbation, and the
// test's under that variant with both.
func TestSelects(t *testing.T) {
	t.Parallel()
	a := archive.Parse([]byte(tricky))
	if ps := a.CheckWithWritten(); len(ps) > 0 {
		t.Fatalf("the tricky archive has problems of form: %v", ps)
	}
	in := archive.PerturbationID("in", lang.Go)
	for _, tt := range []struct {
		sel  Selection
		want []string
	}{
		{Selection{}, []string{
			"out/evaluate/go/outcome",
			"out/evaluate/go/values.txt",
			"variant/out/out/evaluate/go/outcome",
			"variant/perturbation/out/evaluate/go/outcome",
			"variant/via/via/import/go/sheet/A1",
			"variant/via/out/import/go/outcome",
			"perturbation/in/go/in/sheet/A1",
			"perturbation/in/go/delete",
			"perturbation/in/go/declined",
			"perturbation/in/go/via/import/go/sheet/A1",
			"perturbation/in/go/out/evaluate/go/outcome",
		}},
		{Selection{Test: goTest("evaluate")}, []string{
			"out/evaluate/go/outcome",
			"out/evaluate/go/values.txt",
			"variant/out/out/evaluate/go/outcome",
			"variant/perturbation/out/evaluate/go/outcome",
			"perturbation/in/go/out/evaluate/go/outcome",
		}},
		{Selection{Test: goTest("import")}, []string{
			"variant/via/via/import/go/sheet/A1",
			"variant/via/out/import/go/outcome",
			"perturbation/in/go/via/import/go/sheet/A1",
		}},
		{Selection{Perturbation: in}, []string{
			"perturbation/in/go/in/sheet/A1",
			"perturbation/in/go/delete",
			"perturbation/in/go/declined",
			"perturbation/in/go/via/import/go/sheet/A1",
			"perturbation/in/go/out/evaluate/go/outcome",
		}},
		{Selection{Test: goTest("evaluate"), Perturbation: in}, []string{"perturbation/in/go/out/evaluate/go/outcome"}},
		{Selection{Perturbation: archive.PerturbationID("in", "rust")}, nil},
		{Selection{Test: archive.NewTestID("evaluate", "rust")}, nil},
	} {
		var got []string
		for _, s := range a.Sections {
			if m, err := archive.ParseMember(s.Name); err == nil && tt.sel.Selects(m) {
				got = append(got, s.Name)
			}
		}
		if !slices.Equal(got, tt.want) {
			t.Errorf("%+v selects %q, not %q", tt.sel, got, tt.want)
		}
		if r := Plan(a, filesOf(a, true), tt.sel); !slices.Equal(r.Removed, paths(tt.want...)) || len(r.Gaps) > 0 {
			t.Errorf("Plan with %+v = %+v, want it to remove %q and leave no hypercase", tt.sel, r, paths(tt.want...))
		}
	}
	if r := Plan(a, nil, Selection{}); len(r.Removed)+len(r.Gaps) > 0 {
		t.Errorf("Plan of no files = %+v", r)
	}
}

// TestPlanShared: a hand-written variant's hypercase that a variant/* line of
// the base's marks, as its committed failure is the base's, is marked,
// and Plan leaves its files, naming the base's line. One whose failure
// differs isn't.
func TestPlanShared(t *testing.T) {
	t.Parallel()
	a := archive.Parse([]byte(`A1 is a negative number.
-- in/sheet/A1 --
-3
-- gaps --
parse/go A negative number is valid. Waits on sheets#3.
variant/* parse/go A negative number is valid. Waits on sheets#3.
-- out/parse/go/failure --
A1: unexpected "-"
-- out/parse/go/outcome --
failed
-- variant/doubled/about --
B1 doubles A1.
-- variant/doubled/in/sheet/B1 --
=A1*2
-- variant/doubled/out/parse/go/failure --
A1: unexpected "-"
-- variant/doubled/out/parse/go/outcome --
failed
-- variant/moved/about --
The number is in B1.
-- variant/moved/delete --
sheet/A1
-- variant/moved/in/sheet/B1 --
-3
-- variant/moved/out/parse/go/failure --
B1: unexpected "-"
-- variant/moved/out/parse/go/outcome --
failed
`))
	if ps := a.CheckWithWritten(); len(ps) > 0 {
		t.Fatal(ps)
	}
	r := Plan(a, filesOf(a, true), Selection{})
	want := []Gap{
		{Input: archive.InputID{}, Test: goTest("parse"), Gaps: "gaps", Line: 1, Files: paths("out/parse/go/failure", "out/parse/go/outcome")},
		{Input: archive.VariantID("doubled"), Test: goTest("parse"), Gaps: "gaps", Line: 2, Files: paths("variant/doubled/out/parse/go/failure", "variant/doubled/out/parse/go/outcome")},
	}
	if fmt.Sprint(r.Gaps) != fmt.Sprint(want) {
		t.Errorf("Plan leaves %+v, want %+v", r.Gaps, want)
	}
	if want := paths("variant/moved/out/parse/go/failure", "variant/moved/out/parse/go/outcome"); !slices.Equal(r.Removed, want) {
		t.Errorf("Plan removes %q, want %q", r.Removed, want)
	}
}

// TestPlanUnread: a file no reader reads is part of no hypercase, so Plan
// removes it though a gap marks the hypercase its name gives, and leaves the
// hypercase's files that are read: a via/<test>/… of a test that is no file
// morphism, which no update writes, goes, and the hypercase's out/<test>/…
// stays. With no file read, every one goes.
func TestPlanUnread(t *testing.T) {
	t.Parallel()
	a := archive.Parse([]byte(`A CSV that import makes a sheet of, with a via/ for resolve too.
-- in/csv/prices.csv --
A1,3
-- gaps --
import/go Keeps the price's currency. Waits on sheets#7.
resolve/go Names the cycle's cells. Waits on sheets#5.
-- via/import/go/sheet/A1 --
3
-- via/resolve/go/sheet/A1 --
3
-- out/import/go/outcome --
accepted
-- out/resolve/go/outcome --
accepted
`))
	if ps := a.CheckWithWritten(); len(ps) > 0 {
		t.Fatalf("the archive has problems of form: %v", ps)
	}
	files := filesOf(a, true)
	unread := paths("via/resolve/go/sheet/A1")[0]
	for i := range files {
		files[i].Read = files[i].Path != unread
	}
	for _, sel := range []Selection{{}, {Test: goTest("resolve")}} {
		r := Plan(a, files, sel)
		if want := []string{unread}; !slices.Equal(r.Removed, want) {
			t.Errorf("Plan(%+v) removes %q, not %q", sel, r.Removed, want)
		}
		gaps := map[string][]string{}
		for _, g := range r.Gaps {
			gaps[g.Test.Name()] = g.Files
		}
		if want := paths("out/resolve/go/outcome"); !slices.Equal(gaps["resolve"], want) {
			t.Errorf("Plan(%+v) leaves resolve's marked hypercase %q, not %q", sel, gaps["resolve"], want)
		}
		if want := paths("via/import/go/sheet/A1", "out/import/go/outcome"); sel.Test.IsZero() && !slices.Equal(gaps["import"], want) {
			t.Errorf("Plan(%+v) leaves import's marked hypercase %q, not %q", sel, gaps["import"], want)
		}
	}
	if r := Plan(a, filesOf(a, false), Selection{}); len(r.Gaps) > 0 || len(r.Removed) != 4 {
		t.Errorf("Plan of files none of which is read = %+v, want it to remove all 4", r)
	}
}

// TestGapInputs: a hypercase's inputs file is one of its files: a marked hypercase
// keeps it with its other files, and lists it among them, and a selection
// that removes marked hypercases removes it, as one of a hypercase no gap marks is
// removed.
func TestGapInputs(t *testing.T) {
	t.Parallel()
	a := archive.Parse([]byte(`A sheet whose evaluate hypercase a gap marks.
-- in/sheet/A1 --
3
-- gaps --
evaluate/go Prints A1 wrongly. Waits on sheets#3.
-- out/evaluate/go/inputs --
values.txt
  in/sheet/A1
-- out/evaluate/go/outcome --
accepted
-- out/evaluate/go/values.txt --
A1 3
-- out/list/go/files.txt --
1 file
-- out/list/go/inputs --
files.txt
  all inputs
-- out/list/go/outcome --
accepted
`))
	if ps := a.CheckWithWritten(); len(ps) > 0 {
		t.Fatalf("the archive has problems of form: %v", ps)
	}
	evaluate := paths("out/evaluate/go/inputs", "out/evaluate/go/outcome", "out/evaluate/go/values.txt")
	list := paths("out/list/go/files.txt", "out/list/go/inputs", "out/list/go/outcome")
	for _, tt := range []struct {
		sel     Selection
		removed []string
		gaps    []string
	}{
		{Selection{}, list, evaluate},
		{Selection{Test: goTest("evaluate")}, nil, evaluate},
		{Selection{Test: goTest("evaluate"), Gaps: true}, evaluate, nil},
		{Selection{Gaps: true}, slices.Concat(evaluate, list), nil},
	} {
		r := Plan(a, filesOf(a, true), tt.sel)
		if !slices.Equal(r.Removed, tt.removed) {
			t.Errorf("Plan(%+v) removes %q, not %q", tt.sel, r.Removed, tt.removed)
		}
		var gaps []string
		for _, g := range r.Gaps {
			gaps = append(gaps, g.Files...)
		}
		if !slices.Equal(gaps, tt.gaps) {
			t.Errorf("Plan(%+v) leaves the marked hypercases' files %q, not %q", tt.sel, gaps, tt.gaps)
		}
	}
}

// goTest is the test named name that Go's hypercase runs.
func goTest(name string) archive.TestID { return archive.NewTestID(name, lang.Go) }
