package main

import (
	"fmt"
	"html"
	"maps"
	"os"
	"path/filepath"
	"regexp"
	"strings"
	"testing"

	"github.com/sdboyer/hypercase/internal/gittest"
	"github.com/sdboyer/hypercase/internal/lang"
	"github.com/sdboyer/hypercase/internal/registry"
	"github.com/sdboyer/hypercase/internal/view"
)

// TestObjectStore: the report reads both revisions from the repository's
// object store, never the working tree. A working tree that holds other
// archives and registries, or none, changes nothing.
func TestObjectStore(t *testing.T) {
	t.Parallel()
	g, a, b := sheets(t)
	want := ok(t, g, "step09", "report", "--format", "text", a, b)
	g.Write(map[string]string{
		sheetDir + "loop.txtar":              "Rewritten.\n-- out/calc/go/outcome --\npanicked\n",
		sheetDir + "new.txtar":               "Uncommitted.\n-- out/calc/go/outcome --\npassed\n",
		"step09/testdata/hypercase.json":     `{"format": 99}`,
		"step09/cli/testdata/hypercase.json": "not json",
	})
	g.Remove(sheetDir+"div.txtar", "step09/format")
	if got := ok(t, g, "step09", "report", "--format", "text", a, b); got != want {
		t.Errorf("with the working tree changed, the report is:\n%s\nwant:\n%s", got, want)
	}
	// HEAD is b, whatever the working tree holds.
	if got := ok(t, g, "step09", "report", "--format", "text", a, "HEAD"); got != want {
		t.Errorf("to HEAD, the report is:\n%s\nwant:\n%s", got, want)
	}
}

// TestRoot: --root names the corpus root relative to the current directory.
// Without it, the corpus root is found as a test finds it: the one that
// the registry of the package in the current directory records, or else
// the module root.
func TestRoot(t *testing.T) {
	t.Parallel()
	g, a, b := sheets(t)
	want := ok(t, g, "step09", "report", "--format", "text", a, b)
	for _, tt := range []struct{ dir, root string }{
		{"", "step09"},
		{"step09", ""},
		{"step09", "."},
		{"step09/cli", ""},
		{"step09/format", ".."},
	} {
		args := []string{"report", "--format", "text"}
		if tt.root != "" {
			args = append(args, "--root", tt.root)
		}
		if got := ok(t, g, tt.dir, append(args, a, b)...); got != want {
			t.Errorf("in %q with --root %q, the report is:\n%s\nwant:\n%s", tt.dir, tt.root, got, want)
		}
	}
	// The module root holds no registry over itself.
	if err := os.MkdirAll(filepath.Join(g.Dir, "docs"), 0o755); err != nil {
		t.Fatal(err)
	}
	for _, dir := range []string{"", "docs"} {
		fails(t, g, dir, 1, []string{"report", a, b}, "no registry records the corpus root ., at "+a+" or at "+b+".")
	}
	fails(t, g, "step09", 1, []string{"report", "--root", "cli", a, b}, "no registry records the corpus root step09/cli,")
	fails(t, g, "step09", 1, []string{"report", "--root", g.Dir, a, b}, "is an absolute path. Name the corpus root relative to the current directory")
	fails(t, g, "step09", 1, []string{"report", "--root", "../..", a, b}, "--root ../.. is outside the repository")
}

// TestNestedModule: a module below the top of the repository has its own
// module root, which its registries' corpus roots are relative to.
func TestNestedModule(t *testing.T) {
	t.Parallel()
	g := gittest.New(t)
	arch := map[string]string{"x": "An input.\n-- out/calc/go/outcome --\npassed\n"}
	nest := func(files map[string]string) map[string]string {
		out := map[string]string{"go.mod": "module example.com/top\n\ngo 1.27\n"}
		for p, data := range files {
			out["tools/"+p] = data
		}
		return out
	}
	c := revisions(t, g, nest(module(nil)), nest(module(arch)))
	want := "appeared\n  sheet/x calc/go: passed\n"
	for _, tt := range []struct{ dir, root string }{{"tools", ""}, {"", "tools"}, {"tools/testdata", ".."}} {
		args := []string{"report", "--format", "text"}
		if tt.root != "" {
			args = append(args, "--root", tt.root)
		}
		if got := ok(t, g, tt.dir, append(args, c[0], c[1])...); got != want {
			t.Errorf("in %q with --root %q, the report is:\n%s\nwant:\n%s", tt.dir, tt.root, got, want)
		}
	}
	// From the top, the module root is the top's, and its corpus has no
	// registry.
	fails(t, g, "", 1, []string{"report", c[0], c[1]}, "no registry records the corpus root .,")
}

