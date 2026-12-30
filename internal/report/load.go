package report

import (
	"bytes"
	"cmp"
	"errors"
	"fmt"
	"io/fs"
	"maps"
	"path"
	"slices"
	"strings"

	"github.com/sdboyer/hypercase/archive"
	"github.com/sdboyer/hypercase/internal/cases"
	"github.com/sdboyer/hypercase/internal/crosscheck/langs"
	"github.com/sdboyer/hypercase/internal/registry"
	"github.com/sdboyer/hypercase/internal/revmap"
	introot "github.com/sdboyer/hypercase/internal/root"
	"github.com/sdboyer/hypercase/internal/rootlock"
	"github.com/sdboyer/hypercase/internal/subtree"
	"github.com/sdboyer/hypercase/internal/walk"
)

// A snapshot is a corpus root as one revision commits it: its registries,
// and the inputs and cases of the archives in the corpora they declare.
type snapshot struct {
	// cmd is the command that loads it, report or view, which its
	// problems name, and compares records that the command compares the
	// revision with another, as the report does, and the view does given
	// a base.
	cmd      string
	compares bool
	rev      Rev
	root     string // the corpus root, as a slash path from the top of the repository
	loc      located
	// declared is the revision's registries, merged, which it is loaded
	// from: none, where the revision has no module at the corpus root.
	declared *registry.Declared
	links    []registry.IssueLink
	// linkRegs holds the registries that give each link pattern, by path.
	linkRegs map[string][]string
	// types holds the description of each corpus type, by its directory.
	types map[string]string
	// dirs are the corpus directories the registries declare.
	dirs map[string]bool
	// tests are the tests packages own, by name and language, which is
	// unique per corpus root.
	tests map[archive.TestID]*aTest
	flaws map[string]string // flaw → description
	// properties holds the names of the properties the registries list.
	properties map[string]bool
	// perturbations holds each corpus's perturbations, by the variant
	// each makes in the language of the registries that list it.
	perturbations map[string]map[archive.InputID]registry.Perturbation // corpus → variant → its perturbation's declaration
	// fileConverters is what the registries say of the tests over each
	// corpus, as registry.Declared.FileConverters reads them, as hypercase
	// strip and the root-package check read them: whether each is a file
	// converter, whose case commits a product under via/<converter>/<lang>/.
	fileConverters map[string]map[archive.TestID]bool
	inputs         map[inputKey]*inputAt
	cases          map[caseKey]*caseAt
	// usedConverters are the converters packages only use, which no
	// package owns, which skip nothing, as every converter.
	usedConverters map[archive.TestID]bool
	gaps           map[caseKey]string // the text of the gap that marks a case
	gapAt          map[caseKey]string // where that gap is, as a problem names it
	// shared holds the hand-written variants' cases that a variant/* line
	// of the base's marks.
	shared map[caseKey]bool
	// sections holds each archive's sections, by their whole names, which
	// a range names, and archives each archive as parsed, its sections in
	// their order.
	sections map[archiveKey]map[string][]byte
	archives map[archiveKey]*archive.Archive
	// dropped holds the sections of each archive that the loader leaves
	// out, each with a problem that says why, by name.
	dropped  map[archiveKey]map[string]bool
	problems []Problem
	// leftOut records the cases whose product the report leaves out: those
	// with a member under via/<converter>/ in a packed file that no
	// update writes, as a revision whose registries declare no file
	// converter of that name over the corpus has.
	leftOut map[caseKey]bool
	// checks holds the description of each corpus check a registry lists,
	// findings each check's findings, as its findings file holds them, and
	// unread the checks whose findings the report can't read: a listed
	// check with no findings file, or one whose file isn't as an update
	// writes it.
	checks   map[checkKey]string
	findings map[checkKey][]string
	unread   map[checkKey]bool
}

// An archiveKey names an archive: its corpus, and its name.
type archiveKey struct {
	corpus, archive string
}

// An aTest is a test a package owns: a suite, or a converter.
type aTest struct {
	description string
	// outputs are its output declarations, and a file converter's product
	// declarations, each as via/<converter>/<lang>/<pattern>.
	outputs    []registry.Output
	classifier *registry.Classifier
	corpora    map[string]bool
	// positions records that the registry of the package that owns the
	// test records that the project supplies Positions.
	positions bool
	// noProbe records that the test has no probe: a converter, or a suite
	// whose registry records that it has none.
	noProbe bool
}

// test returns the test a package owns over the corpus, if one does.
func (s *snapshot) test(corpus string, id archive.TestID) (*aTest, bool) {
	c, ok := s.tests[id]
	if !ok || !c.corpora[corpus] {
		return nil, false
	}
	return c, true
}

// An inputKey names an input: its corpus, its archive, and the input
// within the archive.
type inputKey struct {
	corpus, archive string
	in              archive.InputID
}

// id is the input's address.
func (k inputKey) id() archive.CaseID {
	return archive.NewCaseID(k.corpus, k.archive, k.in, archive.TestID{})
}

// String is the input's address, as a case's name has it.
func (k inputKey) String() string { return k.id().String() }

// compare orders inputs by corpus, then archive, then as
// [archive.InputID.Compare] does within the archive. So an archive's
// inputs sit together.
func (k inputKey) compare(o inputKey) int {
	return cmp.Or(
		cmp.Compare(k.corpus, o.corpus),
		cmp.Compare(k.archive, o.archive),
		k.in.Compare(o.in),
	)
}

type caseKey struct {
	c    inputKey
	test archive.TestID
}

func (k caseKey) compare(o caseKey) int {
	return cmp.Or(k.c.compare(o.c), k.test.Compare(o.test))
}

// id is the case's address.
func (k caseKey) id() archive.CaseID {
	return archive.NewCaseID(k.c.corpus, k.c.archive, k.c.in, k.test)
}

type inputAt struct {
	path        string // the archive, from the top of the repository
	description string
	flaws       []stated
	// gap is the text of the gap that marks the input itself, a
	// perturbation's variant, or "" where none does. gapClosed and
	// gapUnrecorded are how the run judges it, as judgeVariantGaps sets
	// them.
	gap                      string
	gapClosed, gapUnrecorded bool
}

