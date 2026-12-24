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

// TestNearestRoot: a directory's corpus root is the nearest one from it
// upward among the corpus roots a repository's registries name, the
// directory itself among them, and a directory with none above it has
// none. Climbing, it stops at a directory below the top with a
// testdata/hypercase/ of its own, the top of another repository or of a
// copy of one, and refuses, as it does from that directory itself, though
// the top above it is a corpus root. A testdata/hypercase that is a file
// is none, and the top's own is the repository's.
func TestNearestRoot(t *testing.T) {
	var roots []RepoDir
	for _, s := range []string{".", "go", "deep/testdata/x", "a~b"} {
		d, err := ParseRepoDir(s)
		if err != nil {
			t.Fatal(err)
		}
		roots = append(roots, d)
	}
	fsys := fstest.MapFS{
		"testdata/hypercase/go/..json":             {Data: []byte("{}")},
		"fx/testdata/hypercase/go/..json":          {Data: []byte("{}")},
		"fx/a/b/x_test.go":                         {Data: []byte("package b\n")},
		"go/testdata/hypercase":                    {Data: []byte("a file\n")},
		"deep/testdata/x/y/testdata/sheet/a.txtar": {Data: []byte("A sheet.\n")},
	}
	for _, tt := range []struct{ dir, want, other string }{
		{".", ".", ""},
		{"a/b/c", ".", ""},
		{"go", "go", ""},
		{"go/sheet", "go", ""},
		{"gone", ".", ""},
		{"deep/testdata/x/y", "deep/testdata/x", ""},
		{"deep/testdata", ".", ""},
		{"a~b/c", "a~b", ""},
		{"fx", "", "fx"},
		{"fx/a/b", "", "fx"},
	} {
		d, err := ParseRepoDir(tt.dir)
		if err != nil {
			t.Fatal(err)
		}
		got, ok, err := NearestRoot(fsys, roots, d)
		var other *OtherTopError
		switch {
		case tt.other != "" && (!errors.As(err, &other) || other.Dir.Dir() != tt.other || ok):
			t.Errorf("NearestRoot(%s) = %q, %v, %v; want an *OtherTopError of %s", tt.dir, got, ok, err, tt.other)
		case tt.other == "" && (err != nil || !ok || got.Dir() != tt.want):
			t.Errorf("NearestRoot(%s) = %q, %v, %v; want %q", tt.dir, got, ok, err, tt.want)
		}
	}
	fx, err := ParseRepoDir("fx")
	if err != nil {
		t.Fatal(err)
	}
	const want = "fx has a testdata/hypercase/ of its own, so it is the top of another repository, or of a copy of one, and no corpus root of this repository has it in it"
	if err := (&OtherTopError{Dir: fx}).Error(); err != want {
		t.Errorf("an *OtherTopError of fx says %q, want %q", err, want)
	}
	if got, ok, err := NearestRoot(fsys, roots[1:], TopDir()); ok || err != nil {
		t.Errorf("NearestRoot of the top, which no registry names = %q, %v, %v; want none", got, ok, err)
	}
	if got, ok, err := NearestRoot(fsys, nil, roots[1]); ok || err != nil {
		t.Errorf("NearestRoot with no corpus root = %q, %v, %v; want none", got, ok, err)
	}
}

// TestHasRegistries: a directory has registries of its own where its
// testdata/hypercase/ is a directory, as the top of a repository, or of a
// copy of one, has, and not where it is a file, or missing.
func TestHasRegistries(t *testing.T) {
	dir := t.TempDir()
	for _, d := range []string{"top/testdata/hypercase", "a/b", "file/testdata"} {
		if err := os.MkdirAll(filepath.Join(dir, filepath.FromSlash(d)), 0o755); err != nil {
			t.Fatal(err)
		}
	}
	if err := os.WriteFile(filepath.Join(dir, "file", "testdata", "hypercase"), nil, 0o644); err != nil {
		t.Fatal(err)
	}
	for d, want := range map[string]bool{"top": true, "a": false, "file": false, "missing": false} {
		if got := HasRegistries(filepath.Join(dir, d)); got != want {
			t.Errorf("HasRegistries(%s) = %v, want %v", d, got, want)
		}
	}
}

