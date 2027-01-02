package main

import (
	"fmt"
	"regexp"
	"slices"
	"strings"
	"testing"

	"github.com/sdboyer/hypercase/archive"
	"github.com/sdboyer/hypercase/internal/brand"
	"github.com/sdboyer/hypercase/internal/gittest"
	"github.com/sdboyer/hypercase/internal/lang"
	"github.com/sdboyer/hypercase/internal/registry"
)

// section returns the part of a page from the first occurrence of start
// to the next occurrence of end after it.
func section(t *testing.T, page, start, end string) string {
	t.Helper()
	i := strings.Index(page, start)
	if i < 0 {
		t.Fatalf("the page doesn't hold %q", start)
	}
	j := strings.Index(page[i:], end)
	if j < 0 {
		t.Fatalf("the page doesn't hold %q after %q", end, start)
	}
	return page[i : i+j]
}

// matrixRow returns the head of an input's row in a corpus's matrix, and
// its hypercases, one per test.
func matrixRow(t *testing.T, page, corpus, name string) (head string, hypercases []string) {
	t.Helper()
	m := section(t, page, `<section class="matrix" id="corpus-`+corpus+`">`, "</section>")
	row := section(t, m, `<th scope="row"><span class="input">`+name+`</span>`, "</tr>")
	parts := strings.Split(row, "<td ")
	return parts[0], parts[1:]
}

// change returns the entry in the ranked changes of a hypercase of the Go test
// named test.
func change(t *testing.T, page, name, test string) string {
	t.Helper()
	changes := section(t, page, `<section id="changes">`, "</section>")
	start := fmt.Sprintf(`<span class="input">%s</span> <span class="test">%s</span>`, name, archive.NewTestID(test, lang.Go))
	i := strings.Index(changes, start)
	if i < 0 {
		t.Fatalf("the changes don't hold %q", start)
	}
	entry := changes[i:]
	for _, end := range []string{"\n<li class=\"change ", "\n<h3"} {
		if j := strings.Index(entry, end); j >= 0 {
			entry = entry[:j]
		}
	}
	return entry
}

func holds(t *testing.T, what, s string, want ...string) {
	t.Helper()
	for _, w := range want {
		if !strings.Contains(s, w) {
			t.Errorf("%s doesn't hold %q:\n%s", what, w, s)
		}
	}
}

func lacks(t *testing.T, what, s string, unwanted ...string) {
	t.Helper()
	for _, w := range unwanted {
		if strings.Contains(s, w) {
			t.Errorf("%s holds %q, and shouldn't:\n%s", what, w, s)
		}
	}
}

// TestPage: with no --format, the report is one HTML page on stdout, which
// loads nothing: its one link is its icon, hypercase's mark as a data URL.
func TestPage(t *testing.T) {
	t.Parallel()
	g, a, b := sheets(t)
	page := ok(t, g, "step09", "report", a, b)
	if !strings.HasPrefix(page, "<!doctype html>\n") || !strings.HasSuffix(page, "</html>\n") {
		t.Errorf("the page is not one HTML document:\n%s", page)
	}
	if n := strings.Count(page, brand.IconLink); n != 1 {
		t.Errorf("the page holds its icon link %d times, want once", n)
	}
	rest := strings.Replace(page, brand.IconLink, "", 1)
	lacks(t, "the page", rest, "<script", "<link", "<img", "<iframe", "<object", "<embed", " src=", "@import", "url(")
	for _, m := range regexp.MustCompile(`href="([^"]*)"`).FindAllStringSubmatch(rest, -1) {
		if !strings.HasPrefix(m[1], "https://example.com/sheets/issues/") {
			t.Errorf("the page links to %s, which is no issue", m[1])
		}
	}
	holds(t, "the page", page, "<code>"+a[:12]+"</code>", "<code>"+b[:12]+"</code>", "<code>step09</code>")
	// What the page shows is escaped.
	head, _ := matrixRow(t, page, "sheet", "sheet/ratio")
	holds(t, "ratio's row", head, "a ratio &lt;1.")
}

