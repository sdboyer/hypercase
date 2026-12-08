package report

import (
	"testing"
	"testing/fstest"

	"github.com/sdboyer/hypercase/internal/registry"
)

// TestChangeOutcomeFormat: two outcomes whose one-line forms are alike,
// since a detail may contain "; ", are still different outcomes, and the
// change from one to the other is ranked as an outcome's.
func TestChangeOutcomeFormat(t *testing.T) {
	reg := &registry.Registry{
		Types:  []registry.Type{{Dir: "sheet", Description: "A sheet."}},
		Suites: []registry.Suite{{Name: "parse", Description: "Parses the sheet.", Corpora: []string{"sheet"}, Paths: []registry.Path{{Corpus: "sheet"}}, Probe: new(false)}},
	}
	at := func(name, outcome string) *snapshot {
		t.Helper()
		tree := fstest.MapFS{"testdata/sheet/x.txtar": {Data: []byte("A1 is 3.\n-- in/sheet/A1 --\n3\n-- out/parse/inputs --\n-- out/parse/outcome --\n" + outcome)}}
		s, err := load(Rev{Name: name}, tree, ".", []found{{path: "testdata/hypercase.json", reg: reg}})
		if err != nil {
			t.Fatal(err)
		}
		if len(s.problems) > 0 {
			t.Fatalf("at %s: %v", name, s.problems)
		}
		return s
	}
	a, b := at("a", "passed x; codes S1\n"), at("b", "passed x\ncodes S1\n")
	links, bad := newLinker(b.links)
	if bad != nil {
		t.Fatal(bad)
	}
	got := changes(a, b, b.props, links)
	if len(got) != 1 || got[0].Rank != OutcomeChanged {
		t.Errorf("the changes are %+v, where the outcome of x's parse case changed, from \"passed x; codes S1\" to a detail of x and the code S1", got)
	}
}