// TestSkippedDirectory: a directory the readers' walk doesn't go into is
// no package's, so a registry file there is none the report or the view
// reads. Run there, they refuse it, saying why, as strip does. With no
// registry file there, the report shows the module-root corpus, as from
// any directory with no registry.
func TestSkippedDirectory(t *testing.T) {
	t.Parallel()
	g := gittest.New(t)
	stray := moduleRegistry()
	stray.CorpusRoot = mustRoot("elsewhere")
	files := module(map[string]string{"x": "An input.\n-- out/calc/go/outcome --\npassed\n"})
	files[".x/testdata/hypercase.json"] = regAt(".x", stray)
	files["testdata/p/testdata/hypercase.json"] = regAt("testdata/p", stray)
	c := revisions(t, g, module(nil), files)
	for _, dir := range []string{".x", "testdata/p"} {
		skips := map[string]string{
			".x":         "hypercase reads no registry in .x: it skips each directory whose name starts with .",
			"testdata/p": "hypercase reads no registry in testdata, or in testdata/p below it: it skips each directory named testdata",
		}[dir]
		refused := "hypercase %s: " + skips + ", so the current directory is no package's, and " + dir + "/testdata/hypercase.json at %s is no registry a run writes or the %s reads.\nName the corpus root with --root, relative to the current directory, or run the %s from the directory of a package that registers it.\n"
		fails(t, g, dir, 1, []string{"report", c[0], c[1]}, fmt.Sprintf(refused, "report", c[1], "report", "report"))
		fails(t, g, dir, 1, []string{"view"}, fmt.Sprintf(refused, "view", "the working tree", "view", "view"))
	}
	// A skipped directory with no registry file, or with a directory named
	// as one, is like any other with no registry: the report shows the
	// module-root corpus.
	g = gittest.New(t)
	files = module(map[string]string{"x": "An input.\n-- out/calc/go/outcome --\npassed\n"})
	files[".x/x.txt"] = "not a package\n"
	files["testdata/p/testdata/hypercase.json/x"] = "not a registry\n"
	c = revisions(t, g, module(nil), files)
	want := "appeared\n  sheet/x calc/go: passed\n"
	for _, dir := range []string{".x", "testdata/p"} {
		if got := ok(t, g, dir, "report", "--format", "text", c[0], c[1]); got != want {
			t.Errorf("in %q, the report is:\n%s\nwant:\n%s", dir, got, want)
		}
	}
}

// TestNestedCorpusRoot: a registry whose corpus root lies inside a module
// nested in its package's is refused by the report and the view, run in
// that package, as strip refuses it: they read a corpus root's registries
// in the module it lies in, and the registry is in another. Named with
// --root, the corpus root is one of the nested module, whose corpus no
// registry records.
func TestNestedCorpusRoot(t *testing.T) {
	t.Parallel()
	g := gittest.New(t)
	reg := moduleRegistry()
	reg.CorpusRoot = mustRoot("sub/corp")
	files := map[string]string{
		"go.mod":                          "module example.com/top\n\ngo 1.27\n",
		"a/x_test.go":                     "package a\n",
		"a/testdata/hypercase.json":       regAt("a", reg),
		"sub/go.mod":                      "module example.com/sub\n\ngo 1.27\n",
		"sub/corp/testdata/sheet/x.txtar": mapped("An input.\n-- out/calc/go/outcome --\npassed\n"),
	}
	c := revisions(t, g, files, files)
	const refused = "a/testdata/hypercase.json at %s records the corpus root sub/corp, which lies inside the module at sub, and not in the module at ., the package's, and the %s reads a corpus root's registries in the module it lies in.\nMove the corpus root out of the module at sub, or name it with --root, relative to the current directory, to show it as a corpus root of that module.\n"
	fails(t, g, "a", 1, []string{"report", c[0], c[1]}, "hypercase report: "+fmt.Sprintf(refused, c[1], "report"))
	fails(t, g, "a", 1, []string{"view"}, "hypercase view: "+fmt.Sprintf(refused, "the working tree", "view"))
	fails(t, g, "", 1, []string{"report", "--root", "sub/corp", c[0], c[1]}, "no registry records the corpus root sub/corp, at "+c[0]+" or at "+c[1]+".")
}

// TestCopiedRegistry: a registry that records another harness than the
// package it sits in is a nested project's, or a copy, which the readers
// leave out. Run in that package, the report and the view take no corpus
// root from it, and show the module-root corpus, as from any directory
// with no registry.
func TestCopiedRegistry(t *testing.T) {
	t.Parallel()
	g := gittest.New(t)
	copied := moduleRegistry()
	copied.CorpusRoot = mustRoot("elsewhere")
	files := module(map[string]string{"x": "An input.\n-- out/calc/go/outcome --\npassed\n"})
	files["a/testdata/hypercase.json"] = regAt("b", copied)
	c := revisions(t, g, module(nil), files)
	want := "appeared\n  sheet/x calc/go: passed\n"
	if got := ok(t, g, "a", "report", "--format", "text", c[0], c[1]); got != want {
		t.Errorf("in a, the report is:\n%s\nwant:\n%s", got, want)
	}
	if got := model(t, g, "a").Root; got != "." {
		t.Errorf("in a, the view shows the corpus root %q, want .", got)
	}
}

