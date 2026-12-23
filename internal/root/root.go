// Package root says where hypercase's files are in a Go module: which
// directory is a module root, which directories the readers of registries
// walk, which go test ./... looks in, what a corpus root is, and the paths
// of the files under a package's directory and under a corpus root. Each
// is defined here once, and every reader and writer of those files uses
// it. A path it gives is a slash path from the module root, which a caller
// joins to its base: the module root's directory on disk, or its path in a
// revision's tree. It doesn't import testing, so a command finds them the
// same way a test does.
package root

import (
	"fmt"
	"io/fs"
	"os"
	"path"
	"path/filepath"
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

// IsModuleDir reports whether dir, on disk, is a module root, by
// [IsModule].
func IsModuleDir(dir string) bool { return IsModule(os.DirFS(dir), ".") }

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
	dir, err := filepath.Abs(dir)
	if err != nil {
		return "", err
	}
	top := filepath.VolumeName(dir) + string(filepath.Separator)
	rel, err := filepath.Rel(top, dir)
	if err != nil {
		return "", err
	}
	m, ok := FindModule(os.DirFS(top), filepath.ToSlash(rel))
	if !ok {
		return "", fmt.Errorf("no go.mod in %s or any directory above it", dir)
	}
	return filepath.Join(top, filepath.FromSlash(m)), nil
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

// A Pkg is a package's directory: the directory of a registry's
// testdata/, which the registry records as its harness's path, whether
// or not it has Go files. Only [Packages], [PackageOf], [Walked],
// [ParsePkg] and decoding make one. The zero Pkg is none.
type Pkg struct {
	dir string // a slash path from the module root, "." for the root package
}

// ParsePkg returns the package directory s, a slash path from the module
// root that fs.ValidPath accepts, or why it is none.
func ParsePkg(s string) (Pkg, error) {
	if !fs.ValidPath(s) {
		return Pkg{}, fmt.Errorf("%q is no slash path from the module root, such as internal/registry", s)
	}
	return Pkg{dir: s}, nil
}

// MarshalText returns the package's directory, a slash path from the
// module root.
func (p Pkg) MarshalText() ([]byte, error) { return []byte(p.dir), nil }

// UnmarshalText sets p to the package directory text names, by
// [ParsePkg], and refuses text that names none.
func (p *Pkg) UnmarshalText(text []byte) error {
	q, err := ParsePkg(string(text))
	if err != nil {
		return err
	}
	*p = q
	return nil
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

// Packages returns the directories of the module whose root is fsys's
// root where a registry may sit, in lexical order: every directory under
// the module root but those named testdata and those whose names start
// with ., whatever language's toolchain runs tests there. It is the walk
// of every reader of registries, which knows no language: it goes into
// the directories a toolchain skips, such as vendor, nested modules and
// build output, where a registry that records another path than its own
// is a nested project's or a copy, which the reader leaves out. It
// follows no symbolic link.
func Packages(fsys fs.FS) ([]Pkg, error) {
	var pkgs []Pkg
	err := fs.WalkDir(fsys, ".", func(p string, d fs.DirEntry, err error) error {
		if err != nil {
			return err
		}
		if !d.IsDir() {
			return nil
		}
		if p != "." && unwalked(d.Name()) != "" {
			return fs.SkipDir
		}
		pkgs = append(pkgs, Pkg{dir: p})
		return nil
	})
	return pkgs, err
}

// unwalked says why [Packages] doesn't go into a directory of this name
// below the module root, or "" where it does.
func unwalked(name string) string {
	switch {
	case name == testdata:
		return "it skips each directory named testdata"
	case strings.HasPrefix(name, "."):
		return "it skips each directory whose name starts with ."
	}
	return ""
}

// An UnwalkedError is a directory that [Packages] doesn't go into, so no
// reader of registries reads one there.
type UnwalkedError struct {
	Dir  string // the directory, a slash path from the module root
	Skip string // the directory the walk skips: Dir, or one above it
	Why  string // why it skips Skip
}

// Testdata returns the testdata/ a package in the directory would have, a
// slash path from the module root.
func (e *UnwalkedError) Testdata() string { return path.Join(e.Dir, testdata) }

func (e *UnwalkedError) Error() string {
	if e.Skip == e.Dir {
		return fmt.Sprintf("hypercase reads no registry in %s: %s", e.Dir, e.Why)
	}
	return fmt.Sprintf("hypercase reads no registry in %s, or in %s below it: %s", e.Skip, e.Dir, e.Why)
}

// Walked returns the package directory dir, a slash path from the module
// root, as [Packages] walks it, or an [*UnwalkedError] where the walk
// doesn't go into it.
func Walked(dir string) (Pkg, error) {
	if !fs.ValidPath(dir) {
		return Pkg{}, fmt.Errorf("%q is no slash path from the module root", dir)
	}
	if dir == "." {
		return Pkg{dir: dir}, nil
	}
	elems := strings.Split(dir, "/")
	for i, name := range elems {
		if why := unwalked(name); why != "" {
			return Pkg{}, &UnwalkedError{Dir: dir, Skip: strings.Join(elems[:i+1], "/"), Why: why}
		}
	}
	return Pkg{dir: dir}, nil
}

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
// or vendor, or one whose name starts with . or _, or a nested module.
// [Packages] goes into each of those but testdata and those whose names
// start with ., so it is a Go run's rule of where it registers, which no
// reader applies.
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
// their inputs under, as a slash path relative to the module root that
// [fs.ValidPath] accepts, "." for the module root itself. Only
// [ParseCorpusRoot], [ModuleRoot] and decoding make one. The zero
// CorpusRoot is none.
type CorpusRoot struct {
	dir string
}

// ParseCorpusRoot returns the corpus root s, a slash path relative to the
// module root, or why it is none.
func ParseCorpusRoot(s string) (CorpusRoot, error) {
	if !fs.ValidPath(s) {
		return CorpusRoot{}, fmt.Errorf("the corpus root %q isn't a slash path relative to the module root, such as walkthrough/step05", s)
	}
	return CorpusRoot{dir: s}, nil
}

// ModuleRoot returns the corpus root that is the module root itself, ".",
// a package's when it passes none to hypercase.Root.
func ModuleRoot() CorpusRoot { return CorpusRoot{dir: "."} }

// String returns the corpus root's path relative to the module root, as a
// package passes it to hypercase.Root: "." for the module root itself.
func (c CorpusRoot) String() string { return c.dir }

// MarshalText returns the corpus root's path relative to the module root.
func (c CorpusRoot) MarshalText() ([]byte, error) { return []byte(c.dir), nil }

// UnmarshalText sets c to the corpus root text names, by
// [ParseCorpusRoot], and refuses text that names none.
func (c *CorpusRoot) UnmarshalText(text []byte) error {
	r, err := ParseCorpusRoot(string(text))
	if err != nil {
		return err
	}
	*c = r
	return nil
}

// Testdata returns the corpus root's testdata/, a slash path from the
// module root.
func (c CorpusRoot) Testdata() string { return path.Join(c.dir, testdata) }

// Lock returns the corpus root's lock, a slash path from the module root.
func (c CorpusRoot) Lock() string { return path.Join(c.dir, lockRel) }

// Corpus returns the directory of a corpus, testdata/<dir>/ under the
// corpus root, a slash path from the module root.
func (c CorpusRoot) Corpus(dir string) string { return path.Join(c.dir, testdata, dir) }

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

// A NestedError is a corpus root that lies inside a module nested in the
// module it is relative to.
type NestedError struct {
	Root   CorpusRoot
	Nested string // the nested module's root, a slash path from the module root
}

func (e *NestedError) Error() string {
	return fmt.Sprintf("the corpus root %s lies inside the module at %s, nested in the module the corpus root is relative to", e.Root, e.Nested)
}

// In joins the corpus root to its module, whose root is fsys's root. It
// refuses, with a [*NestedError], a corpus root that lies inside a module
// nested in that one: the report, the view and strip read a corpus root's
// registries in the module it lies in, and the registries that record it
// are in another.
func (c CorpusRoot) In(fsys fs.FS) error {
	if m, ok := FindModule(fsys, c.dir); ok && m != "." {
		return &NestedError{Root: c, Nested: m}
	}
	return nil
}

// Find returns the module root of a package in dir, on disk, whose corpus
// root is c: the nearest directory, from dir upward, that is a module
// root. It refuses c where [CorpusRoot.In] does.
func Find(dir string, c CorpusRoot) (string, error) {
	m, err := Module(dir)
	if err != nil {
		return "", err
	}
	if err := c.In(os.DirFS(m)); err != nil {
		return "", err
	}
	return m, nil
}
