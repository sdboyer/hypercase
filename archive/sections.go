package archive

import (
	"cmp"
	"fmt"
	"io/fs"
	"slices"
	"strings"
)

// ValidName reports whether s follows hypercase's naming rule, which covers
// archives, tests, flaws and properties: lowercase ASCII letters and
// digits, in words joined by single hyphens, starting with a letter. It
// reads s a byte at a time, since the run checks every section's name
// with it, often.
func ValidName(s string) bool {
	if s == "" || s[0] < 'a' || s[0] > 'z' {
		return false
	}
	for i := 1; i < len(s); i++ {
		switch c := s[i]; {
		case 'a' <= c && c <= 'z', '0' <= c && c <= '9':
		case c == '-' && s[i-1] != '-' && i < len(s)-1:
		default:
			return false
		}
	}
	return true
}

// ValidTestName reports whether s is a name a test may have: one the
// naming rule accepts, other than variant and perturbation, the names an
// input's subtests give its variants. Registration refuses any other
// name of a suite or a converter.
func ValidTestName(s string) bool { return ValidName(s) && s != Variant && s != Perturbation }

// NameRule says the naming rule in words.
const NameRule = "lowercase ASCII letters and digits, in words joined by single hyphens, starting with a letter"

// lines splits a section into its lines, less their newlines.
func lines(data []byte) []string {
	if len(data) == 0 {
		return nil
	}
	return strings.Split(strings.TrimSuffix(string(data), "\n"), "\n")
}

// ParseFlaws parses a flaws section: each line is exactly one
// flaw's name. A blank line, a name stated twice and an empty section
// are each a problem of form.
func ParseFlaws(data []byte) ([]string, []Problem) {
	return ParseFlawsIn(Flaws, data)
}

// ParseFlawsIn parses the flaws section of the given name: the
// base's, flaws, or a hand-written variant's,
// variant/<name>/flaws. Its problems name the section.
func ParseFlawsIn(section string, data []byte) ([]string, []Problem) {
	var names []string
	var ps []Problem
	seen := map[string]int{}
	ls := lines(data)
	if len(ls) == 0 {
		return nil, []Problem{{Section: section, Msg: "the section is empty; an input with no flaws has no flaws section"}}
	}
	for i, l := range ls {
		n := i + 1
		switch {
		case l == "":
			ps = append(ps, Problem{Section: section, Line: n, Msg: "the line is blank"})
		case !ValidName(l):
			ps = append(ps, Problem{Section: section, Line: n, Msg: fmt.Sprintf("%q is not one flaw's name, which is %s", l, NameRule)})
		case seen[l] > 0:
			ps = append(ps, Problem{Section: section, Line: n, Msg: fmt.Sprintf("%s is stated twice, on lines %d and %d", l, seen[l], n)})
		default:
			seen[l] = n
			names = append(names, l)
		}
	}
	return names, ps
}

// A Statement is one line of a properties section: what an input states
// of one property, by hand.
type Statement struct {
	// Property is the property's name.
	Property string
	// Anti records that the line states anti-P: anti <name>. A line that
	// is the name alone states P.
	Anti bool
}

// AntiMark starts a line of a properties section that states anti-P, after
// which one space and the property's name follow.
const AntiMark = "anti"

// String is the statement as its line is written: circular, or anti
// circular.
func (s Statement) String() string {
	if s.Anti {
		return AntiMark + " " + s.Property
	}
	return s.Property
}

// ParseProperties parses a properties section: each line is a property's
// name, which states P, or anti, one space and a property's name, which
// states anti-P. A blank line, a property stated twice and an empty
// section are each a problem of form.
func ParseProperties(data []byte) ([]Statement, []Problem) {
	return ParsePropertiesIn(Properties, data)
}

