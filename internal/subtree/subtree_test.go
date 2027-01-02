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
	"github.com/sdboyer/hypercase/internal/conflict"
	"github.com/sdboyer/hypercase/internal/lang"
	"github.com/sdboyer/hypercase/internal/registry"
	"github.com/sdboyer/hypercase/internal/root"
)

// packed returns the packed file of members, by name, as a file of an
// fstest.MapFS.
func packed(t *testing.T, members map[string]string) *fstest.MapFile {
	t.Helper()
	m := map[string][]byte{}
	for n, data := range members {
		m[n] = []byte(data)
	}
	data, err := Pack(m)
	if err != nil {
		t.Fatal(err)
	}
	return &fstest.MapFile{Data: data}
}

// TestRead: the members of an archive's packed file in a harness directory
// are its sections, named as the grammar names them in the harness
// directory's language, whatever their names a disk could keep; a member
// the layout has no place for is unknown. An archive with no packed file
// has no members.
func TestRead(t *testing.T) {
	const dir = "testdata/hypercase/rust/_top"
	fsys := fstest.MapFS{
		dir + "/sheet/twice.hypercase": packed(t, map[string]string{
			"out/evaluate/table.txt":                     "A1 6",
			"out/evaluate/Values.txt":                    "X\n",
			"out/evaluate/values.txt":                    "x\n",
			"out/evaluate/a:b":                           "x\n",
			"out/evaluate/.hypercase-tmp-table.txt-123":  "x\n",
			"via/parse/cells/A1":                         "6\n",
			"variant/cycle/out/evaluate/error.txt":       "cycle\n",
			"perturbation/looped/in/sheet/A1":            "=A1\n",
			"perturbation/looped/declined":               "\xff",
			"perturbation/looped/out/evaluate/error.txt": "cycle\n",
			"notes.txt":   "x\n",
			"in/sheet/A1": "1\n",
		}),
		dir + "/sheet/other.hypercase": packed(t, map[string]string{"out/evaluate/table.txt": "x\n"}),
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
		"out/evaluate/rust/.hypercase-tmp-table.txt-123",
		"out/evaluate/rust/Values.txt",
		"out/evaluate/rust/a:b",
		"out/evaluate/rust/table.txt",
		"out/evaluate/rust/values.txt",
		"perturbation/looped/rust/in/sheet/A1",
		"perturbation/looped/rust/out/evaluate/rust/error.txt",
		"variant/cycle/out/evaluate/rust/error.txt",
		"via/parse/rust/cells/A1",
	}
	if !slices.Equal(names, want) {
		t.Errorf("sections:\n%s\nwant:\n%s", strings.Join(names, "\n"), strings.Join(want, "\n"))
	}
	if string(f.Sections[3].Data) != "A1 6" {
		t.Errorf("the member reads %q, want its bytes", f.Sections[3].Data)
	}
	if want := []string{"in/sheet/A1", "notes.txt", "perturbation/looped/declined"}; !slices.Equal(f.Unknown, want) {
		t.Errorf("unknown: %v, want %v", f.Unknown, want)
	}
	none, err := Read(fsys, dir, "rust", "sheet", "gone")
	if err != nil || len(none.Sections)+len(none.Unknown) > 0 {
		t.Errorf("an archive with no packed file reads as %+v, %v; want no members", none, err)
	}
}

