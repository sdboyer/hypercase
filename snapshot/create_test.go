package snapshot

import (
	"bytes"
	"errors"
	"fmt"
	"io/fs"
	"os"
	"path/filepath"
	"slices"
	"strings"
	"sync"
	"sync/atomic"
	"testing"
	"testing/fstest"
	"time"

	"github.com/sdboyer/hypercase/archive"
	"github.com/sdboyer/hypercase/decl"
	"github.com/sdboyer/hypercase/internal/hooks"
	"github.com/sdboyer/hypercase/internal/registry"
	introot "github.com/sdboyer/hypercase/internal/root"
	"github.com/sdboyer/hypercase/root"
)

var inputTrees = map[string]fs.FS{"sheet": fstest.MapFS{"A1": {Data: []byte("=B1*2\n")}, "B1": {Data: []byte("3\n")}}}

// dirs returns the paths under dir, with slashes, in the walk's order.
func dirs(t *testing.T, dir string) []string {
	t.Helper()
	var got []string
	err := filepath.WalkDir(dir, func(p string, d fs.DirEntry, err error) error {
		if err != nil {
			return err
		}
		if p != dir {
			rel, _ := filepath.Rel(dir, p)
			got = append(got, filepath.ToSlash(rel))
		}
		return nil
	})
	if err != nil {
		t.Fatal(err)
	}
	return got
}

// noTemps fails the test if dir holds a temp file.
func noTemps(t *testing.T, dir string) {
	t.Helper()
	entries, err := os.ReadDir(dir)
	if err != nil {
		t.Fatal(err)
	}
	for _, e := range entries {
		if archive.IsTemp(e.Name()) {
			t.Errorf("%s holds the temp file %s", dir, e.Name())
		}
	}
}

// TestCreate: Create writes the sections, under an empty comment, as
// testdata/<dir>/<name>.txtar, making the missing testdata/sheet/, and
// returns the path.
func TestCreate(t *testing.T) {
	corp := newCorpus(t)
	path, err := Create(corp, project, sheetFormat, "twice", serialize(t, inputTrees))
	if err != nil {
		t.Fatal(err)
	}
	if want := filepath.Join(corp.Dir(), "testdata", "sheet", "twice.txtar"); path != want {
		t.Errorf("Create returned %s, not %s", path, want)
	}
	if got, want := string(readFile(t, path)), "-- in/sheet/A1 --\n=B1*2\n-- in/sheet/B1 --\n3\n"; got != want {
		t.Errorf("Create wrote:\n%s\nnot:\n%s", got, want)
	}
}

// TestCreateExisting: Create refuses an existing input, naming it, leaves
// it byte-identical, and leaves no temp file beside it.
func TestCreateExisting(t *testing.T) {
	corp, path := corpus(t)
	before := readFile(t, path)
	_, err := Create(corp, project, sheetFormat, "twice", serialize(t, inputTrees))
	fails(t, err, path+" exists, and Create never replaces an input.")
	same(t, path, before)
	noTemps(t, filepath.Dir(path))
}

// TestCreateConcurrent: of eight Creates of one name at once, exactly one
// succeeds, the others say the input exists, and no temp file is left.
func TestCreateConcurrent(t *testing.T) {
	corp := newCorpus(t)
	ss := serialize(t, inputTrees)
	errs := make([]error, 8)
	var wg sync.WaitGroup
	for i := range errs {
		wg.Go(func() { _, errs[i] = Create(corp, project, sheetFormat, "twice", ss) })
	}
	wg.Wait()
	won := 0
	for _, err := range errs {
		switch {
		case err == nil:
			won++
		case !strings.Contains(err.Error(), "exists, and Create never replaces an input"):
			t.Errorf("a Create that lost failed otherwise: %v", err)
		}
	}
	if won != 1 {
		t.Errorf("%d Creates succeeded, not 1", won)
	}
	path := filepath.Join(corp.Dir(), "testdata", "sheet", "twice.txtar")
	if got := readFile(t, path); !bytes.Equal(got, format(ss)) {
		t.Errorf("the input holds:\n%s", got)
	}
	noTemps(t, filepath.Dir(path))
}

