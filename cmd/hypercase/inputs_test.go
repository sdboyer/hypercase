package main

import (
	"fmt"
	"strings"
	"testing"

	"github.com/sdboyer/hypercase/archive"
	"github.com/sdboyer/hypercase/internal/gittest"
	"github.com/sdboyer/hypercase/internal/lang"
	"github.com/sdboyer/hypercase/internal/registry"
	"github.com/sdboyer/hypercase/internal/revmap"
)

// caseOf returns the sections of a case of the Go test named test, under
// the input prefix given: its inputs file, holding the maps given, its
// outcome, and its files.
func caseOf(prefix, test, outcome string, files [][2]string, maps ...revmap.File) string {
	in, _ := archive.SplitInput(prefix)
	id := archive.NewTestID(test, lang.Go)
	s := fmt.Sprintf("-- %s --\n%s-- %s --\n%s\n", in.Out(id, revmap.Name), revmap.Format(maps), in.Out(id, archive.OutcomeFile), outcome)
	for _, f := range files {
		s += fmt.Sprintf("-- %s --\n%s", in.Out(id, f[0]), f[1])
	}
	return s
}

// lines returns the range of a section's lines from start to end, or the
// whole section where both are 0.
func lines(section string, start, end int) revmap.Range {
	return revmap.Range{Section: section, Start: start, End: end}
}