// TestReadRefused: a packed file Unpack refuses fails the read with a
// *FormatError that names it and the byte offset, one with git's conflict
// markers with a *conflict.Error that names it, the byte and how to end
// the conflict, and a packed file that is a directory fails it, naming it.
// A plain file on disk where the corpus's directory or the harness
// directory would be fails it with a *NotDirError that names it, though
// the system's lstat of the packed file below it fails as no directory.
func TestReadRefused(t *testing.T) {
	const dir = "testdata/hypercase/go/_top"
	fsys := fstest.MapFS{dir + "/sheet/twice.hypercase": {Data: []byte("== out/evaluate/outcome 9 ==\npassed\n")}}
	_, err := Read(fsys, dir, "go", "sheet", "twice")
	var fe *FormatError
	if !errors.As(err, &fe) || fe.Path != dir+"/sheet/twice.hypercase" || fe.Offset != 0 {
		t.Errorf("Read gives %v, want a *FormatError naming the file at byte 0", err)
	}
	fsys = fstest.MapFS{dir + "/sheet/twice.hypercase": {Data: []byte("== out/evaluate/outcome 7 ==\n<<<<<<< HEAD\npassed\n=======\nfailed\n>>>>>>> main\n\n")}}
	_, err = Read(fsys, dir, "go", "sheet", "twice")
	if want := dir + "/sheet/twice.hypercase has git's conflict markers at byte 29. " + conflict.Procedure; err == nil || err.Error() != want {
		t.Errorf("Read of a packed file with conflict markers gives %v, want %q", err, want)
	}
	fsys = fstest.MapFS{dir + "/sheet/twice.hypercase/out/evaluate/outcome": {Data: []byte("passed\n")}}
	if _, err := Read(fsys, dir, "go", "sheet", "twice"); err == nil || !strings.Contains(err.Error(), dir+"/sheet/twice.hypercase is no file") {
		t.Errorf("Read of a directory gives %v, want an error naming it", err)
	}
	for _, tt := range []struct {
		file string
		want string
	}{
		{dir + "/sheet", dir + "/sheet is no directory, and a harness directory has a directory for each corpus, of its archives' packed files"},
		{dir, dir + " is no directory, and a package's harness directory is one"},
	} {
		top := t.TempDir()
		p := filepath.Join(top, filepath.FromSlash(tt.file))
		if err := os.MkdirAll(filepath.Dir(p), 0o755); err != nil {
			t.Fatal(err)
		}
		if err := os.WriteFile(p, []byte("passed\n"), 0o644); err != nil {
			t.Fatal(err)
		}
		_, err := Read(os.DirFS(top), dir, "go", "sheet", "twice")
		if ne := (*NotDirError)(nil); !errors.As(err, &ne) || err.Error() != tt.want {
			t.Errorf("with a file at %s, Read gives %v, want a *NotDirError:\n%s", tt.file, err, tt.want)
		}
	}
}

