package registry

import (
	"cmp"
	"fmt"
	"io/fs"
	"maps"
	"slices"
	"strings"

	"github.com/sdboyer/hypercase/archive"
	"github.com/sdboyer/hypercase/internal/root"
)

// A Declared is what the registries of one corpus root declare, merged
// once. Every rule of which registry's entry applies is decided here, and
// every reader of the registries takes what it needs from a Declared,
// none walking them on its own. Declare refuses registries that disagree,
// so where two registries list one thing, they list it alike.
//
// Its lists are in one order: the registries, and the packages of each
// entry, in the registries' order, by harness, as root.CompareHarness
// orders them, and by language for one harness; flaws and properties by
// name; corpora by directory; tests by [archive.TestID.Compare]; and a
// corpus's perturbations by [archive.InputID.Compare]. The entries it gives
// are the registries' own, which no reader changes.
type Declared struct {
	// UpdateVar is the project's update variable, which every registry
	// that records one records alike, or "" where none records one.
	UpdateVar string
	// Regs are the registries, in their packages' order.
	Regs []Reg
	// Roots are the corpus roots the repository's registries name, as
	// [Set.Roots] gives them.
	Roots []root.RepoDir
	// Flaws and Properties are the flaws and properties the registries
	// list, by name, each once.
	Flaws      []Listed[Flaw]
	Properties []Listed[Property]
	// Corpora are the corpus directories the registries declare, as
	// [Registry.Declarations] gives each registry's, by directory, each
	// once.
	Corpora []Corpus
	// Tests are the tests the registries list: each suite, and each
	// converter a package owns or only uses, by ID, each once.
	Tests []Test

	tests   map[archive.TestID]int // Tests' indexes, by ID
	corpora map[string]int         // Corpora's indexes, by directory
}

// A Listed is an entry that one or more registries list alike, and the
// packages whose registries list it, in their order, each by its registry,
// which gives its language and its harness.
type Listed[T any] struct {
	Entry    T
	Packages []Reg
}

// A Corpus is a corpus directory the registries declare, under the corpus
// root's testdata/.
type Corpus struct {
	Dir string
	// Type is the directory's corpus type, as every registry that declares
	// it lists it, less its perturbations, which Perturbations gives, or
	// nil for the corpus of suites over the raw input view.
	Type *Type
	// Packages are the packages whose registries declare the directory,
	// each by its registry, which gives its language and its harness.
	Packages []Reg
	// Perturbations are the corpus type's perturbations, each by its
	// variant in the language of the registries that list it: one for each
	// language of a registry that declares the type.
	Perturbations []CorpusPerturbation
}

// A CorpusPerturbation is a corpus type's perturbation, in one language.
type CorpusPerturbation struct {
	// ID is its variant, perturbation/<name>/<lang>.
	ID archive.InputID
	// Entry is the perturbation, as its owner's registry lists it.
	Entry Perturbation
	// Owner is the registry of the one package of its language that owns
	// it, and writes and judges its variants' inputs.
	Owner Reg
}

// A Test is a test the registries list: a suite, or a converter a package
// owns or only uses.
type Test struct {
	ID archive.TestID
	// Owner is the registry of the package that owns the test, or nil for
	// a converter that packages only use.
	Owner *Reg
	// Suite is the owner's suite, or nil for a converter.
	Suite *Suite
	// Converter is the converter's entry, or nil for a suite: the owner's,
	// or, for a converter that packages only use, the first user's. Every
	// registry that owns or uses the converter lists it alike, but for
	// whether it owns it, its corpora and its paths.
	Converter *Converter
	// Uses are the entries of the registries that use the converter
	// without owning it.
	Uses []Use
}

// A Use is a registry's entry of a converter its package uses without
// owning it.
type Use struct {
	Reg
	Converter *Converter
}

// Kind is "suite" for a suite, and "converter" for a converter.
func (t *Test) Kind() string {
	if t.Suite != nil {
		return "suite"
	}
	return "converter"
}

