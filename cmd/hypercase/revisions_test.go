package main

import (
	"fmt"
	"io/fs"
	"maps"
	"os"
	"path/filepath"
	"slices"
	"strings"
	"testing"

	"github.com/sdboyer/hypercase/archive"
	"github.com/sdboyer/hypercase/internal/gittest"
	"github.com/sdboyer/hypercase/internal/registry"
)

// TestObjectStore: the report reads both revisions from the repository's
// object store, never the working tree. A working tree that holds other
// archives and registries, or none, changes nothing.
func TestObjectStore(t *testing.T) {
	t.Parallel()
	g, a, b := sheets(t)
	want := ok(t, g, "step09", "report", "-text", a, b)
	g.Write(map[string]string{
		sheetDir + "loop.txtar":              "Rewritten.\n-- out/calc/outcome --\npanicked\n",
		sheetDir + "new.txtar":               "Uncommitted.\n-- out/calc/outcome --\naccepted\n",
		"step09/testdata/hypercase.json":     `{"format": 99}`,
		"step09/cli/testdata/hypercase.json": "not json",
	})
	g.Remove(sheetDir+"div.txtar", "step09/format")
	if got := ok(t, g, "step09", "report", "-text", a, b); got != want {
		t.Errorf("with the working tree changed, the report is:\n%s\nwant:\n%s", got, want)
	}
	// HEAD is b, whatever the working tree holds.
	if got := ok(t, g, "step09", "report", "-text", a, "HEAD"); got != want {
		t.Errorf("to HEAD, the report is:\n%s\nwant:\n%s", got, want)
	}
}

// TestRoot: -root names the corpus root relative to the current directory.
// Without it, the corpus root is found as a test finds it: the one that
// the registry of the package in the current directory records, or else
// the module root.
func TestRoot(t *testing.T) {
	t.Parallel()
	g, a, b := sheets(t)
	want := ok(t, g, "step09", "report", "-text", a, b)
	for _, tt := range []struct{ dir, root string }{
		{"", "step09"},
		{"step09", ""},
		{"step09", "."},
		{"step09/cli", ""},
		{"step09/format", ".."},
	} {
		args := []string{"report", "-text"}
		if tt.root != "" {
			args = append(args, "-root", tt.root)
		}
		if got := ok(t, g, tt.dir, append(args, a, b)...); got != want {
			t.Errorf("in %q with -root %q, the report is:\n%s\nwant:\n%s", tt.dir, tt.root, got, want)
		}
	}
	// The module root holds no registry over itself.
	if err := os.MkdirAll(filepath.Join(g.Dir, "docs"), 0o755); err != nil {
		t.Fatal(err)
	}
	for _, dir := range []string{"", "docs"} {
		fails(t, g, dir, 1, []string{"report", a, b}, "no registry records the corpus root ., at "+a+" or at "+b+".")
	}
	fails(t, g, "step09", 1, []string{"report", "-root", "cli", a, b}, "no registry records the corpus root step09/cli,")
	fails(t, g, "step09", 1, []string{"report", "-root", g.Dir, a, b}, "is an absolute path. Name the corpus root relative to the current directory")
	fails(t, g, "step09", 1, []string{"report", "-root", "../..", a, b}, "-root ../.. is outside the repository")
}

// TestNestedModule: a module below the top of the repository has its own
// module root, which its registries' corpus roots are relative to.
func TestNestedModule(t *testing.T) {
	t.Parallel()
	g := gittest.New(t)
	arch := map[string]string{"x": "A case.\n-- out/calc/outcome --\naccepted\n"}
	nest := func(files map[string]string) map[string]string {
		out := map[string]string{"go.mod": "module example.com/top\n\ngo 1.27\n"}
		for p, data := range files {
			out["tools/"+p] = data
		}
		return out
	}
	c := revisions(t, g, nest(module(nil)), nest(module(arch)))
	want := "appeared\n  sheet/x calc: accepted\n"
	for _, tt := range []struct{ dir, root string }{{"tools", ""}, {"", "tools"}, {"tools/testdata", ".."}} {
		args := []string{"report", "-text"}
		if tt.root != "" {
			args = append(args, "-root", tt.root)
		}
		if got := ok(t, g, tt.dir, append(args, c[0], c[1])...); got != want {
			t.Errorf("in %q with -root %q, the report is:\n%s\nwant:\n%s", tt.dir, tt.root, got, want)
		}
	}
	// From the top, the module root is the top's, and its corpus has no
	// registry.
	fails(t, g, "", 1, []string{"report", c[0], c[1]}, "no registry records the corpus root .,")
}

