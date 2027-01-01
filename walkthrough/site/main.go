// Command site writes a website of the tutorial: one page per step of
// TUTORIAL.md, each in three panes. The first has the step's prose, the
// second the step's files as they are at that step, and the third the page
// hypercase view writes of the step's corpus root, where the step has one.
// The steps are in parts, each a heading of the first level, "# Part <n>:
// <title>", with a plain-text title, above its steps, and one paragraph
// under it at most. A step's title has no link, since the site writes it
// inside links of its own to the step. A step's page names its part, and a
// rule divides its row of steps between the parts; the intro lists the
// steps by part, under each part's heading and paragraph.
//
// site is a module of its own, so that hypercase's doesn't require
// goldmark, which it reads the doc with. From its directory:
//
//	go run . -hc <hypercase binary>
//
// The binary renders the view pages. -repo names the hypercase
// repository's root, ../.. by default. The site is written to
// walkthrough/site/public under -repo, or to the directory -out names,
// which site empties first, unless it has a file of another name than the
// site's own, which site refuses to remove.
//
// site reads the doc as CommonMark, with no carriage return, as package
// docmark reads it. The prose is paragraphs, lists whose items start "- ",
// nested or not, and alerts, with code spans, bold terms and links, which
// may have a code span inside. site refuses, with its line, a carriage
// return, and any other block: a heading but a step's or a part's, a thematic
// break, a block quote but an alert, a list whose bullet is * or +, a
// numbered list, an HTML block but a marker, an indented code block, a
// link reference definition, and a code block that never closes; and any
// other inline Markdown: emphasis, an image, an autolink, inline HTML, a
// hard line break, and a link's title.
//
// An alert is GitHub's, of the type NOTE alone, which site renders as
// GitHub does, as a box titled Note. It is a block quote at the margin, in
// a step or the intro, whose first paragraph's first line is [!NOTE], in
// any case, alone but for spaces and tabs after it, and whose text after
// that line is paragraphs. site refuses, with its line, any other block
// quote: one GitHub renders as a block quote, as it does one with no text
// after the marker's line, and one in a list item or in another block
// quote; an alert of another type; and an alert with a block in it but a
// paragraph.
//
// A code span in a step's text that names a name to keep, one the step's
// registry declares, is boxed: a corpus, by the directory of its archives
// under testdata/; a test, which is a morphism or a suite; or a
// hypothesis. A span that names one of the step's files is a reference to
// the file instead, and one in a link's text is code alone. The intro and
// the steps' titles, which no one step's registry covers, box no name. A
// span is boxed by its text alone, whatever the sentence means by it, so
// the doc writes a name to keep as a bare code span only where it means
// that corpus, test or hypothesis: the package sheet, say, as sheet.Eval.
//
// A link lands where it does on GitHub. One whose destination starts with
// a URL scheme GitHub links goes there: http, https, mailto, xmpp,
// github-windows or github-mac, in any case. So does a network path,
// //<host>/<path>. An anchor, #<id>, goes to the page that shows the
// heading GitHub gives that id, which the page gives the heading too; the
// id may be percent-encoded, as a browser reads it. Any other destination
// is a path in the repository, from its root whether or not it starts with
// a slash, and goes to the file on GitHub, with its fragment. site
// refuses, with its line, a link of any other scheme, which GitHub renders
// as plain text; a network path with no host; an anchor that names no
// heading, or none; a backslash outside a URL, which a browser reads as a
// slash; a path that, percent-decoded, is no plain path below the
// repository's root, as / and ../README.md aren't: one with an empty, .
// or .. element, a backslash, or an encoded slash; and an empty
// destination.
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
// git tracks in its package's directory, but for an HTML page, and in its
// package's harness directory, under testdata/hypercase/<lang>/, where the
// update writes: a Go file as a source marker naming it shows it, without
// its region delimiters, and any other file whole. A marker's region of a
// Go file, or of a packed file, which names members, is the lines the
// pane focuses. A marker names a file of
// either by its path from the repository's root. A tree block lists the
// files under a directory of either, each a reference to the file, and
// lists the step's files under it, those the files pane shows, in their
// order. The files pane shows the harness directory's files as a group of
// their own, after the testdata group, each by its path from the harness
// directory. The pane highlights the code written by hand as
// hypercase view highlights a hypercase's files, in its colors, by chroma's
// lexer for a file's name: a Go file, each hand-written section of an
// archive, by the section's name, and the commands, as shell. Where chroma
// has a lexer for such code but the code shows as plain text, the site
// fails. The text the update writes is in a color of its own.
//
// A step whose package has report_test.go gets a view of a change, between
// the two revisions that test makes, and its report page, the test's
// testdata/report.html, beside it. site runs the test, which leaves its
// scratch repository where -reporttest.keep names, and runs the view there.
package main

import (
	"bufio"
	"bytes"
	_ "embed"
	"errors"
	"flag"
	"fmt"
	"html"
	"io/fs"
	"log"
	"net/url"
	"os"
	"os/exec"
	"path"
	"path/filepath"
	"regexp"
	"slices"
	"sort"
	"strconv"
	"strings"
	"unicode"

	"github.com/sdboyer/hypercase/archive"
	"github.com/sdboyer/hypercase/internal/brand"
	"github.com/sdboyer/hypercase/internal/docmark"
	"github.com/sdboyer/hypercase/internal/lang"
	"github.com/sdboyer/hypercase/internal/registry"
	introot "github.com/sdboyer/hypercase/internal/root"
	"github.com/sdboyer/hypercase/internal/view/page"
	sheetstutorial "github.com/sdboyer/hypercase/walkthrough/sheets/tutorial"
	"github.com/yuin/goldmark"
	"github.com/yuin/goldmark/ast"
	gmhtml "github.com/yuin/goldmark/renderer/html"
	gmtext "github.com/yuin/goldmark/text"
	"github.com/yuin/goldmark/util"
)

var (
	hcBin  = flag.String("hc", "", "the hypercase binary that renders the view pages")
	repo   = flag.String("repo", "../..", "the hypercase repository's root")
	outDir = flag.String("out", "", "where the site is written (default walkthrough/site/public under -repo)")
)

// sourceBase is where a link of the doc to a file of the repository goes.
const sourceBase = "https://github.com/sdboyer/hypercase/blob/main/"

// scheme matches a link destination that starts with a URL scheme, as RFC
// 3986 has it, and its colon.
var scheme = regexp.MustCompile(`^[A-Za-z][A-Za-z0-9+.-]*:`)

// linkedSchemes are the URL schemes, in lower case, whose links GitHub
// keeps. Of 51 schemes rendered through its Markdown API on 2026-12-11,
// these are the ones it linked, in any case; it rendered the rest as
// plain text.
var linkedSchemes = map[string]bool{"http": true, "https": true, "mailto": true, "xmpp": true, "github-windows": true, "github-mac": true}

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
		log.Fatal("usage: go run . -hc <hypercase binary> [-repo dir] [-out dir]")
	}
	page.NoMatchTimeouts()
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
	d, intro, steps, err := splitDoc(string(doc))
	if err != nil {
		return err
	}
	// The intro's blocks are read before any step's, so that a block
	// refused there is reported before a step's is read.
	introBlocks, err := parseBlocks(&step{}, d, intro)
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
		s.dir = stepName(s.num)
		if s.files, err = g.stepFiles(s.dir); err != nil {
			return err
		}
		if i > 0 {
			markChanges(s.files, steps[i-1].files, steps[i-1].dir, s.dir)
		}
		if s.reg, err = g.registry(s.dir); err != nil {
			return err
		}
		s.names = namesToKeep(s.reg)
		if s.view, err = g.renderView(s); err != nil {
			return err
		}
		if s.blocks, err = parseBlocks(s, d, s.body); err != nil {
			return err
		}
	}
	pages := map[string]string{
		"intro.html":    introPage(d.title, introBlocks, steps),
		"index.html":    indexPage(steps[0].dir),
		"site.css":      siteCSS + page.CSS(),
		"site.js":       siteJS,
		"hypercase.svg": brand.SVG,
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
	num int
	// title is the heading's text after its number, as plain text, and
	// titleHTML as the doc's prose renders it.
	title     string
	titleHTML string
	id        string // the id GitHub gives the heading
	part      *part
	body      []ast.Node // the section's blocks, after its heading
	dir       string
	files     []*file
	view      view
	blocks    []block
	// reg is the registry of the step's package, or nil where it has none,
	// and names the names to keep it declares, which the step's text boxes.
	reg   *registry.Registry
	names map[string]bool
}