// TestCreateRefuses: a name that is a path, or that the naming rule
// rejects; a section outside in/; no sections, or sections with a problem
// of form; a corpus root that isn't a directory, one that isn't there,
// one whose parent is a file, and no corpus root; and a format's directory no type can declare:
// each fails, naming it, and nothing is written.
func TestCreateRefuses(t *testing.T) {
	ss := serialize(t, inputTrees)
	for _, c := range []struct {
		name     string
		typ      decl.Format[Sheet]
		sections []archive.Section
		want     string
	}{
		{"a/b", sheetFormat, ss, `the input's name, "a/b", breaks the naming rule`},
		{"..", sheetFormat, ss, `the input's name, "..", breaks the naming rule`},
		{"Open_Quote", sheetFormat, ss, `the input's name, "Open_Quote", breaks the naming rule`},
		{"twice", sheetFormat, append(ss[:1:1], archive.Section{Name: "out/evaluate/go/values.txt", Data: []byte("A1 6\n")}), "the section out/evaluate/go/values.txt isn't under in/"},
		{"twice", sheetFormat, append(ss[:1:1], archive.Section{Name: "flaws", Data: []byte("circular\n")}), "the section flaws isn't under in/"},
		{"twice", sheetFormat, nil, "there are no sections for the input twice"},
		{"twice", sheetFormat, []archive.Section{{Name: "in/params/x", Data: []byte("1\n")}}, "in/params/x: the tree name params is reserved"},
		{"twice", sheetFormat, append(ss[:1:1], ss[0]), "in/sheet/A1: the section appears twice"},
		{"twice", sheetFormat, []archive.Section{{Name: "in/sheet/A1", Data: []byte("3")}}, "section in/sheet/A1 can't be held: it has no final newline"},
		{"twice", decl.Format[Sheet]{Dir: "../sheet"}, ss, `the format's directory, "../sheet", breaks the naming rule`},
		{"twice", decl.Format[Sheet]{Dir: "checks"}, ss, "the format's directory, checks, is reserved for corpus checks' findings"},
		{"twice", decl.Format[Sheet]{Dir: "hypercase"}, ss, "the format's directory, hypercase, is reserved for the repository's registries"},
	} {
		corp := newCorpus(t)
		before := dirs(t, corp.Dir())
		_, err := Create(corp, project, c.typ, c.name, c.sections)
		fails(t, err, c.want)
		if got := dirs(t, corp.Dir()); !slices.Equal(got, before) {
			t.Errorf("a refused Create of %q left %q, not %q", c.name, got, before)
		}
	}
	mod := newBareModule(t)
	file := filepath.Join(mod, "corp")
	writeFile(t, file, nil)
	_, err := Create(corpusIn(t, mod, "corp"), project, sheetFormat, "twice", ss)
	fails(t, err, "the corpus root "+file+" isn't a directory")
	mod = newBareModule(t)
	missing := filepath.Join(mod, "corp")
	_, err = Create(corpusIn(t, mod, "corp"), project, sheetFormat, "twice", ss)
	fails(t, err, "the corpus root "+missing+" doesn't exist, so no package's tests would read the input.\nPass the corpus root: the module root, or the directory a package passes to hypercase.Root.")
	absent(t, missing)
	mod = newBareModule(t)
	parent := filepath.Join(mod, "a")
	writeFile(t, parent, nil)
	under := filepath.Join(parent, "corp")
	_, err = Create(corpusIn(t, mod, "a/corp"), project, sheetFormat, "twice", ss)
	fails(t, err, "finding the corpus root "+under+": stat "+under+": not a directory.\nPass the corpus root")
	same(t, parent, nil)
	_, err = Create(root.Corpus{}, project, sheetFormat, "twice", ss)
	fails(t, err, "Create was given no corpus root.\nFind it with root.Find")
}

// TestCreateUnrecordedRoot: a corpus root that no registry in the
// repository's testdata/hypercase/ names is refused, saying where Create
// looked, and nothing is written; so is a module with no registry. A
// registry of another corpus root counts for nothing, and a registry of
// any package that names the corpus root counts, not only the module
// root's. A file there Create can't read is refused, naming it by its path
// from the module root, even beside a registry it reads.
func TestCreateUnrecordedRoot(t *testing.T) {
	mod := newModule(t)
	if err := os.Mkdir(filepath.Join(mod, "other"), 0o755); err != nil {
		t.Fatal(err)
	}
	before := dirs(t, mod)
	_, err := Create(corpusIn(t, mod, "."), project, sheetFormat, "twice", serialize(t, inputTrees))
	fails(t, err, `the corpus root "." has no registry: none in testdata/hypercase/, from the module root `+mod+`, names it, so no package's tests would read the input.`, "Pass root.Find the path a package passes to hypercase.Root")
	_, err = Create(corpusIn(t, mod, "other"), project, sheetFormat, "twice", serialize(t, inputTrees))
	fails(t, err, `the corpus root "other" has no registry: none in testdata/hypercase/, from the module root `+mod+`, names it,`)
	if got := dirs(t, mod); !slices.Equal(got, before) {
		t.Errorf("a refused Create left %q, not %q", got, before)
	}

	bare := newBareModule(t)
	_, err = Create(corpusIn(t, bare, "."), project, sheetFormat, "twice", serialize(t, inputTrees))
	fails(t, err, `the corpus root "." has no registry: none in testdata/hypercase/, from the module root `+bare+`, names it, so no package's tests would read the input.`, "A new package's first update, "+updateVar+"=1 go test ./..., writes its registry: with no input yet, it fails for each suite the package registers, which applies to no input, and writes the registry still.")
	if got := dirs(t, bare); !slices.Equal(got, []string{".git", "go.mod"}) {
		t.Errorf("a refused Create left %q", got)
	}

	// ./pkg's registry is of the module root.
	reg := writeRegistryOf(t, filepath.Join(mod, "pkg"), ".", registry.Registry{RootPackage: true, Formats: []registry.Format{{Dir: sheetFormat.Dir, Type: sheetTypeName}}}, true)
	if _, err := Create(corpusIn(t, mod, "."), project, sheetFormat, "twice", serialize(t, inputTrees)); err != nil {
		t.Errorf("Create refused a root ./pkg's registry is of: %v", err)
	}
	writeFile(t, reg, []byte("{"))
	_, err = Create(corpusIn(t, mod, "."), project, sheetFormat, "once", serialize(t, inputTrees))
	is(t, err, "testdata/hypercase/go/pkg/registry.json can't be read: it is not a registry: unexpected end of JSON input, so Create can't tell what corpus root it names.\nCreate writes nothing until each is fixed. Each path is from the module root, "+mod+".\nFix or delete each file whose corpus root can't be told.")
}

