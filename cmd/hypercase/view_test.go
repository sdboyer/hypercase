package main

import (
	"encoding/base64"
	"encoding/json"
	"encoding/xml"
	"errors"
	"fmt"
	"io"
	"io/fs"
	"maps"
	"os"
	"path"
	"path/filepath"
	"reflect"
	"regexp"
	"slices"
	"strings"
	"testing"
	"time"
	"unicode/utf8"

	"github.com/sdboyer/hypercase/archive"
	"github.com/sdboyer/hypercase/internal/brand"
	"github.com/sdboyer/hypercase/internal/gittest"
	"github.com/sdboyer/hypercase/internal/lang"
	"github.com/sdboyer/hypercase/internal/registry"
	"github.com/sdboyer/hypercase/internal/revmap"
	"github.com/sdboyer/hypercase/internal/root"
	"github.com/sdboyer/hypercase/internal/rootlock"
	"github.com/sdboyer/hypercase/internal/view"
	"github.com/sdboyer/hypercase/internal/view/page"
)

// toyDir is the sheets toy's module, in this repository's working tree.
const toyDir = "../../walkthrough/sheets"

// hcTop is the top of this repository's working tree, whose
// testdata/hypercase/ has the toy's registries, and toyAt is the toy's
// module, by its slash path from there.
const hcTop, toyAt = "../..", "walkthrough/sheets"

// toy makes a scratch repository with what hypercase view reads of the
// sheets toy's step 11: its go.mod, each _test.go file, archive and
// findings file under step11/, and the registry of each package there, as
// this repository's working tree has them, uncommitted, with the toy's
// module root the scratch repository's top. So the view's model moves when
// the toy does, and never with where this repository is checked out.
func toy(t *testing.T) *gittest.Repo {
	t.Helper()
	files := map[string]string{}
	add := func(p string) {
		data, err := os.ReadFile(filepath.Join(toyDir, filepath.FromSlash(p)))
		if err != nil {
			t.Fatal(err)
		}
		files[p] = string(data)
	}
	add("go.mod")
	err := fs.WalkDir(os.DirFS(toyDir), "step11", func(p string, d fs.DirEntry, err error) error {
		if err != nil || d.IsDir() {
			return err
		}
		dir := path.Dir(p)
		switch {
		case strings.HasSuffix(p, "_test.go"),
			strings.HasSuffix(p, ".txtar") && path.Base(path.Dir(dir)) == "testdata",
			strings.HasSuffix(p, ".txt") && path.Base(dir) == "checks":
			add(p)
		}
		return nil
	})
	if err != nil {
		t.Fatal(err)
	}
	maps.Copy(files, toyRegistries(t, "step11"))
	g := gittest.New(t)
	write(t, g, files)
	return g
}

// toyRegistries returns the files of the harness directories, in this
// repository's working tree, of the toy's packages in dir or below it, a
// slash path from the toy's module root, each as it is in a repository
// whose top is the toy's module root: in the harness directory that names
// its package from there, a registry recording its corpus root's path
// from there.
func toyRegistries(t *testing.T, dir string) map[string]string {
	t.Helper()
	// fromToy returns p, a slash path from this repository's top, from the
	// toy's module root, if it is there or below it.
	fromToy := func(p string) (string, bool) {
		if p == toyAt {
			return ".", true
		}
		return strings.CutPrefix(p, toyAt+"/")
	}
	files := map[string]string{}
	regs := filepath.Join(hcTop, filepath.FromSlash(root.Registries))
	langs, err := os.ReadDir(regs)
	if err != nil {
		t.Fatal(err)
	}
	for _, l := range langs {
		entries, err := os.ReadDir(filepath.Join(regs, l.Name()))
		if err != nil {
			t.Fatal(err)
		}
		for _, e := range entries {
			pkg, ok := root.PackageOfHarnessDir(e.Name())
			if !ok {
				continue
			}
			rel, ok := fromToy(pkg.Dir())
			if !ok || rel != dir && !strings.HasPrefix(rel, dir+"/") {
				continue
			}
			from := path.Join(root.Registries, l.Name(), e.Name())
			to := registry.DirOf(l.Name(), dirAt(rel))
			err := fs.WalkDir(os.DirFS(hcTop), from, func(p string, d fs.DirEntry, err error) error {
				if err != nil || d.IsDir() {
					return err
				}
				data, err := os.ReadFile(filepath.Join(hcTop, filepath.FromSlash(p)))
				if err != nil {
					return err
				}
				rest := strings.TrimPrefix(p, from+"/")
				if rest != root.RegistryFile {
					files[to+"/"+rest] = string(data)
					return nil
				}
				g, err := registry.Parse(data)
				if err != nil {
					return fmt.Errorf("the registry %s: %v", p, err)
				}
				c, ok := fromToy(g.CorpusRoot.Dir())
				if !ok {
					return fmt.Errorf("the registry %s names the corpus root %s, outside the toy", p, g.CorpusRoot)
				}
				g.CorpusRoot = dirAt(c)
				files[to+"/"+rest] = string(g.Marshal())
				return nil
			})
			if err != nil {
				t.Fatal(err)
			}
		}
	}
	if len(files) == 0 {
		t.Fatalf("no registry of this repository is of a package of the toy's %s", dir)
	}
	return files
}

// model runs hypercase view --json and decodes the model it writes.
func model(t *testing.T, g *gittest.Repo, dir string, args ...string) *view.Model {
	t.Helper()
	var m view.Model
	if err := json.Unmarshal([]byte(ok(t, g, dir, append([]string{"view", "--json"}, args...)...)), &m); err != nil {
		t.Fatal(err)
	}
	return &m
}

// TestViewModel: the model of the sheets toy's step 11, read from the
// working tree, is testdata/sheets-view.json. Committed and read from the
// commit, it is the same model, but for the revision it names.
func TestViewModel(t *testing.T) {
	t.Parallel()
	g := toy(t)
	golden(t, "sheets-view.json", ok(t, g, "step11", "view", "--json"))
	tree := model(t, g, "step11")
	if tree.Rev != (view.Rev{Name: "the working tree"}) {
		t.Errorf("the working tree's model names the revision %+v", tree.Rev)
	}
	commit := g.Commit("the toy")
	head := model(t, g, "step11", "--rev", "HEAD")
	if head.Rev != (view.Rev{Name: "HEAD", Commit: commit, Subject: "the toy"}) {
		t.Errorf("HEAD's model names the revision %+v, want HEAD at %s, with its subject", head.Rev, commit)
	}
	head.Rev = tree.Rev
	if !reflect.DeepEqual(head, tree) {
		t.Errorf("HEAD's model differs from the working tree's, which HEAD commits")
	}
}

// TestViewPageGolden: the page of the sheets toy's step 11, read from the
// working tree, is the same on every run, and testdata/sheets-view.html
// records it. The golden has the markup of chroma's CSV lexer, for a .csv
// file, and of its plaintext lexer, for a .txt file or a file without an
// extension, and no file of the page fell back to plain text.
func TestViewPageGolden(t *testing.T) {
	t.Parallel()
	g := toy(t)
	got := ok(t, g, "step11", "view")
	if again := ok(t, g, "step11", "view"); again != got {
		t.Error("two runs over the same working tree wrote different pages")
	}
	golden(t, "sheets-view.html", got)
	_, embedded, found := strings.Cut(got, `<script type="application/json" id="`+page.FilesID+`">`)
	if !found {
		t.Fatal("the page has no files")
	}
	embedded, _, _ = strings.Cut(embedded, "</script>")
	var files map[string]map[string]page.File
	if err := json.Unmarshal([]byte(embedded), &files); err != nil {
		t.Fatalf("the page's files don't decode: %v", err)
	}
	data := map[[2]string]string{}
	for _, a := range model(t, g, "step11").Archives {
		for _, s := range a.Sections {
			data[[2]string{a.Path, s.Name}] = s.Data
		}
	}
	var csv, plaintext bool
	for archive, sections := range files {
		for name, f := range sections {
			if f.Plain != "" {
				t.Errorf("%s: %s shows as plain text: %s", archive, name, f.Plain)
			}
			d, found := data[[2]string{archive, name}]
			if !found {
				t.Errorf("%s: the model has no section %s, which the page shows", archive, name)
				continue
			}
			// chroma's plaintext lexer highlights a name without an extension.
			plain, err := page.Highlight("plain", d)
			if err != nil {
				t.Fatal(err)
			}
			switch ext := path.Ext(name); {
			case ext == ".csv" && f.HTML != plain.HTML:
				csv = true
			case (ext == ".txt" || ext == "") && f.HTML == plain.HTML:
				plaintext = true
			}
		}
	}
	if !csv {
		t.Error("no .csv file of the page has markup other than chroma's plaintext lexer's, so the golden lacks its CSV lexer's markup")
	}
	if !plaintext {
		t.Error("no .txt file or file without an extension of the page has chroma's plaintext lexer's markup, so the golden lacks it")
	}
}

// TestViewWorkingTree: without --rev, the view reads the working tree, what
// is uncommitted included; with it, the revision, whatever the working
// tree holds.
func TestViewWorkingTree(t *testing.T) {
	t.Parallel()
	g := toy(t)
	g.Commit("the toy")
	write(t, g, map[string]string{"step11/testdata/sheet/fresh.txtar": "Not committed.\n-- in/sheet/A1 --\n1\n-- out/calc/go/outcome --\npassed\n"})
	has := func(m *view.Model) bool {
		for _, c := range m.Corpora {
			if slices.ContainsFunc(c.Rows, func(r view.Row) bool { return r.Input == "sheet/fresh" }) {
				return true
			}
		}
		return false
	}
	if !has(model(t, g, "step11")) {
		t.Error("the working tree's model lacks sheet/fresh, which only the working tree holds")
	}
	if has(model(t, g, "step11", "--rev", "HEAD")) {
		t.Error("HEAD's model holds sheet/fresh, which HEAD doesn't commit")
	}
}

