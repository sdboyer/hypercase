package archive

import (
	"cmp"
	"errors"
	"fmt"
	"io/fs"
	"strings"
)

// An InputID names one of an archive's inputs: its base, one of its
// hand-written variants, or a perturbation's variant. The zero InputID is
// the base. Only [ParseInput], [SplitInput], [VariantID] and
// [PerturbationID] make another.
type InputID struct {
	kind string // "", Variant or Perturbation
	name string
}

// VariantID names the hand-written variant of the given name, whose
// sections are under variant/<name>/. The name is one the naming rule
// accepts; [ParseInput] checks one written in text.
func VariantID(name string) InputID { return InputID{kind: Variant, name: name} }

// PerturbationID names the variant the perturbation of the given name
// makes, whose sections are under perturbation/<name>/. The name is one
// the naming rule accepts; [ParseInput] checks one written in text.
func PerturbationID(name string) InputID { return InputID{kind: Perturbation, name: name} }

// SplitInput splits a name into the input its first elements name and the
// rest: a name under variant/<name>/ or perturbation/<name>/ is that
// variant's, and any other name is the base's, whole. It checks no part
// of the name: [ParseMember] and [ParseInput] do.
func SplitInput(name string) (InputID, string) {
	top, r, _ := strings.Cut(name, "/")
	if top == Variant || top == Perturbation {
		n, rest, _ := strings.Cut(r, "/")
		return InputID{kind: top, name: n}, rest
	}
	return InputID{}, name
}

// ParseInput parses an input's name, as [InputID.String] writes it: "" for
// the base, or variant/<name> or perturbation/<name>, with a name the
// naming rule accepts.
func ParseInput(s string) (InputID, error) {
	id, _ := SplitInput(s)
	switch {
	case id.String() != s:
		return InputID{}, fmt.Errorf("%q names no input: an input is the base, named \"\", or a variant, named %s/<name> or %s/<name>", s, Variant, Perturbation)
	case !id.IsBase() && !ValidName(id.name):
		return InputID{}, fmt.Errorf("the variant's name, %q, breaks the naming rule: %s", id.name, NameRule)
	}
	return id, nil
}

// Kind is the kind of the input: "" for the base, or [Variant] or
// [Perturbation].
func (id InputID) Kind() string { return id.kind }

// Name is a variant's name, or "" for the base.
func (id InputID) Name() string { return id.name }

// IsBase reports whether id names the base.
func (id InputID) IsBase() bool { return id.kind == "" }

// String names the input as a case's name and the report do, after its
// archive's name: "" for the base, or variant/<name> or
// perturbation/<name>.
func (id InputID) String() string {
	if id.IsBase() {
		return ""
	}
	return id.kind + "/" + id.name
}

// Prefix is what the names of the input's sections start with: "" for the
// base, or variant/<name>/ or perturbation/<name>/.
func (id InputID) Prefix() string {
	if id.IsBase() {
		return ""
	}
	return id.String() + "/"
}

// Compare orders inputs as an archive's are shown: the base first, then
// its hand-written variants, then its perturbations' variants, each by
// name.
func (id InputID) Compare(o InputID) int {
	rank := func(k string) int {
		switch k {
		case Variant:
			return 1
		case Perturbation:
			return 2
		}
		return 0
	}
	return cmp.Or(cmp.Compare(rank(id.kind), rank(o.kind)), cmp.Compare(id.name, o.name))
}

// InDir is what the names of the input's in/ sections start with: in/,
// after the input's prefix.
func (id InputID) InDir() string { return id.Prefix() + In + "/" }

// OutDir is what the names of the input's sections of a test's case start
// with: out/<test>/, after the input's prefix.
func (id InputID) OutDir(test string) string { return id.Prefix() + Out + "/" + test + "/" }

// ViaDir is what the names of the sections of a file converter's product
// in the input start with: via/<converter>/, after the input's prefix.
func (id InputID) ViaDir(converter string) string {
	return id.Prefix() + Via + "/" + converter + "/"
}

// In is the member of the input's in/ that records the file at p, a path
// in its input view: in/<tree>/<file>.
func (id InputID) In(p string) Member { return Member{input: id, top: In, path: p} }

// Out is the member of the input that records the file at p, a path below
// a test's directory, of the test's case: out/<test>/<p>.
func (id InputID) Out(test, p string) Member {
	return Member{input: id, top: Out, test: test, path: p}
}

// Via is the member of the input that records the file at p, a path in
// the file converter's product, of the converter's case:
// via/<converter>/<tree>/<file>.
func (id InputID) Via(converter, p string) Member {
	return Member{input: id, top: Via, test: converter, path: p}
}

// Section is the one member of the input named top, with nothing below
// it: [Flaws], [Properties] or [Gaps]; or a variant's [Delete], a
// hand-written variant's [About], or a perturbation's [Declined].
func (id InputID) Section(top string) Member { return Member{input: id, top: top} }

