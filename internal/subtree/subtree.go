// Package subtree reads and writes what updates write: the files of each
// package's harness directory, testdata/hypercase/<lang>/<harness>/ at
// the top of its repository, as a run, the report and every other reader
// take them. A harness directory has the package's registry,
// registry.json, its corpus checks' findings, under checks/, and a packed
// file for each archive it has members of, <corpus>/<archive>.hypercase,
// whose members are what the package's update writes for the archive's
// cases and variants, each named as archive.Member.HarnessPath names it.
// A reader merges the members of an archive's packed file in each harness
// directory it reads with the archive's sections, which people write,
// into one archive in memory, with the names an archive's grammar gives
// every section, as Merge does. A message names a member by its packed
// file's path, a slash and its name, as if the packed file were a
// directory.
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
	"github.com/sdboyer/hypercase/internal/conflict"
	"github.com/sdboyer/hypercase/internal/registry"
	"github.com/sdboyer/hypercase/internal/tempwrite"
)

// ChecksDir is the directory of a harness directory's findings, one file
// for each corpus check, named <check>.txt.
const ChecksDir = archive.ChecksDir

// PackedFile returns the path of an archive's packed file in a harness
// directory, below it: <corpus>/<archive>.hypercase.
func PackedFile(corpus, name string) string { return corpus + "/" + name + Ext }

// ArchiveOf returns the name of the archive whose packed file has the
// given name, an entry of a corpus's directory in a harness directory, and
// whether it is one: the name of an archive with Ext after it.
func ArchiveOf(entry string) (string, bool) {
	name, ok := strings.CutSuffix(entry, Ext)
	return name, ok && archive.ValidName(name)
}

// SplitMember returns the packed file and the member's name of p, a
// member's location as a message names it: the packed file's slash path,
// a slash and the member's name. It reports whether p is one: whether it
// has a packed file's name, <archive>.hypercase, before a slash.
func SplitMember(p string) (file, name string, ok bool) {
	for i := 0; ; {
		j := strings.Index(p[i:], Ext+"/")
		if j < 0 {
			return "", "", false
		}
		file, name = p[:i+j+len(Ext)], p[i+j+len(Ext)+1:]
		if _, ok := ArchiveOf(path.Base(file)); ok && name != "" {
			return file, name, true
		}
		i += j + len(Ext)
	}
}

// Files is what a harness directory of one language has for one archive:
// the members of its packed file the layout places, and those it has no
// place for.
type Files struct {
	// Sections are the members the layout places, each named as the
	// archive's grammar names it, by [archive.ParseHarnessPath], in the
	// packed file's order.
	Sections []archive.Section
	// Unknown are the names of the members the layout has no place for,
	// in the packed file's order, which is sorted.
	Unknown []string
}

// A LinkError is a symbolic link in a harness directory, which no reader
// follows, since a revision's tree has no files under one.
type LinkError struct {
	Path string // its slash path in the tree read
}

func (e *LinkError) Error() string {
	return fmt.Sprintf("%s is a symbolic link, and a revision's tree has no files under a link, so only a reader of the files on disk would find what it links to", e.Path)
}

// A NotDirError is a file other than a directory where a harness
// directory, or a corpus's directory in one, would be. The report lists
// one in a harness directory as a file the layout has no place for, and
// every other reader refuses it.
type NotDirError struct {
	Path   string // its slash path in the tree read
	Corpus bool   // whether it is where a corpus's directory would be
}

func (e *NotDirError) Error() string {
	if e.Corpus {
		return fmt.Sprintf("%s is no directory, and a harness directory has a directory for each corpus, of its archives' packed files", e.Path)
	}
	return fmt.Sprintf("%s is no directory, and a package's harness directory is one", e.Path)
}