// TestViewBase: with --base, the model holds what changed in each Case since
// that revision, naming it: an input only the working tree
// has gives its Case a hypercase that appears, and is its row group's one
// changed input, first. Without --base, the model
// holds no changes, and the page's title names one revision.
func TestViewBase(t *testing.T) {
	t.Parallel()
	g := toy(t)
	commit := g.Commit("the toy")
	write(t, g, map[string]string{"step11/testdata/sheet/fresh.txtar": "Not committed.\n-- in/sheet/A1 --\n1\n-- out/calc/go/outcome --\npassed\n-- via/parse/go/sheet/A1 --\n1\n"})
	// The view compares the revisions only with --base, and its problems
	// say so only then.
	const compares = ", and doesn't compare its hypercase's product. "
	said := func(m *view.Model) bool {
		return slices.ContainsFunc(m.Problems, func(p view.Problem) bool { return strings.Contains(p.Msg, compares) })
	}
	if m := model(t, g, "step11"); m.Changes != nil || said(m) {
		t.Errorf("without --base, the model has changes %+v, or a problem says %q: %q", m.Changes, compares, m.Problems)
	}
	m := model(t, g, "step11", "--base", "HEAD")
	if m.Changes == nil {
		t.Fatal("with --base, the model holds no changes")
	}
	if !said(m) {
		t.Errorf("with --base, no problem says %q: %q", compares, m.Problems)
	}
	if want := (view.Rev{Name: "HEAD", Commit: commit, Subject: "the toy"}); m.Changes.Base != want {
		t.Errorf("the changes' base is %+v, want %+v", m.Changes.Base, want)
	}
	var found *view.MemberChange
	for _, h := range m.Changes.Cases {
		if h.Archive != "step11/testdata/sheet/fresh.txtar" || h.Test != goTest("calc") {
			continue
		}
		for i := range h.Members {
			if h.Members[i].Input == "sheet/fresh" {
				found = &h.Members[i]
			}
		}
	}
	if found == nil || found.From != view.StandNone || found.To != view.StandHypercase || found.ToOutcome != "passed" || !slices.Equal(found.Kinds, []string{view.KindAppeared}) {
		t.Errorf("fresh × calc's change is %+v, want sheet/fresh appearing as a passed hypercase", found)
	}
	if want := []string{"step11/testdata/sheet/fresh.txtar"}; !slices.Equal(m.Changes.NewInputs, want) {
		t.Errorf("the inputs only the working tree has %v, want %v", m.Changes.NewInputs, want)
	}
	if in := m.Changes.Rows[0].Inputs; len(in) == 0 || in[0].Archive != "step11/testdata/sheet/fresh.txtar" || m.Changes.Rows[0].Changed != 1 {
		t.Errorf("the first row group %+v, want fresh, alone changed, first", m.Changes.Rows[0])
	}
	if page := ok(t, g, "step11", "view", "--base", "HEAD"); !strings.Contains(page, "<title>hypercase view: HEAD to the files on disk</title>") {
		t.Errorf("the page's title doesn't name both revisions:\n%.400s", page)
	}
}

// TestViewBaseNoModule: a base with no go.mod at the corpus root, from
// before the module was created, has no registries and no corpus, so
// every hypercase of the revision shown appears since it.
func TestViewBaseNoModule(t *testing.T) {
	t.Parallel()
	g := gittest.New(t)
	c := revisions(t, g, map[string]string{"README": "No module yet.\n"}, module(map[string]string{"x": "An input.\n-- out/calc/go/outcome --\npassed\n"}))
	m := model(t, g, "", "--base", c[0], "--rev", c[1])
	if m.Changes == nil {
		t.Fatal("with --base, the model has no changes")
	}
	if m.Changes.Base.Commit != c[0] {
		t.Errorf("the changes' base is %+v, want the commit %s", m.Changes.Base, c[0])
	}
	var found *view.MemberChange
	for _, h := range m.Changes.Cases {
		for i := range h.Members {
			if h.Archive == "testdata/sheet/x.txtar" && h.Test == goTest("calc") && h.Members[i].Input == "sheet/x" {
				found = &h.Members[i]
			}
		}
	}
	if found == nil || found.From != view.StandNone || found.To != view.StandHypercase || found.ToOutcome != "passed" || !slices.Equal(found.Kinds, []string{view.KindAppeared}) {
		t.Errorf("x × calc's change is %+v, want sheet/x appearing as a passed hypercase", found)
	}
	if want := []string{"testdata/sheet/x.txtar"}; !slices.Equal(m.Changes.NewInputs, want) {
		t.Errorf("the inputs only the revision shown has %v, want %v", m.Changes.NewInputs, want)
	}
	ok(t, g, "", "view", "--base", c[0], "--rev", c[1])
}

// TestViewOutputUnderVia: an output of an input's hypercase that sits in a
// directory named via/ in its test's out/ directory is the hypercase's output,
// not a file of a product, so its change's section is in out/, whatever
// its path: under via/ and the test's name too, as a product's is. A file
// of a morphism's product is in via/.
func TestViewOutputUnderVia(t *testing.T) {
	t.Parallel()
	g := toy(t)
	const fresh, prices = "step11/testdata/sheet/fresh.txtar", "step11/testdata/csv/prices.txtar"
	arc := func(v string) string {
		return "A fresh sheet.\n-- in/sheet/A1 --\n1\n-- out/calc/go/outcome --\npassed\n-- out/calc/go/via/notes.txt --\n" + v + "\n-- out/calc/go/via/calc/x --\n" + v + "\n"
	}
	write(t, g, map[string]string{fresh: arc("a")})
	g.Commit("fresh")
	a1 := harnessFile(t, g, prices, "via/import/go/sheet/A1")
	if data, err := readMember(t, g, a1); err != nil || string(data) != "4\n" {
		t.Fatalf("prices × import's product has no A1 of 4: %q, %v", data, err)
	}
	write(t, g, map[string]string{fresh: arc("b"), a1: "5\n"})
	m := model(t, g, "step11", "--base", "HEAD")
	sections := func(archive, test, c string) map[string]string {
		got := map[string]string{}
		for _, h := range m.Changes.Cases {
			for _, mc := range h.Members {
				if h.Archive == archive && h.Test == test && mc.Input == c {
					for _, f := range mc.Files {
						got[f.Path] = f.Section
					}
				}
			}
		}
		return got
	}
	if got, want := sections(fresh, goTest("calc"), "sheet/fresh"), map[string]string{"via/notes.txt": "out/calc/go/via/notes.txt", "via/calc/x": "out/calc/go/via/calc/x"}; !maps.Equal(got, want) {
		t.Errorf("fresh × calc's changed files, by path, have sections %v, want %v", got, want)
	}
	if got, want := sections(prices, goTest("import"), "csv/prices"), map[string]string{"via/import/sheet/A1": "via/import/go/sheet/A1"}; !maps.Equal(got, want) {
		t.Errorf("prices × import's changed files, by path, have sections %v, want %v", got, want)
	}
}

// TestViewRoot: the view finds the corpus root as the report does: --root,
// relative to the current directory, or the nearest directory, from the
// current one upward, that a registry names as its corpus root. With none,
// it asks for --root.
func TestViewRoot(t *testing.T) {
	t.Parallel()
	g := toy(t)
	want := ok(t, g, "step11", "view", "--json")
	for _, tt := range []struct{ dir, root string }{{"", "step11"}, {"step11/cli", ""}, {"step11/print", ".."}} {
		args := []string{"view", "--json"}
		if tt.root != "" {
			args = append(args, "--root", tt.root)
		}
		if got := ok(t, g, tt.dir, args...); got != want {
			t.Errorf("in %q with --root %q, the model differs from step11's", tt.dir, tt.root)
		}
	}
	fails(t, g, "", 1, []string{"view"}, "hypercase view: no registry in testdata/hypercase/ names a directory from . upward as its corpus root, at the working tree.\nName the corpus root with --root, relative to the current directory, or run the view inside one.\n")
}

// TestViewUsage: a command line view doesn't take exits 2, and a revision
// that names no commit, a directory outside a repository, a registry of a
// newer version, one of an older version, and
// an archive whose outcome file holds no outcome each exit 1, saying why.
func TestViewUsage(t *testing.T) {
	t.Parallel()
	g := toy(t)
	const usage = "usage: hypercase view [--root dir] [--base rev] [--rev rev] [--json]\n"
	fails(t, g, "step11", 2, []string{"view", "HEAD"}, "hypercase view takes no arguments, and was given 1; name the revision to compare with --base, or the one to show with --rev.\n"+usage)
	fails(t, g, "step11", 2, []string{"view", "HEAD", "--json"}, "hypercase view takes no arguments, and was given 2; name the revision to compare with --base, or the one to show with --rev.\n"+usage)
	fails(t, g, "step11", 2, []string{"view", "--nope"}, "hypercase view: unknown flag: --nope\n"+usageOf(t, []string{"view"}))
	fails(t, g, "step11", 2, []string{"view", "--json=maybe"}, `hypercase view: invalid argument "maybe" for "--json" flag: `)
	fails(t, g, "step11", 1, []string{"view", "--rev", "nope"}, "hypercase view: nope names no commit in this repository\n")
	fails(t, g, "step11", 1, []string{"view", "--rev", "--all"}, "hypercase view: --all names no commit in this repository\n")
	fails(t, g, "step11", 1, []string{"view", "--base", "nope"}, "hypercase view: nope names no commit in this repository\n")
	if r := hypercase(t, g, "step11", "view", "-h"); r.code != 0 || r.stderr != "" || !strings.Contains(r.stdout, "hypercase view [--root dir] [--base rev] [--rev rev] [--json]") {
		t.Errorf("view -h: exit %d, stdout %q, stderr %q", r.code, r.stdout, r.stderr)
	}
	outside := &gittest.Repo{Dir: t.TempDir()}
	fails(t, outside, "", 1, []string{"view"}, "hypercase view: git rev-parse: fatal: not a git repository")
	write(t, g, map[string]string{regPath("step11"): fmt.Sprintf(`{"version": %d, "corpusRoot": "step11"}`+"\n", registry.Version+1)})
	fails(t, g, "step11", 1, []string{"view"}, fmt.Sprintf("hypercase view: testdata/hypercase/go/step11/registry.json at the working tree has registry version %d, and this hypercase reads version %d.\nRun the view with the hypercase its module requires, which reads it: run the same command as go run github.com/sdboyer/hypercase/cmd/hypercase, with GOWORK=off.\n", registry.Version+1, registry.Version))
	older := toy(t)
	older.Write(map[string]string{regPath("step11"): fmt.Sprintf(`{"version": %d, "harness": "."}`+"\n", registry.Version-1)})
	fails(t, older, "step11", 1, []string{"view"}, fmt.Sprintf("hypercase view: testdata/hypercase/go/step11/registry.json at the working tree has registry version %d, and this hypercase reads version %d.\n", registry.Version-1, registry.Version))
	bad := gittest.New(t)
	write(t, bad, module(map[string]string{"bad": "An input whose hypercase's outcome file holds no outcome.\n-- in/sheet/A1 --\n1\n-- out/calc/go/outcome --\nbogus\n"}))
	fails(t, bad, "", 1, []string{"view"}, "hypercase view: testdata/sheet/bad.txtar at the working tree: out/calc/go/outcome: an outcome starts with its state")
	g.Commit("a newer registry")
	fails(t, g, "step11", 1, []string{"view", "--rev", "HEAD"}, "Run the view from HEAD's hypercase, which reads it: in a checkout of HEAD, run the same command")
}

