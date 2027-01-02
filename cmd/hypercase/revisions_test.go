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
	write(t, g, map[string]string{
		sheetDir + "loop.txtar": "Rewritten.\n-- out/calc/go/outcome --\npanicked\n",
		sheetDir + "new.txtar":  "Uncommitted.\n-- out/calc/go/outcome --\npassed\n",
		regPath("step09"):       `{"version": 99}`,
		regPath("step09/cli"):   "not json",
	})
	g.Remove(sheetDir+"div.txtar", "step09/print")
	if got := ok(t, g, "step09", "report", "--format", "text", a, b); got != want {
		t.Errorf("with the working tree changed, the report is:\n%s\nwant:\n%s", got, want)
	}
	// HEAD is b, whatever the working tree holds.
	if got := ok(t, g, "step09", "report", "--format", "text", a, "HEAD"); got != want {
		t.Errorf("to HEAD, the report is:\n%s\nwant:\n%s", got, want)
	}
}

// TestRoot: --root names the corpus root relative to the current directory.
// Without it, the corpus root is the nearest directory at or above the
// current one that a registry in the repository's testdata/hypercase/
// names as its corpus root, as every command finds it.
func TestRoot(t *testing.T) {
	t.Parallel()
	g, a, b := sheets(t)
	want := ok(t, g, "step09", "report", "--format", "text", a, b)
	for _, tt := range []struct{ dir, root string }{
		{"", "step09"},
		{"step09", ""},
		{"step09", "."},
		{"step09/cli", ""},
		{"step09/testdata/sheet", ""},
		{"step09/print", ".."},
	} {
		args := []string{"report", "--format", "text"}
		if tt.root != "" {
			args = append(args, "--root", tt.root)
		}
		if got := ok(t, g, tt.dir, append(args, a, b)...); got != want {
			t.Errorf("in %q with --root %q, the report is:\n%s\nwant:\n%s", tt.dir, tt.root, got, want)
		}
	}
	// No registry names a directory from the top of the repository, or from
	// docs below it, upward.
	if err := os.MkdirAll(filepath.Join(g.Dir, "docs"), 0o755); err != nil {
		t.Fatal(err)
	}
	for _, dir := range []string{"", "docs"} {
		from := "."
		if dir != "" {
			from = dir
		}
		fails(t, g, dir, 1, []string{"report", a, b}, "hypercase report: no registry in testdata/hypercase/ names a directory from "+from+" upward as its corpus root, at "+a+" or at "+b+".\nName the corpus root with --root, relative to the current directory, or run the report inside one.\n")
	}
	fails(t, g, "step09", 1, []string{"report", "--root", "cli", a, b}, "hypercase report: no registry in testdata/hypercase/ names the corpus root step09/cli, at "+a+" or at "+b+".\nName a corpus root with --root, relative to the current directory, or run the report inside one\n")
	fails(t, g, "step09", 1, []string{"report", "--root", g.Dir, a, b}, "is an absolute path. Name the corpus root relative to the current directory")
	fails(t, g, "step09", 1, []string{"report", "--root", "../..", a, b}, "--root ../.. is outside the repository")
}

// TestRootOtherTop: a directory below the top with a testdata/hypercase/
// of its own, in a revision's tree, is the top of another repository, or
// of a copy of one, as each of hypercase's fixtures is. report run in it,
// or below it, refuses there, though the registry at the top names the top
// as a corpus root, which would have the directory in it, and the view
// does the same with the working tree.
func TestRootOtherTop(t *testing.T) {
	t.Parallel()
	g := gittest.New(t)
	fx := maps.Clone(module(nil))
	fx["fx/x_test.go"] = "package fx\n"
	fx["fx/"+regPath(".")] = regIn(".", moduleRegistry())
	c := revisions(t, g, fx, fx)
	for _, dir := range []string{"fx", "fx/testdata"} {
		fails(t, g, dir, 1, []string{"report", c[0], c[1]}, "hypercase report: fx has a testdata/hypercase/ of its own, so it is the top of another repository, or of a copy of one, and no corpus root of this repository has it in it, at "+c[1]+".\nRun the report in that repository, or name a corpus root of this one with --root, relative to the current directory.\n")
		fails(t, g, dir, 1, []string{"view"}, "hypercase view: fx has a testdata/hypercase/ of its own, so it is the top of another repository, or of a copy of one, and no corpus root of this repository has it in it, at the working tree.\nRun the view in that repository, or name a corpus root of this one with --root, relative to the current directory.\n")
	}
}

