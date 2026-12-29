// Package subtree reads and writes what updates write: the files of each
// package's harness directory, testdata/hypercase/<lang>/<harness>/ at
// the top of its repository, as a run, the report and every other reader
// take them. A harness directory has the package's registry,
// registry.json, its corpus checks' findings, under checks/, and the files
// of its cases, under <corpus>/<archive>/, laid out as
// archive.Member.HarnessPath lays each out. A reader merges the files of
// an archive's directory in each harness directory it reads with the
// archive's sections, which people write, into one archive in memory, with
// the names an archive's grammar gives every section, as Merge does.
package subtree

import (
	"bytes"
	"errors"
	"fmt"
	"io/fs"
	"maps"
	"os"
	"path"
	"path/filepath"
	"slices"
	"strings"
	"unicode/utf8"

	"github.com/sdboyer/hypercase/archive"
	"github.com/sdboyer/hypercase/internal/registry"
)

// ChecksDir is the directory of a harness directory's findings, one file
// for each corpus check, named <check>.txt.
const ChecksDir = archive.ChecksDir

// ArchiveDir returns the directory of an archive's files in a harness
// directory: <corpus>/<archive>, below the harness directory.
func ArchiveDir(corpus, name string) string { return corpus + "/" + name }

// Files is what a harness directory of one language has for one archive:
// the files of its members, and what the layout has no place for.
type Files struct {
	// Sections are the members' files, each named as the archive's grammar
	// names its member, by [archive.ParseHarnessPath], in their paths'
	// order.
	Sections []archive.Section
	// Unknown are the paths, below the archive's directory, of the files
	// the layout has no place for, sorted, those of Unportable among them.
	Unknown []string
	// Unportable says why a checkout can't keep each file of Unknown whose
	// path, below the archive's directory, archive.Unportable refuses, by
	// that path: no update writes such a file, since an update refuses to.
	Unportable map[string]string
	// Temps are the paths, below the archive's directory, of the temp files
	// writes left, as archive.IsTemp tells them, sorted.
	Temps []string
}

// A LinkError is a symbolic link in a harness directory, which no reader
// follows, since a revision's tree has no files under one.
type LinkError struct {
	Path string // its slash path in the tree read
}

func (e *LinkError) Error() string {
	return fmt.Sprintf("%s is a symbolic link, and a revision's tree has no files under a link, so only a reader of the files on disk would find what it links to", e.Path)
}

// Read returns the files the harness directory dir, a slash path in fsys,
// of the language lang, has for the archive of the given name in the
// corpus: those under <corpus>/<archive>/. An archive's directory that
// isn't there has no files. A symbolic link anywhere under it, or in place
// of it, of the corpus's directory or of the harness directory, is a
// *LinkError. A declined file that isn't UTF-8, which a reason is not, is
// unknown, and so is a file whose path below the archive's directory a
// checkout can't keep, as archive.Unportable judges it, which no update
// wrote, since an update refuses to.
func Read(fsys fs.FS, dir, lang, corpus, name string) (*Files, error) {
	top := path.Join(dir, ArchiveDir(corpus, name))
	f := &Files{}
	for _, p := range []string{dir, path.Join(dir, corpus), top} {
		switch fi, err := fs.Lstat(fsys, p); {
		case errors.Is(err, fs.ErrNotExist):
			return f, nil
		case err != nil:
			return nil, err
		case fi.Mode()&fs.ModeSymlink != 0:
			return nil, &LinkError{Path: p}
		}
	}
	err := fs.WalkDir(fsys, top, func(p string, d fs.DirEntry, err error) error {
		switch {
		case errors.Is(err, fs.ErrNotExist) && p == top:
			return fs.SkipAll
		case err != nil:
			return err
		case d.Type()&fs.ModeSymlink != 0:
			return &LinkError{Path: p}
		case d.IsDir():
			return nil
		}
		rel := strings.TrimPrefix(p, top+"/")
		if archive.IsTemp(d.Name()) {
			f.Temps = append(f.Temps, rel)
			return nil
		}
		m, err := archive.ParseHarnessPath(lang, rel)
		if err != nil || !d.Type().IsRegular() {
			f.Unknown = append(f.Unknown, rel)
			return nil
		}
		data, err := fs.ReadFile(fsys, p)
		if err != nil {
			return err
		}
		if m.Top() == archive.Declined && !utf8.Valid(data) {
			f.Unknown = append(f.Unknown, rel)
			return nil
		}
		f.Sections = append(f.Sections, archive.Section{Name: m.String(), Data: data})
		return nil
	})
	if err != nil {
		return nil, err
	}
	f.leaveUnportable()
	slices.Sort(f.Unknown)
	slices.Sort(f.Temps)
	return f, nil
}

