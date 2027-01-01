package main

import (
	"bytes"
	"encoding/json"
	"encoding/xml"
	"errors"
	"fmt"
	"io"
	"io/fs"
	"net/url"
	"os"
	"os/exec"
	"path"
	"path/filepath"
	"regexp"
	"slices"
	"strconv"
	"strings"
	"sync"
	"testing"

	"github.com/sdboyer/hypercase/archive"
	"github.com/sdboyer/hypercase/internal/brand"
	"github.com/sdboyer/hypercase/internal/docmark"
	"github.com/sdboyer/hypercase/internal/lang"
	"github.com/sdboyer/hypercase/internal/registry"
	introot "github.com/sdboyer/hypercase/internal/root"
	viewmodel "github.com/sdboyer/hypercase/internal/view"
	"github.com/sdboyer/hypercase/internal/view/page"
)

// root is the repository's root, from this package's directory.
const root = "../.."

// shared is the site the tests read, generated once per test binary.
var shared struct {
	once sync.Once
	dir  string // the temp dir that has the hypercase binary and the site
	hc   string
	out  string
	err  error
}

// TestMain turns off the match timeouts of chroma's lexers, as site's
// main does, so no test reads a highlighting that depends on the clock.
func TestMain(m *testing.M) {
	page.NoMatchTimeouts()
	code := m.Run()
	if shared.dir != "" {
		os.RemoveAll(shared.dir)
	}
	os.Exit(code)
}

// site returns the hypercase binary it built and the site it generated with
// it, the first time it's called.
func site(t *testing.T) (hc, out string) {
	t.Helper()
	shared.once.Do(func() {
		if shared.dir, shared.err = os.MkdirTemp("", "site-test-"); shared.err != nil {
			return
		}
		shared.hc = filepath.Join(shared.dir, "hypercase")
		// hypercase's command is built in hypercase's module.
		cmd := exec.Command("go", "build", "-o", shared.hc, "./cmd/hypercase")
		cmd.Dir = root
		if out, err := cmd.CombinedOutput(); err != nil {
			shared.err = fmt.Errorf("building hypercase: %v\n%s", err, out)
			return
		}
		shared.out = filepath.Join(shared.dir, "site")
		shared.err = generate(shared.hc, root, shared.out)
	})
	if shared.err != nil {
		t.Fatal(shared.err)
	}
	return shared.hc, shared.out
}

// tutorial returns TUTORIAL.md's lines, and its code blocks, as docmark
// scans them.
func tutorial(t *testing.T) ([]string, []docmark.Block) {
	t.Helper()
	data, err := os.ReadFile(filepath.Join(root, "TUTORIAL.md"))
	if err != nil {
		t.Fatal(err)
	}
	lines := strings.Split(strings.TrimSuffix(string(data), "\n"), "\n")
	return lines, docmark.Scan(lines)
}

// A tutorialStep is a step of TUTORIAL.md: its heading's text, and its
// lines, by number from 0, from its heading to the next heading of a step
// or a part.
type tutorialStep struct {
	heading    string
	start, end int
}

// A tutorialPart is a part of TUTORIAL.md: its heading's text, the
// paragraph under it, its lines joined by spaces, and its steps, by number
// from 1.
type tutorialPart struct {
	heading, text string
	steps         []int
}

// tutorialSteps returns each step of TUTORIAL.md: each heading of the
// second level outside a code block.
func tutorialSteps(t *testing.T) []tutorialStep {
	steps, _ := tutorialOutline(t)
	return steps
}

// tutorialOutline returns each step of TUTORIAL.md, and each part: each
// heading of the first level outside a code block, but the title on the
// first line.
func tutorialOutline(t *testing.T) ([]tutorialStep, []tutorialPart) {
	t.Helper()
	lines, blocks := tutorial(t)
	inBlock := make([]bool, len(lines))
	for _, b := range blocks {
		for j := b.Line; j <= b.Close; j++ {
			inBlock[j] = true
		}
	}
	var steps []tutorialStep
	var parts []tutorialPart
	open := false // the last step runs to the next heading
	for i, l := range lines {
		if inBlock[i] {
			continue
		}
		step, isStep := strings.CutPrefix(l, "## ")
		part, isPart := strings.CutPrefix(l, "# ")
		isPart = isPart && i > 0
		if (isStep || isPart) && open {
			steps[len(steps)-1].end, open = i, false
		}
		switch {
		case isStep:
			steps = append(steps, tutorialStep{heading: step, start: i, end: len(lines)})
			open = true
			if len(parts) > 0 {
				parts[len(parts)-1].steps = append(parts[len(parts)-1].steps, len(steps))
			}
		case isPart:
			parts = append(parts, tutorialPart{heading: part})
		case len(parts) > 0 && len(parts[len(parts)-1].steps) == 0 && strings.TrimSpace(l) != "":
			p := &parts[len(parts)-1]
			p.text = strings.TrimPrefix(p.text+" "+l, " ")
		}
	}
	if len(steps) == 0 {
		t.Fatal("TUTORIAL.md has no heading of the second level")
	}
	return steps, parts
}

// stepDir returns the slash path of the k'th step's package, counted from
// 0, from the repository's root.
func stepDir(k int) string { return fmt.Sprintf("%s/step%02d", stepsDir, k+1) }

// TestStepPages: each step of TUTORIAL.md, each heading of the second
// level, has a page, titled with the heading, in the doc's order, the
// intro links to step 1, and there are no other step pages.
func TestStepPages(t *testing.T) {
	_, out := site(t)
	steps := tutorialSteps(t)
	intro := parseHTML(t, readFile(t, filepath.Join(out, "intro.html")))
	start := intro.find(func(n *node) bool { return n.name == "a" && n.attr["rel"] == "next" })
	if len(start) != 1 || start[0].attr["href"] != "step01.html" {
		t.Errorf("the intro doesn't link to step01.html")
	}
	for k, s := range steps {
		name := fmt.Sprintf("step%02d.html", k+1)
		data, err := os.ReadFile(filepath.Join(out, name))
		if err != nil {
			t.Errorf("step %q has no page: %v", s.heading, err)
			continue
		}
		p := parseHTML(t, data)
		if got, want := p.first("title").text(), "hypercase tutorial: "+s.heading; got != want {
			t.Errorf("%s is titled %q, want %q", name, got, want)
		}
	}
	pages, err := filepath.Glob(filepath.Join(out, "step*.html"))
	if err != nil {
		t.Fatal(err)
	}
	if len(pages) != len(steps) {
		t.Errorf("the site has %d step pages; TUTORIAL.md has %d steps", len(pages), len(steps))
	}
}

