// Package view holds the model of hypercase view: one revision of a corpus
// root, as its registries and archives commit it, in a form that any page
// or tool can read without the report's loader. The report package builds
// a Model, package page renders one as a static page, and Model.Find
// answers hypercase find from one; a Model's JSON is the whole of what the
// page reads, but the highlighting of its sections, which package page
// derives from it.
//
// Every field is derived from registries and hypercases: one revision's, and,
// for Changes, a base revision's as well. Nothing in a Model is written by
// hand, and nothing in it depends on map iteration order, so one revision
// gives one Model, and one Model gives the same bytes.
package view

import (
	"bytes"
	"encoding/json"

	"github.com/sdboyer/hypercase/archive"
)

// A Model is one revision of a corpus root.
type Model struct {
	// Rev is the revision: the name it was given by, and its commit, or
	// the working tree, whose Commit is "".
	Rev Rev `json:"rev"`
	// Root is the corpus root, as a slash path from the top of the
	// repository.
	Root string `json:"root"`
	// RegistryVersion is the newest version of the revision's registries.
	RegistryVersion int `json:"registryVersion"`
	// Problems are the problems with the corpus that the report's loader
	// found, in its order.
	Problems []Problem `json:"problems"`
	// Packages are the packages whose registries record the corpus root,
	// by directory.
	Packages []Package `json:"packages"`
	// CrossChecks are the cross-checks the registries list, by package, then by
	// name, then those hypercase has built in, by name, each with what the
	// committed hypercases say of it.
	CrossChecks []CrossCheck `json:"crossChecks"`
	Flaws       []Flaw       `json:"flaws"` // by name
	// Types are the nodes of the type graph, by depth, then ID.
	Types []Type `json:"types"`
	// Tests are every suite and morphism the registries list, and every
	// test a hypercase or a gap names that none lists, by name.
	Tests []Test `json:"tests"`
	// Corpora are the corpora the registries declare, by directory, each
	// with its matrix.
	Corpora []Corpus `json:"corpora"`
	// Archives are the archives of the corpora, by path, each with its
	// sections, which hypercases' files, inputs and ranges name.
	Archives []Archive `json:"archives"`
	// Matrix is the corpora's base cases, derived from the rest of the
	// model by NewMatrix.
	Matrix *Matrix `json:"matrix"`
	// Changes are what changed since a base revision, for a view asked to
	// compare two, and nil for one that isn't.
	Changes *Changes `json:"changes,omitempty"`
	// Todo is what a person has to do about the revision, or about the
	// change since the base, which a page shows a switch away from its
	// matrix, derived from the rest of the model by AddTodo.
	Todo *Todo `json:"todo"`
}

// A Rev is a revision: the name it was given by, and its commit and the
// commit's subject, or "" for each for the working tree. A page names a
// revision by its name and its subject, which say what it is, and gives
// its commit only beside them.
type Rev struct {
	Name    string `json:"name"`
	Commit  string `json:"commit"`
	Subject string `json:"subject"`
}

// A Problem is one the report's loader found: where, as a file, then the
// section and line in it, from the top of the repository, or "" for the
// corpus root as a whole; and what it is. Hypercase is the address of the hypercase
// a gap marks that ran nothing (Hypercase.Misplaced), where that is the
// problem, and otherwise "".
type Problem struct {
	Where     string `json:"where"`
	Msg       string `json:"msg"`
	Hypercase string `json:"hypercase,omitempty"`
}

// Text is text that may link to issues, through the project's link
// patterns: a run of segments, each plain or linked. It is nil for no text.
type Text []Segment

// A Segment is a piece of text, and the URL it links to, or "".
type Segment struct {
	Text string `json:"text"`
	URL  string `json:"url,omitempty"`
}

// A Package is a harness with a registry under the corpus root.
type Package struct {
	// Dir is the package's directory, and Registry its registry's path,
	// each from the top of the repository.
	Dir      string `json:"dir"`
	Registry string `json:"registry"`
	// RegistryVersion is the registry's version.
	RegistryVersion int `json:"registryVersion"`
	// RootPackage records that the package runs the root-package check,
	// Codes that its project supplies Codes, and Positions that it
	// supplies Positions.
	RootPackage bool `json:"rootPackage"`
	Codes       bool `json:"codes"`
	Positions   bool `json:"positions"`
	// Checks are the corpus checks the registry lists, by name.
	Checks []Check `json:"checks"`
}

