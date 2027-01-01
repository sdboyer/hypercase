package main

import (
	"bytes"
	"errors"
	"fmt"
	"io/fs"
	"maps"
	"os"
	"os/exec"
	"path"
	"path/filepath"
	"regexp"
	"slices"
	"strings"
	"testing"
	"testing/fstest"
	"time"

	"github.com/sdboyer/hypercase/archive"
	"github.com/sdboyer/hypercase/internal/diff"
	"github.com/sdboyer/hypercase/internal/gittest"
	"github.com/sdboyer/hypercase/internal/lang"
	"github.com/sdboyer/hypercase/internal/registry"
	"github.com/sdboyer/hypercase/internal/root"
	"github.com/sdboyer/hypercase/internal/rootlock"
	"github.com/sdboyer/hypercase/internal/subtree"
	"github.com/sdboyer/hypercase/internal/tempwrite"
	"github.com/sdboyer/hypercase/internal/view"
)

// The strip fixture: a module at the top of a repository, whose corpus
// root is its root, with three packages over it, ., format and a/b/c, and
// a second corpus root, step09, with a package of its own. Over the corpus
// root ., the root package owns the suite evaluate, the file morphism
// import and the perturbations, looped and renamed of the sheets and
// padded of the CSVs; format owns the morphism resolve; and a/b/c owns
// nothing. step09's package owns evaluate, resolve, looped and renamed
// over step09. The archives are the sheets': twice, a sheet with a
// hand-written variant, cycle, and the variants of looped and renamed; and
// prices, a CSV that import makes a sheet of, with a hand-written variant,
// doubled, and the variant of padded. Each archive has only what people
// write. The files updates write for its hypercases are in the harness
// directory of the package whose update writes them, in the top's
// testdata/hypercase/go/, beside the package's registry, and the root
// package and format have the findings of a corpus check there too.

const twiceFull = `A1 is twice B1.
-- in/sheet/A1 --
=B1*2
-- in/sheet/B1 --
3
-- out/evaluate/go/outcome --
passed
-- out/evaluate/go/values.txt --
A1 6
B1 3
-- out/resolve/go/outcome --
passed
-- variant/cycle/about --
B1 refers back to A1, so the sheet has a cycle.
-- variant/cycle/flaws --
circular
-- variant/cycle/in/sheet/B1 --
=A1
-- variant/cycle/out/evaluate/go/outcome --
stopped resolve
-- variant/cycle/out/resolve/go/error.txt --
A1 -> B1 -> A1: cycle
-- variant/cycle/out/resolve/go/outcome --
failed
-- perturbation/looped/go/in/sheet/A1 --
=A1
-- perturbation/looped/go/out/evaluate/go/outcome --
stopped resolve
-- perturbation/looped/go/out/resolve/go/error.txt --
A1 -> A1: cycle
-- perturbation/looped/go/out/resolve/go/outcome --
failed
-- perturbation/renamed/go/in/sheet/A2 --
=B2*2
-- perturbation/renamed/go/in/sheet/B2 --
3
-- perturbation/renamed/go/delete --
sheet/A1
sheet/B1
-- perturbation/renamed/go/out/evaluate/go/outcome --
passed
-- perturbation/renamed/go/out/evaluate/go/values.txt --
A2 6
B2 3
-- perturbation/renamed/go/out/resolve/go/outcome --
passed
`

// twiceHand is twice's hand-written sections, written out by hand.
const twiceHand = `A1 is twice B1.
-- in/sheet/A1 --
=B1*2
-- in/sheet/B1 --
3
-- variant/cycle/about --
B1 refers back to A1, so the sheet has a cycle.
-- variant/cycle/flaws --
circular
-- variant/cycle/in/sheet/B1 --
=A1
`

const pricesFull = `A CSV of one price, which import makes a sheet of.
-- in/csv/prices.csv --
A1,3
-- via/import/go/sheet/A1 --
3
-- out/evaluate/go/outcome --
passed
-- out/evaluate/go/values.txt --
A1 3
-- out/import/go/outcome --
passed
-- variant/doubled/about --
The price is doubled.
-- variant/doubled/in/csv/prices.csv --
A1,6
-- variant/doubled/via/import/go/sheet/A1 --
6
-- variant/doubled/out/evaluate/go/outcome --
passed
-- variant/doubled/out/evaluate/go/values.txt --
A1 6
-- variant/doubled/out/import/go/outcome --
passed
-- perturbation/padded/go/in/csv/prices.csv --
 A1 , 3
-- perturbation/padded/go/via/import/go/sheet/A1 --
3
-- perturbation/padded/go/out/evaluate/go/outcome --
passed
-- perturbation/padded/go/out/evaluate/go/values.txt --
A1 3
-- perturbation/padded/go/out/import/go/outcome --
passed
`

const pricesHand = `A CSV of one price, which import makes a sheet of.
-- in/csv/prices.csv --
A1,3
-- variant/doubled/about --
The price is doubled.
-- variant/doubled/in/csv/prices.csv --
A1,6
`

const sheetsVar = "SHEETS_UPDATE_GOLDEN"

// sheetsUpdate is the update the strip fixture's registries record, of the
// module at the repository's top.
var sheetsUpdate = registry.Update{Dir: root.TopDir(), Command: sheetsVar + "=1 go test ./..."}

// The types the strip fixture's morphisms go between: a sheet, which
// resolve resolves to a graph, and a CSV export, which import imports as a
// sheet.
var (
	stripSheet = registry.TypeName{Spelling: "sheets.Sheet", Path: "example.com/sheets.Sheet"}
	stripGraph = registry.TypeName{Spelling: "*sheets.Graph", Path: "*example.com/sheets.Graph"}
	stripCSV   = registry.TypeName{Spelling: "sheets.CSV", Path: "example.com/sheets.CSV"}
)

// The strip fixture's flaw, which twice's variant cycle has, and its
// tests, each as the registry of the package that owns it records it.
var (
	stripFlaws  = []registry.Flaw{{Name: "circular", Description: "Some formula refers back to itself."}}
	stripImport = registry.Morphism{
		Name: "import", Description: "Imports the CSV as a sheet.", Input: stripCSV, Product: stripSheet, Owned: true, File: true,
		Corpora: []string{"csv"}, Paths: []registry.Path{{Corpus: "csv"}},
		ProductFiles: []registry.Output{{Pattern: "sheet/*", Description: "The sheet, a file for each value.", Inputs: registry.InputsAll}},
	}
	stripResolve = registry.Morphism{
		Name: "resolve", Description: "Resolves the sheet's references.", Input: stripSheet, Product: stripGraph, Owned: true,
		Corpora: []string{"sheet"}, Paths: []registry.Path{{Corpus: "sheet"}},
		Outputs: []registry.Output{{Pattern: "error.txt", Description: "Why the sheet can't be resolved.", Inputs: registry.InputsAll}},
	}
	stripEvaluate = registry.Suite{
		Name: "evaluate", Description: "Evaluates the sheet.", Consumes: stripSheet, Corpora: []string{"csv", "sheet"},
		Paths: []registry.Path{{Corpus: "csv", Morphisms: []string{"import"}}, {Corpus: "sheet"}}, Probe: new(false),
		Outputs: []registry.Output{{Pattern: "values.txt", Description: "Each value of the sheet.", Inputs: registry.InputsAll}},
	}
)

// stripSheets is the corpus type of the sheets, whose perturbations the
// package of the registry that records it owns where owned says so.
func stripSheets(owned bool) registry.Type {
	return registry.Type{Dir: "sheet", Description: "A sheet.", Type: stripSheet, Perturbations: []registry.Perturbation{
		{Name: "looped", Description: "Makes A1 refer to itself.", Owned: owned},
		{Name: "renamed", Description: "Moves A1 and B1 to A2 and B2.", Owned: owned},
	}}
}

// soloRegistry is the registry of the package in c, a slash path from the
// repository's top, the one package over the corpus root c, which owns
// the sheets' perturbations, resolve, and evaluate over the sheets alone.
func soloRegistry(c string) string {
	evaluate := stripEvaluate
	evaluate.Corpora, evaluate.Paths = []string{"sheet"}, []registry.Path{{Corpus: "sheet"}}
	return regIn(c, registry.Registry{
		Update: sheetsUpdate, RootPackage: true, Flaws: stripFlaws, Types: []registry.Type{stripSheets(true)},
		Morphisms: []registry.Morphism{stripResolve}, Suites: []registry.Suite{evaluate},
	})
}

// soloRoot returns the files of a corpus root in c, a slash path from the
// repository's top, with one package, whose registry soloRegistry gives,
// and twice, written in full, as harnessed takes it.
func soloRoot(c string) map[string]string {
	return map[string]string{
		c + "/x_test.go":                  "package x\n",
		regPath(c):                        soloRegistry(c),
		c + "/testdata/sheet/twice.txtar": twiceFull,
	}
}

// stripFiles returns the strip fixture's files, by slash path, with each
// archive written in full, as harnessed takes it. Each package with a
// registry has a _test.go file, as the update writes one.
func stripFiles() map[string]string {
	csv := registry.Type{Dir: "csv", Description: "A CSV export.", Type: stripCSV, Perturbations: []registry.Perturbation{
		{Name: "padded", Description: "Pads each field with spaces.", Owned: true},
	}}
	files := map[string]string{
		"go.mod":                     "module example.com/sheets\n\ngo 1.27\n",
		"x_test.go":                  "package sheets\n",
		"format/x_test.go":           "package format\n",
		"a/b/c/x_test.go":            "package c\n",
		"testdata/sheet/twice.txtar": twiceFull,
		"testdata/csv/prices.txtar":  pricesFull,
		regPath("."): regIn(".", registry.Registry{
			Update: sheetsUpdate, RootPackage: true, Flaws: stripFlaws, Types: []registry.Type{csv, stripSheets(true)},
			Morphisms: []registry.Morphism{stripImport}, Suites: []registry.Suite{stripEvaluate},
			Checks: []registry.Check{{Name: "located", Description: "Names each hypercase's input."}},
		}),
		rootHD + "checks/located.txt": "sheet/twice evaluate\n",
		regPath("format"): regIn(".", registry.Registry{
			Update: sheetsUpdate, Types: []registry.Type{stripSheets(false)}, Morphisms: []registry.Morphism{stripResolve},
			Checks: []registry.Check{{Name: "formulas", Description: "Names each formula."}},
		}),
		formatHD + "checks/formulas.txt": "sheet/twice A1 =B1*2\n",
		regPath("a/b/c"):                 regIn(".", registry.Registry{Update: sheetsUpdate}),
	}
	maps.Copy(files, soloRoot("step09"))
	return files
}

// The harness directories of the strip fixture's packages, by their slash
// paths from the top, each ending in a slash.
var (
	rootHD   = harnessDir(".")
	formatHD = harnessDir("format")
	abcHD    = harnessDir("a/b/c")
	step09HD = harnessDir("step09")
)

// harnessDir returns the harness directory of the Go package in pkg, a
// slash path from the repository's top, by its slash path from there,
// ending in a slash.
func harnessDir(pkg string) string { return path.Dir(regPath(pkg)) + "/" }

// harnessed returns files, by slash path from the top of a repository, as
// updates leave them, as write leaves a repository: with each file an
// update writes moved out of each archive under a corpus root that the
// registries among files declare, into the harness directory of the
// package whose update writes it.
func harnessed(t testing.TB, files map[string]string) map[string]string {
	t.Helper()
	fsys := fstest.MapFS{}
	for p, data := range files {
		fsys[p] = &fstest.MapFile{Data: []byte(data)}
	}
	out := maps.Clone(files)
	declared := map[string]*registry.Declared{}
	for _, p := range slices.Sorted(maps.Keys(files)) {
		parts := strings.Split(p, "/")
		i := len(parts) - 3
		name, isArchive := strings.CutSuffix(parts[len(parts)-1], ".txtar")
		if i < 0 || parts[i] != "testdata" || !isArchive || !archive.ValidCorpusDir(parts[i+1]) {
			continue
		}
		c, corpus := path.Join(append([]string{"."}, parts[:i]...)...), parts[i+1]
		d, read := declared[c]
		if !read {
			d, _ = registry.ReadDeclared(fsys, dirAt(c), false)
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
			out[registry.DirOf(w.Lang, w.Dir)+"/"+subtree.PackedFile(corpus, name)+"/"+m.HarnessPath()] = string(sec.Data)
		}
		out[p] = string(hand.Format())
	}
	return out
}

// stripModule returns the strip fixture's files, by slash path, as updates
// leave them.
func stripModule(t testing.TB) map[string]string {
	t.Helper()
	return harnessed(t, stripFiles())
}

// strippedModule returns files, the strip fixture's or a change of it, as
// a strip of the corpus root . with no flags leaves them: with no harness
// directory of a package over it.
func strippedModule(files map[string]string) map[string]string {
	return without(files, `^testdata/hypercase/go/(_top|format|a~b~c)/`)
}

// without returns files less each whose path matches re.
func without(files map[string]string, re string) map[string]string {
	m := regexp.MustCompile(re)
	out := maps.Clone(files)
	maps.DeleteFunc(out, func(p, _ string) bool { return m.MatchString(p) })
	return out
}

// removed is strip's line for the harness directory hd, by its path from
// the corpus root, ending in a slash, when it removed n files from it.
func removed(hd string, n int) string {
	if n == 1 {
		return hd + ": removed 1 file\n"
	}
	return fmt.Sprintf("%s: removed %d files\n", hd, n)
}

// edited returns the registry data, changed by change.
func edited(t testing.TB, data string, change func(*registry.Registry)) string {
	t.Helper()
	g, err := registry.Parse([]byte(data))
	if err != nil {
		t.Fatal(err)
	}
	change(g)
	return string(g.Marshal())
}

