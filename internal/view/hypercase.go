package view

import (
	"encoding/base64"
	"maps"
	"slices"
	"strings"

	"github.com/sdboyer/hypercase/archive"
	"github.com/sdboyer/hypercase/internal/registry"
)

// A Matrix is the revision's hypercases, laid out as a page shows them.
// Down its side are inputs, archives' bases, grouped by their corpus's
// type, in row groups; across its top are tests, every suite and morphism,
// grouped by the type each consumes, in test groups. Both kinds of group
// are in morphism order, so each chain of morphisms stays together. A
// test of one name is one test, which each language that has it runs, so a
// test group's tests of one name are one test of the matrix.
//
// Where an input meets a test is a hypercase: the cases the test ran on the
// input's variants, in each language that runs it. A hypercase holds only
// its own cases. Each of its axes is in the matrix with every member: the
// input's variants, the base included, with the perturbations that declined
// the base, down the side; the test's variants across the top; and the
// paths from the input's type to the test's, for each pair of a row group
// and a test group. A member that is no case of the hypercase stands in it
// with a reason: stopped, where the input stopped at a morphism on the
// path, skipped by the test's probe, declined, missing, with no variant and
// no recorded decline, or with no outcome. Each language's part of a
// hypercase is a Hypercase of its own, of that language's test.
type Matrix struct {
	// Order is every type node in morphism order: a topological order of
	// the morphism graph, depth first from each type no morphism reaches,
	// by ID, so each chain of morphisms stays together. The raw input view
	// of a corpus comes just before its corpus type. On a cycle of
	// morphisms, which a run refuses but a registry can record, the types
	// no walk from such a type reaches come last, in the reverse of a
	// postorder walk from each in turn, last ID first.
	Order []string `json:"order"`
	// TestGroups are the test groups: one for each type some test consumes,
	// in morphism order, then one whose Type is "" for the tests whose
	// type the model doesn't know: a test no registry lists, of a name no
	// registry lists in any language.
	TestGroups []TestGroup `json:"testGroups"`
	// Tests are the groups' tests in each of their languages, by Name, in
	// the order of the groups' tests, then of each one's languages: every
	// test some corpus reaches, each once.
	Tests []string `json:"tests"`
	// Rows are the row groups: one for each corpus type, in morphism
	// order, then one whose Type is "" for the corpora with no type.
	Rows []RowGroup `json:"rows"`
	// Expands are the axes some hypercase expands, in the order
	// AxisVariants, AxisPaths, AxisTestVariants: those a page can expand
	// for every input or test at once.
	Expands []string `json:"expands"`
}

// The axes of a hypercase, as Hypercase.Expands names them.
const (
	// AxisVariants is the input's variants.
	AxisVariants = "variants"
	// AxisPaths is the paths from the input's type to the test's: its row
	// group's Reach of the test's test group.
	AxisPaths = "paths"
	// AxisTestVariants is the test's variants.
	AxisTestVariants = "testVariants"
)

// A TestGroup is the tests that consume one type: its suites, by name, then the
// morphisms from it, by where the type each makes is in morphism order, then
// by name. A test's name relates the type it consumes in each of its languages,
// and registries that can't be related so are refused. A name relates no raw
// input views, but registries in which suites of one name run over the raw
// input views of different corpora are refused too, so every language's test of
// a name is in one group, whichever package owns it. A test no registry lists,
// whose type the model doesn't know, is in the group of the tests of its name
// that registries list, where they list one, and otherwise in the last group.
type TestGroup struct {
	Type  string       `json:"type"`
	Tests []MatrixTest `json:"tests"`
}

// A MatrixTest is one test of the matrix, a test group's tests of one name,
// with its variant axis.
type MatrixTest struct {
	// Name is the test's name, which its test in each language has, as
	// evaluate.
	Name string `json:"name"`
	// Langs are its test in each language that runs it, by language.
	Langs []TestLang `json:"langs"`
	// Variants are the test's variants, by name. No registry or archive
	// records a mutant, so each test has one: its base, the test itself,
	// in each of its languages, named as the test is.
	Variants []string `json:"variants"`
	// Expands is AxisTestVariants where some hypercase of the test expands
	// its variants, and empty otherwise, as for every test while each has
	// one variant.
	Expands []string `json:"expands"`
}

// A TestLang is a test of the matrix in one language: the language, and
// the test there, by its Name, as evaluate/go.
type TestLang struct {
	Lang string `json:"lang"`
	Test string `json:"test"`
}

// A RowGroup is the inputs of the corpora of one type.
type RowGroup struct {
	Type string `json:"type"`
	// Corpora are the corpora of the type, by name.
	Corpora []string `json:"corpora"`
	// Reach is what the type reaches of each test group, in the
	// matrix's order of test groups.
	Reach []Reach `json:"reach"`
	// Inputs are the corpora's inputs, by corpus, then by archive.
	Inputs []Input `json:"inputs"`
}