// A part is a run of steps: its heading's number, title, plain text, and
// id, which GitHub gives it, and the paragraph under its heading, or nil.
type part struct {
	num   int
	title string
	id    string
	text  *ast.Paragraph
	d     *doc // the doc, which text is of
}

// name returns the part's heading, as HTML.
func (p *part) name() string {
	return html.EscapeString(fmt.Sprintf("Part %d: %s", p.num, p.title))
}

// A doc is TUTORIAL.md: its bytes and its lines, its code blocks as
// package docmark scans them, and its headings' ids.
type doc struct {
	src    []byte
	lines  []string // without their newlines
	starts []int    // the offset in src of each line
	// fences are the code blocks, by the line of their opening fence, and
	// markers the lines of their markers, counted from 0.
	fences  map[int]docmark.Block
	markers map[int]bool
	// ids are the ids GitHub gives the headings, and pages the page of the
	// site that shows each, by its id: the intro for the title's and each
	// part's, and its page for a step's. A heading that is none of these
	// has no page, and the site refuses it.
	ids   map[*ast.Heading]string
	pages map[string]string
	title string // the title's id, or "" where the doc has none
}

// line returns the line of the doc that the byte at offset pos is on,
// counted from 1.
func (d *doc) line(pos int) int {
	return sort.Search(len(d.starts), func(i int) bool { return d.starts[i] > pos })
}

// markdown parses the doc as CommonMark, with no extension.
var markdown = goldmark.New()

// slug returns the id GitHub gives a heading whose text is text, unless an
// earlier heading has it: the text in lower case, with each space a
// hyphen, and every other character dropped but a hyphen and a letter,
// letter number, mark, decimal digit, connector or joiner, or a character
// Unicode calls alphabetic. Go lowers İ to i, where GitHub lowers it to i
// and a combining dot, as Unicode's full mapping has it.
func slug(text string) string {
	var b strings.Builder
	for _, r := range strings.ToLower(strings.ReplaceAll(text, "İ", "i\u0307")) {
		switch {
		case r == ' ':
			b.WriteByte('-')
		case r == '-' || unicode.In(r, unicode.L, unicode.Nl, unicode.Other_Alphabetic, unicode.M, unicode.Nd, unicode.Pc, unicode.Join_Control):
			b.WriteRune(r)
		}
	}
	return b.String()
}

// stepName returns the name of step n's package, and of its page but for
// .html.
func stepName(n int) string { return fmt.Sprintf("step%02d", n) }

// headings gives each heading of the doc whose tree is root the id GitHub
// gives it, and the page of the site that shows it. GitHub ids every
// heading, in order: a heading whose slug an earlier one has takes the
// first of its slug and -1, -2 and so on that none has. The doc's title,
// a heading of # on its first line, and a part's, any other at the margin,
// are on the intro; the nth heading of ## at the margin is step n's, as
// splitDoc checks.
func (d *doc) headings(root ast.Node) {
	d.ids, d.pages = map[*ast.Heading]string{}, map[string]string{}
	seen := map[string]int{}
	steps := 0
	ast.Walk(root, func(n ast.Node, entering bool) (ast.WalkStatus, error) {
		h, ok := n.(*ast.Heading)
		if !ok || !entering {
			return ast.WalkContinue, nil
		}
		base := slug(plain(proseHTML(d, h, nil, nil, nil)))
		id := base
		for _, taken := seen[id]; taken; _, taken = seen[id] {
			seen[base]++
			id = fmt.Sprintf("%s-%d", base, seen[base])
		}
		seen[id] = 0
		d.ids[h], d.pages[id] = id, ""
		switch {
		case h.Parent() != root || !d.atMargin(h):
		case h.Level == 1:
			if d.headLine(h) == 1 {
				d.title = id
			}
			d.pages[id] = "intro.html"
		default:
			steps++
			d.pages[id] = stepName(steps) + ".html"
		}
		return ast.WalkSkipChildren, nil
	})
}

// destination returns the link's destination as CommonMark reads it: its
// backslash escapes and character references resolved, as
// [util.URLEscape] resolves them.
func destination(l *ast.Link) string {
	return string(util.ResolveEntityNames(util.ResolveNumericReferences(util.UnescapePunctuations(l.Destination))))
}

// anchor returns the id of the heading that dest, an anchor, names, and
// the page that shows it. A browser finds the heading by the id as dest
// writes it, or else percent-decoded. An empty anchor names no heading.
func (d *doc) anchor(dest string) (id, page string, ok bool) {
	id = strings.TrimPrefix(dest, "#")
	if id == "" {
		return "", "", false
	}
	if page, ok = d.pages[id]; ok {
		return id, page, true
	}
	if u, err := url.PathUnescape(id); err == nil {
		if page, ok = d.pages[u]; ok {
			return u, page, true
		}
	}
	return "", "", false
}

