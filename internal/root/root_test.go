package root

import (
	"encoding/json"
	"errors"
	"fmt"
	"os"
	"os/exec"
	"path/filepath"
	"slices"
	"strconv"
	"strings"
	"testing"
	"testing/fstest"
)

func TestModule(t *testing.T) {
	dir := t.TempDir()
	deep := filepath.Join(dir, "a", "b", "c")
	nested := filepath.Join(dir, "a", "nested", "d")
	for _, d := range []string{deep, nested, filepath.Join(dir, "a", "b", "go.mod")} {
		if err := os.MkdirAll(d, 0o755); err != nil {
			t.Fatal(err)
		}
	}
	for _, m := range []string{dir, filepath.Join(dir, "a", "nested")} {
		if err := os.WriteFile(filepath.Join(m, "go.mod"), []byte("module x\n"), 0o644); err != nil {
			t.Fatal(err)
		}
	}
	for _, tt := range []struct{ from, want string }{
		{deep, dir},
		{dir, dir},
		{nested, filepath.Join(dir, "a", "nested")},
	} {
		got, err := Module(tt.from)
		if err != nil {
			t.Fatal(err)
		}
		if got, _ := filepath.EvalSymlinks(got); got != mustEval(t, tt.want) {
			t.Errorf("Module(%s) = %s, want %s", tt.from, got, tt.want)
		}
	}
	if got := Rel(dir, filepath.Join(deep, "x.txtar")); got != "a/b/c/x.txtar" {
		t.Errorf("Rel = %s", got)
	}
	if _, err := Module(t.TempDir()); err == nil {
		t.Error("Module found a module root above a temp dir outside any module")
	}
}

// TestModuleAsGoFindsIt: Module finds the module root the go command
// finds, from a directory in a module nested in another, whatever the
// nested module's go.mod is: a file, a directory, a symbolic link to a
// file, one that names nothing, or one that names itself. Where go.mod
// can't be read as a file, both go on to the outer module, as the go
// command treats any error from it as no go.mod there. It skips where no
// go command can be run.
func TestModuleAsGoFindsIt(t *testing.T) {
	t.Parallel()
	goCmd, err := exec.LookPath("go")
	if err != nil {
		t.Skipf("no go command can be run: %v", err)
	}
	for _, tt := range []struct {
		name   string
		make   func(goMod string) error
		nested bool // whether the go command takes the nested module's directory as its root
	}{
		{"a file", func(p string) error { return os.WriteFile(p, []byte("module example.com/inner\n"), 0o644) }, true},
		{"a directory", func(p string) error { return os.Mkdir(p, 0o755) }, false},
		{"a link to a file", func(p string) error {
			if err := os.WriteFile(p+".real", []byte("module example.com/inner\n"), 0o644); err != nil {
				return err
			}
			return os.Symlink("go.mod.real", p)
		}, true},
		{"a link that names nothing", func(p string) error { return os.Symlink("none", p) }, false},
		{"a link that names itself", func(p string) error { return os.Symlink("go.mod", p) }, false},
	} {
		t.Run(tt.name, func(t *testing.T) {
			t.Parallel()
			outer := t.TempDir()
			inner := filepath.Join(outer, "inner")
			if err := os.Mkdir(inner, 0o755); err != nil {
				t.Fatal(err)
			}
			if err := os.WriteFile(filepath.Join(outer, "go.mod"), []byte("module example.com/outer\n"), 0o644); err != nil {
				t.Fatal(err)
			}
			if err := tt.make(filepath.Join(inner, "go.mod")); err != nil {
				t.Fatal(err)
			}
			cmd := exec.Command(goCmd, "env", "GOMOD")
			cmd.Dir = inner
			cmd.Env = append(os.Environ(), "GOENV=off", "GOFLAGS=", "GOWORK=off", "GO111MODULE=on")
			out, err := cmd.Output()
			if err != nil {
				t.Fatalf("go env GOMOD: %v", err)
			}
			goRoot := mustEval(t, filepath.Dir(strings.TrimSpace(string(out))))
			if want := mustEval(t, map[bool]string{true: inner, false: outer}[tt.nested]); goRoot != want {
				t.Fatalf("the go command finds the module root %s, and the test expects %s", goRoot, want)
			}
			got, err := Module(inner)
			if err != nil {
				t.Fatal(err)
			}
			if got := mustEval(t, got); got != goRoot {
				t.Errorf("Module = %s, and the go command finds %s", got, goRoot)
			}
		})
	}
}

