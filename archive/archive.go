// Package archive reads and writes hypercase's archives. An archive is one
// txtar file holding one case: its description, its inputs and its goldens.
//
// The package doesn't import testing, so commands and a project's own code
// can read and write archives the way a test does.
package archive

import (
	"bytes"
	"fmt"
	"io/fs"
	"maps"
	"path"
	"slices"
	"sort"
	"strings"

	"github.com/sdboyer/hypercase/internal/registry"
	"golang.org/x/tools/txtar"
)

// An Archive is a parsed archive: its comment, which describes the case, and
// its sections in the order the file holds them.
type Archive struct {
	Comment  []byte
	Sections []Section
}

// A Section is one file of an archive.
type Section struct {
	Name string
	Data []byte
}

// Parse parses an archive. txtar has no syntax errors, so Parse always
// succeeds; [Archive.Check] reports problems of the archive's form. The
// comment and the sections' data share data's bytes, each clipped to its
// length, so an append to one never writes over the next.
func Parse(data []byte) *Archive {
	ta := txtar.Parse(data)
	a := &Archive{Comment: slices.Clip(ta.Comment)}
	for _, f := range ta.Files {
		a.Sections = append(a.Sections, Section{Name: f.Name, Data: slices.Clip(f.Data)})
	}
	return a
}

// Format returns the archive's bytes.
func (a *Archive) Format() []byte {
	ta := &txtar.Archive{Comment: a.Comment}
	for _, s := range a.Sections {
		ta.Files = append(ta.Files, txtar.File{Name: s.Name, Data: s.Data})
	}
	return txtar.Format(ta)
}

// Section returns the named section's data, and whether the archive has it.
func (a *Archive) Section(name string) ([]byte, bool) {
	for _, s := range a.Sections {
		if s.Name == name {
			return s.Data, true
		}
	}
	return nil, false
}

// Clone returns a copy of the archive that shares no slices with it.
func (a *Archive) Clone() *Archive {
	c := &Archive{Comment: bytes.Clone(a.Comment)}
	for _, s := range a.Sections {
		c.Sections = append(c.Sections, Section{Name: s.Name, Data: bytes.Clone(s.Data)})
	}
	return c
}

// The framework's top-level names. The top level of an archive is a closed
// set: any other name is a problem of the archive's form.
const (
	In           = "in"
	Out          = "out"
	Via          = "via"
	Properties   = "properties"
	Gaps         = "gaps"
	Variant      = "variant"
	Perturbation = "perturbation"
)

// OldPerturbation is the top-level name a perturbation's variant had
// before [registry.PerturbationFormat]. It is in no archive of that format
// or a later one: a section named by it or under it, and a gaps line that
// starts with OldPerturbation/<name>, is a problem of form. The problem of
// a section, or of a line of the base's gaps, names the [Perturbation]
// section or line to write in its place where that would pass. That of a
// hand-written variant's line says the line belongs in the base's gaps,
// whose lines start with Perturbation/<name>.
const OldPerturbation = "transform"

// ParamsTree is the input tree name reserved for parameters, which no
// archive carries: in/params/ is a problem of the archive's form.
const ParamsTree = "params"

// ChecksDir is the directory name reserved for corpus checks' findings,
// testdata/checks/ in the package that owns the checks, so no corpus
// directory has it.
const ChecksDir = "checks"

// topLevel is the closed set.
var topLevel = map[string]bool{
	In:           true,
	Out:          true,
	Via:          true,
	Properties:   true,
	Gaps:         true,
	Variant:      true,
	Perturbation: true,
}

// HandWritten reports whether a section of the given name is written by a
// person and never touched by an update. The answer depends on the name
// alone.
func HandWritten(name string) bool {
	kind, _, rest := SplitCase(name)
	if kind == Perturbation {
		return false
	}
	top, _, _ := strings.Cut(rest, "/")
	switch top {
	case Out, Via:
		return false
	}
	return true
}

// A Problem is a problem of an archive's form, or of its description.
type Problem struct {
	Section string // the section the problem is in, or "" for the comment or the archive as a whole
	Line    int    // the 1-based line within the section, or 0
	Msg     string
}

