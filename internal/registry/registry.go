// Package registry reads and writes a package's registry,
// testdata/hypercase.json in the package's directory: everything the
// package registers with hypercase, each with its description. Tools read a
// registry instead of parsing Go.
//
// The package doesn't import testing, so a command reads registries the
// same way a test does.
package registry

import (
	"bytes"
	"cmp"
	"encoding/json"
	"errors"
	"fmt"
	"io/fs"
	"os"
	"path"
	"path/filepath"
	"slices"
	"strings"
)

// Format is the version of what a registry holds. It changes on any change
// to that.
const Format = 11

// Name is a registry's file name, in its package's testdata/ directory.
const Name = "hypercase.json"

// A Registry is what one package registers.
type Registry struct {
	Format int `json:"format"`
	// UpdateVar names the project's update variable, so a tool can print
	// the update command.
	UpdateVar string `json:"updateVar"`
	// CorpusRoot is the package's corpus root, as a slash path relative to
	// the module root: "." for the module root itself.
	CorpusRoot string `json:"corpusRoot"`
	// RootPackage records that the package runs the root-package check for
	// its corpus root.
	RootPackage bool `json:"rootPackage"`
	// Codes records that the project supplies Codes, which gives a
	// rejected cell's outcome its codes.
	Codes bool `json:"codes"`
	// Positions records that the project supplies Positions, which finds
	// where an error points: the ranges of each error.txt whose
	// declaration states FromPositions.
	Positions bool `json:"positions"`
	// IssueLinks are the project's link patterns, which link text naming an
	// issue to the issue.
	IssueLinks []IssueLink `json:"issueLinks"`
	Properties []Property  `json:"properties"`
	Types      []Type      `json:"types"`
	Lifts      []Lift      `json:"lifts"`
	Suites     []Suite     `json:"suites"`
	// Checks are the corpus checks the package registers, sorted by name.
	// In a registry Parse or ParseAny returns, it is nil exactly when the
	// format is before ChecksFormat, which records none: from ChecksFormat
	// on, a package that registers none lists none.
	Checks []Check `json:"checks"`
}

// An IssueLink is one of the project's link patterns: a regular expression,
// and the template of the URL that each match links to.
type IssueLink struct {
	Pattern string `json:"pattern"`
	URL     string `json:"url"`
}

// A Property is a registered property.
type Property struct {
	Name        string `json:"name"`
	Description string `json:"description"`
}

// A Type is a registered corpus type.
type Type struct {
	// Dir is the directory of the type's archives, under the corpus root's
	// testdata/.
	Dir         string `json:"dir"`
	Description string `json:"description"`
	// GoType is the Go type, by its package's import path and its name.
	GoType        string         `json:"goType"`
	Perturbations []Perturbation `json:"perturbations"`
}

// A Perturbation is one of a corpus type's perturbations.
type Perturbation struct {
	Name        string `json:"name"`
	Description string `json:"description"`
	// Gives and Keeps name the properties the perturbation gives and keeps, so
	// a tool computes its variants' properties without running anything.
	Gives []string `json:"gives"`
	Keeps []string `json:"keeps"`
	// Probe records that the perturbation has a probe.
	Probe bool `json:"probe"`
	// Owned records that the package owns the perturbation, and writes and
	// judges its variants' inputs.
	Owned bool `json:"owned"`
}

// VariantProperties returns what a perturbation's variant of a base that
// states base states: what the perturbation gives, then each property it
// keeps that the base states, in the base's order. A perturbation declines a
// base that states a property it neither gives nor keeps: neither lists
// those, and the variant, which isn't made, states nothing.
func VariantProperties(gives, keeps, base []string) (props, neither []string) {
	props = slices.Clone(gives)
	for _, p := range base {
		switch {
		case slices.Contains(keeps, p):
			if !slices.Contains(props, p) {
				props = append(props, p)
			}
		case !slices.Contains(gives, p):
			neither = append(neither, p)
		}
	}
	if len(neither) > 0 {
		return nil, neither
	}
	return props, nil
}

// A Lift is a registered lift, which the package owns or only uses.
type Lift struct {
	Name        string `json:"name"`
	Description string `json:"description"`
	// Input and Product are the Go types the lift goes from and to.
	Input   string `json:"input"`
	Product string `json:"product"`
	// Owned records that the package owns the lift's column.
	Owned bool `json:"owned"`
	// Bytes records a bytes lift: its product is a corpus type's input
	// view, which each case commits under via/<Name>/, beside the lift's
	// cell files under out/<Name>/.
	Bytes bool `json:"bytes"`
	// Corpora are the directories of the corpus types that reach the
	// lift's input, under the corpus root's testdata/.
	Corpora []string `json:"corpora"`
	// Paths are the paths of lifts the lift's input passes through, one
	// from each of Corpora.
	Paths   []Path   `json:"paths"`
	Outputs []Output `json:"outputs"`
	// ProductFiles declares a bytes lift's product's files, by their paths
	// under via/<Name>/. Any other lift's is empty.
	ProductFiles []Output `json:"productFiles"`
	// Rejects names the properties the lift rejects.
	Rejects []string `json:"rejects"`
}

