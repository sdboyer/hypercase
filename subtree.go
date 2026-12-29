package hypercase

import (
	"bytes"
	"errors"
	"fmt"
	"io/fs"
	"os"
	"path"
	"path/filepath"
	"slices"
	"strings"
	"sync"
	"testing"

	"github.com/sdboyer/hypercase/archive"
	"github.com/sdboyer/hypercase/internal/lang"
	"github.com/sdboyer/hypercase/internal/registry"
	introot "github.com/sdboyer/hypercase/internal/root"
	"github.com/sdboyer/hypercase/internal/rootlock"
	"github.com/sdboyer/hypercase/internal/subtree"
)

// A harnessFS is the tree at the top of the repository on disk, as a run
// reads the files of harness directories from it. It reads each
// directory's entries and each file of the run's own harness directory
// once, and keeps them: a run reads its own harness directory for its
// stale step, for its cases' inputs and for its corpus checks, so without
// it the run would read each file three times. It reads other packages'
// harness directories afresh each time, as their updates may write them
// while the run reads: what it kept of them would be older than those
// writes, and a listing would name files they have since deleted. forget
// forgets what it kept, once the run writes in its own directory.
type harnessFS struct {
	fsys   fs.FS
	dir    string // the run's own harness directory, a slash path
	mu     sync.Mutex
	stats  map[string]read[fs.FileInfo]
	lstats map[string]read[fs.FileInfo]
	dirs   map[string]read[[]fs.DirEntry]
	files  map[string]read[[]byte]
}

// A read is what reading one name gave: a value, or an error, which a
// harnessFS keeps too, since most archives have no directory in most
// harness directories.
type read[T any] struct {
	v   T
	err error
}

func newHarnessFS(fsys fs.FS, dir string) *harnessFS {
	return &harnessFS{fsys: fsys, dir: dir, stats: map[string]read[fs.FileInfo]{}, lstats: map[string]read[fs.FileInfo]{}, dirs: map[string]read[[]fs.DirEntry]{}, files: map[string]read[[]byte]{}}
}

// kept returns what reading name gave. For a name in h's directory, it
// returns it from m where h read it before, or reads it with get, and
// keeps what that gives, under h's lock, so a forget never comes between
// a read and its keeping. It reads any other name with get.
func kept[T any](h *harnessFS, m map[string]read[T], name string, get func() (T, error)) (T, error) {
	if name != h.dir && !strings.HasPrefix(name, h.dir+"/") {
		return get()
	}
	h.mu.Lock()
	defer h.mu.Unlock()
	if r, ok := m[name]; ok {
		return r.v, r.err
	}
	v, err := get()
	m[name] = read[T]{v, err}
	return v, err
}

func (h *harnessFS) Open(name string) (fs.File, error) { return h.fsys.Open(name) }

func (h *harnessFS) Stat(name string) (fs.FileInfo, error) {
	return kept(h, h.stats, name, func() (fs.FileInfo, error) { return fs.Stat(h.fsys, name) })
}

// Lstat and ReadLink make h an fs.ReadLinkFS, so fs.Lstat finds a link
// where Stat would follow it.
func (h *harnessFS) Lstat(name string) (fs.FileInfo, error) {
	return kept(h, h.lstats, name, func() (fs.FileInfo, error) { return fs.Lstat(h.fsys, name) })
}

func (h *harnessFS) ReadLink(name string) (string, error) { return fs.ReadLink(h.fsys, name) }

func (h *harnessFS) ReadDir(name string) ([]fs.DirEntry, error) {
	es, err := kept(h, h.dirs, name, func() ([]fs.DirEntry, error) { return fs.ReadDir(h.fsys, name) })
	return slices.Clone(es), err
}

func (h *harnessFS) ReadFile(name string) ([]byte, error) {
	data, err := kept(h, h.files, name, func() ([]byte, error) { return fs.ReadFile(h.fsys, name) })
	return bytes.Clone(data), err
}

// forget forgets everything h kept.
func (h *harnessFS) forget() {
	h.mu.Lock()
	defer h.mu.Unlock()
	clear(h.stats)
	clear(h.lstats)
	clear(h.dirs)
	clear(h.files)
}

// owners are the packages that own the file converters and the
// perturbations a package uses, by their directories from the top of the
// repository: a run reads those files from their harness directories.
type owners struct {
	converters    map[string]introot.RepoDir            // by converter
	perturbations map[string]map[string]introot.RepoDir // by corpus directory, then perturbation
}

