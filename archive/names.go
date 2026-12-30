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
	lang string // a perturbation's variant's: the language of the hypercase that made it
}

// VariantID names the hand-written variant of the given name, whose
// sections are under variant/<name>/. The name is one the naming rule
// accepts; [ParseInput] checks one written in text.
func VariantID(name string) InputID { return InputID{kind: Variant, name: name} }

// PerturbationID names the variant the perturbation of the given name
// makes, as the hypercase of the given language runs the perturbation,
// whose sections are under perturbation/<name>/<lang>/. The name and the
// language are ones the naming rule accepts; [ParseInput] checks ones
// written in text.
func PerturbationID(name, lang string) InputID {
	return InputID{kind: Perturbation, name: name, lang: lang}
}

// ParsePerturbationID parses a perturbation's variant as
// [InputID.NameAndLang] writes it: <name>/<lang>, each a name the naming
// rule accepts.
func ParsePerturbationID(s string) (InputID, error) {
	name, lang, ok := strings.Cut(s, "/")
	if !ok || !ValidName(name) || !ValidName(lang) {
		return InputID{}, fmt.Errorf("%q names no perturbation's variant: one is written <name>/<lang>, the perturbation's name and the language of the hypercase that made it, as looped/go, each %s", s, NameRule)
	}
	return PerturbationID(name, lang), nil
}

// SplitInput splits a name into the input its first elements name and the
// rest: a name under variant/<name>/ or perturbation/<name>/<lang>/ is
// that variant's, and any other name is the base's, whole. It checks no
// part of the name: [ParseMember] and [ParseInput] do.
func SplitInput(name string) (InputID, string) {
	top, r, _ := strings.Cut(name, "/")
	switch top {
	case Variant:
		n, rest, _ := strings.Cut(r, "/")
		return InputID{kind: top, name: n}, rest
	case Perturbation:
		n, r, _ := strings.Cut(r, "/")
		lang, rest, _ := strings.Cut(r, "/")
		return InputID{kind: top, name: n, lang: lang}, rest
	}
	return InputID{}, name
}

// ParseInput parses an input's name, as [InputID.String] writes it: "" for
// the base, variant/<name>, or perturbation/<name>/<lang>, with a name and
// a language the naming rule accepts.
func ParseInput(s string) (InputID, error) {
	id, _ := SplitInput(s)
	switch {
	case id.String() != s:
		return InputID{}, fmt.Errorf("%q names no input: an input is the base, named \"\", a hand-written variant, named %s/<name>, or a perturbation's variant, named %s/<name>/<lang>", s, Variant, Perturbation)
	case !id.IsBase() && !ValidName(id.name):
		return InputID{}, fmt.Errorf("the variant's name, %q, breaks the naming rule: %s", id.name, NameRule)
	case id.kind == Perturbation && !ValidName(id.lang):
		return InputID{}, fmt.Errorf("the variant's language, %q, breaks the naming rule: %s", id.lang, NameRule)
	}
	return id, nil
}

// Kind is the kind of the input: "" for the base, or [Variant] or
// [Perturbation].
func (id InputID) Kind() string { return id.kind }

// Name is a variant's name, or "" for the base.
func (id InputID) Name() string { return id.name }

// Lang is the language of the hypercase whose perturbation made a
// perturbation's variant, and "" for the base and a hand-written variant,
// which a person writes.
func (id InputID) Lang() string { return id.lang }

// NameAndLang writes a perturbation's variant by the perturbation's name
// and the language of the hypercase that made it, <name>/<lang>, as a flag
// and a list of perturbations give it; [ParsePerturbationID] parses it. It
// is "" for any other input.
func (id InputID) NameAndLang() string {
	if id.kind != Perturbation {
		return ""
	}
	return id.name + "/" + id.lang
}

// IsBase reports whether id names the base.
func (id InputID) IsBase() bool { return id.kind == "" }