// A Reach is what a row group's type reaches of one test group's: the
// path axis of every hypercase of the pair.
type Reach struct {
	// ByType records that the row group's type is the test group's, or a
	// chain of morphisms goes from the one to the other, or the test
	// group's is the raw input view of one of the row group's corpora.
	ByType bool `json:"byType"`
	// Paths are the distinct paths of morphisms that the test group's
	// tests record from the row group's corpora, each nearest the tests
	// first, each morphism by its name, which it has in every language,
	// sorted: none where no test of the group runs over any of the corpora,
	// and nil where one that does records no path from one it runs over. A
	// path from a test's own type has no morphisms. A test's path in each
	// language goes through that language's morphisms, so the paths of a
	// test's languages that go through morphisms of the same names are
	// one path.
	Paths [][]string `json:"paths"`
}

// An Input is one archive's base, with its variant axis and its
// hypercases.
type Input struct {
	Corpus string `json:"corpus"`
	// Archive is the archive's path, and Name its name. Address is the
	// address of its base, <corpus>/<name>, as archive.CaseID writes it.
	Archive string `json:"archive"`
	Name    string `json:"name"`
	Address string `json:"address"`
	// Variants are the input's variant axis: the base, then its
	// hand-written variants, in the corpus's row order, then the corpus
	// type's perturbations, by name, each the variant it made, or the
	// perturbation's having declined the base, or its variant's missing. A
	// perturbation's variant that no corpus type lists, which the loader
	// names a problem, is among them, by name. Each perturbation's variant
	// is one language's; a page draws the variants of one perturbation
	// name, every language's, in one row, as rowKey keys them.
	Variants []Variant `json:"variants"`
	// Hypercases are one for each of the matrix's tests, in its order.
	Hypercases []Hypercase `json:"hypercases"`
	// Expands are the input's axes that some hypercase of it expands:
	// AxisVariants and AxisPaths, in that order.
	Expands []string `json:"expands"`
}

// A Variant is one member of an input's variant axis.
type Variant struct {
	// Input is its name, as Row.Input gives it, or, for a perturbation
	// that made no variant, the name its variant would have; id is the
	// address Input writes out.
	Input string `json:"input"`
	id    archive.CaseID
	// ID is its name in its archive: "" for the base, or variant/<name> or
	// perturbation/<name>/<lang>, as archive.InputID gives it.
	ID string `json:"id,omitempty"`
	// Kind is Base, HandVariant or PerturbationVariant, and Name a variant's
	// name. Lang is a perturbation's variant's language, the hypercase's
	// that makes it, as archive.InputID gives it, and "" for any other.
	Kind string `json:"kind"`
	Name string `json:"name,omitempty"`
	Lang string `json:"lang,omitempty"`
	// Height is how many derivation steps the variant is from its
	// archive's base, as height counts them: 0 for the base, and 1 for a
	// hand-written variant or a perturbation's variant, made or not. A
	// page draws it as the height of each entry of the variant's row.
	Height int `json:"height"`
	// Declined is why a perturbation declined the base, as the archive
	// records it, or nil. Missing and Unrecorded record a perturbation of
	// which the archive holds neither a variant nor a recorded decline.
	// Missing is one a package owns, whose update writes both: a variant
	// an update has yet to make, or that a strip removed. Unrecorded is
	// one no package owns, so no archive records whether it declined the
	// base.
	Declined   *Declined `json:"declined,omitempty"`
	Missing    bool      `json:"missing,omitempty"`
	Unrecorded bool      `json:"unrecorded,omitempty"`
	// Files is the variant's input view, by path, as a run makes it: the
	// base's in/ sections with its own laid over them, less each path its
	// delete section lists. Deleted are the base's paths the view lacks.
	// Both are empty for a perturbation that made no variant.
	Files   []InputFile `json:"files"`
	Deleted []string    `json:"deleted"`
}

// rowKey is the key of the row a page draws a variant in: its kind and its
// name, so that one perturbation's variants of every language share a row,
// and the base and each hand-written variant have one of their own.
func rowKey(kind, name string) string { return kind + "/" + name }

// variantRows are the rows a page draws an input's variants in, in the
// order of their first variant: each the indexes in Variants of its
// variants, as rowKey groups them.
func variantRows(in *Input) [][]int {
	var rows [][]int
	at := map[string]int{}
	for i, v := range in.Variants {
		k := rowKey(v.Kind, v.Name)
		r, ok := at[k]
		if !ok {
			r = len(rows)
			at[k] = r
			rows = append(rows, nil)
		}
		rows[r] = append(rows[r], i)
	}
	return rows
}