// A Suite is a registered suite.
type Suite struct {
	Name        string `json:"name"`
	Description string `json:"description"`
	// Consumes is the Go type the suite consumes: RawInput for a suite over
	// the raw input view, whose one corpus is the directory its Corpus names.
	Consumes string `json:"consumes"`
	// Corpora are the directories of the corpus types that reach the type
	// the suite consumes, under the corpus root's testdata/.
	Corpora []string `json:"corpora"`
	// Paths are the paths of lifts the suite's input passes through, one
	// from each of Corpora.
	Paths []Path `json:"paths"`
	// Probe records whether the suite has a probe. It is nil in a registry
	// of a format before SuiteProbeFormat, which records none: a reader
	// takes such a suite's probe as unknown, not as absent.
	Probe   *bool    `json:"probe"`
	Outputs []Output `json:"outputs"`
	// Rejects names the properties the suite rejects.
	Rejects []string `json:"rejects"`
	// Classifier is the suite's classifier, which refines its cells'
	// outcomes, or nil.
	Classifier *Classifier `json:"classifier"`
}

// A Path is the path of lifts a column's input passes through from one
// corpus type, the one path the package plans from it, or from a suite's
// Corpus.
type Path struct {
	// Corpus is the corpus type's directory, or the suite's Corpus, under
	// the corpus root's testdata/.
	Corpus string `json:"corpus"`
	// Lifts names the path's lifts, the nearest to the column first: from
	// a sheet to a *sheet.Graph, resolve, then parse. It is empty for a
	// column that consumes the corpus type, and for a suite over its
	// Corpus's raw input views.
	Lifts []string `json:"lifts"`
}

// A Check is a corpus check the package registers.
type Check struct {
	Name        string `json:"name"`
	Description string `json:"description"`
}

// A Classifier is a suite's classifier.
type Classifier struct {
	Name        string `json:"name"`
	Description string `json:"description"`
}

// An Output is one of a column's output declarations.
type Output struct {
	Pattern     string `json:"pattern"`
	Description string `json:"description"`
	// Inputs is what the declaration states its files' ranges come from:
	// InputsFunc, InputsPositions, InputsAll or InputsNone. It is "" in a
	// registry of a format before InputsFormat, which records none.
	Inputs string `json:"inputs"`
}

// What an output declaration's Inputs states, as [Output.Inputs] records
// it.
const (
	// InputsFunc maps each file with a function.
	InputsFunc = "func"
	// InputsPositions takes an error.txt's ranges from where the error
	// points, through the project's Positions.
	InputsPositions = "positions"
	// InputsAll maps each file to the whole input view.
	InputsAll = "all"
	// InputsNone states nothing, which fails the run.
	InputsNone = "none"
)

// BytesLifts returns what the registries say of the columns over each
// corpus, by corpus and then column: whether the column is a bytes lift,
// whose via/<column>/… is part of its cell. A column is one when any of
// their entries for a lift of its name over the corpus, owned or used,
// records a bytes lift. Every other column they record over the corpus, a
// suite or a lift, is none. So registries that disagree on a lift make it
// a bytes lift, and a frozen cell keeps its via/. The root-package check
// fails on each registry that makes them disagree: on the lift's entries
// where the registries of packages with tests differ, and on a registry
// in a package with none by its own failure, since it compares no such
// registry's entries. hypercase strip and the root-package check both
// read the registries through it, so that the check's advice on a frozen
// cell's via/ is what strip does, and while they disagree on a lift, the
// check's advice on a frozen cell's via/ of the lift waits on them.
func BytesLifts(regs []*Registry) map[string]map[string]bool {
	lifts := map[string]map[string]bool{}
	column := func(name string, bytes bool, corpora []string) {
		for _, c := range corpora {
			if lifts[c] == nil {
				lifts[c] = map[string]bool{}
			}
			lifts[c][name] = lifts[c][name] || bytes
		}
	}
	for _, r := range regs {
		for _, s := range r.Suites {
			column(s.Name, false, s.Corpora)
		}
		for _, l := range r.Lifts {
			column(l.Name, l.Bytes, l.Corpora)
		}
	}
	return lifts
}

