package hypercase_test

import (
	"bytes"
	"errors"
	"fmt"
	"io/fs"
	"os"
	"path"
	"path/filepath"
	"regexp"
	"slices"
	"strings"
	"testing"

	"github.com/sdboyer/hypercase/archive"
)

// The doc golden. A code block in a Markdown doc can name what it shows with
// a marker, an HTML comment on the line directly before the block's opening
// fence. A marker names a path under walkthrough/:
//
//	<!-- source: walkthrough/sheets/step01/evaluate_test.go -->
//	<!-- source: walkthrough/sheets/step02/evaluate_test.go#loop -->
//	<!-- sections: walkthrough/sheets/tutorial/step07/testdata/sheet/twice.txtar variant/cycle/ -->
//	<!-- matrix: walkthrough/sheets/tutorial/step06 parse evaluate -->
//
// A source block shows a file. The second form names a region of a Go file:
// the lines between the delimiter lines "// doc:begin loop" and
// "// doc:end loop", less the blank lines at the region's start and end, so
// that a delimiter can stand apart from the code beside it, as gofmt sets a
// comment after a declaration. A block never shows a delimiter line, its own
// or another region's. Any other file is shown whole, with nothing taken out.
// A Go file shown whole that starts with a comment naming a path under
// walkthrough/ must name itself.
//
// A sections block shows the sections of an archive that the names given
// match, in the archive's order, as txtar writes them: a name ending in a
// slash matches every section under it, and any other name the section of
// that name. Each name matches at least one section.
//
// A matrix block shows the outcome of each case of the corpus root named,
// for the tests named: a row for each input, by archive and variant, and an
// entry for each test, in that order.
//
// What a block shows ends with a newline, has no carriage return and no
// line that would close the block, and each of its lines is indented as the
// block's opening fence is. The doc and its sources have no carriage
// return. A block with no marker is not checked.

const (
	docUpdateVar = "HYPERCASE_UPDATE_GOLDEN"
	docAdvice    = "If the change is intended, run HYPERCASE_UPDATE_GOLDEN=1 go test ./... and read the diff before committing."
	docForms     = "<!-- source: walkthrough/<path> -->, <!-- source: walkthrough/<path>#<region> -->, " +
		"<!-- sections: walkthrough/<archive> <section>... --> or <!-- matrix: walkthrough/<corpus root> <test>... -->"
	docCR = "a line ends with a newline alone, as CommonMark's fences are found here"
)

var (
	// docMarkerStart is looser than docMarker, so that a near miss, such as
	// "Source:", a missing colon or an indenting tab, is reported rather
	// than read as prose.
	docMarkerStart = regexp.MustCompile(`(?i)^[ \t]*<!--\s*(?:source|sections|matrix)\b`)
	docMarker      = regexp.MustCompile(`^ *<!-- (source|sections|matrix): (\S+(?: \S+)*) -->$`)
	docSourceArg   = regexp.MustCompile(`^([^#]+)(?:#([A-Za-z0-9_.-]+))?$`)
	docDelimStart  = regexp.MustCompile(`^//\s*doc:(?:begin|end)\b`)
	docDelim       = regexp.MustCompile(`^// doc:(begin|end) ([A-Za-z0-9_.-]+)$`)
	docHeader      = regexp.MustCompile(`^// (walkthrough/[^\s:]+)`)
)

// TestDocs checks that each marked block of WALKTHROUGH.md and TUTORIAL.md
// shows what its marker names. With HYPERCASE_UPDATE_GOLDEN=1, it rewrites
// the blocks that differ.
func TestDocs(t *testing.T) {
	update, err := docUpdateMode(os.Getenv(docUpdateVar))
	if err != nil {
		t.Fatal(err)
	}
	for _, name := range []string{"WALKTHROUGH.md", "TUTORIAL.md"} {
		blocks, problems := docGolden(".", name, update)
		for _, p := range problems {
			t.Error(p)
		}
		if blocks == 0 && len(problems) == 0 {
			t.Errorf("%s has no marked blocks, so nothing in it is checked", name)
		}
	}
}