// TestInputLines: beside each changed file, folded under "input lines", the
// page shows the lines its ranges point at, each numbered as its revision's
// section numbers it, with a line that stands for those left out between
// two lines apart: over B's map for a file at B, and over A's for a file
// only at A. Where the file's map changed, it shows both revisions' ranges,
// one excerpt marking whose ranges hold each line where the section and its
// note are the same at both, and each revision's over its own lines where
// they aren't. A section whose bytes changed shows its line diff, folded,
// after its last excerpt. A map of all inputs, or of no ranges, is shown as
// such. Ranges are shown into a hand variant's overlay, a perturbation's
// variant's own inputs, a file converter's product and a variant's product.
//
// Lines that may not be the ones the case read carry a note: past a file
// converter whose case a gap marks while it has committed files, in the
// base, a variant or a perturbation's variant, and in the own inputs of a
// perturbation's variant no registry lists, which no package owns, and
// which is a problem at each revision. A gap that marks a converter's
// case the revision doesn't have gives no note. A range into a section the
// archive doesn't hold, or past its last line, is a problem at its
// revision, and the page shows no lines of it. The text list shows no
// lines.
func TestInputLines(t *testing.T) {
	t.Parallel()
	reg := productRegistry()
	reg.Types[0].Perturbations = []registry.Perturbation{{Name: "t", Description: "Owned.", Owned: true}}
	reg.Types[1].Perturbations = []registry.Perturbation{{Name: "t", Description: "Owned.", Owned: true}}
	const w4 = "-- in/sheet/A1 --\nw\nx\ny\nz\n"
	out := func(data string) [][2]string { return [][2]string{{"stdout.txt", data}} }
	std := func(rs ...revmap.Range) revmap.File { return revmap.File{Path: "stdout.txt", Ranges: rs} }
	a1 := func(start, end int) revmap.Range { return lines("in/sheet/A1", start, end) }
	// both returns an archive at each revision, with V replaced by 1 at A
	// and 2 at B.
	both := func(s string) [2]string {
		return [2]string{strings.ReplaceAll(s, "V", "1"), strings.ReplaceAll(s, "V", "2")}
	}
	sheet := map[string][2]string{
		"later": both("An input.\n" + w4 + caseOf("", "calc", "passed", out("V\n"), std(a1(1, 1), a1(3, 3)))),
		"gone": {
			"An input.\n" + w4 + caseOf("", "calc", "passed", [][2]string{{"stderr.txt", "w\n"}, {"stdout.txt", "1\n"}}, revmap.File{Path: "stderr.txt", Ranges: []revmap.Range{a1(2, 2)}}, std()),
			"An input.\n" + w4 + caseOf("", "calc", "passed", out("1\n"), std()),
		},
		"edited": {
			"An input.\n-- in/sheet/A1 --\n1\n2\n" + caseOf("", "calc", "passed", out("1\n"), std(a1(0, 0))),
			"An input.\n-- in/sheet/A1 --\n1\n3\n" + caseOf("", "calc", "passed", out("2\n"), std(a1(0, 0))),
		},
		"marked": {
			"An input.\n" + w4 + caseOf("", "calc", "passed", out("1\n"), std(a1(1, 2))),
			"An input.\n" + w4 + caseOf("", "calc", "passed", out("1\n"), std(a1(2, 3))),
		},
		"shifted": {
			"An input.\n-- in/sheet/A1 --\nw\nx\n" + caseOf("", "calc", "passed", out("1\n"), std(a1(2, 2))),
			"An input.\n-- in/sheet/A1 --\nv\nw\nx\n" + caseOf("", "calc", "passed", out("1\n"), std(a1(3, 3))),
		},
		"all":    both("An input.\n" + w4 + caseOf("", "calc", "passed", out("V\n"), revmap.File{Path: "stdout.txt", All: true})),
		"allerr": both("An input.\n" + w4 + caseOf("", "calc", "failed\ncodes S201", [][2]string{{"error.txt", "V\n"}}, revmap.File{Path: "error.txt", All: true})),
		"none":   both("An input.\n" + w4 + caseOf("", "calc", "passed", out("V\n"), std())),
		"overlay": both("An input.\n-- in/sheet/A1 --\n1\n" + caseOf("", "calc", "passed", out("1\n"), std(a1(0, 0))) +
			"-- variant/v/about --\nA variant.\n-- variant/v/in/sheet/A1 --\n2\n" +
			caseOf("variant/v/", "calc", "passed", out("V\n"), std(lines("variant/v/in/sheet/A1", 0, 0)))),
		"owned": both("An input.\n-- in/sheet/A1 --\n1\n" + caseOf("", "calc", "passed", out("1\n"), std(a1(0, 0))) +
			"-- perturbation/t/go/in/sheet/A1 --\n=A1\n" +
			caseOf("perturbation/t/go/", "calc", "passed", out("V\n"), std(lines("perturbation/t/in/sheet/A1", 0, 0)))),
		"unowned": both("An input.\n-- in/sheet/A1 --\n1\n" + caseOf("", "calc", "passed", out("1\n"), std(a1(0, 0))) +
			"-- perturbation/u/go/in/sheet/A1 --\n=A1\n" +
			caseOf("perturbation/u/go/", "calc", "passed", out("V\n"), std(lines("perturbation/u/in/sheet/A1", 0, 0)))),
		"bad": {
			"An input.\n" + w4 + caseOf("", "calc", "passed", out("1\n"), std(a1(1, 1))),
			"An input.\n" + w4 + caseOf("", "calc", "passed", out("2\n"), std(a1(1, 1), a1(3, 9), lines("in/sheet/Z9", 0, 0))),
		},
	}
	// A CSV's case past its import reads the product import makes, which
	// its inputs file names without the language.
	csv := func(prefix, gap string) string {
		in, _ := archive.SplitInput(prefix)
		via := prefix + "via/import/go/sheet/A1"
		return "-- " + prefix + "in/csv/data --\na\n" + gap +
			caseOf(prefix, "import", "passed", nil, revmap.File{Path: "via/import/sheet/A1"}) + "-- " + via + " --\n4\n" +
			caseOf(prefix, "calc", "passed", out("V\n"), std(lines(revmap.Product(in, "import", "sheet/A1"), 0, 0)))
	}
	const variant = "-- variant/v/about --\nA variant.\n"
	csvs := map[string][2]string{
		"via":      both("A CSV.\n" + csv("", "")),
		"gapped":   both("A CSV.\n" + csv("", "-- gaps --\nimport/go Waits on sheets#4.\n")),
		"vgapped":  both("A CSV.\n" + csv("", "") + variant + csv("variant/v/", "-- variant/v/gaps --\nimport/go Waits on sheets#4.\n")),
		"vproduct": both("A CSV.\n" + csv("", "") + variant + csv("variant/v/", "")),
		// A gap of the base marks import in perturbation t's variant.
		"tgapped": both("A CSV.\n" + csv("", "-- gaps --\nperturbation/t/go import/go Waits on sheets#4.\n") + csv("perturbation/t/go/", "")),
		// A gap marks import's case, and the archive holds its
		// product but no outcome, so no such case.
		"unborn": both("A CSV.\n-- in/csv/data --\na\n-- gaps --\nimport/go Waits on sheets#4.\n-- via/import/go/sheet/A1 --\n4\n" +
			caseOf("", "calc", "passed", out("V\n"), std(lines("via/import/sheet/A1", 0, 0)))),
		// A gap marks import at B alone, and calc's map changes.
		"newgap": {
			both("A CSV.\n" + csv("", ""))[0],
			strings.Replace(both("A CSV.\n" + csv("", "-- gaps --\nimport/go Waits on sheets#4.\n"))[1], "  via/import/sheet/A1\n", "  via/import/sheet/A1:1-1\n", 1),
		},
	}
	var revs [2]map[string]string
	for i := range 2 {
		revs[i] = map[string]string{"go.mod": "module example.com/m\n\ngo 1.27\n", "m_test.go": "package m\n", regPath("."): regIn(".", reg)}
		for name, a := range sheet {
			revs[i]["testdata/sheet/"+name+".txtar"] = a[i]
		}
		for name, a := range csvs {
			revs[i]["testdata/csv/"+name+".txtar"] = a[i]
		}
	}
	g := gittest.New(t)
	c := revisions(t, g, revs[0], revs[1])
	page := ok(t, g, "", "report", c[0], c[1])
	at := func(i int) string { return `<span class="rev">` + c[i] + `</span>` }
	excerpt := func(section string, revs ...int) string {
		s := `<div class="excerpt"><code>` + section + `</code> at ` + at(revs[0])
		for _, i := range revs[1:] {
			s += " and " + at(i)
		}
		return s + "\n" + `<pre class="lines">`
	}
	const fold = `<details class="inputs"><summary>input lines</summary>`

	later := change(t, page, "sheet/later", "calc")
	holds(t, "later calc's change", later, fold+"\n"+excerpt("in/sheet/A1", 1)+
		`<span class="ctx">   1  w</span><span class="skip">  ...</span><span class="ctx">   3  y</span></pre></div>`+"\n</details></li>")
	lacks(t, "later calc's change", later, at(0))

	holds(t, "gone calc's change", change(t, page, "sheet/gone", "calc"),
		`<li class="removed">`, excerpt("in/sheet/A1", 0)+`<span class="ctx">   2  x</span></pre></div>`)

	edited := change(t, page, "sheet/edited", "calc")
	holds(t, "edited calc's change", edited, excerpt("in/sheet/A1", 1)+`<span class="ctx">   1  1</span><span class="ctx">   2  3</span></pre>`+"\n"+
		`<details><summary><code>in/sheet/A1</code> changed <span class="stat"><span class="add">+1</span> <span class="del">-1</span></span></summary>`+"\n"+
		`<pre class="diff"><span class="ctx">  1</span><span class="del">- 2</span><span class="add">&#43; 3</span></pre></details></div>`)
	lacks(t, "edited calc's change", edited, excerpt("in/sheet/A1", 0))

	holds(t, "marked calc's change", change(t, page, "sheet/marked", "calc"),
		`<li class="ranges-changed">`, excerpt("in/sheet/A1", 0, 1)+
			`<span class="del">-    1  w</span><span class="ctx">     2  x</span><span class="add">&#43;    3  y</span></pre></div>`)
	shifted := change(t, page, "sheet/shifted", "calc")
	holds(t, "shifted calc's change", shifted,
		excerpt("in/sheet/A1", 0)+`<span class="ctx">   2  x</span></pre></div>`+"\n"+
			excerpt("in/sheet/A1", 1)+`<span class="ctx">   3  x</span></pre>`+"\n"+
			`<details><summary><code>in/sheet/A1</code> changed <span class="stat"><span class="add">+1</span> <span class="del">-0</span></span></summary>`)

	holds(t, "all calc's change", change(t, page, "sheet/all", "calc"), fold+"\n"+`<p class="map">At `+at(1)+`: all inputs.</p>`+"\n</details>")
	holds(t, "allerr calc's change", change(t, page, "sheet/allerr", "calc"), `<code>error.txt</code> changed`, `<p class="map">At `+at(1)+`: all inputs.</p>`)
	holds(t, "none calc's change", change(t, page, "sheet/none", "calc"), fold+"\n"+`<p class="map">At `+at(1)+`: no ranges.</p>`+"\n</details>")

	holds(t, "overlay calc's change", change(t, page, "sheet/overlay/variant/v", "calc"), excerpt("variant/v/in/sheet/A1", 1)+`<span class="ctx">   1  2</span></pre></div>`)
	owned := change(t, page, "sheet/owned/perturbation/t/go", "calc")
	holds(t, "owned calc's change", owned, excerpt("perturbation/t/go/in/sheet/A1", 1)+`<span class="ctx">   1  =A1</span></pre></div>`)
	lacks(t, "owned calc's change", owned, `<p class="note">`)
	holds(t, "unowned calc's change", change(t, page, "sheet/unowned/perturbation/u/go", "calc"),
		excerpt("perturbation/u/go/in/sheet/A1", 1)+`<span class="ctx">   1  =A1</span></pre>`+"\n"+
			fmt.Sprintf(`<p class="note">No %s registry owns the perturbation u, so no update writes its variant&#39;s own inputs, and these may not be the lines the case read.</p></div>`, lang.Go))

	gapNote := func(converter string) string {
		return `<p class="note">The case of ` + converter + ` that makes these lines has committed files, and a gap marks it, so they stay as committed while the cases past it run on what ` + converter + ` makes now, and they may not be the lines this case read.</p></div>`
	}
	via := change(t, page, "csv/via", "calc")
	holds(t, "via calc's change", via, excerpt("via/import/go/sheet/A1", 1)+`<span class="ctx">   1  4</span></pre></div>`)
	lacks(t, "via calc's change", via, `<p class="note">`)
	holds(t, "gapped calc's change", change(t, page, "csv/gapped", "calc"),
		excerpt("via/import/go/sheet/A1", 1)+`<span class="ctx">   1  4</span></pre>`+"\n"+gapNote(goTest("import")))
	vproduct := change(t, page, "csv/vproduct/variant/v", "calc")
	holds(t, "vproduct's variant's calc's change", vproduct, excerpt("variant/v/via/import/go/sheet/A1", 1)+`<span class="ctx">   1  4</span></pre></div>`)
	lacks(t, "vproduct's variant's calc's change", vproduct, `<p class="note">`)
	holds(t, "vgapped's variant's calc's change", change(t, page, "csv/vgapped/variant/v", "calc"),
		excerpt("variant/v/via/import/go/sheet/A1", 1)+`<span class="ctx">   1  4</span></pre>`+"\n"+gapNote(goTest("import")))
	lacks(t, "vgapped calc's change", change(t, page, "csv/vgapped", "calc"), `<p class="note">`)
	holds(t, "tgapped's perturbation's calc's change", change(t, page, "csv/tgapped/perturbation/t/go", "calc"),
		excerpt("perturbation/t/go/via/import/go/sheet/A1", 1)+`<span class="ctx">   1  4</span></pre>`+"\n"+gapNote(goTest("import")))
	lacks(t, "tgapped calc's change", change(t, page, "csv/tgapped", "calc"), `<p class="note">`)
	unborn := change(t, page, "csv/unborn", "calc")
	holds(t, "unborn calc's change", unborn, excerpt("via/import/go/sheet/A1", 1)+`<span class="ctx">   1  4</span></pre></div>`)
	lacks(t, "unborn calc's change", unborn, `<p class="note">`)
	holds(t, "newgap calc's change", change(t, page, "csv/newgap", "calc"),
		excerpt("via/import/go/sheet/A1", 0)+`<span class="ctx">   1  4</span></pre></div>`+"\n"+
			excerpt("via/import/go/sheet/A1", 1)+`<span class="ctx">   1  4</span></pre>`+"\n"+gapNote(goTest("import")))

	bad := change(t, page, "sheet/bad", "calc")
	holds(t, "bad calc's change", bad, excerpt("in/sheet/A1", 0, 1)+`<span class="ctx">     1  w</span></pre></div>`)
	lacks(t, "bad calc's change", bad, "<code>in/sheet/Z9</code>", `  3  y`)
	text := ok(t, g, "", "report", "--format", "text", c[0], c[1])
	const x = "testdata/sheet/bad.txtar, out/calc/go/inputs: the inputs file maps stdout.txt to "
	const unbornCase = "    testdata/csv/unborn.txtar, via/import/go/: the case has its product and no outcome file. A case exists where its outcome file does, so the report shows no case here.\n"
	const unlisted = "    testdata/sheet/unowned.txtar, perturbation/u/go/: no corpus type of testdata/sheet/ in a go registry lists the perturbation u, so the report can't say what its variant states.\n"
	if want := "problems\n  at " + c[1] + "\n" + unbornCase +
		"    " + x + "in/sheet/A1:3-9, and in/sheet/A1 has 4 lines, so the report shows no lines of the range.\n" +
		"    " + x + "in/sheet/Z9, and the archive holds no section in/sheet/Z9, so the report shows no lines of the range.\n" + unlisted +
		"  at " + c[0] + "\n" + unbornCase + unlisted; !strings.HasPrefix(text, want+"bytes changed\n") {
		t.Errorf("the text list is\n%s\nwant it to start with\n%s", text, want)
	}
	lacks(t, "the text list", text, "   1  w", "input lines")
}

