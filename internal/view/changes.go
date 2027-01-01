package view

import (
	"cmp"
	"slices"

	"github.com/sdboyer/hypercase/archive"
)

// Changes are what changed between a base revision and the model's, the
// head: the page's subject, where a view is asked for two revisions.
//
// A Case changed where one of its members did: a variant whose hypercase
// the report ranks, whose gap or declined section changed, or whose
// standing changed where no hypercase records it. Each member's change has
// kinds, in Kinds' order, and a mark, which says how its hypercase stands at
// the head: MarkFailed, MarkGap or MarkPassed. Changes are ordered by
// significance: by mark, failed first, then by kind, in Kinds' order, ties
// as the head's matrix orders them.
//
// Where no archive of either revision records whether a perturbation
// declined the base (StandUnrecorded), the perturbation's standings that
// made no variant count as the same.
type Changes struct {
	Base Rev `json:"base"`
	// tests are the tests of both revisions, by name, as testIDs gives
	// them.
	tests map[string]archive.TestID
	// Cases are the hypercases with a change, each language's part
	// apart, by significance, ties in the head's order of row groups,
	// inputs and tests, then those only the base has, in its.
	Cases []CaseChange `json:"cases"`
	// Marks count the base cases with a change of each mark, an input's and a
	// test's once, whichever of the test's languages changed, by their
	// most significant member's mark, in ChangeMarks' order; Kinds count
	// the variants with a change of each kind, each once, whichever
	// Cases it changed in, in Kinds' order. Each leaves out a mark or
	// a kind with none.
	Marks []MarkCount `json:"marks"`
	Kinds []KindCount `json:"kinds"`
	// Gone are the variants of the head's inputs that only the base has,
	// in the head's order of inputs, then the base's order of variants,
	// with a perturbation that made no variant at the base among them
	// (one that declined the base, one whose variant was missing, or one
	// of no recorded decline) where the head has no such perturbation. A
	// perturbation that made no variant at the head is no such variant:
	// the head has it.
	Gone []GoneVariant `json:"gone"`
	// Inputs and Tests are those the base has and the head doesn't, the
	// inputs by archive path, the tests by name, then language; NewInputs
	// and NewTests those the head has and the base doesn't, likewise.
	Inputs    []GoneInput `json:"inputs"`
	Tests     []GoneTest  `json:"tests"`
	NewInputs []string    `json:"newInputs"`
	NewTests  []string    `json:"newTests"`
	// Types are the type nodes only the base has, by ID, which the base's
	// row groups and test groups name.
	Types []Type `json:"types"`
	// Rows and Columns are how a page lays the base cases out: the row
	// groups, and the groups of tests, those with a change first, by
	// significance, then the rest, in the head's order; and in each, its
	// inputs, or its tests, likewise. Unchanged and Unreached count the
	// inputs and the tests at both revisions with no change, which a page
	// folds: Unreached those the change doesn't reach, as Unreached says,
	// and Unchanged the rest. One only one revision has is never either.
	Rows       []RowOrder       `json:"rows"`
	TestGroups []TestGroupOrder `json:"testGroups"`
	Unchanged  Unchanged        `json:"unchanged"`
	Unreached  Unreached        `json:"unreached"`
	// Findings are the corpus checks whose findings changed, as the report
	// gives them, by package, then check.
	Findings []FindingsChange `json:"findings"`
	// Problems are the problems with the corpus at the base, as the model's
	// Problems are the head's.
	Problems []Problem `json:"problems"`
	// Unplaced are the report's changed hypercases that the matrix doesn't
	// show, in the report's order, so a page can show them apart.
	Unplaced []HypercaseChange `json:"unplaced"`
}

// The kinds of a member's change, in order of significance. The first
// five are the report's ranks of a hypercase's change, by the names the report
// gives them: a member whose hypercase the report ranks takes its rank. The
// rest are changes the report ranks no hypercase on: a gap that marks
// the hypercase was added, removed or reworded; a perturbation that declined
// the base at both revisions declined it otherwise, by its declined
// section's bytes; and a standing changed that no hypercase records, as a
// perturbation's that is added or removed where it makes no variant, or
// that declined the base where its variant was missing.
const (
	KindOutcome     = "outcome changed"
	KindDisappeared = "disappeared"
	KindBytes       = "bytes changed"
	KindRanges      = "ranges changed"
	KindAppeared    = "appeared"
	KindGap         = "gap changed"
	KindDeclined    = "declined changed"
	KindStanding    = "standing changed"
)

// Kinds are the kinds of a member's change, in order of significance.
var Kinds = []string{KindOutcome, KindDisappeared, KindBytes, KindRanges, KindAppeared, KindGap, KindDeclined, KindStanding}

// ChangeMarks are the marks of a change, in order of significance.
var ChangeMarks = []string{MarkFailed, MarkGap, MarkPassed}

// A CaseChange is one Case's changes.
type CaseChange struct {
	Corpus  string `json:"corpus"`
	Archive string `json:"archive"`
	Test    string `json:"test"`
	// Members are its variants that changed: the head's, in its order,
	// then those only the base has, in its.
	Members []MemberChange `json:"members"`
	// Mark and Kind are its most significant member's: that member's mark,
	// and its first kind.
	Mark string `json:"mark"`
	Kind string `json:"kind"`
	// Kinds count its members of each kind, in Kinds' order, a kind no
	// member has left out.
	Kinds []KindCount `json:"kinds"`
	// Added, Removed and Changed count its members that are a hypercase at the
	// head alone, at the base alone, and at both; Other those that are a
	// hypercase at neither.
	Added   int `json:"added"`
	Removed int `json:"removed"`
	Changed int `json:"changed"`
	Other   int `json:"other"`
}

// A KindCount is how many members changed in one kind.
type KindCount struct {
	Kind string `json:"kind"`
	N    int    `json:"n"`
}

// A MarkCount is how many base cases have a change of one mark.
type MarkCount struct {
	Mark string `json:"mark"`
	N    int    `json:"n"`
}