// TestPageMatrix: the page shows the matrix of each corpus at b: its
// tests, its inputs, and each hypercase's outcome, with the hypercases that changed
// marked by how. An input only at a is not in it.
func TestPageMatrix(t *testing.T) {
	t.Parallel()
	g, a, b := sheets(t)
	page := ok(t, g, "step09", "report", a, b)
	m := section(t, page, `<section class="matrix" id="corpus-sheet">`, "</section>")
	var tests []string
	for _, c := range regexp.MustCompile(`<th scope="col"[^>]*>([^<]*)</th>`).FindAllStringSubmatch(m, -1) {
		tests = append(tests, c[1])
	}
	if want := []string{"input", "calc/go", "evaluate/go", "parse/go", "print/go", "resolve/go"}; !slices.Equal(tests, want) {
		t.Errorf("the matrix's header is %q, want %q", tests, want)
	}
	var rows []string
	for _, r := range regexp.MustCompile(`<th scope="row"><span class="input">([^<]*)</span>`).FindAllStringSubmatch(m, -1) {
		rows = append(rows, r[1])
	}
	want := []string{"sheet/div", "sheet/loop", "sheet/negative", "sheet/negative/variant/positive", "sheet/ratio", "sheet/twice", "sheet/twice/variant/cycle", "sheet/twice/perturbation/looped/go"}
	if !slices.Equal(rows, want) {
		t.Errorf("the matrix's rows are %q, want %q", rows, want)
	}

	_, hypercases := matrixRow(t, page, "sheet", "sheet/loop")
	holds(t, "loop's calc", hypercases[0], `class="hypercase s-passed bytes-changed"`, "passed; codes S201")
	holds(t, "loop's evaluate", hypercases[1], `class="hypercase s-stopped"`, "stopped resolve")
	_, hypercases = matrixRow(t, page, "sheet", "sheet/div")
	holds(t, "div's evaluate", hypercases[1], `class="hypercase s-passed outcome-changed"`, "passed div-zero")
	holds(t, "div's print", hypercases[3], `class="hypercase s-empty"`)
	_, hypercases = matrixRow(t, page, "sheet", "sheet/ratio")
	holds(t, "ratio's parse", hypercases[2], `class="hypercase s-passed appeared"`)
	_, hypercases = matrixRow(t, page, "sheet", "sheet/twice")
	lacks(t, "twice's calc", hypercases[0], "changed", "appeared")
	lacks(t, "the matrix", m, "sheet/blank")
	holds(t, "the matrix", m, `<p class="desc">A sheet: one file per cell, under sheet/, named for the cell.</p>`)

	dl := section(t, page, `<section class="corpus" id="describe-sheet">`, "</section>")
	holds(t, "the tests' descriptions", dl, "<dt>parse/go</dt><dd>Parses every cell.<ul class=\"outputs\">")
}