// TestCreateNoRepository: a corpus root in no git repository, no directory
// from it upward having a .git, has no registry, since a repository's
// registries are at its top, so Create refuses it, saying why, and
// nothing is written.
func TestCreateNoRepository(t *testing.T) {
	mod := t.TempDir()
	writeFile(t, filepath.Join(mod, "go.mod"), []byte("module example.com/m\n"))
	if err := os.Mkdir(filepath.Join(mod, "corp"), 0o755); err != nil {
		t.Fatal(err)
	}
	before := dirs(t, mod)
	_, err := Create(corpusIn(t, mod, "corp"), project, sheetFormat, "twice", serialize(t, inputTrees))
	is(t, err, `the corpus root "corp" has no registry: no directory, from `+filepath.Join(mod, "corp")+` upward, has a .git, so it is in no git repository, and a repository's registries are at its top, so no package's tests would read the input.`+"\nCreate the input in a git checkout of the corpus root's repository.")
	if got := dirs(t, mod); !slices.Equal(got, before) {
		t.Errorf("a refused Create left %q, not %q", got, before)
	}
}

// staleWhy is why a registry of the corpus root whose test file patterns
// match no file is refused, after its path.
const staleWhy = " is a registry, and its test file patterns, [^._]*_test.go, match no regular file, or link to one, in its package's directory, so no test compares it with what the package registers"

// TestCreateStaleRegistry: a registry of the corpus root whose package has
// no _test.go file records what no test runs, so it fails Create, naming
// it by its path from the module root, and nothing is written; with two
// such registries, the refusal names both. A tested package's registry of
// the root beside them changes nothing. Once each such package's tests
// are restored, or its registry deleted, Create writes.
func TestCreateStaleRegistry(t *testing.T) {
	mod := newModule(t)
	if err := os.Remove(filepath.Join(mod, testFile)); err != nil {
		t.Fatal(err)
	}
	before := dirs(t, mod)
	refused := "Create writes nothing until each is fixed. Each path is from the module root, " + mod + ".\n" +
		"Delete each registry whose test file patterns match no file, or restore its package's tests."
	_, err := Create(corpusIn(t, mod, "corp"), project, sheetFormat, "twice", serialize(t, inputTrees))
	is(t, err, "testdata/hypercase/go/_top/registry.json"+staleWhy+".\n"+refused)
	if got := dirs(t, mod); !slices.Equal(got, before) {
		t.Errorf("a refused Create left %q, not %q", got, before)
	}
	old := writeRegistryOf(t, filepath.Join(mod, "old"), "corp", registry.Registry{}, false)
	writeRegistry(t, filepath.Join(mod, "pkg"), "corp")
	_, err = Create(corpusIn(t, mod, "corp"), project, sheetFormat, "twice", serialize(t, inputTrees))
	is(t, err, "testdata/hypercase/go/_top/registry.json"+staleWhy+".\ntestdata/hypercase/go/old/registry.json"+staleWhy+".\n"+refused)
	writeFile(t, filepath.Join(mod, testFile), []byte("package corpus\n"))
	if err := os.RemoveAll(filepath.Dir(old)); err != nil {
		t.Fatal(err)
	}
	if _, err := Create(corpusIn(t, mod, "corp"), project, sheetFormat, "twice", serialize(t, inputTrees)); err != nil {
		t.Errorf("Create refused a root whose registries' packages all have tests: %v", err)
	}
}

// TestCreateLinkedRegistry: a registry of the corpus root whose package's
// path goes through a symbolic link fails Create, which says why, as every
// reader of the registries does, though the package's test files are
// there through the link, and says to run the package's tests by its real
// path. Nothing is written.
func TestCreateLinkedRegistry(t *testing.T) {
	mod := newModule(t)
	writeFile(t, filepath.Join(mod, "real", testFile), []byte("package corpus\n"))
	if err := os.Symlink("real", filepath.Join(mod, "pkg")); err != nil {
		t.Skipf("no symbolic links here: %v", err)
	}
	writeRegistryOf(t, filepath.Join(mod, "pkg"), "corp", registry.Registry{Formats: []registry.Format{{Dir: sheetFormat.Dir, Type: sheetTypeName}}}, false)
	before := dirs(t, mod)
	_, err := Create(corpusIn(t, mod, "corp"), project, sheetFormat, "twice", serialize(t, inputTrees))
	is(t, err, "testdata/hypercase/go/pkg/registry.json is a registry, and its package's path, pkg, goes through the symbolic link pkg, and a revision's tree has no files under a link, so only a reader of the files on disk would find the package's test files.\n"+
		"Create writes nothing until each is fixed. Each path is from the module root, "+mod+".\n"+
		"Delete each registry whose package's path goes through a symbolic link, and run the package's tests by its real path.")
	if got := dirs(t, mod); !slices.Equal(got, before) {
		t.Errorf("a refused Create left %q, not %q", got, before)
	}
}

// TestCreateRegistriesDisagree: registries of the corpus root that
// disagree, here on a flaw's description, fail Create, saying the
// disagreement and how to end it, and nothing is written. Each harness is
// named by its path from the corpus root, here above it.
func TestCreateRegistriesDisagree(t *testing.T) {
	mod := newBareModule(t)
	reg := func(description string) registry.Registry {
		return registry.Registry{Formats: []registry.Format{{Dir: sheetFormat.Dir, Type: sheetTypeName}}, Flaws: []registry.Flaw{{Name: "circular", Description: description}}}
	}
	writeRegistryOf(t, mod, "corp", reg("A loop."), true)
	writeRegistryOf(t, filepath.Join(mod, "pkg"), "corp", reg("A cycle."), true)
	before := dirs(t, mod)
	_, err := Create(corpusIn(t, mod, "corp"), project, sheetFormat, "twice", serialize(t, inputTrees))
	is(t, err, `the registries of the corpus root "corp" disagree: the flaw circular has two different entries:`+"\n"+
		`  .. in go: "A loop."`+"\n"+
		`  ../pkg in go: "A cycle."`+"\n"+
		"Declare the flaw once, in a package the others import, and register that declaration. If they register one declaration already, a registry is stale. Each registry's update rewrites it: run "+updateVar+"=1 go test ./... at the repository's top.\n"+
		"Create writes nothing until each disagreement is ended, as it says. Each path is from the module root, "+mod+".")
	if got := dirs(t, mod); !slices.Equal(got, before) {
		t.Errorf("a refused Create left %q, not %q", got, before)
	}
}

