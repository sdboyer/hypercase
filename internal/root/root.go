// Package root says where hypercase's files are: which directory is a Go
// module root, which directories go test ./... looks in, what a corpus
// root is, how a command finds one, where its registries are and how
// each is named, and the paths of the files under a package's directory
// and under a corpus root. Each is defined here once, and every reader
// and writer of those files uses it. A path it gives is a slash path,
// which a caller joins to its base: from the module root for a Go run, and
// from the corpus root for a registry's harness, on disk or in a
// revision's tree. It doesn't import testing, so a command finds them the
// same way a test does.
package root

import (
	"errors"
	"fmt"
	"io/fs"
	"os"
	"path"
	"path/filepath"
	"slices"
	"strings"

	"github.com/sdboyer/hypercase/archive"
)

// testdata is the directory, in a package's directory and in a corpus
// root, of hypercase's files there.
const testdata = "testdata"

// IsModule reports whether dir, a slash path in fsys, is a module root:
// its go.mod exists and is no directory, as the go command tells one.
func IsModule(fsys fs.FS, dir string) bool {
	fi, err := fs.Stat(fsys, path.Join(dir, "go.mod"))
	return err == nil && !fi.IsDir()
}

// FindModule returns the module root of dir, a slash path in fsys: the
// nearest directory, from dir upward, that is one, as the go command finds
// it. It reports false where none is.
func FindModule(fsys fs.FS, dir string) (string, bool) {
	for d := dir; ; d = path.Dir(d) {
		if IsModule(fsys, d) {
			return d, true
		}
		if d == "." {
			return "", false
		}
	}
}

// Module returns the module root of dir, on disk: [FindModule] over the
// volume's root, so the disk and a tree share it. The module root is an
// absolute path.
func Module(dir string) (string, error) {
	top, rel, err := OnDisk(dir)
	if err != nil {
		return "", err
	}
	m, ok := FindModule(os.DirFS(top), rel)
	if !ok {
		return "", fmt.Errorf("no go.mod in %s or any directory above it", filepath.Join(top, filepath.FromSlash(rel)))
	}
	return filepath.Join(top, filepath.FromSlash(m)), nil
}

// OnDisk returns dir, on disk, as the root of its volume, top, and its
// slash path from there, rel, so that a reader of os.DirFS(top) reads it
// and every directory above it.
func OnDisk(dir string) (top, rel string, err error) {
	dir, err = filepath.Abs(dir)
	if err != nil {
		return "", "", err
	}
	top = filepath.VolumeName(dir) + string(filepath.Separator)
	r, err := filepath.Rel(top, dir)
	if err != nil {
		return "", "", err
	}
	return top, filepath.ToSlash(r), nil
}

// GitEntry is the entry that makes a directory on disk the top of a git
// repository's working tree, as git finds one: a directory, or a file, as a
// submodule's or a linked worktree's is.
const GitEntry = ".git"

// RepoOnDisk returns dir, on disk, as the top of the git repository it is
// in, top, and its slash path from there, rel, so that a reader of
// os.DirFS(top) reads what a reader of the repository's tree reads, and
// nothing above it. The top is the nearest directory, from dir upward,
// with a [GitEntry]. Where none has one, no reader reads dir from a
// repository's tree, and top is the root of its volume, as OnDisk gives
// it.
func RepoOnDisk(dir string) (top, rel string, err error) {
	vol, rel, err := OnDisk(dir)
	if err != nil {
		return "", "", err
	}
	for d := rel; ; d = path.Dir(d) {
		top := filepath.Join(vol, filepath.FromSlash(d))
		switch _, err := os.Lstat(filepath.Join(top, GitEntry)); {
		case err == nil:
			return top, Rel(top, filepath.Join(vol, filepath.FromSlash(rel))), nil
		case !errors.Is(err, fs.ErrNotExist):
			return "", "", err
		}
		if d == "." {
			return vol, rel, nil
		}
	}
}

// Registries is the directory of a corpus root's registries, relative to
// the corpus root: testdata/hypercase/. It has a directory for each
// language, named by it, of the registries of that language's harnesses
// over the corpus root, each named by its harness, as [Harness.File]
// names it.
const Registries = testdata + "/" + archive.RegistriesDir

