package report

import (
	"cmp"
	"encoding/base64"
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
	"github.com/sdboyer/hypercase/internal/crosscheck"
	"github.com/sdboyer/hypercase/internal/crosscheck/langs"
	"github.com/sdboyer/hypercase/internal/gitfs"
	"github.com/sdboyer/hypercase/internal/registry"
	"github.com/sdboyer/hypercase/internal/revmap"
	introot "github.com/sdboyer/hypercase/internal/root"
	"github.com/sdboyer/hypercase/internal/view"
)

// workingLock returns the lock of the corpus root root in the working tree
// whose top is top, on disk, or "" where the corpus root has no testdata/
// directory, whose lock file is in it: there, no update writes, and the
// view takes no lock.
func workingLock(top string, root introot.RepoDir) string {
	dir := filepath.Join(top, filepath.FromSlash(root.Dir()))
	if fi, err := os.Lstat(introot.TestdataIn(dir)); err != nil || !fi.IsDir() {
		return ""
	}
	return introot.LockIn(dir)
}

// WorkingTree is the name a view gives the working tree, its revision when
// it is given none.
const WorkingTree = "the working tree"

// ViewOptions are what a view is asked for.
type ViewOptions struct {
	// Dir is the directory the view runs in, in a git working tree.
	Dir string
	// Env is git's environment, or nil for this process's.
	Env []string
	// Root is the corpus root, relative to Dir and inside the repository,
	// as Options' Root is, and found as a report finds it when empty, at
	// the revision shown.
	Root string
	// Rev is the revision to show, which must resolve to a commit, or ""
	// for the working tree, which the view reads from disk as it reads a
	// commit, following no symbolic link ([gitfs.WorkTree]).
	Rev string
	// Base is the revision to show what changed since, which must resolve
	// to a commit, or "" for none. The view finds the corpus root at Rev,
	// or at Base where Rev has no module there, as a report finds it at
	// its second revision or its first.
	Base string
}

// viewCommand names the view, in what it says.
const viewCommand = "view"

// BuildView reads one revision of a corpus root, through the loader the
// report reads each of its revisions with, and returns its model: its
// registries' packages, flaws, types and tests; each corpus's
// matrix; the archives' sections; and the problems the loader found.
// Given a base, it reads the base too, and the model's changes are what
// changed since it, of the hypercases as the report ranks them, of the corpus
// checks' findings as the report gives them, and of what the report
// ranks no hypercase on. It reads every registry of the corpus root before it
// reads anything else, and refuses one of a version it doesn't read at the
// revision shown. At the base, it reads nothing else, and the model has
// no changes, and a problem that says why, as a report says it. So it is
// for a corpus's directory with an entry that is no input, as walk.Inputs
// refuses it, which fails the view at the revision shown.
func BuildView(opts ViewOptions) (*view.Model, error) {
	repo, err := gitfs.Open(opts.Dir, opts.Env)
	if err != nil {
		return nil, err
	}
	defer repo.Close()
	commitOf := func(name string) (Rev, fs.FS, error) {
		commit, err := repo.Resolve(name)
		if err != nil {
			return Rev{}, nil, err
		}
		tree, err := repo.Tree(commit)
		return Rev{Name: name, Commit: commit}, tree, err
	}
	var revs []Rev
	var trees []fs.FS
	if opts.Base != "" {
		rev, tree, err := commitOf(opts.Base)
		if err != nil {
			return nil, err
		}
		revs, trees = append(revs, rev), append(trees, tree)
	}
	rev := Rev{Name: WorkingTree}
	var tree fs.FS
	var workTop string // the working tree's top on disk, where the view shows it
	if opts.Rev == "" {
		if workTop, err = repo.Top(); err != nil {
			return nil, err
		}
		tree = gitfs.WorkTree(workTop)
	} else if rev, tree, err = commitOf(opts.Rev); err != nil {
		return nil, err
	}
	revs, trees = append(revs, rev), append(trees, tree)
	root, err := corpusRoot(viewCommand, opts.Root, repo.Prefix(), revs, trees)
	if err != nil {
		return nil, err
	}
	head := len(revs) - 1
	regs := make([]*registry.Declared, len(revs))
	locs := make([]located, len(revs))
	var unread *unreadSet
	for i := range revs {
		locs[i] = locate(root)
		if i == head && opts.Rev == "" {
			locs[i].lock = workingLock(workTop, root)
		}
		if regs[i], err = readRegistries(viewCommand, revs[i], trees[i], locs[i]); i < head && errors.As(err, &unread) {
			continue
		} else if err != nil {
			return nil, err
		}
	}
	const advice = "Name a corpus root with --root, relative to the current directory, or run the view inside one"
	switch {
	case !registered(regs[head]) && head > 0 && (registered(regs[0]) || unread != nil):
		return nil, fmt.Errorf("%s at %s, though some do at %s, and the view shows the corpus at %s.\n%s", namesNone(root), rev.Name, revs[0].Name, rev.Name, advice)
	case !registered(regs[head]):
		return nil, fmt.Errorf("%s at %s.\n%s", namesNone(root), rev.Name, advice)
	}
	if unread != nil {
		// The base is left unread, and the view shows the revision alone.
		revs, trees, regs, locs, head = revs[head:], trees[head:], regs[head:], locs[head:], 0
	}
	snaps := make([]*snapshot, len(revs))
	var refused *refusedEntry
	for i := range revs {
		if snaps[i], err = load(viewCommand, head > 0, revs[i], trees[i], locs[i], regs[i]); i < head && errors.As(err, &refused) {
			break
		} else if err != nil {
			return nil, err
		}
	}
	if refused != nil {
		// A base whose corpus has an entry that is no input is left
		// unread too, and the revision is read as one compared with none.
		revs, trees, regs, locs, head = revs[head:], trees[head:], regs[head:], locs[head:], 0
		snaps = snaps[:1]
		if snaps[0], err = load(viewCommand, false, revs[0], trees[0], locs[0], regs[0]); err != nil {
			return nil, err
		}
	}
	// Each revision's subject, which the loader doesn't read.
	subjects := make([]string, len(revs))
	for i, r := range revs {
		if r.Commit == "" {
			continue
		}
		if subjects[i], err = repo.Subject(r.Commit); err != nil {
			return nil, err
		}
	}
	hs := snaps[head]
	links := hs.linker()
	m := newModel(hs, links)
	m.Rev.Subject = subjects[head]
	switch {
	case unread != nil:
		m.Problems = append([]view.Problem{{Where: unread.path(), Msg: unreadBase(unread, rev)}}, m.Problems...)
	case refused != nil:
		m.Problems = append([]view.Problem{{Where: refused.err.Path, Msg: unlistedBase(viewCommand, refused, rev)}}, m.Problems...)
	}
	if head > 0 {
		// The base's model links its text with the base's own patterns,
		// and has a problem for each of them that isn't a regular
		// expression, as the head's has for its.
		bs := snaps[0]
		m.Changes = viewChanges(bs, hs, newModel(bs, bs.linker()), m, links)
		m.Changes.Base.Subject = subjects[0]
	}
	m.Navigate()
	m.AddTodo()
	return m, nil
}