// setOwners finds, in d, the corpus root's registries merged, the package
// in this language that owns each file converter and each perturbation
// the package uses. Where d is nil, as where the registries can't be
// read, it finds none, and the run reads its own harness directory alone.
func (r *runner) setOwners(d *registry.Declared) {
	r.owners = owners{converters: map[string]introot.RepoDir{}, perturbations: map[string]map[string]introot.RepoDir{}}
	if d == nil {
		return
	}
	for _, l := range r.converters {
		if l.owned || !l.file {
			continue
		}
		if t := d.Test(archive.NewTestID(l.name, lang.Go)); t != nil && t.Owner != nil {
			r.owners.converters[l.name] = t.Owner.Dir
		}
	}
	for _, p := range r.plans {
		c := d.Corpus(p.root.dir)
		if c == nil {
			continue
		}
		for _, tr := range p.root.perturbations {
			if r.owned[tr] {
				continue
			}
			for _, cp := range c.Perturbations {
				if cp.ID == archive.PerturbationID(tr.name, lang.Go) {
					if r.owners.perturbations[p.root.dir] == nil {
						r.owners.perturbations[p.root.dir] = map[string]introot.RepoDir{}
					}
					r.owners.perturbations[p.root.dir][tr.name] = cp.Owner.Dir
				}
			}
		}
	}
}

// written is what the package's update writes in its harness directory
// for one corpus: the tests whose files it writes under out/<test>/, the
// file converters whose products it writes under via/<converter>/, the
// perturbations the corpus's type lists, under each of which it writes
// its tests' files, and those it owns, whose variants' inputs it writes.
type written struct {
	dir              string // the corpus's directory
	shown            string // the corpus's directory from the module root, with a final slash, as a message names it
	tests, files     map[string]bool
	listed, perturbs map[string]bool
	variants         map[string]bool // the archive's hand-written variants, or nil to judge none
}

// writtenFor returns what the package's update writes for the corpus of
// the plan p.
func (r *runner) writtenFor(p *plan) written {
	w := written{dir: p.root.dir, shown: r.root.Corpus(p.root.dir) + "/", tests: map[string]bool{}, files: map[string]bool{}, listed: map[string]bool{}, perturbs: map[string]bool{}}
	for _, test := range p.tests {
		w.tests[test.name] = true
		if test.converter != nil && test.converter.file {
			w.files[test.name] = true
		}
	}
	for _, tr := range p.root.perturbations {
		w.listed[tr.name] = true
		if r.owned[tr] {
			w.perturbs[tr.name] = true
		}
	}
	return w
}

// forArchive returns w for one archive of the corpus, a, whose
// hand-written variants it judges where formOK says its check passed.
func (w written) forArchive(a *archive.Archive, formOK bool) written {
	w.variants = nil
	if formOK {
		w.variants = map[string]bool{}
		for _, v := range a.Variants() {
			if v.ID.Kind() == archive.Variant {
				w.variants[v.ID.Name()] = true
			}
		}
	}
	return w
}

// stale returns the entry of an archive's directory in the package's
// harness directory, a directory with a final slash or a file, that has the
// file of m, where no update of the package writes it any longer, and
// why; or "" where it does.
func (w written) stale(m archive.Member) (entry, why string) {
	in := m.Input()
	prefix := in.HarnessPrefix()
	switch in.Kind() {
	case archive.Variant:
		if w.variants != nil && !w.variants[in.Name()] {
			return prefix, fmt.Sprintf("the archive lists no hand-written variant %s", in.Name())
		}
	case archive.Perturbation:
		switch {
		case !w.listed[in.Name()]:
			return prefix, fmt.Sprintf("the corpus type of %s lists no perturbation %s", w.shown, in.Name())
		case m.Top() == archive.In && !w.perturbs[in.Name()]:
			return prefix + archive.In + "/", fmt.Sprintf("the package doesn't own the perturbation %s, so its update writes none of its variants' inputs", in.Name())
		case (m.Top() == archive.Delete || m.Top() == archive.Declined) && !w.perturbs[in.Name()]:
			return m.HarnessPath(), fmt.Sprintf("the package doesn't own the perturbation %s, so its update writes none of its variants' inputs", in.Name())
		}
	}
	switch name := m.Test().Name(); {
	case m.Top() == archive.Out && !w.tests[name]:
		return prefix + archive.Out + "/" + name + "/", fmt.Sprintf("the package owns no test %s over %s", name, w.shown)
	case m.Top() == archive.Via && !w.files[name]:
		return prefix + archive.Via + "/" + name + "/", fmt.Sprintf("the package owns no file converter %s over %s", name, w.shown)
	}
	return "", ""
}