// IsCorpusRoot reports whether dir, a slash path in fsys, is a corpus
// root: its testdata/hypercase/ is a directory, as [fs.Stat] tells one.
// Each command finds its corpus root by it, and the archive walk passes
// over each directory below a corpus root's testdata/ that is one.
func IsCorpusRoot(fsys fs.FS, dir string) bool {
	fi, err := fs.Stat(fsys, path.Join(dir, Registries))
	return err == nil && fi.IsDir()
}

// IsCorpusRootDir reports whether dir, on disk, is a corpus root, by
// [IsCorpusRoot].
func IsCorpusRootDir(dir string) bool { return IsCorpusRoot(os.DirFS(dir), ".") }

// FindCorpusRoot returns the corpus root of dir, a slash path in fsys:
// the nearest directory, from dir upward, that is one, by [IsCorpusRoot].
// It reports false where none is.
func FindCorpusRoot(fsys fs.FS, dir string) (string, bool) {
	for d := dir; ; d = path.Dir(d) {
		if IsCorpusRoot(fsys, d) {
			return d, true
		}
		if d == "." {
			return "", false
		}
	}
}

// CorpusRootOf returns the corpus root of dir, on disk: [FindCorpusRoot]
// over the volume's root, so the disk and a tree share it. The corpus root
// is an absolute path, and false says none is.
func CorpusRootOf(dir string) (string, bool, error) {
	top, rel, err := OnDisk(dir)
	if err != nil {
		return "", false, err
	}
	c, ok := FindCorpusRoot(os.DirFS(top), rel)
	if !ok {
		return "", false, nil
	}
	return filepath.Join(top, filepath.FromSlash(c)), true, nil
}

// relPath reports whether s is a clean slash path relative to a
// directory: ".", for the directory itself, or names joined by single
// slashes, none of them empty or ., where each .. comes before every other
// name, to start above the directory, as path.Clean leaves a relative path.
func relPath(s string) bool { return s != "" && !path.IsAbs(s) && path.Clean(s) == s }

// up counts the .. names that start s, a path relPath accepts: how many
// directories above its base it starts.
func up(s string) int {
	n := 0
	for e := range strings.SplitSeq(s, "/") {
		if e != ".." {
			break
		}
		n++
	}
	return n
}

// fileSep is what the name of a registry's file writes for each / of its
// harness's path, and registryExt ends the name.
const (
	fileSep     = "~"
	registryExt = ".json"
)

// A Harness is a harness's directory, where the code that registers with
// hypercase is, as a slash path from the harness's corpus root: "." for
// the corpus root itself, and one that starts with .. for a directory
// outside it. A registry records it, and its file is named by it. Only
// [ParseHarness], [HarnessOfFile] and decoding make one. The zero Harness
// is none.
type Harness struct {
	dir string
}

// RootHarness returns the harness that is its corpus root, ".".
func RootHarness() Harness { return Harness{dir: "."} }

// ParseHarness returns the harness directory s, a slash path from the
// corpus root, or why it is none: s is a clean path, as relPath says, with
// no ~, which the name of the harness's registry's file writes for each /.
func ParseHarness(s string) (Harness, error) {
	switch {
	case !relPath(s):
		return Harness{}, fmt.Errorf("%q is no clean slash path from the corpus root, such as cmd/sheet or ../go", s)
	case strings.Contains(s, fileSep):
		return Harness{}, fmt.Errorf("%q has a %s, which the name of a registry's file writes for each /", s, fileSep)
	}
	return Harness{dir: s}, nil
}

// HarnessOfFile returns the harness whose registry's file is named name,
// as [Harness.File] names it, and reports false where name is the file of
// none.
func HarnessOfFile(name string) (Harness, bool) {
	stem, ok := strings.CutSuffix(name, registryExt)
	if !ok {
		return Harness{}, false
	}
	h, err := ParseHarness(strings.ReplaceAll(stem, fileSep, "/"))
	return h, err == nil
}

// FileRule says how a registry's file is named, as [Harness.File] names it.
const FileRule = "its harness's path from the corpus root, each / written " + fileSep + ", then " + registryExt

// Dir returns the harness's directory, a slash path from the corpus root.
func (h Harness) Dir() string { return h.dir }

// String returns the harness's directory, as Dir does.
func (h Harness) String() string { return h.dir }

// File returns the name of the harness's registry's file: its path from
// the corpus root, each / written ~, then .json, as ..json for the corpus
// root's own and cmd~sheet.json for cmd/sheet.
func (h Harness) File() string { return strings.ReplaceAll(h.dir, "/", fileSep) + registryExt }