// TestPageFlaws: each input's stated flaws are shown beside it,
// in the matrix and in the changes, each with its description. A variant
// states its own.
func TestPageFlaws(t *testing.T) {
	t.Parallel()
	g, a, b := sheets(t)
	page := ok(t, g, "step09", "report", a, b)
	const circular = `<span class="flaw" title="Some cell&#39;s formula refers back to itself, directly or through other cells.">circular</span>`
	head, _ := matrixRow(t, page, "sheet", "sheet/loop")
	holds(t, "loop's row", head, circular)
	head, _ = matrixRow(t, page, "sheet", "sheet/twice/variant/cycle")
	holds(t, "twice/variant/cycle's row", head, circular)
	head, _ = matrixRow(t, page, "sheet", "sheet/twice")
	lacks(t, "twice's row", head, `class="flaw"`)
	holds(t, "loop calc's change", change(t, page, "sheet/loop", "calc"), circular)
	lacks(t, "div calc's change", change(t, page, "sheet/div", "calc"), `class="flaw"`)

	// The wrapper of an input's flaws is styled apart from the section that
	// describes the flaws: it shares no class with the section or its list.
	head, _ = matrixRow(t, page, "sheet", "sheet/loop")
	wrapper := regexp.MustCompile(`<span class="([^"]+)"><span class="flaw[ "]`).FindStringSubmatch(head)
	described := regexp.MustCompile(`<section class="([^"]+)" id="[^"]*">\n<h3>Flaws</h3>\n<dl class="([^"]+)">`).FindStringSubmatch(page)
	if wrapper == nil || described == nil {
		t.Fatalf("no wrapper of loop's flaws, %q, or no section describing the flaws, %q", wrapper, described)
	}
	for _, c := range strings.Fields(wrapper[1]) {
		if slices.Contains(strings.Fields(described[1]+" "+described[2]), c) {
			t.Errorf("the wrapper of an input's flaws has the class %s, which the section describing the flaws or its list has too", c)
		}
	}
}

// TestPageIDs: every id on the page is unique, where a corpus's name is
// one of the words the page uses for its own sections: the corpus flaws
// beside the corpus sheet, whose input states a flaw, so the page has
// both the corpus's section and the flaws section.
func TestPageIDs(t *testing.T) {
	t.Parallel()
	r := moduleRegistry()
	r.Formats = []registry.Format{
		{Dir: "sheet", Description: "A sheet.", Type: registry.TypeName{Spelling: "m.Sheet", Path: "example.com/m.Sheet"}},
		{Dir: "flaws", Description: "Flaws, as a corpus.", Type: registry.TypeName{Spelling: "m.Flaws", Path: "example.com/m.Flaws"}},
	}
	r = consuming(r, registry.TypeName{Spelling: "m.Sheet", Path: "example.com/m.Sheet"})
	rev := func(value string) map[string]string {
		m := module(map[string]string{"x": "An input.\n-- in/sheet/A1 --\n" + value + "\n-- flaws --\ncircular\n-- out/calc/go/outcome --\npassed\n"})
		m[regPath(".")] = regIn(".", r)
		return m
	}
	g := gittest.New(t)
	c := revisions(t, g, rev("1"), rev("2"))
	page := ok(t, g, "", "report", c[0], c[1])
	seen := map[string]bool{}
	for _, m := range regexp.MustCompile(` id="([^"]*)"`).FindAllStringSubmatch(page, -1) {
		if seen[m[1]] {
			t.Errorf("the page has two elements with the id %s", m[1])
		}
		seen[m[1]] = true
	}
	if !seen["describe-flaws"] {
		t.Errorf("the page doesn't describe the corpus flaws, as describe-flaws")
	}
	if !seen["flaws"] {
		t.Errorf("the page has no flaws section, as flaws")
	}
}

