// Package docmark reads the markers of hypercase's Markdown docs, and what
// each marked block shows. The doc golden checks each marked block against
// what it shows, and the tutorial's site shows each block's file in its
// place, both through this package.
//
// A code block in a doc can name what it shows with a marker, an HTML
// comment on the line directly before the block's opening fence. A marker
// names a path under walkthrough/, or, for a source or a tree marker, under
// the harness directory of a package under walkthrough/,
// testdata/hypercase/<lang>/walkthrough~<path>/, where the package's update
// writes:
//
//	<!-- source: walkthrough/sheets/step01/evaluate_test.go -->
//	<!-- source: walkthrough/sheets/step02/evaluate_test.go#loop -->
//	<!-- source: testdata/hypercase/go/walkthrough~sheets~tutorial~step04/sheet/loop.hypercase -->
//	<!-- tree: testdata/hypercase/go/walkthrough~sheets~tutorial~step03 -->
//	<!-- sections: walkthrough/sheets/tutorial/step07/testdata/sheet/twice.txtar variant/cycle/ -->
//	<!-- matrix: walkthrough/sheets/tutorial/step06 parse evaluate -->
//
// A source block shows a file. The second form names a region of a Go file:
// the lines between the delimiter lines "// doc:begin loop" and
// "// doc:end loop", less the blank lines at the region's start and end, so
// that a delimiter can stand apart from the code beside it, as gofmt sets a
// comment after a declaration. A block never shows a delimiter line, its own
// or another region's. The second form also names members of a packed file,
// as in <!-- source: <packed file>#out/evaluate/ -->: the member of that
// name, or, for a name ending in a slash, each member under it, each as it
// is in the file, its header, its bytes and the newline after them. Any
// other file is shown whole, with nothing taken out.
// A Go file shown whole that starts with a comment naming a path under
// walkthrough/ must name itself.
//
// A tree block shows the files under the directory named, one to a line,
// each by its slash path from the directory, in the order of the paths.
//
// A sections block shows the sections of an archive that the names given
// match, in the archive's order, as txtar writes them: a name ending in a
// slash matches every section under it, and any other name the section of
// that name. Each name matches at least one section. The archive is read
// merged with the members of its packed files in the harness directories
// of its corpus root's registries, as a run reads it, so a name may be that of a
// section an update writes.
//
// A matrix block shows the outcome of each hypercase of the corpus root named,
// for the tests named: a row for each input, by archive and variant, and an
// entry for each test, in that order.
//
// A block with no marker shows whatever it shows, and nothing checks it.
package docmark

import (
	"bytes"
	"errors"
	"fmt"
	"io/fs"
	"regexp"
	"strings"

	"github.com/sdboyer/hypercase/archive"
	"github.com/sdboyer/hypercase/internal/conflict"
	"github.com/sdboyer/hypercase/internal/root"
	"github.com/sdboyer/hypercase/internal/subtree"
)

// The kinds of marker.
const (
	Source   = "source"
	Tree     = "tree"
	Sections = "sections"
	Matrix   = "matrix"
)

// Forms lists the forms of a marker, for a message about a malformed one.
const Forms = "<!-- source: <path> -->, <!-- source: <path>#<region> -->, <!-- tree: <directory> -->, " +
	"<!-- sections: walkthrough/<archive> <section>... --> or <!-- matrix: walkthrough/<corpus root> <test>... -->"

// Harnesses says where, besides under walkthrough/, a source or a tree
// marker may name a path.
const Harnesses = "testdata/hypercase/<lang>/walkthrough~<path>/, the harness directory of a package under walkthrough/"

// CRNote says why a doc, and what its blocks show, has no carriage return.
const CRNote = "a line ends with a newline alone, as CommonMark's fences are found here"

var (
	// markerStart is looser than marker, so that a near miss, such as
	// "Source:", a missing colon or an indenting tab, is reported rather
	// than read as prose.
	markerStart = regexp.MustCompile(`(?i)^[ \t]*<!--\s*(?:source|tree|sections|matrix)\b`)
	marker      = regexp.MustCompile(`^ *<!-- (source|tree|sections|matrix): (\S+(?: \S+)*) -->$`)
	sourceArg   = regexp.MustCompile(`^([^#]+)(?:#([A-Za-z0-9_./-]+))?$`)
	delimStart  = regexp.MustCompile(`^//\s*doc:(?:begin|end)\b`)
	delim       = regexp.MustCompile(`^// doc:(begin|end) ([A-Za-z0-9_.-]+)$`)
	header      = regexp.MustCompile(`^// (walkthrough/[^\s:]+)`)
)

