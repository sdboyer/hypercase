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
	"path"
	"slices"
	"strings"

	"github.com/sdboyer/hypercase/archive"
	"github.com/sdboyer/hypercase/internal/crosscheck"
	"github.com/sdboyer/hypercase/internal/root"
)

// Format is the version of what a registry holds. It changes on any change
// to that.
const Format = 19

// Name is a registry's file name, in its package's testdata/ directory.
const Name = "hypercase.json"

// PathOf returns the path of a package's registry, a slash path from the
// module root.
func PathOf(p root.Pkg) string { return path.Join(p.Testdata(), Name) }

// Stray returns the path a registry file would have in the directory e
// says the walk of every reader doesn't go into, a slash path from the
// root of the module fsys is, and reports whether a registry file is
// there, as [FindFS] tells one. No reader reads such a file.
func Stray(fsys fs.FS, e *root.UnwalkedError) (string, bool, error) {
	p := path.Join(e.Testdata(), Name)
	ok, err := isFile(fsys, p)
	return p, ok, err
}

// isFile reports whether p, a slash path in fsys, is a registry file: a
// regular file.
func isFile(fsys fs.FS, p string) (bool, error) {
	fi, err := fs.Stat(fsys, p)
	switch {
	case errors.Is(err, fs.ErrNotExist):
		return false, nil
	case err != nil:
		return false, err
	}
	return fi.Mode().IsRegular(), nil
}

// A Registry is what one package registers.
type Registry struct {
	Format int `json:"format"`
	// Lang is the language of the hypercase that ran the package's tests,
	// which wrote the registry: the language of each test it lists, as
	// out/<test>/<lang>/ names it in an archive.
	Lang string `json:"lang"`
	// Harness is the directory of the package's harness, the code that
	// registers with hypercase, a slash path from the module root: the
	// package's directory, where the registry is. A reader takes the
	// registry only there. One anywhere else is a nested project's, or a
	// copy, and the reader leaves it out.
	Harness root.Pkg `json:"harness"`
	// TestFiles are the patterns of the harness's test files, relative to
	// Harness, sorted: slash paths each of whose elements is a pattern in
	// the syntax of path.Match. The language's run writes them by its
	// toolchain's rules, so a reader knows none: a registry none of whose
	// patterns matches a test file, a regular file or a symbolic link to
	// one, is stale, as [ReadSet] reads it. Adding a test file changes no
	// pattern.
	TestFiles []string `json:"testFiles"`
	// UpdateVar names the project's update variable, so a tool can print
	// the update command.
	UpdateVar string `json:"updateVar"`
	// CorpusRoot is the package's corpus root, as a slash path relative to
	// the module root: "." for the module root itself.
	CorpusRoot root.CorpusRoot `json:"corpusRoot"`
	// RootPackage records that the package runs the root-package check for
	// its corpus root.
	RootPackage bool `json:"rootPackage"`
	// Codes records that the project supplies Codes, which gives the
	// outcome of each case that wrote an error its codes.
	Codes bool `json:"codes"`
	// Positions records that the project supplies Positions, which finds
	// where an error points: the ranges of each error.txt whose
	// declaration states FromPositions.
	Positions bool `json:"positions"`
	// IssueLinks are the project's link patterns, which link text naming an
	// issue to the issue.
	IssueLinks []IssueLink `json:"issueLinks"`
	Flaws      []Flaw      `json:"flaws"`
	// Properties are the properties the package registers, which its
	// hypotheses classify inputs by.
	Properties []Property  `json:"properties"`
	Types      []Type      `json:"types"`
	Converters []Converter `json:"converters"`
	Suites     []Suite     `json:"suites"`
	// Checks are the corpus checks, hypotheses and cross-checks the package
	// registers, sorted by name: an empty list for a package that registers
	// none.
	Checks []Check `json:"checks"`
}

// An IssueLink is one of the project's link patterns: a regular expression,
// and the template of the URL that each match links to.
type IssueLink struct {
	Pattern string `json:"pattern"`
	URL     string `json:"url"`
}

// A Flaw is a registered flaw.
type Flaw struct {
	Name        string `json:"name"`
	Description string `json:"description"`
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
	Dir           string         `json:"dir"`
	Description   string         `json:"description"`
	Type          TypeName       `json:"type"`
	Perturbations []Perturbation `json:"perturbations"`
}

// A TypeName is a type a registry names: a corpus type, the input of a
// suite or a predicate, or a converter's input or product. Registries of
// every language name a type by its Name, so a type that two languages
// both name is one type, and each records its own language's Path beside
// it, as detail. The language's run derives both from its own type; a
// reader knows neither language's rules.
type TypeName struct {
	// Name is the type's own name as written, without its package's path,
	// and through any pointer: Go's *example.com/sheet.Parsed and Rust's
	// sheet::Parsed are both Parsed. A type with no name of its own, such
	// as a slice, is named by its language's spelling of it, with package
	// paths left out: Go's []*Row, Rust's Vec<Row>. A suite over the raw
	// input view consumes [RawInput]. Names are compared exactly, and a
	// language has one type of each name.
	Name string `json:"name"`
	// Path is the type in full, as its language spells it: Go's by its
	// package's import path, behind any pointers and slices.
	Path string `json:"path"`
}

// String shows a type as a message names it: by its name, and its path
// in parentheses.
func (n TypeName) String() string { return n.Name + " (" + n.Path + ")" }

