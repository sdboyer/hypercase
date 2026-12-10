//go:build ignore

// gen writes a website of the tutorial: one page per step of TUTORIAL.md,
// each in three panes. The first has the step's prose, the second the
// step's files as they are at that step, and the third the page hypercase
// view writes of the step's corpus root, where the step has one.
//
// From the repository's root:
//
//	go run walkthrough/site/gen.go -hc <hypercase binary>
//
// The binary renders the view pages; it can come from another revision of
// hypercase than this checkout. The site is written to walkthrough/site/public.
//
// A step whose package has report_test.go gets a view of a change, between
// the two revisions that test makes. gen makes them as the test does: it
// copies the toy into a scratch repository, runs the update and commits on
// main, applies the test's change on a branch, runs the update and commits
// again. The change and the paths committed are read from the test's
// source.
package main

import (
	"bytes"
	"errors"
	"flag"
	"fmt"
	"go/ast"
	"go/parser"
	"go/token"
	"html"
	"io/fs"
	"log"
	"os"
	"os/exec"
	"path/filepath"
	"regexp"
	"slices"
	"strconv"
	"strings"
	"unicode/utf8"
)

var (
	hcBin  = flag.String("hc", "", "the hypercase binary that renders the view pages")
	repo   = flag.String("repo", ".", "the hypercase repository's root, at the tutorial")
	outDir = flag.String("out", "walkthrough/site/public", "where the site is written")
)

const sourceBase = "https://github.com/sdboyer/hypercase/blob/tutorial/"

func main() {
	flag.Parse()
	if *hcBin == "" {
		log.Fatal("-hc is required")
	}
	hc, err := filepath.Abs(*hcBin)
	if err != nil {
		log.Fatal(err)
	}
	root, err := filepath.Abs(*repo)
	if err != nil {
		log.Fatal(err)
	}
	out, err := filepath.Abs(*outDir)
	if err != nil {
		log.Fatal(err)
	}
	doc, err := os.ReadFile(filepath.Join(root, "TUTORIAL.md"))
	if err != nil {
		log.Fatal(err)
	}
	intro, steps := splitDoc(string(doc))
	sheets := filepath.Join(root, "walkthrough", "sheets")
	if err := os.RemoveAll(out); err != nil {
		log.Fatal(err)
	}
	if err := os.MkdirAll(filepath.Join(out, "view"), 0o755); err != nil {
		log.Fatal(err)
	}
	for i := range steps {
		s := &steps[i]
		s.dir = fmt.Sprintf("step%02d", s.num)
		s.files, err = stepFiles(filepath.Join(sheets, "tutorial", s.dir))
		if err != nil {
			log.Fatal(err)
		}
		if i > 0 {
			markChanges(s.files, steps[i-1].files, steps[i-1].dir, s.dir)
		}
		s.view = renderView(hc, root, sheets, s, filepath.Join(out, "view", s.dir+".html"))
	}
	write(filepath.Join(out, "intro.html"), introPage(intro, steps))
	write(filepath.Join(out, "index.html"), indexPage(steps[0].dir))
	for i := range steps {
		write(filepath.Join(out, steps[i].dir+".html"), stepPage(steps, i))
	}
	for _, name := range []string{"site.css", "site.js"} {
		data, err := os.ReadFile(filepath.Join(root, "walkthrough", "site", name))
		if err != nil {
			log.Fatal(err)
		}
		write(filepath.Join(out, name), string(data))
	}
}

func write(name, data string) {
	if err := os.WriteFile(name, []byte(data), 0o644); err != nil {
		log.Fatal(err)
	}
}

// The doc.

type step struct {
	num    int
	title  string
	body   []string // the section's lines, after its heading
	dir    string
	files  []*file
	view   view
	blocks []block
}

var stepHeading = regexp.MustCompile(`^## (\d+)\. (.+)$`)

