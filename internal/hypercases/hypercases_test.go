package hypercases

import (
	"maps"
	"testing"

	"github.com/sdboyer/hypercase/archive"
	"github.com/sdboyer/hypercase/internal/lang"
)

// TestOf: a test's out/ or via/ section gives its hypercase, in the base, a
// hand-written variant and a perturbation's variant; a perturbation's
// variant's in/, delete or declined gives the variant itself, with no test;
// and no other section gives one.
func TestOf(t *testing.T) {
	for _, tt := range []struct {
		section string
		want    Hypercase
		ok      bool
	}{
		{"out/evaluate/go/outcome", Hypercase{Test: goTest("evaluate")}, true},
		{"via/import/go/sheet/A1", Hypercase{Test: goTest("import")}, true},
		{"variant/cycle/out/resolve/go/error.txt", Hypercase{archive.VariantID("cycle"), goTest("resolve")}, true},
		{"perturbation/looped/go/via/import/go/sheet/A1", Hypercase{archive.PerturbationID("looped", lang.Go), goTest("import")}, true},
		{"in/sheet/A1", Hypercase{}, false},
		{"gaps", Hypercase{}, false},
		{"perturbation/looped/go/in/sheet/A1", Hypercase{Input: archive.PerturbationID("looped", lang.Go)}, true},
		{"perturbation/looped/go/delete", Hypercase{Input: archive.PerturbationID("looped", lang.Go)}, true},
		{"perturbation/looped/go/declined", Hypercase{Input: archive.PerturbationID("looped", lang.Go)}, true},
		{"variant/cycle/in/sheet/A1", Hypercase{}, false},
		{"variant/cycle/delete", Hypercase{}, false},
		{"variant/cycle/about", Hypercase{}, false},
	} {
		m, err := archive.ParseMember(tt.section)
		if err != nil {
			t.Fatal(err)
		}
		if got, ok := Of(m); got != tt.want || ok != tt.ok {
			t.Errorf("Of(%q) = %v, %v, want %v, %v", tt.section, got, ok, tt.want, tt.ok)
		}
	}
}

// TestPart: an out/ section is part of its hypercase. A via/ section is, unless
// what is known says its test is no file morphism; a test nothing says
// may be one.
func TestPart(t *testing.T) {
	known := map[archive.TestID]bool{goTest("import"): true, goTest("resolve"): false}
	for _, tt := range []struct {
		section   string
		morphisms map[archive.TestID]bool
		want      bool
	}{
		{"out/resolve/go/outcome", known, true},
		{"via/import/go/sheet/A1", known, true},
		{"via/resolve/go/sheet/A1", known, false},
		{"variant/cycle/via/resolve/go/sheet/A1", known, false},
		{"via/nobody/go/sheet/A1", known, true},
		{"via/resolve/go/sheet/A1", nil, true},
	} {
		m, err := archive.ParseMember(tt.section)
		if err != nil {
			t.Fatal(err)
		}
		if got := Part(m, tt.morphisms); got != tt.want {
			t.Errorf("Part(%q, %v) = %v, want %v", tt.section, tt.morphisms, got, tt.want)
		}
	}
}

// TestMarks: the base's gaps mark the base's hypercases, and by a line that
// names a perturbation, its variant's, or, by one that names no test, the
// variant itself; a hand-written variant's gaps mark its own. Each mark
// names its input, its section and its line.
func TestMarks(t *testing.T) {
	a := archive.Parse([]byte(`A1 is twice B1.
-- in/sheet/A1 --
=B1*2
-- gaps --
evaluate/go Evaluates A1 to 6. Waits on sheets#4.
perturbation/looped/go resolve/go Names the cycle's cells. Waits on sheets#5.
perturbation/renamed/rust * Renames the sheet as Go's renamed does. Waits on sheets#7.
-- variant/cycle/about --
B1 refers back to A1.
-- variant/cycle/gaps --
resolve/go Says which cell to break the cycle at. Waits on sheets#6.
-- variant/cycle/in/sheet/B1 --
=A1
`))
	want := map[Hypercase]Mark{
		{Test: goTest("evaluate")}:                                     {Gaps: "gaps", Line: 1, Text: "Evaluates A1 to 6. Waits on sheets#4."},
		{archive.PerturbationID("looped", lang.Go), goTest("resolve")}: {Input: archive.PerturbationID("looped", lang.Go), Gaps: "gaps", Line: 2, Text: "Names the cycle's cells. Waits on sheets#5."},
		{archive.VariantID("cycle"), goTest("resolve")}:                {Input: archive.VariantID("cycle"), Gaps: "variant/cycle/gaps", Line: 1, Text: "Says which cell to break the cycle at. Waits on sheets#6."},
		{Input: archive.PerturbationID("renamed", "rust")}:             {Input: archive.PerturbationID("renamed", "rust"), Gaps: "gaps", Line: 3, Text: "Renames the sheet as Go's renamed does. Waits on sheets#7."},
	}
	if got := Marks(a); !maps.Equal(got, want) {
		t.Errorf("Marks = %v, want %v", got, want)
	}
}