// TestCreateRootUnchecked: a language none of whose registries of the
// corpus root records the root-package check fails Create, as every reader
// of the registries but an update refuses them: here rust's, beside a go
// registry that records it, then go's and rust's both, in language order.
// Create names each language and how to end it, and nothing is written.
// Once each language's registries record the check, Create writes.
func TestCreateRootUnchecked(t *testing.T) {
	mod := newModule(t)
	pkg, err := introot.ParsePackage("r")
	if err != nil {
		t.Fatal(err)
	}
	corp, err := introot.ParseRepoDir("corp")
	if err != nil {
		t.Fatal(err)
	}
	rust := registry.Registry{CorpusRoot: corp, TestFiles: []string{"tests/[^.]*.rs", "tests/[^.]*/main.rs"}, Update: registry.Update{Dir: introot.TopDir(), Command: updateVar + "=1 cargo test --workspace"}}
	rustAt := filepath.Join(mod, filepath.FromSlash(registry.PathOf("rust", pkg)))
	writeFile(t, rustAt, rust.Marshal())
	writeFile(t, filepath.Join(mod, "r", "tests", "corpus.rs"), []byte("// A rust harness.\n"))
	unchecked := func(lang string) string {
		return `for the corpus root "corp", no ` + lang + " registry records a root-package check, so no run of that language reports what no test there owns. A corpus root has a root package in each language whose tests run over it.\n" +
			"Register the root-package check in one " + lang + " package over the corpus root, then run that package's update, which records the check in its registry.\n"
	}
	const refused = "Create writes nothing until each check is registered, as it says."
	before := dirs(t, mod)
	_, err = Create(corpusIn(t, mod, "corp"), project, sheetFormat, "twice", serialize(t, inputTrees))
	is(t, err, unchecked("rust")+refused)
	if got := dirs(t, mod); !slices.Equal(got, before) {
		t.Errorf("a refused Create left %q, not %q", got, before)
	}

	writeRegistryOf(t, mod, "corp", registry.Registry{Formats: []registry.Format{{Dir: sheetFormat.Dir, Type: sheetTypeName}}}, true)
	_, err = Create(corpusIn(t, mod, "corp"), project, sheetFormat, "twice", serialize(t, inputTrees))
	is(t, err, unchecked("go")+unchecked("rust")+refused)
	if got := dirs(t, mod); !slices.Equal(got, before) {
		t.Errorf("a refused Create left %q, not %q", got, before)
	}

	writeRegistry(t, mod, "corp")
	rust.RootPackage = true
	writeFile(t, rustAt, rust.Marshal())
	if _, err := Create(corpusIn(t, mod, "corp"), project, sheetFormat, "twice", serialize(t, inputTrees)); err != nil {
		t.Errorf("Create refused a root each of whose languages' registries record the root-package check: %v", err)
	}
}

// TestCreateUnreadableRegistry: a file of the repository's registries
// that Create can't take fails it, naming the file by its path from the
// module root, and why, and nothing is written, whatever corpus root the
// file names. One of another version is refused for its version, whatever
// else it records, with or without a _test.go file, and so is one
// registry.Parse refuses, such as one that records a harness, as older
// formats did: the update of the package the file's path names writes both
// again, and the refusal names it. One whose test file patterns match no
// file is refused as stale, whatever the rest of its body and whatever
// corpus root it names. Create can't tell what corpus root a file names
// where it can't read its head, or the corpus root it records is no path
// from the repository's top, or it is a file beside the harness
// directories, a registry of an older version among them, so it names no
// update for one of those.
func TestCreateUnreadableRegistry(t *testing.T) {
	old := fmt.Sprintf(`{"version": %d, "lang": "go", "harness": "pkg", "corpusRoot": "corp"}`, registry.Version-1)
	oldWhy := fmt.Sprintf(" can't be read: it records version %d, and this hypercase reads version %d", registry.Version-1, registry.Version)
	refused := ".\nCreate writes nothing until each is fixed. Each path is from the module root, $MODULE.\n"
	// owned says which package's update writes pkg/registry.json, as its
	// path names it.
	owned := ". The update of the go package in pkg writes it"
	update := "Run the update of each package whose registry can't be read, as its line names it, to write the registry again."
	unowned := ", so Create can't tell what corpus root it names" + refused + "Fix or delete each file whose corpus root can't be told."
	untested := "Delete each registry whose test file patterns match no file, or restore its package's tests."
	for _, c := range []struct {
		name, data string
		tested     bool
		want       string // after the file's path, with $MODULE the module root
	}{
		{"pkg/registry.json", old, true, oldWhy + owned + refused + update},
		{"pkg/registry.json", old, false, oldWhy + owned + refused + update},
		{"pkg/registry.json", fmt.Sprintf(`{"version": %d, "corpusRoot": "corp", "testFiles": ["[^._]*_test.go"], "formats": 7}`, registry.Version), false, staleWhy + refused + untested},
		{"pkg/registry.json", fmt.Sprintf(`{"version": %d, "corpusRoot": "other", "testFiles": ["[^._]*_test.go"]}`, registry.Version), false, staleWhy + refused + untested},
		{"pkg/registry.json", fmt.Sprintf(`{"version": %d, "corpusRoot": "corp", "testFiles": ["[^._]*_test.go"], "harness": "pkg"}`, registry.Version), true, ` can't be read: it is not a registry: json: unknown field "harness"` + owned + refused + update},
		{"pkg/registry.json", "{", false, " can't be read: it is not a registry: unexpected end of JSON input" + unowned},
		{"pkg/registry.json", fmt.Sprintf(`{"version": %d, "corpusRoot": "../corp", "testFiles": ["[^._]*_test.go"]}`, registry.Version), true, ` can't be read: it is not a registry: the corpus root "../corp" is no clean slash path from the repository's top, such as walkthrough/sheets or .` + unowned},
		{"pkg.json", old, true, " can't be read: it is a registry, of another version: " + strings.TrimPrefix(oldWhy, " can't be read: ") + ", and a language's directory has only a harness directory for each package, with the package's registry, registry.json, in it" + unowned},
		{"pkg.txt", "{}", true, " can't be read: it is no registry's file: a language's directory has only a harness directory for each package, with the package's registry, registry.json, in it" + unowned},
	} {
		corp := newCorpus(t)
		pkg := filepath.Join(corp.Module(), "pkg")
		writeFile(t, filepath.Join(corp.Module(), "testdata", "hypercase", "go", filepath.FromSlash(c.name)), []byte(c.data))
		if c.tested {
			writeFile(t, filepath.Join(pkg, testFile), []byte("package corpus\n"))
		}
		before := dirs(t, corp.Module())
		_, err := Create(corp, project, sheetFormat, "twice", serialize(t, inputTrees))
		is(t, err, "testdata/hypercase/go/"+c.name+strings.ReplaceAll(c.want, "$MODULE", corp.Module()))
		if got := dirs(t, corp.Module()); !slices.Equal(got, before) {
			t.Errorf("with the file %s, %s, a refused Create left %q, not %q", c.name, c.data, got, before)
		}
	}
}