// docUpdateMode reads the update variable's value: unset or empty checks the
// docs, 1 updates them, and anything else is refused, so that a value such
// as "true" can't pass for a check.
func docUpdateMode(v string) (bool, error) {
	switch v {
	case "":
		return false, nil
	case "1":
		return true, nil
	}
	return false, fmt.Errorf("%s is %q; set it to 1 to update the docs' blocks, or leave it unset", docUpdateVar, v)
}

type docProblem struct {
	msg     string
	differs bool // the block differs from its source, which an update fixes
}

// docGolden checks the marked blocks of the doc at root/name against their
// sources under root, and returns how many marked blocks it has and a message
// for each problem, in doc order. With update, it rewrites each block that
// differs instead of reporting it.
func docGolden(root, name string, update bool) (blocks int, problems []string) {
	path := filepath.Join(root, name)
	doc, err := os.ReadFile(path)
	if err != nil {
		return 0, []string{err.Error()}
	}
	out, blocks, found := docRegenerate(os.DirFS(root), name, doc)
	for _, p := range found {
		if !update || !p.differs {
			problems = append(problems, p.msg)
		}
	}
	if update && !bytes.Equal(out, doc) {
		info, err := os.Stat(path)
		if err == nil {
			err = os.WriteFile(path, out, info.Mode().Perm())
		}
		if err != nil {
			problems = append(problems, err.Error())
		}
	}
	return blocks, problems
}

// docRegenerate returns doc with each marked block's contents regenerated
// from src, how many marked blocks it has, and its problems in doc order. A
// block it can't regenerate it leaves as it is. A doc with a carriage return
// is returned as it is, with a problem for each line that has one:
// CommonMark ends a line at one, so its fences can't be found by splitting at
// newlines.
func docRegenerate(src fs.FS, name string, doc []byte) (out []byte, blocks int, problems []docProblem) {
	lines := docLines(doc)
	for i, l := range lines {
		if bytes.IndexByte(l.text, '\r') >= 0 {
			problems = append(problems, docProblem{msg: fmt.Sprintf("%s:%d: the line has a carriage return; %s", name, i+1, docCR)})
		}
	}
	if problems != nil {
		return doc, 0, problems
	}
	done := 0 // the bytes of doc already copied to out
	for i := 0; i < len(lines); i++ {
		line := lines[i].trimmed()
		if !docMarkerStart.MatchString(line) {
			if indent, fence, ok := docOpenFence(line); ok {
				end, closed := docCloseFence(lines, i+1, indent, fence)
				if !closed {
					break // the block runs to the end of the doc
				}
				i = end
			}
			continue
		}

		fail := func(format string, args ...any) {
			problems = append(problems, docProblem{msg: fmt.Sprintf("%s:%d: ", name, i+1) + fmt.Sprintf(format, args...)})
		}
		m := docMarker.FindStringSubmatch(line)
		if m == nil {
			fail("malformed marker; want %s", docForms)
			continue
		}
		kind, args, region := m[1], strings.Fields(m[2]), ""
		if kind == "source" && len(args) == 1 {
			if s := docSourceArg.FindStringSubmatch(args[0]); s != nil {
				args[0], region = s[1], s[2]
			} else {
				args = nil
			}
		}
		if kind == "source" && len(args) != 1 || kind != "source" && len(args) < 2 {
			fail("malformed marker; want %s", docForms)
			continue
		}
		if !fs.ValidPath(args[0]) || !strings.HasPrefix(args[0], "walkthrough/") {
			fail("the marker names %s, which is not under walkthrough/", args[0])
			continue
		}
		indent, fence, ok := docOpenFence(lines[i+1].trimmed())
		if !ok {
			fail("the marker is not directly followed by a code block")
			continue
		}
		end, closed := docCloseFence(lines, i+2, indent, fence)
		if !closed {
			fail("its code block never closes")
			break
		}
		blocks++
		var want []byte
		var err error
		switch kind {
		case "source":
			want, err = docSource(src, args[0], region)
		case "sections":
			want, err = docSections(src, args[0], args[1:])
		default:
			want, err = docMatrix(src, args[0], args[1:])
		}
		if err == nil {
			want, err = docIndent(m[2], want, indent, fence)
		}
		if err != nil {
			fail("%v", err)
			i = end
			continue
		}
		start, stop := lines[i+2].off, lines[end].off
		if got := doc[start:stop]; !bytes.Equal(got, want) {
			k, gotLine, wantLine := docFirstDiff(got, want)
			problems = append(problems, docProblem{differs: true, msg: fmt.Sprintf(
				"%s:%d: the block differs from %s, first at line %d:\n\tdoc:    %s\n\tsource: %s\n%s",
				name, i+1, m[2], i+3+k, gotLine, wantLine, docAdvice)})
			out = append(out, doc[done:start]...)
			out = append(out, want...)
			done = stop
		}
		i = end
	}
	return append(out, doc[done:]...), blocks, problems
}