// newModel returns the model of a snapshot, from the registries it is
// loaded from. Every list in it has one order, so the model depends only
// on the snapshot.
func newModel(s *snapshot, links *linker) *view.Model {
	d := s.declared
	text := func(str string) view.Text { return viewText(links.text(str)) }
	version := 0
	for _, g := range d.Regs {
		version = max(version, g.Registry.Version)
	}
	m := &view.Model{
		Rev:             view.Rev{Name: s.rev.Name, Commit: s.rev.Commit},
		Root:            s.root,
		RegistryVersion: version,
		Problems:        []view.Problem{},
	}
	for _, p := range s.problems {
		m.Problems = append(m.Problems, view.Problem{Where: p.Where, Msg: p.Msg})
	}
	m.Packages = viewPackages(s, d, text)
	langChecks, pairs := viewLangChecks(s, d)
	m.CrossChecks = append(viewCrossChecks(s, d, text), langChecks...)
	m.Flaws = viewFlaws(s, d, text)
	tests, codes := viewTests(s, d, text)
	types := viewTypes(s, d, tests, text)
	m.Types = list(slices.SortedFunc(maps.Values(types), func(a, b view.Type) int {
		return cmp.Or(cmp.Compare(a.Depth, b.Depth), cmp.Compare(a.ID, b.ID))
	}))
	m.Corpora = viewCorpora(s, d, tests, types, pairs, text)
	for _, p := range misplacedGaps(s) {
		m.Problems = append(m.Problems, view.Problem{Where: p.Where, Msg: p.Msg, Hypercase: p.Hypercase})
	}
	m.Archives = viewArchives(s)
	// Each test's end states, from its hypercases in every corpus.
	hypercases := map[string][]view.Hypercase{}
	for _, c := range m.Corpora {
		for _, r := range c.Rows {
			for _, hc := range r.Hypercases {
				if hc.Present {
					hypercases[hc.Test] = append(hypercases[hc.Test], hc)
				}
			}
		}
	}
	m.Tests = []view.Test{}
	for _, id := range slices.SortedFunc(maps.Keys(tests), archive.TestID.Compare) {
		c := tests[id]
		c.EndStates = list(endStates(c, hypercases[c.Name], codes[id]))
		m.Tests = append(m.Tests, *c)
	}
	m.Matrix = view.NewMatrix(m)
	m.AddStages()
	return m
}

// list returns s, or an empty list for nil, so that the model's JSON holds
// a list wherever a field is one.
func list[T any](s []T) []T {
	if s == nil {
		return []T{}
	}
	return s
}

// viewText returns linked text as the model holds it.
func viewText(t Text) view.Text {
	if t == nil {
		return nil
	}
	out := make(view.Text, len(t))
	for i, seg := range t {
		out[i] = view.Segment{Text: seg.Text, URL: seg.URL}
	}
	return out
}

// viewPackages returns the packages whose registries record the corpus
// root, in their order, each with its corpus checks: those its registry
// lists, and, before registries listed them, those whose findings files
// the loader read by name, whether it could parse them or not.
func viewPackages(s *snapshot, d *registry.Declared, text func(string) view.Text) []view.Package {
	out := []view.Package{}
	for _, g := range d.Regs {
		pkg := s.loc.at(g.Package.Dir())
		p := view.Package{
			Dir: pkg, Registry: g.Path(), RegistryVersion: g.Registry.Version,
			RootPackage: g.Registry.RootPackage, Codes: g.Registry.Codes, Positions: g.Registry.Positions,
			Checks: []view.Check{},
		}
		names := map[string]bool{}
		for k := range s.checks {
			if k.pkg == pkg {
				names[k.name] = true
			}
		}
		for k := range s.findings {
			if k.pkg == pkg {
				names[k.name] = true
			}
		}
		for k := range s.unread {
			if k.pkg == pkg {
				names[k.name] = true
			}
		}
		for _, name := range slices.Sorted(maps.Keys(names)) {
			k := checkKey{pkg: pkg, name: name}
			c := view.Check{Name: name, Description: text(s.checks[k]), Read: !s.unread[k]}
			if c.Read {
				c.Findings = append([]string{}, s.findings[k]...)
			}
			p.Checks = append(p.Checks, c)
		}
		out = append(out, p)
	}
	return out
}