// splitDoc splits the doc into the lines before the first step's heading,
// and each step.
func splitDoc(doc string) (intro []string, steps []step) {
	lines := strings.Split(strings.TrimRight(doc, "\n"), "\n")
	for _, l := range lines {
		if m := stepHeading.FindStringSubmatch(l); m != nil {
			n, _ := strconv.Atoi(m[1])
			steps = append(steps, step{num: n, title: m[2]})
			continue
		}
		if len(steps) == 0 {
			if !strings.HasPrefix(l, "# ") {
				intro = append(intro, l)
			}
			continue
		}
		steps[len(steps)-1].body = append(steps[len(steps)-1].body, l)
	}
	return intro, steps
}

// A block of a section is prose, a list, or a pointer to what a code block
// showed: a file, some of an archive's sections, or the matrix.
type block struct {
	kind     string // "p", "ul", "ref"
	lines    []string
	items    [][]string
	marker   string // the ref's marker kind: file, diff, sections, matrix, or "" for an unmarked block
	path     string // the ref's file, relative to the step's directory
	sections []string
	code     string // an unmarked block's text
	info     string
}

var (
	docMarker = regexp.MustCompile(`^<!-- tutorial: (file|diff|sections|matrix) ([^ ]+(?: [^ ]+)*) -->$`)
	openFence = regexp.MustCompile("^```([^`]*)$")
)

func parseBlocks(lines []string, stepDir string) []block {
	var blocks []block
	var marker []string
	for i := 0; i < len(lines); i++ {
		l := lines[i]
		switch {
		case strings.TrimSpace(l) == "":
			continue
		case docMarker.MatchString(l):
			m := docMarker.FindStringSubmatch(l)
			marker = append([]string{m[1]}, strings.Fields(m[2])...)
			continue
		case openFence.MatchString(l):
			info := openFence.FindStringSubmatch(l)[1]
			var code []string
			for i++; i < len(lines) && !strings.HasPrefix(strings.TrimSpace(lines[i]), "```"); i++ {
				code = append(code, lines[i])
			}
			b := block{kind: "ref"}
			if marker != nil {
				b.marker = marker[0]
				switch b.marker {
				case "file", "diff", "sections":
					b.path = strings.TrimPrefix(marker[1], stepDir+"/")
					b.sections = marker[2:]
				}
			} else {
				b.code = strings.Join(code, "\n") + "\n"
				b.info = info
				b.path = "(shell)"
			}
			marker = nil
			blocks = append(blocks, b)
			continue
		case strings.HasPrefix(l, "- "):
			var items [][]string
			for ; i < len(lines) && (strings.HasPrefix(lines[i], "- ") || strings.HasPrefix(lines[i], "  ")); i++ {
				if strings.HasPrefix(lines[i], "- ") {
					items = append(items, []string{lines[i][2:]})
				} else {
					items[len(items)-1] = append(items[len(items)-1], strings.TrimSpace(lines[i]))
				}
			}
			i--
			blocks = append(blocks, block{kind: "ul", items: items})
			continue
		}
		var para []string
		for ; i < len(lines) && strings.TrimSpace(lines[i]) != "" && !openFence.MatchString(lines[i]) && !docMarker.MatchString(lines[i]) && !strings.HasPrefix(lines[i], "- "); i++ {
			para = append(para, lines[i])
		}
		i--
		blocks = append(blocks, block{kind: "p", lines: para})
	}
	return blocks
}

var (
	codeSpan = regexp.MustCompile("`([^`]+)`")
	bold     = regexp.MustCompile(`\*\*([^*]+)\*\*`)
	link     = regexp.MustCompile(`\[([^\]]+)\]\(([^)]+)\)`)
)

// inline renders a line of prose. A code span that names one of the step's
// files is a reference to it, which selects it in the files pane.
func inline(s string, files []*file) string {
	var b strings.Builder
	last := 0
	for _, m := range codeSpan.FindAllStringSubmatchIndex(s, -1) {
		b.WriteString(inlineText(s[last:m[0]]))
		code := s[m[2]:m[3]]
		if f := findFile(files, code); f != nil {
			fmt.Fprintf(&b, `<button class="ref" data-file="%s"><code>%s</code></button>`, html.EscapeString(f.rel), html.EscapeString(code))
		} else {
			fmt.Fprintf(&b, `<code>%s</code>`, html.EscapeString(code))
		}
		last = m[1]
	}
	b.WriteString(inlineText(s[last:]))
	return b.String()
}