// A Check is a corpus check, with its committed findings, or nil where the
// loader can't read them, which Problems say.
type Check struct {
	Name        string   `json:"name"`
	Description Text     `json:"description"`
	Findings    []string `json:"findings"`
	Read        bool     `json:"read"`
}

// A CrossCheck is a cross-check: one a registry lists, two or more tests,
// by name or by pattern, whose hypercases of each input commit the same files; or
// one hypercase has built in, for each test name that two or more languages
// run over a corpus, since a test of one name is one test, so on each variant
// its hypercases in every language that runs it commit the same files. Its groups'
// standings are computed from the committed files, as the run computes
// them, and not read from the cross-check's findings.
type CrossCheck struct {
	// Name is a registered cross-check's name, and a built-in one's its
	// tests' name. Description is a registered one's, and nil for a
	// built-in one.
	Name        string `json:"name"`
	Description Text   `json:"description"`
	// Package is the directory of the package that owns it, or "" for a
	// built-in one, which no package owns.
	Package string `json:"package"`
	// BuiltIn records that hypercase has it built in, as langs.Compare
	// compares, which the root-package check enforces.
	BuiltIn bool `json:"builtIn"`
	// Tests are its tests as it gives them, by name or by pattern, in the
	// order it declares them, and a built-in one's, in each language that
	// runs them, in the order of their owners' registries.
	Tests []string `json:"tests"`
	// Files are the files it compares, by path under out/<test>/, sorted.
	// It compares every file of a hypercase where it lists none, as a built-in
	// one does, a file morphism's product among them.
	Files []string `json:"files"`
	// Groups are the groups of tests it pairs, as crosscheck.Pairs gives
	// them, each with the standings of its inputs; a built-in one has one,
	// of its tests.
	Groups []CrossCheckGroup `json:"groups"`
}

// A CrossCheckGroup is one group of tests a cross-check pairs.
type CrossCheckGroup struct {
	// Tests are the group's tests, in the order of the cross-check's.
	Tests []string `json:"tests"`
	// Inputs are the inputs that some test of the group has a hypercase of, in
	// the order of the corpora's rows, by the first test's input, each with
	// its standing.
	Inputs []CrossCheckInput `json:"inputs"`
}

// A CrossCheckInput is one input's standing under a cross-check: the
// standing of the group's tests' hypercases of the input, or, for a built-in
// cross-check over a perturbation's variants, of each test's hypercase of the
// variant its language's perturbation of one name makes.
type CrossCheckInput struct {
	// Inputs are the input of each test's hypercase, as Row.Input gives it, in
	// the order of the group's tests: the same input for every test but for
	// a built-in cross-check over a perturbation's variants, whose inputs
	// are each language's variant.
	Inputs []string `json:"inputs"`
	// Standing is "agrees", where every test of the group has a hypercase of
	// the input and the hypercases commit the same files; "differs", where
	// every test has a hypercase and some file is not the same in all of them,
	// or, for a built-in cross-check, where some file is not the same in
	// all the hypercases there are; "unpaired", where some tests have a hypercase
	// and others have none, and, for a built-in cross-check, the hypercases
	// there are commit the same files; or, for a built-in cross-check,
	// "exempt", where gaps leave fewer than two hypercases to compare. A
	// built-in cross-check leaves out each hypercase a gap marks, or whose
	// variant a gap marks, which says that language's files are wrong, and
	// gives the standing of the hypercases no gap marks.
	Standing string `json:"standing"`
	// Detail is the files that differ, by path under out/<test>/, for an
	// input that differs; the tests with no hypercase, for one that is
	// unpaired; and the tests whose hypercase a gap marks, or whose hypercase's
	// variant, for one that is exempt. It is empty for one that agrees.
	Detail []string `json:"detail"`
	// Product is the files of a file morphism's product that differ, by
	// path under via/<test>/, for an input of a built-in cross-check that
	// differs, and empty otherwise.
	Product []string `json:"product"`
	// Unwritten is the tests with no hypercase, whose language's update hasn't
	// written one, for an input of a built-in cross-check that differs
	// among the hypercases there are, and empty otherwise.
	Unwritten []string `json:"unwritten"`
	// Marked is the tests whose hypercase a gap marks, or whose hypercase's variant,
	// which the comparison leaves out, for an input of a built-in
	// cross-check that isn't exempt, and empty otherwise.
	Marked []string `json:"marked"`
	// ByVariant is the tests, of those a gap marks, in Detail or Marked,
	// whose hypercase's variant a gap marks, a perturbation's variant, and no
	// gap marks the hypercase.
	ByVariant []string `json:"byVariant"`
}

