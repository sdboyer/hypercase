package main

import (
	"fmt"
	"maps"
	"slices"
	"strings"
	"testing"

	"github.com/sdboyer/hypercase/internal/gittest"
	"github.com/sdboyer/hypercase/internal/registry"
	"github.com/sdboyer/hypercase/internal/report"
	"github.com/sdboyer/hypercase/internal/view"
)

// TestViewRanks: with -base, each cell the report ranks, in each of
// TestRanks's cases, is a member of its hypercase whose first kind is the
// cell's rank and whose files are the cell's, and no member takes a rank
// the report gives no cell.
func TestViewRanks(t *testing.T) {
	t.Parallel()
	ranks := view.Kinds[:slices.Index(view.Kinds, view.KindRanges)+1]
	for _, tt := range rankCases() {
		t.Run(tt.name, func(t *testing.T) {
			t.Parallel()
			g := gittest.New(t)
			c := revisions(t, g, module(tt.a), module(tt.b))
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
				want[fmt.Sprint(ch.Case, " ", ch.Column, " ", ch.Rank, " ", files)] = true
			}
			m := model(t, g, "", "-base", c[0], "-rev", c[1])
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
					got[fmt.Sprint(mc.Case, " ", h.Test, " ", mc.Kinds[0], " ", files)] = true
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
// hypercase, with no registry, is a base with no inputs, whose cells each
// appear, and lacks no ranges; a head with no registry is refused, saying
// so of the base too where the base has one.
func TestViewBaseUnregistered(t *testing.T) {
	t.Parallel()
	g := gittest.New(t)
	bare := map[string]string{"go.mod": "module example.com/m\n\ngo 1.27\n"}
	c := revisions(t, g, bare, module(map[string]string{"x": "A case.\n-- in/sheet/A1 --\n1\n-- out/calc/outcome --\naccepted\n"}), bare)
	m := model(t, g, "", "-base", c[0], "-rev", c[1])
	if want := []string{"testdata/sheet/x.txtar"}; !slices.Equal(m.Changes.NewInputs, want) || m.Changes.Unranged != nil {
		t.Errorf("the inputs only the head has %v, unranged %+v, want %v, and none", m.Changes.NewInputs, m.Changes.Unranged, want)
	}
	if mc := memberAt(m, "testdata/sheet/x.txtar", "calc", "sheet/x"); mc == nil || !slices.Equal(mc.Kinds, []string{view.KindAppeared}) {
		t.Errorf("x × calc: %+v, want appeared", mc)
	}
	fails(t, g, "", 1, []string{"view", "-base", c[1], "-rev", c[2]}, "hypercase view: no registry records the corpus root . at "+c[2]+", though some do at "+c[1]+", and the view shows the corpus at "+c[2]+".\n")
	fails(t, g, "", 1, []string{"view", "-base", c[0], "-rev", c[2]}, "hypercase view: no registry records the corpus root . at "+c[2]+".\n")
}

// memberAt returns a model's change of a variant in a hypercase, or nil.
func memberAt(m *view.Model, archive, test, variant string) *view.MemberChange {
	for _, h := range m.Changes.Hypercases {
		if h.Archive != archive || h.Test != test {
			continue
		}
		for i := range h.Members {
			if h.Members[i].Case == variant {
				return &h.Members[i]
			}
		}
	}
	return nil
}

// TestViewInputsChange: with -base, a change records how its cell's
// inputs file changed, which is none of its files: changed beside a cell
// that didn't run, whose change it alone can be, or with a file, or
// where it maps a file the cell lacks; added and removed with its cell;
// and not at all where it is the same, or where a revision's registry
// format predates inputs files.
func TestViewInputsChange(t *testing.T) {
	t.Parallel()
	const head = "A case.\n-- in/sheet/A1 --\n1\n"
	inputs := func(data string) string { return "-- out/calc/inputs --\n" + data }
	accepted := func(stdout string) string {
		return "-- out/calc/outcome --\naccepted\n-- out/calc/stdout.txt --\n" + stdout + "\n"
	}
	skipped := func(stdout string) string {
		return "-- out/calc/outcome --\nskipped no formulas\n-- out/calc/stdout.txt --\n" + stdout + "\n"
	}
	for _, tt := range []struct {
		name    string
		formats [2]int
		a, b    string
		// want is the member's kinds, files and inputs, or "" for none.
		want string
	}{
		{
			name: "alone, beside a cell that didn't run",
			a:    head + inputs("stdout.txt\n  in/sheet/A1\n") + skipped("1"),
			b:    head + inputs("stdout.txt\n  in/sheet/A1:1-1\n") + skipped("1"),
			want: "[ranges changed] [] changed",
		},
		{
			name: "with a file, beside a cell that didn't run",
			a:    head + inputs("stdout.txt\n  in/sheet/A1\n") + skipped("1"),
			b:    head + inputs("stdout.txt\n  in/sheet/A1:1-1\n") + skipped("2"),
			want: "[bytes changed] [stdout.txt changed] changed",
		},
		{
			name: "mapping a file the cell lacks",
			a:    head + inputs("stdout.txt\n  in/sheet/A1\n") + accepted("1"),
			b:    head + inputs("stdout.txt\n  in/sheet/A1\nvalues.txt\n") + accepted("1"),
			want: "[ranges changed] [] changed",
		},
		{
			name: "the same, with a file",
			a:    head + inputs("stdout.txt\n") + accepted("1"),
			b:    head + inputs("stdout.txt\n") + accepted("2"),
			want: "[bytes changed] [stdout.txt changed] ",
		},
		{
			name: "added with its cell",
			a:    head,
			b:    head + inputs("stdout.txt\n") + accepted("1"),
			want: "[appeared] [stdout.txt added] added",
		},
		{
			name: "removed with its cell",
			a:    head + inputs("stdout.txt\n") + accepted("1"),
			b:    head,
			want: "[disappeared] [stdout.txt removed] removed",
		},
		{
			name:    "across the format that added inputs files",
			formats: [2]int{7, registry.Format},
			a:       head + accepted("1"),
			b:       head + inputs("stdout.txt\n") + accepted("2"),
			want:    "[bytes changed] [stdout.txt changed] ",
		},
	} {
		t.Run(tt.name, func(t *testing.T) {
			t.Parallel()
			formats := tt.formats
			if formats == [2]int{} {
				formats = [2]int{registry.Format, registry.Format}
			}
			g := gittest.New(t)
			c := revisions(t, g, rangesModule(formats[0], map[string]string{"x": tt.a}), rangesModule(formats[1], map[string]string{"x": tt.b}))
			m := model(t, g, "", "-base", c[0], "-rev", c[1])
			got := ""
			if mc := memberAt(m, "testdata/sheet/x.txtar", "calc", "sheet/x"); mc != nil {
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
