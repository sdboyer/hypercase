// Package report builds hypercase report: what changed in a corpus root
// between two git revisions, read from the repository's object store.
//
// It reads registries, archives and corpus checks' findings files, never Go
// source, and works from the hypercases' committed outcomes alone: a hypercase exists at
// a revision when its outcome file does. It shows each corpus check whose
// findings changed, and each perturbation's variant whose own gap changed, and
// ranks the changes: changed outcomes first, then hypercases that disappeared, then
// hypercases whose files changed under the same outcome, then hypercases whose inputs
// file alone changed, then hypercases that appeared, each with a line diff of its
// files, what changed in their reverse maps, and the input lines they come
// from, and the known gap the change closed, where it closed one. It shows the
// matrix of each corpus at the second revision, each input with the flaws it
// states, and, for a perturbation's variant, the gap that marks it, each known
// gap on the hypercase it marks, linked to its issue, and each hypercase as the run
// judges it, as the view does; the descriptions of what the registries and
// archives declare; and the problems it found, where it doesn't pick. It writes
// the report as an HTML page, as plain text, or as Markdown for a comment on a
// pull or merge request.
//
// It also builds the model of hypercase view, BuildView: one revision, the
// working tree or a commit, read through the same loader.
package report

import (
	"bytes"
	"errors"
	"fmt"
	"io/fs"
	"maps"
	"path"
	"path/filepath"
	"slices"
	"strings"

	"github.com/sdboyer/hypercase/archive"
	"github.com/sdboyer/hypercase/internal/diff"
	"github.com/sdboyer/hypercase/internal/gitfs"
	"github.com/sdboyer/hypercase/internal/registry"
	"github.com/sdboyer/hypercase/internal/revmap"
	introot "github.com/sdboyer/hypercase/internal/root"
)

// Options are what a report is asked for.
type Options struct {
	// Dir is the directory the report runs in, in a git working tree.
	Dir string
	// Env is git's environment, or nil for this process's.
	Env []string
	// Root is the corpus root, relative to Dir and inside the repository;
	// an absolute path is refused. When it is empty, the corpus root is
	// found as every command finds it: the nearest directory, from Dir
	// upward, that a registry at B names as its corpus root, or at A where
	// none at B does.
	Root string
	// A and B are the revisions to compare.
	A, B string
}

// A Rev is a revision: the name it was given by, and its commit, or, for
// the working tree a view reads, WorkingTree and "".
type Rev struct {
	Name, Commit string
}

// A Report is what changed in a corpus root between two revisions.
type Report struct {
	A, B Rev
	// Root is the corpus root, as a slash path from the top of the
	// repository.
	Root string
	// Unread, where it isn't "", says that the report read nothing at A,
	// and so shows no change, only the corpus at B: a registry of the
	// corpus root there is of a version this hypercase doesn't read, or a
	// corpus's directory there has an entry that is no input. The report
	// then has no findings or changes, and no problem at A.
	Unread string
	// Problems are what the report found that it can't show as it is: at
	// B, then at A.
	Problems []Problem
	// Findings are the corpus checks whose findings changed, by package,
	// then check.
	Findings []FindingsChange
	// VariantGaps are the perturbations' variants whose own gap changed,
	// by input.
	VariantGaps []VariantGapChange
	// Changes are the hypercases that changed, in rank order, and within a rank
	// by input, then test.
	Changes []Change
	// Matrices are the corpora at B, by name.
	Matrices []Matrix
	// Corpora describe each corpus at B or at A, by name, and Flaws
	// each flaw, by name.
	Corpora []Corpus
	Flaws   []Described
}

// A Problem is what the report found at one revision that it can't show
// as it is. The report shows the problem, and doesn't pick.
type Problem struct {
	At string // the revision's name
	// FromA records that the report found the problem at A, not at B. The
	// two revisions may go by the same name.
	FromA bool
	// Where is the file, then the section and line in it, from the top of
	// the repository, or "" for the corpus root as a whole.
	Where string
	Msg   string
	// Hypercase is, for a gap that marks a hypercase that ran nothing, the
	// hypercase's address, as the view names it; "" for any other problem.
	Hypercase string
}

// A Rank is a class of change to a hypercase. The ranks go in the order a
// report lists them: first the changes to hypercases that existed at A, then
// the hypercases that appeared.
type Rank int

