package main

import (
	"fmt"
	"slices"
	"strings"
	"testing"

	"github.com/sdboyer/hypercase/internal/gittest"
	"github.com/sdboyer/hypercase/internal/registry"
)

// findingsModule returns a module as module does, with a registry listing
// the checks given, and the findings files given, by check name, in the
// checks/ of the harness directory of the package at the module root.
func findingsModule(checks []registry.Check, findings map[string]string) map[string]string {
	reg := moduleRegistry()
	reg.Checks = checks
	files := module(nil)
	files[regPath(".")] = regIn(".", reg)
	for name, data := range findings {
		files["testdata/hypercase/go/_top/checks/"+name+".txt"] = data
	}
	return files
}

// TestFindingsGenerated: over every pair of sets drawn from three findings,
// each the findings of one check at A and at B, the report lists, under
// findings changed, each check whose findings differ, by package and
// check, with the findings only at A marked -, then those only at B
// marked +, each in order, and with the check's description on the page;
// and no check whose findings are the same.
func TestFindingsGenerated(t *testing.T) {
	t.Parallel()
	all := []string{"A1 counts 1", "B1 counts 2", "C1 counts 3"}
	var sets [][]string
	for mask := range 1 << len(all) {
		var s []string
		for i, f := range all {
			if mask&(1<<i) != 0 {
				s = append(s, f)
			}
		}
		sets = append(sets, s)
	}
	file := func(s []string) string {
		if len(s) == 0 {
			return ""
		}
		return strings.Join(s, "\n") + "\n"
	}
	type pair struct {
		name string
		a, b []string
	}
	var pairs []pair
	for i, a := range sets {
		for j, b := range sets {
			pairs = append(pairs, pair{fmt.Sprintf("c-%d-%d", i, j), a, b})
		}
	}
	var checks []registry.Check
	files := [2]map[string]string{{}, {}}
	for _, p := range pairs {
		checks = append(checks, registry.Check{Name: p.name, Description: "Counts, as " + p.name + " does."})
		files[0][p.name], files[1][p.name] = file(p.a), file(p.b)
	}
	g := gittest.New(t)
	c := revisions(t, g, findingsModule(checks, files[0]), findingsModule(checks, files[1]))
	var want strings.Builder
	for _, p := range pairs {
		var lines []string
		for _, f := range p.a {
			if !slices.Contains(p.b, f) {
				lines = append(lines, "    - "+f)
			}
		}
		for _, f := range p.b {
			if !slices.Contains(p.a, f) {
				lines = append(lines, "    + "+f)
			}
		}
		if len(lines) > 0 {
			want.WriteString("  . " + p.name + "\n" + strings.Join(lines, "\n") + "\n")
		}
	}
	text := ok(t, g, "", "report", "--format", "text", c[0], c[1])
	if w := "findings changed\n" + want.String(); text != w {
		t.Errorf("got:\n%s\nwant:\n%s", text, w)
	}
	page := ok(t, g, "", "report", c[0], c[1])
	findings := section(t, page, `<h3 class="rank findings-changed">`, "</ul>")
	holds(t, "the findings", findings, `<span class="pkg">.</span> <span class="check">c-0-7</span>: Counts, as c-0-7 does.</div>`+"\n"+
		`<pre class="findings"><span class="add">&#43; A1 counts 1</span><span class="add">&#43; B1 counts 2</span><span class="add">&#43; C1 counts 3</span></pre>`)
	lacks(t, "the findings", findings, `<span class="check">c-0-0</span>`)
	holds(t, "the findings", findings, `<span class="check">c-1-2</span>: Counts, as c-1-2 does.</div>`+"\n"+
		`<pre class="findings"><span class="del">- A1 counts 1</span><span class="add">&#43; B1 counts 2</span></pre>`)
	lacks(t, "the findings", findings, `<span class="check">c-7-7</span>`)
}