// Marshal returns the registry's bytes: indented JSON, ending with a
// newline, with every list sorted, so the bytes depend only on what was
// registered. It writes today's format, which records whether each suite
// has a probe: a suite whose Probe is nil is written with a null probe,
// which Parse refuses.
func (r Registry) Marshal() []byte {
	r.Format = Format
	r.IssueLinks = sorted(r.IssueLinks, func(l IssueLink) string { return l.Pattern + "\x00" + l.URL })
	r.Properties = sorted(r.Properties, func(p Property) string { return p.Name })
	types := sorted(r.Types, func(t Type) string { return t.Dir })
	for i, t := range types {
		trs := sorted(t.Perturbations, func(tr Perturbation) string { return tr.Name })
		for j, tr := range trs {
			tr.Gives = sorted(tr.Gives, func(n string) string { return n })
			tr.Keeps = sorted(tr.Keeps, func(n string) string { return n })
			trs[j] = tr
		}
		t.Perturbations = trs
		types[i] = t
	}
	r.Types = types
	lifts := sorted(r.Lifts, func(l Lift) string { return l.Name })
	for i, l := range lifts {
		l.Corpora = sorted(l.Corpora, func(n string) string { return n })
		l.Paths = sortedPaths(l.Paths)
		l.Outputs = sorted(l.Outputs, func(o Output) string { return o.Pattern })
		l.ProductFiles = sorted(l.ProductFiles, func(o Output) string { return o.Pattern })
		l.Rejects = sorted(l.Rejects, func(n string) string { return n })
		lifts[i] = l
	}
	r.Lifts = lifts
	suites := sorted(r.Suites, func(s Suite) string { return s.Name })
	for i, s := range suites {
		s.Corpora = sorted(s.Corpora, func(n string) string { return n })
		s.Paths = sortedPaths(s.Paths)
		s.Outputs = sorted(s.Outputs, func(o Output) string { return o.Pattern })
		s.Rejects = sorted(s.Rejects, func(n string) string { return n })
		suites[i] = s
	}
	r.Suites = suites
	r.Checks = sorted(r.Checks, func(c Check) string { return c.Name })
	var buf bytes.Buffer
	enc := json.NewEncoder(&buf)
	enc.SetEscapeHTML(false)
	enc.SetIndent("", "  ")
	if err := enc.Encode(r); err != nil {
		panic(err) // a Registry always encodes
	}
	return buf.Bytes()
}

// sorted returns a sorted copy of s, never nil, so an empty list is
// written as [].
func sorted[T any](s []T, key func(T) string) []T {
	out := append(make([]T, 0, len(s)), s...)
	slices.SortStableFunc(out, func(a, b T) int { return cmp.Compare(key(a), key(b)) })
	return out
}

// sortedPaths returns a copy of ps sorted by corpus, never nil, with each
// path's lifts in their order, never nil either.
func sortedPaths(ps []Path) []Path {
	out := sorted(ps, func(p Path) string { return p.Corpus })
	for i, p := range out {
		out[i].Lifts = append(make([]string, 0, len(p.Lifts)), p.Lifts...)
	}
	return out
}

// A FormatError is a registry of a format version this package doesn't
// read.
type FormatError struct{ Format int }

func (e *FormatError) Error() string {
	return fmt.Sprintf("it holds format %d, and this hypercase reads format %d", e.Format, Format)
}

// Parse parses a registry. One of another format version is a
// [*FormatError]. So that every reader of today's registries reads the
// columns and paths the update writes, Parse refuses one the update
// couldn't have written: it lists each suite and lift under a name of its
// own, a column runs over each of its corpora once, and its paths are one
// from each, in their order, and name only lifts the registry lists, each
// once, never the column itself, and none for a suite over the raw input
// view; each output declaration records one of the statements of Inputs,
// in a place registration admits it; it lists its corpus checks, an
// empty list for none, each under a name of its own; and it records
// whether each suite has a probe.
func Parse(data []byte) (*Registry, error) {
	var head struct {
		Format int `json:"format"`
	}
	if err := json.Unmarshal(data, &head); err != nil {
		return nil, fmt.Errorf("it is not a registry: %w", err)
	}
	switch {
	case head.Format < 1:
		return nil, errors.New("it is not a registry: it holds no format version")
	case head.Format != Format:
		return nil, &FormatError{Format: head.Format}
	}
	r, err := decode(data)
	if err != nil {
		return nil, err
	}
	if err := r.check(); err != nil {
		return nil, err
	}
	return r, nil
}

// parseChecks are Parse's checks of what a registry holds, each with the
// oldest format whose registries it holds of: from that format on, the
// update couldn't have written a registry the check refuses. Registration
// has refused a second column, or lift, of one name since format 3, and
// planned a column over each corpus once: no test holds that, but main's
// history does, read commit by commit from format 3 on. Format 7 added the
// paths, format 8 the statements of Inputs, format 9 the corpus checks,
// and format 10 each suite's probe.
var parseChecks = []struct {
	format int
	check  func(*Registry) error
}{
	{3, (*Registry).checkNames},
	{3, (*Registry).checkCorpora},
	{7, (*Registry).checkPaths},
	{8, (*Registry).checkInputs},
	{9, (*Registry).checkChecksListed},
	{9, (*Registry).checkCheckNames},
	{10, (*Registry).checkSuiteProbes},
}

// check reports the first of parseChecks that holds of the registry's
// format and refuses it.
func (r *Registry) check() error {
	for _, c := range parseChecks {
		if r.Format < c.format {
			continue
		}
		if err := c.check(r); err != nil {
			return err
		}
	}
	return nil
}

// errorFile is the output file that holds a column's error.
const errorFile = "error.txt"

