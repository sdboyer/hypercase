package snapshot

import (
	"bytes"
	"io/fs"
	"os"
	"path/filepath"
	"strings"
	"testing"
	"unicode"

	"github.com/sdboyer/hypercase/archive"
	"github.com/sdboyer/hypercase/decl"
	"github.com/sdboyer/hypercase/internal/lang"
	"github.com/sdboyer/hypercase/internal/registry"
	introot "github.com/sdboyer/hypercase/internal/root"
	"github.com/sdboyer/hypercase/root"
)

// The tests' update variable, which none of them sets but
// TestCreateDuringUpdate and TestRewriteDuringUpdate.
const updateVar = "SNAPSHOT_TEST_UPDATE_GOLDEN"

// project is the tests' project, whose update variable is updateVar.
var project = decl.Project{UpdateVar: updateVar}

// Sheet is the walkthrough's corpus type: a spreadsheet, one file per cell
// under in/sheet/.
type Sheet struct{ fs.FS }

var sheetType = decl.Type[Sheet]{
	Dir:         "sheet",
	Description: "A spreadsheet: one file per cell under in/sheet/, holding a number or a formula.",
}

// sheetTypeName is Sheet as a Go registry records it.
var sheetTypeName = registry.TypeName{Spelling: "snapshot.Sheet", Path: "github.com/sdboyer/hypercase/snapshot.Sheet"}

// twice is the archive the tests work on, testdata/sheet/twice.txtar: a
// base with its comment, flaws, gaps and outputs; the hand-written
// variants cycle, which replaces B1, adds C1 and deletes D1, and missing;
// and the perturbation looped's variant.
func twice(t *testing.T) []byte {
	t.Helper()
	data, err := os.ReadFile(filepath.Join("testdata", "sheet", "twice.txtar"))
	if err != nil {
		t.Fatal(err)
	}
	return data
}

// newModule makes a module whose root package's registry, over the corpus
// root corp, declares the corpus type sheet, and returns the module root.
func newModule(t *testing.T) string {
	t.Helper()
	mod := newBareModule(t)
	writeRegistry(t, mod, "corp")
	return mod
}

// newBareModule makes a module with no registry, the top of a git
// repository, as its .git directory makes it, and returns its root.
func newBareModule(t *testing.T) string {
	t.Helper()
	mod := t.TempDir()
	writeFile(t, filepath.Join(mod, "go.mod"), []byte("module example.com/m\n"))
	if err := os.Mkdir(filepath.Join(mod, ".git"), 0o755); err != nil {
		t.Fatal(err)
	}
	return mod
}

// testFile is the _test.go file a fixture's package holds beside its
// registry, so that what the registry records is tested.
const testFile = "corpus_test.go"

// writeRegistry writes the registry of the package directory pkg over
// the corpus root rel, a slash path from the package's module root, which
// declares the corpus type sheet and records the root-package check, and
// the package's _test.go file.
func writeRegistry(t *testing.T, pkg, rel string) {
	t.Helper()
	writeRegistryOf(t, pkg, rel, registry.Registry{RootPackage: true, Types: []registry.Type{{Dir: sheetType.Dir, Type: sheetTypeName}}}, true)
}

// writeRegistryOf writes g as the Go registry of the package directory
// pkg over the corpus root rel, a slash path from the package's module
// root, which it makes, where the package's run writes it, at the top of
// the module's repository, recording the corpus root's path from there,
// Go's test file pattern and the update of the package's module, with the
// package's _test.go file when tested is set. It returns the registry's
// path.
func writeRegistryOf(t *testing.T, pkg, rel string, g registry.Registry, tested bool) string {
	t.Helper()
	mod, err := introot.Module(pkg)
	if err != nil {
		t.Fatal(err)
	}
	top, _, err := introot.RepoOnDisk(mod)
	if err != nil {
		t.Fatal(err)
	}
	corpusRoot := filepath.Join(mod, filepath.FromSlash(rel))
	if err := os.MkdirAll(corpusRoot, 0o755); err != nil {
		t.Fatal(err)
	}
	if g.CorpusRoot, err = introot.ParseRepoDir(introot.Rel(top, corpusRoot)); err != nil {
		t.Fatal(err)
	}
	at, err := introot.ParsePackage(introot.Rel(top, pkg))
	if err != nil {
		t.Fatal(err)
	}
	g.TestFiles = []string{introot.TestFiles}
	if g.Update.Dir, err = introot.ParseRepoDir(introot.Rel(top, mod)); err != nil {
		t.Fatal(err)
	}
	g.Update.Command = updateVar + "=1 go test ./..."
	p := filepath.Join(top, filepath.FromSlash(registry.PathOf(lang.Go, at)))
	writeFile(t, p, g.Marshal())
	if tested {
		writeFile(t, filepath.Join(pkg, testFile), []byte("package corpus\n"))
	}
	return p
}

