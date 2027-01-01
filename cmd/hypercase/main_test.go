package main

import (
	"bytes"
	"fmt"
	"io/fs"
	"maps"
	"os"
	"path"
	"path/filepath"
	"slices"
	"strings"
	"testing"

	"github.com/sdboyer/hypercase/archive"
	"github.com/sdboyer/hypercase/internal/diff"
	"github.com/sdboyer/hypercase/internal/gittest"
	"github.com/sdboyer/hypercase/internal/lang"
	"github.com/sdboyer/hypercase/internal/registry"
	"github.com/sdboyer/hypercase/internal/revmap"
	"github.com/sdboyer/hypercase/internal/root"
	"github.com/sdboyer/hypercase/internal/subtree"
	"github.com/sdboyer/hypercase/internal/view/page"
)

// TestMain turns off the match timeouts of the view's highlighting, as
// main does, since the tests run the command through run, not main.
func TestMain(m *testing.M) {
	page.NoMatchTimeouts()
	os.Exit(m.Run())
}

// revisions commits each set of files in turn, as the whole working tree,
// and returns the commits.
func revisions(t *testing.T, g *gittest.Repo, revs ...map[string]string) []string {
	t.Helper()
	var commits []string
	for i, files := range revs {
		entries, err := os.ReadDir(g.Dir)
		if err != nil {
			t.Fatal(err)
		}
		for _, e := range entries {
			if e.Name() != ".git" {
				g.Remove(e.Name())
			}
		}
		write(t, g, files)
		commits = append(commits, g.Commit(fmt.Sprint("revision ", i)))
	}
	return commits
}

// write writes files to the repository as g.Write does, but a member of a
// packed file, by its location, as subtree.SplitMember splits it, into its
// packed file, then moves each section an update writes out of each
// archive among them, into the archive's packed file in the harness
// directory of the package whose update writes it, by the registries in
// the repository, as an update leaves it: a perturbation's variant's
// input in its owner's, a hypercase's files in its test's owner's, and the
// rest in the first registry's of the file's language. So a fixture can
// give a hypercase's files in its archive, and gives all of them: an archive
// with any such file loses what its directory in each harness directory
// had. An archive that doesn't end with a newline stays as it is, as one
// whose name Go ignores, starting with . or _, does, and one under a
// corpus root whose registries can't be read: no command reads an archive
// there.
func write(t testing.TB, g *gittest.Repo, files map[string]string) {
	t.Helper()
	plain := map[string]string{}
	members := map[string]map[string]string{} // by packed file: the members to write, by name
	setMember := func(file, name, data string) {
		if members[file] == nil {
			members[file] = map[string]string{}
		}
		members[file][name] = data
	}
	for p, data := range files {
		if file, name, ok := subtree.SplitMember(p); ok {
			setMember(file, name, data)
			continue
		}
		plain[p] = data
	}
	g.Write(plain)
	declared := map[string]*registry.Declared{}
	moved := map[string]string{}
	for _, p := range slices.Sorted(maps.Keys(plain)) {
		parts := strings.Split(p, "/")
		i := len(parts) - 3
		name, isArchive := strings.CutSuffix(parts[len(parts)-1], ".txtar")
		if i < 0 || parts[i] != "testdata" || !isArchive || strings.ContainsAny(name[:1], "._") || !archive.ValidCorpusDir(parts[i+1]) || !strings.HasSuffix(files[p], "\n") {
			continue
		}
		c, corpus := path.Join(append([]string{"."}, parts[:i]...)...), parts[i+1]
		d, read := declared[c]
		if !read {
			d, _ = registry.ReadDeclared(os.DirFS(g.Dir), dirAt(c), false)
			declared[c] = d
		}
		if d == nil || len(d.Regs) == 0 {
			continue
		}
		a := archive.Parse([]byte(files[p]))
		hand := &archive.Archive{Comment: a.Comment}
		for _, sec := range a.Sections {
			m, err := archive.ParseMember(sec.Name)
			if err != nil || m.HandWritten() {
				hand.Sections = append(hand.Sections, sec)
				continue
			}
			w := writerOf(t, d, corpus, m)
			setMember(registry.DirOf(w.Lang, w.Dir)+"/"+subtree.PackedFile(corpus, name), m.HarnessPath(), string(sec.Data))
		}
		if len(hand.Sections) < len(a.Sections) {
			removeHarnessed(t, g, corpus, name)
		}
		moved[p] = string(hand.Format())
	}
	g.Write(moved)
	for _, file := range slices.Sorted(maps.Keys(members)) {
		err := subtree.Rewrite(filepath.Join(g.Dir, filepath.FromSlash(file)), func(m map[string][]byte) {
			for name, data := range members[file] {
				m[name] = []byte(data)
			}
		})
		if err != nil {
			t.Fatal(err)
		}
	}
}