// checkInputs reports the first output declaration, a suite's, a lift's or
// a product file's, whose Inputs the update couldn't have written: one
// that records none of the four statements, InputsPositions on a pattern
// that isn't error.txt or on a product file, or InputsFunc on an output
// pattern that matches error.txt. Registration refuses each of these.
func (r *Registry) checkInputs() error {
	check := func(kind, name, what string, outs []Output) error {
		for _, o := range outs {
			matches, _ := path.Match(o.Pattern, errorFile)
			switch o.Inputs {
			case InputsAll, InputsNone:
			case InputsFunc:
				if what == "output" && matches {
					return fmt.Errorf("the %s %s declares the %s %s with inputs %q, and the pattern matches %s, where %s's ranges come from Positions or the whole input view, never from a function", kind, name, what, o.Pattern, o.Inputs, errorFile, errorFile)
				}
			case InputsPositions:
				if what != "output" || o.Pattern != errorFile {
					return fmt.Errorf("the %s %s declares the %s %s with inputs %q, where only an output whose pattern is %s takes its ranges from Positions", kind, name, what, o.Pattern, o.Inputs, errorFile)
				}
			default:
				return fmt.Errorf("the %s %s declares the %s %s with inputs %q, where a registry records %q, %q, %q or %q", kind, name, what, o.Pattern, o.Inputs, InputsFunc, InputsPositions, InputsAll, InputsNone)
			}
		}
		return nil
	}
	for _, s := range r.Suites {
		if err := check("suite", s.Name, "output", s.Outputs); err != nil {
			return err
		}
	}
	for _, l := range r.Lifts {
		if err := check("lift", l.Name, "output", l.Outputs); err != nil {
			return err
		}
		if err := check("lift", l.Name, "product file", l.ProductFiles); err != nil {
			return err
		}
	}
	return nil
}

// checkNames reports the first name the registry lists twice among its
// suites and lifts, owned or used: registration refuses a second column,
// or lift, of one name.
func (r *Registry) checkNames() error {
	kinds := map[string]string{} // name → "suite" or "lift"
	check := func(kind, name string) error {
		switch was, ok := kinds[name]; {
		case !ok:
			kinds[name] = kind
			return nil
		case was == kind:
			return fmt.Errorf("the registry lists the %s %s twice, where each suite and lift a package registers, owned or used, has a name of its own", kind, name)
		default:
			return fmt.Errorf("the registry lists a suite and a lift named %s, where each suite and lift a package registers, owned or used, has a name of its own", name)
		}
	}
	for _, s := range r.Suites {
		if err := check("suite", s.Name); err != nil {
			return err
		}
	}
	for _, l := range r.Lifts {
		if err := check("lift", l.Name); err != nil {
			return err
		}
	}
	return nil
}

// checkCorpora reports the first column, suite or lift, owned or used,
// that the registry lists as running over one corpus twice.
func (r *Registry) checkCorpora() error {
	check := func(kind, name string, corpora []string) error {
		for i, c := range corpora {
			if slices.Contains(corpora[:i], c) {
				return fmt.Errorf("the %s %s runs over testdata/%s/ twice, where a registry lists each corpus a column runs over once", kind, name, c)
			}
		}
		return nil
	}
	for _, s := range r.Suites {
		if err := check("suite", s.Name, s.Corpora); err != nil {
			return err
		}
	}
	for _, l := range r.Lifts {
		if err := check("lift", l.Name, l.Corpora); err != nil {
			return err
		}
	}
	return nil
}

// checkChecksListed reports a registry that gives no list of corpus checks,
// which the update writes, empty where the package registers none.
func (r *Registry) checkChecksListed() error {
	if r.Checks == nil {
		return errors.New("the registry gives no list of corpus checks, where a registry lists each corpus check its package registers, and an empty list for none")
	}
	return nil
}

// checkSuiteProbes reports the first suite of which the registry doesn't
// say whether it has a probe, which the update records for each suite.
func (r *Registry) checkSuiteProbes() error {
	for _, s := range r.Suites {
		if s.Probe == nil {
			return fmt.Errorf("the registry doesn't say whether the suite %s has a probe, where a registry records it for each suite", s.Name)
		}
	}
	return nil
}

// checkCheckNames reports the first corpus check the registry lists
// twice: registration refuses a second check of one name in a package.
func (r *Registry) checkCheckNames() error {
	for i, c := range r.Checks {
		if slices.ContainsFunc(r.Checks[:i], func(o Check) bool { return o.Name == c.Name }) {
			return fmt.Errorf("the registry lists the corpus check %s twice, where each corpus check a package registers has a name of its own", c.Name)
		}
	}
	return nil
}

// checkPaths reports the first column, suite or lift, owned or used,
// whose paths the update couldn't have written.
func (r *Registry) checkPaths() error {
	lifts := map[string]bool{}
	for _, l := range r.Lifts {
		lifts[l.Name] = true
	}
	check := func(kind, name string, raw bool, corpora []string, paths []Path) error {
		from := []string{}
		for _, p := range paths {
			from = append(from, p.Corpus)
		}
		if !slices.Equal(from, corpora) {
			return fmt.Errorf("the %s %s runs over %s, and has paths from %s, where a registry gives each column one path from each corpus it runs over, in the same order", kind, name, dirList(corpora), dirList(from))
		}
		for _, p := range paths {
			if raw && len(p.Lifts) > 0 {
				return fmt.Errorf("the %s %s consumes the raw input view, and its path from testdata/%s/ names %s, where a suite over the raw input view passes through no lift", kind, name, p.Corpus, strings.Join(p.Lifts, ", "))
			}
			for i, l := range p.Lifts {
				switch {
				case l == name:
					return fmt.Errorf("the %s %s's path from testdata/%s/ names the %s itself, where a column's path names the lifts before it", kind, name, p.Corpus, kind)
				case !lifts[l]:
					return fmt.Errorf("the %s %s's path from testdata/%s/ names %s, and the registry lists no lift of that name, where every lift on a column's path is one its package registers", kind, name, p.Corpus, l)
				case slices.Contains(p.Lifts[:i], l):
					return fmt.Errorf("the %s %s's path from testdata/%s/ names %s twice, where a column's path names each lift before it once", kind, name, p.Corpus, l)
				}
			}
		}
		return nil
	}
	for _, s := range r.Suites {
		if err := check("suite", s.Name, s.Consumes == RawInput, s.Corpora, s.Paths); err != nil {
			return err
		}
	}
	for _, l := range r.Lifts {
		if err := check("lift", l.Name, false, l.Corpora, l.Paths); err != nil {
			return err
		}
	}
	return nil
}