// String names the input as a case's name and the report do, after its
// archive's name: "" for the base, variant/<name>, or
// perturbation/<name>/<lang>.
func (id InputID) String() string {
	switch id.kind {
	case "":
		return ""
	case Perturbation:
		return id.kind + "/" + id.name + "/" + id.lang
	}
	return id.kind + "/" + id.name
}

// Prefix is what the names of the input's sections start with: "" for the
// base, variant/<name>/, or perturbation/<name>/<lang>/.
func (id InputID) Prefix() string {
	if id.IsBase() {
		return ""
	}
	return id.String() + "/"
}

// Compare orders inputs as an archive's are shown: the base first, then
// its hand-written variants, then its perturbations' variants, each by
// name, and a perturbation's by language after its name.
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
	return cmp.Or(cmp.Compare(rank(id.kind), rank(o.kind)), cmp.Compare(id.name, o.name), cmp.Compare(id.lang, o.lang))
}

// InDir is what the names of the input's in/ sections start with: in/,
// after the input's prefix.
func (id InputID) InDir() string { return id.Prefix() + In + "/" }

// OutDir is what the names of the input's sections of a test's case start
// with: out/<test>/<lang>/, after the input's prefix.
func (id InputID) OutDir(test TestID) string { return id.Prefix() + Out + "/" + test.String() + "/" }

// ViaDir is what the names of the sections of a file converter's product
// in the input start with: via/<converter>/<lang>/, after the input's
// prefix.
func (id InputID) ViaDir(converter TestID) string {
	return id.Prefix() + Via + "/" + converter.String() + "/"
}

// In is the member of the input's in/ that records the file at p, a path
// in its input view: in/<tree>/<file>.
func (id InputID) In(p string) Member { return Member{input: id, top: In, path: p} }

// Out is the member of the input that records the file at p, a path below
// a test's directory, of the test's case: out/<test>/<lang>/<p>.
func (id InputID) Out(test TestID, p string) Member {
	return Member{input: id, top: Out, test: test, path: p}
}

// Via is the member of the input that records the file at p, a path in
// the file converter's product, of the converter's case:
// via/<converter>/<lang>/<tree>/<file>.
func (id InputID) Via(converter TestID, p string) Member {
	return Member{input: id, top: Via, test: converter, path: p}
}

// Section is the one member of the input named top, with nothing below
// it: [Flaws], [Properties], [Gaps] or [Differences]; or a variant's
// [Delete], a hand-written variant's [About], or a perturbation's
// [Declined].
func (id InputID) Section(top string) Member { return Member{input: id, top: top} }

