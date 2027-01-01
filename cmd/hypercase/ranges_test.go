package main

import (
	"fmt"
	"slices"
	"strings"
	"testing"

	"github.com/sdboyer/hypercase/archive"
	"github.com/sdboyer/hypercase/internal/gittest"
	"github.com/sdboyer/hypercase/internal/lang"
)

// rangesModule returns a module as module does, with the archives as they
// are given: a hypercase holds the inputs file it is given, or none.
func rangesModule(archives map[string]string) map[string]string {
	files := map[string]string{"go.mod": "module example.com/m\n\ngo 1.27\n", "m_test.go": "package m\n", regPath("."): regIn(".", moduleRegistry())}
	for name, data := range archives {
		files["testdata/sheet/"+name+".txtar"] = data
	}
	return files
}

// TestRangesRank: a hypercase whose files are the same and whose inputs file
// differs, byte for byte, ranks ranges changed, after bytes changed. Under
// a file both revisions map, the lines of its map that only one holds are
// listed, A's marked - and B's +, whether its bytes changed or not, and in
// a hypercase of any rank; an added or removed file lists none. The inputs file
// is never listed as a file.
//
// What the report can't read is a problem at its revision: an inputs file
// that doesn't parse, whose hypercase ranks on its bytes and lists no ranges; a
// hypercase that ran with none; one beside a hypercase that didn't run, whose maps
// it shows none of; a file it maps that the hypercase lacks; and a file of the
// hypercase it doesn't map, but its failure file, which no inputs file maps. A
// product the report leaves out is a problem, and its maps are neither
// files the hypercase lacks nor compared: a change to them alone ranks no hypercase.
func TestRangesRank(t *testing.T) {
	t.Parallel()
	const head = "An input.\n-- in/sheet/A1 --\n1\n"
	inputs := func(data string) string { return "-- out/calc/go/inputs --\n" + data }
	passed := func(stdout string) string {
		return "-- out/calc/go/outcome --\npassed\n-- out/calc/go/stdout.txt --\n" + stdout + "\n"
	}
	// A known gap's files, whose failure file no inputs file maps.
	const failed = "-- out/calc/go/failure --\nthe sum is wrong\n-- out/calc/go/outcome --\nfailed\n-- out/calc/go/stdout.txt --\n1\n"
	const x = "testdata/sheet/x.txtar, out/calc/"
	noInputs := func(state string) string {
		return x + ": the hypercase is " + state + ", and has no inputs file, which every hypercase that ran has. So the report shows no ranges for its files."
	}
	// A product of calc, which no registry declares a file morphism, in
	// the harness directory, where no update writes it.
	const product = "-- via/calc/go/sheet/A1 --\n4\n"
	const leftOut = "testdata/hypercase/go/_top/sheet/x.hypercase/via/calc/sheet/A1: no update writes the member, by what the registries say, so the report leaves it out, and doesn't compare its hypercase's product. Delete it, or run hypercase strip, which removes it."
	productMap := func(stdout, via string) string {
		return inputs("stdout.txt\n  " + stdout + "\nvia/calc/sheet/A1\n  " + via + "\n")
	}
	for _, tt := range []struct {
		name string
		a, b string
		want string
		// text is the problem --format text writes at a and at b, if any.
		text [2]string
	}{
		{
			name: "ranges alone",
			a:    head + inputs("stdout.txt\n  in/sheet/A1\n") + passed("1"),
			b:    head + inputs("stdout.txt\n  in/sheet/A1:1-1\n") + passed("1"),
			want: "ranges changed\n  sheet/x calc/go: passed\n    stdout.txt ranges changed\n      - in/sheet/A1\n      + in/sheet/A1:1-1\n",
		},
		{
			name: "ranges and another file, ranked bytes changed",
			a:    head + inputs("stderr.txt\nstdout.txt\n  in/sheet/A1\n") + "-- out/calc/go/stderr.txt --\nw\n" + passed("1"),
			b:    head + inputs("stderr.txt\nstdout.txt\n  in/sheet/A1:1-1\n") + "-- out/calc/go/stderr.txt --\nw2\n" + passed("1"),
			want: "bytes changed\n  sheet/x calc/go: passed\n    stderr.txt changed\n    stdout.txt ranges changed\n      - in/sheet/A1\n      + in/sheet/A1:1-1\n",
		},
		{
			name: "a changed file's ranges, less the lines both maps hold",
			a:    head + "-- in/sheet/B1 --\n2\n-- in/sheet/C1 --\n3\n" + inputs("stdout.txt\n  in/sheet/A1:1-1\n  in/sheet/B1\n") + passed("1"),
			b:    head + "-- in/sheet/B1 --\n2\n-- in/sheet/C1 --\n3\n" + inputs("stdout.txt\n  in/sheet/A1:1-1\n  in/sheet/C1\n") + passed("2"),
			want: "bytes changed\n  sheet/x calc/go: passed\n    stdout.txt changed\n      - in/sheet/B1\n      + in/sheet/C1\n",
		},
		{
			name: "all inputs",
			a:    head + inputs("stdout.txt\n  all inputs\n") + passed("1"),
			b:    head + inputs("stdout.txt\n  in/sheet/A1\n") + passed("1"),
			want: "ranges changed\n  sheet/x calc/go: passed\n    stdout.txt ranges changed\n      - all inputs\n      + in/sheet/A1\n",
		},
		{
			name: "ranges under a changed outcome",
			a:    head + inputs("stdout.txt\n  in/sheet/A1\n") + passed("1"),
			b:    head + inputs("stdout.txt\n  in/sheet/A1:1-1\n") + "-- out/calc/go/outcome --\nfailed\n-- out/calc/go/stdout.txt --\n1\n",
			want: "outcome changed\n  sheet/x calc/go: passed -> failed\n    stdout.txt ranges changed\n      - in/sheet/A1\n      + in/sheet/A1:1-1\n",
		},
		{
			name: "a left-out product's map alone",
			a:    head + productMap("in/sheet/A1", "in/sheet/A1") + passed("1") + product,
			b:    head + productMap("in/sheet/A1", "in/sheet/A1:1-1") + passed("1") + product,
			want: "",
			text: [2]string{leftOut, leftOut},
		},
		{
			name: "a left-out product's map and a file's",
			a:    head + productMap("in/sheet/A1", "in/sheet/A1") + passed("1") + product,
			b:    head + productMap("in/sheet/A1:1-1", "in/sheet/A1:1-1") + passed("1") + product,
			want: "ranges changed\n  sheet/x calc/go: passed\n    stdout.txt ranges changed\n      - in/sheet/A1\n      + in/sheet/A1:1-1\n",
			text: [2]string{leftOut, leftOut},
		},
		{
			name: "an added and a removed file list no ranges",
			a:    head + inputs("stderr.txt\n  in/sheet/A1\n") + "-- out/calc/go/outcome --\npassed\n-- out/calc/go/stderr.txt --\nw\n",
			b:    head + inputs("stdout.txt\n  in/sheet/A1\n") + passed("1"),
			want: "bytes changed\n  sheet/x calc/go: passed\n    stderr.txt removed\n    stdout.txt added\n",
		},
		{
			name: "an inputs file at b only",
			a:    head + passed("1"),
			b:    head + inputs("stdout.txt\n  in/sheet/A1\n") + passed("1"),
			want: "ranges changed\n  sheet/x calc/go: passed\n",
			text: [2]string{noInputs("passed"), ""},
		},
		{
			name: "an empty inputs file added",
			a:    head + "-- out/calc/go/outcome --\npassed\n",
			b:    head + inputs("") + "-- out/calc/go/outcome --\npassed\n",
			want: "ranges changed\n  sheet/x calc/go: passed\n",
			text: [2]string{noInputs("passed"), ""},
		},
		{
			name: "an inputs file that doesn't parse",
			a:    head + inputs("stdout.txt\n  in/sheet/A1\n") + passed("1"),
			b:    head + inputs("stdout.txt\n  in/sheet/B1\n  in/sheet/A1\n") + passed("1"),
			want: "ranges changed\n  sheet/x calc/go: passed\n",
			text: [2]string{"", x + "inputs: the inputs file can't be read: it isn't as Format writes it: its files, or a file's ranges, are out of order, or two of a file's ranges are one. So the report shows no ranges for the hypercase's files."},
		},
		{
			name: "a file the map names and the hypercase lacks",
			a:    head + inputs("stdout.txt\n  in/sheet/A1\n") + passed("1"),
			b:    head + inputs("stdout.txt\n  in/sheet/A1\nvalues.txt\n") + passed("1"),
			want: "ranges changed\n  sheet/x calc/go: passed\n",
			text: [2]string{"", x + "inputs: the inputs file maps values.txt, and the hypercase has no such file."},
		},
		{
			name: "a file of the hypercase the map doesn't name",
			a:    head + inputs("stdout.txt\n  in/sheet/A1\n") + passed("1"),
			b:    head + inputs("") + passed("2"),
			want: "bytes changed\n  sheet/x calc/go: passed\n    stdout.txt changed\n",
			text: [2]string{"", x + "inputs: the inputs file doesn't map stdout.txt, a file of the hypercase, so the report shows no ranges for it."},
		},
		{
			name: "a failure file, which the map doesn't name",
			a:    head + inputs("stdout.txt\n  in/sheet/A1\n") + failed,
			b:    head + inputs("stdout.txt\n  in/sheet/A1:1-1\n") + failed,
			want: "ranges changed\n  sheet/x calc/go: failed\n    stdout.txt ranges changed\n      - in/sheet/A1\n      + in/sheet/A1:1-1\n",
		},
		{
			name: "an inputs file beside a hypercase that didn't run",
			a:    head + inputs("stdout.txt\n  in/sheet/A1\n") + "-- out/calc/go/outcome --\nskipped no formulas\n-- out/calc/go/stdout.txt --\n1\n",
			b:    head + inputs("stdout.txt\n  in/sheet/A1:1-1\n") + "-- out/calc/go/outcome --\nskipped no formulas\n-- out/calc/go/stdout.txt --\n1\n",
			want: "ranges changed\n  sheet/x calc/go: skipped no formulas\n",
			text: [2]string{
				x + "inputs: the hypercase is skipped, and a hypercase that didn't run has no inputs file, so the report shows no ranges from it.",
				x + "inputs: the hypercase is skipped, and a hypercase that didn't run has no inputs file, so the report shows no ranges from it.",
			},
		},
		{
			name: "an inputs file with no outcome file is no hypercase's",
			a:    head + inputs(""),
			b:    head + inputs("stdout.txt\n"),
			want: "",
			text: [2]string{
				x + ": the archive commits files and no outcome file. A hypercase exists where its outcome file does, so the report shows no hypercase here.",
				x + ": the archive commits files and no outcome file. A hypercase exists where its outcome file does, so the report shows no hypercase here.",
			},
		},
	} {
		t.Run(tt.name, func(t *testing.T) {
			t.Parallel()
			g := gittest.New(t)
			c := revisions(t, g, rangesModule(map[string]string{"x": tt.a}), rangesModule(map[string]string{"x": tt.b}))
			want := problemsText(c, tt.text) + tt.want
			if got := ok(t, g, "", "report", "--format", "text", c[0], c[1]); got != want {
				t.Errorf("got:\n%s\nwant:\n%s", got, want)
			}
			page := ok(t, g, "", "report", c[0], c[1])
			lacks(t, "the changes", section(t, page, `<section id="changes">`, "</section>"), `<p class="note">`)
		})
	}
}