// dirList names corpus directories, as testdata/<dir>/ each, in prose,
// or none.
func dirList(dirs []string) string {
	if len(dirs) == 0 {
		return "none"
	}
	var names []string
	for _, d := range dirs {
		names = append(names, "testdata/"+d+"/")
	}
	if len(names) == 1 {
		return names[0]
	}
	return strings.Join(names[:len(names)-1], ", ") + " and " + names[len(names)-1]
}

// decode decodes a registry, refusing a key its Registry doesn't hold.
func decode(data []byte) (*Registry, error) {
	var r Registry
	dec := json.NewDecoder(bytes.NewReader(data))
	dec.DisallowUnknownFields()
	if err := dec.Decode(&r); err != nil {
		return nil, fmt.Errorf("it is not a registry: %w", err)
	}
	return &r, nil
}

// Oldest is the oldest format version [ParseAny] reads: the one main held
// when it first held a registry. Formats 1 and 2 are only at commits of
// the branch that brought the registry to main, whose merge read neither.
const Oldest = 3

// OutcomeFormat is the first format version whose revisions commit an
// outcome file for every cell. Before it, a cell commits only the files
// its column writes, and none at all when it writes none.
const OutcomeFormat = 5

// InputsFormat is the first format version whose registries record what
// each output declaration's Inputs states, and whether the project
// supplies Positions.
const InputsFormat = 8

// ChecksFormat is the first format version whose registries list the
// corpus checks their packages register. Before it, a reader finds a
// check's findings only by their files' names.
const ChecksFormat = 9

// SuiteProbeFormat is the first format version whose registries record
// whether each suite has a probe. Before it, whether a suite has one is
// unknown: a cell its probe skipped shows that it has one, and nothing
// shows that it has none.
const SuiteProbeFormat = 10

// DeclinedFormat is the first format version whose revisions commit why a
// perturbation declines a base, in the section <kind>/<name>/declined,
// where kind is the top-level name of [PerturbationFormat]. Before it, a
// base a perturbation declines holds no section of the perturbation's,
// and nothing committed says why.
const DeclinedFormat = 10

// PerturbationFormat is the first format version whose registries list
// each corpus type's perturbations, as types[].perturbations, and whose
// archives put a perturbation's variant under perturbation/<name>/.
// Before it, a perturbation was named a transform: the key was
// types[].transforms, and the variant was under transform/<name>/.
const PerturbationFormat = 11

// added is what each format version added to the one before it, by the
// key that holds it, which a registry of an older format doesn't hold.
// Format 4 added each corpus type's transforms, which format 11 renamed
// perturbations, format 5 whether the
// project supplies Codes and each suite's classifier, format 6 whether
// each lift is a bytes lift and its product's declarations, format 7 each
// lift's and suite's path from each of its corpora, format 8 whether the
// project supplies Positions and what each output declaration's Inputs
// states, format 9 the corpus checks the package registers, and format 10
// whether each suite has a probe. None changed what an earlier key holds.
// Each format's keys are in testdata/keys-<N>.txt, which TestFormatKeys
// checks the table against.
var added = []struct {
	format int
	key    string
	holds  func(presence) bool
}{
	{4, "types[].transforms", func(p presence) bool {
		return slices.ContainsFunc(p.Types, func(t typePresence) bool { return t.Transforms != nil })
	}},
	{5, "codes", func(p presence) bool { return p.Codes != nil }},
	{5, "suites[].classifier", func(p presence) bool {
		return slices.ContainsFunc(p.Suites, func(s suitePresence) bool { return s.Classifier != nil })
	}},
	{6, "lifts[].bytes", func(p presence) bool {
		return slices.ContainsFunc(p.Lifts, func(l liftPresence) bool { return l.Bytes != nil })
	}},
	{6, "lifts[].productFiles", func(p presence) bool {
		return slices.ContainsFunc(p.Lifts, func(l liftPresence) bool { return l.ProductFiles != nil })
	}},
	{7, "lifts[].paths", func(p presence) bool {
		return slices.ContainsFunc(p.Lifts, func(l liftPresence) bool { return l.Paths != nil })
	}},
	{7, "suites[].paths", func(p presence) bool {
		return slices.ContainsFunc(p.Suites, func(s suitePresence) bool { return s.Paths != nil })
	}},
	{8, "lifts[].outputs[].inputs", func(p presence) bool {
		return slices.ContainsFunc(p.Lifts, func(l liftPresence) bool { return holdsInputs(l.Outputs) })
	}},
	{8, "lifts[].productFiles[].inputs", func(p presence) bool {
		return slices.ContainsFunc(p.Lifts, func(l liftPresence) bool {
			// productFiles that aren't a list hold no inputs, and decode
			// refuses them.
			var files []outputPresence
			_ = json.Unmarshal(l.ProductFiles, &files)
			return holdsInputs(files)
		})
	}},
	{8, "positions", func(p presence) bool { return p.Positions != nil }},
	{8, "suites[].outputs[].inputs", func(p presence) bool {
		return slices.ContainsFunc(p.Suites, func(s suitePresence) bool { return holdsInputs(s.Outputs) })
	}},
	{9, "checks", func(p presence) bool { return p.Checks != nil }},
	{10, "suites[].probe", func(p presence) bool {
		return slices.ContainsFunc(p.Suites, func(s suitePresence) bool { return s.Probe != nil })
	}},
}