// TestLinkedTestFile: a test file that is a symbolic link to a regular
// file in the module is a test file to the report and the view, as to
// the toolchain, read from a commit and from the working tree, so the
// package's registry is no stale one. The module is below the top of the
// repository, so each reads it as a subtree of the revision's.
func TestLinkedTestFile(t *testing.T) {
	t.Parallel()
	g := gittest.New(t)
	nest := func(files map[string]string) map[string]string {
		out := map[string]string{"go.mod": "module example.com/top\n\ngo 1.27\n"}
		for p, data := range files {
			out["tools/"+p] = data
		}
		return out
	}
	c := revisions(t, g, nest(module(nil)))
	files := module(map[string]string{"x": "An input.\n-- out/calc/go/outcome --\npassed\n"})
	files["shared/m_test.go"] = files["m_test.go"]
	delete(files, "m_test.go")
	g.Remove("tools/m_test.go")
	g.Write(nest(files))
	if err := os.Symlink("shared/m_test.go", filepath.Join(g.Dir, "tools", "m_test.go")); err != nil {
		t.Skipf("no symbolic links here: %v", err)
	}
	c = append(c, g.Commit("a linked test file"))
	want := "appeared\n  sheet/x calc/go: passed\n"
	if got := ok(t, g, "tools", "report", "--format", "text", c[0], c[1]); got != want {
		t.Errorf("the report is:\n%s\nwant:\n%s", got, want)
	}
	for _, args := range [][]string{nil, {"--rev", c[1]}} {
		if got := model(t, g, "tools", args...).Root; got != "tools" {
			t.Errorf("the view %q shows the corpus root %q, want tools", args, got)
		}
	}
}

// TestBadCorpusRoot: a registry whose corpus root is no slash path
// relative to the module root, such as sheets/, is no registry: the report
// and the view, run in its package, can't read it, and say why.
func TestBadCorpusRoot(t *testing.T) {
	t.Parallel()
	g := gittest.New(t)
	files := module(map[string]string{"x": "An input.\n-- out/calc/go/outcome --\npassed\n"})
	files["testdata/hypercase.json"] = strings.Replace(files["testdata/hypercase.json"], `"corpusRoot": "."`, `"corpusRoot": "sheets/"`, 1)
	c := revisions(t, g, files, files)
	const refused = "testdata/hypercase.json at %s can't be read: it is not a registry: the corpus root \"sheets/\" isn't a slash path relative to the module root, such as walkthrough/step05"
	fails(t, g, "", 1, []string{"report", c[0], c[1]}, "hypercase report: "+fmt.Sprintf(refused, c[1]))
	fails(t, g, "", 1, []string{"view"}, "hypercase view: "+fmt.Sprintf(refused, "the working tree"))
}