// A Marker is a marker's kind and what it names.
type Marker struct {
	Kind string // Source, Tree, Sections or Matrix
	// Text is what follows the marker's colon, as written.
	Text string
	// Path is the file, directory or corpus root named, a slash path from
	// the repository's root, under walkthrough/ or, for a source or a tree
	// marker, under a harness directory, as Harnesses says.
	Path string
	// Region is the region of a Go file, or the members of a packed file,
	// that a source marker names, or "".
	Region string
	// Names are the sections a sections marker names, or the tests a
	// matrix marker names.
	Names []string
}

// parseMarker parses a line that markerStart matches.
func parseMarker(line string) (Marker, error) {
	malformed := errors.New("malformed marker; want " + Forms)
	m := marker.FindStringSubmatch(line)
	if m == nil {
		return Marker{}, malformed
	}
	kind, args, region := m[1], strings.Fields(m[2]), ""
	if kind == Source && len(args) == 1 {
		if s := sourceArg.FindStringSubmatch(args[0]); s != nil {
			args[0], region = s[1], s[2]
		} else {
			args = nil
		}
	}
	one := kind == Source || kind == Tree
	if one && len(args) != 1 || !one && len(args) < 2 {
		return Marker{}, malformed
	}
	switch p := args[0]; {
	case fs.ValidPath(p) && strings.HasPrefix(p, "walkthrough/"):
	case one && fs.ValidPath(p) && underHarness(p):
	case one:
		return Marker{}, fmt.Errorf("the marker names %s, which is not under walkthrough/ or %s", p, Harnesses)
	default:
		return Marker{}, fmt.Errorf("the marker names %s, which is not under walkthrough/", p)
	}
	return Marker{Kind: kind, Text: m[2], Path: args[0], Region: region, Names: args[1:]}, nil
}

// underHarness reports whether the slash path p is the harness directory
// of a package under walkthrough/, or a path under one, as Harnesses says.
func underHarness(p string) bool {
	parts := strings.SplitN(p, "/", 5)
	if len(parts) < 4 || parts[0]+"/"+parts[1] != root.Registries || !archive.ValidName(parts[2]) {
		return false
	}
	pkg, ok := root.PackageOfHarnessDir(parts[3])
	return ok && strings.HasPrefix(pkg.Dir(), "walkthrough/")
}

// A Block is a fenced code block of a doc, with the marker on the line
// directly before its opening fence, if it has one; or a marker that is
// malformed or names no block.
type Block struct {
	// Line is the marker's line, counted from 0, or the opening fence's
	// for a block with no marker.
	Line int
	// Marker is the block's marker, or nil for a block with none.
	Marker *Marker
	// Err is what is wrong with the marker or the block, or nil. Where
	// the marker is malformed, Marker is nil, and the block it may stand
	// before is the next Block, with no marker. Where it names no block,
	// or the block never closes, Open and Close are -1.
	Err error
	// Open and Close are the lines of the block's fences, counted from 0.
	Open, Close int
	// Indent and Fence are the opening fence's indentation and its run of
	// backticks or tildes.
	Indent, Fence string
}