// TestFormats: the report reads every registry format from the oldest that
// hypercase's main branch wrote to its own, and refuses another: a newer
// one saying to run the report from that revision's hypercase, and an
// older one saying no hypercase's report reads it. It reads both
// revisions' registries before anything else, so an archive it can't read
// never hides the refusal. A registry of another corpus root is left
// unread, whatever its format, but one of an older format with twin keys,
// which is refused whichever root it names, as is one the report finds the
// corpus root by. A registry that is none, that names no corpus root, or
// that its format's update couldn't have written, is refused by name.
func TestFormats(t *testing.T) {
	t.Parallel()
	arch := map[string]string{"x": "A case about sheets#4.\n-- out/calc/outcome --\naccepted\n"}
	v1 := `{"format": 1, "updateVar": "M_UPDATE_GOLDEN", "corpusRoot": ".", "rootPackage": true, "properties": [],` +
		` "suites": [{"name": "calc", "description": "Runs calc.", "corpus": "sheet", "outputs": [], "rejects": []}]}` + "\n"
	withRegistry := func(files map[string]string, data string) map[string]string {
		files["testdata/hypercase.json"] = data
		return files
	}
	later := registry.Format + 1

	sibling := func(files map[string]string, data string) map[string]string {
		files["sib/testdata/hypercase.json"] = data
		return files
	}
	g := gittest.New(t)
	c := revisions(t, g,
		sibling(module(nil), strings.Replace(v1, `"corpusRoot": "."`, `"corpusRoot": "sib"`, 1)),
		sibling(module(arch), fmt.Sprintf(`{"format": %d, "corpusRoot": "sib", "a field of a later hypercase": {}}`+"\n", later)))
	if got, want := ok(t, g, "", "report", "-text", c[0], c[1]), "appeared\n  sheet/x calc: accepted\n"; got != want {
		t.Errorf("beside another corpus root's registries, the report is:\n%s\nwant:\n%s", got, want)
	}

	// An archive the report can't read, which it never reaches.
	broken := map[string]string{"x": "A case.\n-- out/calc/outcome --\nfine\n"}
	for _, other := range []struct {
		format int
		data   string
	}{
		{1, v1},
		{2, strings.Replace(v1, `"format": 1`, `"format": 2`, 1)},
		{later, fmt.Sprintf(`{"format": %d, "issueLinks": "a field this hypercase doesn't know"}`+"\n", later)},
		{later, fmt.Sprintf(`{"format": %d, "corpusRoot": ".", "issueLinks": "a field this hypercase doesn't know"}`+"\n", later)},
	} {
		g = gittest.New(t)
		c = revisions(t, g, module(broken), withRegistry(module(arch), other.data))
		// A newer format is read by the revision's own hypercase; an older
		// one than any report reads, by none.
		want := fmt.Sprintf("hypercase report: testdata/hypercase.json at %s holds registry format %d, and this hypercase reads formats %d to %d.\n", c[1], other.format, registry.Oldest, registry.Format) +
			"Run the report from " + c[1] + "'s hypercase, which reads it: in a checkout of " + c[1] + ", run the same command as go run github.com/sdboyer/hypercase/cmd/hypercase.\n"
		if other.format < registry.Oldest {
			want = fmt.Sprintf("hypercase report: testdata/hypercase.json at %s holds registry format %d, which no hypercase's report reads: the oldest format a report reads is %d.\n", c[1], other.format, registry.Oldest)
		}
		for _, args := range [][]string{{"report", c[0], c[1]}, {"report", "-text", c[1], c[0]}} {
			if r := hypercase(t, g, "", args...); r.code != 1 || r.stdout != "" || r.stderr != want {
				t.Errorf("hypercase %s: exit %d, stdout %q, stderr:\n%s\nwant exit 1, no stdout, and:\n%s", strings.Join(args, " "), r.code, r.stdout, r.stderr, want)
			}
		}
	}
	// A registry that is no registry fails by name, and so does one its
	// format's update couldn't have written.
	g = gittest.New(t)
	c = revisions(t, g, module(nil), withRegistry(module(arch), "not json\n"))
	fails(t, g, "", 1, []string{"report", c[0], c[1]}, "testdata/hypercase.json at "+c[1]+" can't be read: it is not a registry")
	stale := moduleRegistry()
	stale.Suites[0].Paths = nil
	g = gittest.New(t)
	c = revisions(t, g, module(nil), withRegistry(module(arch), string(stale.Marshal())))
	fails(t, g, "", 1, []string{"report", c[0], c[1]}, "testdata/hypercase.json at "+c[1]+" can't be read: the suite calc runs over testdata/sheet/, and has paths from none,")

	// A registry of an older format with twin keys is refused whichever
	// corpus root it names, since which root that is turns on their order:
	// the last of these names another root, and the first the report's.
	twin := func(first, last string) string {
		return fmt.Sprintf(`{"format": %d, "corpusRoot": %q, "CorpusRoot": %q}`+"\n", registry.Format-1, first, last)
	}
	g = gittest.New(t)
	c = revisions(t, g, module(arch), sibling(module(arch), twin(".", "sib")))
	fails(t, g, "", 1, []string{"report", c[0], c[1]},
		"hypercase report: sib/testdata/hypercase.json at "+c[1]+` can't be read: it is not a registry: it has the keys "corpusRoot" and "CorpusRoot" in one object, which decoding doesn't tell apart`)
	// So is the registry the report finds the corpus root by, in a
	// directory it finds no other registry in.
	g = gittest.New(t)
	b := module(arch)
	b["_sib/testdata/hypercase.json"] = twin("_sib", ".")
	c = revisions(t, g, module(arch), b)
	fails(t, g, "_sib", 1, []string{"report", c[0], c[1]},
		"hypercase report: _sib/testdata/hypercase.json at "+c[1]+` can't be read: it is not a registry: it has the keys "corpusRoot" and "CorpusRoot" in one object, which decoding doesn't tell apart`)

	// A registry that names no corpus root is refused, not read as the
	// report's corpus root's, wherever it is.
	rootless := strings.Replace(string(registry.Registry{UpdateVar: "S_UPDATE_GOLDEN"}.Marshal()), `"corpusRoot": "",`, "", 1)
	if strings.Contains(rootless, "corpusRoot") {
		t.Fatalf("the registry still names a corpus root:\n%s", rootless)
	}
	g = gittest.New(t)
	c = revisions(t, g, module(arch), sibling(module(arch), rootless))
	fails(t, g, "", 1, []string{"report", c[0], c[1]},
		"hypercase report: sib/testdata/hypercase.json at "+c[1]+" can't be read: it is not a registry: it names no corpus root")
}