// A Member is a section's name, taken apart by the grammar of an archive's
// names: the input whose section it is, its top-level name among the
// input's sections, the test or converter whose case it is part of, with
// the language that ran it, and the path below that. Only [ParseMember]
// and [InputID]'s methods make one.
//
// The grammar is in/<tree>/<file>, out/<test>/<lang>/<file>,
// via/<converter>/<lang>/<tree>/<file>, flaws, properties, gaps and
// differences, each optionally after variant/<name>/ or
// perturbation/<name>/<lang>/. A hand-written variant has about and delete
// too, and a perturbation's variant has delete and declined, but none of
// flaws, properties, gaps and differences. The hypercase that makes a
// perturbation's variant runs its cases, so the out/ and via/ sections
// under perturbation/<name>/<lang>/ are of tests in that language.
type Member struct {
	input InputID
	top   string // In, Out, Via, Flaws, Properties, Gaps, Differences, About, Delete or Declined
	test  TestID // the test of an out/, or the converter of a via/
	path  string // the path below in/, out/<test>/<lang>/ or via/<converter>/<lang>/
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
		switch {
		case !ValidName(id.name):
			return Member{}, fmt.Errorf("the variant's name, %q, breaks the naming rule: %s", id.name, NameRule)
		case id.kind == Perturbation && !ValidName(id.lang):
			return Member{}, fmt.Errorf("a perturbation's variant's section belongs under its name and the language of the hypercase that made it, as %s/<name>/<lang>/<section>, and the language, %q, breaks the naming rule: %s", Perturbation, id.lang, NameRule)
		case rest == "" && id.kind == Perturbation:
			return Member{}, fmt.Errorf("a perturbation's variant's section belongs under its name and the language of the hypercase that made it, as %s/<name>/<lang>/<section>", Perturbation)
		case rest == "":
			return Member{}, fmt.Errorf("a variant's section belongs under its name, as %s/<name>/<section>", id.kind)
		}
	}
	m := Member{input: id}
	top, below, _ := strings.Cut(rest, "/")
	m.top = top
	switch {
	case top == In:
		return m, m.parseIn(name, below)
	case top == Out || top == Via:
		parse := m.parseOut
		if top == Via {
			parse = m.parseVia
		}
		if err := parse(name, below); err != nil {
			return Member{}, err
		}
		if id.kind == Perturbation && m.test.lang != id.lang {
			return Member{}, fmt.Errorf("the hypercase that makes a perturbation's variant runs its cases, so a section under %s belongs to a test of %s, not of %s", id.Prefix(), id.lang, m.test.lang)
		}
		return m, nil
	}
	// The rest are one section each: the base's flaws, properties, gaps and
	// differences, which its first element's check left, and a variant's own.
	one := map[string]bool{Flaws: true, Properties: true, Gaps: true, Differences: true}
	switch id.kind {
	case Variant:
		one = map[string]bool{About: true, Delete: true, Flaws: true, Properties: true, Gaps: true, Differences: true}
	case Perturbation:
		one = map[string]bool{Delete: true, Declined: true}
	}
	switch {
	case one[top] && below == "":
		return m, nil
	case one[top]:
		return Member{}, fmt.Errorf("%s is one section, with nothing below it", top)
	case id.kind == Variant:
		return Member{}, fmt.Errorf("%s is not one of a hand-written variant's sections: about, in, delete, flaws, properties, gaps, differences, via and out", top)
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
	test, r, _ := strings.Cut(rest, "/")
	lang, file, _ := strings.Cut(r, "/")
	switch {
	case test == "" || lang == "" || file == "":
		return fmt.Errorf("an output belongs under its test and the language of the hypercase that ran it, as %s<test>/<lang>/<file>", dirOf(name, rest))
	case !ValidName(lang):
		return fmt.Errorf("the language, %q, breaks the naming rule: %s", lang, NameRule)
	}
	m.test, m.path = TestID{name: test, lang: lang}, file
	return nil
}

// parseVia takes via/'s part of a name, one file of a file converter's
// product: name is the whole name, and rest its part below via/, empty for
// a name that ends at via. The product is an input view, laid out as an
// archive's in/ is.
func (m *Member) parseVia(name, rest string) error {
	prefix := dirOf(name, rest)
	converter, r, _ := strings.Cut(rest, "/")
	lang, file, _ := strings.Cut(r, "/")
	tree, below, _ := strings.Cut(file, "/")
	switch {
	case converter == "" || lang == "" || file == "":
		return fmt.Errorf("a product belongs under its converter and the language of the hypercase that ran it, as %s<converter>/<lang>/<tree>/<file>", prefix)
	case !ValidName(lang):
		return fmt.Errorf("the language, %q, breaks the naming rule: %s", lang, NameRule)
	case below == "":
		return fmt.Errorf("a product's file belongs in a tree, as %s%s/%s/<tree>/<file>", prefix, converter, lang)
	case tree == ParamsTree:
		return errors.New("the tree name params is reserved in every input view, a product's included")
	}
	m.test, m.path = TestID{name: converter, lang: lang}, file
	return nil
}

// Input is the input whose section the member is.
func (m Member) Input() InputID { return m.input }

// Top is the member's top-level name among its input's sections: [In],
// [Out], [Via], [Flaws], [Properties], [Gaps] or [Differences]; or a
// variant's [Delete], a hand-written variant's [About], or a perturbation's
// [Declined].
func (m Member) Top() string { return m.top }

// Test is the test whose case an out/<test>/<lang>/… member is part of,
// or the converter whose product a via/<converter>/<lang>/… member is a
// file of, and the zero TestID for any other member.
func (m Member) Test() TestID { return m.test }