// readMember returns the bytes of the member at p, a member's location
// from the top of g, as subtree.SplitMember splits it, or an error that is
// fs.ErrNotExist where its packed file has no such member.
func readMember(t testing.TB, g *gittest.Repo, p string) ([]byte, error) {
	t.Helper()
	file, name, ok := subtree.SplitMember(p)
	if !ok {
		t.Fatalf("%s is no member's location", p)
	}
	data, err := os.ReadFile(filepath.Join(g.Dir, filepath.FromSlash(file)))
	if err != nil {
		return nil, err
	}
	ms, err := subtree.Unpack(data)
	if err != nil {
		t.Fatal(err)
	}
	for _, m := range ms {
		if m.Name == name {
			return m.Data, nil
		}
	}
	return nil, fmt.Errorf("%s: %w", p, fs.ErrNotExist)
}

// removeMember removes the member at p, a member's location from the top
// of g, from its packed file.
func removeMember(t testing.TB, g *gittest.Repo, p string) {
	t.Helper()
	file, name, ok := subtree.SplitMember(p)
	if !ok {
		t.Fatalf("%s is no member's location", p)
	}
	if err := subtree.Rewrite(filepath.Join(g.Dir, filepath.FromSlash(file)), func(m map[string][]byte) { delete(m, name) }); err != nil {
		t.Fatal(err)
	}
}

// removeHarnessed removes the packed file of the archive of the given name
// in the corpus from every harness directory in the repository.
func removeHarnessed(t testing.TB, g *gittest.Repo, corpus, name string) {
	t.Helper()
	files, err := filepath.Glob(filepath.Join(g.Dir, filepath.FromSlash(root.Registries), "*", "*", filepath.FromSlash(subtree.PackedFile(corpus, name))))
	if err != nil {
		t.Fatal(err)
	}
	for _, f := range files {
		if err := os.Remove(f); err != nil {
			t.Fatal(err)
		}
	}
}

// removeArchive removes the archive at p, a slash path from the top, and
// its packed file in every harness directory, as removing the archive and
// running the updates leaves the tree.
func removeArchive(t testing.TB, g *gittest.Repo, p string) {
	t.Helper()
	g.Remove(p)
	removeHarnessed(t, g, path.Base(path.Dir(p)), strings.TrimSuffix(path.Base(p), ".txtar"))
}

// harnessFile returns the location, from the top of g, of the member, as
// the archive's grammar names it, of the archive at p, a slash path from
// the top: in its packed file in the harness directory of the package
// whose update writes it, as write puts it, and as subtree.SplitMember
// splits it.
func harnessFile(t testing.TB, g *gittest.Repo, p, member string) string {
	t.Helper()
	m, err := archive.ParseMember(member)
	if err != nil {
		t.Fatal(err)
	}
	parts := strings.Split(p, "/")
	corpus, name := parts[len(parts)-2], strings.TrimSuffix(parts[len(parts)-1], ".txtar")
	d, err := registry.ReadDeclared(os.DirFS(g.Dir), dirAt(path.Join(append([]string{"."}, parts[:len(parts)-3]...)...)), false)
	if err != nil {
		t.Fatal(err)
	}
	w := writerOf(t, d, corpus, m)
	return registry.DirOf(w.Lang, w.Dir) + "/" + subtree.PackedFile(corpus, name) + "/" + m.HarnessPath()
}

