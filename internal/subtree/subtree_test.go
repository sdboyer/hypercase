package subtree

import (
	"errors"
	"io/fs"
	"maps"
	"os"
	"path/filepath"
	"slices"
	"strings"
	"testing"
	"testing/fstest"
	"time"

	"github.com/sdboyer/hypercase/archive"
	"github.com/sdboyer/hypercase/internal/lang"
	"github.com/sdboyer/hypercase/internal/registry"
	"github.com/sdboyer/hypercase/internal/root"
)

// TestRead: the files of an archive's directory in a harness directory are
// its members' sections, named as the grammar names them in the harness
// directory's language; a file the layout has no place for is unknown,
// and a temp file is a temp file. An archive's directory that isn't there
// has no files.
func TestRead(t *testing.T) {
	const dir = "testdata/hypercase/rust/~"
	fsys := fstest.MapFS{
		dir + "/sheet/twice/out/evaluate/table.txt":                     {Data: []byte("A1 6")},
		dir + "/sheet/twice/via/parse/cells/A1":                         {Data: []byte("6\n")},
		dir + "/sheet/twice/variant/cycle/out/evaluate/error.txt":       {Data: []byte("cycle\n")},
		dir + "/sheet/twice/perturbation/looped/in/sheet/A1":            {Data: []byte("=A1\n")},
		dir + "/sheet/twice/perturbation/looped/declined":               {Data: []byte{0xff}},
		dir + "/sheet/twice/perturbation/looped/out/evaluate/error.txt": {Data: []byte("cycle\n")},
		dir + "/sheet/twice/notes.txt":                                  {Data: []byte("x\n")},
		dir + "/sheet/twice/in/sheet/A1":                                {Data: []byte("1\n")},
		dir + "/sheet/twice/out/evaluate/.hypercase-tmp-table.txt-123":  {Data: []byte("x\n")},
		dir + "/sheet/other/out/evaluate/table.txt":                     {Data: []byte("x\n")},
	}
	f, err := Read(fsys, dir, "rust", "sheet", "twice")
	if err != nil {
		t.Fatal(err)
	}
	var names []string
	for _, s := range f.Sections {
		names = append(names, s.Name)
	}
	want := []string{
		"out/evaluate/rust/table.txt",
		"perturbation/looped/rust/in/sheet/A1",
		"perturbation/looped/rust/out/evaluate/rust/error.txt",
		"variant/cycle/out/evaluate/rust/error.txt",
		"via/parse/rust/cells/A1",
	}
	if !slices.Equal(names, want) {
		t.Errorf("sections:\n%s\nwant:\n%s", strings.Join(names, "\n"), strings.Join(want, "\n"))
	}
	if string(f.Sections[0].Data) != "A1 6" {
		t.Errorf("the file reads %q, want its bytes", f.Sections[0].Data)
	}
	if want := []string{"in/sheet/A1", "notes.txt", "perturbation/looped/declined"}; !slices.Equal(f.Unknown, want) {
		t.Errorf("unknown: %v, want %v", f.Unknown, want)
	}
	if want := []string{"out/evaluate/.hypercase-tmp-table.txt-123"}; !slices.Equal(f.Temps, want) {
		t.Errorf("temps: %v, want %v", f.Temps, want)
	}
	none, err := Read(fsys, dir, "rust", "sheet", "gone")
	if err != nil || len(none.Sections)+len(none.Unknown)+len(none.Temps) > 0 {
		t.Errorf("an archive's directory that isn't there reads as %+v, %v; want no files", none, err)
	}
}