// TestViewCorpusDirRefused: a registry that names a corpus's directory
// registration refuses, as a suite's corpus or a format's directory,
// can't be read, and the view says so, though an archive is there for it
// to show. The names checks and hypercase are reserved.
func TestViewCorpusDirRefused(t *testing.T) {
	t.Parallel()
	for _, tt := range []struct {
		dir  string
		edit func(r *registry.Registry, dir string)
		want string
	}{
		{"Sheet", func(r *registry.Registry, dir string) {
			r.Suites[0].Corpora, r.Suites[0].Paths = []string{dir}, []registry.Path{{Corpus: dir}}
		}, `the suite calc runs over the corpus "Sheet", where a corpus's directory has a name that follows the naming rule`},
		{"Sheet", func(r *registry.Registry, dir string) {
			r.Formats = []registry.Format{{Dir: dir, Description: "A sheet.", Type: registry.TypeName{Spelling: "m.Sheet", Path: "example.com/m.Sheet"}, Perturbations: []registry.Perturbation{}}}
		}, `the format m.Sheet (example.com/m.Sheet) declares the directory "Sheet", where a corpus's directory has a name that follows the naming rule`},
		{"checks", func(r *registry.Registry, dir string) {
			r.Formats = []registry.Format{{Dir: dir, Description: "A sheet.", Type: registry.TypeName{Spelling: "m.Sheet", Path: "example.com/m.Sheet"}, Perturbations: []registry.Perturbation{}}}
		}, `the format m.Sheet (example.com/m.Sheet) declares the directory "checks", where`},
		{"hypercase", func(r *registry.Registry, dir string) {
			r.Formats = []registry.Format{{Dir: dir, Description: "A sheet.", Type: registry.TypeName{Spelling: "m.Sheet", Path: "example.com/m.Sheet"}, Perturbations: []registry.Perturbation{}}}
		}, `the format m.Sheet (example.com/m.Sheet) declares the directory "hypercase", where`},
	} {
		reg := moduleRegistry()
		tt.edit(&reg, tt.dir)
		g := gittest.New(t)
		files := map[string]string{
			"go.mod":     "module example.com/m\n\ngo 1.27\n",
			"m_test.go":  "package m\n",
			regPath("."): regIn(".", reg),
		}
		// testdata/hypercase/ is the registries' directory, where no
		// archive is.
		if tt.dir != archive.RegistriesDir {
			files["testdata/"+tt.dir+"/x.txtar"] = "An input.\n-- in/sheet/A1 --\n1\n-- out/calc/go/outcome --\npassed\n"
		}
		write(t, g, files)
		fails(t, g, "", 1, []string{"view"}, "hypercase view: testdata/hypercase/go/_top/registry.json at the working tree can't be read: "+tt.want)
	}
}

// TestViewLock: the view of the working tree, find, which reads it as the
// view does, and sections read each archive's files in the harness
// directories under the corpus root's lock, shared, so each waits while an
// update, which takes it exclusively, writes them: while the test has the
// lock exclusively, each is still running a second later, and finishes
// once the test releases it. A view of a commit, whose files no update writes,
// takes no lock, and finishes while the test has it.
func TestViewLock(t *testing.T) {
	t.Parallel()
	g := gittest.New(t)
	write(t, g, module(map[string]string{"x": "An input.\n-- in/sheet/A1 --\n1\n-- out/calc/go/outcome --\npassed\n"}))
	g.Commit("x")
	lock := root.LockIn(g.Dir)
	for _, args := range [][]string{{"view", "--json"}, {"find", "sheet/x"}, {"sections", "testdata/sheet/x.txtar"}} {
		release, err := rootlock.Exclusive(lock)
		if err != nil {
			t.Fatal(err)
		}
		done := make(chan result, 1)
		go func() { done <- hypercase(t, g, "", args...) }()
		select {
		case r := <-done:
			release()
			t.Errorf("hypercase %s ran to its end while the test had the lock exclusively: exit %d\n%s", strings.Join(args, " "), r.code, r.stderr)
			continue
		case <-time.After(time.Second):
		}
		release()
		if r := <-done; r.code != 0 {
			t.Errorf("hypercase %s failed once the test released the lock: exit %d\n%s", strings.Join(args, " "), r.code, r.stderr)
		}
	}
	release, err := rootlock.Exclusive(lock)
	if err != nil {
		t.Fatal(err)
	}
	defer release()
	done := make(chan result, 1)
	go func() { done <- hypercase(t, g, "", "view", "--json", "--rev", "HEAD") }()
	select {
	case r := <-done:
		if r.code != 0 {
			t.Errorf("hypercase view --rev HEAD failed: exit %d\n%s", r.code, r.stderr)
		}
	case <-time.After(time.Minute):
		t.Errorf("hypercase view --rev HEAD waited a minute for the lock the test has")
	}
}

// TestViewDeterministic: one revision gives the same model and the same
// page, byte for byte, however often it is read. The odd module's is read
// ten times, since what map order would move there, the depths of a cycle
// of morphisms, could come out the same a few times by chance.
func TestViewDeterministic(t *testing.T) {
	t.Parallel()
	g := toy(t)
	odd := oddModule(t)
	for _, tt := range []struct {
		g     *gittest.Repo
		dir   string
		times int
	}{{g, "step11", 3}, {odd, "", 10}} {
		for _, args := range [][]string{{"view", "--json"}, {"view"}} {
			first := ok(t, tt.g, tt.dir, args...)
			for range tt.times - 1 {
				if ok(t, tt.g, tt.dir, args...) != first {
					t.Fatalf("hypercase %s gave other bytes the second time", strings.Join(args, " "))
				}
			}
		}
	}
}

// Go types of the odd module: its format's, and the two stages a cycle
// of morphisms goes between.
var (
	oddSheet = registry.TypeName{Spelling: "m.Sheet", Path: "sheets.example.com/m.Sheet"}
	oddA     = registry.TypeName{Spelling: "m.A", Path: "example.com/m.A"}
	oddB     = registry.TypeName{Spelling: "m.B", Path: "example.com/m.B"}
)

// goNode is the ID of the type node of a Go type that no name relates to
// another language's type.
func goNode(t registry.TypeName) string { return "go:" + t.Path }

// oddModule makes a repository whose corpus holds what the registries don't
// account for, and what the model must show as it is: a hypercase's files of a
// test no registry declares, in a harness directory; a gap naming a test
// none has; a section no input or hypercase has; a section that isn't UTF-8; text that would end a script element, or open
// an HTML comment, if it weren't escaped; hypercases whose outcomes contradict
// what their inputs state, both ways, and one a gap marks; an inputs file's
// range past its section's end; a hypercase with no outcome file, and one its
// suite's probe skipped with an inputs file; and a cycle of morphisms, ab
// and ba, which a run refuses but a registry records. Its suites have probes, so a hypercase whose outcome says skipped ran
// nothing.
func oddModule(t *testing.T) *gittest.Repo {
	t.Helper()
	reg := moduleRegistry()
	reg.Formats = []registry.Format{{Dir: "sheet", Description: "A sheet.", Type: oddSheet, Perturbations: []registry.Perturbation{}}}
	reg = consuming(reg, oddSheet)
	reg.Suites[0].Probe, reg.Suites[1].Probe = new(true), new(true)
	morphism := func(name string, from, to registry.TypeName, before ...string) registry.Morphism {
		return registry.Morphism{
			Name: name, Description: "Morphisms " + from.Path + ".", Input: from, Product: to, Owned: true,
			Corpora: []string{"sheet"}, Paths: []registry.Path{{Corpus: "sheet", Morphisms: append([]string{}, before...)}},
			Outputs: []registry.Output{}, ProductFiles: []registry.Output{},
		}
	}
	reg.Morphisms = []registry.Morphism{morphism("parse", oddSheet, oddA), morphism("ab", oddA, oddB, "parse"), morphism("ba", oddB, oddA, "ab", "parse")}
	files := module(map[string]string{
		"ghost":      "An input with a test nobody declares.\n-- in/sheet/A1 --\n1\n-- out/calc/go/outcome --\npassed\n-- out/ghost/go/outcome --\nfailed\ncodes X1\n",
		"gaps":       "An input whose gap names no test.\n-- in/sheet/A1 --\n1\n-- gaps --\nnowhere/go Waits on sheets#9.\n-- out/calc/go/outcome --\npassed\n-- out/evaluate/go/outcome --\nskipped no formulas\n",
		"html":       "</script><script>alert(1)</script> and <!-- in a description.\n-- in/sheet/A1 --\n</script>\n-- nowhere/x --\n</style><!--\n-- out/calc/go/outcome --\npassed\n",
		"binary":     "An input that isn't UTF-8.\n-- in/sheet/A1 --\n\xff\xfe\n-- out/calc/go/outcome --\npassed\n",
		"loop":       "A loop calc errs on, and passes.\n-- in/sheet/A1 --\n=A1\n-- flaws --\ncircular\n-- out/calc/go/outcome --\npassed\ncodes X2\nreads circular\n",
		"loop-taken": "A loop calc evaluates, and fails on.\n-- in/sheet/A1 --\n=A1\n-- flaws --\ncircular\n-- out/calc/go/outcome --\nfailed\nreads circular\n",
		"refused":    "An input calc errs on and fails, though it states nothing.\n-- in/sheet/A1 --\n1\n-- out/calc/go/outcome --\nfailed\ncodes X3\n",
		"loop-known": "A loop calc evaluates and fails on, as a known gap.\n-- in/sheet/A1 --\n=A1\n-- flaws --\ncircular\n-- gaps --\ncalc/go Errs on a loop. Waits on sheets#9.\n-- out/calc/go/failure --\nevaluated a loop\n-- out/calc/go/outcome --\nfailed\nreads circular\n",
		"past-end":   "An inputs file whose range ends past its section's last line.\n-- in/sheet/A1 --\n1\n-- out/calc/go/outcome --\npassed\n-- out/calc/go/stdout.txt --\n1\n-- out/calc/go/inputs --\nstdout.txt\n  in/sheet/A1:1-90\n",
		"no-outcome": "An input with a file and no outcome file.\n-- in/sheet/A1 --\n1\n-- out/calc/go/stdout.txt --\n1\n",
		"idle":       "An input the probe skipped, with an inputs file.\n-- in/sheet/A1 --\n1\n-- out/calc/go/outcome --\nskipped no formulas\n-- out/calc/go/inputs --\n",
	})
	files[regPath(".")] = regIn(".", reg)
	g := gittest.New(t)
	write(t, g, files)
	return g
}

