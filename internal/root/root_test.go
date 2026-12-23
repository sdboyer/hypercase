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
	if !IsModuleDir(dir) || IsModuleDir(filepath.Join(dir, "a", "b")) {
		t.Errorf("IsModuleDir: got %v for the module root and %v for a directory whose go.mod is a directory; want true and false", IsModuleDir(dir), IsModuleDir(filepath.Join(dir, "a", "b")))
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

// TestPackages: the walk of every reader of registries goes into every
// directory but those named testdata, or whose names start with ., and
// below them, whether or not they have Go files: below vendor, a
// directory whose name starts with _, a nested module and a directory of
// build output too, since it knows no toolchain. Walked accepts each of
// them, and refuses each directory Packages leaves out, saying which
// directory the walk skips, and why.
func TestPackages(t *testing.T) {
	mod := &fstest.MapFile{Data: []byte("module x\n")}
	fsys := fstest.MapFS{
		"go.mod":               mod,
		"a/b/x_test.go":        {},
		"a/empty/.keep":        {},
		"testdata/c/x_test.go": {},
		"vendor/v/x_test.go":   {},
		".hidden/x_test.go":    {},
		"_skip/x_test.go":      {},
		"a/_x/x_test.go":       {},
		"a/.x/p/x_test.go":     {},
		"nested/go.mod":        mod,
		"nested/p/x_test.go":   {},
		"target/debug/x":       {},
	}
	got, err := Packages(fsys)
	if err != nil {
		t.Fatal(err)
	}
	var dirs []string
	for _, p := range got {
		dirs = append(dirs, p.Dir())
	}
	want := []string{".", "_skip", "a", "a/_x", "a/b", "a/empty", "nested", "nested/p", "target", "target/debug", "vendor", "vendor/v"}
	if !slices.Equal(dirs, want) {
		t.Errorf("Packages = %q, want %q", dirs, want)
	}
	for _, d := range want {
		if p, err := Walked(d); err != nil || p.Dir() != d {
			t.Errorf("Walked(%s) = %q, %v; want it accepted", d, p.Dir(), err)
		}
	}
	for _, tt := range []struct{ dir, skip, why string }{
		{"testdata", "testdata", "it skips each directory named testdata"},
		{"testdata/c", "testdata", "it skips each directory named testdata"},
		{".hidden", ".hidden", "it skips each directory whose name starts with ."},
		{"a/.x/p", "a/.x", "it skips each directory whose name starts with ."},
	} {
		_, err := Walked(tt.dir)
		var ue *UnwalkedError
		if !errors.As(err, &ue) || ue.Dir != tt.dir || ue.Skip != tt.skip || ue.Why != tt.why {
			t.Errorf("Walked(%s) = %v; want it refused, as the walk skips %s: %s", tt.dir, err, tt.skip, tt.why)
		}
	}
	for _, bad := range []string{"", "/a", "a/", "../a"} {
		if _, err := Walked(bad); err == nil {
			t.Errorf("Walked(%q) accepted no slash path", bad)
		}
	}
}

// TestUnwalkedError: the refusal names the directory the walk skips, and
// the package's, when it is below that one.
func TestUnwalkedError(t *testing.T) {
	for _, tt := range []struct {
		e    UnwalkedError
		want string
	}{
		{UnwalkedError{Dir: ".x", Skip: ".x", Why: "it skips each directory whose name starts with ."}, "hypercase reads no registry in .x: it skips each directory whose name starts with ."},
		{UnwalkedError{Dir: "testdata/p", Skip: "testdata", Why: "it skips each directory named testdata"}, "hypercase reads no registry in testdata, or in testdata/p below it: it skips each directory named testdata"},
	} {
		if got := tt.e.Error(); got != tt.want {
			t.Errorf("Error() = %q, want %q", got, tt.want)
		}
		if got, want := tt.e.Testdata(), tt.e.Dir+"/testdata"; got != want {
			t.Errorf("Testdata() = %q, want %q", got, want)
		}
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

// TestParsePkg: a package directory is a slash path from the module root
// that fs.ValidPath accepts, and nothing else is, whether parsed or
// decoded. It encodes as its path, and reads back as itself.
func TestParsePkg(t *testing.T) {
	for _, s := range []string{".", "a", "a/b", "_x/.y/testdata"} {
		p, err := ParsePkg(s)
		if err != nil || p.Dir() != s {
			t.Errorf("ParsePkg(%q) = %q, %v; want it accepted", s, p.Dir(), err)
		}
		data, err := json.Marshal(p)
		if err != nil || string(data) != strconv.Quote(s) {
			t.Errorf("the package %s encodes as %s, %v", s, data, err)
		}
		var back Pkg
		if err := json.Unmarshal(data, &back); err != nil || back != p {
			t.Errorf("the package %s reads back as %q, %v", s, back.Dir(), err)
		}
	}
	for _, s := range []string{"", "./a", "a/", "/a", "../a", "a//b"} {
		want := fmt.Sprintf("%q is no slash path from the module root, such as internal/registry", s)
		if _, err := ParsePkg(s); err == nil || err.Error() != want {
			t.Errorf("ParsePkg(%q) = %v, want %s", s, err, want)
		}
		var p Pkg
		if err := json.Unmarshal([]byte(strconv.Quote(s)), &p); err == nil || err.Error() != want {
			t.Errorf("decoding %q = %v, want %s", s, err, want)
		}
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

// TestParseCorpusRoot: a corpus root is a slash path relative to the
// module root that fs.ValidPath accepts, and nothing else is, whether
// parsed or decoded. It encodes as its path.
func TestParseCorpusRoot(t *testing.T) {
	for _, s := range []string{".", "sheets", "walkthrough/step05", "_x/.y/testdata"} {
		c, err := ParseCorpusRoot(s)
		if err != nil || c.String() != s {
			t.Errorf("ParseCorpusRoot(%q) = %q, %v; want it accepted", s, c, err)
		}
		var d struct{ Root CorpusRoot }
		if err := json.Unmarshal([]byte(`{"Root": "`+s+`"}`), &d); err != nil || d.Root != c {
			t.Errorf("decoding %q = %q, %v; want it accepted", s, d.Root, err)
		}
		if data, err := json.Marshal(c); err != nil || string(data) != `"`+s+`"` {
			t.Errorf("encoding %q = %s, %v", s, data, err)
		}
	}
	for _, s := range []string{"", "sheets/", "./sheets", "/sheets", "../sheets", "a//b", "a/./b"} {
		want := `the corpus root "` + s + `" isn't a slash path relative to the module root, such as walkthrough/step05`
		if c, err := ParseCorpusRoot(s); err == nil || err.Error() != want {
			t.Errorf("ParseCorpusRoot(%q) = %q, %v; want it refused: %s", s, c, err, want)
		}
		var d struct{ Root CorpusRoot }
		if err := json.Unmarshal([]byte(`{"Root": "`+s+`"}`), &d); err == nil {
			t.Errorf("decoding %q = %q; want it refused", s, d.Root)
		}
	}
	if ModuleRoot().String() != "." {
		t.Errorf("ModuleRoot() = %q, want .", ModuleRoot())
	}
	if (CorpusRoot{}) == ModuleRoot() {
		t.Error("the zero CorpusRoot is the module root, and should be none")
	}
}

// TestCorpusRootPaths: a corpus root's testdata/, lock, corpus directories
// and archives, from the module root, and its lock and testdata/ on disk.
func TestCorpusRootPaths(t *testing.T) {
	for _, tt := range []struct{ root, testdata, lock, corpus, archive string }{
		{".", "testdata", "testdata/.hypercase.lock", "testdata/sheet", "testdata/sheet/twice.txtar"},
		{"walkthrough/step05", "walkthrough/step05/testdata", "walkthrough/step05/testdata/.hypercase.lock", "walkthrough/step05/testdata/sheet", "walkthrough/step05/testdata/sheet/twice.txtar"},
	} {
		c, err := ParseCorpusRoot(tt.root)
		if err != nil {
			t.Fatal(err)
		}
		if got := [4]string{c.Testdata(), c.Lock(), c.Corpus("sheet"), c.Archive("sheet", "twice")}; got != [4]string{tt.testdata, tt.lock, tt.corpus, tt.archive} {
			t.Errorf("the corpus root %s gives %q, want %q", tt.root, got, [4]string{tt.testdata, tt.lock, tt.corpus, tt.archive})
		}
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

// TestIn: a corpus root lies in the module it is relative to, unless it
// lies inside a nested one, which the refusal names. Find refuses it so
// on disk, after finding the package's module.
func TestIn(t *testing.T) {
	mod := &fstest.MapFile{Data: []byte("module x\n")}
	fsys := fstest.MapFS{
		"go.mod":            mod,
		"sheets/x.txt":      {},
		"sub/go.mod":        mod,
		"sub/c/testdata/x":  {},
		"dirmod/go.mod/x":   {},
		"dirmod/c/testdata": {},
	}
	for _, s := range []string{".", "sheets", "missing/below", "dirmod/c"} {
		c, _ := ParseCorpusRoot(s)
		if err := c.In(fsys); err != nil {
			t.Errorf("the corpus root %s: %v; want it in the module", s, err)
		}
	}
	for _, tt := range []struct{ root, nested string }{{"sub", "sub"}, {"sub/c", "sub"}, {"sub/c/missing", "sub"}} {
		c, _ := ParseCorpusRoot(tt.root)
		err := c.In(fsys)
		var ne *NestedError
		if !errors.As(err, &ne) || ne.Root != c || ne.Nested != tt.nested {
			t.Errorf("the corpus root %s: %v; want it refused, inside the module at %s", tt.root, err, tt.nested)
		}
	}
	c, _ := ParseCorpusRoot("sub/c")
	if got, want := c.In(fsys).Error(), "the corpus root sub/c lies inside the module at sub, nested in the module the corpus root is relative to"; got != want {
		t.Errorf("the refusal reads %q, want %q", got, want)
	}

	dir := t.TempDir()
	for _, p := range []string{"go.mod", "a/x.txt", "sub/go.mod"} {
		full := filepath.Join(dir, filepath.FromSlash(p))
		if err := os.MkdirAll(filepath.Dir(full), 0o755); err != nil {
			t.Fatal(err)
		}
		if err := os.WriteFile(full, []byte("module x\n"), 0o644); err != nil {
			t.Fatal(err)
		}
	}
	if m, err := Find(filepath.Join(dir, "a"), c); !errors.As(err, new(*NestedError)) {
		t.Errorf("Find with a corpus root in a nested module = %s, %v; want it refused", m, err)
	}
	ok, _ := ParseCorpusRoot("a")
	if m, err := Find(filepath.Join(dir, "a"), ok); err != nil || mustEval(t, m) != mustEval(t, dir) {
		t.Errorf("Find = %s, %v; want %s", m, err, dir)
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