// writeTree writes files, by slash path, under a new temp dir, the top of
// a git repository, as its .git directory makes it, and returns it. A
// member of a packed file, by its location, as subtree.SplitMember splits
// it, goes into its packed file.
func writeTree(t *testing.T, files map[string]string) string {
	t.Helper()
	dir := t.TempDir()
	if err := os.Mkdir(filepath.Join(dir, ".git"), 0o755); err != nil {
		t.Fatal(err)
	}
	for p, data := range packedTree(t, files) {
		full := filepath.Join(dir, filepath.FromSlash(p))
		if err := os.MkdirAll(filepath.Dir(full), 0o755); err != nil {
			t.Fatal(err)
		}
		if err := os.WriteFile(full, []byte(data), 0o644); err != nil {
			t.Fatal(err)
		}
	}
	return dir
}

// packedTree returns files, by slash path, with each member of a packed
// file, by its location, as subtree.SplitMember splits it, in its packed
// file, as subtree.Pack packs it.
func packedTree(t testing.TB, files map[string]string) map[string]string {
	t.Helper()
	out := map[string]string{}
	members := map[string]map[string][]byte{} // by packed file
	for p, data := range files {
		file, name, ok := subtree.SplitMember(p)
		if !ok {
			out[p] = data
			continue
		}
		if members[file] == nil {
			members[file] = map[string][]byte{}
		}
		members[file][name] = []byte(data)
	}
	for file, ms := range members {
		data, err := subtree.Pack(ms)
		if err != nil {
			t.Fatal(err)
		}
		out[file] = string(data)
	}
	return out
}

// tree reads every file under dir, by slash path, but the corpus roots'
// lock files, which strip creates as an update does. A packed file in a
// harness directory that subtree.Unpack reads, with a member or more, is
// its members, each by its location, as subtree.SplitMember splits it.
func tree(t *testing.T, dir string) map[string]string {
	t.Helper()
	files := map[string]string{}
	err := filepath.WalkDir(dir, func(p string, d os.DirEntry, err error) error {
		if err != nil || d.IsDir() || d.Name() == archive.LockFile {
			return err
		}
		data, err := os.ReadFile(p)
		if err != nil {
			return err
		}
		rel, _ := filepath.Rel(dir, p)
		rel = filepath.ToSlash(rel)
		if _, ok := subtree.ArchiveOf(d.Name()); ok && strings.Contains(filepath.ToSlash(p), "/"+root.Registries+"/") {
			if ms, err := subtree.Unpack(data); err == nil && len(ms) > 0 {
				for _, m := range ms {
					files[rel+"/"+m.Name] = string(m.Data)
				}
				return nil
			}
		}
		files[rel] = string(data)
		return nil
	})
	if err != nil {
		t.Fatal(err)
	}
	return files
}

// sameTree checks that dir has exactly the files want has.
func sameTree(t *testing.T, dir string, want map[string]string) {
	t.Helper()
	got := tree(t, dir)
	for _, p := range slices.Sorted(maps.Keys(want)) {
		g, ok := got[p]
		switch {
		case !ok:
			t.Errorf("%s is gone", p)
		case g != want[p]:
			t.Errorf("%s differs (-want +got):\n%s", p, diff.Lines([]byte(want[p]), []byte(g)))
		}
	}
	for _, p := range slices.Sorted(maps.Keys(got)) {
		if _, ok := want[p]; !ok {
			t.Errorf("%s is there, and shouldn't be", p)
		}
	}
}

// with returns files with the changes laid over them: a "" value removes a
// file.
func with(files map[string]string, changes map[string]string) map[string]string {
	out := maps.Clone(files)
	for p, data := range changes {
		if data == "" {
			delete(out, p)
		} else {
			out[p] = data
		}
	}
	return out
}

// stripIn runs hypercase strip in dir, a slash path under the tree.
func stripIn(t *testing.T, top, dir string, args ...string) result {
	t.Helper()
	var out, errb bytes.Buffer
	code := run(filepath.Join(top, filepath.FromSlash(dir)), nil, append([]string{"strip"}, args...), &out, &errb)
	return result{stdout: out.String(), stderr: errb.String(), code: code}
}

// stripOK runs strip and fails the test unless it exits 0 with nothing on
// stderr, and its stdout is want.
func stripOK(t *testing.T, top, dir string, want string, args ...string) {
	t.Helper()
	r := stripIn(t, top, dir, args...)
	if r.code != 0 || r.stderr != "" {
		t.Errorf("hypercase strip %s exited %d:\n%s", strings.Join(args, " "), r.code, r.stderr)
	}
	if r.stdout != want {
		t.Errorf("hypercase strip %s printed (-want +got):\n%s", strings.Join(args, " "), diff.Lines([]byte(want), []byte(r.stdout)))
	}
}

// stripFails runs strip, and fails the test unless it exits with code,
// with each of want on stderr and nothing on stdout.
func stripFails(t *testing.T, top, dir string, code int, args []string, want ...string) {
	t.Helper()
	r := stripIn(t, top, dir, args...)
	if r.code != code {
		t.Errorf("hypercase strip %s exited %d, want %d:\n%s", strings.Join(args, " "), r.code, code, r.stderr)
	}
	if r.stdout != "" {
		t.Errorf("hypercase strip %s wrote to stdout:\n%s", strings.Join(args, " "), r.stdout)
	}
	for _, w := range want {
		if !strings.Contains(r.stderr, w) {
			t.Errorf("hypercase strip %s: stderr doesn't say %q:\n%s", strings.Join(args, " "), w, r.stderr)
		}
	}
}

// filtered returns the archive less each section whose name matches re.
func filtered(data, re string) string {
	a := archive.Parse([]byte(data))
	m := regexp.MustCompile(re)
	next := &archive.Archive{Comment: a.Comment}
	for _, s := range a.Sections {
		if !m.MatchString(s.Name) {
			next.Sections = append(next.Sections, s)
		}
	}
	return string(next.Format())
}

const nextLine = "Next, run SHEETS_UPDATE_GOLDEN=1 go test ./... at the repository's top, and again until nothing changes.\n"

// stripAllOut is what strip with no flags prints for the strip fixture's
// corpus root .: the files it removed from format's harness directory,
// twice's of resolve and formulas.txt, and from the root package's, the
// rest of twice's, all of prices's and located.txt.
var stripAllOut = removed(rootHD, 24) + removed(formatHD, 7) + nextLine

// TestStripAll: with no flags, strip removes every file of each harness
// directory of a package over the corpus root but its registry: the files
// of each archive's hypercases, base, variants and perturbations' variants,
// via/ included, and the findings of corpus checks. Then it removes the
// registries, and the harness directories with them. It leaves each
// archive, which has only what people write, and everything of the
// corpus root step09.
func TestStripAll(t *testing.T) {
	t.Parallel()
	files := stripModule(t)
	for p, hand := range map[string]string{"testdata/sheet/twice.txtar": twiceHand, "testdata/csv/prices.txtar": pricesHand} {
		if files[p] != hand {
			t.Fatalf("the fixture's %s isn't its hand-written form (-want +got):\n%s", p, diff.Lines([]byte(hand), []byte(files[p])))
		}
	}
	top := writeTree(t, files)
	stripOK(t, top, "", stripAllOut)
	sameTree(t, top, strippedModule(files))
	for _, hd := range []string{rootHD, formatHD, abcHD} {
		if _, err := os.Lstat(filepath.Join(top, filepath.FromSlash(hd))); !errors.Is(err, fs.ErrNotExist) {
			t.Errorf("strip left the directory %s: %v", hd, err)
		}
	}

	// Again, with nothing left to strip and no registry to name the
	// corpus root or the update: strip finds no corpus root, and with
	// --root, it removes nothing.
	stripFails(t, top, "", 1, nil, noRootFound)
	stripOK(t, top, "", noRegistryLine("."), "--root", ".")
}

// noRegistryLine is strip's last line when no registry names the corpus
// root at rel, from where strip runs.
func noRegistryLine(rel string) string {
	return "Next, run the update of each package whose tests run over the corpus root " + rel + ", and again until nothing changes: no registry names the corpus root " + rel + ", so strip can't name the updates.\n"
}

// noRootFound is what strip says where no registry names a directory from
// the one it runs in upward as its corpus root.
const noRootFound = "hypercase strip: no registry in testdata/hypercase/, at the top of the repository, names a directory from the current one upward as its corpus root.\nRun strip inside a corpus root, or name one with --root, relative to the current directory or by an absolute path.\n"

// TestStripNoRegistry: a harness directory with no registry, here format's
// with its registry gone, fails strip, as it fails every reader of the
// registries, and nothing is removed, run from the corpus root or with
// --root.
func TestStripNoRegistry(t *testing.T) {
	t.Parallel()
	files := with(stripModule(t), map[string]string{regPath("format"): ""})
	top := writeTree(t, files)
	const want = "hypercase strip: testdata/hypercase/go/format can't be read as a registry: it has no registry.json, the package's registry. Nothing was removed.\nFix each registry, by the update that writes it, or delete it, then run hypercase strip "
	stripFails(t, top, "", 1, nil, want+"again.\n")
	stripFails(t, top, "", 1, []string{"--root", "."}, want+"--root . again.\n")
	sameTree(t, top, files)
}

// goTest and goPerturbation give the test and the perturbation's variant of
// the name that the Go hypercase runs, as strip's flags take them.
func goTest(name string) string { return archive.NewTestID(name, lang.Go).String() }

func goPerturbation(name string) string { return archive.PerturbationID(name, lang.Go).NameAndLang() }

// TestStripTest: --test limits strip to the test's files, at every level, a
// file morphism's via/ among them, in the harness directory of the
// package that owns it, and leaves the registries and findings.
func TestStripTest(t *testing.T) {
	t.Parallel()
	q := regexp.QuoteMeta
	for _, tt := range []struct {
		test string
		out  string
		re   string // the files strip removes
	}{
		{"evaluate", removed(rootHD, 12), "^" + q(rootHD) + `[^/]+/[^/]+/(variant/[^/]+/|perturbation/[^/]+/)?out/evaluate/`},
		{"import", removed(rootHD, 6), "^" + q(rootHD) + `[^/]+/[^/]+/(variant/[^/]+/|perturbation/[^/]+/)?(via|out)/import/`},
		{"resolve", removed(formatHD, 6), "^" + q(formatHD) + `[^/]+/[^/]+/(variant/[^/]+/|perturbation/[^/]+/)?out/resolve/`},
	} {
		t.Run(tt.test, func(t *testing.T) {
			t.Parallel()
			files := stripModule(t)
			top := writeTree(t, files)
			stripOK(t, top, "", tt.out+nextLine, "--test", goTest(tt.test))
			sameTree(t, top, without(files, tt.re))
		})
	}
}

// TestStripPerturbation: --perturbation limits strip to the files under
// the perturbation's variant, its in/ files among them, in every harness
// directory of its language, and leaves the registries and findings. With
// --test, only the test's files under the variant go.
func TestStripPerturbation(t *testing.T) {
	t.Parallel()
	q := regexp.QuoteMeta
	files := stripModule(t)
	for _, tt := range []struct {
		args []string
		out  string
		re   string // the files strip removes
	}{
		{[]string{"--perturbation", goPerturbation("looped")}, removed(rootHD, 2) + removed(formatHD, 2), `^testdata/hypercase/go/(_top|format)/sheet/twice\.hypercase/perturbation/looped/`},
		{[]string{"--perturbation", goPerturbation("looped"), "--test", goTest("resolve")}, removed(formatHD, 2), "^" + q(formatHD) + "sheet/twice\\.hypercase/perturbation/looped/out/resolve/"},
		{[]string{"--test", goTest("import"), "--perturbation", goPerturbation("padded")}, removed(rootHD, 2), "^" + q(rootHD) + "csv/prices\\.hypercase/perturbation/padded/(via|out)/import/"},
	} {
		top := writeTree(t, files)
		stripOK(t, top, "", tt.out+nextLine, tt.args...)
		sameTree(t, top, without(files, tt.re))
	}
}

// TestStripNoMatch: a --test that no package over the corpus root owns,
// and a --perturbation that matches no file in a harness directory of the
// corpus root, fail, naming it, and nothing is removed.
func TestStripNoMatch(t *testing.T) {
	t.Parallel()
	files := stripModule(t)
	top := writeTree(t, files)
	for _, tt := range []struct {
		args []string
		want string
	}{
		{[]string{"--test", goTest("nutrition")}, "hypercase strip: --test nutrition/go matches no file under the corpus root .: no registry of it lists nutrition/go as its package's own, so no harness directory has its files.\nName a test a package over the corpus root owns.\n"},
		{[]string{"--perturbation", goPerturbation("nope")}, "hypercase strip: --perturbation nope/go matches no file under the corpus root .: no harness directory of it has perturbation/nope/….\nName a test or perturbation whose files a harness directory has.\n"},
		{[]string{"--test", goTest("import"), "--perturbation", goPerturbation("looped")}, "hypercase strip: --test import/go --perturbation looped/go matches no file under the corpus root .: no harness directory of it has perturbation/looped/out/import/… or perturbation/looped/via/import/….\nName a test or perturbation whose files a harness directory has.\n"},
		{[]string{"--test", goTest("padded")}, "hypercase strip: --test padded/go matches no file under the corpus root .: no registry of it lists padded/go as its package's own"},
	} {
		stripFails(t, top, "", 1, tt.args, tt.want)
	}
	sameTree(t, top, files)
}