// TestCreateNestedCorpusRoot: a registry whose corpus root is in a git
// repository nested in the corpus root's, which every reader refuses, as
// registry.CheckRoot finds it, fails Create, naming the registry by its
// path from the module root, and why, and nothing is written.
func TestCreateNestedCorpusRoot(t *testing.T) {
	corp := newCorpus(t)
	writeFile(t, filepath.Join(corp.Module(), "sub", ".git"), []byte("gitdir: ../.git/modules/sub\n"))
	writeFile(t, filepath.Join(corp.Module(), "pkg", testFile), []byte("package corpus\n"))
	writeFile(t, filepath.Join(corp.Module(), "testdata", "hypercase", "go", "pkg", "registry.json"), fmt.Appendf(nil, `{"version": %d, "corpusRoot": "sub", "testFiles": ["[^._]*_test.go"]}`, registry.Version))
	before := dirs(t, corp.Module())
	_, err := Create(corp, project, sheetFormat, "twice", serialize(t, inputTrees))
	is(t, err, "testdata/hypercase/go/pkg/registry.json is a registry, and its corpus root, sub, is outside the tree it is read from, in the git repository sub nested in it, and no revision of the tree has that repository's files.\nCreate writes nothing until each is fixed. Each path is from the module root, "+corp.Module()+".\nDelete each registry whose corpus root's path goes through a symbolic link, or into a repository nested in this one, and pass hypercase.Root, in its package, the corpus root's real path, a directory of the package's repository.")
	if got := dirs(t, corp.Module()); !slices.Equal(got, before) {
		t.Errorf("a refused Create left %q, not %q", got, before)
	}
}

// TestCreateRegistryReadFails: a registry the file system won't read fails
// Create, naming it by its path from the repository's top, and the cause,
// as what stopped Create's reading the registries, and nothing is written.
func TestCreateRegistryReadFails(t *testing.T) {
	if os.Geteuid() == 0 {
		t.Skip("root reads a file of mode 0")
	}
	corp := newCorpus(t)
	reg := filepath.Join(corp.Module(), "testdata", "hypercase", "go", "_top", "registry.json")
	if err := os.Chmod(reg, 0); err != nil {
		t.Fatal(err)
	}
	t.Cleanup(func() { os.Chmod(reg, 0o644) })
	before := dirs(t, corp.Module())
	_, err := Create(corp, project, sheetFormat, "twice", serialize(t, inputTrees))
	is(t, err, `reading the registries of the corpus root "corp": reading testdata/hypercase/go/_top/registry.json: permission denied.`+"\nFix what stopped it, and create the input again.")
	if got := dirs(t, corp.Module()); !slices.Equal(got, before) {
		t.Errorf("a refused Create left %q, not %q", got, before)
	}
}

// TestCreateUndeclaredDir: a format's directory that no registry of
// the corpus root declares is refused, naming the directories they
// declare by their paths from the module root, and saying so, and nothing
// is written. A suite over the raw input declares its corpus, as a format
// declares its directory. A registry of another corpus root declares
// nothing.
func TestCreateUndeclaredDir(t *testing.T) {
	corp := newCorpus(t)
	ss := serialize(t, inputTrees)
	fromModule := " Each path is from the module root, " + corp.Module() + ".\n"
	before := dirs(t, corp.Dir())
	_, err := Create(corp, project, decl.Format[Sheet]{Dir: "undeclared"}, "twice", ss)
	is(t, err, `no registry of the corpus root "corp" declares the directory corp/testdata/undeclared/, as a format's directory or the corpus of a suite over the raw input, so no package's tests would read the input: the registries declare corp/testdata/sheet/.`+fromModule+"Pass the format a package of the corpus root registers.")
	if got := dirs(t, corp.Dir()); !slices.Equal(got, before) {
		t.Errorf("a refused Create left %q, not %q", got, before)
	}

	writeRegistryOf(t, filepath.Join(corp.Module(), "raw"), "corp", registry.Registry{Suites: []registry.Suite{{Name: "count", Consumes: registry.TypeName{Spelling: registry.RawInput, Path: "io/fs.FS"}, Corpora: []string{"undeclared"}, Paths: []registry.Path{{Corpus: "undeclared"}}, Probe: new(false)}}}, true)
	if _, err := Create(corp, project, decl.Format[Sheet]{Dir: "undeclared"}, "twice", ss); err != nil {
		t.Errorf("Create refused a raw-input suite's corpus: %v", err)
	}

	writeRegistryOf(t, filepath.Join(corp.Module(), "elsewhere"), "other", registry.Registry{Formats: []registry.Format{{Dir: "away", Type: sheetTypeName}}}, true)
	_, err = Create(corp, project, decl.Format[Sheet]{Dir: "away"}, "twice", ss)
	is(t, err, `no registry of the corpus root "corp" declares the directory corp/testdata/away/, as a format's directory or the corpus of a suite over the raw input, so no package's tests would read the input: the registries declare corp/testdata/sheet/, corp/testdata/undeclared/.`+fromModule+"Pass the format a package of the corpus root registers.")
	absent(t, filepath.Join(corp.Dir(), "testdata", "away"))
}