// A GoneVariant is a variant of an input that only the base has, or a
// perturbation only the base has that made no variant there. ID is its
// name in its archive, as Variant.ID gives it, and Lang a perturbation's
// variant's language, as Variant.Lang gives it.
type GoneVariant struct {
	Archive string `json:"archive"`
	Input   string `json:"input"`
	ID      string `json:"id,omitempty"`
	Kind    string `json:"kind"`
	Name    string `json:"name,omitempty"`
	Lang    string `json:"lang,omitempty"`
}

// A GoneInput is an input only the base has: its corpus, its archive and
// its name, its address, as Input.Address gives it, its row group's type
// at the base, and its variants there.
type GoneInput struct {
	Corpus   string        `json:"corpus"`
	Archive  string        `json:"archive"`
	Name     string        `json:"name"`
	Address  string        `json:"address"`
	Type     string        `json:"type"`
	Variants []GoneVariant `json:"variants"`
}

// A GoneTest is a test only the base has, with the type it consumes
// there.
type GoneTest struct {
	Name string `json:"name"`
	Type string `json:"type"`
}

// A RowOrder is a row group as a page lays it out.
type RowOrder struct {
	// Type is the group's type, and Group its index among the head's
	// matrix's row groups, or -1 for a group of inputs only the base has,
	// of a type the head has no input of.
	Type  string `json:"type"`
	Group int    `json:"group"`
	// Inputs are the group's inputs: those that changed, by significance,
	// then the rest, in the head's order. Changed counts the first.
	Inputs  []InputOrder `json:"inputs"`
	Changed int          `json:"changed"`
	// Mark and Kind are its most significant change's, or "" for a group
	// with none.
	Mark string `json:"mark,omitempty"`
	Kind string `json:"kind,omitempty"`
}

// An InputOrder is an input as a page lays it out.
type InputOrder struct {
	Archive string `json:"archive"`
	// Gone records an input only the base has, which Changes.Inputs
	// names, and New one only the head has, which Changes.NewInputs names.
	Gone bool `json:"gone,omitempty"`
	New  bool `json:"new,omitempty"`
	// Mark and Kind are its most significant change's, or "" for an input
	// with none.
	Mark string `json:"mark,omitempty"`
	Kind string `json:"kind,omitempty"`
	// Variants are its variants that changed in some Case of it, by
	// input, by significance: each by its most significant change in any
	// Case of the input, ties in its order of variants, then the
	// base's order of those only the base has. Unchanged and Unreached
	// count the variants of its rows of variants with none that changed,
	// as rowKey groups its variants and those only the base has, which a
	// page folds: Unreached those the change doesn't reach, as Unreached
	// says, and Unchanged the rest.
	Variants  []string `json:"variants"`
	Unchanged int      `json:"unchanged"`
	Unreached int      `json:"unreached"`
}

// A TestGroupOrder is a group of tests, those that consume one type, as a
// page lays it out.
type TestGroupOrder struct {
	// Type is the group's type, and Group its index among the head's
	// matrix's groups of tests, or -1 for a group of tests only the base
	// has, of a type no test of the head consumes.
	Type  string `json:"type"`
	Group int    `json:"group"`
	// Tests are the group's tests, each a name's tests in every language,
	// as a MatrixTest is: those that changed, by significance, then the
	// rest, in the head's order. Changed counts the first.
	Tests   []TestOrder `json:"tests"`
	Changed int         `json:"changed"`
	// Mark and Kind are its most significant change's, or "" for a group
	// with none.
	Mark string `json:"mark,omitempty"`
	Kind string `json:"kind,omitempty"`
}

// A TestOrder is a test as a page lays it out: a test of one name, in each
// language either revision has it in.
type TestOrder struct {
	// Name is the test's name, as MatrixTest.Name gives it.
	Name string `json:"name"`
	// Langs are its test in each language, by language: the head's, as
	// its MatrixTest gives them, and those only the base has.
	Langs []TestLangOrder `json:"langs"`
	// Gone records a test whose every language's test only the base has,
	// which Changes.Tests names, and New one whose every language's test
	// only the head has, which Changes.NewTests names.
	Gone bool `json:"gone,omitempty"`
	New  bool `json:"new,omitempty"`
	// Mark and Kind are its most significant change's, in any of its
	// languages, or "" for a test with none.
	Mark string `json:"mark,omitempty"`
	Kind string `json:"kind,omitempty"`
}

// A TestLangOrder is a test of a TestOrder in one language. Gone records
// that only the base has it, and New that only the head has it.
type TestLangOrder struct {
	TestLang
	Gone bool `json:"gone,omitempty"`
	New  bool `json:"new,omitempty"`
}

// Unchanged counts the inputs and the tests at both revisions with no
// change that aren't unreached. A test is at both revisions where each of
// its languages' tests is.
type Unchanged struct {
	Inputs int `json:"inputs"`
	Tests  int `json:"tests"`
}

// Unreached counts the inputs and the tests at both revisions with no change
// that the change doesn't reach. A test reaches an input at a revision where
// their Case there is reached, its Unreached empty, in any of the test's
// languages, and a test with a change is one with a change in any of its
// languages. Where some Case changed, an input is unreached where no test
// with a change reaches it at either revision, and a test where it reaches no
// input with a change at either revision; an input's variant in a row of
// variants with none that changed, which InputOrder.Unreached counts, is
// unreached where no test with a change reaches its input at a revision that
// has the variant. Where no Case changed, nothing is unreached: there is
// no change for it to be outside of.
type Unreached struct {
	Inputs int `json:"inputs"`
	Tests  int `json:"tests"`
}