func inlineText(s string) string {
	s = html.EscapeString(s)
	s = bold.ReplaceAllString(s, `<strong class="term">$1</strong>`)
	return link.ReplaceAllStringFunc(s, func(m string) string {
		sm := link.FindStringSubmatch(m)
		href := sm[2]
		if !strings.Contains(href, "://") {
			href = sourceBase + href
		}
		return fmt.Sprintf(`<a href="%s">%s</a>`, href, sm[1])
	})
}

// findFile returns the one file a code span names, by its path from the
// step's directory, with or without the step's directory before it, or by
// a trailing part of that path; or nil, when it names none or several.
func findFile(files []*file, name string) *file {
	var found *file
	for _, f := range files {
		if f.rel == name || strings.HasSuffix(f.rel, "/"+name) || strings.HasSuffix(name, "/"+f.rel) && strings.Count(name, "/") == strings.Count(f.rel, "/")+1 {
			if found != nil {
				return nil
			}
			found = f
		}
	}
	return found
}

// The step's files.

type file struct {
	rel     string
	group   string // "code" or "data"
	kind    string // "go", "txtar", "text", "shell"
	text    string
	status  string // "", "new", "changed"
	marks   []string
	delAt   []bool
	pseudo  bool
	written bool // written by the update as a whole
}

func stepFiles(dir string) ([]*file, error) {
	var files []*file
	err := filepath.WalkDir(dir, func(p string, d fs.DirEntry, err error) error {
		if err != nil || d.IsDir() {
			return err
		}
		rel, _ := filepath.Rel(dir, p)
		rel = filepath.ToSlash(rel)
		if strings.HasSuffix(rel, ".html") {
			return nil
		}
		data, err := os.ReadFile(p)
		if err != nil {
			return err
		}
		f := &file{rel: rel, text: string(data), group: "data", kind: "text"}
		switch {
		case strings.HasSuffix(rel, ".go"):
			f.group, f.kind = "code", "go"
		case strings.HasSuffix(rel, ".txtar"):
			f.kind = "txtar"
		default:
			f.written = true
		}
		files = append(files, f)
		return nil
	})
	slices.SortStableFunc(files, func(a, b *file) int { return fileRank(a) - fileRank(b) })
	return files, err
}

func fileRank(f *file) int {
	switch {
	case f.kind == "go":
		return 0
	case f.kind == "txtar":
		return 1
	case strings.HasSuffix(f.rel, "hypercase.json"):
		return 3
	}
	return 2
}

// markChanges marks each file new, or changed from the previous step's
// file at its path, and marks its lines that are added or changed, and
// where lines were removed. The previous step's name is written as this
// step's first, as the doc's diffs did.
func markChanges(files, prev []*file, prevDir, dir string) {
	old := map[string]string{}
	for _, f := range prev {
		old[f.rel] = strings.ReplaceAll(f.text, prevDir, dir)
	}
	for _, f := range files {
		o, ok := old[f.rel]
		switch {
		case !ok:
			f.status = "new"
		case o != f.text:
			f.status = "changed"
			f.marks, f.delAt = lineMarks(splitLines(o), splitLines(f.text))
		}
	}
}

func splitLines(s string) []string { return strings.Split(strings.TrimSuffix(s, "\n"), "\n") }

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

// The view.

type view struct {
	pane bool   // the step has a view pane: it has a corpus root
	page string // relative to the site, or ""
	how  string
	note string
}