// TestRangesNoProbeSkipped: a hypercase whose outcome says skipped, in a test
// that skips no hypercase (evaluate, whose suite records no probe), is one the
// run runs, so the report reads its inputs file as a hypercase's that ran, and
// shows its ranges, and records a problem where it has none, saying why
// the run runs it.
func TestRangesNoProbeSkipped(t *testing.T) {
	t.Parallel()
	const head = "An input.\n-- in/sheet/A1 --\n1\n"
	skipped := func(inputs, stdout string) string {
		if inputs != "" {
			inputs = "-- out/evaluate/go/inputs --\nstdout.txt\n  " + inputs + "\n"
		}
		return head + inputs + "-- out/evaluate/go/outcome --\nskipped no formulas\n-- out/evaluate/go/stdout.txt --\n" + stdout + "\n"
	}
	const none = "testdata/sheet/x.txtar, out/evaluate/: the hypercase is skipped, under a test that skips no input, so a run runs it, and it has no inputs file, which every hypercase a run runs has. So the report shows no ranges for its files."
	for _, tt := range []struct {
		name string
		a, b string
		want string
		text [2]string
	}{
		{
			name: "its inputs file, read",
			a:    skipped("in/sheet/A1", "1"),
			b:    skipped("in/sheet/A1:1-1", "1"),
			want: "ranges changed\n  sheet/x evaluate/go: skipped no formulas\n    stdout.txt ranges changed\n      - in/sheet/A1\n      + in/sheet/A1:1-1\n",
		},
		{
			name: "no inputs file",
			a:    skipped("", "1"),
			b:    skipped("", "2"),
			want: "bytes changed\n  sheet/x evaluate/go: skipped no formulas\n    stdout.txt changed\n",
			text: [2]string{none, none},
		},
	} {
		t.Run(tt.name, func(t *testing.T) {
			t.Parallel()
			g := gittest.New(t)
			c := revisions(t, g, rangesModule(map[string]string{"x": tt.a}), rangesModule(map[string]string{"x": tt.b}))
			want := problemsText(c, tt.text) + tt.want
			if got := ok(t, g, "", "report", "--format", "text", c[0], c[1]); got != want {
				t.Errorf("got:\n%s\nwant:\n%s", got, want)
			}
		})
	}
}