// A Perturbation is one of a corpus type's perturbations.
type Perturbation struct {
	Name        string `json:"name"`
	Description string `json:"description"`
	// Gives and Keeps name the flaws the perturbation gives and keeps, so
	// a tool computes its variants' flaws without running anything.
	Gives []string `json:"gives"`
	Keeps []string `json:"keeps"`
	// Probe records that the perturbation has a probe.
	Probe bool `json:"probe"`
	// Owned records that the package owns the perturbation, and writes and
	// judges its variants' inputs.
	Owned bool `json:"owned"`
}

// VariantFlaws returns what a perturbation's variant of a base that
// states base states: what the perturbation gives, then each flaw it
// keeps that the base states, in the base's order. A perturbation declines a
// base that states a flaw it neither gives nor keeps: neither lists
// those, and the variant, which isn't made, states nothing.
func VariantFlaws(gives, keeps, base []string) (flaws, neither []string) {
	flaws = slices.Clone(gives)
	for _, p := range base {
		switch {
		case slices.Contains(keeps, p):
			if !slices.Contains(flaws, p) {
				flaws = append(flaws, p)
			}
		case !slices.Contains(gives, p):
			neither = append(neither, p)
		}
	}
	if len(neither) > 0 {
		return nil, neither
	}
	return flaws, nil
}

// A Converter is a registered converter, which the package owns or only
// uses.
type Converter struct {
	Name        string `json:"name"`
	Description string `json:"description"`
	// Input and Product are the types the converter goes from and to.
	Input   TypeName `json:"input"`
	Product TypeName `json:"product"`
	// Owned records that the package owns the converter's test.
	Owned bool `json:"owned"`
	// File records a file converter: its product is a corpus type's input
	// view, which each case commits under via/<Name>/<lang>/, beside the
	// converter's case's files under out/<Name>/<lang>/.
	File bool `json:"file"`
	// Corpora are the directories of the corpus types that reach the
	// converter's input, under the corpus root's testdata/.
	Corpora []string `json:"corpora"`
	// Paths are the paths of converters the converter's input passes
	// through, one from each of Corpora.
	Paths   []Path   `json:"paths"`
	Outputs []Output `json:"outputs"`
	// ProductFiles declares a file converter's product's files, by their
	// paths under via/<Name>/<lang>/. Any other converter's is empty.
	ProductFiles []Output `json:"productFiles"`
}

// A Suite is a registered suite.
type Suite struct {
	Name        string `json:"name"`
	Description string `json:"description"`
	// Consumes is the type the suite consumes, named [RawInput] for a
	// suite over the raw input view, whose one corpus is the directory its
	// Corpus names.
	Consumes TypeName `json:"consumes"`
	// Corpora are the directories of the corpus types that reach the type
	// the suite consumes, under the corpus root's testdata/.
	Corpora []string `json:"corpora"`
	// Paths are the paths of converters the suite's input passes through,
	// one from each of Corpora.
	Paths []Path `json:"paths"`
	// Probe records whether the suite has a probe. It is a pointer so that
	// Parse refuses a registry that doesn't say.
	Probe   *bool    `json:"probe"`
	Outputs []Output `json:"outputs"`
	// Classifier is the suite's classifier, which refines its cases'
	// outcomes, or nil.
	Classifier *Classifier `json:"classifier"`
}

// A Path is the path of converters a test's input passes through from one
// corpus type, the one path the package plans from it, or from a suite's
// Corpus.
type Path struct {
	// Corpus is the corpus type's directory, or the suite's Corpus, under
	// the corpus root's testdata/.
	Corpus string `json:"corpus"`
	// Converters names the path's converters, the nearest to the test
	// first: from a sheet to a *sheet.Graph, resolve, then parse. It is
	// empty for a test that consumes the corpus type, and for a suite over
	// its Corpus's raw input views.
	Converters []string `json:"converters"`
}

// A Check is a corpus check, a hypothesis or a cross-check the package
// registers. Their findings share testdata/checks/, so their names are one
// name space.
type Check struct {
	Name        string `json:"name"`
	Description string `json:"description"`
	// Hypothesis is the hypothesis the check evaluates, or nil for a
	// corpus check or a cross-check.
	Hypothesis *Hypothesis `json:"hypothesis"`
	// CrossCheck is the cross-check the check evaluates, or nil for a corpus check
	// or a hypothesis.
	CrossCheck *CrossCheck `json:"crossCheck"`
}

// A CrossCheck is what a registered cross-check declares: that the cases of
// the tests it pairs commit the same files for every input.
type CrossCheck struct {
	// Tests gives the tests the cross-check relates, two or more, in the
	// order the cross-check gives them: all by name, or all by pattern, as
	// crosscheck.Pairs reads them.
	Tests []string `json:"tests"`
	// Files lists the files the cross-check compares, by path under
	// out/<test>/<lang>/, sorted. When it is empty, the cross-check compares every
	// file.
	Files []string `json:"files"`
}

// A Hypothesis is what a registered hypothesis declares.
type Hypothesis struct {
	// Property names the property it classifies inputs by, one the
	// registry lists.
	Property string `json:"property"`
	// Predicate is its predicate, or nil for none.
	Predicate *Predicate `json:"predicate"`
	// Predictions are its predictions, sorted by test.
	Predictions []Prediction `json:"predictions"`
}

// A Predicate is a hypothesis's predicate, which classifies inputs by
// their values of the type it consumes.
type Predicate struct {
	Description string `json:"description"`
	// Consumes is the type the predicate consumes.
	Consumes TypeName `json:"consumes"`
	// Corpora are the directories of the corpus types that reach the type
	// it consumes, under the corpus root's testdata/.
	Corpora []string `json:"corpora"`
	// Paths are the paths of converters the predicate's input passes
	// through, one from each of Corpora: the converters each polarity it
	// gives followed.
	Paths []Path `json:"paths"`
}