func (p Problem) String() string {
	switch {
	case p.Section == "":
		return p.Msg
	case p.Line > 0:
		return fmt.Sprintf("%s, line %d: %s", p.Section, p.Line, p.Msg)
	}
	return fmt.Sprintf("%s: %s", p.Section, p.Msg)
}

// checkOld reports the problems of a section under [OldPerturbation]. It
// says to rename the section only where the renamed section passes the
// checks of a perturbation's variant and sits with the archive's other
// sections, each renamed too; otherwise it gives the problems the renamed
// section would have. today holds the names of the sections not under
// OldPerturbation, and conflicts the problems of the renamed section's
// conflicts that are its to report, as Check gives them.
func checkOld(s Section, today map[string]bool, conflicts []string) []Problem {
	lead := fmt.Sprintf("before registry format %d, a perturbation's variant was under %s/, and it is under %s/ now", registry.PerturbationFormat, OldPerturbation, Perturbation)
	renamed := NewName(s.Name)
	kind, name, rest := SplitCase(renamed)
	rps := checkVariant(Section{Name: renamed, Data: s.Data}, kind, name, rest)
	if today[renamed] {
		rps = append(rps, Problem{Msg: "the section appears twice"})
	}
	for _, c := range conflicts {
		rps = append(rps, Problem{Msg: c})
	}
	if len(rps) == 0 {
		return []Problem{{Section: s.Name, Msg: lead + ": rename the section " + renamed}}
	}
	ps := make([]Problem, len(rps))
	for i, p := range rps {
		ps[i] = Problem{Section: s.Name, Line: p.Line, Msg: fmt.Sprintf("%s, and as %s, the section would still be refused: %s", lead, renamed, p.Msg)}
	}
	return ps
}

// NewName returns a section's name as an archive of
// [registry.PerturbationFormat] or later names it: with [OldPerturbation],
// where it is the name's first element, renamed [Perturbation], and any
// other name as it is. A line of a gaps section that starts with
// OldPerturbation/ is renamed so too, since the first element ends at the
// first slash.
func NewName(section string) string {
	top, rest, slash := strings.Cut(section, "/")
	switch {
	case top != OldPerturbation:
		return section
	case slash:
		return Perturbation + "/" + rest
	}
	return Perturbation
}

