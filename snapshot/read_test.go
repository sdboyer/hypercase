package snapshot

import (
	"bytes"
	"errors"
	"fmt"
	"io/fs"
	"maps"
	"os"
	"path/filepath"
	"slices"
	"strings"
	"testing"
	"time"

	"github.com/sdboyer/hypercase/archive"
	"github.com/sdboyer/hypercase/internal/cases"
	"github.com/sdboyer/hypercase/internal/conflict"
	"github.com/sdboyer/hypercase/internal/gittest"
	"github.com/sdboyer/hypercase/internal/lang"
	"github.com/sdboyer/hypercase/internal/registry"
	introot "github.com/sdboyer/hypercase/internal/root"
	"github.com/sdboyer/hypercase/internal/rootlock"
	"github.com/sdboyer/hypercase/internal/subtree"
	"github.com/sdboyer/hypercase/internal/tempwrite"
	"github.com/sdboyer/hypercase/root"
)

// loopArchive is the archive of the merged reader's tests, as a person
// writes it: a cycle, with a hand-written variant, extra, whose cycle is
// the same, and the gaps of a base's case, of the variant's case by
// variant/*, of a case of the variant of the perturbation looped, and of
// the variant of the perturbation emptied itself.
const loopArchive = `A1 and B1 refer to each other.
-- in/sheet/A1 --
=B1
-- in/sheet/B1 --
=A1
-- flaws --
circular
-- gaps --
` + loopGaps + `-- variant/extra/about --
C1 is a number no formula refers to, so the cycle is the same.
-- variant/extra/in/sheet/C1 --
4
`

// loopGaps is the archive's gaps section.
const loopGaps = `evaluate/go Names each cell of the cycle once. Waits on sheets#7.
variant/* evaluate/go Names each cell of the cycle once. Waits on sheets#7.
perturbation/looped/go evaluate/go Names the cell that refers to itself. Waits on sheets#8.
perturbation/emptied/go * Keeps a formula that refers to a cell the sheet has. Waits on sheets#9.
`

// loopGo are the members of the archive's packed file in the Go harness
// directory of the module's root package, by name, as its update writes
// them: the cases of evaluate in Go, whose error.txt of the base has no
// final newline and whose error.txt of looped's variant has a line shaped
// like a txtar marker, which txtar can't carry; the variant of looped, its
// in/ and delete; and emptied's decline.
var loopGo = map[string]string{
	"out/evaluate/outcome":                       "failed\n",
	"out/evaluate/failure":                       "evaluate failed: cycle: A1 -> B1 -> A1\n",
	"out/evaluate/error.txt":                     "cycle: A1 -> B1 -> A1",
	"variant/extra/out/evaluate/outcome":         "failed\n",
	"variant/extra/out/evaluate/failure":         "evaluate failed: cycle: A1 -> B1 -> A1\n",
	"variant/extra/out/evaluate/error.txt":       "cycle: A1 -> B1 -> A1",
	"perturbation/looped/in/sheet/A1":            "=A1\n",
	"perturbation/looped/delete":                 "sheet/B1\n",
	"perturbation/looped/out/evaluate/outcome":   "failed\n",
	"perturbation/looped/out/evaluate/failure":   "evaluate failed: cycle: A1 -> A1\n",
	"perturbation/looped/out/evaluate/error.txt": "cycle: A1 -> A1\n-- sheet/A1 --\n=A1\n",
	"perturbation/emptied/declined":              "the base states circular, which emptied neither gives nor keeps\n",
}

// loopRust are the members of the archive's packed file in the Rust
// harness directory of the package r: the base's case of evaluate in
// Rust, whose error.txt has a byte that isn't UTF-8.
var loopRust = map[string]string{
	"out/evaluate/outcome":   "failed\n",
	"out/evaluate/failure":   "evaluate failed: cycle: A1 -> B1 -> A1\n",
	"out/evaluate/error.txt": "cycle: A1 \xff B1\n",
}

// loopMerged are the sections the merged reader reads of the archive, in
// its order: the archive's own, and each member an update writes, by the
// registries, named as the archive's grammar names it.
var loopMerged = []archive.Section{
	{Name: "in/sheet/A1", Data: []byte("=B1\n")},
	{Name: "in/sheet/B1", Data: []byte("=A1\n")},
	{Name: "flaws", Data: []byte("circular\n")},
	{Name: "gaps", Data: []byte(loopGaps)},
	{Name: "out/evaluate/go/error.txt", Data: []byte("cycle: A1 -> B1 -> A1")},
	{Name: "out/evaluate/go/failure", Data: []byte("evaluate failed: cycle: A1 -> B1 -> A1\n")},
	{Name: "out/evaluate/go/outcome", Data: []byte("failed\n")},
	{Name: "out/evaluate/rust/error.txt", Data: []byte("cycle: A1 \xff B1\n")},
	{Name: "out/evaluate/rust/failure", Data: []byte("evaluate failed: cycle: A1 -> B1 -> A1\n")},
	{Name: "out/evaluate/rust/outcome", Data: []byte("failed\n")},
	{Name: "variant/extra/about", Data: []byte("C1 is a number no formula refers to, so the cycle is the same.\n")},
	{Name: "variant/extra/in/sheet/C1", Data: []byte("4\n")},
	{Name: "variant/extra/out/evaluate/go/error.txt", Data: []byte("cycle: A1 -> B1 -> A1")},
	{Name: "variant/extra/out/evaluate/go/failure", Data: []byte("evaluate failed: cycle: A1 -> B1 -> A1\n")},
	{Name: "variant/extra/out/evaluate/go/outcome", Data: []byte("failed\n")},
	{Name: "perturbation/emptied/go/declined", Data: []byte("the base states circular, which emptied neither gives nor keeps\n")},
	{Name: "perturbation/looped/go/in/sheet/A1", Data: []byte("=A1\n")},
	{Name: "perturbation/looped/go/delete", Data: []byte("sheet/B1\n")},
	{Name: "perturbation/looped/go/out/evaluate/go/error.txt", Data: []byte("cycle: A1 -> A1\n-- sheet/A1 --\n=A1\n")},
	{Name: "perturbation/looped/go/out/evaluate/go/failure", Data: []byte("evaluate failed: cycle: A1 -> A1\n")},
	{Name: "perturbation/looped/go/out/evaluate/go/outcome", Data: []byte("failed\n")},
}