// Up returns how many directories above the corpus root the harness's path
// starts: the .. names it starts with.
func (h Harness) Up() int { return up(h.dir) }

// CompareHarness orders harnesses by their paths, a name at a time, so a
// harness comes before those below it, as a walk of the tree meets them:
// ".", then "..", "../go", "cmd", "cmd/sheet" and "cmd-x".
func CompareHarness(a, b Harness) int { return slices.Compare(names(a.dir), names(b.dir)) }

// names splits a slash path into its names, none for ".".
func names(p string) []string {
	if p == "." {
		return nil
	}
	return strings.Split(p, "/")
}

// Findings returns the directory of the harness's findings, its
// testdata/checks/, a slash path from the corpus root.
func (h Harness) Findings() string { return path.Join(h.dir, testdata, archive.ChecksDir) }

// MarshalText returns the harness's directory, a slash path from the
// corpus root.
func (h Harness) MarshalText() ([]byte, error) { return []byte(h.dir), nil }

// UnmarshalText sets h to the harness directory text names, by
// [ParseHarness], and refuses text that names none.
func (h *Harness) UnmarshalText(text []byte) error {
	g, err := ParseHarness(string(text))
	if err != nil {
		return err
	}
	*h = g
	return nil
}

// Rel returns target relative to base, with slashes.
func Rel(base, target string) string {
	r, err := filepath.Rel(base, target)
	if err != nil {
		return filepath.ToSlash(target)
	}
	return filepath.ToSlash(r)
}

// Ignored reports whether Go ignores a file or directory of this name, as
// the go command does: one whose name starts with . or _.
func Ignored(name string) bool {
	return strings.HasPrefix(name, ".") || strings.HasPrefix(name, "_")
}

// TestFiles is the pattern of a Go package's test files, relative to its
// directory, in the syntax of path.Match, as a Go run's registry records
// it: each file whose name ends in _test.go, but those Go ignores.
const TestFiles = "[^._]*_test.go"

// skipped says why go test ./..., run at the module root, skips a
// directory of this name below it, or "" where it doesn't.
func skipped(name string) string {
	switch {
	case name == testdata:
		return "it skips each directory named testdata"
	case name == "vendor":
		return "it skips each directory named vendor"
	case Ignored(name):
		return "it skips each directory whose name starts with . or _"
	}
	return ""
}

// IsTestdata reports whether name is that of the directory, in a package's
// directory and in a corpus root, of hypercase's files there.
func IsTestdata(name string) bool { return name == testdata }

// CutTestdata returns rel, a slash path relative to a package's directory
// or a corpus root, below its testdata/, and reports whether it is below
// it.
func CutTestdata(rel string) (string, bool) {
	return strings.CutPrefix(rel, testdata+"/")
}

// TestdataIn returns the testdata/ of dir, on disk: what [Pkg.Testdata]
// and [CorpusRoot.Testdata] give, below dir itself. It is for a caller that
// has a corpus root's directory, or a package's, and not yet its module.
func TestdataIn(dir string) string { return filepath.Join(dir, testdata) }

// LockIn returns the lock of the corpus root dir, on disk: what
// [CorpusRoot.Lock] gives, below dir itself. It is for a caller that has
// a corpus root's directory and not its module.
func LockIn(dir string) string { return filepath.Join(dir, filepath.FromSlash(lockRel)) }

// lockRel is a corpus root's lock, relative to the corpus root.
const lockRel = testdata + "/" + archive.LockFile

// A Pkg is a package's directory: one that go test ./..., run at the
// module root, looks in, whether or not it has Go files. Only [PackageOf]
// makes one.
type Pkg struct {
	dir string // a slash path from the module root, "." for the root package
}

// Dir returns the package's directory, a slash path from the module root:
// "." for the module's root package.
func (p Pkg) Dir() string { return p.dir }

// Testdata returns the package's testdata/, a slash path from the module
// root.
func (p Pkg) Testdata() string { return path.Join(p.dir, testdata) }

// Findings returns the directory of the package's findings, its
// testdata/checks/, a slash path from the module root.
func (p Pkg) Findings() string { return path.Join(p.dir, testdata, archive.ChecksDir) }