// TestStripUpdates: strip's last line names the update that each registry
// of the corpus root records, each once, in the registries' order: the
// root package's, which a/b/c's records too; format's, as a package of a
// module of its own in format records it; and that of r's Rust registry,
// of a workspace of its own in r. Strip removes every one of the
// registries, so each update writes its own again.
func TestStripUpdates(t *testing.T) {
	t.Parallel()
	r, err := root.ParsePackage("r")
	if err != nil {
		t.Fatal(err)
	}
	rust := registry.Registry{Update: registry.Update{Dir: dirAt("r"), Command: sheetsVar + "=1 cargo test --workspace"}, RootPackage: true, CorpusRoot: dirAt("."), TestFiles: []string{"tests/[^.]*.rs"}}
	rustAt := registry.PathOf("rust", r)
	files := stripModule(t)
	files = with(files, map[string]string{
		regPath("format"): edited(t, files[regPath("format")], func(g *registry.Registry) {
			g.Update = registry.Update{Dir: dirAt("format"), Command: "FORMAT_UPDATE_GOLDEN=1 go test ./..."}
		}),
		"r/tests/corpus.rs": "// A rust harness.\n",
		rustAt:              string(rust.Marshal()),
	})
	top := writeTree(t, files)
	stripOK(t, top, "", removed(rootHD, 24)+removed(formatHD, 7)+
		"Next, run SHEETS_UPDATE_GOLDEN=1 go test ./... at the repository's top, FORMAT_UPDATE_GOLDEN=1 go test ./... in format and SHEETS_UPDATE_GOLDEN=1 cargo test --workspace in r, and again until nothing changes.\n")
	sameTree(t, top, with(strippedModule(files), map[string]string{rustAt: ""}))
}

// TestStripUsage: a repeated flag, an unknown flag, an argument and an
// empty or ill-formed name each fail with the usage, and nothing is
// written.
func TestStripUsage(t *testing.T) {
	t.Parallel()
	files := stripModule(t)
	top := writeTree(t, files)
	const usage = "\nusage: hypercase strip [--root dir] [--test name/lang] [--perturbation name/lang] [--gaps]\n"
	cobraUsage := "\n" + usageOf(t, []string{"strip"})
	for _, tt := range []struct {
		args []string
		want string
	}{
		{[]string{"--test", goTest("evaluate"), "--test", goTest("resolve")}, "hypercase strip: --test is given twice, and each flag may be given once" + cobraUsage},
		{[]string{"--perturbation", "looped", "--perturbation", "looped"}, "hypercase strip: --perturbation is given twice, and each flag may be given once" + cobraUsage},
		{[]string{"--root", ".", "--root", "."}, "hypercase strip: --root is given twice, and each flag may be given once" + cobraUsage},
		{[]string{"--gaps", "--gaps"}, "hypercase strip: --gaps is given twice, and each flag may be given once" + cobraUsage},
		{[]string{"--gaps=false", "--gaps"}, "hypercase strip: --gaps is given twice, and each flag may be given once" + cobraUsage},
		{[]string{"--gaps=maybe"}, `hypercase strip: invalid argument "maybe" for "--gaps" flag: strconv.ParseBool: parsing "maybe": invalid syntax` + cobraUsage},
		{[]string{"--nope"}, "hypercase strip: unknown flag: --nope" + cobraUsage},
		{[]string{"--test"}, "hypercase strip: flag needs an argument: --test" + cobraUsage},
		{[]string{"testdata/sheet/twice.txtar"}, "hypercase strip takes no arguments, and was given 1: testdata/sheet/twice.txtar." + usage},
		{[]string{"--test", goTest("evaluate"), "x", "y"}, "hypercase strip takes no arguments, and was given 2: x y." + usage},
		{[]string{"x", "--test", goTest("evaluate")}, "hypercase strip takes no arguments, and was given 3: x --test evaluate/go." + usage},
		{[]string{"--test", ""}, "hypercase strip: --test names a test, and was given an empty name." + usage},
		{[]string{"--root="}, "hypercase strip: --root names the corpus root, and was given an empty name." + usage},
		{[]string{"--test", "out/evaluate/go"}, `hypercase strip: --test "out/evaluate/go" names no test: the language after its name is lowercase ASCII letters and digits`},
		{[]string{"--test", "Evaluate/go"}, `hypercase strip: --test "Evaluate/go" names no test: a test's name is lowercase ASCII letters and digits`},
		{[]string{"--test", "evaluate"}, `hypercase strip: --test "evaluate" names no test: a test is written <name>/<lang>, its name and the language of the hypercase that runs it, as evaluate/go or evaluate/rust.`},
		{[]string{"--perturbation", "Looped/go"}, `hypercase strip: --perturbation "Looped/go" names no perturbation's variant: one is written <name>/<lang>, the perturbation's name and the language of the hypercase that made it, as looped/go, each lowercase ASCII letters and digits`},
		{[]string{"--perturbation", "looped"}, `hypercase strip: --perturbation "looped" names no perturbation's variant: one is written <name>/<lang>`},
	} {
		stripFails(t, top, "", 2, tt.args, tt.want)
	}
	if r := stripIn(t, top, "", "-h"); r.code != 0 || r.stderr != "" || !strings.Contains(r.stdout, "hypercase strip [--root dir] [--test name/lang] [--perturbation name/lang] [--gaps]") || !strings.Contains(r.stdout, "the corpus root, at dir relative to the current directory, or absolute") {
		t.Errorf("strip -h: exit %d, stdout %q, stderr %q", r.code, r.stdout, r.stderr)
	}
	sameTree(t, top, files)
}

// The gaps fixture: the strip fixture with four hypercases a gap marks. twice's
// gaps mark evaluate/go and perturbation/looped/go resolve/go, its variant
// cycle's mark resolve/go, and prices's mark import/go.
const (
	twiceGaps  = "evaluate/go Evaluates A1 to 6, and B1 to 3. Waits on sheets#4.\nperturbation/looped/go resolve/go Names the cycle. Waits on sheets#5.\n"
	cycleGaps  = "resolve/go Says where to break the cycle. Waits on sheets#6.\n"
	pricesGaps = "import/go Keeps the price's currency. Waits on sheets#7.\n"
)

func gapsModule(t testing.TB) map[string]string {
	t.Helper()
	twice := strings.Replace(twiceFull, "-- out/evaluate/go/outcome --", "-- gaps --\n"+twiceGaps+"-- out/evaluate/go/outcome --", 1)
	twice = strings.Replace(twice, "-- variant/cycle/in/sheet/B1 --", "-- variant/cycle/gaps --\n"+cycleGaps+"-- variant/cycle/in/sheet/B1 --", 1)
	prices := strings.Replace(pricesFull, "-- via/import/go/sheet/A1 --", "-- gaps --\n"+pricesGaps+"-- via/import/go/sheet/A1 --", 1)
	return harnessed(t, with(stripFiles(), map[string]string{"testdata/sheet/twice.txtar": twice, "testdata/csv/prices.txtar": prices}))
}

// gapsLeft are the files of the gaps fixture's marked hypercases, by slash path
// from the top.
var gapsLeft = []string{
	rootHD + "sheet/twice.hypercase/out/evaluate/outcome",
	rootHD + "sheet/twice.hypercase/out/evaluate/values.txt",
	formatHD + "sheet/twice.hypercase/variant/cycle/out/resolve/error.txt",
	formatHD + "sheet/twice.hypercase/variant/cycle/out/resolve/outcome",
	formatHD + "sheet/twice.hypercase/perturbation/looped/out/resolve/error.txt",
	formatHD + "sheet/twice.hypercase/perturbation/looped/out/resolve/outcome",
	rootHD + "csv/prices.hypercase/via/import/sheet/A1",
	rootHD + "csv/prices.hypercase/out/import/outcome",
}

// kept returns files less the corpus root .'s harness directories, but
// for the registries and the files of paths.
func kept(files map[string]string, paths ...string) map[string]string {
	out := strippedModule(files)
	for _, p := range append([]string{regPath("."), regPath("format"), regPath("a/b/c")}, paths...) {
		out[p] = files[p]
	}
	return out
}

// TestStripGaps: strip leaves the files of a hypercase a gap marks in place, a
// file morphism's via/ among them, and lists the hypercase, with the command
// that strips it, and keeps the registries while it leaves them; --gaps
// strips them too. Only the marked hypercase's files are left: a perturbation's
// in/ files and the hypercases no gap marks are stripped. No archive changes.
func TestStripGaps(t *testing.T) {
	t.Parallel()
	files := gapsModule(t)
	top := writeTree(t, files)
	regsKept := ": left in place, since this run left files in " + rootHD + " and " + formatHD + ", so that strip run again reads the registries as this run did.\n"
	stripOK(t, top, "", "testdata/csv/prices.txtar: left the hypercase import/go, which the gap on line 1 of gaps marks; hypercase strip --test import/go --gaps strips it, and import/go's other marked hypercases\n"+
		removed(rootHD, 20)+regPath(".")+regsKept+regPath("a/b/c")+regsKept+removed(formatHD, 3)+regPath("format")+regsKept+
		"testdata/sheet/twice.txtar: left the hypercase evaluate/go, which the gap on line 1 of gaps marks; hypercase strip --test evaluate/go --gaps strips it, and evaluate/go's other marked hypercases\n"+
		"testdata/sheet/twice.txtar: left the hypercase perturbation/looped/go/resolve/go, which the gap on line 2 of gaps marks; hypercase strip --test resolve/go --perturbation looped/go --gaps strips it, and resolve/go's other marked hypercases under perturbation/looped/go/\n"+
		"testdata/sheet/twice.txtar: left the hypercase variant/cycle/resolve/go, which the gap on line 1 of variant/cycle/gaps marks; hypercase strip --test resolve/go --gaps strips it, and resolve/go's other marked hypercases\n"+
		nextLine)
	sameTree(t, top, kept(files, gapsLeft...))

	// --gaps strips the marked hypercases too, and then the registries, which
	// name the corpus root, so strip finds it with no --root.
	stripOK(t, top, "", removed(rootHD, 4)+removed(formatHD, 4)+nextLine, "--gaps")
	sameTree(t, top, strippedModule(files))
}

// TestStripVariantGap: strip leaves the in/ and delete files of a
// perturbation's variant a gap marks, and lists the variant, with the
// command that strips it: --perturbation with the variant, and --gaps. The
// hypercases of the variant, which no gap marks, go. That command strips the
// variant's files, and those of the perturbation's variant of each other
// archive under the corpus root, which a gap marks too here, as the line
// says; and --gaps with no other flag strips them too.
func TestStripVariantGap(t *testing.T) {
	t.Parallel()
	const gaps = "perturbation/renamed/go * renamed keeps the names A1 and B1. Waits on sheets#8.\n"
	twice := strings.Replace(twiceFull, "-- out/evaluate/go/outcome --", "-- gaps --\n"+gaps+"-- out/evaluate/go/outcome --", 1)
	files := harnessed(t, with(stripFiles(), map[string]string{"testdata/sheet/twice.txtar": twice, "testdata/sheet/again.txtar": twice}))
	top := writeTree(t, files)
	r := stripIn(t, top, "")
	if r.code != 0 || r.stderr != "" {
		t.Fatalf("strip exited %d:\n%s", r.code, r.stderr)
	}
	left := func(name string) string {
		return "testdata/sheet/" + name + ".txtar: left the variant perturbation/renamed/go, which the gap on line 1 of gaps marks; hypercase strip --perturbation renamed/go --gaps strips it, with every other file under perturbation/renamed/, and renamed/go's variants of the other archives under the corpus root, those a gap marks among them\n"
	}
	if !strings.Contains(r.stdout, removed(formatHD, 13)) || !strings.Contains(r.stdout, removed(rootHD, 28)) || !strings.Contains(r.stdout, left("again")+left("twice")) {
		t.Errorf("strip doesn't list the files it removed and the variants it left:\n%s", r.stdout)
	}
	var variants []string
	for _, name := range []string{"again", "twice"} {
		for _, f := range []string{"in/sheet/A2", "in/sheet/B2", "delete"} {
			variants = append(variants, rootHD+"sheet/"+name+".hypercase/perturbation/renamed/"+f)
		}
	}
	sameTree(t, top, kept(files, variants...))
	stripped := tree(t, top)

	// The command strip printed strips the variant of each archive, and
	// leaves the registries, as a strip limited to a perturbation does.
	stripOK(t, top, "", removed(rootHD, 6)+nextLine, "--perturbation", goPerturbation("renamed"), "--gaps")
	sameTree(t, top, kept(files))

	// So does --gaps alone, which then strips the registries.
	top = writeTree(t, stripped)
	stripOK(t, top, "", removed(rootHD, 6)+nextLine, "--gaps")
	sameTree(t, top, strippedModule(files))
}

// TestStripGapCommand: the command strip prints for a marked hypercase strips
// that hypercase and the test's other marked hypercases, and no other. Each, run as
// its line says after a strip with no flags, leaves the marked hypercases of
// the other tests. perturbation/looped/go/resolve/go's, with --perturbation,
// leaves variant/cycle/resolve/go; variant/cycle/resolve/go's, which no flag
// limits to its variant, strips perturbation/looped/go/resolve/go too.
func TestStripGapCommand(t *testing.T) {
	t.Parallel()
	top := writeTree(t, gapsModule(t))
	r := stripIn(t, top, "")
	if r.code != 0 || r.stderr != "" {
		t.Fatalf("strip exited %d:\n%s", r.code, r.stderr)
	}
	stripped := tree(t, top)
	cmds := map[string][]string{}
	for _, m := range regexp.MustCompile(`left the hypercase (\S+), which [^;]* marks; hypercase strip (.*) strips it, `).FindAllStringSubmatch(r.stdout, -1) {
		cmds[m[1]] = strings.Fields(m[2])
	}
	if len(cmds) != 4 {
		t.Fatalf("strip printed the commands %q for four marked hypercases:\n%s", cmds, r.stdout)
	}
	for _, tt := range []struct {
		hc      string
		removed []string
	}{
		{goTest("evaluate"), gapsLeft[:2]},
		{goTest("import"), gapsLeft[6:]},
		{archive.VariantID("cycle").Prefix() + goTest("resolve"), gapsLeft[2:6]},
		{archive.PerturbationID("looped", lang.Go).Prefix() + goTest("resolve"), gapsLeft[4:6]},
	} {
		t.Run(strings.ReplaceAll(tt.hc, "/", "_"), func(t *testing.T) {
			t.Parallel()
			dir := writeTree(t, stripped)
			if r := stripIn(t, dir, "", cmds[tt.hc]...); r.code != 0 || r.stderr != "" {
				t.Fatalf("hypercase strip %s exited %d:\n%s", strings.Join(cmds[tt.hc], " "), r.code, r.stderr)
			}
			want := maps.Clone(stripped)
			for _, p := range tt.removed {
				delete(want, p)
			}
			sameTree(t, dir, want)
		})
	}
}