// ParsePropertiesIn parses the properties section of the given name: the
// base's, properties, or a hand-written variant's,
// variant/<name>/properties. Its problems name the section.
func ParsePropertiesIn(section string, data []byte) ([]Statement, []Problem) {
	var stmts []Statement
	var ps []Problem
	seen := map[string]int{}
	ls := lines(data)
	if len(ls) == 0 {
		return nil, []Problem{{Section: section, Msg: "the section is empty; an input that states no property has no properties section"}}
	}
	for i, l := range ls {
		n := i + 1
		st := Statement{Property: l}
		if name, ok := strings.CutPrefix(l, AntiMark+" "); ok {
			st = Statement{Property: name, Anti: true}
		}
		switch {
		case l == "":
			ps = append(ps, Problem{Section: section, Line: n, Msg: "the line is blank"})
		case !ValidName(st.Property):
			ps = append(ps, Problem{Section: section, Line: n, Msg: fmt.Sprintf("%q is neither a property's name, which states P, nor %s, one space and a property's name, which states anti-P; a name is %s", l, AntiMark, NameRule)})
		case seen[st.Property] > 0:
			ps = append(ps, Problem{Section: section, Line: n, Msg: fmt.Sprintf("%s is stated on lines %d and %d, where a section states a property once", st.Property, seen[st.Property], n)})
		default:
			seen[st.Property] = n
			stmts = append(stmts, st)
		}
	}
	return stmts, ps
}

// A Gap is one line of a gaps section: a known gap, which marks one case as
// known to be wrong, so that no update rewrites its files, or, for a line
// of the base's that starts variant/*, the cases of one test that the
// base's hand-written variants share the base's gap in, or, for a line of
// the base's that names a perturbation's variant, then *, the variant
// itself, so that no update rewrites its in/, delete and declined sections.
type Gap struct {
	// Perturbation names the perturbation's variant that is the input of
	// the case the line marks, or the variant the line marks, for a line
	// of the base's gaps that starts perturbation/<name>/<lang>. It is the
	// base, the zero InputID, for a line that marks a case of the
	// section's own input.
	Perturbation InputID
	// Variants records a line of the base's gaps that starts variant/*: it
	// marks each hand-written variant's case of its test whose failure
	// file is the base's case's, byte for byte, where the variant's own
	// gaps don't mark the case.
	Variants bool
	// Test is the test whose case the line marks, or the zero TestID for a
	// line that marks a perturbation's variant itself, whose test is
	// written AnyTest.
	Test TestID
	Text string // what is right, and the issue it waits on
	Line int    // the line's number in the section
	Raw  string // the line as written
}

// MarksVariant reports whether the line marks a perturbation's variant
// itself: perturbation/<name>/<lang>, then AnyTest.
func (g Gap) MarksVariant() bool { return !g.Perturbation.IsBase() && g.Test.IsZero() }

// Lang is the language of the hypercase whose files the line marks: its
// test's, or, for a line that marks a perturbation's variant, the
// language of the hypercase that made the variant.
func (g Gap) Lang() string {
	if g.MarksVariant() {
		return g.Perturbation.Lang()
	}
	return g.Test.Lang()
}

// VariantsMark starts a line of the base's gaps that marks the case of
// its test in each hand-written variant that shares the base's gap, after
// which one space, the test, one space and the text follow.
const VariantsMark = Variant + "/*"

// AnyTest stands in a perturbation's line of the base's gaps where its test
// would: perturbation/<name>/<lang> * <text> marks the variant itself,
// whatever the test.
const AnyTest = "*"

// Case names the case the line marks, in a message: the test, after
// perturbation/<name>/<lang> for a case of a perturbation's variant, or
// after variant/* for the cases of the hand-written variants that share
// the base's gap; or, for a line that marks a perturbation's variant, the
// variant, perturbation/<name>/<lang>, then AnyTest.
func (g Gap) Case() string {
	switch {
	case g.MarksVariant():
		return g.Perturbation.String() + " " + AnyTest
	case !g.Perturbation.IsBase():
		return g.Perturbation.String() + " " + g.Test.String()
	case g.Variants:
		return VariantsMark + " " + g.Test.String()
	}
	return g.Test.String()
}

// ParseGaps parses the base's gaps section. Each line is one of these,
// each space in it one space:
//
//   - <test> <text>, which marks the base's case of the test;
//   - perturbation/<name>/<lang> <test> <text>, where the test is one of
//     the language <lang>, which marks the test's case on the variant of
//     the perturbation <name> that the hypercase of <lang> makes;
//   - perturbation/<name>/<lang> * <text>, which marks that variant
//     itself, whatever the test;
//   - variant/* <test> <text>, which marks the test's case in each
//     hand-written variant that shares the base's gap.
//
// A test is written <name>/<lang>, as [ParseTestID] takes it, and the
// text, which says what is right and names the issue it waits on, runs to
// the end of the line. Text that is empty or starts with a space, a blank
// line, two lines for one case or one variant, a perturbation's line whose
// next word is neither * nor a test of the variant's language, a variant/*
// line for a test whose base's case no line marks, and an empty section
// are each a problem of form.
func ParseGaps(data []byte) ([]Gap, []Problem) {
	return ParseGapsIn(Gaps, data)
}

