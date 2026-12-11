// Command site writes a website of the tutorial: one page per step of
// TUTORIAL.md, each in three panes. The first has the step's prose, the
// second the step's files as they are at that step, and the third the page
// hypercase view writes of the step's corpus root, where the step has one.
// The steps are in parts, each a heading of the first level, "# Part <n>:
// <title>", with a plain-text title, above its steps, and one paragraph
// under it at most. A step's page names its part, and a rule divides its
// row of steps between the parts; the intro lists the steps by part, under
// each part's heading and paragraph.
//
// From the repository's root:
//
//	go run ./walkthrough/site -hc <hypercase binary>
//
// The binary renders the view pages. The site is written to
// walkthrough/site/public under -repo, or to the directory -out names,
// which site empties first, unless it has a file of another name than the
// site's own, which site refuses to remove.
//
// The prose is paragraphs, and lists whose items start "- ", with code
// spans, bold terms and links, which may have a code span inside. site
// refuses, with its line, these other blocks of Markdown: a heading but a
// step's or a part's, a thematic break, a block quote, a list whose bullet
// is * or +, a numbered list, an HTML block, an indented code block, and
// a code block that never closes.
//
// Each code block of the doc that a marker names, as package docmark reads
// it, becomes a pointer to what it shows, in the files pane. A code block
// with no marker is commands, one to each of its lines, which the files
// pane shows as one more file: its info string is sh or none, it has at
// least one line, and no blank one, and a line after one that ends in a
// backslash, unescaped, continues that command, with no prompt of its own,
// within the block. Only a step
// has code blocks, since the intro has no files pane, and each starts at
// the margin, not in a list item, nested or not. A step's files are the files
// git tracks in its package's directory, but for an HTML page: a Go file as
// a source marker naming it shows it, without its region delimiters, and
// any other file whole.
//
// A step whose package has report_test.go gets a view of a change, between
// the two revisions that test makes, and its report page, the test's
// testdata/report.html, beside it. site runs the test, which leaves its
// scratch repository where -reporttest.keep names, and runs the view there.
package main

import (
	"bytes"
	_ "embed"
	"errors"
	"flag"
	"fmt"
	"html"
	"io/fs"
	"log"
	"os"
	"os/exec"
	"path"
	"path/filepath"
	"regexp"
	"slices"
	"strconv"
	"strings"
	"unicode/utf8"

	"github.com/sdboyer/hypercase/archive"
	"github.com/sdboyer/hypercase/internal/docmark"
	"github.com/sdboyer/hypercase/internal/registry"
)

var (
	hcBin  = flag.String("hc", "", "the hypercase binary that renders the view pages")
	repo   = flag.String("repo", ".", "the hypercase repository's root")
	outDir = flag.String("out", "", "where the site is written (default walkthrough/site/public under -repo)")
)

// sourceBase is where a link of the doc to a file of the repository goes.
const sourceBase = "https://github.com/sdboyer/hypercase/blob/main/"

// stepsDir is where each step's package is, by slash path from the
// repository's root.
const stepsDir = "walkthrough/sheets/tutorial"

var (
	//go:embed site.css
	siteCSS string
	//go:embed site.js
	siteJS string
)

func main() {
	log.SetFlags(0)
	flag.Parse()
	if *hcBin == "" || flag.NArg() > 0 {
		log.Fatal("usage: go run ./walkthrough/site -hc <hypercase binary> [-repo dir] [-out dir]")
	}
	if err := generate(*hcBin, *repo, outFor(*repo, *outDir)); err != nil {
		log.Fatal(err)
	}
}

// outFor returns where the site of the repository at repo is written: out,
// or walkthrough/site/public under repo where out is "".
func outFor(repo, out string) string {
	if out == "" {
		return filepath.Join(repo, "walkthrough", "site", "public")
	}
	return out
}

// generate writes the site of the repository at root to out, rendering the
// view pages with the hypercase binary hc.
func generate(hc, root, out string) error {
	var err error
	if hc, err = filepath.Abs(hc); err != nil {
		return err
	}
	if root, err = filepath.Abs(root); err != nil {
		return err
	}
	if out, err = filepath.Abs(out); err != nil {
		return err
	}
	doc, err := os.ReadFile(filepath.Join(root, "TUTORIAL.md"))
	if err != nil {
		return err
	}
	intro, steps, err := splitDoc(string(doc))
	if err != nil {
		return err
	}
	if err := clearOut(out); err != nil {
		return err
	}
	if err := os.MkdirAll(filepath.Join(out, "view"), 0o755); err != nil {
		return err
	}
	g := &gen{hc: hc, root: root, sheets: filepath.Join(root, "walkthrough", "sheets"), out: out}
	for i := range steps {
		s := &steps[i]
		s.dir = fmt.Sprintf("step%02d", s.num)
		if s.files, err = g.stepFiles(s.dir); err != nil {
			return err
		}
		if i > 0 {
			markChanges(s.files, steps[i-1].files, steps[i-1].dir, s.dir)
		}
		if s.view, err = g.renderView(s); err != nil {
			return err
		}
		if s.blocks, err = parseBlocks(s, s.body); err != nil {
			return err
		}
	}
	introBlocks, err := parseBlocks(&step{}, intro)
	if err != nil {
		return err
	}
	pages := map[string]string{
		"intro.html": introPage(introBlocks, steps),
		"index.html": indexPage(steps[0].dir),
		"site.css":   siteCSS,
		"site.js":    siteJS,
	}
	for i := range steps {
		pages[steps[i].dir+".html"] = stepPage(steps, i)
	}
	for name, data := range pages {
		if err := os.WriteFile(filepath.Join(out, name), []byte(data), 0o644); err != nil {
			return err
		}
	}
	return nil
}

// sitePage matches the name of a page the site writes at its top, or of
// the directory of its views.
var sitePage = regexp.MustCompile(`^(index\.html|intro\.html|site\.css|site\.js|step\d+\.html|view)$`)

// clearOut removes the directory out, where the site is written, unless it
// has something the site doesn't write, which it refuses to remove.
func clearOut(out string) error {
	entries, err := os.ReadDir(out)
	if errors.Is(err, fs.ErrNotExist) {
		return nil
	}
	if err != nil {
		return err
	}
	for _, e := range entries {
		if !sitePage.MatchString(e.Name()) {
			return fmt.Errorf("%s has %s, which the site doesn't write, so site won't empty it; name a new directory with -out", out, e.Name())
		}
	}
	return os.RemoveAll(out)
}

// A gen is where site reads and writes.
type gen struct {
	hc     string // the hypercase binary
	root   string // the repository
	sheets string // the toy's module
	out    string // the site
}

// The doc.

type step struct {
	num    int
	title  string
	part   *part
	body   []docLine // the section's lines, after its heading
	dir    string
	files  []*file
	view   view
	blocks []block
}

// A docLine is a line of the doc, and the code block that starts at it:
// its marker or, where it has none, its opening fence.
type docLine struct {
	no    int // counted from 1
	text  string
	block *docmark.Block
	code  []string // the block's lines, between its fences
}

// A part is a run of steps: its heading's number and title, plain text,
// and the lines of the paragraph under its heading, or none.
type part struct {
	num   int
	title string
	text  []string
}

// name returns the part's heading, as HTML.
func (p *part) name() string {
	return html.EscapeString(fmt.Sprintf("Part %d: %s", p.num, p.title))
}

