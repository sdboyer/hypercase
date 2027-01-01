// Package archive reads and writes hypercase's archives. An archive is one
// txtar file of an input, its base, as people write it: its description,
// its in/ files, what it states and its hand-written variants. What updates
// write for it, the goldens of every hypercase and each perturbation's variant,
// is in its packed files, in harness directories under testdata/hypercase/,
// so an archive read alone has none of it. snapshot.ReadMerged reads an
// archive merged with its packed files, as a run reads it.
//
// The package doesn't import testing, so commands and a project's own code
// can read and write archives the way a test does.
package archive

import (
	"bytes"
	"errors"
	"fmt"
	"io/fs"
	"path"
	"slices"
	"sort"
	"strconv"
	"strings"
	"unicode/utf8"

	"golang.org/x/tools/txtar"
)

// An Archive is a parsed archive: its comment, which describes the base, and
// its sections in file order.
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
// length, so an append to one never writes over the next. An archive's
// file has only what people write, so the Archive Parse returns has no
// hypercase's out/ or via/ files, and [Archive.Variants] lists none of the
// perturbations' variants: snapshot.ReadMerged reads the archive with
// them.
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
	Flaws        = "flaws"
	Properties   = "properties"
	Gaps         = "gaps"
	Variant      = "variant"
	Perturbation = "perturbation"
)

// ParamsTree is the input tree name reserved for parameters, which no
// archive carries: in/params/ is a problem of the archive's form.
const ParamsTree = "params"

// ChecksDir is the directory name reserved for corpus checks' findings,
// checks/ in the harness directory of the package that owns the checks,
// beside its corpus directories, so no corpus directory has it.
const ChecksDir = "checks"

// RegistriesDir is the directory name reserved for a repository's
// registries, testdata/hypercase/ at its top, which may be a corpus root,
// so no corpus directory has it, and the archive walk of every corpus root
// passes over its testdata/hypercase/.
const RegistriesDir = "hypercase"

// ValidCorpusDir reports whether s is a name a corpus's directory may
// have: one the naming rule accepts, other than ChecksDir and
// RegistriesDir. Registration refuses any other directory of a corpus
// type or of a suite's Corpus.
func ValidCorpusDir(s string) bool {
	return ValidName(s) && s != ChecksDir && s != RegistriesDir
}

// ReservedFor says what a reserved directory name, ChecksDir or
// RegistriesDir, is reserved for, in a refusal of a corpus's directory of
// that name.
func ReservedFor(dir string) string {
	if dir == RegistriesDir {
		return "the repository's registries"
	}
	return "corpus checks' findings"
}

// topLevel is the closed set.
var topLevel = map[string]bool{
	In:           true,
	Out:          true,
	Via:          true,
	Flaws:        true,
	Properties:   true,
	Gaps:         true,
	Variant:      true,
	Perturbation: true,
}