// TestMark: the site writes hypercase's mark as hypercase.svg, the bytes of
// internal/brand's file. Every page of the site has it as its icon: the
// index, which opens the first step, the intro and the steps. The intro and
// the steps show it in their headers, an image with no text of its own.
func TestMark(t *testing.T) {
	_, out := site(t)
	if got := readFile(t, filepath.Join(out, "hypercase.svg")); string(got) != brand.SVG {
		t.Errorf("the site's hypercase.svg is %d bytes, and internal/brand's mark %d", len(got), len(brand.SVG))
	}
	pages, err := filepath.Glob(filepath.Join(out, "step*.html"))
	if err != nil || len(pages) == 0 {
		t.Fatalf("the site has no step pages: %v", err)
	}
	icon := func(name string) *node {
		p := parseHTML(t, readFile(t, name))
		icons := p.find(func(n *node) bool { return n.name == "link" && n.attr["rel"] == "icon" })
		if len(icons) != 1 || icons[0].attr["href"] != "hypercase.svg" {
			t.Errorf("%s has %d icon links, want one to hypercase.svg", filepath.Base(name), len(icons))
		}
		return p
	}
	icon(filepath.Join(out, "index.html"))
	for _, name := range append([]string{filepath.Join(out, "intro.html")}, pages...) {
		p := icon(name)
		marks := p.find(func(n *node) bool { return n.name == "img" && n.attr["class"] == "mark" })
		if len(marks) != 1 || marks[0].attr["src"] != "hypercase.svg" || marks[0].attr["alt"] != "" {
			t.Errorf("%s shows the mark %d times, want once, from hypercase.svg, with alt \"\"", filepath.Base(name), len(marks))
		}
	}
}

// TestParts: each step's page names the part of TUTORIAL.md the step is in
// and its step number in the header kicker, and links back to the intro
// without a numbered step bar.
func TestParts(t *testing.T) {
	_, out := site(t)
	steps, parts := tutorialOutline(t)
	if len(parts) < 2 {
		t.Fatalf("TUTORIAL.md has %d parts, want at least 2", len(parts))
	}
	for _, p := range parts {
		for _, k := range p.steps {
			name := fmt.Sprintf("step%02d.html", k)
			page := parseHTML(t, readFile(t, filepath.Join(out, name)))
			kicker := page.find(func(n *node) bool { return n.hasClass("kicker") && n.ancestor("header") != nil })
			if want := fmt.Sprintf("%s · Step %d of %d", p.heading, k, len(steps)); len(kicker) != 1 || kicker[0].text() != want {
				t.Errorf("%s's header doesn't say %q", name, want)
			}
			nav := page.find(func(n *node) bool { return n.hasClass("steps") })
			if len(nav) != 1 {
				t.Errorf("%s has %d top navs", name, len(nav))
				continue
			}
			if lists := nav[0].find(func(n *node) bool { return n.name == "ol" }); len(lists) != 0 {
				t.Errorf("%s's top nav has %d step lists, want none", name, len(lists))
			}
			home := nav[0].find(func(n *node) bool { return n.name == "a" && n.hasClass("home") })
			if len(home) != 1 || home[0].attr["href"] != "intro.html" {
				t.Errorf("%s's top nav lacks the home link to intro.html", name)
			}
		}
	}
}

// TestFilePanes: each step's page has a pane for each file git tracks in
// its package's directory, but for an HTML page, and in its package's
// harness directories, which shows the file as it is on disk, a Go file
// without its region delimiters, as a source marker shows it, and lines
// numbered from 1; and a pane of the commands where the step has a code
// block with no marker, which shows its lines. A harness directory's file
// is in the group of their own, and each of its lines is the update's.
func TestFilePanes(t *testing.T) {
	_, out := site(t)
	lines, blocks := tutorial(t)
	for k, s := range tutorialSteps(t) {
		dir := stepDir(k)
		p := parseHTML(t, readFile(t, filepath.Join(out, fmt.Sprintf("step%02d.html", k+1))))
		panes := map[string]*node{}
		for _, n := range p.find(func(n *node) bool { return n.hasClass("panel") }) {
			panes[n.attr["data-file"]] = n
		}

		want := map[string]string{}
		for _, rel := range gitFiles(t, dir) {
			if strings.HasSuffix(rel, ".html") {
				continue
			}
			p := dir + "/" + rel
			data := readFile(t, filepath.Join(root, filepath.FromSlash(p)))
			if strings.HasSuffix(rel, ".go") {
				ls, shown, err := docmark.Shown(p, data, "")
				if err != nil {
					t.Fatal(err)
				}
				var b []byte
				for _, j := range shown {
					b = append(b, ls[j].Text...)
				}
				data = b
			}
			want[rel] = string(data)
		}
		harness := harnessFiles(t, k)
		for rel, p := range harness {
			want[rel] = string(readFile(t, filepath.Join(root, filepath.FromSlash(p))))
		}
		var commands []string
		for _, b := range blocks {
			if b.Marker == nil && b.Line > s.start && b.Line < s.end {
				commands = append(commands, lines[b.Open+1:b.Close]...)
			}
		}
		if commands != nil {
			var b strings.Builder
			for j, c := range commands {
				if j == 0 || !continues(commands[j-1]) {
					b.WriteString("$ ")
				}
				b.WriteString(c + "\n")
			}
			want[shellFile] = b.String()
		}

		for rel, text := range want {
			pane := panes[rel]
			if pane == nil {
				t.Errorf("step %d has no pane of %s", k+1, rel)
				continue
			}
			got, nos := paneLines(pane)
			if strings.Join(got, "") != text {
				t.Errorf("step %d's pane of %s shows:\n%s\nwant:\n%s", k+1, rel, strings.Join(got, ""), text)
			}
			for i, no := range nos {
				if no != strconv.Itoa(i+1) {
					t.Errorf("step %d's pane of %s numbers its line %d %q", k+1, rel, i+1, no)
					break
				}
			}
			for _, l := range got {
				if strings.HasPrefix(strings.TrimSpace(l), "// doc:") {
					t.Errorf("step %d's pane of %s shows a region delimiter, %q", k+1, rel, strings.TrimSpace(l))
				}
			}
			if _, ok := harness[rel]; !ok {
				continue
			}
			if g := pane.ancestorClass("group"); g == nil || g.attr["data-group"] != "harness" {
				t.Errorf("step %d's pane of %s, in %s, is not in the harness directory's group", k+1, rel, harness[rel])
			}
			for i, tx := range pane.find(func(n *node) bool { return n.hasClass("tx") }) {
				if spans := tx.elements(); len(spans) != 1 || !spans[0].hasClass("upd") {
					t.Errorf("step %d's pane of %s shows its line %d as other than the update's text", k+1, rel, i+1)
				}
			}
		}
		for rel := range panes {
			if _, ok := want[rel]; !ok {
				t.Errorf("step %d has a pane of %s, which is no file of %s or of its harness directories", k+1, rel, dir)
			}
		}
	}
}

