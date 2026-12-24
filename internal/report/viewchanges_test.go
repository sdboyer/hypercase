package report

import (
	"reflect"
	"slices"
	"strings"
	"testing"
	"testing/fstest"

	"github.com/sdboyer/hypercase/archive"
	"github.com/sdboyer/hypercase/internal/diff"
	"github.com/sdboyer/hypercase/internal/lang"
	"github.com/sdboyer/hypercase/internal/registry"
	"github.com/sdboyer/hypercase/internal/view"
)

// TestViewKinds: the view's kinds begin with every rank the report
// names, by the names the report gives them, in its order, so a member
// whose case the report ranks sorts as the report ranks the case, and no
// rank sorts as a kind the view doesn't know; and the view's names of
// how a file and a line changed are the report's.
func TestViewKinds(t *testing.T) {
	for r := range Rank(len(rankNames)) {
		if view.Kinds[r] != r.String() {
			t.Errorf("the view's kind %d is %q, and the report's rank %d %q", r, view.Kinds[r], r, r.String())
		}
	}
	if view.FileRangesOnly != RangesOnly {
		t.Errorf("the view's file ranges only %q, and the report's %q", view.FileRangesOnly, RangesOnly)
	}
	for _, tc := range []struct {
		l    diff.Line
		kind string
	}{{diff.Line{Kind: '+'}, view.LineAdd}, {diff.Line{Kind: '-'}, view.LineDel}, {diff.Line{Kind: ' '}, view.LineCtx}, {diff.Line{Kind: diff.Skip}, view.LineSkip}, {diff.Line{Kind: diff.Unaligned}, view.LineUnaligned}} {
		if got, _ := diffLine(tc.l); got != tc.kind {
			t.Errorf("a diff line of kind %q: the report's class %q, and the view's kind %q", tc.l.Kind, got, tc.kind)
		}
	}
}

// TestViewChanges: a view's changes have the report's change of each
// case, in the member of its hypercase, its file with the section that
// contains it, its diff and its input lines; a known gap the change closes,
// which the report shows none of (#51), as the member's; the base's
// problems; and the findings changes.
func TestViewChanges(t *testing.T) {
	reg := &registry.Registry{
		Format:     registry.Format,
		Lang:       lang.Go,
		IssueLinks: []registry.IssueLink{{Pattern: `sheets#(\d+)`, URL: "https://example.com/sheets/issues/$1"}},
		Types:      []registry.Type{{Dir: "sheet", Description: "A sheet.", Type: registry.TypeName{Name: "Sheet", Path: "a.Sheet"}}},
		Suites:     []registry.Suite{{Name: "parse", Description: "Parses the sheet.", Consumes: registry.TypeName{Name: "Sheet", Path: "a.Sheet"}, Corpora: []string{"sheet"}, Paths: []registry.Path{{Corpus: "sheet"}}, Probe: new(false)}},
		Checks:     []registry.Check{{Name: "names", Description: "Checks the names."}},
	}
	regs := declare(t, map[string]*registry.Registry{".": reg})
	at := func(name, negative, findings string) *snapshot {
		t.Helper()
		tree := fstest.MapFS{
			"testdata/sheet/negative.txtar": {Data: []byte(negative)},
			"testdata/checks/names.txt":     {Data: []byte(findings)},
		}
		if name == "a" {
			tree["testdata/sheet/stray.txtar"] = &fstest.MapFile{Data: []byte("A stray.\n-- in/sheet/A1 --\n1\n-- out/parse/go/stdout.txt --\n1\n")}
		}
		s, err := load(viewCommand, true, Rev{Name: name}, tree, atModuleRoot, regs)
		if err != nil {
			t.Fatal(err)
		}
		return s
	}
	a := at("a", "A1 is a negative number.\n-- in/sheet/A1 --\n-3\n-- gaps --\nparse/go A negative number is valid. Waits on sheets#3.\n-- out/parse/go/error.txt --\nA1: unexpected \"-\"\n-- out/parse/go/failure --\nparse refused a negative number\n-- out/parse/go/inputs --\nerror.txt\n  in/sheet/A1\n-- out/parse/go/outcome --\nfailed\ncodes S101\n", "sheet/negative is negative\n")
	b := at("b", "A1 is a negative number.\n-- in/sheet/A1 --\n-3\n-- out/parse/go/inputs --\n-- out/parse/go/outcome --\npassed\n", "")
	links := b.linker()
	ch := viewChanges(a, b, newModel(a, links), newModel(b, links), links)
	// stray, which only the base has, is a hypercase too, after negative's.
	if len(ch.Hypercases) != 2 || ch.Hypercases[0].Archive != "testdata/sheet/negative.txtar" || len(ch.Hypercases[0].Members) != 1 {
		t.Fatalf("hypercases %+v, want negative × parse's, then stray's", ch.Hypercases)
	}
	m := ch.Hypercases[0].Members[0]
	if want := []string{view.KindOutcome, view.KindGap}; m.Input != "sheet/negative" || !reflect.DeepEqual(m.Kinds, want) || m.Mark != view.MarkGap ||
		plainText(m.FromGap) != "A negative number is valid. Waits on sheets#3." || len(m.FromGap) != 3 || m.FromGap[1].URL != "https://example.com/sheets/issues/3" {
		t.Errorf("negative under parse: %+v, want outcome changed, its known gap closed, with its link, marked gap", m)
	}
	want := []view.FileChange{{
		Path: "error.txt", Section: "out/parse/go/error.txt", How: "removed",
		Diff: []view.Line{{Kind: view.LineDel, Text: `- A1: unexpected "-"`}}, Removed: 1, Ranges: []view.Line{},
		Inputs: &view.Inputs{
			Maps:     [2]*view.InputsMap{{At: "a", Ranges: true}},
			Excerpts: []view.Excerpt{{Section: "in/sheet/A1", At: []string{"a"}, Lines: []view.Line{{Kind: view.LineCtx, Text: "   1  -3"}}, Diff: []view.Line{}}},
		},
	}, {
		Path: "failure", Section: "out/parse/go/failure", How: "removed",
		Diff: []view.Line{{Kind: view.LineDel, Text: "- parse refused a negative number"}}, Removed: 1, Ranges: []view.Line{},
	}}
	if !reflect.DeepEqual(m.Files, want) {
		t.Errorf("negative under parse's files\n got %+v\nwant %+v", m.Files, want)
	}
	if len(ch.Problems) != 1 || ch.Problems[0].Where != "testdata/sheet/stray.txtar, out/parse/go/" {
		t.Errorf("the base's problems %+v, want stray's case with no outcome file", ch.Problems)
	}
	if want := []view.FindingsChange{{Package: ".", Check: "names", Description: view.Text{{Text: "Checks the names."}}, Disappeared: []string{"sheet/negative is negative"}, Appeared: []string{}}}; !reflect.DeepEqual(ch.Findings, want) {
		t.Errorf("findings\n got %+v\nwant %+v", ch.Findings, want)
	}
}