// TestStripGapsVia: a via/<test>/… goes with a marked hypercase only for a file
// morphism, as a reader reads a hypercase. Where the registries say the test
// is a morphism of no bytes, resolve here, no reader reads a
// via/resolve/… of its harness directory, which is part of no hypercase, so
// --test resolve/go removes it while it leaves the marked hypercase's
// out/resolve/…. Registries that disagree on whether it is a file
// morphism fail strip, as they fail every reader, and nothing is removed.
// So does a registry that can't be read: one that isn't a registry, one of
// another format, and one whose paths don't follow its corpora.
func TestStripGapsVia(t *testing.T) {
	t.Parallel()
	twice := strings.Replace(twiceFull, "-- out/evaluate/go/outcome --", "-- gaps --\nresolve/go Names the cycle. Waits on sheets#5.\n-- via/resolve/go/sheet/A1 --\n6\n-- out/evaluate/go/outcome --", 1)
	files := harnessed(t, with(stripFiles(), map[string]string{"testdata/sheet/twice.txtar": twice}))
	via := formatHD + "sheet/twice.hypercase/via/resolve/sheet/A1"
	if _, ok := files[via]; !ok {
		t.Fatalf("the fixture has no %s", via)
	}
	top := writeTree(t, files)
	stripOK(t, top, "", removed(formatHD, 6)+"testdata/sheet/twice.txtar: left the hypercase resolve/go, which the gap on line 1 of gaps marks; hypercase strip --test resolve/go --gaps strips it, and resolve/go's other marked hypercases\n"+nextLine, "--test", goTest("resolve"))
	sameTree(t, top, without(files, "^"+regexp.QuoteMeta(formatHD)+`sheet/twice\.hypercase/(via/|(variant/[^/]+/|perturbation/[^/]+/)out/)`))

	// The root package uses resolve, as a file morphism or not, where
	// format, which owns it, says the other.
	used := func(file bool) func(*registry.Registry) {
		return func(g *registry.Registry) {
			c := stripResolve
			c.Owned, c.File = false, file
			g.Morphisms = append(g.Morphisms, c)
		}
	}
	for _, tt := range []struct {
		name       string
		root, fmts func(*registry.Registry)
		want       string
	}{
		{"a file morphism to the root package", used(true), func(*registry.Registry) {}, "hypercase strip: the registries of the corpus root . disagree: the registries that own or use the morphism resolve/go differ in file:\n  file:\n    .: true\n    ./format: false\n"},
		{"a file morphism to format", used(false), func(g *registry.Registry) { g.Morphisms[0].File = true }, "hypercase strip: the registries of the corpus root . disagree: the registries that own or use the morphism resolve/go differ in file:\n  file:\n    .: false\n    ./format: true\n"},
	} {
		files := with(files, map[string]string{
			regPath("."):      edited(t, files[regPath(".")], tt.root),
			regPath("format"): edited(t, files[regPath("format")], tt.fmts),
		})
		top := writeTree(t, files)
		stripFails(t, top, "", 1, []string{"--test", goTest("resolve")}, tt.want, "Nothing was removed. End each disagreement as it says, then run hypercase strip --test resolve/go again.\n")
		sameTree(t, top, files)
	}

	reg := files[regPath(".")]
	older := strings.Replace(reg, fmt.Sprintf(`"format": %d`, registry.Format), fmt.Sprintf(`"format": %d`, registry.Format-1), 1)
	if older == reg {
		t.Fatalf("the registry records no format %d", registry.Format)
	}
	for _, tt := range []struct{ name, registry, want string }{
		{"no registry", strings.Replace(reg, "{\n", "{\n  \"nope\": 1,\n", 1), "hypercase strip: testdata/hypercase/go/_top/registry.json can't be read as a registry: it is not a registry: json: unknown field \"nope\"."},
		{"another format", older, fmt.Sprintf("hypercase strip: testdata/hypercase/go/_top/registry.json can't be read as a registry: it holds format %d, and this hypercase reads format %d.", registry.Format-1, registry.Format)},
		{"no paths", edited(t, reg, func(g *registry.Registry) { g.Morphisms[0].Paths = nil }), "hypercase strip: testdata/hypercase/go/_top/registry.json can't be read as a registry: the morphism import runs over testdata/csv/, and has paths from none, where a registry gives each test one path from each corpus it runs over, in the same order."},
	} {
		files := with(files, map[string]string{regPath("."): tt.registry})
		top := writeTree(t, files)
		stripFails(t, top, "", 1, []string{"--test", goTest("resolve")}, tt.want, " Nothing was removed.\nFix each registry, by the update that writes it, or delete it, then run hypercase strip --test resolve/go again.\n")
		sameTree(t, top, files)
	}
}

// TestStripProblems: the files of an archive with problems of form, a
// sheet with a section twice, one with variant/cycle/notes, and one with a
// section an update writes, are left byte for byte as they were, and the
// archive is listed with the reason, since strip can't read which of its
// hypercases a gap marks. The files of the other archives are removed, and
// strip exits 1. The registries stay while any file is left.
func TestStripProblems(t *testing.T) {
	t.Parallel()
	files := with(stripModule(t), map[string]string{
		"testdata/sheet/twin.txtar":                              "A1 is 3.\n-- in/sheet/A1 --\n3\n-- in/sheet/A1 --\n3\n",
		rootHD + "sheet/twin.hypercase/out/evaluate/outcome":     "passed\n",
		"testdata/sheet/notes.txtar":                             "A1 is 3.\n-- in/sheet/A1 --\n3\n-- variant/cycle/about --\nA cycle.\n-- variant/cycle/notes --\nA note.\n",
		rootHD + "sheet/notes.hypercase/out/evaluate/outcome":    "passed\n",
		"testdata/sheet/written.txtar":                           "A1 is 3.\n-- in/sheet/A1 --\n3\n-- out/evaluate/go/outcome --\npassed\n",
		formatHD + "sheet/written.hypercase/out/resolve/outcome": "passed\n",
	})
	top := writeTree(t, files)
	r := stripIn(t, top, "")
	regsKept := ": left in place, since this run left files in " + rootHD + " and " + formatHD + ", so that strip run again reads the registries as this run did.\n"
	left := ": left its files in the harness directories as they are: the archive has problems of form, so no update writes its files: "
	const fix = " Fix the archive by hand, then run hypercase strip again.\n"
	want := removed(rootHD, 24) + regPath(".") + regsKept + regPath("a/b/c") + regsKept + removed(formatHD, 7) + regPath("format") + regsKept +
		"testdata/sheet/notes.txtar" + left + "variant/cycle/notes: notes is not one of a hand-written variant's sections: about, in, delete, flaws, properties, gaps, via and out." + fix +
		"testdata/sheet/twin.txtar" + left + "in/sheet/A1: the section appears twice." + fix +
		"testdata/sheet/written.txtar" + left + "out/evaluate/go/outcome: it goes in a packed file in a harness directory under testdata/hypercase/, and an archive has only what people write." + fix +
		nextLine
	if r.code != 1 || r.stderr != "" || r.stdout != want {
		t.Errorf("strip exited %d, with stderr %q, and printed (-want +got):\n%s", r.code, r.stderr, diff.Lines([]byte(want), []byte(r.stdout)))
	}
	sameTree(t, top, kept(files, rootHD+"sheet/twin.hypercase/out/evaluate/outcome", rootHD+"sheet/notes.hypercase/out/evaluate/outcome", formatHD+"sheet/written.hypercase/out/resolve/outcome"))
}

// TestStripCorpusEntries: strip lists the inputs of each corpus a registry
// declares, sheet and csv here, as every reader of a corpus does. It
// passes over an entry whose name Go ignores, an editor's lock file
// .#twice.txtar and a directory of drafts _old/, and leaves them as they
// are. Any other entry that is no input fails strip before it removes
// anything: a file that is no archive, a directory, and an archive whose
// name breaks the naming rule.
func TestStripCorpusEntries(t *testing.T) {
	t.Parallel()
	files := with(stripModule(t), map[string]string{
		"testdata/sheet/.#twice.txtar":    "someone@host.1234:1700000000",
		"testdata/sheet/_old/twice.txtar": twiceFull,
		"testdata/sheet/_old/notes.md":    "Notes.\n",
	})
	top := writeTree(t, files)
	stripOK(t, top, "", stripAllOut)
	sameTree(t, top, strippedModule(files))

	for _, tt := range []struct{ entry, data, want string }{
		{"testdata/sheet/notes.md", "Notes.\n", "hypercase strip: testdata/sheet/notes.md is no archive a run reads: an archive's file name ends in .txtar, and notes.md doesn't. Nothing was removed.\nIf it is an archive, give its name the extension .txtar. If not, move it out of the corpus's directory, or delete it, then run hypercase strip again.\n"},
		{"testdata/sheet/old/twice.txtar", twiceHand, "hypercase strip: testdata/sheet/old is no archive a run reads: it is a directory, and an archive is a regular file directly in its corpus's directory. Nothing was removed.\nMove it out of the corpus's directory, or delete it, then run hypercase strip again.\n"},
		{"testdata/csv/Prices.txtar", pricesHand, "hypercase strip: testdata/csv/Prices.txtar is no archive a run reads: the archive's name, \"Prices\", breaks the naming rule: " + archive.NameRule + ", so no test runs on it, and no update writes its files. Nothing was removed.\nRename the archive, then run hypercase strip again.\n"},
	} {
		files := with(files, map[string]string{tt.entry: tt.data})
		top := writeTree(t, files)
		stripFails(t, top, "", 1, nil, tt.want)
		sameTree(t, top, files)
	}
}

// TestViaOfUnnamedTest: the files of a test no registry names over the
// corpus, gone here, out/gone/… and via/gone/…, in a harness directory,
// are files no update writes, so no reader reads them. The view lists them
// as a problem, and drops no section of the archive. Strip with no flags
// removes them, with the rest, and strip --test gone/go fails, since no
// package owns gone, so no harness directory has its files.
func TestViaOfUnnamedTest(t *testing.T) {
	t.Parallel()
	files := module(map[string]string{"x": "An input.\n-- in/sheet/A1 --\n1\n-- out/calc/go/outcome --\npassed\n-- out/gone/go/outcome --\npassed\n-- via/gone/go/sheet/A1 --\n1\n"})
	g := gittest.New(t)
	write(t, g, files)
	written := tree(t, g.Dir)
	for _, p := range []string{rootHD + "sheet/x.hypercase/out/gone/outcome", rootHD + "sheet/x.hypercase/via/gone/sheet/A1"} {
		if _, ok := written[p]; !ok {
			t.Fatalf("the fixture has no %s", p)
		}
	}
	m := model(t, g, "")
	for _, a := range m.Archives {
		for _, sec := range a.Sections {
			if sec.Dropped {
				t.Errorf("the view drops %s of %s", sec.Name, a.Path)
			}
		}
	}
	var unread []view.Problem
	for _, f := range []string{"out/gone/inputs", "out/gone/outcome", "via/gone/sheet/A1"} {
		unread = append(unread, view.Problem{Where: rootHD + "sheet/x.hypercase/" + f, Msg: "no update writes the member, by what the registries say, so the view leaves it out. Delete it, or run hypercase strip, which removes it."})
	}
	if !slices.Equal(m.Problems, unread) {
		t.Errorf("the view's problems are %+v, want %+v", m.Problems, unread)
	}

	stripFails(t, g.Dir, "", 1, []string{"--test", goTest("gone")}, "hypercase strip: --test gone/go matches no file under the corpus root .: no registry of it lists gone/go as its package's own, so no harness directory has its files.\nName a test a package over the corpus root owns.\n")
	sameTree(t, g.Dir, written)
	stripOK(t, g.Dir, "", removed(rootHD, 5)+"Next, run M_UPDATE_GOLDEN=1 go test ./... at the repository's top, and again until nothing changes.\n")
	sameTree(t, g.Dir, without(written, "^"+regexp.QuoteMeta(rootHD)))
}