var (
	stepHeading = regexp.MustCompile(`^## (\d+)\. (.+)$`)
	partHeading = regexp.MustCompile(`^# Part (\d+): (.+)$`)
)

// splitDoc splits the doc into the lines before the first part's heading,
// but for its title, and each step. A heading of the first level outside a
// code block is the doc's title on its first line, and a part's anywhere
// else; every heading of the second level outside a code block is a
// step's. The parts and the steps are each numbered from 1, in order, and
// a part's title is plain text. A step is in the part whose heading is the
// last above it, and every step is in a part, and every part has a step.
// Between a part's heading and its first step's is one paragraph at most.
func splitDoc(doc string) (intro []docLine, steps []step, err error) {
	lines := strings.Split(strings.TrimSuffix(doc, "\n"), "\n")
	starts := map[int]*docmark.Block{}
	inBlock := make([]bool, len(lines))
	for _, b := range docmark.Scan(lines) {
		if b.Err != nil {
			return nil, nil, fmt.Errorf("TUTORIAL.md:%d: %v", b.Line+1, b.Err)
		}
		starts[b.Line] = &b
		for j := b.Line; j <= b.Close; j++ {
			inBlock[j] = true
		}
	}
	var cur *part   // the part whose heading is the last so far
	var curAt int   // its heading's line
	var under []int // the lines under its heading, while it has no step
	empty := func() bool { return cur != nil && (len(steps) == 0 || steps[len(steps)-1].part != cur) }
	for i, l := range lines {
		dl := docLine{no: i + 1, text: l, block: starts[i]}
		if b := dl.block; b != nil {
			dl.code = lines[b.Open+1 : b.Close]
		}
		switch {
		case i == 0 && partHeading.MatchString(l):
			return nil, nil, errors.New("TUTORIAL.md:1: the doc's first line is its title, and a part's heading comes below it")
		case i == 0 && strings.HasPrefix(l, "# "):
			continue
		case !inBlock[i] && strings.HasPrefix(l, "# "):
			m := partHeading.FindStringSubmatch(l)
			if m == nil {
				return nil, nil, fmt.Errorf("TUTORIAL.md:%d: a heading of the first level, but the doc's title on its first line, is a part's, %q", i+1, "# Part <n>: <title>")
			}
			if m[1][0] == '0' {
				return nil, nil, fmt.Errorf("TUTORIAL.md:%d: a part's number counts from 1, with no leading zero", i+1)
			}
			if empty() {
				return nil, nil, fmt.Errorf("TUTORIAL.md:%d: part %d has no step", curAt, cur.num)
			}
			n, err := strconv.Atoi(m[1])
			prev := 0
			if cur != nil {
				prev = cur.num
			}
			if err != nil || n != prev+1 {
				return nil, nil, fmt.Errorf("TUTORIAL.md:%d: part %s follows part %d", i+1, m[1], prev)
			}
			if inline(m[2], nil, nil) != html.EscapeString(m[2]) {
				return nil, nil, fmt.Errorf("TUTORIAL.md:%d: a part's title is plain text, with no code span, bold term or link", i+1)
			}
			cur, curAt, under = &part{num: n, title: m[2]}, i+1, nil
			continue
		case !inBlock[i] && strings.HasPrefix(l, "## "):
			m := stepHeading.FindStringSubmatch(l)
			if m == nil {
				return nil, nil, fmt.Errorf("TUTORIAL.md:%d: a heading of the second level is a step's, %q", i+1, "## <n>. <title>")
			}
			if m[1][0] == '0' {
				return nil, nil, fmt.Errorf("TUTORIAL.md:%d: a step's number counts from 1, with no leading zero", i+1)
			}
			n, err := strconv.Atoi(m[1])
			if err != nil || n != len(steps)+1 {
				return nil, nil, fmt.Errorf("TUTORIAL.md:%d: step %s follows step %d", i+1, m[1], len(steps))
			}
			if cur == nil {
				return nil, nil, fmt.Errorf("TUTORIAL.md:%d: step %d is in no part; a part's heading, %q, comes above its first step", i+1, n, "# Part <n>: <title>")
			}
			if empty() {
				if cur.text, err = partText(lines, inBlock, under); err != nil {
					return nil, nil, err
				}
			}
			steps = append(steps, step{num: n, title: m[2], part: cur})
			continue
		}
		switch {
		case empty():
			under = append(under, i)
		case len(steps) > 0:
			steps[len(steps)-1].body = append(steps[len(steps)-1].body, dl)
		default:
			intro = append(intro, dl)
		}
	}
	if len(steps) == 0 {
		return nil, nil, errors.New("TUTORIAL.md has no step")
	}
	if empty() {
		return nil, nil, fmt.Errorf("TUTORIAL.md:%d: part %d has no step", curAt, cur.num)
	}
	return intro, steps, nil
}

// partText returns the lines of the paragraph under a part's heading, at
// the indexes under of the doc's lines, or none where they are blank. They
// are one paragraph at most: no code block, list or second paragraph, and
// no other Markdown the site doesn't render, as a step's prose has none.
func partText(lines []string, inBlock []bool, under []int) ([]string, error) {
	var text []string
	ended := false // a blank line follows the paragraph
	for _, i := range under {
		l := lines[i]
		switch {
		case strings.TrimSpace(l) == "":
			ended = len(text) > 0
			continue
		case ended || inBlock[i] || strings.HasPrefix(l, "- "):
			return nil, fmt.Errorf("TUTORIAL.md:%d: under a part's heading, above its first step, is one paragraph at most", i+1)
		}
		if what := unread(l, len(text) == 0); what != "" {
			return nil, fmt.Errorf("TUTORIAL.md:%d: the line starts %s, which the site doesn't render", i+1, what)
		}
		text = append(text, l)
	}
	return text, nil
}

// A block of a section is prose, a list, or a pointer to what a code block
// showed: a file, a region of one, some of an archive's sections, the
// matrix, or the commands of a block with no marker.
type block struct {
	kind   string // "p", "ul", "ref"
	lines  []string
	items  [][]string
	marker *docmark.Marker // the ref's marker, or nil for the commands
	file   string          // the ref's file, relative to the step's directory, or shellFile
}

// shellFile is the files pane's name for the step's commands, its code
// blocks with no marker, which show no file.
const shellFile = "(shell)"

