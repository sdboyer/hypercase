// Package view holds the model of hypercase view: one revision of a corpus
// root, as its registries and archives commit it, in a form that any page
// or tool can read without the report's loader. The report package builds
// a Model, and package page renders one as a static page; a Model's JSON
// is the whole of what the page reads, but the highlighting of its
// sections, which package page derives from it.
//
// Every field is derived from registries and cells: one revision's, and,
// for Changes, a base revision's as well. Nothing in a Model is written by
// hand, and nothing in it depends on map iteration order, so one revision
// gives one Model, and one Model gives the same bytes.
package view

import (
	"bytes"
	"encoding/json"
)

// A Model is one revision of a corpus root.
type Model struct {
	// Rev is the revision: the name it was given by, and its commit, or
	// the working tree, whose Commit is "".
	Rev Rev `json:"rev"`
	// Root is the corpus root, as a slash path from the top of the
	// repository.
	Root string `json:"root"`
	// Format is the newest format of the revision's registries. Outcomes,
	// Paths and Ranges record what registries of that format record:
	// cells' outcome files, each column's path of lifts from each corpus,
	// and cells' inputs files. Before outcome files, every cell's state is
	// unknown; before paths, no column has any; before inputs files, no
	// cell has ranges.
	Format   int  `json:"format"`
	Outcomes bool `json:"outcomes"`
	Paths    bool `json:"paths"`
	Ranges   bool `json:"ranges"`
	// Problems are what the report's loader found that it can't show as it
	// is, in the loader's order.
	Problems []Problem `json:"problems"`
	// Packages are the packages whose registries record the corpus root,
	// by directory.
	Packages   []Package  `json:"packages"`
	Properties []Property `json:"properties"` // by name
	// Types are the nodes of the type graph, by depth, then ID.
	Types []Type `json:"types"`
	// Columns are every suite and lift the registries list, and every
	// column a cell or a gaps line names that none lists, by name.
	Columns []Column `json:"columns"`
	// Corpora are the corpora the registries declare, by directory, each
	// with its matrix.
	Corpora []Corpus `json:"corpora"`
	// Archives are the archives of the corpora, by path, each with its
	// sections, which cells' files, cases' inputs and ranges name.
	Archives []Archive `json:"archives"`
	// Matrix is the corpora's hypercases, derived from the rest of the
	// model by NewMatrix.
	Matrix *Matrix `json:"matrix"`
	// Changes are what changed in the hypercases since a base revision,
	// for a view asked to compare two, and nil for one that isn't.
	Changes *Changes `json:"changes,omitempty"`
}

// A Rev is a revision: the name it was given by, and its commit, or "" for
// the working tree.
type Rev struct {
	Name   string `json:"name"`
	Commit string `json:"commit"`
}

// A Problem is one the report's loader found: where, as a file, then the
// section and line in it, from the top of the repository, or "" for the
// corpus root as a whole; and what it is.
type Problem struct {
	Where string `json:"where"`
	Msg   string `json:"msg"`
}

// Text is text that may link to issues, through the project's link
// patterns: a run of segments, each plain or linked. It is nil for no text.
type Text []Segment

// A Segment is a piece of text, and the URL it links to, or "".
type Segment struct {
	Text string `json:"text"`
	URL  string `json:"url,omitempty"`
}