// TestFindingsProblems: what the report can't read of a revision's findings
// is a problem there, and the check shows no change: a check the registry
// lists with no findings file, one whose findings file's name names a
// directory, and a findings file not as an update writes it, out of order,
// with a line twice or empty, or with no final newline. Each other file in
// the package's checks/, the findings of no check the registry lists, is a
// problem too, left out. A revision's
// problems are listed by path. Two packages' checks of one name stay
// apart, and a check that only A's registry lists shows A's description. A
// finding with a carriage return is shown quoted, as a diff shows a line.
func TestFindingsProblems(t *testing.T) {
	t.Parallel()
	check := func(name string) registry.Check {
		return registry.Check{Name: name, Description: "Checks " + name + "."}
	}
	bad := map[string]string{
		"unsorted":   "b\na\n",
		"repeated":   "a\na\n",
		"empty-line": "a\n\nb\n",
		"no-newline": "a",
	}
	whys := map[string]string{
		"unsorted":   "line 2 sorts before line 1",
		"repeated":   "line 2 repeats line 1",
		"empty-line": "line 2 is empty",
		"no-newline": "its last line has no newline",
	}
	var badChecks []registry.Check
	for name := range bad {
		badChecks = append(badChecks, check(name))
	}
	a := findingsModule(append([]registry.Check{check("missing"), check("dir"), check("cr"), check("gone"), check("shared")}, badChecks...),
		map[string]string{"cr": "", "gone": "x\n", "shared": "root\n"})
	b := findingsModule(append([]registry.Check{check("missing"), check("dir"), check("cr"), check("shared")}, badChecks...),
		map[string]string{"cr": "a\rb\n", "shared": "root\nroot 2\n", "orphan": "o\n"})
	// A directory where dir's findings file would be.
	a["testdata/hypercase/go/_top/checks/dir.txt/x"], b["testdata/hypercase/go/_top/checks/dir.txt/x"] = "x\n", "y\n"
	for name, data := range bad {
		a["testdata/hypercase/go/_top/checks/"+name+".txt"] = data
		b["testdata/hypercase/go/_top/checks/"+name+".txt"] = "z\n" // a change the report can't show
	}
	b["testdata/hypercase/go/_top/checks/README"] = "Not findings.\n"
	// Another package, with a check of one name, and its findings changed.
	pkg := moduleRegistry()
	pkg.RootPackage = false
	pkg.Suites = nil
	pkg.Checks = []registry.Check{check("shared")}
	for i, files := range []map[string]string{a, b} {
		files["p/x_test.go"] = "package p\n"
		files[regPath("p")] = regIn(".", pkg)
		files["testdata/hypercase/go/p/checks/shared.txt"] = []string{"p\n", "p\np 2\n"}[i]
	}
	g := gittest.New(t)
	c := revisions(t, g, a, b)
	text := ok(t, g, "", "report", "--format", "text", c[0], c[1])

	const missing = "testdata/hypercase/go/_top/registry.json lists the corpus check missing, and the package has no findings file for it, which an update writes for each check it lists. So the report shows no change in its findings here."
	const orphan = "the file is the findings of no corpus check testdata/hypercase/go/_top/registry.json lists, so the report leaves it out."
	const dir = "testdata/hypercase/go/_top/registry.json lists the corpus check dir, and this isn't a regular file, as the findings file an update writes for it is. So the report shows no change in its findings here."
	problems := [2][][2]string{
		{{"testdata/hypercase/go/_top/checks/missing.txt", missing}, {"testdata/hypercase/go/_top/checks/dir.txt", dir}},
		{{"testdata/hypercase/go/_top/checks/missing.txt", missing}, {"testdata/hypercase/go/_top/checks/dir.txt", dir}, {"testdata/hypercase/go/_top/checks/orphan.txt", orphan}, {"testdata/hypercase/go/_top/checks/README", orphan}},
	}
	for name := range bad {
		problems[0] = append(problems[0], [2]string{"testdata/hypercase/go/_top/checks/" + name + ".txt", "the findings file isn't as an update writes it: " + whys[name] + ". So the report shows no change in the check's findings here."})
	}
	var want strings.Builder
	want.WriteString("problems\n")
	for _, i := range []int{1, 0} {
		slices.SortFunc(problems[i], func(x, y [2]string) int { return strings.Compare(x[0], y[0]) })
		want.WriteString("  at " + c[i] + "\n")
		for _, p := range problems[i] {
			want.WriteString("    " + p[0] + ": " + p[1] + "\n")
		}
	}
	want.WriteString("findings changed\n" +
		"  . cr\n    + \"a\\rb\"\n" +
		"  . gone\n    - x\n" +
		"  . shared\n    + root 2\n" +
		"  p shared\n    + p 2\n")
	if text != want.String() {
		t.Errorf("got:\n%s\nwant:\n%s", text, want.String())
	}
	page := ok(t, g, "", "report", c[0], c[1])
	holds(t, "the findings", section(t, page, `<h3 class="rank findings-changed">`, "</ul>"),
		`<span class="pkg">.</span> <span class="check">gone</span>: Checks gone.</div>`,
		`<span class="pkg">.</span> <span class="check">cr</span>: Checks cr.</div>`+"\n"+`<pre class="findings"><span class="add">&#43; &#34;a\rb&#34;</span></pre>`)
}