// parseBlocks parses a step's lines, or the intro's.
func parseBlocks(s *step, lines []docLine) ([]block, error) {
	var blocks []block
	for i := 0; i < len(lines); i++ {
		l := lines[i]
		switch {
		case strings.TrimSpace(l.text) == "":
			continue
		case l.block != nil:
			b, err := s.ref(l)
			if err != nil {
				return nil, err
			}
			blocks = append(blocks, b)
			for i+1 < len(lines) && lines[i+1].no <= l.block.Close+1 {
				i++
			}
			continue
		case strings.HasPrefix(l.text, "- "):
			var items [][]string
			// A code block that docmark finds ends the list, so that ref
			// sees it, and refuses it when it is indented under an item.
			for ; i < len(lines) && lines[i].block == nil && (strings.HasPrefix(lines[i].text, "- ") || strings.HasPrefix(lines[i].text, "  ")); i++ {
				// An item's text, a nested item's too, starts a paragraph
				// of its own, and a line under it goes on with it. A fence
				// on an item's line, or indented four spaces or more, as
				// under a nested item, is no block docmark finds. A nested
				// item is its outer item's text.
				top := strings.HasPrefix(lines[i].text, "- ")
				text, first := strings.TrimLeft(lines[i].text, " \t"), false
				if item, ok := strings.CutPrefix(text, "- "); ok {
					text, first = item, true
				}
				if _, _, ok := docmark.OpenFence(strings.TrimLeft(text, " \t")); ok {
					return nil, s.unplaced(lines[i].no, true)
				}
				if what := unread(text, first); what != "" {
					return nil, fmt.Errorf("TUTORIAL.md:%d: the line starts %s, which the site doesn't render", lines[i].no, what)
				}
				if top {
					items = append(items, []string{text})
				} else {
					items[len(items)-1] = append(items[len(items)-1], strings.TrimSpace(lines[i].text))
				}
			}
			i--
			blocks = append(blocks, block{kind: "ul", items: items})
			continue
		}
		var para []string
		for ; i < len(lines) && strings.TrimSpace(lines[i].text) != "" && lines[i].block == nil && !strings.HasPrefix(lines[i].text, "- "); i++ {
			if _, _, ok := docmark.OpenFence(strings.TrimLeft(lines[i].text, " \t")); ok && len(para) == 0 {
				return nil, s.unplaced(lines[i].no, true)
			}
			if what := unread(lines[i].text, len(para) == 0); what != "" {
				return nil, fmt.Errorf("TUTORIAL.md:%d: the line starts %s, which the site doesn't render", lines[i].no, what)
			}
			para = append(para, lines[i].text)
		}
		i--
		blocks = append(blocks, block{kind: "p", lines: para})
	}
	return blocks, nil
}

var (
	headingStart = regexp.MustCompile(`^ {0,3}#{1,6}(?:[ \t]|$)`)
	setextLine   = regexp.MustCompile(`^ {0,3}(?:=+|-+)[ \t]*$`)
	breakLine    = regexp.MustCompile(`^ {0,3}(?:(?:\*[ \t]*){3,}|(?:-[ \t]*){3,}|(?:_[ \t]*){3,})$`)
	quoteStart   = regexp.MustCompile(`^ {0,3}>`)
	// bulletStart and numberStart capture an item's first character, or
	// nothing for an empty item.
	bulletStart = regexp.MustCompile(`^ {0,3}[*+](?:[ \t]+(\S)|[ \t]*$)`)
	numberStart = regexp.MustCompile(`^ {0,3}(\d{1,9})[.)](?:[ \t]+(\S)|[ \t]*$)`)
	htmlStart   = regexp.MustCompile(`^ {0,3}<[A-Za-z!?/]`)
)

// unread returns the block of Markdown a line of prose starts that the
// site doesn't render, or "", as CommonMark starts blocks, where first says
// the line starts a paragraph: a heading, since only a step's and a part's
// are read, by splitDoc, and a line of = or - under a paragraph's line
// makes one; a thematic break; a block quote; a list item whose bullet is
// * or +, or a numbered one, which starts a line within a paragraph only
// where it has text, and a numbered one only at 1; and, at a paragraph's
// start, an HTML block, or an indented code block, by four spaces or a
// tab.
func unread(text string, first bool) string {
	b := bulletStart.FindStringSubmatch(text)
	n := numberStart.FindStringSubmatch(text)
	switch {
	case headingStart.MatchString(text), !first && setextLine.MatchString(text):
		return "a heading other than a step's or a part's"
	case breakLine.MatchString(text):
		return "a thematic break"
	case quoteStart.MatchString(text):
		return "a block quote"
	case b != nil && (first || b[1] != ""):
		return "a list whose bullet is * or +"
	case n != nil && (first || n[2] != "" && strings.TrimLeft(n[1], "0") == "1"):
		return "a numbered list"
	case first && htmlStart.MatchString(text):
		return "an HTML block"
	case first && (strings.HasPrefix(text, "    ") || strings.HasPrefix(strings.TrimLeft(text, " "), "\t")):
		return "an indented code block"
	}
	return ""
}