// A Member is a section's name, taken apart by the grammar of an archive's
// names: the input whose section it is, its top-level name among the
// input's sections, the test or converter whose case it is part of, and
// the path below that. Only [ParseMember] and [InputID]'s methods make
// one.
//
// The grammar is in/<tree>/<file>, out/<test>/<file>,
// via/<converter>/<tree>/<file>, flaws, properties and gaps, each
// optionally after variant/<name>/ or perturbation/<name>/. A hand-written
// variant has about and delete too, and a perturbation's variant has
// delete and declined, but none of flaws, properties and gaps.
type Member struct {
	input InputID
	top   string // In, Out, Via, Flaws, Properties, Gaps, About, Delete or Declined
	test  string // the test of an out/, or the converter of a via/
	path  string // the path below in/, out/<test>/ or via/<converter>/
}

// ParseMember parses a section's name. It refuses a name that breaks the
// grammar, saying how, as [Archive.Check] says it of the section.
func ParseMember(name string) (Member, error) {
	if !fs.ValidPath(name) || name == "." {
		return Member{}, errNotPath
	}
	if top, _, _ := strings.Cut(name, "/"); !topLevel[top] {
		return Member{}, fmt.Errorf("%s is not one of the framework's top-level names (%s)", top, topLevelList())
	}
	id, rest := SplitInput(name)
	if !id.IsBase() {
		if !ValidName(id.name) {
			return Member{}, fmt.Errorf("the variant's name, %q, breaks the naming rule: %s", id.name, NameRule)
		}
		if rest == "" {
			return Member{}, fmt.Errorf("a variant's section belongs under its name, as %s/<name>/<section>", id.kind)
		}
	}
	m := Member{input: id}
	top, below, _ := strings.Cut(rest, "/")
	m.top = top
	switch {
	case top == In:
		return m, m.parseIn(name, below)
	case top == Out:
		return m, m.parseOut(name, below)
	case top == Via:
		return m, m.parseVia(name, below)
	}
	// The rest are one section each: the base's flaws, properties and gaps,
	// which its first element's check left, and a variant's own.
	one := map[string]bool{Flaws: true, Properties: true, Gaps: true}
	switch id.kind {
	case Variant:
		one = map[string]bool{About: true, Delete: true, Flaws: true, Properties: true, Gaps: true}
	case Perturbation:
		one = map[string]bool{Delete: true, Declined: true}
	}
	switch {
	case one[top] && below == "":
		return m, nil
	case one[top]:
		return Member{}, fmt.Errorf("%s is one section, with nothing below it", top)
	case id.kind == Variant:
		return Member{}, fmt.Errorf("%s is not one of a hand-written variant's sections: about, in, delete, flaws, properties, gaps, via and out", top)
	}
	return Member{}, fmt.Errorf("%s is not one of a perturbation's sections: in, delete, declined, via and out, none of them hand-written", top)
}

// errNotPath is [ParseMember]'s refusal of a name that is no slash path,
// and so no file tree's, which [Conflicts] can't compare with others.
var errNotPath = errors.New("the name is not a valid slash path")

// dirOf is the directory of a name's part below in/, out/ or via/, rest,
// as a message writes it: the name less rest, ending in a slash, a name
// that ends at in, out or via included.
func dirOf(name, rest string) string {
	dir := strings.TrimSuffix(name, rest)
	if !strings.HasSuffix(dir, "/") {
		dir += "/"
	}
	return dir
}

// parseIn takes in/'s part of a name: name is the whole name, and rest its
// part below in/.
func (m *Member) parseIn(name, rest string) error {
	tree, file, _ := strings.Cut(rest, "/")
	switch {
	case file == "":
		return fmt.Errorf("an input belongs in a tree, as %s<tree>/<file>", dirOf(name, rest))
	case tree == ParamsTree:
		return errors.New("the tree name params is reserved: a test's parameters are fixed in Go, or derived from the archive's name, and an archive carries none")
	}
	m.path = rest
	return nil
}

// parseOut takes out/'s part of a name: name is the whole name, and rest
// its part below out/.
func (m *Member) parseOut(name, rest string) error {
	test, file, _ := strings.Cut(rest, "/")
	if test == "" || file == "" {
		return fmt.Errorf("an output belongs under its test, as %s<test>/<file>", dirOf(name, rest))
	}
	m.test, m.path = test, file
	return nil
}