// Read returns the members the harness directory dir, a slash path in
// fsys, of the language lang, has for the archive of the given name in the
// corpus: those of its packed file, <corpus>/<archive>.hypercase. An
// archive with no packed file there has no members. A symbolic link in
// place of the packed file, of the corpus's directory or of the harness
// directory is a *LinkError, another file that isn't a directory in place
// of either directory is a *NotDirError, and a packed file Unpack can't
// read is the *FormatError or *conflict.Error it gives, with its path. A
// member the layout has no place for, by archive.ParseHarnessPath, is
// unknown, and so is a declined member that isn't UTF-8, which a reason
// is not.
func Read(fsys fs.FS, dir, lang, corpus, name string) (*Files, error) {
	file := path.Join(dir, PackedFile(corpus, name))
	f := &Files{}
	for _, p := range []string{dir, path.Join(dir, corpus), file} {
		switch fi, err := fs.Lstat(fsys, p); {
		case errors.Is(err, fs.ErrNotExist):
			return f, nil
		case err != nil:
			return nil, err
		case fi.Mode()&fs.ModeSymlink != 0:
			return nil, &LinkError{Path: p}
		case p != file && !fi.IsDir():
			return nil, &NotDirError{Path: p, Corpus: p != dir}
		case p == file && !fi.Mode().IsRegular():
			return nil, fmt.Errorf("%s is no file, and a harness directory has an archive's members in a file, %s", p, PackedFile(corpus, "<archive>"))
		}
	}
	data, err := fs.ReadFile(fsys, file)
	if err != nil {
		return nil, err
	}
	ms, err := Unpack(data)
	named(err, file)
	if err != nil {
		return nil, err
	}
	for _, mb := range ms {
		m, err := archive.ParseHarnessPath(lang, mb.Name)
		if err != nil || m.Top() == archive.Declined && !utf8.Valid(mb.Data) {
			f.Unknown = append(f.Unknown, mb.Name)
			continue
		}
		f.Sections = append(f.Sections, archive.Section{Name: m.String(), Data: mb.Data})
	}
	return f, nil
}

// named gives err, an error of Unpack, the slash path of the packed file
// it read, where it is a *FormatError or a *conflict.Error.
func named(err error, file string) {
	if fe := (*FormatError)(nil); errors.As(err, &fe) {
		fe.Path = file
	}
	if ce := (*conflict.Error)(nil); errors.As(err, &ce) {
		ce.Path = file
	}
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
// of the given name in the corpus, merged with the members of its packed
// files that the registries d say each package's update writes, read from
// fsys, rooted at the top of the repository: of each test, those of the
// harness directory of the package that owns it, its via/ only a file
// converter's, and of each perturbation's variants' inputs, those of the
// package that owns the perturbation, in every language. It returns too
// the members it leaves out of the archive's packed file in each
// registry's harness directory, each by its packed file's slash path from
// the top, a slash and its name, sorted: those no update of the package
// writes, and those the layout has no place for. What else a harness
// directory has is the business of its package's run, which fails on it,
// as a stale entry or a file or member the layout has no place for.
func ReadDeclared(fsys fs.FS, d *registry.Declared, corpus, name string, a *archive.Archive) (*archive.Archive, []string, error) {
	return ReadDeclaredWith(func(dir, lang string) (*Files, error) { return Read(fsys, dir, lang, corpus, name) }, d, corpus, name, a)
}

// ReadDeclaredWith is ReadDeclared, reading the archive's members in each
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
		file := path.Join(registry.DirOf(g.Lang, g.Dir), PackedFile(corpus, name))
		f, err := read(registry.DirOf(g.Lang, g.Dir), g.Lang)
		if err != nil {
			return nil, nil, err
		}
		var written []archive.Section
		for _, s := range f.Sections {
			if m, _ := archive.ParseMember(s.Name); writes(g, m) {
				written = append(written, s)
			} else {
				left = append(left, file+"/"+m.HarnessPath())
			}
		}
		for _, u := range f.Unknown {
			left = append(left, file+"/"+u)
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

// Rewrite changes the members of the packed file at file, on disk, by
// edit, which gets them by name, and may set and delete them. It writes
// the file only where its bytes change, through a temp file renamed over
// it, unsynced, as tempwrite.Unsynced writes one, and removes it, with
// its corpus's directory where that empties, where no member is left. A
// packed file that isn't there has no members, and one Unpack can't read
// is the error it gives, with its path, and nothing written. Only the update of the
// directory's package writes there, under the corpus root's lock, taken
// exclusively, as rootlock says, and a reader gets the old file or the
// new one, never part of one. A crash soon after the rename can leave the
// file cut short, and the next normal run fails on it.
func Rewrite(file string, edit func(members map[string][]byte)) error {
	old, err := os.ReadFile(file)
	if err != nil && !errors.Is(err, fs.ErrNotExist) {
		return err
	}
	exists := err == nil
	ms, err := Unpack(old)
	named(err, filepath.ToSlash(file))
	if err != nil {
		return err
	}
	members := make(map[string][]byte, len(ms))
	for _, m := range ms {
		members[m.Name] = m.Data
	}
	edit(members)
	if len(members) == 0 {
		if !exists {
			return nil
		}
		if err := os.Remove(file); err != nil {
			return err
		}
		return Prune(filepath.Dir(file), map[string]bool{".": true})
	}
	data, err := Pack(members)
	if err != nil {
		return err
	}
	if exists && bytes.Equal(old, data) {
		return nil
	}
	if err := os.MkdirAll(filepath.Dir(file), 0o755); err != nil {
		return err
	}
	return tempwrite.Unsynced(file, data)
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
