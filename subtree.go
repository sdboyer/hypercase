package hypercase

import (
	"errors"
	"fmt"
	"io/fs"
	"maps"
	"os"
	"path"
	"path/filepath"
	"runtime"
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

// A harnessFS reads the members of archives' packed files in the harness
// directories of the repository on disk, as subtree.Read reads them. It
// reads an archive's packed file in the run's own harness directory once,
// and keeps what it read: a run reads it for the root-package check, its
// stale step, its hypercases' inputs and its corpus checks, so without it the
// run would read each packed file once for each. It reads an archive's
// packed file in another package's harness directory afresh each time, as
// that package's update may write it whenever the run lets go of the
// corpus root's lock: what it kept would be older than that write. forget
// forgets what it kept, once the run writes in its own directory.
//
// It keeps the run's own members for the whole run, though the run lets
// go of the lock between its reads, on the assumption that only the
// package's own update writes the package's harness directory. A strip,
// or a second update of the same package, run at the same time breaks
// that assumption: what it kept is then older than the packed file, and
// the run can leave a member missing. The next normal run reports the
// member, and an update writes it again.
type harnessFS struct {
	fsys fs.FS
	dir  string // the run's own harness directory, a slash path
	mu   sync.Mutex
	kept map[[2]string]*keptArchive // by corpus and archive
}

// A keptArchive is what reading one archive's packed file in the run's
// own harness directory gave, once done is closed: its members, or an
// error, which a harnessFS keeps too.
type keptArchive struct {
	done chan struct{}
	f    *subtree.Files
	err  error
}

func newHarnessFS(fsys fs.FS, dir string) *harnessFS {
	return &harnessFS{fsys: fsys, dir: dir, kept: map[[2]string]*keptArchive{}}
}

// read returns the members of the archive of the given name in the
// corpus, in the harness directory dir of the language lng, as
// subtree.Read does.
// Each caller gets its own Files, whose sections' bytes it may read and
// not change.
func (h *harnessFS) read(dir, lng, corpus, name string) (*subtree.Files, error) {
	if dir != h.dir {
		return subtree.Read(h.fsys, dir, lng, corpus, name)
	}
	k := [2]string{corpus, name}
	h.mu.Lock()
	ka, ok := h.kept[k]
	if !ok {
		ka = &keptArchive{done: make(chan struct{})}
		h.kept[k] = ka
	}
	h.mu.Unlock()
	if !ok {
		ka.f, ka.err = subtree.Read(h.fsys, dir, lng, corpus, name)
		close(ka.done)
	}
	<-ka.done
	if ka.err != nil {
		return nil, ka.err
	}
	f := *ka.f
	f.Sections, f.Unknown = slices.Clone(f.Sections), slices.Clone(f.Unknown)
	return &f, nil
}

// prefetch reads the packed file of each archive of names in the corpus,
// in the run's own harness directory, as read does, several archives at
// once, and returns once it has read them all, so the reads of them that
// follow find them kept. Each read is a few system calls, which reads one
// after another would wait on in turn.
func (h *harnessFS) prefetch(corpus string, names []string) {
	var wg sync.WaitGroup
	next := make(chan string)
	for range min(runtime.GOMAXPROCS(0), len(names)) {
		wg.Go(func() {
			for name := range next {
				h.read(h.dir, lang.Go, corpus, name)
			}
		})
	}
	for _, name := range names {
		next <- name
	}
	close(next)
	wg.Wait()
}

// forget forgets everything h kept.
func (h *harnessFS) forget() {
	h.mu.Lock()
	defer h.mu.Unlock()
	clear(h.kept)
}

// owners are the packages that own the file morphisms and the
// perturbations a package uses, by their directories from the top of the
// repository: a run reads those files from their harness directories.
type owners struct {
	morphisms     map[string]introot.RepoDir            // by morphism
	perturbations map[string]map[string]introot.RepoDir // by corpus directory, then perturbation
}

// setOwners finds, in d, the corpus root's registries merged, the package
// in this language that owns each file morphism and each perturbation
// the package uses. Where d is nil, as where the registries can't be
// read, it finds none, and the run reads its own harness directory alone.
func (r *runner) setOwners(d *registry.Declared) {
	r.owners = owners{morphisms: map[string]introot.RepoDir{}, perturbations: map[string]map[string]introot.RepoDir{}}
	if d == nil {
		return
	}
	for _, l := range r.morphisms {
		if l.owned || !l.file {
			continue
		}
		if t := d.Test(archive.NewTestID(l.name, lang.Go)); t != nil && t.Owner != nil {
			r.owners.morphisms[l.name] = t.Owner.Dir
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
// file morphisms whose products it writes under via/<morphism>/, the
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
		if test.morphism != nil && test.morphism.file {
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

// stale returns the member of an archive's packed file in the package's
// harness directory that is m, or the prefix, with a final slash, of the
// members' names it is one of, where no update of the package writes it
// any longer, and why; or "" where it does.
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
		return prefix + archive.Via + "/" + name + "/", fmt.Sprintf("the package owns no file morphism %s over %s", name, w.shown)
	}
	return "", ""
}

// readInput returns the archive a, of the given name in the corpus,
// merged with the files the run reads of it: those of the package's
// harness directory that its update still writes, and those of each
// file morphism and perturbation it uses, from the harness directory of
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
	own, err := fsys.read(r.harness, lang.Go, corpus, name)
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
		f, err := fsys.read(registry.DirOf(lang.Go, o), lang.Go, corpus, name)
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
	merged, _, err := subtree.ReadDeclaredWith(func(dir, lng string) (*subtree.Files, error) {
		return r.harnessFS.read(dir, lng, corpus, name)
	}, d, corpus, name, a)
	return merged, err
}

// ownersOf returns the packages whose harness directories the run reads
// the files of the corpus's file morphisms and perturbations from, each
// once, in order.
func (r *runner) ownersOf(corpus string) []introot.RepoDir {
	var ds []introot.RepoDir
	add := func(d introot.RepoDir) {
		if d != r.pkgAt && !slices.Contains(ds, d) {
			ds = append(ds, d)
		}
	}
	for _, d := range r.owners.morphisms {
		add(d)
	}
	for _, d := range r.owners.perturbations[corpus] {
		add(d)
	}
	slices.SortFunc(ds, func(a, b introot.RepoDir) int { return strings.Compare(a.Dir(), b.Dir()) })
	return ds
}

// ownedBy reports whether the package in o owns what the member m, of the
// corpus, is a file of, for the run to read: a hypercase's file or a product's
// of a file morphism the package uses, or the inputs of the variant of a
// perturbation it uses.
func (r *runner) ownedBy(corpus string, m archive.Member, o introot.RepoDir) bool {
	switch m.Top() {
	case archive.Out, archive.Via:
		d, ok := r.owners.morphisms[m.Test().Name()]
		return ok && d == o
	case archive.In, archive.Delete, archive.Declined:
		in := m.Input()
		d, ok := r.owners.perturbations[corpus][in.Name()]
		return in.Kind() == archive.Perturbation && ok && d == o
	}
	return false
}

// A staleEntry is a file or directory of the package's harness directory,
// or members of a packed file there, that no update of the package writes
// any longer, and why. path is its slash path from the harness directory,
// a directory's with a final slash, and members' their packed file's
// path, a slash, and the member's name or the prefix, with a final slash,
// of the members' names; file is the packed file's path of members, and
// "" for a file or directory.
type staleEntry struct{ path, why, file string }

// staleFiles finds what the package's harness directory has that no
// update of the package writes any longer, from what the package
// registers and the archives read lists, which no -run or -skip changes: a
// corpus the package reads no longer, as it registers no type of it or
// none of its tests, hypotheses and perturbations reads it, a packed file
// whose archive is gone, or that has no members, the members of a
// hand-written variant the archive no longer lists, and of a test, file
// morphism or perturbation the package no longer registers or owns, and
// a corpus check it no longer registers. An update deletes each such
// stale entry, and a normal run fails on each, naming the update. Both
// fail on a file or a member the layout has no place for, and on a
// perturbation's declined member that isn't UTF-8, which only a person
// deletes, as hypercase strip does, and on a temp file a write left. A
// directory or packed file it can't read fails the run too, and it goes
// on with the rest, so an update still deletes what else is stale.
//
// It runs before any hypercase does, so no write of the update is in flight in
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
	var stale []staleEntry
	var unknown, members, temps []string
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
				continue
			}
			stale, unknown, temps = append(stale, s...), append(unknown, u...), append(temps, tp...)
		case !e.IsDir() || !archive.ValidCorpusDir(name):
			unknown = append(unknown, name)
		case corpora[name] == nil && slices.ContainsFunc(r.plans, func(p *plan) bool { return p.root.dir == name }):
			stale = append(stale, staleEntry{name + "/", fmt.Sprintf("none of the package's tests and hypotheses, and none of the perturbations it owns, reads %s/", r.root.Corpus(name)), ""})
		case corpora[name] == nil:
			stale = append(stale, staleEntry{name + "/", fmt.Sprintf("the package registers no corpus type of %s/", r.root.Corpus(name)), ""})
		default:
			s, u, m, tp, errs := r.staleArchives(dir, corpora[name], read[corpora[name]])
			for _, err := range errs {
				t.Errorf("reading %s: %v", r.inTop(path.Join(r.harness, name)), err)
			}
			stale, unknown, members, temps = append(stale, s...), append(unknown, u...), append(members, m...), append(temps, tp...)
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
	for _, p := range members {
		// subtree.Read places every declined member but one that isn't
		// UTF-8.
		if _, name, _ := subtree.SplitMember(p); declined(name) {
			t.Errorf("%s is a perturbation's declined member, and its bytes aren't UTF-8: a declined member says, in text, why the perturbation declines the base.\nDelete it, or run hypercase strip, which removes it.", shown(p))
			continue
		}
		t.Errorf("%s is a member a packed file has no place for: %s.\nDelete it, or run hypercase strip, which removes it.", shown(p), archive.NoPlace)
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
	gone := map[string][]string{} // by packed file: the members, and the prefixes of members' names, to delete
	for _, e := range stale {
		if e.file != "" {
			gone[e.file] = append(gone[e.file], strings.TrimPrefix(e.path, e.file+"/"))
			continue
		}
		if err := os.RemoveAll(filepath.Join(dir, filepath.FromSlash(e.path))); err != nil {
			t.Errorf("deleting %s: %v", shown(e.path), err)
			return
		}
		for d := path.Dir(strings.TrimSuffix(e.path, "/")); d != "."; d = path.Dir(d) {
			emptied[d] = true
		}
	}
	for _, file := range slices.Sorted(maps.Keys(gone)) {
		err := subtree.Rewrite(filepath.Join(dir, filepath.FromSlash(file)), func(m map[string][]byte) {
			for name := range m {
				if slices.ContainsFunc(gone[file], func(g string) bool { return name == g || strings.HasSuffix(g, "/") && strings.HasPrefix(name, g) }) {
					delete(m, name)
				}
			}
		})
		if err != nil {
			t.Errorf("deleting the members of %s that no update writes: %v", shown(file), err)
			return
		}
	}
	if err := subtree.Prune(dir, emptied); err != nil {
		t.Errorf("deleting the directories it emptied in %s: %v", r.inTop(r.harness), err)
	}
}

// declined reports whether name, a member's name in a packed file in the
// package's harness directory, is a perturbation's declined member, by
// archive.ParseHarnessPath.
func declined(name string) bool {
	m, err := archive.ParseHarnessPath(lang.Go, name)
	return err == nil && m.Top() == archive.Declined
}

// noPlace says what a harness directory has, in a message about a file it
// has no place for.
const noPlace = "a harness directory has registry.json, checks/<check>.txt for each corpus check, and the members of each archive's hypercases in its packed file, <corpus>/<archive>.hypercase"

// staleArchives finds the stale entries, the files the layout has no place
// for, the members it has no place for and the temp files under the
// directory of one corpus, that of the plan p, in the harness directory
// dir, on disk, as staleFiles says, where read are the corpus's archives.
// errs are why it couldn't read the directory, or each packed file it
// couldn't read, whose entries it passes over.
func (r *runner) staleArchives(dir string, p *plan, read []readArchive) (stale []staleEntry, unknown, members, temps []string, errs []error) {
	corpus := p.root.dir
	entries, err := os.ReadDir(filepath.Join(dir, corpus))
	if err != nil {
		return nil, nil, nil, nil, []error{err}
	}
	listed := map[string]readArchive{}
	for _, ra := range read {
		listed[ra.name] = ra
	}
	var names []string
	for _, e := range entries {
		if name, ok := subtree.ArchiveOf(e.Name()); ok && e.Type().IsRegular() && listed[name].a != nil {
			names = append(names, name)
		}
	}
	r.harnessFS.prefetch(corpus, names)
	w := r.writtenFor(p)
	for _, e := range entries {
		rel := corpus + "/" + e.Name()
		name, ok := subtree.ArchiveOf(e.Name())
		ra, isListed := listed[name]
		switch {
		case archive.IsTemp(e.Name()):
			temps = append(temps, rel)
			continue
		case !ok || !e.Type().IsRegular():
			unknown = append(unknown, rel)
			continue
		case !isListed:
			stale = append(stale, staleEntry{rel, fmt.Sprintf("%s is gone", r.root.Archive(corpus, name)), ""})
			continue
		case ra.a == nil:
			continue
		}
		f, err := r.harnessFS.read(r.harness, lang.Go, corpus, name)
		if err != nil {
			errs = append(errs, err)
			continue
		}
		if len(f.Sections)+len(f.Unknown) == 0 {
			stale = append(stale, staleEntry{rel, "it has no members", ""})
			continue
		}
		for _, u := range f.Unknown {
			members = append(members, rel+"/"+u)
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
			stale = append(stale, staleEntry{rel + "/" + entry, why, rel})
		}
	}
	return stale, unknown, members, temps, errs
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
			stale = append(stale, staleEntry{rel, fmt.Sprintf("the package registers no corpus check, hypothesis or cross-check %s", name), ""})
		}
	}
	return stale, unknown, temps, nil
}

// shown names a section of a merged input in a message: one an update
// writes by its member's name in the archive's packed file in a harness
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