// Corpora returns the corpora the test runs over: its owner's entry's, or,
// for a converter that packages only use, every user's, sorted, each once.
func (t *Test) Corpora() []string {
	switch {
	case t.Suite != nil:
		return t.Suite.Corpora
	case t.Owner != nil:
		return t.Converter.Corpora
	}
	var out []string
	for _, u := range t.Uses {
		for _, c := range u.Converter.Corpora {
			if !slices.Contains(out, c) {
				out = append(out, c)
			}
		}
	}
	slices.Sort(out)
	return out
}

// Paths returns the paths of converters the test's input passes through,
// one from each corpus: its owner's entry's, or, for a converter that
// packages only use, each user's, sorted by corpus and then by converters,
// each once.
func (t *Test) Paths() []Path {
	switch {
	case t.Suite != nil:
		return t.Suite.Paths
	case t.Owner != nil:
		return t.Converter.Paths
	}
	var out []Path
	for _, u := range t.Uses {
		for _, p := range u.Converter.Paths {
			if !slices.ContainsFunc(out, func(q Path) bool { return q.Corpus == p.Corpus && slices.Equal(q.Converters, p.Converters) }) {
				out = append(out, p)
			}
		}
	}
	slices.SortFunc(out, func(a, b Path) int {
		return cmp.Or(cmp.Compare(a.Corpus, b.Corpus), slices.Compare(a.Converters, b.Converters))
	})
	return out
}

// Test returns the test of an ID, or nil where the registries list none.
func (d *Declared) Test(id archive.TestID) *Test {
	if i, ok := d.tests[id]; ok {
		return &d.Tests[i]
	}
	return nil
}

// Corpus returns the corpus of a directory, or nil where the registries
// declare none.
func (d *Declared) Corpus(dir string) *Corpus {
	if i, ok := d.corpora[dir]; ok {
		return &d.Corpora[i]
	}
	return nil
}

// Flaw returns the flaw of a name, and whether the registries list one.
func (d *Declared) Flaw(name string) (Flaw, bool) {
	i, ok := slices.BinarySearchFunc(d.Flaws, name, func(l Listed[Flaw], n string) int { return cmp.Compare(l.Entry.Name, n) })
	if !ok {
		return Flaw{}, false
	}
	return d.Flaws[i].Entry, true
}

// Property returns the property of a name, and whether the registries list
// one.
func (d *Declared) Property(name string) (Property, bool) {
	i, ok := slices.BinarySearchFunc(d.Properties, name, func(l Listed[Property], n string) int { return cmp.Compare(l.Entry.Name, n) })
	if !ok {
		return Property{}, false
	}
	return d.Properties[i].Entry, true
}

// Owned returns the tests a package owns over the corpus dir: each suite,
// and each converter with an owner, whose owner's entry runs it over dir.
func (d *Declared) Owned(dir string) []*Test {
	var out []*Test
	for i := range d.Tests {
		if t := &d.Tests[i]; t.Owner != nil && slices.Contains(t.Corpora(), dir) {
			out = append(out, t)
		}
	}
	return out
}

// FileConverters returns what the registries say of the tests over the
// corpus dir, in the language of the registry that records each: whether
// the test is a file converter, whose via/<test>/<lang>/… is part of its
// case. It names each test an entry runs over dir: a suite, which is none,
// and a converter by any entry, owned or used, which is one where its
// entry says so. hypercase strip, the root-package check and the report
// read which tests are file converters through it.
func (d *Declared) FileConverters(dir string) map[archive.TestID]bool {
	out := map[archive.TestID]bool{}
	for _, t := range d.Tests {
		if t.Suite != nil {
			if slices.Contains(t.Suite.Corpora, dir) {
				out[t.ID] = false
			}
			continue
		}
		over := t.Owner != nil && slices.Contains(t.Converter.Corpora, dir)
		for _, u := range t.Uses {
			over = over || slices.Contains(u.Converter.Corpora, dir)
		}
		if over {
			out[t.ID] = t.Converter.File
		}
	}
	return out
}