// The registries of the merged reader's tests: the sheet's type in Go and
// in Rust, the perturbations looped and emptied, which the Go root package
// owns, and the suite evaluate, in each language.
var (
	loopFlaw    = registry.Flaw{Name: "circular", Description: "Some cell's formula refers back to itself, directly or through other cells."}
	sheetDesc   = "A spreadsheet: one file per cell under in/sheet/, holding a number or a formula."
	rustSheet   = registry.TypeName{Spelling: "corpus::Sheet", Path: "corpus::Sheet"}
	looped      = registry.Perturbation{Name: "looped", Description: "Makes A1 refer to itself, and removes B1.", Gives: []string{"circular"}, Owned: true}
	emptied     = registry.Perturbation{Name: "emptied", Description: "Removes every formula but A1's.", Owned: true}
	evaluateOut = []registry.Output{{Pattern: "error.txt", Description: "The cells of the cycle the sheet has, if any.", Inputs: registry.InputsNone}}
)

// evaluate is the suite evaluate over the sheet, which consumes typ.
func evaluate(typ registry.TypeName) registry.Suite {
	return registry.Suite{Name: "evaluate", Description: "Evaluates every cell of the sheet.", Consumes: typ, Corpora: []string{"sheet"},
		Paths: []registry.Path{{Corpus: "sheet"}}, Probe: new(false), Outputs: evaluateOut}
}

// mergedCorpus makes a module, the top of a git repository, whose corpus
// root corp has the archive loop, with the registries of the Go root
// package and of the Rust package r, each recording the root-package
// check, and the packed files of loop that their updates write. It returns
// the corpus root and the archive's path.
func mergedCorpus(t *testing.T) (root.Corpus, string) {
	t.Helper()
	mod := newBareModule(t)
	writeRegistryOf(t, mod, "corp", registry.Registry{
		RootPackage: true,
		Flaws:       []registry.Flaw{loopFlaw},
		Types:       []registry.Type{{Dir: "sheet", Description: sheetDesc, Type: sheetTypeName, Perturbations: []registry.Perturbation{emptied, looped}}},
		Suites:      []registry.Suite{evaluate(sheetTypeName)},
	}, true)
	r := mustPackage(t, "r")
	writeFile(t, filepath.Join(mod, filepath.FromSlash(registry.PathOf("rust", r))), rustRegistry(t).Marshal())
	writeFile(t, filepath.Join(mod, "r", "tests", "corpus.rs"), []byte("// A rust harness.\n"))
	writePacked(t, mod, registry.DirOf(lang.Go, introot.TopDir()), loopGo)
	writePacked(t, mod, registry.DirOf("rust", r), loopRust)
	c := corpusIn(t, mod, "corp")
	path := filepath.Join(c.Dir(), "testdata", "sheet", "loop.txtar")
	writeFile(t, path, []byte(loopArchive))
	return c, path
}

// rustRegistry is the registry of the Rust package r, whose corpus root is
// corp: the sheet's type in Rust, and the suite evaluate.
func rustRegistry(t *testing.T) registry.Registry {
	t.Helper()
	corp, err := introot.ParseRepoDir("corp")
	if err != nil {
		t.Fatal(err)
	}
	return registry.Registry{
		CorpusRoot: corp, TestFiles: []string{"tests/[^.]*.rs"},
		Update:      registry.Update{Dir: introot.TopDir(), Command: updateVar + "=1 cargo test --workspace"},
		RootPackage: true,
		Types:       []registry.Type{{Dir: "sheet", Description: sheetDesc, Type: rustSheet}},
		Suites:      []registry.Suite{evaluate(rustSheet)},
	}
}

// writePacked writes members, by name, as the packed file of the archive
// loop in the harness directory dir, a slash path from the top of the
// repository at top.
func writePacked(t *testing.T, top, dir string, members map[string]string) {
	t.Helper()
	m := map[string][]byte{}
	for name, data := range members {
		m[name] = []byte(data)
	}
	data, err := subtree.Pack(m)
	if err != nil {
		t.Fatal(err)
	}
	writeFile(t, packedPath(top, dir), data)
}

// packedPath is the path on disk of the packed file of the archive loop in
// the harness directory dir, a slash path from the top of the repository
// at top.
func packedPath(top, dir string) string {
	return filepath.Join(top, filepath.FromSlash(dir+"/"+subtree.PackedFile("sheet", "loop")))
}