// TestReadUnportable: a file whose path below the archive's directory a
// checkout can't keep, as archive.Unportable judges it, is unknown, with
// why: one Unportable refuses alone, and one that differs only in case
// from a file before it, or whose directory does. A disk that keeps case
// can have such files, though no update writes them.
func TestReadUnportable(t *testing.T) {
	const dir = "testdata/hypercase/go/~"
	fsys := fstest.MapFS{
		dir + "/sheet/twice/out/evaluate/table.txt":  {Data: []byte("A1 6\n")},
		dir + "/sheet/twice/out/evaluate/con.txt":    {Data: []byte("x\n")},
		dir + "/sheet/twice/out/evaluate/.git/x":     {Data: []byte("x\n")},
		dir + "/sheet/twice/out/evaluate/Values.txt": {Data: []byte("x\n")},
		dir + "/sheet/twice/out/evaluate/values.txt": {Data: []byte("x\n")},
		dir + "/sheet/twice/via/parse/Sheet/A1":      {Data: []byte("6\n")},
		dir + "/sheet/twice/via/parse/sheet/A1":      {Data: []byte("6\n")},
		dir + "/sheet/twice/via/parse/sheet/B1":      {Data: []byte("7\n")},
	}
	f, err := Read(fsys, dir, "go", "sheet", "twice")
	if err != nil {
		t.Fatal(err)
	}
	var names []string
	for _, s := range f.Sections {
		names = append(names, s.Name)
	}
	if want := []string{"out/evaluate/go/Values.txt", "out/evaluate/go/table.txt", "via/parse/go/Sheet/A1"}; !slices.Equal(names, want) {
		t.Errorf("sections:\n%s\nwant:\n%s", strings.Join(names, "\n"), strings.Join(want, "\n"))
	}
	if want := []string{"out/evaluate/.git/x", "out/evaluate/con.txt", "out/evaluate/values.txt", "via/parse/sheet/A1", "via/parse/sheet/B1"}; !slices.Equal(f.Unknown, want) {
		t.Errorf("unknown: %v, want %v", f.Unknown, want)
	}
	want := map[string]string{
		"out/evaluate/.git/x":     `git commits no file whose path has an element named ".git"`,
		"out/evaluate/con.txt":    "a Go module can't have a file of that name: Windows reserves the name con",
		"out/evaluate/values.txt": "it differs from out/evaluate/Values.txt only in case, and a disk that ignores case keeps the two as one",
		"via/parse/sheet/A1":      "it differs from via/parse/Sheet only in case, and a disk that ignores case keeps the two as one",
		"via/parse/sheet/B1":      "it differs from via/parse/Sheet only in case, and a disk that ignores case keeps the two as one",
	}
	if !maps.Equal(f.Unportable, want) {
		t.Errorf("unportable: %q, want %q", f.Unportable, want)
	}
}

// TestReadLink: a symbolic link under an archive's directory fails the
// read, naming it.
func TestReadLink(t *testing.T) {
	const dir = "testdata/hypercase/go/~"
	fsys := fstest.MapFS{
		dir + "/sheet/twice/out/evaluate/table.txt": {Data: []byte("x\n"), Mode: os.ModeSymlink},
	}
	_, err := Read(fsys, dir, "go", "sheet", "twice")
	var le *LinkError
	if !errors.As(err, &le) || le.Path != dir+"/sheet/twice/out/evaluate/table.txt" {
		t.Errorf("Read gives %v, want a *LinkError naming the link", err)
	}
}

// TestReadLinkAbove: a symbolic link in place of the archive's directory,
// the corpus's directory or the harness directory fails the read, naming
// it, though what it leads to is a directory of files.
func TestReadLinkAbove(t *testing.T) {
	const dir = "testdata/hypercase/go/~"
	for _, link := range []string{dir + "/sheet/twice", dir + "/sheet", dir} {
		fsys := fstest.MapFS{
			"elsewhere/out/evaluate/table.txt":             {Data: []byte("x\n")},
			"elsewhere/twice/out/evaluate/table.txt":       {Data: []byte("x\n")},
			"elsewhere/sheet/twice/out/evaluate/table.txt": {Data: []byte("x\n")},
		}
		fsys[link] = &fstest.MapFile{Data: []byte(strings.Repeat("../", strings.Count(link, "/")) + "elsewhere"), Mode: os.ModeSymlink}
		_, err := Read(fsys, dir, "go", "sheet", "twice")
		var le *LinkError
		if !errors.As(err, &le) || le.Path != link {
			t.Errorf("with %s a link, Read gives %v, want a *LinkError naming it", link, err)
		}
	}
}