// viewCrossChecks returns each cross-check the registries list, by package,
// in the packages' order, then by name, with the groups of tests it pairs among the tests that have hypercases,
// and the standing of each input that some test of a group has a hypercase of.
// A hypercase's files are those it commits under out/<test>/, its outcome and
// its inputs file among them, as the run compares them.
func viewCrossChecks(s *snapshot, d *registry.Declared, text func(string) view.Text) []view.CrossCheck {
	out := []view.CrossCheck{}
	byInput := map[inputKey]map[archive.TestID]map[string][]byte{} // input → test → the hypercase's files
	for k, hc := range s.hypercases {
		files := maps.Clone(hc.files)
		if files == nil {
			files = map[string][]byte{}
		}
		files[archive.OutcomeFile] = []byte(hc.line)
		if hc.inputs != nil {
			files[revmap.Name] = hc.inputs.data
		}
		if byInput[k.c] == nil {
			byInput[k.c] = map[archive.TestID]map[string][]byte{}
		}
		byInput[k.c][k.test] = files
	}
	ins := slices.SortedFunc(maps.Keys(byInput), inputKey.compare)
	// A cross-check compares the hypercases of the tests in the language of
	// its registry, as the run of that language compares them.
	inLang := func(lang string, files map[archive.TestID]map[string][]byte) map[string]map[string][]byte {
		out := map[string]map[string][]byte{}
		for id, f := range files {
			if id.Lang() == lang {
				out[id.Name()] = f
			}
		}
		return out
	}
	written := func(lang string, names []string) []string {
		out := make([]string, len(names))
		for i, n := range names {
			out[i] = archive.NewTestID(n, lang).String()
		}
		return out
	}
	for _, g := range d.Regs {
		lang := g.Lang
		tests := map[string]bool{}
		for k := range s.hypercases {
			if k.test.Lang() == lang {
				tests[k.test.Name()] = true
			}
		}
		var checks []view.CrossCheck
		for _, c := range g.Registry.Checks {
			if c.CrossCheck == nil {
				continue
			}
			cl := view.CrossCheck{Name: c.Name, Description: text(c.Description), Package: s.loc.at(g.Package.Dir()), Tests: list(slices.Clone(c.CrossCheck.Tests)), Files: list(slices.Clone(c.CrossCheck.Files)), Groups: []view.CrossCheckGroup{}}
			for _, g := range crosscheck.Pairs(c.CrossCheck.Tests, slices.Sorted(maps.Keys(tests))) {
				grp := view.CrossCheckGroup{Tests: written(lang, g), Inputs: []view.CrossCheckInput{}}
				for _, in := range ins {
					files := inLang(lang, byInput[in])
					if !slices.ContainsFunc(g, func(t string) bool { _, ok := files[t]; return ok }) {
						continue
					}
					standing, detail := crosscheck.Compare(g, files, cl.Files)
					if standing == crosscheck.Unpaired {
						detail = written(lang, detail)
					}
					grp.Inputs = append(grp.Inputs, view.CrossCheckInput{Inputs: slices.Repeat([]string{in.String()}, len(g)), Standing: standing, Detail: list(detail), Product: []string{}, Unwritten: []string{}, Marked: []string{}, ByVariant: []string{}})
				}
				cl.Groups = append(cl.Groups, grp)
			}
			checks = append(checks, cl)
		}
		slices.SortFunc(checks, func(a, b view.CrossCheck) int { return cmp.Compare(a.Name, b.Name) })
		out = append(out, checks...)
	}
	return out
}

// langStanding returns the standing of a comparison langs.Compare makes,
// as the root-package check judges it, of the sides written that no gap
// marks: exempt where gaps leave fewer than two of them, as
// Comparison.Exempt judges it; else differs where one differs from the
// first, with the files that differ, each once, by top, then path; else
// unpaired where some side no gap marks isn't written; else agrees.
// unwritten are the places in its Sides of the sides no gap marks that
// aren't written, and marked those of the sides a gap marks. A comparison
// of no side written has no standing, "".
func langStanding(cn langs.Comparison) (standing string, files []langs.File, unwritten, marked []int) {
	for i, x := range cn.Sides {
		switch {
		case x.Marked:
			marked = append(marked, i)
		case !x.Written:
			unwritten = append(unwritten, i)
		}
	}
	for _, df := range cn.Differences() {
		files = append(files, df.Files...)
	}
	slices.SortFunc(files, langs.File.Compare)
	files = slices.Compact(files)
	switch {
	case !slices.ContainsFunc(cn.Sides, func(x langs.Side) bool { return x.Written }):
		return "", nil, unwritten, marked
	case cn.Exempt():
		return crosscheck.Exempt, nil, unwritten, marked
	case len(files) > 0:
		return crosscheck.Differs, files, unwritten, marked
	case len(unwritten) > 0:
		return crosscheck.Unpaired, nil, unwritten, marked
	}
	return crosscheck.Agrees, nil, unwritten, marked
}