// A Declined perturbation is one that made no variant of a base.
type Declined struct {
	// Reason is the text of the archive's perturbation/<name>/<lang>/declined
	// section, trimmed: the probe's reason, or that the base states a flaw
	// the perturbation neither gives nor keeps.
	Reason string `json:"reason"`
}

// An InputFile is one file of a variant's input view: its path in the
// view, and the section of the archive that holds it, the base's or the
// variant's own.
type InputFile struct {
	Path    string `json:"path"`
	Section string `json:"section"`
}

// Why a corpus doesn't reach a test.
const (
	// ByType is a test whose type no chain of morphisms reaches from the
	// corpus's.
	ByType = "type"
	// NotRun is a test whose type the corpus's reaches, or whose type the
	// model doesn't know, as for a test no registry lists, and that
	// doesn't run over the corpus. Under a test that doesn't run over the corpus, an
	// input whose own archive has a case, or a gap, of the test is
	// reached, with no outcome where the case doesn't exist, and the
	// corpus's other inputs aren't.
	NotRun = "corpus"
)

// The marks of a hypercase, from its own cases alone.
const (
	// MarkFailed is a hypercase with a case the run fails as committed
	// (Case.Fails): its test failed or panicked on it, and no gap
	// marks it; its outcome says skipped under a test with no probe,
	// whether or not a gap marks it; or a gap marks it and its
	// test passed, a gap that is closed.
	MarkFailed = "failed"
	// MarkGap is one with no such case and some known gap: a case whose
	// test fails and that a gap marks.
	MarkGap = "gap"
	// MarkPassed is one whose every case passed.
	MarkPassed = "passed"
)

// A variant's standing in a hypercase.
const (
	// StandCase is a variant the test ran: a case of the hypercase.
	StandCase = "case"
	// StandNA is one the test's probe skipped: reached, and not for the
	// test. One whose outcome says skipped under a test with no probe is a
	// case the run fails, since the run runs it.
	StandNA = "na"
	// StandStopped is one where the input stopped: a morphism on the path
	// had no product for it, so no input of its reaches the test.
	StandStopped = "stopped"
	// StandNoOutcome is one with no outcome under a test the corpus
	// reaches: an update has yet to write its case, as for a variant or a
	// test added since or an archive strip stripped; or the test is one
	// no registry lists, or a gap marks a case that doesn't exist.
	StandNoOutcome = "nooutcome"
	// StandDeclined is a perturbation that declined the base, and so made
	// no variant.
	StandDeclined = "declined"
	// StandMissing is a perturbation whose variant is missing, as
	// Variant.Missing says.
	StandMissing = "missing"
	// StandUnrecorded is a perturbation with no variant and no recorded
	// decline, as Variant.Unrecorded says.
	StandUnrecorded = "unrecorded"
	// StandUnreached is any member of a hypercase whose corpus doesn't
	// reach its test.
	StandUnreached = "unreached"
	// StandNone is no such variant, or no such hypercase: the archive, its
	// variant or the test doesn't exist at a revision, or the corpus
	// doesn't reach the test there. Only Changes use it.
	StandNone = "none"
)

// A Hypercase is where one input meets one test.
type Hypercase struct {
	Test string `json:"test"`
	// Unreached is why the input's corpus doesn't reach the test, ByType or
	// NotRun, or "" where it does.
	Unreached string `json:"unreached,omitempty"`
	// Paths are the morphisms the test's input passes through from the
	// input's corpus, as the test's Paths give them, nearest the test
	// first: none where the test doesn't run over the corpus, and nil where
	// it does and records no path from it.
	Paths []Path `json:"paths"`
	// Members are each variant's standing in the hypercase, in the order of
	// the input's Variants, under the test's one variant: nil for a variant
	// another language's perturbation makes, or would make, which no test of
	// the test's language runs on.
	Members []*Member `json:"members"`
	// Cases and NA count the members that are cases and those the probe
	// skipped. Mark is MarkFailed, MarkGap or MarkPassed, from the cases,
	// or "" when there is none. Failed counts the cases the run fails,
	// and Gaps the known gaps.
	Cases  int    `json:"cases"`
	NA     int    `json:"na"`
	Mark   string `json:"mark"`
	Failed int    `json:"failed"`
	Gaps   int    `json:"gaps"`
	// Standing and Reason are, where the test reaches the input and the
	// hypercase has no case, the standing and the reason every member of a
	// variant that exists has, when they all have the same ones, which a
	// page words the hypercase by; otherwise "".
	Standing string `json:"standing,omitempty"`
	Reason   string `json:"reason,omitempty"`
	// Key is the hypercase's merge key, as Member.Key is a member's: where
	// it has no case, the key every member of a variant that exists has,
	// when they all have the same one; otherwise "". So a hypercase whose
	// variants a page opens has none, though it may have a Standing.
	Key string `json:"key,omitempty"`
	// Expands are the hypercase's axes that have more than one member, in
	// the order AxisVariants, AxisPaths, AxisTestVariants: those a page
	// can expand it along. An axis of one member, as each test's variants
	// and a corpus type's one path to a test, or of none, as paths no
	// registry records, expands into nothing a page doesn't show already.
	Expands []string `json:"expands"`
}