// TestFindModule: a module root is a directory whose go.mod exists and is
// no directory, and a directory's module root is the nearest one from it
// upward. A tree with none above a directory gives none.
func TestFindModule(t *testing.T) {
	mod := &fstest.MapFile{Data: []byte("module x\n")}
	fsys := fstest.MapFS{
		"go.mod":            mod,
		"a/b/c/x.txt":       {},
		"a/n/go.mod":        mod,
		"a/n/d/x.txt":       {},
		"a/dir/go.mod/x":    {}, // a directory named go.mod
		"a/dir/e/x.txt":     {},
		"top/loose/x.txt":   {},
		"top/loose/go.modx": {},
	}
	for _, tt := range []struct{ dir, want string }{
		{".", "."},
		{"a/b/c", "."},
		{"a/n", "a/n"},
		{"a/n/d", "a/n"},
		{"a/dir/e", "."},
		{"a/dir", "."},
		{"top/loose", "."},
	} {
		if got, ok := FindModule(fsys, tt.dir); !ok || got != tt.want {
			t.Errorf("FindModule(%s) = %q, %v; want %q", tt.dir, got, ok, tt.want)
		}
	}
	delete(fsys, "go.mod")
	if got, ok := FindModule(fsys, "a/b/c"); ok {
		t.Errorf("FindModule with no go.mod above = %q, want none", got)
	}
}

// TestFindCorpusRoot: a corpus root is a directory whose
// testdata/hypercase/ is a directory, whatever language's registries are
// in it, and a directory's corpus root is the nearest one from it upward.
// A directory named hypercase anywhere else marks none, nor does a file
// at testdata/hypercase. A tree with none above a directory gives none.
func TestFindCorpusRoot(t *testing.T) {
	fsys := fstest.MapFS{
		"testdata/hypercase/go/..json":         {},
		"a/b/c/x.txt":                          {},
		"go/testdata/hypercase/rust/x.json":    {},
		"go/sheet/x.txt":                       {},
		"go/testdata/sheet/x.txtar":            {},
		"empty/testdata/hypercase/.keep":       {},
		"empty/p/x.txt":                        {},
		"file/testdata/hypercase":              {}, // a file, which marks no corpus root
		"file/p/x.txt":                         {},
		"named/hypercase/go/..json":            {}, // no testdata/ above it
		"named/p/x.txt":                        {},
		"deep/testdata/x/testdata/hypercase/x": {},
	}
	for _, tt := range []struct{ dir, want string }{
		{".", "."},
		{"a/b/c", "."},
		{"go", "go"},
		{"go/sheet", "go"},
		{"go/testdata/sheet", "go"},
		{"empty/p", "empty"},
		{"file/p", "."},
		{"named/p", "."},
		{"deep/testdata/x", "deep/testdata/x"},
	} {
		if got, ok := FindCorpusRoot(fsys, tt.dir); !ok || got != tt.want {
			t.Errorf("FindCorpusRoot(%s) = %q, %v; want %q", tt.dir, got, ok, tt.want)
		}
	}
	for _, d := range []string{".", "go", "empty", "deep/testdata/x"} {
		if !IsCorpusRoot(fsys, d) {
			t.Errorf("IsCorpusRoot(%s) = false, want true", d)
		}
	}
	for _, d := range []string{"a", "file", "named", "deep", "missing"} {
		if IsCorpusRoot(fsys, d) {
			t.Errorf("IsCorpusRoot(%s) = true, want false", d)
		}
	}
	delete(fsys, "testdata/hypercase/go/..json")
	if got, ok := FindCorpusRoot(fsys, "a/b/c"); ok {
		t.Errorf("FindCorpusRoot with no corpus root above = %q, want none", got)
	}
}