// TestRepoOnDisk: on disk, a directory is read from the top of its git
// repository, the nearest directory from it upward with a .git, a
// directory or a file, as git finds a working tree's top, and its path is
// from there. A directory in no repository is refused, naming it.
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
	var nr *NoRepoError
	if !errors.As(err, &nr) || nr.Dir != none || err.Error() != "no directory, from "+none+" upward, has a .git, so it is in no git repository" {
		t.Errorf("RepoOnDisk of a temp dir in no repository = %q, %q, %v; want it refused, naming the temp dir", top, rel, err)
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

// TestParseRepoDir: a directory of a repository is a clean slash path from
// its top that doesn't start with .., and nothing else is, whether parsed
// or decoded. It encodes as its path, and reads back as itself. A
// package's is one with no ~ too, and its registry's file is named by its
// path, each / written ~, then .json, and the name reads back as the
// package; a name that is no package's file reads as none.
func TestParseRepoDir(t *testing.T) {
	for _, tt := range []struct{ dir, file string }{
		{".", "..json"},
		{"a", "a.json"},
		{"cmd/sheet", "cmd~sheet.json"},
		{"walkthrough/sheets/step05", "walkthrough~sheets~step05.json"},
		{"_x/.y/testdata", "_x~.y~testdata.json"},
		{"a.json", "a.json.json"},
		{"a..b", "a..b.json"},
	} {
		d, err := ParseRepoDir(tt.dir)
		if err != nil || d.Dir() != tt.dir || d.String() != tt.dir {
			t.Errorf("ParseRepoDir(%q) = %q, %v; want it accepted", tt.dir, d.Dir(), err)
		}
		if p, err := ParsePackage(tt.dir); err != nil || p != d {
			t.Errorf("ParsePackage(%q) = %q, %v; want it accepted", tt.dir, p.Dir(), err)
		}
		data, err := json.Marshal(d)
		if err != nil || string(data) != strconv.Quote(tt.dir) {
			t.Errorf("the directory %s encodes as %s, %v", tt.dir, data, err)
		}
		var back RepoDir
		if err := json.Unmarshal(data, &back); err != nil || back != d {
			t.Errorf("the directory %s reads back as %q, %v", tt.dir, back.Dir(), err)
		}
		if got := d.File(); got != tt.file {
			t.Errorf("the package %s's registry is named %s, want %s", tt.dir, got, tt.file)
		}
		if back, ok := PackageOfFile(tt.file); !ok || back != d {
			t.Errorf("PackageOfFile(%s) = %q, %v; want %s", tt.file, back.Dir(), ok, tt.dir)
		}
	}
	if TopDir().Dir() != "." {
		t.Errorf("TopDir() = %q, want .", TopDir().Dir())
	}
	for _, s := range []string{"", "./a", "a/", "/a", "a//b", "a/../b", "a/..", "a/./b", "..", "../go", "../../a"} {
		want := fmt.Sprintf("%q is no clean slash path from the repository's top, such as walkthrough/sheets or .", s)
		if _, err := ParseRepoDir(s); err == nil || err.Error() != want {
			t.Errorf("ParseRepoDir(%q) = %v, want %s", s, err, want)
		}
		if _, err := ParsePackage(s); err == nil || err.Error() != want {
			t.Errorf("ParsePackage(%q) = %v, want %s", s, err, want)
		}
		var d RepoDir
		if err := json.Unmarshal([]byte(strconv.Quote(s)), &d); err == nil || err.Error() != want {
			t.Errorf("decoding %q = %v, want %s", s, err, want)
		}
	}
	if d, err := ParseRepoDir("a~b/c"); err != nil || d.Dir() != "a~b/c" {
		t.Errorf("ParseRepoDir(a~b/c) = %q, %v; want it accepted, as a corpus root may have a ~", d.Dir(), err)
	}
	if _, err := ParsePackage("a~b/c"); err == nil || err.Error() != `"a~b/c" has a ~, which the name of a registry's file writes for each /` {
		t.Errorf("ParsePackage(a~b/c) = %v, want it refused for its ~", err)
	}
	for _, name := range []string{"a", "a.txt", ".json", "~a.json", "a~~b.json", "a~.json", "a~..~b.json", "..~.json", "...json", "..~go.json", "README.md"} {
		if d, ok := PackageOfFile(name); ok {
			t.Errorf("PackageOfFile(%s) = %q, want none", name, d.Dir())
		}
	}
}

// TestHarnessOf: a package's harness is its path from its corpus root,
// which starts with .. where the package is outside it, and its findings
// are in its testdata/checks/, from the corpus root.
func TestHarnessOf(t *testing.T) {
	for _, tt := range []struct {
		root, pkg, harness string
		up                 int
	}{
		{".", ".", ".", 0},
		{".", "cmd/sheet", "cmd/sheet", 0},
		{"step05", "step05/format", "format", 0},
		{"step05", "step05", ".", 0},
		{"step05", ".", "..", 1},
		{"a/b", "a/go", "../go", 1},
		{"a/b/c", "x/y", "../../../x/y", 3},
		{"ab", "a", "../a", 1},
		{"a", "ab", "../ab", 1},
	} {
		c, err := ParseRepoDir(tt.root)
		if err != nil {
			t.Fatal(err)
		}
		pkg, err := ParseRepoDir(tt.pkg)
		if err != nil {
			t.Fatal(err)
		}
		h := HarnessOf(c, pkg)
		if h.Dir() != tt.harness || h.String() != tt.harness || h.Up() != tt.up {
			t.Errorf("HarnessOf(%s, %s) = %q, %d up; want %q, %d up", tt.root, tt.pkg, h.Dir(), h.Up(), tt.harness, tt.up)
		}
	}
	if got := HarnessOf(TopDir(), TopDir()).Findings(); got != "testdata/checks" {
		t.Errorf("the corpus root's own harness's findings are in %s, want testdata/checks", got)
	}
	a, _ := ParseRepoDir("a")
	if got := HarnessOf(a, TopDir()).Findings(); got != "../testdata/checks" {
		t.Errorf("the harness ..'s findings are in %s, want ../testdata/checks", got)
	}
}

// TestCompareHarness: harnesses are ordered by their paths, a name at a
// time, as a walk of the tree meets them.
func TestCompareHarness(t *testing.T) {
	c, err := ParseRepoDir("r")
	if err != nil {
		t.Fatal(err)
	}
	var hs []Harness
	for _, s := range []string{"r/cmd-x", "r/cmd/sheet", ".", "r/cmd", "r", "go", "r/a/b/c", "r/a/b"} {
		pkg, err := ParseRepoDir(s)
		if err != nil {
			t.Fatal(err)
		}
		hs = append(hs, HarnessOf(c, pkg))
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
// directories and archives, from the module root, a corpus's
// directory from the corpus root, and its lock and testdata/ on disk.
func TestCorpusRootPaths(t *testing.T) {
	for _, tt := range []struct{ root, testdata, lock, corpus, archive string }{
		{".", "testdata", "testdata/.hypercase.lock", "testdata/sheet", "testdata/sheet/twice.txtar"},
		{"walkthrough/step05", "walkthrough/step05/testdata", "walkthrough/step05/testdata/.hypercase.lock", "walkthrough/step05/testdata/sheet", "walkthrough/step05/testdata/sheet/twice.txtar"},
		{"..", "../testdata", "../testdata/.hypercase.lock", "../testdata/sheet", "../testdata/sheet/twice.txtar"},
	} {
		c, err := ParseCorpusRoot(tt.root)
		if err != nil {
			t.Fatal(err)
		}
		want := [4]string{tt.testdata, tt.lock, tt.corpus, tt.archive}
		if got := [4]string{c.Testdata(), c.Lock(), c.Corpus("sheet"), c.Archive("sheet", "twice")}; got != want {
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