// writerOf returns the registry, of d, of the package whose update writes
// the file of the member m of an archive of the corpus, as write says.
func writerOf(t testing.TB, d *registry.Declared, corpus string, m archive.Member) registry.Reg {
	t.Helper()
	in, l := m.Input(), m.Test().Lang()
	if top := m.Top(); in.Kind() == archive.Perturbation && (top == archive.In || top == archive.Delete || top == archive.Declined) {
		l = in.Lang()
		if c := d.Corpus(corpus); c != nil {
			for _, cp := range c.Perturbations {
				if cp.ID == in {
					return cp.Owner
				}
			}
		}
	} else if test := d.Test(m.Test()); test != nil && test.Owner != nil {
		return *test.Owner
	}
	for _, g := range d.Regs {
		if g.Lang == l {
			return g
		}
	}
	t.Fatalf("no %s registry for the harness directory of %s", l, m)
	return registry.Reg{}
}

// module returns a module whose corpus root is its root, with one
// registry, over the corpus sheet, of a package at the root with a _test.go
// file, as the update writes one, and the archives given by name, each with
// the inputs files of mapped.
func module(archives map[string]string) map[string]string {
	files := map[string]string{
		"go.mod":     "module example.com/m\n\ngo 1.27\n",
		"m_test.go":  "package m\n",
		regPath("."): regIn(".", moduleRegistry()),
	}
	for name, data := range archives {
		files["testdata/sheet/"+name+".txtar"] = mapped(data)
	}
	return files
}

// mapped returns an archive with an inputs file for each hypercase that ran and
// has none, as the update writes one for a hypercase whose output declarations
// give no ranges: each of the hypercase's files, its product's named as
// revmap.Product names them, by its path line alone. So a fixture written
// without inputs files is what an update would commit, and the report finds
// no hypercase that ran without one. Each inputs file is added after the
// archive's last section, and an archive that doesn't end with a newline is
// returned as it is. A skipped hypercase gets none, as from the update, which
// writes skipped only where a probe skips the hypercase: a fixture that commits
// one gives its test a probe, since the loader reads a skipped hypercase in a
// test with none as one a run runs, which has an inputs file.
func mapped(data string) string {
	if !strings.HasSuffix(data, "\n") {
		return data
	}
	type hc struct {
		ran, has bool
		files    []revmap.File
	}
	hypercases := map[string]*hc{} // by the hypercase's directory, <prefix>out/<test>/<lang>/
	var order []string
	hypercaseOf := func(m archive.Member) *hc {
		dir := m.Input().OutDir(m.Test())
		if hypercases[dir] == nil {
			hypercases[dir] = &hc{}
			order = append(order, dir)
		}
		return hypercases[dir]
	}
	for _, s := range archive.Parse([]byte(data)).Sections {
		m, err := archive.ParseMember(s.Name)
		if err != nil || m.Path() == "" {
			continue // a section no hypercase has
		}
		switch m.Top() {
		case archive.Out:
			c := hypercaseOf(m)
			switch m.Path() {
			case archive.OutcomeFile:
				o, err := archive.ParseOutcome(s.Data)
				c.ran = err == nil && o.State != archive.Skipped && o.State != archive.Stopped
			case revmap.Name:
				c.has = true
			default:
				c.files = append(c.files, revmap.File{Path: m.Path()})
			}
		case archive.Via:
			c := hypercaseOf(m)
			c.files = append(c.files, revmap.File{Path: revmap.Product(archive.InputID{}, m.Test().Name(), m.Path())})
		}
	}
	for _, dir := range order {
		if c := hypercases[dir]; c.ran && !c.has {
			data += "-- " + dir + revmap.Name + " --\n" + string(revmap.Format(c.files))
		}
	}
	return data
}