// corpusIn returns the corpus root rel of the module mod.
func corpusIn(t *testing.T, mod, rel string) root.Corpus {
	t.Helper()
	c, err := root.Find(mod, rel)
	if err != nil {
		t.Fatal(err)
	}
	return c
}

// newCorpus makes a module with the corpus root corp, and no input in it,
// and returns that root.
func newCorpus(t *testing.T) root.Corpus {
	t.Helper()
	return corpusIn(t, newModule(t), "corp")
}

// corpus makes a corpus root holding twice, and returns the root and the
// archive's path.
func corpus(t *testing.T) (root.Corpus, string) {
	t.Helper()
	c := newCorpus(t)
	path := filepath.Join(c.Dir(), "testdata", "sheet", "twice.txtar")
	writeFile(t, path, twice(t))
	return c, path
}

func writeFile(t *testing.T, path string, data []byte) {
	t.Helper()
	if err := os.MkdirAll(filepath.Dir(path), 0o755); err != nil {
		t.Fatal(err)
	}
	if err := os.WriteFile(path, data, 0o644); err != nil {
		t.Fatal(err)
	}
}

func readFile(t *testing.T, path string) []byte {
	t.Helper()
	data, err := os.ReadFile(path)
	if err != nil {
		t.Fatal(err)
	}
	return data
}

// same checks a file holds what it held.
func same(t *testing.T, path string, before []byte) {
	t.Helper()
	if got := readFile(t, path); !bytes.Equal(got, before) {
		t.Errorf("%s changed:\n%s", path, got)
	}
}

// absent checks nothing is at a path.
func absent(t *testing.T, path string) {
	t.Helper()
	if _, err := os.Lstat(path); err == nil {
		t.Errorf("%s exists, and nothing should", path)
	}
}

// fails checks err is a failure whose message holds each of want, and
// whose last line says what to do: a sentence of its own.
func fails(t *testing.T, err error, want ...string) {
	t.Helper()
	if err == nil {
		t.Fatalf("no error, and want one holding %q", want)
	}
	msg := err.Error()
	for _, w := range want {
		if !strings.Contains(msg, w) {
			t.Errorf("the error doesn't hold %q:\n%s", w, msg)
		}
	}
	lines := strings.Split(msg, "\n")
	last := lines[len(lines)-1]
	if len(lines) < 2 || last == "" || !unicode.IsUpper([]rune(last)[0]) || !strings.HasSuffix(last, ".") {
		t.Errorf("the error doesn't end with what to do, a sentence on a line of its own:\n%s", msg)
	}
}

// begins checks err's message starts with prefix, which fails can't: a
// message naming a path from the module root holds that text too when it
// names the path absolutely.
func begins(t *testing.T, err error, prefix string) {
	t.Helper()
	if err == nil || !strings.HasPrefix(err.Error(), prefix) {
		t.Errorf("the error doesn't start with %q:\n%v", prefix, err)
	}
}

// is fails the test unless err's message is want.
func is(t *testing.T, err error, want string) {
	t.Helper()
	if err == nil || err.Error() != want {
		t.Errorf("the error is:\n%v\nwant:\n%s", err, want)
	}
}

func format(ss []archive.Section) []byte { return (&archive.Archive{Sections: ss}).Format() }

func serialize(t *testing.T, trees map[string]fs.FS) []archive.Section {
	t.Helper()
	ss, err := Serialize(trees)
	if err != nil {
		t.Fatal(err)
	}
	return ss
}

func names(ss []archive.Section) []string {
	var ns []string
	for _, s := range ss {
		ns = append(ns, s.Name)
	}
	return ns
}