// TestRangesPage: the page ranks a change to ranges alone under its own
// heading, marks the hypercase so in the matrix, and lists under each file what
// changed in its map, after the file's diff where its bytes changed too.
func TestRangesPage(t *testing.T) {
	t.Parallel()
	const head = "An input.\n-- in/sheet/A1 --\n1\n"
	hc := func(lines, stdout string) string {
		return head + "-- out/calc/go/inputs --\nstdout.txt\n" + lines + "-- out/calc/go/outcome --\npassed\n-- out/calc/go/stdout.txt --\n" + stdout + "\n"
	}
	g := gittest.New(t)
	c := revisions(t, g,
		rangesModule(map[string]string{"r": hc("  in/sheet/A1\n", "1"), "s": hc("  in/sheet/A1\n", "1")}),
		rangesModule(map[string]string{"r": hc("  in/sheet/A1:1-1\n", "1"), "s": hc("  all inputs\n", "2")}))
	page := ok(t, g, "", "report", c[0], c[1])
	changes := section(t, page, `<section id="changes">`, "</section>")
	holds(t, "the changes", changes, `<h3 class="rank ranges-changed">ranges changed <span class="count">1</span></h3>`)
	holds(t, "r calc's change", change(t, page, "sheet/r", "calc"),
		`<li class="ranges-changed"><code>stdout.txt</code> ranges changed`+"\n"+
			`<pre class="ranges"><span class="del">- in/sheet/A1</span><span class="add">&#43; in/sheet/A1:1-1</span></pre>`+"\n"+`<details class="inputs">`)
	holds(t, "s calc's change", change(t, page, "sheet/s", "calc"),
		`<pre class="diff"><span class="del">- 1</span><span class="add">&#43; 2</span></pre></details>`+"\n"+
			`<pre class="ranges"><span class="del">- in/sheet/A1</span><span class="add">&#43; all inputs</span></pre>`+"\n"+`<details class="inputs">`)
	_, hypercases := matrixRow(t, page, "sheet", "sheet/r")
	holds(t, "r's calc", hypercases[0], `class="hypercase s-passed ranges-changed"`, `<span class="badge">ranges changed</span>`)
	lacks(t, "the page", page, "<code>inputs</code>")
}