// Path is the path of the file the member records, below in/,
// out/<test>/<lang>/ or via/<converter>/<lang>/: a path in the input view
// for in/ and in the product for via/. It is "" for a member that is one
// section.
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

// HarnessPath is the name of an update-written member in its archive's
// packed file in a harness directory: its name less each language, since a
// harness directory is one language's. The base's out/<test>/<lang>/<file> is
// out/<test>/<file>, a hand-written variant's
// variant/<name>/via/<converter>/<lang>/<tree>/<file> is
// variant/<name>/via/<converter>/<tree>/<file>, and a perturbation's
// perturbation/<name>/<lang>/out/<test>/<lang>/<file> is
// perturbation/<name>/out/<test>/<file>. [ParseHarnessPath] takes it
// back.
func (m Member) HarnessPath() string {
	switch m.top {
	case In:
		return m.input.HarnessPrefix() + In + "/" + m.path
	case Out, Via:
		return m.input.HarnessPrefix() + m.top + "/" + m.test.name + "/" + m.path
	}
	return m.input.HarnessPrefix() + m.top
}

// HarnessPrefix is what the names of the input's members in its archive's
// packed file in a harness directory start with: "" for the base,
// variant/<name>/, or perturbation/<name>/, as [Member.HarnessPath] gives
// them.
func (id InputID) HarnessPrefix() string {
	if id.IsBase() {
		return ""
	}
	return id.kind + "/" + id.name + "/"
}

// NoPlace says which members an archive's packed file has, in a message
// about one it has no place for.
const NoPlace = "an archive's packed file has out/<test>/<file>, via/<converter>/<tree>/<file>, and perturbation/<name>/ with in/<tree>/<file>, delete, declined, out/ and via/ below it, and has out/ and via/ under variant/<name>/ too"

// errNoPlace is [ParseHarnessPath]'s refusal of a name that is no
// update-written member's.
var errNoPlace = errors.New(NoPlace)

// ParseHarnessPath returns the update-written member of the name p in its
// archive's packed file in a harness directory of the language lang, as
// [Member.HarnessPath] gives it. It refuses a name that is no
// update-written member's.
func ParseHarnessPath(lang, p string) (Member, error) {
	prefix, rest := "", p
	switch top, r, _ := strings.Cut(p, "/"); top {
	case Variant:
		n, below, _ := strings.Cut(r, "/")
		prefix, rest = Variant+"/"+n+"/", below
	case Perturbation:
		n, below, _ := strings.Cut(r, "/")
		prefix, rest = Perturbation+"/"+n+"/"+lang+"/", below
	}
	if top, r, _ := strings.Cut(rest, "/"); top == Out || top == Via {
		if test, file, ok := strings.Cut(r, "/"); ok {
			rest = top + "/" + test + "/" + lang + "/" + file
		}
	}
	m, err := ParseMember(prefix + rest)
	if err != nil || m.HandWritten() || m.HarnessPath() != p {
		return Member{}, errNoPlace
	}
	return m, nil
}

// HandWritten reports whether the member is written by a person and never
// touched by an update: any member of the base or a hand-written variant
// but its out/ and via/.
func (m Member) HandWritten() bool {
	return m.input.kind != Perturbation && m.top != Out && m.top != Via
}

// A TestID names a test as one language's hypercase ran it: the test's
// name and the language, written <name>/<lang>, as evaluate/go. The same
// name in two languages is one test, which each language's hypercase runs.
// The zero TestID names no test. Only [NewTestID], [ParseTestID] and
// [ParseMember] make another.
type TestID struct {
	name string
	lang string
}

// NewTestID returns the test of the given name, as the hypercase of the
// given language runs it. The name is one [ValidTestName] accepts, and the
// language one the naming rule does; [ParseTestID] checks ones written in
// text.
func NewTestID(name, lang string) TestID { return TestID{name: name, lang: lang} }

