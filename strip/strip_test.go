package strip

import (
	"bytes"
	"fmt"
	"os"
	"path/filepath"
	"slices"
	"strings"
	"testing"

	"github.com/sdboyer/hypercase/archive"
	"github.com/sdboyer/hypercase/internal/lang"
)

// tricky is an archive built to trick a strip that reads names loosely: a
// tree named out, a path through a directory named via, hand-written
// variants named out, perturbation and via, and a perturbation named in, beside
// ordinary update-written sections at every level.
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
-- perturbation/in/go/via/import/go/sheet/A1 --
=A1
-- perturbation/in/go/out/evaluate/go/outcome --
stopped resolve
`

// trickyUpdateWritten are tricky's update-written sections, listed by
// hand, so the test doesn't read them as strip does.
var trickyUpdateWritten = []string{
	"out/evaluate/go/outcome",
	"out/evaluate/go/values.txt",
	"variant/out/out/evaluate/go/outcome",
	"variant/perturbation/out/evaluate/go/outcome",
	"variant/via/via/import/go/sheet/A1",
	"variant/via/out/import/go/outcome",
	"perturbation/in/go/in/sheet/A1",
	"perturbation/in/go/delete",
	"perturbation/in/go/via/import/go/sheet/A1",
	"perturbation/in/go/out/evaluate/go/outcome",
}

// stripped reports how after differs from before less exactly the named
// sections: every other section byte for byte, in its order, and the
// comment.
func stripped(before, after *archive.Archive, removed []string) error {
	if !bytes.Equal(before.Comment, after.Comment) {
		return fmt.Errorf("the comment changed: %q, then %q", before.Comment, after.Comment)
	}
	var want []archive.Section
	for _, s := range before.Sections {
		if !slices.Contains(removed, s.Name) {
			want = append(want, s)
		}
	}
	if !slices.EqualFunc(want, after.Sections, func(a, b archive.Section) bool { return a.Name == b.Name && bytes.Equal(a.Data, b.Data) }) {
		return fmt.Errorf("the sections are %s, not %s", names(after.Sections), names(want))
	}
	return nil
}

func names(ss []archive.Section) string {
	var ns []string
	for _, s := range ss {
		ns = append(ns, s.Name)
	}
	return "[" + strings.Join(ns, " ") + "]"
}

// corpusRoot writes the archives, by path under testdata/, in a temp dir,
// and returns it.
func corpusRoot(t *testing.T, archives map[string]string) string {
	t.Helper()
	root := t.TempDir()
	for p, data := range archives {
		full := filepath.Join(root, "testdata", filepath.FromSlash(p))
		if err := os.MkdirAll(filepath.Dir(full), 0o755); err != nil {
			t.Fatal(err)
		}
		if err := os.WriteFile(full, []byte(data), 0o644); err != nil {
			t.Fatal(err)
		}
	}
	return root
}

func read(t *testing.T, p string) *archive.Archive {
	t.Helper()
	data, err := os.ReadFile(p)
	if err != nil {
		t.Fatal(err)
	}
	return archive.Parse(data)
}

// TestRecognition: strip removes exactly the update-written sections of
// an archive built to trick it, by name alone, and leaves every other
// section byte for byte, in its order. A strip that reads /out/ anywhere
// in a name as an output fails the same comparison.
func TestRecognition(t *testing.T) {
	t.Parallel()
	before := archive.Parse([]byte(tricky))
	if ps := before.Check(); len(ps) > 0 {
		t.Fatalf("the tricky archive has problems of form: %v", ps)
	}
	root := corpusRoot(t, map[string]string{"sheet/tricky.txtar": tricky})
	p := filepath.Join(root, "testdata", "sheet", "tricky.txtar")
	r, err := Archive(root, p, Selection{})
	if err != nil {
		t.Fatal(err)
	}
	if !slices.Equal(r.Removed, trickyUpdateWritten) {
		t.Errorf("Archive removed %q, not %q", r.Removed, trickyUpdateWritten)
	}
	if len(r.Gaps) > 0 {
		t.Errorf("Archive left cases as marked, and no gap marks one: %+v", r.Gaps)
	}
	if err := stripped(before, read(t, p), trickyUpdateWritten); err != nil {
		t.Error(err)
	}

	// The same comparison fails a strip that matches out/, via/ and
	// perturbation/ anywhere in a name.
	var loose []string
	for _, s := range before.Sections {
		n := "/" + s.Name
		if strings.Contains(n, "/out/") || strings.Contains(n, "/via/") || strings.Contains(n, "/perturbation/") {
			loose = append(loose, s.Name)
		}
	}
	if err := stripped(before, without(before, loose), trickyUpdateWritten); err == nil {
		t.Errorf("a strip that matches /out/ anywhere in a name passes the comparison, removing %q", loose)
	}
}

// TestDeclined: a perturbation's declined section is update-written, so
// strip removes it with no selection and with its perturbation's, and leaves
// it for a test's.
func TestDeclined(t *testing.T) {
	t.Parallel()
	const data = `A1 refers to B1048576, on the sheet's last row.
