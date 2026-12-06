package archive

import (
	"fmt"
	"regexp"
	"strings"

	"github.com/sdboyer/hypercase/internal/oldname"
	"github.com/sdboyer/hypercase/internal/registry"
)

// nameRE is hypercase's naming rule: lowercase ASCII letters and digits, in
// words joined by single hyphens, starting with a letter.
var nameRE = regexp.MustCompile(`^[a-z][a-z0-9]*(-[a-z0-9]+)*$`)

// ValidName reports whether s follows hypercase's naming rule, which covers
// archives, columns and properties.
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

// ParseProperties parses a properties section: each line is exactly one
// property's name. A blank line, a name stated twice and an empty section
// are each a problem of form.
func ParseProperties(data []byte) ([]string, []Problem) {
	return ParsePropertiesIn(Properties, data)
}

// ParsePropertiesIn parses the properties section of the given name: the
// base's, properties, or a hand-written variant's,
// variant/<name>/properties. Its problems name the section.
func ParsePropertiesIn(section string, data []byte) ([]string, []Problem) {
	var names []string
	var ps []Problem
	seen := map[string]int{}
	ls := lines(data)
	if len(ls) == 0 {
		return nil, []Problem{{Section: section, Msg: "the section is empty; a case with no properties has no properties section"}}
	}
	for i, l := range ls {
		n := i + 1
		switch {
		case l == "":
			ps = append(ps, Problem{Section: section, Line: n, Msg: "the line is blank"})
		case !ValidName(l):
			ps = append(ps, Problem{Section: section, Line: n, Msg: fmt.Sprintf("%q is not one property's name, which is %s", l, NameRule)})
		case seen[l] > 0:
			ps = append(ps, Problem{Section: section, Line: n, Msg: fmt.Sprintf("%s is stated twice, on lines %d and %d", l, seen[l], n)})
		default:
			seen[l] = n
			names = append(names, l)
		}
	}
	return names, ps
}

// A Gap is one line of a gaps section: a known gap, which marks one cell as
// known to be wrong, and freezes it.
type Gap struct {
	// Perturbation names the perturbation whose variant holds the cell, for a
	// line of the base's gaps that starts perturbation/<name>. It is "" for a
	// line that marks the case's own cell.
	Perturbation string
	Column       string // the column whose cell the line marks
	Text         string // what is right, and the issue it waits on
	Line         int    // the line's number in the section
	Raw          string // the line as written
}

// Cell names the cell the line marks, in a message: the column, after
// perturbation/<name> for a cell of a perturbation's variant.
func (g Gap) Cell() string {
	if g.Perturbation != "" {
		return Perturbation + "/" + g.Perturbation + " " + g.Column
	}
	return g.Column
}

// ParseGaps parses the base's gaps section. Each line is a column's name,
// one space, then the text, to the end of the line; a line that marks a
// cell of a perturbation's variant starts with perturbation/<name> and one
// space. Text that is empty or starts with a space, a blank line, two lines
// for one cell and an empty section are each a problem of form.
func ParseGaps(data []byte) ([]Gap, []Problem) {
	return ParseGapsIn(Gaps, data)
}