// leaveUnportable moves each section whose file's path, below the archive's
// directory, archive.Unportable refuses, to Unknown, and records why in
// Unportable: first those it refuses alone, then each that differs only in
// case from one before it, by path, or whose directory does.
func (f *Files) leaveUnportable() {
	// Most archives' files have no such path, which one check of them all
	// finds.
	paths := make([]string, len(f.Sections))
	for i, s := range f.Sections {
		m, _ := archive.ParseMember(s.Name)
		paths[i] = m.HarnessPath()
	}
	if len(archive.Unportable(paths)) == 0 {
		return
	}
	why := map[string]string{}
	var rest []string
	for _, s := range f.Sections {
		m, _ := archive.ParseMember(s.Name)
		p := m.HarnessPath()
		if ps := archive.Unportable([]string{p}); len(ps) > 0 {
			why[p] = ps[0].Msg
			continue
		}
		rest = append(rest, p)
	}
	// A path that differs only in case from another's, or whose directory
	// does, is the problem's section, or below it.
	for _, pr := range archive.Unportable(rest) {
		for _, p := range rest {
			if p == pr.Section || strings.HasPrefix(p, pr.Section+"/") {
				why[p] = pr.Msg
			}
		}
	}
	if len(why) == 0 {
		return
	}
	f.Unportable = why
	f.Sections = slices.DeleteFunc(f.Sections, func(s archive.Section) bool {
		m, _ := archive.ParseMember(s.Name)
		if _, ok := why[m.HarnessPath()]; ok {
			f.Unknown = append(f.Unknown, m.HarnessPath())
			return true
		}
		return false
	})
}

// A DuplicateError is a member two harness directories that a reader
// merges each have a file of.
type DuplicateError struct {
	Name string // the member, as the archive's grammar names it
}

func (e *DuplicateError) Error() string {
	return fmt.Sprintf("two harness directories each have a file of %s", e.Name)
}

// Merge returns the archive a, which has only what people write, with the
// sections of each of files added, in their places, as archive.Place
// places them. A name two of them have, or a has, is a *DuplicateError.
func Merge(a *archive.Archive, files ...[]archive.Section) (*archive.Archive, error) {
	m := &archive.Archive{Comment: a.Comment, Sections: slices.Clone(a.Sections)}
	seen := map[string]bool{}
	for _, s := range a.Sections {
		seen[s.Name] = true
	}
	for _, ss := range files {
		for _, s := range ss {
			if seen[s.Name] {
				return nil, &DuplicateError{Name: s.Name}
			}
			seen[s.Name] = true
			m.Sections = append(m.Sections, s)
		}
	}
	return m.Place(), nil
}

// ReadDeclared returns the archive a, which has only what people write,
// of the given name in the corpus, merged with the files of its cases
// that the registries d say each package's update writes, read from fsys,
// rooted at the top of the repository: of each test, those of the harness
// directory of the package that owns it, its via/ only a file converter's,
// and of each perturbation's variants' inputs, those of the package that
// owns the perturbation, in every language. It returns too the paths of the files
// it leaves out of the archive's directory in each registry's harness
// directory, slash paths from the top, sorted: those no update of the
// package writes, the files the layout has no place for, and temp files.
// What else a harness directory has is the business of its package's run,
// which fails on it, as a stale entry or a file the layout has no place
// for.
func ReadDeclared(fsys fs.FS, d *registry.Declared, corpus, name string, a *archive.Archive) (*archive.Archive, []string, error) {
	return ReadDeclaredWith(func(dir, lang string) (*Files, error) { return Read(fsys, dir, lang, corpus, name) }, d, corpus, name, a)
}

// ReadDeclaredWith is ReadDeclared, reading the archive's files in each
// harness directory, dir, of the language lang, with read, which returns
// what Read would.
func ReadDeclaredWith(read func(dir, lang string) (*Files, error), d *registry.Declared, corpus, name string, a *archive.Archive) (*archive.Archive, []string, error) {
	writes := func(registry.Reg, archive.Member) bool { return false }
	if c := d.Corpus(corpus); c != nil {
		writes = declaredWrites(d, c, a)
	}
	var files [][]archive.Section
	var left []string
	for _, g := range d.Regs {
		dir := path.Join(registry.DirOf(g.Lang, g.Dir), ArchiveDir(corpus, name))
		f, err := read(registry.DirOf(g.Lang, g.Dir), g.Lang)
		if err != nil {
			return nil, nil, err
		}
		var written []archive.Section
		for _, s := range f.Sections {
			if m, _ := archive.ParseMember(s.Name); writes(g, m) {
				written = append(written, s)
			} else {
				left = append(left, dir+"/"+m.HarnessPath())
			}
		}
		for _, p := range slices.Concat(f.Unknown, f.Temps) {
			left = append(left, dir+"/"+p)
		}
		files = append(files, written)
	}
	m, err := Merge(a, files...)
	if err != nil {
		return nil, nil, err
	}
	slices.Sort(left)
	return m, left, nil
}

