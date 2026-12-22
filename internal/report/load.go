package report

import (
	"bytes"
	"cmp"
	"errors"
	"fmt"
	"io/fs"
	"maps"
	"slices"
	"strings"

	"github.com/sdboyer/hypercase/archive"
	"github.com/sdboyer/hypercase/internal/cases"
	"github.com/sdboyer/hypercase/internal/registry"
	"github.com/sdboyer/hypercase/internal/revmap"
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
	links    []registry.IssueLink
	// linkRegs holds the registries that give each link pattern, by path.
	linkRegs map[string][]string
	// types holds the description of each corpus type, by its directory.
	types map[string]string
	// tests holds each test the registries claim, by name and language,
	// which is unique per corpus root.
	tests map[archive.TestID]*aTest
	flaws map[string]string // flaw → description
	// properties holds the names of the properties the registries list.
	properties map[string]bool
	// perturbations holds each corpus's perturbations, by the variant
	// each makes in the language of the registries that list it.
	perturbations map[string]map[archive.InputID]registry.Perturbation // corpus → variant → its perturbation's declaration
	// owned holds the variants over each corpus whose perturbation some
	// registry of their language owns, whose package writes their own
	// inputs.
	owned map[string]map[archive.InputID]bool
	// fileConverters is what the registries say of the tests over each
	// corpus, as registry.FileConverters reads them, as hypercase strip and
	// the root-package check read them: whether each is a file converter,
	// whose case commits a product under via/<converter>/<lang>/.
	fileConverters map[string]map[archive.TestID]bool
	inputs         map[inputKey]*inputAt
	cases          map[caseKey]*caseAt
	// usedConverters holds the converters some registry declares that no
	// registry owns, which skip nothing, as every converter.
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
	// leftOut holds the cases whose product the report leaves out: those
	// with a via/<converter>/<lang>/ section whose converter no registry
	// declares as a file converter over the corpus.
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

// An aTest is a test that the registries claim: a suite, or a converter its
// package owns.
type aTest struct {
	description string
	// outputs are its output declarations, and a file converter's product
	// declarations, each as via/<converter>/<lang>/<pattern>.
	outputs    []registry.Output
	classifier *registry.Classifier
	corpora    map[string]bool
	// positions records that the registry that claims the test records
	// that the project supplies Positions.
	positions bool
	// registries are the registries that claim the test, by path. When
	// two do, the test is in conflict, and the report shows neither one's
	// description, outputs or classifier.
	registries []string
	conflict   bool
	// noProbe records that the first registry that claims the test declares
	// it with no probe: as a converter, or as a suite whose registry
	// records that it has none.
	noProbe bool
}

// test returns the test that the registries claim over the corpus, if
// they do.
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

// An inputsFile is a case's inputs file: its bytes, and the reverse maps it
// holds, by the file each maps, a product's file as
// via/<test>/<lang>/<path>.
// maps is nil where the report shows none of them: where the file doesn't
// parse, or the case didn't run.
type inputsFile struct {
	data []byte
	maps map[string]revmap.File
}

// less returns the inputs file's bytes less its maps of the files under
// prefix, as Format writes what is left, or its bytes where prefix is ""
// or the report reads no maps from it.
func (in *inputsFile) less(prefix string) []byte {
	if prefix == "" || in.maps == nil {
		return in.data
	}
	var files []revmap.File
	for p, f := range in.maps {
		if !strings.HasPrefix(p, prefix) {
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
// does: one registry alone claims it, as a converter or as a suite whose
// registry records no probe, or it is a converter that no registry owns.
func (s *snapshot) noProbe(id archive.TestID) bool {
	if c, ok := s.tests[id]; ok {
		return !c.conflict && c.noProbe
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
// be nil.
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

// A found registry is one of the corpus root's, as a revision commits it.
// Its paths are from the top of the repository.
type found struct {
	path     string // the registry
	pkg      string // its package's directory
	findings string // its package's findings directory
	reg      *registry.Registry
}

// readRegistries reads the corpus root's registries at a revision, as a
// registry.Set of the revision's module, which a snapshot is loaded from.
// Registries the set refuses are an *unreadSet, which says why of each, as
// unreadable does, for cmd, the command.
func readRegistries(cmd string, rev Rev, tree fs.FS, loc located) ([]found, error) {
	sub, err := fs.Sub(tree, loc.mod)
	if err != nil {
		return nil, err
	}
	set, err := registry.ReadSet(sub, loc.root)
	var errs registry.SetErrors
	switch {
	case errors.As(err, &errs):
		return nil, &unreadSet{cmd: cmd, rev: rev, loc: loc, errs: errs}
	case err != nil:
		return nil, fmt.Errorf("finding the registries at %s: %w", rev.Name, err)
	}
	var out []found
	for _, g := range set.Regs {
		out = append(out, found{path: loc.at(g.Path()), pkg: loc.at(g.Package.Dir()), findings: loc.at(g.Package.Findings()), reg: g.Registry})
	}
	return out, nil
}

// An unreadSet is a revision's registries that a registry.Set of the
// corpus root refuses, as cmd, the command, read them.
type unreadSet struct {
	cmd  string
	rev  Rev
	loc  located
	errs registry.SetErrors
}

// path is the first registry the set refuses, by its path from the top of
// the repository.
func (e *unreadSet) path() string { return e.loc.at(e.errs[0].Path) }

func (e *unreadSet) Error() string {
	msgs := make([]string, len(e.errs))
	for i, se := range e.errs {
		msgs[i] = unreadable(e.cmd, e.loc.at(se.Path), e.rev, se.Err).Error()
	}
	return strings.Join(msgs, "\n")
}

// unreadBase returns what the command says of a base whose registries a
// set refuses, e's: why of each, and that it shows no change since the
// base, only the corpus at head. The base can't be changed, so it gives
// no fix.
func unreadBase(e *unreadSet, head Rev) string {
	whats := make([]string, len(e.errs))
	for i, se := range e.errs {
		whats[i] = refusal(e.loc.at(se.Path), e.rev, se.Err)
	}
	return fmt.Sprintf("%s. The %s shows no change since %s, only the corpus at %s.", strings.Join(whats, "; "), e.cmd, e.rev.Name, head.Name)
}

// refusal says why the registry at p, at rev, can't be read, for err, the
// reason registry.ReadSet or registry.Peek gives.
func refusal(p string, rev Rev, err error) string {
	var fe *registry.FormatError
	switch {
	case errors.As(err, &fe):
		return fmt.Sprintf("%s at %s has registry format %d, and this hypercase reads format %d", p, rev.Name, fe.Format, registry.Format)
	case errors.Is(err, registry.ErrNoTests):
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
	case errors.As(err, &fe), errors.Is(err, registry.ErrNoTests):
		return fmt.Errorf("%s.", refusal(p, rev, err))
	}
	return fmt.Errorf("%s at %s can't be read: %w", p, rev.Name, err)
}

// load reads the corpus root at a revision, from the registries that
// record it, for cmd, the command, which compares the revision with
// another where compares says so: every archive in the corpora they
// declare, as walk.Inputs lists them, and each of their packages' findings
// files. An entry of a corpus's directory that walk.Inputs refuses is a
// *refusedEntry.
func load(cmd string, compares bool, rev Rev, tree fs.FS, loc located, regs []found) (*snapshot, error) {
	s := &snapshot{
		cmd:            cmd,
		compares:       compares,
		rev:            rev,
		root:           loc.path,
		loc:            loc,
		linkRegs:       map[string][]string{},
		types:          map[string]string{},
		tests:          map[archive.TestID]*aTest{},
		flaws:          map[string]string{},
		properties:     map[string]bool{},
		perturbations:  map[string]map[archive.InputID]registry.Perturbation{},
		owned:          map[string]map[archive.InputID]bool{},
		usedConverters: map[archive.TestID]bool{},
		leftOut:        map[caseKey]bool{},
		inputs:         map[inputKey]*inputAt{},
		cases:          map[caseKey]*caseAt{},
		gaps:           map[caseKey]string{},
		gapAt:          map[caseKey]string{},
		shared:         map[caseKey]bool{},
		sections:       map[archiveKey]map[string][]byte{},
		archives:       map[archiveKey]*archive.Archive{},
		dropped:        map[archiveKey]map[string]bool{},
		checks:         map[checkKey]string{},
		findings:       map[checkKey][]string{},
		unread:         map[checkKey]bool{},
	}
	parsed := make([]*registry.Registry, len(regs))
	for i, f := range regs {
		parsed[i] = f.reg
	}
	s.fileConverters = registry.FileConverters(parsed)
	declared := map[string]bool{} // the corpora's directories
	for _, f := range regs {
		g := f.reg
		s.links = append(s.links, g.IssueLinks...)
		for _, l := range g.IssueLinks {
			if !slices.Contains(s.linkRegs[l.Pattern], f.path) {
				s.linkRegs[l.Pattern] = append(s.linkRegs[l.Pattern], f.path)
			}
		}
		for _, p := range g.Flaws {
			if _, ok := s.flaws[p.Name]; !ok {
				s.flaws[p.Name] = p.Description
			}
		}
		for _, p := range g.Properties {
			s.properties[p.Name] = true
		}
		for _, ty := range g.Types {
			declared[ty.Dir] = true
			if _, ok := s.types[ty.Dir]; !ok {
				s.types[ty.Dir] = ty.Description
			}
			if s.perturbations[ty.Dir] == nil {
				s.perturbations[ty.Dir] = map[archive.InputID]registry.Perturbation{}
				s.owned[ty.Dir] = map[archive.InputID]bool{}
			}
			for _, tr := range ty.Perturbations {
				id := archive.PerturbationID(tr.Name, g.Lang)
				if _, ok := s.perturbations[ty.Dir][id]; !ok {
					s.perturbations[ty.Dir][id] = tr
				}
				s.owned[ty.Dir][id] = s.owned[ty.Dir][id] || tr.Owned
			}
		}
		claim := func(name, description string, outputs []registry.Output, classifier *registry.Classifier, corpora []string, noProbe bool) {
			id := archive.NewTestID(name, g.Lang)
			c := s.tests[id]
			if c == nil {
				c = &aTest{description: description, outputs: outputs, classifier: classifier, corpora: map[string]bool{}, positions: g.Positions, noProbe: noProbe}
				s.tests[id] = c
			}
			if !slices.Contains(c.registries, f.path) {
				c.registries = append(c.registries, f.path)
			}
			for _, corpus := range corpora {
				declared[corpus] = true
				c.corpora[corpus] = true
			}
		}
		for _, suite := range g.Suites {
			claim(suite.Name, suite.Description, suite.Outputs, suite.Classifier, suite.Corpora, suite.Probe != nil && !*suite.Probe)
		}
		for _, l := range g.Converters {
			if l.Owned {
				// A file converter's product declarations are described
				// with its outputs, each named
				// via/<converter>/<lang>/<pattern>, as its product's files
				// are shown, and its map names them.
				outputs := slices.Clone(l.Outputs)
				for _, o := range l.ProductFiles {
					outputs = append(outputs, registry.Output{Pattern: archive.InputID{}.Via(archive.NewTestID(l.Name, g.Lang), o.Pattern).String(), Description: o.Description, Inputs: o.Inputs})
				}
				claim(l.Name, l.Description, outputs, nil, l.Corpora, true)
			} else {
				s.usedConverters[archive.NewTestID(l.Name, g.Lang)] = true
			}
		}
	}
	for _, id := range slices.SortedFunc(maps.Keys(s.tests), archive.TestID.Compare) {
		if c := s.tests[id]; len(c.registries) > 1 {
			s.problem("", fmt.Sprintf("%s each claim the test %s, and a test is unique per language per corpus root, so the "+s.cmd+" shows neither one's description of it.", andList(c.registries), id))
			c.description, c.outputs, c.classifier, c.conflict = "", nil, nil, true
		}
	}
	for _, corpus := range slices.Sorted(maps.Keys(declared)) {
		dir := loc.at(loc.root.Corpus(corpus))
		inputs, err := walk.Inputs(tree, dir, false)
		var e *walk.EntryError
		switch {
		case errors.As(err, &e):
			return nil, &refusedEntry{rev: rev, err: e}
		case err != nil:
			return nil, fmt.Errorf("reading %s at %s: %w", dir, rev.Name, err)
		}
		for _, in := range inputs {
			data, err := fs.ReadFile(tree, in.Path)
			if err != nil {
				return nil, fmt.Errorf("reading %s at %s: %w", in.Path, rev.Name, err)
			}
			if err := s.addArchive(corpus, in.Name, in.Path, data); err != nil {
				return nil, fmt.Errorf("%s at %s: %w", in.Path, rev.Name, err)
			}
		}
	}
	s.unclaimedTests()
	if err := s.readFindings(tree, regs); err != nil {
		return nil, err
	}
	return s, nil
}

// addArchive reads the inputs and cases of the archive at p. It places each
// section by its name: an input's in/ sections and its other hand-written
// sections, and a perturbation's in/ and delete, belong to the input, its
// out/<test>/<lang>/ sections to its cases, and its via/<converter>/<lang>/
// sections, a file converter's product, to the converter's case. A perturbation's
// declined section says why the perturbation declines the base, and it
// places it in no input: the report doesn't show it, and the section is a
// problem only where no corpus type lists the perturbation and the archive
// holds no other section of its variant. A section it can't place is a
// problem, and so is a case with no outcome file, which doesn't exist. It
// reads what an input states and what a case's outcome is with the archive
// package's parsers, and fails on a section of those it can't read.
func (s *snapshot) addArchive(corpus, name, p string, data []byte) error {
	a := archive.Parse(data)
	baseKey := inputKey{corpus: corpus, archive: name}
	s.inputs[baseKey] = &inputAt{path: p, description: strings.TrimSpace(string(a.Comment))}
	var perturbations []inputKey        // the archive's perturbations' variants
	var declined []inputKey             // the variants whose declined section the archive holds
	withSections := map[inputKey]bool{} // the inputs a section is placed in
	var inArchive []caseKey             // the archive's cases, in the order found
	inputOf := func(k inputKey) *inputAt {
		if s.inputs[k] == nil {
			s.inputs[k] = &inputAt{path: p}
			if k.in.Kind() == archive.Perturbation {
				perturbations = append(perturbations, k)
			}
		}
		return s.inputs[k]
	}
	place := func(k inputKey) *inputAt {
		withSections[k] = true
		return inputOf(k)
	}
	dropped := map[string]bool{}
	s.dropped[archiveKey{corpus: corpus, archive: name}] = dropped
	drop := func(section, msg string) {
		dropped[section] = true
		s.problem(p+", "+section, msg)
	}
	cantPlace := func(section string) {
		drop(section, "the "+s.cmd+" can't place the section in an input or a case, and leaves it out.")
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
			place(k)
			c := caseOf(caseKey{c: k, test: m.Test()})
			switch file := m.Path(); file {
			case revmap.Name:
				c.inputs = &inputsFile{data: sec.Data}
				parsed, err := revmap.Parse(sec.Data)
				if err != nil {
					s.problem(p+", "+sec.Name, fmt.Sprintf("the inputs file can't be read: %v. So the "+s.cmd+" shows no ranges for the case's files.", err))
					continue
				}
				c.inputs.maps = map[string]revmap.File{}
				for _, f := range parsed {
					c.inputs.maps[f.Path] = f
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
			// converter's case. A via/ of a test the registries don't
			// name over the corpus may be one, as cases.Part has it.
			converter := m.Test()
			if !cases.Part(m, s.fileConverters[corpus]) {
				drop(sec.Name, fmt.Sprintf("the section is a product of %s, and no %s registry declares a file converter named %s over testdata/%s/, so the "+s.cmd+" leaves it out"+s.also(", and doesn't compare its case's product")+".", converter, converter.Lang(), converter.Name(), corpus))
				s.leftOut[caseKey{c: k, test: converter}] = true
				continue
			}
			place(k)
			caseOf(caseKey{c: k, test: converter}).product[m.Path()] = sec.Data
		case archive.In, archive.Delete:
			// An input, or a variant's deleted inputs.
			place(k)
		case archive.Declined:
			declined = append(declined, k)
		case archive.About:
			place(k).description = strings.TrimSpace(string(sec.Data))
		case archive.Flaws:
			names, ps := archive.ParseFlawsIn(sec.Name, sec.Data)
			if len(ps) > 0 {
				return errors.New(ps[0].String())
			}
			c := place(k)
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
			place(k)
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
			place(k)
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
			dirs = append(dirs, ck.c.in.OutDir(ck.test))
		}
		if len(c.product) > 0 {
			dirs = append(dirs, ck.c.in.ViaDir(ck.test))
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
	for _, k := range declined {
		if _, listed := s.perturbations[corpus][k.in]; !listed && !withSections[k] {
			s.problem(p+", "+k.in.Prefix(), fmt.Sprintf("no corpus type of testdata/%s/ in a %s registry lists the perturbation %s, and the archive records that it declines the base.", corpus, k.in.Lang(), k.in.Name()))
		}
	}
	for _, k := range perturbations {
		tr, ok := s.perturbations[corpus][k.in]
		if !ok {
			if withSections[k] {
				s.problem(p+", "+k.in.Prefix(), fmt.Sprintf("no corpus type of testdata/%s/ in a %s registry lists the perturbation %s, so the "+s.cmd+" can't say what its variant states.", corpus, k.in.Lang(), k.in.Name()))
			}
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
	return nil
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
// via/<test>/<lang>/<path>, except where the report leaves the product out,
// whose files it doesn't compare. p is the archive's path.
func (s *snapshot) checkInputs(p string, ck caseKey, c *caseAt) {
	dir := p + ", " + ck.c.in.OutDir(ck.test)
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
		c.inputs.maps = nil
		return
	case c.inputs.maps == nil:
		return // it doesn't parse, which is a problem already
	}
	// An inputs file maps a product's files by the base's via/ names.
	via := archive.InputID{}.ViaDir(ck.test)
	files := map[string]bool{}
	for f := range c.files {
		if f != archive.FailureFile {
			files[f] = true
		}
	}
	for f := range c.product {
		files[archive.InputID{}.Via(ck.test, f).String()] = true
	}
	sections := s.sections[archiveKey{corpus: ck.c.corpus, archive: ck.c.archive}]
	for _, f := range slices.Sorted(maps.Keys(c.inputs.maps)) {
		if !files[f] && !(s.leftOut[ck] && strings.HasPrefix(f, via)) {
			s.problem(dir+revmap.Name, fmt.Sprintf("the inputs file maps %s, and the case has no such file.", f))
		}
		for _, r := range c.inputs.maps[f].Ranges {
			if why := badRange(r, sections); why != "" {
				s.problem(dir+revmap.Name, fmt.Sprintf("the inputs file maps %s to %s, and %s, so the "+s.cmd+" shows no lines of the range.", f, r, why))
			}
		}
	}
	for _, f := range slices.Sorted(maps.Keys(files)) {
		if _, ok := c.inputs.maps[f]; !ok {
			s.problem(dir+revmap.Name, fmt.Sprintf("the inputs file doesn't map %s, a file of the case, so the "+s.cmd+" shows no ranges for it.", f))
		}
	}
}

// unclaimedTests records a problem for each test that has committed
// cases over a corpus, and that no registry claims over it.
func (s *snapshot) unclaimedTests() {
	type key struct {
		corpus string
		test   archive.TestID
	}
	count := map[key]int{} // → cases
	for k := range s.cases {
		if _, ok := s.test(k.c.corpus, k.test); !ok {
			count[key{k.c.corpus, k.test}]++
		}
	}
	keys := slices.SortedFunc(maps.Keys(count), func(a, b key) int {
		return cmp.Or(cmp.Compare(a.corpus, b.corpus), a.test.Compare(b.test))
	})
	for _, k := range keys {
		cases := "1 case"
		if n := count[k]; n > 1 {
			cases = fmt.Sprintf("%d cases", n)
		}
		s.problem(s.loc.at(s.loc.root.Corpus(k.corpus))+"/", fmt.Sprintf("the directory holds %s of the test %s, and no %s registry claims a test named %s over it.", cases, k.test, k.test.Lang(), k.test.Name()))
	}
}

// also returns what follows, for a command that compares two revisions,
// and "" for one that compares none.
func (s *snapshot) also(what string) string {
	if !s.compares {
		return ""
	}
	return what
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

// relTo returns p relative to dir, an ancestor of p or p itself.
func relTo(dir, p string) string {
	switch {
	case dir == p:
		return "."
	case dir == ".":
		return p
	}
	return strings.TrimPrefix(p, dir+"/")
}