const (
	OutcomeChanged Rank = iota // the hypercase's outcome differs
	Disappeared                // the hypercase is only at A
	BytesChanged               // another of its files differs, under the same outcome
	RangesChanged              // its inputs file alone differs, under the same outcome
	Appeared                   // the hypercase is only at B
)

// rankNames are the ranks' names, by rank, one for each.
var rankNames = [...]string{"outcome changed", "disappeared", "bytes changed", "ranges changed", "appeared"}

func (r Rank) String() string {
	return rankNames[r]
}

// A Change is one hypercase's change.
type Change struct {
	Rank  Rank
	Input string
	// Test is the hypercase's test, written <name>/<lang>, and testID the
	// same, as the loader built it.
	Test   string
	testID archive.TestID
	// Before and After are the outcome at A and at B, as the outcome file
	// holds it less its newline, or "" where the hypercase isn't.
	Before, After string
	// Files are the hypercase's other files that were added, changed or removed,
	// or whose reverse maps alone changed, by path, then, for a file
	// morphism's hypercase, its product's, by path. Its inputs file is none of
	// them.
	Files []FileChange
	// Inputs is how its inputs file changed, as a file's How says: added,
	// changed or removed, or "" where it didn't. Of a file morphism's hypercase
	// whose product the report leaves out, its product's maps aren't
	// compared.
	Inputs string
	// Flaws are what the input states, at B, or at A for a hypercase that
	// disappeared.
	Flaws []Flaw
	// Gap is the text of the gap that marks the hypercase, at the same
	// revision, or nil. GapClosed records that the hypercase's test passed
	// there, so the gap is closed, and the run fails the hypercase until the
	// gap is removed (verdict.closed); GapMisplaced, that the test ran nothing
	// there, so the run refuses the gap (verdict.misplaced); GapShared,
	// that the gap is a variant/* gap of the base's, which marks the
	// hypercase of a hand-written variant whose failure is the base's.
	Gap          Text
	GapClosed    bool
	GapMisplaced bool
	GapShared    bool
	// Closed is the text of the gap that marked the hypercase as a known
	// gap at A, where the change closed the gap: no gap marks the hypercase at
	// B, and its outcome there says passed. It is nil otherwise, as it is
	// for a gap at A that marked no known gap: on no hypercase, where the test ran
	// nothing, or on a hypercase the run failed, as one whose test passed.
	// ClosedShared records that the gap was a variant/* gap of the base's.
	Closed       Text
	ClosedShared bool
}

// A VariantGapChange is a perturbation's variant whose own gap changed
// between A and B: one revision alone has the gap, or its text, or how
// the run judges it, differs. Before and After are the gap at A and at B,
// each nil where no gap marks the variant there.
type VariantGapChange struct {
	Input         string
	Before, After *VariantGap
}

// Gap is the gap the change shows: B's, or A's where B has none.
func (ch VariantGapChange) Gap() *VariantGap {
	if ch.After == nil {
		return ch.Before
	}
	return ch.After
}

// Words say how the gap changed, after the gap's label: added, removed, or, for
// one at both revisions, reworded, where the run judges it alike at both, and
// now, where it judges it otherwise at B.
func (ch VariantGapChange) Words() string {
	switch {
	case ch.Before == nil:
		return ch.After.Label() + " added"
	case ch.After == nil:
		return ch.Before.Label() + " removed"
	case ch.Before.Closed == ch.After.Closed && ch.Before.Unrecorded == ch.After.Unrecorded:
		return ch.After.Label() + " reworded"
	}
	return ch.After.Label() + " now"
}

// variantGapChanges returns the changes to the gaps that mark
// perturbations' variants themselves, by input. It compares a gap's text
// as the archive writes it, and links it as B does.
func variantGapChanges(a, b *snapshot, links *linker) []VariantGapChange {
	marked := map[inputKey]bool{}
	for _, s := range []*snapshot{a, b} {
		for k, in := range s.inputs {
			if in.gap != "" {
				marked[k] = true
			}
		}
	}
	type judgedGap struct {
		text               string
		closed, unrecorded bool
	}
	judged := func(s *snapshot, k inputKey) judgedGap {
		if in := s.inputs[k]; in != nil {
			return judgedGap{in.gap, in.gapClosed, in.gapUnrecorded}
		}
		return judgedGap{}
	}
	var out []VariantGapChange
	for _, k := range slices.SortedFunc(maps.Keys(marked), inputKey.compare) {
		if judged(a, k) != judged(b, k) {
			out = append(out, VariantGapChange{Input: k.String(), Before: a.variantGap(k, links), After: b.variantGap(k, links)})
		}
	}
	return out
}