// TestPagePerturbationFlaws: a perturbation's variant states what the
// registries say its perturbation gives, and each flaw the perturbation
// keeps that its base states, each marked as given or kept. A base states
// its own flaws and a hand-written variant its own, none of the
// base's. A perturbation declines a base that states a flaw it neither
// gives nor keeps, and the variant's sections left in the archive state
// nothing.
func TestPagePerturbationFlaws(t *testing.T) {
	t.Parallel()
	const archive = "A dangling reference.\n-- in/sheet/A1 --\n=B9\n-- flaws --\ndangling\n-- out/calc/go/outcome --\nfailed\n" +
		"-- variant/v/about --\nA1 refers to itself instead.\n-- variant/v/in/sheet/A1 --\n=A1\n-- variant/v/flaws --\ncircular\n-- variant/v/out/calc/go/outcome --\nfailed\n" +
		"-- perturbation/t/go/in/sheet/A1 --\n=A1\n-- perturbation/t/go/in/sheet/B1 --\n=B9\n-- perturbation/t/go/out/calc/go/outcome --\nfailed\n"
	const (
		dangling = `<span class="flaw" title="A reference to nothing.">dangling</span>`
		circular = `<span class="flaw" title="A loop.">circular</span>`
		given    = `<span class="flaw given" title="A loop.">circular <span class="how">given</span></span>`
		kept     = `<span class="flaw kept" title="A reference to nothing.">dangling <span class="how">kept</span></span>`
	)
	for _, tt := range []struct {
		name    string
		keeps   []string
		want    []string
		unwants []string
	}{
		{"keeps dangling", []string{"dangling"}, []string{given, kept}, nil},
		// With nothing kept, the perturbation declines a base that states
		// dangling, and its variant states nothing.
		{"keeps nothing", nil, nil, []string{"dangling", "circular"}},
		{"keeps what the base doesn't state", []string{"dangling", "orphan"}, []string{given, kept}, []string{"orphan"}},
	} {
		t.Run(tt.name, func(t *testing.T) {
			t.Parallel()
			reg := moduleRegistry()
			reg.Flaws = append(reg.Flaws,
				registry.Flaw{Name: "dangling", Description: "A reference to nothing."},
				registry.Flaw{Name: "orphan", Description: "A cell nothing refers to."})
			reg.Formats = []registry.Format{{Dir: "sheet", Description: "A sheet.", Type: registry.TypeName{Spelling: "m.Sheet", Path: "example.com/m.Sheet"}, Perturbations: []registry.Perturbation{
				{Name: "t", Description: "Makes A1 refer to itself.", Gives: []string{"circular"}, Keeps: tt.keeps, Owned: true},
			}}}
			reg = consuming(reg, registry.TypeName{Spelling: "m.Sheet", Path: "example.com/m.Sheet"})
			files := module(map[string]string{"x": archive})
			files[regPath(".")] = regIn(".", reg)
			g := gittest.New(t)
			c := revisions(t, g, module(nil), files)
			page := ok(t, g, "", "report", c[0], c[1])
			head, _ := matrixRow(t, page, "sheet", "sheet/x")
			holds(t, "x's row", head, dangling)
			lacks(t, "x's row", head, "circular")
			head, _ = matrixRow(t, page, "sheet", "sheet/x/variant/v")
			holds(t, "x/variant/v's row", head, circular)
			lacks(t, "x/variant/v's row", head, "dangling")
			head, _ = matrixRow(t, page, "sheet", "sheet/x/perturbation/t/go")
			holds(t, "x/perturbation/t's row", head, tt.want...)
			lacks(t, "x/perturbation/t's row", head, tt.unwants...)
			holds(t, "x/perturbation/t calc's change", change(t, page, "sheet/x/perturbation/t/go", "calc"), tt.want...)
		})
	}

	// A base that states nothing, and one a perturbation declines, whose
	// variant's sections are left in the archive, or which a gap
	// names.
	reg := moduleRegistry()
	reg.Flaws = append(reg.Flaws, registry.Flaw{Name: "dangling", Description: "A reference to nothing."})
	reg.Formats = []registry.Format{{Dir: "sheet", Description: "A sheet.", Type: registry.TypeName{Spelling: "m.Sheet", Path: "example.com/m.Sheet"}, Perturbations: []registry.Perturbation{
		{Name: "looped", Description: "Adds a cycle.", Gives: []string{"circular"}, Owned: true},
		{Name: "kept", Description: "Adds a number.", Keeps: []string{"dangling", "circular"}, Owned: true},
	}}}
	reg = consuming(reg, registry.TypeName{Spelling: "m.Sheet", Path: "example.com/m.Sheet"})
	files := module(map[string]string{
		"plain": "A number.\n-- in/sheet/A1 --\n1\n-- out/calc/go/outcome --\npassed\n-- perturbation/kept/go/in/sheet/B1 --\n1\n-- perturbation/kept/go/out/calc/go/outcome --\npassed\n-- perturbation/looped/go/in/sheet/A1 --\n=A1\n-- perturbation/looped/go/out/calc/go/outcome --\nfailed\n",
		// looped declines both bases: it neither gives nor keeps dangling.
		"orphan": "A dangling reference.\n-- in/sheet/A1 --\n=B9\n-- flaws --\ndangling\n-- out/calc/go/outcome --\nfailed\n-- perturbation/looped/go/out/calc/go/outcome --\nfailed\n",
		"gap":    "A dangling reference.\n-- in/sheet/A1 --\n=B9\n-- flaws --\ndangling\n-- gaps --\nperturbation/looped/go calc/go Waits on sheets#5.\n-- out/calc/go/outcome --\nfailed\n",
	})
	files[regPath(".")] = regIn(".", reg)
	g := gittest.New(t)
	c := revisions(t, g, module(nil), files)
	page := ok(t, g, "", "report", c[0], c[1])
	head, _ := matrixRow(t, page, "sheet", "sheet/plain/perturbation/looped/go")
	holds(t, "plain/perturbation/looped's row", head, `<span class="flaw given" title="A loop.">circular <span class="how">given</span></span>`)
	head, _ = matrixRow(t, page, "sheet", "sheet/plain/perturbation/kept/go")
	lacks(t, "plain/perturbation/kept's row", head, `class="flaw`)
	for _, c := range []string{"sheet/orphan/perturbation/looped/go", "sheet/gap/perturbation/looped/go"} {
		head, _ = matrixRow(t, page, "sheet", c)
		lacks(t, c+"'s row", head, `class="flaw`)
	}
}

