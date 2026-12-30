// Package registry reads and writes a package's registry: everything the
// package registers with hypercase, each with its description, and its
// corpus root. It lives at the top of the package's repository, at
// registry.json in the package's harness directory,
// testdata/hypercase/<lang>/<dir>/, named by the package's path from
// there, each / written ~, or _top for the package at the top, so a
// package's registry is one file whatever corpus root it names, and the
// readers of every corpus root of the repository read one directory,
// testdata/hypercase/. Tools read a registry instead of parsing Go.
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
	"github.com/sdboyer/hypercase/internal/conflict"
	"github.com/sdboyer/hypercase/internal/crosscheck"
	"github.com/sdboyer/hypercase/internal/gitfs"
	"github.com/sdboyer/hypercase/internal/root"
)

// Format is the version of what a registry records and of what an update
// writes, in its harness directory, and where. It changes on any change to
// either.
const Format = 23

// DirOf returns the harness directory of the package in pkg, of the
// language lang, where its update writes everything it writes, a slash
// path from the repository's top: testdata/hypercase/<lang>/<harness>,
// named as pkg.HarnessDir names it.
func DirOf(lang string, pkg root.RepoDir) string {
	return path.Join(root.Registries, lang, pkg.HarnessDir())
}

// PathOf returns the path of the registry of the package in pkg, of the
// language lang, a slash path from the repository's top: the
// registry.json of its harness directory, as DirOf names it.
func PathOf(lang string, pkg root.RepoDir) string {
	return path.Join(DirOf(lang, pkg), root.RegistryFile)
}

// FindingsOf returns the directory of the findings of the corpus checks of
// the package in pkg, of the language lang, a slash path from the
// repository's top: the checks/ of its harness directory, as DirOf names
// it.
func FindingsOf(lang string, pkg root.RepoDir) string {
	return path.Join(DirOf(lang, pkg), archive.ChecksDir)
}

