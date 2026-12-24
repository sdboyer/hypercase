package report

import (
	"fmt"
	"reflect"
	"slices"
	"testing"
	"testing/fstest"

	"github.com/sdboyer/hypercase/archive"
	"github.com/sdboyer/hypercase/internal/diff"
	"github.com/sdboyer/hypercase/internal/lang"
	"github.com/sdboyer/hypercase/internal/registry"
	introot "github.com/sdboyer/hypercase/internal/root"
)

// TestChangeClosedGap: a changed case that a gap marks at A, and
// that no gap marks at B, whose outcome there says passed, shows A's
// gap as the gap the change closed, with its link, and no gap at B. The
// test compares the whole change, so the gap is in Closed and nowhere
// else.
func TestChangeClosedGap(t *testing.T) {
	a := closingAt(t, "a", "A1 is a negative number.\n-- in/sheet/A1 --\n-3\n-- gaps --\nparse/go A negative number is valid. Waits on sheets#3.\n-- out/parse/go/error.txt --\nA1: unexpected \"-\"\n-- out/parse/go/inputs --\nerror.txt\n-- out/parse/go/outcome --\nfailed\ncodes S101\n")
	b := closingAt(t, "b", "A1 is a negative number.\n-- in/sheet/A1 --\n-3\n-- out/parse/go/inputs --\n-- out/parse/go/outcome --\npassed\n")
	marked := caseKey{c: inputKey{corpus: "sheet", archive: "negative"}, test: archive.NewTestID("parse", lang.Go)}
	if _, ok := a.gaps[marked]; len(a.gaps) != 1 || !ok {
		t.Fatalf("at a, the gaps mark %v, not negative's parse case alone", a.gaps)
	}
	links, bad := newLinker(b.links)
	if bad != nil {
		t.Fatal(bad)
	}
	got := changes(a, b, b.flaws, links)
	want := []Change{{
		Rank:   OutcomeChanged,
		Input:  "sheet/negative",
		Test:   "parse/go",
		testID: archive.NewTestID("parse", lang.Go),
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
	const failedA = head + "-- gaps --\nparse/go Waits on sheets#3.\n-- out/parse/go/error.txt --\nA1: unexpected \"-\"\n-- out/parse/go/inputs --\nerror.txt\n-- out/parse/go/outcome --\nfailed\ncodes S101\n"
	for _, tt := range []struct{ name, a, b string }{
		{"the line reworded, the case passing", failedA, head + "-- gaps --\nparse/go Still waits on sheets#3.\n-- out/parse/go/inputs --\n-- out/parse/go/outcome --\npassed\n"},
		{"the line reworded, the case failing", failedA, head + "-- gaps --\nparse/go Still waits on sheets#3.\n-- out/parse/go/error.txt --\nA1: unexpected \"-\"\n-- out/parse/go/inputs --\nerror.txt\n-- out/parse/go/outcome --\nfailed\ncodes S102\n"},
		{"the line gone, the case failing", failedA, head + "-- out/parse/go/error.txt --\nA1: no\n-- out/parse/go/inputs --\nerror.txt\n-- out/parse/go/outcome --\nfailed\ncodes S101\n"},
		{"the line gone, the case panicking", failedA, head + "-- out/parse/go/inputs --\n-- out/parse/go/outcome --\npanicked\n"},
		{"the case gone", failedA, "A1 is a negative number.\n-- in/sheet/A1 --\n-3\n"},
		{"a line on a case where converting stopped", head + "-- gaps --\nparse/go Waits on sheets#3.\n-- out/parse/go/outcome --\nstopped import\n", head + "-- out/parse/go/inputs --\n-- out/parse/go/outcome --\npassed\n"},
		{"a line on a case whose test passed", head + "-- gaps --\nparse/go Waits on sheets#3.\n-- out/parse/go/inputs --\n-- out/parse/go/outcome --\npassed\n", head + "-- out/parse/go/inputs --\n-- out/parse/go/outcome --\npassed\ncodes S1\n"},
		{"a line on no case", head + "-- gaps --\nparse/go Waits on sheets#3.\n", head + "-- out/parse/go/inputs --\n-- out/parse/go/outcome --\npassed\n"},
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
		Lang:       lang.Go,
		IssueLinks: []registry.IssueLink{{Pattern: `sheets#(\d+)`, URL: "https://example.com/sheets/issues/$1"}},
		Types:      []registry.Type{{Dir: "sheet", Description: "A sheet.", Type: registry.TypeName{Name: "Sheet", Path: "example.com/m.Sheet"}}},
		Suites:     []registry.Suite{{Name: "parse", Description: "Parses the sheet.", Consumes: registry.TypeName{Name: "Sheet", Path: "example.com/m.Sheet"}, Corpora: []string{"sheet"}, Paths: []registry.Path{{Corpus: "sheet"}}, Probe: new(false)}},
	}
	tree := fstest.MapFS{"testdata/sheet/negative.txtar": {Data: []byte(negative)}}
	s, err := load(command, true, Rev{Name: name}, tree, atModuleRoot, declare(t, map[string]*registry.Registry{".": reg}))
	if err != nil {
		t.Fatal(err)
	}
	if len(s.problems) > 0 {
		t.Fatalf("at %s: %v", name, s.problems)
	}
	return s
}

// TestDescribeOutputsOfOnePattern: a test's output declarations come by
// pattern, and those of one pattern as their registry lists them, since
// the registry's parser takes a test that declares one pattern more than
// once. Here B's registry lists its declarations by pattern, as an update
// writes them, and A's of a pattern B lacks come after them, so the
// declarations reach the sort out of order, and each pattern's keep their
// registry's order.
func TestDescribeOutputsOfOnePattern(t *testing.T) {
	at := func(name string, patterns ...string) (*snapshot, []string) {
		t.Helper()
		var outputs []registry.Output
		var described []string
		for _, p := range patterns {
			for i := range 5 {
				d := fmt.Sprintf("Declaration %d of %s at %s.", i+1, p, name)
				outputs = append(outputs, registry.Output{Pattern: p, Description: d, Inputs: registry.InputsAll})
				described = append(described, p+": "+d)
			}
		}
		reg, err := registry.Parse(atRoot(registry.Registry{
			Lang:       lang.Go,
			CorpusRoot: introot.ModuleRoot(),
			Types:      []registry.Type{{Dir: "sheet", Description: "A sheet.", Type: registry.TypeName{Name: "Sheet", Path: "example.com/m.Sheet"}}},
			Suites:     []registry.Suite{{Name: "parse", Description: "Parses the sheet.", Consumes: registry.TypeName{Name: "Sheet", Path: "example.com/m.Sheet"}, Corpora: []string{"sheet"}, Paths: []registry.Path{{Corpus: "sheet"}}, Outputs: outputs, Probe: new(false)}},
		}).Marshal())
		if err != nil {
			t.Fatal(err)
		}
		s, err := load(command, true, Rev{Name: name}, fstest.MapFS{}, atModuleRoot, declare(t, map[string]*registry.Registry{".": reg}))
		if err != nil {
			t.Fatal(err)
		}
		return s, described
	}
	a, onlyA := at("a", "y.txt")
	b, atB := at("b", "x.txt", "z.txt")
	links, bad := newLinker(nil)
	if bad != nil {
		t.Fatal(bad)
	}
	corpora, _ := describe(a, b, links)
	var got []string
	for _, o := range corpora[0].Tests[0].Outputs {
		got = append(got, o.Name+": "+plain(o.Description))
	}
	want := slices.Concat(atB[:5], onlyA, atB[5:])
	if !slices.Equal(got, want) {
		t.Errorf("the output declarations are\n\t%q\nwant\n\t%q", got, want)
	}
}

// TestChangeGapClosed: a changed case whose test passes at B under a gap
// has the gap marked closed, as the shared judgement
// says; one that ran nothing at B has it marked misplaced; and one whose
// test fails under the gap has it as a known gap, marked neither. So does
// one skipped under parse, which has no probe, though the run fails it, so
// it is no known gap: a gap of this package's, #136, which this row
// records.
func TestChangeGapClosed(t *testing.T) {
	const head = "A1 is a negative number.\n-- in/sheet/A1 --\n-3\n"
	a := closingAt(t, "a", head+"-- gaps --\nparse/go Waits on sheets#3.\n-- out/parse/go/error.txt --\nA1: unexpected \"-\"\n-- out/parse/go/inputs --\nerror.txt\n-- out/parse/go/outcome --\nfailed\ncodes S101\n")
	for _, tt := range []struct {
		name, b           string
		closed, misplaced bool
	}{
		{"passing", head + "-- gaps --\nparse/go Waits on sheets#3.\n-- out/parse/go/inputs --\n-- out/parse/go/outcome --\npassed\n", true, false},
		{"stopped", head + "-- gaps --\nparse/go Waits on sheets#3.\n-- out/parse/go/outcome --\nstopped import\n", false, true},
		{"skipped, no probe", head + "-- gaps --\nparse/go Waits on sheets#3.\n-- out/parse/go/inputs --\n-- out/parse/go/outcome --\nskipped no formulas\n", false, false},
		{"failing", head + "-- gaps --\nparse/go Waits on sheets#3.\n-- out/parse/go/error.txt --\nA1: no\n-- out/parse/go/inputs --\nerror.txt\n-- out/parse/go/outcome --\nfailed\ncodes S101\n", false, false},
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