// TestCorpusRootOf: on disk, a directory's corpus root is the nearest one
// from it upward, as FindCorpusRoot finds it in a tree, and a directory
// with none above it has none.
func TestCorpusRootOf(t *testing.T) {
	dir := t.TempDir()
	for _, d := range []string{"testdata/hypercase/go", "a/b", "go/testdata/hypercase", "go/sheet"} {
		if err := os.MkdirAll(filepath.Join(dir, filepath.FromSlash(d)), 0o755); err != nil {
			t.Fatal(err)
		}
	}
	for _, tt := range []struct{ from, want string }{
		{"a/b", "."},
		{".", "."},
		{"go/sheet", "go"},
		{"go", "go"},
	} {
		got, ok, err := CorpusRootOf(filepath.Join(dir, filepath.FromSlash(tt.from)))
		if err != nil || !ok || mustEval(t, got) != mustEval(t, filepath.Join(dir, filepath.FromSlash(tt.want))) {
			t.Errorf("CorpusRootOf(%s) = %s, %v, %v; want %s", tt.from, got, ok, err, tt.want)
		}
	}
	if !IsCorpusRootDir(filepath.Join(dir, "go")) || IsCorpusRootDir(filepath.Join(dir, "a")) {
		t.Errorf("IsCorpusRootDir: got %v for go and %v for a; want true and false", IsCorpusRootDir(filepath.Join(dir, "go")), IsCorpusRootDir(filepath.Join(dir, "a")))
	}
	if got, ok, err := CorpusRootOf(t.TempDir()); ok || err != nil {
		t.Errorf("CorpusRootOf of a temp dir with no corpus root above it = %s, %v, %v; want none", got, ok, err)
	}
}

// TestRepoOnDisk: on disk, a directory is read from the top of its git
// repository, the nearest directory from it upward with a .git, a
// directory or a file, as git finds a working tree's top, and its path is
// from there. A directory in no repository is read from its volume's
// root, as OnDisk reads it.
func TestRepoOnDisk(t *testing.T) {
	dir := t.TempDir()
	for _, d := range []string{"r/.git", "r/a/b", "r/s/c"} {
		if err := os.MkdirAll(filepath.Join(dir, filepath.FromSlash(d)), 0o755); err != nil {
			t.Fatal(err)
		}
	}
	if err := os.WriteFile(filepath.Join(dir, "r", "s", ".git"), []byte("gitdir: ../.git/modules/s\n"), 0o644); err != nil {
		t.Fatal(err)
	}
	for _, tt := range []struct{ from, top, rel string }{
		{"r/a/b", "r", "a/b"},
		{"r", "r", "."},
		{"r/s/c", "r/s", "c"},
		{"r/s", "r/s", "."},
	} {
		top, rel, err := RepoOnDisk(filepath.Join(dir, filepath.FromSlash(tt.from)))
		if err != nil || mustEval(t, top) != mustEval(t, filepath.Join(dir, filepath.FromSlash(tt.top))) || rel != tt.rel {
			t.Errorf("RepoOnDisk(%s) = %s, %s, %v; want %s, %s", tt.from, top, rel, err, tt.top, tt.rel)
		}
	}
	none := t.TempDir()
	top, rel, err := RepoOnDisk(none)
	wantTop, wantRel, wantErr := OnDisk(none)
	if top != wantTop || rel != wantRel || err != nil || wantErr != nil {
		t.Errorf("RepoOnDisk of a temp dir in no repository = %s, %s, %v; want OnDisk's %s, %s, %v", top, rel, err, wantTop, wantRel, wantErr)
	}
}