// ParseGapsIn parses the gaps section of the given name: the base's, gaps,
// or a hand-written variant's, variant/<name>/gaps. Only the base's holds
// lines for perturbations' variants: a hand-written variant's marks its own
// cells. Its problems name the section.
func ParseGapsIn(section string, data []byte) ([]Gap, []Problem) {
	kind, _, _ := SplitCase(section)
	perturbations := kind == ""
	ls := lines(data)
	if len(ls) == 0 {
		return nil, []Problem{{Section: section, Msg: "the section is empty; a case with no known gaps has no gaps section"}}
	}
	type parsedLine struct {
		g       Gap
		head    string // the line's head, by today's name
		oldHead string // in the base's gaps, the head of a line that starts with the old name
		msg     string // what refuses the line, by today's name
	}
	parsed := make([]parsedLine, len(ls))
	for i, l := range ls {
		n := i + 1
		// A line of the base's gaps that starts with the old name is read
		// by today's, so it is told to take today's name only where the
		// line would then pass.
		oldHead, _, _ := strings.Cut(l, " ")
		if !strings.HasPrefix(oldHead, oldname.Perturbation+"/") {
			oldHead = ""
		} else if perturbations {
			l = oldname.Rename(l)
		}
		head, text, _ := strings.Cut(l, " ")
		tr, isPerturbation := strings.CutPrefix(head, Perturbation+"/")
		col := head
		if isPerturbation {
			col, text, _ = strings.Cut(text, " ")
		} else {
			tr = ""
		}
		g := Gap{Perturbation: tr, Column: col, Text: text, Line: n, Raw: l}
		var msg string
		switch {
		case l == "":
			msg = "the line is blank"
		case (isPerturbation || oldHead != "") && !perturbations:
			msg = fmt.Sprintf("the line starts with %s, and a hand-written variant's gaps mark its own cells. A known gap in a perturbation's variant is a line of the base's gaps", head)
			if oldHead != "" {
				msg += fmt.Sprintf(", and since registry format %d, such a line starts with %s/<name>", registry.PerturbationFormat, Perturbation)
			}
		case isPerturbation && !ValidName(tr):
			msg = fmt.Sprintf("the line starts with %q, which is not perturbation/<name> for a perturbation's name", head)
		case !ValidName(col):
			msg = fmt.Sprintf("the line %s %q, which is not a column's name", gapLead(isPerturbation, head), col)
		case text == "":
			msg = fmt.Sprintf("the line names %s and has no text: say what is right, and the issue it waits on", g.Cell())
		case text[0] == ' ':
			msg = "the column's name is followed by more than one space"
		}
		if !perturbations {
			oldHead = ""
		}
		parsed[i] = parsedLine{g: g, head: head, oldHead: oldHead, msg: msg}
	}
	// Of the lines that mark one cell, one is kept: the first that starts
	// with today's name, or the first where none does. So a line by the
	// old name is refused where one by today's marks its cell, as a
	// section under the old name is where a section has its new name. Each
	// other line is refused, naming the kept line.
	kept := map[string]int{}
	for i, pl := range parsed {
		if pl.msg != "" {
			continue
		}
		k, ok := kept[pl.g.Cell()]
		if !ok || parsed[k].oldHead != "" && pl.oldHead == "" {
			kept[pl.g.Cell()] = i
		}
	}
	for i := range parsed {
		pl := &parsed[i]
		if pl.msg != "" {
			continue
		}
		if k := kept[pl.g.Cell()]; k != i {
			pl.msg = fmt.Sprintf("lines %d and %d both mark the cell of %s", min(i, k)+1, max(i, k)+1, pl.g.Cell())
		}
	}
	var gaps []Gap
	var ps []Problem
	for i, pl := range parsed {
		msg := pl.msg
		if pl.oldHead != "" {
			lead := fmt.Sprintf("the line starts with %s: before registry format %d, a perturbation's variant was named %s/<name>, and it is %s/<name> now", pl.oldHead, registry.PerturbationFormat, oldname.Perturbation, Perturbation)
			if msg == "" {
				msg = lead + ", so start the line with " + pl.head
			} else {
				msg = fmt.Sprintf("%s, and started with %s, the line would still be refused: %s", lead, pl.head, msg)
			}
		}
		if msg != "" {
			ps = append(ps, Problem{Section: section, Line: i + 1, Msg: msg})
		} else {
			gaps = append(gaps, pl.g)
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

// Properties returns the properties the case states, in the order written.
// It is meant for an archive [Archive.Check] passes.
func (a *Archive) Properties() []string {
	data, ok := a.Section(Properties)
	if !ok {
		return nil
	}
	names, _ := ParseProperties(data)
	return names
}

// Gaps returns the case's known gaps, in the order written. It is meant
// for an archive [Archive.Check] passes.
func (a *Archive) Gaps() []Gap {
	data, ok := a.Section(Gaps)
	if !ok {
		return nil
	}
	gaps, _ := ParseGaps(data)
	return gaps
}