// TestMerge: the archive's sections and the harness directories' files
// merge into one archive with each section in its place, and a member two
// of them have is a *DuplicateError.
func TestMerge(t *testing.T) {
	a := archive.Parse([]byte("A sheet.\n-- in/sheet/A1 --\n6\n-- variant/cycle/about --\nA cycle.\n-- variant/cycle/in/sheet/A1 --\n=A1\n"))
	goFiles := []archive.Section{{Name: "variant/cycle/out/evaluate/go/error.txt", Data: []byte("cycle\n")}, {Name: "out/evaluate/go/table.txt", Data: []byte("A1 6\n")}}
	rustFiles := []archive.Section{{Name: "out/evaluate/rust/table.txt", Data: []byte("A1 6\n")}}
	m, err := Merge(a, goFiles, rustFiles)
	if err != nil {
		t.Fatal(err)
	}
	want := "A sheet.\n-- in/sheet/A1 --\n6\n-- out/evaluate/go/table.txt --\nA1 6\n-- out/evaluate/rust/table.txt --\nA1 6\n-- variant/cycle/about --\nA cycle.\n-- variant/cycle/in/sheet/A1 --\n=A1\n-- variant/cycle/out/evaluate/go/error.txt --\ncycle\n"
	if got := string(m.Format()); got != want {
		t.Errorf("merged:\n%s\nwant:\n%s", got, want)
	}
	if len(a.Sections) != 3 {
		t.Errorf("Merge changed the archive it was given: %d sections", len(a.Sections))
	}
	_, err = Merge(a, goFiles, goFiles[:1])
	var de *DuplicateError
	if !errors.As(err, &de) || de.Name != "variant/cycle/out/evaluate/go/error.txt" {
		t.Errorf("Merge of a member twice gives %v, want a *DuplicateError naming it", err)
	}
}