func renderView(hc, root, sheets string, s *step, dest string) view {
	dir := filepath.Join(sheets, "tutorial", s.dir)
	if _, err := os.Stat(filepath.Join(dir, "testdata", "hypercase.json")); err != nil {
		return view{}
	}
	if _, err := os.Stat(filepath.Join(dir, "report_test.go")); err == nil {
		base, rev, scratchDir, err := revisions(root, sheets, s.dir)
		if err != nil {
			log.Printf("%s: making the two revisions: %v", s.dir, err)
			return view{pane: true, note: "The two revisions of this step's report could not be made: " + err.Error()}
		}
		defer os.RemoveAll(scratchDir)
		page, err := run(scratchDir, nil, hc, "view", "-root", "tutorial/"+s.dir, "-base", base, "-rev", rev)
		if err != nil {
			return view{pane: true, note: "hypercase view refused the two revisions: " + err.Error()}
		}
		write(dest, string(page))
		return view{pane: true, page: "view/" + s.dir + ".html", how: "two revisions, made as report_test.go makes them: main, then the branch change"}
	}
	page, err := run(sheets, nil, hc, "view", "-root", "tutorial/"+s.dir)
	if err != nil {
		return view{pane: true, note: "hypercase view refused this step's corpus root: " + err.Error()}
	}
	write(dest, string(page))
	return view{pane: true, page: "view/" + s.dir + ".html", how: "one revision: the step's files as committed"}
}

func run(dir string, env []string, name string, args ...string) ([]byte, error) {
	var stdout, stderr bytes.Buffer
	cmd := exec.Command(name, args...)
	cmd.Dir, cmd.Stdout, cmd.Stderr = dir, &stdout, &stderr
	if env != nil {
		cmd.Env = env
	}
	if err := cmd.Run(); err != nil {
		return nil, fmt.Errorf("%s %s: %v\n%s", filepath.Base(name), strings.Join(args, " "), err, stderr.Bytes())
	}
	return stdout.Bytes(), nil
}

// revisions makes the two revisions of the step's report_test.go in a
// scratch repository, and returns the merge base, the branch's head, and
// the repository.
func revisions(root, sheets, stepDir string) (base, rev, repoDir string, err error) {
	src, err := os.ReadFile(filepath.Join(sheets, "tutorial", stepDir, "report_test.go"))
	if err != nil {
		return "", "", "", err
	}
	edits, read, err := readReportTest(src)
	if err != nil {
		return "", "", "", err
	}
	repoDir, err = os.MkdirTemp("", "tutorial-site-")
	if err != nil {
		return "", "", "", err
	}
	build, err := os.MkdirTemp("", "tutorial-site-build-")
	if err != nil {
		return "", "", "", err
	}
	defer os.RemoveAll(build)
	for _, d := range []string{"sheet", filepath.Join("tutorial", stepDir)} {
		if err := copyTree(filepath.Join(sheets, d), filepath.Join(repoDir, d)); err != nil {
			return "", "", "", err
		}
	}
	mod, err := os.ReadFile(filepath.Join(sheets, "go.mod"))
	if err != nil {
		return "", "", "", err
	}
	if err := os.WriteFile(filepath.Join(repoDir, "go.mod"), mod, 0o644); err != nil {
		return "", "", "", err
	}
	const replace = "replace github.com/sdboyer/hypercase => ../..\n"
	mod = bytes.Replace(mod, []byte(replace), []byte("replace github.com/sdboyer/hypercase => "+strconv.Quote(root)+"\n"), 1)
	modfile := filepath.Join(build, "go.mod")
	if err := os.WriteFile(modfile, mod, 0o644); err != nil {
		return "", "", "", err
	}
	sum, err := os.ReadFile(filepath.Join(sheets, "go.sum"))
	if err != nil {
		return "", "", "", err
	}
	if err := os.WriteFile(filepath.Join(build, "go.sum"), sum, 0o644); err != nil {
		return "", "", "", err
	}
	git := func(args ...string) (string, error) {
		out, err := run(repoDir, gitEnv(), "git", args...)
		return string(out), err
	}
	update := func() error {
		for _, v := range []string{"SHEETS_UPDATE_GOLDEN=1", ""} {
			env := append(goEnv(), "GOFLAGS= ", "GOWORK=off")
			if v != "" {
				env = append(env, v)
			}
			if _, err := run(repoDir, env, "go", "test", "-modfile="+modfile, "-trimpath", "-count=1", "-run=^TestCorpus$", "./tutorial/"+stepDir); err != nil {
				return err
			}
		}
		return nil
	}
	commit := func(msg string) error {
		if _, err := git(append([]string{"add", "-A", "--"}, read...)...); err != nil {
			return err
		}
		_, err := git("commit", "-q", "-m", msg)
		return err
	}
	steps := []func() error{
		func() error { _, err := git("init", "-q", "-b", "main", "--object-format=sha1"); return err },
		update,
		func() error { return commit("main") },
		func() error { _, err := git("switch", "-q", "-c", "change"); return err },
		func() error {
			for _, e := range edits {
				p := filepath.Join(repoDir, filepath.FromSlash(e.path))
				data, err := os.ReadFile(p)
				if err != nil {
					return err
				}
				if n := bytes.Count(data, []byte(e.old)); n != 1 {
					return fmt.Errorf("%s contains the change's text %d times", e.path, n)
				}
				if err := os.WriteFile(p, bytes.Replace(data, []byte(e.old), []byte(e.new), 1), 0o644); err != nil {
					return err
				}
			}
			return nil
		},
		update,
		func() error { return commit("change") },
	}
	for _, f := range steps {
		if err := f(); err != nil {
			return "", "", repoDir, err
		}
	}
	base, err = git("merge-base", "main", "HEAD")
	if err != nil {
		return "", "", repoDir, err
	}
	return strings.TrimSpace(base), "HEAD", repoDir, nil
}