// HandWritten reports whether a section of the given name is written by a
// person and never touched by an update, as [Member.HandWritten] says. The
// answer depends on the name alone. A name [ParseMember] refuses is no
// section's of an archive the check passes, so it is neither.
func HandWritten(name string) bool {
	m, err := ParseMember(name)
	return err == nil && m.HandWritten()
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

// Check reports the problems of the archive's form, in section order. An
// archive with a problem of form runs no hypercases, and no update writes its
// hypercases' files. It takes each section's name apart with [ParseMember],
// whose refusal is the section's problem, and refuses a section an update
// writes, which is a member of a packed file in a harness directory, under
// testdata/hypercase/, since an archive is what people write.
func (a *Archive) Check() []Problem { return a.check(false) }

// CheckWithWritten reports the problems of form of an archive in memory
// that has sections an update writes, as Check does, but refuses none of
// those: a perturbation's variant as a run makes it, or an archive merged
// with the members of packed files. It refuses a perturbation's declined
// section that isn't UTF-8, since a reason, which [CheckDeclined] judges,
// is text.
func (a *Archive) CheckWithWritten() []Problem { return a.check(true) }

func (a *Archive) check(written bool) []Problem {
	var ps []Problem
	seen := map[string]bool{}
	var names []string
	for _, s := range a.Sections {
		if seen[s.Name] {
			ps = append(ps, Problem{Section: s.Name, Msg: "the section appears twice"})
			continue
		}
		seen[s.Name] = true
		m, err := ParseMember(s.Name)
		if !errors.Is(err, errNotPath) {
			names = append(names, s.Name)
		}
		if err != nil {
			ps = append(ps, Problem{Section: s.Name, Msg: err.Error()})
			continue
		}
		if !written && !m.HandWritten() {
			ps = append(ps, Problem{Section: s.Name, Msg: "it goes in a packed file in a harness directory under testdata/hypercase/, and an archive has only what people write"})
			continue
		}
		switch m.Top() {
		case Flaws:
			_, lps := ParseFlawsIn(s.Name, s.Data)
			ps = append(ps, lps...)
		case Properties:
			_, lps := ParsePropertiesIn(s.Name, s.Data)
			ps = append(ps, lps...)
		case Gaps:
			_, lps := ParseGapsIn(s.Name, s.Data)
			ps = append(ps, lps...)
		case Declined:
			if !utf8.Valid(s.Data) {
				ps = append(ps, Problem{Section: s.Name, Msg: "the section isn't UTF-8: a declined section is a reason, which is text"})
			}
		}
	}
	ps = append(append(ps, Conflicts(names)...), Unpackable(names)...)
	if len(ps) == 0 {
		ps = a.checkVariants()
	}
	return ps
}

// CheckVia reports the problems of form that the sections of a file
// morphism's product would have: the product's files are at paths in its
// input view, and its sections are via/<morphism>/<lang>/<path>, in the
// input id. It reports a file outside any tree or in the tree params, one
// that is also the directory of another, and one [Unpackable] reports.
func CheckVia(id InputID, morphism TestID, paths []string) []Problem {
	var ps []Problem
	var names []string
	for _, p := range paths {
		name := id.Via(morphism, p).String()
		names = append(names, name)
		if _, err := ParseMember(name); err != nil {
			ps = append(ps, Problem{Section: name, Msg: err.Error()})
		}
	}
	return append(append(ps, Conflicts(names)...), Unpackable(names)...)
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
	set := map[string]bool{}
	for _, n := range names {
		set[n] = true
	}
	var ps []Problem
	for _, n := range names {
		for d := path.Dir(n); d != "."; d = path.Dir(d) {
			if set[d] {
				ps = append(ps, Problem{Section: d, Msg: fmt.Sprintf("it is also the directory of %s", n)})
				break
			}
		}
	}
	return ps
}

// Unpackable reports each of names, section names, that a packed file
// can't have the member of, quoted: a name with a newline, which would end
// the member's header, or one that isn't UTF-8.
func Unpackable(names []string) []Problem {
	var ps []Problem
	for _, n := range names {
		why := ""
		switch {
		case strings.Contains(n, "\n"):
			why = "it has a newline, which would end the member's header"
		case !utf8.ValidString(n):
			why = "it isn't UTF-8"
		default:
			continue
		}
		ps = append(ps, Problem{Section: strconv.Quote(n), Msg: "a packed file can't have a member of that name: " + why})
	}
	return ps
}

// Description checks the archive's comment, which describes its base. It
// is required, and is prose only.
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

// Place returns the archive with every update-written section in its
// place, as an archive merged with the members of packed files orders
// them. The base comes first: its hand-written sections in the order
// written, then via/ and out/, each sorted by name. Each hand-written
// variant follows, in the order written, laid out the same way. Each
// perturbation's variant comes last, by the perturbation's name: in/
// sorted by name, then delete, then declined, then via/ and out/, each
// sorted by name. Where a section goes depends only on names and on the
// hand-written sections, never on where it sat.
func (a *Archive) Place() *Archive {
	type group struct{ hand, in, del, declined, via, out []Section }
	groups := map[InputID]*group{}
	var perturbations []InputID
	for _, s := range a.Sections {
		// A name the grammar refuses, which only an archive the check
		// refuses has, sits with the hand-written sections of the input
		// its first elements name.
		id, _ := SplitInput(s.Name)
		g := groups[id]
		if g == nil {
			g = &group{}
			groups[id] = g
			if id.Kind() == Perturbation {
				perturbations = append(perturbations, id)
			}
		}
		m, err := ParseMember(s.Name)
		switch {
		case err != nil || m.HandWritten():
			g.hand = append(g.hand, s)
		case m.Top() == In:
			g.in = append(g.in, s)
		case m.Top() == Delete:
			g.del = append(g.del, s)
		case m.Top() == Declined:
			g.declined = append(g.declined, s)
		case m.Top() == Via:
			g.via = append(g.via, s)
		default:
			g.out = append(g.out, s)
		}
	}
	order := []InputID{{}}
	for _, n := range a.variantOrder() {
		order = append(order, VariantID(n))
	}
	slices.SortFunc(perturbations, InputID.Compare)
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