// readInput returns the archive a, of the given name in the corpus,
// merged with the files the run reads of it: those of the package's
// harness directory that its update still writes, and those of each
// file converter and perturbation it uses, from the harness directory of
// the package that owns it, but for those of a hand-written variant the
// archive no longer lists. It returns the package's own files too, by
// their members' names. What else a harness directory has is the
// business of the stale check of the package whose directory it is.
// Where it reads another package's directory, it takes the corpus root's
// lock shared around its reads, as rootlock says.
func (r *runner) readInput(p *plan, name string, a *archive.Archive, formOK bool) (*archive.Archive, map[string][]byte, error) {
	fsys := r.harnessFS
	corpus := p.root.dir
	owners := r.ownersOf(corpus)
	if len(owners) > 0 {
		release, err := rootlock.Shared(r.lockPath())
		if err != nil {
			return nil, nil, fmt.Errorf("taking the lock of %s: %v", r.rootName(), err)
		}
		defer release()
	}
	own, err := subtree.Read(fsys, r.harness, lang.Go, corpus, name)
	if err != nil {
		return nil, nil, err
	}
	w := r.writtenFor(p).forArchive(a, formOK)
	ownFiles := map[string][]byte{}
	var mine []archive.Section
	for _, s := range own.Sections {
		m, _ := archive.ParseMember(s.Name)
		if entry, _ := w.stale(m); entry == "" {
			mine = append(mine, s)
			ownFiles[s.Name] = s.Data
		}
	}
	files := [][]archive.Section{mine}
	variants := map[archive.InputID]bool{}
	for _, v := range a.Variants() {
		variants[v.ID] = true
	}
	for _, o := range owners {
		f, err := subtree.Read(fsys, registry.DirOf(lang.Go, o), lang.Go, corpus, name)
		if err != nil {
			return nil, nil, err
		}
		var theirs []archive.Section
		for _, s := range f.Sections {
			m, _ := archive.ParseMember(s.Name)
			if in := m.Input(); in.Kind() == archive.Variant && !variants[in] {
				continue
			}
			if r.ownedBy(corpus, m, o) {
				theirs = append(theirs, s)
			}
		}
		files = append(files, theirs)
	}
	merged, err := subtree.Merge(a, files...)
	if err != nil {
		return nil, nil, err
	}
	return merged, ownFiles, nil
}

// readMerged returns the archive a, of the given name in the corpus,
// merged with the files of every package's harness directory that d
// declares, as subtree.ReadDeclared reads them, under the corpus root's
// lock, shared, as rootlock says.
func (r *runner) readMerged(d *registry.Declared, corpus, name string, a *archive.Archive) (*archive.Archive, error) {
	release, err := rootlock.Shared(r.lockPath())
	if err != nil {
		return nil, fmt.Errorf("taking the lock of %s: %v", r.rootName(), err)
	}
	defer release()
	merged, _, err := subtree.ReadDeclared(r.harnessFS, d, corpus, name, a)
	return merged, err
}

// ownersOf returns the packages whose harness directories the run reads
// the files of the corpus's file converters and perturbations from, each
// once, in order.
func (r *runner) ownersOf(corpus string) []introot.RepoDir {
	var ds []introot.RepoDir
	add := func(d introot.RepoDir) {
		if d != r.pkgAt && !slices.Contains(ds, d) {
			ds = append(ds, d)
		}
	}
	for _, d := range r.owners.converters {
		add(d)
	}
	for _, d := range r.owners.perturbations[corpus] {
		add(d)
	}
	slices.SortFunc(ds, func(a, b introot.RepoDir) int { return strings.Compare(a.Dir(), b.Dir()) })
	return ds
}

// ownedBy reports whether the package in o owns what the member m, of the
// corpus, is a file of, for the run to read: a case's file or a product's
// of a file converter the package uses, or the inputs of the variant of a
// perturbation it uses.
func (r *runner) ownedBy(corpus string, m archive.Member, o introot.RepoDir) bool {
	switch m.Top() {
	case archive.Out, archive.Via:
		d, ok := r.owners.converters[m.Test().Name()]
		return ok && d == o
	case archive.In, archive.Delete, archive.Declined:
		in := m.Input()
		d, ok := r.owners.perturbations[corpus][in.Name()]
		return in.Kind() == archive.Perturbation && ok && d == o
	}
	return false
}

