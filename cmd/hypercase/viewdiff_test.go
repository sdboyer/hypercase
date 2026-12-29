package main

import (
	"fmt"
	"maps"
	"os"
	"path/filepath"
	"slices"
	"strings"
	"testing"

	"github.com/sdboyer/hypercase/internal/gittest"
	"github.com/sdboyer/hypercase/internal/report"
	"github.com/sdboyer/hypercase/internal/view"
)

// TestViewRanks: with --base, each case the report ranks, in each of
// TestRanks's table entries, is a member of its hypercase whose first kind is the
// case's rank and whose files are the case's, and no member takes a rank
// the report gives no case.
func TestViewRanks(t *testing.T) {
	t.Parallel()
	ranks := view.Kinds[:slices.Index(view.Kinds, view.KindAppeared)+1]
	for _, tt := range rankCases() {
		t.Run(tt.name, func(t *testing.T) {
			t.Parallel()
			g := gittest.New(t)
			c := revisions(t, g, rankModule(tt.a), rankModule(tt.b))
			r, err := report.Build(report.Options{Dir: g.Dir, Env: gittest.Env(), A: c[0], B: c[1]})
			if err != nil {
				t.Fatal(err)
			}
			want := map[string]bool{}
			for _, ch := range r.Changes {
				var files []string
				for _, f := range ch.Files {
					files = append(files, f.Path+" "+f.How)
				}
				want[fmt.Sprint(ch.Input, " ", ch.Test, " ", ch.Rank, " ", files)] = true
			}
			m := model(t, g, "", "--base", c[0], "--rev", c[1])
			got := map[string]bool{}
			for _, h := range m.Changes.Hypercases {
				for _, mc := range h.Members {
					if !slices.Contains(ranks, mc.Kinds[0]) {
						continue
					}
					var files []string
					for _, f := range mc.Files {
						files = append(files, f.Path+" "+f.How)
					}
					got[fmt.Sprint(mc.Input, " ", h.Test, " ", mc.Kinds[0], " ", files)] = true
				}
			}
			if !maps.Equal(got, want) {
				t.Errorf("the members the report ranks\n got %v\nwant %v", slices.Sorted(maps.Keys(got)), slices.Sorted(maps.Keys(want)))
			}
			if len(m.Changes.Unplaced) != 0 {
				t.Errorf("unplaced %+v", m.Changes.Unplaced)
			}
		})
	}
}

// TestViewBaseUnregistered: a base from before the project used
// hypercase, with no registry, is a base with no inputs, whose cases each
// appear; a head with no registry is refused, saying so of the base too
// where the base has one. With no registry at either, the view finds no
// corpus root.
func TestViewBaseUnregistered(t *testing.T) {
	t.Parallel()
	g := gittest.New(t)
	bare := map[string]string{"go.mod": "module example.com/m\n\ngo 1.27\n"}
	c := revisions(t, g, bare, module(map[string]string{"x": "A case.\n-- in/sheet/A1 --\n1\n-- out/calc/go/outcome --\npassed\n"}), bare)
	m := model(t, g, "", "--base", c[0], "--rev", c[1])
	if want := []string{"testdata/sheet/x.txtar"}; !slices.Equal(m.Changes.NewInputs, want) {
		t.Errorf("the inputs only the head has %v, want %v", m.Changes.NewInputs, want)
	}
	if mc := memberAt(m, "testdata/sheet/x.txtar", goTest("calc"), "sheet/x"); mc == nil || !slices.Equal(mc.Kinds, []string{view.KindAppeared}) {
		t.Errorf("x × calc: %+v, want appeared", mc)
	}
	fails(t, g, "", 1, []string{"view", "--base", c[1], "--rev", c[2]}, "hypercase view: no registry in testdata/hypercase/ names the corpus root . at "+c[2]+", though some do at "+c[1]+", and the view shows the corpus at "+c[2]+".\nName a corpus root with --root, relative to the current directory, or run the view inside one\n")
	fails(t, g, "", 1, []string{"view", "--base", c[0], "--rev", c[2]}, "hypercase view: no registry in testdata/hypercase/ names a directory from . upward as its corpus root, at "+c[0]+" or at "+c[2]+".\nName the corpus root with --root, relative to the current directory, or run the view inside one.\n")
}