-- in/sheet/A1 --
=B1048576
-- out/evaluate/go/outcome --
passed
-- perturbation/looped/go/declined --
the base states dangling, which looped neither gives nor keeps
-- perturbation/renamed/go/declined --
A1: B1048576 is on the last row, so it can't move down
`
	for _, tt := range []struct {
		sel  Selection
		want []string
	}{
		{Selection{}, []string{"out/evaluate/go/outcome", "perturbation/looped/go/declined", "perturbation/renamed/go/declined"}},
		{Selection{Perturbation: archive.PerturbationID("looped", lang.Go)}, []string{"perturbation/looped/go/declined"}},
		{Selection{Test: goTest("evaluate")}, []string{"out/evaluate/go/outcome"}},
	} {
		root := corpusRoot(t, map[string]string{"sheet/last-row-ref.txtar": data})
		p := filepath.Join(root, "testdata", "sheet", "last-row-ref.txtar")
		r, err := Archive(root, p, tt.sel)
		if err != nil {
			t.Fatal(err)
		}
		if !slices.Equal(r.Removed, tt.want) {
			t.Errorf("Archive with %+v removed %q, not %q", tt.sel, r.Removed, tt.want)
		}
		if err := stripped(archive.Parse([]byte(data)), read(t, p), tt.want); err != nil {
			t.Errorf("Archive with %+v: %v", tt.sel, err)
		}
	}
}

// TestFinalNewline: an archive whose last section has no final newline
// reads as though it had one, as txtar reads every archive. Stripping it
// leaves that section's bytes as they read, and writes the archive in
// txtar's form, which has the newline, as an update writes it.
func TestFinalNewline(t *testing.T) {
	t.Parallel()
	const unended = "A1 is 3.\n-- out/evaluate/go/outcome --\naccepted\n-- in/sheet/A1 --\n3"
	root := corpusRoot(t, map[string]string{"sheet/unended.txtar": unended})
	p := filepath.Join(root, "testdata", "sheet", "unended.txtar")
	if data, _ := archive.Parse([]byte(unended)).Section("in/sheet/A1"); string(data) != "3\n" {
		t.Fatalf("in/sheet/A1 reads as %q, not %q", data, "3\n")
	}
	if _, err := Archive(root, p, Selection{}); err != nil {
		t.Fatal(err)
	}
	if got, _ := os.ReadFile(p); string(got) != "A1 is 3.\n-- in/sheet/A1 --\n3\n" {
		t.Errorf("strip left:\n%q", got)
	}
}

// TestPlanWritesNothing: Plan says what Archive removes, and an archive
// with nothing to remove gives an empty Result.
func TestPlanWritesNothing(t *testing.T) {
	t.Parallel()
	a := archive.Parse([]byte(tricky))
	if r := Plan(a, Selection{}); !slices.Equal(r.Removed, trickyUpdateWritten) {
		t.Errorf("Plan removes %q, not %q", r.Removed, trickyUpdateWritten)
	}
	if got := a.Format(); string(got) != tricky {
		t.Errorf("Plan changed the archive:\n%s", got)
	}
	hand := without(a, trickyUpdateWritten)
	if r := Plan(hand, Selection{}); len(r.Removed) > 0 || len(r.Gaps) > 0 {
		t.Errorf("Plan of an archive with only hand-written sections = %+v", r)
	}
}

// TestPlanShared: a hand-written variant's case that a variant/* line of
// the base's marks, as its committed failure is the base's, is marked,
// and Plan leaves it, naming the base's line. One whose failure differs
// isn't.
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
	if ps := a.Check(); len(ps) > 0 {
		t.Fatal(ps)
	}
	r := Plan(a, Selection{})
	want := []Gap{
		{Input: archive.InputID{}, Test: goTest("parse"), Gaps: "gaps", Line: 1, Sections: []string{"out/parse/go/failure", "out/parse/go/outcome"}},
		{Input: archive.VariantID("doubled"), Test: goTest("parse"), Gaps: "gaps", Line: 2, Sections: []string{"variant/doubled/out/parse/go/failure", "variant/doubled/out/parse/go/outcome"}},
	}
	if fmt.Sprint(r.Gaps) != fmt.Sprint(want) {
		t.Errorf("Plan leaves %+v, want %+v", r.Gaps, want)
	}
	if want := []string{"variant/moved/out/parse/go/failure", "variant/moved/out/parse/go/outcome"}; !slices.Equal(r.Removed, want) {
		t.Errorf("Plan removes %q, want %q", r.Removed, want)
	}
}

// TestRemove: Remove removes the named update-written sections and leaves
// every other byte as it was. It refuses a hand-written name, one the
// archive lacks, and one named twice, naming each, and writes nothing.
func TestRemove(t *testing.T) {
	t.Parallel()
	root := corpusRoot(t, map[string]string{"sheet/tricky.txtar": tricky})
	p := filepath.Join(root, "testdata", "sheet", "tricky.txtar")
	names := []string{"variant/out/out/evaluate/go/outcome", "perturbation/in/go/in/sheet/A1"}
	if err := Remove(root, p, names); err != nil {
		t.Fatal(err)
	}
	data, err := os.ReadFile(p)
	if err != nil {
		t.Fatal(err)
	}
	want := strings.NewReplacer(
		"-- variant/out/out/evaluate/go/outcome --\naccepted\n", "",
		"-- perturbation/in/go/in/sheet/A1 --\n=A1\n", "",
	).Replace(tricky)
	if string(data) != want {
		t.Errorf("Remove left:\n%s\nwant:\n%s", data, want)
	}

	for _, tt := range []struct {
		names []string
		want  string
	}{
		{[]string{"variant/out/in/out/A1"}, "variant/out/in/out/A1 is hand-written, and only update-written sections are removed"},
		{[]string{"in/sheet/via/B1", "flaws"}, "in/sheet/via/B1 is hand-written, and only update-written sections are removed; flaws is hand-written"},
		{[]string{"out/evaluate/go/stdout.txt"}, "the archive has no section out/evaluate/go/stdout.txt"},
		{[]string{"out/evaluate/go/outcome", "out/evaluate/go/outcome"}, "out/evaluate/go/outcome is named twice"},
		{[]string{"out/evaluate/go/outcome", "variant/out/about", "perturbation/in/go/out/gone/go"}, "variant/out/about is hand-written, and only update-written sections are removed; the archive has no section perturbation/in/go/out/gone/go. Nothing was removed"},
	} {
		err := Remove(root, p, tt.names)
		if err == nil || !strings.Contains(err.Error(), tt.want) {
			t.Errorf("Remove(%q) = %v, want it refused with %q", tt.names, err, tt.want)
		}
		if got, _ := os.ReadFile(p); !bytes.Equal(got, data) {
			t.Errorf("a refused Remove(%q) wrote the archive:\n%s", tt.names, got)
		}
	}
}

// TestRefusals: Archive and Remove refuse an archive with problems of
// form, and a path that is no archive of the corpus root, naming why, and
// write nothing. A selection that names no test or perturbation by the
// naming rule is refused too.
func TestRefusals(t *testing.T) {
	t.Parallel()
	const notes = "A1 is twice B1.\n-- in/sheet/A1 --\n=B1*2\n-- out/evaluate/go/outcome --\naccepted\n-- variant/cycle/about --\nA cycle.\n-- variant/cycle/notes --\nA note.\n"
	const twice = "A1 is twice B1.\n-- in/sheet/A1 --\n=B1*2\n-- out/evaluate/go/outcome --\naccepted\n-- out/evaluate/go/outcome --\naccepted\n"
	archives := map[string]string{
		"sheet/notes.txtar":  notes,
		"sheet/twice.txtar":  twice,
		"x.txtar":            notes,
		"sheet/old/y.txtar":  notes,
		"checks/z.txtar":     notes,
		"Sheet/a.txtar":      notes,
		"sheet/Bad.txtar":    notes,
		"sheet/notes.golden": notes,
	}
	root := corpusRoot(t, archives)
	for _, tt := range []struct{ path, want string }{
		{"sheet/notes.txtar", "the archive has problems of form, so no update writes it: variant/cycle/notes: notes is not one of a hand-written variant's sections: about, in, delete, flaws, properties, gaps, differences, via and out. Fix the archive by hand"},
		{"sheet/twice.txtar", "the archive has problems of form, so no update writes it: out/evaluate/go/outcome: the section appears twice."},
		{"x.txtar", "an archive belongs in a corpus's directory, testdata/<corpus>/, and this one is directly in testdata/. Move it into one, or delete it"},
		{"sheet/old/y.txtar", "an archive belongs directly in a corpus's directory, testdata/<corpus>/, and this one is below testdata/sheet/, so it is no input."},
		{"checks/z.txtar", "testdata/checks/ is reserved for corpus checks' findings, so no corpus has the directory."},
		{"Sheet/a.txtar", `the directory's name, "Sheet", breaks the naming rule`},
		{"sheet/Bad.txtar", `the archive's name, "Bad", breaks the naming rule`},
		{"sheet/notes.golden", "an archive's file name ends in .txtar, and notes.golden doesn't."},
	} {
		p := filepath.Join(root, "testdata", filepath.FromSlash(tt.path))
		if _, err := Archive(root, p, Selection{}); err == nil || !strings.Contains(err.Error(), tt.want) {
			t.Errorf("Archive(%s) = %v, want it refused with %q", tt.path, err, tt.want)
		}
		if err := Remove(root, p, []string{"out/evaluate/go/outcome"}); err == nil || !strings.Contains(err.Error(), tt.want) {
			t.Errorf("Remove(%s) = %v, want it refused with %q", tt.path, err, tt.want)
		}
		if got, _ := os.ReadFile(p); string(got) != archives[tt.path] {
			t.Errorf("a refused strip of %s wrote it:\n%s", tt.path, got)
		}
	}
	outside := filepath.Join(t.TempDir(), "testdata", "sheet", "x.txtar")
	if _, err := Archive(root, outside, Selection{}); err == nil || !strings.Contains(err.Error(), "it is not under the corpus root's testdata/") {
		t.Errorf("Archive of a path outside the corpus root = %v", err)
	}
	p := filepath.Join(root, "testdata", "sheet", "notes.txtar")
	for _, tt := range []struct {
		sel  Selection
		want string
	}{
		{Selection{Test: archive.NewTestID("out/evaluate", lang.Go)}, `the test "out/evaluate/go" is no test, which is a test's name and the language`},
		{Selection{Test: archive.NewTestID("variant", lang.Go)}, `the test "variant/go" is no test, which is a test's name and the language`},
		{Selection{Test: archive.NewTestID("evaluate", "Go")}, `the test "evaluate/Go" is no test, which is a test's name and the language`},
		{Selection{Perturbation: archive.PerturbationID("Looped", lang.Go)}, `the input "perturbation/Looped/go" is no perturbation's variant, which is the perturbation's name and the language`},
		{Selection{Perturbation: archive.PerturbationID("looped", "")}, `the input "perturbation/looped/" is no perturbation's variant`},
		{Selection{Perturbation: archive.VariantID("cycle")}, `the input "variant/cycle" is no perturbation's variant`},
	} {
		if _, err := Archive(root, p, tt.sel); err == nil || !strings.Contains(err.Error(), tt.want) {
			t.Errorf("Archive with %+v = %v, want it refused with %q", tt.sel, err, tt.want)
		}
	}
}