// TestUnreadBase: where a registry at <a> is of a format this hypercase
// doesn't read, older or newer, report reads nothing else at <a>, so an
// archive there that it can't read fails nothing. It says so in every
// format, shows no change, only the corpus at <b>, and exits 0. view
// --base shows <b> alone, with a problem that says so. What either says of
// <b> is what it says of a revision it compares with none.
func TestUnreadBase(t *testing.T) {
	t.Parallel()
	today := regAt(".", moduleRegistry())
	older := strings.Replace(today, fmt.Sprintf(`"format": %d`, registry.Format), fmt.Sprintf(`"format": %d`, registry.Format-1), 1)
	if older == today {
		t.Fatalf("the registry gives no format %d to replace:\n%s", registry.Format, today)
	}
	// An archive the base has that no hypercase reads, which a report that
	// read the base would fail on.
	broken := map[string]string{"x": "An input.\n-- out/calc/go/outcome --\nfine\n"}
	arch := map[string]string{
		"x": "An input about sheets#4.\n-- out/calc/go/outcome --\npassed\n",
		"y": "Another input.\n-- out/calc/go/error.txt --\nboom\n-- out/calc/go/outcome --\nfailed\n",
	}
	for _, base := range []struct {
		name, registry string
		format         int
	}{
		{"older", older, registry.Format - 1},
		{"newer", fmt.Sprintf(`{"format": %d, "corpusRoot": ".", "a field of a later hypercase": {}}`+"\n", registry.Format+1), registry.Format + 1},
	} {
		t.Run(base.name, func(t *testing.T) {
			t.Parallel()
			g := gittest.New(t)
			files := module(broken)
			files["testdata/hypercase.json"] = base.registry
			// A check with no findings file, of which the report says what it
			// says at a revision it compares with none.
			head := module(arch)
			reg := moduleRegistry()
			reg.Checks = []registry.Check{{Name: "missing", Description: "Checks nothing it can find."}}
			head["testdata/hypercase.json"] = regAt(".", reg)
			c := revisions(t, g, files, head)
			says := func(cmd, head string) string {
				return fmt.Sprintf("testdata/hypercase.json at %s has registry format %d, and this hypercase reads format %d. The %s shows no change since %s, only the corpus at %s.", c[0], base.format, registry.Format, cmd, c[0], head)
			}
			missing := "testdata/hypercase.json lists the corpus check missing, and the package has no findings file for it, which an update writes for each check it lists. So the report shows none of its findings here."
			if got, want := ok(t, g, "", "report", "--format", "text", c[0], c[1]), says("report", c[1])+"\nproblems\n  at "+c[1]+"\n    testdata/checks/missing.txt: "+missing+"\n"; got != want {
				t.Errorf("the text report is:\n%s\nwant:\n%s", got, want)
			}
			md := ok(t, g, "", "report", "--format", "markdown", c[0], c[1])
			// Markdown prose escapes every ASCII punctuation character.
			escaped := regexp.MustCompile("[[:punct:]]").ReplaceAllString(says("report", c[1]), `\$0`)
			holds(t, "the Markdown report", md, "### hypercase report\n\n**1 case fails** · no change shown · 1 problem\n\n"+escaped+"\n\n",
				"- `sheet/y` `calc/go`: `failed`\n")
			page := ok(t, g, "", "report", c[0], c[1])
			holds(t, "the page", page, `<p class="unread">`+html.EscapeString(says("report", c[1]))+`</p>`, `<td class="case s-failed fails">`)
			if strings.Contains(page, "No case changed.") {
				t.Errorf("the page says no case changed, though it read nothing at the base:\n%s", page)
			}
			m := model(t, g, "", "--base", c[0], "--rev", c[1])
			if m.Changes != nil {
				t.Errorf("the view has changes since a base it can't read: %+v", m.Changes)
			}
			if want := (view.Problem{Where: "testdata/hypercase.json", Msg: says("view", c[1])}); len(m.Problems) == 0 || m.Problems[0] != want {
				t.Errorf("the view's problems are %+v, want first %+v", m.Problems, want)
			}
			ok(t, g, "", "view", "--base", c[0], "--rev", c[1])
		})
	}
}

// TestRegistriesDisagree: registries that disagree, here two packages
// that each own calc as a suite, fail report at <b>, and view at the
// revision it shows, a commit or the working tree, saying the disagreement,
// then how to end it. At <a>, which can't be changed, report reads nothing
// more: it says the disagreement in every format, with no fix, shows no
// change, only the corpus at <b>, and exits 0. view --base shows <b> alone,
// with a problem that says so.
func TestRegistriesDisagree(t *testing.T) {
	t.Parallel()
	arch := map[string]string{
		"x": "An input.\n-- out/calc/go/outcome --\npassed\n",
		"y": "Another input.\n-- out/calc/go/error.txt --\nboom\n-- out/calc/go/outcome --\nfailed\n",
	}
	other := registry.Registry{Lang: lang.Go, UpdateVar: "M_UPDATE_GOLDEN", CorpusRoot: mustRoot("."),
		Suites: []registry.Suite{{Name: "calc", Description: "Runs calc, as another package says.", Consumes: rawInput, Corpora: []string{"sheet"}, Paths: []registry.Path{{Corpus: "sheet"}}, Probe: new(false)}}}
	disagreeing := module(arch)
	disagreeing["pkg/x_test.go"] = "package pkg\n"
	disagreeing["pkg/testdata/hypercase.json"] = regAt("pkg", other)
	const fact = "the test calc/go is owned by . and ./pkg, each as a suite. Test names are unique per language per corpus root, and one package owns each test."
	const fix = "Rename one of the suites, or remove one."

	g := gittest.New(t)
	c := revisions(t, g, module(arch), disagreeing)
	fails(t, g, "", 1, []string{"report", c[0], c[1]}, "hypercase report: the registries at "+c[1]+" disagree: "+fact+"\n"+fix+"\n")
	fails(t, g, "", 1, []string{"view", "--rev", c[1]}, "hypercase view: the registries at "+c[1]+" disagree: "+fact+"\n"+fix+"\n")
	fails(t, g, "", 1, []string{"view"}, "hypercase view: the registries at the working tree disagree: "+fact+"\n"+fix+"\n")

	g = gittest.New(t)
	c = revisions(t, g, disagreeing, module(arch))
	says := func(cmd string) string {
		return "the registries at " + c[0] + " disagree: " + fact + "\nThe " + cmd + " shows no change since " + c[0] + ", only the corpus at " + c[1] + "."
	}
	if got, want := ok(t, g, "", "report", "--format", "text", c[0], c[1]), says("report")+"\n"; got != want {
		t.Errorf("the text report is:\n%s\nwant:\n%s", got, want)
	}
	md := ok(t, g, "", "report", "--format", "markdown", c[0], c[1])
	// Markdown prose escapes every ASCII punctuation character, and is
	// one line.
	escaped := regexp.MustCompile("[[:punct:]]").ReplaceAllString(strings.ReplaceAll(says("report"), "\n", " "), `\$0`)
	holds(t, "the Markdown report", md, "### hypercase report\n\n**1 case fails** · no change shown\n\n"+escaped+"\n\n", "- `sheet/y` `calc/go`: `failed`\n")
	page := ok(t, g, "", "report", c[0], c[1])
	holds(t, "the page", page, `<p class="unread">`+html.EscapeString(says("report"))+`</p>`, `<td class="case s-failed fails">`)
	lacks(t, "the page", page, fix)
	m := model(t, g, "", "--base", c[0], "--rev", c[1])
	if m.Changes != nil {
		t.Errorf("the view has changes since a base it can't read: %+v", m.Changes)
	}
	if want := (view.Problem{Msg: says("view")}); len(m.Problems) == 0 || m.Problems[0] != want {
		t.Errorf("the view's problems are %+v, want first %+v", m.Problems, want)
	}
	ok(t, g, "", "view", "--base", c[0], "--rev", c[1])
}