// A FileChange is one file of a hypercase that changed, by its path under the
// test's directory, or, for a file of a file morphism's product, by its
// path from the input's via/, as via/<morphism>/<lang>/<path>: its bytes, with a
// line diff from A to B, or its reverse map alone.
type FileChange struct {
	// Path is the file's path in its hypercase's out/ directory, or, for a
	// file of the hypercase's product, Product, its path under via/, which
	// starts with via/, the hypercase's test and the test's language.
	Path    string
	Product bool
	How     string // added, changed or removed, or RangesOnly
	// Diff is the line diff, and Added and Removed count its lines only at
	// B and only at A. Unaligned records that the diff left out a stretch
	// it can't align, so Added and Removed don't count the file's change.
	Diff           []diff.Line
	Added, Removed int
	Unaligned      bool
	// Ranges are what changed in the file's reverse map, where both
	// revisions map it: the lines of the map at A that B's lacks, then
	// those of B's that A's lacks.
	Ranges []RangeLine
	// Inputs are the input lines the file comes from, or nil where the
	// page shows none: where no revision it shows maps the file, or each
	// range it maps names lines the archive doesn't hold.
	Inputs *Inputs
}

// RangesOnly is how a file changed whose bytes are the same at both
// revisions, and whose reverse map isn't.
const RangesOnly = "ranges changed"

// A RangeLine is a line of a file's reverse map that one revision's map
// holds and the other's lacks: Kind is '-' for A's and '+' for B's, and
// Text is the line as the inputs file writes it, less its indent.
type RangeLine struct {
	Kind byte
	Text string
}

// A Flaw is a flaw an input states, with its description at B, or
// at A for a flaw B lacks. How is "" for what the input's own
// flaws section states, and Given or Kept for what a perturbation's
// variant states.
type Flaw struct {
	Name        string
	Description Text
	How         string
}

// Build reads both revisions and compares them. It reads every registry
// of the corpus root at both before it reads anything else. It refuses
// one of a version it doesn't read at B. At A, it reads nothing else, and
// the report says so (Report.Unread): a change that moves the hypercase a
// project requires to one that no longer reads the base's version is
// reported on, not refused. So is a corpus's directory with an entry that
// is no input, as walk.Inputs refuses it: it fails the report at B, and
// at A, which can't be changed, the report reads nothing more there and
// says so.
func Build(opts Options) (*Report, error) {
	repo, err := gitfs.Open(opts.Dir, opts.Env)
	if err != nil {
		return nil, err
	}
	defer repo.Close()
	var revs [2]Rev
	var trees [2]fs.FS
	for i, name := range []string{opts.A, opts.B} {
		commit, err := repo.Resolve(name)
		if err != nil {
			return nil, err
		}
		revs[i] = Rev{Name: name, Commit: commit}
		if trees[i], err = repo.Tree(commit); err != nil {
			return nil, err
		}
	}
	root, err := corpusRoot(command, opts.Root, repo.Prefix(), revs[:], trees[:])
	if err != nil {
		return nil, err
	}
	var regs [2]*registry.Declared
	var locs [2]located
	var unread *unreadSet
	for i := range revs {
		locs[i] = locate(root)
		if regs[i], err = readRegistries(command, revs[i], trees[i], locs[i]); i == 0 && errors.As(err, &unread) {
			continue
		} else if err != nil {
			return nil, err
		}
	}
	const advice = "Name a corpus root with --root, relative to the current directory, or run the report inside one"
	switch {
	case registered(regs[1]):
	case registered(regs[0]) || unread != nil:
		return nil, fmt.Errorf("%s at %s, though some do at %s, and the report shows the corpus at its second revision.\n%s", namesNone(root), revs[1].Name, revs[0].Name, advice)
	default:
		return nil, fmt.Errorf("%s, at %s or at %s.\n%s", namesNone(root), revs[0].Name, revs[1].Name, advice)
	}
	var snaps [2]*snapshot
	var refused *refusedEntry
	for i := range revs {
		if snaps[i], err = load(command, unread == nil && refused == nil, revs[i], trees[i], locs[i], regs[i]); i == 0 && errors.As(err, &refused) {
			// The base is read as one with no registry, which declares no
			// corpus, as it is where its registry is unread.
			if snaps[0], err = load(command, false, revs[0], trees[0], locs[0], nil); err != nil {
				return nil, err
			}
		} else if err != nil {
			return nil, err
		}
	}
	a, b := snaps[0], snaps[1]
	links := b.linker()
	r := &Report{A: a.rev, B: b.rev, Root: root.Dir()}
	if unread != nil || refused != nil {
		if unread != nil {
			r.Unread = unreadBase(unread, b.rev)
		} else {
			r.Unread = unlistedBase(command, refused, b.rev)
		}
		r.Problems = append(slices.Clone(b.problems), misplacedGaps(b)...)
		r.Matrices = matrices(b, nil, b.flaws, links)
		r.Corpora, r.Flaws = describe(a, b, links)
		return r, nil
	}
	for _, s := range []*snapshot{b, a} {
		ps := append(slices.Clone(s.problems), misplacedGaps(s)...)
		for i := range ps {
			ps[i].FromA = s == a
		}
		r.Problems = append(r.Problems, ps...)
	}
	// A flaw's description is B's, or A's where B lists no flaw of
	// its name.
	flaws := maps.Clone(a.flaws)
	maps.Copy(flaws, b.flaws)
	r.Findings = findingsChanges(a, b, links)
	r.VariantGaps = variantGapChanges(a, b, links)
	r.Changes = changes(a, b, flaws, links)
	r.Matrices = matrices(b, r.Changes, flaws, links)
	r.Corpora, r.Flaws = describe(a, b, links)
	return r, nil
}