// ParseGapsIn parses the gaps section of the given name: the base's, gaps,
// or a hand-written variant's, variant/<name>/gaps. Only the base's has
// lines for perturbations' variants, and variant/* lines: a hand-written
// variant's marks its own cases. Its problems name the section.
func ParseGapsIn(section string, data []byte) ([]Gap, []Problem) {
	in, _ := SplitInput(section)
	base := in.IsBase()
	var gaps []Gap
	var ps []Problem
	seen := map[string]int{}
	named := map[TestID]bool{} // the tests the base's own lines name
	ls := lines(data)
	if len(ls) == 0 {
		return nil, []Problem{{Section: section, Msg: "the section is empty; an input with no known gaps has no gaps section"}}
	}
	for i, l := range ls {
		n := i + 1
		head, text, _ := strings.Cut(l, " ")
		// A head under perturbation/ names a perturbation's variant by its
		// input's name, and one under variant/ is variant/*; any other is
		// the test, the bare words variant and perturbation among them.
		id, _ := SplitInput(head)
		// A perturbation's variant is named as InputID.String writes it,
		// which ParseInput alone takes.
		_, notInput := ParseInput(head)
		isPerturbation := id.Kind() == Perturbation && head != Perturbation
		underVariant := id.Kind() == Variant && head != Variant
		isVariants := head == VariantsMark
		written := head
		marksVariant := false
		switch {
		case isVariants:
			written, text, _ = strings.Cut(text, " ")
		case isPerturbation:
			// The next word is the test whose case on the variant the line
			// marks, or AnyTest, for the variant itself.
			written, text, _ = strings.Cut(text, " ")
			marksVariant = written == AnyTest
		}
		var test TestID
		var notTest error
		if !marksVariant {
			test, notTest = ParseTestID(written)
		}
		g := Gap{Variants: isVariants, Test: test, Text: text, Line: n, Raw: l}
		if isPerturbation {
			g.Perturbation = id
		}
		if base && !isPerturbation && !underVariant && notTest == nil {
			named[test] = true
		}
		switch {
		case l == "":
			ps = append(ps, Problem{Section: section, Line: n, Msg: "the line is blank"})
		case isPerturbation && !base:
			ps = append(ps, Problem{Section: section, Line: n, Msg: fmt.Sprintf("the line starts with %s, and a hand-written variant's gaps mark its own cases. A known gap in a perturbation's variant is a line of the base's gaps", head)})
		case isVariants && !base:
			ps = append(ps, Problem{Section: section, Line: n, Msg: fmt.Sprintf("the line starts with %s, and a hand-written variant's gaps mark its own cases. A gap the base's hand-written variants share is a line of the base's gaps", head)})
		case isPerturbation && notInput != nil:
			ps = append(ps, Problem{Section: section, Line: n, Msg: fmt.Sprintf("the line starts with %q, which is not perturbation/<name>/<lang> for a perturbation's name and the language of the hypercase that made its variant", head)})
		case base && underVariant && !isVariants:
			ps = append(ps, Problem{Section: section, Line: n, Msg: fmt.Sprintf("the line starts with %q, which is not %s: a hand-written variant's own gaps mark its cases", head, VariantsMark)})
		case notTest != nil && isPerturbation:
			ps = append(ps, Problem{Section: section, Line: n, Msg: fmt.Sprintf("the line %s %q, which is not a test: one is written <name>/<lang>, a test's name and the language of the hypercase that runs it, as evaluate/go; or %s, which marks the variant itself", gapLead(true, head), written, AnyTest)})
		case notTest != nil:
			ps = append(ps, Problem{Section: section, Line: n, Msg: fmt.Sprintf("the line %s %q, which is not a test: one is written <name>/<lang>, a test's name and the language of the hypercase that runs it, as evaluate/go", gapLead(isVariants, head), written)})
		case isPerturbation && !marksVariant && test.Lang() != id.Lang():
			ps = append(ps, Problem{Section: section, Line: n, Msg: fmt.Sprintf("the line names %s, then %s, a test of another language: the hypercase that makes a perturbation's variant runs its cases, so the test is %s", head, test, NewTestID(test.Name(), id.Lang()))})
		case text == "":
			ps = append(ps, Problem{Section: section, Line: n, Msg: fmt.Sprintf("the line names %s and has no text: say what is right, and the issue it waits on", g.Case())})
		case text[0] == ' ' && marksVariant:
			ps = append(ps, Problem{Section: section, Line: n, Msg: fmt.Sprintf("the %s is followed by more than one space", AnyTest)})
		case text[0] == ' ':
			ps = append(ps, Problem{Section: section, Line: n, Msg: "the test is followed by more than one space"})
		case seen[g.Case()] > 0 && isVariants:
			ps = append(ps, Problem{Section: section, Line: n, Msg: fmt.Sprintf("lines %d and %d are both %s", seen[g.Case()], n, g.Case())})
		case seen[g.Case()] > 0 && marksVariant:
			ps = append(ps, Problem{Section: section, Line: n, Msg: fmt.Sprintf("lines %d and %d both mark the variant %s", seen[g.Case()], n, g.Perturbation)})
		case seen[g.Case()] > 0:
			ps = append(ps, Problem{Section: section, Line: n, Msg: fmt.Sprintf("lines %d and %d both mark the case of %s", seen[g.Case()], n, g.Case())})
		default:
			seen[g.Case()] = n
			gaps = append(gaps, g)
		}
	}
	// A variant/* line matches the base's failure, so it needs the base's
	// own line for its test, wherever that line is, and whatever problems
	// that line has of its own.
	for _, g := range gaps {
		if g.Variants && !named[g.Test] {
			ps = append(ps, Problem{Section: section, Line: g.Line, Msg: fmt.Sprintf("the line marks the case of %s in each hand-written variant whose failure is the base's, and no line marks the base's case of %s. Add the base's line, or remove this one", g.Test, g.Test)})
		}
	}
	slices.SortStableFunc(ps, func(a, b Problem) int { return cmp.Compare(a.Line, b.Line) })
	return gaps, ps
}