// TestReadLink: a symbolic link in place of the packed file, the corpus's
// directory or the harness directory fails the read, naming it, though
// what it leads to is a packed file or a directory of them.
func TestReadLink(t *testing.T) {
	const dir = "testdata/hypercase/go/_top"
	for _, link := range []string{dir + "/sheet/twice.hypercase", dir + "/sheet", dir} {
		fsys := fstest.MapFS{
			"elsewhere.hypercase":             packed(t, map[string]string{"out/evaluate/outcome": "passed\n"}),
			"elsewhere/twice.hypercase":       packed(t, map[string]string{"out/evaluate/outcome": "passed\n"}),
			"elsewhere/sheet/twice.hypercase": packed(t, map[string]string{"out/evaluate/outcome": "passed\n"}),
		}
		target := strings.Repeat("../", strings.Count(link, "/")) + "elsewhere"
		if strings.HasSuffix(link, Ext) {
			target += Ext
		}
		fsys[link] = &fstest.MapFile{Data: []byte(target), Mode: os.ModeSymlink}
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

// TestReadDeclared: ReadDeclared merges the archive with the members of
// the archive's packed files that each package's update writes, by the
// registries: a hypercase's files in the harness directory of the package that
// owns its test, a suite, a file morphism or a value morphism, whose
// via/ only a file morphism's has, of the base and of each of the
// archive's hand-written variants; and a perturbation's variant's input in
// the harness directory of the package that owns the perturbation, whose
// hypercases' files are their tests' owners'. It leaves out, by their packed
// files' paths from the top and their names, every other member of the
// archive's packed file in each harness directory, a member the layout has
// no place for among them, and every member of the archive's packed file
// of a corpus no registry declares.
func TestReadDeclared(t *testing.T) {
	sheet := registry.TypeName{Spelling: "a.Sheet", Path: "a.Sheet"}
	parsed := registry.TypeName{Spelling: "a.Parsed", Path: "a.Parsed"}
	over := []string{"sheet"}
	top := &registry.Registry{
		Version: registry.Version,
		Formats: []registry.Format{{Dir: "sheet", Description: "A sheet.", Type: sheet, Perturbations: []registry.Perturbation{{Name: "looped", Description: "Loops.", Owned: true}}}},
		Morphisms: []registry.Morphism{
			{Name: "parse", Description: "Parses.", Input: sheet, Product: parsed, Owned: true, Corpora: over, Paths: []registry.Path{{Corpus: "sheet"}}},
			{Name: "copy", Description: "Copies.", Input: sheet, Product: sheet, Owned: true, File: true, Corpora: over, Paths: []registry.Path{{Corpus: "sheet"}}},
		},
		Suites: []registry.Suite{{Name: "evaluate", Description: "Evaluates.", Consumes: parsed, Corpora: over, Paths: []registry.Path{{Corpus: "sheet", Morphisms: []string{"parse"}}}, Probe: new(false)}},
	}
	b := &registry.Registry{
		Version: registry.Version,
		Formats: []registry.Format{{Dir: "sheet", Description: "A sheet.", Type: sheet, Perturbations: []registry.Perturbation{{Name: "looped", Description: "Loops."}}}},
		Suites:  []registry.Suite{{Name: "calc", Description: "Runs calc.", Consumes: sheet, Corpora: over, Paths: []registry.Path{{Corpus: "sheet"}}, Probe: new(false)}},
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
	const tp, bp = "testdata/hypercase/go/_top/", "testdata/hypercase/go/b/"
	fsys := fstest.MapFS{
		tp + "sheet/x.hypercase": packed(t, map[string]string{
			"out/evaluate/values.txt":                     "x\n",
			"out/parse/error.txt":                         "x\n",
			"out/copy/outcome":                            "x\n",
			"via/copy/sheet/A1":                           "x\n",
			"via/parse/sheet/A1":                          "x\n",
			"via/evaluate/sheet/A1":                       "x\n",
			"variant/v/out/evaluate/values.txt":           "x\n",
			"variant/gone/out/evaluate/values.txt":        "x\n",
			"perturbation/looped/in/sheet/A1":             "x\n",
			"perturbation/looped/out/evaluate/values.txt": "x\n",
			"out/calc/outcome":                            "x\n",
			"notes.txt":                                   "x\n",
		}),
		tp + "sheet/y.hypercase": packed(t, map[string]string{"out/evaluate/values.txt": "x\n"}),
		tp + "nope/x.hypercase":  packed(t, map[string]string{"out/evaluate/values.txt": "x\n"}),
		tp + "checks/codes.txt":  {Data: []byte("x\n")},
		bp + "sheet/x.hypercase": packed(t, map[string]string{
			"out/calc/outcome":                     "x\n",
			"out/evaluate/values.txt":              "x\n",
			"perturbation/looped/in/sheet/A1":      "x\n",
			"perturbation/looped/out/calc/outcome": "x\n",
		}),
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
		tp + "sheet/x.hypercase/notes.txt",
		tp + "sheet/x.hypercase/out/calc/outcome",
		tp + "sheet/x.hypercase/variant/gone/out/evaluate/values.txt",
		tp + "sheet/x.hypercase/via/evaluate/sheet/A1",
		tp + "sheet/x.hypercase/via/parse/sheet/A1",
		bp + "sheet/x.hypercase/out/evaluate/values.txt",
		bp + "sheet/x.hypercase/perturbation/looped/in/sheet/A1",
	}
	if !slices.Equal(left, wantLeft) {
		t.Errorf("left out:\n%s\nwant:\n%s", strings.Join(left, "\n"), strings.Join(wantLeft, "\n"))
	}
	m, left, err = ReadDeclared(fsys, d, "nope", "x", a)
	if err != nil {
		t.Fatal(err)
	}
	if len(m.Sections) != len(a.Sections) || !slices.Equal(left, []string{tp + "nope/x.hypercase/out/evaluate/values.txt"}) {
		t.Errorf("for a corpus no registry declares, ReadDeclared merges %d sections and leaves out %q; want the archive's %d and every member", len(m.Sections), left, len(a.Sections))
	}
}

// TestRewrite: Rewrite writes the packed file where its bytes change, and
// leaves it where they don't; keeps each member edit leaves, the layout's
// or not; and removes the file, and the corpus's directory it empties,
// once no member is left, and nothing above.
func TestRewrite(t *testing.T) {
	top := t.TempDir()
	file := filepath.Join(top, "sheet", "twice"+Ext)
	set := func(members map[string]string, remove ...string) func(map[string][]byte) {
		return func(m map[string][]byte) {
			for _, n := range remove {
				delete(m, n)
			}
			for n, data := range members {
				m[n] = []byte(data)
			}
		}
	}
	if err := Rewrite(file, set(map[string]string{"out/evaluate/table.txt": "A1 6", "out/evaluate/inputs": "x\n", "notes.txt": "a person's\n"})); err != nil {
		t.Fatal(err)
	}
	old := time.Now().Add(-time.Hour)
	if err := os.Chtimes(file, old, old); err != nil {
		t.Fatal(err)
	}
	if err := Rewrite(file, set(map[string]string{"out/evaluate/inputs": "x\n"})); err != nil {
		t.Fatal(err)
	}
	if fi, err := os.Stat(file); err != nil || !fi.ModTime().Equal(old) {
		t.Errorf("Rewrite wrote a packed file whose bytes were the same")
	}
	if err := Rewrite(file, set(map[string]string{"out/evaluate/table.txt": "A1 7\n"}, "out/evaluate/inputs", "out/evaluate/gone")); err != nil {
		t.Fatal(err)
	}
	want := map[string]string{"sheet/twice.hypercase": "== notes.txt 11 ==\na person's\n\n== out/evaluate/table.txt 5 ==\nA1 7\n\n"}
	if got := filesIn(t, top); !maps.Equal(got, want) {
		t.Errorf("the harness directory has %q; want %q", got, want)
	}
	if err := Rewrite(file, set(nil, "out/evaluate/table.txt", "notes.txt")); err != nil {
		t.Fatal(err)
	}
	if _, err := os.Stat(filepath.Join(top, "sheet")); !errors.Is(err, os.ErrNotExist) {
		t.Errorf("Rewrite left the corpus's directory, which it emptied: %v", err)
	}
	if _, err := os.Stat(top); err != nil {
		t.Errorf("Rewrite removed the harness directory, above the corpus's: %v", err)
	}
	if err := Rewrite(file, set(nil, "out/evaluate/table.txt")); err != nil {
		t.Errorf("Rewrite of no members, with no packed file, gives %v", err)
	}
}

// TestRewriteRefused: Rewrite of a packed file Unpack refuses fails with a
// *FormatError naming it, and leaves it as it was.
func TestRewriteRefused(t *testing.T) {
	file := filepath.Join(t.TempDir(), "sheet", "twice"+Ext)
	const bad = "== out/evaluate/outcome 9 ==\npassed\n"
	if err := os.MkdirAll(filepath.Dir(file), 0o755); err != nil {
		t.Fatal(err)
	}
	if err := os.WriteFile(file, []byte(bad), 0o644); err != nil {
		t.Fatal(err)
	}
	err := Rewrite(file, func(m map[string][]byte) { m["out/evaluate/outcome"] = []byte("passed\n") })
	var fe *FormatError
	if !errors.As(err, &fe) || fe.Path != filepath.ToSlash(file) {
		t.Errorf("Rewrite gives %v, want a *FormatError naming the file", err)
	}
	if data, err := os.ReadFile(file); err != nil || string(data) != bad {
		t.Errorf("Rewrite left %q, %v; want the file as it was", data, err)
	}
}

// TestRewriteRoundTrip: what an update writes for an archive reads back as
// it wrote it, whatever the names of its members, as a disk would or
// wouldn't keep them as files: a member a whose name becomes a directory's,
// a/b, and back; values.txt replaced with Values.txt, a name that differs
// only in case; a name with a colon; and a name with a temp file's prefix.
// The packed file is the corpus directory's one entry after each.
func TestRewriteRoundTrip(t *testing.T) {
	for _, c := range []struct {
		name  string
		steps []map[string]string
	}{
		{"a file becomes a directory, and back", []map[string]string{
			{"out/evaluate/table": "A1 6\n", "out/evaluate/outcome": "passed\n"},
			{"out/evaluate/table/a1.txt": "A1 7\n", "out/evaluate/outcome": "passed\n"},
			{"out/evaluate/table": "A1 8\n", "out/evaluate/outcome": "passed\n"},
		}},
		{"a name changes only in case", []map[string]string{
			{"out/evaluate/values.txt": "A1 6\n"},
			{"out/evaluate/Values.txt": "A1 6\n"},
			{"out/evaluate/Values.txt": "A1 7\n", "out/evaluate/values.txt": "A1 6\n"},
		}},
		{"a name with a colon", []map[string]string{{"out/evaluate/a:b": "x\n"}}},
		{"a name with a temp file's prefix", []map[string]string{{"out/evaluate/.hypercase-tmp-x": "x\n"}}},
	} {
		t.Run(c.name, func(t *testing.T) {
			top := t.TempDir()
			const dir = "testdata/hypercase/go/_top"
			file := filepath.Join(top, filepath.FromSlash(dir), "sheet", "twice"+Ext)
			for i, step := range c.steps {
				err := Rewrite(file, func(m map[string][]byte) {
					clear(m)
					for n, data := range step {
						m[n] = []byte(data)
					}
				})
				if err != nil {
					t.Fatalf("step %d: %v", i, err)
				}
				f, err := Read(os.DirFS(top), dir, lang.Go, "sheet", "twice")
				if err != nil {
					t.Fatalf("step %d: %v", i, err)
				}
				got := map[string]string{}
				for _, s := range f.Sections {
					m, _ := archive.ParseMember(s.Name)
					got[m.HarnessPath()] = string(s.Data)
				}
				if !maps.Equal(got, step) || len(f.Unknown) > 0 {
					t.Errorf("step %d reads back as %q, unknown %q; want %q", i, got, f.Unknown, step)
				}
				entries, err := os.ReadDir(filepath.Dir(file))
				if err != nil || len(entries) != 1 {
					t.Errorf("step %d leaves %d entries in the corpus's directory, %v; want the packed file alone", i, len(entries), err)
				}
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