// TestViewOdd: the odd module's model holds what its registries and
// archives hold, as they hold it. On the cycle of morphisms, a type's
// depth is what the walk from each type in turn, by ID, gives it. The run
// fails a hypercase whose test's verdict says failed, but where a gap
// marks it. A file of a test no registry declares is one no update writes,
// so the view leaves it out, and the test has no hypercase.
// A section that isn't UTF-8 is its bytes' base64, and those the loader
// leaves out are dropped: one it can't place, a hypercase's with no outcome
// file, and the inputs file of a hypercase that didn't run. A range past its section's end says why it
// shows no lines. A problem says it is the view's.
func TestViewOdd(t *testing.T) {
	t.Parallel()
	m := model(t, oddModule(t), "")
	if len(m.Corpora) != 1 || m.Corpora[0].Type != goNode(oddSheet) {
		t.Errorf("the corpora are %+v, want one, sheet, of the type %s", m.Corpora, oddSheet)
	}
	depths := map[string]int{}
	for _, ty := range m.Types {
		depths[ty.ID] = ty.Depth
	}
	if want := map[string]int{goNode(oddA): 2, goNode(oddB): 1, goNode(oddSheet): 0}; !reflect.DeepEqual(depths, want) {
		t.Errorf("the types' depths are %v, want %v", depths, want)
	}
	fails := map[string]bool{}
	for _, r := range m.Corpora[0].Rows {
		for _, c := range r.Hypercases {
			if c.Fails {
				fails[r.Input+" "+c.Test] = true
			}
		}
	}
	if want := map[string]bool{fmt.Sprintf("sheet/loop-taken %s", goTest("calc")): true, fmt.Sprintf("sheet/refused %s", goTest("calc")): true}; !reflect.DeepEqual(fails, want) {
		t.Errorf("the hypercases the run fails are %v, want %v", fails, want)
	}
	for _, a := range m.Archives {
		for _, sec := range a.Sections {
			data := []byte(sec.Data)
			if sec.Base64 {
				var err error
				if data, err = base64.StdEncoding.DecodeString(sec.Data); err != nil {
					t.Fatal(err)
				}
			}
			if a.Name == "binary" && sec.Name == "in/sheet/A1" && (!sec.Base64 || string(data) != "\xff\xfe\n") {
				t.Errorf("binary's in/sheet/A1 is %+v, want the base64 of its bytes", sec)
			}
			if sec.Base64 && utf8.Valid(data) {
				t.Errorf("%s's %s is base64, and its bytes are UTF-8", a.Name, sec.Name)
			}
			dropped := map[[2]string]bool{{"html", "nowhere/x"}: true, {"no-outcome", "out/calc/go/stdout.txt"}: true, {"idle", "out/calc/go/inputs"}: true}
			if want := dropped[[2]string{a.Name, sec.Name}]; sec.Dropped != want {
				t.Errorf("%s's %s is dropped: %v, want %v", a.Name, sec.Name, sec.Dropped, want)
			}
		}
	}
	var problems []string
	for _, p := range m.Problems {
		problems = append(problems, p.Where+": "+p.Msg)
	}
	var bad []string
	for _, r := range m.Corpora[0].Rows {
		for _, c := range r.Hypercases {
			for _, mp := range c.Inputs {
				for _, rg := range mp.Ranges {
					if rg.Bad != "" {
						bad = append(bad, r.Input+" "+c.Test+" "+mp.Path+": "+rg.Bad)
					}
				}
			}
		}
	}
	if want := []string{fmt.Sprintf("sheet/past-end %s stdout.txt: in/sheet/A1 has 1 line", goTest("calc"))}; !reflect.DeepEqual(bad, want) {
		t.Errorf("the bad ranges are %q, want %q", bad, want)
	}
	holds(t, "the problems", strings.Join(problems, "\n"),
		"testdata/hypercase/go/_top/sheet/ghost.hypercase/out/ghost/outcome: no update writes the member, by what the registries say, so the view leaves it out.",
		"testdata/sheet/html.txtar, nowhere/x: the view can't place the section in an input or a hypercase, and leaves it out.",
		"testdata/sheet/past-end.txtar, out/calc/inputs: the inputs file maps stdout.txt to in/sheet/A1:1-90, and in/sheet/A1 has 1 line, so the view shows no lines of the range.")
}

// TestViewOneTypeTwoCorpora: two packages' registries that give one Go
// type as the type of two corpora's formats, which no package's own
// registration can, give one type node, of the corpus first by directory,
// here sheet, and the other corpus no type. Today's behavior: such
// registries should be refused (#59), and until then the view can't show
// both.
func TestViewOneTypeTwoCorpora(t *testing.T) {
	t.Parallel()
	reg := moduleRegistry()
	reg.Formats = []registry.Format{{Dir: "sheet", Description: "A sheet.", Type: oddSheet, Perturbations: []registry.Perturbation{}}}
	reg = consuming(reg, oddSheet)
	other := moduleRegistry()
	other.RootPackage = false
	other.Formats = []registry.Format{{Dir: "sheet2", Description: "Another sheet.", Type: oddSheet, Perturbations: []registry.Perturbation{}}}
	other.Suites = []registry.Suite{{Name: "count", Description: "Counts.", Consumes: oddSheet, Corpora: []string{"sheet2"}, Paths: []registry.Path{{Corpus: "sheet2", Morphisms: []string{}}}, Probe: new(false), Outputs: []registry.Output{}}}
	files := module(map[string]string{"one": "A sheet.\n-- in/sheet/A1 --\n1\n-- out/calc/go/outcome --\npassed\n"})
	files[regPath(".")] = regIn(".", reg)
	files["b/x_test.go"] = "package b\n"
	files[regPath("b")] = regIn(".", other)
	files["testdata/sheet2/two.txtar"] = mapped("Another sheet.\n-- in/sheet2/A1 --\n1\n-- out/count/go/outcome --\npassed\n")
	g := gittest.New(t)
	write(t, g, files)
	m := model(t, g, "")
	var types, corpora []string
	for _, ty := range m.Types {
		types = append(types, ty.ID+" of "+ty.Corpus)
	}
	for _, c := range m.Corpora {
		corpora = append(corpora, c.Name+" of "+c.Type)
	}
	if want := []string{goNode(oddSheet) + " of sheet"}; !reflect.DeepEqual(types, want) {
		t.Errorf("the types are %q, want %q", types, want)
	}
	if want := []string{"sheet of " + goNode(oddSheet), "sheet2 of "}; !reflect.DeepEqual(corpora, want) {
		t.Errorf("the corpora are %q, want %q", corpora, want)
	}
	checkReferences(t, m)
}

// TestViewFlawTwoLanguages: a flaw that a Go and a Rust package of one
// directory, the module's root, both register gives that directory once
// among its packages, as the view gives packages by directory.
func TestViewFlawTwoLanguages(t *testing.T) {
	t.Parallel()
	files := module(map[string]string{"x": "An input.\n-- out/calc/go/outcome --\npassed\n"})
	other := registry.Registry{Update: mUpdate, RootPackage: true, CorpusRoot: dirAt("."), TestFiles: []string{"tests/[^.]*.rs"}, Flaws: moduleRegistry().Flaws}
	files["tests/corpus.rs"] = "// A rust package.\n"
	files[registry.PathOf("rust", dirAt("."))] = string(other.Marshal())
	g := gittest.New(t)
	write(t, g, files)
	m := model(t, g, "")
	if len(m.Flaws) != 1 || m.Flaws[0].Name != "circular" || !reflect.DeepEqual(m.Flaws[0].Packages, []string{"."}) {
		t.Errorf("the flaws are %+v, want circular, of the package . alone", m.Flaws)
	}
	checkReferences(t, m)
}