// TestMarksShared: a variant/* line of the base's marks each hand-written
// variant's hypercase of its test whose committed failure file is the base's,
// byte for byte, and where the variant's own gaps don't mark it. It marks
// no hypercase with no failure file, or with another, or whose outcome says
// panicked, nor a perturbation's variant's, and none where the base
// commits no failure.
func TestMarksShared(t *testing.T) {
	a := archive.Parse([]byte(`A1 is a negative number.
-- in/sheet/A1 --
-3
-- gaps --
parse/go A negative number is valid. Waits on sheets#3.
variant/* parse/go A negative number is valid. Waits on sheets#3.
resolve/go Nothing to resolve. Waits on sheets#9.
variant/* resolve/go Nothing to resolve. Waits on sheets#9.
-- out/parse/go/failure --
can't parse the sheet: A1: unexpected "-"
-- out/parse/go/outcome --
failed
-- out/resolve/go/outcome --
stopped parse
-- variant/doubled/about --
B1 doubles A1.
-- variant/doubled/in/sheet/B1 --
=A1*2
-- variant/doubled/out/parse/go/failure --
can't parse the sheet: A1: unexpected "-"
-- variant/doubled/out/parse/go/outcome --
failed
-- variant/doubled/out/resolve/go/failure --
can't parse the sheet: A1: unexpected "-"
-- variant/moved/about --
The number is in B1.
-- variant/moved/delete --
sheet/A1
-- variant/moved/in/sheet/B1 --
-3
-- variant/moved/out/parse/go/failure --
can't parse the sheet: B1: unexpected "-"
-- variant/moved/out/parse/go/outcome --
failed
-- variant/kept/about --
B1 is a number too.
-- variant/kept/gaps --
parse/go Its own line. Waits on sheets#8.
-- variant/kept/in/sheet/B1 --
4
-- variant/kept/out/parse/go/failure --
can't parse the sheet: A1: unexpected "-"
-- variant/kept/out/parse/go/outcome --
failed
-- variant/burst/about --
B1 doubles A1, and parse fails on A1, then panics.
-- variant/burst/in/sheet/B1 --
=A1*2
-- variant/burst/out/parse/go/failure --
can't parse the sheet: A1: unexpected "-"
-- variant/burst/out/parse/go/outcome --
panicked
-- variant/fixed/about --
A1 is positive.
-- variant/fixed/in/sheet/A1 --
3
-- variant/fixed/out/parse/go/outcome --
passed
-- perturbation/renamed/go/in/sheet/A1 --
-3
-- perturbation/renamed/go/out/parse/go/failure --
can't parse the sheet: A1: unexpected "-"
`))
	if ps := a.CheckWithWritten(); len(ps) > 0 {
		t.Fatal(ps)
	}
	want := map[Hypercase]Mark{
		{Test: goTest("parse")}:                         {Gaps: "gaps", Line: 1, Text: "A negative number is valid. Waits on sheets#3."},
		{Test: goTest("resolve")}:                       {Gaps: "gaps", Line: 3, Text: "Nothing to resolve. Waits on sheets#9."},
		{archive.VariantID("doubled"), goTest("parse")}: {Input: archive.VariantID("doubled"), Gaps: "gaps", Line: 2, Text: "A negative number is valid. Waits on sheets#3."},
		{archive.VariantID("kept"), goTest("parse")}:    {Input: archive.VariantID("kept"), Gaps: "variant/kept/gaps", Line: 1, Text: "Its own line. Waits on sheets#8."},
	}
	if got := Marks(a); !maps.Equal(got, want) {
		t.Errorf("Marks = %v, want %v", got, want)
	}
}

// goTest is the test named name that Go's hypercase runs.
func goTest(name string) archive.TestID { return archive.NewTestID(name, lang.Go) }