// TestPageGaps: each gap is shown on the hypercase it marks, linked to
// its issue, and marks as a known gap a hypercase the run runs and judges
// failed, but not one whose test passed, a gap that is closed, which the
// page marks as one the run fails, as it marks one that panicked. A base's
// gap marks the base's hypercase, never a variant's, and a perturbation's gap,
// in its base's gaps, marks the perturbation's variant's hypercase.
func TestPageGaps(t *testing.T) {
	t.Parallel()
	g, a, b := sheets(t)
	page := ok(t, g, "step09", "report", a, b)
	_, hypercases := matrixRow(t, page, "sheet", "sheet/negative")
	lacks(t, "negative's evaluate", hypercases[1], "fails")
	holds(t, "negative's evaluate", hypercases[1], "known gap", `<div class="gap">A negative number is valid, and evaluates to itself. Waits on <a href="https://example.com/sheets/issues/3">sheets#3</a>.</div>`)
	holds(t, "negative's calc", hypercases[0], `class="hypercase s-empty"`, `<div class="gap">A negative number is valid. Waits on <a href="https://example.com/sheets/issues/3">sheets#3</a>.</div>`)
	lacks(t, "negative's calc", hypercases[0], "known gap")
	lacks(t, "negative's print", hypercases[3], "gap")
	_, hypercases = matrixRow(t, page, "sheet", "sheet/negative/variant/positive")
	holds(t, "negative/variant/positive's evaluate", hypercases[1], `class="hypercase s-passed"`)
	lacks(t, "negative/variant/positive's evaluate", hypercases[1], "known gap", "gap", "fails")
	holds(t, "negative/variant/positive's calc", hypercases[0], `class="hypercase s-panicked fails"`, `<span class="badge fails">fails</span>`)

	_, hypercases = matrixRow(t, page, "sheet", "sheet/twice/perturbation/looped/go")
	holds(t, "twice/perturbation/looped's print", hypercases[3], `class="hypercase s-passed fails"`, `<span class="badge fails">fails</span>`, `Waits on <a href="https://example.com/sheets/issues/7">sheets#7</a>.`)
	lacks(t, "twice/perturbation/looped's print", hypercases[3], "known gap")
	_, hypercases = matrixRow(t, page, "sheet", "sheet/twice")
	lacks(t, "twice's print", hypercases[3], "known gap", "gap")
	_, hypercases = matrixRow(t, page, "sheet", "sheet/twice/variant/cycle")
	lacks(t, "twice/variant/cycle's print", hypercases[3], "known gap", "gap")
}

