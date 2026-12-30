// Package root says where hypercase's files are: which directory is a Go
// module root, which directories go test ./... looks in, what a corpus
// root is, which directory is a repository's top, where its registries
// are and how each is named, how a command finds its corpus root, and the
// paths of the files under a package's directory and under a corpus root.
// Each is defined here once, and every reader and writer of those files
// uses it. A path it gives is a slash path, which a caller joins to its
// base: from the module root for a Go run, from the corpus root for a
// harness, and from the repository's top for a registry, its package and
// its corpus root, on disk or in a revision's tree. It doesn't import
// testing, so a command finds them the same way a test does.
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
// with a [GitEntry]. Where none has one, it is a [*NoRepoError]: a
// repository's registries are at its top, so a directory in none has none.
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
			return "", "", &NoRepoError{Dir: filepath.Join(vol, filepath.FromSlash(rel))}
		}
	}
}

// A NoRepoError is a directory that is in no git repository, as
// [RepoOnDisk] finds one: none from it upward has a [GitEntry].
type NoRepoError struct {
	Dir string // the directory, on disk
}

func (e *NoRepoError) Error() string {
	return fmt.Sprintf("no directory, from %s upward, has a .git, so it is in no git repository", e.Dir)
}

// Registries is the directory of everything the updates of a
// repository's packages write, relative to its top: testdata/hypercase/.
// It has a directory for each language, named by it, with a harness
// directory for each of that language's packages in the repository, named
// as [RepoDir.HarnessDir] names it, which has the package's registry,
// [RegistryFile], and everything else its update writes.
const Registries = testdata + "/" + archive.RegistriesDir

// HasRegistries reports whether dir, on disk, has a testdata/hypercase/ of
// its own, a directory, as [fs.Stat] tells one: it is the top of a
// repository, or of a copy of one, as each of hypercase's fixtures is, so
// the archive walk passes over it.
func HasRegistries(dir string) bool { return hasRegistries(os.DirFS(dir), ".") }

// hasRegistries reports whether dir, a slash path in fsys, has a
// testdata/hypercase/ of its own, a directory, as [fs.Stat] tells one.
func hasRegistries(fsys fs.FS, dir string) bool {
	fi, err := fs.Stat(fsys, path.Join(dir, Registries))
	return err == nil && fi.IsDir()
}

// NearestRoot returns the corpus root of dir, a directory's path from the
// repository's top: the nearest directory, from dir upward, among roots,
// the corpus roots the repository's registries name, as every command
// finds its corpus root. It reports false where none is. fsys is the
// repository's tree, from its top. Climbing, it stops at a directory
// below the top with a testdata/hypercase/ of its own in fsys, the top of
// another repository or of a copy of one, which the archive walk passes
// over, and returns an [*OtherTopError] naming it.
func NearestRoot(fsys fs.FS, roots []RepoDir, dir RepoDir) (RepoDir, bool, error) {
	for d := dir.dir; ; d = path.Dir(d) {
		if d != "." && hasRegistries(fsys, d) {
			return RepoDir{}, false, &OtherTopError{Dir: RepoDir{dir: d}}
		}
		if slices.Contains(roots, RepoDir{dir: d}) {
			return RepoDir{dir: d}, true, nil
		}
		if d == "." {
			return RepoDir{}, false, nil
		}
	}
}

// An OtherTopError is a directory below a repository's top with a
// testdata/hypercase/ of its own, as [NearestRoot] meets one: the top of
// another repository, or of a copy of one, as each of hypercase's fixtures
// is, which no corpus root of the repository has in it.
type OtherTopError struct {
	Dir RepoDir // the directory, from the repository's top
}