// Check reports the problems of the archive's form, in section order. An
// archive with a problem of form runs no cells, and no update writes it.
func (a *Archive) Check() []Problem {
	// The conflicts are found among the sections' names, each valid one
	// once, with each old name renamed, as they would be once every old
	// name is renamed. One between two sections not under the old name is
	// reported after the sections' own problems, as Conflicts reports it.
	// One of a section under the old name is that section's to report:
	// the directory's when both are, as Conflicts gives it, and otherwise
	// the old-named section's, since the other has no such name.
	// Each name is at the place of its first section of today's name, or
	// else of its first, so the conflicts of today's names come in
	// Conflicts' order.
	place := map[string]int{}
	today := map[string]bool{}
	for i, s := range a.Sections {
		if !fs.ValidPath(s.Name) || s.Name == "." {
			continue
		}
		n := NewName(s.Name)
		if _, ok := place[n]; !ok || n == s.Name && !today[n] {
			place[n] = i
		}
		if n == s.Name {
			today[n] = true
		}
	}
	all := slices.SortedFunc(maps.Keys(place), func(a, b string) int { return place[a] - place[b] })
	var conflicts []Problem
	oldConflicts := map[string][]string{} // by an old-named section's new name
	for _, c := range nearestDirs(all) {
		switch {
		case !today[c.dir]:
			oldConflicts[c.dir] = append(oldConflicts[c.dir], c.dirMsg())
		case !today[c.name]:
			oldConflicts[c.name] = append(oldConflicts[c.name], fmt.Sprintf("its directory %s is also a section", c.dir))
		default:
			conflicts = append(conflicts, Problem{Section: c.dir, Msg: c.dirMsg()})
		}
	}
	var ps []Problem
	seen := map[string]bool{}
	for _, s := range a.Sections {
		if seen[s.Name] {
			ps = append(ps, Problem{Section: s.Name, Msg: "the section appears twice"})
			continue
		}
		seen[s.Name] = true
		if !fs.ValidPath(s.Name) || s.Name == "." {
			ps = append(ps, Problem{Section: s.Name, Msg: "the name is not a valid slash path"})
			continue
		}
		top, rest, _ := strings.Cut(s.Name, "/")
		if top == OldPerturbation {
			ps = append(ps, checkOld(s, today, oldConflicts[NewName(s.Name)])...)
			continue
		}
		if !topLevel[top] {
			ps = append(ps, Problem{Section: s.Name, Msg: fmt.Sprintf("%s is not one of the framework's top-level names (%s)", top, topLevelList())})
			continue
		}
		switch top {
		case In:
			ps = append(ps, checkIn(s.Name, rest)...)
		case Out:
			ps = append(ps, checkOut(s.Name, rest)...)
		case Via:
			ps = append(ps, checkVia(s.Name, rest)...)
		case Properties, Gaps:
			if rest != "" {
				ps = append(ps, Problem{Section: s.Name, Msg: fmt.Sprintf("%s is one section, with nothing below it", top)})
				continue
			}
			if top == Properties {
				_, lps := ParsePropertiesIn(s.Name, s.Data)
				ps = append(ps, lps...)
			} else {
				_, lps := ParseGapsIn(s.Name, s.Data)
				ps = append(ps, lps...)
			}
		case Variant, Perturbation:
			kind, name, vrest := SplitCase(s.Name)
			ps = append(ps, checkVariant(s, kind, name, vrest)...)
		}
	}
	ps = append(ps, conflicts...)
	if len(ps) == 0 {
		ps = a.checkVariants()
	}
	return ps
}

// checkIn reports the problems of an input's name: section is the whole
// name, and rest its part below in/.
func checkIn(section, rest string) []Problem {
	tree, file, _ := strings.Cut(rest, "/")
	prefix := strings.TrimSuffix(section, rest)
	switch {
	case file == "":
		return []Problem{{Section: section, Msg: fmt.Sprintf("an input belongs in a tree, as %s<tree>/<file>", prefix)}}
	case tree == ParamsTree:
		return []Problem{{Section: section, Msg: "the tree name params is reserved: a column's parameters are fixed in Go, or derived from the archive's name, and an archive carries none"}}
	}
	return nil
}

// checkOut reports the problems of an output's name: section is the whole
// name, and rest its part below out/.
func checkOut(section, rest string) []Problem {
	col, file, _ := strings.Cut(rest, "/")
	if col == "" || file == "" {
		return []Problem{{Section: section, Msg: fmt.Sprintf("an output belongs under its column, as %s<column>/<file>", strings.TrimSuffix(section, rest))}}
	}
	return nil
}

// checkVia reports the problems of the name of one file of a bytes lift's
// product: section is the whole name, and rest its part below via/, empty
// for a section named via itself. The product is an input view, laid out
// as an archive's in/ is.
func checkVia(section, rest string) []Problem {
	prefix := strings.TrimSuffix(section, rest)
	if !strings.HasSuffix(prefix, "/") {
		prefix += "/"
	}
	lift, file, _ := strings.Cut(rest, "/")
	tree, below, _ := strings.Cut(file, "/")
	switch {
	case lift == "" || file == "":
		return []Problem{{Section: section, Msg: fmt.Sprintf("a product belongs under its lift, as %s<lift>/<tree>/<file>", prefix)}}
	case below == "":
		return []Problem{{Section: section, Msg: fmt.Sprintf("a product's file belongs in a tree, as %s%s/<tree>/<file>", prefix, lift)}}
	case tree == ParamsTree:
		return []Problem{{Section: section, Msg: "the tree name params is reserved in every input view, a product's included"}}
	}
	return nil
}