// viewLangChecks returns the cross-checks hypercase has built in, by name,
// and the variant pairs of each corpus, by its directory, both from the
// comparisons langs.Compare makes, as the root-package check compares
// them, each with its standing as langStanding judges it. There is a
// cross-check for each test name that two or more languages run over a
// corpus, whose group is those languages' tests, in the order of their
// owners' registries, with an input for each comparison of the tests'
// hypercases that has a standing. Where a perturbation is of fewer of a name's
// languages than its tests, the comparisons of its variants' hypercases are a
// group of their own. Each comparison of a perturbation's variants that
// has a standing is a variant pair of its corpus, by archive, then
// perturbation name.
func viewLangChecks(s *snapshot, d *registry.Declared) ([]view.CrossCheck, map[string][]view.VariantPair) {
	// An item is an input's standing, and the first test's input, which
	// orders the group's inputs.
	type item struct {
		at  inputKey
		std view.CrossCheckInput
	}
	type group struct {
		tests []string
		items []item
	}
	byName := map[string][]*group{}          // a test's name → its groups, in the order found
	pairs := map[string][]view.VariantPair{} // a corpus's directory → its variant pairs
	groupOf := func(name string, tests []string) *group {
		for _, g := range byName[name] {
			if slices.Equal(g.tests, tests) {
				return g
			}
		}
		g := &group{tests: tests}
		byName[name] = append(byName[name], g)
		return g
	}
	written := func(ids []archive.TestID) []string {
		out := []string{}
		for _, id := range ids {
			out = append(out, id.String())
		}
		return out
	}
	keys := slices.SortedFunc(maps.Keys(s.archives), func(a, b archiveKey) int {
		return cmp.Or(cmp.Compare(a.corpus, b.corpus), cmp.Compare(a.archive, b.archive))
	})
	for _, c := range d.Corpora {
		tests := langs.Tests(d, &c)
		for _, name := range slices.Sorted(maps.Keys(tests)) {
			if ts := tests[name]; len(ts) > 1 {
				var ids []archive.TestID
				for _, t := range ts {
					ids = append(ids, t.ID)
				}
				groupOf(name, written(ids))
			}
		}
		for _, k := range keys {
			if k.corpus != c.Dir {
				continue
			}
			for _, cn := range langs.Compare(d, &c, s.archives[k]) {
				standing, files, unwritten, marked := langStanding(cn)
				if standing == "" {
					continue
				}
				inputs := []string{}
				for _, x := range cn.Sides {
					inputs = append(inputs, inputKey{corpus: c.Dir, archive: k.archive, in: x.Input}.String())
				}
				pick := func(at []int) []string {
					out := []string{}
					for _, i := range at {
						out = append(out, inputs[i])
					}
					return out
				}
				if cn.Sides[0].Test.IsZero() {
					// A perturbation's variants, of no test.
					p := view.VariantPair{Inputs: inputs, Standing: standing, Detail: []string{}, Unwritten: []string{}, Marked: []string{}}
					switch standing {
					case crosscheck.Exempt:
						p.Detail = pick(marked)
					case crosscheck.Differs:
						for _, f := range files {
							p.Detail = append(p.Detail, strings.TrimSuffix(f.Top+"/"+f.Path, "/"))
						}
						p.Unwritten = pick(unwritten)
					case crosscheck.Unpaired:
						p.Detail = pick(unwritten)
					}
					if standing != crosscheck.Exempt {
						p.Marked = pick(marked)
					}
					pairs[c.Dir] = append(pairs[c.Dir], p)
					continue
				}
				var ids []archive.TestID
				for _, x := range cn.Sides {
					ids = append(ids, x.Test)
				}
				tests := func(at []int) []string {
					out := []string{}
					for _, i := range at {
						out = append(out, ids[i].String())
					}
					return out
				}
				var byVariant []int // the places of the sides marked by their variants' gaps
				for _, i := range marked {
					if cn.Sides[i].ByVariant {
						byVariant = append(byVariant, i)
					}
				}
				std := view.CrossCheckInput{Inputs: inputs, Standing: standing, Detail: []string{}, Product: []string{}, Unwritten: []string{}, Marked: tests(marked), ByVariant: tests(byVariant)}
				switch standing {
				case crosscheck.Exempt:
					std.Detail, std.Marked = std.Marked, []string{}
				case crosscheck.Unpaired:
					std.Detail = tests(unwritten)
				case crosscheck.Differs:
					for _, f := range files {
						if f.Top == archive.Via {
							std.Product = append(std.Product, f.Path)
						} else {
							std.Detail = append(std.Detail, f.Path)
						}
					}
					std.Unwritten = tests(unwritten)
				}
				g := groupOf(cn.Sides[0].Test.Name(), written(ids))
				g.items = append(g.items, item{inputKey{corpus: c.Dir, archive: k.archive, in: cn.Sides[0].Input}, std})
			}
		}
	}
	out := []view.CrossCheck{}
	for _, name := range slices.Sorted(maps.Keys(byName)) {
		cl := view.CrossCheck{Name: name, BuiltIn: true, Tests: []string{}, Files: []string{}, Groups: []view.CrossCheckGroup{}}
		for _, g := range byName[name] {
			for _, t := range g.tests {
				if !slices.Contains(cl.Tests, t) {
					cl.Tests = append(cl.Tests, t)
				}
			}
			slices.SortFunc(g.items, func(a, b item) int { return a.at.compare(b.at) })
			grp := view.CrossCheckGroup{Tests: g.tests, Inputs: []view.CrossCheckInput{}}
			for _, it := range g.items {
				grp.Inputs = append(grp.Inputs, it.std)
			}
			cl.Groups = append(cl.Groups, grp)
		}
		out = append(out, cl)
	}
	return out, pairs
}

