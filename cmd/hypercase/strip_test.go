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

	"github.com/sdboyer/hypercase/archive"
	"github.com/sdboyer/hypercase/internal/diff"
	"github.com/sdboyer/hypercase/internal/gittest"
	"github.com/sdboyer/hypercase/internal/hooks"
	"github.com/sdboyer/hypercase/internal/lang"
	"github.com/sdboyer/hypercase/internal/registry"
	"github.com/sdboyer/hypercase/internal/root"
	"github.com/sdboyer/hypercase/internal/view"
	"github.com/sdboyer/hypercase/internal/walk"
)

// The strip fixture: a module at the top of a repository, whose corpus
// root is its root, with three packages over it, ., format and a/b/c, and
// a second corpus root, step09, with a package of its own. Every
// package's registry is in the top's testdata/hypercase/go/. Its archives
// are the sheets': twice, a sheet with a hand-written variant, cycle, and
// the variants of the perturbations looped and renamed; and prices, a CSV
// that the file converter import makes a sheet of, with a hand-written
// variant, doubled, and the variant of the perturbation padded. The
// registries record only what strip reads, and two packages have findings
// files.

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

// stripRegistry returns the registry of the package in pkg over the
// corpus root c, slash paths from the repository's top, that records the
// update u, and the root-package check where pkg is c.
func stripRegistry(pkg, c string, u registry.Update) string {
	return regIn(c, registry.Registry{Update: u, RootPackage: pkg == c})
}

// stripModule returns the strip fixture's files, by slash path: the
// packages ., format and a/b/c over the corpus root at the top of the
// repository, and step09 over its own. Each package with a registry has a
// _test.go file, as the update writes one.
func stripModule() map[string]string {
	return map[string]string{
		"go.mod":                              "module example.com/sheets\n\ngo 1.27\n",
		"x_test.go":                           "package sheets\n",
		"format/x_test.go":                    "package format\n",
		"a/b/c/x_test.go":                     "package c\n",
		"step09/x_test.go":                    "package step09\n",
		regPath("."):                          stripRegistry(".", ".", sheetsUpdate),
		"testdata/checks/located.txt":         "sheet/twice evaluate\n",
		"testdata/sheet/twice.txtar":          twiceFull,
		"testdata/csv/prices.txtar":           pricesFull,
		regPath("format"):                     stripRegistry("format", ".", sheetsUpdate),
		"format/testdata/checks/formulas.txt": "sheet/twice A1 =B1*2\n",
		"format/testdata/checks/notes.md":     "Not a check's findings.\n",
		regPath("a/b/c"):                      stripRegistry("a/b/c", ".", sheetsUpdate),
		regPath("step09"):                     stripRegistry("step09", "step09", sheetsUpdate),
		"step09/testdata/sheet/twice.txtar":   twiceFull,
	}
}

// writeTree writes files, by slash path, under a new temp dir, the top of
// a git repository, as its .git directory makes it, and returns it.
func writeTree(t *testing.T, files map[string]string) string {
	t.Helper()
	dir := t.TempDir()
	if err := os.Mkdir(filepath.Join(dir, ".git"), 0o755); err != nil {
		t.Fatal(err)
	}
	for p, data := range files {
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

// tree reads every file under dir, by slash path, but the corpus roots'
// lock files, which strip creates as an update does.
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
		files[filepath.ToSlash(rel)] = string(data)
		return nil
	})
	if err != nil {
		t.Fatal(err)
	}
	return files
}

// sameTree checks that dir holds exactly the files want holds.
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
			t.Errorf("hypercase strip %s: stderr doesn't hold %q:\n%s", strings.Join(args, " "), w, r.stderr)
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

func sectionCount(data string) int { return len(archive.Parse([]byte(data)).Sections) }

const nextLine = "Next, run SHEETS_UPDATE_GOLDEN=1 go test ./... at the repository's top, and again until nothing changes.\n"