func gapLead(prefixed bool, head string) string {
	if prefixed {
		return "names " + head + ", then"
	}
	return "starts with"
}

// A Difference is one line of a differences section: it says that two
// languages' cases of one test, on the section's input, differ by design,
// and cites the document that says why. A test of one name is one test, so
// its cases commit the same files in every language, and hypercase compares
// them; the line accepts a difference between the two cases it names, and
// fails the comparison once they commit the same files again. A gap says
// one language's case is wrong and names the issue its fix waits on; a
// difference says neither case is wrong.
type Difference struct {
	// Tests are the two cases' tests, in the order written: one test's
	// name, in two languages.
	Tests [2]TestID
	// Doc is the document that says why the cases differ: a URL, or a
	// slash path from the top of the repository.
	Doc  string
	Text string // why the cases differ
	Line int    // the line's number in the section
	Raw  string // the line as written
}

// Pair names the line's two cases in a message: their tests, in the order
// written, with "and" between them.
func (d Difference) Pair() string { return d.Tests[0].String() + " and " + d.Tests[1].String() }

// ParseDifferences parses the base's differences section. Each line is
// <test> <test> <doc> <text>, one space after each of the first three: two
// tests of one name in two languages, each written <name>/<lang>, as
// [ParseTestID] takes it; the document that says why their cases differ, a
// URL, which has :// in it, or a slash path from the top of the repository;
// and the text, which says why, to the end of the line. A blank line, a
// line that starts with a space or has more than one between two words
// before its text, a word that is not a test, two tests of different names
// or of one language, a line with no document or no text, two lines for
// one pair of cases, and an empty section are each a problem of form.
// Nothing checks that the document exists.
func ParseDifferences(data []byte) ([]Difference, []Problem) {
	return ParseDifferencesIn(Differences, data)
}