// viewFlaws returns each flaw the registries list, by name, with its
// description as the report gives it, and the packages that register it.
func viewFlaws(s *snapshot, d *registry.Declared, text func(string) view.Text) []view.Flaw {
	out := []view.Flaw{}
	for _, f := range d.Flaws {
		out = append(out, view.Flaw{Name: f.Entry.Name, Description: text(s.flaws[f.Entry.Name]), Packages: s.pkgDirs(f.Packages)})
	}
	return out
}

// pkgDirs returns the directories of registries' harnesses, from the top
// of the repository, in their order, each once: the view gives packages by
// directory, and packages of two languages may share one.
func (s *snapshot) pkgDirs(regs []registry.Reg) []string {
	out := []string{}
	for _, g := range regs {
		if dir := s.loc.at(g.Package.Dir()); !slices.Contains(out, dir) {
			out = append(out, dir)
		}
	}
	return out
}

// viewTests returns every test the registries list, a morphism that
// packages only use among them, and every test a hypercase or a gap
// names that none lists, by name and language, with whether the project
// of the registry that declares each supplies Codes.
func viewTests(s *snapshot, d *registry.Declared, text func(string) view.Text) (map[archive.TestID]*view.Test, map[archive.TestID]bool) {
	// The corpora whose hypercases or gaps name a test.
	named := map[archive.TestID]map[string]bool{}
	name := func(test archive.TestID, corpus string) {
		if named[test] == nil {
			named[test] = map[string]bool{}
		}
		named[test][corpus] = true
	}
	for k := range s.hypercases {
		name(k.test, k.c.corpus)
	}
	for k := range s.gaps {
		name(k.test, k.c.corpus)
	}

	outputs := func(os []registry.Output) []view.Output {
		out := []view.Output{}
		for _, o := range os {
			out = append(out, view.Output{Pattern: o.Pattern, Description: text(o.Description), Inputs: o.Inputs})
		}
		return out
	}
	// A path's morphisms are in the language of its test.
	paths := func(ps []registry.Path, lang string) []view.Path {
		out := []view.Path{}
		for _, p := range ps {
			vp := view.Path{Corpus: p.Corpus, Morphisms: []string{}}
			for _, l := range p.Morphisms {
				vp.Morphisms = append(vp.Morphisms, archive.NewTestID(l, lang).String())
			}
			out = append(out, vp)
		}
		return out
	}
	newTest := func(id archive.TestID) *view.Test {
		return &view.Test{
			Name: id.String(), ID: id, Lang: id.Lang(), Users: []string{}, Registries: []string{}, Corpora: []string{},
			Outputs: []view.Output{}, ProductFiles: []view.Output{},
		}
	}

	tests := map[archive.TestID]*view.Test{}
	codes := map[archive.TestID]bool{}
	for i := range d.Tests {
		t := &d.Tests[i]
		c := newTest(t.ID)
		tests[t.ID] = c
		// Each may list no corpus, and the page reads the test's corpora
		// as a list.
		c.Corpora = append(c.Corpora, t.Corpora()...)
		c.Paths = paths(t.Paths(), t.ID.Lang())
		for _, u := range t.Uses {
			c.Users = append(c.Users, s.loc.at(u.Package.Dir()))
		}
		if t.Owner != nil {
			c.Owner = s.loc.at(t.Owner.Package.Dir())
			c.Registries = []string{t.Owner.Path()}
			codes[t.ID] = t.Owner.Registry.Codes
		} else {
			// A morphism that packages only use: the first user's entry,
			// with every user's corpora and paths.
			codes[t.ID] = t.Uses[0].Registry.Codes
		}
		if su := t.Suite; su != nil {
			c.Kind = view.Suite
			c.Description = text(su.Description)
			c.Consumes = d.InputType(t).ID
			c.Probe = su.Probe
			c.Outputs = outputs(su.Outputs)
			if cl := su.Classifier; cl != nil {
				c.Classifier = &view.Classifier{Name: cl.Name, Description: text(cl.Description)}
			}
			continue
		}
		l := t.Morphism
		c.Kind = view.Morphism
		c.Description = text(l.Description)
		c.From, c.To = d.InputType(t).ID, d.ProductType(t).ID
		c.File = l.File
		c.Outputs = outputs(l.Outputs)
		c.ProductFiles = outputs(l.ProductFiles)
		if c.File {
			c.ProductDir = productPrefix(t.ID)
		}
	}
	for id, corpora := range named {
		if _, ok := tests[id]; !ok {
			c := newTest(id)
			c.Corpora = slices.Sorted(maps.Keys(corpora))
			tests[id] = c
		}
	}
	return tests, codes
}