// TestReadMerged: ReadMerged reads the archive merged with every member an
// update writes for it, by the registries, in every language, each in its
// place and named as the archive's grammar names it, byte for byte: an
// output with no final newline, a line shaped like a txtar marker and a
// byte that isn't UTF-8 among them. The result is what the run's
// root-package check reads, by subtree.ReadDeclared, and its variants are
// the hand-written one, then the perturbations', the one emptied declined
// among them, where the archive's file alone, as archive.Parse reads it,
// has the hand-written one only, and no outputs.
func TestReadMerged(t *testing.T) {
	c, path := mergedCorpus(t)
	a, err := ReadMerged(c, path)
	if err != nil {
		t.Fatal(err)
	}
	if string(a.Comment) != "A1 and B1 refer to each other.\n" {
		t.Errorf("the comment is %q", a.Comment)
	}
	if got, want := sectionLines(a.Sections), sectionLines(loopMerged); got != want {
		t.Errorf("the merged sections are:\n%s\nwant:\n%s", got, want)
	}
	for _, s := range loopMerged {
		if got, ok := a.Section(s.Name); !ok || !bytes.Equal(got, s.Data) {
			t.Errorf("the section %s is %q, %v; want %q", s.Name, got, ok, s.Data)
		}
	}
	if got, want := variantNames(a), []string{"variant/extra", "perturbation/emptied/go", "perturbation/looped/go"}; !slices.Equal(got, want) {
		t.Errorf("the merged archive's variants are %v, want %v", got, want)
	}

	alone := archive.Parse([]byte(loopArchive))
	if got, want := variantNames(alone), []string{"variant/extra"}; !slices.Equal(got, want) {
		t.Errorf("the archive's file alone has the variants %v, want %v", got, want)
	}
	if _, ok := alone.Section("out/evaluate/go/outcome"); ok {
		t.Error("the archive's file alone has an output")
	}

	top, rel, err := introot.RepoOnDisk(c.Dir())
	if err != nil {
		t.Fatal(err)
	}
	at, err := introot.ParseRepoDir(rel)
	if err != nil {
		t.Fatal(err)
	}
	d, err := registry.ReadDeclared(os.DirFS(top), at, false)
	if err != nil {
		t.Fatal(err)
	}
	run, _, err := subtree.ReadDeclared(os.DirFS(top), d, "sheet", "loop", alone)
	if err != nil {
		t.Fatal(err)
	}
	if got, want := sectionLines(a.Sections), sectionLines(run.Sections); got != want || !bytes.Equal(a.Comment, run.Comment) {
		t.Errorf("ReadMerged reads:\n%s\nand the run reads:\n%s", got, want)
	}
}

// TestMarks: Marks of the merged archive is what the run reads with
// cases.Marks: the base's case, the hand-written variant's that the
// variant/* gap marks, as its failure is the base's, looped's variant's
// case, and emptied's variant itself. Of the archive's file alone, which
// has no failure files, the variant/* gap marks nothing.
func TestMarks(t *testing.T) {
	c, path := mergedCorpus(t)
	a, err := ReadMerged(c, path)
	if err != nil {
		t.Fatal(err)
	}
	evaluate := archive.NewTestID("evaluate", lang.Go)
	looped, emptied := archive.PerturbationID("looped", lang.Go), archive.PerturbationID("emptied", lang.Go)
	extra := archive.VariantID("extra")
	want := map[Case]Mark{
		{Test: evaluate}:                {Gaps: "gaps", Line: 1, Text: "Names each cell of the cycle once. Waits on sheets#7."},
		{Input: extra, Test: evaluate}:  {Input: extra, Gaps: "gaps", Line: 2, Text: "Names each cell of the cycle once. Waits on sheets#7."},
		{Input: looped, Test: evaluate}: {Input: looped, Gaps: "gaps", Line: 3, Text: "Names the cell that refers to itself. Waits on sheets#8."},
		{Input: emptied}:                {Input: emptied, Gaps: "gaps", Line: 4, Text: "Keeps a formula that refers to a cell the sheet has. Waits on sheets#9."},
	}
	got := Marks(a)
	if s, w := markLines(got), markLines(want); s != w {
		t.Errorf("Marks gives:\n%s\nwant:\n%s", s, w)
	}
	run := map[Case]Mark{}
	for c, m := range cases.Marks(a) {
		run[Case{c.Input, c.Test}] = Mark{m.Input, m.Gaps, m.Line, m.Text}
	}
	if s, w := markLines(got), markLines(run); s != w {
		t.Errorf("Marks gives:\n%s\nand the run reads:\n%s", s, w)
	}
	alone := Marks(archive.Parse([]byte(loopArchive)))
	if _, ok := alone[Case{Input: extra, Test: evaluate}]; ok || len(alone) != 3 {
		t.Errorf("Marks of the archive's file alone gives:\n%s\nwant every mark but the variant's", markLines(alone))
	}
}

// TestReadMergedLock: ReadMerged reads the archive and its packed files
// under the corpus root's lock, shared, so it waits while an update, which
// takes it exclusively, writes them: while the test has the lock
// exclusively, ReadMerged is still running a second later, and returns the
// merged archive once the test releases it.
func TestReadMergedLock(t *testing.T) {
	c, path := mergedCorpus(t)
	release, err := rootlock.Exclusive(introot.LockIn(c.Dir()))
	if err != nil {
		t.Fatal(err)
	}
	type read struct {
		a   *archive.Archive
		err error
	}
	done := make(chan read, 1)
	go func() {
		a, err := ReadMerged(c, path)
		done <- read{a, err}
	}()
	select {
	case r := <-done:
		release()
		t.Fatalf("ReadMerged returned while the test had the lock exclusively: %v", r.err)
	case <-time.After(time.Second):
	}
	release()
	r := <-done
	if r.err != nil {
		t.Fatalf("ReadMerged failed once the test released the lock: %v", r.err)
	}
	if got, want := sectionLines(r.a.Sections), sectionLines(loopMerged); got != want {
		t.Errorf("once the test released the lock, the merged sections are:\n%s\nwant:\n%s", got, want)
	}
}

// TestReadMergedListsUnderLock: ReadMerged lists the archive's corpus
// directory under the corpus root's lock alone, so it sees the directory as
// a writer that had the lock left it, and lists it once: while the test has
// the lock exclusively, with a temp file in the directory, as snapshot's
// write of an archive leaves while it has the lock, and a directory the run
// refuses, extra.txtar, ReadMerged is still running a second later, and
// returns the merged archive once the test removes them and releases the
// lock.
func TestReadMergedListsUnderLock(t *testing.T) {
	c, path := mergedCorpus(t)
	release, err := rootlock.Exclusive(introot.LockIn(c.Dir()))
	if err != nil {
		t.Fatal(err)
	}
	tmp := filepath.Join(filepath.Dir(path), tempwrite.Prefix+"loop.txtar-1")
	writeFile(t, tmp, []byte(loopArchive))
	extra := filepath.Join(filepath.Dir(path), "extra.txtar")
	if err := os.Mkdir(extra, 0o755); err != nil {
		release()
		t.Fatal(err)
	}
	type read struct {
		a   *archive.Archive
		err error
	}
	done := make(chan read, 1)
	go func() {
		a, err := ReadMerged(c, path)
		done <- read{a, err}
	}()
	select {
	case r := <-done:
		release()
		t.Fatalf("ReadMerged returned while the test had the lock exclusively, with a write's temp file and extra.txtar in the corpus's directory: %v", r.err)
	case <-time.After(time.Second):
	}
	for _, p := range []string{tmp, extra} {
		if err := os.Remove(p); err != nil {
			release()
			t.Fatal(err)
		}
	}
	release()
	r := <-done
	if r.err != nil {
		t.Fatalf("ReadMerged failed once the test removed the temp file and extra.txtar and released the lock: %v", r.err)
	}
	if got, want := sectionLines(r.a.Sections), sectionLines(loopMerged); got != want {
		t.Errorf("once the test released the lock, the merged sections are:\n%s\nwant:\n%s", got, want)
	}
}