// TestReadDeclared: ReadDeclared merges the archive with the files of the
// archive's directory that each package's update writes, by the
// registries: a case's files in the harness directory of the package that
// owns its test, a suite, a file converter or a value converter, whose
// via/ only a file converter's has, of the base and of each of the
// archive's hand-written variants; and a perturbation's variant's input in
// the harness directory of the package that owns the perturbation, whose
// cases' files are their tests' owners'. It leaves out, by their paths
// from the top, every other file of the archive's directory in each
// harness directory, a file the layout has no place for and a temp file
// among them, and every file of the archive's directory of a corpus no
// registry declares.
func TestReadDeclared(t *testing.T) {
	sheet := registry.TypeName{Spelling: "a.Sheet", Path: "a.Sheet"}
	parsed := registry.TypeName{Spelling: "a.Parsed", Path: "a.Parsed"}
	over := []string{"sheet"}
	top := &registry.Registry{
		Format: registry.Format,
		Types:  []registry.Type{{Dir: "sheet", Description: "A sheet.", Type: sheet, Perturbations: []registry.Perturbation{{Name: "looped", Description: "Loops.", Owned: true}}}},
		Converters: []registry.Converter{
			{Name: "parse", Description: "Parses.", Input: sheet, Product: parsed, Owned: true, Corpora: over, Paths: []registry.Path{{Corpus: "sheet"}}},
			{Name: "copy", Description: "Copies.", Input: sheet, Product: sheet, Owned: true, File: true, Corpora: over, Paths: []registry.Path{{Corpus: "sheet"}}},
		},
		Suites: []registry.Suite{{Name: "evaluate", Description: "Evaluates.", Consumes: parsed, Corpora: over, Paths: []registry.Path{{Corpus: "sheet", Converters: []string{"parse"}}}, Probe: new(false)}},
	}
	b := &registry.Registry{
		Format: registry.Format,
		Types:  []registry.Type{{Dir: "sheet", Description: "A sheet.", Type: sheet, Perturbations: []registry.Perturbation{{Name: "looped", Description: "Loops."}}}},
		Suites: []registry.Suite{{Name: "calc", Description: "Runs calc.", Consumes: sheet, Corpora: over, Paths: []registry.Path{{Corpus: "sheet"}}, Probe: new(false)}},
	}
	var regs []registry.Reg
	for dir, g := range map[string]*registry.Registry{".": top, "b": b} {
		pkg, err := root.ParsePackage(dir)
		if err != nil {
			t.Fatal(err)
		}
		regs = append(regs, registry.Reg{Lang: lang.Go, Dir: pkg, Package: root.HarnessOf(root.TopDir(), pkg), Registry: g})
	}
	slices.SortFunc(regs, func(x, y registry.Reg) int { return strings.Compare(x.Dir.Dir(), y.Dir.Dir()) })
	d, err := registry.Declare(&registry.Set{Regs: regs})
	if err != nil {
		t.Fatal(err)
	}
	const tp, bp = "testdata/hypercase/go/~/", "testdata/hypercase/go/b/"
	fsys := fstest.MapFS{}
	for _, p := range []string{
		tp + "sheet/x/out/evaluate/values.txt",
		tp + "sheet/x/out/parse/error.txt",
		tp + "sheet/x/out/copy/outcome",
		tp + "sheet/x/via/copy/sheet/A1",
		tp + "sheet/x/via/parse/sheet/A1",
		tp + "sheet/x/via/evaluate/sheet/A1",
		tp + "sheet/x/variant/v/out/evaluate/values.txt",
		tp + "sheet/x/variant/gone/out/evaluate/values.txt",
		tp + "sheet/x/perturbation/looped/in/sheet/A1",
		tp + "sheet/x/perturbation/looped/out/evaluate/values.txt",
		tp + "sheet/x/out/calc/outcome",
		tp + "sheet/x/notes.txt",
		tp + "sheet/x/out/evaluate/.hypercase-tmp-values.txt-1",
		tp + "sheet/y/out/evaluate/values.txt",
		tp + "nope/x/out/evaluate/values.txt",
		tp + "checks/codes.txt",
		bp + "sheet/x/out/calc/outcome",
		bp + "sheet/x/out/evaluate/values.txt",
		bp + "sheet/x/perturbation/looped/in/sheet/A1",
		bp + "sheet/x/perturbation/looped/out/calc/outcome",
	} {
		fsys[p] = &fstest.MapFile{Data: []byte("x\n")}
	}
	a := archive.Parse([]byte("A sheet.\n-- in/sheet/A1 --\n1\n-- variant/v/about --\nA variant.\n-- variant/v/in/sheet/A1 --\n2\n"))
	m, left, err := ReadDeclared(fsys, d, "sheet", "x", a)
	if err != nil {
		t.Fatal(err)
	}
	var names []string
	for _, s := range m.Sections {
		names = append(names, s.Name)
	}
	want := []string{
		"in/sheet/A1",
		"via/copy/go/sheet/A1",
		"out/calc/go/outcome",
		"out/copy/go/outcome",
		"out/evaluate/go/values.txt",
		"out/parse/go/error.txt",
		"variant/v/about",
		"variant/v/in/sheet/A1",
		"variant/v/out/evaluate/go/values.txt",
		"perturbation/looped/go/in/sheet/A1",
		"perturbation/looped/go/out/calc/go/outcome",
		"perturbation/looped/go/out/evaluate/go/values.txt",
	}
	if !slices.Equal(names, want) {
		t.Errorf("merged sections:\n%s\nwant:\n%s", strings.Join(names, "\n"), strings.Join(want, "\n"))
	}
	wantLeft := []string{
		bp + "sheet/x/out/evaluate/values.txt",
		bp + "sheet/x/perturbation/looped/in/sheet/A1",
		tp + "sheet/x/notes.txt",
		tp + "sheet/x/out/calc/outcome",
		tp + "sheet/x/out/evaluate/.hypercase-tmp-values.txt-1",
		tp + "sheet/x/variant/gone/out/evaluate/values.txt",
		tp + "sheet/x/via/evaluate/sheet/A1",
		tp + "sheet/x/via/parse/sheet/A1",
	}
	if !slices.Equal(left, wantLeft) {
		t.Errorf("left out:\n%s\nwant:\n%s", strings.Join(left, "\n"), strings.Join(wantLeft, "\n"))
	}
	m, left, err = ReadDeclared(fsys, d, "nope", "x", a)
	if err != nil {
		t.Fatal(err)
	}
	if len(m.Sections) != len(a.Sections) || !slices.Equal(left, []string{tp + "nope/x/out/evaluate/values.txt"}) {
		t.Errorf("for a corpus no registry declares, ReadDeclared merges %d sections and leaves out %q; want the archive's %d and every file", len(m.Sections), left, len(a.Sections))
	}
}