// renamed is each key a format version renamed, by its path before the
// format and after it, which differ in their last part alone. A registry
// of an older format has the key by its old name, and ParseAny reads it by
// its new one. Format 11 renamed each corpus type's transforms
// perturbations.
var renamed = []struct {
	format   int
	from, to string
	hasNew   func(presence) bool // whether a registry has the key by its new name
}{
	{11, "types[].transforms", "types[].perturbations", func(p presence) bool {
		return slices.ContainsFunc(p.Types, func(t typePresence) bool { return t.Perturbations != nil })
	}},
}

// presence records which keys that a later format added a registry
// holds, and which it has by the new name a later format gave a key. A key
// given as null is held.
type presence struct {
	Checks    json.RawMessage `json:"checks"`
	Codes     json.RawMessage `json:"codes"`
	Positions json.RawMessage `json:"positions"`
	Types     []typePresence  `json:"types"`
	Lifts     []liftPresence  `json:"lifts"`
	Suites    []suitePresence `json:"suites"`
}

type liftPresence struct {
	Bytes        json.RawMessage  `json:"bytes"`
	Outputs      []outputPresence `json:"outputs"`
	ProductFiles json.RawMessage  `json:"productFiles"`
	Paths        json.RawMessage  `json:"paths"`
}

type typePresence struct {
	Transforms    json.RawMessage `json:"transforms"`
	Perturbations json.RawMessage `json:"perturbations"`
}

type suitePresence struct {
	Classifier json.RawMessage  `json:"classifier"`
	Outputs    []outputPresence `json:"outputs"`
	Paths      json.RawMessage  `json:"paths"`
	Probe      json.RawMessage  `json:"probe"`
}

type outputPresence struct {
	Inputs json.RawMessage `json:"inputs"`
}

// holdsInputs reports whether any of the output declarations holds inputs.
func holdsInputs(outs []outputPresence) bool {
	return slices.ContainsFunc(outs, func(o outputPresence) bool { return o.Inputs != nil })
}

// renamedError is the refusal of a registry of the format f that has the
// key to, the name the format renamedAt gave the key from. Where from is a
// key a format after f added, it says so.
func renamedError(f int, from, to string, renamedAt int) error {
	for _, a := range added {
		if a.key == from && f < a.format {
			return fmt.Errorf("it is not a registry: it holds format %d, and %s, which format %d added as %s, and format %d renamed", f, to, a.format, from, renamedAt)
		}
	}
	return fmt.Errorf("it is not a registry: it holds format %d, and %s, the name format %d gave %s", f, to, renamedAt, from)
}

// renameKey returns data with each key at the path from named by the last
// part of the path to instead, and whether there was such a key: where
// there was none, it returns data as it is. A path's parts are its keys,
// and a part ending in [] is a list, each of whose elements has the rest.
func renameKey(data []byte, from, to string) ([]byte, bool, error) {
	dec := json.NewDecoder(bytes.NewReader(data))
	dec.UseNumber()
	var v any
	if err := dec.Decode(&v); err != nil {
		return nil, false, err
	}
	if renameAt(v, strings.Split(from, "."), to[strings.LastIndex(to, ".")+1:]) == 0 {
		return data, false, nil
	}
	out, err := json.Marshal(v)
	return out, true, err
}

// renameAt renames the key at the path's parts below v to name, and
// returns how many keys it renamed. It matches each part's key without
// regard to case, as decoding into a struct does: an object with two keys
// that match one part is refused before, by twinKeys.
func renameAt(v any, parts []string, name string) int {
	m, ok := v.(map[string]any)
	if !ok {
		return 0
	}
	part, list := strings.CutSuffix(parts[0], "[]")
	for key, c := range m {
		if !strings.EqualFold(key, part) {
			continue
		}
		switch {
		case len(parts) == 1:
			delete(m, key)
			m[name] = c
			return 1
		case list:
			l, _ := c.([]any)
			n := 0
			for _, e := range l {
				n += renameAt(e, parts[1:], name)
			}
			return n
		}
		return renameAt(c, parts[1:], name)
	}
	return 0
}