// TestMixedFormatsKnownGap records today's behavior at a revision whose
// registries for one corpus root are of formats 10 and 11: the report
// reads every archive at the newest, so the format 10 registry's archive,
// whose perturbation's variant is under transform/, has sections the
// report can't place, and the variant's cells disappear. Waits on
// sdboyer/hypercase#107.
func TestMixedFormatsKnownGap(t *testing.T) {
	t.Parallel()
	reg := moduleRegistry()
	reg.Types = []registry.Type{{Dir: "sheet", Description: "A sheet.", GoType: "example.com/m.Sheet", Perturbations: []registry.Perturbation{
		{Name: "looped", Description: "Makes the first cell refer to itself.", Gives: []string{"circular"}, Keeps: []string{}, Probe: true, Owned: true},
	}}}
	arch := mapped("A sheet of one number.\n-- in/sheet/A1 --\n1\n" +
		"-- out/calc/outcome --\naccepted\n-- out/evaluate/outcome --\naccepted\n" +
		"-- perturbation/looped/in/sheet/A1 --\n=A1\n" +
		"-- perturbation/looped/out/calc/error.txt --\nA1 -> A1: cycle\n" +
		"-- perturbation/looped/out/calc/inputs --\nerror.txt\n  perturbation/looped/in/sheet/A1:1-1\n" +
		"-- perturbation/looped/out/calc/outcome --\nrejected\n" +
		"-- perturbation/looped/out/evaluate/outcome --\naccepted\n")
	a := module(map[string]string{"x": strings.ReplaceAll(arch, "perturbation/", archive.OldPerturbation+"/")})
	a["testdata/hypercase.json"] = registryAt(reg, registry.PerturbationFormat-1)
	b := maps.Clone(a)
	b["pkg/testdata/hypercase.json"] = string(registry.Registry{UpdateVar: "P_UPDATE_GOLDEN", CorpusRoot: "."}.Marshal())
	g := gittest.New(t)
	c := revisions(t, g, a, b)
	cant := func(section string) string {
		return "    testdata/sheet/x.txtar, transform/looped/" + section + ": the report can't place the section in a case or a cell, and leaves it out.\n"
	}
	want := "problems\n  at " + c[1] + "\n" +
		cant("in/sheet/A1") + cant("out/calc/error.txt") + cant("out/calc/inputs") + cant("out/calc/outcome") +
		cant("out/evaluate/outcome") + cant("out/evaluate/inputs") +
		"disappeared\n" +
		"  sheet/x/perturbation/looped calc: rejected\n    error.txt removed\n" +
		"  sheet/x/perturbation/looped evaluate: accepted\n"
	if got := ok(t, g, "", "report", "-text", c[0], c[1]); got != want {
		t.Errorf("with registries of formats %d and %d for the corpus root, the report is:\n%s\nwant, as today (sdboyer/hypercase#107):\n%s", registry.PerturbationFormat-1, registry.Format, got, want)
	}
}

// history reads the files of one of hypercase's own commits that
// testdata/history holds: the sheets toy's registries and archives, and
// its go.mod, as the commit has them, but that each outcome of a cell
// before which lifting stopped says stopped, the state's word now.
// 20e9646 is main before the format that added outcome files, at format
// 4, and b7e82fe the merge that added them, at format 5.
func history(t *testing.T, commit string) map[string]string {
	t.Helper()
	fsys := os.DirFS(filepath.Join("testdata", "history", commit))
	files := map[string]string{}
	err := fs.WalkDir(fsys, ".", func(p string, d fs.DirEntry, err error) error {
		if err != nil || d.IsDir() {
			return err
		}
		data, err := fs.ReadFile(fsys, p)
		files[p] = string(data)
		return err
	})
	if err != nil {
		t.Fatal(err)
	}
	return files
}

// toyRoots are the corpus roots of the sheets toy at both commits.
var toyRoots = []string{"walkthrough/sheets/step03", "walkthrough/sheets/step04", "walkthrough/sheets/step05", "walkthrough/sheets/step06"}