// TestWrite: Write writes each file whose bytes differ, leaves each that
// is as it would write it, removes what it is told to, and then each
// directory it emptied, up to the archive's directory, and none above.
func TestWrite(t *testing.T) {
	top := t.TempDir()
	dir := filepath.Join(top, "sheet", "twice")
	if err := Write(dir, map[string][]byte{"out/evaluate/table.txt": []byte("A1 6"), "out/evaluate/inputs": []byte("x\n"), "via/parse/cells/A1": []byte("6\n")}, nil); err != nil {
		t.Fatal(err)
	}
	same := filepath.Join(dir, "out", "evaluate", "inputs")
	old := time.Now().Add(-time.Hour)
	if err := os.Chtimes(same, old, old); err != nil {
		t.Fatal(err)
	}
	if err := Write(dir, map[string][]byte{"out/evaluate/inputs": []byte("x\n"), "out/evaluate/table.txt": []byte("A1 7\n")}, []string{"via/parse/cells/A1", "via/parse/cells/gone"}); err != nil {
		t.Fatal(err)
	}
	if fi, err := os.Stat(same); err != nil || !fi.ModTime().Equal(old) {
		t.Errorf("Write rewrote a file whose bytes were the same")
	}
	if data, err := os.ReadFile(filepath.Join(dir, "out", "evaluate", "table.txt")); err != nil || string(data) != "A1 7\n" {
		t.Errorf("table.txt is %q, %v; want A1 7", data, err)
	}
	if _, err := os.Stat(filepath.Join(dir, "via")); !errors.Is(err, os.ErrNotExist) {
		t.Errorf("Write left via/, which it emptied: %v", err)
	}
	if err := Write(dir, nil, []string{"out/evaluate/table.txt", "out/evaluate/inputs"}); err != nil {
		t.Fatal(err)
	}
	if _, err := os.Stat(dir); !errors.Is(err, os.ErrNotExist) {
		t.Errorf("Write left the archive's directory, which it emptied: %v", err)
	}
	if _, err := os.Stat(filepath.Join(top, "sheet")); err != nil {
		t.Errorf("Write removed the corpus's directory, above the archive's: %v", err)
	}
}

// TestWriteFileAndDirectory: Write puts a file in the place of a directory
// whose last file it removes, and a directory in the place of a file it
// removes, as an update does where a case's file becomes a directory, or
// the reverse.
func TestWriteFileAndDirectory(t *testing.T) {
	for _, c := range []struct{ name, was, now string }{
		{"a file becomes a directory", "out/evaluate/table", "out/evaluate/table/a1.txt"},
		{"a directory becomes a file", "out/evaluate/table/a1.txt", "out/evaluate/table"},
	} {
		t.Run(c.name, func(t *testing.T) {
			dir := filepath.Join(t.TempDir(), "sheet", "twice")
			if err := Write(dir, map[string][]byte{c.was: []byte("A1 6\n"), "out/evaluate/outcome": []byte("passed\n")}, nil); err != nil {
				t.Fatal(err)
			}
			if err := Write(dir, map[string][]byte{c.now: []byte("A1 7\n"), "out/evaluate/outcome": []byte("passed\n")}, []string{c.was}); err != nil {
				t.Fatal(err)
			}
			want := map[string]string{c.now: "A1 7\n", "out/evaluate/outcome": "passed\n"}
			if got := filesIn(t, dir); !maps.Equal(got, want) {
				t.Errorf("the archive's directory has %q; want %q", got, want)
			}
		})
	}
}

// TestWriteRenameInCase: Write leaves a file whose name it changes only in
// case under its new name, with the bytes it writes, whether they are the
// old file's or not. On a disk that ignores case, such as macOS's, the old
// file is the new name's: a write that compared the new name with it, and
// then removed the old name, would remove the file. Linux's disks keep
// case, so this fails only on a disk that ignores it.
func TestWriteRenameInCase(t *testing.T) {
	for _, now := range []string{"A1 6\n", "A1 7\n"} {
		t.Run(strings.TrimSpace(now), func(t *testing.T) {
			dir := filepath.Join(t.TempDir(), "sheet", "twice")
			if err := Write(dir, map[string][]byte{"out/evaluate/values.txt": []byte("A1 6\n")}, nil); err != nil {
				t.Fatal(err)
			}
			if err := Write(dir, map[string][]byte{"out/evaluate/Values.txt": []byte(now)}, []string{"out/evaluate/values.txt"}); err != nil {
				t.Fatal(err)
			}
			want := map[string]string{"out/evaluate/Values.txt": now}
			if got := filesIn(t, dir); !maps.Equal(got, want) {
				t.Errorf("the archive's directory has %q; want %q", got, want)
			}
		})
	}
}

// filesIn returns the files below dir, by their slash paths below it, as
// the names its directories list them by, with their bytes.
func filesIn(t *testing.T, dir string) map[string]string {
	t.Helper()
	files := map[string]string{}
	err := filepath.WalkDir(dir, func(p string, d fs.DirEntry, err error) error {
		if err != nil || d.IsDir() {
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