// TestCorpusEntryRefused: an entry of a corpus's directory that is no
// input, notes.md beside the archives, fails report at <b>, and view at the
// revision it shows, a commit or the working tree. At <a>, which can't be
// changed, report reads nothing more: it says so in every format, shows
// no change, only the corpus at <b>, and exits 0. view --base shows <b>
// alone, with a problem that says so.
func TestCorpusEntryRefused(t *testing.T) {
	t.Parallel()
	arch := map[string]string{
		"x": "An input.\n-- out/calc/go/outcome --\npassed\n",
		"y": "Another input.\n-- out/calc/go/error.txt --\nboom\n-- out/calc/go/outcome --\nfailed\n",
	}
	refused := module(arch)
	refused["testdata/sheet/notes.md"] = "Notes on the sheets.\n"
	what := func(rev string) string {
		return "testdata/sheet/notes.md at " + rev + " is no archive a run reads: an archive's file name ends in .txtar, and notes.md doesn't"
	}
	const fix = "If it is an archive, give its name the extension .txtar. If not, move it out of the corpus's directory, or delete it."

	g := gittest.New(t)
	c := revisions(t, g, module(arch), refused)
	fails(t, g, "", 1, []string{"report", c[0], c[1]}, "hypercase report: "+what(c[1])+".\n"+fix+"\n")
	fails(t, g, "", 1, []string{"view", "--rev", c[1]}, "hypercase view: "+what(c[1])+".\n"+fix+"\n")
	fails(t, g, "", 1, []string{"view"}, "hypercase view: "+what("the working tree")+".\n"+fix+"\n")

	g = gittest.New(t)
	c = revisions(t, g, refused, module(arch))
	says := func(cmd string) string {
		return what(c[0]) + ", so the " + cmd + " shows no change since " + c[0] + ", only the corpus at " + c[1] + "."
	}
	if got, want := ok(t, g, "", "report", "--format", "text", c[0], c[1]), says("report")+"\n"; got != want {
		t.Errorf("the text report is:\n%s\nwant:\n%s", got, want)
	}
	md := ok(t, g, "", "report", "--format", "markdown", c[0], c[1])
	// Markdown prose escapes every ASCII punctuation character.
	escaped := regexp.MustCompile("[[:punct:]]").ReplaceAllString(says("report"), `\$0`)
	holds(t, "the Markdown report", md, "### hypercase report\n\n**1 case fails** · no change shown\n\n"+escaped+"\n\n", "- `sheet/y` `calc/go`: `failed`\n")
	page := ok(t, g, "", "report", c[0], c[1])
	holds(t, "the page", page, `<p class="unread">`+html.EscapeString(says("report"))+`</p>`, `<td class="case s-failed fails">`)
	m := model(t, g, "", "--base", c[0], "--rev", c[1])
	if m.Changes != nil {
		t.Errorf("the view has changes since a base it can't read: %+v", m.Changes)
	}
	if want := (view.Problem{Where: "testdata/sheet/notes.md", Msg: says("view")}); len(m.Problems) == 0 || m.Problems[0] != want {
		t.Errorf("the view's problems are %+v, want first %+v", m.Problems, want)
	}
	ok(t, g, "", "view", "--base", c[0], "--rev", c[1])
}