// TestStripRegistries: strip reads every registry in the repository's
// testdata/hypercase/ before it removes anything. Registries of the corpus
// root that disagree, here on a test two packages own, fail it, and so
// does each registry that can't be read, such as one that records a field
// no registry has, and each whose package has no _test.go file, another
// corpus root's as well. So does each language none of whose registries of
// the corpus root records the root-package check, here rust's beside a go
// root package that records it, and go's and rust's both, in language
// order, as every reader but an update refuses them. It names each, and
// nothing is removed.
func TestStripRegistries(t *testing.T) {
	t.Parallel()
	calc := registry.Registry{Update: sheetsUpdate, Types: []registry.Type{stripSheets(false)},
		Suites: []registry.Suite{{Name: "calc", Description: "Runs calc.", Consumes: stripSheet, Corpora: []string{"sheet"}, Paths: []registry.Path{{Corpus: "sheet"}}, Probe: new(true)}}}
	rust := registry.Registry{Update: sheetsUpdate, CorpusRoot: dirAt("."), TestFiles: []string{"tests/[^.]*.rs", "tests/[^.]*/main.rs"}}
	r, err := root.ParsePackage("r")
	if err != nil {
		t.Fatal(err)
	}
	rustAt := registry.PathOf("rust", r)
	unchecked := func(lang string) string {
		return "for the corpus root ., no " + lang + " registry records a root-package check, so no run of that language reports what no test there owns. A corpus root has a root package in each language whose tests run over it.\n" +
			"Register the root-package check in one " + lang + " package over the corpus root, then run that package's update, which records the check in its registry.\n"
	}
	files := stripModule(t)
	for _, tt := range []struct {
		name    string
		changes map[string]string
		want    []string
	}{
		{"a test twice", map[string]string{regPath("format"): regIn(".", calc), regPath("a/b/c"): regIn(".", calc)}, []string{
			"hypercase strip: the registries of the corpus root . disagree: the test calc/go is owned by ./a/b/c and ./format, each as a suite. Test names are unique per language per corpus root, and one package owns each test.\n" +
				"Rename one of the suites, or remove one.\n" +
				"Nothing was removed. End each disagreement as it says, then run hypercase strip again.\n",
		}},
		{"unreadable", map[string]string{regPath("a/b/c"): "{\n"}, []string{
			"hypercase strip: testdata/hypercase/go/a~b~c/registry.json can't be read as a registry: it is not a registry: unexpected end of JSON input. Nothing was removed.\n" +
				"Fix each registry, by the update that writes it, or delete it, then run hypercase strip again.\n",
		}},
		{"a harness", map[string]string{regPath("a/b/c"): strings.Replace(files[regPath("a/b/c")], "{\n", "{\n  \"harness\": \"a/b/c\",\n", 1)}, []string{
			"hypercase strip: testdata/hypercase/go/a~b~c/registry.json can't be read as a registry: it is not a registry: json: unknown field \"harness\". Nothing was removed.\n",
		}},
		{"several", map[string]string{regPath("a/b/c"): "{\n", "format/x_test.go": "", "step09/x_test.go": ""}, []string{
			"hypercase strip: testdata/hypercase/go/a~b~c/registry.json can't be read as a registry: it is not a registry: unexpected end of JSON input.\n" +
				"testdata/hypercase/go/format/registry.json is a registry, and its test file patterns, [^._]*_test.go, match no regular file, or link to one, in its package's directory, so no test compares it with what the package registers.\n" +
				"testdata/hypercase/go/step09/registry.json is a registry, and its test file patterns, [^._]*_test.go, match no regular file, or link to one, in its package's directory, so no test compares it with what the package registers. Nothing was removed.\n" +
				"Fix each registry, by the update that writes it, or delete it, then run hypercase strip again.\n",
		}},
		{"a language unchecked", map[string]string{"r/tests/corpus.rs": "// A rust harness.\n", rustAt: string(rust.Marshal())}, []string{
			"hypercase strip: " + unchecked("rust") +
				"Nothing was removed. Register each check as it says, then run hypercase strip again.\n",
		}},
		{"each language unchecked", map[string]string{regPath("."): edited(t, files[regPath(".")], func(g *registry.Registry) { g.RootPackage = false }), "r/tests/corpus.rs": "// A rust harness.\n", rustAt: string(rust.Marshal())}, []string{
			"hypercase strip: " + unchecked("go") + unchecked("rust") +
				"Nothing was removed. Register each check as it says, then run hypercase strip again.\n",
		}},
	} {
		t.Run(tt.name, func(t *testing.T) {
			t.Parallel()
			files := with(files, tt.changes)
			top := writeTree(t, files)
			stripFails(t, top, "", 1, nil, tt.want...)
			sameTree(t, top, files)
		})
	}
}

// TestStripRoot: --root names the corpus root, and strip changes nothing
// outside it. Without --root, strip finds the nearest directory, from the
// one it runs in upward, that a registry in the repository's
// testdata/hypercase/ names as its corpus root: run from a/b/c or a/b,
// below the corpus root ., or from .x or testdata/p, it strips the corpus
// root ., and from step09 or step09/testdata, the corpus root step09. With
// no such directory, it asks for --root. Each line names a harness
// directory by its path from the corpus root.
func TestStripRoot(t *testing.T) {
	t.Parallel()
	files := with(stripModule(t), map[string]string{
		".x/x_test.go":         "package x\n",
		"testdata/p/x_test.go": "package p\n",
	})
	module := strippedModule(files)
	step09 := without(files, "^"+regexp.QuoteMeta(step09HD))
	step09Out := removed("../"+step09HD, 16) + nextLine
	for _, tt := range []struct {
		dir  string
		args []string
		out  string
		want map[string]string
	}{
		{"", []string{"--root", "step09"}, step09Out, step09},
		{"format", []string{"--root", "../step09"}, step09Out, step09},
		{"step09", nil, step09Out, step09},
		{"step09/testdata", nil, step09Out, step09},
		{"step09/testdata", []string{"--root", ".."}, step09Out, step09},
		{"a/b/c", nil, stripAllOut, module},
		{"a/b", nil, stripAllOut, module},
		{".x", nil, stripAllOut, module},
		{"testdata/p", nil, stripAllOut, module},
		{"a/b", []string{"--root", "../.."}, stripAllOut, module},
		{"step09", []string{"--root", ".."}, stripAllOut, module},
	} {
		top := writeTree(t, files)
		stripOK(t, top, tt.dir, tt.out, tt.args...)
		sameTree(t, top, tt.want)
	}
	// An absolute --root names the root as a relative one does.
	abs := writeTree(t, files)
	stripOK(t, abs, "format", step09Out, "--root", filepath.Join(abs, "step09"))
	sameTree(t, abs, step09)

	// A directory no registry names is no corpus root, though it has a
	// _test.go file: from step09, with step09's harness directory gone,
	// strip finds the corpus root . above it.
	no09 := without(files, "^"+regexp.QuoteMeta(step09HD))
	top := writeTree(t, no09)
	stripOK(t, top, "step09", stripAllOut)
	sameTree(t, top, strippedModule(no09))

	top = writeTree(t, files)
	for _, tt := range []struct {
		dir  string
		args []string
		want string
	}{
		{"", []string{"--root", "nope"}, "hypercase strip: --root nope names no directory.\nName the corpus root relative to the current directory or by an absolute path.\n"},
		{"", []string{"--root", "a"}, "hypercase strip: " + filepath.Join(top, "a") + " holds no testdata/ directory, so it is no corpus root.\nName the corpus root with --root, relative to the current directory or by an absolute path.\n"},
	} {
		r := stripIn(t, top, tt.dir, tt.args...)
		if r.code != 1 || r.stdout != "" || !strings.HasPrefix(r.stderr, tt.want) {
			t.Errorf("strip %s from %q exited %d, printing %q, with stderr (-want +got):\n%s", strings.Join(tt.args, " "), tt.dir, r.code, r.stdout, diff.Lines([]byte(tt.want), []byte(r.stderr)))
		}
		if strings.Contains(r.stderr, "usage:") {
			t.Errorf("strip %s from %q gave the usage, for no usage error:\n%s", strings.Join(tt.args, " "), tt.dir, r.stderr)
		}
	}
	sameTree(t, top, files)

	// A registry whose corpus root can't be told, one above the
	// repository's top, is refused, and nothing is removed.
	files = stripModule(t)
	files[regPath("format")] = strings.Replace(files[regPath("format")], `"corpusRoot": "."`, `"corpusRoot": ".."`, 1)
	top = writeTree(t, files)
	stripFails(t, top, "", 1, nil, "hypercase strip: testdata/hypercase/go/format/registry.json can't be read as a registry: it is not a registry: the corpus root \"..\" is no clean slash path from the repository's top, such as walkthrough/sheets or .. Nothing was removed.\nFix each registry, by the update that writes it, or delete it, then run hypercase strip again.\n")
	sameTree(t, top, files)

	// A corpus root inside a nested module is a corpus root like any
	// other: strip run in it strips it.
	files = harnessed(t, with(stripFiles(), with(soloRoot("sub/corp"), map[string]string{"sub/go.mod": "module example.com/sub\n\ngo 1.27\n"})))
	top = writeTree(t, files)
	stripOK(t, top, "sub/corp", removed("../../"+harnessDir("sub/corp"), 16)+nextLine)
	sameTree(t, top, without(files, "^"+regexp.QuoteMeta(harnessDir("sub/corp"))))

	// A directory at the top of a repository whose registries name no
	// corpus root at or above it fails strip run from it, and named with
	// --root is stripped as a corpus root with no registries.
	bare := writeTree(t, map[string]string{"testdata/sheet/twice.txtar": twiceHand})
	stripFails(t, bare, "", 1, nil, noRootFound)
	stripOK(t, bare, "", noRegistryLine("."), "--root", ".")

	// A directory in no git repository, none from it upward with a .git,
	// has no registries, so strip refuses it, run from it or named with
	// --root, and removes nothing.
	out := t.TempDir()
	if err := os.MkdirAll(filepath.Join(out, "testdata", "sheet"), 0o755); err != nil {
		t.Fatal(err)
	}
	gittest.InNoRepo(t, out)
	noRepo := "no directory, from " + out + " upward, has a .git, so it is in no git repository"
	stripFails(t, out, "", 1, nil, "hypercase strip: finding the corpus root failed: "+noRepo+".\nName the corpus root with --root, relative to the current directory or by an absolute path.\n")
	stripFails(t, out, "", 1, []string{"--root", "."}, "hypercase strip: finding the corpus root "+out+" failed: "+noRepo+". Nothing was removed.\nFix what failed, then run hypercase strip --root . again.\n")
}

// TestStripOtherTop: a directory below the top with a testdata/hypercase/
// of its own is the top of another repository, or of a copy of one, as
// each of hypercase's fixtures is in place. strip run in it, or below it,
// finds no corpus root: it refuses there, though the registry at the
// outer top names the top as a corpus root, and removes nothing, of the
// copy's harness directories or of the outer corpus root's.
func TestStripOtherTop(t *testing.T) {
	t.Parallel()
	files := with(stripModule(t), map[string]string{
		"testdata/fx/go.mod":          "module example.com/fx\n\ngo 1.27\n",
		"testdata/fx/x_test.go":       "package fx\n",
		"testdata/fx/" + regPath("."): soloRegistry("."),
		"testdata/fx/" + rootHD + "sheet/twice.hypercase/out/evaluate/outcome": "passed\n",
		"testdata/fx/testdata/sheet/twice.txtar":                               twiceHand,
	})
	const want = "hypercase strip: finding the corpus root failed: testdata/fx has a testdata/hypercase/ of its own, so it is the top of another repository, or of a copy of one, and no corpus root of this repository has it in it. Nothing was removed.\nRun strip in that repository, or name a corpus root of this one with --root, relative to the current directory or by an absolute path.\n"
	top := writeTree(t, files)
	for _, dir := range []string{"testdata/fx", "testdata/fx/testdata/sheet"} {
		r := stripIn(t, top, dir)
		if r.code != 1 || r.stdout != "" || r.stderr != want {
			t.Errorf("strip from %s exited %d, printing %q, with stderr (-want +got):\n%s", dir, r.code, r.stdout, diff.Lines([]byte(want), []byte(r.stderr)))
		}
	}
	sameTree(t, top, files)
}

// TestStripRerun: strip's line for a marked hypercase gives the command to
// strip the hypercase, and that command, run from the same directory, strips the
// same corpus root, and no other. It names the root with --root unless
// strip, run there without it, finds the same root after the run. Strip
// keeps the registries that name the corpus root while it leaves any file,
// as it does the marked hypercase's, so strip run again finds the root it finds
// before the run: from step09, from a/b/c below the corpus root ., and at
// the root, the command names no root, and from step09 with --root .., which
// names another root than strip finds there, it names that root.
func TestStripRerun(t *testing.T) {
	t.Parallel()
	const gaps = "-- gaps --\nevaluate/go Evaluates A1 to 6. Waits on sheets#4.\n"
	twice := strings.Replace(twiceFull, "-- out/evaluate/go/outcome --", gaps+"-- out/evaluate/go/outcome --", 1)
	for _, tt := range []struct {
		name string
		dir  string
		args []string
		cmd  string // the marked hypercase's command, past hypercase strip
		hd   string // the harness directory whose files of the marked hypercase the command strips
		out  string // the line for it, by its path from the corpus root
	}{
		{"from step09", "step09", nil, "--test evaluate/go --gaps", step09HD, "../" + step09HD},
		{"from a/b/c", "a/b/c", nil, "--test evaluate/go --gaps", rootHD, rootHD},
		{"from step09 with --root ..", "step09", []string{"--root", ".."}, "--root .. --test evaluate/go --gaps", rootHD, rootHD},
		{"at the corpus root", "", nil, "--test evaluate/go --gaps", rootHD, rootHD},
	} {
		t.Run(strings.ReplaceAll(tt.name, "/", "_"), func(t *testing.T) {
			t.Parallel()
			files := harnessed(t, with(stripFiles(), map[string]string{"step09/testdata/sheet/twice.txtar": twice, "testdata/sheet/twice.txtar": twice}))
			top := writeTree(t, files)
			r := stripIn(t, top, tt.dir, tt.args...)
			line := "testdata/sheet/twice.txtar: left the hypercase evaluate/go, which the gap on line 1 of gaps marks; hypercase strip " + tt.cmd + " strips it, and evaluate/go's other marked hypercases\n"
			if r.code != 0 || r.stderr != "" || !strings.Contains(r.stdout, line) {
				t.Fatalf("strip %s from %q exited %d, with stderr %q, and printed no line %q:\n%s", strings.Join(tt.args, " "), tt.dir, r.code, r.stderr, line, r.stdout)
			}
			after := tree(t, top)
			stripOK(t, top, tt.dir, removed(tt.out, 2)+nextLine, strings.Fields(tt.cmd)...)
			sameTree(t, top, without(after, "^"+regexp.QuoteMeta(tt.hd)+"sheet/twice\\.hypercase/out/evaluate/"))
		})
	}
}