// memberAt returns a model's change of a variant in a hypercase, or nil.
func memberAt(m *view.Model, archive, test, variant string) *view.MemberChange {
	for _, h := range m.Changes.Hypercases {
		if h.Archive != archive || h.Test != test {
			continue
		}
		for i := range h.Members {
			if h.Members[i].Input == variant {
				return &h.Members[i]
			}
		}
	}
	return nil
}

// TestViewInputsChange: with --base, a change records how its case's
// inputs file changed, which is none of its files: changed beside a case
// that didn't run, whose change it alone can be, or with a file, or
// where it maps a file the case lacks; added and removed with its case;
// and not at all where it is the same.
func TestViewInputsChange(t *testing.T) {
	t.Parallel()
	const head = "A case.\n-- in/sheet/A1 --\n1\n"
	inputs := func(data string) string { return "-- out/calc/go/inputs --\n" + data }
	passed := func(stdout string) string {
		return "-- out/calc/go/outcome --\npassed\n-- out/calc/go/stdout.txt --\n" + stdout + "\n"
	}
	skipped := func(stdout string) string {
		return "-- out/calc/go/outcome --\nskipped no formulas\n-- out/calc/go/stdout.txt --\n" + stdout + "\n"
	}
	for _, tt := range []struct {
		name string
		a, b string
		// want is the member's kinds, files and inputs, or "" for none.
		want string
	}{
		{
			name: "alone, beside a case that didn't run",
			a:    head + inputs("stdout.txt\n  in/sheet/A1\n") + skipped("1"),
			b:    head + inputs("stdout.txt\n  in/sheet/A1:1-1\n") + skipped("1"),
			want: "[ranges changed] [] changed",
		},
		{
			name: "with a file, beside a case that didn't run",
			a:    head + inputs("stdout.txt\n  in/sheet/A1\n") + skipped("1"),
			b:    head + inputs("stdout.txt\n  in/sheet/A1:1-1\n") + skipped("2"),
			want: "[bytes changed] [stdout.txt changed] changed",
		},
		{
			name: "mapping a file the case lacks",
			a:    head + inputs("stdout.txt\n  in/sheet/A1\n") + passed("1"),
			b:    head + inputs("stdout.txt\n  in/sheet/A1\nvalues.txt\n") + passed("1"),
			want: "[ranges changed] [] changed",
		},
		{
			name: "the same, with a file",
			a:    head + inputs("stdout.txt\n") + passed("1"),
			b:    head + inputs("stdout.txt\n") + passed("2"),
			want: "[bytes changed] [stdout.txt changed] ",
		},
		{
			name: "added with its case",
			a:    head,
			b:    head + inputs("stdout.txt\n") + passed("1"),
			want: "[appeared] [stdout.txt added] added",
		},
		{
			name: "removed with its case",
			a:    head + inputs("stdout.txt\n") + passed("1"),
			b:    head,
			want: "[disappeared] [stdout.txt removed] removed",
		},
	} {
		t.Run(tt.name, func(t *testing.T) {
			t.Parallel()
			g := gittest.New(t)
			c := revisions(t, g, rangesModule(map[string]string{"x": tt.a}), rangesModule(map[string]string{"x": tt.b}))
			m := model(t, g, "", "--base", c[0], "--rev", c[1])
			got := ""
			if mc := memberAt(m, "testdata/sheet/x.txtar", goTest("calc"), "sheet/x"); mc != nil {
				var files []string
				for _, f := range mc.Files {
					files = append(files, f.Path+" "+f.How)
				}
				got = fmt.Sprint(mc.Kinds, " [", strings.Join(files, ", "), "] ", mc.Inputs)
			}
			if got != tt.want {
				t.Errorf("x × calc: %q, want %q", got, tt.want)
			}
		})
	}
}