// under returns files, those of a module whose corpus root is its root
// and the top of its repository, as they are with the module in dir, a
// slash path from the top, below a module at the top: each file under dir,
// and each harness directory's at the top, named by its package's path
// from there, its registry recording its corpus root's.
func under(t *testing.T, dir string, files map[string]string) map[string]string {
	t.Helper()
	out := map[string]string{"go.mod": "module example.com/top\n\ngo 1.27\n"}
	for p, data := range files {
		parts := strings.SplitN(strings.TrimPrefix(p, root.Registries+"/"), "/", 3)
		if !strings.HasPrefix(p, root.Registries+"/") || len(parts) != 3 {
			out[dir+"/"+p] = data
			continue
		}
		l, rest := parts[0], parts[2]
		pkg, named := root.PackageOfHarnessDir(parts[1])
		if !named {
			t.Fatalf("%s is in no package's harness directory", p)
		}
		moved := registry.DirOf(l, dirAt(path.Join(dir, pkg.Dir())))
		if rest != root.RegistryFile {
			out[moved+"/"+rest] = data
			continue
		}
		g, err := registry.Parse([]byte(data))
		if err != nil {
			t.Fatalf("the registry %s: %v", p, err)
		}
		g.CorpusRoot = dirAt(path.Join(dir, g.CorpusRoot.Dir()))
		out[moved+"/"+rest] = string(g.Marshal())
	}
	return out
}

// regIn returns g as the Go registry of a package over the corpus root c,
// a slash path from the repository's top, records it: with c as its corpus
// root, and Go's test file pattern.
func regIn(c string, g registry.Registry) string {
	g.CorpusRoot, g.TestFiles = dirAt(c), []string{root.TestFiles}
	return string(g.Marshal())
}

// regPath returns the path of the Go registry of the package in dir, a
// slash path from the repository's top, from the top.
func regPath(dir string) string {
	pkg, err := root.ParsePackage(dir)
	if err != nil {
		panic(err)
	}
	return registry.PathOf(lang.Go, pkg)
}

// mUpdate is the update the tests' registries record, of a module
// example.com/m at the repository's top.
var mUpdate = registry.Update{Dir: root.TopDir(), Command: "M_UPDATE_GOLDEN=1 go test ./..."}

// dirAt is the directory dir of the repository, which root.ParseRepoDir
// accepts.
func dirAt(dir string) root.RepoDir {
	d, err := root.ParseRepoDir(dir)
	if err != nil {
		panic(err)
	}
	return d
}

func moduleRegistry() registry.Registry {
	return registry.Registry{
		Update: mUpdate, RootPackage: true,
		IssueLinks: []registry.IssueLink{{Pattern: `sheets#(\d+)`, URL: sheetsLink}},
		Flaws:      []registry.Flaw{{Name: "circular", Description: "A loop."}},
		Suites: []registry.Suite{
			// calc has a probe, which skips the fixtures' sheets with no
			// formulas.
			{Name: "calc", Description: "Runs calc.", Consumes: rawInput, Corpora: []string{"sheet"}, Paths: []registry.Path{{Corpus: "sheet"}}, Probe: new(true)},
			{Name: "evaluate", Description: "Evaluates.", Consumes: rawInput, Corpora: []string{"sheet"}, Paths: []registry.Path{{Corpus: "sheet"}}, Probe: new(false)},
		},
	}
}

// consuming makes each of r's suites over the raw input of testdata/sheet/
// consume goType, the corpus type of sheet, as a tree whose registries
// declare that type needs: registries that give a directory both a corpus
// type and suites over its raw input disagree, which fails every reader of
// them.
func consuming(r registry.Registry, goType registry.TypeName) registry.Registry {
	r.Suites = slices.Clone(r.Suites)
	for i, s := range r.Suites {
		if s.Raw() && slices.Contains(s.Corpora, "sheet") {
			r.Suites[i].Consumes = goType
		}
	}
	return r
}

// rawInput is the raw input view as a Go suite's input records it.
var rawInput = registry.TypeName{Spelling: registry.RawInput, Path: "io/fs.FS"}