// TestGapVia: a via/<test>/<lang>/… section is part of a marked case when
// FileConverters says the test is a file converter, or doesn't know the
// test, and of no case when FileConverters says it is no file converter:
// then the section is removed, and the case's out/<test>/<lang>/… is left.
func TestGapVia(t *testing.T) {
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
	if ps := a.Check(); len(ps) > 0 {
		t.Fatalf("the archive has problems of form: %v", ps)
	}
	importCase := []string{"via/import/go/sheet/A1", "out/import/go/outcome"}
	for _, tt := range []struct {
		name       string
		converters map[archive.TestID]bool
		removed    []string
		resolve    []string // the sections of resolve's marked case
	}{
		{"known", map[archive.TestID]bool{goTest("import"): true, goTest("resolve"): false}, []string{"via/resolve/go/sheet/A1"}, []string{"out/resolve/go/outcome"}},
		{"unknown", nil, nil, []string{"via/resolve/go/sheet/A1", "out/resolve/go/outcome"}},
		{"import alone", map[archive.TestID]bool{goTest("import"): true}, nil, []string{"via/resolve/go/sheet/A1", "out/resolve/go/outcome"}},
	} {
		t.Run(tt.name, func(t *testing.T) {
			for _, sel := range []Selection{{FileConverters: tt.converters}, {Test: goTest("resolve"), FileConverters: tt.converters}} {
				r := Plan(a, sel)
				if !slices.Equal(r.Removed, tt.removed) {
					t.Errorf("Plan(%+v) removes %q, not %q", sel, r.Removed, tt.removed)
				}
				gaps := map[string][]string{}
				for _, g := range r.Gaps {
					gaps[g.Test.Name()] = g.Sections
				}
				if !slices.Equal(gaps["resolve"], tt.resolve) {
					t.Errorf("Plan(%+v) leaves resolve's marked case %q, not %q", sel, gaps["resolve"], tt.resolve)
				}
				if want := importCase; !sel.Test.IsZero() {
					if _, ok := gaps["import"]; ok {
						t.Errorf("Plan(%+v) leaves import's case, which the selection doesn't select", sel)
					}
				} else if !slices.Equal(gaps["import"], want) {
					t.Errorf("Plan(%+v) leaves import's marked case %q, not %q", sel, gaps["import"], want)
				}
			}
		})
	}
}

