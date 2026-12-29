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
	// Types are the type graph's nodes, by ID: the types the registries
	// name as a corpus directory's type, a test's input or a converter's
	// product, each type of a language once, and the types of other
	// languages that names the project gives relate to it, as Declare
	// relates them.
	Types []TypeNode

	tests   map[archive.TestID]int // Tests' indexes, by ID
	corpora map[string]int         // Corpora's indexes, by directory
	types   map[typeKey]int        // Types' indexes, by each type of theirs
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
	// Description is the description of the directory's corpus type, which
	// every registry that declares it gives alike, or "" for the corpus of
	// suites over the raw input view.
	Description string
	// Types are the directory's corpus type in each language whose
	// registries declare it, by language, as every registry of the
	// language records it, or none for the corpus of suites over the raw
	// input view.
	Types []LangType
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

// A LangType is a type of one language, as its registries record it.
type LangType struct {
	Lang string
	Type TypeName
}

// A TypeNode is a node of the type graph: a type of one language, and the
// type of each other language, if any, that names the project gives relate
// to it, as Declare relates them; or the raw input view of a corpus
// directory, which is one in every language.
type TypeNode struct {
	// ID names the node: RawID of the directory, for a raw input view, and
	// otherwise the language and the path of its type in the first of its
	// languages, by name, as go:example.com/sheet.Sheet. A suite over the
	// raw input view of other than one directory consumes the node
	// RawInput.
	ID string
	// Raw records a raw input view, and Corpus is its directory, or "" for
	// the node RawInput.
	Raw    bool
	Corpus string
	// Types are its type in each language, by language: for a raw input
	// view, as each language's suites over it record it.
	Types []LangType
}

// RawID is the ID of the type node of the raw input view of the corpus
// directory dir.
func RawID(dir string) string { return "raw:" + dir }

// A typeKey is a type as Declare relates types: a type of a language, by
// its path, or a raw input view, of every language, with no language: of a
// corpus directory, by the directory, or of other than one, by none.
type typeKey struct {
	lang, path string
	raw        bool
	dir        string
}

// id is the ID of the node whose first type the key is.
func (k typeKey) id() string {
	switch {
	case k.raw && k.dir != "":
		return RawID(k.dir)
	case k.raw:
		return RawInput
	}
	return k.lang + ":" + k.path
}

// inputKey returns the key of the type a test consumes, and the type, as
// its registry records it.
func inputKey(t *Test) (typeKey, TypeName) {
	if s := t.Suite; s != nil {
		switch {
		case s.Raw() && len(s.Corpora) == 1:
			return typeKey{raw: true, dir: s.Corpora[0]}, s.Consumes
		case s.Raw():
			return typeKey{raw: true}, s.Consumes
		}
		return typeKey{lang: t.ID.Lang(), path: s.Consumes.Path}, s.Consumes
	}
	return typeKey{lang: t.ID.Lang(), path: t.Converter.Input.Path}, t.Converter.Input
}

// InputType returns the node of the type a test consumes: a suite's input,
// or a converter's.
func (d *Declared) InputType(t *Test) *TypeNode {
	k, _ := inputKey(t)
	return &d.Types[d.types[k]]
}

// ProductType returns the node of a converter's product.
func (d *Declared) ProductType(t *Test) *TypeNode {
	return &d.Types[d.types[typeKey{lang: t.ID.Lang(), path: t.Converter.Product.Path}]]
}

// CorpusType returns the node of a corpus directory's type, or nil for the
// corpus of suites over the raw input view, whose node is RawID's.
func (d *Declared) CorpusType(c *Corpus) *TypeNode {
	if len(c.Types) == 0 {
		return nil
	}
	return &d.Types[d.types[typeKey{lang: c.Types[0].Lang, path: c.Types[0].Type.Path}]]
}

// Kind is "suite" for a suite, and "converter" for a converter.
func (t *Test) Kind() string {
	if t.Suite != nil {
		return "suite"
	}
	return "converter"
}