// viewTypes returns the type graph's nodes, by ID: each node of the types
// the registries name, as the registries relate them, each with its type in
// each language and its depth through the morphisms.
func viewTypes(s *snapshot, d *registry.Declared, tests map[archive.TestID]*view.Test, text func(string) view.Text) map[string]view.Type {
	types := map[string]*view.Type{}
	for _, n := range d.Types {
		t := &view.Type{ID: n.ID, Corpus: n.Corpus, Raw: n.Raw, Types: []view.LangType{}, Packages: []string{}}
		for _, lt := range n.Types {
			t.Types = append(t.Types, view.LangType{Lang: lt.Lang, Spelling: lt.Type.Spelling, Path: lt.Type.Path})
		}
		types[n.ID] = t
	}
	for i := range d.Corpora {
		c := &d.Corpora[i]
		n := d.FormatType(c)
		if n == nil {
			continue
		}
		// A type of more than one directory is the first's.
		t := types[n.ID]
		if t.Corpus == "" {
			t.Corpus = c.Dir
			t.Description = text(s.formats[c.Dir])
		}
		for _, p := range s.pkgDirs(c.Packages) {
			if !slices.Contains(t.Packages, p) {
				t.Packages = append(t.Packages, p)
			}
		}
	}
	into := map[string][]string{} // a type → the types morphisms reach it from
	for _, id := range slices.SortedFunc(maps.Keys(tests), archive.TestID.Compare) {
		if c := tests[id]; c.Kind == view.Morphism {
			into[c.To] = append(into[c.To], c.From)
		}
	}
	// A type's depth is the most morphisms any chain takes to reach it. A
	// chain that comes back to a type it passed through stops there, so on
	// a cycle of morphisms, which fails a run but can be committed, depths
	// depend on where the walk starts: at each type in turn, by ID.
	depth := map[string]int{}
	visiting := map[string]bool{}
	var walk func(id string) int
	walk = func(id string) int {
		if d, ok := depth[id]; ok {
			return d
		}
		if visiting[id] {
			return 0
		}
		visiting[id] = true
		d := 0
		for _, from := range into[id] {
			d = max(d, walk(from)+1)
		}
		visiting[id] = false
		depth[id] = d
		return d
	}
	out := map[string]view.Type{}
	for _, id := range slices.Sorted(maps.Keys(types)) {
		t := types[id]
		t.Depth = walk(id)
		out[id] = *t
	}
	return out
}

// viewCorpora returns each corpus the registries declare, by directory,
// with its perturbations, its variant pairs, as pairs gives them by
// directory, and its matrix.
func viewCorpora(s *snapshot, d *registry.Declared, tests map[archive.TestID]*view.Test, types map[string]view.Type, pairs map[string][]view.VariantPair, text func(string) view.Text) []view.Corpus {
	type trKey struct {
		corpus  string
		variant archive.InputID
	}
	owners := map[trKey]string{} // corpus, perturbation's variant → the package that owns its perturbation
	for _, c := range d.Corpora {
		for _, tr := range c.Perturbations {
			owners[trKey{c.Dir, tr.ID}] = s.loc.at(tr.Owner.Package.Dir())
		}
	}
	// typeOf is each corpus's type node: its format's, not the raw input
	// view a suite over it alone consumes; where registries give a corpus
	// two types, the first by ID.
	typeOf := map[string]string{}
	for _, id := range slices.Sorted(maps.Keys(types)) {
		if t := types[id]; t.Corpus != "" && !t.Raw && typeOf[t.Corpus] == "" {
			typeOf[t.Corpus] = id
		}
	}
	// at is where a test sits in a matrix: morphisms, then suites, then
	// the tests no registry lists; then the depth of the type it consumes.
	at := func(id archive.TestID) (int, int) {
		c := tests[id]
		switch c.Kind {
		case view.Morphism:
			return 0, types[c.From].Depth
		case view.Suite:
			return 1, types[c.Consumes].Depth
		}
		return 2, 0
	}
	out := []view.Corpus{}
	for _, dir := range slices.Sorted(maps.Keys(s.corpora())) {
		cp := view.Corpus{Name: dir, Type: typeOf[dir], Description: text(s.formats[dir]), Perturbations: []view.Perturbation{}, VariantPairs: append([]view.VariantPair{}, pairs[dir]...), Rows: []view.Row{}}
		for _, id := range slices.SortedFunc(maps.Keys(s.perturbations[dir]), archive.InputID.Compare) {
			tr := s.perturbations[dir][id]
			cp.Perturbations = append(cp.Perturbations, view.Perturbation{
				Name: id.Name(), Lang: id.Lang(), Description: text(tr.Description),
				Gives: append([]string{}, tr.Gives...), Keeps: append([]string{}, tr.Keeps...),
				Probe: tr.Probe, Owner: owners[trKey{dir, id}],
			})
		}
		names := s.testsOver(dir)
		for k := range s.hypercases {
			if k.c.corpus == dir {
				names[k.test] = true
			}
		}
		for k := range s.gaps {
			if k.c.corpus == dir {
				names[k.test] = true
			}
		}
		ids := slices.SortedFunc(maps.Keys(names), func(a, b archive.TestID) int {
			ka, da := at(a)
			kb, db := at(b)
			return cmp.Or(cmp.Compare(ka, kb), cmp.Compare(da, db), a.Compare(b))
		})
		cp.Tests = []string{}
		for _, id := range ids {
			cp.Tests = append(cp.Tests, id.String())
		}
		var inputs []inputKey
		for k := range s.inputs {
			if k.corpus == dir {
				inputs = append(inputs, k)
			}
		}
		slices.SortFunc(inputs, inputKey.compare)
		for _, k := range inputs {
			cp.Rows = append(cp.Rows, viewRow(s, k, ids, text))
		}
		out = append(out, cp)
	}
	return out
}