// TestPageGapWithoutHypercase: a gap is shown on the hypercase it marks even
// where the hypercase, or its input, has no sections.
func TestPageGapWithoutHypercase(t *testing.T) {
	t.Parallel()
	g := gittest.New(t)
	c := revisions(t, g, module(nil), module(map[string]string{
		"x": "An input.\n-- in/sheet/A1 --\n1\n-- gaps --\nperturbation/doubled/go evaluate/go Waits on sheets#5.\n-- out/calc/go/outcome --\npassed\n",
	}))
	page := ok(t, g, "", "report", c[0], c[1])
	_, hypercases := matrixRow(t, page, "sheet", "sheet/x/perturbation/doubled/go")
	holds(t, "x/perturbation/doubled's evaluate", hypercases[1], `class="hypercase s-empty"`, `Waits on <a href="https://example.com/sheets/issues/5">sheets#5</a>.`)
	lacks(t, "x/perturbation/doubled's evaluate", hypercases[1], "known gap")
}

// TestPageLinks: text that matches a link pattern, in a gap or a
// description, links to the URL the pattern's template makes, through the
// patterns the registries record at b.
func TestPageLinks(t *testing.T) {
	t.Parallel()
	g, a, b := sheets(t)
	page := ok(t, g, "step09", "report", a, b)
	head, _ := matrixRow(t, page, "sheet", "sheet/negative")
	holds(t, "negative's description", head, `which <a href="https://example.com/sheets/issues/3">sheets#3</a> is about.`)
	holds(t, "calc's description", page, `<dd>Runs the calc command on the sheet; see <a href="https://example.com/sheets/issues/12">sheets#12</a>.<ul class="outputs">`,
		`title="Runs the calc command on the sheet; see sheets#12."`)
	// a's registries link to another URL.
	lacks(t, "the page", page, "old.example.com")
	// The report from b to a links through a's.
	back := ok(t, g, "step09", "report", b, a)
	holds(t, "the page from b to a", back, `<a href="https://old.example.com/3">sheets#3</a>`)
}

// TestPageTwoTrackers: with a pattern for each of two issue trackers, text
// naming an issue in either links to it in its own tracker, in gaps
// and descriptions alike, and text that matches neither pattern links
// nowhere.
func TestPageTwoTrackers(t *testing.T) {
	t.Parallel()
	reg := moduleRegistry()
	reg.IssueLinks = []registry.IssueLink{
		{Pattern: `sheets#(\d+)`, URL: "https://example.com/sheets/issues/$1"},
		{Pattern: `calc-lib#(\d+)`, URL: "https://example.com/calc-lib/pull/$1"},
	}
	reg.Suites[0].Description = "Runs calc, which calc-lib#2 changes."
	files := module(map[string]string{
		"x": "Waits on sheets#1 and calc-lib#2, and not on other#3.\n-- in/sheet/A1 --\n1\n" +
			"-- gaps --\ncalc/go Waits on calc-lib#4.\nevaluate/go Waits on sheets#5, not other#6.\n" +
			"-- out/calc/go/outcome --\npassed\n-- out/evaluate/go/outcome --\npassed\n",
	})
	files[regPath(".")] = regIn(".", reg)
	g := gittest.New(t)
	c := revisions(t, g, module(nil), files)
	page := ok(t, g, "", "report", c[0], c[1])
	head, hypercases := matrixRow(t, page, "sheet", "sheet/x")
	holds(t, "x's description", head, `Waits on <a href="https://example.com/sheets/issues/1">sheets#1</a> and <a href="https://example.com/calc-lib/pull/2">calc-lib#2</a>, and not on other#3.`)
	holds(t, "x's calc", hypercases[0], `<div class="gap">Waits on <a href="https://example.com/calc-lib/pull/4">calc-lib#4</a>.</div>`)
	holds(t, "x's evaluate", hypercases[1], `<div class="gap">Waits on <a href="https://example.com/sheets/issues/5">sheets#5</a>, not other#6.</div>`)
	holds(t, "calc's description", page, `<dt>calc/go</dt><dd>Runs calc, which <a href="https://example.com/calc-lib/pull/2">calc-lib#2</a> changes.</dd>`)
	for _, m := range regexp.MustCompile(`<a href="([^"]*)">([^<]*)</a>`).FindAllStringSubmatch(page, -1) {
		if strings.HasPrefix(m[2], "other#") {
			t.Errorf("%s links to %s, and matches no pattern", m[2], m[1])
		}
	}
}