// TestCreateNoneDeclared: under a corpus root whose one registry declares
// no directory, as one that registers only the root-package check, Create
// refuses, saying the registries declare none. Nothing is written.
func TestCreateNoneDeclared(t *testing.T) {
	mod := newBareModule(t)
	writeRegistryOf(t, mod, "corp", registry.Registry{RootPackage: true}, true)
	corp := corpusIn(t, mod, "corp")
	before := dirs(t, mod)
	fromModule := " Each path is from the module root, " + mod + ".\n"
	_, err := Create(corp, project, sheetFormat, "twice", serialize(t, inputTrees))
	is(t, err, `no registry of the corpus root "corp" declares the directory corp/testdata/sheet/, as a format's directory or the corpus of a suite over the raw input, so no package's tests would read the input: the registries declare none.`+fromModule+"Pass the format a package of the corpus root registers.")
	if got := dirs(t, mod); !slices.Equal(got, before) {
		t.Errorf("a refused Create left %q, not %q", got, before)
	}
}

// TestCreateChecksTheDirectoryAlone: of the format, Create checks
// the directory, not the Go type. A type of another Go type, with the
// directory a registry's format declares, passes, and the input is
// written there.
func TestCreateChecksTheDirectoryAlone(t *testing.T) {
	type Grid struct{ fs.FS }
	mod := newBareModule(t)
	writeRegistryOf(t, mod, "corp", registry.Registry{RootPackage: true, Formats: []registry.Format{{Dir: "sheet", Type: registry.TypeName{Spelling: "m.Sheet", Path: "example.com/m.Sheet"}}}}, true)
	ss := serialize(t, inputTrees)
	path, err := Create(corpusIn(t, mod, "corp"), project, decl.Format[Grid]{Dir: "sheet"}, "twice", ss)
	if err != nil {
		t.Fatalf("Create refused a type of another Go type, with a declared directory: %v", err)
	}
	same(t, path, format(ss))
}

// TestCreateMkdirFails: testdata/sheet/ there as a file fails Create's
// MkdirAll, naming it, and nothing is written.
func TestCreateMkdirFails(t *testing.T) {
	corp := newCorpus(t)
	writeFile(t, filepath.Join(corp.Dir(), "testdata", "sheet"), nil)
	before := dirs(t, corp.Dir())
	_, err := Create(corp, project, sheetFormat, "twice", serialize(t, inputTrees))
	fails(t, err, fmt.Sprintf("creating %[1]s/testdata/sheet: mkdir %[1]s/testdata/sheet: not a directory.\nFix what stopped it, and create the input again.", corp.Dir()))
	if got := dirs(t, corp.Dir()); !slices.Equal(got, before) {
		t.Errorf("with testdata/sheet a file, a failed Create left %q, not %q", got, before)
	}
}

// TestCreateDuringUpdate: while the variable the project's UpdateVar
// names is set, Create fails, naming it, and writes nothing. A project
// with no UpdateVar fails, and nothing is written.
func TestCreateDuringUpdate(t *testing.T) {
	corp := newCorpus(t)
	before := dirs(t, corp.Dir())
	t.Setenv(updateVar, "1")
	_, err := Create(corp, project, sheetFormat, "twice", serialize(t, inputTrees))
	fails(t, err, updateVar+" is set, so this may be an update, and no update creates an input.\nCreate the input from the project's command, or from a test run without "+updateVar+".")
	_, err = Create(corp, decl.Project{}, sheetFormat, "twice", serialize(t, inputTrees))
	fails(t, err, "Create has no update variable to check: the project's UpdateVar is empty, and Create refuses during an update.\nPass the decl.Project the project registers.")
	if got := dirs(t, corp.Dir()); !slices.Equal(got, before) {
		t.Errorf("a refused Create left %q, not %q", got, before)
	}
}

// TestCreateNoPartialFile: Create writes the input to a temp file beside
// it, whose name no run reads as an archive, and gives the file the input's
// name only once every byte is written and synced: a reader at that
// moment finds no input, never part of one. No temp file is left after.
func TestCreateNoPartialFile(t *testing.T) {
	corp := newCorpus(t)
	ss := serialize(t, inputTrees)
	path := filepath.Join(corp.Dir(), "testdata", "sheet", "twice.txtar")
	var temp string
	hooks.AfterTemp = func(tmp string) error {
		temp = tmp
		if !archive.IsTemp(tmp) || strings.HasSuffix(tmp, ".txtar") || filepath.Dir(tmp) != filepath.Dir(path) {
			t.Errorf("the temp file is %s, which a run may read as an archive, or which isn't beside the input", tmp)
		}
		if got := readFile(t, tmp); !bytes.Equal(got, format(ss)) {
			t.Errorf("the temp file holds:\n%s", got)
		}
		absent(t, path)
		return nil
	}
	_, err := Create(corp, project, sheetFormat, "twice", ss)
	hooks.AfterTemp = nil
	if err != nil {
		t.Fatal(err)
	}
	if temp == "" {
		t.Fatal("Create wrote no temp file")
	}
	same(t, path, format(ss))
	absent(t, temp)
}