// Scan returns the fenced code blocks of a doc, by its lines, each without
// its newline, and its markers' problems, in doc order. A block that never
// closes runs to the end of the doc, and ends the scan, with a Block whose
// Err says so, at its marker or, where it has none, its opening fence.
func Scan(lines []string) []Block {
	var blocks []Block
	for i := 0; i < len(lines); i++ {
		if !markerStart.MatchString(lines[i]) {
			if indent, fence, ok := OpenFence(lines[i]); ok {
				end, closed := closeFence(lines, i+1, indent, fence)
				if !closed {
					blocks = append(blocks, Block{Line: i, Err: errors.New("the code block never closes"), Open: -1, Close: -1})
					break
				}
				blocks = append(blocks, Block{Line: i, Open: i, Close: end, Indent: indent, Fence: fence})
				i = end
			}
			continue
		}
		m, err := parseMarker(lines[i])
		if err != nil {
			blocks = append(blocks, Block{Line: i, Err: err, Open: -1, Close: -1})
			continue
		}
		var indent, fence string
		ok := false
		if i+1 < len(lines) {
			indent, fence, ok = OpenFence(lines[i+1])
		}
		if !ok {
			blocks = append(blocks, Block{Line: i, Marker: &m, Err: errors.New("the marker is not directly followed by a code block"), Open: -1, Close: -1})
			continue
		}
		end, closed := closeFence(lines, i+2, indent, fence)
		if !closed {
			blocks = append(blocks, Block{Line: i, Marker: &m, Err: errors.New("its code block never closes"), Open: -1, Close: -1})
			break
		}
		blocks = append(blocks, Block{Line: i, Marker: &m, Open: i + 1, Close: end, Indent: indent, Fence: fence})
		i = end
	}
	return blocks
}

// OpenFence reports whether line opens a fenced code block, as CommonMark
// has it outside a container: three or more backticks or tildes, indented by
// at most three spaces, where a backtick fence's info string has no backtick.
// The docs aren't read for containers, so a fence a list indents by four or
// more is not one here.
func OpenFence(line string) (indent, fence string, ok bool) {
	rest := strings.TrimLeft(line, " ")
	if len(line)-len(rest) > 3 || rest == "" || rest[0] != '`' && rest[0] != '~' {
		return "", "", false
	}
	n := len(rest) - len(strings.TrimLeft(rest, rest[:1]))
	if n < 3 || rest[0] == '`' && strings.Contains(rest[n:], "`") {
		return "", "", false
	}
	return line[:len(line)-len(rest)], rest[:n], true
}

// Closes reports whether line closes a block opened by fence, indented by
// indent: as many of fence's character or more, indented by at most three
// spaces more than the fence, and nothing after but spaces and tabs.
func Closes(line, indent, fence string) bool {
	rest := strings.TrimLeft(line, " ")
	if len(line)-len(rest) > len(indent)+3 {
		return false
	}
	n := len(rest) - len(strings.TrimLeft(rest, fence[:1]))
	return n >= len(fence) && strings.Trim(rest[n:], " \t") == ""
}

// closeFence returns the line, from line from on, that closes a block
// opened by fence, indented by indent.
func closeFence(lines []string, from int, indent, fence string) (int, bool) {
	for j := from; j < len(lines); j++ {
		if Closes(lines[j], indent, fence) {
			return j, true
		}
	}
	return 0, false
}

// A Line is a line of a file: where it starts, and its text.
type Line struct {
	Off  int
	Text []byte // with its newline, if it has one
}

// Trimmed returns the line's text without its newline.
func (l Line) Trimmed() string { return string(bytes.TrimSuffix(l.Text, []byte("\n"))) }

// Lines splits data into lines, and adds an empty last line at its end, so
// that lines[i].Off is where line i starts, for every line and for the end.
func Lines(data []byte) []Line {
	var lines []Line
	for off := 0; off < len(data); {
		n := bytes.IndexByte(data[off:], '\n') + 1
		if n == 0 {
			n = len(data) - off
		}
		lines = append(lines, Line{off, data[off : off+n]})
		off += n
	}
	return append(lines, Line{len(data), nil})
}