// TestViewReferences: every hypercase of the model is of a test the model
// has and its corpus shows, in the corpus's test order, and its
// outcome file, its files, its product's, its inputs file and the sections
// its ranges point into are sections of its archive; every morphism
// goes between types the model holds, every suite consumes one, and every
// path names morphisms; every owner and user is a package; and each test's
// end states count each of its hypercases once. It holds for the toy, the
// report's sheets fixture, and a corpus with what no registry accounts for.
func TestViewReferences(t *testing.T) {
	t.Parallel()
	fixture, _, b := sheets(t)
	for _, tt := range []struct {
		name string
		m    *view.Model
	}{
		{"toy", model(t, toy(t), "step11")},
		{"fixture", model(t, fixture, "step09", "--rev", b)},
		{"odd", model(t, oddModule(t), "")},
	} {
		t.Run(tt.name, func(t *testing.T) { checkReferences(t, tt.m) })
	}
}

func checkReferences(t *testing.T, m *view.Model) {
	t.Helper()
	types := map[string]bool{}
	for _, ty := range m.Types {
		types[ty.ID] = true
	}
	pkgs := map[string]bool{}
	for _, p := range m.Packages {
		pkgs[p.Dir] = true
	}
	decls := map[string]view.Test{}
	for _, c := range m.Tests {
		decls[c.Name] = c
	}
	sections := map[string]map[string]bool{}
	for _, a := range m.Archives {
		sections[a.Path] = map[string]bool{}
		for _, s := range a.Sections {
			sections[a.Path][s.Name] = true
		}
	}
	isPkg := func(what, dir string) {
		if dir != "" && !pkgs[dir] {
			t.Errorf("%s is %s, which is no package of the model", what, dir)
		}
	}
	present := map[string]int{} // test → its hypercases that exist
	for _, cp := range m.Corpora {
		if cp.Type != "" && !types[cp.Type] {
			t.Errorf("corpus %s is of the type %s, which the model doesn't hold", cp.Name, cp.Type)
		}
		for _, tr := range cp.Perturbations {
			isPkg("perturbation "+tr.Name+"'s owner", tr.Owner)
		}
		at := map[string]int{}
		for i, n := range cp.Tests {
			at[n] = i
			if _, ok := decls[n]; !ok {
				t.Errorf("corpus %s shows the test %s, which the model doesn't hold", cp.Name, n)
			}
		}
		for _, r := range cp.Rows {
			secs, ok := sections[r.Archive]
			if !ok {
				t.Errorf("input %s is in %s, which the model has no archive of", r.Input, r.Archive)
			}
			last := -1
			for _, hc := range r.Hypercases {
				i, ok := at[hc.Test]
				switch {
				case !ok:
					t.Errorf("hypercase %s %s is of a test corpus %s doesn't show", r.Input, hc.Test, cp.Name)
				case i <= last:
					t.Errorf("hypercase %s %s is out of its corpus's test order", r.Input, hc.Test)
				}
				last = i
				if !hc.Present {
					continue
				}
				present[hc.Test]++
				out := r.Prefix + "out/" + hc.Test + "/"
				want := []string{out + "outcome"}
				for _, f := range hc.Files {
					want = append(want, out+f)
				}
				for _, f := range hc.Product {
					want = append(want, r.Prefix+"via/"+hc.Test+"/"+f)
				}
				if hc.Inputs != nil {
					want = append(want, out+revmap.Name)
				}
				for _, mp := range hc.Inputs {
					for _, rg := range mp.Ranges {
						want = append(want, rg.Section)
					}
				}
				for _, s := range want {
					if !secs[s] {
						t.Errorf("hypercase %s %s names the section %s, which %s doesn't hold", r.Input, hc.Test, s, r.Archive)
					}
				}
			}
		}
	}
	for _, c := range m.Tests {
		if c.From != "" && (!types[c.From] || !types[c.To]) {
			t.Errorf("morphism %s goes from %s to %s, which the model doesn't hold both of", c.Name, c.From, c.To)
		}
		if c.Kind == view.Morphism && c.From == "" {
			t.Errorf("morphism %s goes from no type", c.Name)
		}
		if c.Kind == view.Suite && !types[c.Consumes] {
			t.Errorf("suite %s consumes %q, which the model doesn't hold", c.Name, c.Consumes)
		}
		isPkg("test "+c.Name+"'s owner", c.Owner)
		for _, u := range c.Users {
			isPkg("a user of "+c.Name, u)
		}
		for _, p := range c.Paths {
			if !slices.Contains(c.Corpora, p.Corpus) {
				t.Errorf("test %s has a path from %s, which it doesn't run over", c.Name, p.Corpus)
			}
			for _, l := range p.Morphisms {
				if decls[l].Kind != view.Morphism {
					t.Errorf("test %s's path from %s names %s, which is no morphism of the model", c.Name, p.Corpus, l)
				}
			}
		}
		n := 0
		for _, es := range c.EndStates {
			n += es.Hypercases
		}
		if n != present[c.Name] {
			t.Errorf("test %s's end states count %d hypercases, and it has %d", c.Name, n, present[c.Name])
		}
	}
}

// TestViewPage: the page is one HTML document whose elements all close,
// which holds the model as JSON, decoding to what --json writes, and loads
// nothing: its one link is its icon, hypercase's mark as a data URL, and
// no url() but one of a fragment of the page. Text that would end the
// element holding the model, or open a comment, is escaped in it.
func TestViewPage(t *testing.T) {
	t.Parallel()
	for _, tt := range []struct {
		name string
		g    *gittest.Repo
		dir  string
	}{{"toy", toy(t), "step11"}, {"odd", oddModule(t), ""}} {
		t.Run(tt.name, func(t *testing.T) {
			page := ok(t, tt.g, tt.dir, "view")
			if !strings.HasPrefix(page, "<!doctype html>\n") || !strings.HasSuffix(page, "</html>\n") {
				t.Fatalf("the page is not one HTML document:\n%.300s", page)
			}
			if n, m := strings.Count(page, "</script>"), strings.Count(page, "</style>"); n != 3 || m != 1 {
				t.Errorf("the page ends %d script elements and %d style elements, and holds 3 and 1", n, m)
			}
			if n := strings.Count(page, brand.IconLink); n != 1 {
				t.Errorf("the page holds its icon link %d times, want once", n)
			}
			rest := strings.Replace(page, brand.IconLink, "", 1)
			lacks(t, "the page", rest, " src=", "<link", "@import", "fetch(", "XMLHttpRequest", "<iframe", "<!--")
			if u := regexp.MustCompile(`url\(\s*['"]?[^#'"\s]`).FindString(rest); u != "" {
				t.Errorf("the page loads through %q; a url() names only a fragment of the page", u)
			}
			const open = `<script type="application/json" id="model">`
			i := strings.Index(page, open)
			if i < 0 {
				t.Fatal("the page holds no model")
			}
			embedded := page[i+len(open):]
			embedded = embedded[:strings.Index(embedded, "</script>")]
			var fromPage, fromJSON any
			if err := json.Unmarshal([]byte(embedded), &fromPage); err != nil {
				t.Fatalf("the page's model doesn't decode: %v", err)
			}
			if err := json.Unmarshal([]byte(ok(t, tt.g, tt.dir, "view", "--json")), &fromJSON); err != nil {
				t.Fatal(err)
			}
			if !reflect.DeepEqual(fromPage, fromJSON) {
				t.Error("the page's model differs from what view --json writes")
			}
			checkElements(t, page)
		})
	}
}

// checkElements parses a page's elements, with its scripts' and style
// sheets' text left out, and fails unless each closes in order and the
// page holds the elements its script renders into. encoding/xml reads the
// page in its HTML mode; hypercase takes no HTML parser as a dependency for
// one test.
func checkElements(t *testing.T, page string) {
	t.Helper()
	body := regexp.MustCompile(`(?s)(<(script|style)[^>]*>).*?(</(script|style)>)`).ReplaceAllString(page, "$1$3")
	d := xml.NewDecoder(strings.NewReader(body))
	d.Strict = false
	d.Entity = xml.HTMLEntity
	void := map[string]bool{"meta": true, "link": true, "br": true, "input": true}
	var stack []string
	ids := map[string]bool{}
	for {
		tok, err := d.RawToken()
		if errors.Is(err, io.EOF) {
			break
		}
		if err != nil {
			t.Fatalf("the page doesn't parse: %v", err)
		}
		switch tok := tok.(type) {
		case xml.StartElement:
			for _, a := range tok.Attr {
				if a.Name.Local == "id" {
					ids[a.Value] = true
				}
			}
			if !void[tok.Name.Local] {
				stack = append(stack, tok.Name.Local)
			}
		case xml.EndElement:
			if len(stack) == 0 || stack[len(stack)-1] != tok.Name.Local {
				t.Fatalf("the page closes %s where %v is open", tok.Name.Local, stack)
			}
			stack = stack[:len(stack)-1]
		}
	}
	if len(stack) > 0 {
		t.Errorf("the page leaves %v open", stack)
	}
	for _, id := range []string{"top", "controls", "matrix", "legend", "hypercase", "hypercase-body", "pop", "model", "files"} {
		if !ids[id] {
			t.Errorf("the page has no element with the id %s", id)
		}
	}
}

// TestViewChecks: a package's checks are those its registry lists, each
// with its committed findings. One whose findings file the loader can't
// parse is unread, with the problem that says why in the view's words.
func TestViewChecks(t *testing.T) {
	t.Parallel()
	g := gittest.New(t)
	write(t, g, findingsModule(
		[]registry.Check{{Name: "codes", Description: "Counts codes."}, {Name: "loops", Description: "Counts loops."}},
		map[string]string{"codes": "X1\nX2\n", "loops": "X2\nX1\n"}))
	m := model(t, g, "")
	if len(m.Packages) != 1 {
		t.Fatalf("the packages are %#v, want one", m.Packages)
	}
	type check struct {
		name     string
		findings []string
		read     bool
	}
	var got []check
	for _, c := range m.Packages[0].Checks {
		got = append(got, check{c.Name, c.Findings, c.Read})
	}
	want := []check{{"codes", []string{"X1", "X2"}, true}, {"loops", nil, false}}
	if !reflect.DeepEqual(got, want) {
		t.Errorf("the package's checks are %#v, want %#v", got, want)
	}
	if len(m.Problems) != 1 || m.Problems[0] != (view.Problem{Where: "testdata/hypercase/go/_top/checks/loops.txt", Msg: "the findings file isn't as an update writes it: line 2 sorts before line 1. So the view shows none of the check's findings here."}) {
		t.Errorf("the problems are %+v", m.Problems)
	}
}