// TestReadMergedLinkedTestdata: a corpus root whose testdata/ is a
// symbolic link fails ReadMerged with the run's message before it takes
// the corpus root's lock, whose file is in testdata/: no lock file is left
// where the link links to, outside the repository. The archive's path
// through the link's target, as filepath.EvalSymlinks gives it, fails with
// the same message, and so does a path unrelated to the corpus root, in a
// corpus no registry declares; and where the link links to nothing, it
// fails with the same message, not on the lock.
func TestReadMergedLinkedTestdata(t *testing.T) {
	c, path := mergedCorpus(t)
	td := filepath.Join(c.Dir(), "testdata")
	target := filepath.Join(t.TempDir(), "testdata")
	if err := os.Rename(td, target); err != nil {
		t.Fatal(err)
	}
	if err := os.Symlink(target, td); err != nil {
		t.Fatal(err)
	}
	const want = "corp/testdata is a symbolic link, and a corpus root's testdata/ is a directory that holds none.\nRemove it, or replace it with a copy of what it names, if it names anything."
	_, err := ReadMerged(c, path)
	is(t, err, want)
	resolved, err := filepath.EvalSymlinks(path)
	if err != nil {
		t.Fatal(err)
	}
	_, err = ReadMerged(c, resolved)
	is(t, err, want)
	_, err = ReadMerged(c, filepath.Join(t.TempDir(), "testdata", "notes", "loop.txtar"))
	is(t, err, want)
	lock := filepath.Join(target, filepath.Base(introot.LockIn(c.Dir())))
	if _, err := os.Lstat(lock); !errors.Is(err, fs.ErrNotExist) {
		t.Errorf("ReadMerged leaves a lock file where the corpus root's testdata/ links to, %s: %v", lock, err)
	}
	if err := os.RemoveAll(target); err != nil {
		t.Fatal(err)
	}
	_, err = ReadMerged(c, path)
	is(t, err, want)
}

// TestReadMergedThroughLink: an archive's path through a symbolic link to
// the corpus root's testdata/, from outside the corpus root, names an
// archive in a corpus's directory under it, so ReadMerged reads it as it
// reads the archive's own path; and where the archive has problems of
// form, or is in a corpus no registry declares, ReadMerged's message on
// the path through the link names it as its message on the archive's own
// path does, by its path from c's module root.
func TestReadMergedThroughLink(t *testing.T) {
	c, path := mergedCorpus(t)
	alias := filepath.Join(t.TempDir(), "testdata")
	if err := os.Symlink(filepath.Join(c.Dir(), "testdata"), alias); err != nil {
		t.Fatal(err)
	}
	through := filepath.Join(alias, "sheet", "loop.txtar")
	a, err := ReadMerged(c, through)
	if err != nil {
		t.Fatal(err)
	}
	own, err := ReadMerged(c, path)
	if err != nil {
		t.Fatal(err)
	}
	if got, want := sectionLines(a.Sections), sectionLines(own.Sections); got != want || !bytes.Equal(a.Comment, own.Comment) {
		t.Errorf("through the link, ReadMerged reads:\n%s\nwant what it reads by the archive's own path:\n%s", got, want)
	}
	writeFile(t, path, []byte(loopArchive+"-- notes --\nx\n"))
	_, ownErr := ReadMerged(c, path)
	const named = "corp/testdata/sheet/loop.txtar has problems of form"
	if ownErr == nil || !strings.HasPrefix(ownErr.Error(), named) {
		t.Fatalf("by the archive's own path, ReadMerged's error is:\n%v\nwant one that starts:\n%s", ownErr, named)
	}
	_, err = ReadMerged(c, through)
	is(t, err, ownErr.Error())
	notes := filepath.Join(c.Dir(), "testdata", "notes", "loop.txtar")
	writeFile(t, notes, []byte(loopArchive))
	_, ownErr = ReadMerged(c, notes)
	const undeclared = "no registry of the corpus root corp declares the directory testdata/notes/, as a corpus type's directory or the corpus of a suite over the raw input, so no update writes the files of corp/testdata/notes/loop.txtar."
	if ownErr == nil || !strings.HasPrefix(ownErr.Error(), undeclared) {
		t.Fatalf("by the archive's own path, ReadMerged's error is:\n%v\nwant one that starts:\n%s", ownErr, undeclared)
	}
	_, err = ReadMerged(c, filepath.Join(alias, "notes", "loop.txtar"))
	is(t, err, ownErr.Error())
}