// TestGapInputs: a case's inputs file is one of its update-written
// sections: a marked case keeps it with its other sections, and lists it
// among them, and a selection that strips marked cases removes it, as one
// of a case no gap marks is removed.
func TestGapInputs(t *testing.T) {
	t.Parallel()
	a := archive.Parse([]byte(`A sheet whose evaluate case a gap marks.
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
	if ps := a.Check(); len(ps) > 0 {
		t.Fatalf("the archive has problems of form: %v", ps)
	}
	evaluate := []string{"out/evaluate/go/inputs", "out/evaluate/go/outcome", "out/evaluate/go/values.txt"}
	list := []string{"out/list/go/files.txt", "out/list/go/inputs", "out/list/go/outcome"}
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
		r := Plan(a, tt.sel)
		if !slices.Equal(r.Removed, tt.removed) {
			t.Errorf("Plan(%+v) removes %q, not %q", tt.sel, r.Removed, tt.removed)
		}
		var gaps []string
		for _, g := range r.Gaps {
			gaps = append(gaps, g.Sections...)
		}
		if !slices.Equal(gaps, tt.gaps) {
			t.Errorf("Plan(%+v) leaves the marked cases' sections %q, not %q", tt.sel, gaps, tt.gaps)
		}
	}
}

// goTest is the test named name that Go's hypercase runs.
func goTest(name string) archive.TestID { return archive.NewTestID(name, lang.Go) }