// TestNestedModule: a corpus root in a module below the top of the
// repository is found as any is, from a directory in it or by --root, and
// from the top, which no registry names as its corpus root, none is.
func TestNestedModule(t *testing.T) {
	t.Parallel()
	g := gittest.New(t)
	arch := map[string]string{"x": "An input.\n-- out/calc/go/outcome --\npassed\n"}
	c := revisions(t, g, under(t, "tools", module(nil)), under(t, "tools", module(arch)))
	want := "appeared\n  sheet/x calc/go: passed\n"
	for _, tt := range []struct{ dir, root string }{{"tools", ""}, {"tools/testdata", ""}, {"", "tools"}, {"tools/testdata", ".."}} {
		args := []string{"report", "--format", "text"}
		if tt.root != "" {
			args = append(args, "--root", tt.root)
		}
		if got := ok(t, g, tt.dir, append(args, c[0], c[1])...); got != want {
			t.Errorf("in %q with --root %q, the report is:\n%s\nwant:\n%s", tt.dir, tt.root, got, want)
		}
	}
	fails(t, g, "", 1, []string{"report", c[0], c[1]}, "hypercase report: no registry in testdata/hypercase/ names a directory from . upward as its corpus root")
}

// TestSkippedDirectory: a directory go test ./... skips, .x or testdata/p,
// is like any other to the report and the view, which know no language's
// rules: run there, they find the corpus root above it.
func TestSkippedDirectory(t *testing.T) {
	t.Parallel()
	g := gittest.New(t)
	files := module(map[string]string{"x": "An input.\n-- out/calc/go/outcome --\npassed\n"})
	files[".x/x_test.go"] = "package x\n"
	files["testdata/p/x_test.go"] = "package p\n"
	c := revisions(t, g, module(nil), files)
	want := "appeared\n  sheet/x calc/go: passed\n"
	for _, dir := range []string{".x", "testdata/p"} {
		if got := ok(t, g, dir, "report", "--format", "text", c[0], c[1]); got != want {
			t.Errorf("in %q, the report is:\n%s\nwant:\n%s", dir, got, want)
		}
		if got := model(t, g, dir).Root; got != "." {
			t.Errorf("in %q, the view shows the corpus root %q, want .", dir, got)
		}
	}
}