// TestReadArchiveCorpusDir: subtree.ReadArchive reads the archive from the
// corpus's directory it lists, under the lock. A file of the archive's
// name in another directory, which passes every check before that read,
// fails it, with a message that names the file and the corpus's
// directory, and so does a path in a directory that doesn't exist; a path
// through a symbolic link to the corpus's directory names the archive in
// it, which ReadArchive reads as it reads the archive's own path; and
// with the corpus's directory gone, the archive's own path gets the
// message on a missing archive, which wraps fs.ErrNotExist.
func TestReadArchiveCorpusDir(t *testing.T) {
	c, path := mergedCorpus(t)
	read := func(file string) (*archive.Archive, error) {
		return subtree.ReadArchive(c.Dir(), "sheet", "loop", file, corpusRoot(c).Named(), c.Module())
	}
	elsewhere := filepath.Join(t.TempDir(), "sheet", "loop.txtar")
	writeFile(t, elsewhere, []byte(loopArchive))
	a, err := read(elsewhere)
	if a != nil {
		t.Errorf("ReadArchive reads %s, in no corpus's directory", elsewhere)
	}
	const notIn = " isn't in corp/testdata/sheet/, the directory of its corpus under the corpus root corp.\nName the archive by its path in that directory."
	is(t, err, introot.Rel(c.Module(), elsewhere)+notIn)
	nowhere := filepath.Join(t.TempDir(), "gone", "sheet", "loop.txtar")
	_, err = read(nowhere)
	is(t, err, introot.Rel(c.Module(), nowhere)+notIn)
	alias := filepath.Join(t.TempDir(), "sheet")
	if err := os.Symlink(filepath.Dir(path), alias); err != nil {
		t.Fatal(err)
	}
	a, err = read(filepath.Join(alias, "loop.txtar"))
	if err != nil {
		t.Fatal(err)
	}
	own, err := read(path)
	if err != nil {
		t.Fatal(err)
	}
	if got, want := sectionLines(a.Sections), sectionLines(own.Sections); got != want || !bytes.Equal(a.Comment, own.Comment) {
		t.Errorf("through the link, ReadArchive reads:\n%s\nwant what it reads by the archive's own path:\n%s", got, want)
	}
	if err := os.RemoveAll(filepath.Dir(path)); err != nil {
		t.Fatal(err)
	}
	_, err = read(path)
	is(t, err, "reading corp/testdata/sheet/loop.txtar: no such file or directory.\nName an archive that exists, and that can be read.")
	if !errors.Is(err, fs.ErrNotExist) {
		t.Errorf("errors.Is(err, fs.ErrNotExist) is false, for the error:\n%v", err)
	}
}

// TestReadMergedNotExist: ReadMerged's error on a path with no archive
// is the message on a missing archive, which names the path from c's
// module root and no path on disk, and wraps fs.ErrNotExist, so that
// errors.Is tells it apart: where the file is missing from the corpus's
// directory, and where a directory on the way to it is missing, as the
// corpus's directory, c's testdata/, or directories of a path outside c.
// Its error on a failure of another kind doesn't wrap it, though no
// archive is at the path: in the directory of a corpus no registry
// declares, or where a dangling symbolic link is in the archive's place.
// Each case has a corpus of its own.
func TestReadMergedNotExist(t *testing.T) {
	const missing = ": no such file or directory.\nName an archive that exists, and that can be read."
	for _, tt := range []struct {
		name string
		// path changes c, whose archive is at path, and returns the path
		// ReadMerged is given.
		path func(t *testing.T, c root.Corpus, path string) string
		want bool
	}{
		{
			name: "no archive in the corpus's directory",
			path: func(t *testing.T, c root.Corpus, path string) string {
				return filepath.Join(filepath.Dir(path), "gone.txtar")
			},
			want: true,
		},
		{
			name: "a corpus no registry declares",
			path: func(t *testing.T, c root.Corpus, path string) string {
				dir := filepath.Join(c.Dir(), "testdata", "notes")
				if err := os.Mkdir(dir, 0o755); err != nil {
					t.Fatal(err)
				}
				return filepath.Join(dir, "gone.txtar")
			},
		},
		{
			name: "a dangling symbolic link in the archive's place",
			path: func(t *testing.T, c root.Corpus, path string) string {
				p := filepath.Join(filepath.Dir(path), "dangling.txtar")
				if err := os.Symlink("dangling.gone", p); err != nil {
					t.Fatal(err)
				}
				return p
			},
		},
		{
			name: "a path outside c whose directories are missing",
			path: func(t *testing.T, c root.Corpus, path string) string {
				return filepath.Join(t.TempDir(), "gone", "testdata", "sheet", "loop.txtar")
			},
			want: true,
		},
		{
			name: "no corpus's directory",
			path: func(t *testing.T, c root.Corpus, path string) string {
				if err := os.RemoveAll(filepath.Dir(path)); err != nil {
					t.Fatal(err)
				}
				return path
			},
			want: true,
		},
		{
			name: "no testdata/ in c",
			path: func(t *testing.T, c root.Corpus, path string) string {
				if err := os.RemoveAll(filepath.Join(c.Dir(), "testdata")); err != nil {
					t.Fatal(err)
				}
				return path
			},
			want: true,
		},
	} {
		t.Run(tt.name, func(t *testing.T) {
			c, path := mergedCorpus(t)
			p := tt.path(t, c, path)
			_, err := ReadMerged(c, p)
			if err == nil {
				t.Fatal("ReadMerged reads an archive where there is none")
			}
			if got := errors.Is(err, fs.ErrNotExist); got != tt.want {
				t.Errorf("errors.Is(err, fs.ErrNotExist) is %v, want %v, for the error:\n%v", got, tt.want, err)
			}
			if tt.want {
				is(t, err, "reading "+introot.Rel(c.Module(), p)+missing)
			}
		})
	}
}

// TestReadMergedRegistriesLock: ReadMerged reads the registries under the
// corpus root's lock too, after the update that has it exclusively
// releases it: a registry the run refuses, written while the test has the
// lock and ReadMerged waits for it, fails ReadMerged once the test
// releases the lock.
func TestReadMergedRegistriesLock(t *testing.T) {
	c, path := mergedCorpus(t)
	release, err := rootlock.Exclusive(introot.LockIn(c.Dir()))
	if err != nil {
		t.Fatal(err)
	}
	done := make(chan error, 1)
	go func() {
		_, err := ReadMerged(c, path)
		done <- err
	}()
	select {
	case err := <-done:
		release()
		t.Fatalf("ReadMerged returned while the test had the lock exclusively: %v", err)
	case <-time.After(time.Second):
	}
	writeRegistryOf(t, filepath.Join(c.Module(), "gone"), "corp", registry.Registry{Types: []registry.Type{{Dir: "sheet", Description: sheetDesc, Type: sheetTypeName}}}, false)
	release()
	const want = "testdata/hypercase/go/gone/registry.json is a registry, and its test file patterns"
	if err := <-done; err == nil || !strings.HasPrefix(err.Error(), want) {
		t.Errorf("once the test released the lock, ReadMerged gives %v, want the refusal of the registry written while ReadMerged waited, which starts:\n%s", err, want)
	}
}