// A staleEntry is a file or directory of the package's harness directory
// that no update of the package writes any longer, by its slash path from
// the harness directory, a directory's with a final slash, and why.
type staleEntry struct{ path, why string }

// staleFiles finds what the package's harness directory has that no
// update of the package writes any longer, from what the package
// registers and the archives read lists, which no -run or -skip changes: a
// corpus the package registers no type of, an archive's directory whose
// archive is gone, a hand-written variant the archive no longer lists, a
// test, file converter or perturbation the package no longer registers or
// owns, and a corpus check it no longer registers. An update deletes each
// such stale entry, and a normal run fails on each, naming the update.
// Both fail on a file the layout has no place for, or whose name a
// checkout can't keep, which only a person deletes, as hypercase strip
// does, and on a temp file a write left.
//
// It runs before any case does, so no write of the update is in flight in
// the harness directory while it deletes.
func (r *runner) staleFiles(t *testing.T, read map[*plan][]readArchive) {
	t.Helper()
	dir := filepath.Join(r.top, filepath.FromSlash(r.harness))
	entries, err := os.ReadDir(dir)
	switch {
	case errors.Is(err, fs.ErrNotExist):
		return
	case err != nil:
		t.Errorf("reading %s: %v", r.inTop(r.harness), err)
		return
	}
	corpora := map[string]*plan{}
	for p := range read {
		corpora[p.root.dir] = p
	}
	var stale, unportable []staleEntry
	var unknown, temps []string
	for _, e := range entries {
		name := e.Name()
		switch {
		case name == introot.RegistryFile, archive.IsTempOf(name, introot.RegistryFile):
			// The registry's check judges it.
		case archive.IsTemp(name):
			temps = append(temps, name)
		case name == subtree.ChecksDir && e.IsDir():
			s, u, tp, err := r.staleFindings(dir)
			if err != nil {
				t.Errorf("reading %s: %v", r.inTop(path.Join(r.harness, name)), err)
				return
			}
			stale, unknown, temps = append(stale, s...), append(unknown, u...), append(temps, tp...)
		case !e.IsDir() || !archive.ValidCorpusDir(name):
			unknown = append(unknown, name)
		case corpora[name] == nil:
			stale = append(stale, staleEntry{name + "/", fmt.Sprintf("the package registers no corpus type of %s/", r.root.Corpus(name))})
		default:
			s, u, tp, up, err := r.staleArchives(dir, corpora[name], read[corpora[name]])
			if err != nil {
				t.Errorf("reading %s: %v", r.inTop(path.Join(r.harness, name)), err)
				return
			}
			stale, unknown, temps, unportable = append(stale, s...), append(unknown, u...), append(temps, tp...), append(unportable, up...)
		}
	}
	shown := func(p string) string {
		s := r.inTop(path.Join(r.harness, p))
		if strings.HasSuffix(p, "/") {
			s += "/"
		}
		return s
	}
	for _, p := range temps {
		t.Errorf("%s is a temp file left by a write that was cut short.\nDelete it.", shown(p))
	}
	for _, p := range unknown {
		t.Errorf("%s is a file a harness directory has no place for: %s.\nDelete it, or run hypercase strip, which removes it.", shown(p), noPlace)
	}
	for _, e := range unportable {
		t.Errorf("%s is a file whose name a checkout can't keep, so no update wrote it, and no run reads it: %s.\nDelete it, or run hypercase strip, which removes it.", shown(e.path), e.why)
	}
	if !r.update {
		for _, e := range stale {
			t.Errorf("%s is left by an update, and no update of the package writes it any longer: %s.\nRun %s to delete it.", shown(e.path), e.why, r.updateCmd())
		}
		return
	}
	if len(stale) == 0 {
		return
	}
	defer r.harnessFS.forget()
	// The lock is in the corpus root's testdata/. Where that is missing,
	// the root has no archive whose files anyone reads, and the deletions
	// take no lock.
	if _, err := os.Stat(filepath.Dir(r.lockPath())); !errors.Is(err, fs.ErrNotExist) {
		release, err := rootlock.Exclusive(r.lockPath())
		if err != nil {
			t.Errorf("taking the lock of %s to delete what no update writes: %v", r.rootName(), err)
			return
		}
		defer release()
	}
	emptied := map[string]bool{}
	for _, e := range stale {
		if err := os.RemoveAll(filepath.Join(dir, filepath.FromSlash(e.path))); err != nil {
			t.Errorf("deleting %s: %v", shown(e.path), err)
			return
		}
		for d := path.Dir(strings.TrimSuffix(e.path, "/")); d != "."; d = path.Dir(d) {
			emptied[d] = true
		}
	}
	if err := subtree.Prune(dir, emptied); err != nil {
		t.Errorf("deleting the directories it emptied in %s: %v", r.inTop(r.harness), err)
	}
}