// A Member is one variant's standing in a hypercase.
type Member struct {
	// Standing is one of StandCase, StandNA, StandStopped, StandNoOutcome,
	// StandDeclined, StandMissing, StandUnrecorded and StandUnreached.
	Standing string `json:"standing"`
	// Reason is the morphism the input stopped at, the reason the test's
	// probe skipped it, the reason the perturbation declined the base, as
	// its Declined gives it, or, for a variant with no outcome, the text of
	// the gap that marks the case, if one does.
	Reason string `json:"reason,omitempty"`
	// Key is the member's merge key: members a page shows next to each
	// other that have the same key show as one. A member a page opens has
	// none, so each shows apart. Any other member's key is its standing and its
	// reason, with what the reason is about: the corpus's type for a test
	// it doesn't reach by type, the corpus for one that doesn't run over
	// it, and otherwise the input. A perturbation of no recorded decline,
	// missing or unrecorded, has no reason, so two such members next to
	// each other share a key, whoever owns each.
	Key string `json:"key,omitempty"`
	// Opens records that a page opens the member's case, to show its
	// files: a case's, one the test's probe skipped, and a stopped one whose
	// case a gap marks or holds files, which nothing else shows.
	Opens bool `json:"opens,omitempty"`
}

// NewMatrix returns the matrix of a model's types, tests, corpora and
// archives.
func NewMatrix(m *Model) *Matrix {
	g := newGraph(m)
	mx := &Matrix{Order: g.order, TestGroups: []TestGroup{}, Tests: []string{}, Rows: []RowGroup{}}
	reached := map[string]bool{}
	for _, c := range m.Corpora {
		for _, t := range c.Tests {
			reached[t] = true
		}
	}
	at := map[string]int{}
	for i, id := range g.order {
		at[id] = i
	}
	// A test no registry lists, whose type the model doesn't know, stands
	// as the tests of its name registries list do: in their group, ranked as
	// they are. Those consume one type.
	listed := map[string]Test{}
	for _, c := range m.Tests {
		if c.Kind == "" {
			continue
		}
		l, ok := listed[c.ID.Name()]
		if !ok {
			listed[c.ID.Name()] = c
		} else if g.consumes[c.Name] != g.consumes[l.Name] {
			panic("view: " + l.Name + " consumes " + g.consumes[l.Name] + " and " + c.Name + " " + g.consumes[c.Name] + ", though a test of one name consumes one type") // the registries' check refuses them
		}
	}
	as := func(c Test) Test {
		if l, ok := listed[c.ID.Name()]; ok && c.Kind == "" {
			return l
		}
		return c
	}
	byType := map[string][]Test{}
	for _, c := range m.Tests {
		if reached[c.Name] {
			id := g.consumes[as(c).Name]
			byType[id] = append(byType[id], c)
		}
	}
	for _, id := range append(slices.Clone(g.order), "") {
		cs := byType[id]
		if len(cs) == 0 {
			continue
		}
		slices.SortStableFunc(cs, func(a, b Test) int {
			if ka, kb := testRank(as(a), at), testRank(as(b), at); ka != kb {
				return ka - kb
			}
			return a.ID.Compare(b.ID)
		})
		// The tests of one name rank alike, and are by name, then language,
		// so each name's are next to each other.
		cg := TestGroup{Type: id, Tests: []MatrixTest{}}
		for _, c := range cs {
			if n := len(cg.Tests); n == 0 || cg.Tests[n-1].Name != c.ID.Name() {
				cg.Tests = append(cg.Tests, MatrixTest{Name: c.ID.Name(), Langs: []TestLang{}, Variants: []string{c.ID.Name()}})
			}
			mt := &cg.Tests[len(cg.Tests)-1]
			mt.Langs = append(mt.Langs, TestLang{Lang: c.ID.Lang(), Test: c.Name})
			mx.Tests = append(mx.Tests, c.Name)
		}
		mx.TestGroups = append(mx.TestGroups, cg)
	}

	decls := map[string]Test{}
	for _, c := range m.Tests {
		decls[c.Name] = c
	}
	sections := sectionsOf(m)
	corporaOf := map[string][]Corpus{}
	for _, c := range m.Corpora {
		corporaOf[c.Type] = append(corporaOf[c.Type], c)
	}
	for _, id := range append(slices.Clone(g.order), "") {
		cs := corporaOf[id]
		if len(cs) == 0 {
			continue
		}
		rg := RowGroup{Type: id, Corpora: []string{}, Reach: []Reach{}, Inputs: []Input{}}
		for _, c := range cs {
			rg.Corpora = append(rg.Corpora, c.Name)
		}
		for _, cg := range mx.TestGroups {
			rg.Reach = append(rg.Reach, reach(g, cs, cg, decls))
		}
		for _, c := range cs {
			rg.Inputs = append(rg.Inputs, newInputs(g, c, mx.Tests, decls, sections)...)
		}
		mx.Rows = append(mx.Rows, rg)
	}
	mx.expand()
	return mx
}