// goldenVar rewrites the goldens, as it does for the module's other tests.
const goldenVar = "HYPERCASE_UPDATE_GOLDEN"

type result struct {
	stdout, stderr string
	code           int
}

// hypercase runs the command in a directory of the repository, relative
// to its top.
func hypercase(t *testing.T, g *gittest.Repo, dir string, args ...string) result {
	t.Helper()
	var out, errb bytes.Buffer
	code := run(filepath.Join(g.Dir, filepath.FromSlash(dir)), gittest.Env(), args, &out, &errb)
	return result{stdout: out.String(), stderr: errb.String(), code: code}
}

// ok runs the command and fails the test unless it succeeds.
func ok(t *testing.T, g *gittest.Repo, dir string, args ...string) string {
	t.Helper()
	r := hypercase(t, g, dir, args...)
	if r.code != 0 {
		t.Fatalf("hypercase %s exited %d:\n%s", strings.Join(args, " "), r.code, r.stderr)
	}
	if r.stderr != "" {
		t.Errorf("hypercase %s wrote to stderr:\n%s", strings.Join(args, " "), r.stderr)
	}
	return r.stdout
}

// fails runs the command and fails the test unless it exits with code,
// saying each of want on stderr, and writing nothing on stdout.
func fails(t *testing.T, g *gittest.Repo, dir string, code int, args []string, want ...string) {
	t.Helper()
	r := hypercase(t, g, dir, args...)
	if r.code != code {
		t.Errorf("hypercase %s exited %d, want %d:\n%s", strings.Join(args, " "), r.code, code, r.stderr)
	}
	if r.stdout != "" {
		t.Errorf("hypercase %s wrote to stdout:\n%s", strings.Join(args, " "), r.stdout)
	}
	for _, w := range want {
		if !strings.Contains(r.stderr, w) {
			t.Errorf("hypercase %s: stderr doesn't hold %q:\n%s", strings.Join(args, " "), w, r.stderr)
		}
	}
}

func golden(t *testing.T, name string, got string) {
	t.Helper()
	p := filepath.Join("testdata", name)
	if os.Getenv(goldenVar) == "1" {
		if err := os.MkdirAll("testdata", 0o755); err != nil {
			t.Fatal(err)
		}
		if err := os.WriteFile(p, []byte(got), 0o644); err != nil {
			t.Fatal(err)
		}
		return
	}
	want, err := os.ReadFile(p)
	if err != nil {
		t.Fatalf("%v\nRun %s=1 go test ./... to write it, and read it.", err, goldenVar)
	}
	if string(want) != got {
		t.Errorf("%s differs (-golden +got):\n%s\nIf the change is intended, run %s=1 go test ./... and read the diff.", p, diff.Lines(want, []byte(got)), goldenVar)
	}
}

// TestText: the plain-text report of the sheets fixture, whose change is
// the walkthrough's, with one change of each rank.
func TestText(t *testing.T) {
	t.Parallel()
	g, a, b := sheets(t)
	golden(t, "sheets.txt", ok(t, g, "step09", "report", "--format", "text", a, b))
}

// TestMarkdown: the Markdown report of the sheets fixture, with a link to
// a view, is its head alone, the same on every run: the head of the report
// with no view, with the link before the revisions. With no view, the
// report has its details. The goldens record both.
func TestMarkdown(t *testing.T) {
	t.Parallel()
	g, a, b := sheets(t)
	const link = "[The view of this change](<https://example.com/view/sheets.html>)\n\n"
	args := []string{"report", "--format", "markdown", "--view-url", "https://example.com/view/sheets.html", a, b}
	md := ok(t, g, "step09", args...)
	if again := ok(t, g, "step09", args...); again != md {
		t.Error("two runs over the same revisions wrote different reports")
	}
	golden(t, "sheets.md", md)
	full := ok(t, g, "step09", "report", "--format", "markdown", a, b)
	golden(t, "sheets-details.md", full)
	if head, cut := strings.CutSuffix(strings.Replace(md, link, "", 1), "\n"); !cut || !strings.HasPrefix(full, head+"\n\n<details>") {
		t.Errorf("the report with a view, less its link, is no head of the report with none, before its details:\n%s", md)
	}
}