// TestStripRerunQuoted: a line that says to run strip again quotes a
// corpus root whose path has a space, so that a POSIX shell reads the
// command as the arguments strip takes, and the command, run with them,
// strips the root. It runs sh to read the command, so it skips where there
// is none.
func TestStripRerunQuoted(t *testing.T) {
	t.Parallel()
	sh, err := exec.LookPath("sh")
	if err != nil {
		t.Skipf("no sh to read the command: %v", err)
	}
	corp := soloRoot("my corp")
	corp["my corp/testdata/sheet/twice.txtar"] = strings.Replace(twiceFull, "-- out/evaluate/go/outcome --", "-- gaps --\nevaluate/go Evaluates A1 to 6. Waits on sheets#4.\n-- out/evaluate/go/outcome --", 1)
	files := harnessed(t, with(stripFiles(), corp))
	top := writeTree(t, files)
	r := stripIn(t, top, "", "--root", "my corp")
	m := regexp.MustCompile(`left the hypercase evaluate/go, which the gap on line 1 of gaps marks; hypercase strip (.*) strips it, `).FindStringSubmatch(r.stdout)
	if r.code != 0 || r.stderr != "" || m == nil || m[1] != fmt.Sprintf("--root 'my corp' --test %s --gaps", goTest("evaluate")) {
		t.Fatalf("strip --root 'my corp' exited %d, printing no command with the root quoted:\n%s%s", r.code, r.stdout, r.stderr)
	}
	out, err := exec.Command(sh, "-c", "set -- "+m[1]+`; for a; do printf '%s\n' "$a"; done`).Output()
	if err != nil {
		t.Fatalf("sh reading %s: %v", m[1], err)
	}
	args := strings.Split(strings.TrimSuffix(string(out), "\n"), "\n")
	if want := []string{"--root", "my corp", "--test", goTest("evaluate"), "--gaps"}; !slices.Equal(args, want) {
		t.Fatalf("sh reads %s as %q, not %q", m[1], args, want)
	}
	after := tree(t, top)
	hd := harnessDir("my corp")
	stripOK(t, top, "", removed("../"+hd, 2)+nextLine, args...)
	sameTree(t, top, without(after, "^"+regexp.QuoteMeta(hd)+"sheet/twice\\.hypercase/out/evaluate/"))
}

// readOnly takes the write permission from the directory rel, under top,
// so that no file in it can be removed, and gives it back when the test
// ends. It skips the test where that doesn't stop a removal, as for root.
func readOnly(t *testing.T, top, rel string) {
	t.Helper()
	dir := filepath.Join(top, filepath.FromSlash(rel))
	if err := os.Chmod(dir, 0o555); err != nil {
		t.Fatal(err)
	}
	t.Cleanup(func() { os.Chmod(dir, 0o755) })
	probe := filepath.Join(dir, "probe")
	if err := os.WriteFile(probe, nil, 0o644); err == nil {
		os.Remove(probe)
		t.Skip("a directory with no write permission takes a new file here, as it does for root, so no removal fails in it")
	}
}

// TestStripFailedRemoval: a packed file whose rewrite fails keeps all its
// members, with a line that says why, and a registry whose removal fails
// is left, and strip exits 1 either way, having removed the rest. It keeps
// the registries while it leaves a member, so that strip run again, once
// what failed is fixed, reads them as this run did, and removes the
// members, then them. A registry it leaves keeps the registry that records
// the root-package check of its language, so that strip run again finds
// the check. Each fails by taking the write permission from the directory
// the file is in.
func TestStripFailedRemoval(t *testing.T) {
	t.Parallel()
	files := stripModule(t)
	t.Run("a packed file", func(t *testing.T) {
		t.Parallel()
		const dir, file = "sheet", "sheet/twice.hypercase"
		top := writeTree(t, files)
		readOnly(t, top, formatHD+dir)
		r := stripIn(t, top, "")
		regsKept := ": left in place, since this run left files in " + formatHD + ", so that strip run again reads the registries as this run did.\n"
		want := removed(rootHD, 24) + regPath(".") + regsKept + regPath("a/b/c") + regsKept + removed(formatHD, 1) + regPath("format") + regsKept +
			formatHD + file + ": left its members in place: rewriting it without those to remove failed: remove " + filepath.Join(top, filepath.FromSlash(formatHD+file)) + ": permission denied. Fix what failed, then run hypercase strip again.\n" +
			nextLine
		if r.code != 1 || r.stderr != "" || r.stdout != want {
			t.Errorf("strip exited %d, with stderr %q, and printed (-want +got):\n%s", r.code, r.stderr, diff.Lines([]byte(want), []byte(r.stdout)))
		}
		var members []string
		for p := range files {
			if strings.HasPrefix(p, formatHD+file+"/") {
				members = append(members, p)
			}
		}
		if len(members) == 0 {
			t.Fatalf("the fixture has no member of %s", formatHD+file)
		}
		sameTree(t, top, kept(files, members...))
		if err := os.Chmod(filepath.Join(top, filepath.FromSlash(formatHD+dir)), 0o755); err != nil {
			t.Fatal(err)
		}
		stripOK(t, top, "", removed(formatHD, len(members))+nextLine)
		sameTree(t, top, strippedModule(files))
	})
	t.Run("a registry", func(t *testing.T) {
		t.Parallel()
		top := writeTree(t, files)
		readOnly(t, top, abcHD)
		r := stripIn(t, top, "")
		want := removed(rootHD, 24) +
			regPath(".") + ": left in place, since this run left another go registry, so that strip run again finds the root-package check this one records.\n" +
			regPath("a/b/c") + ": left in place: removing it failed: remove " + filepath.Join(top, filepath.FromSlash(regPath("a/b/c"))) + ": permission denied. Fix what failed, then run hypercase strip again.\n" +
			removed(formatHD, 7) + nextLine
		if r.code != 1 || r.stderr != "" || r.stdout != want {
			t.Errorf("strip exited %d, with stderr %q, and printed (-want +got):\n%s", r.code, r.stderr, diff.Lines([]byte(want), []byte(r.stdout)))
		}
		sameTree(t, top, with(strippedModule(files), map[string]string{regPath("."): files[regPath(".")], regPath("a/b/c"): files[regPath("a/b/c")]}))
		if err := os.Chmod(filepath.Join(top, filepath.FromSlash(abcHD)), 0o755); err != nil {
			t.Fatal(err)
		}
		stripOK(t, top, "", nextLine)
		sameTree(t, top, strippedModule(files))
	})
}

// TestStripUnknownEntries: with no flags, strip removes each entry of a
// harness directory the layout has no place for, as no update writes one:
// a file beside the registry, a directory whose name is no corpus's, a
// file in a corpus's directory, a directory there, a packed file whose
// name is no archive's, and a member of a packed file that is no member
// of a hypercase or a perturbation's variant. With --test, it leaves them. No
// two entries' names differ only in case, so the test runs the same on a
// disk that doesn't tell case apart.
func TestStripUnknownEntries(t *testing.T) {
	t.Parallel()
	entries := map[string]string{
		formatHD + "notes.md":                                "Notes.\n",
		formatHD + "Old/twice.hypercase/out/resolve/outcome": "passed\n",
		formatHD + "sheet/notes.md":                          "Notes.\n",
		formatHD + "sheet/twice/out/resolve/outcome":         "passed\n",
		formatHD + "sheet/Old.hypercase":                     "== out/resolve/outcome 7 ==\npassed\n\n",
		formatHD + "sheet/twice.hypercase/notes.md":          "Notes.\n",
	}
	files := with(stripModule(t), entries)
	top := writeTree(t, files)
	stripOK(t, top, "", removed(rootHD, 24)+removed(formatHD, 13)+nextLine)
	sameTree(t, top, strippedModule(files))

	top = writeTree(t, files)
	stripOK(t, top, "", removed(formatHD, 6)+nextLine, "--test", goTest("resolve"))
	sameTree(t, top, without(files, "^"+regexp.QuoteMeta(formatHD)+`sheet/twice\.hypercase/(variant/[^/]+/|perturbation/[^/]+/)?out/resolve/`))
}

// TestStripTempFiles: with no flags, strip removes the temp files an
// update that stopped part way left, named as tempwrite names them: in a
// corpus's directory, and beside a registry. With --test, it leaves them.
// A member of a packed file whose name starts with the same prefix is a
// member like any other: here an output of evaluate's hypercase, which strip
// removes with the hypercase's other members, with --test evaluate/go too.
func TestStripTempFiles(t *testing.T) {
	t.Parallel()
	temps := map[string]string{
		rootHD + "sheet/" + tempwrite.Prefix + "1": "half\n",
		rootHD + tempwrite.Prefix + "3":            "half\n",
	}
	for p := range temps {
		if !archive.IsTemp(path.Base(p)) {
			t.Fatalf("%s is no temp file", p)
		}
	}
	member := rootHD + "sheet/twice.hypercase/out/evaluate/" + tempwrite.Prefix + "2"
	files := with(stripModule(t), with(temps, map[string]string{member: "whole\n"}))
	top := writeTree(t, files)
	stripOK(t, top, "", removed(rootHD, 27)+removed(formatHD, 7)+nextLine)
	sameTree(t, top, strippedModule(files))

	top = writeTree(t, files)
	stripOK(t, top, "", removed(rootHD, 13)+nextLine, "--test", goTest("evaluate"))
	sameTree(t, top, without(files, "^"+regexp.QuoteMeta(rootHD)+`[^/]+/[^/]+/(variant/[^/]+/|perturbation/[^/]+/)?out/evaluate/`))
}

// TestStripStaleEntries: strip removes the files no update writes any
// longer, even where a gap marks the hypercase they would be files of: the
// directory of an archive that is gone, that of an archive of a corpus no
// registry declares, and the files of a test in the harness directory of
// a package that doesn't own it, here format's of evaluate, where the gaps
// fixture's gap marks evaluate/go of twice. --test removes those in the
// harness directory of the package that owns the test, and leaves the
// marked hypercase's files there.
func TestStripStaleEntries(t *testing.T) {
	t.Parallel()
	stale := map[string]string{
		rootHD + "sheet/gone.hypercase/out/evaluate/outcome":    "passed\n",
		rootHD + "tsv/x.hypercase/out/evaluate/outcome":         "passed\n",
		formatHD + "sheet/twice.hypercase/out/evaluate/outcome": "passed\n",
	}
	files := with(gapsModule(t), stale)
	top := writeTree(t, files)
	stripOK(t, top, "", removed(rootHD, 12)+"testdata/sheet/twice.txtar: left the hypercase evaluate/go, which the gap on line 1 of gaps marks; hypercase strip --test evaluate/go --gaps strips it, and evaluate/go's other marked hypercases\n"+nextLine, "--test", goTest("evaluate"))
	sameTree(t, top, with(without(files, "^"+regexp.QuoteMeta(rootHD)+`[^/]+/[^/]+/(variant/[^/]+/|perturbation/[^/]+/)?out/evaluate/`), map[string]string{
		gapsLeft[0]: files[gapsLeft[0]],
		gapsLeft[1]: files[gapsLeft[1]],
		formatHD + "sheet/twice.hypercase/out/evaluate/outcome": files[formatHD+"sheet/twice.hypercase/out/evaluate/outcome"],
	}))

	top = writeTree(t, files)
	if r := stripIn(t, top, ""); r.code != 0 || r.stderr != "" {
		t.Fatalf("strip exited %d:\n%s%s", r.code, r.stdout, r.stderr)
	}
	sameTree(t, top, kept(files, gapsLeft...))
}

// TestStripLock: strip takes the corpus root's lock exclusively to remove
// files, so it waits for a run that has the lock shared, as a run that
// reads the harness directories has it, and finishes once the run releases
// it. With the test in place of the run, strip, with files to remove, is
// still running a second after it starts.
func TestStripLock(t *testing.T) {
	t.Parallel()
	files := stripModule(t)
	top := writeTree(t, files)
	release, err := rootlock.Shared(root.LockIn(top))
	if err != nil {
		t.Fatal(err)
	}
	done := make(chan result, 1)
	go func() { done <- stripIn(t, top, "") }()
	select {
	case r := <-done:
		release()
		t.Fatalf("strip finished while the test had the lock shared, exiting %d:\n%s%s", r.code, r.stdout, r.stderr)
	case <-time.After(time.Second):
	}
	release()
	if r := <-done; r.code != 0 || r.stderr != "" || r.stdout != stripAllOut {
		t.Errorf("strip exited %d, with stderr %q, and printed (-want +got):\n%s", r.code, r.stderr, diff.Lines([]byte(stripAllOut), []byte(r.stdout)))
	}
	sameTree(t, top, strippedModule(files))
}

// linkIn puts a symbolic link in place of rel, under top, moving what it
// replaces to shared/<name>.d. The link names target, relative to its
// directory, or, for "", what it replaces. unlinkIn moves rel back, and
// removes shared/ once it is empty.
func linkIn(t *testing.T, top, rel, target string) {
	t.Helper()
	p := filepath.Join(top, filepath.FromSlash(rel))
	moved := filepath.Join(top, "shared", filepath.Base(rel)+".d")
	if err := os.MkdirAll(filepath.Dir(moved), 0o755); err != nil {
		t.Fatal(err)
	}
	if err := os.Rename(p, moved); err != nil {
		t.Fatal(err)
	}
	target = filepath.FromSlash(target)
	if target == "" {
		var err error
		if target, err = filepath.Rel(filepath.Dir(p), moved); err != nil {
			t.Fatal(err)
		}
	}
	if err := os.Symlink(target, p); err != nil {
		t.Skipf("making a symbolic link failed: %v", err)
	}
}

func unlinkIn(t *testing.T, top, rel string) {
	t.Helper()
	p := filepath.Join(top, filepath.FromSlash(rel))
	if err := os.Remove(p); err != nil {
		t.Fatal(err)
	}
	if err := os.Rename(filepath.Join(top, "shared", filepath.Base(rel)+".d"), p); err != nil {
		t.Fatal(err)
	}
	shared := filepath.Join(top, "shared")
	entries, err := os.ReadDir(shared)
	if err != nil {
		t.Fatal(err)
	}
	if len(entries) == 0 {
		if err := os.Remove(shared); err != nil {
			t.Fatal(err)
		}
	}
}