// harnessFiles returns the files git tracks in the harness directories of
// the k'th step's package, counted from 0, one in each language's
// directory, each by its name in the step's page, the language, a colon and
// its path from the harness directory, to its slash path from the
// repository's root.
func harnessFiles(t *testing.T, k int) map[string]string {
	t.Helper()
	pkg, err := introot.ParsePackage(stepDir(k))
	if err != nil {
		t.Fatal(err)
	}
	langs, err := os.ReadDir(filepath.Join(root, introot.Registries))
	if err != nil {
		t.Fatal(err)
	}
	files := map[string]string{}
	for _, l := range langs {
		dir := registry.DirOf(l.Name(), pkg)
		if !l.IsDir() || !exists(t, filepath.Join(root, filepath.FromSlash(dir))) {
			continue
		}
		for _, rel := range gitFiles(t, dir) {
			files[l.Name()+":"+rel] = dir + "/" + rel
		}
	}
	return files
}

// TestTrees: a tree block of the doc lists the files under its directory,
// each a reference to the file's pane, by its path from the directory, as
// the doc's block lists them, and the doc has a tree.
func TestTrees(t *testing.T) {
	_, out := site(t)
	lines, blocks := tutorial(t)
	trees := 0
	for k, s := range tutorialSteps(t) {
		var want [][]string
		var dirs []string
		for _, b := range blocks {
			if b.Marker != nil && b.Marker.Kind == docmark.Tree && b.Line > s.start && b.Line < s.end {
				want = append(want, lines[b.Open+1:b.Close])
				dirs = append(dirs, b.Marker.Path)
			}
		}
		p := parseHTML(t, readFile(t, filepath.Join(out, fmt.Sprintf("step%02d.html", k+1))))
		got := p.find(func(n *node) bool { return n.name == "pre" && n.hasClass("tree") })
		if len(got) != len(want) {
			t.Errorf("step %d's page has %d trees, and its text %d", k+1, len(got), len(want))
			continue
		}
		for j, pre := range got {
			trees++
			refs := pre.find(func(n *node) bool { return n.hasClass("ref") })
			var listed []string
			for _, r := range refs {
				listed = append(listed, r.text())
				pane := p.panel(r.attr["data-file"])
				if pane == nil {
					t.Errorf("step %d's tree of %s refers to %s, which has no pane", k+1, dirs[j], r.attr["data-file"])
					continue
				}
				if got, want := pane.first("p").text(), dirs[j]+"/"+r.text(); got != want {
					t.Errorf("step %d's tree of %s refers to the pane of %s for %s", k+1, dirs[j], got, want)
				}
			}
			if !slices.Equal(listed, want[j]) {
				t.Errorf("step %d's tree of %s lists:\n%s\nwant:\n%s", k+1, dirs[j], strings.Join(listed, "\n"), strings.Join(want[j], "\n"))
			}
		}
	}
	if trees == 0 {
		t.Error("TUTORIAL.md has no tree, so nothing was checked")
	}
}