// A RootCheckError is a language that has registries over a corpus root,
// none of which records the root-package check, as [Declared.Unchecked]
// finds it: no run of the language reports what no test there owns, and a
// corpus root has a root package in each language whose tests run over it.
// Every reader of the corpus root's registries but an update refuses them
// for it: a normal run of any language, the report, the view, hypercase
// strip and snapshot.Create. A reader of any language says it, so it names
// no language's own syntax or command.
type RootCheckError struct {
	Lang string // the language
}

func (e *RootCheckError) Error() string {
	return fmt.Sprintf("no %s registry records a root-package check, so no run of that language reports what no test there owns. A corpus root has a root package in each language whose tests run over it", e.Lang)
}

// Fix says how to end it.
func (e *RootCheckError) Fix() string {
	return fmt.Sprintf("Register the root-package check in one %s package over the corpus root, then run that package's update, which records the check in its registry.", e.Lang)
}

// Unchecked returns a *RootCheckError for each language of d's registries
// none of which records the root-package check, in the languages' order.
func (d *Declared) Unchecked() []*RootCheckError {
	checked := map[string]bool{} // language → whether a registry of it records the check
	for _, g := range d.Regs {
		checked[g.Lang] = checked[g.Lang] || g.Registry.RootPackage
	}
	var errs []*RootCheckError
	for _, l := range slices.Sorted(maps.Keys(checked)) {
		if !checked[l] {
			errs = append(errs, &RootCheckError{Lang: l})
		}
	}
	return errs
}

// A Disagreement is what Declare refuses in the registries of a corpus
// root: two entries of one thing that differ, a test that more than one
// registry lists as its own, or a perturbation that no package owns, or
// more than one does. It is invalid state, and fails every reader of the
// registries.
type Disagreement struct {
	// Fact says what the registries disagree on, and how, on one line or
	// more.
	Fact string
	// Fix says how to end it.
	Fix string
}

func (e *Disagreement) Error() string { return e.Fact + "\n" + e.Fix }

// Disagreements are the disagreements Declare finds, in the order it
// checks them.
type Disagreements []*Disagreement

func (es Disagreements) Error() string {
	lines := make([]string, len(es))
	for i, e := range es {
		lines[i] = e.Error()
	}
	return strings.Join(lines, "\n")
}

// ReadDeclared reads the registries of the corpus root c, a directory of
// the repository whose top is fsys's root, as ReadSet does, with writes in
// flight there or not, and merges them, as Declare does. Its error is
// ReadSet's, or the Disagreements Declare finds.
func ReadDeclared(fsys fs.FS, c root.RepoDir, inFlight bool) (*Declared, error) {
	s, err := ReadSet(fsys, c, inFlight)
	if err != nil {
		return nil, err
	}
	return Declare(s)
}

