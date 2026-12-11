package main

import (
	"fmt"
	"os"
	"path/filepath"
	"strings"
	"testing"

	"github.com/sdboyer/hypercase/internal/gittest"
	"github.com/sdboyer/hypercase/internal/registry"
)

// TestObjectStore: the report reads both revisions from the repository's
// object store, never the working tree. A working tree that holds other
// archives and registries, or none, changes nothing.
func TestObjectStore(t *testing.T) {
	t.Parallel()
	g, a, b := sheets(t)
	want := ok(t, g, "step09", "report", "--format", "text", a, b)
	g.Write(map[string]string{
		sheetDir + "loop.txtar":              "Rewritten.\n-- out/calc/outcome --\npanicked\n",
		sheetDir + "new.txtar":               "Uncommitted.\n-- out/calc/outcome --\npassed\n",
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
	arch := map[string]string{"x": "An input.\n-- out/calc/outcome --\npassed\n"}
	nest := func(files map[string]string) map[string]string {
		out := map[string]string{"go.mod": "module example.com/top\n\ngo 1.27\n"}
		for p, data := range files {
			out["tools/"+p] = data
		}
		return out
	}
	c := revisions(t, g, nest(module(nil)), nest(module(arch)))
	want := "appeared\n  sheet/x calc: passed\n"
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

// TestFormats: the report reads each registry format from registry.Oldest
// to its own, and refuses another: an older one giving the revision's
// format and the oldest this hypercase reads, and a newer one saying to
// run the report from that revision's hypercase. It reads both revisions'
// registries before anything else, so an archive it can't read never
// hides the refusal. A registry of another corpus root is left unread,
// whatever its format. A registry that is none, that names no corpus
// root, or that the update couldn't have written, is refused by name.
func TestFormats(t *testing.T) {
	t.Parallel()
	arch := map[string]string{"x": "An input about sheets#4.\n-- out/calc/outcome --\npassed\n"}
	v1 := `{"format": 1, "updateVar": "M_UPDATE_GOLDEN", "corpusRoot": ".", "rootPackage": true,` +
		` "suites": [{"name": "calc", "description": "Runs calc.", "corpus": "sheet", "outputs": [], "rejects": []}]}` + "\n"
	withRegistry := func(files map[string]string, data string) map[string]string {
		files["testdata/hypercase.json"] = data
		return files
	}
	later := registry.Format + 1
	// A registry as today's update writes it, at the format before the
	// oldest the report reads.
	today := string(moduleRegistry().Marshal())
	before := strings.Replace(today, fmt.Sprintf(`"format": %d`, registry.Format), fmt.Sprintf(`"format": %d`, registry.Oldest-1), 1)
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
	if got, want := ok(t, g, "", "report", "--format", "text", c[0], c[1]), "appeared\n  sheet/x calc: passed\n"; got != want {
		t.Errorf("beside another corpus root's registries, the report is:\n%s\nwant:\n%s", got, want)
	}

	// An archive the report can't read, which it never reaches.
	broken := map[string]string{"x": "An input.\n-- out/calc/outcome --\nfine\n"}
	for _, other := range []struct {
		format int
		data   string
	}{
		{1, v1},
		{registry.Oldest - 1, before},
		{later, fmt.Sprintf(`{"format": %d, "issueLinks": "a field this hypercase doesn't know"}`+"\n", later)},
		{later, fmt.Sprintf(`{"format": %d, "corpusRoot": ".", "issueLinks": "a field this hypercase doesn't know"}`+"\n", later)},
	} {
		g = gittest.New(t)
		c = revisions(t, g, module(broken), withRegistry(module(arch), other.data))
		// A newer format is read by the revision's own hypercase. An older
		// one than the report reads is given with the oldest it reads.
		want := fmt.Sprintf("hypercase report: testdata/hypercase.json at %s has registry format %d, and the newest format this hypercase reads is %d.\n", c[1], other.format, registry.Format) +
			"Run the report from " + c[1] + "'s hypercase, which reads it: in a checkout of " + c[1] + ", run the same command as go run github.com/sdboyer/hypercase/cmd/hypercase, with GOWORK=off.\n"
		if other.format < registry.Oldest {
			want = fmt.Sprintf("hypercase report: testdata/hypercase.json at %s has registry format %d, and the oldest format this hypercase reads is %d.\n", c[1], other.format, registry.Oldest)
		}
		for _, args := range [][]string{{"report", c[0], c[1]}, {"report", "--format", "text", c[1], c[0]}} {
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
	c = revisions(t, g, module(nil), withRegistry(module(arch), string(stale.Marshal())))
	fails(t, g, "", 1, []string{"report", c[0], c[1]}, "testdata/hypercase.json at "+c[1]+" can't be read: the suite calc runs over testdata/sheet/, and has paths from none,")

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

// TestDeclinedSection: a perturbation's declined section says the
// perturbation makes no variant of the base, so the report places it in no
// input, shows no row for the variant, and finds no problem, unless no
// corpus type lists the perturbation.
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
	arch := map[string]string{"x": "An input.\n-- out/calc/outcome --\npassed\n-- perturbation/looped/declined --\nthe base's first cell already refers to itself\n"}
	gone := map[string]string{"x": "An input.\n-- out/calc/outcome --\npassed\n-- perturbation/gone/declined --\nthe base is too small\n"}
	g := gittest.New(t)
	c := revisions(t, g, at(arch), at(gone))
	if got := ok(t, g, "", "report", "--format", "text", c[0], c[0]); got != "" {
		t.Errorf("with a declined section, the report is:\n%s\nwant nothing", got)
	}
	page := ok(t, g, "", "report", c[0], c[0])
	lacks(t, "the matrix", section(t, page, `<section class="matrix" id="corpus-sheet">`, "</section>"), "perturbation/looped")
	want := "problems\n  at " + c[1] + "\n" +
		"    testdata/sheet/x.txtar, perturbation/gone/: no corpus type of testdata/sheet/ lists the perturbation gone, and the archive records that it declines the base.\n"
	if got := ok(t, g, "", "report", "--format", "text", c[0], c[1]); got != want {
		t.Errorf("with a declined section of a perturbation no corpus type lists, the report is:\n%s\nwant:\n%s", got, want)
	}
}