// Shown returns the lines of the file at the slash path name, whose bytes
// are data, that a source marker naming it shows, with region, or the
// whole file where region is "": the file's lines, as [Lines] splits them
// but for the empty last line, and the index of each line shown among them,
// in order.
func Shown(name string, data []byte, region string) (lines []Line, shown []int, err error) {
	if bytes.IndexByte(data, '\r') >= 0 {
		return nil, nil, fmt.Errorf("%s has a carriage return; %s", name, CRNote)
	}
	isGo, isPacked := strings.HasSuffix(name, ".go"), strings.HasSuffix(name, subtree.Ext)
	if region != "" && !isGo && !isPacked {
		return nil, nil, fmt.Errorf("%s is neither a Go file nor a packed file, so it has no regions", name)
	}
	lines = Lines(data)
	lines = lines[:len(lines)-1]
	if isPacked && region != "" {
		shown, err := membersShown(name, data, lines, region)
		return lines, shown, err
	}
	if isGo && region == "" && len(lines) > 0 {
		if m := header.FindStringSubmatch(lines[0].Trimmed()); m != nil && m[1] != name {
			return nil, nil, fmt.Errorf("%s:1 names %s; the file is %s", name, m[1], name)
		}
	}

	// Every delimiter line, and the lines each region spans.
	isDelim := make([]bool, len(lines))
	type span struct{ begin, end int }
	regions := map[string]*span{}
	var open []string
	for j, l := range lines {
		text := strings.Trim(l.Trimmed(), " \t")
		if !isGo || !delimStart.MatchString(text) {
			continue
		}
		at := fmt.Sprintf("%s:%d: ", name, j+1)
		m := delim.FindStringSubmatch(text)
		if m == nil {
			return nil, nil, errors.New(at + "malformed region delimiter; want // doc:begin <name> or // doc:end <name>")
		}
		isDelim[j] = true
		s := regions[m[2]]
		switch {
		case m[1] == "begin" && s != nil:
			return nil, nil, fmt.Errorf("%sregion %q begins twice", at, m[2])
		case m[1] == "begin":
			regions[m[2]] = &span{j, -1}
			open = append(open, m[2])
		case s == nil || s.end >= 0:
			return nil, nil, fmt.Errorf("%sregion %q ends, but doesn't begin before it", at, m[2])
		default:
			s.end = j
			for k, n := range open {
				if n == m[2] {
					open = append(open[:k], open[k+1:]...)
					break
				}
			}
		}
	}
	if len(open) > 0 {
		return nil, nil, fmt.Errorf("%s:%d: region %q never ends", name, regions[open[0]].begin+1, open[0])
	}

	from, to := 0, len(lines)
	if region != "" {
		s := regions[region]
		if s == nil {
			return nil, nil, fmt.Errorf("%s has no region %q", name, region)
		}
		from, to = s.begin+1, s.end
	}
	for j := from; j < to; j++ {
		if !isDelim[j] {
			shown = append(shown, j)
		}
	}
	if region != "" {
		blank := func(j int) bool { return strings.Trim(lines[j].Trimmed(), " \t") == "" }
		for len(shown) > 0 && blank(shown[0]) {
			shown = shown[1:]
		}
		for len(shown) > 0 && blank(shown[len(shown)-1]) {
			shown = shown[:len(shown)-1]
		}
	}
	return lines, shown, nil
}

// membersShown returns the index of each of lines, those of the packed
// file at the slash path name, whose bytes are data, that the members
// region names span: the member named region, or, for a region ending in a
// slash, each member under it. A packed file's members are sorted by name,
// so those are one run of the file.
func membersShown(name string, data []byte, lines []Line, region string) ([]int, error) {
	ms, err := subtree.Unpack(data)
	if fe := (*subtree.FormatError)(nil); errors.As(err, &fe) {
		fe.Path = name
	}
	if ce := (*conflict.Error)(nil); errors.As(err, &ce) {
		ce.Path = name
	}
	if err != nil {
		return nil, err
	}
	from, to := -1, -1
	for i, m := range ms {
		if m.Name == region || strings.HasSuffix(region, "/") && strings.HasPrefix(m.Name, region) {
			if from < 0 {
				from = m.Off
			}
			to = len(data)
			if i+1 < len(ms) {
				to = ms[i+1].Off
			}
		}
	}
	if from < 0 {
		return nil, fmt.Errorf("%s has no member %s", name, region)
	}
	var shown []int
	for j, l := range lines {
		if l.Off >= from && l.Off < to {
			shown = append(shown, j)
		}
	}
	return shown, nil
}

// MatchSections returns the index of each of sections, those of the
// archive at the slash path name, that names match, in order, as a sections
// marker naming them shows them. Each name matches at least one section.
func MatchSections(name string, sections []archive.Section, names []string) ([]int, error) {
	var hits []int
	matched := make([]bool, len(names))
	for k, s := range sections {
		hit := false
		for i, n := range names {
			if s.Name == n || strings.HasSuffix(n, "/") && strings.HasPrefix(s.Name, n) {
				matched[i], hit = true, true
			}
		}
		if hit {
			hits = append(hits, k)
		}
	}
	for i, n := range names {
		if !matched[i] {
			return nil, fmt.Errorf("%s has no section %s", name, n)
		}
	}
	return hits, nil
}