// A Registry is what one package registers. Its path gives its language,
// the language of the hypercase that ran the package's tests and wrote
// it, and its package, the code that registers with hypercase, so it
// records neither.
type Registry struct {
	Format int `json:"format"`
	// CorpusRoot is the package's corpus root, the directory its tests
	// read their inputs under, a slash path from the repository's top.
	// The readers of that corpus root take the registry, and no others.
	CorpusRoot root.RepoDir `json:"corpusRoot"`
	// TestFiles are the patterns of the package's test files, relative to
	// its directory, sorted: slash paths each of whose elements is a pattern in
	// the syntax of path.Match. The language's run writes them by its
	// toolchain's rules, so a reader knows none: a registry none of whose
	// patterns matches a test file, a regular file or a symbolic link to
	// one, is stale, as [ReadSet] reads it. Adding a test file changes no
	// pattern.
	TestFiles []string `json:"testFiles"`
	// Target is the name of the test target whose run wrote the registry,
	// for a Rust package: a crate has one test target that calls
	// hypercase::main, and the run of another target fails on the
	// package's harness directory. A Go package has one test binary, so
	// Go writes none.
	Target string `json:"target,omitempty"`
	// Update is the update that writes the registry.
	Update Update `json:"update"`
	// RootPackage records that the package runs the root-package check
	// for its corpus root.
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

// An Update is the update that writes a registry: a command, and the
// directory to run it in. The language's run that writes the registry
// works both out, by its toolchain's rules, so a reader knows neither: it
// prints them, as a fix that says to run the update names it, and never
// reads the command.
type Update struct {
	// Dir is the directory to run the command in, a slash path from the
	// repository's top.
	Dir root.RepoDir `json:"dir"`
	// Command is the command, on one line, as a shell runs it.
	Command string `json:"command"`
}

// String names the update as a fix says to run it: its command, then in
// its directory, or at the repository's top.
func (u Update) String() string {
	if u.Dir == root.TopDir() {
		return u.Command + " at the repository's top"
	}
	return u.Command + " in " + u.Dir.String()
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
	Dir         string `json:"dir"`
	Description string `json:"description"`
	// Type is the corpus type, as its language writes it, and by its full
	// path.
	Type          TypeName       `json:"type"`
	Perturbations []Perturbation `json:"perturbations"`
}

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
	// Consumes is the type the suite consumes: one spelled RawInput for a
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
// registers. Their findings share checks/ in the package's harness
// directory, so their names are one name space.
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

// Parse parses a registry. One of another format version is a [*FormatError].
// So that every reader of today's registries reads the tests and paths the
// update writes, Parse refuses one the update couldn't have written: it
// records its corpus root and the patterns of its test files, as [Peek] reads
// them; it records its update, with a directory and a command of one line;
// it records each type by a spelling and a path, and spells only a
// suite's input RawInput; it lists each suite and converter under a name of
// its own, each corpus's directory it names is one registration admits, and a
// test runs over each of its corpora once, and its paths are one from each, in
// their order, and name only converters the registry lists, each once, never
// the test itself, and none for a suite over the raw input view; each output
// declaration records one of the statements of Inputs, in a place registration
// admits it; it lists its corpus checks, an empty list for none, each under a
// name of its own; and it records whether each suite has a probe.
func Parse(data []byte) (*Registry, error) {
	if _, err := Peek(data); err != nil {
		return nil, err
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
	(*Registry).checkUpdate,
	(*Registry).checkTypeNames,
	(*Registry).checkNames,
	(*Registry).checkCorpusDirs,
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

// checkUpdate reports a registry that records no update, and an update
// the update couldn't have written, with no directory, or a command that
// is empty or more than one line.
func (r *Registry) checkUpdate() error {
	switch u := r.Update; {
	case u == Update{}:
		return errors.New("the registry records no update, where a registry records the update that writes it: the directory to run it in, from the repository's top, and its command")
	case u.Dir == root.RepoDir{}:
		return errors.New("the registry records its update with no directory, where a registry records the update that writes it: the directory to run it in, from the repository's top, and its command")
	case u.Command == "":
		return errors.New("the registry records its update with no command, where a registry records the update that writes it: the directory to run it in, from the repository's top, and its command")
	case strings.ContainsAny(u.Command, "\r\n"):
		return fmt.Errorf("the registry records its update with the command %q, of more than one line, where an update's command is one line", u.Command)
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

// testFilesError reports the first of a registry's test file patterns
// the update couldn't have written, and a registry that records none: a
// pattern that isn't a slash path relative to the package's directory,
// fs.ValidPath's, other than ., one of whose elements isn't a pattern in
// the syntax of path.Match, and one listed twice.
func testFilesError(ps []string) error {
	if len(ps) == 0 {
		return errors.New("the registry records no test file patterns, where a registry records the patterns of its package's test files")
	}
	for i, p := range ps {
		if !validTestFiles(p) {
			return fmt.Errorf("the registry records the test file pattern %q, where each is a slash path relative to the package's directory, other than ., each of whose elements is a pattern in the syntax of path.Match", p)
		}
		if slices.Contains(ps[:i], p) {
			return fmt.Errorf("the registry records the test file pattern %s twice, where it records each once", p)
		}
	}
	return nil
}

// validTestFiles reports whether p is a test file pattern a registry
// records, as testFilesError says.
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

// A namedType is a type a registry names, and what names it, as a
// disagreement says: "the input of the converter parse". suite records a
// suite's input, the one type that may be the raw input view.
type namedType struct {
	what  string
	t     TypeName
	suite bool
}

// namedTypes returns each type the registry names, as often as it names
// it: each corpus type, each suite's input, each converter's input and
// product, and each predicate's input, in that order.
func (r *Registry) namedTypes() []namedType {
	var out []namedType
	for _, t := range r.Types {
		out = append(out, namedType{"the corpus type of testdata/" + t.Dir + "/", t.Type, false})
	}
	for _, s := range r.Suites {
		out = append(out, namedType{"the input of the suite " + s.Name, s.Consumes, true})
	}
	for _, l := range r.Converters {
		out = append(out, namedType{"the input of the converter " + l.Name, l.Input, false}, namedType{"the product of the converter " + l.Name, l.Product, false})
	}
	for _, c := range r.Checks {
		if c.Hypothesis != nil && c.Hypothesis.Predicate != nil {
			out = append(out, namedType{"the input of the predicate of the hypothesis " + c.Name, c.Hypothesis.Predicate.Consumes, false})
		}
	}
	return out
}

// checkTypeNames reports the first type the registry names that the
// update couldn't have written: one with no spelling or no path, and one
// spelled RawInput that isn't a suite's input.
func (r *Registry) checkTypeNames() error {
	for _, n := range r.namedTypes() {
		switch {
		case n.t.Spelling == "" || n.t.Path == "":
			return fmt.Errorf("the registry records %s with the spelling %q and the path %q, where a registry records each type by its spelling and its path", n.what, n.t.Spelling, n.t.Path)
		case n.t.Spelling == RawInput && !n.suite:
			return fmt.Errorf("the registry records %s as %s, where only a suite consumes the raw input view", n.what, RawInput)
		}
	}
	return nil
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
		return fmt.Errorf("%s %q, where a corpus's directory has a name that follows the naming rule, %s, other than %s, the directory of corpus checks' findings, and %s, that of the repository's registries", what, dir, archive.NameRule, archive.ChecksDir, archive.RegistriesDir)
	}
	for _, t := range r.Types {
		if !archive.ValidCorpusDir(t.Dir) {
			return refused(fmt.Sprintf("the corpus type %s declares the directory", t.Type), t.Dir)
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
		if err := checkPathsOf(converters, "suite", s.Name, s.Raw(), s.Corpora, s.Paths); err != nil {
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

// RawInput is the spelling of the raw input view, the type a suite over
// it consumes, as [Suite.Consumes] records it in every language: the
// archives of the one directory in its Corpora, with no corpus type. Its
// path is the type of an input view in the suite's language. No type a
// language writes is spelled so.
const RawInput = "raw"

// A TypeName is a type as a registry records it: its spelling, as its
// language writes it, such as *sheet.Parsed in Go or Box<sheet::Parsed> in
// Rust, and its full path, which tells it from every other type of its
// language, such as *example.com/sheet.Parsed. Within a language, a type is
// its path.
type TypeName struct {
	Spelling string `json:"spelling"`
	Path     string `json:"path"`
}

// String names the type as a disagreement does: its spelling, then its
// path in parentheses.
func (n TypeName) String() string { return n.Spelling + " (" + n.Path + ")" }

// Raw reports whether the suite consumes the raw input view.
func (s Suite) Raw() bool { return s.Consumes.Spelling == RawInput }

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
		if s.Raw() {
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

// A Head is what a registry records of its package, which a reader reads
// before the rest.
type Head struct {
	// CorpusRoot is the package's corpus root, a slash path from the
	// repository's top.
	CorpusRoot root.RepoDir
	// TestFiles are the patterns of the package's test files.
	TestFiles []string
}

// Peek reads a registry's head, so a reader can tell whose registry it is,
// and whether it is stale, before it reads the rest. It is the one reader
// of a registry's head: Parse reads it so too. It reads the format first:
// one with none is no registry, and one of another format than Format is
// a [*FormatError], since its format may record its head otherwise. Of
// today's format, it refuses as no registry one that records no corpus
// root, or a corpus root root.ParseRepoDir refuses, or test file patterns
// the update couldn't have written: a pattern that isn't a slash path
// relative to the package's directory, fs.ValidPath's, other than ., one
// of whose elements isn't a pattern in the syntax of path.Match, one listed
// twice, and none. A file that isn't JSON and has git's conflict markers,
// as conflict.Find finds them, is a *conflict.Error, with no path, which
// says how to end the conflict.
func Peek(data []byte) (Head, error) {
	var f struct {
		Format int `json:"format"`
	}
	if err := json.Unmarshal(data, &f); err != nil {
		if off, ok := conflict.Find(data); ok {
			return Head{}, &conflict.Error{Offset: off}
		}
		return Head{}, fmt.Errorf("it is not a registry: %w", err)
	}
	switch {
	case f.Format < 1:
		return Head{}, errors.New("it is not a registry: it holds no format version")
	case f.Format != Format:
		return Head{}, &FormatError{Format: f.Format}
	}
	var h struct {
		CorpusRoot *string   `json:"corpusRoot"`
		TestFiles  *[]string `json:"testFiles"`
	}
	if err := json.Unmarshal(data, &h); err != nil {
		return Head{}, fmt.Errorf("it is not a registry: %w", err)
	}
	if h.CorpusRoot == nil {
		return Head{}, errors.New("it is not a registry: it records no corpus root, where a registry records its package's corpus root, from the repository's top")
	}
	corpusRoot, err := root.ParseRepoDir(*h.CorpusRoot)
	if err != nil {
		return Head{}, fmt.Errorf("it is not a registry: the corpus root %w", err)
	}
	var testFiles []string
	if h.TestFiles != nil {
		testFiles = *h.TestFiles
	}
	if err := testFilesError(testFiles); err != nil {
		return Head{}, fmt.Errorf("it is not a registry: %w", err)
	}
	return Head{CorpusRoot: corpusRoot, TestFiles: testFiles}, nil
}

// A StaleError is why a [Set] refuses a registry none of whose test file
// patterns matches a test file in its package's directory: no test
// compares it with what the package registers, so nothing keeps it so.
// Each language's run refuses to write such a registry, by
// [PackageTested], so a package has one only once its test files are
// gone, as where the package moved to another directory.
type StaleError struct {
	// Patterns are the registry's test file patterns, as it records them.
	Patterns []string
}

func (e *StaleError) Error() string {
	return fmt.Sprintf("its test file patterns, %s, match no regular file, or link to one, in its package's directory, so no test compares it with what the package registers", andList(e.Patterns))
}

// A TempError is why a [Set] refuses a temp file a write left in a
// language's directory of registries, as archive.IsTemp tells one, where
// no write is running: the write was cut short, so the file is no
// registry's. One in the language's directory is the temp directory of a
// package's first update, which makes the harness directory with its
// registry in it.
type TempError struct{}

func (*TempError) Error() string { return "it is a temp file left by a write that was cut short" }

// A NoRegistryError is why a [Set] refuses a harness directory with no
// registry.json. Temp says the directory has a temp file a write of one
// left, as where an update wrote one there and was cut short.
type NoRegistryError struct{ Temp bool }

func (e *NoRegistryError) Error() string {
	if e.Temp {
		return "it has no " + root.RegistryFile + ", the package's registry, only a temp file a write of it left"
	}
	return "it has no " + root.RegistryFile + ", the package's registry"
}

// A FlatError is why a [Set] refuses a regular file in a language's
// directory under testdata/hypercase/, where each package's registry is
// the registry.json of its harness directory. Err is the [*FormatError] of
// a registry of another format, or nil for a file that is no registry.
type FlatError struct{ Err error }

func (e *FlatError) Error() string {
	if e.Err != nil {
		return fmt.Sprintf("it is a registry, of another format: %v, and a language's directory has only a harness directory for each package, with the package's registry, %s, in it", e.Err, root.RegistryFile)
	}
	return fmt.Sprintf("it is no registry's file: a language's directory has only a harness directory for each package, with the package's registry, %s, in it", root.RegistryFile)
}

func (e *FlatError) Unwrap() error { return e.Err }

// flat returns why a regular file in a language's directory, of the given
// bytes, is no registry, as a [*FlatError]: of another format, as Peek
// finds it, or no registry at all.
func flat(data []byte) error {
	var fe *FormatError
	if _, err := Peek(data); errors.As(err, &fe) {
		return &FlatError{Err: fe}
	}
	return &FlatError{}
}

// A LinkError is why a [Set] refuses a registry whose package's path from
// the repository's top goes through a symbolic link, as [PackageLink]
// finds one: a reader of the files on disk follows the link to the
// package's test files, and a revision's tree has no files under a link,
// so a reader of a revision finds none. Each language's run refuses to
// write such a registry, so no update writes it.
type LinkError struct {
	Package root.RepoDir // the registry's package
	// Link is the symbolic link, by its path from the repository's top,
	// as the package's path names it.
	Link string
}

func (e *LinkError) Error() string {
	return fmt.Sprintf("its package's path, %s, goes through the symbolic link %s, and a revision's tree has no files under a link, so only a reader of the files on disk would find the package's test files", e.Package, e.Link)
}

// An OutsideError is why a [Set] refuses a registry whose package's
// directory is in another git repository, nested in the one whose top has
// the registry, as [PackageRepo] finds it, as where the package lies in a
// submodule. A reader of the repository can't match its test files, nor
// tell whose registry it is. Each language's run refuses to write such a
// registry, so no update writes it.
type OutsideError struct {
	Package root.RepoDir // the registry's package
	// Repo is the top of the nested repository that the package's
	// directory is in, by its path from the top, as the package's path
	// names it.
	Repo string
}

func (e *OutsideError) Error() string {
	return fmt.Sprintf("its package's directory, %s, is outside the tree it is read from, in the git repository %s nested in it, and no revision of the tree has that repository's files", e.Package, e.Repo)
}

// A RootError is why a [Set] refuses a registry whose corpus root a
// reader of a revision's tree can't read as a reader of the files on disk
// does, as [CheckRoot] finds it: the corpus root's path from the top goes
// through a symbolic link, under which a revision's tree has no files, or
// into a git repository nested in the one whose top has the registry,
// whose files no commit has. Each language's run refuses to write such a
// registry, so no update writes it.
type RootError struct {
	Root root.RepoDir // the corpus root the registry names
	// Link is the symbolic link, or Repo the top of the nested repository,
	// that the corpus root's path goes through first, by its path from the
	// top. One of them is empty.
	Link, Repo string
}

func (e *RootError) Error() string {
	if e.Link != "" {
		return fmt.Sprintf("its corpus root's path, %s, goes through the symbolic link %s, and a revision's tree has no files under a link, so only a reader of the files on disk would find the corpus root's inputs", e.Root, e.Link)
	}
	return fmt.Sprintf("its corpus root, %s, is outside the tree it is read from, in the git repository %s nested in it, and no revision of the tree has that repository's files", e.Root, e.Repo)
}

// A SetError is a file [ReadSet] can't take into a corpus root's set.
type SetError struct {
	Path string // the file, by its slash path from the repository's top
	// Err is why: a [*StaleError], a [*FormatError], a [*TempError], a
	// [*LinkError], an [*OutsideError], a [*RootError], a
	// [*conflict.Error], with the file's path, why the file is no
	// registry's, or why Peek or Parse refuses the registry.
	Err error
	// Unowned says no update writes the file: it is no registry's file, by
	// its place or its name, or a temp file a write left, or Peek refuses
	// it, but for git's conflict markers in a registry, which its update
	// writes, so a reader can't tell what corpus root it names, or which update
	// writes it, or its package's path goes through a symbolic link, or
	// into another repository nested in this one, or its corpus root is
	// one a [*RootError] refuses.
	Unowned bool
	// Lang and Package are the registry's language and package, as the
	// file's path names them, where Unowned is false: the update that
	// writes the file is that package's, in that language.
	Lang    string
	Package root.RepoDir
}

// Error is the file's path and why, or, for a [*conflict.Error], which
// names the file, why alone.
func (e *SetError) Error() string {
	if errors.As(e.Err, new(*conflict.Error)) {
		return e.Err.Error()
	}
	return e.Path + ": " + e.Err.Error()
}

func (e *SetError) Unwrap() error { return e.Err }

// SetErrors are the files [ReadSet] can't take, in their paths' order.
type SetErrors []*SetError

func (es SetErrors) Error() string {
	lines := make([]string, len(es))
	for i, e := range es {
		lines[i] = e.Error()
	}
	return strings.Join(lines, "\n")
}

// A Set is the registries of one corpus root, read once. Every reader of a
// corpus root's registries reads them as a Set.
type Set struct {
	// Regs are the root's registries, in their harnesses' order, as
	// root.CompareHarness orders them, and by language for one harness.
	Regs []Reg
	// Roots are the corpus roots the repository's registries name, each
	// once, in order: the set's own among them, where it has a registry,
	// and those the archive walk of its testdata/ passes over.
	Roots []root.RepoDir
}

// A Reg is a registry of a [Set], with its language and its package, as
// its path gives them.
type Reg struct {
	Lang string
	// Dir is the package's directory, a slash path from the repository's
	// top, which names the registry's file.
	Dir root.RepoDir
	// Package is the package's harness: its directory, from the corpus
	// root the registry names.
	Package  root.Harness
	Registry *Registry
}

// Path is the registry's slash path from the repository's top.
func (g Reg) Path() string { return PathOf(g.Lang, g.Dir) }

// A head is a registry whose head Peek read, before its package's test
// files are matched and the rest is parsed.
type head struct {
	lang string
	pkg  root.RepoDir
	h    Head
	data []byte
}

// readHeads reads the head of each registry of the repository whose top is
// fsys's root, by Peek, from its testdata/hypercase/, for ReadSet and
// ReadRoots, and gives a *SetError for each file whose head it can't read,
// as ReadSet says, in errs. A directory or a file fsys can't read is err,
// and so is testdata/ or testdata/hypercase/ as a symbolic link, which a
// reader of the files on disk follows, and under which a revision's tree
// has no files, so that every reader refuses the link alike.
func readHeads(fsys fs.FS, inFlight bool) (heads []head, errs SetErrors, err error) {
	for _, p := range []string{path.Dir(root.Registries), root.Registries} {
		switch fi, err := fs.Lstat(fsys, p); {
		case errors.Is(err, fs.ErrNotExist):
			return nil, nil, nil
		case err != nil:
			return nil, nil, readErr(p, err)
		case fi.Mode()&fs.ModeSymlink != 0:
			return nil, nil, fmt.Errorf("%s is a symbolic link, and a revision's tree has no files under a link, so only a reader of the files on disk would find the repository's registries under it", p)
		}
	}
	langs, err := fs.ReadDir(fsys, root.Registries)
	if err != nil {
		return nil, nil, readErr(root.Registries, err)
	}
	unowned := func(p string, err error) { errs = append(errs, &SetError{Path: p, Err: err, Unowned: true}) }
	for _, l := range langs {
		lp := path.Join(root.Registries, l.Name())
		switch {
		case !l.IsDir():
			unowned(lp, fmt.Errorf("it is no registry's file: %s has a directory for each language, of its registries", root.Registries))
			continue
		case !archive.ValidName(l.Name()):
			unowned(lp, fmt.Errorf("its name, %q, breaks the naming rule, %s, which a language's directory of registries follows", l.Name(), archive.NameRule))
			continue
		}
		entries, err := fs.ReadDir(fsys, lp)
		if err != nil {
			return nil, nil, readErr(lp, err)
		}
		for _, f := range entries {
			fp := path.Join(lp, f.Name())
			switch {
			case archive.IsTemp(f.Name()) && inFlight:
				continue
			case archive.IsTemp(f.Name()):
				unowned(fp, &TempError{})
				continue
			case f.Type().IsRegular():
				data, err := fs.ReadFile(fsys, fp)
				if err != nil {
					return nil, nil, readErr(fp, err)
				}
				unowned(fp, flat(data))
				continue
			}
			pkg, ok := root.PackageOfHarnessDir(f.Name())
			if !ok || !f.IsDir() {
				unowned(fp, fmt.Errorf("it is no harness directory: a package's harness directory is a directory, named by %s", root.HarnessDirRule))
				continue
			}
			rp := path.Join(fp, root.RegistryFile)
			switch fi, err := fs.Lstat(fsys, rp); {
			case errors.Is(err, fs.ErrNotExist):
				es, err := fs.ReadDir(fsys, fp)
				if err != nil {
					return nil, nil, readErr(fp, err)
				}
				unowned(fp, &NoRegistryError{Temp: slices.ContainsFunc(es, func(e fs.DirEntry) bool {
					return archive.IsTempOf(e.Name(), root.RegistryFile)
				})})
				continue
			case err != nil:
				return nil, nil, readErr(rp, err)
			case !fi.Mode().IsRegular():
				unowned(rp, fmt.Errorf("it is no registry: a registry is a regular file"))
				continue
			}
			temps, err := fs.ReadDir(fsys, fp)
			if err != nil {
				return nil, nil, readErr(fp, err)
			}
			for _, e := range temps {
				if archive.IsTempOf(e.Name(), root.RegistryFile) && !inFlight {
					unowned(path.Join(fp, e.Name()), &TempError{})
				}
			}
			data, err := fs.ReadFile(fsys, rp)
			if err != nil {
				return nil, nil, readErr(rp, err)
			}
			h, err := Peek(data)
			ce := (*conflict.Error)(nil)
			switch {
			case errors.As(err, &ce):
				ce.Path = rp
				fallthrough
			case errors.As(err, new(*FormatError)):
				errs = append(errs, &SetError{Path: rp, Err: err, Lang: l.Name(), Package: pkg})
				continue
			case err != nil:
				unowned(rp, err)
				continue
			}
			heads = append(heads, head{lang: l.Name(), pkg: pkg, h: h, data: data})
		}
	}
	return heads, errs, nil
}

// ReadRoots returns the corpus roots the registries of the repository
// whose top is fsys's root name, each once, in order, as a command reads
// them to find its corpus root, by root.NearestRoot. It reads and checks
// every registry, as ReadSet does, and refuses with SetErrors each file
// ReadSet refuses, so a file no reader takes fails the finding of every
// corpus root, as it fails every reader.
func ReadRoots(fsys fs.FS) ([]root.RepoDir, error) {
	s, err := ReadSet(fsys, root.RepoDir{}, false)
	if err != nil {
		return nil, err
	}
	return s.Roots, nil
}

// rootsOf returns the corpus roots heads name, each once, in order.
func rootsOf(heads []head) []root.RepoDir {
	var roots []root.RepoDir
	for _, hd := range heads {
		if !slices.Contains(roots, hd.h.CorpusRoot) {
			roots = append(roots, hd.h.CorpusRoot)
		}
	}
	slices.SortFunc(roots, func(a, b root.RepoDir) int { return strings.Compare(a.Dir(), b.Dir()) })
	return roots
}

// ReadSet reads the registries of the corpus root c, a directory of the
// repository whose top is fsys's root, from the repository's
// testdata/hypercase/: every language's, in a directory there named by the
// language, each the registry.json of a harness directory named by its
// package, as root.PackageOfHarnessDir reads the name. It walks no tree, and knows no language: what it needs
// of a registry, the registry and its path record. It reads and checks
// every registry there, whatever corpus root it names, and takes those
// that name c, so a file it can't take fails every reader of every corpus
// root of the repository.
//
// Of each registry, it reads the head, by Peek. One of its test file
// patterns must match a test file in its package's directory, CheckRoot
// must accept its corpus root, and Parse must accept the whole registry. A
// package whose path goes through a symbolic link, as PackageLink finds
// one, is a *LinkError, and one whose path goes into a git repository
// nested in fsys, as PackageRepo finds one, is an *OutsideError, whatever
// tree fsys is. A corpus root CheckRoot refuses is a *RootError. A temp file a write
// left in a language's directory, as archive.IsTemp tells one, is a
// *TempError, unless inFlight says that writes may be running there, as
// during an update, where other packages write: it passes over a temp file
// then, since it may be one of theirs. A repository with no
// testdata/hypercase/ has no registry.
//
// It refuses the set with SetErrors, a *SetError for each file it can't take,
// in their paths' order. One that is no registry's file, by its place or its
// name, or a temp file, or whose head Peek refuses, or whose package's path
// goes through a link, or into a nested repository, or whose corpus root
// CheckRoot refuses, is marked Unowned, since no update writes it. One none
// of whose patterns matches is a *StaleError, which it tells, as it tells a
// link, before it checks the corpus root and parses the rest. One Parse
// refuses, a *FormatError among them, is the error Parse gives. A directory or
// a file fsys can't read fails it at once with another error, which names it
// by its path from the repository's top, since then what is wrong is the
// tree's reading, not a registry.
//
// It matches each package's test files within fsys, so a symbolic link
// among them resolves alike whatever tree a reader reads them from.
func ReadSet(fsys fs.FS, c root.RepoDir, inFlight bool) (*Set, error) {
	heads, errs, err := readHeads(fsys, inFlight)
	if err != nil {
		return nil, err
	}
	s := &Set{Roots: rootsOf(heads)}
	for _, hd := range heads {
		p := PathOf(hd.lang, hd.pkg)
		refuse := func(err error) { errs = append(errs, &SetError{Path: p, Err: err, Lang: hd.lang, Package: hd.pkg}) }
		switch link, err := PackageLink(fsys, hd.pkg); {
		case err != nil:
			return nil, readErr(hd.pkg.Dir(), err)
		case link != "":
			errs = append(errs, &SetError{Path: p, Err: &LinkError{Package: hd.pkg, Link: link}, Unowned: true})
			continue
		}
		switch repo, err := PackageRepo(fsys, hd.pkg); {
		case err != nil:
			return nil, readErr(hd.pkg.Dir(), err)
		case repo != "":
			errs = append(errs, &SetError{Path: p, Err: &OutsideError{Package: hd.pkg, Repo: repo}, Unowned: true})
			continue
		}
		tested, err := PackageTested(fsys, hd.pkg, hd.h.TestFiles)
		switch {
		case err != nil:
			return nil, readErr(hd.pkg.Dir(), err)
		case !tested:
			refuse(&StaleError{Patterns: hd.h.TestFiles})
			continue
		}
		switch re, err := CheckRoot(fsys, hd.h.CorpusRoot); {
		case err != nil:
			return nil, readErr(hd.h.CorpusRoot.Dir(), err)
		case re != nil:
			errs = append(errs, &SetError{Path: p, Err: re, Unowned: true})
			continue
		}
		g, err := Parse(hd.data)
		if err != nil {
			refuse(err)
			continue
		}
		if g.CorpusRoot == c {
			s.Regs = append(s.Regs, Reg{Lang: hd.lang, Dir: hd.pkg, Package: root.HarnessOf(c, hd.pkg), Registry: g})
		}
	}
	if len(errs) > 0 {
		slices.SortStableFunc(errs, func(a, b *SetError) int { return strings.Compare(a.Path, b.Path) })
		return nil, errs
	}
	slices.SortStableFunc(s.Regs, func(a, b Reg) int {
		return cmp.Or(root.CompareHarness(a.Package, b.Package), strings.Compare(a.Lang, b.Lang))
	})
	return s, nil
}

// PackageLink returns the first directory of the path of the package in
// pkg, from the repository's top, fsys's root, that is a symbolic link, by
// its path from the top, or "" where none is, or where the top of another
// git repository comes first, as packageWay finds them. It finds a link
// alike in every tree: on disk, where a reader follows the link, and in a
// revision's tree, which has no files under it. A language's run asks it
// of the package it writes the registry of, and [ReadSet] of each
// registry's package. What fsys can't read is the error.
func PackageLink(fsys fs.FS, pkg root.RepoDir) (string, error) {
	p, repo, err := packageWay(fsys, pkg)
	if repo {
		return "", err
	}
	return p, err
}

// PackageRepo returns the first directory of the path of the package in
// pkg, from the repository's top, fsys's root, that is the top of another
// git repository, nested in fsys, by its path from the top, or "" where
// none is, or where a symbolic link comes first, as packageWay finds them.
// It finds a repository alike in every tree: on disk, and in a working
// tree, where a reader finds the repository's files, and in a commit's
// tree, which has none of them. A language's run asks it of the package it
// writes the registry of, and [ReadSet] of each registry's package. What
// fsys can't read is the error.
func PackageRepo(fsys fs.FS, pkg root.RepoDir) (string, error) {
	p, repo, err := packageWay(fsys, pkg)
	if !repo {
		return "", err
	}
	return p, err
}

// packageWay returns the first directory of the path of pkg, a package's
// directory or a corpus root, from the repository's top, fsys's root, that
// is a symbolic link or the top of another git repository, by its path
// from the top, and whether it is a repository's top, or "" where none is.
// A directory of the path that is gone, or is no directory, ends it. It reads each by fs.Lstat,
// which follows no link. A directory is the top of another repository
// where a root.GitEntry is in it, as on disk and in a working tree, and a
// submodule, of the mode gitfs.ModeSubmodule, is one in a commit's tree.
// What fsys can't read is the error.
func packageWay(fsys fs.FS, pkg root.RepoDir) (p string, repo bool, err error) {
	if pkg.Dir() == "." {
		return "", false, nil
	}
	p = "."
	for _, e := range strings.Split(pkg.Dir(), "/") {
		p = path.Join(p, e)
		fi, err := fs.Lstat(fsys, p)
		switch {
		case errors.Is(err, fs.ErrNotExist):
			return "", false, nil
		case err != nil:
			return "", false, err
		case fi.Mode()&fs.ModeSymlink != 0:
			return p, false, nil
		case fi.Mode().Type() == gitfs.ModeSubmodule:
			return p, true, nil
		case !fi.IsDir():
			return "", false, nil
		}
		switch _, err := fs.Lstat(fsys, path.Join(p, root.GitEntry)); {
		case err == nil:
			return p, true, nil
		case !errors.Is(err, fs.ErrNotExist):
			return "", false, err
		}
	}
	return "", false, nil
}

// CheckRoot returns a *RootError where the path of the corpus root c, from
// the top of the repository, fsys's root, goes through a symbolic link, or
// into a git repository nested in fsys, as packageWay finds them, so that
// a reader of the files on disk would find inputs that no reader of a
// revision's tree finds. A corpus root that is gone passes, as one with
// no files does: git records no empty directory, so a commit has no
// directory of a corpus root with no inputs yet. A language's run asks it
// of the corpus root it writes a registry for, and [ReadSet] of each
// registry's. What fsys can't read is the error.
func CheckRoot(fsys fs.FS, c root.RepoDir) (*RootError, error) {
	switch p, repo, err := packageWay(fsys, c); {
	case err != nil || p == "":
		return nil, err
	case repo:
		return &RootError{Root: c, Repo: p}, nil
	default:
		return &RootError{Root: c, Link: p}, nil
	}
}

// PackageTested reports whether one of patterns, the test file patterns
// of a registry of the package in pkg, matches a test file in pkg, a
// directory of the repository whose top is fsys's root, as [ReadSet]
// matches them, by hasTestFile. A language's run asks it of the registry
// it writes, and ReadSet of each registry it reads, so a run writes no
// registry that a reader refuses as stale. What fsys can't read is the
// error.
func PackageTested(fsys fs.FS, pkg root.RepoDir, patterns []string) (bool, error) {
	return hasTestFile(fsys, pkg.Dir(), patterns)
}

// readErr is the error fsys gave reading p, or a file under it, a slash
// path from the repository's top: what failed, named by p, whatever tree
// fsys is, and why.
func readErr(p string, err error) error {
	var pe *fs.PathError
	if errors.As(err, &pe) {
		err = pe.Err
	}
	return fmt.Errorf("reading %s: %w", p, err)
}

// hasTestFile reports whether one of patterns, a registry's test file
// patterns, matches a test file under the directory dir of fsys, by
// matchFile. Where dir is gone, or is no directory, none does.
func hasTestFile(fsys fs.FS, dir string, patterns []string) (bool, error) {
	switch fi, err := fs.Stat(fsys, dir); {
	case errors.Is(err, fs.ErrNotExist):
		return false, nil
	case err != nil:
		return false, err
	case !fi.IsDir():
		return false, nil
	}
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