// TestReadMergedMidUpdate: an update writes its package's registry outside
// the corpus root's lock, then takes the lock to rewrite the packed files,
// so a read between the two finds the new registry beside the old packed
// file. Where the update drops a suite, as the Rust package's registry here
// drops evaluate, ReadMerged fails on the suite's members, which the
// update is about to remove, as members no update writes. The test records
// today's message: hypercase#310 tracks the update's write of its
// registry outside the corpus root's lock.
func TestReadMergedMidUpdate(t *testing.T) {
	c, path := mergedCorpus(t)
	reg := rustRegistry(t)
	reg.Suites = nil
	writeFile(t, filepath.Join(c.Module(), filepath.FromSlash(registry.PathOf("rust", mustPackage(t, "r")))), reg.Marshal())
	_, err := ReadMerged(c, path)
	const want = "testdata/hypercase/rust/r/sheet/loop.hypercase/out/evaluate/error.txt is a member no update writes, by what the registries say.\nDelete it, or run hypercase strip, which removes it.\n" +
		"testdata/hypercase/rust/r/sheet/loop.hypercase/out/evaluate/failure is a member no update writes, by what the registries say.\nDelete it, or run hypercase strip, which removes it.\n" +
		"testdata/hypercase/rust/r/sheet/loop.hypercase/out/evaluate/outcome is a member no update writes, by what the registries say.\nDelete it, or run hypercase strip, which removes it."
	if err == nil || err.Error() != want {
		t.Errorf("ReadMerged gives %v, want:\n%s", err, want)
	}
}

