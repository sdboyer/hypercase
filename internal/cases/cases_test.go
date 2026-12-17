package cases

import (
	"maps"
	"testing"

	"github.com/sdboyer/hypercase/archive"
)

// TestOf: a test's out/ or via/ section gives its case, in the base, a
// hand-written variant and a perturbation's variant, and no other section
// gives one.
func TestOf(t *testing.T) {
	for _, tt := range []struct {
		section string
		want    Case
		ok      bool
	}{
		{"out/evaluate/outcome", Case{Test: "evaluate"}, true},
		{"via/import/sheet/A1", Case{Test: "import"}, true},
		{"variant/cycle/out/resolve/error.txt", Case{archive.VariantID("cycle"), "resolve"}, true},
		{"perturbation/looped/via/import/sheet/A1", Case{archive.PerturbationID("looped"), "import"}, true},
		{"in/sheet/A1", Case{}, false},
		{"gaps", Case{}, false},
		{"perturbation/looped/in/sheet/A1", Case{}, false},
		{"variant/cycle/about", Case{}, false},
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

// TestPart: an out/ section is part of its case. A via/ section is, unless
// what is known says its test is no file converter; a test nothing says
// may be one.
func TestPart(t *testing.T) {
	known := map[string]bool{"import": true, "resolve": false}
	for _, tt := range []struct {
		section    string
		converters map[string]bool
		want       bool
	}{
		{"out/resolve/outcome", known, true},
		{"via/import/sheet/A1", known, true},
		{"via/resolve/sheet/A1", known, false},
		{"variant/cycle/via/resolve/sheet/A1", known, false},
		{"via/nobody/sheet/A1", known, true},
		{"via/resolve/sheet/A1", nil, true},
	} {
		m, err := archive.ParseMember(tt.section)
		if err != nil {
			t.Fatal(err)
		}
		if got := Part(m, tt.converters); got != tt.want {
			t.Errorf("Part(%q, %v) = %v, want %v", tt.section, tt.converters, got, tt.want)
		}
	}
}

// TestMarks: the base's gaps mark the base's cases, and by a line that
// names a perturbation, its variant's; a hand-written variant's gaps mark its
// own. Each mark names its input, its section and its line.
func TestMarks(t *testing.T) {
	a := archive.Parse([]byte(`A1 is twice B1.
-- in/sheet/A1 --
=B1*2
-- gaps --
evaluate Evaluates A1 to 6. Waits on sheets#4.
perturbation/looped resolve Names the cycle's cells. Waits on sheets#5.
-- variant/cycle/about --
B1 refers back to A1.
-- variant/cycle/gaps --
resolve Says which cell to break the cycle at. Waits on sheets#6.
-- variant/cycle/in/sheet/B1 --
=A1
`))
	want := map[Case]Mark{
		{Test: "evaluate"}: {Gaps: "gaps", Line: 1, Text: "Evaluates A1 to 6. Waits on sheets#4."},
		{archive.PerturbationID("looped"), "resolve"}: {Input: archive.PerturbationID("looped"), Gaps: "gaps", Line: 2, Text: "Names the cycle's cells. Waits on sheets#5."},
		{archive.VariantID("cycle"), "resolve"}:       {Input: archive.VariantID("cycle"), Gaps: "variant/cycle/gaps", Line: 1, Text: "Says which cell to break the cycle at. Waits on sheets#6."},
	}
	if got := Marks(a); !maps.Equal(got, want) {
		t.Errorf("Marks = %v, want %v", got, want)
	}
}

// TestMarksShared: a variant/* line of the base's marks each hand-written
// variant's case of its test whose committed failure file is the base's,
// byte for byte, and where the variant's own gaps don't mark it. It marks
// no case with no failure file, or with another, or whose outcome says
// panicked, nor a perturbation's variant's, and none where the base
// commits no failure.
func TestMarksShared(t *testing.T) {
	a := archive.Parse([]byte(`A1 is a negative number.
-- in/sheet/A1 --
-3
-- gaps --
parse A negative number is valid. Waits on sheets#3.
variant/* parse A negative number is valid. Waits on sheets#3.
resolve Nothing to resolve. Waits on sheets#9.
variant/* resolve Nothing to resolve. Waits on sheets#9.
-- out/parse/failure --
can't parse the sheet: A1: unexpected "-"
-- out/parse/outcome --
failed
-- out/resolve/outcome --
stopped parse
-- variant/doubled/about --
B1 doubles A1.
-- variant/doubled/in/sheet/B1 --
=A1*2
-- variant/doubled/out/parse/failure --
can't parse the sheet: A1: unexpected "-"
-- variant/doubled/out/parse/outcome --
failed
-- variant/doubled/out/resolve/failure --
can't parse the sheet: A1: unexpected "-"
-- variant/moved/about --
The number is in B1.
-- variant/moved/delete --
sheet/A1
-- variant/moved/in/sheet/B1 --
-3
-- variant/moved/out/parse/failure --
can't parse the sheet: B1: unexpected "-"
-- variant/moved/out/parse/outcome --
failed
-- variant/kept/about --
B1 is a number too.
-- variant/kept/gaps --
parse Its own line. Waits on sheets#8.
-- variant/kept/in/sheet/B1 --
4
-- variant/kept/out/parse/failure --
can't parse the sheet: A1: unexpected "-"
-- variant/kept/out/parse/outcome --
failed
-- variant/burst/about --
B1 doubles A1, and parse fails on A1, then panics.
-- variant/burst/in/sheet/B1 --
=A1*2
-- variant/burst/out/parse/failure --
can't parse the sheet: A1: unexpected "-"
-- variant/burst/out/parse/outcome --
panicked
-- variant/fixed/about --
A1 is positive.
-- variant/fixed/in/sheet/A1 --
3
-- variant/fixed/out/parse/outcome --
passed
-- perturbation/renamed/in/sheet/A1 --
-3
-- perturbation/renamed/out/parse/failure --
can't parse the sheet: A1: unexpected "-"
`))
	if ps := a.Check(); len(ps) > 0 {
		t.Fatal(ps)
	}
	want := map[Case]Mark{
		{Test: "parse"}:                         {Gaps: "gaps", Line: 1, Text: "A negative number is valid. Waits on sheets#3."},
		{Test: "resolve"}:                       {Gaps: "gaps", Line: 3, Text: "Nothing to resolve. Waits on sheets#9."},
		{archive.VariantID("doubled"), "parse"}: {Input: archive.VariantID("doubled"), Gaps: "gaps", Line: 2, Text: "A negative number is valid. Waits on sheets#3."},
		{archive.VariantID("kept"), "parse"}:    {Input: archive.VariantID("kept"), Gaps: "variant/kept/gaps", Line: 1, Text: "Its own line. Waits on sheets#8."},
	}
	if got := Marks(a); !maps.Equal(got, want) {
		t.Errorf("Marks = %v, want %v", got, want)
	}
}