// command names the report, in what it says.
const command = "report"

// linker returns the linker of the snapshot's link patterns, and records
// a problem for each pattern that isn't a regular expression, which links
// no text in what the snapshot's command shows.
func (s *snapshot) linker() *linker {
	links, bad := newLinker(s.links)
	for _, bl := range bad {
		regs := s.linkRegs[bl.pattern]
		verb := "gives"
		if len(regs) > 1 {
			verb = "give"
		}
		s.problem("", fmt.Sprintf("%s %s the issue link pattern %q, which is not a regular expression (%v), so the %s links no text through it.", andList(regs), verb, bl.pattern, bl.err, s.cmd))
	}
	return links
}

// corpusRoot returns the corpus root, as a directory of the repository.
// Given one, it is relative to the directory the command runs in, whose
// path from the top is prefix. Without one, it is found as every command
// finds it, by root.NearestRoot: the nearest directory, from prefix upward,
// that a registry at the last of revs names as its corpus root, or at the
// one before it where none there does, and so on, refusing a directory on
// the way, below the top, that is another repository's top in that
// revision's tree. The registries are read and checked by
// registry.ReadRoots, so that a file at the last revision that no reader
// takes fails the command, as an *unreadSet, and an earlier revision with
// such a file names no corpus root. trees are the revisions' trees, and cmd
// names the command, in what it says.
func corpusRoot(cmd, given, prefix string, revs []Rev, trees []fs.FS) (introot.RepoDir, error) {
	if given != "" {
		if filepath.IsAbs(given) {
			return introot.RepoDir{}, fmt.Errorf("--root %s is an absolute path. Name the corpus root relative to the current directory", given)
		}
		root, err := introot.ParseRepoDir(path.Join(prefix, filepath.ToSlash(given)))
		if err != nil {
			return introot.RepoDir{}, fmt.Errorf("--root %s is outside the repository", given)
		}
		return root, nil
	}
	here, err := introot.ParseRepoDir(prefix)
	if err != nil {
		return introot.RepoDir{}, err
	}
	for i := len(revs) - 1; i >= 0; i-- {
		roots, err := registry.ReadRoots(trees[i])
		var errs registry.SetErrors
		switch {
		case errors.As(err, &errs) && i == len(revs)-1:
			return introot.RepoDir{}, &unreadSet{cmd: cmd, rev: revs[i], errs: errs}
		case errors.As(err, &errs):
			continue
		case err != nil:
			return introot.RepoDir{}, fmt.Errorf("finding the registries at %s: %w", revs[i].Name, err)
		}
		root, ok, err := introot.NearestRoot(trees[i], roots, here)
		if err != nil {
			return introot.RepoDir{}, fmt.Errorf("%v, at %s.\nRun the %s in that repository, or name a corpus root of this one with --root, relative to the current directory.", err, revs[i].Name, cmd)
		}
		if ok {
			return root, nil
		}
	}
	var names []string
	for _, r := range revs {
		names = append(names, r.Name)
	}
	return introot.RepoDir{}, fmt.Errorf("no registry in %s/ names a directory from %s upward as its corpus root, at %s.\nName the corpus root with --root, relative to the current directory, or run the %s inside one.", introot.Registries, prefix, strings.Join(names, " or at "), cmd)
}