// A Flaw is a registered flaw, and the packages that register it. No
// package owns a flaw.
type Flaw struct {
	Name        string   `json:"name"`
	Description Text     `json:"description"`
	Packages    []string `json:"packages"`
}

// A Type is a node of the type graph: a format's type, a stage some
// morphism reaches or some test consumes, or the raw input view of a suite's
// corpus, with its type in each language that names the project gives
// relate to it.
type Type struct {
	// ID names the node: raw:<corpus> for a raw input view, raw for the
	// raw input view of other than one corpus, and otherwise the language
	// and the full path of its type in the first of its languages, by
	// name, as go:example.com/sheet.Sheet.
	ID string `json:"id"`
	// Types are its type in each language, by language.
	Types []LangType `json:"types"`
	// Corpus is the corpus directory of a format or a raw input view,
	// or "" for a stage.
	Corpus string `json:"corpus"`
	Raw    bool   `json:"raw"`
	// Description is a format's.
	Description Text `json:"description"`
	// Depth is the most morphisms any chain of morphisms takes to reach
	// the node from a node no morphism reaches, which orders tests by
	// where they sit. A chain that comes back to a node it passed through
	// stops there, so on a cycle of morphisms, which a run refuses but a
	// registry can record, depths are those of a walk from each node in
	// turn, by ID, and a morphism on the cycle can go to a lesser depth.
	Depth int `json:"depth"`
	// Packages are those that register a format, by directory. No
	// package owns a type.
	Packages []string `json:"packages"`
}

// A LangType is a type node's type in one language: the type as the
// language writes it, and its full path.
type LangType struct {
	Lang     string `json:"lang"`
	Spelling string `json:"spelling"`
	Path     string `json:"path"`
}

// Kinds of test.
const (
	Morphism = "morphism"
	Suite    = "suite"
)

// A Test is a suite or a morphism, as the registries declare it, with what
// its hypercases reach. Wherever the model names a test, a morphism among them,
// it writes the test's Name.
type Test struct {
	// Name is the test as an archive and an address write it: its name,
	// then / and the language of the hypercase that runs it, as
	// evaluate/go. ID is the test as the loader built it, which the view
	// builds sections' names and addresses from.
	Name string         `json:"name"`
	ID   archive.TestID `json:"-"`
	// Lang is the language of the hypercase that runs it, which a page
	// names a morphism of the test's language with.
	Lang string `json:"lang"`
	// Kind is Morphism or Suite, or "" for a test no registry lists, which
	// a hypercase or a gap names.
	Kind        string `json:"kind"`
	Description Text   `json:"description"`
	// Owner is the directory of the package that owns the test, or "" where
	// none does: a morphism that packages only use, or a test no registry
	// lists. Users are the packages that only use a morphism, in their
	// order. A morphism they only use runs over every user's Corpora,
	// with every user's Paths, and the rest of its declaration is the
	// first user's registry's. Registries is the owner's registry, or none.
	Owner      string   `json:"owner"`
	Users      []string `json:"users"`
	Registries []string `json:"registries"`
	// Consumes is the type node a suite consumes, and From and To the type
	// nodes a morphism goes between, each a Type's ID.
	Consumes string `json:"consumes,omitempty"`
	From     string `json:"from,omitempty"`
	To       string `json:"to,omitempty"`
	// File records a file morphism, whose product is committed under
	// ProductDir, via/<morphism>/.
	File       bool   `json:"file"`
	ProductDir string `json:"productDir,omitempty"`
	// Corpora are the corpus directories the test runs over, or, for a
	// test no registry lists, which runs over none, those its hypercases and
	// gaps name.
	Corpora []string `json:"corpora"`
	// Paths are the morphisms the test's input passes through from each of
	// its corpora, nearest the test first, or nil for a test no registry
	// lists.
	Paths []Path `json:"paths"`
	// Probe records whether a suite has a probe, or is nil where no
	// registry says: for a morphism, which has none, and for a test no
	// registry lists.
	Probe *bool `json:"probe"`
	// Outputs are the test's output declarations, and ProductFiles a
	// file morphism's product's, each by its path under
	// via/<morphism>/.
	Outputs      []Output    `json:"outputs"`
	ProductFiles []Output    `json:"productFiles"`
	Classifier   *Classifier `json:"classifier"`
	// EndStates are every outcome the test's hypercases could reach, and
	// every one they do reach, each with how many hypercases reach it.
	EndStates []EndState `json:"endStates"`
}