func (e *OtherTopError) Error() string {
	return fmt.Sprintf("%s has a %s/ of its own, so it is the top of another repository, or of a copy of one, and no corpus root of this repository has it in it", e.Dir, Registries)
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

// fileSep is what the name of a harness directory writes for each / of its
// package's path.
const fileSep = "~"

// TopHarness is the name of the harness directory of the package at the
// repository's top. [ParsePackage] refuses a package at the top-level
// directory of this name, so no other package's harness directory has it.
const TopHarness = "_top"

// RegistryFile is the name of a package's registry in its harness
// directory.
const RegistryFile = "registry.json"

// A RepoDir is a directory of a repository, as a slash path from the
// repository's top: "." for the top itself, and never one that starts with
// .., since nothing above the top is the repository's. A registry records
// its corpus root as one, and its harness directory is named by its
// package's. Only [ParseRepoDir], [ParsePackage], [PackageOfHarnessDir]
// and decoding make one.
// The zero RepoDir is none.
type RepoDir struct {
	dir string
}

// TopDir returns the repository's top, ".".
func TopDir() RepoDir { return RepoDir{dir: "."} }

// ParseRepoDir returns the directory s, a slash path from the repository's
// top, or why it is none: s is a clean path, as relPath says, that doesn't
// start with ...
func ParseRepoDir(s string) (RepoDir, error) {
	if !relPath(s) || up(s) > 0 {
		return RepoDir{}, fmt.Errorf("%q is no clean slash path from the repository's top, such as walkthrough/sheets or .", s)
	}
	return RepoDir{dir: s}, nil
}

// ParsePackage returns the package directory s, a slash path from the
// repository's top, or why no harness directory can be named by it: s is a
// directory ParseRepoDir accepts, with no ~, which the name of a harness
// directory writes for each /, and is not the top-level directory
// [TopHarness], whose name is the harness directory of the package at the
// top.
func ParsePackage(s string) (RepoDir, error) {
	d, err := ParseRepoDir(s)
	switch {
	case err != nil:
		return RepoDir{}, err
	case strings.Contains(s, fileSep):
		return RepoDir{}, fmt.Errorf("%q has a %s, which the name of a harness directory writes for each /", s, fileSep)
	case s == TopHarness:
		return RepoDir{}, fmt.Errorf("%q, the name of the harness directory of the package at the repository's top", s)
	}
	return d, nil
}

// PackageOfHarnessDir returns the package whose harness directory is named
// name, as [RepoDir.HarnessDir] names it, and reports false where name is
// the harness directory of none.
func PackageOfHarnessDir(name string) (RepoDir, bool) {
	if name == TopHarness {
		return TopDir(), true
	}
	if strings.Contains(name, "/") {
		return RepoDir{}, false
	}
	d, err := ParsePackage(strings.ReplaceAll(name, fileSep, "/"))
	return d, err == nil && d != TopDir()
}

// HarnessDirRule says how a harness directory is named, as
// [RepoDir.HarnessDir] names it.
const HarnessDirRule = "its package's path from the repository's top, each / written " + fileSep + ", or " + TopHarness + " for the package at the top"

// Dir returns the directory, a slash path from the repository's top.
func (d RepoDir) Dir() string { return d.dir }

// String returns the directory, as Dir does.
func (d RepoDir) String() string { return d.dir }

// HarnessDir returns the name of the harness directory of the package in
// d, in its language's directory under testdata/hypercase/: its path from
// the repository's top, each / written ~, as cmd~sheet for cmd/sheet, or
// [TopHarness] for the top's own package.
func (d RepoDir) HarnessDir() string {
	if d.dir == "." {
		return TopHarness
	}
	return strings.ReplaceAll(d.dir, "/", fileSep)
}

// MarshalText returns the directory, a slash path from the repository's
// top.
func (d RepoDir) MarshalText() ([]byte, error) { return []byte(d.dir), nil }

// UnmarshalText sets d to the directory text names, by [ParseRepoDir],
// and refuses text that names none.
func (d *RepoDir) UnmarshalText(text []byte) error {
	g, err := ParseRepoDir(string(text))
	if err != nil {
		return err
	}
	*d = g
	return nil
}

// A Harness is a harness's directory, where the code that registers with
// hypercase is, as a slash path from the harness's corpus root: "." for
// the corpus root itself, and one that starts with .. for a directory
// outside it. A reader names a registry's package by it. Only [HarnessOf]
// makes one. The zero Harness is none.
type Harness struct {
	dir string
}

// HarnessOf returns the harness of the package pkg over the corpus root c,
// both directories of one repository: pkg's path from c.
func HarnessOf(c, pkg RepoDir) Harness {
	from, to := names(c.dir), names(pkg.dir)
	n := 0
	for n < len(from) && n < len(to) && from[n] == to[n] {
		n++
	}
	var elems []string
	for range from[n:] {
		elems = append(elems, "..")
	}
	return Harness{dir: path.Join(append([]string{"."}, append(elems, to[n:]...)...)...)}
}

// Dir returns the harness's directory, a slash path from the corpus root.
func (h Harness) Dir() string { return h.dir }

// String returns the harness's directory, as Dir does.
func (h Harness) String() string { return h.dir }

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

// Named names the corpus root in a message, as a run names it: the
// module-root corpus, or the corpus root and its path relative to the
// module root.
func (c CorpusRoot) Named() string {
	if c == ModuleRoot() {
		return "the module-root corpus"
	}
	return "the corpus root " + c.dir
}

// Testdata returns the corpus root's testdata/, a slash path from the
// module root.
func (c CorpusRoot) Testdata() string { return path.Join(c.dir, testdata) }

// Lock returns the corpus root's lock, a slash path from the module root.
func (c CorpusRoot) Lock() string { return path.Join(c.dir, lockRel) }

// Corpus returns the directory of a corpus, testdata/<dir>/ under the
// corpus root, a slash path from the module root.
func (c CorpusRoot) Corpus(dir string) string { return path.Join(c.dir, Corpus(dir)) }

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