// A MemberChange is one variant of a Case that changed.
type MemberChange struct {
	// Input is the variant, by Variant.Input, and Kind, Name and Lang its
	// kind, name and language, as Variant gives them, from whichever
	// revision has it, the head first; id is the address Input writes out.
	// Address is its hypercase's address, which a page opens whether the head
	// has the hypercase or only the base does.
	Input   string `json:"input"`
	id      archive.HypercaseID
	Address string `json:"address"`
	Kind    string `json:"kind"`
	Name    string `json:"name,omitempty"`
	Lang    string `json:"lang,omitempty"`
	// Kinds are the kinds of its change, in Kinds' order, and Mark how its
	// hypercase stands at the head, as changeMark says.
	Kinds []string `json:"kinds"`
	Mark  string   `json:"mark"`
	// From and To are its standing at the base and at the head: one of a
	// Member's standings but StandUnreached, or StandNone. FromOutcome and
	// ToOutcome are its outcome there, or "" where it has none.
	From        string `json:"from"`
	To          string `json:"to"`
	FromOutcome string `json:"fromOutcome"`
	ToOutcome   string `json:"toOutcome"`
	// Gap records that its gap's text differs, between FromGap and
	// ToGap, each with its links.
	Gap     bool `json:"gap"`
	FromGap Text `json:"fromGap"`
	ToGap   Text `json:"toGap"`
	// FromMisplaced and ToMisplaced record that the gap at the base,
	// and at the head, marks a hypercase that ran nothing (Hypercase.Misplaced);
	// FromClosed and ToClosed, a hypercase whose test passed (Hypercase.Closed); and
	// FromShared and ToShared, that the gap is the base's variant/* gap
	// (Hypercase.Shared).
	FromMisplaced bool `json:"fromMisplaced,omitempty"`
	ToMisplaced   bool `json:"toMisplaced,omitempty"`
	FromClosed    bool `json:"fromClosed,omitempty"`
	ToClosed      bool `json:"toClosed,omitempty"`
	FromShared    bool `json:"fromShared,omitempty"`
	ToShared      bool `json:"toShared,omitempty"`
	// FromDeclined and ToDeclined are, where it is a perturbation that
	// declined the base, the reason its archive gives there. Declined records that it
	// declined the base at both and its declined section's bytes differ,
	// though the reasons, as text, can read alike.
	FromDeclined string `json:"fromDeclined"`
	ToDeclined   string `json:"toDeclined"`
	Declined     bool   `json:"declined"`
	// Files are the report's changed files of its hypercase, where the report
	// ranks the hypercase, each with its diff and the input lines it comes
	// from, and Inputs how its hypercase's inputs file changed, as a
	// HypercaseChange's Inputs says.
	Files  []FileChange `json:"files"`
	Inputs string       `json:"inputs,omitempty"`
}

// A HypercaseChange is the report's change of one hypercase: its input and its
// test, its rank, as Kinds names the report's ranks, and its files that
// changed. Inputs is how its inputs file changed, which is none of its
// files, as a file's How says: added, changed or removed, or "" where it
// didn't.
type HypercaseChange struct {
	Input  string       `json:"input"`
	Test   string       `json:"test"`
	Rank   string       `json:"rank"`
	Files  []FileChange `json:"files"`
	Inputs string       `json:"inputs,omitempty"`
}

// A FileChange is one file of a hypercase that changed, as the report gives it:
// by its path under its test's directory, or, for a file of a file
// morphism's product, as via/<morphism>/<path>; with Section, the archive
// section that contains it at the head, or at the base for a file only it
// has. How is added, changed or removed, or FileRangesOnly where the file's
// bytes are the same at both and its reverse map isn't.
type FileChange struct {
	Path    string `json:"path"`
	Section string `json:"section"`
	How     string `json:"how"`
	// Diff is the line diff from the base to the head, and Added and
	// Removed count its lines only at the head and only at the base.
	// Unaligned records that the diff left out a stretch it can't align,
	// so the counts don't count the file's change.
	Diff      []Line `json:"diff"`
	Added     int    `json:"added"`
	Removed   int    `json:"removed"`
	Unaligned bool   `json:"unaligned,omitempty"`
	// Ranges are what changed in the file's reverse map, where both
	// revisions map it: the lines of the base's map that the head's lacks,
	// of kind del, then those of the head's the base's lacks, of kind add.
	Ranges []Line `json:"ranges"`
	// Inputs are the input lines the file comes from, or nil where the
	// report shows none.
	Inputs *Inputs `json:"inputs"`
}

// FileRangesOnly is how a file changed whose bytes are the same at both
// revisions, and whose reverse map isn't.
const FileRangesOnly = "ranges changed"

// A Line is a line of a diff, of a reverse map or of an excerpt, as the
// report's page shows it: Kind is LineAdd for a line only the head has,
// LineDel for one only the base has, LineCtx for one both have, LineSkip
// for one that stands for lines left out, and LineUnaligned for one that
// stands for a stretch a diff can't align; Text is its text, with the
// line that says it has no final newline, where it hasn't.
type Line struct {
	Kind string `json:"kind"`
	Text string `json:"text"`
}

// The kinds of a Line.
const (
	LineAdd       = "add"
	LineDel       = "del"
	LineCtx       = "ctx"
	LineSkip      = "skip"
	LineUnaligned = "unaligned"
)

// Inputs are the input lines a changed file comes from, as the report
// gives them: what each shown revision's reverse map of it states, the
// base's then the head's, each nil where none of that revision's shows;
// the lines its ranges point at, by section; and what the report's cap on
// those lines leaves out, as it says it, or "".
type Inputs struct {
	Maps     [2]*InputsMap `json:"maps"`
	Excerpts []Excerpt     `json:"excerpts"`
	Cut      string        `json:"cut"`
}

// An InputsMap is what one revision's reverse map of a changed file
// states: All, that the file depends on all of its hypercase's inputs, and
// Ranges, that it comes from some ranges, a file with neither coming from
// no input lines; and Note, why the map may not be what the hypercase's run
// gives, or "".
type InputsMap struct {
	At     string `json:"at"`
	All    bool   `json:"all"`
	Ranges bool   `json:"ranges"`
	Note   string `json:"note,omitempty"`
}

// An Excerpt is lines of one archive section that a changed file's ranges
// point at, at the revisions At names, each line of kind LineDel where
// only the base's ranges point at it, LineAdd where only the head's do, and
// LineSkip where it stands for lines left out. Diff, Added, Removed and
// Unaligned are the section's line diff, where both revisions have it with
// other bytes, on the section's last excerpt, and only on the first file
// of a change that shows the section; DiffAt is the path of that file, on
// the others' excerpts. Note says why the lines may not be the ones the
// hypercase read, or is "".
type Excerpt struct {
	Section   string   `json:"section"`
	At        []string `json:"at"`
	Lines     []Line   `json:"lines"`
	Diff      []Line   `json:"diff"`
	Added     int      `json:"added"`
	Removed   int      `json:"removed"`
	Unaligned bool     `json:"unaligned,omitempty"`
	DiffAt    string   `json:"diffAt,omitempty"`
	Note      string   `json:"note,omitempty"`
}