// ParseTestID parses a test as [TestID.String] writes it: its name, a
// name [ValidTestName] accepts, then / and the language, a name the naming
// rule accepts.
func ParseTestID(s string) (TestID, error) {
	name, lang, ok := strings.Cut(s, "/")
	switch {
	case !ok:
		return TestID{}, fmt.Errorf("%q names no test: a test is written <name>/<lang>, its name and the language of the hypercase that runs it, as evaluate/go or evaluate/rust", s)
	case !ValidTestName(name):
		return TestID{}, fmt.Errorf("%q names no test: a test's name is %s, other than %s and %s", s, NameRule, Variant, Perturbation)
	case !ValidName(lang):
		return TestID{}, fmt.Errorf("%q names no test: the language after its name is %s", s, NameRule)
	}
	return TestID{name: name, lang: lang}, nil
}

// Name is the test's name.
func (t TestID) Name() string { return t.name }

// Lang is the language of the hypercase that runs the test.
func (t TestID) Lang() string { return t.lang }

// IsZero reports whether t names no test.
func (t TestID) IsZero() bool { return t == TestID{} }

// Valid reports whether [ParseTestID] accepts t as [TestID.String] writes
// it: whether its name is one [ValidTestName] accepts, and its language one
// the naming rule accepts.
func (t TestID) Valid() bool { return ValidTestName(t.name) && ValidName(t.lang) }

// String is the test as an archive's names and a case's address write it:
// <name>/<lang>, or "" for the zero TestID.
func (t TestID) String() string {
	if t.IsZero() {
		return ""
	}
	return t.name + "/" + t.lang
}

// Compare orders tests by name, then by language.
func (t TestID) Compare(o TestID) int {
	return cmp.Or(cmp.Compare(t.name, o.name), cmp.Compare(t.lang, o.lang))
}

// A CaseID is a case's address, as a page's link names it: its input's
// corpus, archive and name within the archive, then #, then its test and
// the language that ran it, as sheet/twice/variant/cycle#resolve/go. One
// with no test addresses the input itself, sheet/twice/variant/cycle, as a
// case's name and a page's link to the input's view do. Only [NewCaseID]
// and [ParseCaseID] make one.
type CaseID struct {
	corpus, archive string
	input           InputID
	test            TestID
}

// NewCaseID returns the address of the case of input and test in the
// archive of the given name in the corpus, or, with the zero TestID, of the
// input.
func NewCaseID(corpus, archive string, input InputID, test TestID) CaseID {
	return CaseID{corpus: corpus, archive: archive, input: input, test: test}
}

// ParseCaseID parses a case's address, as [CaseID.String] writes it: a
// corpus's directory, a name [ValidCorpusDir] accepts, and an archive's
// name, one the naming rule accepts, the input's name within the archive,
// if not the base's, then # and the test, as [ParseTestID] takes it,
// unless it addresses the input itself. It refuses any other way of
// writing an address.
func ParseCaseID(s string) (CaseID, error) {
	in, testName, hasTest := strings.Cut(s, "#")
	corpus, rest, _ := strings.Cut(in, "/")
	name, input, _ := strings.Cut(rest, "/")
	if !ValidCorpusDir(corpus) || !ValidName(name) {
		return CaseID{}, fmt.Errorf("%q is no case's address: an address starts with a corpus's directory and an archive's name, as <corpus>/<archive>, each %s, and no corpus's directory is %s or %s", s, NameRule, ChecksDir, RegistriesDir)
	}
	var test TestID
	if hasTest {
		var err error
		if test, err = ParseTestID(testName); err != nil {
			return CaseID{}, fmt.Errorf("%q is no case's address: a test follows #, and %v", s, err)
		}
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

// Test is the case's test, or the zero TestID for an address of the input
// itself.
func (c CaseID) Test() TestID { return c.test }

// String is the address: <corpus>/<archive>, then /<input> for a variant,
// then #<test>/<lang> unless it addresses the input itself.
func (c CaseID) String() string {
	s := c.corpus + "/" + c.archive
	if !c.input.IsBase() {
		s += "/" + c.input.String()
	}
	if !c.test.IsZero() {
		s += "#" + c.test.String()
	}
	return s
}