func goEnv() []string {
	var env []string
	for _, kv := range os.Environ() {
		k, _, _ := strings.Cut(kv, "=")
		switch k {
		case "SHEETS_UPDATE_GOLDEN", "GOFLAGS", "GOWORK":
			continue
		}
		env = append(env, kv)
	}
	return env
}

// gitEnv is report_test.go's: the commits are the same as the test's.
func gitEnv() []string {
	return []string{
		"PATH=" + os.Getenv("PATH"),
		"LC_ALL=C",
		"GIT_CEILING_DIRECTORIES=" + os.TempDir(),
		"GIT_CONFIG_GLOBAL=" + os.DevNull,
		"GIT_CONFIG_NOSYSTEM=1",
		"GIT_AUTHOR_NAME=Sheets",
		"GIT_AUTHOR_EMAIL=sheets@example.com",
		"GIT_AUTHOR_DATE=2026-01-01T00:00:00Z",
		"GIT_COMMITTER_NAME=Sheets",
		"GIT_COMMITTER_EMAIL=sheets@example.com",
		"GIT_COMMITTER_DATE=2026-01-01T00:00:00Z",
	}
}

func copyTree(from, to string) error {
	return filepath.WalkDir(from, func(p string, d fs.DirEntry, err error) error {
		if err != nil || d.IsDir() || strings.HasPrefix(d.Name(), ".hypercase-tmp-") {
			return err
		}
		data, err := os.ReadFile(p)
		if err != nil {
			return err
		}
		rel, _ := filepath.Rel(from, p)
		dst := filepath.Join(to, rel)
		if err := os.MkdirAll(filepath.Dir(dst), 0o755); err != nil {
			return err
		}
		return os.WriteFile(dst, data, 0o644)
	})
}

type edit struct{ path, old, new string }