// A FindingsChange is what changed in one corpus check's findings, as the
// report gives it: the check, by the directory of the package that
// registers it and its name, with its description, and its findings only
// at the base and only at the head, each as a diff shows a line.
type FindingsChange struct {
	Package     string   `json:"package"`
	Check       string   `json:"check"`
	Description Text     `json:"description"`
	Disappeared []string `json:"disappeared"`
	Appeared    []string `json:"appeared"`
}

// A side is one revision's Case, its input and the model's rows and
// sections, for Compare.
type side struct {
	input *Input
	kase  *Case
	rows  map[string]Row
	secs  map[string]map[string]Section
}

// Compare returns what changed in head since base. hypercases are the report's
// changes of the hypercases between the two, which say how each hypercase's outcome
// and files changed. A Case whose corpus doesn't reach its test has
// no hypercase there.
func Compare(base, head *Model, hypercases []HypercaseChange) *Changes {
	ch := &Changes{
		Base: base.Rev, tests: testIDs(base, head), Cases: []CaseChange{}, Marks: []MarkCount{}, Kinds: []KindCount{}, Gone: []GoneVariant{},
		Inputs: []GoneInput{}, Tests: []GoneTest{}, NewInputs: []string{}, NewTests: []string{}, Types: []Type{},
		Rows: []RowOrder{}, TestGroups: []TestGroupOrder{}, Findings: []FindingsChange{}, Problems: []Problem{},
		Unplaced: []HypercaseChange{},
	}
	bm, hm := NewMatrix(base), NewMatrix(head)
	bs, hs := side{rows: rowsByInput(base), secs: sectionsOf(base)}, side{rows: rowsByInput(head), secs: sectionsOf(head)}
	byHypercase := map[[2]string]HypercaseChange{}
	for _, c := range hypercases {
		byHypercase[[2]string{c.Input, c.Test}] = c
	}
	type key struct{ corpus, archive, test string }
	type entry struct {
		key
		input *Input
		kase  *Case
	}
	collect := func(mx *Matrix) ([]entry, map[key]entry, map[string]*Input) {
		var list []entry
		byKey := map[key]entry{}
		inputs := map[string]*Input{}
		for gi := range mx.Rows {
			g := &mx.Rows[gi]
			for ii := range g.Inputs {
				in := &g.Inputs[ii]
				inputs[in.Archive] = in
				for hi := range in.Cases {
					if in.Cases[hi].Unreached != "" {
						continue
					}
					e := entry{key{in.Corpus, in.Archive, in.Cases[hi].Test}, in, &in.Cases[hi]}
					list = append(list, e)
					byKey[e.key] = e
				}
			}
		}
		return list, byKey, inputs
	}
	placed := map[[2]string]bool{}
	blist, bkeys, binputs := collect(bm)
	hlist, hkeys, hinputs := collect(hm)
	ra := reachedAt{inputs: [2]map[string]*Input{binputs, hinputs}, pairs: [2]map[[2]string]bool{{}, {}}}
	for i, list := range [][]entry{blist, hlist} {
		for _, e := range list {
			ra.pairs[i][[2]string{e.archive, e.test}] = true
		}
	}
	compare := func(k key, b, h side) {
		var variants []archive.HypercaseID
		seen := map[string]bool{}
		for _, s := range []side{h, b} {
			if s.input == nil {
				continue
			}
			for _, v := range s.input.Variants {
				if !seen[v.Input] {
					seen[v.Input] = true
					variants = append(variants, v.id)
				}
			}
		}
		cc := CaseChange{Corpus: k.corpus, Archive: k.archive, Test: k.test, Members: []MemberChange{}, Kinds: []KindCount{}}
		for _, c := range variants {
			if mc, ok := memberChange(c, k.test, ch.tests[k.test], b, h, byHypercase); ok {
				cc.Members = append(cc.Members, mc)
				placed[[2]string{mc.Input, k.test}] = true
			}
		}
		if len(cc.Members) > 0 {
			cc.summarize()
			ch.Cases = append(ch.Cases, cc)
		}
	}
	for _, e := range hlist {
		h := hs
		h.input, h.kase = e.input, e.kase
		b := bs
		if be, ok := bkeys[e.key]; ok {
			b.input, b.kase = be.input, be.kase
		}
		compare(e.key, b, h)
	}
	for _, e := range blist {
		if _, ok := hkeys[e.key]; ok {
			continue
		}
		b := bs
		b.input, b.kase = e.input, e.kase
		compare(e.key, b, hs)
	}
	for _, g := range hm.Rows {
		for _, in := range g.Inputs {
			bin := binputs[in.Archive]
			if bin == nil {
				ch.NewInputs = append(ch.NewInputs, in.Archive)
				continue
			}
			for _, v := range bin.Variants {
				if variantOf(&in, v.Input) < 0 {
					ch.Gone = append(ch.Gone, GoneVariant{Archive: in.Archive, Input: v.Input, ID: v.ID, Kind: v.Kind, Name: v.Name, Lang: v.Lang})
				}
			}
		}
	}
	slices.Sort(ch.NewInputs)
	for _, c := range hypercases {
		if !placed[[2]string{c.Input, c.Test}] {
			ch.Unplaced = append(ch.Unplaced, c)
		}
	}
	for _, g := range bm.Rows {
		for _, in := range g.Inputs {
			if hinputs[in.Archive] != nil {
				continue
			}
			gi := GoneInput{Corpus: in.Corpus, Archive: in.Archive, Name: in.Name, Address: in.Address, Type: g.Type, Variants: []GoneVariant{}}
			for _, v := range in.Variants {
				gi.Variants = append(gi.Variants, GoneVariant{Archive: in.Archive, Input: v.Input, ID: v.ID, Kind: v.Kind, Name: v.Name, Lang: v.Lang})
			}
			ch.Inputs = append(ch.Inputs, gi)
		}
	}
	slices.SortFunc(ch.Inputs, func(a, b GoneInput) int { return cmp.Compare(a.Archive, b.Archive) })
	htests, btests := map[string]bool{}, map[string]bool{}
	for _, t := range hm.Tests {
		htests[t] = true
	}
	for _, t := range bm.Tests {
		btests[t] = true
	}
	for _, g := range bm.TestGroups {
		for _, mt := range g.Tests {
			for _, l := range mt.Langs {
				if !htests[l.Test] {
					ch.Tests = append(ch.Tests, GoneTest{Name: l.Test, Type: g.Type})
				}
			}
		}
	}
	// Tests are by name, then language, as the matrix's are.
	byTest := func(a, b string) int { return ch.tests[a].Compare(ch.tests[b]) }
	slices.SortFunc(ch.Tests, func(a, b GoneTest) int { return byTest(a.Name, b.Name) })
	for _, t := range hm.Tests {
		if !btests[t] {
			ch.NewTests = append(ch.NewTests, t)
		}
	}
	slices.SortFunc(ch.NewTests, byTest)
	htypes := map[string]bool{}
	for _, t := range head.Types {
		htypes[t.ID] = true
	}
	for _, t := range base.Types {
		if !htypes[t.ID] {
			ch.Types = append(ch.Types, t)
		}
	}
	slices.SortFunc(ch.Types, func(a, b Type) int { return cmp.Compare(a.ID, b.ID) })
	slices.SortStableFunc(ch.Cases, func(a, b CaseChange) int {
		return significance(a.Mark, a.Kind).compare(significance(b.Mark, b.Kind))
	})
	// Each language's test of either matrix, and its test of the matrix:
	// the head's test of its name, where the head has one, though in
	// another group, as where the test's type changed, and otherwise the
	// base's. A matrix has the tests of a name in one group, as NewMatrix
	// groups them.
	of, named := map[string]matrixTest{}, map[string]matrixTest{}
	for _, g := range hm.TestGroups {
		for _, mt := range g.Tests {
			if at, ok := named[mt.Name]; ok {
				panic("view: the head's matrix has " + mt.Name + " in the groups of " + at.typ + " and " + g.Type + ", though a matrix has the tests of a name in one group") // NewMatrix groups them so
			}
			named[mt.Name] = matrixTest{g.Type, mt.Name}
		}
	}
	for _, mx := range []*Matrix{bm, hm} {
		for _, g := range mx.TestGroups {
			for _, mt := range g.Tests {
				at, ok := named[mt.Name]
				if !ok {
					at = matrixTest{g.Type, mt.Name}
				}
				for _, l := range mt.Langs {
					of[l.Test] = at
				}
			}
		}
	}
	ch.count(of)
	ch.layout(hm, ra, of)
	return ch
}

