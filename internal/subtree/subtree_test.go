package subtree

import (
	"errors"
	"os"
	"path/filepath"
	"slices"
	"strconv"
	"strings"
	"testing"
	"testing/fstest"
	"time"

	"github.com/sdboyer/hypercase/archive"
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

// declaredRegistry is a registry of the corpus root walkthrough/s that
// declares the corpus type sheet, with the perturbation looped, which the
// package owns where owns says so, and lists the suites and converters
// given, each as a registry records it.
func declaredRegistry(owns bool, suites, converters string) string {
	return `{"format": 23, "corpusRoot": "walkthrough/s", "testFiles": ["[^._]*_test.go"],
  "update": {"dir": ".", "command": "UPDATE=1 go test ./..."},
  "rootPackage": false, "codes": false, "positions": false, "issueLinks": [], "flaws": [], "properties": [],
  "types": [{"dir": "sheet", "description": "A sheet.", "type": {"spelling": "s.Sheet", "path": "example.com/s.Sheet"},
    "perturbations": [{"name": "looped", "description": "A1 refers to itself.", "gives": [], "keeps": [], "probe": false, "owned": ` + strconv.FormatBool(owns) + `}]}],
  "converters": [` + converters + `],
  "suites": [` + suites + `],
  "checks": []}
`
}

// TestReadDeclared: ReadDeclared merges an archive with the files of its
// cases that each package's update writes: of each suite and converter,
// a value converter's among them, the files in the harness directory of
// the package that owns it, a file converter's products included; and
// of each perturbation's variant, the inputs in the harness directory of
// the package that owns the perturbation. It leaves out a suite's via/,
// which no suite writes, a test's files in another package's harness
// directory, and the files of a variant the archive doesn't list and of a
// perturbation the corpus type doesn't.
func TestReadDeclared(t *testing.T) {
	sheet := `{"spelling": "s.Sheet", "path": "example.com/s.Sheet"}`
	parsed := `{"spelling": "s.Parsed", "path": "example.com/s.Parsed"}`
	copied := `{"spelling": "s.Copy", "path": "example.com/s.Copy"}`
	top := declaredRegistry(true,
		`{"name": "evaluate", "description": "Evaluates the sheet.", "consumes": `+parsed+`, "corpora": ["sheet"],
		  "paths": [{"corpus": "sheet", "converters": ["parse"]}], "probe": false, "outputs": [], "classifier": null}`,
		`{"name": "parse", "description": "Parses the sheet.", "input": `+sheet+`, "product": `+parsed+`, "owned": true, "file": false,
		  "corpora": ["sheet"], "paths": [{"corpus": "sheet", "converters": []}], "outputs": [], "productFiles": []},
		 {"name": "copy", "description": "Copies the sheet.", "input": `+sheet+`, "product": `+copied+`, "owned": true, "file": true,
		  "corpora": ["sheet"], "paths": [{"corpus": "sheet", "converters": []}], "outputs": [],
		  "productFiles": [{"pattern": "sheet/*", "description": "The copied files.", "inputs": "all"}]}`)
	other := declaredRegistry(false,
		`{"name": "count", "description": "Counts the sheet's entries.", "consumes": `+sheet+`, "corpora": ["sheet"],
		  "paths": [{"corpus": "sheet", "converters": []}], "probe": false, "outputs": [], "classifier": null}`, "")
	file := func(data string) *fstest.MapFile { return &fstest.MapFile{Data: []byte(data)} }
	const topDir, otherDir = "testdata/hypercase/go/walkthrough~s/sheet/a/", "testdata/hypercase/go/walkthrough~s~other/sheet/a/"
	fsys := fstest.MapFS{
		"walkthrough/s/x_test.go":                                 file("package s\n"),
		"walkthrough/s/other/x_test.go":                           file("package other\n"),
		"testdata/hypercase/go/walkthrough~s/registry.json":       file(top),
		"testdata/hypercase/go/walkthrough~s~other/registry.json": file(other),
		topDir + "out/evaluate/outcome":                           file("passed\n"),
		topDir + "out/parse/outcome":                              file("passed\n"),
		topDir + "out/copy/outcome":                               file("passed\n"),
		topDir + "via/copy/sheet/A1":                              file("1\n"),
		topDir + "via/evaluate/sheet/A1":                          file("1\n"),
		topDir + "perturbation/looped/in/sheet/A1":                file("=A1\n"),
		topDir + "perturbation/gone/in/sheet/A1":                  file("=A1\n"),
		topDir + "variant/gone/out/evaluate/outcome":              file("passed\n"),
		otherDir + "out/count/outcome":                            file("passed\n"),
		otherDir + "out/evaluate/outcome":                         file("failed\n"),
		otherDir + "perturbation/looped/in/sheet/A1":              file("=A1\n"),
	}
	c, err := root.ParseRepoDir("walkthrough/s")
	if err != nil {
		t.Fatal(err)
	}
	d, err := registry.ReadDeclared(fsys, c, false)
	if err != nil {
		t.Fatal(err)
	}
	m, err := ReadDeclared(fsys, d, "sheet", "a", archive.Parse([]byte("A sheet.\n-- in/sheet/A1 --\n1\n")))
	if err != nil {
		t.Fatal(err)
	}
	var got []string
	for _, s := range m.Sections {
		got = append(got, s.Name+" "+strings.TrimSuffix(string(s.Data), "\n"))
	}
	want := []string{
		"in/sheet/A1 1",
		"via/copy/go/sheet/A1 1",
		"out/copy/go/outcome passed",
		"out/count/go/outcome passed",
		"out/evaluate/go/outcome passed",
		"out/parse/go/outcome passed",
		"perturbation/looped/go/in/sheet/A1 =A1",
	}
	if !slices.Equal(got, want) {
		t.Errorf("ReadDeclared merged\n%s\nwant\n%s", strings.Join(got, "\n"), strings.Join(want, "\n"))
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