// TestInputsOutputUnderVia: an output of a test that is no file converter,
// at a path under via/ and its test's name, as a file of a product is, is
// the case's output, and its inputs file maps it by that path: the report
// finds no problem in the map, and shows the output's ranges. No test
// registers such an output, but an archive may commit one from before
// hypercase refused it.
func TestInputsOutputUnderVia(t *testing.T) {
	t.Parallel()
	arc := func(v string) string {
		return "A sheet.\n-- in/sheet/A1 --\nw\nx\n" +
			caseOf("", "calc", "passed", [][2]string{{"via/calc/x", v + "\n"}}, revmap.File{Path: "via/calc/x", Ranges: []revmap.Range{lines("in/sheet/A1", 1, 1)}})
	}
	var revs [2]map[string]string
	for i, v := range []string{"1", "2"} {
		revs[i] = map[string]string{"go.mod": "module example.com/m\n\ngo 1.27\n", "m_test.go": "package m\n", regPath("."): regIn(".", productRegistry()), "testdata/sheet/x.txtar": arc(v)}
	}
	g := gittest.New(t)
	c := revisions(t, g, revs[0], revs[1])
	if got, want := ok(t, g, "", "report", "--format", "text", c[0], c[1]), "bytes changed\n  sheet/x calc/go: passed\n    via/calc/x changed\n"; got != want {
		t.Errorf("the text list is\n%s\nwant\n%s", got, want)
	}
	holds(t, "x calc's change", change(t, ok(t, g, "", "report", c[0], c[1]), "sheet/x", "calc"),
		`<code>via/calc/x</code> changed`, `<div class="excerpt"><code>in/sheet/A1</code> at <span class="rev">`+c[1]+`</span>`+"\n"+`<pre class="lines"><span class="ctx">   1  w</span></pre></div>`)
}