// TestHighlighting: the files pane highlights the code written by hand,
// as hypercase view highlights a hypercase's files: each line of a Go file, of
// an archive's hand-written sections, each by the section's name, and of
// the commands, as shell, shows the tokens page.Lines gives it, in spans
// of their classes, under an element of class chroma in the line's text
// that has those spans alone, and no other line is under one. The site's
// style sheet has the rules of page.CSS, which color them.
func TestHighlighting(t *testing.T) {
	_, out := site(t)
	if css := readFile(t, filepath.Join(out, "site.css")); !bytes.Contains(css, []byte(page.CSS())) {
		t.Error("the site's style sheet lacks the rules of page.CSS, which color the highlighted code")
	}
	type shownLine struct {
		lit  bool
		toks []token
	}
	// lit returns the lines of a text highlighted as a file of the name
	// given.
	lit := func(name, text string) []shownLine {
		ls, plain, err := page.Lines(name, text)
		if err != nil || plain != "" {
			t.Fatalf("%s: %v %s", name, err, plain)
		}
		var out []shownLine
		for _, l := range ls {
			out = append(out, shownLine{true, tokens(parseHTML(t, []byte("<span>"+l+"</span>")).elements()[0])})
		}
		return out
	}
	unlit := func(n int) []shownLine { return make([]shownLine, n) }
	lines, blocks := tutorial(t)
	// seen counts the highlighted lines with a token of a class, by the
	// kind of their file; litCount counts highlighted lines regardless of
	// token classes (for plain-text .txtar sections).
	seen := map[string]int{}
	litCount := map[string]int{}
	kindOf := func(rel string) string {
		if rel == shellFile {
			return "shell"
		}
		return path.Ext(rel)
	}
	for k, s := range tutorialSteps(t) {
		dir := stepDir(k)
		name := fmt.Sprintf("step%02d.html", k+1)
		p := parseHTML(t, readFile(t, filepath.Join(out, name)))
		want := map[string][]shownLine{}
		for _, rel := range gitFiles(t, dir) {
			src := dir + "/" + rel
			data := readFile(t, filepath.Join(root, filepath.FromSlash(src)))
			switch {
			case strings.HasSuffix(rel, ".html"):
			case strings.HasSuffix(rel, ".go"):
				ls, shown, err := docmark.Shown(src, data, "")
				if err != nil {
					t.Fatal(err)
				}
				var text strings.Builder
				for _, j := range shown {
					text.Write(ls[j].Text)
				}
				want[rel] = lit(rel, text.String())
			case strings.HasSuffix(rel, ".txtar"):
				a := archive.Parse(data)
				w := unlit(len(splitLines(string(a.Comment))))
				for _, sec := range a.Sections {
					w = append(w, shownLine{})
					if archive.HandWritten(sec.Name) {
						w = append(w, lit(sec.Name, string(sec.Data))...)
					} else {
						w = append(w, unlit(len(splitLines(string(sec.Data))))...)
					}
				}
				want[rel] = w
			default:
				want[rel] = unlit(len(splitLines(string(data))))
			}
		}
		for rel, p := range harnessFiles(t, k) {
			want[rel] = unlit(len(splitLines(string(readFile(t, filepath.Join(root, filepath.FromSlash(p)))))))
		}
		for _, b := range blocks {
			if b.Marker == nil && b.Line > s.start && b.Line < s.end {
				want[shellFile] = append(want[shellFile], lit(shellName, strings.Join(lines[b.Open+1:b.Close], "\n")+"\n")...)
			}
		}
		for rel, w := range want {
			pane := p.panel(rel)
			if pane == nil {
				t.Errorf("%s has no pane of %s", name, rel)
				continue
			}
			var got []shownLine
			for _, ln := range pane.find(func(n *node) bool { return n.hasClass("ln") }) {
				for _, tx := range ln.elements() {
					if !tx.hasClass("tx") || ln.hasClass("m-del") && tx.text() == "" {
						continue
					}
					var sl shownLine
					switch cs := tx.find(func(n *node) bool { return n.hasClass("chroma") }); {
					case tx.hasClass("chroma"):
						t.Errorf("%s's pane of %s has its line %d's text of class chroma, which puts the pane's own spans in it under page.CSS's rules", name, rel, len(got)+1)
					case len(cs) > 1:
						t.Errorf("%s's pane of %s has %d elements of class chroma in its line %d, want one", name, rel, len(cs), len(got)+1)
					case len(cs) == 1:
						sl = shownLine{true, tokens(cs[0])}
					}
					got = append(got, sl)
				}
			}
			if len(got) != len(w) {
				t.Errorf("%s's pane of %s has %d lines, want %d", name, rel, len(got), len(w))
				continue
			}
			for i := range w {
				switch {
				case got[i].lit != w[i].lit:
					t.Errorf("%s's pane of %s highlights its line %d: %v, want %v", name, rel, i+1, got[i].lit, w[i].lit)
				case w[i].lit && !slices.Equal(got[i].toks, w[i].toks):
					t.Errorf("%s's pane of %s shows its line %d as %v, want %v", name, rel, i+1, got[i].toks, w[i].toks)
				case w[i].lit:
					litCount[kindOf(rel)]++
					if slices.ContainsFunc(w[i].toks, func(tk token) bool { return tk.class != "" }) {
						seen[kindOf(rel)]++
					}
				}
			}
		}
	}
	for _, kind := range []string{".go", "shell"} {
		if seen[kind] == 0 {
			t.Errorf("no pane of kind %s has a highlighted line with a token of a class, so the test checks too little of them", kind)
		}
	}
	if litCount[".txtar"] == 0 {
		t.Error("no .txtar pane has a highlighted hand-written section, so the test checks too little of them")
	}
}

// TestLineNumberSelectors: the style sheet styles a line's number as the
// line's child alone, since a token of the line's text may be of class
// no, chroma's for the name of a constant, as Rust's const TOTAL is.
func TestLineNumberSelectors(t *testing.T) {
	if ls, plain, err := page.Lines("in/sheet/total.rs", "const TOTAL: u32 = 1;\n"); err != nil || plain != "" || len(ls) != 1 || !strings.Contains(ls[0], `<span class="no">TOTAL</span>`) {
		t.Fatalf("chroma's Rust lexer gives const TOTAL no token of class no, which the test needs: %q, %q, %v", ls, plain, err)
	}
	n := 0
	for _, m := range regexp.MustCompile(`(.?.?)\.no\b`).FindAllStringSubmatch(siteCSS, -1) {
		n++
		if m[1] != "> " {
			t.Errorf("site.css selects .no after %q, not as a line's child", m[1])
		}
	}
	if n == 0 {
		t.Error("site.css styles no line's number")
	}
}

// A token is a run of a highlighted line's text, and the class of the
// span it is in, or "" for text in none.
type token struct{ class, text string }

// tokens returns the tokens in n, each span's text by its class. Under an
// element of class chroma, a span of the pane's own, a prompt or an
// archive's line, is a token of its class, which no line page.Lines gives
// has, so the line is shown wrong: page.CSS's dark theme takes every span
// there back to the text's color.
func tokens(n *node) []token {
	var toks []token
	var walk func(n *node, class string)
	walk = func(n *node, class string) {
		for _, c := range n.children {
			if c.name == "" {
				toks = append(toks, token{class, c.text_})
			} else {
				walk(c, c.attr["class"])
			}
		}
	}
	walk(n, "")
	return toks
}