// Declare merges a set's registries, and refuses them with Disagreements
// where they disagree. It checks, in this order:
//   - that every registry records one update variable. Where they record
//     two or more, that is the one disagreement it gives, since the fix of
//     every other names the update;
//   - that each test, by its name and language, belongs to one package:
//     as a suite or a converter it owns, or, to every package that uses
//     it together, as a converter no package owns;
//   - that each corpus directory has one corpus type, or is the corpus of
//     suites over the raw input view;
//   - that each perturbation of a corpus type, in the language of each
//     registry that lists it, is owned by one package of that language;
//   - that each flaw, and each property, has one entry;
//   - that every registry that owns or uses a converter lists it alike,
//     but for whether it owns it, its corpora and its paths.
func Declare(s *Set) (*Declared, error) {
	if e := updateVars(s.Regs); e != nil {
		return nil, Disagreements{e}
	}
	d := &Declared{Regs: s.Regs, Roots: s.Roots, tests: map[archive.TestID]int{}, corpora: map[string]int{}}
	for _, g := range s.Regs {
		if d.UpdateVar == "" {
			d.UpdateVar = g.Registry.UpdateVar
		}
	}
	// The update's command, or, where no registry records the update
	// variable, the update named with none, as strip names it.
	update := "the project's update over the whole module"
	if d.UpdateVar != "" {
		update = d.UpdateVar + "=1 go test ./..."
	}
	stale := fmt.Sprintf("If they register one declaration already, a registry is stale: run %s, which rewrites the registry of every package with tests.", update)
	var es Disagreements
	es = append(es, d.declareTests()...)
	es = append(es, d.declareCorpora(update, stale)...)
	var differ []string
	d.Flaws, differ = alike(s.Regs, func(r *Registry) []Flaw { return r.Flaws }, func(f Flaw) string { return f.Name })
	for _, name := range differ {
		es = append(es, entriesDiffer("flaw", name, d.Flaws, func(f Flaw) string { return f.Name }, func(f Flaw) string { return f.Description }, stale))
	}
	d.Properties, differ = alike(s.Regs, func(r *Registry) []Property { return r.Properties }, func(p Property) string { return p.Name })
	for _, name := range differ {
		es = append(es, entriesDiffer("property", name, d.Properties, func(p Property) string { return p.Name }, func(p Property) string { return p.Description }, stale))
	}
	es = append(es, d.converterEntries(stale)...)
	if len(es) > 0 {
		return nil, es
	}
	return d, nil
}

// updateVars refuses registries that record different update variables.
// A registry that records none, which no update writes, differs from none.
func updateVars(regs []Reg) *Disagreement {
	vars := map[string][]string{} // update variable → the registries that record it
	for _, g := range regs {
		if v := g.Registry.UpdateVar; v != "" {
			vars[v] = append(vars[v], g.Path())
		}
	}
	if len(vars) < 2 {
		return nil
	}
	var each []string
	for _, v := range slices.Sorted(maps.Keys(vars)) {
		each = append(each, fmt.Sprintf("%s, in %s", v, andList(vars[v])))
	}
	return &Disagreement{
		Fact: fmt.Sprintf("they record different update variables: %s.", strings.Join(each, "; ")),
		Fix:  "One project's registries record its one update variable: give every package over the corpus root the same decl.Project, and run its update.",
	}
}

// declareTests lists the tests, and refuses each that more than one
// package claims, as duplicateTest words it.
func (d *Declared) declareTests() Disagreements {
	type claims struct {
		suites, owners, users []root.Harness
		test                  Test
	}
	byID := map[archive.TestID]*claims{}
	at := func(id archive.TestID) *claims {
		h := byID[id]
		if h == nil {
			h = &claims{test: Test{ID: id}}
			byID[id] = h
		}
		return h
	}
	for gi := range d.Regs {
		g := &d.Regs[gi]
		r := g.Registry
		for i := range r.Suites {
			h := at(archive.NewTestID(r.Suites[i].Name, g.Lang))
			h.suites = append(h.suites, g.Package)
			h.test.Owner, h.test.Suite = g, &r.Suites[i]
		}
		for i := range r.Converters {
			l := &r.Converters[i]
			h := at(archive.NewTestID(l.Name, g.Lang))
			if l.Owned {
				h.owners = append(h.owners, g.Package)
				h.test.Owner, h.test.Converter = g, l
				continue
			}
			h.users = append(h.users, g.Package)
			h.test.Uses = append(h.test.Uses, Use{Reg: *g, Converter: l})
		}
	}
	var es Disagreements
	for _, id := range slices.SortedFunc(maps.Keys(byID), archive.TestID.Compare) {
		h := byID[id]
		if by, why, fix := duplicateTest(pkgNames(h.suites), pkgNames(h.owners), pkgNames(h.users)); by != "" {
			es = append(es, &Disagreement{Fact: fmt.Sprintf("the test %s is %s. %s", id, by, why), Fix: fix})
			continue
		}
		t := h.test
		if t.Owner == nil {
			t.Converter = t.Uses[0].Converter
		}
		d.tests[id] = len(d.Tests)
		d.Tests = append(d.Tests, t)
	}
	return es
}