// TestPreviousFormat: the sheets toy across the format that added outcome
// files, as hypercase's own history holds it: format 4 at 20e9646, and 5
// at b7e82fe, whose archives differ only by an outcome file in every
// cell. Before outcome files, every cell of a case under each column the
// registries claim exists, its state unknown, so the report finds both
// revisions' cells, ranks none, since none has another file that
// changed, and finds no problem, in either direction. The matrix at
// format 4 shows each cell, its state unknown.
func TestPreviousFormat(t *testing.T) {
	t.Parallel()
	g := gittest.New(t)
	c := revisions(t, g, history(t, "20e9646"), history(t, "b7e82fe"))
	for _, root := range toyRoots {
		for _, revs := range [][2]string{{c[0], c[1]}, {c[1], c[0]}} {
			if got := ok(t, g, root, "report", "-text", revs[0], revs[1]); got != "" {
				t.Errorf("%s, from %s to %s: the report is:\n%s\nwant no change", root, revs[0], revs[1], got)
			}
			page := ok(t, g, root, "report", revs[0], revs[1])
			holds(t, root+"'s page", page, `<p class="none">No cell changed.</p>`)
			lacks(t, root+"'s page", page, `<section id="problems">`)
		}
	}
	page := ok(t, g, "walkthrough/sheets/step06", "report", c[1], c[0])
	_, cells := matrixRow(t, page, "sheet", "sheet/blank")
	if len(cells) != 5 {
		t.Fatalf("blank's row has %d cells, want 5", len(cells))
	}
	for i, cell := range cells {
		holds(t, fmt.Sprintf("blank's cell %d at format 4", i), cell, `class="cell s-unknown"><span class="outcome">unknown</span>`)
	}
	m := section(t, page, `<section class="matrix" id="corpus-sheet">`, "</section>")
	if n, rows := strings.Count(m, `<td class="cell s-unknown`), strings.Count(m, `<th scope="row">`); n != 5*rows || rows != 9 {
		t.Errorf("the matrix at format 4 has %d rows and %d cells of unknown state, want 9 and 45", rows, n)
	}
	holds(t, "blank's row at format 4", page, `<span class="case">sheet/blank</span> <span class="props"><span class="prop" title=`)
}

// TestOutcomeBoundary: across the format that added outcome files, a cell
// at both revisions ranks on its other files alone, showing the state it
// has at one revision as unknown at the other, and a cell only at one
// revision appears or disappears with its state, unknown before outcome
// files. An outcome file at a revision before them is a problem, and left
// out, even one that would fail the report at a later format, since the
// report doesn't parse it.
func TestOutcomeBoundary(t *testing.T) {
	t.Parallel()
	const blank = "walkthrough/sheets/step06/testdata/sheet/blank.txtar"
	const divide = "walkthrough/sheets/step06/testdata/sheet/divide.txtar"
	a, b := history(t, "20e9646"), history(t, "b7e82fe")
	a[blank] = strings.Replace(a[blank], "-- out/calc/error.txt --\nA1: not a number", "-- out/calc/error.txt --\nA1 is not a number", 1)
	a[blank] = strings.Replace(a[blank], "-- out/parse/error.txt --", "-- out/format/outcome --\nstopped parse\n-- out/parse/error.txt --", 1)
	a[divide] += "-- out/format/outcome --\nfine\n"
	delete(a, "walkthrough/sheets/step06/testdata/sheet/notes.txtar")
	delete(b, "walkthrough/sheets/step06/testdata/sheet/stray.txtar")
	g := gittest.New(t)
	c := revisions(t, g, a, b)
	const root = "walkthrough/sheets/step06"
	forward := ok(t, g, root, "report", "-text", c[0], c[1])
	problems := "problems\n  at " + c[0] + "\n" +
		"    " + blank + ", out/format/outcome: the section is an outcome file, and registry format 4 predates outcome files, so the report leaves it out.\n" +
		"    " + divide + ", out/format/outcome: the section is an outcome file, and registry format 4 predates outcome files, so the report leaves it out.\n"
	want := problems + "appeared\n" +
		"  sheet/notes calc: rejected\n    error.txt added\n" +
		"  sheet/notes evaluate: stopped parse\n" +
		"  sheet/notes format: stopped parse\n" +
		"  sheet/notes parse: rejected\n    error.txt added\n" +
		"  sheet/notes resolve: stopped parse\n" +
		"disappeared\n" +
		"  sheet/stray calc: unknown\n    error.txt removed\n" +
		"  sheet/stray evaluate: unknown\n" +
		"  sheet/stray format: unknown\n" +
		"  sheet/stray parse: unknown\n    error.txt removed\n" +
		"  sheet/stray resolve: unknown\n" +
		"bytes changed\n  sheet/blank calc: unknown -> rejected\n    error.txt changed\n"
	if forward != want {
		t.Errorf("from format 4 to 5, the report is:\n%s\nwant:\n%s", forward, want)
	}
	backward := ok(t, g, root, "report", "-text", c[1], c[0])
	want = problems + "appeared\n" +
		"  sheet/stray calc: unknown\n    error.txt added\n" +
		"  sheet/stray evaluate: unknown\n" +
		"  sheet/stray format: unknown\n" +
		"  sheet/stray parse: unknown\n    error.txt added\n" +
		"  sheet/stray resolve: unknown\n" +
		"disappeared\n" +
		"  sheet/notes calc: rejected\n    error.txt removed\n" +
		"  sheet/notes evaluate: stopped parse\n" +
		"  sheet/notes format: stopped parse\n" +
		"  sheet/notes parse: rejected\n    error.txt removed\n" +
		"  sheet/notes resolve: stopped parse\n" +
		"bytes changed\n  sheet/blank calc: rejected -> unknown\n    error.txt changed\n"
	if backward != want {
		t.Errorf("from format 5 to 4, the report is:\n%s\nwant:\n%s", backward, want)
	}
	page := ok(t, g, root, "report", c[1], c[0])
	holds(t, "the problems at format 4", section(t, page, `<section id="problems">`, "</section>"),
		`<h3>At <span class="rev">`+c[0]+`</span></h3>`,
		"<li><code>"+blank+", out/format/outcome</code>: the section is an outcome file, and registry format 4 predates outcome files, so the report leaves it out.</li>",
		"<li><code>"+divide+", out/format/outcome</code>: the section is an outcome file, and registry format 4 predates outcome files, so the report leaves it out.</li>")
	holds(t, "blank's calc change", change(t, page, "sheet/blank", "calc"),
		`<span class="outcome s-rejected">rejected</span> <span class="arrow">to</span> <span class="outcome s-unknown">unknown</span>`)
	_, cells := matrixRow(t, page, "sheet", "sheet/blank")
	holds(t, "blank's format at format 4", cells[2], `class="cell s-unknown"><span class="outcome">unknown</span>`)
}