// withLock are the paths under a corpus root of newCorpus's, with its
// lock file, and testdata/sheet/: the lock file and the directory. The
// corpus root's registries are at the top of its repository, outside it.
var withLock = []string{"testdata", "testdata/" + archive.LockFile, "testdata/sheet"}

// TestCreateFailsPartWay: a Create whose write fails once the temp file is
// written leaves neither the input nor the temp file, and keeps
// testdata/sheet/, whether it made the directory or found it. The corpus
// root's lock file stays, as RewriteInputs leaves it. The next Create
// completes.
func TestCreateFailsPartWay(t *testing.T) {
	want := withLock
	for _, pre := range []string{"", "testdata/sheet"} {
		corp := newCorpus(t)
		if pre != "" {
			if err := os.MkdirAll(filepath.Join(corp.Dir(), pre), 0o755); err != nil {
				t.Fatal(err)
			}
		}
		var temp string
		hooks.AfterTemp = func(tmp string) error {
			temp = tmp
			return errors.New("the disk is full")
		}
		_, err := Create(corp, project, sheetFormat, "twice", serialize(t, inputTrees))
		hooks.AfterTemp = nil
		path := filepath.Join(corp.Dir(), "testdata", "sheet", "twice.txtar")
		fails(t, err, "creating "+path+": the disk is full.\nFix what stopped the write, and create the input again.")
		if temp == "" {
			t.Fatal("Create wrote no temp file")
		}
		if got := dirs(t, corp.Dir()); !slices.Equal(got, want) {
			t.Errorf("with %q there, a failed Create left %q, not %q", pre, got, want)
		}
		if _, err := Create(corp, project, sheetFormat, "twice", serialize(t, inputTrees)); err != nil {
			t.Errorf("the next Create failed: %v", err)
		}
	}
}

// TestCreateOpenFails: a Create whose temp file can't be opened, here
// because the temp file's name, longer than the input's, is longer than the
// filesystem holds, writes no file, and keeps the directories it made and
// the corpus root's lock file. A filesystem that holds a name of 300
// bytes skips it, since there the open doesn't fail.
func TestCreateOpenFails(t *testing.T) {
	corp := newCorpus(t)
	if f, err := os.Create(filepath.Join(corp.Dir(), strings.Repeat("a", 300))); err == nil {
		f.Close()
		t.Skip("the filesystem holds a name of 300 bytes, so the temp file's open doesn't fail")
	}
	name := strings.Repeat("a", 240)
	_, err := Create(corp, project, sheetFormat, name, serialize(t, inputTrees))
	fails(t, err, "creating "+filepath.Join(corp.Dir(), "testdata", "sheet", name+".txtar")+": open ", "file name too long")
	if got, want := dirs(t, corp.Dir()), withLock; !slices.Equal(got, want) {
		t.Errorf("a Create that couldn't open its temp file left %q, not %q", got, want)
	}
}

// TestCreateFailsBesideAnother: a Create, A, that fails after another, B,
// has run to the end in the directories A made leaves B's input as B
// wrote it. A's AfterMkdir hook runs B, once A has made the directories
// and before A takes the corpus root's lock, and waits for B to return;
// then A's write fails. The directories hold B's input by then, so this
// holds even of a Create that removes its directories when they are
// empty; TestCreateBesideARemoval is the race that removal loses. A's
// hook stops waiting for B after a timeout, so a B that can't finish
// there, as one waiting on a lock A held, fails the test and doesn't
// hang it. The hooks are reset once B has returned, or after another
// timeout, since B reads them.
func TestCreateFailsBesideAnother(t *testing.T) {
	const timeout = 30 * time.Second
	var started atomic.Bool      // A's hook has started B, so later calls are B's
	bDone := make(chan struct{}) // closed once B has returned
	t.Cleanup(func() {
		// A B still running reads the hooks: it is waited for, for a
		// bounded time, before they are reset.
		if started.Load() {
			select {
			case <-bDone:
			case <-time.After(timeout):
			}
		}
		hooks.AfterMkdir, hooks.AfterTemp = nil, nil
	})
	corp := newCorpus(t)
	ss := serialize(t, inputTrees)
	var bPath string
	var bErr error
	bReturned := false
	hooks.AfterMkdir = func(string) {
		if !started.CompareAndSwap(false, true) {
			return
		}
		go func() {
			defer close(bDone)
			bPath, bErr = Create(corp, project, sheetFormat, "second", ss)
		}()
		select {
		case <-bDone:
			bReturned = true
		case <-time.After(timeout):
		}
	}
	hooks.AfterTemp = func(tmp string) error {
		if !strings.HasPrefix(filepath.Base(tmp), ".hypercase-tmp-first.txtar-") {
			return nil
		}
		return errors.New("the disk is full")
	}
	_, err := Create(corp, project, sheetFormat, "first", ss)
	switch {
	case !started.Load():
		t.Fatalf("A failed before its AfterMkdir hook ran, so B never ran: %v", err)
	case !bReturned:
		t.Fatalf("B, run from A's AfterMkdir hook, hadn't returned %v later", timeout)
	case bErr != nil:
		t.Fatalf("B, run from A's AfterMkdir hook, failed: %v", bErr)
	}
	dir := filepath.Join(corp.Dir(), "testdata", "sheet")
	fails(t, err, "creating "+filepath.Join(dir, "first.txtar")+": the disk is full.")
	same(t, bPath, format(ss))
	absent(t, filepath.Join(dir, "first.txtar"))
	noTemps(t, dir)
}