// TestViewUnreached: with --base, the inputs and the tests with no change
// that the change doesn't reach count apart, as unreached, from those it
// does, unchanged. An input added to the toy's sheet corpus reaches every
// test but import, which runs over csv alone, and no csv input is out of
// its tests' reach. A change to csv/prices under import alone reaches
// prices' other tests, and none of the sheet corpus's inputs.
func TestViewUnreached(t *testing.T) {
	t.Parallel()
	g := toy(t)
	g.Commit("the toy")
	inputs := map[string]int{} // the inputs of each corpus, by name
	for _, c := range model(t, g, "step11").Corpora {
		seen := map[string]bool{}
		for _, r := range c.Rows {
			seen[r.Archive] = true
		}
		inputs[c.Name] = len(seen)
	}
	tests := len(model(t, g, "step11").Matrix.Tests)

	write(t, g, map[string]string{"step11/testdata/sheet/fresh.txtar": "A sheet the base doesn't have.\n-- in/sheet/A1 --\n1\n-- out/calc/go/outcome --\npassed\n"})
	ch := model(t, g, "step11", "--base", "HEAD").Changes
	if want := (view.Unchanged{Inputs: inputs["csv"] + inputs["sheet"]}); ch.Unchanged != want {
		t.Errorf("fresh added: unchanged %+v, want %+v", ch.Unchanged, want)
	}
	if want := (view.Unreached{Tests: 1}); ch.Unreached != want {
		t.Errorf("fresh added: unreached %+v, want %+v, import", ch.Unreached, want)
	}
	removeArchive(t, g, "step11/testdata/sheet/fresh.txtar")

	const prices = "step11/testdata/csv/prices.txtar"
	mapping := harnessFile(t, g, prices, "out/import/go/inputs")
	data, err := os.ReadFile(filepath.Join(g.Dir, filepath.FromSlash(mapping)))
	if err != nil {
		t.Fatal(err)
	}
	const a1 = "via/import/sheet/A1\n  in/csv/prices.csv:1-1\n"
	if !strings.Contains(string(data), a1) {
		t.Fatalf("%s maps no A1 of import's to its first line", prices)
	}
	g.Write(map[string]string{mapping: strings.Replace(string(data), a1, "via/import/sheet/A1\n  in/csv/prices.csv\n", 1)})
	ch = model(t, g, "step11", "--base", "HEAD").Changes
	if len(ch.Hypercases) != 1 || ch.Hypercases[0].Archive != prices || ch.Hypercases[0].Test != goTest("import") {
		t.Fatalf("prices' import inputs changed: hypercases %+v, want prices × import alone", ch.Hypercases)
	}
	if want := (view.Unchanged{Inputs: inputs["csv"] - 1, Tests: tests - 1}); ch.Unchanged != want {
		t.Errorf("prices × import changed: unchanged %+v, want %+v", ch.Unchanged, want)
	}
	if want := (view.Unreached{Inputs: inputs["sheet"]}); ch.Unreached != want {
		t.Errorf("prices × import changed: unreached %+v, want %+v, the sheet corpus's inputs", ch.Unreached, want)
	}
}

// TestViewSubjects: each revision a view shows carries its commit's
// subject, which a page names it by, and the working tree has none.
func TestViewSubjects(t *testing.T) {
	t.Parallel()
	g := gittest.New(t)
	c := revisions(t, g, module(map[string]string{"x": "A case.\n-- in/sheet/A1 --\n1\n-- out/calc/go/outcome --\npassed\n"}),
		module(map[string]string{"x": "A case.\n-- in/sheet/A1 --\n2\n-- out/calc/go/outcome --\npassed\n"}))
	m := model(t, g, "", "--base", c[0], "--rev", c[1])
	if got := []view.Rev{m.Changes.Base, m.Rev}; !slices.Equal(got, []view.Rev{{Name: c[0], Commit: c[0], Subject: "revision 0"}, {Name: c[1], Commit: c[1], Subject: "revision 1"}}) {
		t.Errorf("the base and the head %+v, want their subjects", got)
	}
	if w := model(t, g, "", "--base", c[0]); w.Rev != (view.Rev{Name: report.WorkingTree}) || w.Changes.Base.Subject != "revision 0" {
		t.Errorf("the working tree %+v over %+v, want no subject over revision 0's", w.Rev, w.Changes.Base)
	}
}