// namesNone says that no registry names the corpus root root, as the
// command says it.
func namesNone(root introot.RepoDir) string {
	return fmt.Sprintf("no registry in %s/ names the corpus root %s", introot.Registries, root)
}

// A located corpus root is the corpus root of one revision.
type located struct {
	dir introot.RepoDir // the corpus root, as a directory of the repository
	// lock is the corpus root's lock on disk, which the loader takes
	// shared around each archive's read of the harness directories, where
	// the revision is the working tree and the corpus root has a
	// testdata/ directory; or "", where it takes none, as at a commit,
	// whose files no update writes.
	lock string
}

// locate locates the corpus root root.
func locate(root introot.RepoDir) located { return located{dir: root} }

// at returns rel, a slash path from the corpus root, from the top of the
// repository.
func (l located) at(rel string) string { return path.Join(l.dir.Dir(), rel) }

// changes compares every hypercase of the two snapshots, and ranks those that
// changed. A hypercase whose product either revision leaves out has no product
// to compare. A hypercase whose files are the same ranks on its inputs file,
// byte for byte, less the maps of a product either revision leaves out.
// flaws holds each flaw's description.
func changes(a, b *snapshot, flaws map[string]string, links *linker) []Change {
	keys := map[hypercaseKey]bool{}
	for k := range a.hypercases {
		keys[k] = true
	}
	for k := range b.hypercases {
		keys[k] = true
	}
	sorted := slices.SortedFunc(maps.Keys(keys), hypercaseKey.compare)

	var out []Change
	for _, k := range sorted {
		ca, cb := a.hypercases[k], b.hypercases[k]
		ch := Change{Input: k.c.String(), Test: k.test.String(), testID: k.test}
		at := b
		switch {
		case ca == nil:
			ch.Rank, ch.After = Appeared, cb.line
		case cb == nil:
			ch.Rank, ch.Before = Disappeared, ca.line
			at = a
		case ca.line != cb.line:
			ch.Rank, ch.Before, ch.After = OutcomeChanged, ca.line, cb.line
		default:
			ch.Rank, ch.Before, ch.After = BytesChanged, ca.line, cb.line
		}
		leftOut := a.leftOut[k] || b.leftOut[k]
		ch.Files = fileChanges([2]*snapshot{a, b}, k, !leftOut)
		onceDiffs(ch.Files)
		var ia, ib *inputsFile
		if ca != nil {
			ia = ca.inputs
		}
		if cb != nil {
			ib = cb.inputs
		}
		// An inputs file maps a product's files under productPrefix,
		// which a revision that leaves the product out reads as no
		// file of the hypercase.
		var product string
		if leftOut {
			product = productPrefix(k.test)
		}
		ch.Inputs = inputsChange(ia, ib, product)
		if ch.Rank == BytesChanged && !slices.ContainsFunc(ch.Files, func(f FileChange) bool { return f.How != RangesOnly }) {
			if ch.Inputs == "" {
				continue
			}
			ch.Rank = RangesChanged
		}
		ch.Flaws = at.statedFlaws(k.c, flaws, links)
		if text, ok := at.gaps[k]; ok {
			v := at.judge(k)
			ch.Gap, ch.GapClosed, ch.GapMisplaced, ch.GapShared = links.text(text), v.closed, v.misplaced, at.shared[k]
		}
		if text, ok := a.gaps[k]; ok && a.judge(k).knownGap && cb != nil && cb.outcome.State == archive.Passed {
			if _, still := b.gaps[k]; !still {
				ch.Closed, ch.ClosedShared = links.text(text), a.shared[k]
			}
		}
		out = append(out, ch)
	}
	slices.SortStableFunc(out, func(x, y Change) int { return int(x.Rank) - int(y.Rank) })
	return out
}

// inputsChange returns how a hypercase's inputs file changed from a to b, as
// a file's How says, or "" where it didn't: where both are absent, or
// both present with the same bytes, less the maps of the files under
// product, where product isn't "".
func inputsChange(a, b *inputsFile, product string) string {
	switch {
	case a == nil && b == nil:
		return ""
	case a == nil:
		return "added"
	case b == nil:
		return "removed"
	case bytes.Equal(a.less(product), b.less(product)):
		return ""
	}
	return "changed"
}