// TestCreateBesideARemoval: a Create, B, that has found the directory
// another, A, made, and has yet to open its temp file there, completes
// though A fails meanwhile, since A keeps the directories it made. B's
// hook, between its MkdirAll and its temp file, waits until A has failed.
// A Create that removed the empty directories it made would remove
// testdata/sheet/ then, and B couldn't open its temp file. A's hook stops
// waiting for B once B returns, or after a timeout, so a B that returns
// before its own hook runs, or never reaches it, fails the test, naming
// which, and doesn't hang it. Only one AfterMkdir call waits, for a
// bounded time: the first call after A's hook starts B, which is B's,
// since A is held in that hook until it. So a Create that calls the hook
// more than once hangs neither. The hooks are reset once B has returned,
// or after another timeout, since B reads them.
func TestCreateBesideARemoval(t *testing.T) {
	const timeout = 30 * time.Second
	var started atomic.Bool      // A's hook has started B: the first AfterMkdir call after is B's, since A is held in that hook until it
	bDone := make(chan struct{}) // closed once B has returned, and set bPath and bErr
	t.Cleanup(func() {
		// A B still running reads the hooks: it is waited for, for a
		// bounded time, before they are reset.
		if started.Load() {
			select {
			case <-bDone:
			case <-time.After(timeout):
			}
		}
		hooks.AfterMkdir, hooks.AfterTemp = nil, nil
	})
	corp := newCorpus(t)
	ss := serialize(t, inputTrees)
	var calls atomic.Int32 // AfterMkdir calls since A's hook started B
	var gaveUp atomic.Bool // B's hook stopped waiting for A to fail
	bFound := make(chan struct{})
	aFailed := make(chan struct{})
	hooks.AfterMkdir = func(string) {
		if !started.Load() || calls.Add(1) != 1 {
			return
		}
		close(bFound)
		select {
		case <-aFailed:
		case <-time.After(timeout):
			gaveUp.Store(true)
		}
	}
	var bPath string
	var bErr error
	stopped := "" // why A's hook stopped waiting, when B never found the directory
	hooks.AfterTemp = func(tmp string) error {
		if !strings.HasPrefix(filepath.Base(tmp), ".hypercase-tmp-first.txtar-") {
			return nil
		}
		started.Store(true)
		go func() {
			defer close(bDone)
			bPath, bErr = Create(corp, project, sheetFormat, "second", ss)
		}()
		select {
		case <-bFound:
		case <-bDone:
			stopped = "B returned before its AfterMkdir hook ran"
		case <-time.After(timeout):
			stopped = fmt.Sprintf("B had neither reached its AfterMkdir hook nor returned %v after A's temp file was written", timeout)
		}
		return errors.New("the disk is full")
	}
	_, err := Create(corp, project, sheetFormat, "first", ss)
	close(aFailed)
	if !started.Load() {
		t.Fatalf("A failed before its temp file was written, so B never ran: %v", err)
	}
	select {
	case <-bDone:
	case <-time.After(timeout):
		t.Fatalf("B hadn't returned %v after A failed. %s", timeout, stopped)
	}
	if stopped != "" {
		t.Fatalf("%s: B returned %q, %v", stopped, bPath, bErr)
	}
	if gaveUp.Load() {
		t.Fatalf("B's AfterMkdir hook gave up waiting for A to fail after %v", timeout)
	}
	dir := filepath.Join(corp.Dir(), "testdata", "sheet")
	fails(t, err, "creating "+filepath.Join(dir, "first.txtar")+": the disk is full.")
	if bErr != nil {
		t.Fatalf("B failed beside A's failure: %v", bErr)
	}
	same(t, bPath, format(ss))
	absent(t, filepath.Join(dir, "first.txtar"))
	noTemps(t, dir)
}

// TestCreateAfterACrash: a Create cut short once its temp file is written,
// here by a panic in the hook, which no cleanup undoes, leaves only the
// temp file, which no run reads as an archive. It blocks no later Create.
func TestCreateAfterACrash(t *testing.T) {
	corp := newCorpus(t)
	ss := serialize(t, inputTrees)
	var temp string
	hooks.AfterTemp = func(tmp string) error {
		temp = tmp
		panic("the process dies")
	}
	func() {
		defer func() { recover() }()
		Create(corp, project, sheetFormat, "twice", ss)
	}()
	hooks.AfterTemp = nil
	path := filepath.Join(corp.Dir(), "testdata", "sheet", "twice.txtar")
	absent(t, path)
	if _, err := os.Stat(temp); err != nil {
		t.Fatalf("the cut-short Create left no temp file: %v", err)
	}
	if _, err := Create(corp, project, sheetFormat, "twice", ss); err != nil {
		t.Fatalf("the next Create failed: %v", err)
	}
	same(t, path, format(ss))
}

// TestCreateNoFlaws: a new input states no flaw, and its comment
// is empty.
func TestCreateNoFlaws(t *testing.T) {
	path, err := Create(newCorpus(t), project, sheetFormat, "twice", serialize(t, inputTrees))
	if err != nil {
		t.Fatal(err)
	}
	a := archive.Parse(readFile(t, path))
	if len(a.Comment) != 0 || a.Flaws() != nil {
		t.Errorf("the new input has the comment %q and the flaws %q", a.Comment, a.Flaws())
	}
}