// TestNestedCorpusRoot: a corpus root inside a module nested in its
// package's module is a corpus root like any other. Run in it, or given
// it by --root, the report and the view read its registries, one of a
// package above it, whose test files they find there.
func TestNestedCorpusRoot(t *testing.T) {
	t.Parallel()
	g := gittest.New(t)
	files := map[string]string{
		"go.mod":      "module example.com/top\n\ngo 1.27\n",
		"a/x_test.go": "package a\n",
		"sub/go.mod":  "module example.com/sub\n\ngo 1.27\n",
		regPath("a"):  regIn("sub/corp", moduleRegistry()),
	}
	head := maps.Clone(files)
	head["sub/corp/testdata/sheet/x.txtar"] = mapped("An input.\n-- out/calc/go/outcome --\npassed\n")
	c := revisions(t, g, files, head)
	want := "appeared\n  sheet/x calc/go: passed\n"
	for _, tt := range []struct{ dir, root string }{{"sub/corp", ""}, {"", "sub/corp"}, {"a", "../sub/corp"}} {
		args := []string{"report", "--format", "text"}
		if tt.root != "" {
			args = append(args, "--root", tt.root)
		}
		if got := ok(t, g, tt.dir, append(args, c[0], c[1])...); got != want {
			t.Errorf("in %q with --root %q, the report is:\n%s\nwant:\n%s", tt.dir, tt.root, got, want)
		}
	}
	if got := model(t, g, "sub/corp").Root; got != "sub/corp" {
		t.Errorf("in sub/corp, the view shows the corpus root %q, want sub/corp", got)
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
	c := revisions(t, g, under(t, "tools", module(nil)))
	files := module(map[string]string{"x": "An input.\n-- out/calc/go/outcome --\npassed\n"})
	files["shared/m_test.go"] = files["m_test.go"]
	delete(files, "m_test.go")
	g.Remove("tools/m_test.go")
	if err := os.Symlink("shared/m_test.go", filepath.Join(g.Dir, "tools", "m_test.go")); err != nil {
		t.Skipf("no symbolic links here: %v", err)
	}
	write(t, g, under(t, "tools", files))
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

// TestRecordedHarness: a registry of today's version that records its
// harness, as older versions did, is no registry, since its path gives its
// package: the report and the view can't read it, and say why.
func TestRecordedHarness(t *testing.T) {
	t.Parallel()
	g := gittest.New(t)
	files := module(map[string]string{"x": "An input.\n-- out/calc/go/outcome --\npassed\n"})
	recorded := strings.Replace(files[regPath(".")], `"corpusRoot": ".",`, `"corpusRoot": ".", "harness": ".",`, 1)
	if recorded == files[regPath(".")] {
		t.Fatalf("the registry records no corpus root to put a harness beside:\n%s", recorded)
	}
	files[regPath(".")] = recorded
	c := revisions(t, g, files, files)
	const refused = "testdata/hypercase/go/_top/registry.json at %s can't be read: it is not a registry: json: unknown field \"harness\""
	fails(t, g, "", 1, []string{"report", c[0], c[1]}, "hypercase report: "+fmt.Sprintf(refused, c[1]))
	fails(t, g, "", 1, []string{"view"}, "hypercase view: "+fmt.Sprintf(refused, "the working tree"))
}

// TestUnreadBase: where a registry at <a> is of a version this hypercase
// doesn't read, older or newer, report reads nothing else at <a>, so an
// archive there that it can't read fails nothing. It says so in every
// format, shows no change, only the corpus at <b>, and exits 0. view
// --base shows <b> alone, with a problem that says so. What either says of
// <b> is what it says of a revision it compares with none.
func TestUnreadBase(t *testing.T) {
	t.Parallel()
	today := regIn(".", moduleRegistry())
	older := strings.Replace(today, fmt.Sprintf(`"version": %d`, registry.Version), fmt.Sprintf(`"version": %d`, registry.Version-1), 1)
	if older == today {
		t.Fatalf("the registry gives no version %d to replace:\n%s", registry.Version, today)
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
		version        int
		path           string
	}{
		{"older", older, registry.Version - 1, regPath(".")},
		{"newer", fmt.Sprintf(`{"version": %d, "corpusRoot": ".", "a field of a later hypercase": {}}`+"\n", registry.Version+1), registry.Version + 1, regPath(".")},
		// A base of the layout before harness directories, whose registry
		// is a file in its language's directory.
		{"older layout", older, registry.Version - 1, "testdata/hypercase/go/..json"},
	} {
		t.Run(base.name, func(t *testing.T) {
			t.Parallel()
			g := gittest.New(t)
			files := module(broken)
			delete(files, regPath("."))
			files[base.path] = base.registry
			// A check with no findings file, of which the report says what it
			// says at a revision it compares with none.
			head := module(arch)
			reg := moduleRegistry()
			reg.Checks = []registry.Check{{Name: "missing", Description: "Checks nothing it can find."}}
			head[regPath(".")] = regIn(".", reg)
			c := revisions(t, g, files, head)
			says := func(cmd, head string) string {
				return fmt.Sprintf("%s at %s has registry version %d, and this hypercase reads version %d. The %s shows no change since %s, only the corpus at %s.", base.path, c[0], base.version, registry.Version, cmd, c[0], head)
			}
			missing := "testdata/hypercase/go/_top/registry.json lists the corpus check missing, and the package has no findings file for it, which an update writes for each check it lists. So the report shows none of its findings here."
			if got, want := ok(t, g, "", "report", "--format", "text", c[0], c[1]), says("report", c[1])+"\nproblems\n  at "+c[1]+"\n    testdata/hypercase/go/_top/checks/missing.txt: "+missing+"\n"; got != want {
				t.Errorf("the text report is:\n%s\nwant:\n%s", got, want)
			}
			md := ok(t, g, "", "report", "--format", "markdown", c[0], c[1])
			// Markdown prose escapes every ASCII punctuation character.
			escaped := regexp.MustCompile("[[:punct:]]").ReplaceAllString(says("report", c[1]), `\$0`)
			holds(t, "the Markdown report", md, "### hypercase report\n\n**1 hypercase fails** · no change shown · 1 problem\n\n"+escaped+"\n\n",
				"- `sheet/y` `calc/go`: `failed`\n")
			page := ok(t, g, "", "report", c[0], c[1])
			holds(t, "the page", page, `<p class="unread">`+html.EscapeString(says("report", c[1]))+`</p>`, `<td class="hypercase s-failed fails">`)
			if strings.Contains(page, "No hypercase changed.") {
				t.Errorf("the page says no hypercase changed, though it read nothing at the base:\n%s", page)
			}
			m := model(t, g, "", "--base", c[0], "--rev", c[1])
			if m.Changes != nil {
				t.Errorf("the view has changes since a base it can't read: %+v", m.Changes)
			}
			if want := (view.Problem{Where: base.path, Msg: says("view", c[1])}); len(m.Problems) == 0 || m.Problems[0] != want {
				t.Errorf("the view's problems are %+v, want first %+v", m.Problems, want)
			}
			ok(t, g, "", "view", "--base", c[0], "--rev", c[1])
		})
	}
}

// TestUnreadBaseBeforeVersion25: a registry written before registry
// version 25 records its version as "format" and its formats as "types".
// The report reads such a base's registry as no registry, not as one of an
// older version, and says so. That is today's behavior, and hypercase#341
// waits on what the report should say.
func TestUnreadBaseBeforeVersion25(t *testing.T) {
	t.Parallel()
	today := regIn(".", moduleRegistry())
	before := strings.NewReplacer(fmt.Sprintf(`"version": %d`, registry.Version), `"format": 24`, `"formats":`, `"types":`).Replace(today)
	if !strings.Contains(before, `"format": 24`) {
		t.Fatalf("the registry gives no version %d to replace:\n%s", registry.Version, today)
	}
	g := gittest.New(t)
	files := module(map[string]string{"x": "An input.\n-- out/calc/go/outcome --\nfine\n"})
	files[regPath(".")] = before
	c := revisions(t, g, files, module(map[string]string{"x": "An input.\n-- out/calc/go/outcome --\npassed\n"}))
	want := fmt.Sprintf("%s at %s can't be read: it is not a registry: it records no version. The report shows no change since %s, only the corpus at %s.\n", regPath("."), c[0], c[0], c[1])
	if got := ok(t, g, "", "report", "--format", "text", c[0], c[1]); got != want {
		t.Errorf("the text report is:\n%s\nwant:\n%s", got, want)
	}
}

// TestRegistriesDisagreeUpdates: where the registries that disagree record
// different updates, here the root package's of the module at the top and
// pkg's of a module of its own in pkg, the fix names each registry's own
// update, in report, view at a commit and at the working tree, and find.
func TestRegistriesDisagreeUpdates(t *testing.T) {
	t.Parallel()
	arch := map[string]string{"x": "An input.\n-- out/calc/go/outcome --\npassed\n"}
	other := registry.Registry{Update: registry.Update{Dir: dirAt("pkg"), Command: "PKG_UPDATE_GOLDEN=1 go test ./..."}, Flaws: []registry.Flaw{{Name: "circular", Description: "Another loop."}}}
	disagreeing := module(arch)
	disagreeing["pkg/x_test.go"] = "package pkg\n"
	disagreeing[regPath("pkg")] = regIn(".", other)
	const disagree = " disagree: the flaw circular has two different entries:\n  . in go: \"A loop.\"\n  ./pkg in go: \"Another loop.\"\nDeclare the flaw once, in a package the others import, and register that declaration. If they register one declaration already, a registry is stale. Each registry's update rewrites it: run M_UPDATE_GOLDEN=1 go test ./... at the repository's top and PKG_UPDATE_GOLDEN=1 go test ./... in pkg.\n"

	g := gittest.New(t)
	c := revisions(t, g, module(arch), disagreeing)
	fails(t, g, "", 1, []string{"report", c[0], c[1]}, "hypercase report: the registries at "+c[1]+disagree)
	fails(t, g, "", 1, []string{"view", "--rev", c[1]}, "hypercase view: the registries at "+c[1]+disagree)
	fails(t, g, "", 1, []string{"view"}, "hypercase view: the registries at the working tree"+disagree)
	fails(t, g, "", 1, []string{"find", "loop"}, "hypercase find: the registries at the working tree"+disagree)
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
	other := registry.Registry{Update: mUpdate,
		Suites: []registry.Suite{{Name: "calc", Description: "Runs calc, as another package says.", Consumes: rawInput, Corpora: []string{"sheet"}, Paths: []registry.Path{{Corpus: "sheet"}}, Probe: new(false)}}}
	disagreeing := module(arch)
	disagreeing["pkg/x_test.go"] = "package pkg\n"
	disagreeing[regPath("pkg")] = regIn(".", other)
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
	holds(t, "the Markdown report", md, "### hypercase report\n\n**1 hypercase fails** · no change shown\n\n"+escaped+"\n\n", "- `sheet/y` `calc/go`: `failed`\n")
	page := ok(t, g, "", "report", c[0], c[1])
	holds(t, "the page", page, `<p class="unread">`+html.EscapeString(says("report"))+`</p>`, `<td class="hypercase s-failed fails">`)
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

// TestRegistriesDisagreeRawViews: registries in which suites of one name run
// over the raw input views of different corpora, here Go's calc over those of
// testdata/sheet/ and Rust's over those of testdata/grid/, disagree, as a name
// relates no raw input views, and the two would be two tests of the view's
// matrix. They fail report at <b>, view at the revision it shows, a commit or
// the working tree, find and strip, each saying the disagreement, which names
// the suite and the corpora of each language's, then how to end it.
func TestRegistriesDisagreeRawViews(t *testing.T) {
	t.Parallel()
	arch := map[string]string{"x": "An input.\n-- out/calc/go/outcome --\npassed\n"}
	other := registry.Registry{Update: mUpdate, RootPackage: true, CorpusRoot: dirAt("."), TestFiles: []string{"tests/[^.]*.rs"},
		Suites: []registry.Suite{{Name: "calc", Description: "Runs calc.", Consumes: registry.TypeName{Spelling: registry.RawInput, Path: "hypercase::archive::fs::View"},
			Corpora: []string{"grid"}, Paths: []registry.Path{{Corpus: "grid"}}, Probe: new(true)}}}
	disagreeing := module(arch)
	disagreeing["tests/corpus.rs"] = "// A rust package.\n"
	disagreeing[registry.PathOf("rust", dirAt("."))] = string(other.Marshal())
	const disagree = " disagree: the suite calc runs over the raw input views of different corpora in different languages:\n  . in go: testdata/sheet/\n  . in rust: testdata/grid/\nA test of one name is one test, which each language runs, so it has one input. The input of a suite over raw input views is the corpora it reads, as a typed suite's is its type, so it runs over the same corpora in every language.\nMake the suites run over the same corpora in every language, or rename one of them. If the code does one of these already, a registry is stale. Each registry's update rewrites it: run M_UPDATE_GOLDEN=1 go test ./... at the repository's top.\n"

	g := gittest.New(t)
	c := revisions(t, g, module(arch), disagreeing)
	fails(t, g, "", 1, []string{"report", c[0], c[1]}, "hypercase report: the registries at "+c[1]+disagree)
	fails(t, g, "", 1, []string{"view", "--rev", c[1]}, "hypercase view: the registries at "+c[1]+disagree)
	fails(t, g, "", 1, []string{"view"}, "hypercase view: the registries at the working tree"+disagree)
	fails(t, g, "", 1, []string{"find", "calc"}, "hypercase find: the registries at the working tree"+disagree)
	fails(t, g, "", 1, []string{"strip"}, "hypercase strip: the registries of the corpus root ."+disagree+"Nothing was removed. End each disagreement as it says, then run hypercase strip again.\n")
}

// TestRegistriesUnchecked: registries of a language none of which records
// the root-package check, here rust's, beside a root package of go that
// records it, fail report at <b>, and view at the revision it shows, a
// commit or the working tree, naming the language, then how to end it.
// At <a>, which can't be changed, report reads nothing more: it says so
// in every format, with no fix, shows no change, only the corpus at <b>,
// and exits 0. view --base shows <b> alone, with a problem that says so.
func TestRegistriesUnchecked(t *testing.T) {
	t.Parallel()
	arch := map[string]string{
		"x": "An input.\n-- out/calc/go/outcome --\npassed\n",
		"y": "Another input.\n-- out/calc/go/error.txt --\nboom\n-- out/calc/go/outcome --\nfailed\n",
	}
	unchecked := module(arch)
	other := registry.Registry{Update: mUpdate, CorpusRoot: dirAt("."), TestFiles: []string{"tests/[^.]*.rs", "tests/[^.]*/main.rs"}}
	unchecked["r/tests/corpus.rs"] = "// A rust package.\n"
	unchecked[registry.PathOf("rust", dirAt("r"))] = string(other.Marshal())
	const why = "no rust registry records a root-package check, so no run of that language reports what no test there owns. A corpus root has a root package in each language whose tests run over it"
	const fix = "Register the root-package check in one rust package over the corpus root, then run that package's update, which records the check in its registry."

	g := gittest.New(t)
	c := revisions(t, g, module(arch), unchecked)
	fails(t, g, "", 1, []string{"report", c[0], c[1]}, "hypercase report: at "+c[1]+", "+why+".\n"+fix+"\n")
	fails(t, g, "", 1, []string{"view", "--rev", c[1]}, "hypercase view: at "+c[1]+", "+why+".\n"+fix+"\n")
	fails(t, g, "", 1, []string{"view"}, "hypercase view: at the working tree, "+why+".\n"+fix+"\n")

	g = gittest.New(t)
	c = revisions(t, g, unchecked, module(arch))
	says := func(cmd string) string {
		return "at " + c[0] + ", " + why + ".\nThe " + cmd + " shows no change since " + c[0] + ", only the corpus at " + c[1] + "."
	}
	if got, want := ok(t, g, "", "report", "--format", "text", c[0], c[1]), says("report")+"\n"; got != want {
		t.Errorf("the text report is:\n%s\nwant:\n%s", got, want)
	}
	md := ok(t, g, "", "report", "--format", "markdown", c[0], c[1])
	// Markdown prose escapes every ASCII punctuation character, and is
	// one line.
	escaped := regexp.MustCompile("[[:punct:]]").ReplaceAllString(strings.ReplaceAll(says("report"), "\n", " "), `\$0`)
	holds(t, "the Markdown report", md, "### hypercase report\n\n**1 hypercase fails** · no change shown\n\n"+escaped+"\n\n", "- `sheet/y` `calc/go`: `failed`\n")
	page := ok(t, g, "", "report", c[0], c[1])
	holds(t, "the page", page, `<p class="unread">`+html.EscapeString(says("report"))+`</p>`, `<td class="hypercase s-failed fails">`)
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
	holds(t, "the Markdown report", md, "### hypercase report\n\n**1 hypercase fails** · no change shown\n\n"+escaped+"\n\n", "- `sheet/y` `calc/go`: `failed`\n")
	page := ok(t, g, "", "report", c[0], c[1])
	holds(t, "the page", page, `<p class="unread">`+html.EscapeString(says("report"))+`</p>`, `<td class="hypercase s-failed fails">`)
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
	write(t, g, files)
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

// TestUntestedRegistry: a registry of the corpus root of a package with no
// _test.go file fails the report at <b>, and the view of the working tree,
// naming it, as any registry they refuse does. TestUnreadBaseRefused has
// one at <a>.
func TestUntestedRegistry(t *testing.T) {
	t.Parallel()
	z := moduleRegistry()
	z.RootPackage, z.Suites = false, nil
	files := module(map[string]string{"x": "An input.\n-- out/calc/go/outcome --\npassed\n"})
	files[regPath("z")] = regIn(".", z)
	g := gittest.New(t)
	c := revisions(t, g, module(nil), files)
	const refused = "testdata/hypercase/go/z/registry.json at %s is a registry, and its test file patterns, [^._]*_test.go, match no regular file, or link to one, in its package's directory, so no test compares it with what the package registers.\n"
	fails(t, g, "", 1, []string{"report", c[0], c[1]}, "hypercase report: "+fmt.Sprintf(refused, c[1]))
	fails(t, g, "", 1, []string{"view"}, "hypercase view: "+fmt.Sprintf(refused, "the working tree"))
}

// TestUnreadBaseRefused: any registry at <a> that the registry set
// refuses leaves the whole of <a> unread, so a hypercase whose outcome differs
// there shows no change, and the report says why of each, in path order:
// one of a version this hypercase doesn't read, older beside others, or
// either recording no corpus root; one that is no registry; and one whose
// package has no _test.go file.
func TestUnreadBaseRefused(t *testing.T) {
	t.Parallel()
	today := regIn(".", moduleRegistry())
	older := strings.Replace(today, fmt.Sprintf(`"version": %d`, registry.Version), fmt.Sprintf(`"version": %d`, registry.Version-1), 1)
	if older == today {
		t.Fatalf("the registry gives no version %d to replace:\n%s", registry.Version, today)
	}
	// A second registry of the corpus root, in package z, of a version this
	// hypercase doesn't read.
	z := moduleRegistry()
	z.RootPackage, z.Suites = false, nil
	zToday := regIn(".", z)
	zOlder := strings.Replace(zToday, fmt.Sprintf(`"version": %d`, registry.Version), fmt.Sprintf(`"version": %d`, registry.Version-1), 1)
	if zOlder == zToday {
		t.Fatalf("z's registry gives no version %d to replace:\n%s", registry.Version, zToday)
	}
	const zTest = "package z\n"
	arch := map[string]string{"x": "An input about sheets#4.\n-- out/calc/go/outcome --\npassed\n"}
	at := func(registries map[string]string) map[string]string {
		files := module(arch)
		maps.Copy(files, registries)
		return files
	}
	older1 := fmt.Sprintf("has registry version %d, and this hypercase reads version %d", registry.Version-1, registry.Version)
	for _, tt := range []struct {
		name string
		base map[string]string
		want string // %[1]s is <a>
	}{
		{"one of several", map[string]string{"z/z_test.go": zTest, regPath("z"): zOlder, "testdata/sheet/x.txtar": "An input about sheets#4.\n-- out/calc/go/error.txt --\nboom\n-- out/calc/go/outcome --\nfailed\n"}, "testdata/hypercase/go/z/registry.json at %[1]s " + older1 + ". The"},
		{"older, of no corpus root", map[string]string{regPath("."): fmt.Sprintf(`{"version": %d, "suites": []}`+"\n", registry.Version-1)}, "testdata/hypercase/go/_top/registry.json at %[1]s " + older1 + ". The"},
		{"no registry", map[string]string{regPath("."): "not json\n"}, "testdata/hypercase/go/_top/registry.json at %[1]s can't be read: it is not a registry: invalid character 'o' in literal null (expecting 'u'). The"},
		{"no registry after", map[string]string{regPath("."): older, "z/z_test.go": zTest, regPath("z"): "not json\n"}, "testdata/hypercase/go/_top/registry.json at %[1]s " + older1 + "; testdata/hypercase/go/z/registry.json at %[1]s can't be read: it is not a registry"},
		{"no registry before", map[string]string{regPath("."): "not json\n", "z/z_test.go": zTest, regPath("z"): zOlder}, "testdata/hypercase/go/_top/registry.json at %[1]s can't be read: it is not a registry: invalid character 'o' in literal null (expecting 'u'); testdata/hypercase/go/z/registry.json at %[1]s " + older1 + ". The"},
		{"newer, of no corpus root", map[string]string{regPath("sib"): fmt.Sprintf(`{"version": %d}`+"\n", registry.Version+1)}, fmt.Sprintf("testdata/hypercase/go/sib/registry.json at %%[1]s has registry version %d, and this hypercase reads version %d. The", registry.Version+1, registry.Version)},
		{"untested", map[string]string{regPath("z"): zToday}, "testdata/hypercase/go/z/registry.json at %[1]s is a registry, and its test file patterns, [^._]*_test.go, match no regular file, or link to one, in its package's directory, so no test compares it with what the package registers. The"},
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

// TestVersions: the report reads registry.Version alone, and refuses another
// at <b>, giving the revision's version and the one this hypercase reads,
// and, for a newer one, saying to run the report from that revision's
// hypercase. It reads both revisions' registries before anything else, so
// an archive it can't read never hides the refusal. TestUnreadBase has
// such a registry at <a>. A registry of another corpus root is taken by
// that corpus root's readers alone, and checked as every registry of the
// repository is, so one of another version fails the report too. A
// registry that is none, that records no corpus root, or that the update
// couldn't have written, is refused by name.
func TestVersions(t *testing.T) {
	t.Parallel()
	arch := map[string]string{"x": "An input about sheets#4.\n-- out/calc/go/outcome --\npassed\n"}
	v1 := `{"version": 1, "updateVar": "M_UPDATE_GOLDEN", "corpusRoot": ".", "rootPackage": true,` +
		` "suites": [{"name": "calc", "description": "Runs calc.", "corpus": "sheet", "outputs": [], "rejects": []}]}` + "\n"
	withRegistry := func(files map[string]string, data string) map[string]string {
		files[regPath(".")] = data
		return files
	}
	later := registry.Version + 1
	// A registry as today's update writes it, at the version before the one
	// the report reads.
	today := regIn(".", moduleRegistry())
	before := strings.Replace(today, fmt.Sprintf(`"version": %d`, registry.Version), fmt.Sprintf(`"version": %d`, registry.Version-1), 1)
	if before == today {
		t.Fatalf("the registry gives no version %d to replace:\n%s", registry.Version, today)
	}

	// sibling gives files the registry data of the package sib, whose
	// corpus root is sib.
	sibling := func(files map[string]string, data string) map[string]string {
		files["sib/x_test.go"] = "package sib\n"
		files[regPath("sib")] = data
		return files
	}
	sib := regIn("sib", registry.Registry{Update: mUpdate})
	g := gittest.New(t)
	c := revisions(t, g, sibling(module(nil), sib), sibling(module(arch), sib))
	if got, want := ok(t, g, "", "report", "--format", "text", c[0], c[1]), "appeared\n  sheet/x calc/go: passed\n"; got != want {
		t.Errorf("beside another corpus root's registry, the report is:\n%s\nwant:\n%s", got, want)
	}
	g = gittest.New(t)
	c = revisions(t, g, sibling(module(nil), sib), sibling(module(arch), fmt.Sprintf(`{"version": %d, "corpusRoot": "sib", "a field of a later hypercase": {}}`+"\n", later)))
	fails(t, g, "", 1, []string{"report", c[0], c[1]}, fmt.Sprintf("hypercase report: testdata/hypercase/go/sib/registry.json at %s has registry version %d, and this hypercase reads version %d.\n", c[1], later, registry.Version))

	// An archive the report can't read, which it never reaches.
	broken := map[string]string{"x": "An input.\n-- out/calc/go/outcome --\nfine\n"}
	for _, other := range []struct {
		version int
		data    string
	}{
		{1, v1},
		{registry.Version - 1, before},
		{later, fmt.Sprintf(`{"version": %d, "issueLinks": "a field this hypercase doesn't know"}`+"\n", later)},
		{later, fmt.Sprintf(`{"version": %d, "corpusRoot": ".", "issueLinks": "a field this hypercase doesn't know"}`+"\n", later)},
	} {
		g = gittest.New(t)
		c = revisions(t, g, module(broken), withRegistry(module(arch), other.data))
		// A newer version is read by the revision's own hypercase.
		want := fmt.Sprintf("hypercase report: testdata/hypercase/go/_top/registry.json at %s has registry version %d, and this hypercase reads version %d.\n", c[1], other.version, registry.Version)
		if other.version > registry.Version {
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
	fails(t, g, "", 1, []string{"report", c[0], c[1]}, "testdata/hypercase/go/_top/registry.json at "+c[1]+" can't be read: it is not a registry")
	stale := moduleRegistry()
	stale.Suites[0].Paths = nil
	g = gittest.New(t)
	c = revisions(t, g, module(nil), withRegistry(module(arch), regIn(".", stale)))
	fails(t, g, "", 1, []string{"report", c[0], c[1]}, "testdata/hypercase/go/_top/registry.json at "+c[1]+" can't be read: the suite calc runs over testdata/sheet/, and has paths from none,")

	// A registry that records no corpus root is refused, not read as any
	// corpus root's.
	rootless := strings.Replace(sib, `"corpusRoot": "sib",`, "", 1)
	if strings.Contains(rootless, "corpusRoot") {
		t.Fatalf("the registry still records a corpus root:\n%s", rootless)
	}
	g = gittest.New(t)
	c = revisions(t, g, module(arch), sibling(module(arch), rootless))
	fails(t, g, "", 1, []string{"report", c[0], c[1]},
		"hypercase report: testdata/hypercase/go/sib/registry.json at "+c[1]+" can't be read: it is not a registry: it records no corpus root, where a registry records its package's corpus root, from the repository's top")
}

// TestDeclinedSection: a perturbation's declined file says the
// perturbation makes no variant of the base, so the report places it in no
// input, shows no row for the variant, and finds no problem, unless no
// format lists the perturbation, when no update writes the file.
func TestDeclinedSection(t *testing.T) {
	t.Parallel()
	reg := moduleRegistry()
	reg.Formats = []registry.Format{{Dir: "sheet", Description: "A sheet.", Type: registry.TypeName{Spelling: "m.Sheet", Path: "example.com/m.Sheet"}, Perturbations: []registry.Perturbation{
		{Name: "looped", Description: "Makes the first cell refer to itself.", Gives: []string{"circular"}, Probe: true, Owned: true},
	}}}
	reg = consuming(reg, registry.TypeName{Spelling: "m.Sheet", Path: "example.com/m.Sheet"})
	at := func(archives map[string]string) map[string]string {
		files := module(archives)
		files[regPath(".")] = regIn(".", reg)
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
		"    testdata/hypercase/go/_top/sheet/x.hypercase/perturbation/gone/declined: no update writes the member, by what the registries say, so the report leaves it out. Delete it, or run hypercase strip, which removes it.\n"
	if got := ok(t, g, "", "report", "--format", "text", c[0], c[1]); got != want {
		t.Errorf("with a declined section of a perturbation no format lists, the report is:\n%s\nwant:\n%s", got, want)
	}
}