// A Package is one whose registry records the corpus root.
type Package struct {
	// Dir is the package's directory, and Registry its registry's path,
	// each from the top of the repository.
	Dir      string `json:"dir"`
	Registry string `json:"registry"`
	// Format is the registry's format.
	Format int `json:"format"`
	// RootPackage records that the package runs the root-package check,
	// Codes that its project supplies Codes, and Positions that it
	// supplies Positions.
	RootPackage bool `json:"rootPackage"`
	Codes       bool `json:"codes"`
	Positions   bool `json:"positions"`
	// Checks are the corpus checks the registry lists, by name, or, before
	// registry format 9, which lists them, those whose findings files the
	// loader read by name, as a test finds them.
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

// A Property is a registered property, and the packages that register it.
// No package owns a property.
type Property struct {
	Name        string   `json:"name"`
	Description Text     `json:"description"`
	Packages    []string `json:"packages"`
}

// A Type is a node of the type graph: a corpus type, a stage some lift
// reaches or some column consumes, or the raw input view of a suite's
// corpus.
type Type struct {
	// ID names the node: its Go type, or, for a raw input view,
	// raw:<corpus>.
	ID     string `json:"id"`
	GoType string `json:"goType"`
	// Corpus is the corpus directory of a corpus type or a raw input view,
	// or "" for a stage.
	Corpus string `json:"corpus"`
	Raw    bool   `json:"raw"`
	// Description is a corpus type's.
	Description Text `json:"description"`
	// Depth is the most lifts any chain of lifts takes to reach the node
	// from a node no lift reaches, which orders columns by where they sit.
	// A chain that comes back to a node it passed through stops there, so
	// on a cycle of lifts, which a run refuses but a registry can record,
	// depths are those of a walk from each node in turn, by ID, and a lift
	// on the cycle can go to a lesser depth.
	Depth int `json:"depth"`
	// Packages are those that register a corpus type, by directory. No
	// package owns a type.
	Packages []string `json:"packages"`
}

// Kinds of column.
const (
	Lift  = "lift"
	Suite = "suite"
)

// A Column is a suite or a lift, as the registries declare it, with what
// its cells reach.
type Column struct {
	Name string `json:"name"`
	// Kind is Lift or Suite, or "" for a column no registry lists, which a
	// cell or a gaps line names.
	Kind        string `json:"kind"`
	Description Text   `json:"description"`
	// Owner is the directory of the package that owns the column, or ""
	// where none does: a lift that packages only use, or a column no
	// registry lists. Users are the packages that only use a lift. A lift
	// they only use runs over every user's Corpora, with every user's
	// Paths, and the rest of its declaration is the first user's registry's,
	// by path.
	Owner string   `json:"owner"`
	Users []string `json:"users"`
	// Conflict records that more than one package claims the column,
	// whose Registries are then theirs; the model then shows none of its
	// declarations, as the report doesn't.
	Conflict   bool     `json:"conflict"`
	Registries []string `json:"registries"`
	// Consumes is the type node a suite consumes, and From and To the type
	// nodes a lift goes between, each a Type's ID.
	Consumes string `json:"consumes,omitempty"`
	From     string `json:"from,omitempty"`
	To       string `json:"to,omitempty"`
	// GoType is the Go type a suite consumes, or a lift's input and product
	// as input -> product.
	GoType string `json:"goType"`
	// Bytes records a bytes lift, whose product is committed under
	// via/<lift>/.
	Bytes bool `json:"bytes"`
	// Corpora are the corpus directories the column runs over, or, for a
	// column no registry lists, which runs over none, those its cells and
	// gaps lines name.
	Corpora []string `json:"corpora"`
	// Paths are the lifts the column's input passes through from each of
	// its corpora, nearest the column first, or nil before registry format
	// 7, which records them.
	Paths   []Path   `json:"paths"`
	Rejects []string `json:"rejects"`
	// Probe records whether a suite has a probe, or is nil where no
	// registry says: for a suite before registry format 10, which records
	// it, for a lift, which has none, and for a column no registry
	// declares alone.
	Probe *bool `json:"probe"`
	// Outputs are the column's output declarations, and ProductFiles a
	// bytes lift's product's, each by its path under via/<lift>/.
	Outputs      []Output    `json:"outputs"`
	ProductFiles []Output    `json:"productFiles"`
	Classifier   *Classifier `json:"classifier"`
	// EndStates are every outcome the column's cells could reach, and
	// every one they do reach, each with how many cells reach it.
	EndStates []EndState `json:"endStates"`
}

// NoProbe reports whether a registry declares the column alone and says
// it has no probe: a lift, or a suite of a registry from format 10 on that
// records none. No case of such a column is skipped, so the run runs it
// on a case whose outcome says skipped, and fails that outcome.
func (c Column) NoProbe() bool {
	return !c.Conflict && (c.Kind == Lift || c.Kind == Suite && c.Probe != nil && !*c.Probe)
}

// A Path is the lifts a column's input passes through from one corpus,
// nearest the column first.
type Path struct {
	Corpus string   `json:"corpus"`
	Lifts  []string `json:"lifts"`
}

// An Output is an output declaration: its pattern, its description, and
// what its Inputs states, one of the registry's func, positions, all and
// none, or "" before registry format 8, which records it.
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

// The bases of an end state: what says a column's cells can reach it.
const (
	// Possible is a state the registries say a cell can reach: accepted
	// and panicked always; rejected for a column that declares error.txt;
	// stopped at each lift on its paths; skipped for a suite whose registry
	// records a probe.
	Possible = "possible"
	// Unrecorded is a state the registries don't say whether a cell can
	// reach: skipped, for a suite whose registry doesn't record whether it
	// has a probe, before registry format 10.
	Unrecorded = "unrecorded"
	// Reached is a state known only because some cell reaches it: a
	// rejected cell's code, since no registry lists the codes a column can
	// give.
	Reached = "reached"
	// Unpredicted is a state some cell reaches though the registries say
	// none can: rejected with no error.txt declared, rejected with codes
	// where the project supplies none, stopped at a lift on none of its
	// paths, skipped in a lift's column or, from registry format 10, in a
	// suite's whose registry records that it has no probe.
	Unpredicted = "unpredicted"
)

// An EndState is one outcome a column's cells can reach.
type EndState struct {
	// State is an outcome's state, or unknown for the cells of a revision
	// from before outcome files. Codes are a rejected cell's codes, where
	// the state is that set of codes', and Lift a stopped cell's lift. Each
	// cell reaches one end state.
	State string   `json:"state"`
	Codes []string `json:"codes,omitempty"`
	Lift  string   `json:"lift,omitempty"`
	// NoCode marks the state of rejected cells with no code, where the
	// project supplies Codes, and so others carry codes.
	NoCode bool `json:"noCode,omitempty"`
	// Basis is Possible, Unrecorded, Reached or Unpredicted.
	Basis string `json:"basis"`
	// Cells is how many of the column's cells reach the state.
	Cells int `json:"cells"`
}

// A Corpus is one corpus directory, with its matrix.
type Corpus struct {
	Name string `json:"name"`
	// Type is its type node's ID.
	Type          string         `json:"type"`
	Description   Text           `json:"description"`
	Perturbations []Perturbation `json:"perturbations"` // its corpus type's, by name
	// Columns are its matrix's columns: its lifts, then its suites, each
	// by the depth of the type it consumes, then by name; then the columns
	// no registry lists, by name.
	Columns []string `json:"columns"`
	// Rows are its cases: by archive, then the base, then its hand-written
	// variants by name, then its perturbations' variants by perturbation name.
	Rows []Row `json:"rows"`
}

// A Perturbation is one of a corpus type's perturbations.
type Perturbation struct {
	Name        string   `json:"name"`
	Description Text     `json:"description"`
	Gives       []string `json:"gives"`
	Keeps       []string `json:"keeps"`
	Probe       bool     `json:"probe"`
	// Owner is the directory of the package that owns it, or "".
	Owner string `json:"owner"`
}

// Kinds of case.
const (
	Base                = "base"
	HandVariant         = "variant"
	PerturbationVariant = "perturbation"
)

// A Row is one case.
type Row struct {
	// Case is its name, as subtests and the report give it.
	Case string `json:"case"`
	// Archive is its archive's path, and Prefix the prefix of its sections
	// there: "" for the base, variant/<name>/ or perturbation/<name>/.
	Archive string `json:"archive"`
	Prefix  string `json:"prefix"`
	// Kind is Base, HandVariant or PerturbationVariant, and Name a variant's
	// name.
	Kind        string   `json:"kind"`
	Name        string   `json:"name,omitempty"`
	Description Text     `json:"description"`
	Properties  []Stated `json:"properties"`
	Cells       []Cell   `json:"cells"` // in the corpus's column order
}

// A Stated property is one a case states: by its own properties section,
// where How is "", or, for a perturbation's variant, given or kept.
type Stated struct {
	Name string `json:"name"`
	How  string `json:"how,omitempty"`
}

// A Cell is one that exists, or that a gaps line marks.
type Cell struct {
	Column string `json:"column"`
	// Present says the cell exists: its outcome file does, or, before
	// outcome files, its case runs under its column.
	Present bool `json:"present"`
	// Outcome is its outcome file, less its newline; State, Codes and
	// Detail are as the outcome's parser gives them. Before outcome files,
	// each is unknown.
	Outcome string   `json:"outcome"`
	State   string   `json:"state"`
	Codes   []string `json:"codes"`
	Detail  string   `json:"detail"`
	// Gap is the text of the gaps line that marks the cell, and Frozen
	// records that it marks one that exists.
	Gap    Text `json:"gap"`
	Frozen bool `json:"frozen"`
	// Expected are the properties the case states that the column
	// rejects: the cell is expected to err exactly when there are any.
	// Unmet records that its outcome says otherwise, or says skipped in a
	// column with no probe (Column.NoProbe), as the run's
	// expected-error check would: rejected with none, or accepted with
	// some. A panic is never an expected error, and its state says so.
	// A column no registry alone declares expects nothing, and the run
	// checks no cell a gaps line marks, so neither's cells are unmet.
	Expected []string `json:"expected"`
	Unmet    bool     `json:"unmet"`
	// Files are its files under out/<column>/, less outcome and, for a
	// cell that ran, inputs, which a cell that didn't run has none of, and
	// Product a bytes lift's product's under via/<column>/, each by path.
	Files   []string `json:"files"`
	Product []string `json:"product"`
	// Inputs is its inputs file, where it has one that parses: the
	// reverse map of each of its files, by path.
	Inputs []Map `json:"inputs"`
}

// A Map is one file's reverse map: the input lines it comes from.
type Map struct {
	// Path is the file's path under out/<column>/, or a product's file as
	// via/<column>/<path>.
	Path string `json:"path"`
	// All records that it depends on all of its cell's inputs.
	All    bool    `json:"all"`
	Ranges []Range `json:"ranges"`
}

// A Range is lines of one section of the cell's archive: Start and End,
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
// section out of every case and cell, as a problem says.
type Section struct {
	Name    string `json:"name"`
	Data    string `json:"data"`
	Base64  bool   `json:"base64,omitempty"`
	Dropped bool   `json:"dropped,omitempty"`
}

// JSON returns the model as indented JSON, ending with a newline, with no
// character escaped for HTML: what hypercase view -json writes.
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