// testIDs returns the tests of the models, by Name.
func testIDs(models ...*Model) map[string]archive.TestID {
	ids := map[string]archive.TestID{}
	for _, m := range models {
		for _, c := range m.Tests {
			ids[c.Name] = c.ID
		}
	}
	return ids
}

// NoProbe reports whether a registry declares the test and says it has no
// probe: a morphism, or a suite whose registry records none. No
// hypercase of such a test is skipped, so the run runs it on a hypercase whose
// outcome says skipped, and fails that outcome.
func (c Test) NoProbe() bool {
	return c.Kind == Morphism || c.Kind == Suite && c.Probe != nil && !*c.Probe
}

// A Path is the morphisms a test's input passes through from one corpus,
// nearest the test first.
type Path struct {
	Corpus    string   `json:"corpus"`
	Morphisms []string `json:"morphisms"`
}

// An Output is an output declaration: its pattern, its description, and
// what its Inputs states, one of the registry's func, positions, all and
// none.
type Output struct {
	Pattern     string `json:"pattern"`
	Description Text   `json:"description"`
	Inputs      string `json:"inputs"`
}

// A Classifier is a suite's classifier.
type Classifier struct {
	Name        string `json:"name"`
	Description Text   `json:"description"`
}

// The bases of an end state: what says a test's hypercases can reach it.
const (
	// Possible is a state the registries say a hypercase can reach: passed,
	// failed and panicked always; stopped at each morphism on its paths;
	// skipped for a suite whose registry records a probe.
	Possible = "possible"
	// Reached is a state known only because some hypercase reaches it: the
	// codes of an error a hypercase wrote, since no registry lists the codes a
	// test's errors can have.
	Reached = "reached"
	// Unpredicted is a state some hypercase reaches though the registries say
	// none can: codes where the test declares no error.txt, or where the
	// project supplies no Codes; stopped at a morphism on none of its
	// paths; skipped in a morphism's test or in a suite's whose registry
	// records that it has no probe.
	Unpredicted = "unpredicted"
)

// An EndState is one outcome a test's hypercases can reach.
type EndState struct {
	// State is an outcome's state, the test's verdict. Codes are the codes
	// of the error a passed or a failed hypercase wrote, where the state is that
	// set of codes', and Morphism a stopped hypercase's morphism. Each hypercase
	// reaches one end state.
	State    string   `json:"state"`
	Codes    []string `json:"codes,omitempty"`
	Morphism string   `json:"morphism,omitempty"`
	// Basis is Possible, Reached or Unpredicted.
	Basis string `json:"basis"`
	// Hypercases is how many of the test's hypercases reach the state.
	Hypercases int `json:"hypercases"`
}

// A Corpus is one corpus directory, with its matrix.
type Corpus struct {
	Name string `json:"name"`
	// Type is its type node's ID.
	Type          string         `json:"type"`
	Description   Text           `json:"description"`
	Perturbations []Perturbation `json:"perturbations"` // its format's, by name, then language
	// VariantPairs are how the variants of each of its archives' bases,
	// that a perturbation of one name makes in each language that lists it
	// for the corpus's type, compare, by archive, then perturbation name.
	VariantPairs []VariantPair `json:"variantPairs"`
	// Tests are its matrix's tests: its morphisms, then its suites, each
	// by the depth of the type it consumes, then by name; then the tests
	// no registry lists, by name.
	Tests []string `json:"tests"`
	// Rows are its inputs: by archive, then the base, then its hand-written
	// variants by name, then its perturbations' variants by perturbation
	// name, then language.
	Rows []Row `json:"rows"`
}