// readReportTest reads the package-level variables change, the edits of
// the branch, and read, the pathspecs each commit adds, from the source of
// report_test.go.
func readReportTest(src []byte) (edits []edit, read []string, err error) {
	f, err := parser.ParseFile(token.NewFileSet(), "report_test.go", src, 0)
	if err != nil {
		return nil, nil, err
	}
	values := map[string]ast.Expr{}
	for _, d := range f.Decls {
		g, ok := d.(*ast.GenDecl)
		if !ok || g.Tok != token.VAR {
			continue
		}
		for _, sp := range g.Specs {
			vs := sp.(*ast.ValueSpec)
			for i, n := range vs.Names {
				if i < len(vs.Values) {
					values[n.Name] = vs.Values[i]
				}
			}
		}
	}
	cl, ok := values["change"].(*ast.CompositeLit)
	if !ok {
		return nil, nil, errors.New("report_test.go has no change literal")
	}
	for _, el := range cl.Elts {
		ecl, ok := el.(*ast.CompositeLit)
		if !ok {
			return nil, nil, errors.New("an edit of change is not a literal")
		}
		var e edit
		for _, kv := range ecl.Elts {
			kv := kv.(*ast.KeyValueExpr)
			s, err := stringValue(kv.Value)
			if err != nil {
				return nil, nil, err
			}
			switch kv.Key.(*ast.Ident).Name {
			case "path":
				e.path = s
			case "old":
				e.old = s
			case "new":
				e.new = s
			}
		}
		edits = append(edits, e)
	}
	rl, ok := values["read"].(*ast.CompositeLit)
	if !ok {
		return nil, nil, errors.New("report_test.go has no read literal")
	}
	for _, el := range rl.Elts {
		s, err := stringValue(el)
		if err != nil {
			return nil, nil, err
		}
		read = append(read, s)
	}
	return edits, read, nil
}