// noPlace says what a harness directory has, in a message about a file it
// has no place for.
const noPlace = "a harness directory has registry.json, checks/<check>.txt for each corpus check, and the files of each archive's cases under <corpus>/<archive>/"

// staleArchives finds the stale entries, the files the layout has no place
// for, the temp files, and the files whose names a checkout can't keep,
// each with why, under the directory of one corpus, that of the plan p, in
// the harness directory dir, on disk, as staleFiles says, where read are
// the corpus's archives.
func (r *runner) staleArchives(dir string, p *plan, read []readArchive) (stale []staleEntry, unknown, temps []string, unportable []staleEntry, err error) {
	corpus := p.root.dir
	entries, err := os.ReadDir(filepath.Join(dir, corpus))
	if err != nil {
		return nil, nil, nil, nil, err
	}
	listed := map[string]readArchive{}
	for _, ra := range read {
		listed[ra.name] = ra
	}
	w := r.writtenFor(p)
	for _, e := range entries {
		name := e.Name()
		rel := corpus + "/" + name
		ra, ok := listed[name]
		switch {
		case archive.IsTemp(name):
			temps = append(temps, rel)
			continue
		case !e.IsDir() || !archive.ValidName(name):
			unknown = append(unknown, rel)
			continue
		case !ok:
			stale = append(stale, staleEntry{rel + "/", fmt.Sprintf("%s is gone", r.root.Archive(corpus, name))})
			continue
		case ra.a == nil:
			continue
		}
		f, err := subtree.Read(r.harnessFS, r.harness, lang.Go, corpus, name)
		if err != nil {
			return nil, nil, nil, nil, err
		}
		for _, u := range f.Unknown {
			if why, ok := f.Unportable[u]; ok {
				unportable = append(unportable, staleEntry{rel + "/" + u, why})
				continue
			}
			unknown = append(unknown, rel+"/"+u)
		}
		for _, tp := range f.Temps {
			temps = append(temps, rel+"/"+tp)
		}
		wa := w.forArchive(ra.a, ra.formOK)
		seen := map[string]bool{}
		for _, s := range f.Sections {
			m, _ := archive.ParseMember(s.Name)
			entry, why := wa.stale(m)
			if entry == "" || seen[entry] {
				continue
			}
			seen[entry] = true
			stale = append(stale, staleEntry{rel + "/" + entry, why})
		}
	}
	return stale, unknown, temps, unportable, nil
}

// staleFindings finds the stale entries, the files the layout has no
// place for and the temp files under the harness directory dir's checks/,
// on disk: the findings of a corpus check the package no longer registers
// are stale.
func (r *runner) staleFindings(dir string) (stale []staleEntry, unknown, temps []string, err error) {
	entries, err := os.ReadDir(filepath.Join(dir, subtree.ChecksDir))
	if err != nil {
		return nil, nil, nil, err
	}
	for _, e := range entries {
		rel := subtree.ChecksDir + "/" + e.Name()
		name, ok := strings.CutSuffix(e.Name(), ".txt")
		switch {
		case archive.IsTemp(e.Name()):
			temps = append(temps, rel)
		case !ok || !e.Type().IsRegular() || !archive.ValidName(name):
			unknown = append(unknown, rel)
		case !slices.ContainsFunc(r.checks, func(c Check) bool { return c.Name == name }):
			stale = append(stale, staleEntry{rel, fmt.Sprintf("the package registers no corpus check, hypothesis or cross-check %s", name)})
		}
	}
	return stale, unknown, temps, nil
}

// shown names a section of a merged input in a message: one an update
// writes by its file's path below the archive's directory in a harness
// directory, and any other by its name.
func shown(name string) string {
	if m, err := archive.ParseMember(name); err == nil && !m.HandWritten() {
		return m.HarnessPath()
	}
	return name
}

// shownProblem is a problem of form of a merged input, in a message, its
// section shown as shown names it.
func shownProblem(p archive.Problem) string {
	p.Section = shown(p.Section)
	return p.String()
}

// shownProblems lists problems of form of a merged input, one a line, each
// indented, as shownProblem shows it.
func shownProblems(ps []archive.Problem) string {
	lines := make([]string, len(ps))
	for i, p := range ps {
		lines[i] = "  " + shownProblem(p)
	}
	return strings.Join(lines, "\n")
}
