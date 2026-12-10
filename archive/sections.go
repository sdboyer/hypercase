package archive

import (
	"fmt"
	"regexp"
	"strings"
)

// nameRE is hypercase's naming rule: lowercase ASCII letters and digits, in
// words joined by single hyphens, starting with a letter.
var nameRE = regexp.MustCompile(`^[a-z][a-z0-9]*(-[a-z0-9]+)*$`)

// ValidName reports whether s follows hypercase's naming rule, which covers
// archives, tests, flaws and properties.
func ValidName(s string) bool { return nameRE.MatchString(s) }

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
// known to be wrong, and freezes it.
type Gap struct {
	// Perturbation names the perturbation whose variant is the input of the
	// case the line marks, for a line of the base's gaps that starts
	// perturbation/<name>. It is "" for a line that marks a case of the
	// section's own input.
	Perturbation string
	Test         string // the test whose case the line marks
	Text         string // what is right, and the issue it waits on
	Line         int    // the line's number in the section
	Raw          string // the line as written
}

// Case names the case the line marks, in a message: the test, after
// perturbation/<name> for a case of a perturbation's variant.
func (g Gap) Case() string {
	if g.Perturbation != "" {
		return Perturbation + "/" + g.Perturbation + " " + g.Test
	}
	return g.Test
}

// ParseGaps parses the base's gaps section. Each line is a test's name,
// one space, then the text, to the end of the line; a line that marks a
// case of a perturbation's variant starts with perturbation/<name> and one
// space. Text that is empty or starts with a space, a blank line, two lines
// for one case and an empty section are each a problem of form.
func ParseGaps(data []byte) ([]Gap, []Problem) {
	return ParseGapsIn(Gaps, data)
}

// ParseGapsIn parses the gaps section of the given name: the base's, gaps,
// or a hand-written variant's, variant/<name>/gaps. Only the base's has
// lines for perturbations' variants: a hand-written variant's marks its own
// cases. Its problems name the section.
func ParseGapsIn(section string, data []byte) ([]Gap, []Problem) {
	kind, _, _ := SplitInput(section)
	perturbations := kind == ""
	var gaps []Gap
	var ps []Problem
	seen := map[string]int{}
	ls := lines(data)
	if len(ls) == 0 {
		return nil, []Problem{{Section: section, Msg: "the section is empty; an input with no known gaps has no gaps section"}}
	}
	for i, l := range ls {
		n := i + 1
		head, text, _ := strings.Cut(l, " ")
		tr, isPerturbation := strings.CutPrefix(head, Perturbation+"/")
		test := head
		if isPerturbation {
			test, text, _ = strings.Cut(text, " ")
		} else {
			tr = ""
		}
		g := Gap{Perturbation: tr, Test: test, Text: text, Line: n, Raw: l}
		switch {
		case l == "":
			ps = append(ps, Problem{Section: section, Line: n, Msg: "the line is blank"})
		case isPerturbation && !perturbations:
			ps = append(ps, Problem{Section: section, Line: n, Msg: fmt.Sprintf("the line starts with %s, and a hand-written variant's gaps mark its own cases. A known gap in a perturbation's variant is a line of the base's gaps", head)})
		case isPerturbation && !ValidName(tr):
			ps = append(ps, Problem{Section: section, Line: n, Msg: fmt.Sprintf("the line starts with %q, which is not perturbation/<name> for a perturbation's name", head)})
		case !ValidName(test):
			ps = append(ps, Problem{Section: section, Line: n, Msg: fmt.Sprintf("the line %s %q, which is not a test's name", gapLead(isPerturbation, head), test)})
		case text == "":
			ps = append(ps, Problem{Section: section, Line: n, Msg: fmt.Sprintf("the line names %s and has no text: say what is right, and the issue it waits on", g.Case())})
		case text[0] == ' ':
			ps = append(ps, Problem{Section: section, Line: n, Msg: "the test's name is followed by more than one space"})
		case seen[g.Case()] > 0:
			ps = append(ps, Problem{Section: section, Line: n, Msg: fmt.Sprintf("lines %d and %d both mark the case of %s", seen[g.Case()], n, g.Case())})
		default:
			seen[g.Case()] = n
			gaps = append(gaps, g)
		}
	}
	return gaps, ps
}

func gapLead(isPerturbation bool, head string) string {
	if isPerturbation {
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