func stringValue(e ast.Expr) (string, error) {
	switch e := e.(type) {
	case *ast.BasicLit:
		return strconv.Unquote(e.Value)
	case *ast.BinaryExpr:
		x, err := stringValue(e.X)
		if err != nil {
			return "", err
		}
		y, err := stringValue(e.Y)
		return x + y, err
	case *ast.ParenExpr:
		return stringValue(e.X)
	}
	return "", fmt.Errorf("an expression of report_test.go's change is not a string literal")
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

func introPage(intro []string, steps []step) string {
	var b strings.Builder
	b.WriteString(pageHead("hypercase tutorial"))
	b.WriteString(`<body class="index">
<main class="index-main">
<p class="kicker">hypercase</p>
<h1>Tutorial</h1>
`)
	for _, bl := range parseBlocks(intro, "") {
		writeBlock(&b, bl, nil)
	}
	b.WriteString("<ol class=\"toc\">\n")
	for _, s := range steps {
		fmt.Fprintf(&b, "<li><a href=\"%s.html\"><span class=\"num\">%d</span><span class=\"t\">%s</span></a></li>\n", s.dir, s.num, inline(s.title, nil))
	}
	b.WriteString("</ol>\n")
	if len(steps) > 0 {
		fmt.Fprintf(&b, "<p class=\"start\"><a rel=\"next\" href=\"%s.html\">Start with step 1 →</a></p>\n", steps[0].dir)
	}
	b.WriteString(`<p class="hint">Each step's page has three panes: the step's prose, its files as they are at that step, and, from step 3 on, the page <code>hypercase view</code> writes of its corpus. The arrow keys move between steps.</p>
</main>
<script src="site.js"></script>
</body>
</html>
`)
	return b.String()
}

func writeBlock(b *strings.Builder, bl block, files []*file) {
	switch bl.kind {
	case "p":
		fmt.Fprintf(b, "<p>%s</p>\n", inline(strings.Join(bl.lines, " "), files))
	case "ul":
		b.WriteString("<ul>\n")
		for _, it := range bl.items {
			fmt.Fprintf(b, "<li>%s</li>\n", inline(strings.Join(it, " "), files))
		}
		b.WriteString("</ul>\n")
	case "ref":
		switch {
		case bl.marker == "matrix":
			b.WriteString(`<p class="goto"><button class="chip" data-pane="view"><span class="arrow">→</span> the matrix, in hypercase view</button></p>` + "\n")
		case findFile(files, bl.path) != nil || bl.path == "(shell)":
			label := bl.path
			if f := findFile(files, bl.path); f != nil {
				label = tabLabel(f)
			}
			if bl.path == "(shell)" {
				label = "the commands"
			}
			sec := ""
			if len(bl.sections) > 0 {
				sec = fmt.Sprintf(` data-sections="%s"`, html.EscapeString(strings.Join(bl.sections, " ")))
				label += ", " + plural(len(bl.sections), "section")
			}
			fmt.Fprintf(b, `<p class="goto"><button class="chip" data-file="%s"%s><span class="arrow">→</span> %s</button></p>`+"\n", html.EscapeString(bl.path), sec, html.EscapeString(label))
		}
	}
}

func plural(n int, s string) string {
	if n == 1 {
		return "1 " + s
	}
	return fmt.Sprintf("%d %ss", n, s)
}

func tabLabel(f *file) string {
	if f.pseudo {
		return "commands"
	}
	if f.group == "code" {
		return f.rel
	}
	return strings.TrimPrefix(f.rel, "testdata/")
}

func stepPage(steps []step, i int) string {
	s := &steps[i]
	blocks := parseBlocks(s.body, s.dir)
	files := slices.Clone(s.files)
	for _, bl := range blocks {
		if bl.path == "(shell)" {
			files = append(files, &file{rel: "(shell)", group: "code", kind: "shell", text: bl.code, pseudo: true})
		}
	}
	// Each group opens at the first file the prose points to, else at the
	// first file the step changed, else at its first.
	open := map[string]string{}
	for _, bl := range blocks {
		if bl.kind == "ref" {
			if f := findFile(files, bl.path); f != nil && open[f.group] == "" {
				open[f.group] = f.rel
			}
		}
	}
	for _, f := range files {
		if f.pseudo {
			continue
		}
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
	}
	fmt.Fprintf(&b, "<body class=\"%s\">\n", cls)

	// Pane 1: prose.
	b.WriteString("<section class=\"pane prose\">\n<nav class=\"steps\" aria-label=\"Steps\">\n<a class=\"home\" href=\"intro.html\">Tutorial</a>\n<ol>\n")
	for j, o := range steps {
		cur := ""
		if j == i {
			cur = ` aria-current="page"`
		}
		fmt.Fprintf(&b, "<li><a href=\"%s.html\"%s title=\"%d. %s\">%d</a></li>\n", o.dir, cur, o.num, html.EscapeString(o.title), o.num)
	}
	b.WriteString("</ol>\n</nav>\n")
	fmt.Fprintf(&b, "<header class=\"step-head\"><p class=\"kicker\">Step %d of %d</p><h1>%s</h1></header>\n<div class=\"text\">\n", s.num, len(steps), inline(s.title, nil))
	for _, bl := range blocks {
		writeBlock(&b, bl, files)
	}
	b.WriteString("</div>\n")
	b.WriteString("<nav class=\"pager\">\n")
	if i > 0 {
		fmt.Fprintf(&b, "<a class=\"prev\" rel=\"prev\" href=\"%s.html\"><span class=\"dir\">← previous</span><span class=\"t\">%d. %s</span></a>\n", steps[i-1].dir, steps[i-1].num, inline(steps[i-1].title, nil))
	} else {
		b.WriteString("<a class=\"prev\" rel=\"prev\" href=\"intro.html\"><span class=\"dir\">← previous</span><span class=\"t\">Introduction</span></a>\n")
	}
	if i+1 < len(steps) {
		fmt.Fprintf(&b, "<a class=\"next\" rel=\"next\" href=\"%s.html\"><span class=\"dir\">next →</span><span class=\"t\">%d. %s</span></a>\n", steps[i+1].dir, steps[i+1].num, inline(steps[i+1].title, nil))
	}
	b.WriteString("</nav>\n")
	if i > 0 {
		fmt.Fprintf(&b, `<aside class="legend" aria-label="Legend">
<p class="legend-title">In the files</p>
<ul>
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
			}
			pc := ""
			if f.pseudo {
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
			if !f.pseudo {
				fmt.Fprintf(&b, "<p class=\"path\">walkthrough/sheets/tutorial/%s/%s</p>\n", s.dir, html.EscapeString(f.rel))
			} else {
				b.WriteString("<p class=\"path\">run in a shell, not a file</p>\n")
			}
			b.WriteString(renderFile(f))
			b.WriteString("</div>\n")
		}
		b.WriteString("</div>\n</div>\n")
	}
	b.WriteString("</section>\n")

	// Pane 3: the view.
	if s.view.pane {
		b.WriteString("<section class=\"pane view\" id=\"view\">\n<header class=\"view-head\">\n<p class=\"view-title\"><code>hypercase view</code></p>\n")
		if s.view.page != "" {
			fmt.Fprintf(&b, "<p class=\"view-how\">%s</p>\n<a class=\"open\" href=\"%s\" target=\"_blank\">open in its own tab ↗</a>\n</header>\n", html.EscapeString(s.view.how), s.view.page)
			fmt.Fprintf(&b, "<iframe src=\"%s\" title=\"hypercase view of step %d\"></iframe>\n", s.view.page, s.num)
		} else {
			fmt.Fprintf(&b, "</header>\n<p class=\"view-note\">%s</p>\n", html.EscapeString(s.view.note))
		}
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
		lines = highlightGo(f.text)
	case "txtar":
		lines = renderTxtar(f.text)
	case "shell":
		for _, l := range splitLines(f.text) {
			lines = append(lines, `<span class="prompt">$ </span>`+html.EscapeString(l))
		}
	default:
		for _, l := range splitLines(f.text) {
			c := ""
			if f.written {
				c = ` class="upd"`
			}
			lines = append(lines, fmt.Sprintf("<span%s>%s</span>", c, html.EscapeString(l)))
		}
	}
	var b strings.Builder
	b.WriteString("<pre class=\"code\"><code>")
	for i, l := range lines {
		cls := []string{"ln"}
		if i < len(f.marks) && f.marks[i] != "" {
			cls = append(cls, "m-"+f.marks[i])
		}
		if i < len(f.delAt) && f.delAt[i] {
			cls = append(cls, "m-del")
		}
		fmt.Fprintf(&b, "<span class=\"%s\"><span class=\"no\">%d</span>%s</span>", strings.Join(cls, " "), i+1, l)
	}
	if len(f.delAt) > len(lines) && f.delAt[len(lines)] {
		b.WriteString("<span class=\"ln m-del\"><span class=\"no\"></span></span>")
	}
	b.WriteString("</code></pre>\n")
	return b.String()
}

var txtarHeader = regexp.MustCompile(`^-- (.+) --$`)

// renderTxtar renders an archive's lines, the sections the update writes
// apart from those written by hand: out/, via/ and perturbation/
// sections, a variant's included.
func renderTxtar(text string) []string {
	var out []string
	sec, cls := "", "hand"
	for _, l := range splitLines(text) {
		if m := txtarHeader.FindStringSubmatch(l); m != nil {
			sec = m[1]
			cls = "hand"
			name := sec
			if strings.HasPrefix(name, "variant/") {
				if _, rest, ok := strings.Cut(strings.TrimPrefix(name, "variant/"), "/"); ok {
					name = rest
				}
			}
			for _, p := range []string{"out/", "via/", "perturbation/"} {
				if strings.HasPrefix(name, p) {
					cls = "upd"
				}
			}
			out = append(out, fmt.Sprintf(`<span class="sec-head %s" data-sec="%s">%s</span>`, cls, html.EscapeString(sec), html.EscapeString(l)))
			continue
		}
		data := ""
		if sec != "" {
			data = fmt.Sprintf(` data-sec="%s"`, html.EscapeString(sec))
		}
		if sec == "" {
			out = append(out, fmt.Sprintf(`<span class="comment-text hand">%s</span>`, html.EscapeString(l)))
			continue
		}
		out = append(out, fmt.Sprintf(`<span class="%s"%s>%s</span>`, cls, data, html.EscapeString(l)))
	}
	return out
}

var goKeywords = map[string]bool{}

func init() {
	for _, k := range strings.Fields("break case chan const continue default defer else fallthrough for func go goto if import interface map package range return select struct switch type var") {
		goKeywords[k] = true
	}
}

var goPredeclared = map[string]bool{}

func init() {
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
		parts := strings.Split(text, "\n")
		for i, p := range parts {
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