// TestMarkdownCut: the Markdown report of the sheets fixture, with no
// view and capped below its length, keeps its state, and stops its details
// before the first entry that doesn't fit, with a line that says so and
// names the HTML page. It is no longer than the cap.
func TestMarkdownCut(t *testing.T) {
	t.Parallel()
	g, a, b := sheets(t)
	const limit = 1650
	md := ok(t, g, "step09", "report", "--format", "markdown", "--max-bytes", fmt.Sprint(limit), a, b)
	if len(md) > limit {
		t.Errorf("the report is %d bytes, over the cap of %d", len(md), limit)
	}
	// The golden records a known gap, #130: a rank's heading gives the
	// rank's whole count, here bytes changed: 4, over the three of its
	// hypercases shown before the details stop.
	golden(t, "sheets-cut.md", md)
}

// TestMarkdownNoChange: the Markdown report of two revisions whose corpus
// is the same says that no hypercase changed, and has no details but the hypercases
// the run fails, with no link where no view is given.
func TestMarkdownNoChange(t *testing.T) {
	t.Parallel()
	same := module(map[string]string{
		"x": "An input.\n-- out/evaluate/go/outcome --\npassed\n",
		"y": "Another input.\n-- out/evaluate/go/error.txt --\nboom\n-- out/evaluate/go/outcome --\nfailed\n",
	})
	g := gittest.New(t)
	c := revisions(t, g, same, same)
	golden(t, "nochange.md", ok(t, g, "", "report", "--format", "markdown", c[0], c[1]))
}

// TestMarkdownSameName: where both revisions go by one name, the state
// counts the problems the report found at each apart, though both have
// the name. Both are one commit here, so the counts match; that a problem
// found only at <b> counts as <b>'s is TestMarkdownMisplacedGap's. The
// two labels read alike, a known gap of the same-name case, #130.
func TestMarkdownSameName(t *testing.T) {
	t.Parallel()
	g := gittest.New(t)
	same := module(map[string]string{
		"x": "An input.\n-- in/sheet/A1 --\n1\n-- gaps --\ncalc/go Waits on sheets#1.\n-- out/calc/go/outcome --\nskipped no formulas\n",
	})
	c := revisions(t, g, same, same)
	md := ok(t, g, "", "report", "--format", "markdown", c[1], c[1])
	holds(t, "the report", md, "0 hypercases fail · 0 hypercases changed · 1 problem · 1 problem at `"+c[1][:12]+"`\n")
}

// TestMarkdownMisplacedGap: a gap on a hypercase that ran nothing, here
// one the probe skipped, which the run refuses, is a problem of the
// report, which the state counts and the details list, as the view lists
// it; the hypercase, which appeared, is listed with the gap, labelled a
// misplaced gap.
func TestMarkdownMisplacedGap(t *testing.T) {
	t.Parallel()
	g := gittest.New(t)
	c := revisions(t, g, module(nil), module(map[string]string{
		"x": "An input.\n-- in/sheet/A1 --\n1\n-- gaps --\ncalc/go Waits on sheets#1.\n-- out/calc/go/outcome --\nskipped no formulas\n",
	}))
	md := ok(t, g, "", "report", "--format", "markdown", c[0], c[1])
	holds(t, "the report", md, "0 hypercases fail · 0 hypercases changed · 1 hypercase appeared · 1 problem\n",
		"- `sheet/x` `calc/go`: `skipped no formulas`, misplaced gap: Waits on [sheets\\#1](<https://example.com/sheets/issues/1>)\\.\n",
		"- `testdata/sheet/x.txtar, gaps, line 1`: "+`the line marks sheet\/x under calc\/go\, and the test\'s probe skipped it\: no formulas\, so the test ran nothing on it\. A gap marks a hypercase whose test fails\, so the run refuses this one\.`+"\n")
}