// TestViewLockFile: an editor's lock file in the working tree, a dangling
// link named .#<name>.txtar, and a copy of a file's metadata, ._<name>.txtar,
// have names Go ignores, so the view passes over them, as the run does,
// and shows the one archive.
func TestViewLockFile(t *testing.T) {
	t.Parallel()
	g := gittest.New(t)
	write(t, g, module(map[string]string{"loop": "A loop.\n-- in/sheet/A1 --\n=A1\n-- out/calc/go/outcome --\npassed\n"}))
	if err := os.Symlink("someone@host.1234:1700000000", filepath.Join(g.Dir, "testdata", "sheet", ".#loop.txtar")); err != nil {
		t.Fatal(err)
	}
	write(t, g, map[string]string{"testdata/sheet/._loop.txtar": "Metadata.\n-- out/calc/go/outcome --\nfailed\n"})
	m := model(t, g, "")
	var paths []string
	for _, a := range m.Archives {
		paths = append(paths, a.Path)
	}
	if want := []string{"testdata/sheet/loop.txtar"}; !slices.Equal(paths, want) || len(m.Problems) != 0 {
		t.Errorf("the view shows the archives %q, with the problems %+v; want %q, and none", paths, m.Problems, want)
	}
}

// TestViewUsedMorphism: a morphism no registry owns, which two packages
// use, each over its own corpus, runs over both, with both packages' paths,
// and its users, in their packages' order, list the rest of its
// declaration alike. A package runs, writes and judges only the tests it
// owns, so no update writes such a morphism's hypercases: it has none, and the
// view predicts each end state it could reach with no hypercase of it, stopped
// at the morphism before it on one package's path among them.
func TestViewUsedMorphism(t *testing.T) {
	t.Parallel()
	sheet2 := registry.TypeName{Spelling: "m.Sheet2", Path: "example.com/m.Sheet2"}
	used := func(corpus string, before ...string) registry.Morphism {
		return registry.Morphism{
			Name: "resolve", Description: "Resolves a sheet.", Input: oddSheet, Product: oddA,
			Corpora: []string{corpus}, Paths: []registry.Path{{Corpus: corpus, Morphisms: append([]string{}, before...)}},
			Outputs: []registry.Output{}, ProductFiles: []registry.Output{},
		}
	}
	reg := moduleRegistry()
	reg.Formats = []registry.Format{{Dir: "sheet", Description: "A sheet.", Type: oddSheet, Perturbations: []registry.Perturbation{}}}
	reg.Morphisms = []registry.Morphism{used("sheet")}
	reg = consuming(reg, oddSheet)
	other := moduleRegistry()
	other.RootPackage = false
	other.Formats = []registry.Format{{Dir: "sheet2", Description: "Another sheet.", Type: sheet2, Perturbations: []registry.Perturbation{}}}
	other.Suites = []registry.Suite{}
	other.Morphisms = []registry.Morphism{
		{
			Name: "convert", Description: "Converts.", Input: sheet2, Product: oddSheet, Owned: true,
			Corpora: []string{"sheet2"}, Paths: []registry.Path{{Corpus: "sheet2", Morphisms: []string{}}},
			Outputs: []registry.Output{{Pattern: "error.txt", Description: "Why not.", Inputs: registry.InputsAll}}, ProductFiles: []registry.Output{},
		},
		used("sheet2", "convert"),
	}
	files := module(map[string]string{"one": "A sheet.\n-- in/sheet/A1 --\n1\n-- out/calc/go/outcome --\npassed\n"})
	files[regPath(".")] = regIn(".", reg)
	files["b/x_test.go"] = "package b\n"
	files[regPath("b")] = regIn(".", other)
	files["testdata/sheet2/two.txtar"] = mapped("Another sheet.\n-- in/sheet2/A1 --\nx\n-- out/convert/go/error.txt --\nno\n-- out/convert/go/outcome --\npassed\n")
	g := gittest.New(t)
	write(t, g, files)
	m := model(t, g, "")
	checkReferences(t, m)
	i := slices.IndexFunc(m.Tests, func(c view.Test) bool { return c.Name == goTest("resolve") })
	if i < 0 {
		t.Fatal("the model has no test resolve")
	}
	c := m.Tests[i]
	if want := []string{"sheet", "sheet2"}; !reflect.DeepEqual(c.Corpora, want) {
		t.Errorf("resolve runs over %q, want %q", c.Corpora, want)
	}
	if want := []view.Path{{Corpus: "sheet", Morphisms: []string{}}, {Corpus: "sheet2", Morphisms: []string{goTest("convert")}}}; !reflect.DeepEqual(c.Paths, want) {
		t.Errorf("resolve's paths are %+v, want %+v", c.Paths, want)
	}
	if want := []string{".", "b"}; c.Owner != "" || !reflect.DeepEqual(c.Users, want) {
		t.Errorf("resolve's owner is %q and its users %q, want none and %q", c.Owner, c.Users, want)
	}
	if got := plainText(c.Description); got != "Resolves a sheet." {
		t.Errorf("resolve's description is %q, want its users'", got)
	}
	if len(m.Problems) != 0 {
		t.Errorf("the problems are %+v, want none", m.Problems)
	}
	for _, corpus := range m.Corpora {
		for _, row := range corpus.Rows {
			for _, hc := range row.Hypercases {
				if hc.Test == goTest("resolve") && hc.Present {
					t.Errorf("%s has a hypercase of resolve, which no update writes: %+v", row.Input, hc)
				}
			}
		}
	}
	j := slices.IndexFunc(c.EndStates, func(es view.EndState) bool { return es.State == "stopped" && es.Morphism == goTest("convert") })
	if j < 0 || c.EndStates[j].Basis != view.Possible || c.EndStates[j].Hypercases != 0 {
		t.Errorf("resolve's end states are %+v, want stopped convert possible, with no hypercase", c.EndStates)
	}
}

// TestViewStrayGap: a gap naming a test no registry lists, as a
// mistyped name does, gives its test the corpus the gap lies in, and
// reaches its own input alone; the corpus's other inputs are unreached,
// as by a test that doesn't run over it.
func TestViewStrayGap(t *testing.T) {
	t.Parallel()
	g := toy(t)
	const divide = "step11/testdata/sheet/divide.txtar"
	data, err := os.ReadFile(filepath.Join(g.Dir, filepath.FromSlash(divide)))
	if err != nil {
		t.Fatal(err)
	}
	if strings.Contains(string(data), "-- gaps --") {
		t.Fatal("divide.txtar has gaps already")
	}
	write(t, g, map[string]string{divide: string(data) + "-- gaps --\nevalute/go Waits on sheets#7.\n"})
	m := model(t, g, "step11")
	i := slices.IndexFunc(m.Tests, func(c view.Test) bool { return c.Name == goTest("evalute") })
	if i < 0 || m.Tests[i].Kind != "" || !reflect.DeepEqual(m.Tests[i].Corpora, []string{"sheet"}) {
		t.Fatalf("the model's tests %+v, want evalute, which no registry lists, over sheet", m.Tests)
	}
	at := slices.Index(m.Matrix.Tests, goTest("evalute"))
	for _, g := range m.Matrix.Rows {
		for _, in := range g.Inputs {
			if in.Corpus != "sheet" {
				continue
			}
			want := view.NotRun
			if in.Archive == divide {
				want = ""
			}
			if got := in.Cases[at].Unreached; got != want {
				t.Errorf("%s × evalute: unreached %q, want %q", in.Name, got, want)
			}
		}
	}
}

// TestViewUnownedMorphismNoCorpus: a morphism no package owns, which
// every registry that uses it lists over no corpus, is a test over a list
// of no corpora, not over none, as the page reads it.
func TestViewUnownedMorphismNoCorpus(t *testing.T) {
	t.Parallel()
	g := toy(t)
	edits := map[string]string{}
	for _, p := range []string{regPath("step11"), regPath("step11/cli"), regPath("step11/print")} {
		data, err := os.ReadFile(filepath.Join(g.Dir, filepath.FromSlash(p)))
		if err != nil {
			t.Fatal(err)
		}
		var reg map[string]any
		if err := json.Unmarshal(data, &reg); err != nil {
			t.Fatal(err)
		}
		found := false
		for _, l := range reg["morphisms"].([]any) {
			if l := l.(map[string]any); l["name"] == "import" {
				l["owned"], l["corpora"], l["paths"], found = false, []any{}, []any{}, true
			}
		}
		if !found {
			t.Fatalf("%s lists no morphism import", p)
		}
		out, err := json.Marshal(reg)
		if err != nil {
			t.Fatal(err)
		}
		edits[p] = string(out)
	}
	write(t, g, edits)
	m := model(t, g, "step11")
	i := slices.IndexFunc(m.Tests, func(c view.Test) bool { return c.Name == goTest("import") })
	if i < 0 || m.Tests[i].Owner != "" || m.Tests[i].Corpora == nil || len(m.Tests[i].Corpora) != 0 {
		t.Fatalf("the model's tests %+v, want import, which no package owns, over a list of no corpora", m.Tests)
	}
}