// fileChanges returns a hypercase's files, other than its outcome and its inputs
// file, that differ between two revisions, or whose reverse maps alone
// do, by path, then its product's, by path, each with its diff and its
// input lines, when products says to compare them. snaps are the
// revisions, either of which may lack the hypercase.
func fileChanges(snaps [2]*snapshot, k hypercaseKey, products bool) []FileChange {
	hypercases := [2]*hypercaseAt{snaps[0].hypercases[k], snaps[1].hypercases[k]}
	var files, product [2]map[string][]byte
	for i, c := range hypercases {
		if c != nil {
			files[i], product[i] = c.files, c.product
		}
	}
	if !products {
		product = [2]map[string][]byte{}
	}
	return append(changedFiles(snaps, hypercases, k, files, false), changedFiles(snaps, hypercases, k, product, true)...)
}

// productPrefix is what the path of a file of a file morphism's product
// starts with, as the report names it and an inputs file maps it:
// via/<morphism>/, as in its archive's packed file in a harness
// directory.
func productPrefix(morphism archive.TestID) string {
	return revmap.Product(archive.InputID{}, morphism.Name(), "")
}

// mapKey is the path a hypercase's inputs file maps the changed file fc under,
// in the hypercase's reverse maps: its path, or for a file of its product, the
// name of the base's via/<morphism>/<lang>/ section that commits it.
func mapKey(fc FileChange, test archive.TestID) string {
	if !fc.Product {
		return fc.Path
	}
	return archive.InputID{}.Via(test, strings.TrimPrefix(fc.Path, productPrefix(test))).String()
}

// changedFiles returns the files that differ between two revisions' sets
// of a hypercase's files, or of its product's, as product says, or whose
// reverse maps alone do, by path, each with its diff, what changed in its
// map and its input lines. A product's file's path is under
// productPrefix. Either hypercase may be nil.
func changedFiles(snaps [2]*snapshot, hypercases [2]*hypercaseAt, k hypercaseKey, set [2]map[string][]byte, product bool) []FileChange {
	ca, cb := hypercases[0], hypercases[1]
	fa, fb := set[0], set[1]
	paths := map[string]bool{}
	for p := range fa {
		paths[p] = true
	}
	for p := range fb {
		paths[p] = true
	}
	var out []FileChange
	for _, p := range slices.Sorted(maps.Keys(paths)) {
		da, inA := fa[p]
		db, inB := fb[p]
		fc := FileChange{Path: p, Product: product}
		if product {
			fc.Path = productPrefix(k.test) + p
		}
		if inA && inB {
			fc.Ranges = rangeChanges(ca.writtenOf(mapKey(fc, k.test)), cb.writtenOf(mapKey(fc, k.test)))
		}
		switch {
		case !inA:
			fc.How = "added"
		case !inB:
			fc.How = "removed"
		case !bytes.Equal(da, db):
			fc.How = "changed"
		case len(fc.Ranges) > 0:
			fc.How = RangesOnly
		default:
			continue
		}
		if fc.How != RangesOnly {
			fc.Diff, fc.Added, fc.Removed, fc.Unaligned = lineDiff(da, db)
		}
		fc.Inputs = inputsOf(snaps, hypercases, k, fc, [2]bool{inA, inB})
		out = append(out, fc)
	}
	return out
}

// rangeChanges returns the lines of a file's reverse map at A that B's
// lacks, then those of B's that A's lacks, each in its map's order, or nil
// unless both maps are given. The maps are canonical, so neither holds a
// line twice, and they are equal exactly when no line is returned.
func rangeChanges(a, b *revmap.File) []RangeLine {
	if a == nil || b == nil {
		return nil
	}
	var out []RangeLine
	la, lb := a.Lines(), b.Lines()
	for _, l := range only(la, lb) {
		out = append(out, RangeLine{Kind: '-', Text: l})
	}
	for _, l := range only(lb, la) {
		out = append(out, RangeLine{Kind: '+', Text: l})
	}
	return out
}

// statedFlaws returns what an input states, each with its description from
// flaws.
func (s *snapshot) statedFlaws(k inputKey, flaws map[string]string, links *linker) []Flaw {
	c := s.inputs[k]
	if c == nil {
		return nil
	}
	var out []Flaw
	for _, st := range c.flaws {
		out = append(out, Flaw{Name: st.name, Description: links.text(flaws[st.name]), How: st.how})
	}
	return out
}