// A matrixTest is a test of a matrix, by its group's type and its name.
type matrixTest struct{ typ, name string }

// reachedAt is which tests reach which inputs at each revision, the base's
// then the head's: the revision's inputs, by archive, and each pair of an
// archive and a test whose Case is reached there.
type reachedAt struct {
	inputs [2]map[string]*Input
	pairs  [2]map[[2]string]bool
}

// reaches reports whether a test reaches an archive's input at either
// revision, or, where variant isn't "", at one whose input has the variant.
func (r reachedAt) reaches(archive, test, variant string) bool {
	for i := range r.pairs {
		if r.pairs[i][[2]string{archive, test}] && (variant == "" || variantOf(r.inputs[i][archive], variant) >= 0) {
			return true
		}
	}
	return false
}

// count counts the base cases with a change of each mark, each input's and
// test's once, by its most significant change in any of the test's
// languages, and the variants with a change of each kind, each once. of
// gives each language's test its test of the matrix.
func (ch *Changes) count(of map[string]matrixTest) {
	marks, kinds := map[string]int{}, map[string]int{}
	type baseCase struct {
		archive string
		test    matrixTest
	}
	best := map[baseCase]rank{}  // each base case's most significant change
	seen := map[[3]string]bool{} // a kind, an archive and a variant
	for _, cc := range ch.Cases {
		k := baseCase{cc.Archive, of[cc.Test]}
		r := significance(cc.Mark, cc.Kind)
		if old, ok := best[k]; ok {
			r = least(old, r)
		}
		best[k] = r
		for _, m := range cc.Members {
			for _, k := range m.Kinds {
				if v := [3]string{k, cc.Archive, m.Input}; !seen[v] {
					seen[v] = true
					kinds[k]++
				}
			}
		}
	}
	for _, r := range best {
		mark, _ := r.words()
		marks[mark]++
	}
	for _, m := range ChangeMarks {
		if marks[m] > 0 {
			ch.Marks = append(ch.Marks, MarkCount{Mark: m, N: marks[m]})
		}
	}
	for _, k := range Kinds {
		if kinds[k] > 0 {
			ch.Kinds = append(ch.Kinds, KindCount{Kind: k, N: kinds[k]})
		}
	}
}

// A rank is a change's significance: its mark's place among ChangeMarks,
// then its kind's among Kinds, each less where more significant. noRank
// is the rank of what has no change, which ranks after every change.
type rank struct{ mark, kind int }

var noRank = rank{len(ChangeMarks), len(Kinds)}

// significance is the rank of a change of a mark and a kind, or noRank
// where the mark is "".
func significance(mark, kind string) rank {
	if mark == "" {
		return noRank
	}
	return rank{slices.Index(ChangeMarks, mark), slices.Index(Kinds, kind)}
}

func (r rank) compare(o rank) int {
	return cmp.Or(cmp.Compare(r.mark, o.mark), cmp.Compare(r.kind, o.kind))
}

// least returns the more significant of two ranks.
func least(a, b rank) rank {
	if b.compare(a) < 0 {
		return b
	}
	return a
}

// words returns a rank's mark and kind, or "" for noRank.
func (r rank) words() (mark, kind string) {
	if r == noRank {
		return "", ""
	}
	return ChangeMarks[r.mark], Kinds[r.kind]
}