// TestCorpusDirLink: a corpus's directory that is a symbolic link, to a
// directory of archives elsewhere in the repository, fails the report at
// <b> and the view of the working tree, as the run's listing refuses it,
// rather than showing the corpus with no archives.
func TestCorpusDirLink(t *testing.T) {
	t.Parallel()
	g := gittest.New(t)
	files := module(map[string]string{"x": "An input.\n-- out/calc/go/outcome --\npassed\n"})
	g.Write(files)
	base := g.Commit("the module")
	if err := os.Rename(filepath.Join(g.Dir, "testdata", "sheet"), filepath.Join(g.Dir, "shared")); err != nil {
		t.Fatal(err)
	}
	if err := os.Symlink(filepath.Join("..", "shared"), filepath.Join(g.Dir, "testdata", "sheet")); err != nil {
		t.Fatal(err)
	}
	head := g.Commit("the corpus's directory, moved, and a link in its place")
	what := func(rev string) string {
		return "testdata/ holds no symbolic links: testdata/sheet at " + rev + " is one.\nRemove it, or replace it with a copy of what it names, if it names anything.\n"
	}
	fails(t, g, "", 1, []string{"report", base, head}, "hypercase report: "+what(head))
	fails(t, g, "", 1, []string{"view"}, "hypercase view: "+what("the working tree"))
}

// TestUntestedRegistry: a registry of the corpus root in a package with no
// _test.go file fails the report at <b>, and the view of the working tree,
// naming it, as any registry they refuse does. TestUnreadBaseRefused has
// one at <a>.
func TestUntestedRegistry(t *testing.T) {
	t.Parallel()
	z := moduleRegistry()
	z.RootPackage, z.Suites = false, nil
	files := module(map[string]string{"x": "An input.\n-- out/calc/go/outcome --\npassed\n"})
	files["z/testdata/hypercase.json"] = regAt("z", z)
	g := gittest.New(t)
	c := revisions(t, g, module(nil), files)
	const refused = "z/testdata/hypercase.json at %s is a registry, and its test file patterns, [^._]*_test.go, match no regular file in its package's directory, so no test compares it with what the package registers.\n"
	fails(t, g, "", 1, []string{"report", c[0], c[1]}, "hypercase report: "+fmt.Sprintf(refused, c[1]))
	fails(t, g, "", 1, []string{"view"}, "hypercase view: "+fmt.Sprintf(refused, "the working tree"))
}

// TestUnreadBaseRefused: any registry at <a> that the registry set
// refuses leaves the whole of <a> unread, so a case whose outcome differs
// there shows no change, and the report says why of each, in path order:
// one of a format this hypercase doesn't read, older beside others, or
// newer naming no corpus root; one that is no registry, an older one
// naming no corpus root among them; and one in a package with no _test.go
// file.
func TestUnreadBaseRefused(t *testing.T) {
	t.Parallel()
	today := regAt(".", moduleRegistry())
	older := strings.Replace(today, fmt.Sprintf(`"format": %d`, registry.Format), fmt.Sprintf(`"format": %d`, registry.Format-1), 1)
	if older == today {
		t.Fatalf("the registry gives no format %d to replace:\n%s", registry.Format, today)
	}
	// A second registry of the corpus root, in package z, of a format this
	// hypercase doesn't read.
	z := moduleRegistry()
	z.RootPackage, z.Suites = false, nil
	zToday := regAt("z", z)
	zOlder := strings.Replace(zToday, fmt.Sprintf(`"format": %d`, registry.Format), fmt.Sprintf(`"format": %d`, registry.Format-1), 1)
	if zOlder == zToday {
		t.Fatalf("z's registry gives no format %d to replace:\n%s", registry.Format, zToday)
	}
	const zTest = "package z\n"
	arch := map[string]string{"x": "An input about sheets#4.\n-- out/calc/go/outcome --\npassed\n"}
	at := func(registries map[string]string) map[string]string {
		files := module(arch)
		maps.Copy(files, registries)
		return files
	}
	older1 := fmt.Sprintf("has registry format %d, and this hypercase reads format %d", registry.Format-1, registry.Format)
	for _, tt := range []struct {
		name string
		base map[string]string
		want string // %[1]s is <a>
	}{
		{"one of several", map[string]string{"z/z_test.go": zTest, "z/testdata/hypercase.json": zOlder, "testdata/sheet/x.txtar": "An input about sheets#4.\n-- out/calc/go/error.txt --\nboom\n-- out/calc/go/outcome --\nfailed\n"}, "z/testdata/hypercase.json at %[1]s " + older1 + ". The"},
		{"older, of no corpus root", map[string]string{"testdata/hypercase.json": fmt.Sprintf(`{"format": %d, "suites": []}`+"\n", registry.Format-1)}, "testdata/hypercase.json at %[1]s can't be read: it is not a registry: it names no corpus root. The"},
		{"no registry", map[string]string{"testdata/hypercase.json": "not json\n"}, "testdata/hypercase.json at %[1]s can't be read: it is not a registry: invalid character 'o' in literal null (expecting 'u'). The"},
		{"no registry after", map[string]string{"testdata/hypercase.json": older, "z/z_test.go": zTest, "z/testdata/hypercase.json": "not json\n"}, "testdata/hypercase.json at %[1]s " + older1 + "; z/testdata/hypercase.json at %[1]s can't be read: it is not a registry"},
		{"no registry before", map[string]string{"testdata/hypercase.json": "not json\n", "z/z_test.go": zTest, "z/testdata/hypercase.json": zOlder}, "testdata/hypercase.json at %[1]s can't be read: it is not a registry: invalid character 'o' in literal null (expecting 'u'); z/testdata/hypercase.json at %[1]s " + older1 + ". The"},
		{"newer, of no corpus root", map[string]string{"sib/testdata/hypercase.json": fmt.Sprintf(`{"format": %d}`+"\n", registry.Format+1)}, fmt.Sprintf("sib/testdata/hypercase.json at %%[1]s has registry format %d, and this hypercase reads format %d. The", registry.Format+1, registry.Format)},
		{"untested", map[string]string{"z/testdata/hypercase.json": zToday}, "z/testdata/hypercase.json at %[1]s is a registry, and its test file patterns, [^._]*_test.go, match no regular file in its package's directory, so no test compares it with what the package registers. The"},
	} {
		t.Run(tt.name, func(t *testing.T) {
			t.Parallel()
			g := gittest.New(t)
			c := revisions(t, g, at(tt.base), module(arch))
			want := fmt.Sprintf(tt.want, c[0])
			r := hypercase(t, g, "", "report", "--format", "text", c[0], c[1])
			if r.code != 0 || !strings.Contains(r.stdout, want) {
				t.Errorf("exit %d, stdout:\n%s\nstderr:\n%s\nwant exit 0, and %q", r.code, r.stdout, r.stderr, want)
			}
			// The base's outcome differs from the head's, and the report,
			// reading nothing at the base, shows no change.
			if strings.Contains(r.stdout, "outcome changed") {
				t.Errorf("the report shows a change since a base it left unread:\n%s", r.stdout)
			}
		})
	}
}