// stated is a flaw an input states. how is "" for one its own section
// states, and Given or Kept for a perturbation's variant's.
type stated struct {
	name, how string
}

// How a perturbation's variant comes to state a flaw.
const (
	Given = "given" // the perturbation gives it
	Kept  = "kept"  // the perturbation keeps it, and the base states it
)

// A caseAt is a case's committed files: its outcome, its inputs file, the
// rest of its files under out/<test>/<lang>/, and, for a file converter's
// case, its product under via/<test>/<lang>/. A case exists at a revision
// when its outcome file does.
type caseAt struct {
	// known records that the case's outcome file is read. addArchive
	// leaves no case without one in the snapshot.
	known   bool
	outcome archive.Outcome
	line    string            // the outcome file, less its newline
	files   map[string][]byte // by path under out/<test>/<lang>/, less outcome and inputs
	product map[string][]byte // by path under via/<test>/<lang>/
	// inputs is the case's inputs file, or nil where it has none.
	inputs *inputsFile
}

// An inputsFile is a case's inputs file: its bytes, and its reverse maps,
// by the file each maps, a product's file as via/<test>/<lang>/<path>:
// in maps, each as revmap.File.Resolve resolves it in the case's language,
// naming the sections the archive commits, which the report shows, and in
// written, each as the file writes it, its ranges in the same order. maps
// and written are nil where the report shows none of them: where the file
// doesn't parse, or the case didn't run.
type inputsFile struct {
	data          []byte
	maps, written map[string]revmap.File
}

// less returns the inputs file's bytes less its maps of the files whose
// paths, as the file writes them, are under prefix, as Format writes what
// is left, or its bytes where prefix is "" or the report reads no maps
// from it.
func (in *inputsFile) less(prefix string) []byte {
	if prefix == "" || in.maps == nil {
		return in.data
	}
	var files []revmap.File
	for _, f := range in.written {
		if !strings.HasPrefix(f.Path, prefix) {
			files = append(files, f)
		}
	}
	return revmap.Format(files)
}

// ran reports whether the case ran: whether it is passed, failed or
// panicked, and so has an inputs file.
func (c *caseAt) ran() bool {
	return c.outcome.State != archive.Skipped && c.outcome.State != archive.Stopped
}

// noProbe reports whether a test skips nothing, as view.Test.NoProbe
// does: a package owns it, as a converter or as a suite whose registry
// records no probe, or it is a converter that packages only use.
func (s *snapshot) noProbe(id archive.TestID) bool {
	if c, ok := s.tests[id]; ok {
		return c.noProbe
	}
	return s.usedConverters[id]
}

// runs reports whether a run runs a case: one that ran, or one whose
// outcome says skipped under a test that skips nothing, which the run runs
// and whose outcome it fails.
func (s *snapshot) runs(ck caseKey, c *caseAt) bool {
	return c.ran() || (c.outcome.State == archive.Skipped && s.noProbe(ck.test))
}

// A verdict is how the run judges a case as committed. The view's model,
// the report's matrix and its changes all read it, so they agree.
type verdict struct {
	// fails records that the run fails the case: its outcome says failed
	// or panicked, the test's own verdict, and no gap marks it; it
	// says skipped under a test that skips nothing, which the run runs and
	// which can't keep that outcome, whether or not a gap marks it;
	// or it is closed.
	fails bool
	// closed records that a gap marks the case and its test passed,
	// so the gap is closed, and the run fails the case until the gap is removed.
	closed bool
	// knownGap records that the case is a known gap: a gap marks a
	// case the run runs, and judges failed, its test's failure known to be
	// wrong.
	knownGap bool
	// misplaced records that a gap marks a case that ran nothing,
	// which the run refuses: one the probe skipped, or where converting
	// stopped. Such a gap neither fails the case nor makes it a known gap.
	misplaced bool
}

// judge returns how the run judges a case as the snapshot commits it, or
// no verdict for a case that isn't.
func (s *snapshot) judge(ck caseKey) verdict {
	c := s.cases[ck]
	if c == nil {
		return verdict{}
	}
	state := c.outcome.State
	if _, marked := s.gaps[ck]; marked {
		if !s.runs(ck, c) {
			return verdict{misplaced: true}
		}
		// A case the run runs that says skipped is under a test with no
		// probe.
		closed := state == archive.Passed
		fails := closed || state == archive.Skipped
		return verdict{fails: fails, closed: closed, knownGap: !fails}
	}
	switch state {
	case archive.Failed, archive.Panicked:
		return verdict{fails: true}
	case archive.Skipped:
		return verdict{fails: s.noProbe(ck.test)}
	}
	return verdict{}
}

// mapOf returns the reverse map of one of the case's files, by its path
// under out/<test>/<lang>/, or as via/<test>/<lang>/<path> for its
// product's, or nil
// where the case's inputs file gives none: where the case has none, the
// report shows none of its maps, or it doesn't map the file. The case may
// be nil. Its ranges name the sections the archive commits them in.
func (c *caseAt) mapOf(path string) *revmap.File {
	if c == nil || c.inputs == nil {
		return nil
	}
	f, ok := c.inputs.maps[path]
	if !ok {
		return nil
	}
	return &f
}

// writtenOf returns the reverse map of the case's file as mapOf does, but
// as the inputs file writes it, with no language in its names.
func (c *caseAt) writtenOf(path string) *revmap.File {
	if c.mapOf(path) == nil {
		return nil
	}
	f := c.inputs.written[path]
	return &f
}

// readRegistries reads the corpus root's registries at a revision, merged
// as a registry.Declared, which a snapshot is loaded from. Registries the
// set refuses, or that disagree, or of a language none of whose registries
// records the root-package check, are an *unreadSet, which says why, for
// cmd, the command.
func readRegistries(cmd string, rev Rev, tree fs.FS, loc located) (*registry.Declared, error) {
	d, err := registry.ReadDeclared(tree, loc.dir, false)
	var errs registry.SetErrors
	var ds registry.Disagreements
	switch {
	case errors.As(err, &errs):
		return nil, &unreadSet{cmd: cmd, rev: rev, errs: errs}
	case errors.As(err, &ds):
		return nil, &unreadSet{cmd: cmd, rev: rev, disagreements: ds}
	case err != nil:
		return nil, fmt.Errorf("finding the registries at %s: %w", rev.Name, err)
	}
	if u := d.Unchecked(); len(u) > 0 {
		return nil, &unreadSet{cmd: cmd, rev: rev, unchecked: u}
	}
	return d, nil
}