// summarize records a Case's most significant change, how many of
// its members changed in each kind, and its tally of hypercases.
func (cc *CaseChange) summarize() {
	best := noRank
	n := map[string]int{}
	for _, m := range cc.Members {
		best = least(best, significance(m.Mark, m.Kinds[0]))
		for _, k := range m.Kinds {
			n[k]++
		}
		switch {
		case m.To == StandHypercase && m.From != StandHypercase:
			cc.Added++
		case m.From == StandHypercase && m.To != StandHypercase:
			cc.Removed++
		case m.From == StandHypercase:
			cc.Changed++
		default:
			cc.Other++
		}
	}
	cc.Mark, cc.Kind = best.words()
	for _, k := range Kinds {
		if n[k] > 0 {
			cc.Kinds = append(cc.Kinds, KindCount{Kind: k, N: n[k]})
		}
	}
}

// layout orders the row groups and the groups of tests a page shows, and in
// each its inputs or its tests: those with a change first, each by its most
// significant change, ties in the head's order, those only the base has after
// the head's; then those with none, in the head's order. An input only the base
// has sits in the head's group of its type, where there is one, and otherwise
// in a group of its own, after the head's groups; so does a language's test
// only the base has, in the group of its test of the matrix, which of gives, as
// a language of that test. A test's change is its most significant in any of
// its languages. It also counts the inputs and the tests at both revisions with
// no change, and the variants of each input's rows of variants with none, each
// unchanged or unreached, as Unreached says. hm is the head's matrix, ra which
// tests reach which inputs, and the Cases are in their order.
func (ch *Changes) layout(hm *Matrix, ra reachedAt, of map[string]matrixTest) {
	inputRank, testRank := map[string]rank{}, map[string]rank{}
	changed := map[string]map[string]rank{} // an archive → its variants that changed, each with its most significant change
	for _, cc := range ch.Cases {
		r := significance(cc.Mark, cc.Kind)
		if old, ok := inputRank[cc.Archive]; ok {
			r = least(old, r)
		}
		inputRank[cc.Archive] = r
		t := significance(cc.Mark, cc.Kind)
		if old, ok := testRank[cc.Test]; ok {
			t = least(old, t)
		}
		testRank[cc.Test] = t
		if changed[cc.Archive] == nil {
			changed[cc.Archive] = map[string]rank{}
		}
		for _, m := range cc.Members {
			r := significance(m.Mark, m.Kinds[0])
			if old, ok := changed[cc.Archive][m.Input]; ok {
				r = least(old, r)
			}
			changed[cc.Archive][m.Input] = r
		}
	}
	rankOf := func(ranks map[string]rank, k string) rank {
		if r, ok := ranks[k]; ok {
			return r
		}
		return noRank
	}
	goneOf := map[string][]GoneVariant{}
	for _, v := range ch.Gone {
		goneOf[v.Archive] = append(goneOf[v.Archive], v)
	}
	// withChange are the languages' tests of each test of the matrix with
	// a change in any of its languages.
	changedTests := map[matrixTest]bool{}
	for t := range testRank {
		changedTests[of[t]] = true
	}
	var withChange []string
	for t, mt := range of {
		if changedTests[mt] {
			withChange = append(withChange, t)
		}
	}
	// reachedBy reports whether a test with a change reaches an archive's
	// input in any of its languages, or whether no Case changed. Where
	// v isn't nil, the test reaches it at a revision that has the variant
	// v, and runs on it: a perturbation's variant, only in the
	// perturbation's language.
	reachedBy := func(archive string, v *GoneVariant) bool {
		if len(ch.Cases) == 0 {
			return true
		}
		return slices.ContainsFunc(withChange, func(t string) bool {
			if v == nil {
				return ra.reaches(archive, t, "")
			}
			return (v.Kind != PerturbationVariant || v.Lang == ch.tests[t].Lang()) && ra.reaches(archive, t, v.Input)
		})
	}
	// reachesChanged reports whether a test reaches an input with a change,
	// or whether no Case changed.
	reachesChanged := func(test string) bool {
		if len(ch.Cases) == 0 {
			return true
		}
		for a := range inputRank {
			if ra.reaches(a, test, "") {
				return true
			}
		}
		return false
	}
	// inputOrder lays out an input of its variants and those of them only
	// the base has.
	inputOrder := func(archive string, gone bool, variants, only []GoneVariant) InputOrder {
		io := InputOrder{Archive: archive, Gone: gone, Variants: []string{}}
		io.Mark, io.Kind = rankOf(inputRank, archive).words()
		// Each row of variants, by its key, in the order of its first:
		// whether one of its variants changed, and how many of the rest
		// the change reaches and doesn't.
		type row struct {
			changed            bool
			reached, unreached int
		}
		var keys []string
		rows := map[string]*row{}
		for _, vs := range [][]GoneVariant{variants, only} {
			for _, v := range vs {
				k := rowKey(v.Kind, v.Name)
				r := rows[k]
				if r == nil {
					r = &row{}
					rows[k] = r
					keys = append(keys, k)
				}
				switch _, ok := changed[archive][v.Input]; {
				case ok:
					io.Variants = append(io.Variants, v.Input)
					r.changed = true
				case reachedBy(archive, &v):
					r.reached++
				default:
					r.unreached++
				}
			}
		}
		for _, k := range keys {
			if r := rows[k]; !r.changed {
				io.Unchanged += r.reached
				io.Unreached += r.unreached
			}
		}
		slices.SortStableFunc(io.Variants, func(a, b string) int { return changed[archive][a].compare(changed[archive][b]) })
		return io
	}
	inputRanked := func(a, b InputOrder) int { return significance(a.Mark, a.Kind).compare(significance(b.Mark, b.Kind)) }
	testRanked := func(a, b TestOrder) int { return significance(a.Mark, a.Kind).compare(significance(b.Mark, b.Kind)) }

	newInput, newTest := map[string]bool{}, map[string]bool{}
	for _, a := range ch.NewInputs {
		newInput[a] = true
	}
	for _, t := range ch.NewTests {
		newTest[t] = true
	}
	group := map[string]int{} // a type → its row group's place
	for gi, g := range hm.Rows {
		group[g.Type] = len(ch.Rows)
		ro := RowOrder{Type: g.Type, Group: gi, Inputs: []InputOrder{}}
		for _, in := range g.Inputs {
			var vs []GoneVariant
			for _, v := range in.Variants {
				vs = append(vs, GoneVariant{Archive: in.Archive, Input: v.Input, ID: v.ID, Kind: v.Kind, Name: v.Name, Lang: v.Lang})
			}
			io := inputOrder(in.Archive, false, vs, goneOf[in.Archive])
			io.New = newInput[in.Archive]
			ro.Inputs = append(ro.Inputs, io)
		}
		ch.Rows = append(ch.Rows, ro)
	}
	for _, gi := range ch.Inputs {
		at, ok := group[gi.Type]
		if !ok {
			at = len(ch.Rows)
			group[gi.Type] = at
			ch.Rows = append(ch.Rows, RowOrder{Type: gi.Type, Group: -1, Inputs: []InputOrder{}})
		}
		ch.Rows[at].Inputs = append(ch.Rows[at].Inputs, inputOrder(gi.Archive, true, gi.Variants, nil))
	}
	for i := range ch.Rows {
		ro := &ch.Rows[i]
		slices.SortStableFunc(ro.Inputs, inputRanked)
		best := noRank
		for _, io := range ro.Inputs {
			if io.Mark == "" {
				switch {
				case io.Gone || io.New:
				case reachedBy(io.Archive, nil):
					ch.Unchanged.Inputs++
				default:
					ch.Unreached.Inputs++
				}
				continue
			}
			ro.Changed++
			best = least(best, significance(io.Mark, io.Kind))
		}
		ro.Mark, ro.Kind = best.words()
	}
	slices.SortStableFunc(ch.Rows, func(a, b RowOrder) int { return significance(a.Mark, a.Kind).compare(significance(b.Mark, b.Kind)) })

	cgroup := map[string]int{} // a type → its group of tests' place
	for gi, g := range hm.TestGroups {
		cgroup[g.Type] = len(ch.TestGroups)
		tg := TestGroupOrder{Type: g.Type, Group: gi, Tests: []TestOrder{}}
		for _, mt := range g.Tests {
			to := TestOrder{Name: mt.Name, Langs: []TestLangOrder{}}
			for _, l := range mt.Langs {
				to.Langs = append(to.Langs, TestLangOrder{TestLang: l, New: newTest[l.Test]})
			}
			tg.Tests = append(tg.Tests, to)
		}
		ch.TestGroups = append(ch.TestGroups, tg)
	}
	// A test only the base has is a language of its test of the matrix, in
	// that test's group, the head's where it has one.
	for _, gt := range ch.Tests {
		mt := of[gt.Name]
		at, ok := cgroup[mt.typ]
		if !ok {
			at = len(ch.TestGroups)
			cgroup[mt.typ] = at
			ch.TestGroups = append(ch.TestGroups, TestGroupOrder{Type: mt.typ, Group: -1, Tests: []TestOrder{}})
		}
		tg, id := &ch.TestGroups[at], ch.tests[gt.Name]
		i := slices.IndexFunc(tg.Tests, func(to TestOrder) bool { return to.Name == id.Name() })
		if i < 0 {
			i = len(tg.Tests)
			tg.Tests = append(tg.Tests, TestOrder{Name: id.Name(), Langs: []TestLangOrder{}})
		}
		tg.Tests[i].Langs = append(tg.Tests[i].Langs, TestLangOrder{TestLang: TestLang{Lang: id.Lang(), Test: gt.Name}, Gone: true})
	}
	// alone reports whether only one revision has some language of a
	// test.
	alone := func(to TestOrder) bool {
		return slices.ContainsFunc(to.Langs, func(l TestLangOrder) bool { return l.Gone || l.New })
	}
	for i := range ch.TestGroups {
		tg := &ch.TestGroups[i]
		for j := range tg.Tests {
			to := &tg.Tests[j]
			slices.SortFunc(to.Langs, func(a, b TestLangOrder) int { return cmp.Compare(a.Lang, b.Lang) })
			to.Gone = !slices.ContainsFunc(to.Langs, func(l TestLangOrder) bool { return !l.Gone })
			to.New = !slices.ContainsFunc(to.Langs, func(l TestLangOrder) bool { return !l.New })
			best := noRank
			for _, l := range to.Langs {
				best = least(best, rankOf(testRank, l.Test))
			}
			to.Mark, to.Kind = best.words()
		}
		slices.SortStableFunc(tg.Tests, testRanked)
		best := noRank
		for _, t := range tg.Tests {
			if t.Mark == "" {
				switch {
				case alone(t):
				case slices.ContainsFunc(t.Langs, func(l TestLangOrder) bool { return reachesChanged(l.Test) }):
					ch.Unchanged.Tests++
				default:
					ch.Unreached.Tests++
				}
				continue
			}
			tg.Changed++
			best = least(best, significance(t.Mark, t.Kind))
		}
		tg.Mark, tg.Kind = best.words()
	}
	slices.SortStableFunc(ch.TestGroups, func(a, b TestGroupOrder) int {
		return significance(a.Mark, a.Kind).compare(significance(b.Mark, b.Kind))
	})
}