// TestFocus: a reference to the part of a file a marked block shows, a
// region of a Go file or of a packed file, or some of an archive's
// sections, picks out the lines of the file's pane that show what the
// block does.
func TestFocus(t *testing.T) {
	_, out := site(t)
	_, blocks := tutorial(t)
	steps := tutorialSteps(t)
	checked := 0
	for k, s := range steps {
		p := parseHTML(t, readFile(t, filepath.Join(out, fmt.Sprintf("step%02d.html", k+1))))
		focused := map[string][]string{} // by file, the text each reference picks out
		for _, ref := range p.find(func(n *node) bool { return n.attr["data-focus"] != "" }) {
			pane := p.panel(ref.attr["data-file"])
			if pane == nil {
				t.Errorf("step %d refers to %s, which has no pane", k+1, ref.attr["data-file"])
				continue
			}
			got, _ := paneLines(pane)
			var text string
			for _, r := range strings.Fields(ref.attr["data-focus"]) {
				from, to, _ := strings.Cut(r, "-")
				f, err1 := strconv.Atoi(from)
				l, err2 := strconv.Atoi(to)
				if err1 != nil || err2 != nil || f < 1 || l < f || l > len(got) {
					t.Errorf("step %d refers to lines %s of %s, which has %d", k+1, r, ref.attr["data-file"], len(got))
					continue
				}
				text += strings.Join(got[f-1:l], "")
			}
			focused[ref.attr["data-file"]] = append(focused[ref.attr["data-file"]], text)
		}
		for _, b := range blocks {
			if b.Marker == nil || b.Line < s.start || b.Line >= s.end || b.Marker.Region == "" && b.Marker.Kind != docmark.Sections {
				continue
			}
			m := b.Marker
			data := readFile(t, filepath.Join(root, filepath.FromSlash(m.Path)))
			var want string
			if m.Region != "" {
				ls, shown, err := docmark.Shown(m.Path, data, m.Region)
				if err != nil {
					t.Fatal(err)
				}
				for _, j := range shown {
					want += string(ls[j].Text)
				}
			} else {
				sections := archive.Parse(data).Sections
				hits, err := docmark.MatchSections(m.Path, sections, m.Names)
				if err != nil {
					t.Fatal(err)
				}
				for _, h := range hits {
					want += "-- " + sections[h].Name + " --\n" + string(sections[h].Data)
				}
			}
			rel := strings.TrimPrefix(m.Path, stepDir(k)+"/")
			if h, ok := strings.CutPrefix(m.Path, "testdata/hypercase/"); ok {
				// A harness directory's file: its language, a colon, and its
				// path from the harness directory.
				parts := strings.SplitN(h, "/", 3)
				rel = parts[0] + ":" + parts[2]
			}
			if !slices.Contains(focused[rel], want) {
				t.Errorf("TUTORIAL.md:%d: no reference of step %d picks out what the block shows of %s:\n%s\nthe references pick out:\n%s", b.Line+1, k+1, rel, want, strings.Join(focused[rel], "--\n"))
			}
			checked++
		}
	}
	if checked == 0 {
		t.Error("TUTORIAL.md has no block that shows part of a file, so nothing was checked")
	}
}

// TestViews: a step whose package has a registry has a view of its corpus
// root, of the working tree where it has no report test, and where it has
// one, a view of the change the test reports on, from main's commit to the
// branch's, beside the test's report page, each with no header or controls
// of its own. A step without one has no view.
func TestViews(t *testing.T) {
	_, out := site(t)
	views := 0
	for k := range tutorialSteps(t) {
		dir := filepath.Join(root, filepath.FromSlash(stepDir(k)))
		name := fmt.Sprintf("step%02d.html", k+1)
		p := parseHTML(t, readFile(t, filepath.Join(out, name)))
		frames := p.find(func(n *node) bool { return n.name == "iframe" })
		if stepRegistry(t, k) == nil {
			if len(frames) > 0 || p.byID("view") != nil {
				t.Errorf("%s has a view, though %s has no corpus root", name, stepDir(k))
			}
			continue
		}
		views++
		if len(frames) != 1 {
			t.Errorf("%s has %d frames, want the view's", name, len(frames))
			continue
		}
		src := frames[0].attr["src"]
		m := viewModel(t, filepath.Join(out, filepath.FromSlash(src)))
		// The pane leaves out the page's header and its controls: the
		// page's body starts with its header, and the site's style sheet
		// hides both first.
		if data := readFile(t, filepath.Join(out, filepath.FromSlash(src))); !bytes.Contains(data, []byte("\n<body>\n<header>")) || !bytes.Contains(data, []byte("<style>body > header, #controls { display: none; }")) {
			t.Errorf("%s's view shows the page's header or its controls", name)
		}
		tabs := p.find(func(n *node) bool { return n.hasClass("vtab") })
		if !exists(t, filepath.Join(dir, "report_test.go")) {
			if m.Changes != nil || m.Rev.Commit != "" || m.Root != stepDir(k) {
				t.Errorf("%s's view is of %s at %+v, comparing: %v; want %s's working tree alone", name, m.Root, m.Rev, m.Changes != nil, stepDir(k))
			}
			if len(tabs) > 0 {
				t.Errorf("%s has tabs over its view, though it has no report", name)
			}
			continue
		}
		rel := strings.TrimPrefix(stepDir(k), "walkthrough/sheets/")
		switch {
		case m.Changes == nil:
			t.Errorf("%s's view compares no revisions", name)
		case m.Changes.Base.Subject != "main" || m.Rev.Name != "HEAD" || m.Rev.Subject != "change":
			t.Errorf("%s's view is from %+v to %+v, want from main's commit to HEAD, the branch change's", name, m.Changes.Base, m.Rev)
		case m.Root != rel:
			t.Errorf("%s's view is of %s, want %s", name, m.Root, rel)
		case len(m.Changes.Cases) == 0:
			t.Errorf("%s's view shows no change", name)
		}
		if len(tabs) != 2 || tabs[0].attr["data-src"] != src {
			t.Errorf("%s has %d tabs over its view, want the view's, then the report's", name, len(tabs))
			continue
		}
		report := tabs[1].attr["data-src"]
		if got, want := readFile(t, filepath.Join(out, filepath.FromSlash(report))), readFile(t, filepath.Join(dir, "testdata", "report.html")); !bytes.Equal(got, want) {
			t.Errorf("%s's report tab shows %s, which is not %s/testdata/report.html", name, report, stepDir(k))
		}
	}
	if views == 0 {
		t.Error("no step has a view, so nothing was checked")
	}
}