// A Prediction is what a hypothesis predicts of one test's cases. P and
// AntiP are outcomes on one line, as an outcome's Line gives them less
// its reads, or "" for none.
type Prediction struct {
	Test        string `json:"test"`
	P           string `json:"p"`
	AntiP       string `json:"antiP"`
	SameOutcome bool   `json:"sameOutcome"`
}

// A Classifier is a suite's classifier.
type Classifier struct {
	Name        string `json:"name"`
	Description string `json:"description"`
}

// An Output is one of a test's output declarations.
type Output struct {
	Pattern     string `json:"pattern"`
	Description string `json:"description"`
	// Inputs is what the declaration states its files' ranges come from:
	// InputsFunc, InputsPositions, InputsAll or InputsNone.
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

// Marshal returns the registry's bytes: indented JSON, ending with a
// newline, with every list sorted, so the bytes depend only on what was
// registered. It writes today's format, which records whether each suite
// has a probe: a suite whose Probe is nil is written with a null probe,
// which Parse refuses.
func (r Registry) Marshal() []byte {
	r.Format = Format
	r.TestFiles = sorted(r.TestFiles, func(p string) string { return p })
	r.IssueLinks = sorted(r.IssueLinks, func(l IssueLink) string { return l.Pattern + "\x00" + l.URL })
	r.Flaws = sorted(r.Flaws, func(p Flaw) string { return p.Name })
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
	converters := sorted(r.Converters, func(l Converter) string { return l.Name })
	for i, l := range converters {
		l.Corpora = sorted(l.Corpora, func(n string) string { return n })
		l.Paths = sortedPaths(l.Paths)
		l.Outputs = sorted(l.Outputs, func(o Output) string { return o.Pattern })
		l.ProductFiles = sorted(l.ProductFiles, func(o Output) string { return o.Pattern })
		converters[i] = l
	}
	r.Converters = converters
	suites := sorted(r.Suites, func(s Suite) string { return s.Name })
	for i, s := range suites {
		s.Corpora = sorted(s.Corpora, func(n string) string { return n })
		s.Paths = sortedPaths(s.Paths)
		s.Outputs = sorted(s.Outputs, func(o Output) string { return o.Pattern })
		suites[i] = s
	}
	r.Suites = suites
	checks := sorted(r.Checks, func(c Check) string { return c.Name })
	for i, c := range checks {
		if h := c.Hypothesis; h != nil {
			hc := *h
			hc.Predictions = sorted(h.Predictions, func(p Prediction) string { return p.Test })
			if p := h.Predicate; p != nil {
				pc := *p
				pc.Corpora = sorted(p.Corpora, func(n string) string { return n })
				pc.Paths = sortedPaths(p.Paths)
				hc.Predicate = &pc
			}
			checks[i].Hypothesis = &hc
		}
		if cl := c.CrossCheck; cl != nil {
			checks[i].CrossCheck = &CrossCheck{
				Tests: append(make([]string, 0, len(cl.Tests)), cl.Tests...),
				Files: sorted(cl.Files, func(n string) string { return n }),
			}
		}
	}
	r.Checks = checks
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
// path's converters in their order, never nil either.
func sortedPaths(ps []Path) []Path {
	out := sorted(ps, func(p Path) string { return p.Corpus })
	for i, p := range out {
		out[i].Converters = append(make([]string, 0, len(p.Converters)), p.Converters...)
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
// tests and paths the update writes, Parse refuses one the update couldn't
// have written: it lists each suite and converter under a name of its own,
// each corpus's directory it names is one registration admits, each type it
// names has a name and a path, and each name one path, and a test runs
// over each of its corpora once, and its paths are one from each, in their
// order, and name only converters the registry lists, each once, never the
// test itself, and none for a suite over the raw input view; each output
// declaration records one of the statements of Inputs, in a place
// registration admits it; it lists its corpus checks, an empty list for
// none, each under a name of its own; and it records whether each suite has
// a probe. One that names no corpus root, or names one that
// root.ParseCorpusRoot refuses, is refused as no registry, as [Peek]
// refuses it.
func Parse(data []byte) (*Registry, error) {
	h, err := Peek(data)
	if err != nil {
		return nil, err
	}
	switch {
	case h.Format < 1:
		return nil, errors.New("it is not a registry: it holds no format version")
	case h.Format != Format:
		return nil, &FormatError{Format: h.Format}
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

// parseChecks are Parse's checks of what a registry records, in the order
// Parse applies them: the update couldn't have written a registry that one
// of them refuses.
var parseChecks = []func(*Registry) error{
	(*Registry).checkLang,
	(*Registry).checkHarness,
	(*Registry).checkTestFiles,
	(*Registry).checkNames,
	(*Registry).checkCorpusDirs,
	(*Registry).checkTypeNames,
	(*Registry).checkCorpora,
	(*Registry).checkPaths,
	(*Registry).checkInputs,
	(*Registry).checkChecksListed,
	(*Registry).checkCheckNames,
	(*Registry).checkSuiteProbes,
	(*Registry).checkPropertyNames,
	(*Registry).checkHypotheses,
	(*Registry).checkCrossChecks,
}

// check reports the first of parseChecks that refuses the registry.
func (r *Registry) check() error {
	for _, check := range parseChecks {
		if err := check(r); err != nil {
			return err
		}
	}
	return nil
}

// OneMatch returns the index of the one pattern among patterns that
// matches the slash path p, in the syntax of path.Match, or -1 where none
// does or more than one does: a file that more than one declaration
// matches can't be judged, so no declaration decides it.
func OneMatch(patterns []string, p string) int {
	at := -1
	for i, pat := range patterns {
		if ok, _ := path.Match(pat, p); ok {
			if at >= 0 {
				return -1
			}
			at = i
		}
	}
	return at
}

// errorFile is the output file that holds a test's error.
const errorFile = "error.txt"

// checkInputs reports the first output declaration, a suite's, a
// converter's or a product file's, whose Inputs the update couldn't have
// written: one that records none of the four statements, InputsPositions on
// a pattern that isn't error.txt or on a product file, or InputsFunc on an
// output pattern that matches error.txt. Registration refuses each of
// these.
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
	for _, l := range r.Converters {
		if err := check("converter", l.Name, "output", l.Outputs); err != nil {
			return err
		}
		if err := check("converter", l.Name, "product file", l.ProductFiles); err != nil {
			return err
		}
	}
	return nil
}

// checkLang reports a language the naming rule refuses: a tool takes the
// language as part of each test's name in an archive.
func (r *Registry) checkLang() error {
	if !archive.ValidName(r.Lang) {
		return fmt.Errorf("the registry records the language %q, where the language of the hypercase that wrote it follows the naming rule, %s", r.Lang, archive.NameRule)
	}
	return nil
}

// checkHarness reports a registry that records no harness, which the
// update writes for every package: its directory, "." for the module's
// root package. Decoding refuses one that isn't a slash path from the
// module root.
func (r *Registry) checkHarness() error {
	if r.Harness == (root.Pkg{}) {
		return errors.New("the registry records no harness, where a registry records the directory of its package's harness, from the module root")
	}
	return nil
}

// checkTestFiles reports the first test file pattern the update couldn't
// have written, and a registry that records none, as testFilesError does.
func (r *Registry) checkTestFiles() error {
	return testFilesError(r.TestFiles)
}

// testFilesError reports the first of a registry's test file patterns
// the update couldn't have written, and a registry that records none: a
// pattern that isn't a slash path relative to the harness's directory,
// fs.ValidPath's, other than ., one of whose elements isn't a pattern in
// the syntax of path.Match, and one listed twice.
func testFilesError(ps []string) error {
	if len(ps) == 0 {
		return errors.New("the registry records no test file patterns, where a registry records the patterns of its harness's test files")
	}
	for i, p := range ps {
		if !validTestFiles(p) {
			return fmt.Errorf("the registry records the test file pattern %q, where each is a slash path relative to the harness's directory, other than ., each of whose elements is a pattern in the syntax of path.Match", p)
		}
		if slices.Contains(ps[:i], p) {
			return fmt.Errorf("the registry records the test file pattern %s twice, where it records each once", p)
		}
	}
	return nil
}

// validTestFiles reports whether p is a test file pattern a registry
// records, as checkTestFiles says.
func validTestFiles(p string) bool {
	if !fs.ValidPath(p) || p == "." {
		return false
	}
	for _, e := range strings.Split(p, "/") {
		if _, err := path.Match(e, ""); err != nil {
			return false
		}
	}
	return true
}

// checkNames reports the first name the registry lists twice among its
// suites and converters, owned or used: registration refuses a second test,
// or converter, of one name.
func (r *Registry) checkNames() error {
	kinds := map[string]string{} // name → "suite" or "converter"
	check := func(kind, name string) error {
		switch was, ok := kinds[name]; {
		case !ok:
			kinds[name] = kind
			return nil
		case was == kind:
			return fmt.Errorf("the registry lists the %s %s twice, where each suite and converter a package registers, owned or used, has a name of its own", kind, name)
		default:
			return fmt.Errorf("the registry lists a suite and a converter named %s, where each suite and converter a package registers, owned or used, has a name of its own", name)
		}
	}
	for _, s := range r.Suites {
		if err := check("suite", s.Name); err != nil {
			return err
		}
	}
	for _, l := range r.Converters {
		if err := check("converter", l.Name); err != nil {
			return err
		}
	}
	return nil
}

// checkCorpusDirs reports the first corpus's directory the registry
// names, as a corpus type's or among the corpora of a test or a
// predicate, that registration refuses, by archive.ValidCorpusDir. A
// tool takes each as the start of an input's address, which no other
// name can be.
func (r *Registry) checkCorpusDirs() error {
	refused := func(what, dir string) error {
		return fmt.Errorf("%s %q, where a corpus's directory has a name that follows the naming rule, %s, other than %s, the directory of corpus checks' findings", what, dir, archive.NameRule, archive.ChecksDir)
	}
	for _, t := range r.Types {
		if !archive.ValidCorpusDir(t.Dir) {
			return refused(fmt.Sprintf("the corpus type %s declares the directory", t.Type.Path), t.Dir)
		}
	}
	check := func(kind, name string, corpora []string) error {
		for _, c := range corpora {
			if !archive.ValidCorpusDir(c) {
				return refused(fmt.Sprintf("the %s %s runs over the corpus", kind, name), c)
			}
		}
		return nil
	}
	for _, s := range r.Suites {
		if err := check("suite", s.Name, s.Corpora); err != nil {
			return err
		}
	}
	for _, l := range r.Converters {
		if err := check("converter", l.Name, l.Corpora); err != nil {
			return err
		}
	}
	for _, c := range r.Checks {
		if c.Hypothesis != nil && c.Hypothesis.Predicate != nil {
			if err := check("predicate of the hypothesis", c.Name, c.Hypothesis.Predicate.Corpora); err != nil {
				return err
			}
		}
	}
	return nil
}

// checkTypeNames reports the first type the registry names with no name or
// no path, and a name it gives two paths: the update names every type,
// and registration refuses two types of one name.
func (r *Registry) checkTypeNames() error {
	paths := map[string]string{} // name → the path the registry first gives it
	for _, n := range r.TypeNames() {
		switch p, ok := paths[n.Name]; {
		case n.Name == "" || n.Path == "":
			return fmt.Errorf("the registry names the type %q, of the path %q, where a registry names each type by its name and its path", n.Name, n.Path)
		case ok && p != n.Path:
			return fmt.Errorf("the registry names two types %s, %s and %s, where a language has one type of each name", n.Name, p, n.Path)
		}
		paths[n.Name] = n.Path
	}
	return nil
}

// TypeNames returns each type the registry names, as often as it names
// it: each corpus type, each suite's input, each converter's input and
// product, and each predicate's input, in that order.
func (r *Registry) TypeNames() []TypeName {
	var out []TypeName
	for _, t := range r.Types {
		out = append(out, t.Type)
	}
	for _, s := range r.Suites {
		out = append(out, s.Consumes)
	}
	for _, l := range r.Converters {
		out = append(out, l.Input, l.Product)
	}
	for _, c := range r.Checks {
		if c.Hypothesis != nil && c.Hypothesis.Predicate != nil {
			out = append(out, c.Hypothesis.Predicate.Consumes)
		}
	}
	return out
}

// checkCorpora reports the first test, suite or converter, owned or used,
// that the registry lists as running over one corpus twice.
func (r *Registry) checkCorpora() error {
	check := func(kind, name string, corpora []string) error {
		for i, c := range corpora {
			if slices.Contains(corpora[:i], c) {
				return fmt.Errorf("the %s %s runs over testdata/%s/ twice, where a registry lists each corpus a test runs over once", kind, name, c)
			}
		}
		return nil
	}
	for _, s := range r.Suites {
		if err := check("suite", s.Name, s.Corpora); err != nil {
			return err
		}
	}
	for _, l := range r.Converters {
		if err := check("converter", l.Name, l.Corpora); err != nil {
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

// checkPropertyNames reports the first property the registry lists
// twice: registration refuses a second property of one name.
func (r *Registry) checkPropertyNames() error {
	for i, p := range r.Properties {
		if slices.ContainsFunc(r.Properties[:i], func(o Property) bool { return o.Name == p.Name }) {
			return fmt.Errorf("the registry lists the property %s twice, where a package registers each property once", p.Name)
		}
	}
	return nil
}

// checkHypotheses reports the first hypothesis the update couldn't have
// written: one whose property the registry doesn't list, one with no
// predictions, or with a prediction whose test is empty, or named twice, or
// that predicts nothing, and one whose predicate runs over a corpus twice,
// or whose paths are not one from each corpus, naming only converters the
// registry lists, each once. It also reports two hypotheses whose
// predicates classify one property.
func (r *Registry) checkHypotheses() error {
	converters := map[string]bool{}
	for _, l := range r.Converters {
		converters[l.Name] = true
	}
	predicated := map[string]string{} // property → the hypothesis whose predicate classifies it
	for _, c := range r.Checks {
		h := c.Hypothesis
		if h == nil {
			continue
		}
		if !slices.ContainsFunc(r.Properties, func(p Property) bool { return p.Name == h.Property }) {
			return fmt.Errorf("the hypothesis %s classifies inputs by the property %s, which the registry doesn't list, where a package registers the property of each hypothesis it registers", c.Name, h.Property)
		}
		if len(h.Predictions) == 0 {
			return fmt.Errorf("the hypothesis %s has no predictions, where registration refuses a hypothesis that predicts nothing", c.Name)
		}
		for i, p := range h.Predictions {
			switch {
			case p.Test == "":
				return fmt.Errorf("the hypothesis %s has a prediction of no test, where each prediction names its test", c.Name)
			case slices.ContainsFunc(h.Predictions[:i], func(o Prediction) bool { return o.Test == p.Test }):
				return fmt.Errorf("the hypothesis %s has two predictions of %s, where a hypothesis has one prediction per test", c.Name, p.Test)
			case p.P == "" && p.AntiP == "" && !p.SameOutcome:
				return fmt.Errorf("the hypothesis %s's prediction of %s predicts nothing, where registration refuses one that does", c.Name, p.Test)
			}
		}
		if h.Predicate == nil {
			continue
		}
		if o, ok := predicated[h.Property]; ok {
			return fmt.Errorf("the hypotheses %s and %s both classify inputs by a predicate for the property %s, where a corpus root has one predicate per property", o, c.Name, h.Property)
		}
		predicated[h.Property] = c.Name
		what := "predicate of the hypothesis"
		for i, d := range h.Predicate.Corpora {
			if slices.Contains(h.Predicate.Corpora[:i], d) {
				return fmt.Errorf("the %s %s runs over testdata/%s/ twice, where a registry lists each corpus a predicate runs over once", what, c.Name, d)
			}
		}
		if err := checkPathsOf(converters, what, c.Name, false, h.Predicate.Corpora, h.Predicate.Paths); err != nil {
			return err
		}
	}
	return nil
}

// checkPaths reports the first test, suite or converter, owned or used,
// whose paths the update couldn't have written.
func (r *Registry) checkPaths() error {
	converters := map[string]bool{}
	for _, l := range r.Converters {
		converters[l.Name] = true
	}
	for _, s := range r.Suites {
		if err := checkPathsOf(converters, "suite", s.Name, s.Consumes.Name == RawInput, s.Corpora, s.Paths); err != nil {
			return err
		}
	}
	for _, l := range r.Converters {
		if err := checkPathsOf(converters, "converter", l.Name, false, l.Corpora, l.Paths); err != nil {
			return err
		}
	}
	return nil
}

// checkPathsOf reports paths the update couldn't have written, of what is
// named kind and name: paths not one from each of its corpora, in their
// order, or one that names a converter not in converters, or one converter
// twice, or, for a test, the test itself, or that names a converter where
// raw says it runs over the raw input view.
func checkPathsOf(converters map[string]bool, kind, name string, raw bool, corpora []string, paths []Path) error {
	from := []string{}
	for _, p := range paths {
		from = append(from, p.Corpus)
	}
	test := kind == "suite" || kind == "converter"
	noun := "test"
	if !test {
		noun = "predicate"
	}
	if !slices.Equal(from, corpora) {
		return fmt.Errorf("the %s %s runs over %s, and has paths from %s, where a registry gives each %s one path from each corpus it runs over, in the same order", kind, name, dirList(corpora), dirList(from), noun)
	}
	for _, p := range paths {
		if raw && len(p.Converters) > 0 {
			return fmt.Errorf("the %s %s consumes the raw input view, and its path from testdata/%s/ names %s, where a suite over the raw input view passes through no converter", kind, name, p.Corpus, strings.Join(p.Converters, ", "))
		}
		for i, l := range p.Converters {
			switch {
			case test && l == name:
				return fmt.Errorf("the %s %s's path from testdata/%s/ names the %s itself, where a test's path names the converters before it", kind, name, p.Corpus, kind)
			case !converters[l]:
				return fmt.Errorf("the %s %s's path from testdata/%s/ names %s, and the registry lists no converter of that name, where every converter on a %s's path is one its package registers", kind, name, p.Corpus, l, noun)
			case slices.Contains(p.Converters[:i], l):
				return fmt.Errorf("the %s %s's path from testdata/%s/ names %s twice, where a %s's path names each converter before it once", kind, name, p.Corpus, l, noun)
			}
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

// checkCrossChecks reports the first cross-check the update couldn't have written:
// one that is also a hypothesis, one that gives fewer than two tests, a
// test that is neither a name nor a pattern, a test twice, names and
// patterns together or * first, and one that lists an empty file name or a
// file twice.
func (r *Registry) checkCrossChecks() error {
	for _, c := range r.Checks {
		cl := c.CrossCheck
		if cl == nil {
			continue
		}
		if c.Hypothesis != nil {
			return fmt.Errorf("the check %s is both a hypothesis and a cross-check, where a check is one or the other, or neither", c.Name)
		}
		if len(cl.Tests) < 2 {
			return fmt.Errorf("the cross-check %s names fewer than two tests, where a cross-check relates two tests or more", c.Name)
		}
		for i, t := range cl.Tests {
			switch {
			case !archive.ValidName(t) && !crosscheck.IsPattern(t):
				return fmt.Errorf("the cross-check %s gives the test %q, which is neither a test's name nor a pattern, where a cross-check gives each of its tests by one or the other", c.Name, t)
			case slices.Contains(cl.Tests[:i], t):
				return fmt.Errorf("the cross-check %s gives the test %s twice, where a cross-check gives each of its tests once", c.Name, t)
			case crosscheck.IsPattern(t) != crosscheck.IsPattern(cl.Tests[0]):
				return fmt.Errorf("the cross-check %s gives %s and %s, a name and a pattern, where a cross-check gives every test by name or every test by pattern", c.Name, cl.Tests[0], t)
			}
		}
		if cl.Tests[0] == crosscheck.Star {
			return fmt.Errorf("the cross-check %s gives * first, where the first pattern picks the tests the cross-check pairs and * would pick every test", c.Name)
		}
		for i, f := range cl.Files {
			switch {
			case f == "":
				return fmt.Errorf("the cross-check %s lists a file with no name, where each file a cross-check compares has a path", c.Name)
			case slices.Contains(cl.Files[:i], f):
				return fmt.Errorf("the cross-check %s lists the file %s twice, where a cross-check lists each file it compares once", c.Name, f)
			}
		}
	}
	return nil
}

// RawInput is the name of the type a suite over the raw input view
// consumes, as [Suite.Consumes] names it: the archives of the one directory
// in its Corpora, with no corpus type. Each language's hypercase gives it
// this one name, whatever its language calls the raw input view's type, and
// records its own type as the Path beside it. A type's own name leaves out
// the package that qualifies it, so no other type's name is fs.FS.
const RawInput = "fs.FS"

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
// declares, which Declare merges.
func (r *Registry) Declarations() []Declaration {
	var ds []Declaration
	for _, s := range r.Suites {
		if s.Consumes.Name == RawInput {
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

// A Head is what a registry records of the package it belongs to, read
// whatever its format's version.
type Head struct {
	Format int `json:"format"`
	// Lang is the language of the hypercase that wrote the registry. It is
	// "" for a registry that records none, as one of an earlier format.
	Lang string `json:"lang"`
	// Harness is the directory of the registry's harness. It is the zero
	// Pkg for a registry that records none, as one of an earlier format.
	Harness root.Pkg `json:"harness"`
	// TestFiles are the patterns of the harness's test files. They are nil
	// for a registry that records none, as one of an earlier format.
	TestFiles   []string        `json:"testFiles"`
	CorpusRoot  root.CorpusRoot `json:"corpusRoot"`
	RootPackage bool            `json:"rootPackage"`
	// UpdateVar names the project's update variable. It is "" for a
	// registry that holds none, as one of a later format might.
	UpdateVar string `json:"updateVar"`
}

// Peek reads a registry's head, whatever its format, so a reader can tell
// where a registry belongs, which corpus root it is of, and whether it is
// stale, before it can read the rest. It is the one reader of a registry's
// head: Parse reads it so too. One that names no corpus root, or names one
// that root.ParseCorpusRoot refuses, or a harness that root.ParsePkg
// refuses, or test file patterns the update couldn't have written, is
// refused as no registry, but one of a newer format is a [*FormatError],
// since its format may record them otherwise.
func Peek(data []byte) (Head, error) {
	var h struct {
		Format      int       `json:"format"`
		Lang        string    `json:"lang"`
		Harness     *string   `json:"harness"`
		TestFiles   *[]string `json:"testFiles"`
		CorpusRoot  *string   `json:"corpusRoot"`
		RootPackage bool      `json:"rootPackage"`
		UpdateVar   string    `json:"updateVar"`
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
	c, err := root.ParseCorpusRoot(*h.CorpusRoot)
	switch {
	case err != nil && h.Format > Format:
		return Head{}, &FormatError{Format: h.Format}
	case err != nil:
		return Head{}, fmt.Errorf("it is not a registry: %w", err)
	}
	var harness root.Pkg
	if h.Harness != nil {
		harness, err = root.ParsePkg(*h.Harness)
		switch {
		case err != nil && h.Format > Format:
			return Head{}, &FormatError{Format: h.Format}
		case err != nil:
			return Head{}, fmt.Errorf("it is not a registry: the harness %w", err)
		}
	}
	var testFiles []string
	if h.TestFiles != nil {
		testFiles = *h.TestFiles
		err := testFilesError(testFiles)
		switch {
		case err != nil && h.Format > Format:
			return Head{}, &FormatError{Format: h.Format}
		case err != nil:
			return Head{}, fmt.Errorf("it is not a registry: %w", err)
		}
	}
	return Head{Format: h.Format, Lang: h.Lang, Harness: harness, TestFiles: testFiles, CorpusRoot: c, RootPackage: h.RootPackage, UpdateVar: h.UpdateVar}, nil
}

// At reports whether a registry found in the testdata/ of p sits where it
// records its harness, so a reader takes it. One that records another
// directory belongs to a nested project, or is a copy, and a reader leaves
// it out. One that records no harness, as one of an earlier format, sits
// where it is found.
func (h Head) At(p root.Pkg) bool {
	return h.Harness == (root.Pkg{}) || h.Harness == p
}

// A StaleError is why a [Set] refuses a registry none of whose test file
// patterns matches a regular file in its package's directory: no test
// compares it with what the package registers, so nothing keeps it so.
type StaleError struct {
	// Patterns are the registry's test file patterns, as it records them.
	Patterns []string
}

func (e *StaleError) Error() string {
	return fmt.Sprintf("its test file patterns, %s, match no regular file in its package's directory, so no test compares it with what the package registers", andList(e.Patterns))
}

// A SetError is a registry [ReadSet] can't take into a corpus root's set.
type SetError struct {
	Path    string   // the registry, by its slash path from the module root
	Package root.Pkg // its package
	// Err is why: a [*StaleError], a [*FormatError], or why Peek or Parse
	// refuses the registry.
	Err error
	// RootUnknown says Peek refused the registry, so which corpus root it
	// records can't be told, and nor can the update that writes it.
	RootUnknown bool
}

func (e *SetError) Error() string { return e.Path + ": " + e.Err.Error() }

func (e *SetError) Unwrap() error { return e.Err }

// SetErrors are the registries [ReadSet] can't take, in their packages'
// order.
type SetErrors []*SetError

func (es SetErrors) Error() string {
	lines := make([]string, len(es))
	for i, e := range es {
		lines[i] = e.Error()
	}
	return strings.Join(lines, "\n")
}

// A Set is the registries of one corpus root in a module's tree, read
// once. Every reader of a corpus root's registries reads them as a Set.
type Set struct {
	Root root.CorpusRoot
	// Regs are the root's registries, in their packages' order.
	Regs []Reg
	// Others are the corpus roots the tree's other registries record,
	// sorted, each once.
	Others []root.CorpusRoot
}

// A Reg is a registry of a [Set], and its package.
type Reg struct {
	Package  root.Pkg
	Registry *Registry
}

// Path is the registry's slash path from the module root.
func (g Reg) Path() string { return PathOf(g.Package) }

// ReadSet reads the registries of the corpus root r from fsys, a module's
// tree, whose root is the module root. It knows no language: what it
// needs of a registry, the registry records. Of each registry FindFS
// finds, it reads the head, whatever its format, and leaves out one that
// records another harness than its package's directory, as a nested
// project's or a copy. Of each other that records r, one of the test file
// patterns its head records must match a test file, and Parse must
// accept the whole registry. It refuses the set with SetErrors, a
// *SetError for each registry it can't take: one whose head Peek refuses,
// marked RootUnknown, since then it can't tell where the registry belongs,
// or which corpus root it records; and, of r's, a *StaleError, one none
// of whose patterns matches, which it tells before it parses the rest,
// and one Parse refuses, a *FormatError among them. A walk FindFS can't
// finish, or a registry or package directory fsys can't read, fails it at
// once with another error, since then what is wrong is the tree's
// reading, not a registry.
func ReadSet(fsys fs.FS, r root.CorpusRoot) (*Set, error) {
	pkgs, err := FindFS(fsys)
	if err != nil {
		return nil, err
	}
	s := &Set{Root: r}
	others := map[root.CorpusRoot]bool{}
	var errs SetErrors
	for _, p := range pkgs {
		refuse := func(err error) { errs = append(errs, &SetError{Path: PathOf(p), Package: p, Err: err}) }
		data, err := fs.ReadFile(fsys, PathOf(p))
		if err != nil {
			return nil, fmt.Errorf("reading %s: %w", PathOf(p), err)
		}
		h, err := Peek(data)
		switch {
		case err != nil:
			errs = append(errs, &SetError{Path: PathOf(p), Package: p, Err: err, RootUnknown: true})
			continue
		case !h.At(p):
			continue
		case h.CorpusRoot != r:
			others[h.CorpusRoot] = true
			continue
		}
		if h.TestFiles != nil {
			tested, err := hasTestFile(fsys, p.Dir(), h.TestFiles)
			switch {
			case err != nil:
				return nil, fmt.Errorf("reading %s: %w", p.Dir(), err)
			case !tested:
				refuse(&StaleError{Patterns: h.TestFiles})
				continue
			}
		}
		g, err := Parse(data)
		if err != nil {
			refuse(err)
			continue
		}
		s.Regs = append(s.Regs, Reg{Package: p, Registry: g})
	}
	if len(errs) > 0 {
		return nil, errs
	}
	for c := range others {
		s.Others = append(s.Others, c)
	}
	slices.SortFunc(s.Others, func(a, b root.CorpusRoot) int { return cmp.Compare(a.String(), b.String()) })
	return s, nil
}

// hasTestFile reports whether one of patterns, a registry's test file
// patterns, matches a test file under the directory dir of fsys, by
// matchFile.
func hasTestFile(fsys fs.FS, dir string, patterns []string) (bool, error) {
	for _, p := range patterns {
		if ok, err := matchFile(fsys, dir, strings.Split(p, "/")); ok || err != nil {
			return ok, err
		}
	}
	return false, nil
}

// matchFile reports whether elems, the elements of a test file pattern,
// match a test file under the directory dir of fsys: the first matches
// the name of an entry of dir, by path.Match, which is a test file, by
// isTestFile, where it is the last element, and else a directory, under
// which the rest match one. An entry's kind is the one dir lists for it,
// so no symbolic link to a directory takes matching out of dir. What fsys
// can't read is the error.
func matchFile(fsys fs.FS, dir string, elems []string) (bool, error) {
	entries, err := fs.ReadDir(fsys, dir)
	if err != nil {
		return false, err
	}
	for _, e := range entries {
		// Parse refuses a pattern that path.Match refuses.
		if ok, _ := path.Match(elems[0], e.Name()); !ok {
			continue
		}
		name := path.Join(dir, e.Name())
		if len(elems) == 1 {
			if ok, err := isTestFile(fsys, name, e.Type()); ok || err != nil {
				return ok, err
			}
			continue
		}
		if !e.IsDir() {
			continue
		}
		if ok, err := matchFile(fsys, name, elems[1:]); ok || err != nil {
			return ok, err
		}
	}
	return false, nil
}

// isTestFile reports whether name, a file of fsys of the type typ, is a
// test file, one each toolchain compiles: a regular file, or a symbolic
// link that resolves to one, by resolvesToFile. What fsys can't read is
// the error.
func isTestFile(fsys fs.FS, name string, typ fs.FileMode) (bool, error) {
	switch {
	case typ.IsRegular():
		return true, nil
	case typ&fs.ModeSymlink == 0:
		return false, nil
	}
	return resolvesToFile(fsys, name)
}

// maxLinks is how many symbolic links resolvesToFile follows before it
// takes the links for a loop, as Linux does.
const maxLinks = 40

// resolvesToFile reports whether name resolves to a regular file of fsys,
// as the operating system resolves a path, an element at a time, through
// each symbolic link, by fs.Lstat and fs.ReadLink, but in fsys alone: a
// link whose target is absolute, or a path that leaves the root of fsys,
// resolves to nothing, as does a missing file, or a loop of links. What
// fsys can't read is the error.
func resolvesToFile(fsys fs.FS, name string) (bool, error) {
	// cur is the directory resolved so far, and todo the elements left to
	// resolve in it.
	cur, todo := ".", strings.Split(name, "/")
	links := 0
	for len(todo) > 0 {
		e := todo[0]
		todo = todo[1:]
		switch e {
		case "", ".":
			continue
		case "..":
			if cur == "." {
				return false, nil
			}
			cur = path.Dir(cur)
			continue
		}
		next := path.Join(cur, e)
		fi, err := fs.Lstat(fsys, next)
		switch {
		case errors.Is(err, fs.ErrNotExist):
			return false, nil
		case err != nil:
			return false, err
		case fi.Mode()&fs.ModeSymlink != 0:
			if links++; links > maxLinks {
				return false, nil
			}
			target, err := fs.ReadLink(fsys, next)
			if err != nil {
				return false, err
			}
			if path.IsAbs(target) {
				return false, nil
			}
			// The target is relative to the link's directory, cur.
			todo = append(strings.Split(target, "/"), todo...)
		case len(todo) == 0:
			return fi.Mode().IsRegular(), nil
		case !fi.IsDir():
			return false, nil
		default:
			cur = next
		}
	}
	// name resolves to a directory, which cur is.
	return false, nil
}

// FindFS returns the package of each registry in fsys, a file system
// whose root is the module root, such as a revision's tree: one at the
// registry's path, PathOf, of each directory root.Packages walks, in its
// order, whatever language's hypercase wrote it.
func FindFS(fsys fs.FS) ([]root.Pkg, error) {
	all, walkErr := root.Packages(fsys)
	var pkgs []root.Pkg
	for _, p := range all {
		ok, err := isFile(fsys, PathOf(p))
		if err != nil {
			return pkgs, err
		}
		if ok {
			pkgs = append(pkgs, p)
		}
	}
	return pkgs, walkErr
}