// TestInputsNamedTwoWays: a product with a top-level directory named as a
// language, go/, has files whose names an inputs file writes as names of
// other files of the product were written before registry format 22:
// via/import/go/sheet/A1 names go/sheet/A1 now, and named sheet/A1 then.
// The report reads such a name only as it is written now, as a file of the
// case and as a range's section alike, and finds no problem in it.
func TestInputsNamedTwoWays(t *testing.T) {
	t.Parallel()
	reg := productRegistry()
	reg.Converters[0].ProductFiles = append(reg.Converters[0].ProductFiles, registry.Output{Pattern: "go/sheet/*", Description: "One file per cell, under go/.", Inputs: registry.InputsFunc})
	out := [][2]string{{"stdout.txt", "4\n"}}
	arc := func(product, calc revmap.Range) string {
		return "A CSV.\n-- in/csv/data --\na\n" +
			caseOf("", "import", "passed", nil, revmap.File{Path: "via/import/go/sheet/A1", Ranges: []revmap.Range{product}}, revmap.File{Path: "via/import/sheet/A1", Ranges: []revmap.Range{lines("in/csv/data", 1, 1)}}) +
			"-- via/import/go/go/sheet/A1 --\n5\n-- via/import/go/sheet/A1 --\n4\n" +
			caseOf("", "calc", "passed", out, revmap.File{Path: "stdout.txt", Ranges: []revmap.Range{calc}})
	}
	var revs [2]map[string]string
	for i, a := range []string{
		arc(lines("in/csv/data", 1, 1), lines("via/import/go/sheet/A1", 0, 0)),
		arc(lines("in/csv/data", 0, 0), lines("via/import/go/sheet/A1", 1, 1)),
	} {
		revs[i] = map[string]string{"go.mod": "module example.com/m\n\ngo 1.27\n", "m_test.go": "package m\n", regPath("."): regIn(".", reg), "testdata/csv/x.txtar": a}
	}
	g := gittest.New(t)
	c := revisions(t, g, revs[0], revs[1])
	want := "ranges changed\n" +
		"  csv/x calc/go: passed\n    stdout.txt ranges changed\n      - via/import/go/go/sheet/A1\n      + via/import/go/go/sheet/A1:1-1\n" +
		"  csv/x import/go: passed\n    via/import/go/go/sheet/A1 ranges changed\n      - in/csv/data:1-1\n      + in/csv/data\n"
	if got := ok(t, g, "", "report", "--format", "text", c[0], c[1]); got != want {
		t.Errorf("the text list is\n%s\nwant\n%s", got, want)
	}
}