// TestViewNotRunInputs: an inputs file an earlier run left beside a hypercase
// that didn't run is among the hypercase's files, which the run fails, so the
// page opens the hypercase to show it.
func TestViewNotRunInputs(t *testing.T) {
	t.Parallel()
	g := toy(t)
	const openQuote = "step11/testdata/csv/open-quote.txtar"
	if _, err := readMember(t, g, harnessFile(t, g, openQuote, "out/calc/go/outcome")); err != nil {
		t.Fatalf("open-quote × calc has no outcome file to put an inputs file beside: %v", err)
	}
	write(t, g, map[string]string{harnessFile(t, g, openQuote, "out/calc/go/inputs"): ""})
	m := model(t, g, "step11")
	for _, c := range m.Corpora {
		for _, r := range c.Rows {
			if r.Input != "csv/open-quote" {
				continue
			}
			for _, hc := range r.Hypercases {
				if hc.Test == goTest("calc") && !slices.Contains(hc.Files, revmap.Name) {
					t.Errorf("open-quote × calc's files %v, want its inputs file among them", hc.Files)
				}
			}
		}
	}
	at := slices.Index(m.Matrix.Tests, goTest("calc"))
	for _, g := range m.Matrix.Rows {
		for _, in := range g.Inputs {
			if in.Archive == openQuote {
				if mb := in.Cases[at].Members[0]; !mb.Opens || mb.Standing != view.StandStopped {
					t.Errorf("open-quote × calc's base %+v, want stopped, and opened", mb)
				}
			}
		}
	}
}

// TestViewNoProbeSkippedNoInputs: a hypercase whose outcome says skipped, in a
// test that skips no hypercase, and that has no inputs file, is reported as
// one a run runs, which has one, with why the run runs it.
func TestViewNoProbeSkippedNoInputs(t *testing.T) {
	t.Parallel()
	g := toy(t)
	const loop = "step11/testdata/csv/loop.txtar"
	outcome, inputs := harnessFile(t, g, loop, "out/import/go/outcome"), harnessFile(t, g, loop, "out/import/go/inputs")
	data, err := readMember(t, g, outcome)
	if err != nil {
		t.Fatal(err)
	}
	if _, err := readMember(t, g, inputs); string(data) != "passed\n" || err != nil {
		t.Fatal("csv/loop × import's outcome isn't passed, or it has no inputs file")
	}
	write(t, g, map[string]string{outcome: "skipped no formulas\n"})
	removeMember(t, g, inputs)
	m := model(t, g, "step11")
	const want = "the hypercase is skipped, under a test that skips no input, so a run runs it, and it has no inputs file, which every hypercase a run runs has. So the view shows no ranges for its files."
	for _, p := range m.Problems {
		if p.Where == loop+", out/import/" && p.Msg == want {
			return
		}
	}
	t.Errorf("no problem %q of csv/loop × import among %+v", want, m.Problems)
}

// TestViewNoProbeSkipped: an outcome that says skipped in a test with
// no probe, a morphism or a suite whose registry records none, is one the run
// runs and fails: the hypercase is one the run fails, its member a hypercase, and its inputs
// file one the run reads, not a file it fails, whose maps the model
// holds, and of which the loader records no problem.
func TestViewNoProbeSkipped(t *testing.T) {
	t.Parallel()
	for _, tt := range []struct{ archive, test, from string }{
		{"step11/testdata/csv/loop.txtar", "import", "passed"},
		{"step11/testdata/sheet/prices.txtar", "evaluate", "passed"},
	} {
		t.Run(tt.test, func(t *testing.T) {
			t.Parallel()
			g := toy(t)
			id := archive.NewTestID(tt.test, lang.Go)
			outcome := harnessFile(t, g, tt.archive, archive.InputID{}.Out(id, archive.OutcomeFile).String())
			inputs := archive.InputID{}.Out(id, revmap.Name).String()
			data, err := readMember(t, g, outcome)
			if err != nil {
				t.Fatal(err)
			}
			if string(data) != tt.from+"\n" {
				t.Fatalf("%s's %s outcome isn't %q", tt.archive, tt.test, tt.from)
			}
			write(t, g, map[string]string{outcome: "skipped no formulas\n"})
			m := model(t, g, "step11")
			found := false
			for _, c := range m.Corpora {
				for _, r := range c.Rows {
					for _, hc := range r.Hypercases {
						if r.Archive == tt.archive && r.Prefix == "" && hc.Test == id.String() {
							found = true
							if hc.State != "skipped" || !hc.Fails || slices.Contains(hc.Files, "inputs") || hc.Inputs == nil {
								t.Errorf("%+v, want skipped, failed by the run, no inputs file among its files, and its inputs file's maps", hc)
							}
						}
					}
				}
			}
			if !found {
				t.Fatal("no such hypercase")
			}
			for _, p := range m.Problems {
				if strings.HasPrefix(p.Where, tt.archive+", ") && strings.Contains(p.Where, inputs) {
					t.Errorf("the loader records a problem of the hypercase's inputs file: %+v", p)
				}
			}
			for _, a := range m.Archives {
				for _, sec := range a.Sections {
					if a.Path == tt.archive && sec.Name == inputs && sec.Dropped {
						t.Error("the loader drops the hypercase's inputs file")
					}
				}
			}
			at := slices.Index(m.Matrix.Tests, id.String())
			for _, g := range m.Matrix.Rows {
				for _, in := range g.Inputs {
					if in.Archive == tt.archive {
						if h := in.Cases[at]; h.Members[0].Standing != view.StandHypercase || h.Failed != 1 || h.NA != 0 {
							t.Errorf("its hypercase %+v, want a hypercase the run fails", h)
						}
					}
				}
			}
		})
	}
}

// plainText returns linked text's text alone.
func plainText(t view.Text) string {
	var b strings.Builder
	for _, s := range t {
		b.WriteString(s.Text)
	}
	return b.String()
}

// sharedNegative is a base whose gap under calc a variant/* line marks in
// its hand-written variants: doubled commits the base's failure, and moved
// another, with no line of its own.
const sharedNegative = "A1 is a negative number.\n-- in/sheet/A1 --\n=-3\n" +
	"-- gaps --\ncalc/go A negative number is valid. Waits on sheets#3.\nvariant/* calc/go A negative number is valid. Waits on sheets#3.\n" +
	"-- out/calc/go/failure --\ncalc failed: A1: unexpected \"-\"\n-- out/calc/go/inputs --\n-- out/calc/go/outcome --\nfailed\n" +
	"-- variant/doubled/about --\nB1 doubles A1.\n-- variant/doubled/in/sheet/B1 --\n=A1*2\n" +
	"-- variant/doubled/out/calc/go/failure --\ncalc failed: A1: unexpected \"-\"\n-- variant/doubled/out/calc/go/inputs --\n-- variant/doubled/out/calc/go/outcome --\nfailed\n" +
	"-- variant/moved/about --\nThe number is in B1.\n-- variant/moved/in/sheet/B1 --\n=-3\n-- variant/moved/delete --\nsheet/A1\n" +
	"-- variant/moved/out/calc/go/failure --\ncalc failed: B1: unexpected \"-\"\n-- variant/moved/out/calc/go/inputs --\n-- variant/moved/out/calc/go/outcome --\nfailed\n"

// TestViewSharedGaps: the model shows a hand-written variant's hypercase that a
// variant/* line of the base's marks as a known gap, with the line's text,
// and the line the base's; one whose failure differs it shows
// failing, with no gap; and a variant/* line that marks no hypercase, which the
// run fails, is a problem, saying why: no variant commits the base's
// failure, or the base commits none, its hypercase passing. A variant's hypercase
// the model leaves out, with files and no outcome, shows no gap, and the
// line that marks it by its failure isn't one that marks none.
func TestViewSharedGaps(t *testing.T) {
	t.Parallel()
	files := module(map[string]string{
		"negative": sharedNegative,
		"lonely":   "A1 is a negative number, with no variant.\n-- in/sheet/A1 --\n=-3\n-- gaps --\ncalc/go A negative number is valid. Waits on sheets#3.\nvariant/* calc/go A negative number is valid. Waits on sheets#3.\n-- out/calc/go/failure --\ncalc failed: A1: unexpected \"-\"\n-- out/calc/go/inputs --\n-- out/calc/go/outcome --\nfailed\n",
		"fixed": "A1 is a positive number, which calc evaluates.\n-- in/sheet/A1 --\n3\n-- gaps --\ncalc/go A negative number is valid. Waits on sheets#3.\nvariant/* calc/go A negative number is valid. Waits on sheets#3.\n-- out/calc/go/inputs --\n-- out/calc/go/outcome --\npassed\n" +
			"-- variant/doubled/about --\nB1 doubles A1.\n-- variant/doubled/in/sheet/B1 --\n=A1*2\n-- variant/doubled/out/calc/go/inputs --\n-- variant/doubled/out/calc/go/outcome --\npassed\n",
		"dropped": filtered(sharedNegative, "^variant/moved/|^variant/doubled/out/calc/go/outcome$"),
		// doubled commits the base's failure, and an outcome that says
		// panicked, which the line doesn't mark.
		"burst": strings.Replace(filtered(sharedNegative, "^variant/moved/"), "-- variant/doubled/out/calc/go/outcome --\nfailed\n", "-- variant/doubled/out/calc/go/outcome --\npanicked\n", 1),
		// Today a variant's own line still shows its gap on a hypercase left
		// out: #161.
		"owned": strings.Replace(filtered(sharedNegative, "^variant/moved/|^variant/doubled/out/calc/go/outcome$"), "-- variant/doubled/about --", "-- variant/doubled/gaps --\ncalc/go A negative number in B1 is valid. Waits on sheets#3.\n-- variant/doubled/about --", 1),
	})
	g := gittest.New(t)
	write(t, g, files)
	m := model(t, g, "")
	got := map[string]string{}
	for _, r := range m.Corpora[0].Rows {
		for _, c := range r.Hypercases {
			if c.Test == goTest("calc") {
				got[r.Input] = fmt.Sprintf("gap %q knownGap %v shared %v fails %v", plainGap(c.Gap), c.KnownGap, c.Shared, c.Fails)
			}
		}
	}
	const text = "A negative number is valid. Waits on sheets#3."
	want := map[string]string{
		"sheet/burst":                    fmt.Sprintf("gap %q knownGap true shared false fails false", text),
		"sheet/burst/variant/doubled":    `gap "" knownGap false shared false fails true`,
		"sheet/dropped":                  fmt.Sprintf("gap %q knownGap true shared false fails false", text),
		"sheet/fixed":                    fmt.Sprintf("gap %q knownGap false shared false fails true", text),
		"sheet/fixed/variant/doubled":    `gap "" knownGap false shared false fails false`,
		"sheet/lonely":                   fmt.Sprintf("gap %q knownGap true shared false fails false", text),
		"sheet/negative":                 fmt.Sprintf("gap %q knownGap true shared false fails false", text),
		"sheet/negative/variant/doubled": fmt.Sprintf("gap %q knownGap true shared true fails false", text),
		"sheet/negative/variant/moved":   `gap "" knownGap false shared false fails true`,
		"sheet/owned":                    fmt.Sprintf("gap %q knownGap true shared false fails false", text),
		"sheet/owned/variant/doubled":    `gap "A negative number in B1 is valid. Waits on sheets#3." knownGap false shared false fails false`,
	}
	if !reflect.DeepEqual(got, want) {
		t.Errorf("the calc hypercases are %v, want %v", got, want)
	}
	var problems []string
	for _, p := range m.Problems {
		problems = append(problems, p.Where+": "+p.Msg)
	}
	if want := []string{
		"testdata/sheet/burst.txtar, gaps, line 2: the line marks the hypercase of calc/go in each hand-written variant whose failure is the base's, and it marks none: each hand-written variant's hypercase of calc/go that commits the base's failure, and that the variant's own gaps don't mark, commits an outcome that says panicked, which the line doesn't mark. The run fails such a line.",
		"testdata/sheet/dropped.txtar, variant/doubled/out/calc/: the archive commits files and no outcome file. A hypercase exists where its outcome file does, so the view shows no hypercase here.",
		"testdata/sheet/fixed.txtar, gaps, line 2: the line marks the hypercase of calc/go in each hand-written variant whose failure is the base's, and it marks none: the base's hypercase of calc/go commits no failure. The run fails such a line.",
		"testdata/sheet/lonely.txtar, gaps, line 2: the line marks the hypercase of calc/go in each hand-written variant whose failure is the base's, and it marks none: no hand-written variant's hypercase of calc/go that the variant's own gaps don't mark commits the base's failure. The run fails such a line.",
		"testdata/sheet/owned.txtar, variant/doubled/out/calc/: the archive commits files and no outcome file. A hypercase exists where its outcome file does, so the view shows no hypercase here.",
		"testdata/sheet/owned.txtar, gaps, line 2: the line marks the hypercase of calc/go in each hand-written variant whose failure is the base's, and it marks none: no hand-written variant's hypercase of calc/go that the variant's own gaps don't mark commits the base's failure. The run fails such a line.",
	}; !reflect.DeepEqual(problems, want) {
		t.Errorf("the problems are %q, want %q", problems, want)
	}
}

