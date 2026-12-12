package report

import (
	"reflect"
	"testing"
	"testing/fstest"

	"github.com/sdboyer/hypercase/internal/diff"
	"github.com/sdboyer/hypercase/internal/registry"
)

// TestChangeClosedGap: a changed case that a gaps line marks at A, and
// that no line marks at B, whose outcome there says passed, shows A's
// line as the gap the change closed, with its link, and no gap at B. The
// test compares the whole change, so the line is in Closed and nowhere
// else.
func TestChangeClosedGap(t *testing.T) {
	a := closingAt(t, "a", "A1 is a negative number.\n-- in/sheet/A1 --\n-3\n-- gaps --\nparse A negative number is valid. Waits on sheets#3.\n-- out/parse/error.txt --\nA1: unexpected \"-\"\n-- out/parse/inputs --\nerror.txt\n-- out/parse/outcome --\nfailed\ncodes S101\n")
	b := closingAt(t, "b", "A1 is a negative number.\n-- in/sheet/A1 --\n-3\n-- out/parse/inputs --\n-- out/parse/outcome --\npassed\n")
	marked := caseKey{c: inputKey{corpus: "sheet", archive: "negative"}, test: "parse"}
	if _, ok := a.gaps[marked]; len(a.gaps) != 1 || !ok {
		t.Fatalf("at a, the gaps lines mark %v, not negative's parse case alone", a.gaps)
	}
	links, bad := newLinker(b.links)
	if bad != nil {
		t.Fatal(bad)
	}
	got := changes(a, b, b.flaws, links)
	want := []Change{{
		Rank:   OutcomeChanged,
		Input:  "sheet/negative",
		Test:   "parse",
		Before: "failed; codes S101",
		After:  "passed",
		Files: []FileChange{{
			Path: "error.txt", How: "removed", Diff: []diff.Line{{Kind: '-', Text: `A1: unexpected "-"`}}, Removed: 1,
			Inputs: &Inputs{Maps: [2]*Map{{At: "a"}}},
		}},
		Inputs: "changed",
		Closed: Text{
			{Text: "A negative number is valid. Waits on "},
			{Text: "sheets#3", URL: "https://example.com/sheets/issues/3"},
			{Text: "."},
		},
	}}
	if !reflect.DeepEqual(got, want) {
		t.Errorf("the changes are\n\t%+v\nwant\n\t%+v", got, want)
	}
}

// TestChangeNoClosedGap: a change closes no gap where a line still marks
// the case at B, even where its test passed there; where its outcome at B
// says other than passed, as when the line went and the case still fails,
// or the case is gone; or where A's line marked no known gap: on a case
// that ran nothing, on one whose test passed, a gap already closed, which
// the run failed, or on no case.
func TestChangeNoClosedGap(t *testing.T) {
	const head = "A1 is a negative number.\n-- in/sheet/A1 --\n-3\n"
	const failedA = head + "-- gaps --\nparse Waits on sheets#3.\n-- out/parse/error.txt --\nA1: unexpected \"-\"\n-- out/parse/inputs --\nerror.txt\n-- out/parse/outcome --\nfailed\ncodes S101\n"
	for _, tt := range []struct{ name, a, b string }{
		{"the line reworded, the case passing", failedA, head + "-- gaps --\nparse Still waits on sheets#3.\n-- out/parse/inputs --\n-- out/parse/outcome --\npassed\n"},
		{"the line reworded, the case failing", failedA, head + "-- gaps --\nparse Still waits on sheets#3.\n-- out/parse/error.txt --\nA1: unexpected \"-\"\n-- out/parse/inputs --\nerror.txt\n-- out/parse/outcome --\nfailed\ncodes S102\n"},
		{"the line gone, the case failing", failedA, head + "-- out/parse/error.txt --\nA1: no\n-- out/parse/inputs --\nerror.txt\n-- out/parse/outcome --\nfailed\ncodes S101\n"},
		{"the line gone, the case panicking", failedA, head + "-- out/parse/inputs --\n-- out/parse/outcome --\npanicked\n"},
		{"the case gone", failedA, "A1 is a negative number.\n-- in/sheet/A1 --\n-3\n"},
		{"a line on a case where lifting stopped", head + "-- gaps --\nparse Waits on sheets#3.\n-- out/parse/outcome --\nstopped import\n", head + "-- out/parse/inputs --\n-- out/parse/outcome --\npassed\n"},
		{"a line on a case whose test passed", head + "-- gaps --\nparse Waits on sheets#3.\n-- out/parse/inputs --\n-- out/parse/outcome --\npassed\n", head + "-- out/parse/inputs --\n-- out/parse/outcome --\npassed\ncodes S1\n"},
		{"a line on no case", head + "-- gaps --\nparse Waits on sheets#3.\n", head + "-- out/parse/inputs --\n-- out/parse/outcome --\npassed\n"},
	} {
		t.Run(tt.name, func(t *testing.T) {
			a, b := closingAt(t, "a", tt.a), closingAt(t, "b", tt.b)
			links, bad := newLinker(b.links)
			if bad != nil {
				t.Fatal(bad)
			}
			chs := changes(a, b, b.flaws, links)
			if len(chs) != 1 {
				t.Fatalf("%d changes, want 1: %+v", len(chs), chs)
			}
			if chs[0].Closed != nil {
				t.Errorf("the change closes the gap %v, want none", chs[0].Closed)
			}
		})
	}
}