// axes are the axes of a hypercase, in their order.
var axes = []string{AxisVariants, AxisPaths, AxisTestVariants}

// expand records the axes each hypercase expands, those with more than one
// member, and from them those each input, each test and the matrix expand.
func (mx *Matrix) expand() {
	type at struct{ g, t int } // a test's test group, and its place in it
	var tests []at             // a hypercase's test, by its place in Tests
	for gi, cg := range mx.TestGroups {
		for ti, mt := range cg.Tests {
			for range mt.Langs {
				tests = append(tests, at{gi, ti})
			}
		}
	}
	ofTest := map[at]map[string]bool{}
	for _, a := range tests {
		ofTest[a] = map[string]bool{}
	}
	all := map[string]bool{}
	for ri := range mx.Rows {
		rg := &mx.Rows[ri]
		for ii := range rg.Inputs {
			in := &rg.Inputs[ii]
			of := map[string]bool{}
			for hi := range in.Hypercases {
				h, a := &in.Hypercases[hi], tests[hi]
				members := 0
				for _, mb := range h.Members {
					if mb != nil {
						members++
					}
				}
				extent := map[string]int{
					AxisVariants:     members,
					AxisPaths:        len(rg.Reach[a.g].Paths),
					AxisTestVariants: len(mx.TestGroups[a.g].Tests[a.t].Variants),
				}
				h.Expands = []string{}
				for _, ax := range axes {
					if extent[ax] > 1 {
						h.Expands = append(h.Expands, ax)
						of[ax], ofTest[a][ax], all[ax] = true, true, true
					}
				}
			}
			in.Expands = inOrder(of, AxisVariants, AxisPaths)
		}
	}
	for a, set := range ofTest {
		mx.TestGroups[a.g].Tests[a.t].Expands = inOrder(set, AxisTestVariants)
	}
	mx.Expands = inOrder(all, axes...)
}

// inOrder returns the axes of a set among some, in their order.
func inOrder(set map[string]bool, some ...string) []string {
	out := []string{}
	for _, ax := range some {
		if set[ax] {
			out = append(out, ax)
		}
	}
	return out
}

// testRank orders a test group's tests: suites, then morphisms, by where
// the type each makes is in morphism order, then the tests no registry
// lists.
func testRank(c Test, at map[string]int) int {
	switch c.Kind {
	case Suite:
		return 0
	case Morphism:
		return 1 + at[c.To]
	}
	return 1 + len(at)
}

// A graph is the morphism graph of a model: its type nodes in morphism
// order, the type each test consumes, and which types each reaches through
// morphisms.
type graph struct {
	order []string
	// consumes is each test's type: a suite's, the type a morphism goes
	// from, or "" for a test no registry lists.
	consumes map[string]string
	// reaches holds, for each type, the types it reaches through
	// morphisms, its own among them.
	reaches map[string]map[string]bool
}

func newGraph(m *Model) graph {
	g := graph{order: []string{}, consumes: map[string]string{}, reaches: map[string]map[string]bool{}}
	known := map[string]bool{}
	for _, t := range m.Types {
		known[t.ID] = true
	}
	ids := slices.Sorted(maps.Keys(known))
	morphisms := map[string][]string{} // a type → the types morphisms from it make
	for _, c := range m.Tests {
		switch c.Kind {
		case Suite:
			g.consumes[c.Name] = c.Consumes
		case Morphism:
			g.consumes[c.Name] = c.From
			if known[c.From] && known[c.To] && !slices.Contains(morphisms[c.From], c.To) {
				morphisms[c.From] = append(morphisms[c.From], c.To)
			}
		}
	}
	typeOf := map[string]string{}
	for _, c := range m.Corpora {
		typeOf[c.Name] = c.Type
	}
	// The order walks morphisms; no morphism goes to a raw input view, so
	// each is a root, and moves after to just before its corpus type.
	next := map[string][]string{}
	into := map[string]bool{}
	for from, tos := range morphisms {
		next[from] = slices.Clone(tos)
		for _, to := range tos {
			into[to] = true
		}
	}
	for id := range next {
		slices.Sort(next[id])
	}
	// The reverse of a postorder that starts from the last root and walks
	// each type's successors last first is a topological order that holds
	// the roots, and each type's successors, in ID order.
	seen := map[string]bool{}
	var post []string
	var walk func(id string)
	walk = func(id string) {
		seen[id] = true
		for _, n := range slices.Backward(next[id]) {
			if !seen[n] {
				walk(n)
			}
		}
		post = append(post, id)
	}
	from := func(starts []string) []string {
		post = nil
		for _, id := range slices.Backward(starts) {
			if !seen[id] {
				walk(id)
			}
		}
		slices.Reverse(post)
		return post
	}
	var roots []string
	for _, id := range ids {
		if !into[id] {
			roots = append(roots, id)
		}
	}
	order := append(from(roots), from(ids)...)
	// A raw input view has no successor but its corpus type, so moving it
	// to just before the type keeps the order topological.
	rawOf := map[string][]string{}
	moved := map[string]bool{}
	for _, t := range m.Types {
		if to := typeOf[t.Corpus]; t.Raw && known[to] {
			rawOf[to] = append(rawOf[to], t.ID)
			moved[t.ID] = true
		}
	}
	for _, id := range order {
		if !moved[id] {
			slices.Sort(rawOf[id])
			g.order = append(g.order, rawOf[id]...)
			g.order = append(g.order, id)
		}
	}

	for _, id := range ids {
		r := map[string]bool{}
		var visit func(id string)
		visit = func(id string) {
			r[id] = true
			for _, n := range morphisms[id] {
				if !r[n] {
					visit(n)
				}
			}
		}
		visit(id)
		g.reaches[id] = r
	}
	return g
}

