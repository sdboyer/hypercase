package registry

import (
	"cmp"
	"fmt"
	"io/fs"
	"maps"
	"slices"
	"strings"
	"unicode/utf8"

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
// entry, in their packages' order, as root.Packages walks them; flaws and
// properties by name; corpora by directory; tests by
// [archive.TestID.Compare]; and a corpus's perturbations by
// [archive.InputID.Compare]. The entries it gives are the registries' own,
// which no reader changes.
type Declared struct {
	Root root.CorpusRoot
	// Others are the corpus roots the tree's other registries record,
	// sorted, each once.
	Others []root.CorpusRoot
	// UpdateVar is the project's update variable, which every registry
	// that records one records alike, or "" where none records one.
	UpdateVar string
	// Regs are the registries, in their packages' order.
	Regs []Reg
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
	// Types are the types the registries name, by name, each once, with
	// its path in each language whose registries name it.
	Types []NamedType

	tests   map[archive.TestID]int // Tests' indexes, by ID
	corpora map[string]int         // Corpora's indexes, by directory
}

// A NamedType is a type the registries name, as [TypeName.Name] names it,
// and its path in each language whose registries name it, by language: a
// language has one type of each name.
type NamedType struct {
	Name  string
	Paths []LangPath
}

// A LangPath is a type's path in one language, as [TypeName.Path] gives it.
type LangPath struct {
	Lang string
	Path string
}

// A Listed is an entry that one or more registries list alike, and the
// packages whose registries list it, in their order.
type Listed[T any] struct {
	Entry    T
	Packages []root.Pkg
}

// A Corpus is a corpus directory the registries declare, under the corpus
// root's testdata/.
type Corpus struct {
	Dir string
	// Type is the directory's corpus type, as every registry that declares
	// it lists it, less its perturbations, which Perturbations gives, or
	// nil for the corpus of suites over the raw input view.
	Type *Type
	// Packages are the packages whose registries declare the directory.
	Packages []root.Pkg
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
	// Owner is the one package of its language that owns it, and writes
	// and judges its variants' inputs.
	Owner root.Pkg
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

// Paths returns the paths in each language of the type of a name, by
// language, or nil where the registries name none.
func (d *Declared) Paths(name string) []LangPath {
	i, ok := slices.BinarySearchFunc(d.Types, name, func(t NamedType, n string) int { return cmp.Compare(t.Name, n) })
	if !ok {
		return nil
	}
	return d.Types[i].Paths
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

// ReadDeclared reads the registries of the corpus root r from fsys, as
// ReadSet does, and merges them, as Declare does. Its error is ReadSet's,
// or the Disagreements Declare finds.
func ReadDeclared(fsys fs.FS, r root.CorpusRoot) (*Declared, error) {
	s, err := ReadSet(fsys, r)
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
//   - that each type name names one type in each language, by one path.
//     Where one names more, those are the disagreements it gives, since
//     every other compares types by their names;
//   - that each test, by its name and language, belongs to one package:
//     as a suite or a converter it owns, or, to every package that uses
//     it together, as a converter no package owns;
//   - that each corpus directory has one corpus type, or is the corpus of
//     suites over the raw input view: in each language, one entry, and
//     across languages, one name and one description, since every
//     language reads the same archives. Perturbations are each language's
//     own;
//   - that each perturbation of a corpus type, in the language of each
//     registry that lists it, is owned by one package of that language;
//   - that each flaw, and each property, has one entry;
//   - that every registry that owns or uses a converter lists it alike,
//     but for whether it owns it, its corpora and its paths;
//   - that a test of one name in more than one language is a suite in
//     each or a converter in each, and goes between types of the same
//     names in each.
func Declare(s *Set) (*Declared, error) {
	if e := updateVars(s.Regs); e != nil {
		return nil, Disagreements{e}
	}
	d := &Declared{Root: s.Root, Others: s.Others, Regs: s.Regs, tests: map[archive.TestID]int{}, corpora: map[string]int{}}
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
	if es := d.declareTypes(update); len(es) > 0 {
		return nil, es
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
	es = append(es, d.testTypes(update)...)
	if len(es) > 0 {
		return nil, es
	}
	return d, nil
}

// declareTypes lists the types the registries name, each with its path in
// each language, and refuses each name that registries of one language
// give more than one path: registration refuses two types of one name in a
// package, and so do the readers across a language's packages. update is
// the update's command, or the update named.
func (d *Declared) declareTypes(update string) Disagreements {
	type key struct{ name, lang string }
	paths := map[key][]string{}           // in the order the packages first give them
	pkgs := map[key]map[string][]string{} // path → the packages whose registries give it
	for _, g := range d.Regs {
		for _, n := range g.Registry.TypeNames() {
			k := key{n.Name, g.Registry.Lang}
			if pkgs[k] == nil {
				pkgs[k] = map[string][]string{}
			}
			if !slices.Contains(paths[k], n.Path) {
				paths[k] = append(paths[k], n.Path)
			}
			if ps := pkgs[k][n.Path]; len(ps) == 0 || ps[len(ps)-1] != pkgName(g.Package) {
				pkgs[k][n.Path] = append(ps, pkgName(g.Package))
			}
		}
	}
	keys := slices.SortedFunc(maps.Keys(paths), func(a, b key) int { return cmp.Or(cmp.Compare(a.name, b.name), cmp.Compare(a.lang, b.lang)) })
	var es Disagreements
	for _, k := range keys {
		if len(paths[k]) < 2 {
			continue
		}
		var lines []string
		for _, p := range paths[k] {
			lines = append(lines, fmt.Sprintf("  %s: %s", andList(pkgs[k][p]), p))
		}
		es = append(es, &Disagreement{
			Fact: fmt.Sprintf("the name %s names different types in %s registries:\n%s\nA registry names each type by its own name, without its package's path and through any pointer, as every language does, so a language has one type of each name.", k.name, k.lang, strings.Join(lines, "\n")),
			Fix:  fmt.Sprintf("Rename one of the types, or make them one type. If the code has one type of the name already, a registry is stale: run %s, which rewrites the registry of every package with tests.", update),
		})
	}
	if len(es) > 0 {
		return es
	}
	for _, k := range keys {
		if i := len(d.Types) - 1; i < 0 || d.Types[i].Name != k.name {
			d.Types = append(d.Types, NamedType{Name: k.name})
		}
		t := &d.Types[len(d.Types)-1]
		t.Paths = append(t.Paths, LangPath{Lang: k.lang, Path: paths[k][0]})
	}
	return nil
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
		suites, owners, users []root.Pkg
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
			h := at(archive.NewTestID(r.Suites[i].Name, r.Lang))
			h.suites = append(h.suites, g.Package)
			h.test.Owner, h.test.Suite = g, &r.Suites[i]
		}
		for i := range r.Converters {
			l := &r.Converters[i]
			h := at(archive.NewTestID(l.Name, r.Lang))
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
// package of that language owns, or that more than one does. In one
// language, every registry that declares a directory declares it alike;
// across languages, the corpus type's name and description are alike, and
// its path and its perturbations are each language's own. update is the
// update's command, or the update named, and stale what the fix of two
// entries that differ says of a registry that is stale.
func (d *Declared) declareCorpora(update, stale string) Disagreements {
	// An entry is one way the registries of a language declare a
	// directory: its words, as the disagreement shows them, its type, nil
	// for the raw input view, and the packages whose registries declare it
	// so.
	type entry struct {
		lang  string
		words string
		typ   *Type
		pkgs  []root.Pkg
	}
	byDir := map[string][]*entry{}  // each in the order the packages first declare it
	pkgs := map[string][]root.Pkg{} // the packages whose registries declare each directory
	type trKey struct {
		dir string
		id  archive.InputID
	}
	type owner struct {
		pkg root.Pkg
		tr  Perturbation
	}
	owners := map[trKey][]owner{} // each perturbation a registry lists, in a language → the packages that own it
	for _, g := range d.Regs {
		lang := g.Registry.Lang
		for _, dc := range g.Registry.Declarations() {
			words := rawEntry
			if dc.Type != nil {
				words = typeEntry(*dc.Type)
			}
			i := slices.IndexFunc(byDir[dc.Dir], func(e *entry) bool { return e.lang == lang && e.words == words })
			if i < 0 {
				byDir[dc.Dir] = append(byDir[dc.Dir], &entry{lang: lang, words: words, typ: dc.Type})
				i = len(byDir[dc.Dir]) - 1
			}
			e := byDir[dc.Dir][i]
			if len(e.pkgs) == 0 || e.pkgs[len(e.pkgs)-1] != g.Package {
				e.pkgs = append(e.pkgs, g.Package)
			}
			if ps := pkgs[dc.Dir]; len(ps) == 0 || ps[len(ps)-1] != g.Package {
				pkgs[dc.Dir] = append(ps, g.Package)
			}
		}
		for _, ct := range g.Registry.Types {
			for _, tr := range ct.Perturbations {
				k := trKey{ct.Dir, archive.PerturbationID(tr.Name, lang)}
				if _, ok := owners[k]; !ok {
					owners[k] = nil
				}
				if tr.Owned {
					owners[k] = append(owners[k], owner{g.Package, tr})
				}
			}
		}
	}
	// twoTypes is the disagreement of entries of a directory that give it
	// two different types, each shown by how lines shows it.
	twoTypes := func(dir string, entries []*entry, line func(e *entry) string) *Disagreement {
		var lines []string
		raw := false
		for _, e := range entries {
			lines = append(lines, "  "+line(e))
			raw = raw || e.typ == nil
		}
		fix := "Declare the type once, in a package the others import, and register that declaration. " + stale
		if raw {
			fix = fmt.Sprintf("A suite that names the directory as its Corpus runs over its archives' raw input views, with no type. Make the suite consume the corpus type and remove its Corpus, or move one set of archives to another directory. If the code does one of these already, a registry is stale: run %s, which rewrites the registry of every package with tests.", update)
		}
		return &Disagreement{Fact: fmt.Sprintf("the corpus directory %s has two different corpus types:\n%s\nAn archive's directory gives its type.", dir, strings.Join(lines, "\n")), Fix: fix}
	}
	var es Disagreements
dirs:
	for _, dir := range slices.Sorted(maps.Keys(byDir)) {
		entries := byDir[dir]
		var langs []string
		for _, e := range entries {
			if !slices.Contains(langs, e.lang) {
				langs = append(langs, e.lang)
			}
		}
		for _, l := range langs {
			if of := slices.DeleteFunc(slices.Clone(entries), func(e *entry) bool { return e.lang != l }); len(of) > 1 {
				es = append(es, twoTypes(dir, of, func(e *entry) string { return andList(pkgNames(e.pkgs)) + ": " + e.words }))
				continue dirs
			}
		}
		// One entry per language, in the order the languages first declare
		// the directory.
		var typed []langType
		for _, e := range entries {
			if e.typ != nil {
				typed = append(typed, langType{e.pkgs, e.lang, e.typ})
			}
		}
		switch {
		case len(typed) > 0 && len(typed) < len(entries):
			es = append(es, twoTypes(dir, entries, func(e *entry) string { return pkgsIn(e.pkgs, e.lang) + ": " + e.words }))
			continue
		case len(typed) > 0:
			if e := typesAcross(dir, typed, update); e != nil {
				es = append(es, e)
				continue
			}
		}
		c := Corpus{Dir: dir, Packages: pkgs[dir]}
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
			var pkgs []root.Pkg
			for _, o := range os {
				pkgs = append(pkgs, o.pkg)
			}
			es = append(es, &Disagreement{
				Fact: fmt.Sprintf("the perturbation %s, of testdata/%s/, is owned by %s. One package owns each perturbation.", k.id.NameAndLang(), k.dir, andList(pkgNames(pkgs))),
				Fix:  "Own it in one of them.",
			})
		default:
			if c := d.Corpus(k.dir); c != nil {
				c.Perturbations = append(c.Perturbations, CorpusPerturbation{ID: k.id, Entry: os[0].tr, Owner: os[0].pkg})
			}
		}
	}
	return es
}

// A langType is a corpus directory's type in one language, and the
// packages whose registries of that language declare it.
type langType struct {
	pkgs []root.Pkg
	lang string
	t    *Type
}

// typesAcross refuses a corpus directory's types in different languages,
// one in each, whose names differ, or whose descriptions do: each language
// names its own type alike, and describes it alike, since every language
// reads the same archives. update is the update's command, or the update
// named.
func typesAcross(dir string, ts []langType, update string) *Disagreement {
	differ := func(f func(*Type) string) bool {
		return slices.ContainsFunc(ts, func(t langType) bool { return f(t.t) != f(ts[0].t) })
	}
	var lines []string
	switch {
	case differ(func(t *Type) string { return t.Type.Name }):
		var names []string
		for _, t := range ts {
			lines = append(lines, fmt.Sprintf("  %s: %s", pkgsIn(t.pkgs, t.lang), t.t.Type))
			names = append(names, t.t.Type.Name)
		}
		return &Disagreement{
			Fact: fmt.Sprintf("the corpus directory %s has corpus types of different names in different languages:\n%s\nAn archive's directory gives its type, which every language names alike.", dir, strings.Join(lines, "\n")),
			Fix:  nameFix(names, update),
		}
	case differ(func(t *Type) string { return t.Description }):
		for _, t := range ts {
			lines = append(lines, fmt.Sprintf("  %s, as %s: %q", pkgsIn(t.pkgs, t.lang), t.t.Type.Path, t.t.Description))
		}
		return &Disagreement{
			Fact: fmt.Sprintf("the corpus type %s, of testdata/%s/, has different descriptions in different languages:\n%s\nEvery language reads the same archives, so the type has one description.", ts[0].t.Type.Name, dir, strings.Join(lines, "\n")),
			Fix:  fmt.Sprintf("Describe the type alike in every language. If the code describes it alike already, a registry is stale: run %s, which rewrites the registry of every package with tests.", update),
		}
	}
	return nil
}

// nameFix is the fix of a disagreement over the names of one type in
// different languages, names: name it alike, and, where a name is no
// identifier, why each language spells it its own way. update is the
// update's command, or the update named.
func nameFix(names []string, update string) string {
	fix := "Name the type alike in every language: a registry names a type by its own name, without its package's path and through any pointer."
	if slices.ContainsFunc(names, func(n string) bool { return nameKindOf(n) == unnamedName }) {
		fix += " A type with no name of its own, such as a slice, is named by its language's spelling of it: declare a named type in each language."
	}
	if slices.ContainsFunc(names, func(n string) bool { return nameKindOf(n) == genericName }) {
		fix += " A generic type is named with its type arguments, which each language spells its own way: declare a type that isn't generic in each language."
	}
	return fix + fmt.Sprintf(" If the code names it alike already, a registry is stale: run %s, which rewrites the registry of every package with tests.", update)
}

// nameKind is what a type's own name, in any language, spells.
type nameKind int

const (
	identName   nameKind = iota // an identifier: a named type's name
	genericName                 // a generic type's name, with its type arguments
	unnamedName                 // a type with no name of its own
)

// nameKindOf is the kind of the own name n. An identifier is a run of
// characters each of which is an ASCII letter, digit or underscore, or
// isn't ASCII: what is an identifier in each language. A generic type's
// name is an identifier followed by its type arguments, in [ ] or < >,
// though Go's map[ starts a map. Any other name spells a type with no
// name of its own, such as a slice, a map, a function, a tuple or a trait
// object.
func nameKindOf(n string) nameKind {
	i := strings.IndexFunc(n, func(r rune) bool {
		return r < utf8.RuneSelf && r != '_' && !('a' <= r && r <= 'z' || 'A' <= r && r <= 'Z' || '0' <= r && r <= '9')
	})
	switch {
	case i < 0:
		return identName
	case i > 0 && (n[i] == '<' || n[i] == '[' && n[:i] != "map"):
		return genericName
	}
	return unnamedName
}

// pkgsIn names packages whose registries are of the language lang: "., in
// a go registry", ". and ./b, in go registries".
func pkgsIn(pkgs []root.Pkg, lang string) string {
	if len(pkgs) == 1 {
		return fmt.Sprintf("%s, in a %s registry", pkgName(pkgs[0]), lang)
	}
	return fmt.Sprintf("%s, in %s registries", andList(pkgNames(pkgs)), lang)
}

// rawEntry is how a disagreement names the raw input view, which a suite
// that names a Corpus consumes, as a directory's type.
const rawEntry = "the raw input view, " + RawInput + ", which a suite's Corpus names"

// typeEntry is how a disagreement names a corpus type in one language: its
// name and path, its description, and its perturbations, which every
// package of the language that registers the type lists alike.
func typeEntry(ct Type) string {
	e := fmt.Sprintf("%s: %q", ct.Type, ct.Description)
	for _, tr := range ct.Perturbations {
		e += fmt.Sprintf("; the perturbation %s: %q, gives [%s], keeps [%s]", tr.Name, tr.Description, strings.Join(tr.Gives, " "), strings.Join(tr.Keeps, " "))
		if tr.Probe {
			e += ", with a probe"
		}
	}
	return e
}

// alike lists the entries the registries list of one kind, by name, each
// once, with the packages that list it, and returns too the names whose
// entries differ, sorted. A name whose entries differ is listed once for
// each entry, in the order the packages first list them.
func alike[T comparable](regs []Reg, list func(*Registry) []T, name func(T) string) (out []Listed[T], differ []string) {
	for _, g := range regs {
		for _, e := range list(g.Registry) {
			i := slices.IndexFunc(out, func(l Listed[T]) bool { return l.Entry == e })
			if i < 0 {
				out = append(out, Listed[T]{Entry: e})
				i = len(out) - 1
			}
			if ps := out[i].Packages; len(ps) == 0 || ps[len(ps)-1] != g.Package {
				out[i].Packages = append(ps, g.Package)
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
// of each.
func entriesDiffer[T any](kind, name string, listed []Listed[T], nameOf, description func(T) string, stale string) *Disagreement {
	var lines []string
	for _, l := range listed {
		if nameOf(l.Entry) == name {
			lines = append(lines, fmt.Sprintf("  %s: %q", andList(pkgNames(l.Packages)), description(l.Entry)))
		}
	}
	return &Disagreement{
		Fact: fmt.Sprintf("the %s %s has two different entries:\n%s", kind, name, strings.Join(lines, "\n")),
		Fix:  fmt.Sprintf("Declare the %s once, in a package the others import, and register that declaration. %s", kind, stale),
	}
}

// converterEntries refuses each converter, by its name and language, that
// the registries that own or use it list otherwise, in one of
// converterFields.
func (d *Declared) converterEntries(stale string) Disagreements {
	type entry struct {
		pkg root.Pkg
		l   *Converter
	}
	byID := map[archive.TestID][]entry{} // in the packages' order
	for _, g := range d.Regs {
		for i := range g.Registry.Converters {
			l := &g.Registry.Converters[i]
			id := archive.NewTestID(l.Name, g.Registry.Lang)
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

// testTypes refuses each test of one name in more than one language that
// is a suite in some and a converter in others, and each suite, and each
// converter, of one name in more than one language whose languages name the
// types it goes between otherwise: a suite's input, and a converter's input
// and product. A test of one name is one test, which each language runs,
// so it is a suite in every language or a converter in every one, and each
// names its types alike. Each language's entry is its owner's, or, for a
// converter that packages only use, its first user's, which
// converterEntries refuses where it differs from the others', and a
// disagreement lists the languages in the order of those packages. update
// is the update's command, or the update named.
func (d *Declared) testTypes(update string) Disagreements {
	order := map[root.Pkg]int{} // each package's place in the packages' order
	for i, g := range d.Regs {
		order[g.Package] = i
	}
	byName := map[string][]*Test{} // in the order of their first packages
	for i := range d.Tests {
		t := &d.Tests[i]
		byName[t.ID.Name()] = append(byName[t.ID.Name()], t)
	}
	for _, ts := range byName {
		slices.SortStableFunc(ts, func(a, b *Test) int { return cmp.Compare(order[a.Packages()[0]], order[b.Packages()[0]]) })
	}
	var es Disagreements
	for _, name := range slices.Sorted(maps.Keys(byName)) {
		ts := byName[name]
		if len(ts) < 2 {
			continue
		}
		kind := ts[0].Kind()
		if slices.ContainsFunc(ts, func(t *Test) bool { return t.Kind() != kind }) {
			var lines []string
			for _, t := range ts {
				lines = append(lines, fmt.Sprintf("  %s: a %s", pkgsIn(t.Packages(), t.ID.Lang()), t.Kind()))
			}
			es = append(es, &Disagreement{
				Fact: fmt.Sprintf("the test %s is a suite in some languages and a converter in others:\n%s\nA test of one name is one test, which each language runs, so it is a suite in every language or a converter in every one.", name, strings.Join(lines, "\n")),
				Fix:  fmt.Sprintf("Make the test a suite in every language, or a converter in every one, or rename it in some. If the code does one of these already, a registry is stale: run %s, which rewrites the registry of every package with tests.", update),
			})
			continue
		}
		fields := []struct {
			name string
			of   func(*Test) TypeName
		}{{"input", func(t *Test) TypeName { return t.Suite.Consumes }}}
		if kind == "converter" {
			fields = []struct {
				name string
				of   func(*Test) TypeName
			}{{"input", func(t *Test) TypeName { return t.Converter.Input }}, {"product", func(t *Test) TypeName { return t.Converter.Product }}}
		}
		for _, f := range fields {
			if !slices.ContainsFunc(ts, func(t *Test) bool { return f.of(t).Name != f.of(ts[0]).Name }) {
				continue
			}
			var lines, names []string
			for _, t := range ts {
				lines = append(lines, fmt.Sprintf("  %s: %s", pkgsIn(t.Packages(), t.ID.Lang()), f.of(t)))
				names = append(names, f.of(t).Name)
			}
			es = append(es, &Disagreement{
				Fact: fmt.Sprintf("the %s %s's %s has different names in different languages:\n%s\nA test of one name is one test, which each language runs, so its %s has one name.", kind, name, f.name, strings.Join(lines, "\n"), f.name),
				Fix:  nameFix(names, update),
			})
		}
	}
	return es
}

// Packages returns the packages whose registries list the test: its
// owner's, or, for a converter that packages only use, every user's, in
// their order.
func (t *Test) Packages() []root.Pkg {
	if t.Owner != nil {
		return []root.Pkg{t.Owner.Package}
	}
	var out []root.Pkg
	for _, u := range t.Uses {
		out = append(out, u.Package)
	}
	return out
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
	{"input", func(l Converter) string { return l.Input.String() }},
	{"product", func(l Converter) string { return l.Product.String() }},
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

// pkgName names a package as go test does: ., ./format.
func pkgName(p root.Pkg) string {
	if p.Dir() == "." {
		return "."
	}
	return "./" + p.Dir()
}

// pkgNames names packages as pkgName does.
func pkgNames(ps []root.Pkg) []string {
	out := make([]string, len(ps))
	for i, p := range ps {
		out[i] = pkgName(p)
	}
	return out
}

// andList joins names as a list in prose: a, b and c.
func andList(names []string) string {
	if len(names) < 2 {
		return strings.Join(names, "")
	}
	return strings.Join(names[:len(names)-1], ", ") + " and " + names[len(names)-1]
}