// TestPreOutcomePerturbations: before outcome files, a perturbation's variant
// runs where the archive holds a section of it and a corpus type lists its
// perturbation, and so has a cell under every column, its state unknown. A
// variant its perturbation declined holds no section, and has no cells. One
// whose perturbation no corpus type lists doesn't run, and has a cell only
// under each column it has files of.
func TestPreOutcomePerturbations(t *testing.T) {
	t.Parallel()
	const root = "walkthrough/sheets/step06"
	a := history(t, "20e9646")
	// Format 4 names perturbations transforms, as each format before 11
	// does.
	a[root+"/testdata/hypercase.json"] = strings.Replace(a[root+"/testdata/hypercase.json"], `"transforms": []`,
		`"transforms": [{"name": "doubled", "description": "Doubles each number.", "gives": [], "keeps": [], "probe": false, "owned": true}]`, 1)
	a[root+"/testdata/sheet/blank.txtar"] += "-- transform/doubled/in/sheet/A1 --\n2\n-- transform/gone/in/sheet/A1 --\n2\n-- transform/gone/out/calc/error.txt --\nA1 is gone\n"
	g := gittest.New(t)
	c := revisions(t, g, history(t, "b7e82fe"), a)
	want := "problems\n  at " + c[1] + "\n    " + root + "/testdata/sheet/blank.txtar, perturbation/gone/: no corpus type of testdata/sheet/ lists the perturbation gone, so the report can't say what its variant states.\n" +
		"appeared\n"
	for _, col := range []string{"calc", "evaluate", "format", "parse", "resolve"} {
		want += "  sheet/blank/perturbation/doubled " + col + ": unknown\n"
	}
	want += "  sheet/blank/perturbation/gone calc: unknown\n    error.txt added\n"
	if got := ok(t, g, root, "report", "-text", c[0], c[1]); got != want {
		t.Errorf("to format 4, the report is:\n%s\nwant:\n%s", got, want)
	}
	page := ok(t, g, root, "report", c[0], c[1])
	rows := rowNames(t, page, "sheet")
	if !slices.Contains(rows, "sheet/blank/perturbation/doubled") || !slices.Contains(rows, "sheet/blank/perturbation/gone") || slices.Contains(rows, "sheet/divide/perturbation/doubled") {
		t.Errorf("the matrix at format 4 has the rows %q, want blank's doubled and gone variants and not divide's", rows)
	}
	_, cells := matrixRow(t, page, "sheet", "sheet/blank/perturbation/doubled")
	for i, cell := range cells {
		holds(t, fmt.Sprintf("blank's doubled variant's cell %d", i), cell, `class="cell s-unknown appeared"><span class="outcome">unknown</span>`)
	}
	if len(cells) != 5 {
		t.Errorf("blank's doubled variant has %d cells, want 5", len(cells))
	}
	_, cells = matrixRow(t, page, "sheet", "sheet/blank/perturbation/gone")
	for i, cell := range cells {
		if i == 0 {
			holds(t, "blank's gone variant's calc", cell, `class="cell s-unknown appeared"><span class="outcome">unknown</span>`)
			continue
		}
		lacks(t, fmt.Sprintf("blank's gone variant's cell %d", i), cell, "s-unknown")
	}
	holds(t, "the problems at format 4", section(t, page, `<section id="problems">`, "</section>"),
		"<li><code>"+root+"/testdata/sheet/blank.txtar, perturbation/gone/</code>: no corpus type of testdata/sheet/ lists the perturbation gone, so the report can&#39;t say what its variant states.</li>")
}