// linkHref returns where a link whose destination is dest goes on the
// site, which is where it goes on GitHub, or the error that refuses it,
// with dest, escaped, as its href, or "" for an empty dest. A link of a
// scheme GitHub links goes there, and one of another scheme is refused,
// since GitHub renders it as plain text. An anchor goes to its heading's
// page, at its id, and one that names no heading is refused. Past those,
// a backslash is refused, since a browser reads it as a slash. A network
// path goes there, and one with no host is refused. Any other is a path
// in the repository, from its root, which goes to the file on GitHub;
// without its fragment and query, and percent-decoded, it is a plain
// path, as [fs.ValidPath] has it, to something below the root. An empty
// destination is refused.
func (d *doc) linkHref(dest string) (string, error) {
	escaped := string(util.URLEscape([]byte(dest), false))
	switch s := scheme.FindString(dest); {
	case dest == "":
		return "", errors.New("the link has an empty destination")
	case s != "" && !linkedSchemes[strings.ToLower(strings.TrimSuffix(s, ":"))]:
		return escaped, fmt.Errorf("the link to %s has a scheme GitHub renders as plain text, with no link", dest)
	case s != "":
		return escaped, nil
	case strings.HasPrefix(dest, "#"):
		id, page, ok := d.anchor(dest)
		if !ok {
			return escaped, fmt.Errorf("the link to %s names no heading by the id GitHub gives it", dest)
		}
		return page + "#" + string(util.URLEscape([]byte(id), false)), nil
	case strings.Contains(dest, `\`):
		return escaped, fmt.Errorf("the link to %s has a backslash, which a browser reads as a slash", dest)
	case strings.HasPrefix(dest, "//"):
		if len(dest) == 2 || strings.IndexAny(dest[2:], "/?#@:") == 0 {
			return escaped, fmt.Errorf("the link to %s has no host after its //", dest)
		}
		return escaped, nil
	}
	if !repoPath(strings.TrimPrefix(dest, "/")) {
		return escaped, fmt.Errorf("the link to %s is no plain path in the repository", dest)
	}
	return sourceBase + strings.TrimPrefix(escaped, "/"), nil
}

// repoPath reports whether rel, a link's destination relative to the
// repository's root, is a plain path to something below the root: without
// its fragment and query, and percent-decoded, as a browser decodes it, it
// is a path [fs.ValidPath] takes, with no empty, . or .. element, and not
// the root; and it has no backslash, and no slash that was encoded.
func repoPath(rel string) bool {
	raw, _, _ := strings.Cut(rel, "#")
	raw, _, _ = strings.Cut(raw, "?")
	p, err := url.PathUnescape(raw)
	return err == nil && p != "." && fs.ValidPath(p) && !strings.Contains(p, `\`) && strings.Count(p, "/") == strings.Count(raw, "/")
}

var (
	stepHeading = regexp.MustCompile(`^(\d+)\. +(.+)$`)
	partHeading = regexp.MustCompile(`^Part (\d+): +(.+)$`)
	// tag matches a tag of the HTML the doc's prose renders as, whose
	// text has no other <.
	tag = regexp.MustCompile(`<[^>]*>`)
)

// headLine returns the line of the heading h, counted from 1: the line of
// its #s, or a setext heading's underline.
func (d *doc) headLine(h *ast.Heading) int {
	lines := h.Lines()
	if lines.Len() == 0 {
		return d.line(h.Pos()) // a heading of #s alone
	}
	text := lines.At(0).Start
	no := d.line(text)
	// A heading of # has them before its text, on its line; a setext
	// heading's text starts its line, after a container's markers.
	if bytes.IndexByte(d.src[d.starts[no-1]:text], '#') >= 0 {
		return no
	}
	return d.line(lines.At(lines.Len()-1).Start) + 1
}

// atMargin reports whether the heading h is of #, at the margin: a step's
// or a part's, by its level. A setext heading's line is its underline,
// which starts with no #.
func (d *doc) atMargin(h *ast.Heading) bool {
	return h.Level <= 2 && strings.HasPrefix(d.lines[d.headLine(h)-1], "#")
}

// splitDoc parses the doc, and splits its blocks into those before the
// first part's heading, but for its title, and each step's. A heading of
// #, at the margin, is the doc's title on its first line, and a part's
// anywhere else; every heading of ## at the margin is a step's. The parts
// and the steps are each numbered from 1, in order, a part's title is
// plain text, and a step's has no link. A step is in the part whose
// heading is the last above it, and every step is in a part, and every
// part has a step. Between a part's heading and its first step's is one
// paragraph at most. The doc has no carriage return.
func splitDoc(text string) (d *doc, intro []ast.Node, steps []step, err error) {
	if i := strings.IndexByte(text, '\r'); i >= 0 {
		return nil, nil, nil, fmt.Errorf("TUTORIAL.md:%d: the line has a carriage return; %s", strings.Count(text[:i], "\n")+1, docmark.CRNote)
	}
	d = &doc{src: []byte(text), lines: strings.Split(strings.TrimSuffix(text, "\n"), "\n"), starts: []int{0},
		fences: map[int]docmark.Block{}, markers: map[int]bool{}}
	for _, b := range docmark.Scan(d.lines) {
		if b.Err != nil {
			return nil, nil, nil, fmt.Errorf("TUTORIAL.md:%d: %v", b.Line+1, b.Err)
		}
		d.fences[b.Open] = b
		if b.Marker != nil {
			d.markers[b.Line] = true
		}
	}
	for i, c := range d.src {
		if c == '\n' {
			d.starts = append(d.starts, i+1)
		}
	}
	var cur *part        // the part whose heading is the last so far
	var curAt int        // its heading's line
	var under []ast.Node // the blocks under its heading, while it has no step
	empty := func() bool { return cur != nil && (len(steps) == 0 || steps[len(steps)-1].part != cur) }
	root := markdown.Parser().Parse(gmtext.NewReader(d.src))
	d.headings(root)
	for n := root.FirstChild(); n != nil; n = n.NextSibling() {
		h, ok := n.(*ast.Heading)
		if !ok || !d.atMargin(h) {
			switch {
			case empty():
				under = append(under, n)
			case len(steps) > 0:
				steps[len(steps)-1].body = append(steps[len(steps)-1].body, n)
			default:
				intro = append(intro, n)
			}
			continue
		}
		no, head := d.headLine(h), string(h.Lines().Value(d.src))
		switch {
		case no == 1 && h.Level == 1 && partHeading.MatchString(head):
			return nil, nil, nil, errors.New("TUTORIAL.md:1: the doc's first line is its title, and a part's heading comes below it")
		case no == 1 && h.Level == 1:
			// The title isn't written, but GitHub ids it by its text, so
			// it is checked as a step's prose is, whose text the site reads
			// as GitHub does.
			if err := d.prose(h); err != nil {
				return nil, nil, nil, err
			}
			continue
		case h.Level == 1:
			m := partHeading.FindStringSubmatch(head)
			if m == nil {
				return nil, nil, nil, fmt.Errorf("TUTORIAL.md:%d: a heading of the first level, but the doc's title on its first line, is a part's, %q", no, "# Part <n>: <title>")
			}
			if m[1][0] == '0' {
				return nil, nil, nil, fmt.Errorf("TUTORIAL.md:%d: a part's number counts from 1, with no leading zero", no)
			}
			if empty() {
				return nil, nil, nil, fmt.Errorf("TUTORIAL.md:%d: part %d has no step", curAt, cur.num)
			}
			n, err := strconv.Atoi(m[1])
			prev := 0
			if cur != nil {
				prev = cur.num
			}
			if err != nil || n != prev+1 {
				return nil, nil, nil, fmt.Errorf("TUTORIAL.md:%d: part %s follows part %d", no, m[1], prev)
			}
			d.after(h, len(head)-len(m[2]))
			for c := h.FirstChild(); c != nil; c = c.NextSibling() {
				if _, ok := c.(*ast.Text); !ok {
					return nil, nil, nil, fmt.Errorf("TUTORIAL.md:%d: a part's title is plain text, with no code span, emphasis, link, image or HTML", no)
				}
			}
			cur, curAt, under = &part{num: n, title: plain(proseHTML(d, h, nil, nil, nil)), id: d.ids[h], d: d}, no, nil
		default:
			m := stepHeading.FindStringSubmatch(head)
			if m == nil {
				return nil, nil, nil, fmt.Errorf("TUTORIAL.md:%d: a heading of the second level is a step's, %q", no, "## <n>. <title>")
			}
			if m[1][0] == '0' {
				return nil, nil, nil, fmt.Errorf("TUTORIAL.md:%d: a step's number counts from 1, with no leading zero", no)
			}
			n, err := strconv.Atoi(m[1])
			if err != nil || n != len(steps)+1 {
				return nil, nil, nil, fmt.Errorf("TUTORIAL.md:%d: step %s follows step %d", no, m[1], len(steps))
			}
			if cur == nil {
				return nil, nil, nil, fmt.Errorf("TUTORIAL.md:%d: step %d is in no part; a part's heading, %q, comes above its first step", no, n, "# Part <n>: <title>")
			}
			if empty() {
				if cur.text, err = d.partText(under); err != nil {
					return nil, nil, nil, err
				}
			}
			d.after(h, len(head)-len(m[2]))
			linked := false
			ast.Walk(h, func(c ast.Node, entering bool) (ast.WalkStatus, error) {
				_, linked = c.(*ast.Link)
				if linked {
					return ast.WalkStop, nil
				}
				return ast.WalkContinue, nil
			})
			if linked {
				return nil, nil, nil, fmt.Errorf("TUTORIAL.md:%d: a step's title has no link, since the site writes it inside links of its own to the step", no)
			}
			if err := d.prose(h); err != nil {
				return nil, nil, nil, err
			}
			titleHTML := proseHTML(d, h, nil, nil, nil)
			steps = append(steps, step{num: n, title: plain(titleHTML), titleHTML: titleHTML, id: d.ids[h], part: cur})
		}
	}
	if len(steps) == 0 {
		return nil, nil, nil, errors.New("TUTORIAL.md has no step")
	}
	if empty() {
		return nil, nil, nil, fmt.Errorf("TUTORIAL.md:%d: part %d has no step", curAt, cur.num)
	}
	return d, intro, steps, nil
}

// plain returns the text of HTML the doc's prose renders as.
func plain(h string) string { return html.UnescapeString(tag.ReplaceAllString(h, "")) }

// after drops the first n bytes of the heading h's text, its number, from
// its first node, which is text: none of a number's bytes, a period, a
// colon or a space starts any other.
func (d *doc) after(h *ast.Heading, n int) {
	t := h.FirstChild().(*ast.Text)
	t.Segment = t.Segment.WithStart(t.Segment.Start + n)
}

// partText returns the paragraph of the blocks under a part's heading, or
// nil where there are none. They are one paragraph at most: no code block,
// list or second paragraph, and no other block the site doesn't render, as
// a step's prose has none.
func (d *doc) partText(under []ast.Node) (*ast.Paragraph, error) {
	var text *ast.Paragraph
	for _, n := range under {
		if err := d.unread(n); err != nil {
			return nil, err
		}
		p, ok := n.(*ast.Paragraph)
		if !ok || text != nil {
			return nil, fmt.Errorf("TUTORIAL.md:%d: under a part's heading, above its first step, is one paragraph at most", d.line(n.Pos()))
		}
		if err := d.prose(p); err != nil {
			return nil, err
		}
		text = p
	}
	return text, nil
}

// A block of a section is prose, a list, an alert, or a pointer to what a
// code block showed: a file, a region of one, some of an archive's
// sections, the matrix, or the commands of a block with no marker.
type block struct {
	kind   string          // "p", "ul", "alert", "ref"
	node   ast.Node        // the paragraph, the list, or the alert's block quote
	d      *doc            // the doc, which node is of
	marker *docmark.Marker // the ref's marker, or nil for the commands
	file   string          // the ref's file, as its rel, or shellFile
	code   []line          // the commands, for a block with no marker
	tree   []string        // the files a tree lists, as their rels
}

// shellFile is the files pane's name for the step's commands, its code
// blocks with no marker, which show no file.
const shellFile = "(shell)"

// shellName is the name the commands are highlighted as, which gives them
// chroma's lexer for shell.
const shellName = "commands.sh"

// parseBlocks parses the blocks of a step's section, or the intro's.
func parseBlocks(s *step, d *doc, nodes []ast.Node) ([]block, error) {
	var blocks []block
	for _, n := range nodes {
		// A block quote at the margin may be an alert, which alert reads.
		if q, ok := n.(*ast.Blockquote); ok {
			b, err := s.alert(d, q)
			if err != nil {
				return nil, err
			}
			blocks = append(blocks, b)
			continue
		}
		if err := d.unread(n); err != nil {
			return nil, err
		}
		// A marker's HTML block is passed over: the code block after it
		// is its.
		switch n := n.(type) {
		case *ast.FencedCodeBlock:
			if s.dir == "" {
				fb, ok := d.fences[d.line(n.Pos())-1]
				if !ok {
					return nil, fmt.Errorf("TUTORIAL.md:%d: docmark finds no code block at the line, where CommonMark finds one", d.line(n.Pos()))
				}
				if fb.Marker != nil {
					return nil, fmt.Errorf("TUTORIAL.md:%d: the intro has a marked code block, and the site shows file blocks only in a step's files pane", fb.Line+1)
				}
				if fb.Indent != "" {
					return nil, fmt.Errorf("TUTORIAL.md:%d: the code block is indented, and the site shows a code block only at the margin", fb.Line+1)
				}
				var ls []line
				for _, l := range d.lines[fb.Open+1 : fb.Close] {
					ls = append(ls, line{text: l})
				}
				blocks = append(blocks, block{kind: "code", code: ls})
				break
			}
			b, err := s.ref(d, n)
			if err != nil {
				return nil, err
			}
			blocks = append(blocks, b)
		case *ast.Paragraph:
			if err := d.prose(n); err != nil {
				return nil, err
			}
			blocks = append(blocks, block{kind: "p", node: n, d: d})
		case *ast.List:
			if err := s.list(d, n); err != nil {
				return nil, err
			}
			blocks = append(blocks, block{kind: "ul", node: n, d: d})
		}
	}
	return blocks, nil
}

// list checks a list's items, and a nested list's: each is paragraphs and
// lists, with no code block, which the site shows only at the margin, and
// no other block it doesn't render.
func (s *step) list(d *doc, l *ast.List) error {
	for item := l.FirstChild(); item != nil; item = item.NextSibling() {
		for n := item.FirstChild(); n != nil; n = n.NextSibling() {
			if err := d.unread(n); err != nil {
				return err
			}
			var err error
			switch n := n.(type) {
			case *ast.FencedCodeBlock:
				err = s.unplaced(d.line(n.Pos()), true)
			case *ast.TextBlock, *ast.Paragraph:
				err = d.prose(n)
			case *ast.List:
				err = s.list(d, n)
			}
			if err != nil {
				return err
			}
		}
	}
	return nil
}

// unread returns the error for a block of the doc the site doesn't render,
// or nil: a heading but a step's or a part's, which splitDoc reads; a
// thematic break; a block quote, which the site renders only as an alert,
// at the margin of a step or the intro, where alert reads it; a list whose
// bullet is * or +; a numbered list; an HTML block but a marker; an
// indented code block; and a link reference definition. A setext heading's
// line is its underline's.
func (d *doc) unread(n ast.Node) error {
	no, what := d.line(n.Pos()), ""
	switch n := n.(type) {
	case *ast.Heading:
		no, what = d.headLine(n), "a heading other than a step's or a part's"
	case *ast.ThematicBreak:
		what = "a thematic break"
	case *ast.Blockquote:
		return fmt.Errorf("TUTORIAL.md:%d: the line starts a block quote, which the site renders only as an alert, %q, at the margin of a step or the intro", no, "> [!"+siteAlert+"]")
	case *ast.List:
		switch {
		case n.IsOrdered():
			what = "a numbered list"
		case n.Marker != '-':
			what = "a list whose bullet is * or +"
		}
	case *ast.HTMLBlock:
		if !d.markers[no-1] {
			what = "an HTML block"
		}
	case *ast.CodeBlock:
		what = "an indented code block"
	case *ast.LinkReferenceDefinition:
		what = "a link reference definition"
	}
	if what == "" {
		return nil
	}
	return fmt.Errorf("TUTORIAL.md:%d: the line starts %s, which the site doesn't render", no, what)
}

// alertTypes are the types of GitHub's alerts, by name in upper case, each
// with the title GitHub gives it. Through its Markdown API, on 2026-12-11,
// GitHub rendered a block quote as an alert of one of these types where
// the first line of its first paragraph was [!<type>], in any case, alone
// but for spaces and tabs after it, and the block quote had text after
// that line; and as a block quote, with that line in its text, where it had
// none, where the line had more text, and where it was in a list item or in
// another block quote.
var alertTypes = map[string]string{"NOTE": "Note", "TIP": "Tip", "IMPORTANT": "Important", "WARNING": "Warning", "CAUTION": "Caution"}

// siteAlert is the one type of alert the site renders.
const siteAlert = "NOTE"

// alertMarker matches the first line of a block quote's first paragraph,
// without the spaces around it, where it starts as an alert's marker does:
// the type, and what follows the marker on the line.
var alertMarker = regexp.MustCompile(`^\[!([^\]\s]*)\](.*)$`)

// alert returns the block of a block quote at the margin of a step or the
// intro, which the site renders only as an alert of the type siteAlert, as
// GitHub renders it: the first line of its first paragraph is the alert's
// marker, and the rest is the alert's text, which is paragraphs alone. It
// takes the marker out of the paragraph, and the paragraph out of the block
// quote where the marker was all it had. It refuses, with its line, any
// other block quote: one that GitHub renders as a block quote, an alert of
// another type, and an alert with a block in it but a paragraph.
func (s *step) alert(d *doc, q *ast.Blockquote) (block, error) {
	p, ok := q.FirstChild().(*ast.Paragraph)
	var m []string
	if ok {
		first := p.Lines().At(0)
		m = alertMarker.FindStringSubmatch(strings.Trim(string(first.Value(d.src)), " \t\n"))
	}
	if m == nil {
		return block{}, d.unread(q)
	}
	// The marker's line, which a blank line of the block quote may come
	// before.
	at := fmt.Sprintf("TUTORIAL.md:%d: ", d.line(p.Lines().At(0).Start))
	marker, typ := "[!"+m[1]+"]", strings.ToUpper(m[1])
	switch {
	case alertTypes[typ] == "":
		return block{}, fmt.Errorf("%sGitHub has no alert %s, so it renders a block quote, which the site doesn't render", at, marker)
	case strings.Trim(m[2], " \t") != "":
		return block{}, fmt.Errorf("%sthe line has text after %s, so GitHub renders a block quote, not an alert, which the site doesn't render", at, marker)
	}
	// The marker's line is text alone, as alertMarker matched it, and a
	// text ends at the end of its line.
	end := p.Lines().At(0).Stop
	for c := p.FirstChild(); c != nil; c = p.FirstChild() {
		if t, ok := c.(*ast.Text); !ok || t.Segment.Start >= end {
			break
		}
		p.RemoveChild(p, c)
	}
	if p.FirstChild() == nil {
		q.RemoveChild(q, p)
	}
	switch {
	case q.FirstChild() == nil:
		return block{}, fmt.Errorf("%sthe alert has no text, so GitHub renders a block quote, which the site doesn't render", at)
	case typ != siteAlert:
		return block{}, fmt.Errorf("%sthe line starts the alert %s, and the site renders only %s", at, marker, "[!"+siteAlert+"]")
	}
	for c := q.FirstChild(); c != nil; c = c.NextSibling() {
		if err := d.unread(c); err != nil {
			return block{}, err
		}
		switch c := c.(type) {
		case *ast.Paragraph:
			if err := d.prose(c); err != nil {
				return block{}, err
			}
		case *ast.List:
			if err := s.list(d, c); err != nil {
				return block{}, err
			}
		default:
			return block{}, fmt.Errorf("TUTORIAL.md:%d: the line starts %s in an alert, which the site renders with paragraphs and lists alone", d.line(c.Pos()), blockName(c))
		}
	}
	return block{kind: "alert", node: q, d: d}, nil
}

// blockName returns what a block of an alert that is no paragraph is, as
// an error names it: a list, a code block, or, for any other that unread
// lets by, a block other than a paragraph.
func blockName(n ast.Node) string {
	switch n.(type) {
	case *ast.List:
		return "a list"
	case *ast.FencedCodeBlock:
		return "a code block"
	}
	return "a block other than a paragraph"
}

// prose checks the text of a paragraph, a list item or a heading: text,
// code spans, bold terms and links, which may have a code span inside, and
// none of the doc's other inline Markdown: emphasis, an image, an
// autolink, inline HTML, a hard line break, or a link's title. A link
// goes where it goes on GitHub, as linkHref has it.
func (d *doc) prose(n ast.Node) error {
	return ast.Walk(n, func(c ast.Node, entering bool) (ast.WalkStatus, error) {
		if !entering {
			return ast.WalkContinue, nil
		}
		pos, what := c.Pos(), ""
		switch c := c.(type) {
		case *ast.Text:
			pos = c.Segment.Start
			if c.HardLineBreak() {
				what = "a hard line break"
			}
		case *ast.CodeSpan:
			return ast.WalkSkipChildren, nil
		case *ast.Emphasis:
			if c.Level != 2 {
				what = "emphasis"
			}
		case *ast.Link:
			if c.Title != nil {
				what = "a link's title"
				break
			}
			if _, err := d.linkHref(destination(c)); err != nil {
				return ast.WalkStop, fmt.Errorf("TUTORIAL.md:%d: %v", d.line(pos), err)
			}
		case *ast.Image:
			what = "an image"
		case *ast.AutoLink:
			what = "an autolink"
		case *ast.RawHTML:
			what = "inline HTML"
		}
		if what == "" {
			return ast.WalkContinue, nil
		}
		return ast.WalkStop, fmt.Errorf("TUTORIAL.md:%d: the line has %s, which the site doesn't render", d.line(pos), what)
	})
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

// ref returns the pointer to what the code block n shows. Only a step has
// code blocks, since the intro has no files pane, and each starts at the
// margin, not in a list item. A marker names one of the step's files, and
// what it shows of the file is some of its lines; for a tree, a directory
// of the step's files, whose block lists the step's files under it; or,
// for the matrix, the step's corpus root, which has a view. A block with no
// marker is commands, one to each of its lines: its info string is sh or
// none, and it has at least one line and no blank one.
func (s *step) ref(d *doc, n *ast.FencedCodeBlock) (block, error) {
	fb, ok := d.fences[d.line(n.Pos())-1]
	if !ok {
		// docmark reads fences as CommonMark does at the margin, so it
		// finds every block there that no earlier block of the doc hides.
		return block{}, fmt.Errorf("TUTORIAL.md:%d: docmark finds no code block at the line, where CommonMark finds one", d.line(n.Pos()))
	}
	at := fmt.Sprintf("TUTORIAL.md:%d: ", fb.Line+1)
	m := fb.Marker
	if err := s.unplaced(fb.Line+1, fb.Indent != ""); err != nil {
		return block{}, err
	}
	info := strings.TrimSpace(strings.TrimPrefix(strings.TrimLeft(d.lines[fb.Open], " "), fb.Fence))
	code := d.lines[fb.Open+1 : fb.Close]
	switch {
	case m == nil && info != "" && info != "sh":
		return block{}, fmt.Errorf("%sthe code block has no marker, so the site shows it as commands, and its info string is %q, not sh", at, info)
	case m == nil && len(code) == 0:
		return block{}, fmt.Errorf("%sthe code block has no command", at)
	case m == nil:
		for k, c := range code {
			if strings.TrimSpace(c) == "" {
				return block{}, fmt.Errorf("TUTORIAL.md:%d: the line is blank, and each line of a code block with no marker is a command", fb.Open+2+k)
			}
		}
		if continues(code[len(code)-1]) {
			return block{}, fmt.Errorf("TUTORIAL.md:%d: the line ends in a backslash, and a command goes on no further than its code block", fb.Open+1+len(code))
		}
		commands := &file{path: fmt.Sprintf("TUTORIAL.md:%d", fb.Line+1)}
		for _, c := range code {
			commands.lines = append(commands.lines, line{text: c, hand: true, sec: -1})
		}
		if err := commands.highlight(0, len(code), shellName); err != nil {
			return block{}, err
		}
		return block{kind: "ref", file: shellFile, code: commands.lines}, nil
	}
	prefix := stepsDir + "/" + s.dir + "/"
	switch m.Kind {
	case docmark.Matrix:
		if m.Path+"/" != prefix || !s.view.pane {
			return block{}, fmt.Errorf("%sstep %d's matrix is of %s, which is not its corpus root", at, s.num, m.Path)
		}
		return block{kind: "ref", marker: m}, nil
	case docmark.Tree:
		var under []string
		for _, f := range s.files {
			if strings.HasPrefix(f.path, m.Path+"/") {
				under = append(under, f.rel)
			}
		}
		if len(under) == 0 {
			return block{}, fmt.Errorf("%sthe block lists %s, which has none of step %d's files", at, m.Path, s.num)
		}
		var listed []string
		for _, rel := range under {
			listed = append(listed, strings.TrimPrefix(fileNamed(s.files, rel).path, m.Path+"/"))
		}
		if !slices.Equal(listed, code) {
			return block{}, fmt.Errorf("%sthe block lists:\n%s\nand step %d's files under %s are:\n%s", at, strings.Join(code, "\n"), s.num, m.Path, strings.Join(listed, "\n"))
		}
		return block{kind: "ref", marker: m, tree: under}, nil
	}
	f := filePathed(s.files, m.Path)
	if f == nil {
		return block{}, fmt.Errorf("%sthe block shows %s, which is not one of step %d's files", at, m.Path, s.num)
	}
	rel := f.rel
	focus, err := f.focus(m)
	switch {
	case err != nil:
		return block{}, fmt.Errorf("%s%v", at, err)
	case focus == "" && (m.Region != "" || len(m.Names) > 0):
		return block{}, fmt.Errorf("%sthe block shows no line of %s", at, m.Path)
	}
	return block{kind: "ref", marker: m, file: rel}, nil
}

// proseHTML renders the text of a paragraph, a list item or a heading, of
// the doc d, which prose checked. A code span that names one of the step's
// files is a reference to it, which selects it in the files pane; focus
// gives, by file, the attributes of a part of it the reference shows. A
// code span that names none, but one of names, the step's names to keep,
// is boxed as a handle. In a link's text, a code span is code alone. A
// bold term is a term. A link goes where linkHref says.
func proseHTML(d *doc, n ast.Node, files []*file, focus map[string]string, names map[string]bool) string {
	var b strings.Builder
	writeProse(&b, d, n, files, focus, names, false)
	return b.String()
}

// writeProse writes n's text as proseHTML renders it, where inLink says n
// is in a link's text.
func writeProse(b *strings.Builder, d *doc, n ast.Node, files []*file, focus map[string]string, names map[string]bool, inLink bool) {
	src := d.src
	for c := n.FirstChild(); c != nil; c = c.NextSibling() {
		switch c := c.(type) {
		case *ast.Text:
			// The writer resolves escapes and entities, and writes a NUL
			// as the replacement character, as CommonMark has it.
			w := bufio.NewWriter(b)
			gmhtml.DefaultWriter.Write(w, c.Segment.Value(src))
			w.Flush()
			if c.SoftLineBreak() {
				b.WriteByte(' ')
			}
		case *ast.CodeSpan:
			code := codeText(src, c)
			f := findFile(files, code)
			switch {
			case inLink:
				b.WriteString("<code>" + html.EscapeString(code) + "</code>")
			case f != nil:
				// A span, not a button: a button is laid out as one box,
				// so a path too long for the rest of its line leaves the
				// sentence, where a span wraps with the text around it.
				fmt.Fprintf(b, `<span class="ref" role="button" tabindex="0" data-file="%s"%s><code>%s</code></span>`, html.EscapeString(f.rel), focus[f.rel], html.EscapeString(code))
			case names[code]:
				fmt.Fprintf(b, `<button class="handle" data-name="%s"><code>%s</code></button>`, html.EscapeString(code), html.EscapeString(code))
			default:
				b.WriteString("<code>" + html.EscapeString(code) + "</code>")
			}
		case *ast.Emphasis:
			b.WriteString(`<strong class="term">`)
			writeProse(b, d, c, files, focus, names, inLink)
			b.WriteString("</strong>")
		case *ast.Link:
			href, _ := d.linkHref(destination(c))
			fmt.Fprintf(b, `<a href="%s">`, html.EscapeString(href))
			writeProse(b, d, c, files, focus, names, true)
			b.WriteString("</a>")
		}
	}
}

// codeText returns a code span's text, with a NUL as the replacement
// character, as CommonMark has it.
func codeText(src []byte, c *ast.CodeSpan) string {
	var b strings.Builder
	for t := c.FirstChild(); t != nil; t = t.NextSibling() {
		b.Write(t.(*ast.Text).Segment.Value(src))
	}
	return strings.ReplaceAll(strings.ReplaceAll(b.String(), "\n", " "), "\x00", "�")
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

// filePathed returns the file at the slash path p from the repository's
// root, or nil.
func filePathed(files []*file, p string) *file {
	for _, f := range files {
		if !f.pseudo() && f.path == p {
			return f
		}
	}
	return nil
}

// The step's files.

type file struct {
	// rel names the file in the step's page, and in the previous and next
	// steps' pages, where they have it: a file of the step's directory by
	// its slash path from the directory, and one of the harness directory
	// in the language's directory under testdata/hypercase/ by the
	// language, a colon and its slash path from the harness directory.
	rel     string
	path    string // by slash path from the repository's root
	data    []byte // the file's bytes
	group   string // "code", "data" or "harness"
	kind    string // "go", "txtar", "text", "shell"
	lines   []line // the lines the files pane shows
	status  string // "", "new", "changed", "rewritten"
	delEnd  bool   // lines were removed after the last line
	written bool   // written by the update as a whole
	// pane is, for a Go file, the line of the pane at which each line of
	// the file shows, or -1 for a region delimiter; nil for any other
	// file, each of whose lines shows at its own line of the pane.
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
	// lit says the line is code written by hand, and html is its text as
	// HTML, highlighted.
	lit  bool
	html string
}

// A span is the lines of the pane from from to to, to excluded, counted
// from 0.
type span struct{ from, to int }

func (f *file) pseudo() bool { return f.kind == "shell" }

// stepFiles returns the files of the step's directory that git tracks, but
// for an HTML page, which shows in the view pane where it shows: Go files
// first, then archives, then the rest; and then the files git tracks in
// the harness directory of the step's package in each language's
// directory, which the update writes, in the order of their paths.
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

	pkg, err := introot.ParsePackage(path.Join(stepsDir, dir))
	if err != nil {
		return nil, err
	}
	langs, err := os.ReadDir(filepath.Join(g.root, introot.Registries))
	if err != nil {
		return nil, err
	}
	for _, l := range langs {
		if !l.IsDir() {
			continue
		}
		harness := registry.DirOf(l.Name(), pkg)
		list, err := run(g.root, nil, "git", "ls-files", "-z", "--", harness)
		if err != nil {
			return nil, err
		}
		for _, p := range strings.Split(strings.TrimSuffix(string(list), "\x00"), "\x00") {
			if p == "" {
				continue
			}
			data, err := os.ReadFile(filepath.Join(g.root, filepath.FromSlash(p)))
			if err != nil {
				return nil, err
			}
			f := &file{rel: l.Name() + ":" + strings.TrimPrefix(p, harness+"/"), path: p, data: data, group: "harness", kind: "text", written: true}
			if fileNamed(files, f.rel) != nil {
				return nil, fmt.Errorf("%s/%s/%s and %s would both be %s in the step's page", stepsDir, dir, f.rel, p, f.rel)
			}
			if err := f.split(); err != nil {
				return nil, err
			}
			files = append(files, f)
		}
	}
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
		if err := f.highlight(0, len(f.lines), f.rel); err != nil {
			return err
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
			if hand {
				if err := f.highlight(from+1, len(f.lines), s.Name); err != nil {
					return err
				}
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

// highlight highlights the file's lines from from to to, to excluded, as
// a file of the name given, by chroma's lexer for the name's extension, as
// hypercase view highlights the files of a hypercase. It fails where chroma has
// a lexer for the name but the lines show as plain text.
func (f *file) highlight(from, to int, name string) error {
	var b strings.Builder
	for _, l := range f.lines[from:to] {
		b.WriteString(l.text + "\n")
	}
	lines, plain, err := page.Lines(name, b.String())
	switch {
	case err != nil:
		return fmt.Errorf("%s: %v", f.path, err)
	case plain != "":
		return fmt.Errorf("%s: %s shows as plain text: %s", f.path, name, plain)
	}
	for k := range f.lines[from:to] {
		f.lines[from+k].lit, f.lines[from+k].html = true, lines[k]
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
// shows, where it shows some of the file: a region of a Go file or of a
// packed file, or some of an archive's sections. The lines are ranges of line numbers, counted from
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
			if f.pane == nil {
				lines = append(lines, j)
			} else {
				lines = append(lines, f.pane[j])
			}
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

// registry returns the registry of the step whose package is dir, its own
// corpus root, at the top of the repository, or nil where it has none.
func (g *gen) registry(dir string) (*registry.Registry, error) {
	pkg, err := introot.ParsePackage(path.Join(stepsDir, dir))
	if err != nil {
		return nil, err
	}
	rel := registry.PathOf(lang.Go, pkg)
	data, err := os.ReadFile(filepath.Join(g.root, filepath.FromSlash(rel)))
	if errors.Is(err, fs.ErrNotExist) {
		return nil, nil
	}
	if err != nil {
		return nil, err
	}
	r, err := registry.Parse(data)
	if err != nil {
		return nil, fmt.Errorf("%s: %v", rel, err)
	}
	return r, nil
}

// nameKinds returns, by name, the kinds of each name to keep that the
// registry r declares, or none where r is nil, each as the doc names a name
// of its kind: "corpus", for the directory of a corpus type's archives or a
// suite's raw input under testdata/; "test", for a suite; "value morphism"
// or "file morphism", for a morphism; "hypothesis"; and "cross-check". A
// morphism's corpora are corpus types', since only a suite runs on raw
// input. A corpus check, a flaw, a property and a perturbation are none.
func nameKinds(r *registry.Registry) map[string][]string {
	kinds := map[string][]string{}
	if r == nil {
		return kinds
	}
	add := func(name, kind string) {
		if !slices.Contains(kinds[name], kind) {
			kinds[name] = append(kinds[name], kind)
		}
	}
	for _, t := range r.Types {
		add(t.Dir, "corpus")
	}
	for _, l := range r.Morphisms {
		if l.File {
			add(l.Name, "file morphism")
		} else {
			add(l.Name, "value morphism")
		}
	}
	for _, s := range r.Suites {
		add(s.Name, "test")
		for _, c := range s.Corpora {
			add(c, "corpus")
		}
	}
	for _, c := range r.Checks {
		if c.Hypothesis != nil {
			add(c.Name, "hypothesis")
		}
		if c.CrossCheck != nil {
			add(c.Name, "cross-check")
		}
	}
	return kinds
}

// namesToKeep returns the names to keep that the registry r declares, as
// nameKinds gives them, or none where r is nil.
func namesToKeep(r *registry.Registry) map[string]bool {
	names := map[string]bool{}
	for n := range nameKinds(r) {
		names[n] = true
	}
	return names
}

// renderView writes the step's view page, and its report's page where it
// has one. A step whose package has no registry has no corpus root, and no
// view.
func (g *gen) renderView(s *step) (view, error) {
	rel := "tutorial/" + s.dir
	dir := filepath.Join(g.sheets, filepath.FromSlash(rel))
	r := s.reg
	if r == nil {
		return view{}, nil
	}
	v := view{pane: true, wide: len(r.Morphisms)+len(r.Suites) >= 3, page: "view/" + s.dir + ".html"}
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
		if page, err = g.changeView(rel, sheetstutorial.Project.UpdateVar); err != nil {
			return view{}, err
		}
		v.how = "two revisions, made as report_test.go makes them: main, then the branch change"
	} else {
		if page, err = run(g.sheets, nil, g.hc, "view", "--root", rel); err != nil {
			return view{}, err
		}
		v.how = "one revision: the step's files as committed"
	}
	page = bytes.Replace(page, []byte("</head>"), []byte("<style>body > header, #controls { display: none; } .hc-hl { outline: 2px solid #6b46c1 !important; outline-offset: -2px; background: rgba(107, 70, 193, .16) !important; } :root[data-theme=\"dark\"] .hc-hl { outline-color: #b794f4 !important; background: rgba(183, 148, 244, .22) !important; } @media (prefers-color-scheme: dark) { :root:not([data-theme=\"light\"]) .hc-hl { outline-color: #b794f4 !important; background: rgba(183, 148, 244, .22) !important; } }</style>\n</head>"), 1)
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
` + iconLink + `
<link rel="stylesheet" href="site.css">
</head>
`
}

// iconLink makes hypercase's mark, which the site writes as hypercase.svg,
// a page's icon.
const iconLink = `<link rel="icon" type="image/svg+xml" href="hypercase.svg">`

// indexPage opens the first step, so that the site's directory opens it.
func indexPage(first string) string {
	return `<!doctype html>
<html lang="en">
<head>
<meta charset="utf-8">
<meta http-equiv="refresh" content="0; url=` + first + `.html">
<title>hypercase tutorial</title>
` + iconLink + `
</head>
<body>
<p><a href="` + first + `.html">The tutorial's first step</a></p>
</body>
</html>
`
}

// introPage returns the intro's page, whose heading has the id title,
// the doc's title's, where it isn't "".
func introPage(title string, intro []block, steps []step) string {
	var b strings.Builder
	b.WriteString(pageHead("hypercase tutorial"))
	b.WriteString(`<body class="index">
<main class="index-main">
<img class="mark" src="hypercase.svg" alt="" width="64" height="64">
<p class="kicker">hypercase</p>
`)
	b.WriteString("<h1" + idAttr(title) + ">Tutorial</h1>\n")
	writeBlocks(&b, intro, nil, nil)
	fmt.Fprintf(&b, "<p class=\"start\"><a rel=\"next\" href=\"%s.html\">Start with step 1 →</a></p>\n", steps[0].dir)
	b.WriteString(`</main>
<script src="site.js"></script>
</body>
</html>
`)
	return b.String()
}

// writeBlocks writes a section's blocks, whose text turns names into
// interactive handles. When a paragraph already names the file the next
// block showed, that block's chip is omitted and the paragraph's reference
// focuses the same lines; a trailing colon becomes a period.
func writeBlocks(b *strings.Builder, blocks []block, files []*file, names map[string]bool) {
	for k := 0; k < len(blocks); k++ {
		bl := blocks[k]
		if bl.kind == "p" && k+1 < len(blocks) && blocks[k+1].kind == "ref" {
			next := blocks[k+1]
			if f := fileNamed(files, next.file); f != nil && !f.pseudo() && namesFile(bl, files, f) {
				rendered := proseHTML(bl.d, bl.node, files, map[string]string{f.rel: focusAttr(f, next)}, names)
				if strings.HasSuffix(rendered, ":") {
					rendered = strings.TrimSuffix(rendered, ":") + "."
				}
				fmt.Fprintf(b, "<p>%s</p>\n", rendered)
				k++
				continue
			}
		}
		writeBlock(b, bl, files, names)
	}
}

// namesFile reports whether the paragraph bl has a reference to f: a code
// span naming it outside a link's text.
func namesFile(bl block, files []*file, f *file) bool {
	names := false
	ast.Walk(bl.node, func(n ast.Node, entering bool) (ast.WalkStatus, error) {
		switch n := n.(type) {
		case *ast.Link:
			return ast.WalkSkipChildren, nil
		case *ast.CodeSpan:
			if entering && findFile(files, codeText(bl.d.src, n)) == f {
				names = true
				return ast.WalkStop, nil
			}
			return ast.WalkSkipChildren, nil
		}
		return ast.WalkContinue, nil
	})
	return names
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

func writeBlock(b *strings.Builder, bl block, files []*file, names map[string]bool) {
	switch bl.kind {
	case "p":
		fmt.Fprintf(b, "<p>%s</p>\n", proseHTML(bl.d, bl.node, files, nil, names))
	case "ul":
		writeList(b, bl.d, bl.node.(*ast.List), files, names)
	case "code":
		b.WriteString("<pre class=\"intro-code\"><code>")
		for _, l := range bl.code {
			b.WriteString(html.EscapeString(l.text) + "\n")
		}
		b.WriteString("</code></pre>\n")
	case "alert":
		// An alert's type is siteAlert's, the one the site renders, and
		// its text is paragraphs and lists.
		fmt.Fprintf(b, "<div class=\"alert alert-%s\" role=\"note\">\n<p class=\"alert-title\">%s</p>\n", strings.ToLower(siteAlert), alertTypes[siteAlert])
		for c := bl.node.FirstChild(); c != nil; c = c.NextSibling() {
			switch c := c.(type) {
			case *ast.Paragraph:
				fmt.Fprintf(b, "<p>%s</p>\n", proseHTML(bl.d, c, files, nil, names))
			case *ast.List:
				writeList(b, bl.d, c, files, names)
			}
		}
		b.WriteString("</div>\n")
	case "ref":
		if bl.marker != nil && bl.marker.Kind == docmark.Matrix {
			b.WriteString(`<p class="goto"><button class="chip" data-pane="view"><span class="arrow">→</span> the matrix, in hypercase view</button></p>` + "\n")
			return
		}
		if bl.marker != nil && bl.marker.Kind == docmark.Tree {
			// Each line is a reference to its file, as a code span naming
			// the file is in the prose.
			fmt.Fprintf(b, `<pre class="tree" aria-label="%s"><code>`, html.EscapeString("the files under "+bl.marker.Path))
			for _, rel := range bl.tree {
				f := fileNamed(files, rel)
				fmt.Fprintf(b, `<span class="ref" role="button" tabindex="0" data-file="%s">%s</span>`+"\n", html.EscapeString(rel), html.EscapeString(strings.TrimPrefix(f.path, bl.marker.Path+"/")))
			}
			b.WriteString("</code></pre>\n")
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

// writeList writes a list of the doc d, and its nested lists, as
// CommonMark renders them: a loose list's items as paragraphs.
func writeList(b *strings.Builder, d *doc, l *ast.List, files []*file, names map[string]bool) {
	b.WriteString("<ul>\n")
	for item := l.FirstChild(); item != nil; item = item.NextSibling() {
		b.WriteString("<li>")
		for n := item.FirstChild(); n != nil; n = n.NextSibling() {
			switch n := n.(type) {
			case *ast.TextBlock:
				b.WriteString(proseHTML(d, n, files, nil, names))
			case *ast.Paragraph:
				fmt.Fprintf(b, "<p>%s</p>", proseHTML(d, n, files, nil, names))
			case *ast.List:
				b.WriteString("\n")
				writeList(b, d, n, files, names)
			}
		}
		b.WriteString("</li>\n")
	}
	b.WriteString("</ul>\n")
}

// idAttr returns the attribute that gives an element the id id, or "" for
// no id.
func idAttr(id string) string {
	if id == "" {
		return ""
	}
	return ` id="` + html.EscapeString(id) + `"`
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
	case f.group == "harness":
		_, rel, _ := strings.Cut(f.rel, ":")
		return rel
	}
	return strings.TrimPrefix(f.rel, "testdata/")
}

// stepPage returns the step's page.
func stepPage(steps []step, i int) string {
	s := &steps[i]
	files := slices.Clone(s.files)
	var commands []line
	for _, bl := range s.blocks {
		commands = append(commands, bl.code...)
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

	// Pane 1: prose.
	b.WriteString("<section class=\"pane prose\">\n<nav class=\"steps\" aria-label=\"Tutorial\"><a class=\"home\" href=\"intro.html\">Tutorial</a></nav>\n")
	fmt.Fprintf(&b, "<header class=\"step-head\"><img class=\"mark\" src=\"hypercase.svg\" alt=\"\" width=\"32\" height=\"32\"><p class=\"kicker\">%s · Step %d of %d</p><h1%s>%s</h1></header>\n<div class=\"text\">\n", s.part.name(), s.num, len(steps), idAttr(s.id), s.titleHTML)
	writeBlocks(&b, s.blocks, files, s.names)
	b.WriteString("</div>\n")
	b.WriteString("<nav class=\"pager\">\n")
	if i > 0 {
		fmt.Fprintf(&b, "<a class=\"prev\" rel=\"prev\" href=\"%s.html\"><span class=\"dir\">← previous</span><span class=\"t\">%d. %s</span></a>\n", steps[i-1].dir, steps[i-1].num, steps[i-1].titleHTML)
	} else {
		b.WriteString("<a class=\"prev\" rel=\"prev\" href=\"intro.html\"><span class=\"dir\">← previous</span><span class=\"t\">Introduction</span></a>\n")
	}
	if i+1 < len(steps) {
		fmt.Fprintf(&b, "<a class=\"next\" rel=\"next\" href=\"%s.html\"><span class=\"dir\">next →</span><span class=\"t\">%d. %s</span></a>\n", steps[i+1].dir, steps[i+1].num, steps[i+1].titleHTML)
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
	for _, g := range []struct{ id, title string }{{"code", "Go"}, {"data", "testdata"}, {"harness", "testdata/hypercase"}} {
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
			fmt.Fprintf(&b, "<button class=\"vtab\" role=\"tab\" aria-selected=\"true\" data-src=\"%s\"><code>hypercase view</code></button>\n", s.view.page)
			fmt.Fprintf(&b, "<button class=\"vtab\" role=\"tab\" aria-selected=\"false\" data-src=\"%s\"><code>hypercase report</code></button>\n</div>\n", s.view.report)
		} else {
			b.WriteString("<p class=\"view-title\"><code>hypercase view</code></p>\n")
		}
		b.WriteString("</header>\n")
		fmt.Fprintf(&b, "<iframe src=\"%s\" title=\"step %d's page\"></iframe>\n", s.view.page, s.num)
		b.WriteString("</section>\n")
	}
	b.WriteString("<script src=\"site.js\"></script>\n</body>\n</html>\n")
	return b.String()
}

// renderFile renders a file's lines, each with its number and its mark.
func renderFile(f *file) string {
	// body is a line's text as HTML, highlighted where it is code. A
	// highlighted line's tokens take their colors under an element of
	// class chroma, as a hypercase's files do in hypercase view, one around
	// them alone: page.CSS's dark theme first takes every span under it
	// back to the text's color, so the pane's own spans around the text, a
	// prompt and an archive's line, sit outside it.
	body := func(l line) string {
		if l.lit {
			return `<span class="chroma">` + l.html + `</span>`
		}
		return html.EscapeString(l.text)
	}
	var lines []string
	switch f.kind {
	case "go":
		for _, l := range f.lines {
			lines = append(lines, body(l))
		}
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
			lines = append(lines, fmt.Sprintf(`<span class="%s">%s</span>`, c, body(l)))
		}
	case "shell":
		// A command's continuation line, after one that ends in a
		// backslash, has no prompt of its own.
		cont := false
		for _, l := range f.lines {
			if cont {
				lines = append(lines, body(l))
			} else {
				lines = append(lines, `<span class="prompt">$ </span>`+body(l))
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