// TestFormats: the report reads registry.Format alone, and refuses another
// at <b>, giving the revision's format and the one this hypercase reads,
// and, for a newer one, saying to run the report from that revision's
// hypercase. It reads both revisions' registries before anything else, so
// an archive it can't read never hides the refusal. TestUnreadBase has
// such a registry at <a>. A registry of another corpus root is left
// unread, whatever its format. A registry that is none, that names no
// corpus root, or that the update couldn't have written, is refused by
// name.
func TestFormats(t *testing.T) {
	t.Parallel()
	arch := map[string]string{"x": "An input about sheets#4.\n-- out/calc/go/outcome --\npassed\n"}
	v1 := `{"format": 1, "updateVar": "M_UPDATE_GOLDEN", "corpusRoot": ".", "rootPackage": true,` +
		` "suites": [{"name": "calc", "description": "Runs calc.", "corpus": "sheet", "outputs": [], "rejects": []}]}` + "\n"
	withRegistry := func(files map[string]string, data string) map[string]string {
		files["testdata/hypercase.json"] = data
		return files
	}
	later := registry.Format + 1
	// A registry as today's update writes it, at the format before the one
	// the report reads.
	today := regAt(".", moduleRegistry())
	before := strings.Replace(today, fmt.Sprintf(`"format": %d`, registry.Format), fmt.Sprintf(`"format": %d`, registry.Format-1), 1)
	if before == today {
		t.Fatalf("the registry gives no format %d to replace:\n%s", registry.Format, today)
	}

	sibling := func(files map[string]string, data string) map[string]string {
		files["sib/testdata/hypercase.json"] = data
		return files
	}
	g := gittest.New(t)
	c := revisions(t, g,
		sibling(module(nil), strings.Replace(v1, `"corpusRoot": "."`, `"corpusRoot": "sib"`, 1)),
		sibling(module(arch), fmt.Sprintf(`{"format": %d, "corpusRoot": "sib", "a field of a later hypercase": {}}`+"\n", later)))
	if got, want := ok(t, g, "", "report", "--format", "text", c[0], c[1]), "appeared\n  sheet/x calc/go: passed\n"; got != want {
		t.Errorf("beside another corpus root's registries, the report is:\n%s\nwant:\n%s", got, want)
	}

	// An archive the report can't read, which it never reaches.
	broken := map[string]string{"x": "An input.\n-- out/calc/go/outcome --\nfine\n"}
	for _, other := range []struct {
		format int
		data   string
	}{
		{1, v1},
		{registry.Format - 1, before},
		{later, fmt.Sprintf(`{"format": %d, "issueLinks": "a field this hypercase doesn't know"}`+"\n", later)},
		{later, fmt.Sprintf(`{"format": %d, "corpusRoot": ".", "issueLinks": "a field this hypercase doesn't know"}`+"\n", later)},
	} {
		g = gittest.New(t)
		c = revisions(t, g, module(broken), withRegistry(module(arch), other.data))
		// A newer format is read by the revision's own hypercase.
		want := fmt.Sprintf("hypercase report: testdata/hypercase.json at %s has registry format %d, and this hypercase reads format %d.\n", c[1], other.format, registry.Format)
		if other.format > registry.Format {
			want += "Run the report from " + c[1] + "'s hypercase, which reads it: in a checkout of " + c[1] + ", run the same command as go run github.com/sdboyer/hypercase/cmd/hypercase, with GOWORK=off.\n"
		}
		for _, args := range [][]string{{"report", c[0], c[1]}, {"report", "--format", "text", c[0], c[1]}} {
			if r := hypercase(t, g, "", args...); r.code != 1 || r.stdout != "" || r.stderr != want {
				t.Errorf("hypercase %s: exit %d, stdout %q, stderr:\n%s\nwant exit 1, no stdout, and:\n%s", strings.Join(args, " "), r.code, r.stdout, r.stderr, want)
			}
		}
	}
	// A registry that is no registry fails by name, and so does one the
	// update couldn't have written.
	g = gittest.New(t)
	c = revisions(t, g, module(nil), withRegistry(module(arch), "not json\n"))
	fails(t, g, "", 1, []string{"report", c[0], c[1]}, "testdata/hypercase.json at "+c[1]+" can't be read: it is not a registry")
	stale := moduleRegistry()
	stale.Suites[0].Paths = nil
	g = gittest.New(t)
	c = revisions(t, g, module(nil), withRegistry(module(arch), regAt(".", stale)))
	fails(t, g, "", 1, []string{"report", c[0], c[1]}, "testdata/hypercase.json at "+c[1]+" can't be read: the suite calc runs over testdata/sheet/, and has paths from none,")

	// A registry that names no corpus root is refused, not read as the
	// report's corpus root's, wherever it is.
	rootless := strings.Replace(regAt("sib", registry.Registry{Lang: lang.Go, UpdateVar: "S_UPDATE_GOLDEN"}), `"corpusRoot": "",`, "", 1)
	if strings.Contains(rootless, "corpusRoot") {
		t.Fatalf("the registry still names a corpus root:\n%s", rootless)
	}
	g = gittest.New(t)
	c = revisions(t, g, module(arch), sibling(module(arch), rootless))
	fails(t, g, "", 1, []string{"report", c[0], c[1]},
		"hypercase report: sib/testdata/hypercase.json at "+c[1]+" can't be read: it is not a registry: it names no corpus root")
}