// registered reports whether d, a revision's registries merged, has a
// registry of the corpus root.
func registered(d *registry.Declared) bool {
	return d != nil && len(d.Regs) > 0
}

// An unreadSet is a revision's registries that a registry.Set of the
// corpus root refuses, errs, or that disagree, disagreements, or of
// languages none of whose registries records the root-package check,
// unchecked, as cmd, the command, read them.
type unreadSet struct {
	cmd           string
	rev           Rev
	errs          registry.SetErrors
	disagreements registry.Disagreements
	unchecked     []*registry.RootCheckError
}

// path is the first registry the set refuses, by its path from the top of
// the repository, or "" for registries that disagree, or that lack a
// root-package check.
func (e *unreadSet) path() string {
	if len(e.errs) == 0 {
		return ""
	}
	return e.errs[0].Path
}

func (e *unreadSet) Error() string {
	var msgs []string
	for _, se := range e.errs {
		msgs = append(msgs, unreadable(e.cmd, se.Path, e.rev, se.Err).Error())
	}
	for _, d := range e.disagreements {
		msgs = append(msgs, fmt.Sprintf("the registries at %s disagree: %s\n%s", e.rev.Name, d.Fact, d.Fix))
	}
	for _, u := range e.unchecked {
		msgs = append(msgs, fmt.Sprintf("at %s, %v.\n%s", e.rev.Name, u, u.Fix()))
	}
	return strings.Join(msgs, "\n")
}

// unreadBase returns what the command says of a base whose registries a
// set refuses, or that disagree, or that lack a root-package check, e's:
// why of each, and that it shows no change since the base, only the corpus
// at head. The base can't be changed, so it gives no fix.
func unreadBase(e *unreadSet, head Rev) string {
	shows := fmt.Sprintf("The %s shows no change since %s, only the corpus at %s.", e.cmd, e.rev.Name, head.Name)
	if len(e.disagreements) > 0 {
		facts := make([]string, len(e.disagreements))
		for i, d := range e.disagreements {
			facts[i] = d.Fact
		}
		return fmt.Sprintf("the registries at %s disagree: %s\n%s", e.rev.Name, strings.Join(facts, "\n"), shows)
	}
	if len(e.unchecked) > 0 {
		whys := make([]string, len(e.unchecked))
		for i, u := range e.unchecked {
			whys[i] = fmt.Sprintf("at %s, %v.", e.rev.Name, u)
		}
		return fmt.Sprintf("%s\n%s", strings.Join(whys, "\n"), shows)
	}
	whats := make([]string, len(e.errs))
	for i, se := range e.errs {
		whats[i] = refusal(se.Path, e.rev, se.Err)
	}
	return fmt.Sprintf("%s. %s", strings.Join(whats, "; "), shows)
}

// refusal says why the registry at p, at rev, can't be read, for err, the
// reason registry.ReadSet or registry.Peek gives.
func refusal(p string, rev Rev, err error) string {
	var fe *registry.FormatError
	switch {
	case errors.As(err, &fe):
		return fmt.Sprintf("%s at %s has registry format %d, and this hypercase reads format %d", p, rev.Name, fe.Format, registry.Format)
	case errors.As(err, new(*registry.StaleError)):
		return fmt.Sprintf("%s at %s is a registry, and %v", p, rev.Name, err)
	}
	return fmt.Sprintf("%s at %s can't be read: %v", p, rev.Name, err)
}

// A refusedEntry is an entry of a corpus's directory, at a revision, that
// walk.Inputs refuses.
type refusedEntry struct {
	rev Rev
	err *walk.EntryError
}

func (e *refusedEntry) Error() string { return e.err.Message(e.err.Path + " at " + e.rev.Name) }

// unlistedBase says that the base's corpus has an entry that is no input,
// so cmd, the command, shows only the corpus at head. The base can't be
// changed, so it gives no fix.
func unlistedBase(cmd string, e *refusedEntry, head Rev) string {
	return fmt.Sprintf("%s, so the %s shows no change since %s, only the corpus at %s.", e.err.What(e.err.Path+" at "+e.rev.Name), cmd, e.rev.Name, head.Name)
}

// unreadable is the error of a registry that can't be read, as refusal
// says. One of a newer format than registry.Format says which
// hypercase's cmd, the command, reads it: a commit's, or, in the working
// tree, the one its module requires. go run gives either, run as the
// command was, where it was, with no workspace's go.work to pick another.
func unreadable(cmd, p string, rev Rev, err error) error {
	var fe *registry.FormatError
	switch {
	case errors.As(err, &fe) && fe.Format > registry.Format:
		advice := fmt.Sprintf("Run the %s from %s's hypercase, which reads it: in a checkout of %s, run the same command as go run github.com/sdboyer/hypercase/cmd/hypercase, with GOWORK=off.", cmd, rev.Name, rev.Name)
		if rev.Commit == "" {
			advice = fmt.Sprintf("Run the %s with the hypercase its module requires, which reads it: run the same command as go run github.com/sdboyer/hypercase/cmd/hypercase, with GOWORK=off.", cmd)
		}
		return fmt.Errorf("%s.\n%s", refusal(p, rev, err), advice)
	case errors.As(err, &fe), errors.As(err, new(*registry.StaleError)):
		return fmt.Errorf("%s.", refusal(p, rev, err))
	}
	return fmt.Errorf("%s at %s can't be read: %w", p, rev.Name, err)
}