// A VariantPair is how the variants that a perturbation of one name makes
// of one archive's base, in each language that lists it for the corpus's
// type, compare: their in/ trees and their delete and declined sections,
// which hypercase's built-in cross-check compares, as langs.Compare does,
// since a perturbation of one name makes the same variant in every
// language. The root-package check fails a normal run where they differ.
// A pair of no variant written is none.
type VariantPair struct {
	// Inputs are each language's variant, as Variant.Input gives it, in
	// the order of the registries that list its perturbation.
	Inputs []string `json:"inputs"`
	// Standing is "agrees", where every language's update has written its
	// variant and the variants are alike; "differs", where some section
	// is not the same in all the variants written; "unpaired", where
	// some are written and others aren't, and those written are alike; or
	// "exempt", where gaps leave fewer than two variants to compare. A pair
	// leaves out each variant a gap marks, which says that language's
	// variant is wrong, and gives the standing of the variants no gap
	// marks.
	Standing string `json:"standing"`
	// Detail is the sections that differ, by name under
	// perturbation/<name>/<lang>/, in/<path>, delete or declined, for a
	// pair that differs; the variants not written, for one that is
	// unpaired; and the variants a gap marks, for one that is exempt. It is
	// empty for one that agrees.
	Detail []string `json:"detail"`
	// Unwritten is the variants not written, for a pair that differs among
	// those written, and empty otherwise.
	Unwritten []string `json:"unwritten"`
	// Marked is the variants a gap marks, which the pair leaves out, for a
	// pair that isn't exempt, and empty otherwise.
	Marked []string `json:"marked"`
}

// A Perturbation is one of a format's perturbations, as the
// registries of one language list it. Lang is that language, the
// hypercase's that makes its variants, perturbation/<name>/<lang>/. The
// page finds the perturbation of a variant by its Name and Lang.
type Perturbation struct {
	Name        string   `json:"name"`
	Lang        string   `json:"lang"`
	Description Text     `json:"description"`
	Gives       []string `json:"gives"`
	Keeps       []string `json:"keeps"`
	Probe       bool     `json:"probe"`
	// Owner is the directory of the package that owns it, or "".
	Owner string `json:"owner"`
}

// Kinds of input.
const (
	Base                = "base"
	HandVariant         = "variant"
	PerturbationVariant = "perturbation"
)

// A Row is one input.
type Row struct {
	// Input is its name, as subtests and the report give it, and ID the
	// address it writes out, as the loader built it, which the view reads
	// the input's corpus, archive and variant from.
	Input string              `json:"input"`
	ID    archive.HypercaseID `json:"-"`
	// Archive is its archive's path, and Prefix the prefix of its sections
	// there: "" for the base, variant/<name>/ or
	// perturbation/<name>/<lang>/.
	Archive string `json:"archive"`
	Prefix  string `json:"prefix"`
	// Kind is Base, HandVariant or PerturbationVariant, and Name a variant's
	// name.
	Kind        string   `json:"kind"`
	Name        string   `json:"name,omitempty"`
	Description Text     `json:"description"`
	Flaws       []Stated `json:"flaws"`
	// Gap is the text of the gap that marks a perturbation's variant
	// itself, and nil for an input no gap marks. GapClosed records that
	// the perturbation's variants in the other languages that commit
	// sections and that no gap marks, of one at least, are the same as
	// it: a gap that is closed, which the root-package check fails until
	// the gap is removed. GapUnrecorded records that the archive has
	// none of the variant's in/, delete and declined sections, so the
	// update writes the variant as though no gap marked it. A gap that is
	// neither is a known gap.
	Gap           Text        `json:"gap,omitempty"`
	GapClosed     bool        `json:"gapClosed,omitempty"`
	GapUnrecorded bool        `json:"gapUnrecorded,omitempty"`
	Hypercases    []Hypercase `json:"hypercases"` // in the corpus's order of tests
	// Stages are the stages of its hypercases' paths, as AddStages makes them.
	Stages []Stage `json:"stages"`
}

// A Stated flaw is one an input states: by its own flaws section, where
// How is "", or, for a perturbation's variant, given or kept.
type Stated struct {
	Name string `json:"name"`
	How  string `json:"how,omitempty"`
}