// TestStripLinks: nothing under the corpus root's testdata/ is a symbolic
// link, so one there fails strip, exit 1, before it removes anything, the
// registries included, whatever it names: a corpus's directory, an
// archive, nothing or itself. Nor is anything in a harness directory, as
// every reader of one refuses a link, since a revision's tree has no files
// under one: a directory of checks' findings and an archive's packed file
// each fail strip too. A link in place of testdata/hypercase/, the
// repository's registries at its top, fails strip as a failure to read the
// registries. TestStripTestdataLink covers testdata/ itself.
func TestStripLinks(t *testing.T) {
	t.Parallel()
	const one = ". Nothing was removed.\nRemove it, or replace it with a copy of what it names, if it names anything, then run hypercase strip again.\n"
	type link struct{ rel, target string } // a target of "" names what the link replaces
	files := stripModule(t)
	for _, tt := range []struct {
		links []link
		want  string
	}{
		{[]link{{"testdata/sheet", ""}}, "hypercase strip: testdata/ holds no symbolic links: testdata/sheet is one" + one},
		{[]link{{"testdata/sheet/twice.txtar", ""}}, "hypercase strip: testdata/ holds no symbolic links: testdata/sheet/twice.txtar is one" + one},
		{[]link{{"testdata/hypercase", ""}}, "hypercase strip: reading the repository's registries failed: testdata/hypercase is a symbolic link, and a revision's tree has no files under a link, so only a reader of the files on disk would find the repository's registries under it. Nothing was removed.\nFix what failed, then run hypercase strip again.\n"},
		{[]link{{"testdata/sheet", "../shared/missing"}}, "hypercase strip: testdata/ holds no symbolic links: testdata/sheet is one" + one},
		{[]link{{"testdata/sheet", "sheet"}}, "hypercase strip: testdata/ holds no symbolic links: testdata/sheet is one" + one},
		{[]link{{"testdata/csv", ""}, {"testdata/sheet", ""}}, "hypercase strip: testdata/ holds no symbolic links: testdata/csv and testdata/sheet are links. Nothing was removed.\nRemove each, or replace it with a copy of what it names, if it names anything, then run hypercase strip again.\n"},
		{[]link{{formatHD + "checks", ""}}, "hypercase strip: testdata/ holds no symbolic links: " + formatHD + "checks is one" + one},
		{[]link{{rootHD + "sheet/twice.hypercase", ""}}, "hypercase strip: testdata/ holds no symbolic links: " + rootHD + "sheet/twice.hypercase is one" + one},
	} {
		top := writeTree(t, files)
		for _, l := range tt.links {
			linkIn(t, top, l.rel, l.target)
		}
		stripFails(t, top, "", 1, nil, tt.want)
		for _, l := range tt.links {
			unlinkIn(t, top, l.rel)
		}
		sameTree(t, top, files)
	}
}

// TestStripTestdataLink: a symbolic link in place of the corpus root's
// testdata/ fails strip, exit 1, before it reads anything through it,
// whatever the link names: a directory, nothing, itself or a file. That
// is so at a corpus root and below one, with --root and without, and the
// line that says to run strip again names --root where strip run without
// it would find another corpus root, or none. The repository's registries
// are in its testdata/, which no reader reads through a link, so a link in
// place of it fails strip of any corpus root, found or named with --root,
// as a failure to read the registries. With no registry once the link is
// gone, strip run again says that none names a corpus root.
func TestStripTestdataLink(t *testing.T) {
	t.Parallel()
	const linkedRegistries = "testdata is a symbolic link, and a revision's tree has no files under a link, so only a reader of the files on disk would find the repository's registries under it"
	const found = "hypercase strip: reading the repository's registries failed: " + linkedRegistries + ". Nothing was removed.\nFix what failed, then run hypercase strip again.\n"
	linkedRoot := func(again string) string {
		return "hypercase strip: testdata is a symbolic link, and a corpus root's testdata/ is a directory that holds none. Nothing was removed.\nRemove it, or replace it with a copy of what it names, if it names anything, then run " + again + "\n"
	}
	files := stripModule(t)
	for _, at := range []struct {
		link, dir string
		args      []string
		want      string
	}{
		{"testdata", "", nil, found},
		{"testdata", "", []string{"--root", "."}, linkedRoot("hypercase strip --root . again.")},
		{"testdata", "", []string{"--root", "step09"}, "hypercase strip: reading the registries of the corpus root step09 failed: " + linkedRegistries + ". Nothing was removed.\nFix what failed, then run hypercase strip --root step09 again.\n"},
		{"testdata", "a/b/c", nil, found},
		{"step09/testdata", "step09", nil, linkedRoot("hypercase strip again.")},
		{"step09/testdata", "step09", []string{"--root", "."}, linkedRoot("hypercase strip again.")},
		{"step09/testdata", "", []string{"--root", "step09"}, linkedRoot("hypercase strip --root step09 again.")},
	} {
		for _, names := range []string{"a directory", "nothing", "itself", "a file"} {
			t.Run(fmt.Sprintf("%s naming %s, from %s, by %s", at.link, names, filepath.ToSlash(filepath.Join(".", at.dir)), strings.Join(append([]string{"hypercase strip"}, at.args...), " ")), func(t *testing.T) {
				top := writeTree(t, files)
				target := map[string]string{"a directory": "", "nothing": "missing", "itself": "testdata"}[names]
				if names == "a file" {
					rel, err := filepath.Rel(filepath.Dir(filepath.Join(top, filepath.FromSlash(at.link))), filepath.Join(top, "go.mod"))
					if err != nil {
						t.Fatal(err)
					}
					target = filepath.ToSlash(rel)
				}
				linkIn(t, top, at.link, target)
				stripFails(t, filepath.Join(top, filepath.FromSlash(at.dir)), "", 1, at.args, at.want)
				unlinkIn(t, top, at.link)
				sameTree(t, top, files)
			})
		}
	}
	t.Run("testdata naming a directory, with no testdata/hypercase/", func(t *testing.T) {
		files := map[string]string{"testdata/sheet/twice.txtar": twiceHand}
		top := writeTree(t, files)
		linkIn(t, top, "testdata", "")
		stripFails(t, top, "", 1, nil, found)
		unlinkIn(t, top, "testdata")
		sameTree(t, top, files)
		stripFails(t, top, "", 1, nil, noRootFound)
	})
}

// TestStripRootPastLink: strip reads the testdata/ of the corpus root it
// names, and the repository's, where the registries are, and no others,
// so a symbolic link in place of another directory's testdata/ fails
// nothing: from a/b/c, by --root ../../../step09, with the testdata/ of
// a/b/c a link to a directory, to nothing, to itself or to a file, strip
// strips step09 and leaves the link and its target as they were.
func TestStripRootPastLink(t *testing.T) {
	t.Parallel()
	for _, tt := range []struct{ names, target string }{
		{"a directory", ""},
		{"nothing", "missing"},
		{"itself", "testdata"},
		{"a file", "../../../go.mod"},
	} {
		t.Run(tt.names, func(t *testing.T) {
			files := with(stripModule(t), map[string]string{"a/b/c/testdata/notes.txt": "Not under a corpus root's testdata/.\n"})
			top := writeTree(t, files)
			linkIn(t, top, "a/b/c/testdata", tt.target)
			stripOK(t, top, "a/b/c", removed("../"+step09HD, 16)+nextLine, "--root", "../../../step09")
			switch fi, err := os.Lstat(filepath.Join(top, "a", "b", "c", "testdata")); {
			case err != nil:
				t.Errorf("a/b/c/testdata is gone after strip: %v", err)
			case fi.Mode()&os.ModeSymlink == 0:
				t.Errorf("a/b/c/testdata is no symbolic link after strip")
			}
			unlinkIn(t, top, "a/b/c/testdata")
			sameTree(t, top, without(files, "^"+regexp.QuoteMeta(step09HD)))
		})
	}
}

// TestStripRegistryUnread: a registry's file that can't be read fails
// strip, which names it, and nothing is removed: a directory in its
// place, and a file with no permissions.
func TestStripRegistryUnread(t *testing.T) {
	t.Parallel()
	files := with(stripModule(t), map[string]string{regPath("."): "", regPath(".") + "/x": "x\n"})
	top := writeTree(t, files)
	stripFails(t, top, "", 1, nil, "hypercase strip: testdata/hypercase/go/_top/registry.json can't be read as a registry: it is no registry: a registry is a regular file. Nothing was removed.\nFix each registry, by the update that writes it, or delete it, then run hypercase strip again.\n")
	sameTree(t, top, files)

	files = stripModule(t)
	top = writeTree(t, files)
	reg := filepath.Join(top, filepath.FromSlash(regPath(".")))
	if err := os.Chmod(reg, 0); err != nil {
		t.Fatal(err)
	}
	t.Cleanup(func() { os.Chmod(reg, 0o644) })
	if _, err := os.ReadFile(reg); err == nil {
		t.Skip("a file with no permissions reads here, as it does for root, so no read fails on it")
	}
	stripFails(t, top, "", 1, nil, "hypercase strip: reading the repository's registries failed: reading testdata/hypercase/go/_top/registry.json: permission denied. Nothing was removed.\nFix what failed, then run hypercase strip again.\n")
	if err := os.Chmod(reg, 0o644); err != nil {
		t.Fatal(err)
	}
	sameTree(t, top, files)
}

// TestStripUnreadTestdata: a directory under the corpus root's testdata/
// that can't be read fails strip's walk for archives, and strip exits 1
// having removed nothing, as reading the corpus root's testdata/ fails.
func TestStripUnreadTestdata(t *testing.T) {
	t.Parallel()
	files := with(stripModule(t), map[string]string{"testdata/sheet/old/y.txtar": "A1 is 3.\n"})
	top := writeTree(t, files)
	locked := filepath.Join(top, "testdata", "sheet", "old")
	if err := os.Chmod(locked, 0); err != nil {
		t.Fatal(err)
	}
	t.Cleanup(func() { os.Chmod(locked, 0o755) })
	if _, err := os.ReadDir(locked); err == nil {
		t.Skip("a directory with no permissions reads here, as it does for root, so no walk fails on it")
	}
	stripFails(t, top, "", 1, nil, "hypercase strip: reading testdata failed: ", "permission denied. Nothing was removed.\nFix what failed, then run hypercase strip again.\n")
	if err := os.Chmod(locked, 0o755); err != nil {
		t.Fatal(err)
	}
	sameTree(t, top, files)
}

// TestStripToys: on a copy of the walkthrough's toy module, stripping each
// of its corpus roots, then running the update over the whole module until
// it changes nothing, gives back every file as it was. Strip removes
// files of the harness directories and changes nothing else. Stale files a
// person left are gone after strip: a removed suite's files, in twice's
// directory in the harness directory of each root's package at the root,
// and a findings file no check writes. The toy's known gaps keep their
// files: step04's negative's are all of hypercases a gap marks.
func TestStripToys(t *testing.T) {
	t.Parallel()
	top, dir, goCmd := toyCopy(t)
	regs := filepath.Join(top, filepath.FromSlash(root.Registries))
	want, wantRegs := tree(t, dir), tree(t, regs)
	roots := corpusRoots(t, top)

	// harness gives the harness directory of the toy's package in pkg, a
	// slash path from the toy's directory, by its slash path from regs.
	harness := func(pkg string) string {
		return strings.TrimPrefix(harnessDir(path.Join(toyAt, pkg)), root.Registries+"/")
	}
	stale := map[string]string{harness("step06") + "checks/gone.txt": "sheet/twice gone\n"}
	for _, r := range roots {
		if _, ok := wantRegs[harness(r)+root.RegistryFile]; !ok {
			t.Fatalf("the toy has no package at its corpus root %s", r)
		}
		stale[harness(r)+"sheet/twice.hypercase/out/gone/outcome"] = "passed\n"
	}
	for p, data := range stale {
		if file, name, ok := subtree.SplitMember(p); ok {
			if err := subtree.Rewrite(filepath.Join(regs, filepath.FromSlash(file)), func(m map[string][]byte) { m[name] = []byte(data) }); err != nil {
				t.Fatal(err)
			}
			continue
		}
		full := filepath.Join(regs, filepath.FromSlash(p))
		if err := os.MkdirAll(filepath.Dir(full), 0o755); err != nil {
			t.Fatal(err)
		}
		if err := os.WriteFile(full, []byte(data), 0o644); err != nil {
			t.Fatal(err)
		}
	}
	stripToy(t, dir, roots)
	sameTree(t, dir, want)
	strippedRegs := tree(t, regs)
	for _, p := range slices.Sorted(maps.Keys(strippedRegs)) {
		if w, ok := wantRegs[p]; !ok || strippedRegs[p] != w {
			t.Errorf("strip left %s, which the toy doesn't commit, or changed it", p)
		}
	}
	negative := regexp.MustCompile("^" + regexp.QuoteMeta(strings.TrimSuffix(harness("step04"), "/")) + `(~[^/]+)?/sheet/negative\.hypercase/`)
	n := 0
	for _, p := range slices.Sorted(maps.Keys(wantRegs)) {
		if negative.MatchString(p) {
			n++
			if _, ok := strippedRegs[p]; !ok {
				t.Errorf("strip removed %s, a file of a hypercase of step04's negative, each of which a gap marks", p)
			}
		}
	}
	if n == 0 {
		t.Error("step04's negative has no files in a harness directory")
	}

	for pass := 1; ; pass++ {
		before := tree(t, top)
		goCmd([]string{sheetsVar + "=1"}, "test", "-count=1", "./...")
		if maps.Equal(tree(t, top), before) {
			break
		}
		if pass == 5 {
			t.Fatalf("the update still changes files after %d passes", pass)
		}
	}
	sameTree(t, dir, want)
	sameTree(t, regs, wantRegs)
}

