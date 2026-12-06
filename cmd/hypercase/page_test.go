package main

import (
	"regexp"
	"slices"
	"strings"
	"testing"

	"github.com/sdboyer/hypercase/internal/gittest"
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

// matrixRow returns the head of a case's row in a corpus's matrix, and
// its cells, one per column.
func matrixRow(t *testing.T, page, corpus, name string) (head string, cells []string) {
	t.Helper()
	m := section(t, page, `<section class="matrix" id="corpus-`+corpus+`">`, "</section>")
	row := section(t, m, `<th scope="row"><span class="case">`+name+`</span>`, "</tr>")
	parts := strings.Split(row, "<td ")
	return parts[0], parts[1:]
}

// change returns a cell's entry in the ranked changes.
func change(t *testing.T, page, name, column string) string {
	t.Helper()
	changes := section(t, page, `<section id="changes">`, "</section>")
	start := `<span class="case">` + name + `</span> <span class="col">` + column + `</span>`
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

// TestPage: without -text, the report is one HTML page on stdout, which
// loads nothing.
func TestPage(t *testing.T) {
	t.Parallel()
	g, a, b := sheets(t)
	page := ok(t, g, "step09", "report", a, b)
	if !strings.HasPrefix(page, "<!doctype html>\n") || !strings.HasSuffix(page, "</html>\n") {
		t.Errorf("the page is not one HTML document:\n%s", page)
	}
	lacks(t, "the page", page, "<script", "<link", "<img", "<iframe", "<object", "<embed", " src=", "@import", "url(")
	for _, m := range regexp.MustCompile(`href="([^"]*)"`).FindAllStringSubmatch(page, -1) {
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
// columns, its cases, and each cell's outcome, with the cells that changed
// marked by how. A case only at a is not in it.
func TestPageMatrix(t *testing.T) {
	t.Parallel()
	g, a, b := sheets(t)
	page := ok(t, g, "step09", "report", a, b)
	m := section(t, page, `<section class="matrix" id="corpus-sheet">`, "</section>")
	var cols []string
	for _, c := range regexp.MustCompile(`<th scope="col"[^>]*>([^<]*)</th>`).FindAllStringSubmatch(m, -1) {
		cols = append(cols, c[1])
	}
	if want := []string{"case", "calc", "evaluate", "format", "parse", "resolve"}; !slices.Equal(cols, want) {
		t.Errorf("the matrix's columns are %q, want %q", cols, want)
	}
	var rows []string
	for _, r := range regexp.MustCompile(`<th scope="row"><span class="case">([^<]*)</span>`).FindAllStringSubmatch(m, -1) {
		rows = append(rows, r[1])
	}
	want := []string{"sheet/div", "sheet/loop", "sheet/negative", "sheet/negative/variant/positive", "sheet/ratio", "sheet/twice", "sheet/twice/variant/cycle", "sheet/twice/perturbation/looped"}
	if !slices.Equal(rows, want) {
		t.Errorf("the matrix's rows are %q, want %q", rows, want)
	}

	_, cells := matrixRow(t, page, "sheet", "sheet/loop")
	holds(t, "loop's calc", cells[0], `class="cell s-rejected bytes-changed"`, "rejected S201")
	holds(t, "loop's evaluate", cells[1], `class="cell s-stopped"`, "stopped resolve")
	_, cells = matrixRow(t, page, "sheet", "sheet/div")
	holds(t, "div's evaluate", cells[1], `class="cell s-accepted outcome-changed"`, "accepted div-zero")
	holds(t, "div's format", cells[2], `class="cell s-empty"`)
	_, cells = matrixRow(t, page, "sheet", "sheet/ratio")
	holds(t, "ratio's parse", cells[3], `class="cell s-accepted appeared"`)
	_, cells = matrixRow(t, page, "sheet", "sheet/twice")
	lacks(t, "twice's calc", cells[0], "changed", "appeared")
	lacks(t, "the matrix", m, "sheet/blank")
	holds(t, "the matrix", m, `<p class="desc">A sheet: one file per cell, under sheet/, named for the cell.</p>`)

	dl := section(t, page, `<section class="corpus" id="describe-sheet">`, "</section>")
	holds(t, "the columns' descriptions", dl, "<dt>parse</dt><dd>Parses every cell.<ul class=\"outputs\">")
}

// TestPageProperties: each case's stated properties are shown beside it,
// in the matrix and in the changes, each with its description. A variant
// states its own.
func TestPageProperties(t *testing.T) {
	t.Parallel()
	g, a, b := sheets(t)
	page := ok(t, g, "step09", "report", a, b)
	const circular = `<span class="prop" title="Some cell&#39;s formula refers back to itself, directly or through other cells.">circular</span>`
	head, _ := matrixRow(t, page, "sheet", "sheet/loop")
	holds(t, "loop's row", head, circular)
	head, _ = matrixRow(t, page, "sheet", "sheet/twice/variant/cycle")
	holds(t, "twice/variant/cycle's row", head, circular)
	head, _ = matrixRow(t, page, "sheet", "sheet/twice")
	lacks(t, "twice's row", head, `class="prop"`)
	holds(t, "loop calc's change", change(t, page, "sheet/loop", "calc"), circular)
	lacks(t, "div calc's change", change(t, page, "sheet/div", "calc"), `class="prop"`)
}

// TestPagePerturbationProperties: a perturbation's variant states what the
// registries say its perturbation gives, and each property the perturbation
// keeps that its base states, each marked as given or kept. A base states
// its own properties and a hand-written variant its own, none of the
// base's. A perturbation declines a base that states a property it neither
// gives nor keeps, and the variant's sections left in the archive state
// nothing.
func TestPagePerturbationProperties(t *testing.T) {
	t.Parallel()
	const archive = "A dangling reference.\n-- in/sheet/A1 --\n=B9\n-- properties --\ndangling\n-- out/calc/outcome --\nrejected\n" +
		"-- variant/v/about --\nA1 refers to itself instead.\n-- variant/v/in/sheet/A1 --\n=A1\n-- variant/v/properties --\ncircular\n-- variant/v/out/calc/outcome --\nrejected\n" +
		"-- perturbation/t/in/sheet/A1 --\n=A1\n-- perturbation/t/in/sheet/B1 --\n=B9\n-- perturbation/t/out/calc/outcome --\nrejected\n"
	const (
		dangling = `<span class="prop" title="A reference to nothing.">dangling</span>`
		circular = `<span class="prop" title="A loop.">circular</span>`
		given    = `<span class="prop given" title="A loop.">circular <span class="how">given</span></span>`
		kept     = `<span class="prop kept" title="A reference to nothing.">dangling <span class="how">kept</span></span>`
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
			reg.Properties = append(reg.Properties,
				registry.Property{Name: "dangling", Description: "A reference to nothing."},
				registry.Property{Name: "orphan", Description: "A cell nothing refers to."})
			reg.Types = []registry.Type{{Dir: "sheet", Description: "A sheet.", GoType: "example.com/m.Sheet", Perturbations: []registry.Perturbation{
				{Name: "t", Description: "Makes A1 refer to itself.", Gives: []string{"circular"}, Keeps: tt.keeps, Owned: true},
			}}}
			files := module(map[string]string{"x": archive})
			files["testdata/hypercase.json"] = string(reg.Marshal())
			g := gittest.New(t)
			c := revisions(t, g, module(nil), files)
			page := ok(t, g, "", "report", c[0], c[1])
			head, _ := matrixRow(t, page, "sheet", "sheet/x")
			holds(t, "x's row", head, dangling)
			lacks(t, "x's row", head, "circular")
			head, _ = matrixRow(t, page, "sheet", "sheet/x/variant/v")
			holds(t, "x/variant/v's row", head, circular)
			lacks(t, "x/variant/v's row", head, "dangling")
			head, _ = matrixRow(t, page, "sheet", "sheet/x/perturbation/t")
			holds(t, "x/perturbation/t's row", head, tt.want...)
			lacks(t, "x/perturbation/t's row", head, tt.unwants...)
			holds(t, "x/perturbation/t calc's change", change(t, page, "sheet/x/perturbation/t", "calc"), tt.want...)
		})
	}

	// A base that states nothing, and one a perturbation declines, whose
	// variant's sections are left in the archive, or which a gaps line
	// names.
	reg := moduleRegistry()
	reg.Properties = append(reg.Properties, registry.Property{Name: "dangling", Description: "A reference to nothing."})
	reg.Types = []registry.Type{{Dir: "sheet", Description: "A sheet.", GoType: "example.com/m.Sheet", Perturbations: []registry.Perturbation{
		{Name: "looped", Description: "Adds a cycle.", Gives: []string{"circular"}, Owned: true},
		{Name: "kept", Description: "Adds a number.", Keeps: []string{"dangling", "circular"}, Owned: true},
	}}}
	files := module(map[string]string{
		"plain": "A number.\n-- in/sheet/A1 --\n1\n-- out/calc/outcome --\naccepted\n-- perturbation/kept/in/sheet/B1 --\n1\n-- perturbation/kept/out/calc/outcome --\naccepted\n-- perturbation/looped/in/sheet/A1 --\n=A1\n-- perturbation/looped/out/calc/outcome --\nrejected\n",
		// looped declines both bases: it neither gives nor keeps dangling.
		"orphan": "A dangling reference.\n-- in/sheet/A1 --\n=B9\n-- properties --\ndangling\n-- out/calc/outcome --\nrejected\n-- perturbation/looped/out/calc/outcome --\nrejected\n",
		"gap":    "A dangling reference.\n-- in/sheet/A1 --\n=B9\n-- properties --\ndangling\n-- gaps --\nperturbation/looped calc Waits on sheets#5.\n-- out/calc/outcome --\nrejected\n",
	})
	files["testdata/hypercase.json"] = string(reg.Marshal())
	g := gittest.New(t)
	c := revisions(t, g, module(nil), files)
	page := ok(t, g, "", "report", c[0], c[1])
	head, _ := matrixRow(t, page, "sheet", "sheet/plain/perturbation/looped")
	holds(t, "plain/perturbation/looped's row", head, `<span class="prop given" title="A loop.">circular <span class="how">given</span></span>`)
	head, _ = matrixRow(t, page, "sheet", "sheet/plain/perturbation/kept")
	lacks(t, "plain/perturbation/kept's row", head, `class="prop`)
	for _, c := range []string{"sheet/orphan/perturbation/looped", "sheet/gap/perturbation/looped"} {
		head, _ = matrixRow(t, page, "sheet", c)
		lacks(t, c+"'s row", head, `class="prop`)
	}
}

// TestPageGaps: each gaps line is shown on the cell it marks, linked to
// its issue, and marks a cell that exists frozen. A base's line marks the
// base's cell, never a variant's, and a perturbation's line, in its base's
// gaps, marks the perturbation's variant's cell.
func TestPageGaps(t *testing.T) {
	t.Parallel()
	g, a, b := sheets(t)
	page := ok(t, g, "step09", "report", a, b)
	_, cells := matrixRow(t, page, "sheet", "sheet/negative")
	holds(t, "negative's evaluate", cells[1], "frozen", `<div class="gap">A negative number is valid, and evaluates to itself. Waits on <a href="https://example.com/sheets/issues/3">sheets#3</a>.</div>`)
	holds(t, "negative's calc", cells[0], `class="cell s-empty"`, `<div class="gap">A negative number is valid. Waits on <a href="https://example.com/sheets/issues/3">sheets#3</a>.</div>`)
	lacks(t, "negative's calc", cells[0], "frozen")
	lacks(t, "negative's format", cells[2], "gap")
	_, cells = matrixRow(t, page, "sheet", "sheet/negative/variant/positive")
	holds(t, "negative/variant/positive's evaluate", cells[1], `class="cell s-accepted"`)
	lacks(t, "negative/variant/positive's evaluate", cells[1], "frozen", "gap")

	_, cells = matrixRow(t, page, "sheet", "sheet/twice/perturbation/looped")
	holds(t, "twice/perturbation/looped's format", cells[2], "frozen", `Waits on <a href="https://example.com/sheets/issues/7">sheets#7</a>.`)
	_, cells = matrixRow(t, page, "sheet", "sheet/twice")
	lacks(t, "twice's format", cells[2], "frozen", "gap")
	_, cells = matrixRow(t, page, "sheet", "sheet/twice/variant/cycle")
	lacks(t, "twice/variant/cycle's format", cells[2], "frozen", "gap")
}

// TestPageGapWithoutCell: a gaps line is shown on the cell it marks even
// where the cell, or its case, has no sections.
func TestPageGapWithoutCell(t *testing.T) {
	t.Parallel()
	g := gittest.New(t)
	c := revisions(t, g, module(nil), module(map[string]string{
		"x": "A case.\n-- in/sheet/A1 --\n1\n-- gaps --\nperturbation/doubled evaluate Waits on sheets#5.\n-- out/calc/outcome --\naccepted\n",
	}))
	page := ok(t, g, "", "report", c[0], c[1])
	_, cells := matrixRow(t, page, "sheet", "sheet/x/perturbation/doubled")
	holds(t, "x/perturbation/doubled's evaluate", cells[1], `class="cell s-empty"`, `Waits on <a href="https://example.com/sheets/issues/5">sheets#5</a>.`)
	lacks(t, "x/perturbation/doubled's evaluate", cells[1], "frozen")
}

// TestPageLinks: text that matches a link pattern, in a gaps line or a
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
// naming an issue in either links to it in its own tracker, in gaps lines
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
			"-- gaps --\ncalc Waits on calc-lib#4.\nevaluate Waits on sheets#5, not other#6.\n" +
			"-- out/calc/outcome --\naccepted\n-- out/evaluate/outcome --\naccepted\n",
	})
	files["testdata/hypercase.json"] = string(reg.Marshal())
	g := gittest.New(t)
	c := revisions(t, g, module(nil), files)
	page := ok(t, g, "", "report", c[0], c[1])
	head, cells := matrixRow(t, page, "sheet", "sheet/x")
	holds(t, "x's description", head, `Waits on <a href="https://example.com/sheets/issues/1">sheets#1</a> and <a href="https://example.com/calc-lib/pull/2">calc-lib#2</a>, and not on other#3.`)
	holds(t, "x's calc", cells[0], `<div class="gap">Waits on <a href="https://example.com/calc-lib/pull/4">calc-lib#4</a>.</div>`)
	holds(t, "x's evaluate", cells[1], `<div class="gap">Waits on <a href="https://example.com/sheets/issues/5">sheets#5</a>, not other#6.</div>`)
	holds(t, "calc's description", page, `<dt>calc</dt><dd>Runs calc, which <a href="https://example.com/calc-lib/pull/2">calc-lib#2</a> changes.</dd>`)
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
	other := registry.Registry{UpdateVar: "M_UPDATE_GOLDEN", CorpusRoot: ".", IssueLinks: reg.IssueLinks[1:]}
	files := module(map[string]string{
		"x": "Waits on sheets#1 and calc-lib#(2.\n-- in/sheet/A1 --\n1\n-- out/calc/outcome --\naccepted\n",
	})
	files["testdata/hypercase.json"] = string(reg.Marshal())
	files["pkg/testdata/hypercase.json"] = string(other.Marshal())
	g := gittest.New(t)
	c := revisions(t, g, module(nil), files)
	page := ok(t, g, "", "report", c[0], c[1])
	ps := section(t, page, `<section id="problems">`, "</section>")
	holds(t, "the problems", ps, `<h2>Problems <span class="count">1</span></h2>`, `<h3>At <span class="rev">`+c[1]+`</span></h3>`,
		"<li>testdata/hypercase.json and pkg/testdata/hypercase.json give the issue link pattern &#34;calc-lib#(\\\\d&#43;&#34;, which is not a regular expression (error parsing regexp: missing closing ): `calc-lib#(\\d&#43;`), so the report links no text through it.</li>")
	head, _ := matrixRow(t, page, "sheet", "sheet/x")
	holds(t, "x's description", head, `Waits on <a href="https://example.com/sheets/issues/1">sheets#1</a> and calc-lib#(2.`)
	if back := ok(t, g, "", "report", c[1], c[0]); strings.Contains(back, `<section id="problems">`) {
		t.Errorf("the report from b to a lists a problem, and a's registries give no pattern:\n%s", section(t, back, `<section id="problems">`, "</section>"))
	}

	// One registry that gives the pattern twice, with two URLs, is named
	// once, in a problem of its own.
	reg.IssueLinks = append(reg.IssueLinks, registry.IssueLink{Pattern: `calc-lib#(\d+`, URL: "https://example.com/calc-lib/issues/$1"})
	files = module(map[string]string{"x": "A case.\n-- in/sheet/A1 --\n1\n-- out/calc/outcome --\naccepted\n"})
	files["testdata/hypercase.json"] = string(reg.Marshal())
	g = gittest.New(t)
	c = revisions(t, g, module(nil), files)
	ps = section(t, ok(t, g, "", "report", c[0], c[1]), `<section id="problems">`, "</section>")
	holds(t, "the problems", ps, `<h2>Problems <span class="count">1</span></h2>`,
		"<li>testdata/hypercase.json gives the issue link pattern &#34;calc-lib#(\\\\d&#43;&#34;, which is not a regular expression (error parsing regexp: missing closing ): `calc-lib#(\\d&#43;`), so the report links no text through it.</li>")
}