// TestPackageOf: a Go run registers only in a package where go test ./...
// looks, whether or not it has Go files, and nowhere else: not below a
// directory named testdata or vendor, or one whose name starts with . or
// _, nor in a nested module. PackageOf refuses each of those, saying
// which directory go test ./... skips, and why.
func TestPackageOf(t *testing.T) {
	mod := &fstest.MapFile{Data: []byte("module x\n")}
	fsys := fstest.MapFS{
		"go.mod":          mod,
		"a/b/x_test.go":   {},
		"nested/go.mod":   mod,
		"dirmod/go.mod/x": {}, // a directory named go.mod makes no module
	}
	for _, d := range []string{".", "a", "a/b", "a/empty", "dirmod", "dirmod/go.mod"} {
		if p, err := PackageOf(fsys, d); err != nil || p.Dir() != d {
			t.Errorf("PackageOf(%s) = %q, %v; want it accepted", d, p.Dir(), err)
		}
	}
	for _, tt := range []struct{ dir, skip, why string }{
		{"testdata", "testdata", "it skips each directory named testdata"},
		{"testdata/c", "testdata", "it skips each directory named testdata"},
		{"vendor/v", "vendor", "it skips each directory named vendor"},
		{".hidden", ".hidden", "it skips each directory whose name starts with . or _"},
		{"_skip", "_skip", "it skips each directory whose name starts with . or _"},
		{"a/_x", "a/_x", "it skips each directory whose name starts with . or _"},
		{"nested", "nested", "it has a go.mod, so it is a module of its own"},
		{"nested/p", "nested", "it has a go.mod, so it is a module of its own"},
	} {
		_, err := PackageOf(fsys, tt.dir)
		var se *SkippedError
		if !errors.As(err, &se) || se.Dir != tt.dir || se.Skip != tt.skip || se.Why != tt.why {
			t.Errorf("PackageOf(%s) = %v; want it refused, as go test ./... skips %s: %s", tt.dir, err, tt.skip, tt.why)
		}
	}
	for _, bad := range []string{"", "/a", "a/", "../a"} {
		if _, err := PackageOf(fsys, bad); err == nil {
			t.Errorf("PackageOf(%q) accepted no slash path", bad)
		}
	}
}

// TestSkippedError: the refusal names the directory go test ./... skips,
// and the package's, when it is below that one.
func TestSkippedError(t *testing.T) {
	for _, tt := range []struct {
		e    SkippedError
		want string
	}{
		{SkippedError{Dir: "_x", Skip: "_x", Why: "it skips each directory whose name starts with . or _"}, "go test ./... skips _x: it skips each directory whose name starts with . or _"},
		{SkippedError{Dir: "testdata/p", Skip: "testdata", Why: "it skips each directory named testdata"}, "go test ./... skips testdata, and testdata/p below it: it skips each directory named testdata"},
	} {
		if got := tt.e.Error(); got != tt.want {
			t.Errorf("Error() = %q, want %q", got, tt.want)
		}
	}
}

// TestParseHarness: a harness is a clean slash path from its corpus root,
// which may start with .., and has no ~, and nothing else is, whether
// parsed or decoded. It encodes as its path, and reads back as itself. Its
// registry's file is named by its path, each / written ~, then .json, and
// the name reads back as the harness; a name that is no harness's file
// reads as none.
func TestParseHarness(t *testing.T) {
	for _, tt := range []struct {
		dir, file string
		up        int
	}{
		{".", "..json", 0},
		{"a", "a.json", 0},
		{"cmd/sheet", "cmd~sheet.json", 0},
		{"..", "...json", 1},
		{"../go", "..~go.json", 1},
		{"../../go/sheet", "..~..~go~sheet.json", 2},
		{"_x/.y/testdata", "_x~.y~testdata.json", 0},
		{"a.json", "a.json.json", 0},
	} {
		h, err := ParseHarness(tt.dir)
		if err != nil || h.Dir() != tt.dir || h.String() != tt.dir || h.Up() != tt.up {
			t.Errorf("ParseHarness(%q) = %q (up %d), %v; want it accepted, %d up", tt.dir, h.Dir(), h.Up(), err, tt.up)
		}
		data, err := json.Marshal(h)
		if err != nil || string(data) != strconv.Quote(tt.dir) {
			t.Errorf("the harness %s encodes as %s, %v", tt.dir, data, err)
		}
		var back Harness
		if err := json.Unmarshal(data, &back); err != nil || back != h {
			t.Errorf("the harness %s reads back as %q, %v", tt.dir, back.Dir(), err)
		}
		if got := h.File(); got != tt.file {
			t.Errorf("the harness %s's registry is named %s, want %s", tt.dir, got, tt.file)
		}
		if back, ok := HarnessOfFile(tt.file); !ok || back != h {
			t.Errorf("HarnessOfFile(%s) = %q, %v; want %s", tt.file, back.Dir(), ok, tt.dir)
		}
	}
	if RootHarness().Dir() != "." {
		t.Errorf("RootHarness() = %q, want .", RootHarness().Dir())
	}
	for _, s := range []string{"", "./a", "a/", "/a", "a//b", "a/../b", "a/..", "a/./b"} {
		want := fmt.Sprintf("%q is no clean slash path from the corpus root, such as cmd/sheet or ../go", s)
		if _, err := ParseHarness(s); err == nil || err.Error() != want {
			t.Errorf("ParseHarness(%q) = %v, want %s", s, err, want)
		}
		var h Harness
		if err := json.Unmarshal([]byte(strconv.Quote(s)), &h); err == nil || err.Error() != want {
			t.Errorf("decoding %q = %v, want %s", s, err, want)
		}
	}
	if _, err := ParseHarness("a~b/c"); err == nil || err.Error() != `"a~b/c" has a ~, which the name of a registry's file writes for each /` {
		t.Errorf("ParseHarness(a~b/c) = %v, want it refused for its ~", err)
	}
	for _, name := range []string{"a", "a.txt", ".json", "~a.json", "a~~b.json", "a~.json", "a~..~b.json", "..~.json", "README.md"} {
		if h, ok := HarnessOfFile(name); ok {
			t.Errorf("HarnessOfFile(%s) = %q, want none", name, h.Dir())
		}
	}
	if got, want := RootHarness().Findings(), "testdata/checks"; got != want {
		t.Errorf("the root harness's findings are in %s, want %s", got, want)
	}
	if h, _ := ParseHarness("../go"); h.Findings() != "../go/testdata/checks" {
		t.Errorf("the harness ../go's findings are in %s, want ../go/testdata/checks", h.Findings())
	}
}