// CheckVia reports the problems of form that the sections holding a bytes
// lift's product would have: the product's files are at paths in its
// input view, and its sections are via/<lift>/<path>, after the prefix of
// the case's sections. It reports a file outside any tree or in the tree
// params, and one that is also the directory of another.
func CheckVia(prefix, lift string, paths []string) []Problem {
	var ps []Problem
	var names []string
	for _, p := range paths {
		name := prefix + Via + "/" + lift + "/" + p
		names = append(names, name)
		ps = append(ps, checkVia(name, lift+"/"+p)...)
	}
	return append(ps, Conflicts(names)...)
}

func topLevelList() string {
	names := make([]string, 0, len(topLevel))
	for n := range topLevel {
		names = append(names, n)
	}
	sort.Strings(names)
	return strings.Join(names, ", ")
}

// Conflicts reports each section name that is also a directory of another,
// which no file tree can hold.
func Conflicts(names []string) []Problem {
	var ps []Problem
	for _, c := range nearestDirs(names) {
		ps = append(ps, Problem{Section: c.dir, Msg: c.dirMsg()})
	}
	return ps
}

// A dirConflict is a section's name and the nearest of its directories
// that is also a section's.
type dirConflict struct{ dir, name string }

// dirMsg is the problem of the conflict's directory.
func (c dirConflict) dirMsg() string {
	return "the section is also the directory of " + c.name
}

// nearestDirs returns the conflicts Conflicts reports among names, in the
// order of the names whose directories they are.
func nearestDirs(names []string) []dirConflict {
	set := map[string]bool{}
	for _, n := range names {
		set[n] = true
	}
	var cs []dirConflict
	for _, n := range names {
		for d := path.Dir(n); d != "."; d = path.Dir(d) {
			if set[d] {
				cs = append(cs, dirConflict{d, n})
				break
			}
		}
	}
	return cs
}

// Description checks the archive's comment, which describes its case. It is
// required, and holds prose only.
func (a *Archive) Description() []Problem {
	return CheckDescription(a.Comment)
}

// CheckDescription checks a description written in an archive: it is
// required, and holds no key: value lines.
func CheckDescription(text []byte) []Problem {
	if len(bytes.TrimSpace(text)) == 0 {
		return []Problem{{Msg: "the archive has no description: its comment, the text before the first section, is empty"}}
	}
	var ps []Problem
	for i, line := range strings.Split(strings.TrimSuffix(string(text), "\n"), "\n") {
		if keyValue(line) {
			ps = append(ps, Problem{Msg: fmt.Sprintf("line %d of the comment is a key: value line, and the comment is prose: %q", i+1, line)})
		}
	}
	return ps
}

// keyValue reports whether a line reads as a key: value line, a lowercase
// key and a colon at its start.
func keyValue(line string) bool {
	key, _, ok := strings.Cut(line, ":")
	if !ok || key == "" {
		return false
	}
	if rest := line[len(key)+1:]; rest != "" && rest[0] != ' ' {
		return false
	}
	for i, r := range key {
		switch {
		case r >= 'a' && r <= 'z':
		case i > 0 && (r >= '0' && r <= '9' || r == '-' || r == '_'):
		default:
			return false
		}
	}
	return true
}

// View returns the base's input view: every section under in/, with the
// prefix removed. It reads the base, as [Archive.Base] does; read the Base
// once to make the views of the base and its variants.
func (a *Archive) View() fs.FS { return a.Base().View() }

// HandWrittenSections returns the archive's hand-written sections, in the
// order the file holds them.
func (a *Archive) HandWrittenSections() []Section {
	var hs []Section
	for _, s := range a.Sections {
		if HandWritten(s.Name) {
			hs = append(hs, s)
		}
	}
	return hs
}