// noVariant reports whether a standing is a perturbation's that made no
// variant.
func noVariant(s string) bool {
	return s == StandDeclined || s == StandMissing || s == StandUnrecorded
}

// variantOf returns the index of a variant among an input's, or -1.
func variantOf(in *Input, c string) int {
	return slices.IndexFunc(in.Variants, func(v Variant) bool { return v.Input == c })
}

// standingOf is a variant's standing in one side's hypercase, and its hypercase
// there, where it has one: StandNone where the hypercase has no member of
// it, as of another language's perturbation's variant.
func standingOf(s side, variant, test string) (string, *Hypercase) {
	if s.kase == nil {
		return StandNone, nil
	}
	i := variantOf(s.input, variant)
	if i < 0 || s.kase.Members[i] == nil {
		return StandNone, nil
	}
	standing := s.kase.Members[i].Standing
	row, ok := s.rows[variant]
	if !ok || noVariant(standing) {
		return standing, nil
	}
	if hc, ok := hypercaseAt(row, test); ok {
		return standing, &hc
	}
	return standing, nil
}

// memberChange returns what changed of one variant of a Case, by
// its address, and whether anything did, of the test of the given name, as
// the model writes it, and ID. hypercases are the report's changes, by input and
// test.
func memberChange(id archive.HypercaseID, test string, testID archive.TestID, b, h side, hypercases map[[2]string]HypercaseChange) (MemberChange, bool) {
	variant := id.String()
	from, bhc := standingOf(b, variant, test)
	to, hhc := standingOf(h, variant, test)
	mc := MemberChange{Input: variant, id: id, Address: hypercaseAddress(id, testID), From: from, To: to, Kinds: []string{}, FromGap: Text{}, ToGap: Text{}, Files: []FileChange{}}
	for _, s := range []side{h, b} {
		if s.input == nil {
			continue
		}
		if i := variantOf(s.input, variant); i >= 0 {
			mc.Kind, mc.Name, mc.Lang = s.input.Variants[i].Kind, s.input.Variants[i].Name, s.input.Variants[i].Lang
			break
		}
	}
	// A gap can mark a hypercase that doesn't exist, so a hypercase's gap is
	// compared whether it is present or not.
	if bhc != nil && bhc.Gap != nil {
		mc.FromGap, mc.FromMisplaced, mc.FromClosed, mc.FromShared = bhc.Gap, bhc.Misplaced, bhc.Closed, bhc.Shared
	}
	if hhc != nil && hhc.Gap != nil {
		mc.ToGap, mc.ToMisplaced, mc.ToClosed, mc.ToShared = hhc.Gap, hhc.Misplaced, hhc.Closed, hhc.Shared
	}
	if bhc != nil && bhc.Present {
		mc.FromOutcome = bhc.Outcome
	}
	if hhc != nil && hhc.Present {
		mc.ToOutcome = hhc.Outcome
	}
	mc.Gap = plainText(mc.FromGap) != plainText(mc.ToGap)
	if from == StandDeclined {
		mc.FromDeclined = b.kase.Members[variantOf(b.input, variant)].Reason
	}
	if to == StandDeclined {
		mc.ToDeclined = h.kase.Members[variantOf(h.input, variant)].Reason
	}
	if from == StandDeclined && to == StandDeclined {
		// The reasons are text, in which different bytes that aren't UTF-8
		// read alike, so the sections' bytes are compared.
		name := id.Input().Section(archive.Declined).String()
		bs, hs := b.secs[b.input.Archive][name], h.secs[h.input.Archive][name]
		mc.Declined = bs.Data != hs.Data || bs.Base64 != hs.Base64
	}
	hc, ranked := hypercases[[2]string{variant, test}]
	if ranked {
		mc.Kinds = append(mc.Kinds, hc.Rank)
		mc.Files = append(mc.Files, hc.Files...)
		mc.Inputs = hc.Inputs
	}
	if mc.Gap {
		mc.Kinds = append(mc.Kinds, KindGap)
	}
	if mc.Declined {
		mc.Kinds = append(mc.Kinds, KindDeclined)
	}
	// A perturbation with no recorded decline may have declined the base,
	// so against it, every standing of a perturbation that made no variant
	// is the same. One that made no variant in a Case the other
	// revision doesn't have, of an input it doesn't have or under a test
	// it doesn't reach, is no hypercase at either, so it changed no standing
	// either. One that the other revision's Case has no variant of, a
	// perturbation added or removed there, changed its standing. A
	// standing that a hypercase records changes with the hypercase, which the report
	// ranks.
	same := from == to || noVariant(from) && noVariant(to) && (from == StandUnrecorded || to == StandUnrecorded) ||
		b.kase == nil && from == StandNone && noVariant(to) || h.kase == nil && noVariant(from) && to == StandNone
	if !same && !ranked {
		mc.Kinds = append(mc.Kinds, KindStanding)
	}
	// The kinds are appended in Kinds' order.
	if len(mc.Kinds) == 0 {
		return mc, false
	}
	mc.Mark = changeMark(to, bhc, hhc, mc.Kinds)
	return mc, true
}