// TestStripToysReportFirst: on a copy of the walkthrough's toy module, with
// each of its corpus roots stripped, the report tests, run in the update
// before the packages that write prices' calc sections back, write every
// report as it was. A report test copies its corpus root as it finds it,
// and in the update of the whole module, the other packages over the root
// write their sections back while it runs (#74). The report tests run
// twice, each time with the committed reports removed: first alone, with
// every corpus stripped, then after the update of their own packages
// alone, as go test ./... can order them, where prices has the files of
// its own package's hypercases and none of calc's, which each root's cli
// package writes.
func TestStripToysReportFirst(t *testing.T) {
	t.Parallel()
	top, dir, goCmd := toyCopy(t)
	want := tree(t, dir)
	stripToy(t, dir, corpusRoots(t, top))
	var reports, pkgs []string
	for _, p := range slices.Sorted(maps.Keys(want)) {
		if strings.HasSuffix(p, "/testdata/report.txt") || strings.HasSuffix(p, "/testdata/report.html") {
			reports = append(reports, p)
			if pkg, _, _ := strings.Cut(p, "/testdata/"); !slices.Contains(pkgs, "./"+pkg) {
				pkgs = append(pkgs, "./"+pkg)
			}
		}
	}
	if len(reports) == 0 {
		t.Fatal("the toy commits no report")
	}
	update := []string{sheetsVar + "=1"}
	reportsFirst := func(state string) {
		t.Helper()
		for _, p := range reports {
			if err := os.Remove(filepath.Join(dir, filepath.FromSlash(p))); err != nil {
				t.Fatal(err)
			}
		}
		goCmd(update, append([]string{"test", "-count=1", "-run=^TestReport$"}, pkgs...)...)
		got := tree(t, dir)
		for _, p := range reports {
			g, ok := got[p]
			switch {
			case !ok:
				t.Errorf("%s, the report tests didn't write %s", state, p)
			case g != want[p]:
				t.Errorf("%s, %s differs (-want +got):\n%s", state, p, diff.Lines([]byte(want[p]), []byte(g)))
			}
		}
	}

	reportsFirst("With every corpus stripped")
	goCmd(update, append([]string{"test", "-count=1", "-run=^TestCorpus$"}, pkgs...)...)
	files := tree(t, top)
	for _, pkg := range pkgs {
		own := harnessDir(path.Join(toyAt, pkg)) + "sheet/prices.hypercase/out/evaluate/outcome"
		calc := harnessDir(path.Join(toyAt, pkg, "cli")) + "sheet/prices.hypercase/out/calc/outcome"
		_, hasOwn := files[own]
		_, hasCalc := files[calc]
		if !hasOwn || hasCalc {
			t.Fatalf("after the update of %s alone, %s is there: %t, and %s: %t, where the report tests are to find the first and not the second", strings.Join(pkgs, " "), own, hasOwn, calc, hasCalc)
		}
	}
	reportsFirst("After the update of the report tests' own packages alone")
}

// toyCopy copies the walkthrough's toy module, and returns the copy's top,
// the toy's directory in the copy and a function that runs go there, which
// fails the test unless go exits 0. Each go command runs off any
// workspace, with GOFLAGS dropped from its environment, though a GOFLAGS
// set in the go env file still applies, and with neither update variable
// unless extra sets one.
//
// The toy's go.mod replaces hypercase by ../.., hypercase's own module,
// where step 9's report test also builds the hypercase command. So the
// toy is copied to walkthrough/sheets in a copy of that module, which
// copyModule makes, the top of a git repository, as its .git directory
// makes it, with the registries of the toy's packages at its top.
func toyCopy(t *testing.T) (top, dir string, goCmd func(extra []string, args ...string)) {
	t.Helper()
	hc, err := filepath.Abs(filepath.Join("..", ".."))
	if err != nil {
		t.Fatal(err)
	}
	toy := filepath.FromSlash(toyAt)
	top = t.TempDir()
	if err := copyModule(hc, top, toy); err != nil {
		t.Fatal(err)
	}
	if err := os.Mkdir(filepath.Join(top, ".git"), 0o755); err != nil {
		t.Fatal(err)
	}
	for p, data := range toyRegistriesAt(t, hc) {
		full := filepath.Join(top, filepath.FromSlash(p))
		if err := os.MkdirAll(filepath.Dir(full), 0o755); err != nil {
			t.Fatal(err)
		}
		if err := os.WriteFile(full, []byte(data), 0o644); err != nil {
			t.Fatal(err)
		}
	}
	dir = filepath.Join(top, toy)
	var env []string
	for _, kv := range os.Environ() {
		if k, _, _ := strings.Cut(kv, "="); k != "GOFLAGS" && k != "GOWORK" && k != sheetsVar && k != goldenVar && k != "PWD" {
			env = append(env, kv)
		}
	}
	env = append(env, "GOWORK=off")
	goCmd = func(extra []string, args ...string) {
		t.Helper()
		cmd := exec.Command("go", args...)
		cmd.Dir, cmd.Env = dir, append(slices.Clone(env), extra...)
		if out, err := cmd.CombinedOutput(); err != nil {
			t.Fatalf("go %s: %v\n%s", strings.Join(args, " "), err, out)
		}
	}
	return top, dir, goCmd
}

// toyRegistriesAt returns the files of the harness directories of the
// toy's packages in the repository whose top is hc, their registries
// among them, by their slash paths from there.
func toyRegistriesAt(t *testing.T, hc string) map[string]string {
	t.Helper()
	files := map[string]string{}
	regs := filepath.Join(hc, filepath.FromSlash(root.Registries))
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
			if pkg, ok := root.PackageOfHarnessDir(e.Name()); !ok || !strings.HasPrefix(pkg.Dir()+"/", toyAt+"/") {
				continue
			}
			dir := path.Join(root.Registries, l.Name(), e.Name())
			err := fs.WalkDir(os.DirFS(hc), dir, func(p string, d fs.DirEntry, err error) error {
				if err != nil || d.IsDir() {
					return err
				}
				data, err := os.ReadFile(filepath.Join(hc, filepath.FromSlash(p)))
				files[p] = string(data)
				return err
			})
			if err != nil {
				t.Fatal(err)
			}
		}
	}
	return files
}

// copyModule copies hypercase's module at hc to top as the go command
// reads it, with the toy at toy. Outside the toy, it leaves out what no
// build of the module reads, any of which can change while it copies: a
// directory or file the go command ignores, whose name starts with . or
// _, as .git, the worktrees under .claude and an editor's swap file do; a
// testdata directory, which the module's own tests write; a directory
// with a go.mod of its own, another module; rust/, the Rust
// implementation; target/, where cargo writes its builds; and a file that
// isn't a regular file, as a link, which may lead nowhere, as an editor's
// lock file does. In the toy, it copies every file but a lock file, and
// fails on one that isn't a regular file, which the strip tests couldn't
// compare.
func copyModule(hc, top, toy string) error {
	ignored := func(name string) bool { return strings.HasPrefix(name, ".") || strings.HasPrefix(name, "_") }
	return filepath.WalkDir(hc, func(p string, d os.DirEntry, err error) error {
		if err != nil {
			return err
		}
		rel, _ := filepath.Rel(hc, p)
		inToy := rel == toy || strings.HasPrefix(rel, toy+string(filepath.Separator))
		name := d.Name()
		if d.IsDir() {
			switch {
			case rel == ".":
				return nil
			case name == ".git":
				return filepath.SkipDir
			case inToy:
				return nil
			case ignored(name) || name == "testdata" || rel == "rust" || rel == "target":
				return filepath.SkipDir
			}
			if _, err := os.Stat(filepath.Join(p, "go.mod")); err == nil {
				return filepath.SkipDir
			}
			return nil
		}
		switch {
		case name == ".git" || name == archive.LockFile:
			return nil
		case inToy && !d.Type().IsRegular():
			return fmt.Errorf("%s isn't a regular file, which the toy's copy can't compare", p)
		case !inToy && (ignored(name) || !d.Type().IsRegular()):
			return nil
		}
		data, err := os.ReadFile(p)
		if err != nil {
			return err
		}
		if err := os.MkdirAll(filepath.Join(top, filepath.Dir(rel)), 0o755); err != nil {
			return err
		}
		return os.WriteFile(filepath.Join(top, rel), data, 0o644)
	})
}

// copyTree writes a module like hypercase's under a new temp dir, the top
// of a git repository, as writeTree makes it, with files, by slash path,
// and links, from slash path to where each leads, and returns it.
func copyTree(t *testing.T, files, links map[string]string) string {
	t.Helper()
	hc := writeTree(t, files)
	for link, to := range links {
		full := filepath.Join(hc, filepath.FromSlash(link))
		if err := os.MkdirAll(filepath.Dir(full), 0o755); err != nil {
			t.Fatal(err)
		}
		if err := os.Symlink(to, full); err != nil {
			t.Fatal(err)
		}
	}
	return hc
}

// TestCopyModule: a copy of the module has its packages' files and every
// file of the toy, its own . and _ directories among them, but its lock
// file; and none of what no build of the module reads: what the go
// command ignores, the worktrees under .claude and an editor's swap file
// among them, the testdata outside the toy, another module, and rust/,
// with cargo's builds; nor a link, to nothing, as an editor's lock file
// is and a file removed as the copy reads it would be, or to a directory.
func TestCopyModule(t *testing.T) {
	t.Parallel()
	hc := copyTree(t, map[string]string{
		"go.mod":                                          "module example.com/m\n",
		"m.go":                                            "package m\n",
		"internal/x/x.go":                                 "package x\n",
		"internal/x/.x.go.swp":                            "swap\n",
		"internal/x/_x.go":                                "package x\n",
		"testdata/x.txt":                                  "x\n",
		"_scratch/s.go":                                   "package s\n",
		".claude/worktrees/w/.git":                        "gitdir: /elsewhere\n",
		".claude/worktrees/w/target/w.rcgu.o":             "o\n",
		"walkthrough/site/go.mod":                         "module example.com/site\n",
		"walkthrough/site/main.go":                        "package main\n",
		"walkthrough/sheets/go.mod":                       "module example.com/sheets\n",
		"walkthrough/sheets/.keep":                        "",
		"walkthrough/sheets/_fixtures/f.txt":              "f\n",
		"walkthrough/sheets/.hidden/h.txt":                "h\n",
		"walkthrough/sheets/testdata/sheet.txt":           "sheet\n",
		"walkthrough/sheets/testdata/" + archive.LockFile: "",
		"Cargo.toml":                                      "[workspace]\n",
		"rust/crates/c/Cargo.toml":                        "[package]\n",
		"target/debug/deps/built.rcgu.o":                  "o\n",
	}, map[string]string{
		".#m.go":             "someone@host.1:2",
		"docs":               "walkthrough",
		"internal/x/gone.go": "removed",
	})
	top := t.TempDir()
	if err := copyModule(hc, top, filepath.Join("walkthrough", "sheets")); err != nil {
		t.Fatal(err)
	}
	got := map[string]string{}
	err := filepath.WalkDir(top, func(p string, d os.DirEntry, err error) error {
		if err != nil || d.IsDir() {
			return err
		}
		data, err := os.ReadFile(p)
		if err != nil {
			return err
		}
		rel, _ := filepath.Rel(top, p)
		got[filepath.ToSlash(rel)] = string(data)
		return nil
	})
	if err != nil {
		t.Fatal(err)
	}
	want := map[string]string{
		"go.mod":                                "module example.com/m\n",
		"m.go":                                  "package m\n",
		"Cargo.toml":                            "[workspace]\n",
		"internal/x/x.go":                       "package x\n",
		"walkthrough/sheets/go.mod":             "module example.com/sheets\n",
		"walkthrough/sheets/.keep":              "",
		"walkthrough/sheets/_fixtures/f.txt":    "f\n",
		"walkthrough/sheets/.hidden/h.txt":      "h\n",
		"walkthrough/sheets/testdata/sheet.txt": "sheet\n",
	}
	if !maps.Equal(got, want) {
		t.Errorf("the copy is %v, want %v", got, want)
	}
}

// TestCopyModuleToyLink: a link in the toy, which the strip tests couldn't
// compare, fails the copy, naming it.
func TestCopyModuleToyLink(t *testing.T) {
	t.Parallel()
	hc := copyTree(t, map[string]string{
		"go.mod":                              "module example.com/m\n",
		"walkthrough/sheets/go.mod":           "module example.com/sheets\n",
		"walkthrough/sheets/testdata/a.txtar": "a\n",
	}, map[string]string{
		"walkthrough/sheets/testdata/b.txtar": "a.txtar",
	})
	err := copyModule(hc, t.TempDir(), filepath.Join("walkthrough", "sheets"))
	if err == nil || !strings.Contains(err.Error(), filepath.Join("walkthrough", "sheets", "testdata", "b.txtar")+" isn't a regular file") {
		t.Errorf("copying a toy with a link: %v, want an error naming the link", err)
	}
}

// corpusRoots returns the toy's corpus roots, each a directory a registry
// at top, the top of the toy's copy, names, sorted, by their slash paths
// from the toy's directory. It fails the test unless there is more than
// one.
func corpusRoots(t *testing.T, top string) []string {
	t.Helper()
	named, err := registry.ReadRoots(os.DirFS(top))
	if err != nil {
		t.Fatal(err)
	}
	var roots []string
	for _, r := range named {
		rel, ok := strings.CutPrefix(r.Dir(), toyAt+"/")
		if !ok {
			t.Fatalf("a registry of the toy names the corpus root %s, outside the toy", r)
		}
		roots = append(roots, rel)
	}
	slices.Sort(roots)
	if len(roots) < 2 {
		t.Fatalf("the toy's corpus roots are %q, and it has more", roots)
	}
	return roots
}

// stripToy runs hypercase strip --root on each of roots, in the toy at dir,
// and fails the test unless each exits 0 and says to run the toy's update
// next.
func stripToy(t *testing.T, dir string, roots []string) {
	t.Helper()
	for _, r := range roots {
		res := stripIn(t, dir, "", "--root", r)
		if res.code != 0 || res.stderr != "" || !strings.HasSuffix(res.stdout, "Next, run SHEETS_UPDATE_GOLDEN=1 go test ./... in "+toyAt+", and again until nothing changes.\n") {
			t.Fatalf("strip --root %s exited %d, printing:\n%s%s", r, res.code, res.stdout, res.stderr)
		}
	}
}