// TestInputsNamedTwoWaysPastEnd: a range into a product with a top-level
// directory named as a language, go/, whose section is written as the
// name of another of the product's files was written before registry
// format 22, and which runs past the end of the section it names now, is a
// range past a section's end, as any other is: its problem says so, and
// not that the inputs file names the section as it did before.
func TestInputsNamedTwoWaysPastEnd(t *testing.T) {
	t.Parallel()
	reg := productRegistry()
	reg.Converters[0].ProductFiles = append(reg.Converters[0].ProductFiles, registry.Output{Pattern: "go/sheet/*", Description: "One file per cell, under go/.", Inputs: registry.InputsFunc})
	out := [][2]string{{"stdout.txt", "4\n"}}
	arc := "A CSV.\n-- in/csv/data --\na\n" +
		caseOf("", "import", "passed", nil, revmap.File{Path: "via/import/go/sheet/A1", Ranges: []revmap.Range{lines("in/csv/data", 1, 1)}}, revmap.File{Path: "via/import/sheet/A1", Ranges: []revmap.Range{lines("in/csv/data", 1, 1)}}) +
		"-- via/import/go/go/sheet/A1 --\n5\n-- via/import/go/sheet/A1 --\n4\n4\n" +
		caseOf("", "calc", "passed", out, revmap.File{Path: "stdout.txt", Ranges: []revmap.Range{lines("via/import/go/sheet/A1", 2, 2)}})
	var revs [2]map[string]string
	for i := range revs {
		revs[i] = map[string]string{"go.mod": "module example.com/m\n\ngo 1.27\n", "m_test.go": fmt.Sprintf("package m\n\n// Revision %d.\n", i), regPath("."): regIn(".", reg), "testdata/csv/x.txtar": arc}
	}
	g := gittest.New(t)
	c := revisions(t, g, revs[0], revs[1])
	const problem = "    testdata/csv/x.txtar, out/calc/go/inputs: the inputs file maps stdout.txt to via/import/go/go/sheet/A1:2-2, and via/import/go/go/sheet/A1 has 1 line, so the report shows no lines of the range.\n"
	if got, want := ok(t, g, "", "report", "--format", "text", c[0], c[1]), "problems\n  at "+c[1]+"\n"+problem+"  at "+c[0]+"\n"+problem; got != want {
		t.Errorf("the text list is\n%s\nwant\n%s", got, want)
	}
}