// TestSharedGapMove: a gap that moves between a hand-written variant's own
// line and the base's variant/* line, with the same text, is the same gap,
// so the view counts no change to the hypercase, either way; a change to the
// gap's text it counts. The report's list of changes has no notion of a
// change to a gap: it doesn't name the hypercase even where the text
// changes.
func TestSharedGapMove(t *testing.T) {
	t.Parallel()
	g := gittest.New(t)
	const shared = "variant/* calc/go A negative number is valid. Waits on sheets#3.\n"
	// moved fails otherwise, and no line marks it, so it is left out.
	negative := filtered(sharedNegative, "^variant/moved/")
	own := strings.Replace(strings.Replace(negative, shared, "", 1), "-- variant/doubled/about --", "-- variant/doubled/gaps --\ncalc/go A negative number is valid. Waits on sheets#3.\n-- variant/doubled/about --", 1)
	write(t, g, module(map[string]string{"negative": own}))
	a := g.Commit("doubled's own line marks its hypercase")
	write(t, g, module(map[string]string{"negative": negative}))
	b := g.Commit("the base's variant/* line marks it")
	write(t, g, module(map[string]string{"negative": strings.Replace(negative, shared, "variant/* calc/go A negative number is valid. Waits on sheets#4.\n", 1)}))
	c := g.Commit("the variant/* line's text changes")
	doubled := func(base, rev string) *view.MemberChange {
		t.Helper()
		m := model(t, g, "", "--base", base, "--rev", rev)
		if m.Changes == nil {
			t.Fatalf("the model from %s to %s has no changes", base, rev)
		}
		for _, h := range m.Changes.Cases {
			for i, mc := range h.Members {
				if mc.Input == "sheet/negative/variant/doubled" && h.Test == goTest("calc") {
					return &h.Members[i]
				}
			}
		}
		return nil
	}
	if mc := doubled(a, b); mc != nil {
		t.Errorf("the view counts doubled's hypercase of calc as changed, though its gap only moved to the base's variant/* line: %+v", *mc)
	}
	if mc := doubled(b, a); mc != nil {
		t.Errorf("the view counts doubled's hypercase of calc as changed, though its gap only moved to its own line: %+v", *mc)
	}
	if mc := doubled(b, c); mc == nil || !slices.Contains(mc.Kinds, view.KindGap) {
		t.Errorf("the view doesn't count the change to doubled's gap's text: %+v", mc)
	}
	if md := ok(t, g, "", "report", "--format", "markdown", b, c); strings.Contains(md, "sheet/negative/variant/doubled") {
		t.Errorf("the Markdown report names doubled, whose hypercase changed only in its gap's text:\n%s", md)
	}
}

// plainGap is a gap's text, less its links.
func plainGap(t view.Text) string {
	var b strings.Builder
	for _, s := range t {
		b.WriteString(s.Text)
	}
	return b.String()
}

// TestReportSharedGap: the report shows a changed hypercase of a hand-written
// variant that a variant/* line of the base's marks as a known gap, by the
// base's line, in Markdown and on its page, and the gap's closing by the
// same line when the hypercase passes; and, in Markdown's list of failing
// hypercases, a hypercase the line marks whose committed outcome says passed.
func TestReportSharedGap(t *testing.T) {
	t.Parallel()
	g := gittest.New(t)
	without := strings.Replace(sharedNegative, "-- variant/doubled/about --", "-- variant/moved/gaps --\ncalc/go A negative number in B1 is valid. Waits on sheets#3.\n-- variant/doubled/about --", 1)
	without = filtered(without, "^variant/doubled/")
	write(t, g, module(map[string]string{"negative": without}))
	a := g.Commit("a")
	marked := strings.Replace(sharedNegative, "-- variant/doubled/about --", "-- variant/moved/gaps --\ncalc/go A negative number in B1 is valid. Waits on sheets#3.\n-- variant/doubled/about --", 1)
	write(t, g, module(map[string]string{"negative": marked}))
	b := g.Commit("b")
	md := ok(t, g, "", "report", "--format", "markdown", a, b)
	if want := "- `sheet/negative/variant/doubled` `calc/go`: `failed`, known gap (the base's `variant/*` line): A negative number is valid\\. Waits on [sheets\\#3](<" + strings.Replace(sheetsLink, "$1", "3", 1) + ">)\\."; !strings.Contains(md, want) {
		t.Errorf("the Markdown report lacks %q:\n%s", want, md)
	}
	if strings.Count(md, "(the base's `variant/*` line)") != 1 {
		t.Errorf("the Markdown report labels other than doubled's hypercase by the base's variant/* line:\n%s", md)
	}
	page := ok(t, g, "", "report", a, b)
	if !strings.Contains(page, `<span class="badge">known gap</span> <span class="note">the base's <code>variant/*</code> line:</span> A negative number is valid.`) {
		i := strings.Index(page, `class="gap"`)
		t.Errorf("the report's page doesn't label doubled's known gap by the base's variant/* line:\n%s", page[max(i, 0):min(max(i, 0)+400, len(page))])
	}
	// The matrix labels doubled's hypercase alone: the base's hypercase is marked
	// by its own line, and moved's by moved's.
	if cell := `<div class="gap"><span class="note">the base's <code>variant/*</code> line:</span> A negative number is valid.`; strings.Count(page, cell) != 1 {
		i := strings.Index(page, `<table`)
		t.Errorf("the report's matrix labels other than doubled's hypercase by the base's variant/* line, or not doubled's:\n%s", page[max(i, 0):])
	}

	// At c, doubled's hypercase passes, so the base's line no longer marks it.
	passes := filtered(marked, "^variant/doubled/out/calc/")
	passes = strings.Replace(passes, "-- variant/doubled/in/sheet/B1 --", "-- variant/doubled/out/calc/go/inputs --\n-- variant/doubled/out/calc/go/outcome --\npassed\n-- variant/doubled/in/sheet/B1 --", 1)
	write(t, g, module(map[string]string{"negative": passes}))
	c := g.Commit("c")
	md = ok(t, g, "", "report", "--format", "markdown", b, c)
	for _, want := range []string{
		"Known gap closed (the base's `variant/*` line): A negative number is valid\\.",
		"- `sheet/negative/variant/doubled` `calc/go`: the base's `variant/*` line: A negative number is valid\\.",
	} {
		if !strings.Contains(md, want) {
			t.Errorf("the Markdown report lacks %q:\n%s", want, md)
		}
	}
	page = ok(t, g, "", "report", b, c)
	if want := `<span class="badge">known gap closed</span> <span class="note">the base's <code>variant/*</code> line:</span> A negative number is valid.`; !strings.Contains(page, want) {
		i := strings.Index(page, `known gap closed`)
		t.Errorf("the report's page doesn't label the closed gap by the base's variant/* line:\n%s", page[max(i, 0):min(max(i, 0)+400, len(page))])
	}

	// At d, doubled's outcome says passed beside the base's failure, so
	// the line marks a hypercase whose test passed, which fails.
	write(t, g, module(map[string]string{"negative": strings.Replace(marked, "-- variant/doubled/out/calc/go/outcome --\nfailed\n", "-- variant/doubled/out/calc/go/outcome --\npassed\n", 1)}))
	d := g.Commit("d")
	md = ok(t, g, "", "report", "--format", "markdown", b, d)
	if want := "- `sheet/negative/variant/doubled` `calc/go`: `passed`, closed gap (the base's `variant/*` line): A negative number is valid\\."; !strings.Contains(md, want) {
		t.Errorf("the Markdown report lacks %q:\n%s", want, md)
	}
}