// duplicateTest words the disagreement of a test, by its name and
// language, that two or more packages claim: which claim it, and how, why
// that fails, and the fix. It returns "" for each when fewer claim it.
// suites are the packages that own the test as a suite, converters those
// that own it as a converter, and users those that use the converter. Each
// suite's owner claims it once, and each converter's owner once. When no
// package owns the converter, its users together claim it once, as the
// package that owned it would; when one does, their uses claim nothing.
// The fix leaves one claim.
// Only a converter's owners are offered hypercase.Use, and only when more
// than one owns the converter, since a converter that one package owns has
// an owner it needs.
func duplicateTest(suites, converters, users []string) (by, why, fix string) {
	if len(converters) > 0 {
		users = nil
	}
	n := len(suites) + len(converters)
	if len(users) > 0 {
		n++
	}
	if n < 2 {
		return "", "", ""
	}
	// A converter owner that only reads the converter's product stops
	// owning it with hypercase.Use, so that is how the fix says to remove
	// one.
	useHint := ""
	if len(converters) > 1 {
		useHint = fmt.Sprintf(" Of %s, which own the converter, one that only reads its product stops owning it by giving the converter to hypercase.Use in place of hypercase.Own.", andList(converters))
	}
	switch {
	case len(converters) == 0 && len(users) == 0:
		by = "owned by " + pkgsAs(suites, "suite")
		why = "Test names are unique per language per corpus root, and one package owns each test."
		fix = leaveOne(n, "one of the suites", "the suites")
	case len(suites) == 0:
		by = "owned by " + pkgsAs(converters, "converter")
		why = "Test names are unique per language per corpus root, and one package owns each test."
		fix = leaveOne(n, "one of the converters", "the converters") + useHint
	case len(converters) > 0:
		by = "owned by " + pkgsAs(suites, "suite") + ", and by " + pkgsAs(converters, "converter")
		why = "Converters share the suites' test names, which are unique per language per corpus root, and one package owns each test."
		fix = leaveOne(n, "the suite or the converter", "the tests") + useHint
	default:
		by = "owned by " + pkgsAs(suites, "suite") + ", and used by " + pkgsAs(users, "converter")
		why = "Converters share the suites' test names, which are unique per language per corpus root. No package owns the converter, and owning it would add a test of the name."
		fix = leaveOne(n, "the suite or the converter", "the suites and the converter") + " To remove the converter, drop it from hypercase.Use in every package that uses it."
	}
	return by, why, fix
}

// leaveOne words the fix that leaves one of n tests of a name: of two,
// rename or remove one, which two names; of more, every one but one, of
// those many names.
func leaveOne(n int, two, many string) string {
	if n == 2 {
		return "Rename " + two + ", or remove one."
	}
	return "Rename or remove all but one of " + many + "."
}

// pkgsAs names packages, and what each claims a test as: "./b as a
// suite", ". and ./b, each as a converter".
func pkgsAs(pkgs []string, kind string) string {
	if len(pkgs) == 1 {
		return pkgs[0] + " as a " + kind
	}
	return andList(pkgs) + ", each as a " + kind
}