// TestHandles: in each step's text, a code span is wrapped in a handle
// button (<button class="handle" data-name="...">) exactly where it names
// a name that the step's registry declares, and is neither a reference to
// a file nor in a link's text. Nothing else on a step's page is a handle,
// and nothing on the intro.
func TestHandles(t *testing.T) {
	_, out := site(t)
	boxed, plain := 0, 0
	for k := range tutorialSteps(t) {
		names := namesToKeep(stepRegistry(t, k))
		name := fmt.Sprintf("step%02d.html", k+1)
		p := parseHTML(t, readFile(t, filepath.Join(out, name)))
		for _, c := range p.find(func(n *node) bool { return n.name == "code" }) {
			inText := c.ancestorClass("text") != nil
			inRef := c.ancestorClass("ref") != nil
			inHandle := c.ancestorClass("handle") != nil
			want := inText && names[c.text()] && c.ancestor("a") == nil && !inRef
			if inHandle != want {
				t.Errorf("%s wraps %q in a handle button: %v, want %v", name, c.text(), inHandle, want)
			}
			switch {
			case want:
				boxed++
			case inText && !names[c.text()]:
				plain++
			}
		}
		for _, n := range p.find(func(n *node) bool { return n.hasClass("handle") }) {
			if n.name != "button" || n.attr["data-name"] != n.text() {
				t.Errorf("%s has handle <%s data-name=%q>%q", name, n.name, n.attr["data-name"], n.text())
			}
		}
	}
	if boxed == 0 || plain == 0 {
		t.Errorf("the steps wrap %d code spans as handles and leave %d plain, so the test checks too little", boxed, plain)
	}
	intro := parseHTML(t, readFile(t, filepath.Join(out, "intro.html")))
	for _, c := range intro.find(func(n *node) bool { return n.hasClass("handle") }) {
		t.Errorf("the intro has handle %q", c.text())
	}
}

// TestCallouts: each step whose registry declares a name that no step
// before it declares opens with a [!NOTE] alert ("Names to remember:" or
// "New names to remember:") listing each new name and nothing else. A step
// that declares no new name has no such alert.
func TestCallouts(t *testing.T) {
	_, out := site(t)
	steps := tutorialSteps(t)
	regs := make([]*registry.Registry, len(steps))
	for k := range steps {
		regs[k] = stepRegistry(t, k)
	}
	callouts := 0
	for k, fresh := range freshNames(regs) {
		name := fmt.Sprintf("step%02d.html", k+1)
		p := parseHTML(t, readFile(t, filepath.Join(out, name)))
		text := p.find(func(n *node) bool { return n.hasClass("text") })
		if len(text) != 1 {
			t.Errorf("%s has %d texts", name, len(text))
			continue
		}
		alerts := text[0].find(func(n *node) bool {
			if !n.hasClass("alert") {
				return false
			}
			ps := n.find(func(c *node) bool { return c.name == "p" && !c.hasClass("alert-title") })
			return len(ps) > 0 && (ps[0].text() == "Names to remember:" || ps[0].text() == "New names to remember:")
		})
		els := text[0].elements()
		switch {
		case len(fresh) == 0 && len(alerts) > 0:
			t.Errorf("%s has %d names-to-remember alerts, and its registry declares no new name", name, len(alerts))
			continue
		case len(fresh) == 0:
			continue
		case len(alerts) != 1 || len(els) == 0 || els[0] != alerts[0]:
			t.Errorf("%s doesn't open with one names-to-remember alert for %v", name, fresh)
			continue
		}
		callouts++
		var named []string
		for _, c := range alerts[0].find(func(n *node) bool { return n.name == "code" }) {
			named = append(named, c.text())
		}
		slices.Sort(named)
		if !slices.Equal(slices.Compact(named), fresh) {
			t.Errorf("%s's alert names %v, want %v", name, named, fresh)
		}
	}
	if callouts == 0 {
		t.Error("no step has a names-to-remember alert, so nothing was checked")
	}
}

// freshNames returns, for each step, by the registries of the steps in
// order, nil for a step with none, the names to keep its registry
// declares that no step before it declares, sorted.
func freshNames(regs []*registry.Registry) [][]string {
	seen := map[string]bool{}
	fresh := make([][]string, len(regs))
	for k, r := range regs {
		for n := range namesToKeep(r) {
			if !seen[n] {
				fresh[k] = append(fresh[k], n)
			}
		}
		slices.Sort(fresh[k])
		for _, n := range fresh[k] {
			seen[n] = true
		}
	}
	return fresh
}

// TestFreshNames: a step's new names to keep are those no step before it
// declares, past a step with no registry, which declares none.
func TestFreshNames(t *testing.T) {
	sheet := &registry.Registry{Suites: []registry.Suite{{Name: "evaluate", Corpora: []string{"sheet"}}}}
	parse := &registry.Registry{
		Morphisms: []registry.Morphism{{Name: "parse"}},
		Suites:    []registry.Suite{{Name: "evaluate", Corpora: []string{"sheet"}}},
	}
	got := freshNames([]*registry.Registry{nil, sheet, nil, parse})
	want := [][]string{nil, {"evaluate", "sheet"}, nil, {"parse"}}
	if fmt.Sprint(got) != fmt.Sprint(want) {
		t.Errorf("freshNames = %v, want %v", got, want)
	}
}

// stepRegistry returns the registry of the k'th step's package, counted
// from 0, at the top of the repository, or nil where it has none.
func stepRegistry(t *testing.T, k int) *registry.Registry {
	t.Helper()
	pkg, err := introot.ParsePackage(stepDir(k))
	if err != nil {
		t.Fatal(err)
	}
	name := filepath.Join(root, filepath.FromSlash(registry.PathOf(lang.Go, pkg)))
	if !exists(t, name) {
		return nil
	}
	r, err := registry.Parse(readFile(t, name))
	if err != nil {
		t.Fatalf("%s: %v", name, err)
	}
	return r
}