// TestRangesGenerated: over every pair of generated states of a hypercase, each
// an outcome, its one file's bytes and that file's reverse map, the hypercase
// ranks outcome changed where its outcome differs, bytes changed where
// only its file does, ranges changed where only its inputs file does, and
// is no change otherwise; and its file lists the lines of its map that
// only one revision's holds, A's marked - and B's +, whenever both differ,
// which every rank shows. Each pair is reported both ways.
func TestRangesGenerated(t *testing.T) {
	t.Parallel()
	type state struct {
		outcome, stdout string
		ranges          []string // the map's lines, as the inputs file writes them
	}
	calc := archive.NewTestID("calc", lang.Go)
	var states []state
	for _, o := range []string{"passed", "failed"} {
		for _, out := range []string{"1", "2"} {
			for _, m := range [][]string{nil, {"in/sheet/A1"}, {"in/sheet/A1:1-1"}, {"in/sheet/A1:1-1", "in/sheet/B1"}, {"all inputs"}} {
				states = append(states, state{o, out, m})
			}
		}
	}
	archive := func(s state) string {
		a := "An input.\n-- in/sheet/A1 --\n1\n-- in/sheet/B1 --\n2\n-- out/calc/go/inputs --\nstdout.txt\n"
		for _, r := range s.ranges {
			a += "  " + r + "\n"
		}
		return a + "-- out/calc/go/outcome --\n" + s.outcome + "\n-- out/calc/go/stdout.txt --\n" + s.stdout + "\n"
	}
	// want is the text of the changes from x to y, each a revision's
	// states by archive, in name order.
	want := func(names []string, x, y map[string]state) string {
		var ranks [5][]string
		for _, n := range names {
			sx, sy := x[n], y[n]
			differ := !slices.Equal(sx.ranges, sy.ranges)
			var lines []string
			if differ {
				for _, r := range sx.ranges {
					if !slices.Contains(sy.ranges, r) {
						lines = append(lines, "      - "+r)
					}
				}
				for _, r := range sy.ranges {
					if !slices.Contains(sx.ranges, r) {
						lines = append(lines, "      + "+r)
					}
				}
			}
			file := "    stdout.txt ranges changed"
			if sx.stdout != sy.stdout {
				file = "    stdout.txt changed"
			}
			if sx.stdout != sy.stdout || differ {
				lines = append([]string{file}, lines...)
			}
			head := fmt.Sprintf("  sheet/%s %s: ", n, calc)
			switch {
			case sx.outcome != sy.outcome:
				ranks[0] = append(ranks[0], head+sx.outcome+" -> "+sy.outcome)
				ranks[0] = append(ranks[0], lines...)
			case sx.stdout != sy.stdout:
				ranks[3] = append(ranks[3], head+sy.outcome)
				ranks[3] = append(ranks[3], lines...)
			case differ:
				ranks[4] = append(ranks[4], head+sy.outcome)
				ranks[4] = append(ranks[4], lines...)
			}
		}
		var b strings.Builder
		for i, heading := range []string{"outcome changed", "appeared", "disappeared", "bytes changed", "ranges changed"} {
			if len(ranks[i]) > 0 {
				b.WriteString(heading + "\n" + strings.Join(ranks[i], "\n") + "\n")
			}
		}
		return b.String()
	}
	at := [2]map[string]state{{}, {}}
	arch := [2]map[string]string{{}, {}}
	var names []string
	for i, sa := range states {
		for j, sb := range states {
			n := fmt.Sprintf("p%02d-%02d", i, j)
			names = append(names, n)
			at[0][n], at[1][n] = sa, sb
			arch[0][n], arch[1][n] = archive(sa), archive(sb)
		}
	}
	g := gittest.New(t)
	c := revisions(t, g, rangesModule(arch[0]), rangesModule(arch[1]))
	if got, w := ok(t, g, "", "report", "--format", "text", c[0], c[1]), want(names, at[0], at[1]); got != w {
		t.Errorf("from a to b, the report is:\n%s\nwant:\n%s", got, w)
	}
	if got, w := ok(t, g, "", "report", "--format", "text", c[1], c[0]), want(names, at[1], at[0]); got != w {
		t.Errorf("from b to a, the report is:\n%s\nwant:\n%s", got, w)
	}
}