// twinKeys refuses data, a JSON value, where an object has two keys that
// match, exactly or but for case, naming the first such object by its
// path.
func twinKeys(data []byte) error {
	dec := json.NewDecoder(bytes.NewReader(data))
	dec.UseNumber()
	return twinKeysIn(dec, "")
}

// twinKeysIn reads the next value from dec, at the path given, and refuses
// it as twinKeys does.
func twinKeysIn(dec *json.Decoder, path string) error {
	t, err := dec.Token()
	if err != nil {
		return err
	}
	switch t {
	case json.Delim('{'):
		var keys []string
		for dec.More() {
			t, err := dec.Token()
			if err != nil {
				return err
			}
			k, _ := t.(string)
			for _, seen := range keys {
				if strings.EqualFold(seen, k) {
					where := ""
					if path != "" {
						where = " at " + path
					}
					return fmt.Errorf("it has the keys %q and %q in one object%s, which decoding doesn't tell apart", seen, k, where)
				}
			}
			keys = append(keys, k)
			p := k
			if path != "" {
				p = path + "." + k
			}
			if err := twinKeysIn(dec, p); err != nil {
				return err
			}
		}
	case json.Delim('['):
		for i := 0; dec.More(); i++ {
			if err := twinKeysIn(dec, fmt.Sprintf("%s[%d]", path, i)); err != nil {
				return err
			}
		}
	default:
		return nil
	}
	_, err = dec.Token() // the closing delimiter
	return err
}

// ParseAny parses a registry of any format version from [Oldest] to
// [Format], as a tool reads the registries that other revisions committed.
// One of an older format is given in today's form, with its own Format: a
// key a later format renamed is read by its new name, matched without
// regard to case, as decoding matches keys. A decoding error of a registry
// it renamed a key of is text, which says which keys it renamed, since the
// error's paths and offsets are of the renamed registry. One of a format
// before Format is refused as no registry if it holds a key a later format
// added, or a key by the name a later format gave it, or if an object has
// two keys that match, exactly or but for case, which decoding doesn't
// tell apart: what it reads of them, and so what the checks of what a
// later format added or renamed see, turns on their order. One of any
// format that names no corpus root is refused as no registry, as Peek
// refuses it.
// It refuses what Parse would refuse of a registry of its format: each of
// Parse's checks that holds of the format applies, and Parse's checks of
// what a later format added don't. A format older than Oldest or newer
// than Format is a [*FormatError].
func ParseAny(data []byte) (*Registry, error) {
	var head struct {
		Format     int     `json:"format"`
		CorpusRoot *string `json:"corpusRoot"`
	}
	if err := json.Unmarshal(data, &head); err != nil {
		return nil, fmt.Errorf("it is not a registry: %w", err)
	}
	switch {
	case head.Format < 1:
		return nil, errors.New("it is not a registry: it holds no format version")
	case head.Format < Oldest || head.Format > Format:
		return nil, &FormatError{Format: head.Format}
	}
	if head.Format < Format {
		if err := twinKeys(data); err != nil {
			return nil, fmt.Errorf("it is not a registry: %w", err)
		}
	}
	if head.CorpusRoot == nil {
		return nil, errors.New("it is not a registry: it names no corpus root")
	}
	// A value of the wrong type is decode's to report, against Registry,
	// whose types are as strict as presence's wherever presence has one.
	var p presence
	var te *json.UnmarshalTypeError
	if err := json.Unmarshal(data, &p); err != nil && !errors.As(err, &te) {
		return nil, fmt.Errorf("it is not a registry: %w", err)
	}
	for _, a := range added {
		if head.Format < a.format && a.holds(p) {
			return nil, fmt.Errorf("it is not a registry: it holds format %d, and %s, which format %d added", head.Format, a.key, a.format)
		}
	}
	var read []string // each key it renamed, as it reads it
	for _, rn := range renamed {
		switch {
		case head.Format >= rn.format:
		case rn.hasNew(p):
			return nil, renamedError(head.Format, rn.from, rn.to, rn.format)
		default:
			out, did, err := renameKey(data, rn.from, rn.to)
			if err != nil {
				return nil, fmt.Errorf("it is not a registry: %w", err)
			}
			if did {
				data = out
				read = append(read, rn.from+" as "+rn.to)
			}
		}
	}
	r, err := decode(data)
	if err != nil && len(read) > 0 {
		// The error is of the registry with its keys renamed, whose paths
		// and offsets aren't the registry's own, so it is given as text,
		// with the renames.
		return nil, fmt.Errorf("%v (it reads %s)", err, strings.Join(read, ", and "))
	}
	if err != nil {
		return nil, err
	}
	if err := r.check(); err != nil {
		return nil, err
	}
	return r, nil
}

// RawInput is the type a suite over the raw input view consumes, as
// [Suite.Consumes] names it: the archives of the one directory in its
// Corpora, with no corpus type.
const RawInput = "io/fs.FS"

// A Declaration is a corpus directory a registry declares, under the
// corpus root's testdata/.
type Declaration struct {
	Dir string
	// Type is the corpus type whose Dir it is, or nil for the corpus of a
	// suite over the raw input.
	Type *Type
}