// load reads the corpus root at a revision, from its registries, merged as
// d, or none where d is nil, for cmd, the command, which compares the
// revision with another where compares says so: every archive in the
// corpora they declare, as walk.Inputs lists them, and each of their
// packages' findings files. An entry of a corpus's directory that
// walk.Inputs refuses is a *refusedEntry.
func load(cmd string, compares bool, rev Rev, tree fs.FS, loc located, d *registry.Declared) (*snapshot, error) {
	s := &snapshot{
		cmd:            cmd,
		compares:       compares,
		rev:            rev,
		root:           loc.dir.Dir(),
		loc:            loc,
		linkRegs:       map[string][]string{},
		types:          map[string]string{},
		dirs:           map[string]bool{},
		tests:          map[archive.TestID]*aTest{},
		flaws:          map[string]string{},
		properties:     map[string]bool{},
		perturbations:  map[string]map[archive.InputID]registry.Perturbation{},
		fileConverters: map[string]map[archive.TestID]bool{},
		usedConverters: map[archive.TestID]bool{},
		inputs:         map[inputKey]*inputAt{},
		cases:          map[caseKey]*caseAt{},
		gaps:           map[caseKey]string{},
		gapAt:          map[caseKey]string{},
		shared:         map[caseKey]bool{},
		sections:       map[archiveKey]map[string][]byte{},
		archives:       map[archiveKey]*archive.Archive{},
		dropped:        map[archiveKey]map[string]bool{},
		leftOut:        map[caseKey]bool{},
		checks:         map[checkKey]string{},
		findings:       map[checkKey][]string{},
		unread:         map[checkKey]bool{},
	}
	if d == nil {
		d = &registry.Declared{}
	}
	s.declared = d
	for _, g := range d.Regs {
		s.links = append(s.links, g.Registry.IssueLinks...)
		for _, l := range g.Registry.IssueLinks {
			if p := g.Path(); !slices.Contains(s.linkRegs[l.Pattern], p) {
				s.linkRegs[l.Pattern] = append(s.linkRegs[l.Pattern], p)
			}
		}
	}
	for _, f := range d.Flaws {
		s.flaws[f.Entry.Name] = f.Entry.Description
	}
	for _, p := range d.Properties {
		s.properties[p.Entry.Name] = true
	}
	for _, c := range d.Corpora {
		s.dirs[c.Dir] = true
		if len(c.Types) > 0 {
			s.types[c.Dir] = c.Description
		}
		s.perturbations[c.Dir] = map[archive.InputID]registry.Perturbation{}
		for _, tr := range c.Perturbations {
			s.perturbations[c.Dir][tr.ID] = tr.Entry
		}
		s.fileConverters[c.Dir] = d.FileConverters(c.Dir)
	}
	for _, t := range d.Tests {
		if t.Owner == nil {
			s.usedConverters[t.ID] = true
			continue
		}
		c := &aTest{corpora: map[string]bool{}, positions: t.Owner.Registry.Positions, noProbe: true}
		for _, corpus := range t.Corpora() {
			c.corpora[corpus] = true
		}
		if su := t.Suite; su != nil {
			c.description, c.outputs, c.classifier = su.Description, su.Outputs, su.Classifier
			c.noProbe = su.Probe != nil && !*su.Probe
		} else {
			// A file converter's product declarations are described with
			// its outputs, each named via/<converter>/<pattern>, as its
			// product's files are shown, and its map names them.
			l := t.Converter
			c.description, c.outputs = l.Description, slices.Clone(l.Outputs)
			for _, o := range l.ProductFiles {
				c.outputs = append(c.outputs, registry.Output{Pattern: revmap.Product(archive.InputID{}, t.ID.Name(), o.Pattern), Description: o.Description, Inputs: o.Inputs})
			}
		}
		s.tests[t.ID] = c
	}
	read := map[string]map[string]bool{} // by corpus: the archives read
	for _, c := range d.Corpora {
		corpus := c.Dir
		dir := loc.at(introot.Corpus(corpus))
		inputs, err := walk.Inputs(tree, dir, false)
		var e *walk.EntryError
		switch {
		case errors.As(err, &e):
			return nil, &refusedEntry{rev: rev, err: e}
		case err != nil:
			return nil, fmt.Errorf("reading %s at %s: %w", dir, rev.Name, err)
		}
		read[corpus] = map[string]bool{}
		for _, in := range inputs {
			read[corpus][in.Name] = true
			data, err := fs.ReadFile(tree, in.Path)
			if err != nil {
				return nil, fmt.Errorf("reading %s at %s: %w", in.Path, rev.Name, err)
			}
			if err := s.addArchive(tree, corpus, in.Name, in.Path, data); err != nil {
				return nil, fmt.Errorf("%s at %s: %w", in.Path, rev.Name, err)
			}
		}
	}
	if err := s.readHarnessDirs(tree, d, read); err != nil {
		return nil, err
	}
	if err := s.readFindings(tree, d); err != nil {
		return nil, err
	}
	return s, nil
}

// readHarnessDirs lists as a problem each file and directory of the
// harness directory of each registry d has that belongs to no archive read,
// whose members no reader reads, by its path from the top of the
// repository: a corpus's directory no registry declares, a packed file
// whose archive isn't among those read, and anything the layout has no
// place for. A harness directory's registry.json is its registry, and its
// checks/ readFindings reads.
func (s *snapshot) readHarnessDirs(tree fs.FS, d *registry.Declared, read map[string]map[string]bool) error {
	for _, g := range d.Regs {
		hd := registry.DirOf(g.Lang, g.Dir)
		entries, err := fs.ReadDir(tree, hd)
		if err != nil && !errors.Is(err, fs.ErrNotExist) {
			return fmt.Errorf("reading %s at %s: %w", hd, s.rev.Name, err)
		}
		for _, e := range entries {
			name, p := e.Name(), hd+"/"+e.Name()
			switch {
			case name == introot.RegistryFile || name == subtree.ChecksDir && e.IsDir():
			case !e.IsDir() || !archive.ValidCorpusDir(name):
				s.problem(p, "a harness directory has no place for it, so the "+s.cmd+" leaves it out. "+harnessFix)
			case read[name] == nil:
				s.problem(p+"/", fmt.Sprintf("no registry declares a corpus of testdata/%s/, so the "+s.cmd+" reads no archive's files here. %s", name, harnessFix))
			default:
				archives, err := fs.ReadDir(tree, p)
				if err != nil {
					return fmt.Errorf("reading %s at %s: %w", p, s.rev.Name, err)
				}
				for _, a := range archives {
					switch an, ok := subtree.ArchiveOf(a.Name()); {
					case !ok || !a.Type().IsRegular():
						s.problem(p+"/"+a.Name(), "a harness directory has no place for it, so the "+s.cmd+" leaves it out. "+harnessFix)
					case !read[name][an]:
						s.problem(p+"/"+a.Name(), fmt.Sprintf("testdata/%s/%s is no archive the %s reads, so it reads no member here. %s", name, introot.ArchiveFile(an), s.cmd, harnessFix))
					}
				}
			}
		}
	}
	return nil
}