// TestReadMergedRefuses: ReadMerged returns no archive, and the run's
// message where a run fails, wherever a run would fail or no update writes
// the archive's files: a registry the run refuses, as stale or for git's
// conflict markers; registries that disagree; a language none of whose
// registries records the root-package check; a symbolic link in place of
// the archive, of its corpus's directory or of testdata/, dangling or not;
// an entry of the corpus's directory that is no archive, as a directory in
// the archive's place, or a temp file, which no write the lock lets run
// can be making; a packed file that can't be
// read, or that has git's conflict markers; a symbolic link in a harness
// directory; a member of a packed file no update writes, by the
// registries, a perturbation's declined member that isn't UTF-8 among
// them; an archive outside a corpus's directory, or none; a corpus root no
// registry names; a corpus no registry declares; an archive with problems
// of form; and an archive that, merged with its packed files, has problems
// of form, as where one member's file is another's directory. A message
// names a registry and a member by its path from the module root, and a
// packed file that can't be read by its path from the top.
func TestReadMergedRefuses(t *testing.T) {
	const archivePath = "corp/testdata/sheet/loop.txtar"
	goDir := registry.DirOf(lang.Go, introot.TopDir())
	for _, tt := range []struct {
		name   string
		change func(t *testing.T, c root.Corpus, path string) string // returns the path to read
		want   string
	}{
		{
			name: "a stale registry",
			change: func(t *testing.T, c root.Corpus, path string) string {
				pkg := filepath.Join(c.Module(), "gone")
				writeRegistryOf(t, pkg, "corp", registry.Registry{Types: []registry.Type{{Dir: "sheet", Description: sheetDesc, Type: sheetTypeName}}}, false)
				return path
			},
			want: "testdata/hypercase/go/gone/registry.json is a registry, and its test file patterns, [^._]*_test.go, match no regular file, or link to one, in its package's directory, so no test compares it with what the package registers.\nDelete its harness directory, testdata/hypercase/go/gone/, or restore its package's tests.",
		},
		{
			name: "a registry with git's conflict markers",
			change: func(t *testing.T, c root.Corpus, path string) string {
				p := filepath.Join(c.Module(), filepath.FromSlash(registry.PathOf(lang.Go, introot.TopDir())))
				data := readFile(t, p)
				writeFile(t, p, append([]byte("<<<<<<< HEAD\n=======\n>>>>>>> main\n"), data...))
				return path
			},
			want: "testdata/hypercase/go/_top/registry.json has git's conflict markers at byte 0. " + conflict.Procedure,
		},
		{
			name: "registries that disagree",
			change: func(t *testing.T, c root.Corpus, path string) string {
				writeRegistryOf(t, filepath.Join(c.Module(), "other"), "corp", registry.Registry{Flaws: []registry.Flaw{{Name: "circular", Description: "Another."}}, Types: []registry.Type{{Dir: "sheet", Description: sheetDesc, Type: sheetTypeName}}}, true)
				return path
			},
			want: "the registries of the corpus root corp disagree: ",
		},
		{
			name: "a language with no root-package check",
			change: func(t *testing.T, c root.Corpus, path string) string {
				p := filepath.Join(c.Module(), filepath.FromSlash(registry.PathOf("rust", mustPackage(t, "r"))))
				g, err := registry.Parse(readFile(t, p))
				if err != nil {
					t.Fatal(err)
				}
				g.RootPackage = false
				writeFile(t, p, g.Marshal())
				return path
			},
			want: "for the corpus root corp, no rust registry records a root-package check, so no run of that language reports what no test there owns. A corpus root has a root package in each language whose tests run over it.\nRegister the root-package check in one rust package over the corpus root, then run that package's update, which records the check in its registry.",
		},
		{
			name: "a packed file that can't be read",
			change: func(t *testing.T, c root.Corpus, path string) string {
				writeFile(t, packedPath(c.Module(), goDir), []byte("== out/evaluate/outcome 9 ==\nfailed\n"))
				return path
			},
			want: "reading the files of " + archivePath + " in the harness directories: testdata/hypercase/go/_top/sheet/loop.hypercase, at byte 0: the member out/evaluate/outcome has 9 bytes by its header, which run past the end of the file, 7 bytes on",
		},
		{
			name: "a packed file with git's conflict markers",
			change: func(t *testing.T, c root.Corpus, path string) string {
				writeFile(t, packedPath(c.Module(), goDir), []byte("== out/evaluate/outcome 7 ==\n<<<<<<< HEAD\nfailed\n=======\npassed\n>>>>>>> main\n\n"))
				return path
			},
			want: "reading the files of " + archivePath + " in the harness directories: testdata/hypercase/go/_top/sheet/loop.hypercase has git's conflict markers at byte 29. " + conflict.Procedure,
		},
		{
			name: "a symbolic link in a harness directory",
			change: func(t *testing.T, c root.Corpus, path string) string {
				p := packedPath(c.Module(), goDir)
				if err := os.Rename(p, p+".real"); err != nil {
					t.Fatal(err)
				}
				if err := os.Symlink(filepath.Base(p)+".real", p); err != nil {
					t.Fatal(err)
				}
				return path
			},
			want: "reading the files of " + archivePath + " in the harness directories: testdata/hypercase/go/_top/sheet/loop.hypercase is a symbolic link, and a revision's tree has no files under a link, so only a reader of the files on disk would find what it links to",
		},
		{
			name: "an archive that is a symbolic link",
			change: func(t *testing.T, c root.Corpus, path string) string {
				real := filepath.Join(c.Dir(), "loop.real")
				if err := os.Rename(path, real); err != nil {
					t.Fatal(err)
				}
				if err := os.Symlink("../../loop.real", path); err != nil {
					t.Fatal(err)
				}
				return path
			},
			want: "testdata/ holds no symbolic links: " + archivePath + " is one.\nRemove it, or replace it with a copy of what it names, if it names anything.",
		},
		{
			name: "a corpus directory that is a symbolic link",
			change: func(t *testing.T, c root.Corpus, path string) string {
				dir := filepath.Dir(path)
				if err := os.Rename(dir, filepath.Join(c.Dir(), "sheet.real")); err != nil {
					t.Fatal(err)
				}
				if err := os.Symlink("../sheet.real", dir); err != nil {
					t.Fatal(err)
				}
				return path
			},
			want: "testdata/ holds no symbolic links: corp/testdata/sheet is one.\nRemove it, or replace it with a copy of what it names, if it names anything.",
		},
		{
			name: "a testdata/ that is a symbolic link",
			change: func(t *testing.T, c root.Corpus, path string) string {
				td := filepath.Join(c.Dir(), "testdata")
				if err := os.Rename(td, filepath.Join(c.Dir(), "testdata.real")); err != nil {
					t.Fatal(err)
				}
				if err := os.Symlink("testdata.real", td); err != nil {
					t.Fatal(err)
				}
				return path
			},
			want: "corp/testdata is a symbolic link, and a corpus root's testdata/ is a directory that holds none.\nRemove it, or replace it with a copy of what it names, if it names anything.",
		},
		{
			name: "an entry of the corpus's directory that is no archive",
			change: func(t *testing.T, c root.Corpus, path string) string {
				if err := os.Mkdir(filepath.Join(filepath.Dir(path), "extra.txtar"), 0o755); err != nil {
					t.Fatal(err)
				}
				return path
			},
			want: "corp/testdata/sheet/extra.txtar is no archive a run reads: it is a directory, and an archive is a regular file directly in its corpus's directory.\nMove it out of the corpus's directory, or delete it.",
		},
		{
			name: "an archive that is a dangling symbolic link",
			change: func(t *testing.T, c root.Corpus, path string) string {
				if err := os.Remove(path); err != nil {
					t.Fatal(err)
				}
				if err := os.Symlink("loop.gone", path); err != nil {
					t.Fatal(err)
				}
				return path
			},
			want: "testdata/ holds no symbolic links: " + archivePath + " is one.\nRemove it, or replace it with a copy of what it names, if it names anything.",
		},
		{
			name: "a testdata/ that is a dangling symbolic link",
			change: func(t *testing.T, c root.Corpus, path string) string {
				td := filepath.Join(c.Dir(), "testdata")
				if err := os.RemoveAll(td); err != nil {
					t.Fatal(err)
				}
				if err := os.Symlink("testdata.gone", td); err != nil {
					t.Fatal(err)
				}
				return path
			},
			want: "corp/testdata is a symbolic link, and a corpus root's testdata/ is a directory that holds none.\nRemove it, or replace it with a copy of what it names, if it names anything.",
		},
		{
			name: "a directory in the archive's place",
			change: func(t *testing.T, c root.Corpus, path string) string {
				if err := os.Remove(path); err != nil {
					t.Fatal(err)
				}
				if err := os.Mkdir(path, 0o755); err != nil {
					t.Fatal(err)
				}
				return path
			},
			want: archivePath + " is no archive a run reads: it is a directory, and an archive is a regular file directly in its corpus's directory.\nMove it out of the corpus's directory, or delete it.",
		},
		{
			name: "a temp file in the corpus's directory",
			change: func(t *testing.T, c root.Corpus, path string) string {
				writeFile(t, filepath.Join(filepath.Dir(path), tempwrite.Prefix+"loop.txtar-1"), []byte(loopArchive))
				return path
			},
			want: "corp/testdata/sheet/" + tempwrite.Prefix + "loop.txtar-1 is a temp file left by a write that was cut short.\nDelete it.",
		},
		{
			name: "a member no update writes",
			change: func(t *testing.T, c root.Corpus, path string) string {
				writePacked(t, c.Module(), goDir, with(loopGo, "out/format/outcome", "passed\n"))
				return path
			},
			want: "testdata/hypercase/go/_top/sheet/loop.hypercase/out/format/outcome is a member no update writes, by what the registries say.\nDelete it, or run hypercase strip, which removes it.",
		},
		{
			name: "a declined member that isn't UTF-8",
			change: func(t *testing.T, c root.Corpus, path string) string {
				writePacked(t, c.Module(), goDir, with(loopGo, "perturbation/emptied/declined", "the base states circular \xff\n"))
				return path
			},
			want: "testdata/hypercase/go/_top/sheet/loop.hypercase/perturbation/emptied/declined is a perturbation's declined member, and its bytes aren't UTF-8: a declined member says, in text, why the perturbation declines the base.\nDelete it, or run hypercase strip, which removes it.",
		},
		{
			name: "a member's file that is another's directory",
			change: func(t *testing.T, c root.Corpus, path string) string {
				writePacked(t, c.Module(), goDir, with(loopGo, "out/evaluate/error.txt/x", "x\n"))
				return path
			},
			want: archivePath + ", merged with its packed files, has problems of form:\n  out/evaluate/go/error.txt: it is also the directory of out/evaluate/go/error.txt/x\nFix the packed files by hand.",
		},
		{
			name: "an archive outside a corpus's directory",
			change: func(t *testing.T, c root.Corpus, path string) string {
				p := filepath.Join(c.Module(), "testdata", "sheet", "loop.txtar")
				writeFile(t, p, []byte(loopArchive))
				return p
			},
			want: "isn't in a corpus's directory under ",
		},
		{
			name: "no archive",
			change: func(t *testing.T, c root.Corpus, path string) string {
				return filepath.Join(filepath.Dir(path), "gone.txtar")
			},
			want: "gone.txtar: no such file or directory.\nName an archive that exists, and that can be read.",
		},
		{
			name: "a corpus no registry declares",
			change: func(t *testing.T, c root.Corpus, path string) string {
				p := filepath.Join(c.Dir(), "testdata", "notes", "loop.txtar")
				writeFile(t, p, []byte(loopArchive))
				return p
			},
			want: "no registry of the corpus root corp declares the directory testdata/notes/, as a corpus type's directory or the corpus of a suite over the raw input, so no update writes the files of corp/testdata/notes/loop.txtar.\nName an archive of a corpus that a package of the corpus root registers.",
		},
		{
			name: "an archive with problems of form",
			change: func(t *testing.T, c root.Corpus, path string) string {
				writeFile(t, path, []byte(loopArchive+"-- notes --\nx\n"))
				return path
			},
			want: archivePath + " has problems of form, so none of its cases run, and no update writes their files:\n  notes: ",
		},
	} {
		t.Run(tt.name, func(t *testing.T) {
			c, path := mergedCorpus(t)
			a, err := ReadMerged(c, tt.change(t, c, path))
			if a != nil || err == nil || !strings.Contains(err.Error(), tt.want) {
				t.Errorf("ReadMerged gives %v and:\n%v\nwant no archive, and an error containing:\n%s", a != nil, err, tt.want)
			}
		})
	}
}