// TestDeclinedSection: from registry.DeclinedFormat on, a perturbation's
// declined section says the perturbation makes no variant of the base, so
// the report places it in no case, shows no row for the variant, and
// finds no problem, unless no corpus type lists the perturbation. At a
// revision whose registries predate it, the section is a problem, and
// left out.
func TestDeclinedSection(t *testing.T) {
	t.Parallel()
	reg := moduleRegistry()
	reg.Types = []registry.Type{{Dir: "sheet", Description: "A sheet.", GoType: "example.com/m.Sheet", Perturbations: []registry.Perturbation{
		{Name: "looped", Description: "Makes the first cell refer to itself.", Gives: []string{"circular"}, Probe: true, Owned: true},
	}}}
	at := func(archives map[string]string) map[string]string {
		files := module(archives)
		files["testdata/hypercase.json"] = string(reg.Marshal())
		return files
	}
	arch := map[string]string{"x": "A case.\n-- out/calc/outcome --\naccepted\n-- perturbation/looped/declined --\nthe base's first cell already refers to itself\n"}
	// Format 8 names a perturbation's variant transform/<name>.
	older := at(map[string]string{"x": strings.Replace(arch["x"], "-- perturbation/", "-- transform/", 1)})
	older["testdata/hypercase.json"] = registryAt(reg, registry.InputsFormat)
	gone := map[string]string{"x": "A case.\n-- out/calc/outcome --\naccepted\n-- perturbation/gone/declined --\nthe base is too small\n"}
	g := gittest.New(t)
	c := revisions(t, g, older, at(arch), at(gone))
	want := "problems\n  at " + c[0] + "\n" +
		"    testdata/sheet/x.txtar, perturbation/looped/declined: the section says why a perturbation declines the base, and registry format 8 predates declined sections, so the report leaves it out.\n"
	if got := ok(t, g, "", "report", "-text", c[0], c[1]); got != want {
		t.Errorf("from format %d to %d, the report is:\n%s\nwant:\n%s", registry.InputsFormat, registry.Format, got, want)
	}
	page := ok(t, g, "", "report", c[0], c[1])
	lacks(t, "the matrix", section(t, page, `<section class="matrix" id="corpus-sheet">`, "</section>"), "perturbation/looped")
	if got := ok(t, g, "", "report", "-text", c[1], c[1]); got != "" {
		t.Errorf("at format %d alone, the report is:\n%s\nwant nothing", registry.Format, got)
	}
	want = "problems\n  at " + c[2] + "\n" +
		"    testdata/sheet/x.txtar, perturbation/gone/: no corpus type of testdata/sheet/ lists the perturbation gone, and the archive records that it declines the base.\n"
	if got := ok(t, g, "", "report", "-text", c[1], c[2]); got != want {
		t.Errorf("with a declined section of a perturbation no corpus type lists, the report is:\n%s\nwant:\n%s", got, want)
	}
}