// TestCompareHarness: harnesses are ordered by their paths, a name at a
// time, as a walk of the tree meets them.
func TestCompareHarness(t *testing.T) {
	var hs []Harness
	for _, s := range []string{"cmd-x", "cmd/sheet", "..", "cmd", ".", "../go", "a/b/c", "a/b"} {
		h, err := ParseHarness(s)
		if err != nil {
			t.Fatal(err)
		}
		hs = append(hs, h)
	}
	slices.SortFunc(hs, CompareHarness)
	var got []string
	for _, h := range hs {
		got = append(got, h.Dir())
	}
	if want := []string{".", "..", "../go", "a/b", "a/b/c", "cmd", "cmd/sheet", "cmd-x"}; !slices.Equal(got, want) {
		t.Errorf("sorted = %q, want %q", got, want)
	}
}

// TestPkgPaths: a package's testdata/ and findings directory, from the
// module root.
func TestPkgPaths(t *testing.T) {
	fsys := fstest.MapFS{"go.mod": {Data: []byte("module x\n")}}
	for _, tt := range []struct{ dir, testdata, findings string }{
		{".", "testdata", "testdata/checks"},
		{"a/b", "a/b/testdata", "a/b/testdata/checks"},
	} {
		p, err := PackageOf(fsys, tt.dir)
		if err != nil {
			t.Fatal(err)
		}
		if p.Testdata() != tt.testdata || p.Findings() != tt.findings {
			t.Errorf("the package %s: Testdata() = %s, Findings() = %s; want %s and %s", tt.dir, p.Testdata(), p.Findings(), tt.testdata, tt.findings)
		}
	}
}

// TestParseCorpusRoot: a corpus root is a clean slash path relative to
// the module root, which may start with .. for one outside the module, and
// nothing else is.
func TestParseCorpusRoot(t *testing.T) {
	for _, s := range []string{".", "sheets", "walkthrough/step05", "_x/.y/testdata", "..", "../sheets", "../../a/b"} {
		c, err := ParseCorpusRoot(s)
		if err != nil || c.String() != s {
			t.Errorf("ParseCorpusRoot(%q) = %q, %v; want it accepted", s, c, err)
		}
	}
	for _, s := range []string{"", "sheets/", "./sheets", "/sheets", "a//b", "a/./b", "a/../b", "a/.."} {
		want := `the corpus root "` + s + `" isn't a clean slash path relative to the module root, such as walkthrough/step05 or ..`
		if c, err := ParseCorpusRoot(s); err == nil || err.Error() != want {
			t.Errorf("ParseCorpusRoot(%q) = %q, %v; want it refused: %s", s, c, err, want)
		}
	}
	if ModuleRoot().String() != "." {
		t.Errorf("ModuleRoot() = %q, want .", ModuleRoot())
	}
	if (CorpusRoot{}) == ModuleRoot() {
		t.Error("the zero CorpusRoot is the module root, and should be none")
	}
}