// harnessFix ends a problem with a file, a directory or a member of a
// harness directory that no reader reads.
const harnessFix = "Delete it, or run hypercase strip, which removes it."

// productOf returns the case whose product the member f of a harness
// directory, by its packed file's path from the top of the repository, a
// slash and its name, would be a file of, if it is one: a member under
// via/<converter>/ of the given archive's packed file.
func (s *snapshot) productOf(corpus, name, f string) (caseKey, bool) {
	for _, g := range s.declared.Regs {
		rel, ok := strings.CutPrefix(f, path.Join(registry.DirOf(g.Lang, g.Dir), subtree.PackedFile(corpus, name))+"/")
		if !ok {
			continue
		}
		if m, err := archive.ParseHarnessPath(g.Lang, rel); err == nil && m.Top() == archive.Via {
			return caseKey{c: inputKey{corpus: corpus, archive: name, in: m.Input()}, test: m.Test()}, true
		}
	}
	return caseKey{}, false
}

// also returns what, where the command compares the revision with
// another, or "".
func (s *snapshot) also(what string) string {
	if !s.compares {
		return ""
	}
	return what
}

// addArchive reads the inputs and cases of the archive at p, whose bytes
// are data, merged with the members of its packed files in harness
// directories in tree, as subtree.ReadDeclared reads them: those the
// registries say each package's update writes. A section of the archive an
// update writes is a problem, since an archive has only what people write,
// and so is each member of a packed file it leaves out. It places each
// section by its name: an input's in/ sections and its other hand-written
// sections, and a perturbation's in/ and delete, belong to the input, its
// out/<test>/<lang>/ sections to its cases, and its via/<converter>/<lang>/
// sections, a file converter's product, to the converter's case. A
// perturbation's declined section says why the perturbation declines the
// base, and it places it in no input: the report doesn't show it. A
// section it can't place is a problem, and so is a case with no outcome
// file, which doesn't exist. It reads what an input states and what a
// case's outcome is with the archive package's parsers, and fails on a
// section of those it can't read. A problem names a case's file by its
// member's name in the archive's packed file in a harness directory.
func (s *snapshot) addArchive(tree fs.FS, corpus, name, p string, data []byte) error {
	parsed := archive.Parse(data)
	hand := &archive.Archive{Comment: parsed.Comment}
	var written []string // the archive's sections an update writes
	for _, sec := range parsed.Sections {
		if m, err := archive.ParseMember(sec.Name); err == nil && !m.HandWritten() {
			written = append(written, sec.Name)
			continue
		}
		hand.Sections = append(hand.Sections, sec)
	}
	// An update writes an archive's packed file in a harness directory
	// under the corpus root's lock, so a read of the working tree takes it
	// shared, as rootlock says.
	release := func() {}
	if s.loc.lock != "" {
		r, err := rootlock.Shared(s.loc.lock)
		if err != nil {
			return fmt.Errorf("taking the lock %s to read the files of %s: %w", s.loc.lock, p, err)
		}
		release = r
	}
	// A file that isn't a directory where a corpus's directory would be,
	// in a harness directory, has no members of the archive, and
	// readHarnessDirs lists it as a file the layout has no place for. Of
	// the members Read has no place for, a perturbation's declined member
	// is one whose bytes aren't UTF-8.
	notText := map[string]bool{}
	a, unread, err := subtree.ReadDeclaredWith(func(dir, lng string) (*subtree.Files, error) {
		f, err := subtree.Read(tree, dir, lng, corpus, name)
		if ne := (*subtree.NotDirError)(nil); errors.As(err, &ne) && ne.Corpus {
			return &subtree.Files{}, nil
		}
		if err == nil {
			for _, u := range f.Unknown {
				if m, err := archive.ParseHarnessPath(lng, u); err == nil && m.Top() == archive.Declined {
					notText[path.Join(dir, subtree.PackedFile(corpus, name))+"/"+u] = true
				}
			}
		}
		return f, err
	}, s.declared, corpus, name, hand)
	release()
	if err != nil {
		return err
	}
	for _, f := range unread {
		also := ""
		// A file converter's product, where a registry declares one of the
		// name over the corpus, is the members of the packed file in the
		// harness directory of the package that owns it, which ReadDeclared
		// read: a member it leaves out, in another, takes nothing from the
		// case.
		if k, ok := s.productOf(corpus, name, f); ok && !s.fileConverters[corpus][k.test] {
			s.leftOut[k] = true
			also = s.also(", and doesn't compare its case's product")
		}
		why := "no update writes the member, by what the registries say"
		if notText[f] {
			why = "its bytes aren't UTF-8, and a perturbation's declined member says, in text, why the perturbation declines the base"
		}
		s.problem(f, why+", so the "+s.cmd+" leaves it out"+also+". "+harnessFix)
	}
	baseKey := inputKey{corpus: corpus, archive: name}
	s.inputs[baseKey] = &inputAt{path: p, description: strings.TrimSpace(string(a.Comment))}
	var perturbations []inputKey // the archive's perturbations' variants
	var inArchive []caseKey      // the archive's cases, in the order found
	var marking []inputKey       // the variants a gap marks
	inputOf := func(k inputKey) *inputAt {
		if s.inputs[k] == nil {
			s.inputs[k] = &inputAt{path: p}
			if k.in.Kind() == archive.Perturbation {
				perturbations = append(perturbations, k)
			}
		}
		return s.inputs[k]
	}
	dropped := map[string]bool{}
	s.dropped[archiveKey{corpus: corpus, archive: name}] = dropped
	for _, sec := range written {
		s.problem(p+", "+sec, "an update writes this file, in a packed file in a harness directory under testdata/hypercase/, and an archive has only what people write, so the "+s.cmd+" leaves it out.")
	}
	cantPlace := func(section string) {
		dropped[section] = true
		s.problem(p+", "+section, "the "+s.cmd+" can't place the section in an input or a case, and leaves it out.")
	}
	caseOf := func(ck caseKey) *caseAt {
		c := s.cases[ck]
		if c == nil {
			c = &caseAt{files: map[string][]byte{}, product: map[string][]byte{}}
			s.cases[ck] = c
			inArchive = append(inArchive, ck)
		}
		return c
	}
	sections := map[string][]byte{}
	s.sections[archiveKey{corpus: corpus, archive: name}] = sections
	s.archives[archiveKey{corpus: corpus, archive: name}] = a
	for _, sec := range a.Sections {
		if _, seen := sections[sec.Name]; seen {
			return problem(sec.Name, 0, "the section appears twice")
		}
		sections[sec.Name] = sec.Data
		m, err := archive.ParseMember(sec.Name)
		if err != nil {
			cantPlace(sec.Name)
			continue
		}
		k := inputKey{corpus: corpus, archive: name, in: m.Input()}
		switch m.Top() {
		case archive.Out:
			inputOf(k)
			c := caseOf(caseKey{c: k, test: m.Test()})
			switch file := m.Path(); file {
			case revmap.Name:
				c.inputs = &inputsFile{data: sec.Data}
				parsed, err := revmap.Parse(sec.Data)
				if err != nil {
					s.problem(p+", "+m.HarnessPath(), fmt.Sprintf("the inputs file can't be read: %v. So the "+s.cmd+" shows no ranges for the case's files.", err))
					continue
				}
				c.inputs.maps, c.inputs.written = map[string]revmap.File{}, map[string]revmap.File{}
				product := cases.Product(m.Test(), s.fileConverters[corpus])
				for _, f := range parsed {
					r := f.Resolve(m.Test(), product)
					c.inputs.maps[r.Path], c.inputs.written[r.Path] = r, f
				}
				continue
			case archive.OutcomeFile:
			default:
				c.files[file] = sec.Data
				continue
			}
			o, err := archive.ParseOutcome(sec.Data)
			if err != nil {
				return problem(sec.Name, 0, err.Error())
			}
			c.known, c.outcome, c.line = true, o, o.Line()
		case archive.Via:
			// A file of a file converter's product, which belongs to the
			// converter's case.
			inputOf(k)
			caseOf(caseKey{c: k, test: m.Test()}).product[m.Path()] = sec.Data
		case archive.In, archive.Delete:
			// An input, or a variant's deleted inputs.
			inputOf(k)
		case archive.Declined:
		case archive.About:
			inputOf(k).description = strings.TrimSpace(string(sec.Data))
		case archive.Flaws:
			names, ps := archive.ParseFlawsIn(sec.Name, sec.Data)
			if len(ps) > 0 {
				return errors.New(ps[0].String())
			}
			c := inputOf(k)
			for i, n := range names {
				if _, ok := s.flaws[n]; !ok {
					s.problem(fmt.Sprintf("%s, %s, line %d", p, sec.Name, i+1), fmt.Sprintf("the input states %s, and no registry lists a flaw of that name.", n))
				}
				c.flaws = append(c.flaws, stated{name: n})
			}
		case archive.Properties:
			stmts, ps := archive.ParsePropertiesIn(sec.Name, sec.Data)
			if len(ps) > 0 {
				return errors.New(ps[0].String())
			}
			inputOf(k)
			for i, st := range stmts {
				if !s.properties[st.Property] {
					s.problem(fmt.Sprintf("%s, %s, line %d", p, sec.Name, i+1), fmt.Sprintf("the input states %s, and no registry lists a property of that name.", st))
				}
			}
		case archive.Gaps:
			gaps, ps := archive.ParseGapsIn(sec.Name, sec.Data)
			if len(ps) > 0 {
				return errors.New(ps[0].String())
			}
			inputOf(k)
			for _, g := range gaps {
				if g.Variants {
					// The line marks hand-written variants' cases by their
					// failure files, which sharedGaps reads once every
					// section is placed. The base's own line for its test
					// names the test too.
					continue
				}
				where := fmt.Sprintf("%s, %s, line %d", p, sec.Name, g.Line)
				ck := caseKey{c: k, test: g.Test}
				if g.MarksVariant() {
					// The line marks the perturbation's variant itself,
					// which is shown even where it has no sections.
					vk := inputKey{corpus: corpus, archive: name, in: g.Perturbation}
					inputOf(vk).gap = g.Text
					marking = append(marking, vk)
					if _, ok := s.perturbations[corpus][g.Perturbation]; !ok {
						s.problem(where, fmt.Sprintf("the line names %s, and no corpus type of testdata/%s/ in a %s registry lists a perturbation named %s.", vk.in, corpus, g.Perturbation.Lang(), g.Perturbation.Name()))
					}
					continue
				}
				if !g.Perturbation.IsBase() {
					// The line is the base's, and marks a case of the
					// perturbation's variant, which is shown even where the
					// variant has no sections.
					ck.c = inputKey{corpus: corpus, archive: name, in: g.Perturbation}
					inputOf(ck.c)
					if _, ok := s.perturbations[corpus][g.Perturbation]; !ok {
						s.problem(where, fmt.Sprintf("the line names %s, and no corpus type of testdata/%s/ in a %s registry lists a perturbation named %s.", ck.c.in, corpus, g.Perturbation.Lang(), g.Perturbation.Name()))
					}
				}
				if _, ok := s.test(corpus, g.Test); !ok {
					s.problem(where, fmt.Sprintf("the line names the test %s, and no %s registry claims a test named %s over testdata/%s/.", g.Test, g.Test.Lang(), g.Test.Name(), corpus))
				}
				s.gaps[ck] = g.Text
				s.gapAt[ck] = where
			}
		case archive.Differences:
			ds, ps := archive.ParseDifferencesIn(sec.Name, sec.Data)
			if len(ps) > 0 {
				return errors.New(ps[0].String())
			}
			inputOf(k)
			for _, d := range ds {
				for _, id := range d.Tests {
					if _, ok := s.test(corpus, id); !ok {
						s.problem(fmt.Sprintf("%s, %s, line %d", p, sec.Name, d.Line), fmt.Sprintf("the line names the test %s, and no %s registry claims a test named %s over testdata/%s/.", id, id.Lang(), id.Name(), corpus))
					}
				}
			}
		}
	}
	for _, ck := range inArchive {
		c := s.cases[ck]
		if c.known {
			continue
		}
		// The case's files are under out/<test>/<lang>/, and a file
		// converter's product under via/<test>/<lang>/.
		var dirs []string
		has := "files"
		if len(c.files) > 0 || c.inputs != nil {
			dirs = append(dirs, outDir(ck))
		}
		if len(c.product) > 0 {
			dirs = append(dirs, viaDir(ck))
			has = "files and its product,"
			if len(c.files) == 0 && c.inputs == nil {
				has = "its product"
			}
		}
		s.problem(p+", "+strings.Join(dirs, " and "), "the case has "+has+" and no outcome file. A case exists where its outcome file does, so the "+s.cmd+" shows no case here.")
		for f := range c.files {
			dropped[ck.c.in.Out(ck.test, f).String()] = true
		}
		if c.inputs != nil {
			dropped[ck.c.in.Out(ck.test, revmap.Name).String()] = true
		}
		for f := range c.product {
			dropped[ck.c.in.Via(ck.test, f).String()] = true
		}
		delete(s.cases, ck)
	}
	for _, ck := range inArchive {
		if c := s.cases[ck]; c != nil {
			s.checkInputs(p, ck, c)
		}
	}
	s.sharedGaps(corpus, name, p, a)
	var baseStates []string
	for _, st := range s.inputs[baseKey].flaws {
		baseStates = append(baseStates, st.name)
	}
	for _, k := range perturbations {
		tr, ok := s.perturbations[corpus][k.in]
		if !ok {
			continue
		}
		names, _ := registry.VariantFlaws(tr.Gives, tr.Keeps, baseStates)
		for _, n := range names {
			how := Kept
			if slices.Contains(tr.Gives, n) {
				how = Given
			}
			s.inputs[k].flaws = append(s.inputs[k].flaws, stated{name: n, how: how})
		}
	}
	s.judgeVariantGaps(corpus, name, a, marking)
	return nil
}