// TestPerturbationFormat: registry.PerturbationFormat renamed a
// perturbation's variant, transform/<name> in the archives before it,
// perturbation/<name>, and each corpus type's transforms perturbations.
// Across it, a revision that changes nothing else shows nothing changed,
// either way round, as does the older revision against itself: the report
// reads its sections, its gaps lines and its inputs files' ranges,
// and its registry's key, by the new names, and its page shows none of
// the old. A revision of format 11 whose base's gaps still name a
// perturbation's variant by the old name fails the report, as any gaps
// section it can't parse does. What a revision before the format already
// names perturbation/ is no perturbation's, as at that revision: a
// section is one the report can't place, in its place among the archive's
// problems, and two of one name fail the report, as does a line of a gaps
// section, each where it sits; a bare transform section is named
// perturbation, as today's archives name it; an inputs file with a range
// of such a section can't be read, since the range would take the name of
// a renamed one, and it is never the same as one the report can read, so
// its cell's ranges change across the rename. A corpus check's
// findings are its own text, and the report shows them as committed, so a
// finding that names a perturbation's variant shows as changed across the
// rename.
func TestPerturbationFormat(t *testing.T) {
	t.Parallel()
	reg := moduleRegistry()
	reg.Types = []registry.Type{{Dir: "sheet", Description: "A sheet.", GoType: "example.com/m.Sheet", Perturbations: []registry.Perturbation{
		{Name: "looped", Description: "Makes the first cell refer to itself.", Gives: []string{"circular"}, Keeps: []string{}, Probe: true, Owned: true},
		{Name: "renamed", Description: "Moves every cell one row down.", Gives: []string{}, Keeps: []string{"circular"}, Probe: true, Owned: true},
	}}}
	arch := mapped("A sheet of one number.\n-- in/sheet/A1 --\n1\n" +
		"-- gaps --\nperturbation/looped evaluate A cell that refers to itself errs. Waits on sheets#1.\n" +
		"-- out/calc/outcome --\naccepted\n-- out/evaluate/outcome --\naccepted\n" +
		"-- perturbation/looped/in/sheet/A1 --\n=A1\n" +
		"-- perturbation/looped/out/calc/error.txt --\nA1 -> A1: cycle\n" +
		"-- perturbation/looped/out/calc/inputs --\nerror.txt\n  perturbation/looped/in/sheet/A1:1-1\n" +
		"-- perturbation/looped/out/calc/outcome --\nrejected\n" +
		"-- perturbation/looped/out/evaluate/outcome --\naccepted\n" +
		"-- perturbation/renamed/declined --\nA1 is on the last row, so it can't move down\n")
	// at gives the module at the format, with the archive x, and with the
	// findings, where given, of a check its registry lists.
	at := func(format int, data string, findings ...string) map[string]string {
		reg := reg
		files := module(map[string]string{"x": data})
		if len(findings) > 0 {
			reg.Checks = []registry.Check{{Name: "rejected", Description: "Lists the rejected cells."}}
			files["testdata/checks/rejected.txt"] = strings.Join(findings, "")
		}
		files["testdata/hypercase.json"] = string(reg.Marshal())
		if format < registry.Format {
			files["testdata/hypercase.json"] = registryAt(reg, format)
		}
		return files
	}
	older := strings.ReplaceAll(arch, "perturbation/", archive.OldPerturbation+"/")
	g := gittest.New(t)
	stale := strings.Replace(arch, "\nperturbation/looped evaluate", "\n"+archive.OldPerturbation+"/looped evaluate", 1)
	stray := older + "-- notes --\nx\n-- transform --\nx\n-- perturbation/looped/in/sheet/A1 --\n=A1\n"
	strayRange := strings.Replace(older, "  transform/looped/in/sheet/A1:1-1", "  perturbation/looped/in/sheet/A1:1-1", 1)
	strayLine := strings.Replace(older, "Waits on sheets#1.\n", "Waits on sheets#1.\nperturbation/looped calc A cell that refers to itself errs. Waits on sheets#1.\n", 1)
	c := revisions(t, g, at(registry.PerturbationFormat-1, older), at(registry.Format, arch), at(registry.Format, stale),
		at(registry.PerturbationFormat-1, older, "x/transform/looped calc\n"), at(registry.Format, arch, "x/perturbation/looped calc\n"),
		at(registry.PerturbationFormat-1, stray), at(registry.PerturbationFormat-1, strayLine),
		at(registry.PerturbationFormat-1, stray+"-- perturbation/looped/in/sheet/A1 --\n=A1\n"), at(registry.PerturbationFormat-1, strayRange),
		at(registry.PerturbationFormat-1, strings.Replace(strayLine, "-- gaps --", strings.Repeat("-- perturbation/looped/in/sheet/A1 --\n=A1\n", 2)+"-- gaps --", 1)),
		at(registry.PerturbationFormat-1, strings.Replace(strayLine, "-- gaps --\n", "-- gaps --\ncalc\n", 1)),
		at(registry.PerturbationFormat-1, older+"-- gaps --\nperturbation/looped calc x. Waits on sheets#1.\n"),
		at(registry.PerturbationFormat-1, older+"-- variant/cycle/in/sheet/A1 --\n=A1\n-- variant/cycle/gaps --\nperturbation/looped calc x. Waits on sheets#1.\n"),
		at(registry.PerturbationFormat-1, older+"-- variant/cycle/in/sheet/A1 --\n=A1\n-- variant/cycle/gaps --\ntransform/looped calc x. Waits on sheets#1.\n"),
		at(registry.PerturbationFormat-1, strings.Replace(older, "  transform/looped/in/sheet/A1:1-1", "  perturbation/looped/in/sheet/Z9:1-1\n  transform/looped/in/sheet/A1:1-1", 1)),
		at(registry.Format, strings.Replace(arch, "  perturbation/looped/in/sheet/A1:1-1", "  perturbation/looped/in/sheet/A1:1-1\n  perturbation/looped/in/sheet/Z9:1-1", 1)),
		at(registry.PerturbationFormat-1, strings.Replace(strings.Replace(older, "  transform/looped/in/sheet/A1:1-1", "  properties\n  transform/looped/in/sheet/A1:1-1", 1), "-- gaps --", "-- properties --\ncircular\n-- gaps --", 1)),
		at(registry.Format, strings.Replace(strings.Replace(arch, "  perturbation/looped/in/sheet/A1:1-1", "  in/sheet/A1:1-1", 1), "-- gaps --", "-- properties --\ncircular\n-- gaps --", 1)))
	for _, revs := range [][2]string{{c[0], c[1]}, {c[1], c[0]}, {c[0], c[0]}} {
		if got := ok(t, g, "", "report", "-text", revs[0], revs[1]); got != "" {
			t.Errorf("from %s to %s, the report is:\n%s\nwant nothing", revs[0], revs[1], got)
		}
	}
	r := hypercase(t, g, "", "report", "-text", c[1], c[2])
	if want := "testdata/sheet/x.txtar at " + c[2] + ": gaps, line 1: the line starts with transform/looped: before registry format 11"; r.code == 0 || !strings.Contains(r.stderr, want) {
		t.Errorf("with an old gaps line at format %d, the report exited %d:\n%s%s\nwant it to fail with %q", registry.Format, r.code, r.stdout, r.stderr, want)
	}
	if got, want := ok(t, g, "", "report", "-text", c[3], c[4]), "findings changed\n  . rejected\n    - x/transform/looped calc\n    + x/perturbation/looped calc\n"; got != want {
		t.Errorf("with findings that name a perturbation's variant, the report is:\n%s\nwant:\n%s", got, want)
	}
	if got, want := ok(t, g, "", "report", "-text", c[0], c[5]), "problems\n  at "+c[5]+"\n"+
		"    testdata/sheet/x.txtar, notes: the report can't place the section in a case or a cell, and leaves it out.\n"+
		"    testdata/sheet/x.txtar, perturbation: the report can't place the section in a case or a cell, and leaves it out.\n"+
		"    testdata/sheet/x.txtar, perturbation/looped/in/sheet/A1: the report can't place the section in a case or a cell, and leaves it out: perturbation/ names a perturbation's variant only from registry format 11, and the revision's is 10.\n"; got != want {
		t.Errorf("with a section under perturbation/ at format %d, the report is:\n%s\nwant:\n%s", registry.PerturbationFormat-1, got, want)
	}
	// The revisions before the format that the report fails on, each with
	// the first problem in the archive, in section and line order.
	for _, tt := range []struct {
		c          int
		what, want string
	}{
		{6, "a gaps line that starts with perturbation/", "gaps, line 2: the line starts with perturbation/looped, but perturbation/ names a perturbation's variant only from registry format 11, and the revision's is 10"},
		{7, "a section under perturbation/ twice", "perturbation/looped/in/sheet/A1: the section appears twice"},
		{9, "a section under perturbation/ twice before a gaps line that starts with perturbation/", "perturbation/looped/in/sheet/A1: the section appears twice"},
		{10, "a gaps line with a problem before one that starts with perturbation/", "gaps, line 1: the line names calc and has no text"},
		{11, "a second gaps section, with a line that starts with perturbation/", "gaps: the section appears twice"},
		{12, "a hand-written variant's gaps line that starts with perturbation/", "variant/cycle/gaps, line 1: the line starts with perturbation/looped, but perturbation/ names a perturbation's variant only from registry format 11, and the revision's is 10"},
		{13, "a hand-written variant's gaps line that starts with transform/", "variant/cycle/gaps, line 1: the line starts with perturbation/looped, and a hand-written variant's gaps mark its own cells"},
	} {
		r := hypercase(t, g, "", "report", "-text", c[0], c[tt.c])
		if want := "testdata/sheet/x.txtar at " + c[tt.c] + ": " + tt.want; r.code == 0 || !strings.Contains(r.stderr, want) {
			t.Errorf("with %s at format %d, the report exited %d:\n%s%s\nwant it to fail with %q", tt.what, registry.PerturbationFormat-1, r.code, r.stdout, r.stderr, want)
		}
	}
	for _, from := range []int{0, 1} {
		got := ok(t, g, "", "report", "-text", c[from], c[8])
		for _, want := range []string{
			"testdata/sheet/x.txtar, perturbation/looped/out/calc/inputs: the inputs file can't be read: it maps error.txt to perturbation/looped/in/sheet/A1:1-1, but perturbation/ names a perturbation's variant only from registry format 11, and the revision's is 10. So the report shows no ranges for the cell's files.\n",
			"ranges changed\n  sheet/x/perturbation/looped calc: rejected\n",
		} {
			if !strings.Contains(got, want) {
				t.Errorf("from %s to a range of a section under perturbation/ at format %d, the report is:\n%s\nwant it to contain:\n%s", c[from], registry.PerturbationFormat-1, got, want)
			}
		}
	}
	// Such an inputs file is never the same as one the report can read,
	// so its cell's ranges change across the rename, whether or not its
	// committed bytes are those of the other file, renamed.
	if got, want := ok(t, g, "", "report", "-text", c[14], c[15]), "problems\n"+
		"  at "+c[15]+"\n"+
		"    testdata/sheet/x.txtar, perturbation/looped/out/calc/inputs: the inputs file maps error.txt to perturbation/looped/in/sheet/Z9:1-1, and the archive holds no section perturbation/looped/in/sheet/Z9, so the report shows no lines of the range.\n"+
		"  at "+c[14]+"\n"+
		"    testdata/sheet/x.txtar, perturbation/looped/out/calc/inputs: the inputs file can't be read: it maps error.txt to perturbation/looped/in/sheet/Z9:1-1, but perturbation/ names a perturbation's variant only from registry format 11, and the revision's is 10. So the report shows no ranges for the cell's files.\n"+
		"ranges changed\n"+
		"  sheet/x/perturbation/looped calc: rejected\n"; got != want {
		t.Errorf("with a range of a section under perturbation/ at format %d beside one under transform/, the report is:\n%s\nwant:\n%s", registry.PerturbationFormat-1, got, want)
	}
	// An old inputs file's ranges, renamed, are in today's order, as a
	// change to its map shows them.
	if got, want := ok(t, g, "", "report", "-text", c[16], c[17]), "ranges changed\n"+
		"  sheet/x/perturbation/looped calc: rejected\n"+
		"    error.txt ranges changed\n"+
		"      - perturbation/looped/in/sheet/A1:1-1\n"+
		"      - properties\n"+
		"      + in/sheet/A1:1-1\n"; got != want {
		t.Errorf("with a range of properties before one under transform/ at format %d, the report is:\n%s\nwant:\n%s", registry.PerturbationFormat-1, got, want)
	}
	page := ok(t, g, "", "report", c[0], c[1])
	lacks(t, "the page", page, archive.OldPerturbation)
	if rows := rowNames(t, page, "sheet"); !slices.Contains(rows, "sheet/x/perturbation/looped") {
		t.Errorf("the matrix has the rows %q, want x's looped variant", rows)
	}
}