// misplacedGaps returns a problem for each hypercase that a gap marks and that
// ran nothing, which the run refuses (verdict.misplaced): one the probe
// skipped, or where the input stopped. They come by where the gap is, then
// by the hypercase's address, since a variant/* gap marks the hypercases of several
// variants. The report and the view each list them with the snapshot's
// problems.
func misplacedGaps(s *snapshot) []Problem {
	var out []Problem
	for ck, where := range s.gapAt {
		if !s.judge(ck).misplaced {
			continue
		}
		c := s.hypercases[ck]
		why := fmt.Sprintf("the input stopped at %s", c.outcome.Detail)
		if c.outcome.State == archive.Skipped {
			why = fmt.Sprintf("the test's probe skipped it: %s", c.outcome.Detail)
		}
		out = append(out, Problem{At: s.rev.Name, Where: where, Msg: fmt.Sprintf("the line marks %s under %s, and %s, so the test ran nothing on it. A gap marks a hypercase whose test fails, so the run refuses this one.", ck.c, ck.test, why), Hypercase: ck.id().String()})
	}
	slices.SortFunc(out, func(a, b Problem) int {
		return cmp.Or(cmp.Compare(a.Where, b.Where), cmp.Compare(a.Hypercase, b.Hypercase))
	})
	return out
}

// viewRow returns an input's row of its corpus's matrix, with a hypercase for
// each of the tests that exists or that a gap marks.
func viewRow(s *snapshot, k inputKey, tests []archive.TestID, text func(string) view.Text) view.Row {
	ca := s.inputs[k]
	sections := s.sections[archiveKey{corpus: k.corpus, archive: k.archive}]
	kind := view.Base
	switch k.in.Kind() {
	case archive.Variant:
		kind = view.HandVariant
	case archive.Perturbation:
		kind = view.PerturbationVariant
	}
	row := view.Row{
		Input: k.String(), ID: k.id(), Archive: ca.path, Prefix: k.in.Prefix(),
		Kind: kind, Name: k.in.Name(),
		Description: text(ca.description), Flaws: []view.Stated{}, Hypercases: []view.Hypercase{},
	}
	for _, st := range ca.flaws {
		row.Flaws = append(row.Flaws, view.Stated{Name: st.name, How: st.how})
	}
	if ca.gap != "" {
		row.Gap, row.GapClosed, row.GapUnrecorded = text(ca.gap), ca.gapClosed, ca.gapUnrecorded
	}
	for _, test := range tests {
		ck := hypercaseKey{c: k, test: test}
		c := s.hypercases[ck]
		gap, marked := s.gaps[ck]
		if c == nil && !marked {
			continue
		}
		hc := view.Hypercase{Test: test.String(), TestID: test, Codes: []string{}, Reads: []string{}, Files: []string{}, Product: []string{}}
		if c != nil {
			hc.Present, hc.Outcome = true, c.line
			hc.State, hc.Detail = c.outcome.State, c.outcome.Detail
			hc.Codes = append(hc.Codes, c.outcome.Codes...)
			hc.Reads = append(hc.Reads, c.outcome.Reads...)
			hc.Files = list(slices.Sorted(maps.Keys(c.files)))
			// A hypercase the run doesn't run has no inputs file, so one
			// committed beside it is a file the run fails, as each of its
			// others is.
			if c.inputs != nil && !s.runs(ck, c) {
				hc.Files = append(hc.Files, revmap.Name)
				slices.Sort(hc.Files)
			}
			hc.Product = list(slices.Sorted(maps.Keys(c.product)))
			if c.inputs != nil && c.inputs.maps != nil {
				hc.Inputs = []view.Map{}
				for _, p := range slices.Sorted(maps.Keys(c.inputs.maps)) {
					f, w := c.inputs.maps[p], c.inputs.written[p]
					mp := view.Map{Path: w.Path, All: f.All, Ranges: []view.Range{}}
					for i, r := range f.Ranges {
						mp.Ranges = append(mp.Ranges, view.Range{Section: r.Section, Start: r.Start, End: r.End, Bad: badRange(r, w.Ranges[i].Section, sections)})
					}
					hc.Inputs = append(hc.Inputs, mp)
				}
			}
		}
		if marked {
			hc.Gap, hc.Shared = text(gap), s.shared[ck]
		}
		v := s.judge(ck)
		hc.Fails, hc.Closed, hc.KnownGap, hc.Misplaced = v.fails, v.closed, v.knownGap, v.misplaced
		row.Hypercases = append(row.Hypercases, hc)
	}
	return row
}

// viewArchives returns the archives the loader read, by path, each with
// its sections in their order.
func viewArchives(s *snapshot) []view.Archive {
	out := []view.Archive{}
	for _, k := range slices.SortedFunc(maps.Keys(s.archives), func(a, b archiveKey) int {
		return cmp.Or(cmp.Compare(a.corpus, b.corpus), cmp.Compare(a.archive, b.archive))
	}) {
		a := view.Archive{Path: s.inputs[inputKey{corpus: k.corpus, archive: k.archive}].path, Corpus: k.corpus, Name: k.archive, Sections: []view.Section{}}
		for _, sec := range s.archives[k].Sections {
			vs := view.Section{Name: sec.Name, Data: string(sec.Data), Dropped: s.dropped[k][sec.Name]}
			if !utf8.Valid(sec.Data) {
				vs.Data, vs.Base64 = base64.StdEncoding.EncodeToString(sec.Data), true
			}
			a.Sections = append(a.Sections, vs)
		}
		out = append(out, a)
	}
	slices.SortFunc(out, func(a, b view.Archive) int { return cmp.Compare(a.Path, b.Path) })
	return out
}