// TestLinks: every link and frame of the site's pages leads to a page of
// the site, at an element of the page where it names one by its id; or,
// through the repository's tree on GitHub, to a file of the repository; or
// to a site of its own, by a URL scheme GitHub links or a network path.
// Every reference, tab and arrow of a page leads to a part of it: a file's
// pane and lines it has, the view, or a page of the site.
func TestLinks(t *testing.T) {
	_, out := site(t)
	names, err := filepath.Glob(filepath.Join(out, "*.html"))
	if err != nil {
		t.Fatal(err)
	}
	for _, name := range names {
		base := filepath.Base(name)
		p := parseHTML(t, readFile(t, name))
		for _, n := range p.find(func(n *node) bool { return true }) {
			for _, a := range []string{"href", "src", "data-src"} {
				u, ok := n.attr[a]
				if !ok {
					continue
				}
				page, id, anchored := strings.Cut(u, "#")
				switch {
				case len(page) >= len(sourceBase) && strings.EqualFold(page[:len(sourceBase)], sourceBase):
					rel, _, _ := strings.Cut(page[len(sourceBase):], "?")
					rel, err := url.PathUnescape(rel)
					if err != nil || !repoPath(page[len(sourceBase):]) || !exists(t, filepath.Join(root, filepath.FromSlash(rel))) {
						t.Errorf("%s links %s, which is no file of the repository", base, u)
					}
				case linkedSchemes[strings.ToLower(strings.TrimSuffix(scheme.FindString(u), ":"))]:
				case strings.HasPrefix(u, "//"):
					if len(u) == 2 || strings.IndexAny(u[2:], "/?#@:") == 0 {
						t.Errorf("%s links %s, which has no host after its //", base, u)
					}
				case scheme.MatchString(u) || strings.HasPrefix(u, "/"):
					t.Errorf("%s links %s, which is neither a page of the site nor a site GitHub links", base, u)
				case !fs.ValidPath(page) || !exists(t, filepath.Join(out, filepath.FromSlash(page))):
					t.Errorf("%s links %s, which the site doesn't have", base, u)
				case anchored:
					id, err := url.PathUnescape(id)
					if err != nil || parseHTML(t, readFile(t, filepath.Join(out, page))).byID(id) == nil {
						t.Errorf("%s links %s, and %s has no element of that id", base, u, page)
					}
				}
			}
			if f, ok := n.attr["data-file"]; ok && !n.hasClass("panel") {
				pane := p.panel(f)
				if pane == nil {
					t.Errorf("%s refers to %s, which has no pane", base, f)
					continue
				}
				got, _ := paneLines(pane)
				for _, r := range strings.Fields(n.attr["data-focus"]) {
					from, to, _ := strings.Cut(r, "-")
					if a, err := strconv.Atoi(from); err != nil || a < 1 {
						t.Errorf("%s refers to lines %s of %s", base, r, f)
					} else if b, err := strconv.Atoi(to); err != nil || b < a || b > len(got) {
						t.Errorf("%s refers to lines %s of %s, which has %d", base, r, f, len(got))
					}
				}
			}
			if n.attr["data-pane"] == "view" && p.byID("view") == nil {
				t.Errorf("%s points to its view, and has none", base)
			}
		}
	}
}

// TestDeterministic: two runs write the same site, byte for byte.
func TestDeterministic(t *testing.T) {
	hc, out := site(t)
	again := filepath.Join(t.TempDir(), "site")
	if err := generate(hc, root, again); err != nil {
		t.Fatal(err)
	}
	a, b := tree(t, out), tree(t, again)
	for name, data := range a {
		if other, ok := b[name]; !ok {
			t.Errorf("the second run has no %s", name)
		} else if !bytes.Equal(data, other) {
			t.Errorf("the two runs' %s differ", name)
		}
	}
	for name := range b {
		if _, ok := a[name]; !ok {
			t.Errorf("only the second run has %s", name)
		}
	}
}

// TestClearOut: the site's directory is emptied before a run, unless it has
// a file the site doesn't write, which is refused and kept.
func TestClearOut(t *testing.T) {
	out := t.TempDir()
	for _, name := range []string{"index.html", "step01.html", "view/step01.html"} {
		if err := os.MkdirAll(filepath.Dir(filepath.Join(out, name)), 0o755); err != nil {
			t.Fatal(err)
		}
		if err := os.WriteFile(filepath.Join(out, name), nil, 0o644); err != nil {
			t.Fatal(err)
		}
	}
	if err := os.WriteFile(filepath.Join(out, "go.mod"), nil, 0o644); err != nil {
		t.Fatal(err)
	}
	if err := clearOut(out); err == nil || !strings.Contains(err.Error(), "has go.mod, which the site doesn't write") {
		t.Errorf("emptying a directory with go.mod: got %v, want it refused", err)
	}
	if !exists(t, filepath.Join(out, "go.mod")) || !exists(t, filepath.Join(out, "index.html")) {
		t.Error("a refused directory lost files")
	}
	if err := os.Remove(filepath.Join(out, "go.mod")); err != nil {
		t.Fatal(err)
	}
	if err := clearOut(out); err != nil {
		t.Fatal(err)
	}
	if exists(t, out) {
		t.Error("a directory of the site's files alone was left")
	}
	if err := clearOut(out); err != nil {
		t.Errorf("emptying a directory that doesn't exist: %v", err)
	}
}

// tree returns each file under dir, by slash path.
func tree(t *testing.T, dir string) map[string][]byte {
	t.Helper()
	files := map[string][]byte{}
	err := filepath.WalkDir(dir, func(p string, d fs.DirEntry, err error) error {
		if err != nil || d.IsDir() {
			return err
		}
		rel, err := filepath.Rel(dir, p)
		if err != nil {
			return err
		}
		files[filepath.ToSlash(rel)], err = os.ReadFile(p)
		return err
	})
	if err != nil {
		t.Fatal(err)
	}
	return files
}