// TestReadMergedNoRegistry: a corpus root no registry names has no file an
// update writes, so ReadMerged refuses it, saying to run the updates, and
// leaves no lock file in it; and so does a corpus root in no git
// repository.
func TestReadMergedNoRegistry(t *testing.T) {
	mod := newBareModule(t)
	c := corpusIn(t, mod, "corp")
	path := filepath.Join(c.Dir(), "testdata", "sheet", "loop.txtar")
	writeFile(t, path, []byte(loopArchive))
	_, err := ReadMerged(c, path)
	is(t, err, "no registry names the corpus root corp as its corpus root, so no update writes the files of corp/testdata/sheet/loop.txtar.\nRun the update of each package whose tests read the archive: it writes the package's registry, then the archive's files.")
	if _, err := os.Lstat(introot.LockIn(c.Dir())); !errors.Is(err, fs.ErrNotExist) {
		t.Errorf("ReadMerged of a corpus root no registry names leaves its lock file: %v", err)
	}

	if err := os.Remove(filepath.Join(mod, ".git")); err != nil {
		t.Fatal(err)
	}
	gittest.InNoRepo(t, mod)
	_, err = ReadMerged(c, path)
	fails(t, err, "the corpus root corp has no registry: no directory, from ", "so it is in no git repository, and a repository's registries are at its top, so no update writes the files of corp/testdata/sheet/loop.txtar.")
	if _, err := ReadMerged(root.Corpus{}, path); err == nil || !strings.HasPrefix(err.Error(), "ReadMerged was given no corpus root.") {
		t.Errorf("ReadMerged of no corpus root gives %v", err)
	}
}

// with returns members, by name, with the member name set to data.
func with(members map[string]string, name, data string) map[string]string {
	m := maps.Clone(members)
	m[name] = data
	return m
}

// mustPackage is the package at dir, a slash path from the top.
func mustPackage(t *testing.T, dir string) introot.RepoDir {
	t.Helper()
	p, err := introot.ParsePackage(dir)
	if err != nil {
		t.Fatal(err)
	}
	return p
}

// sectionLines is each section's name and bytes, quoted, a line each.
func sectionLines(ss []archive.Section) string {
	var b strings.Builder
	for _, s := range ss {
		fmt.Fprintf(&b, "%s %q\n", s.Name, s.Data)
	}
	return b.String()
}

// variantNames are the archive's variants, by their inputs' names.
func variantNames(a *archive.Archive) []string {
	var names []string
	for _, v := range a.Variants() {
		names = append(names, v.ID.String())
	}
	return names
}

// markLines is each mark, a line each, sorted.
func markLines(m map[Case]Mark) string {
	var lines []string
	for c, mk := range m {
		lines = append(lines, fmt.Sprintf("%s %s: %s %s:%d %s", c.Input, c.Test, mk.Input, mk.Gaps, mk.Line, mk.Text))
	}
	slices.Sort(lines)
	return strings.Join(lines, "\n")
}