// judgeVariantGaps judges each gap of the archive a, name in the corpus,
// that marks a perturbation's variant itself, one of marking, as the run
// judges it. The gap is unrecorded where the archive records none of the
// variant, as langs.VariantFiles reads it, so the update writes the variant
// as though no gap marked it. It is closed where the root-package check
// judges it closed, as langs.Comparison.Closed does.
func (s *snapshot) judgeVariantGaps(corpus, name string, a *archive.Archive, marking []inputKey) {
	for _, k := range marking {
		s.inputs[k].gapUnrecorded = len(langs.VariantFiles(a, k.in)) == 0
	}
	i := slices.IndexFunc(s.declared.Corpora, func(c registry.Corpus) bool { return c.Dir == corpus })
	if len(marking) == 0 || i < 0 {
		return
	}
	for _, cn := range langs.Compare(s.declared, &s.declared.Corpora[i], a) {
		for _, at := range cn.Closed() {
			s.inputs[inputKey{corpus: corpus, archive: name, in: cn.Sides[at].Input}].gapClosed = true
		}
	}
}

// sharedGaps records the cases of an archive's hand-written variants that
// the base's variant/* lines mark, as cases.Marks reads them from the
// failure files the archive commits, and a problem for each such line that
// marks none, which the run fails. p is the archive's path.
func (s *snapshot) sharedGaps(corpus, name, p string, a *archive.Archive) {
	marked := map[int]bool{} // the lines of the base's gaps that mark a variant's case
	marks := cases.Marks(a)
	for c, m := range marks {
		if c.Input.Kind() != archive.Variant || m.Gaps != archive.Gaps {
			continue
		}
		marked[m.Line] = true
		ck := caseKey{c: inputKey{corpus: corpus, archive: name, in: c.Input}, test: c.Test}
		if _, ok := s.cases[ck]; !ok {
			// The report leaves the case out, as one with files and no
			// outcome, so it shows no gap on it.
			continue
		}
		s.gaps[ck] = m.Text
		s.gapAt[ck] = fmt.Sprintf("%s, %s, line %d", p, archive.Gaps, m.Line)
		s.shared[ck] = true
	}
	for _, g := range a.Gaps() {
		if !g.Variants || marked[g.Line] {
			continue
		}
		why := fmt.Sprintf("no hand-written variant's case of %s that the variant's own gaps don't mark commits the base's failure", g.Test)
		base, ok := a.Section(archive.InputID{}.Out(g.Test, archive.FailureFile).String())
		switch {
		case !ok:
			why = fmt.Sprintf("the base's case of %s commits no failure", g.Test)
		case slices.ContainsFunc(a.Variants(), func(v archive.VariantInput) bool {
			_, own := marks[cases.Case{Input: v.ID, Test: g.Test}]
			got, has := a.Section(v.ID.Out(g.Test, archive.FailureFile).String())
			return v.ID.Kind() == archive.Variant && !own && has && bytes.Equal(got, base) && cases.CommitsPanic(a, v.ID, g.Test)
		}):
			why = fmt.Sprintf("each hand-written variant's case of %s that commits the base's failure, and that the variant's own gaps don't mark, commits an outcome that says panicked, which the line doesn't mark", g.Test)
		}
		s.problem(fmt.Sprintf("%s, %s, line %d", p, archive.Gaps, g.Line), fmt.Sprintf("the line marks the case of %s in each hand-written variant whose failure is the base's, and it marks none: %s. The run fails such a line.", g.Test, why))
	}
}