type docLine struct {
	off  int
	text []byte // with its newline, if it has one
}

func (l docLine) trimmed() string { return string(bytes.TrimSuffix(l.text, []byte("\n"))) }

// docLines splits data into lines, and adds an empty last line at its end, so
// that lines[i].off is where line i starts, for every line and for the end.
func docLines(data []byte) []docLine {
	var lines []docLine
	for off := 0; off < len(data); {
		n := bytes.IndexByte(data[off:], '\n') + 1
		if n == 0 {
			n = len(data) - off
		}
		lines = append(lines, docLine{off, data[off : off+n]})
		off += n
	}
	return append(lines, docLine{len(data), nil})
}

// docOpenFence reports whether line opens a fenced code block, as CommonMark
// has it outside a container: three or more backticks or tildes, indented by
// at most three spaces, where a backtick fence's info string has no backtick.
// The doc golden doesn't follow containers, so a fence a list indents by four
// or more is not one to it.
func docOpenFence(line string) (indent, fence string, ok bool) {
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

// docCloses reports whether line closes a block opened by fence, indented by
// indent: as many of fence's character or more, indented by at most three
// spaces more than the fence, and nothing after but spaces and tabs.
func docCloses(line, indent, fence string) bool {
	rest := strings.TrimLeft(line, " ")
	if len(line)-len(rest) > len(indent)+3 {
		return false
	}
	n := len(rest) - len(strings.TrimLeft(rest, fence[:1]))
	return n >= len(fence) && strings.Trim(rest[n:], " \t") == ""
}

// docCloseFence returns the line, from line from on, that closes a block
// opened by fence, indented by indent.
func docCloseFence(lines []docLine, from int, indent, fence string) (int, bool) {
	for j := from; j < len(lines)-1; j++ {
		if docCloses(lines[j].trimmed(), indent, fence) {
			return j, true
		}
	}
	return 0, false
}

// docIndent returns body, what the marker naming what shows, as a block
// opened by fence, indented by indent, shows it: each line indented as the
// fence is.
func docIndent(what string, body []byte, indent, fence string) ([]byte, error) {
	switch {
	case bytes.IndexByte(body, '\r') >= 0:
		return nil, fmt.Errorf("%s has a carriage return; %s", what, docCR)
	case len(body) > 0 && body[len(body)-1] != '\n':
		return nil, fmt.Errorf("%s doesn't end with a newline, and the block's closing fence starts a line", what)
	}
	lines := docLines(body)
	var out []byte
	for j, l := range lines[:len(lines)-1] {
		// Indentation is all spaces, so a line closes the indented block
		// exactly when it would close the block unindented.
		if docCloses(l.trimmed(), "", fence) {
			return nil, fmt.Errorf("%s: line %d of the block would close it; give the block a longer fence", what, j+1)
		}
		if len(l.text) > 1 {
			out = append(out, indent...)
		}
		out = append(out, l.text...)
	}
	return out, nil
}

// docRead returns the file at name in src.
func docRead(src fs.FS, name string) ([]byte, error) {
	data, err := fs.ReadFile(src, name)
	if errors.Is(err, fs.ErrNotExist) {
		return nil, fmt.Errorf("%s doesn't exist", name)
	}
	if err != nil {
		return nil, fmt.Errorf("can't read %s: %v", name, err)
	}
	return data, nil
}

// docSource returns region of source, or the whole of it if region is "".
func docSource(src fs.FS, source, region string) ([]byte, error) {
	data, err := docRead(src, source)
	if err != nil {
		return nil, err
	}
	if bytes.IndexByte(data, '\r') >= 0 {
		return nil, fmt.Errorf("%s has a carriage return; %s", source, docCR)
	}
	isGo := strings.HasSuffix(source, ".go")
	if region != "" && !isGo {
		return nil, fmt.Errorf("%s is not a Go file, so it has no regions", source)
	}
	lines := docLines(data)
	lines = lines[:len(lines)-1]
	if isGo && region == "" && len(lines) > 0 {
		if m := docHeader.FindStringSubmatch(lines[0].trimmed()); m != nil && m[1] != source {
			return nil, fmt.Errorf("%s:1 names %s; the file is %s", source, m[1], source)
		}
	}

	// Every delimiter line, and the lines each region spans.
	delim := make([]bool, len(lines))
	type span struct{ begin, end int }
	regions := map[string]*span{}
	var open []string
	for j, l := range lines {
		text := strings.Trim(l.trimmed(), " \t")
		if !isGo || !docDelimStart.MatchString(text) {
			continue
		}
		at := fmt.Sprintf("%s:%d: ", source, j+1)
		m := docDelim.FindStringSubmatch(text)
		if m == nil {
			return nil, errors.New(at + "malformed region delimiter; want // doc:begin <name> or // doc:end <name>")
		}
		delim[j] = true
		s := regions[m[2]]
		switch {
		case m[1] == "begin" && s != nil:
			return nil, fmt.Errorf("%sregion %q begins twice", at, m[2])
		case m[1] == "begin":
			regions[m[2]] = &span{j, -1}
			open = append(open, m[2])
		case s == nil || s.end >= 0:
			return nil, fmt.Errorf("%sregion %q ends, but doesn't begin before it", at, m[2])
		default:
			s.end = j
			for k, name := range open {
				if name == m[2] {
					open = append(open[:k], open[k+1:]...)
					break
				}
			}
		}
	}
	if len(open) > 0 {
		return nil, fmt.Errorf("%s:%d: region %q never ends", source, regions[open[0]].begin+1, open[0])
	}

	from, to := 0, len(lines)
	if region != "" {
		s := regions[region]
		if s == nil {
			return nil, fmt.Errorf("%s has no region %q", source, region)
		}
		from, to = s.begin+1, s.end
	}
	var shown []int
	for j := from; j < to; j++ {
		if !delim[j] {
			shown = append(shown, j)
		}
	}
	if region != "" {
		blank := func(j int) bool { return strings.Trim(lines[j].trimmed(), " \t") == "" }
		for len(shown) > 0 && blank(shown[0]) {
			shown = shown[1:]
		}
		for len(shown) > 0 && blank(shown[len(shown)-1]) {
			shown = shown[:len(shown)-1]
		}
	}
	var out []byte
	for _, j := range shown {
		out = append(out, lines[j].text...)
	}
	return out, nil
}

// docSections returns the sections of the archive at p that names match, in
// the archive's order, as txtar writes them. Each name matches at least one
// section.
func docSections(src fs.FS, p string, names []string) ([]byte, error) {
	data, err := docRead(src, p)
	if err != nil {
		return nil, err
	}
	var b bytes.Buffer
	matched := make([]bool, len(names))
	for _, s := range archive.Parse(data).Sections {
		hit := false
		for i, n := range names {
			if s.Name == n || strings.HasSuffix(n, "/") && strings.HasPrefix(s.Name, n) {
				matched[i], hit = true, true
			}
		}
		if hit {
			fmt.Fprintf(&b, "-- %s --\n", s.Name)
			b.Write(s.Data)
		}
	}
	for i, n := range names {
		if !matched[i] {
			return nil, fmt.Errorf("%s has no section %s", p, n)
		}
	}
	return b.Bytes(), nil
}

// docMatrix returns the outcome of each case of the corpus root at dir, for
// the tests named: one row per input, each base followed by its variants in
// the archive's order, and one entry per test. A case with no outcome is
// "-", and one a gaps line marks says so. A perturbation's variant that the
// perturbation declines, one with a declined section and no inputs beside
// it, is "declined" for each test; the reason is in the archive. One with
// neither is one the update has yet to write. Each archive is one
// archive.Check accepts, each perturbation's variant has inputs or a
// declined section, and each test named has an outcome in some row.
func docMatrix(src fs.FS, dir string, tests []string) ([]byte, error) {
	archives, err := fs.Glob(src, path.Join(dir, "testdata", "*", "*.txtar"))
	if err != nil {
		return nil, err
	}
	if len(archives) == 0 {
		return nil, fmt.Errorf("%s has no archive", dir)
	}
	slices.Sort(archives)
	rows := [][]string{append([]string{"input"}, tests...)}
	ran := make([]bool, len(tests))
	for _, p := range archives {
		data, err := docRead(src, p)
		if err != nil {
			return nil, err
		}
		a := archive.Parse(data)
		if ps := a.Check(); len(ps) > 0 {
			msgs := make([]string, len(ps))
			for i, pr := range ps {
				msgs[i] = pr.String()
			}
			return nil, fmt.Errorf("%s has problems of form:\n\t%s", p, strings.Join(msgs, "\n\t"))
		}
		name := path.Base(path.Dir(p)) + "/" + strings.TrimSuffix(path.Base(p), ".txtar")
		inputs := []archive.VariantInput{{}} // the base, whose prefix is ""
		inputs = append(inputs, a.Variants()...)
		for _, v := range inputs {
			prefix, label := "", name
			if v.Kind != "" {
				prefix, label = v.Prefix(), name+"/"+v.Input()
			}
			row := []string{label}
			_, declined := a.Section(prefix + archive.Declined)
			if v.Kind == archive.Perturbation && !v.Inputs && !declined {
				return nil, fmt.Errorf("%s: %s has neither inputs nor a declined section, so the update has yet to write it", p, v.Input())
			}
			if v.Kind == archive.Perturbation && !v.Inputs {
				for range tests {
					row = append(row, archive.Declined)
				}
				rows = append(rows, row)
				continue
			}
			for i, test := range tests {
				data, ok := a.Section(prefix + archive.Out + "/" + test + "/" + archive.OutcomeFile)
				if !ok {
					row = append(row, "-")
					continue
				}
				o, err := archive.ParseOutcome(data)
				if err != nil {
					return nil, fmt.Errorf("%s: %s's %s case: %v", p, label, test, err)
				}
				ran[i] = true
				state := o.State
				if o.Detail != "" {
					state += " " + o.Detail
				}
				if docMarked(a, v, test) {
					state += " (known gap)"
				}
				row = append(row, state)
			}
			rows = append(rows, row)
		}
	}
	for i, test := range tests {
		if !ran[i] {
			return nil, fmt.Errorf("%s's corpus has no case of a test named %s", dir, test)
		}
	}
	widths := make([]int, len(rows[0]))
	for _, r := range rows {
		for i, c := range r {
			widths[i] = max(widths[i], len(c))
		}
	}
	var b bytes.Buffer
	for _, r := range rows {
		var line string
		for i, c := range r {
			if i < len(r)-1 {
				c += strings.Repeat(" ", widths[i]-len(c)+2)
			}
			line += c
		}
		b.WriteString(strings.TrimRight(line, " ") + "\n")
	}
	return b.Bytes(), nil
}

// docMarked reports whether a gaps line marks the test's case of the input
// v of the archive: a line of a hand-written variant's own gaps, or of the
// base's, which also marks its perturbations' variants.
func docMarked(a *archive.Archive, v archive.VariantInput, test string) bool {
	gaps, perturbation := a.Gaps(), ""
	switch v.Kind {
	case archive.Variant:
		gaps = v.Gaps
	case archive.Perturbation:
		perturbation = v.Name
	}
	for _, g := range gaps {
		if g.Perturbation == perturbation && g.Test == test {
			return true
		}
	}
	return false
}

// docFirstDiff returns the first line, counted from 0, at which got and want
// differ, and each one's line there, quoted, or a note that it has ended.
func docFirstDiff(got, want []byte) (int, string, string) {
	g, w := docLines(got), docLines(want)
	for k := 0; ; k++ {
		gl, wl := "(the block ends)", "(the source ends)"
		if k < len(g)-1 {
			gl = fmt.Sprintf("%q", g[k].text)
		}
		if k < len(w)-1 {
			wl = fmt.Sprintf("%q", w[k].text)
		}
		if gl != wl {
			return k, gl, wl
		}
	}
}
