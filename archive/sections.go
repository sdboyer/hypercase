package archive

import (
	"cmp"
	"fmt"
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
// name of a suite or a morphism.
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

// A Gap is one line of a gaps section: a known gap, which marks one hypercase as
// known to be wrong, so that no update rewrites its files, or, for a line
// of the base's that starts variant/*, the hypercases of one test that the
// base's hand-written variants share the base's gap in, or, for a line of
// the base's that names a perturbation's variant, then *, the variant
// itself, so that no update rewrites its in/, delete and declined sections.
type Gap struct {
	// Perturbation names the perturbation's variant that is the input of
	// the hypercase the line marks, or the variant the line marks, for a line
	// of the base's gaps that starts perturbation/<name>/<lang>. It is the
	// base, the zero InputID, for a line that marks a hypercase of the
	// section's own input.
	Perturbation InputID
	// Variants records a line of the base's gaps that starts variant/*: it
	// marks each hand-written variant's hypercase of its test whose failure
	// file is the base's hypercase's, byte for byte, where the variant's own
	// gaps don't mark the hypercase.
	Variants bool
	// Test is the test whose hypercase the line marks, or the zero TestID for a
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

// VariantsMark starts a line of the base's gaps that marks the hypercase of
// its test in each hand-written variant that shares the base's gap, after
// which one space, the test, one space and the text follow.
const VariantsMark = Variant + "/*"

// AnyTest stands in a perturbation's line of the base's gaps where its test
// would: perturbation/<name>/<lang> * <text> marks the variant itself,
// whatever the test.
const AnyTest = "*"

// Hypercase names the hypercase the line marks, in a message: the test, after
// perturbation/<name>/<lang> for a hypercase of a perturbation's variant, or
// after variant/* for the hypercases of the hand-written variants that share
// the base's gap; or, for a line that marks a perturbation's variant, the
// variant, perturbation/<name>/<lang>, then AnyTest.
func (g Gap) Hypercase() string {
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
//   - <test> <text>, which marks the base's hypercase of the test;
//   - perturbation/<name>/<lang> <test> <text>, where the test is one of
//     the language <lang>, which marks the test's hypercase on the variant of
//     the perturbation <name> that the hypercase of <lang> makes;
//   - perturbation/<name>/<lang> * <text>, which marks that variant
//     itself, whatever the test;
//   - variant/* <test> <text>, which marks the test's hypercase in each
//     hand-written variant that shares the base's gap.
//
// A test is written <name>/<lang>, as [ParseTestID] takes it, and the
// text, which says what is right and names the issue it waits on, runs to
// the end of the line. Text that is empty or starts with a space, a blank
// line, two lines for one hypercase or one variant, a perturbation's line whose
// next word is neither * nor a test of the variant's language, a variant/*
// line for a test whose base's hypercase no line marks, and an empty section
// are each a problem of form.
func ParseGaps(data []byte) ([]Gap, []Problem) {
	return ParseGapsIn(Gaps, data)
}

// ParseGapsIn parses the gaps section of the given name: the base's, gaps,
// or a hand-written variant's, variant/<name>/gaps. Only the base's has
// lines for perturbations' variants, and variant/* lines: a hand-written
// variant's marks its own hypercases. Its problems name the section.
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
			// The next word is the test whose hypercase on the variant the line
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
			ps = append(ps, Problem{Section: section, Line: n, Msg: fmt.Sprintf("the line starts with %s, and a hand-written variant's gaps mark its own hypercases. A known gap in a perturbation's variant is a line of the base's gaps", head)})
		case isVariants && !base:
			ps = append(ps, Problem{Section: section, Line: n, Msg: fmt.Sprintf("the line starts with %s, and a hand-written variant's gaps mark its own hypercases. A gap the base's hand-written variants share is a line of the base's gaps", head)})
		case isPerturbation && notInput != nil:
			ps = append(ps, Problem{Section: section, Line: n, Msg: fmt.Sprintf("the line starts with %q, which is not perturbation/<name>/<lang> for a perturbation's name and the language of the hypercase that made its variant", head)})
		case base && underVariant && !isVariants:
			ps = append(ps, Problem{Section: section, Line: n, Msg: fmt.Sprintf("the line starts with %q, which is not %s: a hand-written variant's own gaps mark its hypercases", head, VariantsMark)})
		case notTest != nil && isPerturbation:
			ps = append(ps, Problem{Section: section, Line: n, Msg: fmt.Sprintf("the line %s %q, which is not a test: one is written <name>/<lang>, a test's name and the language of the hypercase that runs it, as evaluate/go; or %s, which marks the variant itself", gapLead(true, head), written, AnyTest)})
		case notTest != nil:
			ps = append(ps, Problem{Section: section, Line: n, Msg: fmt.Sprintf("the line %s %q, which is not a test: one is written <name>/<lang>, a test's name and the language of the hypercase that runs it, as evaluate/go", gapLead(isVariants, head), written)})
		case isPerturbation && !marksVariant && test.Lang() != id.Lang():
			ps = append(ps, Problem{Section: section, Line: n, Msg: fmt.Sprintf("the line names %s, then %s, a test of another language: the hypercase that makes a perturbation's variant runs its hypercases, so the test is %s", head, test, NewTestID(test.Name(), id.Lang()))})
		case text == "":
			ps = append(ps, Problem{Section: section, Line: n, Msg: fmt.Sprintf("the line names %s and has no text: say what is right, and the issue it waits on", g.Hypercase())})
		case text[0] == ' ' && marksVariant:
			ps = append(ps, Problem{Section: section, Line: n, Msg: fmt.Sprintf("the %s is followed by more than one space", AnyTest)})
		case text[0] == ' ':
			ps = append(ps, Problem{Section: section, Line: n, Msg: "the test is followed by more than one space"})
		case seen[g.Hypercase()] > 0 && isVariants:
			ps = append(ps, Problem{Section: section, Line: n, Msg: fmt.Sprintf("lines %d and %d are both %s", seen[g.Hypercase()], n, g.Hypercase())})
		case seen[g.Hypercase()] > 0 && marksVariant:
			ps = append(ps, Problem{Section: section, Line: n, Msg: fmt.Sprintf("lines %d and %d both mark the variant %s", seen[g.Hypercase()], n, g.Perturbation)})
		case seen[g.Hypercase()] > 0:
			ps = append(ps, Problem{Section: section, Line: n, Msg: fmt.Sprintf("lines %d and %d both mark the hypercase of %s", seen[g.Hypercase()], n, g.Hypercase())})
		default:
			seen[g.Hypercase()] = n
			gaps = append(gaps, g)
		}
	}
	// A variant/* line matches the base's failure, so it needs the base's
	// own line for its test, wherever that line is, and whatever problems
	// that line has of its own.
	for _, g := range gaps {
		if g.Variants && !named[g.Test] {
			ps = append(ps, Problem{Section: section, Line: g.Line, Msg: fmt.Sprintf("the line marks the hypercase of %s in each hand-written variant whose failure is the base's, and no line marks the base's hypercase of %s. Add the base's line, or remove this one", g.Test, g.Test)})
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