// declareCorpora lists the corpus directories, each with its corpus type
// and its perturbations, and refuses each directory whose registries give
// it two different types, and each perturbation, in a language, that no
// package of that language owns, or that more than one does. update is
// the update's command, or the update named, and stale what the fix of
// two entries that differ says of a registry that is stale.
func (d *Declared) declareCorpora(update, stale string) Disagreements {
	// An entry is one way the registries declare a directory: its words,
	// as the disagreement shows them, its type, nil for the raw input
	// view, and the registries that declare it so, each a package's, by
	// its language and its harness.
	type entry struct {
		words string
		typ   *Type
		pkgs  []Reg
	}
	byDir := map[string][]*entry{} // each in the order the packages first declare it
	type trKey struct {
		dir string
		id  archive.InputID
	}
	type owner struct {
		reg Reg
		tr  Perturbation
	}
	owners := map[trKey][]owner{} // each perturbation a registry lists, in a language → the packages that own it
	for _, g := range d.Regs {
		for _, dc := range g.Registry.Declarations() {
			words := rawEntry
			if dc.Type != nil {
				words = typeEntry(*dc.Type)
			}
			i := slices.IndexFunc(byDir[dc.Dir], func(e *entry) bool { return e.words == words })
			if i < 0 {
				byDir[dc.Dir] = append(byDir[dc.Dir], &entry{words: words, typ: dc.Type})
				i = len(byDir[dc.Dir]) - 1
			}
			e := byDir[dc.Dir][i]
			if len(e.pkgs) == 0 || e.pkgs[len(e.pkgs)-1] != g {
				e.pkgs = append(e.pkgs, g)
			}
		}
		for _, ct := range g.Registry.Types {
			for _, tr := range ct.Perturbations {
				k := trKey{ct.Dir, archive.PerturbationID(tr.Name, g.Lang)}
				if _, ok := owners[k]; !ok {
					owners[k] = nil
				}
				if tr.Owned {
					owners[k] = append(owners[k], owner{g, tr})
				}
			}
		}
	}
	var es Disagreements
	for _, dir := range slices.Sorted(maps.Keys(byDir)) {
		entries := byDir[dir]
		if len(entries) > 1 {
			var lines []string
			raw := false
			for _, e := range entries {
				lines = append(lines, fmt.Sprintf("  %s: %s", regNames(e.pkgs), e.words))
				raw = raw || e.typ == nil
			}
			fix := "Declare the type once, in a package the others import, and register that declaration. " + stale
			if raw {
				fix = fmt.Sprintf("A suite that names the directory as its Corpus runs over its archives' raw input views, with no type. Make the suite consume the corpus type and remove its Corpus, or move one set of archives to another directory. If the code does one of these already, a registry is stale: run %s, which rewrites the registry of every package with tests.", update)
			}
			es = append(es, &Disagreement{Fact: fmt.Sprintf("the corpus directory %s has two different corpus types:\n%s\nAn archive's directory gives its type.", dir, strings.Join(lines, "\n")), Fix: fix})
			continue
		}
		c := Corpus{Dir: dir, Packages: entries[0].pkgs}
		if t := entries[0].typ; t != nil {
			tc := *t
			tc.Perturbations = nil
			c.Type = &tc
		}
		d.corpora[dir] = len(d.Corpora)
		d.Corpora = append(d.Corpora, c)
	}
	for _, k := range slices.SortedFunc(maps.Keys(owners), func(a, b trKey) int { return cmp.Or(cmp.Compare(a.dir, b.dir), a.id.Compare(b.id)) }) {
		switch os := owners[k]; {
		case len(os) == 0:
			es = append(es, &Disagreement{
				Fact: fmt.Sprintf("the perturbation %s, of testdata/%s/, is owned by no package, so nothing writes its variants' inputs, or judges them against what it makes.", k.id.NameAndLang(), k.dir),
				Fix:  "Give it to hypercase.Own in one package that registers its corpus type.",
			})
		case len(os) > 1:
			var pkgs []root.Harness
			for _, o := range os {
				pkgs = append(pkgs, o.reg.Package)
			}
			es = append(es, &Disagreement{
				Fact: fmt.Sprintf("the perturbation %s, of testdata/%s/, is owned by %s. One package owns each perturbation.", k.id.NameAndLang(), k.dir, andList(pkgNames(pkgs))),
				Fix:  "Own it in one of them.",
			})
		default:
			if c := d.Corpus(k.dir); c != nil {
				c.Perturbations = append(c.Perturbations, CorpusPerturbation{ID: k.id, Entry: os[0].tr, Owner: os[0].reg})
			}
		}
	}
	return es
}