// checkInputs records a problem for each way a case's inputs file
// disagrees with the case: a case the run runs (snapshot.runs) and has
// none; one beside a case it doesn't run, whose maps the report shows none
// of; and, in one the report reads, each file it maps that the case lacks,
// each of the case's files it doesn't map but its failure file, which no
// inputs file maps, and each range that names a section the archive
// doesn't hold, or lines past its last. A product's files are mapped as
// revmap.Product names them. Each problem names a file and a section as
// the inputs file names them, with no language in the name, and a file of
// the case it doesn't map as revmap.Product names a product's; one an
// inputs file names as it did before registry format 22, with a language
// in the name, which resolves to no file or section, has a problem that
// says how to name it, as a case a gap marks keeps such a file, which no
// update rewrites. p is the archive's path.
func (s *snapshot) checkInputs(p string, ck caseKey, c *caseAt) {
	dir := p + ", " + outDir(ck)
	switch {
	case c.inputs == nil && s.runs(ck, c):
		if !c.ran() {
			s.problem(dir, fmt.Sprintf("the case is %s, under a test that skips no input, so a run runs it, and it has no inputs file, which every case a run runs has. So the "+s.cmd+" shows no ranges for its files.", c.outcome.State))
			return
		}
		s.problem(dir, fmt.Sprintf("the case is %s, and has no inputs file, which every case that ran has. So the "+s.cmd+" shows no ranges for its files.", c.outcome.State))
		return
	case c.inputs == nil:
		return
	case !s.runs(ck, c):
		s.problem(dir+revmap.Name, fmt.Sprintf("the case is %s, and a case that didn't run has no inputs file, so the "+s.cmd+" shows no ranges from it.", c.outcome.State))
		s.dropped[archiveKey{corpus: ck.c.corpus, archive: ck.c.archive}][ck.c.in.Out(ck.test, revmap.Name).String()] = true
		c.inputs.maps, c.inputs.written = nil, nil
		return
	case c.inputs.maps == nil:
		return // it doesn't parse, which is a problem already
	}
	// An inputs file maps a product's files by the base's via/ names,
	// which resolve to the base's sections. files names each file of the
	// case by the section it resolves to, as the inputs file names it.
	via := archive.InputID{}.ViaDir(ck.test)
	files := map[string]string{}
	for f := range c.files {
		if f != archive.FailureFile {
			files[f] = f
		}
	}
	for f := range c.product {
		files[archive.InputID{}.Via(ck.test, f).String()] = revmap.Product(archive.InputID{}, ck.test.Name(), f)
	}
	sections := s.sections[archiveKey{corpus: ck.c.corpus, archive: ck.c.archive}]
	// old holds the files the inputs file maps by their names before
	// format 22.
	old := map[string]bool{}
	for _, f := range slices.Sorted(maps.Keys(c.inputs.maps)) {
		w := c.inputs.written[f]
		switch p, ok := strings.CutPrefix(w.Path, via); {
		case files[f] != "":
		case ok && w.Path != f && files[w.Path] != "":
			old[w.Path] = true
			s.problem(dir+revmap.Name, fmt.Sprintf("the inputs file maps %s, which names the case's file as inputs files did before registry format 22, with a language in the name, so the "+s.cmd+" shows no ranges for it. %s, name the file %s.", w.Path, keptInputs, revmap.Product(archive.InputID{}, ck.test.Name(), p)))
		case s.leftOut[ck] && strings.HasPrefix(w.Path, productPrefix(ck.test)):
		default:
			s.problem(dir+revmap.Name, fmt.Sprintf("the inputs file maps %s, and the case has no such file.", w.Path))
		}
		for i, r := range c.inputs.maps[f].Ranges {
			why := badRange(r, w.Ranges[i].Section, sections)
			if why == "" {
				continue
			}
			_, named := sections[r.Section]
			if was := w.Ranges[i]; !named && was.Section != r.Section {
				if _, ok := sections[was.Section]; ok {
					if m, err := archive.ParseMember(was.Section); err == nil {
						s.problem(dir+revmap.Name, fmt.Sprintf("the inputs file maps %s to %s, which names its section as inputs files did before registry format 22, with a language in the name, so the "+s.cmd+" shows no lines of the range. %s, name the section %s.", f, was, keptInputs, revmap.Written(m)))
						continue
					}
				}
			}
			s.problem(dir+revmap.Name, fmt.Sprintf("the inputs file maps %s to %s, and %s, so the "+s.cmd+" shows no lines of the range.", w.Path, w.Ranges[i], why))
		}
	}
	for _, f := range slices.Sorted(maps.Keys(files)) {
		if _, ok := c.inputs.maps[f]; !ok && !old[f] {
			s.problem(dir+revmap.Name, fmt.Sprintf("the inputs file doesn't map %s, a file of the case, so the "+s.cmd+" shows no ranges for it.", files[f]))
		}
	}
}

// keptInputs starts the fix of a problem of a name an inputs file writes
// as it did before registry format 22.
const keptInputs = "An update doesn't rewrite the inputs file of a case a gap marks: in the inputs file"

// outDir and viaDir are the directories of a case's files and of its
// product, in its archive's packed file in a harness directory, as a
// problem names them: <prefix>out/<test>/ and <prefix>via/<test>/.
func outDir(ck caseKey) string {
	return ck.c.in.HarnessPrefix() + archive.Out + "/" + ck.test.Name() + "/"
}

func viaDir(ck caseKey) string {
	return ck.c.in.HarnessPrefix() + archive.Via + "/" + ck.test.Name() + "/"
}

func (s *snapshot) problem(where, msg string) {
	s.problems = append(s.problems, Problem{At: s.rev.Name, Where: where, Msg: msg})
}

func problem(section string, line int, msg string) error {
	return errors.New(archive.Problem{Section: section, Line: line, Msg: msg}.String())
}

// andList joins names as a list in prose: a, b and c.
func andList(names []string) string {
	if len(names) < 2 {
		return strings.Join(names, "")
	}
	return strings.Join(names[:len(names)-1], ", ") + " and " + names[len(names)-1]
}