// Description is the test's description: its suite's, or its
// converter's.
func (t *Test) Description() string {
	if t.Suite != nil {
		return t.Suite.Description
	}
	return t.Converter.Description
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
//   - that the registries of one language whose updates run in one
//     directory record one command, as updateCommands words it. Where they
//     record two or more, those are the only disagreements it gives, since
//     the fix of every other says to run each registry's update;
//   - that each test, by its name and language, belongs to one package:
//     as a suite or a converter it owns, or, to every package that uses
//     it together, as a converter no package owns;
//   - that each corpus directory has one corpus type in each language, or
//     is the corpus of suites over the raw input view in every language,
//     and that its type has one description in every language;
//   - that each perturbation of a corpus type, in the language of each
//     registry that lists it, is owned by one package of that language;
//   - that each flaw, and each property, has one entry;
//   - that every registry that owns or uses a converter lists it alike,
//     but for whether it owns it, its corpora and its paths;
//   - that each type of a language, by its path, has one spelling;
//   - that a test of one name in more than one language is a suite in
//     each or a converter in each;
//   - that a test of one name in more than one language, a suite in each
//     or a converter in each, is declared alike in every language: its
//     description and its output declarations;
//   - that a suite of one name in more than one language, over raw input
//     views in each, runs over the same corpora in every language: those
//     are its input, as a typed suite's type is;
//   - that a perturbation of one name over one corpus directory in more
//     than one language is declared alike in every language: its
//     description and the flaws it gives and keeps;
//   - that the names the project gives relate at most one type of each
//     language, as relateTypes relates them.
func Declare(s *Set) (*Declared, error) {
	if es := updateCommands(s.Regs); len(es) > 0 {
		return nil, es
	}
	d := &Declared{Regs: s.Regs, Roots: s.Roots, tests: map[archive.TestID]int{}, corpora: map[string]int{}, types: map[typeKey]int{}}
	var es Disagreements
	es = append(es, d.declareTests()...)
	es = append(es, d.declareCorpora()...)
	var differ []string
	d.Flaws, differ = alike(s.Regs, func(r *Registry) []Flaw { return r.Flaws }, func(f Flaw) string { return f.Name })
	for _, name := range differ {
		es = append(es, entriesDiffer("flaw", name, d.Flaws, func(f Flaw) string { return f.Name }, func(f Flaw) string { return f.Description }))
	}
	d.Properties, differ = alike(s.Regs, func(r *Registry) []Property { return r.Properties }, func(p Property) string { return p.Name })
	for _, name := range differ {
		es = append(es, entriesDiffer("property", name, d.Properties, func(p Property) string { return p.Name }, func(p Property) string { return p.Description }))
	}
	es = append(es, d.converterEntries()...)
	es = append(es, d.declareSpellings()...)
	es = append(es, d.testKinds()...)
	es = append(es, d.testDeclarations()...)
	es = append(es, d.rawCorpora()...)
	es = append(es, d.perturbationDeclarations()...)
	es = append(es, d.relateTypes()...)
	if len(es) > 0 {
		return nil, es
	}
	return d, nil
}

// updateCommands refuses the registries of one language whose updates run
// in one directory but record different commands. The packages there
// are of one module, or one workspace, which has one update, rewriting
// each of their registries: with two, each rewrites only the registries
// that record it, and the tests of the others fail.
func updateCommands(regs []Reg) Disagreements {
	type at struct {
		lang string
		dir  root.RepoDir
	}
	commands := map[at]map[string][]string{} // where updates run → each command → the registries that record it
	for _, g := range regs {
		k, u := at{g.Lang, g.Registry.Update.Dir}, g.Registry.Update
		if commands[k] == nil {
			commands[k] = map[string][]string{}
		}
		commands[k][u.Command] = append(commands[k][u.Command], g.Path())
	}
	ats := slices.SortedFunc(maps.Keys(commands), func(a, b at) int {
		return cmp.Or(cmp.Compare(a.lang, b.lang), cmp.Compare(a.dir.String(), b.dir.String()))
	})
	var es Disagreements
	for _, k := range ats {
		if len(commands[k]) < 2 {
			continue
		}
		var each []string
		for _, c := range slices.Sorted(maps.Keys(commands[k])) {
			each = append(each, fmt.Sprintf("%s, in %s", c, andList(commands[k][c])))
		}
		where := "at the repository's top"
		if k.dir != root.TopDir() {
			where = "in " + k.dir.String()
		}
		es = append(es, &Disagreement{
			Fact: fmt.Sprintf("the %s registries whose updates run %s record different commands: %s.", k.lang, where, strings.Join(each, "; ")),
			Fix:  "Packages whose updates run in one directory have one update, which rewrites each of their registries: give them one decl.Project, and run its update.",
		})
	}
	return es
}

// Updates returns the updates regs record, each once, in the order of the
// first registry that records it. Each registry records the update its
// language's run works out, so registries of other languages, or of other
// modules, record other updates.
func Updates(regs []Reg) []Update {
	var us []Update
	for _, g := range regs {
		if !slices.Contains(us, g.Registry.Update) {
			us = append(us, g.Registry.Update)
		}
	}
	return us
}

// RunUpdates says to run updates, as a fix says it: run, then each
// update, as [Update.String] names it, in their order.
func RunUpdates(us []Update) string {
	each := make([]string, len(us))
	for i, u := range us {
		each[i] = u.String()
	}
	return "run " + andList(each)
}

// Rewrite says how to rewrite regs, the registries a fix names, where one
// of them is stale: by each registry's own update.
func Rewrite(regs []Reg) string {
	return "Each registry's update rewrites it: " + RunUpdates(Updates(regs)) + "."
}

// stale is the fix of two entries that differ, of regs, the registries
// that list them, where one of the registries is stale.
func stale(regs []Reg) string {
	return "If they register one declaration already, a registry is stale. " + Rewrite(regs)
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
// in each language and its perturbations, and refuses each directory whose
// registries of one language give it two different types, each that is
// the corpus of suites over the raw input view in some languages and not
// in others, and each whose type has different descriptions in different
// languages; and each perturbation, in a language, that no package of that
// language owns, or that more than one does.
func (d *Declared) declareCorpora() Disagreements {
	// An entry is one way the registries of a language declare a
	// directory: its words, as the disagreement shows them, its type, nil
	// for the raw input view, and the registries that declare it so, each a
	// package's, by its language and its harness.
	type entry struct {
		lang  string
		words string
		typ   *Type
		pkgs  []Reg
	}
	byDir := map[string][]*entry{}  // each in the order the packages first declare it
	declarers := map[string][]Reg{} // the registries that declare each directory, in their order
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
			i := slices.IndexFunc(byDir[dc.Dir], func(e *entry) bool { return e.lang == g.Lang && e.words == words })
			if i < 0 {
				byDir[dc.Dir] = append(byDir[dc.Dir], &entry{lang: g.Lang, words: words, typ: dc.Type})
				i = len(byDir[dc.Dir]) - 1
			}
			e := byDir[dc.Dir][i]
			if len(e.pkgs) == 0 || e.pkgs[len(e.pkgs)-1] != g {
				e.pkgs = append(e.pkgs, g)
			}
			if ds := declarers[dc.Dir]; len(ds) == 0 || ds[len(ds)-1] != g {
				declarers[dc.Dir] = append(ds, g)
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
	// twoTypes is the disagreement of a directory's entries that differ.
	twoTypes := func(dir string, entries []*entry) *Disagreement {
		var lines []string
		var regs []Reg
		raw := false
		for _, e := range entries {
			lines = append(lines, fmt.Sprintf("  %s: %s", regNames(e.pkgs), e.words))
			regs = append(regs, e.pkgs...)
			raw = raw || e.typ == nil
		}
		fix := "Declare the type once, in a package the others import, and register that declaration. " + stale(regs)
		if raw {
			fix = "A suite that names the directory as its Corpus runs over its archives' raw input views, with no type. Make the suite consume the corpus type and remove its Corpus, or move one set of archives to another directory. If the code does one of these already, a registry is stale. " + Rewrite(regs)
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
				es = append(es, twoTypes(dir, of))
				continue dirs
			}
		}
		// One entry for each language, in the order the languages first
		// declare the directory.
		raw := slices.IndexFunc(entries, func(e *entry) bool { return e.typ == nil }) >= 0
		typed := slices.IndexFunc(entries, func(e *entry) bool { return e.typ != nil }) >= 0
		switch {
		case raw && typed:
			es = append(es, twoTypes(dir, entries))
			continue
		case typed && slices.ContainsFunc(entries, func(e *entry) bool { return e.typ.Description != entries[0].typ.Description }):
			var lines []string
			var regs []Reg
			for _, e := range entries {
				lines = append(lines, fmt.Sprintf("  %s, as %s: %q", regNames(e.pkgs), e.typ.Type, e.typ.Description))
				regs = append(regs, e.pkgs...)
			}
			es = append(es, &Disagreement{
				Fact: fmt.Sprintf("the corpus type of testdata/%s/ has different descriptions in different languages:\n%s\nEvery language reads the same archives, so the type has one description.", dir, strings.Join(lines, "\n")),
				Fix:  "Describe the type alike in every language. If the code describes it alike already, a registry is stale. " + Rewrite(regs),
			})
			continue
		}
		c := Corpus{Dir: dir, Packages: declarers[dir]}
		if typed {
			c.Description = entries[0].typ.Description
			for _, e := range entries {
				c.Types = append(c.Types, LangType{e.lang, e.typ.Type})
			}
			slices.SortFunc(c.Types, func(a, b LangType) int { return cmp.Compare(a.Lang, b.Lang) })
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
const rawEntry = "the raw input view, " + RawInput + ", which a suite's Corpus names"

// typeEntry is how a disagreement names a corpus type in one language: its
// type and description, and its perturbations, which every package of the
// language that registers the type lists alike.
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
func entriesDiffer[T any](kind, name string, listed []Listed[T], nameOf, description func(T) string) *Disagreement {
	var lines []string
	var regs []Reg
	langs := map[string]bool{}
	for _, l := range listed {
		if nameOf(l.Entry) == name {
			lines = append(lines, fmt.Sprintf("  %s: %q", regNames(l.Packages), description(l.Entry)))
			regs = append(regs, l.Packages...)
			for _, g := range l.Packages {
				langs[g.Lang] = true
			}
		}
	}
	fix := fmt.Sprintf("Declare the %s once, in a package the others import, and register that declaration. %s", kind, stale(regs))
	if len(langs) > 1 {
		fix = fmt.Sprintf("Declare the %s alike in each language: once in each language, in a package its other packages import, with the same description in every language, and register each declaration. %s", kind, stale(regs))
	}
	return &Disagreement{
		Fact: fmt.Sprintf("the %s %s has two different entries:\n%s", kind, name, strings.Join(lines, "\n")),
		Fix:  fix,
	}
}

// converterEntries refuses each converter, by its name and language, that
// the registries that own or use it list otherwise, in one of
// converterFields.
func (d *Declared) converterEntries() Disagreements {
	type entry struct {
		reg Reg
		l   *Converter
	}
	byID := map[archive.TestID][]entry{} // in the packages' order
	for _, g := range d.Regs {
		for i := range g.Registry.Converters {
			l := &g.Registry.Converters[i]
			id := archive.NewTestID(l.Name, g.Lang)
			byID[id] = append(byID[id], entry{g, l})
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
				pkgs[v] = append(pkgs[v], pkgName(e.reg.Package))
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
		var regs []Reg
		for _, e := range entries {
			regs = append(regs, e.reg)
		}
		es = append(es, &Disagreement{
			Fact: fmt.Sprintf("the registries that own or use the converter %s differ in %s:\n%s", id, andList(differ), strings.Join(blocks, "\n")),
			Fix:  fmt.Sprintf("Every package that owns or uses a converter registers one declaration of it: %s. Declare the converter once, in a package the others import, and register that declaration. %s", why, stale(regs)),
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

// declareSpellings refuses each type of a language, by its path, that the
// language's registries spell more than one way: a language spells each of
// its types one way, as its registries record it, but for the raw input
// view, which a suite's input records as RawInput.
func (d *Declared) declareSpellings() Disagreements {
	type spelled struct {
		spelling string
		regs     []Reg
	}
	byKey := map[typeKey][]*spelled{} // each in the order the registries first spell it
	for _, g := range d.Regs {
		for _, n := range g.Registry.namedTypes() {
			if n.t.Spelling == RawInput {
				continue
			}
			k := typeKey{lang: g.Lang, path: n.t.Path}
			i := slices.IndexFunc(byKey[k], func(sp *spelled) bool { return sp.spelling == n.t.Spelling })
			if i < 0 {
				byKey[k] = append(byKey[k], &spelled{spelling: n.t.Spelling})
				i = len(byKey[k]) - 1
			}
			sp := byKey[k][i]
			if len(sp.regs) == 0 || sp.regs[len(sp.regs)-1] != g {
				sp.regs = append(sp.regs, g)
			}
		}
	}
	var es Disagreements
	for _, k := range slices.SortedFunc(maps.Keys(byKey), compareKeys) {
		if len(byKey[k]) < 2 {
			continue
		}
		var lines []string
		var regs []Reg
		for _, sp := range byKey[k] {
			lines = append(lines, fmt.Sprintf("  %s: %s", regNames(sp.regs), sp.spelling))
			regs = append(regs, sp.regs...)
		}
		es = append(es, &Disagreement{
			Fact: fmt.Sprintf("the %s type %s has different spellings:\n%s\nA language spells each of its types one way.", k.lang, k.path, strings.Join(lines, "\n")),
			Fix:  "A registry is stale. " + Rewrite(regs),
		})
	}
	return es
}

// compareKeys orders type keys: by language, a raw input view's first, and
// then by path, or by directory.
func compareKeys(a, b typeKey) int {
	return cmp.Or(cmp.Compare(a.lang, b.lang), cmp.Compare(a.path, b.path), cmp.Compare(a.dir, b.dir))
}

// Regs returns the registries that list the test: its owner's, or, for a
// converter that packages only use, every user's, in their order.
func (t *Test) Regs() []Reg {
	if t.Owner != nil {
		return []Reg{*t.Owner}
	}
	var out []Reg
	for _, u := range t.Uses {
		out = append(out, u.Reg)
	}
	return out
}

// byName returns the tests of each name, each name's in the order of the
// registries of their owners, or of their first users.
func (d *Declared) byName() map[string][]*Test {
	order := map[Reg]int{} // each registry's place in the registries' order
	for i, g := range d.Regs {
		order[g] = i
	}
	out := map[string][]*Test{}
	for i := range d.Tests {
		t := &d.Tests[i]
		out[t.ID.Name()] = append(out[t.ID.Name()], t)
	}
	for _, ts := range out {
		slices.SortStableFunc(ts, func(a, b *Test) int { return cmp.Compare(order[a.Regs()[0]], order[b.Regs()[0]]) })
	}
	return out
}

// testKinds refuses each test of one name in more than one language that
// is a suite in some and a converter in others: a test of one name is one
// test, which each language runs. A disagreement lists the languages in
// the order of the registries of the tests' owners, or of their first
// users.
func (d *Declared) testKinds() Disagreements {
	byName := d.byName()
	var es Disagreements
	for _, name := range slices.Sorted(maps.Keys(byName)) {
		ts := byName[name]
		if !slices.ContainsFunc(ts, func(t *Test) bool { return t.Kind() != ts[0].Kind() }) {
			continue
		}
		var lines []string
		var regs []Reg
		for _, t := range ts {
			lines = append(lines, fmt.Sprintf("  %s: a %s", regNames(t.Regs()), t.Kind()))
			regs = append(regs, t.Regs()...)
		}
		es = append(es, &Disagreement{
			Fact: fmt.Sprintf("the test %s is a suite in some languages and a converter in others:\n%s\nA test of one name is one test, which each language runs, so it is a suite in every language or a converter in every one.", name, strings.Join(lines, "\n")),
			Fix:  "Make the test a suite in every language, or a converter in every one, or rename it in some. If the code does one of these already, a registry is stale. " + Rewrite(regs),
		})
	}
	return es
}

// testFields are the fields of a test's registry entry that every language
// declares alike for a test of one name, each by its key in the registry
// and as a disagreement shows it: its description, and its output
// declarations, a file converter's product files among them.
var testFields = []struct {
	name  string
	value func(t *Test) string
}{
	{"description", func(t *Test) string { return fmt.Sprintf("%q", t.Description()) }},
	{"outputs", func(t *Test) string {
		if t.Suite != nil {
			return outputsEntry(t.Suite.Outputs)
		}
		return outputsEntry(t.Converter.Outputs)
	}},
	{"productFiles", func(t *Test) string {
		if t.Suite != nil {
			return outputsEntry(nil)
		}
		return outputsEntry(t.Converter.ProductFiles)
	}},
}

// testDeclarations refuses each test of one name in more than one language
// that the languages declare otherwise, in one of testFields: a test of one
// name is one test, which each language runs, so it has one description, as
// a corpus type does, and one declaration of each output, as a converter has
// in every package that owns or uses it. A test that is a suite in some
// languages and a converter in others, which testKinds refuses, isn't
// compared. A disagreement lists the languages in the order of the
// registries of the tests' owners, or of their first users.
func (d *Declared) testDeclarations() Disagreements {
	byName := d.byName()
	var es Disagreements
	for _, name := range slices.Sorted(maps.Keys(byName)) {
		ts := byName[name]
		if slices.ContainsFunc(ts, func(t *Test) bool { return t.Kind() != ts[0].Kind() }) {
			continue
		}
		var differ, blocks []string
		for _, f := range testFields {
			if !slices.ContainsFunc(ts, func(t *Test) bool { return f.value(t) != f.value(ts[0]) }) {
				continue
			}
			differ = append(differ, f.name)
			blocks = append(blocks, "  "+f.name+":")
			for _, t := range ts {
				blocks = append(blocks, fmt.Sprintf("    %s: %s", regNames(t.Regs()), f.value(t)))
			}
		}
		if len(differ) == 0 {
			continue
		}
		var regs []Reg
		for _, t := range ts {
			regs = append(regs, t.Regs()...)
		}
		es = append(es, &Disagreement{
			Fact: fmt.Sprintf("the test %s is declared otherwise in different languages, in %s:\n%s\nA test of one name is one test, which each language runs, so every language declares it alike: its description, and each of its outputs.", name, andList(differ), strings.Join(blocks, "\n")),
			Fix:  "Declare the test alike in every language. If the code declares it alike already, a registry is stale. " + Rewrite(regs),
		})
	}
	return es
}

// rawCorpora refuses each suite of one name in more than one language, over raw
// input views in every one, that runs over different corpora in different
// languages. A test of one name is one test, which each language runs, so it
// has one input. A typed suite's input is its type, and the corpora it runs
// over may differ by language only through the converters by which each
// language reaches its type from them. A suite over raw input views has no
// converters, and its input is the corpora it reads, so the same corpora in
// every language are, for it, what the same type in every language is for a
// typed suite. The type graph's node of the raw input views of more than one
// corpus, RawInput, is one for any of them, so it tells no two such inputs
// apart, and a name relates no raw input views, as relateTypes says: nothing
// else refuses them. A name some of whose tests aren't suites over raw input
// views isn't compared here: testKinds refuses a suite beside a converter, and
// relateTypes a raw input view beside a type. A disagreement lists the
// languages in the order of the registries of the suites' owners, each with
// its corpora, sorted.
func (d *Declared) rawCorpora() Disagreements {
	byName := d.byName()
	var es Disagreements
	for _, name := range slices.Sorted(maps.Keys(byName)) {
		ts := byName[name]
		if len(ts) < 2 || slices.ContainsFunc(ts, func(t *Test) bool { return t.Suite == nil || !t.Suite.Raw() }) {
			continue
		}
		corpora := func(t *Test) []string { return slices.Sorted(slices.Values(t.Suite.Corpora)) }
		if !slices.ContainsFunc(ts, func(t *Test) bool { return !slices.Equal(corpora(t), corpora(ts[0])) }) {
			continue
		}
		var lines []string
		var regs []Reg
		for _, t := range ts {
			var dirs []string
			for _, c := range corpora(t) {
				dirs = append(dirs, "testdata/"+c+"/")
			}
			lines = append(lines, fmt.Sprintf("  %s: %s", regNames(t.Regs()), andList(dirs)))
			regs = append(regs, t.Regs()...)
		}
		es = append(es, &Disagreement{
			Fact: fmt.Sprintf("the suite %s runs over the raw input views of different corpora in different languages:\n%s\nA test of one name is one test, which each language runs, so it has one input. The input of a suite over raw input views is the corpora it reads, as a typed suite's is its type, so it runs over the same corpora in every language.", name, strings.Join(lines, "\n")),
			Fix:  "Make the suites run over the same corpora in every language, or rename one of them. If the code does one of these already, a registry is stale. " + Rewrite(regs),
		})
	}
	return es
}

// PerturbationLangs returns the corpus type's perturbations of c by name,
// each in its language, in the order of their owners' registries: a
// perturbation of one name over one corpus directory is one perturbation,
// which each language runs.
func (d *Declared) PerturbationLangs(c *Corpus) map[string][]CorpusPerturbation {
	order := map[Reg]int{} // each registry's place in the registries' order
	for i, g := range d.Regs {
		order[g] = i
	}
	out := map[string][]CorpusPerturbation{}
	for _, p := range c.Perturbations {
		out[p.ID.Name()] = append(out[p.ID.Name()], p)
	}
	for _, ps := range out {
		slices.SortStableFunc(ps, func(a, b CorpusPerturbation) int { return cmp.Compare(order[a.Owner], order[b.Owner]) })
	}
	return out
}

// perturbationFields are the fields of a perturbation's registry entry that
// every language lists alike for a perturbation of one name over one corpus
// directory, each by its key in the registry and as a disagreement shows
// it: its description, and the flaws it gives and keeps.
var perturbationFields = []struct {
	name  string
	value func(p Perturbation) string
}{
	{"description", func(p Perturbation) string { return fmt.Sprintf("%q", p.Description) }},
	{"gives", func(p Perturbation) string { return flawsEntry(p.Gives) }},
	{"keeps", func(p Perturbation) string { return flawsEntry(p.Keeps) }},
}

// flawsEntry shows the flaws a perturbation gives or keeps, in their
// order.
func flawsEntry(flaws []string) string {
	if len(flaws) == 0 {
		return "none"
	}
	return strings.Join(flaws, ", ")
}

// perturbationDeclarations refuses each perturbation of one name over a
// corpus directory that two languages list otherwise, in one of
// perturbationFields: a perturbation of one name is one perturbation,
// which each language runs, so it makes the same variants in every
// language, as the root-package check compares them, and every language
// declares it alike. A disagreement lists the languages in the order of the
// registries of the perturbation's owners.
func (d *Declared) perturbationDeclarations() Disagreements {
	var es Disagreements
	for i := range d.Corpora {
		c := &d.Corpora[i]
		byName := d.PerturbationLangs(c)
		for _, name := range slices.Sorted(maps.Keys(byName)) {
			ps := byName[name]
			var differ, blocks []string
			for _, f := range perturbationFields {
				if !slices.ContainsFunc(ps, func(p CorpusPerturbation) bool { return f.value(p.Entry) != f.value(ps[0].Entry) }) {
					continue
				}
				differ = append(differ, f.name)
				blocks = append(blocks, "  "+f.name+":")
				for _, p := range ps {
					blocks = append(blocks, fmt.Sprintf("    %s: %s", regNames([]Reg{p.Owner}), f.value(p.Entry)))
				}
			}
			if len(differ) == 0 {
				continue
			}
			var regs []Reg
			for _, p := range ps {
				regs = append(regs, p.Owner)
			}
			es = append(es, &Disagreement{
				Fact: fmt.Sprintf("the perturbation %s, of testdata/%s/, is declared otherwise in different languages, in %s:\n%s\nA perturbation of one name is one perturbation, which each language runs, so every language declares it alike: its description, and the flaws it gives and keeps.", name, c.Dir, andList(differ), strings.Join(blocks, "\n")),
				Fix:  "Declare the perturbation alike in every language. If the code declares it alike already, a registry is stale. " + Rewrite(regs),
			})
		}
	}
	return es
}

// relateTypes lists the type graph's nodes: each type the registries name as a
// corpus directory's type, a test's input or a converter's product, as one node
// with the types of other languages that names the project gives relate to it.
// A corpus directory relates its type in each language that declares it; a
// test's name relates its input in each language, and a converter's its product
// too; and the raw input view of a directory is one in every language, by its
// directory alone, so a test's name whose inputs are all raw input views
// relates none of them, and rawCorpora refuses those over different corpora.
// Relations chain: the types related to one type are one node. A test that is a
// suite in one language and a converter in another relates nothing, as
// testKinds refuses it. relateTypes refuses each node that would have two types
// of one language, the raw input view being a type of every language. The fix
// of a node it refuses names the updates of the registries whose directories
// and tests relate its types.
func (d *Declared) relateTypes() Disagreements {
	// Each type, by its key, with its type in each language: one for a
	// language's type, and each language's spelling of a raw input view.
	var keys []typeKey
	types := map[typeKey][]LangType{}
	parent := map[typeKey]typeKey{}
	add := func(k typeKey, lang string, t TypeName) {
		if _, ok := parent[k]; !ok {
			parent[k] = k
			keys = append(keys, k)
		}
		if !slices.ContainsFunc(types[k], func(lt LangType) bool { return lt.Lang == lang }) {
			types[k] = append(types[k], LangType{lang, t})
		}
	}
	find := func(k typeKey) typeKey {
		for parent[k] != k {
			k = parent[k]
		}
		return k
	}
	// A relation is a name the project gives that relates types of more
	// than one language: what it is, as a disagreement says, its type in
	// each language, by language, and the registries that give it.
	type member struct {
		lang string
		key  typeKey
	}
	type relation struct {
		what    string
		members []member
		regs    []Reg
	}
	var rels []relation
	relate := func(what string, ms []member, regs []Reg) {
		if len(ms) < 2 {
			return
		}
		rels = append(rels, relation{what, ms, regs})
		for _, m := range ms[1:] {
			if a, b := find(ms[0].key), find(m.key); a != b {
				parent[b] = a
			}
		}
	}
	for _, c := range d.Corpora {
		var ms []member
		for _, lt := range c.Types {
			k := typeKey{lang: lt.Lang, path: lt.Type.Path}
			add(k, lt.Lang, lt.Type)
			ms = append(ms, member{lt.Lang, k})
		}
		relate("the corpus directory "+c.Dir, ms, c.Packages)
	}
	for i := range d.Tests {
		t := &d.Tests[i]
		k, n := inputKey(t)
		add(k, t.ID.Lang(), n)
		if t.Converter != nil {
			add(typeKey{lang: t.ID.Lang(), path: t.Converter.Product.Path}, t.ID.Lang(), t.Converter.Product)
		}
	}
	byName := d.byName()
	for _, name := range slices.Sorted(maps.Keys(byName)) {
		ts := slices.Clone(byName[name])
		if slices.ContainsFunc(ts, func(t *Test) bool { return t.Kind() != ts[0].Kind() }) {
			continue
		}
		slices.SortFunc(ts, func(a, b *Test) int { return cmp.Compare(a.ID.Lang(), b.ID.Lang()) })
		var in, out []member
		var regs []Reg
		for _, t := range ts {
			k, _ := inputKey(t)
			in = append(in, member{t.ID.Lang(), k})
			if t.Converter != nil {
				out = append(out, member{t.ID.Lang(), typeKey{lang: t.ID.Lang(), path: t.Converter.Product.Path}})
			}
			regs = append(regs, t.Regs()...)
		}
		if slices.ContainsFunc(in, func(m member) bool { return !m.key.raw }) {
			relate(fmt.Sprintf("the %s %s's input", ts[0].Kind(), name), in, regs)
		}
		relate(fmt.Sprintf("the converter %s's product", name), out, regs)
	}
	// typeOf names a type of a language, or a raw input view.
	typeOf := func(k typeKey) string {
		switch {
		case !k.raw:
			return types[k][0].Type.String()
		case k.dir == "":
			return "the raw input view of other than one corpus"
		}
		return fmt.Sprintf("the raw input view of testdata/%s/", k.dir)
	}
	sets := map[typeKey][]typeKey{} // each node's types, by its first
	var roots []typeKey
	for _, k := range keys {
		r := find(k)
		if _, ok := sets[r]; !ok {
			roots = append(roots, r)
		}
		sets[r] = append(sets[r], k)
	}
	var es Disagreements
	for _, r := range roots {
		set := sets[r]
		var raws []typeKey
		typed := map[string][]typeKey{} // language → its types
		langs := map[string]bool{}
		for _, k := range set {
			if k.raw {
				raws = append(raws, k)
				for _, lt := range types[k] {
					langs[lt.Lang] = true
				}
				continue
			}
			typed[k.lang] = append(typed[k.lang], k)
			langs[k.lang] = true
		}
		var two []string
		for _, l := range slices.Sorted(maps.Keys(langs)) {
			of := slices.SortedFunc(slices.Values(append(slices.Clone(raws), typed[l]...)), compareKeys)
			if len(of) < 2 {
				continue
			}
			var names []string
			for _, k := range of {
				names = append(names, typeOf(k))
			}
			two = append(two, fmt.Sprintf("in %s, %s", l, andList(names)))
		}
		if len(two) > 0 {
			var lines []string
			var regs []Reg
			for _, rel := range rels {
				if find(rel.members[0].key) != r {
					continue
				}
				var each []string
				for _, m := range rel.members {
					each = append(each, typeOf(m.key)+" in "+m.lang)
				}
				lines = append(lines, fmt.Sprintf("  %s: %s", rel.what, strings.Join(each, ", ")))
				regs = append(regs, rel.regs...)
			}
			es = append(es, &Disagreement{
				Fact: fmt.Sprintf("names the project gives relate more than one type of one language: %s.\n%s\nA corpus directory relates its type in each language, a test's name its input in each language unless all of them are raw input views, and a converter's name its product too, and the types related to one type are one type, so they relate at most one type of each language.", strings.Join(two, "; "), strings.Join(lines, "\n")),
				Fix:  "Give these directories and tests one type in each language, or rename one of them. If the code does one of these already, a registry is stale. " + Rewrite(regs),
			})
			continue
		}
		n := TypeNode{}
		if len(raws) > 0 {
			n.ID, n.Raw, n.Corpus, n.Types = raws[0].id(), true, raws[0].dir, slices.Clone(types[raws[0]])
		} else {
			n.ID = slices.MinFunc(set, compareKeys).id()
			for _, k := range set {
				n.Types = append(n.Types, types[k][0])
			}
		}
		slices.SortFunc(n.Types, func(a, b LangType) int { return cmp.Compare(a.Lang, b.Lang) })
		for _, k := range set {
			d.types[k] = len(d.Types)
		}
		d.Types = append(d.Types, n)
	}
	// The nodes in ID order.
	order := make([]int, len(d.Types))
	for i := range order {
		order[i] = i
	}
	slices.SortFunc(order, func(a, b int) int { return cmp.Compare(d.Types[a].ID, d.Types[b].ID) })
	at := make([]int, len(order)) // a node's old index → its new
	sortedTypes := make([]TypeNode, len(d.Types))
	for to, from := range order {
		at[from] = to
		sortedTypes[to] = d.Types[from]
	}
	d.Types = sortedTypes
	for k, i := range d.types {
		d.types[k] = at[i]
	}
	return es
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