// TestDeclinedSection: a perturbation's declined section says the
// perturbation makes no variant of the base, so the report places it in no
// input, shows no row for the variant, and finds no problem, unless no
// corpus type lists the perturbation.
func TestDeclinedSection(t *testing.T) {
	t.Parallel()
	reg := moduleRegistry()
	reg.Types = []registry.Type{{Dir: "sheet", Description: "A sheet.", Type: registry.TypeName{Name: "Sheet", Path: "example.com/m.Sheet"}, Perturbations: []registry.Perturbation{
		{Name: "looped", Description: "Makes the first cell refer to itself.", Gives: []string{"circular"}, Probe: true, Owned: true},
	}}}
	reg = consuming(reg, registry.TypeName{Name: "Sheet", Path: "example.com/m.Sheet"})
	at := func(archives map[string]string) map[string]string {
		files := module(archives)
		files["testdata/hypercase.json"] = regAt(".", reg)
		return files
	}
	arch := map[string]string{"x": "An input.\n-- out/calc/go/outcome --\npassed\n-- perturbation/looped/go/declined --\nthe base's first cell already refers to itself\n"}
	gone := map[string]string{"x": "An input.\n-- out/calc/go/outcome --\npassed\n-- perturbation/gone/go/declined --\nthe base is too small\n"}
	g := gittest.New(t)
	c := revisions(t, g, at(arch), at(gone))
	if got := ok(t, g, "", "report", "--format", "text", c[0], c[0]); got != "" {
		t.Errorf("with a declined section, the report is:\n%s\nwant nothing", got)
	}
	page := ok(t, g, "", "report", c[0], c[0])
	lacks(t, "the matrix", section(t, page, `<section class="matrix" id="corpus-sheet">`, "</section>"), "perturbation/looped/go")
	want := "problems\n  at " + c[1] + "\n" +
		"    testdata/sheet/x.txtar, perturbation/gone/go/: no corpus type of testdata/sheet/ in a go registry lists the perturbation gone, and the archive records that it declines the base.\n"
	if got := ok(t, g, "", "report", "--format", "text", c[0], c[1]); got != want {
		t.Errorf("with a declined section of a perturbation no corpus type lists, the report is:\n%s\nwant:\n%s", got, want)
	}
}