// closingAt loads a revision of a corpus of one archive, negative, with a
// test, parse, over it, and fails the test on a problem.
func closingAt(t *testing.T, name, negative string) *snapshot {
	t.Helper()
	reg := &registry.Registry{
		IssueLinks: []registry.IssueLink{{Pattern: `sheets#(\d+)`, URL: "https://example.com/sheets/issues/$1"}},
		Types:      []registry.Type{{Dir: "sheet", Description: "A sheet."}},
		Suites:     []registry.Suite{{Name: "parse", Description: "Parses the sheet.", Corpora: []string{"sheet"}, Paths: []registry.Path{{Corpus: "sheet"}}, Probe: new(false)}},
	}
	tree := fstest.MapFS{"testdata/sheet/negative.txtar": {Data: []byte(negative)}}
	s, err := load(command, true, Rev{Name: name}, tree, ".", []found{{path: "testdata/hypercase.json", reg: reg}})
	if err != nil {
		t.Fatal(err)
	}
	if len(s.problems) > 0 {
		t.Fatalf("at %s: %v", name, s.problems)
	}
	return s
}

// TestChangeGapClosed: a changed case whose test passes at B under a gaps
// line has the line as its gap, marked closed, as the shared judgement
// says; one that ran nothing at B has it marked misplaced; and one whose
// test fails under the line has it as a known gap, marked neither. So does
// one skipped under parse, which has no probe, though the run fails it, so
// it is no known gap: a gap of this package's, #136, which this row
// records.
func TestChangeGapClosed(t *testing.T) {
	const head = "A1 is a negative number.\n-- in/sheet/A1 --\n-3\n"
	a := closingAt(t, "a", head+"-- gaps --\nparse Waits on sheets#3.\n-- out/parse/error.txt --\nA1: unexpected \"-\"\n-- out/parse/inputs --\nerror.txt\n-- out/parse/outcome --\nfailed\ncodes S101\n")
	for _, tt := range []struct {
		name, b           string
		closed, misplaced bool
	}{
		{"passing", head + "-- gaps --\nparse Waits on sheets#3.\n-- out/parse/inputs --\n-- out/parse/outcome --\npassed\n", true, false},
		{"stopped", head + "-- gaps --\nparse Waits on sheets#3.\n-- out/parse/outcome --\nstopped import\n", false, true},
		{"skipped, no probe", head + "-- gaps --\nparse Waits on sheets#3.\n-- out/parse/inputs --\n-- out/parse/outcome --\nskipped no formulas\n", false, false},
		{"failing", head + "-- gaps --\nparse Waits on sheets#3.\n-- out/parse/error.txt --\nA1: no\n-- out/parse/inputs --\nerror.txt\n-- out/parse/outcome --\nfailed\ncodes S101\n", false, false},
	} {
		t.Run(tt.name, func(t *testing.T) {
			b := closingAt(t, "b", tt.b)
			links, bad := newLinker(b.links)
			if bad != nil {
				t.Fatal(bad)
			}
			chs := changes(a, b, b.flaws, links)
			if len(chs) != 1 || chs[0].Gap == nil || chs[0].GapClosed != tt.closed || chs[0].GapMisplaced != tt.misplaced {
				t.Errorf("the changes are %+v, want one with a gap, closed %v, misplaced %v", chs, tt.closed, tt.misplaced)
			}
		})
	}
}