// rawEntry is how a disagreement names the raw input view, which a suite
// that names a Corpus consumes, as a directory's type.
const rawEntry = "the raw input view, fs.FS, which a suite's Corpus names"

// typeEntry is how a disagreement names a corpus type: its Go type and
// description, and its perturbations, which every package that registers
// the type lists alike.
func typeEntry(ct Type) string {
	e := fmt.Sprintf("%s: %q", ct.GoType, ct.Description)
	for _, tr := range ct.Perturbations {
		e += fmt.Sprintf("; the perturbation %s: %q, gives [%s], keeps [%s]", tr.Name, tr.Description, strings.Join(tr.Gives, " "), strings.Join(tr.Keeps, " "))
		if tr.Probe {
			e += ", with a probe"
		}
	}
	return e
}

// alike lists the entries the registries list of one kind, by name, each
// once, with the packages that list it, each by its registry, and returns
// too the names whose entries differ, sorted. A name whose entries differ
// is listed once for each entry, in the order the packages first list
// them.
func alike[T comparable](regs []Reg, list func(*Registry) []T, name func(T) string) (out []Listed[T], differ []string) {
	for _, g := range regs {
		for _, e := range list(g.Registry) {
			i := slices.IndexFunc(out, func(l Listed[T]) bool { return l.Entry == e })
			if i < 0 {
				out = append(out, Listed[T]{Entry: e})
				i = len(out) - 1
			}
			if ps := out[i].Packages; len(ps) == 0 || ps[len(ps)-1] != g {
				out[i].Packages = append(ps, g)
			}
		}
	}
	slices.SortStableFunc(out, func(a, b Listed[T]) int { return cmp.Compare(name(a.Entry), name(b.Entry)) })
	for i := 1; i < len(out); i++ {
		if n := name(out[i].Entry); n == name(out[i-1].Entry) && !slices.Contains(differ, n) {
			differ = append(differ, n)
		}
	}
	return out, differ
}

// entriesDiffer is the disagreement of the entries of the flaw or the
// property named name, which listed lists by name, with the description
// of each. Where packages of more than one language list it, no package
// imports another language's declaration, so the fix declares it alike in
// each language.
func entriesDiffer[T any](kind, name string, listed []Listed[T], nameOf, description func(T) string, stale string) *Disagreement {
	var lines []string
	langs := map[string]bool{}
	for _, l := range listed {
		if nameOf(l.Entry) == name {
			lines = append(lines, fmt.Sprintf("  %s: %q", regNames(l.Packages), description(l.Entry)))
			for _, g := range l.Packages {
				langs[g.Lang] = true
			}
		}
	}
	fix := fmt.Sprintf("Declare the %s once, in a package the others import, and register that declaration. %s", kind, stale)
	if len(langs) > 1 {
		fix = fmt.Sprintf("Declare the %s alike in each language: once in each language, in a package its other packages import, with the same description in every language, and register each declaration. %s", kind, stale)
	}
	return &Disagreement{
		Fact: fmt.Sprintf("the %s %s has two different entries:\n%s", kind, name, strings.Join(lines, "\n")),
		Fix:  fix,
	}
}