// declaredWrites returns whether, by the registries d, the update of the
// package of the registry g writes the file of the member m of an archive
// a of the corpus c.
func declaredWrites(d *registry.Declared, c *registry.Corpus, a *archive.Archive) func(g registry.Reg, m archive.Member) bool {
	variants := map[archive.InputID]bool{}
	for _, v := range a.Variants() {
		variants[v.ID] = true
	}
	owners := map[archive.TestID]registry.Reg{}
	for _, t := range d.Owned(c.Dir) {
		owners[t.ID] = *t.Owner
	}
	perturbations := map[archive.InputID]registry.Reg{}
	for _, cp := range c.Perturbations {
		perturbations[cp.ID] = cp.Owner
	}
	same := func(x, y registry.Reg) bool { return x.Lang == y.Lang && x.Dir == y.Dir }
	return func(g registry.Reg, m archive.Member) bool {
		in := m.Input()
		switch in.Kind() {
		case archive.Variant:
			if !variants[in] {
				return false
			}
		case archive.Perturbation:
			o, ok := perturbations[in]
			if !ok {
				return false
			}
			if t := m.Top(); t == archive.In || t == archive.Delete || t == archive.Declined {
				return same(o, g)
			}
		}
		o, ok := owners[m.Test()]
		if !ok || m.Top() == archive.Via && (d.Test(m.Test()).Converter == nil || !d.Test(m.Test()).Converter.File) {
			return false
		}
		return same(o, g)
	}
}

// Write removes, in dir, the directory of an archive in a harness
// directory on disk, each file of remove that is there, by its path below
// it, and then each directory that emptied, up to dir itself, and none
// above. It then writes the files of set, by their paths below dir, each
// whose bytes differ from the file there, straight over that file,
// unsynced. Only the update of the directory's package writes there, under
// the corpus root's lock, taken exclusively, and every reader of another
// package's files takes the lock shared, so no reader sees part of a file.
// A write cut short, as by a crash, leaves the file cut short, and the
// next normal run fails on it, as it compares the file with what its case
// gives. It removes first, so a file can take the place of a
// directory whose files it removes, and a directory that of a file, and a
// file whose name changes only in case is written once its old name is
// gone, on a disk that ignores case, which would find the old file under
// the new name.
func Write(dir string, set map[string][]byte, remove []string) error {
	emptied := map[string]bool{}
	for _, p := range remove {
		if err := os.Remove(filepath.Join(dir, filepath.FromSlash(p))); err != nil && !errors.Is(err, fs.ErrNotExist) {
			return err
		}
		for d := path.Dir(p); ; d = path.Dir(d) {
			emptied[d] = true
			if d == "." {
				break
			}
		}
	}
	if err := Prune(dir, emptied); err != nil {
		return err
	}
	// made has each directory a write made, or found there: an archive's
	// directory has many files in each, and making one costs a system call.
	made := map[string]bool{}
	for _, p := range slices.Sorted(maps.Keys(set)) {
		name := filepath.Join(dir, filepath.FromSlash(p))
		if old, err := os.ReadFile(name); err == nil && bytes.Equal(old, set[p]) {
			continue
		}
		if d := filepath.Dir(name); !made[d] {
			if err := os.MkdirAll(d, 0o755); err != nil {
				return err
			}
			made[d] = true
		}
		if err := os.WriteFile(name, set[p], 0o644); err != nil {
			return err
		}
	}
	return nil
}

// Prune removes each directory of dirs, slash paths below dir, that has
// nothing in it, the deepest first, and dir itself, ".", where it is among
// them and empty then. It removes no directory above dir.
func Prune(dir string, dirs map[string]bool) error {
	sorted := slices.SortedFunc(maps.Keys(dirs), func(a, b string) int {
		if n := strings.Count(b, "/") - strings.Count(a, "/"); n != 0 {
			return n
		}
		return strings.Compare(a, b)
	})
	// "." has no slash, as a directory one level down has none, so it
	// goes last of all.
	sorted = slices.DeleteFunc(sorted, func(d string) bool { return d == "." })
	if dirs["."] {
		sorted = append(sorted, ".")
	}
	for _, d := range sorted {
		name := filepath.Join(dir, filepath.FromSlash(d))
		entries, err := os.ReadDir(name)
		switch {
		case errors.Is(err, fs.ErrNotExist):
			continue
		case err != nil:
			return err
		case len(entries) > 0:
			continue
		}
		if err := os.Remove(name); err != nil && !errors.Is(err, fs.ErrNotExist) {
			return err
		}
	}
	return nil
}