// TestViewFile: a changed file's section is under its input's prefix, in
// its test's out/ directory, or, for a file of a file converter's product,
// in its via/ directory, an output under a directory named via/ included.
func TestViewFile(t *testing.T) {
	for _, tc := range []struct {
		path          string
		product       bool
		in            archive.InputID
		test, section string
	}{
		{"error.txt", false, archive.InputID{}, "parse", "out/parse/go/error.txt"},
		{"tables/a.csv", false, archive.VariantID("two"), "calc", "variant/two/out/calc/go/tables/a.csv"},
		{"via/import/go/sheet/A1", true, archive.PerturbationID("t", lang.Go), "import", "perturbation/t/go/via/import/go/sheet/A1"},
		{"via.txt", false, archive.InputID{}, "calc", "out/calc/go/via.txt"},
		{"via/notes.txt", false, archive.InputID{}, "calc", "out/calc/go/via/notes.txt"},
		{"via/calc/x", false, archive.InputID{}, "calc", "out/calc/go/via/calc/x"},
	} {
		if got := viewFile(FileChange{Path: tc.path, Product: tc.product}, tc.in, archive.NewTestID(tc.test, lang.Go)).Section; got != tc.section {
			t.Errorf("%s of %q under %s: section %s, want %s", tc.path, tc.in, tc.test, got, tc.section)
		}
	}
}

func plainText(t view.Text) string {
	var s string
	for _, seg := range t {
		s += seg.Text
	}
	return s
}

// TestViewCompares: the view's problems say what it compares where it
// compares the revision with a base, as the report's do: no change in a
// check's findings it can't read, rather than none of them, and no change
// in a product it leaves out.
func TestViewCompares(t *testing.T) {
	reg := &registry.Registry{
		Format: registry.Format,
		Lang:   lang.Go,
		Types:  []registry.Type{{Dir: "sheet", Description: "A sheet.", Type: registry.TypeName{Name: "Sheet", Path: "a.Sheet"}}},
		Suites: []registry.Suite{{Name: "parse", Description: "Parses the sheet.", Consumes: registry.TypeName{Name: "Sheet", Path: "a.Sheet"}, Corpora: []string{"sheet"}, Paths: []registry.Path{{Corpus: "sheet"}}, Probe: new(false)}},
		Checks: []registry.Check{{Name: "names", Description: "Checks the names."}},
	}
	tree := fstest.MapFS{"testdata/sheet/x.txtar": {Data: []byte("A sheet.\n-- in/sheet/A1 --\n1\n-- via/parse/go/sheet/A1 --\n1\n")}}
	for _, tc := range []struct {
		compares bool
		want     []string
	}{
		{false, []string{"So the view shows none of its findings here.", "so the view leaves it out."}},
		{true, []string{"So the view shows no change in its findings here.", "so the view leaves it out, and doesn't compare its case's product."}},
	} {
		s, err := load(viewCommand, tc.compares, Rev{Name: "a"}, tree, atModuleRoot, declare(t, map[string]*registry.Registry{".": reg}))
		if err != nil {
			t.Fatal(err)
		}
		var msgs []string
		for _, p := range s.problems {
			msgs = append(msgs, p.Msg)
		}
		for _, w := range tc.want {
			if !slices.ContainsFunc(msgs, func(m string) bool { return strings.HasSuffix(m, w) }) {
				t.Errorf("comparing %v: no problem ends %q in %q", tc.compares, w, msgs)
			}
		}
	}
}