// TestStripAll: with no flags, strip removes every update-written section
// of every archive under the corpus root, base, variants and perturbations'
// variants, via/ included, and leaves every hand-written section's bytes,
// in their order. It removes the registries that record the corpus root
// and the findings files in their packages' testdata/checks/, and nothing
// of the corpus root step09.
func TestStripAll(t *testing.T) {
	t.Parallel()
	for _, hand := range []string{twiceHand, pricesHand} {
		if a := archive.Parse([]byte(hand)); len(a.Check()) > 0 || len(a.HandWrittenSections()) != len(a.Sections) {
			t.Fatalf("a hand-written form isn't one:\n%s", hand)
		}
	}
	files := stripModule()
	top := writeTree(t, files)
	stripOK(t, top, "", fmt.Sprintf("testdata/csv/prices.txtar: removed %d sections\ntestdata/sheet/twice.txtar: removed %d sections\n", sectionCount(pricesFull)-sectionCount(pricesHand), sectionCount(twiceFull)-sectionCount(twiceHand))+nextLine)
	sameTree(t, top, with(files, map[string]string{
		"testdata/sheet/twice.txtar":          twiceHand,
		"testdata/csv/prices.txtar":           pricesHand,
		regPath("."):                          "",
		"testdata/checks/located.txt":         "",
		regPath("format"):                     "",
		"format/testdata/checks/formulas.txt": "",
		regPath("a/b/c"):                      "",
	}))

	// Again, with nothing left to strip and no registry to name the
	// corpus root or the update: strip finds no corpus root, and with
	// --root, it strips nothing.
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

// TestStripNoRegistry: with no registry that names a directory from the
// one strip runs in upward as its corpus root, strip finds no corpus root,
// so it fails, naming --root, and nothing is written. With --root, it
// removes the same sections from the archives, and its last line says to
// run the project's update.
func TestStripNoRegistry(t *testing.T) {
	t.Parallel()
	files := with(stripModule(), map[string]string{
		regPath("."):      "",
		regPath("format"): "",
		regPath("a/b/c"):  "",
	})
	top := writeTree(t, files)
	stripFails(t, top, "", 1, nil, noRootFound)
	sameTree(t, top, files)
	stripOK(t, top, "", fmt.Sprintf("testdata/csv/prices.txtar: removed %d sections\ntestdata/sheet/twice.txtar: removed %d sections\n", sectionCount(pricesFull)-sectionCount(pricesHand), sectionCount(twiceFull)-sectionCount(twiceHand))+noRegistryLine("."), "--root", ".")
	sameTree(t, top, with(files, map[string]string{
		"testdata/sheet/twice.txtar": twiceHand,
		"testdata/csv/prices.txtar":  pricesHand,
	}))
}

// goTest and goPerturbation give the test and the perturbation's variant of
// the name that the Go hypercase runs, as strip's flags take them.
func goTest(name string) string { return archive.NewTestID(name, lang.Go).String() }

func goPerturbation(name string) string { return archive.PerturbationID(name, lang.Go).NameAndLang() }

// TestStripTest: --test limits strip to the test's sections, at every
// level, a file converter's via/ among them, and leaves the registries and
// findings files.
func TestStripTest(t *testing.T) {
	t.Parallel()
	for _, tt := range []struct {
		test           string
		twice, prices  string
		twiceN, priceN int
	}{
		{"evaluate", filtered(twiceFull, `^(variant/[^/]+/|perturbation/[^/]+/[^/]+/)?out/evaluate/go/`), filtered(pricesFull, `^(variant/[^/]+/|perturbation/[^/]+/[^/]+/)?out/evaluate/go/`), 6, 6},
		{"import", twiceFull, filtered(pricesFull, `^(variant/[^/]+/|perturbation/[^/]+/[^/]+/)?(via|out)/import/go/`), 0, 6},
	} {
		t.Run(tt.test, func(t *testing.T) {
			t.Parallel()
			files := stripModule()
			top := writeTree(t, files)
			var want string
			if tt.priceN > 0 {
				want += fmt.Sprintf("testdata/csv/prices.txtar: removed %d sections\n", tt.priceN)
			}
			if tt.twiceN > 0 {
				want += fmt.Sprintf("testdata/sheet/twice.txtar: removed %d sections\n", tt.twiceN)
			}
			stripOK(t, top, "", want+nextLine, "--test", goTest(tt.test))
			sameTree(t, top, with(files, map[string]string{
				"testdata/sheet/twice.txtar": tt.twice,
				"testdata/csv/prices.txtar":  tt.prices,
			}))
		})
	}
}

// TestStripPerturbation: --perturbation limits strip to the sections under
// the perturbation's variant, its inputs among them, and leaves the
// registries and findings files. With --test, only the test's sections
// under the variant go.
func TestStripPerturbation(t *testing.T) {
	t.Parallel()
	files := stripModule()
	top := writeTree(t, files)
	stripOK(t, top, "", "testdata/sheet/twice.txtar: removed 4 sections\n"+nextLine, "--perturbation", goPerturbation("looped"))
	sameTree(t, top, with(files, map[string]string{"testdata/sheet/twice.txtar": filtered(twiceFull, `^perturbation/looped/go/`)}))

	top = writeTree(t, files)
	stripOK(t, top, "", "testdata/sheet/twice.txtar: removed 2 sections\n"+nextLine, "--perturbation", goPerturbation("looped"), "--test", goTest("resolve"))
	sameTree(t, top, with(files, map[string]string{"testdata/sheet/twice.txtar": filtered(twiceFull, `^perturbation/looped/go/out/resolve/go/`)}))

	top = writeTree(t, files)
	stripOK(t, top, "", "testdata/csv/prices.txtar: removed 2 sections\n"+nextLine, "--test", goTest("import"), "--perturbation", goPerturbation("padded"))
	sameTree(t, top, with(files, map[string]string{"testdata/csv/prices.txtar": filtered(pricesFull, `^perturbation/padded/go/(via|out)/import/go/`)}))
}

// TestStripNoMatch: a --test or --perturbation that matches no section under
// the corpus root fails, naming it, and nothing is written.
func TestStripNoMatch(t *testing.T) {
	t.Parallel()
	files := stripModule()
	top := writeTree(t, files)
	for _, tt := range []struct {
		args []string
		want string
	}{
		{[]string{"--test", goTest("nutrition")}, "hypercase strip: --test nutrition/go matches no section under the corpus root .: no archive holds out/nutrition/go/… or via/nutrition/go/…, at any level.\nName a test or perturbation whose sections an archive holds.\n"},
		{[]string{"--perturbation", goPerturbation("nope")}, "hypercase strip: --perturbation nope/go matches no section under the corpus root .: no archive holds perturbation/nope/go/…."},
		{[]string{"--test", goTest("import"), "--perturbation", goPerturbation("looped")}, "hypercase strip: --test import/go --perturbation looped/go matches no section under the corpus root .: no archive holds perturbation/looped/go/out/import/go/… or perturbation/looped/go/via/import/go/…."},
		{[]string{"--test", goTest("padded")}, "hypercase strip: --test padded/go matches no section"},
	} {
		stripFails(t, top, "", 1, tt.args, tt.want)
	}
	if _, err := os.Stat(filepath.Join(top, "testdata", archive.LockFile)); !errors.Is(err, os.ErrNotExist) {
		t.Errorf("a strip that matched nothing took the lock: %v", err)
	}
	sameTree(t, top, files)
}

// TestStripNoMatchLeft: when only archives that strip leaves as they are
// hold the sections --test names, the failure lists those archives, each
// with why, and no other, and nothing is written. An archive that can't be
// read is listed with them, since it may hold them.
func TestStripNoMatchLeft(t *testing.T) {
	t.Parallel()
	const twin = "A1 is 3.\n-- in/sheet/A1 --\n3\n-- out/nutrition/go/outcome --\npassed\n-- out/nutrition/go/outcome --\npassed\n"
	const stray = "A1 is 3.\n-- in/sheet/A1 --\n3\n-- out/nutrition/go/outcome --\npassed\n"
	files := with(stripModule(), map[string]string{
		"testdata/sheet/twin.txtar":  twin,
		"testdata/sheet/old/y.txtar": stray,
		"testdata/x.txtar":           strings.ReplaceAll(stray, "nutrition", "evaluate"),
	})
	top := writeTree(t, files)
	r := stripIn(t, top, "", "--test", goTest("nutrition"))
	want := `hypercase strip: --test nutrition/go matches no section that strip removes under the corpus root .. Only archives that it leaves as they are hold out/nutrition/go/… or via/nutrition/go/…, at any level, or can't be read:
testdata/sheet/old/y.txtar: an archive belongs directly in a corpus's directory, testdata/<corpus>/, and this one is below testdata/sheet/, so it is no input. Move it into a corpus's directory, or delete it.
testdata/sheet/twin.txtar: the archive has problems of form, so no update writes it: out/nutrition/go/outcome: the section appears twice. Fix the archive by hand.
Fix them, then run hypercase strip --test nutrition/go again.
`
	if r.code != 1 || r.stdout != "" || r.stderr != want {
		t.Errorf("strip --test nutrition/go exited %d, printing %q, with stderr (-want +got):\n%s", r.code, r.stdout, diff.Lines([]byte(want), []byte(r.stderr)))
	}
	sameTree(t, top, files)

	// An archive that can't be read, one with no permissions, may hold
	// them, and is listed with why.
	files = with(stripModule(), map[string]string{"testdata/sheet/locked.txtar": stray})
	top = writeTree(t, files)
	locked := filepath.Join(top, "testdata", "sheet", "locked.txtar")
	if err := os.Chmod(locked, 0); err != nil {
		t.Fatal(err)
	}
	t.Cleanup(func() { os.Chmod(locked, 0o644) })
	if _, err := os.ReadFile(locked); err == nil {
		t.Skip("a file with no permissions reads here, as it does for root, so no read fails on it")
	}
	r = stripIn(t, top, "", "--test", goTest("nutrition"))
	want = "hypercase strip: --test nutrition/go matches no section that strip removes under the corpus root .. Only archives that it leaves as they are hold out/nutrition/go/… or via/nutrition/go/…, at any level, or can't be read:\ntestdata/sheet/locked.txtar: reading it failed: open " + locked + ": permission denied.\nFix them, then run hypercase strip --test nutrition/go again.\n"
	if r.code != 1 || r.stdout != "" || r.stderr != want {
		t.Errorf("strip --test nutrition/go exited %d, printing %q, with stderr (-want +got):\n%s", r.code, r.stdout, diff.Lines([]byte(want), []byte(r.stderr)))
	}
	if err := os.Chmod(locked, 0o644); err != nil {
		t.Fatal(err)
	}
	sameTree(t, top, files)
}

// TestStripWalk: the walk for archives passes over a directory under
// testdata/ that a registry names as another corpus root, and over one
// with a testdata/hypercase/ of its own, the top of another repository's
// copy, and strip leaves their files as they are, and doesn't list them.
// A directory with a go.mod, a nested module, is neither, so the walk
// reads it: strip lists its archive, which lies below a corpus's
// directory, as one it left as it was.
func TestStripWalk(t *testing.T) {
	t.Parallel()
	const stray = "A1 is 3.\n-- in/sheet/A1 --\n3\n-- out/evaluate/go/outcome --\npassed\n"
	files := with(stripModule(), map[string]string{
		"testdata/nested/go.mod":                  "module example.com/nested\n\ngo 1.27\n",
		"testdata/nested/sheet/b.txtar":           stray,
		"testdata/inner/" + regPath("."):          stripRegistry(".", ".", sheetsUpdate),
		"testdata/inner/testdata/sheet/c.txtar":   stray,
		"testdata/inner/testdata/sheet/d/e.txtar": stray,
		"testdata/inner/sheet/f.txtar":            stray,
		"named/x_test.go":                         "package named\n",
		regPath("named"):                          stripRegistry("named", "testdata/named", sheetsUpdate),
		"testdata/named/testdata/sheet/g.txtar":   stray,
		"testdata/named/sheet/h.txtar":            stray,
	})
	top := writeTree(t, files)
	r := stripIn(t, top, "")
	const kept = ": left in place, since this run left a *.txtar file as it was, so that strip, run again as that file's line says, reads the registry as this run did.\n"
	want := fmt.Sprintf("testdata/csv/prices.txtar: removed %d sections\n", sectionCount(pricesFull)-sectionCount(pricesHand)) + keptRegs(kept) +
		"testdata/nested/sheet/b.txtar: left as it was: an archive belongs directly in a corpus's directory, testdata/<corpus>/, and this one is below testdata/nested/, so it is no input. Move it into a corpus's directory, or delete it, then run hypercase strip again.\n" +
		fmt.Sprintf("testdata/sheet/twice.txtar: removed %d sections\n", sectionCount(twiceFull)-sectionCount(twiceHand)) + nextLine
	if r.code != 1 || r.stderr != "" || r.stdout != want {
		t.Errorf("strip exited %d, with stderr %q, and printed (-want +got):\n%s", r.code, r.stderr, diff.Lines([]byte(want), []byte(r.stdout)))
	}
	sameTree(t, top, with(files, map[string]string{
		"testdata/sheet/twice.txtar":          twiceHand,
		"testdata/csv/prices.txtar":           pricesHand,
		"testdata/checks/located.txt":         "",
		"format/testdata/checks/formulas.txt": "",
	}))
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
	files := with(stripModule(), map[string]string{
		regPath("format"):   stripRegistry("format", ".", registry.Update{Dir: dirAt("format"), Command: "FORMAT_UPDATE_GOLDEN=1 go test ./..."}),
		"r/tests/corpus.rs": "// A rust harness.\n",
		rustAt:              string(rust.Marshal()),
	})
	top := writeTree(t, files)
	stripOK(t, top, "", fmt.Sprintf("testdata/csv/prices.txtar: removed %d sections\ntestdata/sheet/twice.txtar: removed %d sections\n", sectionCount(pricesFull)-sectionCount(pricesHand), sectionCount(twiceFull)-sectionCount(twiceHand))+
		"Next, run SHEETS_UPDATE_GOLDEN=1 go test ./... at the repository's top, FORMAT_UPDATE_GOLDEN=1 go test ./... in format and SHEETS_UPDATE_GOLDEN=1 cargo test --workspace in r, and again until nothing changes.\n")
	sameTree(t, top, with(files, map[string]string{
		"testdata/sheet/twice.txtar":          twiceHand,
		"testdata/csv/prices.txtar":           pricesHand,
		regPath("."):                          "",
		"testdata/checks/located.txt":         "",
		regPath("format"):                     "",
		"format/testdata/checks/formulas.txt": "",
		regPath("a/b/c"):                      "",
		rustAt:                                "",
	}))
}

// TestStripUsage: a repeated flag, an unknown flag, an argument and an
// empty or ill-formed name each fail with the usage, and nothing is
// written.
func TestStripUsage(t *testing.T) {
	t.Parallel()
	files := stripModule()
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

// The gaps fixture: the strip fixture with four cases a gap marks. twice's
// gaps mark evaluate/go and perturbation/looped/go resolve/go, its variant
// cycle's mark resolve/go, and prices's mark import/go.
const (
	twiceGaps  = "evaluate/go Evaluates A1 to 6, and B1 to 3. Waits on sheets#4.\nperturbation/looped/go resolve/go Names the cycle's cells. Waits on sheets#5.\n"
	cycleGaps  = "resolve/go Says which cell to break the cycle at. Waits on sheets#6.\n"
	pricesGaps = "import/go Keeps the price's currency. Waits on sheets#7.\n"
)

func gapsModule() map[string]string {
	twice := strings.Replace(twiceFull, "-- out/evaluate/go/outcome --", "-- gaps --\n"+twiceGaps+"-- out/evaluate/go/outcome --", 1)
	twice = strings.Replace(twice, "-- variant/cycle/in/sheet/B1 --", "-- variant/cycle/gaps --\n"+cycleGaps+"-- variant/cycle/in/sheet/B1 --", 1)
	prices := strings.Replace(pricesFull, "-- via/import/go/sheet/A1 --", "-- gaps --\n"+pricesGaps+"-- via/import/go/sheet/A1 --", 1)
	return with(stripModule(), map[string]string{"testdata/sheet/twice.txtar": twice, "testdata/csv/prices.txtar": prices})
}

// TestStripGaps: strip leaves the sections of a case a gap marks in place,
// a file converter's via/ among them, and lists the case, with the command
// that strips it, which names the corpus root, since a strip of every
// section removes the registries that name it; --gaps strips them too.
// Only the marked case's sections are left: a perturbation's inputs and
// the cases no gap marks are stripped. Every gaps section keeps its bytes.
func TestStripGaps(t *testing.T) {
	t.Parallel()
	files := gapsModule()
	top := writeTree(t, files)
	stripOK(t, top, "", `testdata/csv/prices.txtar: removed 11 sections
testdata/csv/prices.txtar: left the case import/go, which the gap on line 1 of gaps marks; hypercase strip --root . --test import/go --gaps strips it, and import/go's other marked cases
testdata/sheet/twice.txtar: removed 10 sections
testdata/sheet/twice.txtar: left the case evaluate/go, which the gap on line 1 of gaps marks; hypercase strip --root . --test evaluate/go --gaps strips it, and evaluate/go's other marked cases
testdata/sheet/twice.txtar: left the case variant/cycle/resolve/go, which the gap on line 1 of variant/cycle/gaps marks; hypercase strip --root . --test resolve/go --gaps strips it, and resolve/go's other marked cases
testdata/sheet/twice.txtar: left the case perturbation/looped/go/resolve/go, which the gap on line 2 of gaps marks; hypercase strip --root . --test resolve/go --perturbation looped/go --gaps strips it, and resolve/go's other marked cases under perturbation/looped/go/
`+nextLine)
	got := tree(t, top)
	for _, tt := range []struct{ path, want string }{
		{"testdata/sheet/twice.txtar", `A1 is twice B1.
-- in/sheet/A1 --
=B1*2
-- in/sheet/B1 --
3
-- gaps --
` + twiceGaps + `-- out/evaluate/go/outcome --
passed
-- out/evaluate/go/values.txt --
A1 6
B1 3
-- variant/cycle/about --
B1 refers back to A1, so the sheet has a cycle.
-- variant/cycle/flaws --
circular
-- variant/cycle/gaps --
` + cycleGaps + `-- variant/cycle/in/sheet/B1 --
=A1
-- variant/cycle/out/resolve/go/error.txt --
A1 -> B1 -> A1: cycle
-- variant/cycle/out/resolve/go/outcome --
failed
-- perturbation/looped/go/out/resolve/go/error.txt --
A1 -> A1: cycle
-- perturbation/looped/go/out/resolve/go/outcome --
failed
`},
		{"testdata/csv/prices.txtar", `A CSV of one price, which import makes a sheet of.
-- in/csv/prices.csv --
A1,3
-- gaps --
` + pricesGaps + `-- via/import/go/sheet/A1 --
3
-- out/import/go/outcome --
passed
-- variant/doubled/about --
The price is doubled.
-- variant/doubled/in/csv/prices.csv --
A1,6
`},
	} {
		if got[tt.path] != tt.want {
			t.Errorf("%s (-want +got):\n%s", tt.path, diff.Lines([]byte(tt.want), []byte(got[tt.path])))
		}
	}

	// --gaps strips the marked cases too, and leaves every gaps section.
	// The strip of every section removed the registries, so --root names
	// the corpus root.
	stripOK(t, top, "", "testdata/csv/prices.txtar: removed 2 sections\ntestdata/sheet/twice.txtar: removed 6 sections\n"+noRegistryLine("."), "--root", ".", "--gaps")
	got = tree(t, top)
	for path, gaps := range map[string][]string{
		"testdata/sheet/twice.txtar": {"gaps", twiceGaps, "variant/cycle/gaps", cycleGaps},
		"testdata/csv/prices.txtar":  {"gaps", pricesGaps},
	} {
		a := archive.Parse([]byte(got[path]))
		if len(a.Sections) != len(a.HandWrittenSections()) {
			t.Errorf("%s keeps update-written sections:\n%s", path, got[path])
		}
		for i := 0; i < len(gaps); i += 2 {
			if data, _ := a.Section(gaps[i]); string(data) != gaps[i+1] {
				t.Errorf("%s's %s is %q, not %q", path, gaps[i], data, gaps[i+1])
			}
		}
	}
}

// TestStripVariantGap: strip leaves the in/ and delete of a perturbation's
// variant a gap marks, and lists the variant, with the command that strips
// it: --perturbation with the variant, and --gaps. The cases on the
// variant, which no gap marks, go. That command strips the variant's
// sections, and those of the perturbation's variant of each other archive
// under the corpus root, which a gap marks too here, as the line says; and
// --gaps with no other flag strips them too.
func TestStripVariantGap(t *testing.T) {
	t.Parallel()
	const gaps = "perturbation/renamed/go * renamed keeps the names A1 and B1. Waits on sheets#8.\n"
	twice := strings.Replace(twiceFull, "-- out/evaluate/go/outcome --", "-- gaps --\n"+gaps+"-- out/evaluate/go/outcome --", 1)
	files := with(stripModule(), map[string]string{"testdata/sheet/twice.txtar": twice, "testdata/sheet/again.txtar": twice})
	top := writeTree(t, files)
	r := stripIn(t, top, "")
	if r.code != 0 || r.stderr != "" {
		t.Fatalf("strip exited %d:\n%s", r.code, r.stderr)
	}
	left := func(name string) string {
		return "testdata/sheet/" + name + ".txtar: removed 13 sections\ntestdata/sheet/" + name + ".txtar: left the variant perturbation/renamed/go, which the gap on line 1 of gaps marks; hypercase strip --root . --perturbation renamed/go --gaps strips it, with every other section under perturbation/renamed/go/, and renamed/go's variants of the other archives under the corpus root, those a gap marks among them\n"
	}
	if !strings.Contains(r.stdout, left("again")+left("twice")) {
		t.Errorf("strip doesn't list the variants it left:\n%s", r.stdout)
	}
	kept := filtered(twice, `^(out/|variant/cycle/out/|perturbation/looped/go/|perturbation/renamed/go/out/)`)
	for _, p := range []string{"testdata/sheet/again.txtar", "testdata/sheet/twice.txtar"} {
		if got := tree(t, top)[p]; got != kept {
			t.Errorf("%s (-want +got):\n%s", p, diff.Lines([]byte(kept), []byte(got)))
		}
	}
	stripped := tree(t, top)
	stripsBoth := "testdata/sheet/again.txtar: removed 3 sections\ntestdata/sheet/twice.txtar: removed 3 sections\n" + noRegistryLine(".")

	// The command strip printed strips the variant of each archive.
	stripOK(t, top, "", stripsBoth, "--root", ".", "--perturbation", goPerturbation("renamed"), "--gaps")
	for _, p := range []string{"testdata/sheet/again.txtar", "testdata/sheet/twice.txtar"} {
		if got, want := tree(t, top)[p], filtered(kept, `^perturbation/renamed/go/`); got != want {
			t.Errorf("%s (-want +got):\n%s", p, diff.Lines([]byte(want), []byte(got)))
		}
	}

	// So does --gaps alone.
	top = writeTree(t, stripped)
	stripOK(t, top, "", stripsBoth, "--root", ".", "--gaps")
	for _, p := range []string{"testdata/sheet/again.txtar", "testdata/sheet/twice.txtar"} {
		if got, want := tree(t, top)[p], filtered(kept, `^perturbation/renamed/go/`); got != want {
			t.Errorf("%s (-want +got):\n%s", p, diff.Lines([]byte(want), []byte(got)))
		}
	}
}

// TestStripGapCommand: the command strip prints for a marked case strips
// that case and the test's other marked cases, and no other. Each, run as
// its line says after a strip with no flags, leaves the marked cases of
// the other tests. perturbation/looped/go/resolve/go's, with --perturbation,
// leaves variant/cycle/resolve/go; variant/cycle/resolve/go's, which no flag
// limits to its variant, strips perturbation/looped/go/resolve/go too.
func TestStripGapCommand(t *testing.T) {
	t.Parallel()
	top := writeTree(t, gapsModule())
	r := stripIn(t, top, "")
	if r.code != 0 || r.stderr != "" {
		t.Fatalf("strip exited %d:\n%s", r.code, r.stderr)
	}
	stripped := tree(t, top)
	cmds := map[string][]string{}
	for _, m := range regexp.MustCompile(`left the case (\S+), which [^;]* marks; hypercase strip (.*) strips it, `).FindAllStringSubmatch(r.stdout, -1) {
		cmds[m[1]] = strings.Fields(m[2])
	}
	if len(cmds) != 4 {
		t.Fatalf("strip printed the commands %q for four marked cases:\n%s", cmds, r.stdout)
	}
	for _, tt := range []struct {
		kase, archive string
		removed       []string
	}{
		{goTest("evaluate"), "testdata/sheet/twice.txtar", []string{"out/evaluate/go/outcome", "out/evaluate/go/values.txt"}},
		{goTest("import"), "testdata/csv/prices.txtar", []string{"via/import/go/sheet/A1", "out/import/go/outcome"}},
		{archive.VariantID("cycle").Prefix() + goTest("resolve"), "testdata/sheet/twice.txtar", []string{"variant/cycle/out/resolve/go/error.txt", "variant/cycle/out/resolve/go/outcome", "perturbation/looped/go/out/resolve/go/error.txt", "perturbation/looped/go/out/resolve/go/outcome"}},
		{archive.PerturbationID("looped", lang.Go).Prefix() + goTest("resolve"), "testdata/sheet/twice.txtar", []string{"perturbation/looped/go/out/resolve/go/error.txt", "perturbation/looped/go/out/resolve/go/outcome"}},
	} {
		t.Run(strings.ReplaceAll(tt.kase, "/", "_"), func(t *testing.T) {
			t.Parallel()
			// The strip removed the registries, and left
			// testdata/hypercase/, which tree reads no file of.
			dir := writeTree(t, stripped)
			if err := os.MkdirAll(filepath.Join(dir, filepath.FromSlash(root.Registries)), 0o755); err != nil {
				t.Fatal(err)
			}
			if r := stripIn(t, dir, "", cmds[tt.kase]...); r.code != 0 || r.stderr != "" {
				t.Fatalf("hypercase strip %s exited %d:\n%s", strings.Join(cmds[tt.kase], " "), r.code, r.stderr)
			}
			var names []string
			for _, n := range tt.removed {
				names = append(names, regexp.QuoteMeta(n))
			}
			sameTree(t, dir, with(stripped, map[string]string{tt.archive: filtered(stripped[tt.archive], "^("+strings.Join(names, "|")+")$")}))
		})
	}
}

// resolveViaTwice is twice with a via/resolve/go/… in a case a gap
// marks, resolve's, where resolve is a converter.
func resolveViaTwice() string {
	return strings.Replace(twiceFull, "-- out/evaluate/go/outcome --", "-- gaps --\nresolve/go Names the cycle's cells. Waits on sheets#5.\n-- via/resolve/go/sheet/A1 --\n6\n-- out/evaluate/go/outcome --", 1)
}

// The types the strip fixture's converters go between: a sheet, which
// resolve resolves to a graph, and a CSV export, which import imports as a
// sheet.
var (
	stripSheet = registry.TypeName{Spelling: "sheets.Sheet", Path: "example.com/sheets.Sheet"}
	stripGraph = registry.TypeName{Spelling: "*sheets.Graph", Path: "*example.com/sheets.Graph"}
	stripCSV   = registry.TypeName{Spelling: "sheets.CSV", Path: "example.com/sheets.CSV"}
)

// convertersRegistry is the registry of the package in pkg over the
// corpus root at the top of the repository, recording the converters over
// the corpora: resolve, which makes no bytes, and import, a file
// converter, and the root-package check where pkg is the corpus root.
func convertersRegistry(pkg string) string {
	return regIn(".", registry.Registry{Update: sheetsUpdate, RootPackage: pkg == ".", Converters: []registry.Converter{
		{Name: "resolve", Input: stripSheet, Product: stripGraph, Corpora: []string{"sheet"}, Paths: []registry.Path{{Corpus: "sheet"}}},
		{Name: "import", Input: stripCSV, Product: stripSheet, File: true, Corpora: []string{"csv"}, Paths: []registry.Path{{Corpus: "csv"}}},
	}})
}

// TestStripGapsVia: a via/<test>/<lang>/… goes with a marked case only for
// a file converter, as the runner reads a case. Where the registries say
// the test is a converter of no bytes, resolve here, a via/resolve/go/… is
// part of no case, and --test resolve/go removes it while it leaves the
// marked case's out/resolve/go/…. Where no registry says, it may be a file
// converter's, and is left with the case. Registries that disagree on
// whether it is a file converter fail strip, as they fail every reader, and
// nothing is written. So does a registry that can't be read: one that isn't
// a registry, one of another format, and one whose paths don't follow its
// corpora.
func TestStripGapsVia(t *testing.T) {
	t.Parallel()
	twice := resolveViaTwice()
	converters := convertersRegistry(".")
	older := strings.Replace(converters, fmt.Sprintf(`"format": %d`, registry.Format), fmt.Sprintf(`"format": %d`, registry.Format-1), 1)
	if older == converters {
		t.Fatalf("the registry holds no format %d", registry.Format)
	}
	bytesResolve := func(pkg string) string {
		return regIn(".", registry.Registry{Update: sheetsUpdate, RootPackage: pkg == ".", Converters: []registry.Converter{{Name: "resolve", Input: stripSheet, Product: stripGraph, File: true, Corpora: []string{"sheet"}, Paths: []registry.Path{{Corpus: "sheet"}}}}})
	}
	const left = "testdata/sheet/twice.txtar: left the case resolve/go, which the gap on line 1 of gaps marks; hypercase strip --test resolve/go --gaps strips it, and resolve/go's other marked cases\n"
	for _, tt := range []struct {
		name, registry, format string
		out                    string
		removed                []string
	}{
		{"known", converters, "", "testdata/sheet/twice.txtar: removed 6 sections\n" + left + nextLine, []string{"via/resolve/go/sheet/A1"}},
		{"unknown", stripRegistry(".", ".", sheetsUpdate), "", "testdata/sheet/twice.txtar: removed 5 sections\n" + left + nextLine, nil},
	} {
		t.Run(tt.name, func(t *testing.T) {
			t.Parallel()
			files := with(stripModule(), map[string]string{regPath("."): tt.registry, "testdata/sheet/twice.txtar": twice})
			if tt.format != "" {
				files[regPath("format")] = tt.format
			}
			top := writeTree(t, files)
			stripOK(t, top, "", tt.out, "--test", goTest("resolve"))
			got := archive.Parse([]byte(tree(t, top)["testdata/sheet/twice.txtar"]))
			var left []string
			for _, s := range got.Sections {
				if !archive.HandWritten(s.Name) {
					left = append(left, s.Name)
				}
			}
			want := []string{"via/resolve/go/sheet/A1", "out/evaluate/go/outcome", "out/evaluate/go/values.txt", "out/resolve/go/outcome", "variant/cycle/out/evaluate/go/outcome", "perturbation/looped/go/in/sheet/A1", "perturbation/looped/go/out/evaluate/go/outcome", "perturbation/renamed/go/in/sheet/A2", "perturbation/renamed/go/in/sheet/B2", "perturbation/renamed/go/delete", "perturbation/renamed/go/out/evaluate/go/outcome", "perturbation/renamed/go/out/evaluate/go/values.txt"}
			want = slices.DeleteFunc(want, func(n string) bool { return slices.Contains(tt.removed, n) })
			if !slices.Equal(left, want) {
				t.Errorf("strip --test resolve/go left the update-written sections %q, not %q", left, want)
			}
		})
	}

	for _, tt := range []struct{ name, registry, format, root, other string }{
		{"disagreeing", converters, bytesResolve("format"), "false", "true"},
		{"disagreeing the other way", bytesResolve("."), convertersRegistry("format"), "true", "false"},
	} {
		files := with(stripModule(), map[string]string{regPath("."): tt.registry, regPath("format"): tt.format, "testdata/sheet/twice.txtar": twice})
		top := writeTree(t, files)
		stripFails(t, top, "", 1, []string{"--test", goTest("resolve")}, "hypercase strip: the registries of the corpus root . disagree: the registries that own or use the converter resolve/go differ in file:\n  file:\n    .: "+tt.root+"\n    ./format: "+tt.other+"\n",
			"Nothing was removed. End each disagreement as it says, then run hypercase strip --test resolve/go again.\n")
		sameTree(t, top, files)
	}

	files := with(stripModule(), map[string]string{regPath("."): strings.Replace(converters, "{\n", "{\n  \"nope\": 1,\n", 1), "testdata/sheet/twice.txtar": twice})
	top := writeTree(t, files)
	stripFails(t, top, "", 1, []string{"--test", goTest("resolve")}, "hypercase strip: testdata/hypercase/go/..json can't be read as a registry: it is not a registry: json: unknown field \"nope\". Nothing was removed.\nFix each registry, by the update that writes it, or delete it, then run hypercase strip --test resolve/go again.\n")
	sameTree(t, top, files)

	files = with(stripModule(), map[string]string{regPath("."): older, "testdata/sheet/twice.txtar": twice})
	top = writeTree(t, files)
	stripFails(t, top, "", 1, []string{"--test", goTest("resolve")}, fmt.Sprintf("hypercase strip: testdata/hypercase/go/..json can't be read as a registry: it holds format %d, and this hypercase reads format %d. Nothing was removed.\nFix each registry, by the update that writes it, or delete it, then run hypercase strip --test resolve/go again.\n", registry.Format-1, registry.Format))
	sameTree(t, top, files)

	noPaths := regIn(".", registry.Registry{Update: sheetsUpdate, Converters: []registry.Converter{{Name: "resolve", Input: stripSheet, Product: stripGraph, Corpora: []string{"sheet"}}}})
	files = with(stripModule(), map[string]string{regPath("."): noPaths, "testdata/sheet/twice.txtar": twice})
	top = writeTree(t, files)
	stripFails(t, top, "", 1, []string{"--test", goTest("resolve")}, "hypercase strip: testdata/hypercase/go/..json can't be read as a registry: the converter resolve runs over testdata/sheet/, and has paths from none, where a registry gives each test one path from each corpus it runs over, in the same order. Nothing was removed.\nFix each registry, by the update that writes it, or delete it, then run hypercase strip --test resolve/go again.\n")
	sameTree(t, top, files)
}

// TestStripProblems: an archive with problems of form, a sheet with a
// section twice or with variant/cycle/notes, is left byte for byte as it
// was and listed with the reason, and so is an archive no corpus holds,
// testdata/x.txtar and testdata/sheet/old/y.txtar, each with an out/
// section. The other archives are stripped, and strip exits 1. The
// registries stay while any of them is left.
func TestStripProblems(t *testing.T) {
	t.Parallel()
	const twin = "A1 is 3.\n-- in/sheet/A1 --\n3\n-- out/evaluate/go/outcome --\npassed\n-- out/evaluate/go/outcome --\npassed\n"
	const notes = "A1 is 3.\n-- in/sheet/A1 --\n3\n-- out/evaluate/go/outcome --\npassed\n-- variant/cycle/about --\nA cycle.\n-- variant/cycle/notes --\nA note.\n"
	const stray = "A1 is 3.\n-- in/sheet/A1 --\n3\n-- out/evaluate/go/outcome --\npassed\n"
	files := with(stripModule(), map[string]string{
		"testdata/sheet/twin.txtar":   twin,
		"testdata/sheet/notes.txtar":  notes,
		"testdata/x.txtar":            stray,
		"testdata/sheet/old/y.txtar":  stray,
		"testdata/sheet/old/y.golden": stray,
	})
	top := writeTree(t, files)
	r := stripIn(t, top, "")
	const kept = ": left in place, since this run left a *.txtar file as it was, so that strip, run again as that file's line says, reads the registry as this run did.\n"
	want := fmt.Sprintf(`testdata/csv/prices.txtar: removed %d sections
`+keptRegs(kept)+`testdata/sheet/notes.txtar: left as it was: the archive has problems of form, so no update writes it: variant/cycle/notes: notes is not one of a hand-written variant's sections: about, in, delete, flaws, properties, gaps, via and out. Fix the archive by hand, then run hypercase strip again.
testdata/sheet/old/y.txtar: left as it was: an archive belongs directly in a corpus's directory, testdata/<corpus>/, and this one is below testdata/sheet/, so it is no input. Move it into a corpus's directory, or delete it, then run hypercase strip again.
testdata/sheet/twice.txtar: removed %d sections
testdata/sheet/twin.txtar: left as it was: the archive has problems of form, so no update writes it: out/evaluate/go/outcome: the section appears twice. Fix the archive by hand, then run hypercase strip again.
testdata/x.txtar: left as it was: an archive belongs in a corpus's directory, testdata/<corpus>/, and this one is directly in testdata/. Move it into one, or delete it, then run hypercase strip again.
`, sectionCount(pricesFull)-sectionCount(pricesHand), sectionCount(twiceFull)-sectionCount(twiceHand)) + nextLine
	if r.code != 1 || r.stderr != "" || r.stdout != want {
		t.Errorf("strip exited %d, with stderr %q, and printed (-want +got):\n%s", r.code, r.stderr, diff.Lines([]byte(want), []byte(r.stdout)))
	}
	// The registries are kept for a strip run again, once the archives
	// are fixed or moved; the findings files go.
	sameTree(t, top, with(files, map[string]string{
		"testdata/sheet/twice.txtar":          twiceHand,
		"testdata/csv/prices.txtar":           pricesHand,
		"testdata/checks/located.txt":         "",
		"format/testdata/checks/formulas.txt": "",
	}))
}

// keptRegs is strip's lines for the fixture's registries of the corpus
// root ., each with kept, the reason strip left it.
func keptRegs(kept string) string {
	return regPath(".") + kept + regPath("a/b/c") + kept + regPath("format") + kept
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
	declares := regIn(".", registry.Registry{Update: sheetsUpdate, RootPackage: true, Types: []registry.Type{
		{Dir: "csv", Description: "A CSV export of a sheet.", Type: registry.TypeName{Spelling: "sheets.CSV", Path: "example.com/sheets.CSV"}, Perturbations: []registry.Perturbation{}},
		{Dir: "sheet", Description: "A sheet.", Type: registry.TypeName{Spelling: "sheets.Sheet", Path: "example.com/sheets.Sheet"}, Perturbations: []registry.Perturbation{}},
	}})
	files := with(stripModule(), map[string]string{
		regPath("."):                      declares,
		"testdata/sheet/.#twice.txtar":    "someone@host.1234:1700000000",
		"testdata/sheet/_old/twice.txtar": twiceFull,
		"testdata/sheet/_old/notes.md":    "Notes.\n",
	})
	top := writeTree(t, files)
	stripOK(t, top, "", fmt.Sprintf("testdata/csv/prices.txtar: removed %d sections\ntestdata/sheet/twice.txtar: removed %d sections\n", sectionCount(pricesFull)-sectionCount(pricesHand), sectionCount(twiceFull)-sectionCount(twiceHand))+nextLine)
	sameTree(t, top, with(files, map[string]string{
		"testdata/sheet/twice.txtar":          twiceHand,
		"testdata/csv/prices.txtar":           pricesHand,
		regPath("."):                          "",
		"testdata/checks/located.txt":         "",
		regPath("format"):                     "",
		"format/testdata/checks/formulas.txt": "",
		regPath("a/b/c"):                      "",
	}))

	for _, tt := range []struct{ entry, data, want string }{
		{"testdata/sheet/notes.md", "Notes.\n", "hypercase strip: testdata/sheet/notes.md is no archive a run reads: an archive's file name ends in .txtar, and notes.md doesn't. Nothing was removed.\nIf it is an archive, give its name the extension .txtar. If not, move it out of the corpus's directory, or delete it, then run hypercase strip again.\n"},
		{"testdata/sheet/old/twice.txtar", twiceFull, "hypercase strip: testdata/sheet/old is no archive a run reads: it is a directory, and an archive is a regular file directly in its corpus's directory. Nothing was removed.\nMove it out of the corpus's directory, or delete it, then run hypercase strip again.\n"},
		{"testdata/csv/Prices.txtar", pricesFull, "hypercase strip: testdata/csv/Prices.txtar is no archive a run reads: the archive's name, \"Prices\", breaks the naming rule: " + archive.NameRule + ", so none of its cases run, and no update writes it. Nothing was removed.\nRename the archive, then run hypercase strip again.\n"},
	} {
		files := with(files, map[string]string{tt.entry: tt.data})
		top := writeTree(t, files)
		stripFails(t, top, "", 1, nil, tt.want)
		sameTree(t, top, files)
	}
}

// TestViaOfUnnamedTest: a via/gone/go/… of a test no registry names over the
// corpus may be a file converter's product, so hypercase strip and the
// view both take it as part of gone's case, as cases.Part has it. The
// view places it in the case, and drops no section, and its problem is
// that no go registry claims a test named gone over it; strip --test
// gone/go removes it with the case's outcome.
func TestViaOfUnnamedTest(t *testing.T) {
	t.Parallel()
	files := module(map[string]string{"x": "An input.\n-- in/sheet/A1 --\n1\n-- out/calc/go/outcome --\npassed\n-- out/gone/go/outcome --\npassed\n-- via/gone/go/sheet/A1 --\n1\n"})
	g := gittest.New(t)
	g.Write(files)
	m := model(t, g, "")
	for _, a := range m.Archives {
		for _, sec := range a.Sections {
			if sec.Dropped {
				t.Errorf("the view drops %s of %s", sec.Name, a.Path)
			}
		}
	}
	claims := view.Problem{Where: "testdata/sheet/", Msg: "the directory holds 1 case of the test gone/go, and no go registry claims a test named gone over it."}
	if !slices.Contains(m.Problems, claims) || len(m.Problems) != 1 {
		t.Errorf("the view's problems are %+v, want %+v alone", m.Problems, claims)
	}

	top := writeTree(t, files)
	if r := stripIn(t, top, "", "--test", goTest("gone")); r.code != 0 || r.stderr != "" {
		t.Fatalf("hypercase strip --test gone/go exited %d, printing:\n%s%s", r.code, r.stdout, r.stderr)
	}
	a := archive.Parse([]byte(tree(t, top)["testdata/sheet/x.txtar"]))
	for _, sec := range a.Sections {
		if strings.HasPrefix(sec.Name, "out/gone/go/") || strings.HasPrefix(sec.Name, "via/gone/go/") {
			t.Errorf("hypercase strip --test gone/go left %s", sec.Name)
		}
	}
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
// nothing is written.
func TestStripRegistries(t *testing.T) {
	t.Parallel()
	calc := registry.Registry{Update: sheetsUpdate,
		Suites: []registry.Suite{{Name: "calc", Description: "Runs calc.", Consumes: rawInput, Corpora: []string{"sheet"}, Paths: []registry.Path{{Corpus: "sheet"}}, Probe: new(true)}}}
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
			"hypercase strip: testdata/hypercase/go/a~b~c.json can't be read as a registry: it is not a registry: unexpected end of JSON input. Nothing was removed.\n" +
				"Fix each registry, by the update that writes it, or delete it, then run hypercase strip again.\n",
		}},
		{"a harness", map[string]string{regPath("a/b/c"): strings.Replace(stripRegistry("a/b/c", ".", sheetsUpdate), "{\n", "{\n  \"harness\": \"a/b/c\",\n", 1)}, []string{
			"hypercase strip: testdata/hypercase/go/a~b~c.json can't be read as a registry: it is not a registry: json: unknown field \"harness\". Nothing was removed.\n",
		}},
		{"several", map[string]string{regPath("a/b/c"): "{\n", "format/x_test.go": "", "step09/x_test.go": ""}, []string{
			"hypercase strip: testdata/hypercase/go/a~b~c.json can't be read as a registry: it is not a registry: unexpected end of JSON input.\n" +
				"testdata/hypercase/go/format.json is a registry, and its test file patterns, [^._]*_test.go, match no regular file, or link to one, in its package's directory, so no test compares it with what the package registers.\n" +
				"testdata/hypercase/go/step09.json is a registry, and its test file patterns, [^._]*_test.go, match no regular file, or link to one, in its package's directory, so no test compares it with what the package registers. Nothing was removed.\n" +
				"Fix each registry, by the update that writes it, or delete it, then run hypercase strip again.\n",
		}},
		{"a language unchecked", map[string]string{"r/tests/corpus.rs": "// A rust harness.\n", rustAt: string(rust.Marshal())}, []string{
			"hypercase strip: " + unchecked("rust") +
				"Nothing was removed. Register each check as it says, then run hypercase strip again.\n",
		}},
		{"each language unchecked", map[string]string{regPath("."): regIn(".", registry.Registry{Update: sheetsUpdate}), "r/tests/corpus.rs": "// A rust harness.\n", rustAt: string(rust.Marshal())}, []string{
			"hypercase strip: " + unchecked("go") + unchecked("rust") +
				"Nothing was removed. Register each check as it says, then run hypercase strip again.\n",
		}},
	} {
		t.Run(tt.name, func(t *testing.T) {
			t.Parallel()
			files := with(stripModule(), tt.changes)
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
// no such directory, it asks for --root.
func TestStripRoot(t *testing.T) {
	t.Parallel()
	files := with(stripModule(), map[string]string{
		".x/x_test.go":         "package x\n",
		"testdata/p/x_test.go": "package p\n",
	})
	module := with(files, map[string]string{
		"testdata/sheet/twice.txtar":          twiceHand,
		"testdata/csv/prices.txtar":           pricesHand,
		regPath("."):                          "",
		"testdata/checks/located.txt":         "",
		regPath("format"):                     "",
		"format/testdata/checks/formulas.txt": "",
		regPath("a/b/c"):                      "",
	})
	step09 := with(files, map[string]string{
		"step09/testdata/sheet/twice.txtar": twiceHand,
		regPath("step09"):                   "",
	})
	moduleOut := fmt.Sprintf("testdata/csv/prices.txtar: removed %d sections\ntestdata/sheet/twice.txtar: removed %d sections\n", sectionCount(pricesFull)-sectionCount(pricesHand), sectionCount(twiceFull)-sectionCount(twiceHand)) + nextLine
	step09Out := fmt.Sprintf("testdata/sheet/twice.txtar: removed %d sections\n", sectionCount(twiceFull)-sectionCount(twiceHand)) + nextLine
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
		{"a/b/c", nil, moduleOut, module},
		{"a/b", nil, moduleOut, module},
		{".x", nil, moduleOut, module},
		{"testdata/p", nil, moduleOut, module},
		{"a/b", []string{"--root", "../.."}, moduleOut, module},
		{"step09", []string{"--root", ".."}, moduleOut, module},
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
	// _test.go file: from step09, with step09's registry gone, strip finds
	// the corpus root . above it.
	no09 := with(files, map[string]string{regPath("step09"): ""})
	top := writeTree(t, no09)
	stripOK(t, top, "step09", moduleOut)
	sameTree(t, top, with(module, map[string]string{regPath("step09"): ""}))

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
	// repository's top, is refused, and nothing is written.
	files = with(stripModule(), map[string]string{regPath("format"): stripRegistry("format", ".", sheetsUpdate)})
	files[regPath("format")] = strings.Replace(files[regPath("format")], `"corpusRoot": "."`, `"corpusRoot": ".."`, 1)
	top = writeTree(t, files)
	stripFails(t, top, "", 1, nil, "hypercase strip: testdata/hypercase/go/format.json can't be read as a registry: it is not a registry: the corpus root \"..\" is no clean slash path from the repository's top, such as walkthrough/sheets or .. Nothing was removed.\nFix each registry, by the update that writes it, or delete it, then run hypercase strip again.\n")
	sameTree(t, top, files)

	// A corpus root inside a nested module is a corpus root like any
	// other: strip run in it strips it.
	files = with(stripModule(), map[string]string{
		"sub/go.mod":                          "module example.com/sub\n\ngo 1.27\n",
		"sub/corp/x_test.go":                  "package corp\n",
		regPath("sub/corp"):                   stripRegistry("sub/corp", "sub/corp", sheetsUpdate),
		"sub/corp/testdata/sheet/twice.txtar": twiceFull,
	})
	top = writeTree(t, files)
	stripOK(t, top, "sub/corp", step09Out)
	sameTree(t, top, with(files, map[string]string{"sub/corp/testdata/sheet/twice.txtar": twiceHand, regPath("sub/corp"): ""}))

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
	noRepo := "no directory, from " + out + " upward, has a .git, so it is in no git repository"
	stripFails(t, out, "", 1, nil, "hypercase strip: finding the corpus root failed: "+noRepo+".\nName the corpus root with --root, relative to the current directory or by an absolute path.\n")
	stripFails(t, out, "", 1, []string{"--root", "."}, "hypercase strip: finding the corpus root "+out+" failed: "+noRepo+". Nothing was removed.\nFix what failed, then run hypercase strip --root . again.\n")
}

// TestStripOtherTop: a directory below the top with a testdata/hypercase/
// of its own is the top of another repository, or of a copy of one, as
// each of hypercase's fixtures is in place. strip run in it, or below it,
// finds no corpus root: it refuses there, though the registry at the
// outer top names the top as a corpus root, and removes nothing, of the
// copy's archives or of the outer corpus root's.
func TestStripOtherTop(t *testing.T) {
	t.Parallel()
	files := with(stripModule(), map[string]string{
		"testdata/fx/go.mod":                     "module example.com/fx\n\ngo 1.27\n",
		"testdata/fx/x_test.go":                  "package fx\n",
		"testdata/fx/" + regPath("."):            stripRegistry(".", ".", sheetsUpdate),
		"testdata/fx/testdata/sheet/twice.txtar": twiceFull,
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

// TestStripRerun: strip's line for a marked case gives the command to
// strip the case, and that command, run from the same directory, strips the
// same corpus root, and no other. It names the root with --root unless
// strip, run there without it, finds the same root after the run. A strip
// of every section removes the registries that name the corpus root, so no
// registry names it after the run, and the command names the root: run
// from step09, from a/b/c below the corpus root ., or at the root, as well
// as from step09 with --root .., which names another root than strip finds
// there.
func TestStripRerun(t *testing.T) {
	t.Parallel()
	const gaps = "-- gaps --\nevaluate/go Evaluates A1 to 6. Waits on sheets#4.\n"
	twice := strings.Replace(twiceFull, "-- out/evaluate/go/outcome --", gaps+"-- out/evaluate/go/outcome --", 1)
	for _, tt := range []struct {
		name    string
		dir     string
		args    []string
		cmd     string // the marked case's command, past hypercase strip
		archive string // the archive whose marked case the command strips
	}{
		{"from step09", "step09", nil, "--root . --test evaluate/go --gaps", "step09/testdata/sheet/twice.txtar"},
		{"from a/b/c", "a/b/c", nil, "--root ../../.. --test evaluate/go --gaps", "testdata/sheet/twice.txtar"},
		{"from step09 with --root ..", "step09", []string{"--root", ".."}, "--root .. --test evaluate/go --gaps", "testdata/sheet/twice.txtar"},
		{"at the corpus root", "", nil, "--root . --test evaluate/go --gaps", "testdata/sheet/twice.txtar"},
	} {
		t.Run(strings.ReplaceAll(tt.name, "/", "_"), func(t *testing.T) {
			t.Parallel()
			files := with(stripModule(), map[string]string{"step09/testdata/sheet/twice.txtar": twice, "testdata/sheet/twice.txtar": twice})
			top := writeTree(t, files)
			r := stripIn(t, top, tt.dir, tt.args...)
			line := "testdata/sheet/twice.txtar: left the case evaluate/go, which the gap on line 1 of gaps marks; hypercase strip " + tt.cmd + " strips it, and evaluate/go's other marked cases\n"
			if r.code != 0 || r.stderr != "" || !strings.Contains(r.stdout, line) {
				t.Fatalf("strip %s from %q exited %d, with stderr %q, and printed no line %q:\n%s", strings.Join(tt.args, " "), tt.dir, r.code, r.stderr, line, r.stdout)
			}
			after := tree(t, top)
			r = stripIn(t, top, tt.dir, strings.Fields(tt.cmd)...)
			if r.code != 0 || r.stderr != "" || !strings.HasPrefix(r.stdout, "testdata/sheet/twice.txtar: removed 2 sections\n") {
				t.Errorf("hypercase strip %s from %q exited %d, printing:\n%s%s", tt.cmd, tt.dir, r.code, r.stdout, r.stderr)
			}
			sameTree(t, top, with(after, map[string]string{tt.archive: filtered(after[tt.archive], "^out/evaluate/")}))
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
	twice := strings.Replace(twiceFull, "-- out/evaluate/go/outcome --", "-- gaps --\nevaluate/go Evaluates A1 to 6. Waits on sheets#4.\n-- out/evaluate/go/outcome --", 1)
	files := with(stripModule(), map[string]string{
		"my corp/x_test.go":                  "package corp\n",
		regPath("my corp"):                   stripRegistry("my corp", "my corp", sheetsUpdate),
		"my corp/testdata/sheet/twice.txtar": twice,
	})
	top := writeTree(t, files)
	r := stripIn(t, top, "", "--root", "my corp")
	m := regexp.MustCompile(`left the case evaluate/go, which the gap on line 1 of gaps marks; hypercase strip (.*) strips it, `).FindStringSubmatch(r.stdout)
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
	stripOK(t, top, "", "testdata/sheet/twice.txtar: removed 2 sections\n"+noRegistryLine("my corp"), args...)
	const p = "my corp/testdata/sheet/twice.txtar"
	sameTree(t, top, with(after, map[string]string{p: filtered(after[p], "^out/evaluate/")}))
}

// TestStripFailedWrite: a write made to fail once its temp file is
// written leaves that archive as it was, with no temp file, and strip goes
// on to strip the next archive, keeps the registries, and exits 1. It sets
// a hook, so it doesn't run in parallel.
func TestStripFailedWrite(t *testing.T) {
	files := stripModule()
	top := writeTree(t, files)
	var temps []string
	hooks.AfterTemp = func(tmp string) error {
		temps = append(temps, filepath.Base(tmp))
		if len(temps) == 1 {
			return errors.New("disk full")
		}
		return nil
	}
	r := stripIn(t, top, "")
	hooks.AfterTemp = nil
	if len(temps) != 2 || !strings.HasPrefix(temps[0], ".hypercase-tmp-prices.txtar-") {
		t.Errorf("the writes' temp files were %q, not prices's and then twice's", temps)
	}
	const kept = ": left in place, since this run left a *.txtar file as it was, so that strip, run again as that file's line says, reads the registry as this run did.\n"
	want := "testdata/csv/prices.txtar: left as it was: stripping it failed, and the archive is as it was: disk full. Fix what failed, then run hypercase strip again.\n" +
		keptRegs(kept) +
		fmt.Sprintf("testdata/sheet/twice.txtar: removed %d sections\n", sectionCount(twiceFull)-sectionCount(twiceHand)) + nextLine
	if r.code != 1 || r.stderr != "" || r.stdout != want {
		t.Errorf("strip exited %d, with stderr %q, and printed (-want +got):\n%s", r.code, r.stderr, diff.Lines([]byte(want), []byte(r.stdout)))
	}
	// tree reads every file, so a temp file left behind is one more.
	sameTree(t, top, with(files, map[string]string{
		"testdata/sheet/twice.txtar":          twiceHand,
		"testdata/checks/located.txt":         "",
		"format/testdata/checks/formulas.txt": "",
	}))
}

// TestStripFailedWriteRerun: after a failed write, strip run again as its
// line says ends where one strip that fails nothing does. The registries
// the first run kept tell the second that resolve makes no bytes, so it
// removes the via/resolve/go/… of resolve's marked case, and it names the
// update by their variable. The test sets a hook, so it doesn't run in
// parallel.
func TestStripFailedWriteRerun(t *testing.T) {
	files := with(stripModule(), map[string]string{regPath("."): convertersRegistry("."), "testdata/sheet/twice.txtar": resolveViaTwice()})
	once := writeTree(t, files)
	want := stripIn(t, once, "")
	if want.code != 0 || want.stderr != "" || !strings.Contains(want.stdout, "testdata/sheet/twice.txtar: left the case resolve") {
		t.Fatalf("strip exited %d, printing:\n%s%s", want.code, want.stdout, want.stderr)
	}
	if _, ok := archive.Parse([]byte(tree(t, once)["testdata/sheet/twice.txtar"])).Section("via/resolve/go/sheet/A1"); ok {
		t.Fatalf("strip left via/resolve/go/sheet/A1, a section of no case")
	}

	top := writeTree(t, files)
	failed := false
	hooks.AfterTemp = func(tmp string) error {
		if !failed && strings.HasPrefix(filepath.Base(tmp), ".hypercase-tmp-twice.txtar-") {
			failed = true
			return errors.New("disk full")
		}
		return nil
	}
	r := stripIn(t, top, "")
	hooks.AfterTemp = nil
	m := regexp.MustCompile(`(?m)^testdata/sheet/twice\.txtar: left as it was: .*disk full\. Fix what failed, then run hypercase strip(.*) again\.$`).FindStringSubmatch(r.stdout)
	if r.code != 1 || m == nil {
		t.Fatalf("strip exited %d, printing no failed write of twice:\n%s%s", r.code, r.stdout, r.stderr)
	}
	again := stripIn(t, top, "", strings.Fields(m[1])...)
	if again.code != 0 || again.stderr != "" || !strings.HasSuffix(again.stdout, nextLine) {
		t.Errorf("hypercase strip%s exited %d, printing:\n%s%s", m[1], again.code, again.stdout, again.stderr)
	}
	sameTree(t, top, tree(t, once))
}

// TestStripMisplacedRerun: an archive strip leaves for its place, below a
// corpus's directory, keeps every registry, as one left for its form or a
// failed write does. Moved into the corpus's directory, and stripped again
// as its line says, it ends where one strip of it in place does: the
// registries the first run kept tell the second that resolve makes no
// bytes, so it removes the via/resolve/go/… of resolve's marked case, and it
// names the update by their variable.
func TestStripMisplacedRerun(t *testing.T) {
	t.Parallel()
	files := with(stripModule(), map[string]string{regPath("."): convertersRegistry("."), "testdata/sheet/twice.txtar": resolveViaTwice()})
	once := writeTree(t, files)
	if r := stripIn(t, once, ""); r.code != 0 || r.stderr != "" {
		t.Fatalf("strip exited %d, printing:\n%s%s", r.code, r.stdout, r.stderr)
	}
	if _, ok := archive.Parse([]byte(tree(t, once)["testdata/sheet/twice.txtar"])).Section("via/resolve/go/sheet/A1"); ok {
		t.Fatalf("strip left via/resolve/go/sheet/A1, a section of no case")
	}

	top := writeTree(t, with(files, map[string]string{"testdata/sheet/twice.txtar": "", "testdata/sheet/old/twice.txtar": resolveViaTwice()}))
	r := stripIn(t, top, "")
	const kept = ": left in place, since this run left a *.txtar file as it was, so that strip, run again as that file's line says, reads the registry as this run did.\n"
	for _, reg := range []string{regPath("."), regPath("format"), regPath("a/b/c")} {
		if !strings.Contains(r.stdout, reg+kept) {
			t.Errorf("strip printed no line keeping %s:\n%s", reg, r.stdout)
		}
	}
	m := regexp.MustCompile(`(?m)^testdata/sheet/old/twice\.txtar: left as it was: .*, so it is no input\. Move it into a corpus's directory, or delete it, then run hypercase strip(.*) again\.$`).FindStringSubmatch(r.stdout)
	var args []string
	if r.code != 1 || m == nil {
		t.Errorf("strip exited %d, printing no line that leaves testdata/sheet/old/twice.txtar and says to run strip again:\n%s%s", r.code, r.stdout, r.stderr)
	} else {
		args = strings.Fields(m[1])
	}
	old, moved := filepath.Join(top, "testdata", "sheet", "old", "twice.txtar"), filepath.Join(top, "testdata", "sheet", "twice.txtar")
	if err := os.Rename(old, moved); err != nil {
		t.Fatal(err)
	}
	if err := os.Remove(filepath.Dir(old)); err != nil {
		t.Fatal(err)
	}
	again := stripIn(t, top, "", args...)
	if again.code != 0 || again.stderr != "" || !strings.HasSuffix(again.stdout, nextLine) {
		t.Errorf("hypercase strip %s exited %d, printing:\n%s%s", strings.Join(args, " "), again.code, again.stdout, again.stderr)
	}
	sameTree(t, top, tree(t, once))
}

// TestStripFailedRemoval: a registry whose removal fails is left in place
// and listed, and so is the registry that records the root-package check
// of its language, so that strip run again finds the check. The others
// are removed, and strip exits 1. The removal is
// made to fail by putting a directory with a file in it where the
// registry was, the first time strip holds the lock, which is for the
// first archive it strips, testdata/csv/prices.txtar, before it removes
// any registry. So the test sets a hook, and doesn't run in parallel.
func TestStripFailedRemoval(t *testing.T) {
	files := stripModule()
	top := writeTree(t, files)
	reg := filepath.Join(top, filepath.FromSlash(regPath("format")))
	hooks.Modify = func(step string) {
		if step != "locked" || !walk.IsFile(reg) {
			return
		}
		if err := os.Remove(reg); err != nil {
			t.Error(err)
		}
		if err := os.MkdirAll(filepath.Join(reg, "x"), 0o755); err != nil {
			t.Error(err)
		}
	}
	r := stripIn(t, top, "")
	hooks.Modify = nil
	if r.code != 1 || r.stderr != "" {
		t.Errorf("strip exited %d, with stderr %q", r.code, r.stderr)
	}
	for _, line := range []string{
		"testdata/hypercase/go/..json: left in place, since this run left another go registry, so that strip run again finds the root-package check this one records.\n",
		"testdata/hypercase/go/format.json: left in place: removing it failed: remove " + reg + ": directory not empty. Fix what failed, then run hypercase strip again.\n",
	} {
		if !strings.Contains(r.stdout, line) || !strings.HasSuffix(r.stdout, nextLine) {
			t.Errorf("strip printed:\n%s\nwhich lacks the line %q, or doesn't end with the next step", r.stdout, line)
		}
	}
	got := tree(t, top)
	if got[regPath(".")] != files[regPath(".")] {
		t.Errorf("%s is removed or changed, and should be left as it was", regPath("."))
	}
	for _, p := range []string{regPath("a/b/c"), "format/testdata/checks/formulas.txt"} {
		if _, ok := got[p]; ok {
			t.Errorf("%s is left, and should be removed", p)
		}
	}
}

// strippedModule is the strip fixture as a strip with no flags leaves it.
func strippedModule() map[string]string {
	return with(stripModule(), map[string]string{
		"testdata/sheet/twice.txtar":          twiceHand,
		"testdata/csv/prices.txtar":           pricesHand,
		regPath("."):                          "",
		"testdata/checks/located.txt":         "",
		regPath("format"):                     "",
		"format/testdata/checks/formulas.txt": "",
		regPath("a/b/c"):                      "",
	})
}

// TestStripFailedFindings: a package's findings file whose removal fails
// keeps the package's registry, and the registry that records the
// root-package check of its language, so that strip run again, as its line
// says, finds the file and removes it, and then the registries. The removal
// is made to fail by putting a directory with a file in it where the
// findings file was, once strip holds the lock to remove it. Strip removes
// the registries' packages' files in the registries' path order, those that
// record the root-package check last, so that is the first time it holds
// the lock once a/b/c's registry is gone. The test sets a hook, so it
// doesn't run in parallel.
func TestStripFailedFindings(t *testing.T) {
	files := stripModule()
	top := writeTree(t, files)
	f := filepath.Join(top, "format", "testdata", "checks", "formulas.txt")
	abc := filepath.Join(top, filepath.FromSlash(regPath("a/b/c")))
	hooks.Modify = func(step string) {
		if step != "locked" || walk.IsFile(abc) || !walk.IsFile(f) {
			return
		}
		if err := os.Remove(f); err != nil {
			t.Error(err)
		}
		if err := os.MkdirAll(filepath.Join(f, "x"), 0o755); err != nil {
			t.Error(err)
		}
	}
	r := stripIn(t, top, "")
	hooks.Modify = nil
	want := "format/testdata/checks/formulas.txt: left in place: removing it failed: remove " + f + ": directory not empty. Fix what failed, then run hypercase strip again.\n" +
		fmt.Sprintf("testdata/csv/prices.txtar: removed %d sections\n", sectionCount(pricesFull)-sectionCount(pricesHand)) +
		"testdata/hypercase/go/..json: left in place, since this run left another go registry, so that strip run again finds the root-package check this one records.\n" +
		"testdata/hypercase/go/format.json: left in place, so that strip run again finds the findings files of its package that this run left.\n" +
		fmt.Sprintf("testdata/sheet/twice.txtar: removed %d sections\n", sectionCount(twiceFull)-sectionCount(twiceHand)) + nextLine
	if r.code != 1 || r.stderr != "" || r.stdout != want {
		t.Fatalf("strip exited %d, with stderr %q, and printed (-want +got):\n%s", r.code, r.stderr, diff.Lines([]byte(want), []byte(r.stdout)))
	}
	// tree reads files alone, so formulas.txt, a directory, is no file.
	sameTree(t, top, with(strippedModule(), map[string]string{
		regPath("."):      files[regPath(".")],
		regPath("format"): files[regPath("format")],
	}))

	// What failed is fixed, and strip run again.
	if err := os.RemoveAll(f); err != nil {
		t.Fatal(err)
	}
	if err := os.WriteFile(f, []byte(files["format/testdata/checks/formulas.txt"]), 0o644); err != nil {
		t.Fatal(err)
	}
	stripOK(t, top, "", nextLine)
	sameTree(t, top, strippedModule())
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
// archive, testdata/checks/, nothing or itself. A link in place of
// testdata/hypercase/, the repository's registries at its top, fails
// strip as a failure to read the registries. TestStripTestdataLink covers
// testdata/ itself.
func TestStripLinks(t *testing.T) {
	t.Parallel()
	const one = ". Nothing was removed.\nRemove it, or replace it with a copy of what it names, if it names anything, then run hypercase strip again.\n"
	type link struct{ rel, target string } // a target of "" names what the link replaces
	for _, tt := range []struct {
		links []link
		want  string
	}{
		{[]link{{"testdata/sheet", ""}}, "hypercase strip: testdata/ holds no symbolic links: testdata/sheet is one" + one},
		{[]link{{"testdata/sheet/twice.txtar", ""}}, "hypercase strip: testdata/ holds no symbolic links: testdata/sheet/twice.txtar is one" + one},
		{[]link{{"testdata/checks", ""}}, "hypercase strip: testdata/ holds no symbolic links: testdata/checks is one" + one},
		{[]link{{"testdata/hypercase", ""}}, "hypercase strip: reading the repository's registries failed: testdata/hypercase is a symbolic link, and a revision's tree has no files under a link, so only a reader of the files on disk would find the repository's registries under it. Nothing was removed.\nFix what failed, then run hypercase strip again.\n"},
		{[]link{{"testdata/sheet", "../shared/missing"}}, "hypercase strip: testdata/ holds no symbolic links: testdata/sheet is one" + one},
		{[]link{{"testdata/sheet", "sheet"}}, "hypercase strip: testdata/ holds no symbolic links: testdata/sheet is one" + one},
		{[]link{{"testdata/csv", ""}, {"testdata/sheet", ""}}, "hypercase strip: testdata/ holds no symbolic links: testdata/csv and testdata/sheet are links. Nothing was removed.\nRemove each, or replace it with a copy of what it names, if it names anything, then run hypercase strip again.\n"},
	} {
		files := stripModule()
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
				files := stripModule()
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
		files := map[string]string{"testdata/sheet/twice.txtar": twiceFull}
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
	stripped := fmt.Sprintf("testdata/sheet/twice.txtar: removed %d sections\n", sectionCount(twiceFull)-sectionCount(twiceHand))
	for _, tt := range []struct{ names, target string }{
		{"a directory", ""},
		{"nothing", "missing"},
		{"itself", "testdata"},
		{"a file", "../../../go.mod"},
	} {
		t.Run(tt.names, func(t *testing.T) {
			files := with(stripModule(), map[string]string{"a/b/c/testdata/notes.txt": "Not under a corpus root's testdata/.\n"})
			top := writeTree(t, files)
			linkIn(t, top, "a/b/c/testdata", tt.target)
			stripOK(t, top, "a/b/c", stripped+nextLine, "--root", "../../../step09")
			switch fi, err := os.Lstat(filepath.Join(top, "a", "b", "c", "testdata")); {
			case err != nil:
				t.Errorf("a/b/c/testdata is gone after strip: %v", err)
			case fi.Mode()&os.ModeSymlink == 0:
				t.Errorf("a/b/c/testdata is no symbolic link after strip")
			}
			unlinkIn(t, top, "a/b/c/testdata")
			sameTree(t, top, with(files, map[string]string{"step09/testdata/sheet/twice.txtar": twiceHand, regPath("step09"): ""}))
		})
	}
}

// TestStripHarnessLink: a symbolic link in place of the testdata/ of a
// harness, format, which is no corpus root's, fails nothing when strip
// runs from the corpus root: strip removes the harness's findings file
// through the link, in its target, and leaves the link (#57).
func TestStripHarnessLink(t *testing.T) {
	t.Parallel()
	files := stripModule()
	top := writeTree(t, files)
	linkIn(t, top, "format/testdata", "")
	stripOK(t, top, "", fmt.Sprintf("testdata/csv/prices.txtar: removed %d sections\ntestdata/sheet/twice.txtar: removed %d sections\n", sectionCount(pricesFull)-sectionCount(pricesHand), sectionCount(twiceFull)-sectionCount(twiceHand))+nextLine)
	if fi, err := os.Lstat(filepath.Join(top, "format", "testdata")); err != nil || fi.Mode()&os.ModeSymlink == 0 {
		t.Errorf("format/testdata is no symbolic link after strip: %v", err)
	}
	unlinkIn(t, top, "format/testdata")
	sameTree(t, top, strippedModule())
}

// TestStripRegistryUnread: a registry's file that can't be read fails
// strip, which names it, and nothing is written: a directory in its
// place, and a file with no permissions.
func TestStripRegistryUnread(t *testing.T) {
	t.Parallel()
	files := with(stripModule(), map[string]string{regPath("."): "", regPath(".") + "/x": "x\n"})
	top := writeTree(t, files)
	stripFails(t, top, "", 1, nil, "hypercase strip: testdata/hypercase/go/..json can't be read as a registry: it is no registry's file: a registry is a regular file, named by its package's path from the repository's top, each / written ~, then .json. Nothing was removed.\nFix each registry, by the update that writes it, or delete it, then run hypercase strip again.\n")
	sameTree(t, top, files)

	files = stripModule()
	top = writeTree(t, files)
	reg := filepath.Join(top, filepath.FromSlash(regPath(".")))
	if err := os.Chmod(reg, 0); err != nil {
		t.Fatal(err)
	}
	t.Cleanup(func() { os.Chmod(reg, 0o644) })
	if _, err := os.ReadFile(reg); err == nil {
		t.Skip("a file with no permissions reads here, as it does for root, so no read fails on it")
	}
	stripFails(t, top, "", 1, nil, "hypercase strip: reading the repository's registries failed: reading testdata/hypercase/go/..json: permission denied. Nothing was removed.\nFix what failed, then run hypercase strip again.\n")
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
	files := with(stripModule(), map[string]string{"testdata/sheet/old/y.txtar": "A1 is 3.\n"})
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

// TestStripUnreadFindings: a package whose testdata/checks/ can't be read,
// a file in its place, keeps its registry, and the registry that records
// the root-package check of its language, so that strip run again, once
// it is a directory, removes the findings files in it, and then the
// registries.
func TestStripUnreadFindings(t *testing.T) {
	t.Parallel()
	files := with(stripModule(), map[string]string{
		"format/testdata/checks/formulas.txt": "",
		"format/testdata/checks/notes.md":     "",
		"format/testdata/checks":              "not a directory\n",
	})
	top := writeTree(t, files)
	r := stripIn(t, top, "")
	const line = "format/testdata/checks: left as it was: reading it failed: "
	const fix = ". Fix what failed, then run hypercase strip again.\n"
	const kept = "testdata/hypercase/go/format.json: left in place, so that strip run again finds the findings files of its package that this run left.\n"
	const checked = "testdata/hypercase/go/..json: left in place, since this run left another go registry, so that strip run again finds the root-package check this one records.\n"
	if r.code != 1 || r.stderr != "" || !strings.Contains(r.stdout, line) || !strings.Contains(r.stdout, fix) || !strings.Contains(r.stdout, kept) || !strings.Contains(r.stdout, checked) || !strings.HasSuffix(r.stdout, nextLine) {
		t.Fatalf("strip exited %d, with stderr %q, and printed:\n%s", r.code, r.stderr, r.stdout)
	}
	sameTree(t, top, with(strippedModule(), map[string]string{
		regPath("."):                      files[regPath(".")],
		regPath("format"):                 files[regPath("format")],
		"format/testdata/checks":          files["format/testdata/checks"],
		"format/testdata/checks/notes.md": "",
	}))

	checks := filepath.Join(top, "format", "testdata", "checks")
	if err := os.Remove(checks); err != nil {
		t.Fatal(err)
	}
	if err := os.MkdirAll(checks, 0o755); err != nil {
		t.Fatal(err)
	}
	if err := os.WriteFile(filepath.Join(checks, "formulas.txt"), []byte("sheet/twice A1 =B1*2\n"), 0o644); err != nil {
		t.Fatal(err)
	}
	stripOK(t, top, "", nextLine)
	sameTree(t, top, with(strippedModule(), map[string]string{"format/testdata/checks/notes.md": ""}))
}

// TestStripToys: on a copy of the walkthrough's toy module, stripping each
// of its corpus roots, then running the update over the whole module until
// it changes nothing, gives back every file as it was. Stale files a person
// left are gone: a removed suite's sections, in an archive of each root,
// and a findings file no check writes. The toy's known gaps keep their
// committed files.
func TestStripToys(t *testing.T) {
	t.Parallel()
	top, dir, goCmd := toyCopy(t)
	regs := filepath.Join(top, filepath.FromSlash(root.Registries))
	want, wantRegs := tree(t, dir), tree(t, regs)
	roots := corpusRoots(t, top)

	stale := map[string]string{"step06/testdata/checks/gone.txt": "sheet/twice gone\n"}
	for _, r := range roots {
		p := r + "/testdata/sheet/twice.txtar"
		stale[p] = want[p] + "-- out/gone/go/outcome --\npassed\n"
	}
	for p, data := range stale {
		full := filepath.Join(dir, filepath.FromSlash(p))
		if err := os.MkdirAll(filepath.Dir(full), 0o755); err != nil {
			t.Fatal(err)
		}
		if err := os.WriteFile(full, []byte(data), 0o644); err != nil {
			t.Fatal(err)
		}
	}
	stripToy(t, dir, roots)
	stripped := tree(t, dir)
	if left := tree(t, regs); len(left) > 0 {
		t.Errorf("strip left the registries %q", slices.Sorted(maps.Keys(left)))
	}
	if got, w := stripped["step04/testdata/sheet/negative.txtar"], want["step04/testdata/sheet/negative.txtar"]; got != w {
		t.Errorf("strip changed step04's negative.txtar, whose only update-written case is a known gap (-want +got):\n%s", diff.Lines([]byte(w), []byte(got)))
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
// alone, as go test ./... can order them, where prices.txtar holds its own
// package's sections and none of calc's, which each root's cli package
// writes.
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
	files := tree(t, dir)
	for _, pkg := range pkgs {
		p := path.Join(pkg, "testdata", "sheet", "prices.txtar")
		a := archive.Parse([]byte(files[p]))
		_, own := a.Section("out/evaluate/go/outcome")
		_, calc := a.Section("out/calc/go/outcome")
		if !own || calc {
			t.Fatalf("after the update of %s alone, %s holds out/evaluate/go/outcome: %t, and out/calc/go/outcome: %t, where the report tests are to find the first and not the second", strings.Join(pkgs, " "), p, own, calc)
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