// TestInputsNamedWithLanguage: a case a gap marks keeps its inputs file,
// as no update rewrites it, and one written before registry format 22
// names sections with a language in the name: a file of the case's own
// product, a range into a product, in the base and in a perturbation's
// variant, and a range into a perturbation's variant's own inputs. Each
// such name is a problem at its revision, which says so, and how to name
// it, and the case's file it names is no second problem.
func TestInputsNamedWithLanguage(t *testing.T) {
	t.Parallel()
	reg := productRegistry()
	reg.Types[0].Perturbations = []registry.Perturbation{{Name: "t", Description: "Owned.", Owned: true}}
	reg.Types[1].Perturbations = []registry.Perturbation{{Name: "t", Description: "Owned.", Owned: true}}
	out := [][2]string{{"stdout.txt", "4\n"}}
	std := func(section string) revmap.File {
		return revmap.File{Path: "stdout.txt", Ranges: []revmap.Range{lines(section, 0, 0)}}
	}
	arc := "A CSV.\n-- in/csv/data --\na\n-- gaps --\nimport/go Waits on sheets#4.\ncalc/go Waits on sheets#5.\nperturbation/t/go import/go Waits on sheets#4.\nperturbation/t/go calc/go Waits on sheets#5.\n" +
		caseOf("", "import", "passed", nil, revmap.File{Path: "via/import/go/sheet/A1"}) + "-- via/import/go/sheet/A1 --\n4\n" +
		caseOf("", "calc", "passed", out, std("via/import/go/sheet/A1")) +
		"-- perturbation/t/go/in/csv/data --\nb\n" +
		caseOf("perturbation/t/go/", "import", "passed", nil, revmap.File{Path: "via/import/sheet/A1", Ranges: []revmap.Range{lines("perturbation/t/go/in/csv/data", 1, 1)}}) +
		"-- perturbation/t/go/via/import/go/sheet/A1 --\n4\n" +
		caseOf("perturbation/t/go/", "calc", "passed", out, std("perturbation/t/go/via/import/go/sheet/A1"))
	var revs [2]map[string]string
	for i := range revs {
		revs[i] = map[string]string{"go.mod": "module example.com/m\n\ngo 1.27\n", "m_test.go": fmt.Sprintf("package m\n\n// Revision %d.\n", i), regPath("."): regIn(".", reg), "testdata/csv/x.txtar": arc}
	}
	g := gittest.New(t)
	c := revisions(t, g, revs[0], revs[1])
	const fix = " An update doesn't rewrite the inputs file of a case a gap marks: in the inputs file, name the "
	const x = "    testdata/csv/x.txtar, "
	problems := x + "out/import/go/inputs: the inputs file maps via/import/go/sheet/A1, which names the case's file as inputs files did before registry format 22, with a language in the name, so the report shows no ranges for it." + fix + "file via/import/sheet/A1.\n" +
		x + "out/calc/go/inputs: the inputs file maps stdout.txt to via/import/go/sheet/A1, which names its section as inputs files did before registry format 22, with a language in the name, so the report shows no lines of the range." + fix + "section via/import/sheet/A1.\n" +
		x + "perturbation/t/go/out/import/go/inputs: the inputs file maps via/import/go/sheet/A1 to perturbation/t/go/in/csv/data:1-1, which names its section as inputs files did before registry format 22, with a language in the name, so the report shows no lines of the range." + fix + "section perturbation/t/in/csv/data.\n" +
		x + "perturbation/t/go/out/calc/go/inputs: the inputs file maps stdout.txt to perturbation/t/go/via/import/go/sheet/A1, which names its section as inputs files did before registry format 22, with a language in the name, so the report shows no lines of the range." + fix + "section perturbation/t/via/import/sheet/A1.\n"
	if got, want := ok(t, g, "", "report", "--format", "text", c[0], c[1]), "problems\n  at "+c[1]+"\n"+problems+"  at "+c[0]+"\n"+problems; got != want {
		t.Errorf("the text list is\n%s\nwant\n%s", got, want)
	}
}