// continues reports whether a command's line goes on to the next line, as
// a shell's does after a backslash at its end that no backslash escapes.
func continues(line string) bool {
	return (len(line)-len(strings.TrimRight(line, `\`)))%2 == 1
}

// unplaced returns the error for a code block at line no of the doc that
// the site can't place, or nil: any in the intro, which has no files pane,
// and an indented one in a step.
func (s *step) unplaced(no int, indented bool) error {
	switch {
	case s.dir == "":
		return fmt.Errorf("TUTORIAL.md:%d: the intro has a code block, and the site shows code only in a step's files pane", no)
	case indented:
		return fmt.Errorf("TUTORIAL.md:%d: the code block is indented, and the site shows a code block only at the margin", no)
	}
	return nil
}

// ref returns the pointer to what the code block at l shows. Only a step
// has code blocks, since the intro has no files pane, and each starts at
// the margin, not in a list item. A marker names a file of the step's
// directory, and what it shows of the file is some of its lines; or, for
// the matrix, the step's corpus root, which has a view. A block with no
// marker is commands, one to each of its lines: its info string is sh or
// none, and it has at least one line and no blank one.
func (s *step) ref(l docLine) (block, error) {
	at := fmt.Sprintf("TUTORIAL.md:%d: ", l.no)
	m := l.block.Marker
	if err := s.unplaced(l.no, l.block.Indent != ""); err != nil {
		return block{}, err
	}
	info := strings.TrimSpace(strings.TrimPrefix(strings.TrimLeft(l.text, " "), l.block.Fence))
	switch {
	case m == nil && info != "" && info != "sh":
		return block{}, fmt.Errorf("%sthe code block has no marker, so the site shows it as commands, and its info string is %q, not sh", at, info)
	case m == nil && len(l.code) == 0:
		return block{}, fmt.Errorf("%sthe code block has no command", at)
	case m == nil:
		for k, c := range l.code {
			if strings.TrimSpace(c) == "" {
				return block{}, fmt.Errorf("TUTORIAL.md:%d: the line is blank, and each line of a code block with no marker is a command", l.block.Open+2+k)
			}
		}
		if continues(l.code[len(l.code)-1]) {
			return block{}, fmt.Errorf("TUTORIAL.md:%d: the line ends in a backslash, and a command goes on no further than its code block", l.block.Open+1+len(l.code))
		}
		return block{kind: "ref", file: shellFile}, nil
	}
	prefix := stepsDir + "/" + s.dir + "/"
	if m.Kind == docmark.Matrix {
		if m.Path+"/" != prefix || !s.view.pane {
			return block{}, fmt.Errorf("%sstep %d's matrix is of %s, which is not its corpus root", at, s.num, m.Path)
		}
		return block{kind: "ref", marker: m}, nil
	}
	rel, ok := strings.CutPrefix(m.Path, prefix)
	f := fileNamed(s.files, rel)
	if !ok || f == nil {
		return block{}, fmt.Errorf("%sthe block shows %s, which is not a file of step %d's directory", at, m.Path, s.num)
	}
	focus, err := f.focus(m)
	switch {
	case err != nil:
		return block{}, fmt.Errorf("%s%v", at, err)
	case focus == "" && (m.Region != "" || len(m.Names) > 0):
		return block{}, fmt.Errorf("%sthe block shows no line of %s", at, m.Path)
	}
	return block{kind: "ref", marker: m, file: rel}, nil
}

var (
	codeSpan = regexp.MustCompile("`([^`]+)`")
	bold     = regexp.MustCompile(`\*\*([^*]+)\*\*`)
	link     = regexp.MustCompile(`\[([^\]]+)\]\(([^)]+)\)`)
	// setAside is where inline set a code span aside, by its index.
	setAside = regexp.MustCompile("\x00(\\d+)\x00")
)

// inline renders a line of prose. A code span that names one of the step's
// files is a reference to it, which selects it in the files pane, but in a
// link's text, where it is code alone; focus gives, by file, the attributes
// of a part of it the reference shows. A link or a bold term may have a
// code span inside it.
func inline(s string, files []*file, focus map[string]string) string {
	// A NUL of the doc's renders as the replacement character, as a
	// browser renders it, so none poses as a code span set aside.
	s = strings.ReplaceAll(s, "\x00", "\uFFFD")
	var codes []string
	s = codeSpan.ReplaceAllStringFunc(s, func(m string) string {
		codes = append(codes, m[1:len(m)-1])
		return fmt.Sprintf("\x00%d\x00", len(codes)-1)
	})
	code := func(m string) string {
		n, _ := strconv.Atoi(setAside.FindStringSubmatch(m)[1])
		return codes[n]
	}
	s = html.EscapeString(s)
	s = bold.ReplaceAllString(s, `<strong class="term">$1</strong>`)
	s = link.ReplaceAllStringFunc(s, func(m string) string {
		sm := link.FindStringSubmatch(m)
		// CommonMark reads no code span in a link's destination, so a
		// span set aside there is its text. Code spans are set aside
		// before links are found, though, so a backtick in a
		// destination pairs with one past the link, which CommonMark
		// ends first (#119).
		href := setAside.ReplaceAllStringFunc(sm[2], func(m string) string { return html.EscapeString("`" + code(m) + "`") })
		if !strings.Contains(href, "://") {
			href = sourceBase + href
		}
		text := setAside.ReplaceAllStringFunc(sm[1], func(m string) string { return "<code>" + html.EscapeString(code(m)) + "</code>" })
		return fmt.Sprintf(`<a href="%s">%s</a>`, href, text)
	})
	return setAside.ReplaceAllStringFunc(s, func(m string) string {
		c := code(m)
		if f := findFile(files, c); f != nil {
			return fmt.Sprintf(`<button class="ref" data-file="%s"%s><code>%s</code></button>`, html.EscapeString(f.rel), focus[f.rel], html.EscapeString(c))
		}
		return "<code>" + html.EscapeString(c) + "</code>"
	})
}

// findFile returns the one file a code span names, by a trailing part of its
// path from the repository's root that starts at a slash or at the path's
// start; or nil, when it names none or several. The commands have no path,
// so no code span names them.
func findFile(files []*file, name string) *file {
	var found *file
	for _, f := range files {
		if strings.HasSuffix("/"+f.path, "/"+name) {
			if found != nil {
				return nil
			}
			found = f
		}
	}
	return found
}

// fileNamed returns the file at rel, or nil.
func fileNamed(files []*file, rel string) *file {
	for _, f := range files {
		if f.rel == rel {
			return f
		}
	}
	return nil
}

// The step's files.

type file struct {
	rel     string // by slash path from the step's directory
	path    string // by slash path from the repository's root
	data    []byte // the file's bytes
	group   string // "code" or "data"
	kind    string // "go", "txtar", "text", "shell"
	lines   []line // the lines the files pane shows
	status  string // "", "new", "changed", "rewritten"
	delEnd  bool   // lines were removed after the last line
	written bool   // written by the update as a whole
	// pane is, for a Go file, the line of the pane at which each line of
	// the file shows, or -1 for a region delimiter.
	pane []int
	// sections are, for an archive, the lines of the pane each section
	// spans, its header's included.
	sections []span
}

// A line is a line of the files pane.
type line struct {
	text string
	hand bool   // written by hand: Go source, an archive's comment and its hand-written sections
	head bool   // an archive's section header
	sec  int    // the archive's section the line is in, or -1 for its comment
	mark string // "add" for a line added since the previous step, "chg" for one changed
	del  bool   // lines were removed just before it
}

// A span is the lines of the pane from from to to, to excluded, counted
// from 0.
type span struct{ from, to int }

func (f *file) pseudo() bool { return f.kind == "shell" }

// stepFiles returns the files of the step's directory that git tracks, but
// for an HTML page, which shows in the view pane where it shows: Go files
// first, then archives, then the rest, then the registry.
func (g *gen) stepFiles(dir string) ([]*file, error) {
	abs := filepath.Join(g.root, filepath.FromSlash(stepsDir), dir)
	if _, err := os.Stat(abs); err != nil {
		return nil, fmt.Errorf("the step's package: %v", err)
	}
	list, err := run(abs, nil, "git", "ls-files", "-z", "--", ".")
	if err != nil {
		return nil, err
	}
	var files []*file
	for _, rel := range strings.Split(strings.TrimSuffix(string(list), "\x00"), "\x00") {
		if rel == "" || strings.HasSuffix(rel, ".html") {
			continue
		}
		data, err := os.ReadFile(filepath.Join(abs, filepath.FromSlash(rel)))
		if err != nil {
			return nil, err
		}
		f := &file{rel: rel, path: stepsDir + "/" + dir + "/" + rel, data: data, group: "data", kind: "text"}
		switch {
		case strings.HasSuffix(rel, ".go"):
			f.group, f.kind = "code", "go"
		case strings.HasSuffix(rel, ".txtar"):
			f.kind = "txtar"
		default:
			f.written = true
		}
		if err := f.split(); err != nil {
			return nil, err
		}
		files = append(files, f)
	}
	if len(files) == 0 {
		return nil, fmt.Errorf("%s/%s has no file git tracks", stepsDir, dir)
	}
	slices.SortStableFunc(files, func(a, b *file) int { return fileRank(a) - fileRank(b) })
	return files, nil
}

// split splits the file into the lines the pane shows: a Go file's as a
// source marker naming it shows them, and an archive's as txtar writes
// them, each written by hand or by the update, as its section is.
func (f *file) split() error {
	switch f.kind {
	case "go":
		lines, shown, err := docmark.Shown(f.path, f.data, "")
		if err != nil {
			return err
		}
		f.pane = make([]int, len(lines))
		for j := range f.pane {
			f.pane[j] = -1
		}
		for k, j := range shown {
			f.pane[j] = k
			f.lines = append(f.lines, line{text: lines[j].Trimmed(), hand: true, sec: -1})
		}
	case "txtar":
		a := archive.Parse(f.data)
		if !bytes.Equal(a.Format(), f.data) {
			return fmt.Errorf("%s is not as txtar writes it, so its sections can't be shown as its lines", f.path)
		}
		for _, l := range splitLines(string(a.Comment)) {
			f.lines = append(f.lines, line{text: l, hand: true, sec: -1})
		}
		for k, s := range a.Sections {
			hand := archive.HandWritten(s.Name)
			from := len(f.lines)
			f.lines = append(f.lines, line{text: "-- " + s.Name + " --", hand: hand, head: true, sec: k})
			for _, l := range splitLines(string(s.Data)) {
				f.lines = append(f.lines, line{text: l, hand: hand, sec: k})
			}
			f.sections = append(f.sections, span{from, len(f.lines)})
		}
	default:
		for _, l := range splitLines(string(f.data)) {
			f.lines = append(f.lines, line{text: l, hand: !f.written, sec: -1})
		}
	}
	return nil
}

// text returns what the pane shows of the file.
func (f *file) text() string {
	var b strings.Builder
	for _, l := range f.lines {
		b.WriteString(l.text + "\n")
	}
	return b.String()
}

func fileRank(f *file) int {
	switch {
	case f.kind == "go":
		return 0
	case f.kind == "txtar":
		return 1
	case path.Base(f.rel) == registry.Name:
		return 3
	}
	return 2
}

// splitLines returns the lines of s, each without its newline: none for an
// empty s.
func splitLines(s string) []string {
	if s == "" {
		return nil
	}
	return strings.Split(strings.TrimSuffix(s, "\n"), "\n")
}

// markChanges marks each file new, changed or rewritten since the previous
// step's file at its path, and the lines of a changed file that are added
// or changed, and where lines were removed. The previous step's name is
// read as this step's. Only the lines written by hand count: an archive's
// comment and its hand-written sections, and Go source, less its region
// delimiters. A file the update writes whole is marked only when new. A
// file whose lines are mostly replaced is rewritten, and its lines are not
// marked.
func markChanges(files, prev []*file, prevDir, dir string) {
	old := map[string]*file{}
	for _, f := range prev {
		old[f.rel] = f
	}
	for _, f := range files {
		o, ok := old[f.rel]
		switch {
		case !ok:
			f.status = "new"
			continue
		case f.written:
			continue
		}
		a, _ := handLines(o, prevDir, dir)
		b, at := handLines(f, "", "")
		if slices.Equal(a, b) {
			continue
		}
		marks, del := lineMarks(a, b)
		if rewritten(a, b, marks) {
			f.status = "rewritten"
			continue
		}
		f.status = "changed"
		for k, m := range marks {
			f.lines[at[k]].mark = m
		}
		for k, d := range del {
			switch {
			case !d:
			case k < len(at):
				f.lines[at[k]].del = true
			case len(at) > 0 && at[len(at)-1]+1 < len(f.lines):
				f.lines[at[len(at)-1]+1].del = true
			default:
				f.delEnd = true
			}
		}
	}
}

// rewritten reports whether less than half the substantive lines of a,
// those of more than a brace or two, are kept in b.
func rewritten(a, b []string, marks []string) bool {
	substantive := func(l string) bool { return len(strings.TrimSpace(l)) > 3 }
	was, kept := 0, 0
	for _, l := range a {
		if substantive(l) {
			was++
		}
	}
	for j, l := range b {
		if marks[j] == "" && substantive(l) {
			kept++
		}
	}
	return 2*kept < was
}

// handLines returns the lines of the file's pane written by hand, with
// from replaced by to in each, and the index of each among the pane's
// lines.
func handLines(f *file, from, to string) ([]string, []int) {
	var hand []string
	var at []int
	for i, l := range f.lines {
		if !l.hand {
			continue
		}
		t := l.text
		if from != "" {
			t = strings.ReplaceAll(t, from, to)
		}
		hand = append(hand, t)
		at = append(at, i)
	}
	return hand, at
}

// lineMarks returns, for each line of b, "add" when it is in a run of
// lines added to a, "chg" when the run replaced lines of a, or ""; and
// whether lines of a were removed just before it.
func lineMarks(a, b []string) ([]string, []bool) {
	n, m := len(a), len(b)
	lcs := make([][]int, n+1)
	for i := range lcs {
		lcs[i] = make([]int, m+1)
	}
	for i := n - 1; i >= 0; i-- {
		for j := m - 1; j >= 0; j-- {
			if a[i] == b[j] {
				lcs[i][j] = lcs[i+1][j+1] + 1
			} else {
				lcs[i][j] = max(lcs[i+1][j], lcs[i][j+1])
			}
		}
	}
	marks, del := make([]string, m), make([]bool, m+1)
	i, j := 0, 0
	for i < n || j < m {
		if i < n && j < m && a[i] == b[j] {
			i, j = i+1, j+1
			continue
		}
		dels, start := 0, j
		for i < n || j < m {
			if i < n && j < m && a[i] == b[j] {
				break
			}
			if j < m && (i == n || lcs[i][j+1] >= lcs[i+1][j]) {
				j++
			} else {
				i++
				dels++
			}
		}
		kind := "add"
		if dels > 0 {
			kind = "chg"
		}
		for k := start; k < j; k++ {
			marks[k] = kind
		}
		if dels > 0 && start == j {
			del[j] = true
		}
	}
	return marks, del
}

// focus returns the lines of the file's pane that a marker naming it
// shows, where it shows some of the file: a region of a Go file, or some of
// an archive's sections. The lines are ranges of line numbers, counted from
// 1, each "from-to", apart by spaces; or "" where the marker shows the
// whole file.
func (f *file) focus(m *docmark.Marker) (string, error) {
	var lines []int
	switch {
	case m.Region != "":
		_, shown, err := docmark.Shown(f.path, f.data, m.Region)
		if err != nil {
			return "", err
		}
		for _, j := range shown {
			lines = append(lines, f.pane[j])
		}
	case m.Kind == docmark.Sections:
		if f.kind != "txtar" {
			return "", fmt.Errorf("%s is not an archive, so it has no sections", f.path)
		}
		hits, err := docmark.MatchSections(f.path, archive.Parse(f.data).Sections, m.Names)
		if err != nil {
			return "", err
		}
		for _, k := range hits {
			for j := f.sections[k].from; j < f.sections[k].to; j++ {
				lines = append(lines, j)
			}
		}
	}
	var ranges []string
	for k := 0; k < len(lines); {
		e := k
		for e+1 < len(lines) && lines[e+1] == lines[e]+1 {
			e++
		}
		ranges = append(ranges, fmt.Sprintf("%d-%d", lines[k]+1, lines[e]+1))
		k = e + 1
	}
	return strings.Join(ranges, " "), nil
}

// The views.

type view struct {
	pane   bool   // the step has a view pane: it has a corpus root
	wide   bool   // the view has three tests or more, and the pane is wider
	page   string // the view's page, relative to the site
	how    string
	report string // the report's page, relative to the site, or ""
}

// reportHow says where the report's page comes from.
const reportHow = "the page testdata/report.html, which report_test.go writes from the same two revisions"

// renderView writes the step's view page, and its report's page where it
// has one. A step whose directory has no registry has no corpus root, and
// no view.
func (g *gen) renderView(s *step) (view, error) {
	rel := "tutorial/" + s.dir
	dir := filepath.Join(g.sheets, filepath.FromSlash(rel))
	reg, err := os.ReadFile(filepath.Join(dir, "testdata", registry.Name))
	if errors.Is(err, fs.ErrNotExist) {
		return view{}, nil
	}
	if err != nil {
		return view{}, err
	}
	r, err := registry.Parse(reg)
	if err != nil {
		return view{}, fmt.Errorf("%s/%s/testdata/%s: %v", stepsDir, s.dir, registry.Name, err)
	}
	v := view{pane: true, wide: len(r.Lifts)+len(r.Suites) >= 3, page: "view/" + s.dir + ".html"}
	var page []byte
	if _, err := os.Stat(filepath.Join(dir, "report_test.go")); err == nil {
		report, err := os.ReadFile(filepath.Join(dir, "testdata", "report.html"))
		if err != nil {
			return view{}, err
		}
		v.report = "view/" + s.dir + "-report.html"
		if err := os.WriteFile(filepath.Join(g.out, filepath.FromSlash(v.report)), report, 0o644); err != nil {
			return view{}, err
		}
		if page, err = g.changeView(rel, r.UpdateVar); err != nil {
			return view{}, err
		}
		v.how = "two revisions, made as report_test.go makes them: main, then the branch change"
	} else {
		if page, err = run(g.sheets, nil, g.hc, "view", "--root", rel); err != nil {
			return view{}, err
		}
		v.how = "one revision: the step's files as committed"
	}
	return v, os.WriteFile(filepath.Join(g.out, filepath.FromSlash(v.page)), page, 0o644)
}

// changeView returns the view of the change that the report test of the
// corpus root at rel reports on, from the merge base of its two revisions
// to HEAD. The test makes the revisions, and leaves them for site, with
// the project's update variable, updateVar, unset, so that it checks its
// goldens and writes none.
func (g *gen) changeView(rel, updateVar string) ([]byte, error) {
	tmp, err := os.MkdirTemp("", "tutorial-site-")
	if err != nil {
		return nil, err
	}
	defer os.RemoveAll(tmp)
	repo := filepath.Join(tmp, "repo")
	var env []string
	for _, kv := range os.Environ() {
		if k, _, _ := strings.Cut(kv, "="); k != updateVar {
			env = append(env, kv)
		}
	}
	if _, err := run(g.sheets, env, "go", "test", "-count=1", "-run=^TestReport$", "./"+rel, "-args", "-reporttest.keep="+repo); err != nil {
		return nil, err
	}
	base, err := run(repo, nil, "git", "merge-base", "main", "HEAD")
	if err != nil {
		return nil, err
	}
	return run(repo, nil, g.hc, "view", "--root", rel, "--base", strings.TrimSpace(string(base)), "--rev", "HEAD")
}

// run runs a command in dir, with env, or this process's environment where
// env is nil, and returns what it writes on stdout.
func run(dir string, env []string, name string, args ...string) ([]byte, error) {
	var stdout, stderr bytes.Buffer
	cmd := exec.Command(name, args...)
	cmd.Dir, cmd.Env, cmd.Stdout, cmd.Stderr = dir, env, &stdout, &stderr
	if err := cmd.Run(); err != nil {
		return nil, fmt.Errorf("%s %s, in %s: %v\n%s%s", filepath.Base(name), strings.Join(args, " "), dir, err, stdout.Bytes(), stderr.Bytes())
	}
	return stdout.Bytes(), nil
}

// The pages.

func pageHead(title string) string {
	return `<!doctype html>
<html lang="en">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<title>` + html.EscapeString(title) + `</title>
<link rel="stylesheet" href="site.css">
</head>
`
}

// indexPage opens the first step, so that the site's directory opens it.
func indexPage(first string) string {
	return `<!doctype html>
<html lang="en">
<head>
<meta charset="utf-8">
<meta http-equiv="refresh" content="0; url=` + first + `.html">
<title>hypercase tutorial</title>
</head>
<body>
<p><a href="` + first + `.html">The tutorial's first step</a></p>
</body>
</html>
`
}

func introPage(intro []block, steps []step) string {
	var b strings.Builder
	b.WriteString(pageHead("hypercase tutorial"))
	b.WriteString(`<body class="index">
<main class="index-main">
<p class="kicker">hypercase</p>
<h1>Tutorial</h1>
`)
	writeBlocks(&b, intro, nil)
	for k, s := range steps {
		if k == 0 || s.part != steps[k-1].part {
			if k > 0 {
				b.WriteString("</ol>\n</section>\n")
			}
			fmt.Fprintf(&b, "<section class=\"part\">\n<h2>%s</h2>\n", s.part.name())
			if s.part.text != nil {
				fmt.Fprintf(&b, "<p>%s</p>\n", inline(strings.Join(s.part.text, " "), nil, nil))
			}
			b.WriteString("<ol class=\"toc\">\n")
		}
		fmt.Fprintf(&b, "<li><a href=\"%s.html\"><span class=\"num\">%d</span><span class=\"t\">%s</span></a></li>\n", s.dir, s.num, inline(s.title, nil, nil))
	}
	b.WriteString("</ol>\n</section>\n")
	fmt.Fprintf(&b, "<p class=\"start\"><a rel=\"next\" href=\"%s.html\">Start with step 1 →</a></p>\n", steps[0].dir)
	panes := "two panes: the step's prose, and its files as they are at that step"
	for _, s := range steps {
		if s.view.pane {
			panes = fmt.Sprintf("three panes: the step's prose, its files as they are at that step, and, from step %d on, the page <code>hypercase view</code> writes of its corpus", s.num)
			break
		}
	}
	fmt.Fprintf(&b, "<p class=\"hint\">Each step's page has %s. The arrow keys move between steps.</p>\n", panes)
	b.WriteString(`</main>
<script src="site.js"></script>
</body>
</html>
`)
	return b.String()
}

// writeBlocks writes a section's blocks. A paragraph that ends in a colon
// and names the file the next block showed already points to it, so that
// block's pointer is left out, and the paragraph's reference shows the
// part of the file the block did.
func writeBlocks(b *strings.Builder, blocks []block, files []*file) {
	for k := 0; k < len(blocks); k++ {
		bl := blocks[k]
		if bl.kind == "p" && k+1 < len(blocks) && blocks[k+1].kind == "ref" && strings.HasSuffix(strings.TrimSpace(bl.lines[len(bl.lines)-1]), ":") {
			next := blocks[k+1]
			if f := fileNamed(files, next.file); f != nil && !f.pseudo() && namesFile(bl, files, f) {
				fmt.Fprintf(b, "<p>%s</p>\n", inline(strings.Join(bl.lines, " "), files, map[string]string{f.rel: focusAttr(f, next)}))
				k++
				continue
			}
		}
		writeBlock(b, bl, files)
	}
}

func namesFile(bl block, files []*file, f *file) bool {
	for _, m := range codeSpan.FindAllStringSubmatch(strings.Join(bl.lines, " "), -1) {
		if findFile(files, m[1]) == f {
			return true
		}
	}
	return false
}

// focusAttr returns the attribute of a reference to f that shows the lines
// the block bl showed of it, or "" where it showed the whole file. The
// block's ref checked its focus.
func focusAttr(f *file, bl block) string {
	if bl.marker == nil || f.pseudo() {
		return ""
	}
	focus, _ := f.focus(bl.marker)
	if focus == "" {
		return ""
	}
	return fmt.Sprintf(` data-focus="%s"`, focus)
}

func writeBlock(b *strings.Builder, bl block, files []*file) {
	switch bl.kind {
	case "p":
		fmt.Fprintf(b, "<p>%s</p>\n", inline(strings.Join(bl.lines, " "), files, nil))
	case "ul":
		b.WriteString("<ul>\n")
		for _, it := range bl.items {
			fmt.Fprintf(b, "<li>%s</li>\n", inline(strings.Join(it, " "), files, nil))
		}
		b.WriteString("</ul>\n")
	case "ref":
		if bl.marker != nil && bl.marker.Kind == docmark.Matrix {
			b.WriteString(`<p class="goto"><button class="chip" data-pane="view"><span class="arrow">→</span> the matrix, in hypercase view</button></p>` + "\n")
			return
		}
		f := fileNamed(files, bl.file)
		label := tabLabel(f)
		switch {
		case f.pseudo():
			label = "the commands"
		case len(bl.marker.Names) > 0:
			label += ", " + plural(len(bl.marker.Names), "section")
		case bl.marker.Region != "":
			focus, _ := f.focus(bl.marker)
			first, _, _ := strings.Cut(focus, "-")
			last := focus[strings.LastIndex(focus, "-")+1:]
			label += fmt.Sprintf(", lines %s–%s", first, last)
		}
		fmt.Fprintf(b, `<p class="goto"><button class="chip" data-file="%s"%s><span class="arrow">→</span> %s</button></p>`+"\n", html.EscapeString(f.rel), focusAttr(f, bl), html.EscapeString(label))
	}
}

func plural(n int, s string) string {
	if n == 1 {
		return "1 " + s
	}
	return fmt.Sprintf("%d %ss", n, s)
}

func tabLabel(f *file) string {
	switch {
	case f.pseudo():
		return "commands"
	case f.group == "code":
		return f.rel
	}
	return strings.TrimPrefix(f.rel, "testdata/")
}

// stepPage returns the step's page.
func stepPage(steps []step, i int) string {
	s := &steps[i]
	files := slices.Clone(s.files)
	var commands []line
	for _, l := range s.body {
		if l.block != nil && l.block.Marker == nil {
			for _, c := range l.code {
				commands = append(commands, line{text: c, hand: true, sec: -1})
			}
		}
	}
	if commands != nil {
		files = append(files, &file{rel: shellFile, group: "code", kind: "shell", lines: commands})
	}
	// Each group opens at the first file the prose points to, else at the
	// first file the step changed, else at its first.
	open := map[string]string{}
	for _, bl := range s.blocks {
		if f := fileNamed(files, bl.file); bl.kind == "ref" && f != nil && open[f.group] == "" {
			open[f.group] = f.rel
		}
	}
	for _, f := range files {
		if open[f.group] == "" && f.status != "" {
			open[f.group] = f.rel
		}
	}
	for _, f := range files {
		if open[f.group] == "" {
			open[f.group] = f.rel
		}
	}

	var b strings.Builder
	b.WriteString(pageHead(fmt.Sprintf("hypercase tutorial: %d. %s", s.num, s.title)))
	cls := "step"
	if s.view.pane {
		cls += " has-view"
		if s.view.wide {
			cls += " wide-view"
		}
	}
	fmt.Fprintf(&b, "<body class=\"%s\">\n", cls)

	// Pane 1: prose. The row of steps has a list of each part's steps, each
	// as wide as its steps need.
	b.WriteString("<section class=\"pane prose\">\n<nav class=\"steps\" aria-label=\"Steps\">\n<a class=\"home\" href=\"intro.html\">Tutorial</a>\n<div class=\"parts\">\n")
	for j, o := range steps {
		if j == 0 || o.part != steps[j-1].part {
			if j > 0 {
				b.WriteString("</ol>\n")
			}
			n := 0
			for _, p := range steps {
				if p.part == o.part {
					n++
				}
			}
			fmt.Fprintf(&b, "<ol aria-label=\"%s\" style=\"--steps: %d\">\n", o.part.name(), n)
		}
		cur := ""
		if j == i {
			cur = ` aria-current="page"`
		}
		fmt.Fprintf(&b, "<li><a href=\"%s.html\"%s title=\"%d. %s\">%d</a></li>\n", o.dir, cur, o.num, html.EscapeString(o.title), o.num)
	}
	b.WriteString("</ol>\n</div>\n</nav>\n")
	fmt.Fprintf(&b, "<header class=\"step-head\"><p class=\"kicker\">%s · Step %d of %d</p><h1>%s</h1></header>\n<div class=\"text\">\n", s.part.name(), s.num, len(steps), inline(s.title, nil, nil))
	writeBlocks(&b, s.blocks, files)
	b.WriteString("</div>\n")
	b.WriteString("<nav class=\"pager\">\n")
	if i > 0 {
		fmt.Fprintf(&b, "<a class=\"prev\" rel=\"prev\" href=\"%s.html\"><span class=\"dir\">← previous</span><span class=\"t\">%d. %s</span></a>\n", steps[i-1].dir, steps[i-1].num, inline(steps[i-1].title, nil, nil))
	} else {
		b.WriteString("<a class=\"prev\" rel=\"prev\" href=\"intro.html\"><span class=\"dir\">← previous</span><span class=\"t\">Introduction</span></a>\n")
	}
	if i+1 < len(steps) {
		fmt.Fprintf(&b, "<a class=\"next\" rel=\"next\" href=\"%s.html\"><span class=\"dir\">next →</span><span class=\"t\">%d. %s</span></a>\n", steps[i+1].dir, steps[i+1].num, inline(steps[i+1].title, nil, nil))
	}
	b.WriteString("</nav>\n")
	if i > 0 {
		fmt.Fprintf(&b, `<aside class="legend" aria-label="Legend">
<p class="legend-title">In the files</p>
<ul>
<li><span class="dot dot-new"></span>a file new in this step</li>
<li><span class="dot dot-chg"></span>a file changed since step %[1]d</li>
<li><span class="dot dot-rew"></span>a file rewritten since step %[1]d</li>
<li><span class="sw sw-add"></span>a line added since step %[1]d</li>
<li><span class="sw sw-chg"></span>a line changed since step %[1]d</li>
<li><span class="sw sw-del"></span>lines removed here</li>
<li><span class="sw-text hand">abc</span>text written by hand</li>
<li><span class="sw-text upd">abc</span>text the update writes</li>
</ul>
</aside>
`, steps[i-1].num)
	}
	b.WriteString("</section>\n")

	// Pane 2: files.
	b.WriteString("<section class=\"pane files\">\n")
	for _, g := range []struct{ id, title string }{{"code", "Go"}, {"data", "testdata"}} {
		var gf []*file
		for _, f := range files {
			if f.group == g.id {
				gf = append(gf, f)
			}
		}
		if len(gf) == 0 {
			continue
		}
		fmt.Fprintf(&b, "<div class=\"group group-%s\" data-group=\"%s\">\n<div class=\"tabs\" role=\"tablist\">\n<span class=\"group-title\">%s</span>\n", g.id, g.id, g.title)
		for _, f := range gf {
			sel := "false"
			if open[g.id] == f.rel {
				sel = "true"
			}
			dot := ""
			switch f.status {
			case "new":
				dot = `<span class="dot dot-new" title="new in this step"></span>`
			case "changed":
				dot = `<span class="dot dot-chg" title="changed in this step"></span>`
			case "rewritten":
				dot = `<span class="dot dot-rew" title="rewritten in this step"></span>`
			}
			pc := ""
			if f.pseudo() {
				pc = " pseudo"
			}
			fmt.Fprintf(&b, "<button class=\"tab%s\" role=\"tab\" aria-selected=\"%s\" data-file=\"%s\">%s%s</button>\n", pc, sel, html.EscapeString(f.rel), html.EscapeString(tabLabel(f)), dot)
		}
		b.WriteString("</div>\n<div class=\"panels\">\n")
		for _, f := range gf {
			hidden := " hidden"
			if open[g.id] == f.rel {
				hidden = ""
			}
			fmt.Fprintf(&b, "<div class=\"panel kind-%s\" data-file=\"%s\"%s>\n", f.kind, html.EscapeString(f.rel), hidden)
			switch {
			case f.pseudo():
				b.WriteString("<p class=\"path\">run in a shell, not a file</p>\n")
			case f.status == "rewritten":
				fmt.Fprintf(&b, "<p class=\"path\">%s</p>\n<p class=\"rewritten\"><span class=\"dot dot-rew\"></span>rewritten in this step</p>\n", html.EscapeString(f.path))
			default:
				fmt.Fprintf(&b, "<p class=\"path\">%s</p>\n", html.EscapeString(f.path))
			}
			b.WriteString(renderFile(f))
			b.WriteString("</div>\n")
		}
		b.WriteString("</div>\n</div>\n")
	}
	b.WriteString("</section>\n")

	// Pane 3: the view, and the report's page where the step has one.
	if s.view.pane {
		b.WriteString("<section class=\"pane view\" id=\"view\">\n<header class=\"view-head\">\n")
		if s.view.report != "" {
			b.WriteString("<div class=\"vtabs\" role=\"tablist\">\n")
			fmt.Fprintf(&b, "<button class=\"vtab\" role=\"tab\" aria-selected=\"true\" data-src=\"%s\" data-how=\"%s\"><code>hypercase view</code></button>\n", s.view.page, html.EscapeString(s.view.how))
			fmt.Fprintf(&b, "<button class=\"vtab\" role=\"tab\" aria-selected=\"false\" data-src=\"%s\" data-how=\"%s\"><code>hypercase report</code></button>\n</div>\n", s.view.report, html.EscapeString(reportHow))
		} else {
			b.WriteString("<p class=\"view-title\"><code>hypercase view</code></p>\n")
		}
		fmt.Fprintf(&b, "<p class=\"view-how\">%s</p>\n<a class=\"open\" href=\"%s\" target=\"_blank\">open in its own tab ↗</a>\n</header>\n", html.EscapeString(s.view.how), s.view.page)
		fmt.Fprintf(&b, "<iframe src=\"%s\" title=\"step %d's page\"></iframe>\n", s.view.page, s.num)
		b.WriteString("</section>\n")
	}
	b.WriteString("<script src=\"site.js\"></script>\n</body>\n</html>\n")
	return b.String()
}

// renderFile renders a file's lines, each with its number and its mark.
func renderFile(f *file) string {
	var lines []string
	switch f.kind {
	case "go":
		lines = highlightGo(f.text())
	case "txtar":
		for _, l := range f.lines {
			c := "upd"
			if l.hand {
				c = "hand"
			}
			switch {
			case l.head:
				c = "sec-head " + c
			case l.sec < 0:
				c = "comment-text " + c
			}
			lines = append(lines, fmt.Sprintf(`<span class="%s">%s</span>`, c, html.EscapeString(l.text)))
		}
	case "shell":
		// A command's continuation line, after one that ends in a
		// backslash, has no prompt of its own.
		cont := false
		for _, l := range f.lines {
			if cont {
				lines = append(lines, html.EscapeString(l.text))
			} else {
				lines = append(lines, `<span class="prompt">$ </span>`+html.EscapeString(l.text))
			}
			cont = continues(l.text)
		}
	default:
		for _, l := range f.lines {
			c := ""
			if !l.hand {
				c = ` class="upd"`
			}
			lines = append(lines, fmt.Sprintf("<span%s>%s</span>", c, html.EscapeString(l.text)))
		}
	}
	var b strings.Builder
	b.WriteString("<pre class=\"code\"><code>")
	for i, l := range f.lines {
		cls := []string{"ln"}
		if l.mark != "" {
			cls = append(cls, "m-"+l.mark)
		}
		if l.del {
			cls = append(cls, "m-del")
		}
		fmt.Fprintf(&b, "<span class=\"%s\"><span class=\"no\">%d</span><span class=\"tx\">%s</span></span>", strings.Join(cls, " "), i+1, lines[i])
	}
	if f.delEnd {
		b.WriteString("<span class=\"ln m-del\"><span class=\"no\"></span><span class=\"tx\"></span></span>")
	}
	b.WriteString("</code></pre>\n")
	return b.String()
}

var goKeywords, goPredeclared = map[string]bool{}, map[string]bool{}

func init() {
	for _, k := range strings.Fields("break case chan const continue default defer else fallthrough for func go goto if import interface map package range return select struct switch type var") {
		goKeywords[k] = true
	}
	for _, k := range strings.Fields("any bool byte error int int64 rune string uint8 true false nil iota len make append max min new panic") {
		goPredeclared[k] = true
	}
}

// highlightGo returns the HTML of each line of Go source, its comments,
// strings, keywords and predeclared names marked.
func highlightGo(src string) []string {
	src = strings.TrimSuffix(src, "\n")
	var lines []string
	var cur strings.Builder
	emit := func(cls, text string) {
		for i, p := range strings.Split(text, "\n") {
			if i > 0 {
				lines = append(lines, cur.String())
				cur.Reset()
			}
			if p == "" {
				continue
			}
			if cls == "" {
				cur.WriteString(html.EscapeString(p))
			} else {
				fmt.Fprintf(&cur, `<span class="%s">%s</span>`, cls, html.EscapeString(p))
			}
		}
	}
	isIdent := func(c byte) bool {
		return c == '_' || c >= 'a' && c <= 'z' || c >= 'A' && c <= 'Z' || c >= '0' && c <= '9'
	}
	for i := 0; i < len(src); {
		c := src[i]
		switch {
		case strings.HasPrefix(src[i:], "//"):
			j := strings.IndexByte(src[i:], '\n')
			if j < 0 {
				j = len(src) - i
			}
			emit("g-com", src[i:i+j])
			i += j
		case strings.HasPrefix(src[i:], "/*"):
			j := strings.Index(src[i+2:], "*/")
			if j < 0 {
				j = len(src) - i - 4
			}
			emit("g-com", src[i:i+j+4])
			i += j + 4
		case c == '"' || c == '\'':
			j := i + 1
			for j < len(src) && src[j] != c && src[j] != '\n' {
				if src[j] == '\\' {
					j++
				}
				j++
			}
			j = min(j+1, len(src))
			emit("g-str", src[i:j])
			i = j
		case c == '`':
			j := strings.IndexByte(src[i+1:], '`')
			if j < 0 {
				j = len(src) - i - 2
			}
			emit("g-str", src[i:i+j+2])
			i += j + 2
		case isIdent(c):
			j := i
			for j < len(src) && isIdent(src[j]) {
				j++
			}
			w := src[i:j]
			switch {
			case goKeywords[w]:
				emit("g-kw", w)
			case goPredeclared[w]:
				emit("g-pre", w)
			case c >= '0' && c <= '9':
				emit("g-num", w)
			default:
				emit("", w)
			}
			i = j
		default:
			_, n := utf8.DecodeRuneInString(src[i:])
			emit("", src[i:i+n])
			i += n
		}
	}
	lines = append(lines, cur.String())
	return lines
}