// converterEntries refuses each converter, by its name and language, that
// the registries that own or use it list otherwise, in one of
// converterFields.
func (d *Declared) converterEntries(stale string) Disagreements {
	type entry struct {
		pkg root.Harness
		l   *Converter
	}
	byID := map[archive.TestID][]entry{} // in the packages' order
	for _, g := range d.Regs {
		for i := range g.Registry.Converters {
			l := &g.Registry.Converters[i]
			id := archive.NewTestID(l.Name, g.Lang)
			byID[id] = append(byID[id], entry{g.Package, l})
		}
	}
	var es Disagreements
	for _, id := range slices.SortedFunc(maps.Keys(byID), archive.TestID.Compare) {
		entries := byID[id]
		var differ, blocks []string
		file := false
		for _, e := range entries {
			file = file || e.l.File
		}
		for _, f := range converterFields {
			pkgs := map[string][]string{} // value → packages
			var order []string
			for _, e := range entries {
				v := f.value(*e.l)
				if pkgs[v] == nil {
					order = append(order, v)
				}
				pkgs[v] = append(pkgs[v], pkgName(e.pkg))
			}
			if len(order) < 2 {
				continue
			}
			differ = append(differ, f.name)
			blocks = append(blocks, "  "+f.name+":")
			for _, v := range order {
				blocks = append(blocks, fmt.Sprintf("    %s: %s", andList(pkgs[v]), v))
			}
		}
		if len(differ) == 0 {
			continue
		}
		why := "a package that only uses a converter runs its own declaration of it to stage the cases past it, and the converter's case, which the package that owns it writes, records what the owner's declaration does"
		if file {
			why = "a package that only uses a file converter tells by its own declaration whether an update writes the converter's case, and so the cases past it"
		}
		es = append(es, &Disagreement{
			Fact: fmt.Sprintf("the registries that own or use the converter %s differ in %s:\n%s", id, andList(differ), strings.Join(blocks, "\n")),
			Fix:  fmt.Sprintf("Every package that owns or uses a converter registers one declaration of it: %s. Declare the converter once, in a package the others import, and register that declaration. %s", why, stale),
		})
	}
	return es
}

// converterFields are the fields of a converter's registry entry that every
// registry that owns or uses the converter records alike, each by its name
// in the registry and as a disagreement shows it. Whether a package owns
// the converter differs between them, and so may the corpora that reach
// it, and the paths from them, where the owner runs the converter over
// each corpus a user reaches it from, by the user's path, which the
// root-package check compares.
var converterFields = []struct {
	name  string
	value func(Converter) string
}{
	{"description", func(l Converter) string { return fmt.Sprintf("%q", l.Description) }},
	{"input", func(l Converter) string { return l.Input }},
	{"product", func(l Converter) string { return l.Product }},
	{"file", func(l Converter) string { return fmt.Sprint(l.File) }},
	{"outputs", func(l Converter) string { return outputsEntry(l.Outputs) }},
	{"productFiles", func(l Converter) string { return outputsEntry(l.ProductFiles) }},
}

// outputsEntry shows a registry's output declarations: each pattern, with
// its description and what its Inputs states.
func outputsEntry(outs []Output) string {
	if len(outs) == 0 {
		return "none"
	}
	var es []string
	for _, o := range outs {
		es = append(es, fmt.Sprintf("%s %q (inputs: %s)", o.Pattern, o.Description, o.Inputs))
	}
	return strings.Join(es, ", ")
}

// pkgName names a harness by its path from the corpus root, as go test
// names a package: ., ./format, and .. and ../go for those outside it.
func pkgName(p root.Harness) string {
	if p.Dir() == "." || p.Up() > 0 {
		return p.Dir()
	}
	return "./" + p.Dir()
}

// pkgNames names packages as pkgName does.
func pkgNames(ps []root.Harness) []string {
	out := make([]string, len(ps))
	for i, p := range ps {
		out[i] = pkgName(p)
	}
	return out
}

// regNames names the packages of registries, as a line of a disagreement
// gives them: for each language, in the languages' order, its packages, as
// pkgName names them, in their order, then the language, as ". and ./a in
// go", or ". and ./a in go, and . in rust".
func regNames(regs []Reg) string {
	byLang := map[string][]string{} // language → its packages' names
	for _, g := range regs {
		byLang[g.Lang] = append(byLang[g.Lang], pkgName(g.Package))
	}
	var each []string
	for _, l := range slices.Sorted(maps.Keys(byLang)) {
		each = append(each, andList(byLang[l])+" in "+l)
	}
	return strings.Join(each, ", and ")
}

// andList joins names as a list in prose: a, b and c.
func andList(names []string) string {
	if len(names) < 2 {
		return strings.Join(names, "")
	}
	return strings.Join(names[:len(names)-1], ", ") + " and " + names[len(names)-1]
}