// byType reports whether a corpus reaches a test's type through morphisms:
// its type is the test's, or reaches it, or the test consumes the
// corpus's raw input view, or the raw input view of several corpora,
// which every corpus has.
func (g graph) byType(c Corpus, test string) bool {
	t := g.consumes[test]
	return t != "" && (g.reaches[c.Type][t] || t == registry.RawID(c.Name) || t == registry.RawInput)
}

// reach returns what the corpora of one type reach of a test group.
func reach(g graph, corpora []Corpus, cg TestGroup, decls map[string]Test) Reach {
	var tests []string // the group's tests in each of their languages
	for _, mt := range cg.Tests {
		for _, l := range mt.Langs {
			tests = append(tests, l.Test)
		}
	}
	r := Reach{}
	for _, c := range corpora {
		for _, t := range tests {
			r.ByType = r.ByType || g.byType(c, t)
		}
	}
	of := func(name string) bool {
		return slices.ContainsFunc(corpora, func(c Corpus) bool { return c.Name == name })
	}
	r.Paths = [][]string{}
	for _, t := range tests {
		// A test no registry lists runs over no corpus.
		decl := decls[t]
		if decl.Kind == "" || !slices.ContainsFunc(decl.Corpora, of) {
			continue
		}
		// A test over the corpora that records no path from one of them
		// leaves the group's paths from them unknown.
		for _, c := range corpora {
			if slices.Contains(decl.Corpora, c.Name) && !slices.ContainsFunc(decl.Paths, func(p Path) bool { return p.Corpus == c.Name }) {
				r.Paths = nil
				return r
			}
		}
		for _, p := range decl.Paths {
			if !of(p.Corpus) {
				continue
			}
			// A registry's path names only morphisms it lists, each a test
			// of the model, in the path's test's language: the registry's
			// check refuses any other.
			morphisms := []string{}
			for _, l := range p.Morphisms {
				c, ok := decls[l]
				if !ok {
					panic("view: " + t + "'s path from " + p.Corpus + " names " + l + ", which is no test of the model")
				}
				morphisms = append(morphisms, c.ID.Name())
			}
			if !slices.ContainsFunc(r.Paths, func(q []string) bool { return slices.Equal(q, morphisms) }) {
				r.Paths = append(r.Paths, morphisms)
			}
		}
	}
	slices.SortFunc(r.Paths, slices.Compare)
	return r
}

// newInputs returns a corpus's inputs, one for each archive, in the order
// of its rows.
func newInputs(g graph, corpus Corpus, tests []string, decls map[string]Test, sections map[string]map[string]Section) []Input {
	byArchive := map[string][]Row{}
	var order []string
	for _, r := range corpus.Rows {
		if _, ok := byArchive[r.Archive]; !ok {
			order = append(order, r.Archive)
		}
		byArchive[r.Archive] = append(byArchive[r.Archive], r)
	}
	var out []Input
	for _, a := range order {
		out = append(out, newInput(g, corpus, byArchive[a], tests, decls, sections[a]))
	}
	return out
}