// Place returns the archive with every update-written section in its place.
// The base comes first: its hand-written sections in the order written,
// then via/ and out/, each sorted by name. Each hand-written variant
// follows, in the order written, laid out the same way. Each perturbation's
// variant comes last, by the perturbation's name: in/ sorted by name, then
// delete, then declined, then via/ and out/, each sorted by name. Where a
// section goes depends only on names and on the hand-written sections,
// never on where it sat.
func (a *Archive) Place() *Archive {
	type group struct{ hand, in, del, declined, via, out []Section }
	groups := map[string]*group{}
	var perturbations []string
	for _, s := range a.Sections {
		kind, name, rest := SplitCase(s.Name)
		c := ""
		if kind != "" {
			c = kind + "/" + name
		}
		g := groups[c]
		if g == nil {
			g = &group{}
			groups[c] = g
			if kind == Perturbation {
				perturbations = append(perturbations, c)
			}
		}
		top, _, _ := strings.Cut(rest, "/")
		switch {
		case HandWritten(s.Name):
			g.hand = append(g.hand, s)
		case top == In:
			g.in = append(g.in, s)
		case rest == Delete:
			g.del = append(g.del, s)
		case kind == Perturbation && rest == Declined:
			g.declined = append(g.declined, s)
		case top == Via:
			g.via = append(g.via, s)
		default:
			g.out = append(g.out, s)
		}
	}
	order := []string{""}
	for _, n := range a.variantOrder() {
		order = append(order, Variant+"/"+n)
	}
	slices.Sort(perturbations)
	order = append(order, perturbations...)

	p := &Archive{Comment: a.Comment}
	byName := func(a, b Section) int { return strings.Compare(a.Name, b.Name) }
	for _, c := range order {
		g := groups[c]
		if g == nil {
			continue
		}
		for _, ss := range [][]Section{g.in, g.via, g.out} {
			slices.SortStableFunc(ss, byName)
		}
		for _, ss := range [][]Section{g.hand, g.in, g.del, g.declined, g.via, g.out} {
			p.Sections = append(p.Sections, ss...)
		}
	}
	return p
}

// Placed reports whether the archive's bytes are what an update writes: its
// update-written sections in their place, in txtar's canonical form.
func Placed(data []byte) bool {
	return bytes.Equal(Parse(data).Place().Format(), data)
}

// HandWrittenEqual reports whether two archives have the same comment and
// the same hand-written sections, in the same order, byte for byte.
func HandWrittenEqual(a, b *Archive) bool {
	if !bytes.Equal(a.Comment, b.Comment) {
		return false
	}
	ha, hb := a.HandWrittenSections(), b.HandWrittenSections()
	return slices.EqualFunc(ha, hb, func(x, y Section) bool {
		return x.Name == y.Name && bytes.Equal(x.Data, y.Data)
	})
}

// Holds reports why a section's data can't be held in an archive, or nil
// when it can: what an archive holds reads back byte for byte.
func Holds(data []byte) error {
	const name = "x"
	got := Parse(txtar.Format(&txtar.Archive{Files: []txtar.File{{Name: name, Data: data}}}))
	if len(got.Sections) == 1 && got.Sections[0].Name == name && bytes.Equal(got.Sections[0].Data, data) {
		return nil
	}
	if len(data) > 0 && data[len(data)-1] != '\n' {
		return fmt.Errorf("it has no final newline, which an archive adds")
	}
	for i, line := range bytes.SplitAfter(data, []byte("\n")) {
		if a := Parse(append([]byte("\n"), line...)); len(a.Sections) > 0 {
			return fmt.Errorf("its line %d is shaped like a section marker, which starts another section when the archive is read", i+1)
		}
	}
	return fmt.Errorf("it doesn't read back as written")
}

// HoldsName reports why a section of the given name can't be held in an
// archive, or nil when it can: what an archive holds reads back as
// written, and a name ends at its marker line's end, less the spaces
// around it.
func HoldsName(name string) error {
	got := Parse(txtar.Format(&txtar.Archive{Files: []txtar.File{{Name: name, Data: []byte("x\n")}}}))
	switch {
	case len(got.Sections) == 1 && got.Sections[0].Name == name:
		return nil
	case strings.Contains(name, "\n"):
		return fmt.Errorf("its name holds a newline, which ends a section's marker line")
	case len(got.Sections) == 1:
		return fmt.Errorf("its name reads back as %q, since an archive trims the spaces around a section's name", got.Sections[0].Name)
	}
	return fmt.Errorf("its name doesn't read back as written")
}