// gitFiles returns the files git tracks under dir, a slash path from the
// repository's root, by slash path from dir.
func gitFiles(t *testing.T, dir string) []string {
	t.Helper()
	cmd := exec.Command("git", "ls-files", "-z", "--", ".")
	cmd.Dir = filepath.Join(root, filepath.FromSlash(dir))
	out, err := cmd.Output()
	if err != nil {
		t.Fatalf("git ls-files in %s: %v", dir, err)
	}
	files := strings.Split(strings.TrimSuffix(string(out), "\x00"), "\x00")
	if len(files) == 0 || files[0] == "" {
		t.Fatalf("git tracks no file in %s", dir)
	}
	return files
}

// viewModel returns the model of the view page at name.
func viewModel(t *testing.T, name string) *viewmodel.Model {
	t.Helper()
	data := readFile(t, name)
	open := []byte(`<script type="application/json" id="` + page.ModelID + `">`)
	i := bytes.Index(data, open)
	if i < 0 {
		t.Fatalf("%s has no model", name)
	}
	data = data[i+len(open):]
	j := bytes.Index(data, []byte("</script>"))
	if j < 0 {
		t.Fatalf("%s's model never ends", name)
	}
	var m viewmodel.Model
	if err := json.Unmarshal(data[:j], &m); err != nil {
		t.Fatalf("%s's model: %v", name, err)
	}
	return &m
}

func readFile(t *testing.T, name string) []byte {
	t.Helper()
	data, err := os.ReadFile(name)
	if err != nil {
		t.Fatal(err)
	}
	return data
}

func exists(t *testing.T, name string) bool {
	t.Helper()
	_, err := os.Stat(name)
	if errors.Is(err, fs.ErrNotExist) {
		return false
	}
	if err != nil {
		t.Fatal(err)
	}
	return true
}

// paneLines returns the lines a file's pane shows, each with its newline,
// and the number it gives each, without the mark of lines removed after
// its last line, which shows none.
func paneLines(pane *node) (lines, nos []string) {
	for _, ln := range pane.find(func(n *node) bool { return n.hasClass("ln") }) {
		var no, tx *node
		for _, c := range ln.children {
			switch {
			case c.hasClass("no"):
				no = c
			case c.hasClass("tx"):
				tx = c
			}
		}
		if no == nil || tx == nil || no.text() == "" && ln.hasClass("m-del") && tx.text() == "" {
			continue
		}
		lines = append(lines, tx.text()+"\n")
		nos = append(nos, no.text())
	}
	return lines, nos
}

// A node is an element of a page, or a run of its text, whose name is "".
type node struct {
	name     string
	attr     map[string]string
	text_    string
	parent   *node
	children []*node
}

// parseHTML parses a page of the site, which is HTML that encoding/xml
// reads as it reads HTML: void elements close themselves, and an attribute
// may have no value.
func parseHTML(t *testing.T, data []byte) *node {
	t.Helper()
	d := xml.NewDecoder(bytes.NewReader(data))
	d.Strict = false
	d.AutoClose = xml.HTMLAutoClose
	d.Entity = xml.HTMLEntity
	top := &node{name: "#document"}
	cur := top
	for {
		tok, err := d.Token()
		if err == io.EOF {
			break
		}
		if err != nil {
			t.Fatalf("parsing a page: %v", err)
		}
		switch tok := tok.(type) {
		case xml.StartElement:
			n := &node{name: tok.Name.Local, attr: map[string]string{}, parent: cur}
			for _, a := range tok.Attr {
				n.attr[a.Name.Local] = a.Value
			}
			cur.children = append(cur.children, n)
			cur = n
		case xml.EndElement:
			if cur.name != tok.Name.Local {
				t.Fatalf("parsing a page: </%s> closes <%s>", tok.Name.Local, cur.name)
			}
			cur = cur.parent
		case xml.CharData:
			cur.children = append(cur.children, &node{text_: string(tok), parent: cur})
		}
	}
	if cur != top {
		t.Fatalf("parsing a page: <%s> never closes", cur.name)
	}
	return top
}

// find returns the elements under n that match, in document order.
func (n *node) find(match func(*node) bool) []*node {
	var found []*node
	for _, c := range n.children {
		if c.name == "" {
			continue
		}
		if match(c) {
			found = append(found, c)
		}
		found = append(found, c.find(match)...)
	}
	return found
}

func (n *node) first(name string) *node {
	if f := n.find(func(c *node) bool { return c.name == name }); len(f) > 0 {
		return f[0]
	}
	return &node{}
}

func (n *node) byID(id string) *node {
	if f := n.find(func(c *node) bool { return c.attr["id"] == id }); len(f) > 0 {
		return f[0]
	}
	return nil
}

// panel returns the page's pane of the file at rel, or nil.
func (n *node) panel(rel string) *node {
	if f := n.find(func(c *node) bool { return c.hasClass("panel") && c.attr["data-file"] == rel }); len(f) > 0 {
		return f[0]
	}
	return nil
}

func (n *node) hasClass(c string) bool {
	return slices.Contains(strings.Fields(n.attr["class"]), c)
}

// ancestorClass returns n's nearest ancestor of the class c, or nil.
func (n *node) ancestorClass(c string) *node {
	for p := n.parent; p != nil; p = p.parent {
		if p.hasClass(c) {
			return p
		}
	}
	return nil
}

// elements returns n's children that are elements.
func (n *node) elements() []*node {
	var els []*node
	for _, c := range n.children {
		if c.name != "" {
			els = append(els, c)
		}
	}
	return els
}

// previous returns the child of n's parent before n, element or text, or
// nil.
func (n *node) previous() *node {
	if n.parent == nil {
		return nil
	}
	for i, c := range n.parent.children {
		if c == n && i > 0 {
			return n.parent.children[i-1]
		}
	}
	return nil
}

func (n *node) ancestor(name string) *node {
	for p := n.parent; p != nil; p = p.parent {
		if p.name == name {
			return p
		}
	}
	return nil
}

// text returns the text under n.
func (n *node) text() string {
	if n.name == "" {
		return n.text_
	}
	var b strings.Builder
	for _, c := range n.children {
		b.WriteString(c.text())
	}
	return b.String()
}