// parseVia takes via/'s part of a name, one file of a file converter's
// product: name is the whole name, and rest its part below via/, empty for
// a name that ends at via. The product is an input view, laid out as an
// archive's in/ is.
func (m *Member) parseVia(name, rest string) error {
	prefix := dirOf(name, rest)
	converter, file, _ := strings.Cut(rest, "/")
	tree, below, _ := strings.Cut(file, "/")
	switch {
	case converter == "" || file == "":
		return fmt.Errorf("a product belongs under its converter, as %s<converter>/<tree>/<file>", prefix)
	case below == "":
		return fmt.Errorf("a product's file belongs in a tree, as %s%s/<tree>/<file>", prefix, converter)
	case tree == ParamsTree:
		return errors.New("the tree name params is reserved in every input view, a product's included")
	}
	m.test, m.path = converter, file
	return nil
}

// Input is the input whose section the member is.
func (m Member) Input() InputID { return m.input }

// Top is the member's top-level name among its input's sections: [In],
// [Out], [Via], [Flaws], [Properties] or [Gaps]; or a variant's [Delete], a
// hand-written variant's [About], or a perturbation's [Declined].
func (m Member) Top() string { return m.top }

// Test is the test whose case an out/<test>/… member is part of, or the
// converter whose product a via/<converter>/… member is a file of, and ""
// for any other member.
func (m Member) Test() string { return m.test }

// Path is the path of the file the member records, below in/, out/<test>/ or
// via/<converter>/: a path in the input view for in/ and in the product
// for via/. It is "" for a member that is one section.
func (m Member) Path() string { return m.path }

// String is the section's name.
func (m Member) String() string {
	switch m.top {
	case In:
		return m.input.InDir() + m.path
	case Out:
		return m.input.OutDir(m.test) + m.path
	case Via:
		return m.input.ViaDir(m.test) + m.path
	}
	return m.input.Prefix() + m.top
}

// HandWritten reports whether the member is written by a person and never
// touched by an update: any member of the base or a hand-written variant
// but its out/ and via/.
func (m Member) HandWritten() bool {
	return m.input.kind != Perturbation && m.top != Out && m.top != Via
}

// A CaseID is a case's address, as a page's link names it: its input's
// corpus, archive and name within the archive, then #, then its test, as
// sheet/twice/variant/cycle#resolve. One with no test addresses the input
// itself, sheet/twice/variant/cycle, as a case's name and a page's link to
// the input's view do. Only [NewCaseID] and [ParseCaseID] make one.
type CaseID struct {
	corpus, archive string
	input           InputID
	test            string
}

// NewCaseID returns the address of the case of input and test in the
// archive of the given name in the corpus, or, with no test, of the input.
func NewCaseID(corpus, archive string, input InputID, test string) CaseID {
	return CaseID{corpus: corpus, archive: archive, input: input, test: test}
}

// ParseCaseID parses a case's address, as [CaseID.String] writes it: a
// corpus's directory, a name [ValidCorpusDir] accepts, and an archive's
// name, one the naming rule accepts, the input's name within the archive,
// if not the base's, then # and the test, a name [ValidTestName] accepts,
// unless it addresses the input itself. It refuses any other way of
// writing an address.
func ParseCaseID(s string) (CaseID, error) {
	in, test, hasTest := strings.Cut(s, "#")
	corpus, rest, _ := strings.Cut(in, "/")
	name, input, _ := strings.Cut(rest, "/")
	switch {
	case !ValidCorpusDir(corpus) || !ValidName(name):
		return CaseID{}, fmt.Errorf("%q is no case's address: an address starts with a corpus's directory and an archive's name, as <corpus>/<archive>, each %s, and no corpus's directory is %s", s, NameRule, ChecksDir)
	case hasTest && !ValidTestName(test):
		return CaseID{}, fmt.Errorf("%q is no case's address: a test's name follows #, and a test's name is %s, other than %s and %s", s, NameRule, Variant, Perturbation)
	}
	id, err := ParseInput(input)
	if err != nil {
		return CaseID{}, fmt.Errorf("%q is no case's address: %v", s, err)
	}
	c := CaseID{corpus: corpus, archive: name, input: id, test: test}
	if c.String() != s {
		return CaseID{}, fmt.Errorf("%q is no case's address: the address of that case is %q", s, c.String())
	}
	return c, nil
}

// Corpus is the directory of the case's corpus, testdata/<corpus>/ under
// its corpus root.
func (c CaseID) Corpus() string { return c.corpus }

// Archive is the name of the case's archive, less .txtar.
func (c CaseID) Archive() string { return c.archive }

// Input is the case's input within its archive.
func (c CaseID) Input() InputID { return c.input }

// Test is the case's test, or "" for an address of the input itself.
func (c CaseID) Test() string { return c.test }

// String is the address: <corpus>/<archive>, then /<input> for a variant,
// then #<test> unless it addresses the input itself.
func (c CaseID) String() string {
	s := c.corpus + "/" + c.archive
	if !c.input.IsBase() {
		s += "/" + c.input.String()
	}
	if c.test != "" {
		s += "#" + c.test
	}
	return s
}
