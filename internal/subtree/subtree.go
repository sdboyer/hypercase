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
	"github.com/sdboyer/hypercase/internal/root"
	"github.com/sdboyer/hypercase/internal/rootlock"
	"github.com/sdboyer/hypercase/internal/tempwrite"
	"github.com/sdboyer/hypercase/internal/walk"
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
// morphism's, and of each perturbation's variants' inputs, those of the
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
		if !ok || m.Top() == archive.Via && (d.Test(m.Test()).Morphism == nil || !d.Test(m.Test()).Morphism.File) {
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

// ReadArchive returns the archive at file, on disk, of the given name in
// the corpus, under the corpus root dir, on disk, merged with the members
// of its packed files that the registries of the corpus root's repository
// say each package's update writes, as ReadDeclared reads them: the archive
// the run's root-package check, its corpus checks and the report read, with
// every section an update writes in its place, in every language. It
// checks the corpus root's testdata/, then reads the registries from the
// top of the repository on disk, as a reader of the repository's tree reads
// them, once before it takes the corpus root's lock, whose file, in
// testdata/, a testdata/ that is a symbolic link never gets, nor a
// directory the registries refuse, or don't name as a corpus root; then the
// registries again, the archive's corpus directory, the archive and its
// packed files, all under the lock, shared, as rootlock says, so that it
// reads the packed files as one update left them. The archive it reads is
// the file of file's name in the corpus directory it lists, where file's
// directory is that one, through symbolic links or not, so that what it
// reads is in the directory it lists. It never returns an archive without a
// member of its packed files: a member no update writes, by the registries
// it reads, fails it. An update writes its package's registry outside the
// lock, by a temp file it then renames, before it takes the lock to rewrite
// the packed files, so a read while an update runs can fail on that temp
// file, or on members that update is about to remove.
//
// It returns no archive where a run would fail, and fails with the run's
// message: on a registry the set refuses, as refused says it; on registries
// that disagree; on a language none of whose registries records the
// root-package check; on a symbolic link in place of the corpus root's
// testdata/ or of the archive's corpus directory, or anywhere in that
// directory, the archive among them, and on an entry of the directory
// walk.Inputs refuses, as where the archive is no regular file; and on a
// packed file it can't read, one with git's conflict markers among them, or
// a symbolic link in a harness directory. It fails too where a run fails in
// another way: on a member of a packed file no update writes, by the
// registries, a perturbation's declined member that isn't UTF-8 among them,
// on which the run of the package whose harness directory has it fails; and
// on an archive that, merged with its packed files, has problems of form,
// as where one member's file is another's directory, which no run reads as
// it is. And it fails on a corpus root no registry names, a corpus no
// registry declares, and an archive with problems of form: an update writes
// no file of any of them, so the archive alone would pass for one with no
// outputs. It fails too on a file whose directory isn't the archive's
// corpus directory, which it doesn't read, as where that directory doesn't
// exist and its path isn't the corpus directory's. Where it fails because
// there is no archive at file, as where the corpus root's testdata/, the
// corpus directory or the file doesn't exist, its error wraps the one that
// says so, which errors.Is(err, fs.ErrNotExist) finds, and its message
// gives that error's reason, not the path on disk it names. Its messages
// name the corpus root rootName, and a registry, a package or a member by
// its path relative to base, a directory on disk, as the run's name them
// relative to the module root; the archive, by its path in the corpus
// directory, relative to base, once it finds file there, and before, by
// file's path, relative to base; and a packed file it can't read by its
// slash path from the repository's top, as the run's messages do too.
func ReadArchive(dir, corpus, name, file, rootName, base string) (*archive.Archive, error) {
	abs, err := filepath.Abs(file)
	if err != nil {
		return nil, fmt.Errorf("finding %s: %v", file, err)
	}
	shownFile := root.Rel(base, abs)
	top, rel, err := root.RepoOnDisk(dir)
	if errors.As(err, new(*root.NoRepoError)) {
		return nil, fmt.Errorf("%s has no registry: %v, and a repository's registries are at its top, so no update writes the files of %s.\nRead the archive in a git checkout of its repository.", rootName, err, shownFile)
	}
	if err != nil {
		return nil, fmt.Errorf("finding the repository of %s: %v", rootName, err)
	}
	at, err := root.ParseRepoDir(rel)
	if err != nil {
		return nil, fmt.Errorf("finding the repository of %s: %v", rootName, err)
	}
	shown := func(p string) string { return root.Rel(base, filepath.Join(top, filepath.FromSlash(p))) }
	fsys := os.DirFS(top)
	// declared reads the registries, and fails where a run would on them,
	// or where they don't declare the archive's corpus.
	declared := func() (*registry.Declared, error) {
		d, err := registry.ReadDeclared(fsys, at, false)
		var errs registry.SetErrors
		var ds registry.Disagreements
		switch {
		case errors.As(err, &errs):
			var msgs []string
			for _, e := range errs {
				msgs = append(msgs, refused(e, shown))
			}
			return nil, errors.New(strings.Join(msgs, "\n"))
		case errors.As(err, &ds):
			var msgs []string
			for _, e := range ds {
				msgs = append(msgs, fmt.Sprintf("the registries of %s disagree: %s\n%s", rootName, e.Fact, e.Fix))
			}
			return nil, errors.New(strings.Join(msgs, "\n"))
		case err != nil:
			return nil, fmt.Errorf("reading the registries of %s: %v", rootName, err)
		}
		if len(d.Regs) == 0 {
			return nil, fmt.Errorf("no registry names %s as its corpus root, so no update writes the files of %s.\nRun the update of each package whose tests read the archive: it writes the package's registry, then the archive's files.", rootName, shownFile)
		}
		if u := d.Unchecked(); len(u) > 0 {
			var msgs []string
			for _, e := range u {
				msgs = append(msgs, fmt.Sprintf("for %s, %v.\n%s", rootName, e, e.Fix()))
			}
			return nil, errors.New(strings.Join(msgs, "\n"))
		}
		if d.Corpus(corpus) == nil {
			return nil, fmt.Errorf("no registry of %s declares the directory %s/, as a corpus type's directory or the corpus of a suite over the raw input, so no update writes the files of %s.\nName an archive of a corpus that a package of the corpus root registers.", rootName, root.Corpus(corpus), shownFile)
		}
		return d, nil
	}
	td := root.TestdataIn(filepath.Join(top, filepath.FromSlash(at.Dir())))
	cdir := filepath.Join(td, corpus)
	// notIn refuses file, whose directory isn't cdir.
	notIn := func() error {
		return fmt.Errorf("%s isn't in %s/, the directory of its corpus under %s.\nName the archive by its path in that directory.", shownFile, root.Rel(base, cdir), rootName)
	}
	// absent is the failure where file's directory, or td, doesn't exist,
	// which err says: no archive is there, where file names one in cdir by
	// its text, and else file isn't in cdir.
	absent := func(err error) error {
		if filepath.Dir(abs) != cdir {
			return notIn()
		}
		return Missing(shownFile, err)
	}
	// linkError is the run's refusal of the symbolic links links, in td.
	linkError := func(links []string) error {
		reason, it := walk.LinkReason(td, links, func(p string) string { return root.Rel(base, p) })
		return fmt.Errorf("%s.\n"+walk.LinkFix+".", reason, it)
	}
	// testdataLink refuses a testdata/ that is a symbolic link, dangling or
	// not, as the run does.
	testdataLink := func() error {
		if fi, err := os.Lstat(td); err == nil && fi.Mode()&fs.ModeSymlink != 0 {
			return linkError([]string{td})
		}
		return nil
	}
	// listed lists the archive's corpus directory as the run lists it: a
	// symbolic link in place of testdata/ or of the directory, or anywhere
	// in it, fails it, and then an entry walk.Inputs refuses, each in the
	// run's words.
	listed := func() error {
		if err := testdataLink(); err != nil {
			return err
		}
		if _, err := os.Lstat(cdir); !errors.Is(err, fs.ErrNotExist) {
			links, err := walk.Links(cdir)
			if err != nil {
				return fmt.Errorf("reading %s: %v", root.Rel(base, cdir), err)
			}
			if len(links) > 0 {
				return linkError(links)
			}
		}
		var entry *walk.EntryError
		switch _, err := walk.Inputs(fsys, path.Join(at.Dir(), root.Corpus(corpus)), false); {
		case errors.As(err, &entry):
			return errors.New(entry.Message(shown(entry.Path)))
		case err != nil:
			return fmt.Errorf("reading %s: %v", root.Rel(base, cdir), err)
		}
		return nil
	}
	// Taking the lock makes its file, in testdata/, which a directory the
	// registries refuse, or don't name as a corpus root, never gets, and
	// nor does a testdata/ the run refuses: one that is a symbolic link
	// would have the file made where it links to, or fail the lock, where
	// it links to nothing. testdata/ is checked before the registries are
	// read, so that a testdata/ that is a symbolic link fails the read in
	// the run's words, whatever corpus the archive's path names. The
	// corpus's directory is listed under the lock alone, so a read lists
	// it once.
	if err := testdataLink(); err != nil {
		return nil, err
	}
	// A corpus root with no testdata/ has no archive, nor a place for the
	// lock's file.
	if _, err := os.Lstat(td); errors.Is(err, fs.ErrNotExist) {
		return nil, absent(err)
	}
	if _, err := declared(); err != nil {
		return nil, err
	}
	release, err := rootlock.Shared(root.LockIn(dir))
	if err != nil {
		return nil, fmt.Errorf("taking the lock of %s: %v", rootName, err)
	}
	defer release()
	d, err := declared()
	if err != nil {
		return nil, err
	}
	if err := listed(); err != nil {
		return nil, err
	}
	// The archive is the file of its name in the corpus's directory, as
	// listed, where file's directory is that one, through symbolic links
	// or not, so that the archive read is in the directory listed. From
	// here on, the messages name it by its path in that directory, as the
	// run's do.
	in, err := os.Stat(filepath.Dir(abs))
	switch {
	case errors.Is(err, fs.ErrNotExist):
		return nil, absent(err)
	case err != nil:
		return nil, fmt.Errorf("reading %s: %w.\nName an archive that exists, and that can be read.", shownFile, err)
	}
	if fi, err := os.Stat(cdir); err != nil || !os.SameFile(in, fi) {
		return nil, notIn()
	}
	file = filepath.Join(cdir, filepath.Base(abs))
	shownFile = root.Rel(base, file)
	data, err := os.ReadFile(file)
	switch {
	case errors.Is(err, fs.ErrNotExist):
		return nil, Missing(shownFile, err)
	case err != nil:
		return nil, fmt.Errorf("reading %s: %w.\nName an archive that exists, and that can be read.", shownFile, err)
	}
	a := archive.Parse(data)
	if ps := a.Check(); len(ps) > 0 {
		return nil, fmt.Errorf("%s has problems of form, so none of its cases run, and no update writes their files:\n%s\nFix the archive by hand.", shownFile, problemLines(ps))
	}
	// Of the members Read has no place for, a perturbation's declined
	// member is one whose bytes aren't UTF-8, by its location, as
	// ReadDeclared lists the members it leaves out.
	notText := map[string]bool{}
	merged, left, err := ReadDeclaredWith(func(dir, lang string) (*Files, error) {
		f, err := Read(fsys, dir, lang, corpus, name)
		if err == nil {
			for _, u := range f.Unknown {
				if m, err := archive.ParseHarnessPath(lang, u); err == nil && m.Top() == archive.Declined {
					notText[path.Join(dir, PackedFile(corpus, name))+"/"+u] = true
				}
			}
		}
		return f, err
	}, d, corpus, name, a)
	if err != nil {
		return nil, fmt.Errorf("reading the files of %s in the harness directories: %v", shownFile, err)
	}
	if len(left) > 0 {
		msgs := make([]string, len(left))
		for i, p := range left {
			if notText[p] {
				msgs[i] = fmt.Sprintf("%s is a perturbation's declined member, and its bytes aren't UTF-8: a declined member says, in text, why the perturbation declines the base.\nDelete it, or run hypercase strip, which removes it.", shown(p))
				continue
			}
			msgs[i] = fmt.Sprintf("%s is a member no update writes, by what the registries say.\nDelete it, or run hypercase strip, which removes it.", shown(p))
		}
		return nil, errors.New(strings.Join(msgs, "\n"))
	}
	if ps := merged.CheckWithWritten(); len(ps) > 0 {
		return nil, fmt.Errorf("%s, merged with its packed files, has problems of form:\n%s\nFix the packed files by hand.", shownFile, problemLines(ps))
	}
	return merged, nil
}

// Missing is the failure on an archive that isn't there, which err, an
// error that fs.ErrNotExist is, says, named shown: its message gives err's
// reason alone, and not the path on disk err may name, and it wraps that
// reason, so that errors.Is finds fs.ErrNotExist in it.
func Missing(shown string, err error) error {
	var pe *fs.PathError
	if errors.As(err, &pe) {
		err = pe.Err
	}
	return fmt.Errorf("reading %s: %w.\nName an archive that exists, and that can be read.", shown, err)
}

// problemLines lists problems of form, one a line, each indented, as the
// run lists them.
func problemLines(ps []archive.Problem) string {
	lines := make([]string, len(ps))
	for i, p := range ps {
		lines[i] = "  " + p.String()
	}
	return strings.Join(lines, "\n")
}

// refused says what a registry the set refuses is and how to end it, in
// the words of the run's message on it, for a reader that is no package's
// run: the run formats each of its messages at its own site, so the reader
// repeats them. shown names a slash path from the repository's top.
func refused(e *registry.SetError, shown func(string) string) string {
	reg := shown(e.Path)
	// dir is the harness directory of a refused registry, whose other
	// files go with it.
	dir := shown(path.Dir(e.Path)) + "/"
	ce := (*conflict.Error)(nil)
	switch {
	case errors.As(e.Err, &ce):
		return fmt.Sprintf("%s has git's conflict markers at byte %d. %s", reg, ce.Offset, conflict.Procedure)
	case errors.As(e.Err, new(*registry.StaleError)):
		return fmt.Sprintf("%s is a registry, and %v.\nDelete its harness directory, %s, or restore its package's tests.", reg, e.Err, dir)
	case errors.As(e.Err, new(*registry.TempError)):
		return fmt.Sprintf("%s is a temp file left by a write that was cut short.\nDelete it.", reg)
	case errors.As(e.Err, new(*registry.LinkError)):
		return fmt.Sprintf("%s is a registry, and %v.\nDelete its harness directory, %s, and run its package's tests by the package's real path.", reg, e.Err, dir)
	case errors.As(e.Err, new(*registry.OutsideError)):
		return fmt.Sprintf("%s is a registry, and %v.\nDelete its harness directory, %s, and pass hypercase.Root, in its package, a corpus root in the package's repository.", reg, e.Err, dir)
	case errors.As(e.Err, new(*registry.RootError)):
		return fmt.Sprintf("%s is a registry, and %v.\nDelete its harness directory, %s, and pass hypercase.Root, in its package, the corpus root's real path, a directory of the package's repository.", reg, e.Err, dir)
	case errors.As(e.Err, new(*registry.NoRegistryError)):
		return fmt.Sprintf("%s can't be read: %v, so the run can't tell what corpus root it names, or the update that writes it.\nDelete it, or run the update that writes its %s.", reg, e.Err, root.RegistryFile)
	case e.Unowned && path.Base(e.Path) == root.RegistryFile:
		return fmt.Sprintf("%s can't be read: %v, so the run can't tell what corpus root it names, or the update that writes it.\nFix the file, or delete its harness directory, %s.", reg, e.Err, dir)
	case e.Unowned:
		return fmt.Sprintf("%s can't be read: %v, so the run can't tell what corpus root it names, or the update that writes it.\nFix the file, or delete it.", reg, e.Err)
	}
	return fmt.Sprintf("%s can't be read: %v.\nRun the update of the %s package in %s to write it.", reg, e.Err, e.Lang, shown(e.Package.Dir()))
}