func newInput(g graph, corpus Corpus, rows []Row, tests []string, decls map[string]Test, secs map[string]Section) Input {
	first := rows[0].ID
	at := archive.NewCaseID(first.Corpus(), first.Archive(), archive.InputID{}, archive.TestID{})
	in := Input{Corpus: corpus.Name, Archive: rows[0].Archive, Name: first.Archive(), Address: at.String(), Variants: []Variant{}, Hypercases: []Hypercase{}}
	made := map[archive.InputID]*Row{}
	for i, r := range rows {
		if r.Kind == PerturbationVariant {
			made[r.ID.Input()] = &rows[i]
		}
	}
	// vrows are the rows of the variants, in the order of Variants: nil for
	// a perturbation that made no variant.
	var vrows []*Row
	add := func(r *Row) {
		in.Variants = append(in.Variants, newVariant(r, secs))
		vrows = append(vrows, r)
	}
	for i, r := range rows {
		if r.Kind != PerturbationVariant {
			add(&rows[i])
		}
	}
	ids := map[archive.InputID]bool{}
	owner := map[archive.InputID]string{}
	for _, tr := range corpus.Perturbations {
		id := archive.PerturbationID(tr.Name, tr.Lang)
		ids[id] = true
		owner[id] = tr.Owner
	}
	for id := range made {
		ids[id] = true
	}
	for _, id := range slices.SortedFunc(maps.Keys(ids), archive.InputID.Compare) {
		if r, ok := made[id]; ok {
			add(r)
			continue
		}
		addr := archive.NewCaseID(at.Corpus(), at.Archive(), id, archive.TestID{})
		v := Variant{Input: addr.String(), id: addr, ID: id.String(), Kind: PerturbationVariant, Name: id.Name(), Lang: id.Lang(), Height: height(id), Files: []InputFile{}, Deleted: []string{}}
		// Only the owner's update writes a declined section.
		d, ok := secs[id.Section(archive.Declined).String()]
		switch {
		case ok:
			v.Declined = &Declined{Reason: strings.TrimSpace(sectionText(d))}
		case owner[id] != "":
			v.Missing = true
		default:
			v.Unrecorded = true
		}
		in.Variants = append(in.Variants, v)
		vrows = append(vrows, nil)
	}
	for _, t := range tests {
		in.Hypercases = append(in.Hypercases, newHypercase(g, corpus, in, vrows, t, decls[t]))
	}
	return in
}

// newVariant returns the variant of an input's row, with its input view:
// the base's for an empty row.
func newVariant(r *Row, secs map[string]Section) Variant {
	in := r.ID.Input()
	v := Variant{Input: r.Input, id: r.ID, ID: in.String(), Kind: r.Kind, Name: r.Name, Lang: in.Lang(), Height: height(in), Files: []InputFile{}, Deleted: []string{}}
	own := map[archive.InputID]map[string]string{} // input → path → section
	for name := range secs {
		if m, err := archive.ParseMember(name); err == nil && m.Top() == archive.In {
			if own[m.Input()] == nil {
				own[m.Input()] = map[string]string{}
			}
			own[m.Input()][m.Path()] = name
		}
	}
	files := maps.Clone(own[archive.InputID{}])
	if files == nil {
		files = map[string]string{}
	}
	base := maps.Clone(files)
	if !in.IsBase() {
		// As a run makes a variant's view: its in/ laid over the base's,
		// then each line of its delete section, as written, removed.
		maps.Copy(files, own[in])
		if d := sectionText(secs[in.Section(archive.Delete).String()]); d != "" {
			for _, line := range strings.Split(strings.TrimSuffix(d, "\n"), "\n") {
				delete(files, line)
			}
		}
	}
	for _, p := range slices.Sorted(maps.Keys(files)) {
		v.Files = append(v.Files, InputFile{Path: p, Section: files[p]})
	}
	for _, p := range slices.Sorted(maps.Keys(base)) {
		if _, ok := files[p]; !ok {
			v.Deleted = append(v.Deleted, p)
		}
	}
	return v
}

// height returns how many derivation steps an input is from its archive's
// base: none for the base, and one for a hand-written variant or a
// perturbation's variant, each derived from the base in one step.
func height(id archive.InputID) int {
	if id.IsBase() {
		return 0
	}
	return 1
}

// sectionText is a section's text: its bytes, decoded where the model
// holds them as base64 for not being UTF-8, with each run of bytes that
// isn't UTF-8 shown as one U+FFFD.
func sectionText(s Section) string {
	if !s.Base64 {
		return s.Data
	}
	b, err := base64.StdEncoding.DecodeString(s.Data)
	if err != nil {
		panic("view: a section's base64 doesn't decode: " + err.Error()) // the loader writes it
	}
	return strings.ToValidUTF8(string(b), "\uFFFD")
}

// caseAddress is the address of the case of test in the input of the
// given address, or the input's own for the zero TestID.
func caseAddress(in archive.CaseID, test archive.TestID) string {
	return archive.NewCaseID(in.Corpus(), in.Archive(), in.Input(), test).String()
}

// mergeKey joins a standing, its reason and what the reason is about.
func mergeKey(parts ...string) string { return strings.Join(parts, "\x00") }