// TestPageBadLink: a link pattern at b that isn't a regular expression is
// one problem at b, naming every registry that gives it, each once, and
// links nothing, while the report still links through the patterns that
// are.
func TestPageBadLink(t *testing.T) {
	t.Parallel()
	reg := moduleRegistry()
	reg.IssueLinks = []registry.IssueLink{
		{Pattern: `sheets#(\d+)`, URL: "https://example.com/sheets/issues/$1"},
		{Pattern: `calc-lib#(\d+`, URL: "https://example.com/calc-lib/pull/$1"},
	}
	other := registry.Registry{Update: mUpdate, IssueLinks: reg.IssueLinks[1:]}
	files := module(map[string]string{
		"x": "Waits on sheets#1 and calc-lib#(2.\n-- in/sheet/A1 --\n1\n-- out/calc/go/outcome --\npassed\n",
	})
	files[regPath(".")] = regIn(".", reg)
	files["pkg/x_test.go"] = "package pkg\n"
	files[regPath("pkg")] = regIn(".", other)
	g := gittest.New(t)
	c := revisions(t, g, module(nil), files)
	page := ok(t, g, "", "report", c[0], c[1])
	ps := section(t, page, `<section id="problems">`, "</section>")
	holds(t, "the problems", ps, `<h2>Problems <span class="count">1</span></h2>`, `<h3>At <span class="rev">`+c[1]+`</span></h3>`,
		"<li>testdata/hypercase/go/_top/registry.json and testdata/hypercase/go/pkg/registry.json give the issue link pattern &#34;calc-lib#(\\\\d&#43;&#34;, which is not a regular expression (error parsing regexp: missing closing ): `calc-lib#(\\d&#43;`), so the report links no text through it.</li>")
	head, _ := matrixRow(t, page, "sheet", "sheet/x")
	holds(t, "x's description", head, `Waits on <a href="https://example.com/sheets/issues/1">sheets#1</a> and calc-lib#(2.`)
	if back := ok(t, g, "", "report", c[1], c[0]); strings.Contains(back, `<section id="problems">`) {
		t.Errorf("the report from b to a lists a problem, and a's registries give no pattern:\n%s", section(t, back, `<section id="problems">`, "</section>"))
	}

	// One registry that gives the pattern twice, with two URLs, is named
	// once, in a problem of its own.
	reg.IssueLinks = append(reg.IssueLinks, registry.IssueLink{Pattern: `calc-lib#(\d+`, URL: "https://example.com/calc-lib/issues/$1"})
	files = module(map[string]string{"x": "An input.\n-- in/sheet/A1 --\n1\n-- out/calc/go/outcome --\npassed\n"})
	files[regPath(".")] = regIn(".", reg)
	g = gittest.New(t)
	c = revisions(t, g, module(nil), files)
	ps = section(t, ok(t, g, "", "report", c[0], c[1]), `<section id="problems">`, "</section>")
	holds(t, "the problems", ps, `<h2>Problems <span class="count">1</span></h2>`,
		"<li>testdata/hypercase/go/_top/registry.json gives the issue link pattern &#34;calc-lib#(\\\\d&#43;&#34;, which is not a regular expression (error parsing regexp: missing closing ): `calc-lib#(\\d&#43;`), so the report links no text through it.</li>")
}