// A SkippedError is a directory that go test ./..., run at the module
// root, doesn't look in, so [PackageOf] refuses it as a package's.
type SkippedError struct {
	Dir  string // the directory, a slash path from the module root
	Skip string // the directory go test ./... skips: Dir, or one above it
	Why  string // why it skips Skip
}

func (e *SkippedError) Error() string {
	if e.Skip == e.Dir {
		return fmt.Sprintf("go test ./... skips %s: %s", e.Dir, e.Why)
	}
	return fmt.Sprintf("go test ./... skips %s, and %s below it: %s", e.Skip, e.Dir, e.Why)
}

// PackageOf returns the package directory dir, a slash path from the root
// of the module whose root is fsys's root, or a [*SkippedError] where go
// test ./... doesn't look in it: in or below a directory named testdata
// or vendor, or one whose name starts with . or _, or a nested module. It
// is a Go run's rule of where it registers, which no reader applies.
func PackageOf(fsys fs.FS, dir string) (Pkg, error) {
	if !fs.ValidPath(dir) {
		return Pkg{}, fmt.Errorf("%q is no slash path from the module root", dir)
	}
	if dir == "." {
		return Pkg{dir: dir}, nil
	}
	elems := strings.Split(dir, "/")
	for i, name := range elems {
		p := strings.Join(elems[:i+1], "/")
		if why := skipped(name); why != "" {
			return Pkg{}, &SkippedError{Dir: dir, Skip: p, Why: why}
		}
		if IsModule(fsys, p) {
			return Pkg{}, &SkippedError{Dir: dir, Skip: p, Why: "it has a go.mod, so it is a module of its own"}
		}
	}
	return Pkg{dir: dir}, nil
}

// A CorpusRoot is a corpus root: the directory a package's tests read
// their inputs under, as a slash path relative to the module root, "."
// for the module root itself, and one that starts with .. for a directory
// outside the module. Only [ParseCorpusRoot] and [ModuleRoot] make one.
// The zero CorpusRoot is none.
type CorpusRoot struct {
	dir string
}

// ParseCorpusRoot returns the corpus root s, a clean slash path relative
// to the module root, as relPath says, or why it is none.
func ParseCorpusRoot(s string) (CorpusRoot, error) {
	if !relPath(s) {
		return CorpusRoot{}, fmt.Errorf("the corpus root %q isn't a clean slash path relative to the module root, such as walkthrough/step05 or ..", s)
	}
	return CorpusRoot{dir: s}, nil
}

// ModuleRoot returns the corpus root that is the module root itself, ".",
// a package's when it passes none to hypercase.Root.
func ModuleRoot() CorpusRoot { return CorpusRoot{dir: "."} }

// String returns the corpus root's path relative to the module root, as a
// package passes it to hypercase.Root: "." for the module root itself.
func (c CorpusRoot) String() string { return c.dir }

// Testdata returns the corpus root's testdata/, a slash path from the
// module root.
func (c CorpusRoot) Testdata() string { return path.Join(c.dir, testdata) }

// Lock returns the corpus root's lock, a slash path from the module root.
func (c CorpusRoot) Lock() string { return path.Join(c.dir, lockRel) }

// Corpus returns the directory of a corpus, testdata/<dir>/ under the
// corpus root, a slash path from the module root.
func (c CorpusRoot) Corpus(dir string) string { return path.Join(c.dir, Corpus(dir)) }

// Registries returns the directory of the corpus root's registries,
// testdata/hypercase/ under it, a slash path from the module root.
func (c CorpusRoot) Registries() string { return path.Join(c.dir, Registries) }

// Corpus returns the directory of a corpus, testdata/<dir>/, a slash path
// from its corpus root.
func Corpus(dir string) string { return path.Join(testdata, dir) }

// Archive returns the path of an archive, testdata/<corpus>/<name>.txtar
// under the corpus root, a slash path from the module root.
func (c CorpusRoot) Archive(corpus, name string) string {
	return path.Join(c.dir, testdata, corpus, ArchiveFile(name))
}

// archiveExt is the extension of an archive's file name.
const archiveExt = ".txtar"

// ArchiveFile returns the file name of the archive named name:
// <name>.txtar.
func ArchiveFile(name string) string { return name + archiveExt }

// ArchiveName returns the name of the archive whose file is named file,
// the file's name less .txtar, and reports whether file ends in .txtar,
// as only an archive's file does.
func ArchiveName(file string) (name string, ok bool) { return strings.CutSuffix(file, archiveExt) }