// changeMark is the mark of a member's change. It is MarkFailed where the
// member is a hypercase at the head that the run fails as committed
// (Hypercase.Fails): its test failed or panicked on it, and no gap
// marks it, or a gap marks it and its test passed, a gap that is
// closed while it stays. Otherwise it is MarkGap where a gap
// marks the member's hypercase, whether the hypercase exists or not, at one
// revision and not the other, or marks it at either and the change is
// more than the gap's words: a known gap opened or moved, or a gap removed.
// A gap on a hypercase that ran nothing is no known gap
// but a misplaced gap (Hypercase.Misplaced), which neither fails the hypercase nor
// makes it a known gap, so it counts as none. Otherwise it is MarkPassed.
// to is the member's standing at the head, bhc and hhc its hypercase at the
// base and at the head, or nil, and kinds its change's kinds.
func changeMark(to string, bhc, hhc *Hypercase, kinds []string) string {
	if to == StandHypercase && hhc != nil && hhc.Present && hhc.Fails {
		return MarkFailed
	}
	bg := bhc != nil && bhc.Gap != nil && !bhc.Misplaced
	hg := hhc != nil && hhc.Gap != nil && !hhc.Misplaced
	if bg != hg || (bg || hg) && slices.ContainsFunc(kinds, func(k string) bool { return k != KindGap }) {
		return MarkGap
	}
	return MarkPassed
}

func rowsByInput(m *Model) map[string]Row {
	rows := map[string]Row{}
	for _, c := range m.Corpora {
		for _, r := range c.Rows {
			rows[r.Input] = r
		}
	}
	return rows
}

func sectionsOf(m *Model) map[string]map[string]Section {
	secs := map[string]map[string]Section{}
	for _, a := range m.Archives {
		s := map[string]Section{}
		for _, sec := range a.Sections {
			if !sec.Dropped {
				s[sec.Name] = sec
			}
		}
		secs[a.Path] = s
	}
	return secs
}

// allSections is each archive's sections by name, as sectionsOf gives
// them, with those the loader dropped among them, as a hypercase lists an
// inputs file it drops.
func allSections(m *Model) map[string]map[string]Section {
	secs := map[string]map[string]Section{}
	for _, a := range m.Archives {
		s := map[string]Section{}
		for _, sec := range a.Sections {
			s[sec.Name] = sec
		}
		secs[a.Path] = s
	}
	return secs
}

func plainText(t Text) string {
	var s string
	for _, seg := range t {
		s += seg.Text
	}
	return s
}