// errorFile is the output file that holds a test's error.
const errorFile = "error.txt"

// endStates returns every outcome a test's hypercases could reach, and every
// one they do reach, each with how many of hypercases, the test's hypercases that
// exist, reach it; each hypercase reaches exactly one. codes records that the
// project of the registry that declares the test supplies Codes.
//
// What a test can reach is what its registry says: passed, failed and
// panicked, by any hypercase; with each set of codes some hypercase's error has,
// where it declares error.txt, since no registry lists the codes; stopped
// at each morphism on its paths; and, for a suite, skipped where its
// registry records a probe. A state a hypercase reaches that the registry says
// none can is unpredicted. A test that no registry declares predicts
// nothing, and each state a hypercase of it reaches is reached.
func endStates(c *view.Test, hypercases []view.Hypercase, codes bool) []view.EndState {
	// stoppedAt names the morphism a stopped hypercase stopped at, which its
	// outcome names, as the model names a test: in the hypercase's language.
	stoppedAt := func(hc view.Hypercase) string {
		return archive.NewTestID(hc.Detail, hc.TestID.Lang()).String()
	}
	taken := make([]bool, len(hypercases))
	var out []view.EndState
	add := func(es view.EndState, match func(view.Hypercase) bool) {
		for i, hc := range hypercases {
			if !taken[i] && match(hc) {
				taken[i] = true
				es.Hypercases++
			}
		}
		out = append(out, es)
	}
	declared := c.Kind != ""
	declaresError := slices.ContainsFunc(c.Outputs, func(o view.Output) bool {
		ok, _ := path.Match(o.Pattern, errorFile)
		return ok
	})
	// with is the hypercases of a state whose error has a set of codes, joined
	// by spaces, or none, "".
	with := func(state, set string) func(view.Hypercase) bool {
		return func(hc view.Hypercase) bool {
			return hc.State == state && strings.Join(hc.Codes, " ") == set
		}
	}
	if declared {
		for _, state := range []string{archive.Passed, archive.Failed} {
			// The sets of codes the state's hypercases reach, sorted.
			var sets []string
			for _, hc := range hypercases {
				if set := strings.Join(hc.Codes, " "); hc.State == state && set != "" && !slices.Contains(sets, set) {
					sets = append(sets, set)
				}
			}
			slices.Sort(sets)
			add(view.EndState{State: state, Basis: view.Possible}, with(state, ""))
			if !declaresError {
				continue
			}
			for _, set := range sets {
				basis := view.Reached
				if !codes {
					basis = view.Unpredicted
				}
				add(view.EndState{State: state, Codes: strings.Split(set, " "), Basis: basis}, with(state, set))
			}
		}
		var morphisms []string
		for _, p := range c.Paths {
			for _, l := range slices.Backward(p.Morphisms) {
				if !slices.Contains(morphisms, l) {
					morphisms = append(morphisms, l)
				}
			}
		}
		for _, l := range morphisms {
			add(view.EndState{State: archive.Stopped, Morphism: l, Basis: view.Possible}, func(hc view.Hypercase) bool {
				return hc.State == archive.Stopped && stoppedAt(hc) == l
			})
		}
		if c.Kind == view.Suite && c.Probe != nil && *c.Probe {
			add(view.EndState{State: archive.Skipped, Basis: view.Possible}, func(hc view.Hypercase) bool { return hc.State == archive.Skipped })
		}
		add(view.EndState{State: archive.Panicked, Basis: view.Possible}, func(hc view.Hypercase) bool { return hc.State == archive.Panicked })
	}
	// What hypercases reach that the declaration doesn't predict, or every
	// state, for a test with no declaration.
	type left struct {
		state, set, morphism string
	}
	var rest []left
	for i, hc := range hypercases {
		if taken[i] {
			continue
		}
		l := left{state: hc.State, set: strings.Join(hc.Codes, " ")}
		if hc.State == archive.Stopped {
			l.morphism = stoppedAt(hc)
		}
		if !slices.Contains(rest, l) {
			rest = append(rest, l)
		}
	}
	slices.SortFunc(rest, func(a, b left) int {
		return cmp.Or(cmp.Compare(a.state, b.state), cmp.Compare(a.set, b.set), cmp.Compare(a.morphism, b.morphism))
	})
	for _, l := range rest {
		es := view.EndState{State: l.state, Morphism: l.morphism, Basis: view.Reached}
		if l.set != "" {
			es.Codes = strings.Split(l.set, " ")
		}
		if declared {
			es.Basis = view.Unpredicted
		}
		add(es, func(hc view.Hypercase) bool {
			return hc.State == l.state && strings.Join(hc.Codes, " ") == l.set && (l.state != archive.Stopped || stoppedAt(hc) == l.morphism)
		})
	}
	// Each state's place, as archive.States orders them.
	slices.SortStableFunc(out, func(a, b view.EndState) int {
		return cmp.Compare(slices.Index(archive.States, a.State), slices.Index(archive.States, b.State))
	})
	return out
}