// ParseDifferencesIn parses the differences section of the given name: the
// base's, differences, or a hand-written variant's,
// variant/<name>/differences, each of which marks its own input's cases.
// Its problems name the section.
func ParseDifferencesIn(section string, data []byte) ([]Difference, []Problem) {
	var out []Difference
	var ps []Problem
	seen := map[[2]TestID]int{}
	ls := lines(data)
	if len(ls) == 0 {
		return nil, []Problem{{Section: section, Msg: "the section is empty; an input whose languages' cases differ by design in no test has no differences section"}}
	}
	for i, l := range ls {
		n := i + 1
		problem := func(format string, args ...any) {
			ps = append(ps, Problem{Section: section, Line: n, Msg: fmt.Sprintf(format, args...)})
		}
		if l == "" {
			problem("the line is blank")
			continue
		}
		words := strings.SplitN(l, " ", 4)
		if slices.Contains(words[:len(words)-1], "") || len(words) == 4 && strings.HasPrefix(words[3], " ") {
			problem("the line starts with a space, or has two in a row before its text: one space separates each two of its words")
			continue
		}
		if len(words) < 2 || words[1] == "" {
			problem("the line names one case, and a line names two cases: <name>/<lang> <name>/<lang>, one test's name in two languages, then the document that says why their cases differ, then why")
			continue
		}
		var tests [2]TestID
		bad := false
		for k := range 2 {
			id, err := ParseTestID(words[k])
			if err != nil {
				problem("the line's word %d is %q, which is not a test: one is written <name>/<lang>, a test's name and the language of the hypercase that runs it, as evaluate/go", k+1, words[k])
				bad = true
				break
			}
			tests[k] = id
		}
		if bad {
			continue
		}
		d := Difference{Tests: tests, Line: n, Raw: l}
		switch x, y := tests[0], tests[1]; {
		case x.Name() != y.Name():
			problem("the line names %s and %s, cases of two tests: a line says that one test's cases differ in two languages, so both are of one name", x, y)
			continue
		case x.Lang() == y.Lang():
			problem("the line names %s twice: a line says that one test's cases differ in two languages", x)
			continue
		}
		if len(words) < 3 || words[2] == "" {
			problem("the line names %s and cites no document: after the two cases, cite the document that says why they differ, a URL or a slash path from the top of the repository, then say why", d.Pair())
			continue
		}
		d.Doc = words[2]
		if !strings.Contains(d.Doc, "://") && !fs.ValidPath(d.Doc) || d.Doc == "." {
			problem("the line cites %q, which is neither a URL nor a slash path from the top of the repository", d.Doc)
			continue
		}
		if len(words) < 4 || words[3] == "" {
			problem("the line cites %s and says nothing of why %s differ: say why after the document", d.Doc, d.Pair())
			continue
		}
		d.Text = words[3]
		key := tests
		if key[1].Lang() < key[0].Lang() {
			key[0], key[1] = key[1], key[0]
		}
		if seen[key] > 0 {
			problem("lines %d and %d both say %s differ", seen[key], n, d.Pair())
			continue
		}
		seen[key] = n
		out = append(out, d)
	}
	return out, ps
}

// Differences returns the lines of the base's differences section, in the
// order written. It is meant for an archive [Archive.Check] passes.
func (a *Archive) Differences() []Difference {
	data, ok := a.Section(Differences)
	if !ok {
		return nil
	}
	ds, _ := ParseDifferences(data)
	return ds
}

// Flaws returns the flaws the base states, in the order written.
// It is meant for an archive [Archive.Check] passes.
func (a *Archive) Flaws() []string {
	data, ok := a.Section(Flaws)
	if !ok {
		return nil
	}
	names, _ := ParseFlaws(data)
	return names
}

// Properties returns what the base states of properties, in the order
// written. It is meant for an archive [Archive.Check] passes.
func (a *Archive) Properties() []Statement {
	data, ok := a.Section(Properties)
	if !ok {
		return nil
	}
	stmts, _ := ParseProperties(data)
	return stmts
}

// Gaps returns the known gaps of the base's gaps section, in the order
// written. It is meant
// for an archive [Archive.Check] passes.
func (a *Archive) Gaps() []Gap {
	data, ok := a.Section(Gaps)
	if !ok {
		return nil
	}
	gaps, _ := ParseGaps(data)
	return gaps
}