// TestCorpusRootPaths: a corpus root's testdata/, lock, corpus
// directories, archives and registries, from the module root, a corpus's
// directory from the corpus root, and its lock and testdata/ on disk.
func TestCorpusRootPaths(t *testing.T) {
	for _, tt := range []struct{ root, testdata, lock, corpus, archive, registries string }{
		{".", "testdata", "testdata/.hypercase.lock", "testdata/sheet", "testdata/sheet/twice.txtar", "testdata/hypercase"},
		{"walkthrough/step05", "walkthrough/step05/testdata", "walkthrough/step05/testdata/.hypercase.lock", "walkthrough/step05/testdata/sheet", "walkthrough/step05/testdata/sheet/twice.txtar", "walkthrough/step05/testdata/hypercase"},
		{"..", "../testdata", "../testdata/.hypercase.lock", "../testdata/sheet", "../testdata/sheet/twice.txtar", "../testdata/hypercase"},
	} {
		c, err := ParseCorpusRoot(tt.root)
		if err != nil {
			t.Fatal(err)
		}
		want := [5]string{tt.testdata, tt.lock, tt.corpus, tt.archive, tt.registries}
		if got := [5]string{c.Testdata(), c.Lock(), c.Corpus("sheet"), c.Archive("sheet", "twice"), c.Registries()}; got != want {
			t.Errorf("the corpus root %s gives %q, want %q", tt.root, got, want)
		}
	}
	if got := Corpus("sheet"); got != "testdata/sheet" {
		t.Errorf("Corpus(sheet) = %s, want testdata/sheet", got)
	}
	dir := filepath.Join("x", "y")
	if got, want := LockIn(dir), filepath.Join("x", "y", "testdata", ".hypercase.lock"); got != want {
		t.Errorf("LockIn = %s, want %s", got, want)
	}
	if got, want := TestdataIn(dir), filepath.Join("x", "y", "testdata"); got != want {
		t.Errorf("TestdataIn = %s, want %s", got, want)
	}
}

// TestArchiveFile: an archive's file name is its name and .txtar, and a
// file's name gives an archive's name only where it ends in .txtar.
func TestArchiveFile(t *testing.T) {
	if got := ArchiveFile("twice"); got != "twice.txtar" {
		t.Errorf("ArchiveFile(twice) = %q, want twice.txtar", got)
	}
	for _, tt := range []struct {
		file, name string
		ok         bool
	}{
		{"twice.txtar", "twice", true},
		{"twice.txt", "twice.txt", false},
		{"twice.txtar.bak", "twice.txtar.bak", false},
		{"twice", "twice", false},
	} {
		if name, ok := ArchiveName(tt.file); name != tt.name || ok != tt.ok {
			t.Errorf("ArchiveName(%s) = %q, %v; want %q, %v", tt.file, name, ok, tt.name, tt.ok)
		}
	}
}

// TestNames: Go ignores a name that starts with . or _, and hypercase's
// directory in a package or a corpus root is testdata/, which a path
// relative to either is below or not.
func TestNames(t *testing.T) {
	for name, want := range map[string]bool{".x": true, "_x": true, "x": false, "x_": false, "x.go": false} {
		if Ignored(name) != want {
			t.Errorf("Ignored(%s) = %v, want %v", name, !want, want)
		}
	}
	if !IsTestdata("testdata") || IsTestdata("testdata2") {
		t.Error("IsTestdata is wrong")
	}
	for rel, want := range map[string]string{"testdata/sheet/x.txtar": "sheet/x.txtar", "testdata/": ""} {
		if got, ok := CutTestdata(rel); !ok || got != want {
			t.Errorf("CutTestdata(%s) = %q, %v; want %q", rel, got, ok, want)
		}
	}
	for _, rel := range []string{"testdata", "sheet/x.txtar", "../testdata/x"} {
		if got, ok := CutTestdata(rel); ok {
			t.Errorf("CutTestdata(%s) = %q, want it not below testdata/", rel, got)
		}
	}
}

func mustEval(t *testing.T, p string) string {
	t.Helper()
	e, err := filepath.EvalSymlinks(p)
	if err != nil {
		t.Fatal(err)
	}
	return e
}