// Declarations returns the corpus directories r declares: the corpora of
// each suite over the raw input, in the suites' order, then each corpus
// type's Dir, in the types' order. It is the one rule of what a registry
// declares, which the root-package check and snapshot.Create share.
func (r *Registry) Declarations() []Declaration {
	var ds []Declaration
	for _, s := range r.Suites {
		if s.Consumes == RawInput {
			for _, d := range s.Corpora {
				ds = append(ds, Declaration{Dir: d})
			}
		}
	}
	for i := range r.Types {
		ds = append(ds, Declaration{Dir: r.Types[i].Dir, Type: &r.Types[i]})
	}
	return ds
}

// A Head is what every format of a registry holds, read without its
// format's version.
type Head struct {
	Format      int    `json:"format"`
	CorpusRoot  string `json:"corpusRoot"`
	RootPackage bool   `json:"rootPackage"`
	// UpdateVar names the project's update variable. It is "" for a
	// registry that holds none, as one of a later format might.
	UpdateVar string `json:"updateVar"`
}

// Peek reads a registry's head, whatever its format, so a reader can tell
// which corpus root a registry is of before it can read the rest. A
// registry of a newer format that names no corpus root is a
// [*FormatError].
func Peek(data []byte) (Head, error) {
	var h struct {
		Format      int     `json:"format"`
		CorpusRoot  *string `json:"corpusRoot"`
		RootPackage bool    `json:"rootPackage"`
		UpdateVar   string  `json:"updateVar"`
	}
	if err := json.Unmarshal(data, &h); err != nil {
		return Head{}, fmt.Errorf("it is not a registry: %w", err)
	}
	switch {
	case h.CorpusRoot == nil && h.Format > Format:
		return Head{}, &FormatError{Format: h.Format}
	case h.CorpusRoot == nil:
		return Head{}, errors.New("it is not a registry: it names no corpus root")
	}
	return Head{Format: h.Format, CorpusRoot: *h.CorpusRoot, RootPackage: h.RootPackage, UpdateVar: h.UpdateVar}, nil
}

// PeekAny reads a registry's head as Peek does, as a tool reads the
// registries that other revisions committed. One of a format from Oldest
// to the one before Format with an object that has two keys that match,
// exactly or but for case, is refused as ParseAny refuses it, whichever
// corpus root it names, since which root it names may turn on their order.
func PeekAny(data []byte) (Head, error) {
	var head struct {
		Format int `json:"format"`
	}
	if json.Unmarshal(data, &head) == nil && head.Format >= Oldest && head.Format < Format {
		if err := twinKeys(data); err != nil {
			return Head{}, fmt.Errorf("it is not a registry: %w", err)
		}
	}
	return Peek(data)
}

// A Found is a registry file under a module root.
type Found struct {
	Path string // the registry file
	Pkg  string // the directory of the package it belongs to
}

// Find returns the registries under a module root, sorted by path. It
// looks in the directories go list ./... looks in, whether or not they hold
// Go files: every directory under the root except those named testdata or
// vendor, those whose names start with . or _, and nested modules.
func Find(moduleRoot string) ([]Found, error) {
	pkgs, err := FindFS(os.DirFS(moduleRoot))
	var found []Found
	for _, p := range pkgs {
		dir := filepath.Join(moduleRoot, filepath.FromSlash(p))
		found = append(found, Found{Path: filepath.Join(dir, "testdata", Name), Pkg: dir})
	}
	return found, err
}

// HasTestFile reports whether dir holds a file whose name ends in
// _test.go, and doesn't start with _ or ., the names Go ignores. It reads
// no build constraints, so a file they exclude still counts. A registry in
// a package with no such file records what no test runs.
func HasTestFile(dir string) bool {
	entries, err := os.ReadDir(dir)
	if err != nil {
		return false
	}
	for _, e := range entries {
		name := e.Name()
		if !e.IsDir() && strings.HasSuffix(name, "_test.go") && !strings.HasPrefix(name, "_") && !strings.HasPrefix(name, ".") {
			return true
		}
	}
	return false
}

// FindFS is [Find] over a file system whose root is the module root, such
// as a revision's tree. It returns the directory of each registry's
// package, as a slash path: "." for the module root.
func FindFS(fsys fs.FS) ([]string, error) {
	var pkgs []string
	err := fs.WalkDir(fsys, ".", func(p string, d fs.DirEntry, err error) error {
		if err != nil {
			return err
		}
		if !d.IsDir() {
			return nil
		}
		if p != "." {
			name := d.Name()
			if name == "testdata" || name == "vendor" || strings.HasPrefix(name, ".") || strings.HasPrefix(name, "_") {
				return fs.SkipDir
			}
			if _, err := fs.Stat(fsys, path.Join(p, "go.mod")); err == nil {
				return fs.SkipDir
			}
		}
		reg := path.Join(p, "testdata", Name)
		if fi, err := fs.Stat(fsys, reg); err == nil && fi.Mode().IsRegular() {
			pkgs = append(pkgs, p)
		} else if err != nil && !errors.Is(err, fs.ErrNotExist) {
			return err
		}
		return nil
	})
	return pkgs, err
}