func newHypercase(g graph, corpus Corpus, in Input, vrows []*Row, test string, decl Test) Hypercase {
	h := Hypercase{Test: test, Members: []*Member{}}
	// A test runs over the corpora its declaration lists. A test no
	// registry lists runs over none: its corpora are those its cases and
	// gaps name.
	over := slices.Contains(decl.Corpora, corpus.Name) && decl.Kind != ""
	if decl.Paths != nil || !over {
		h.Paths = []Path{}
		for _, p := range decl.Paths {
			if p.Corpus == corpus.Name {
				h.Paths = append(h.Paths, p)
			}
		}
		if len(h.Paths) == 0 && over {
			h.Paths = nil
		}
	}
	// A perturbation's variant is its language's: no test of another
	// language runs on it, and the archive's grammar refuses a case or a gap
	// of one there.
	own := func(v Variant) bool { return v.Kind != PerturbationVariant || v.Lang == decl.ID.Lang() }
	// Under a test that doesn't run over the corpus, only an input whose
	// own archive has a case or a gap of it reaches it.
	reached := slices.Contains(corpus.Tests, test)
	if reached && !over {
		reached = slices.ContainsFunc(vrows, func(r *Row) bool {
			if r == nil {
				return false
			}
			_, ok := caseAt(*r, test)
			return ok
		})
	}
	if !reached {
		h.Unreached, h.Key = NotRun, mergeKey(StandUnreached, NotRun, corpus.Name)
		if g.consumes[test] != "" && !g.byType(corpus, test) {
			h.Unreached, h.Key = ByType, mergeKey(StandUnreached, ByType, corpus.Type)
		}
		for _, v := range in.Variants {
			var mb *Member
			if own(v) {
				mb = &Member{Standing: StandUnreached, Key: h.Key}
			}
			h.Members = append(h.Members, mb)
		}
		return h
	}
	keys := map[string]bool{}    // the keys of the members of variants that exist
	whys := map[[2]string]bool{} // and their standings and reasons
	exist := 0
	for i, v := range in.Variants {
		r := vrows[i]
		switch {
		case !own(v):
			if r != nil {
				if _, ok := caseAt(*r, test); ok {
					panic("view: " + r.Input + " has a case of " + test + ", a test of another language") // the archive's grammar refuses it
				}
			}
			h.Members = append(h.Members, nil)
			continue
		case r == nil:
			switch {
			case v.Declined != nil:
				h.Members = append(h.Members, &Member{Standing: StandDeclined, Reason: v.Declined.Reason, Key: mergeKey(StandDeclined, v.Declined.Reason, in.Archive)})
			case v.Missing:
				h.Members = append(h.Members, &Member{Standing: StandMissing, Key: mergeKey(StandMissing, in.Archive)})
			default:
				h.Members = append(h.Members, &Member{Standing: StandUnrecorded, Key: mergeKey(StandUnrecorded, in.Archive)})
			}
			continue
		}
		exist++
		var mb Member
		kase, ok := caseAt(*r, test)
		switch {
		case !ok || !kase.Present:
			gap := plainText(kase.Gap)
			mb = Member{Standing: StandNoOutcome, Reason: gap, Key: mergeKey(StandNoOutcome, gap, in.Archive)}
		case kase.State == "stopped":
			mb = Member{Standing: StandStopped, Reason: kase.Detail, Key: mergeKey(StandStopped, kase.Detail, in.Archive)}
			if len(kase.Gap) > 0 || len(kase.Files) > 0 || len(kase.Product) > 0 {
				mb.Key, mb.Opens = "", true
			}
		case kase.State == "skipped" && !decl.NoProbe():
			mb = Member{Standing: StandNA, Reason: kase.Detail, Opens: true}
			h.NA++
		default:
			mb = Member{Standing: StandCase, Opens: true}
			h.Cases++
			switch {
			case kase.KnownGap:
				h.Gaps++
			case kase.Fails:
				h.Failed++
			}
		}
		keys[mb.Key] = true
		whys[[2]string{mb.Standing, mb.Reason}] = true
		h.Members = append(h.Members, &mb)
	}
	if h.Cases == 0 && exist > 0 && len(keys) == 1 {
		for k := range keys {
			h.Key = k
		}
	}
	if h.Cases == 0 && len(whys) == 1 {
		for w := range whys {
			h.Standing, h.Reason = w[0], w[1]
		}
	}
	switch {
	case h.Cases == 0:
	case h.Failed > 0:
		h.Mark = MarkFailed
	case h.Gaps > 0:
		h.Mark = MarkGap
	default:
		h.Mark = MarkPassed
	}
	return h
}

func caseAt(r Row, test string) (Case, bool) {
	for _, c := range r.Cases {
		if c.Test == test {
			return c, true
		}
	}
	return Case{}, false
}