// A Hypercase is one that exists, or that a gap marks.
type Hypercase struct {
	// Test is its test's Name, and TestID the test as the loader built
	// it.
	Test   string         `json:"test"`
	TestID archive.TestID `json:"-"`
	// Present says the hypercase exists: its outcome file does.
	Present bool `json:"present"`
	// Outcome is its outcome file on one line, its lines joined by "; ";
	// State, Codes, Reads and Detail are as the outcome's parser gives
	// them: the test's verdict, the codes of the error the hypercase wrote, the
	// flaws its input states that its test read, and the state's detail.
	Outcome string   `json:"outcome"`
	State   string   `json:"state"`
	Codes   []string `json:"codes"`
	Reads   []string `json:"reads"`
	Detail  string   `json:"detail"`
	// Gap is the text of the gap that marks the hypercase, and KnownGap
	// records that it marks one that exists and ran, which the run doesn't
	// fail as committed: a known gap. Misplaced records
	// that it marks one that ran nothing: one the probe skipped, or where
	// the input stopped. A gap marks a hypercase whose test fails, so the
	// run refuses such a gap, and it is a problem with the archive, not
	// a known gap, which Model.Problems names.
	Gap       Text `json:"gap"`
	KnownGap  bool `json:"knownGap"`
	Misplaced bool `json:"misplaced,omitempty"`
	// Shared records that the gap is a variant/* gap of the
	// base's, which marks the hypercase of a hand-written variant whose
	// committed failure file is the base's hypercase's.
	Shared bool `json:"shared,omitempty"`
	// Closed records that a gap marks a hypercase whose test passed: a
	// gap that is closed, which the run fails until the gap is removed.
	Closed bool `json:"closed,omitempty"`
	// Fails records that the run fails the hypercase as it is committed: its
	// outcome says failed or panicked, the test's own verdict, and no gap
	// marks it; it says skipped under a test with no probe
	// (Test.NoProbe), which the run runs, whether or not a gap marks
	// it; or a gap marks it and it says passed, a gap that is
	// closed, until the gap is removed.
	Fails bool `json:"fails"`
	// Files are its files under out/<test>/, less outcome and, for a hypercase
	// that ran, inputs, which a hypercase that didn't run has none of, and
	// Product a file morphism's product's under via/<test>/, each by
	// path.
	// A known gap's failure file, its test's failure text, is among
	// Files.
	Files   []string `json:"files"`
	Product []string `json:"product"`
	// Inputs is its inputs file, where it has one that parses: the
	// reverse map of each of its files, by path.
	Inputs []Map `json:"inputs"`
	// Address names the hypercase as a page's link does: its row's input, then
	// #, then its test, as sheet/twice/variant/cycle#resolve/go.
	Address string `json:"address"`
	// Paths are its paths, each the IDs of its row's stages its input
	// passes on the way to its test's outputs: the input, the variant,
	// each morphism's, the test's. A test has one path from a corpus, but
	// for a test that records none, which has one with no morphisms.
	Paths [][]string `json:"paths"`
	// Neighbours are the addresses of the nearest hypercases a page opens above
	// it, below it, before it and after it in the matrix, or, given
	// Changes, the nearest that changed, as Navigate finds them, each ""
	// where there is none; nil where Navigate didn't find them.
	Neighbours []string `json:"neighbours"`
}

// A Map is one file's reverse map: the input lines it comes from.
type Map struct {
	// Path is the file's path under out/<test>/, or a product's file as
	// via/<test>/<path>, as the inputs file names it.
	Path string `json:"path"`
	// All records that it depends on all of its hypercase's inputs.
	All    bool    `json:"all"`
	Ranges []Range `json:"ranges"`
}

// A Range is lines of one section of the hypercase's archive: Start and End,
// from 1, End included, or both 0 for the whole section. Bad says why the
// view shows no lines of it, where it names a section the archive doesn't
// hold, or lines its section doesn't, as a problem says too.
type Range struct {
	Section string `json:"section"`
	Start   int    `json:"start"`
	End     int    `json:"end"`
	Bad     string `json:"bad,omitempty"`
}

// An Archive is one archive, by its path from the top of the repository,
// with its corpus, its name and its sections, in their order.
type Archive struct {
	Path     string    `json:"path"`
	Corpus   string    `json:"corpus"`
	Name     string    `json:"name"`
	Sections []Section `json:"sections"`
}

// A Section is one section of an archive. Data is its bytes, or, where
// they aren't UTF-8, which a JSON string can't hold, their base64, and
// Base64 records that it is. Dropped records that the loader leaves the
// section out of every input and hypercase, as a problem says.
type Section struct {
	Name    string `json:"name"`
	Data    string `json:"data"`
	Base64  bool   `json:"base64,omitempty"`
	Dropped bool   `json:"dropped,omitempty"`
}

// JSON returns the model as indented JSON, ending with a newline, with no
// character escaped for HTML: what hypercase view --json writes.
func (m *Model) JSON() []byte {
	var b bytes.Buffer
	enc := json.NewEncoder(&b)
	enc.SetEscapeHTML(false)
	enc.SetIndent("", "  ")
	if err := enc.Encode(m); err != nil {
		panic(err) // a Model always encodes
	}
	return b.Bytes()
}
