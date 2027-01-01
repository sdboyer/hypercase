// Package page renders a view's model as one static HTML page: the model
// embedded as JSON, the files of its hypercases highlighted, the script and
// style sheet that render them, and hypercase's mark, as its icon and at
// the head of its header, inline.
// The page loads nothing, so it works opened from disk and kept as a CI
// artifact. It reads nothing but the model and the highlighting of the
// model's sections, which Files derives from the model: another page or
// tool can render the same model. The highlighting is done here, when the
// page is written, so the page's script only places it.
package page

import (
	_ "embed"
	"encoding/json"
	"errors"
	"fmt"
	"html"
	"io"
	"math"
	"path"
	"regexp"
	"slices"
	"strings"
	"sync"
	"sync/atomic"
	"time"

	"github.com/alecthomas/chroma/v2"
	chromahtml "github.com/alecthomas/chroma/v2/formatters/html"
	"github.com/alecthomas/chroma/v2/lexers"
	"github.com/alecthomas/chroma/v2/styles"
	"github.com/dlclark/regexp2/v2"

	"github.com/sdboyer/hypercase/archive"
	"github.com/sdboyer/hypercase/internal/brand"
	"github.com/sdboyer/hypercase/internal/view"
)

//go:embed page.css
var style string

//go:embed page.js
var script string

// ModelID is the id of the script element that holds the page's model, as
// JSON, and FilesID that of the one that holds its files, highlighted.
const (
	ModelID = "model"
	FilesID = "files"
)

// The chroma styles of the page's light and dark themes.
const (
	lightStyle = "github"
	darkStyle  = "github-dark"
)

// formatter writes a file as HTML, with a class on each token and a number
// on each line.
var formatter = chromahtml.New(chromahtml.WithClasses(true), chromahtml.WithLineNumbers(true))

// lineFormatter writes a line's tokens as HTML, with a class on each
// token, and nothing around them.
var lineFormatter = chromahtml.New(chromahtml.WithClasses(true), chromahtml.PreventSurroundingPre(true))

// Write writes the page of a model. The model and the files are JSON with
// every <, > and & escaped, so no text in them can end the element that
// holds it.
func Write(w io.Writer, m *view.Model) error { return write(w, m, Bound) }

// write is Write, with each lexer's time bounded by bound.
func write(w io.Writer, m *view.Model, bound time.Duration) error {
	data, err := json.Marshal(m) // escapes <, > and & for HTML
	if err != nil {
		return err
	}
	fs, err := files(m, bound)
	if err != nil {
		return err
	}
	files, err := json.Marshal(fs)
	if err != nil {
		return err
	}
	title := "hypercase view: " + Label(m.Rev)
	if m.Changes != nil {
		title = "hypercase view: " + Label(m.Changes.Base) + " to " + Label(m.Rev)
	}
	var b strings.Builder
	b.WriteString(`<!doctype html>
<html lang="en">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<title>` + html.EscapeString(title) + `</title>
` + brand.IconLink + `
<style>
` + style + CSS() + `</style>
</head>
<body>
<header>` + brand.SVG + `<div id="top"></div></header>
<div id="controls"></div>
<main id="app">
<section id="todo-pane" aria-label="To do"><div id="todo"></div></section>
<section id="matrix-pane" aria-label="Base cases"><div id="matrix"></div><div id="legend"></div></section>
</main>
<dialog id="hypercase" aria-label="A hypercase" tabindex="-1"><div id="hypercase-body"></div></dialog>
<div id="pop" popover></div>
<noscript><p>The page renders its model with a script, which this browser doesn't run. hypercase view --json writes the model as JSON.</p></noscript>
<script type="application/json" id="` + ModelID + `">`)
	b.Write(data)
	b.WriteString(`</script>
<script type="application/json" id="` + FilesID + `">`)
	b.Write(files)
	b.WriteString(`</script>
<script>
` + script + `</script>
</body>
</html>
`)
	_, err = io.WriteString(w, b.String())
	return err
}

// Label names a revision in a page's title: by the name it was given, but
// where that is its commit's hash, or a prefix of it, which says nothing of
// what the revision is: then by its commit's subject, or, for a commit
// with none, the hash's first 12 digits. With no commit, it is the files
// on disk, as the page names them.
func Label(r view.Rev) string {
	if r.Commit == "" {
		return "the files on disk"
	}
	if !isHash(r.Name, r.Commit) {
		return r.Name
	}
	if r.Subject != "" {
		return r.Subject
	}
	return r.Commit[:min(12, len(r.Commit))]
}

// isHash reports whether a revision's name is its commit's hash, or a
// prefix of it, in hexadecimal digits of either case.
func isHash(name, commit string) bool {
	if name == "" || !strings.HasPrefix(commit, strings.ToLower(name)) {
		return false
	}
	return strings.Trim(strings.ToLower(name), "0123456789abcdef") == ""
}

// Files returns, for each archive, by path, each of its sections that is a
// file a hypercase shows, by section name, as HTML: each file of a variant's
// input, under in/, and each file of a hypercase, under out/<test>/<lang>/ and
// via/<morphism>/<lang>/, but its outcome and inputs files, which hold no
// output.
// A section that isn't UTF-8, or that the loader dropped, is left out. An
// inputs file a hypercase lists among its files, one beside a hypercase the run
// doesn't run, is a file the run fails, which a hypercase shows though the
// loader drops its maps. It fails where a file's lexer takes longer than
// Bound, naming the file's archive.
func Files(m *view.Model) (map[string]map[string]File, error) { return files(m, Bound) }

// files is Files, with each lexer's time bounded by bound.
func files(m *view.Model, bound time.Duration) (map[string]map[string]File, error) {
	listed := map[string]map[string]bool{}
	for _, c := range m.Corpora {
		for _, r := range c.Rows {
			for _, hc := range r.Hypercases {
				if slices.Contains(hc.Files, inputs) {
					if listed[r.Archive] == nil {
						listed[r.Archive] = map[string]bool{}
					}
					listed[r.Archive][r.ID.Input().Out(hc.TestID, inputs).String()] = true
				}
			}
		}
	}
	out := map[string]map[string]File{}
	for _, a := range m.Archives {
		secs := map[string]File{}
		for _, s := range a.Sections {
			if s.Base64 || !listed[a.Path][s.Name] && (s.Dropped || !isFile(s.Name)) {
				continue
			}
			f, err := highlight(s.Name, s.Data, bound)
			if err != nil {
				return nil, fmt.Errorf("%s: %w", a.Path, err)
			}
			secs[s.Name] = f
		}
		out[a.Path] = secs
	}
	return out, nil
}

// inputs is the name of a hypercase's inputs file.
const inputs = "inputs"

// isFile reports whether a section is a file a hypercase shows: an input's, a
// product's, or a hypercase's but its outcome and its inputs file.
func isFile(name string) bool {
	m, err := archive.ParseMember(name)
	if err != nil {
		return false
	}
	switch m.Top() {
	case archive.In, archive.Via:
		return true
	case archive.Out:
		return m.Path() != archive.OutcomeFile && m.Path() != inputs
	}
	return false
}

// TokenBudget is how many tokens a lexer may give for each byte of a
// file, and for an empty file, before the file shows as plain text. A
// token holds at least one byte of the file, but for the few empty ones a
// lexer gives as it changes state, so a lexer past the budget is one that
// never ends, as chroma's Jungle and JSONata lexers do on some ordinary
// text, giving empty tokens without end. It counts tokens, not time, so
// whether a file highlights doesn't depend on the machine. The files of
// hypercase's own corpora, the walkthrough's and the self-tests', give at
// most one token for each byte and one more.
var TokenBudget = 4

// Bound is how long highlighting one file may take, from its lexer's start
// to its HTML, before Highlight, and so the page, fails. A file of a
// project's archives takes a few milliseconds, and a lexer that gives
// tokens without end is stopped by TokenBudget, so a lexer past Bound is
// one stuck within one call, which nothing else stops. The page has no
// file whose highlighting depends on the clock: past Bound it isn't
// written.
const Bound = 10 * time.Second

// NoMatchTimeouts turns off the match timeouts of the regular expressions
// chroma's lexers match with, for the whole process. chroma gives each of
// a lexer's rules a timeout of 250ms, past which the rule doesn't match,
// so a file's tokens, and its page's bytes, would depend on how fast the
// machine is. Without them, a lexer that never ends is stopped by
// TokenBudget, or, stuck within one call, fails at Bound. It changes every
// regular expression of the regexp2 package the process matches, so a
// command calls it before it highlights anything, and no import of this
// package does. It sets regexp2's clock to tick once in about 146 years,
// past every deadline a match sets, which a period of the largest
// duration would overflow.
func NoMatchTimeouts() { regexp2.SetTimeoutCheckPeriod(math.MaxInt64 / 2) }

// A File is one file of a page, as HTML.
type File struct {
	HTML string `json:"html"`
	// Plain is why the file shows as plain text though chroma has a lexer
	// for its name: the lexer erred, gave tokens that don't hold the file's
	// text or more than TokenBudget allows, or panicked. It is ""
	// for a file its lexer highlights, and for a plain-text file: one of
	// chroma's plaintext lexer, such as a .txt file, or one chroma has no
	// lexer for, which no lexer reads.
	Plain string `json:"plain,omitempty"`
}

// Highlight returns a file's HTML, highlighted by chroma's lexer for the
// extension of the file's name, or as plain text, with no bound, where
// that lexer is chroma's plaintext lexer, chroma has none, or the name has
// no extension, with its lines numbered as an inputs file's
// ranges count them: a line ends at a line feed, or at the end of a file
// with none. A carriage return shows as ␍ and a NUL as ␀, each in a span
// of class ControlClass, apart from those glyphs in the file, since a
// lexer could make a carriage return a line feed and the page's HTML
// parser would make it a line break, or drop a NUL. The lexer reads each
// CRLF as a line feed, so a file with CRLF line ends highlights as its
// form with LF ones does. Where the lexer errs on the file, gives tokens
// that don't hold the file's text or more than TokenBudget allows, or
// panics, the file shows as plain text, and File.Plain says why. Where it
// takes longer than Bound, Highlight fails.
func Highlight(name, data string) (File, error) { return highlight(name, data, Bound) }

// highlight is Highlight, with a lexer's time bounded by bound, or by
// nothing where bound is 0.
func highlight(name, data string, bound time.Duration) (File, error) {
	return highlightAs(name, data, bound, asFile)
}

// Lines is Highlight, with the file's HTML as its lines, for a page that
// numbers and wraps each line itself: each line's tokens, highlighted and
// marked as Highlight's file shows them, in spans of chroma's classes,
// without the line's number, its line feed or anything around them. The
// lines are those Highlight numbers, none for an empty file. plain is
// File.Plain: why the lines are plain text, though chroma has a lexer for
// the file's name. CSS colors the tokens, in a line under an element of
// class chroma. Past Bound it fails, as Highlight does.
func Lines(name, data string) (lines []string, plain string, err error) {
	return linesOf(name, data, Bound)
}

// linesOf is Lines, with a lexer's time bounded by bound, or by nothing
// where bound is 0.
func linesOf(name, data string, bound time.Duration) ([]string, string, error) {
	f, err := highlightAs(name, data, bound, asLines)
	if err != nil || f.HTML == "" {
		return nil, f.Plain, err
	}
	return strings.Split(strings.TrimSuffix(f.HTML, "\n"), "\n"), f.Plain, nil
}

// asFile writes a file's tokens as Highlight's HTML.
func asFile(w io.Writer, toks []chroma.Token) error {
	return formatter.Format(w, styles.Get(lightStyle), chroma.Literator(toks...))
}

// asLines writes a file's tokens as Lines' HTML: each line's tokens, but
// for its line feed, then a line feed. A line's tokens have no other line
// feed, so the HTML has none but those.
func asLines(w io.Writer, toks []chroma.Token) error {
	for _, line := range chroma.SplitTokensIntoLines(toks) {
		last := &line[len(line)-1]
		if last.Value = strings.TrimSuffix(last.Value, "\n"); last.Value == "" {
			line = line[:len(line)-1]
		}
		if err := lineFormatter.Format(w, styles.Get(lightStyle), chroma.Literator(line...)); err != nil {
			return err
		}
		if _, err := io.WriteString(w, "\n"); err != nil {
			return err
		}
	}
	return nil
}

// highlightAs is highlight, with the tokens written as HTML by format.
func highlightAs(name, data string, bound time.Duration, format func(io.Writer, []chroma.Token) error) (File, error) {
	lexer := lexerFor(name)
	// The lexer reads the file with each CRLF's carriage return taken out,
	// and each other carriage return and each NUL replaced by a rune the
	// file doesn't hold, before it runs, as a lexer of embedded languages
	// tokenises with options of its own. The formatted file's marks then
	// replace those runes.
	crRune := unused(data, 0xE000)
	cr, nul := string(crRune), string(unused(data, crRune+1))
	var lexed strings.Builder
	var crs []int // where in lexed each CRLF's line feed is
	for i := 0; i < len(data); i++ {
		switch c := data[i]; {
		case c == '\r' && i+1 < len(data) && data[i+1] == '\n':
			crs = append(crs, lexed.Len())
		case c == '\r':
			lexed.WriteString(cr)
		case c == 0:
			lexed.WriteString(nul)
		default:
			lexed.WriteByte(c)
		}
	}
	text := lexed.String()
	// render formats tokens of the text read as the file's HTML.
	render := func(toks []chroma.Token) (string, error) {
		toks, err := restore(toks, text, len(data), crs, cr, nul)
		if err != nil {
			return "", err
		}
		var b strings.Builder
		if err := format(&b, toks); err != nil {
			return "", err
		}
		marks := strings.NewReplacer(cr, `<span class="`+ControlClass+`">␍</span>`, nul, `<span class="`+ControlClass+`">␀</span>`)
		return marks.Replace(b.String()), nil
	}
	// plain is the file as plain text. The text as one token of plain text
	// holds the file's text, and the formatter, which writes no style
	// sheet, fails only where its writer does, which a strings.Builder
	// doesn't.
	plain := func() string {
		h, err := render([]chroma.Token{{Type: chroma.Text, Value: text}})
		if err != nil {
			panic("page: a file as plain text: " + err.Error())
		}
		return h
	}
	if lexer == plaintext {
		return File{HTML: plain()}, nil
	}
	var late <-chan time.Time // nil, so never ready, where there is no bound
	if bound != 0 {
		timer := time.NewTimer(bound)
		defer timer.Stop()
		late = timer.C
	}
	h, err := run(lexer, text, TokenBudget*(len(text)+1), late, render)
	if errors.Is(err, errLate) {
		return File{}, fmt.Errorf("highlighting %s with chroma's %s lexer took longer than %v", name, lexer.Config().Name, bound)
	}
	if err != nil {
		return File{HTML: plain(), Plain: err.Error()}, nil
	}
	return File{HTML: h}, nil
}

// errLate is run's error where late comes before render's HTML.
var errLate = errors.New("late")

// plaintext is the lexer for a file chroma has no other lexer for.
var plaintext = lexers.Get("plaintext")

// run returns what render makes of a lexer's tokens of a text, or why
// there is none: the lexer erred, gave more than budget tokens, render
// failed on its tokens, the two panicked, or late gave a value first, for
// which the error is errLate. They run on a goroutine of their own, which
// a lexer still running is left on: its iterator gives no more tokens, so
// the goroutine ends at the lexer's next token. A lexer that never
// returns from one call, as one that loops within a token or within its
// Tokenise does, keeps the goroutine, and whatever work it does, until
// the command exits.
func run(lexer chroma.Lexer, text string, budget int, late <-chan time.Time, render func([]chroma.Token) (string, error)) (string, error) {
	// The lexer's name is read only for why there is no HTML, as reading a
	// lexer's configuration is what choosing one does for each lexer.
	name := func() string { return lexer.Config().Name }
	type result struct {
		html string
		err  error
	}
	done := make(chan result, 1) // so a goroutine past the bound sends to no one, and ends
	var stop, over atomic.Bool
	go func() {
		defer func() {
			if r := recover(); r != nil {
				done <- result{err: fmt.Errorf("highlighting with chroma's %s lexer panicked: %v", name(), r)}
			}
		}()
		it, err := chroma.Coalesce(stopping{Lexer: lexer, stop: &stop, budget: budget, over: &over}).Tokenise(&chroma.TokeniseOptions{State: "root"}, text)
		if err != nil {
			done <- result{err: fmt.Errorf("chroma's %s lexer: %w", name(), err)}
			return
		}
		toks := it.Tokens()
		if over.Load() {
			done <- result{err: fmt.Errorf("chroma's %s lexer gave more than %d tokens for the file's %d bytes, %d for each byte and %d more", name(), budget, len(text), TokenBudget, TokenBudget)}
			return
		}
		h, err := render(toks)
		if err != nil {
			err = fmt.Errorf("chroma's %s lexer: %w", name(), err)
		}
		done <- result{h, err}
	}()
	select {
	case r := <-done:
		return r.html, r.err
	case <-late:
		stop.Store(true)
		return "", errLate
	}
}

// A stopping lexer is a lexer whose iterator ends once stop is set, or
// once it has given budget tokens, past which it sets over.
type stopping struct {
	chroma.Lexer
	stop   *atomic.Bool
	budget int
	over   *atomic.Bool
}

func (l stopping) Tokenise(options *chroma.TokeniseOptions, text string) (chroma.Iterator, error) {
	it, err := l.Lexer.Tokenise(options, text)
	if err != nil {
		return nil, err
	}
	n := 0
	return func() chroma.Token {
		if l.stop.Load() || l.over.Load() {
			return chroma.EOF
		}
		t := it()
		if t == chroma.EOF {
			return t
		}
		if n++; n > l.budget {
			l.over.Store(true)
			return chroma.EOF
		}
		return t
	}, nil
}

// restore returns a lexer's tokens of the text it read as the file holds
// them: with each CRLF's carriage return put back before its line feed,
// as the rune cr, and with each of the runes that stand for a carriage
// return or a NUL in a token of plain text of its own, so no class of the
// lexer's lands on one. A lexer of embedded languages can add a line feed
// to the end of an embedded block, which the text doesn't hold, and
// restore drops it. Tokens whose text is otherwise not the text read are
// an error, which names where in the file, of n bytes, they differ.
func restore(toks []chroma.Token, text string, n int, crs []int, cr, nul string) ([]chroma.Token, error) {
	var out []chroma.Token
	i, at := 0, 0 // where in text, and in the file, the tokens have reached
	for _, t := range toks {
		var piece strings.Builder
		flush := func() {
			if piece.Len() > 0 {
				out = append(out, chroma.Token{Type: t.Type, Value: piece.String()})
				piece.Reset()
			}
		}
		plain := func(s string) {
			flush()
			out = append(out, chroma.Token{Type: chroma.Text, Value: s})
		}
		for j := 0; j < len(t.Value); {
			v := t.Value[j:]
			switch {
			case i < len(text) && strings.HasPrefix(v, cr) && strings.HasPrefix(text[i:], cr):
				plain(cr)
				i, j, at = i+len(cr), j+len(cr), at+1
			case i < len(text) && strings.HasPrefix(v, nul) && strings.HasPrefix(text[i:], nul):
				plain(nul)
				i, j, at = i+len(nul), j+len(nul), at+1
			case i < len(text) && v[0] != '\n' && (strings.HasPrefix(text[i:], cr) || strings.HasPrefix(text[i:], nul)):
				// Tokens that hold part of a stand-in differ from the file
				// at its carriage return or NUL.
				return nil, fmt.Errorf("its tokens differ from the file at byte %d", at)
			case i < len(text) && v[0] == text[i]:
				if len(crs) > 0 && crs[0] == i {
					plain(cr)
					crs = crs[1:]
					at++
				}
				piece.WriteByte(v[0])
				i, j, at = i+1, j+1, at+1
			case v[0] == '\n':
				j++
			default:
				return nil, fmt.Errorf("its tokens differ from the file at byte %d", at)
			}
		}
		flush()
	}
	if i != len(text) {
		return nil, fmt.Errorf("its tokens end at byte %d of the file's %d", at, n)
	}
	return out, nil
}

// lexerOf holds the lexer for each extension a file's name has had, as
// choosing one scans every lexer's patterns.
var lexerOf sync.Map

// lexerFor returns chroma's lexer for the extension of a file's name, or
// its plain text lexer where chroma has none or the name has no
// extension.
func lexerFor(name string) chroma.Lexer {
	ext := path.Ext(name)
	if l, ok := lexerOf.Load(ext); ok {
		return l.(chroma.Lexer)
	}
	lexer := plaintext
	if ext != "" {
		if l := lexers.Match("file" + ext); l != nil {
			lexer = l
		}
	}
	lexerOf.Store(ext, lexer)
	return lexer
}

// unused returns the first rune from one on that a file doesn't hold.
func unused(data string, from rune) rune {
	r := from
	for strings.ContainsRune(data, r) {
		r++
	}
	return r
}

// ControlClass is the class of the span that shows a carriage return or a
// NUL in a highlighted file.
const ControlClass = "ctl"

// rule matches a rule of chroma's style sheet: its selectors, then its
// declarations.
var rule = regexp.MustCompile(`(?m)^(?:/\*[^*]*\*/ )?([^{]+)\{([^}]*)\}$`)

// background matches a declaration of a background color.
var background = regexp.MustCompile(`background-color:[^;]*;?`)

// CSS returns the style sheet of highlighted files: the light style's
// rules, and the dark style's under the page's dark theme. Each leaves the
// background of a file, and of each token, to the page, but for a diff's
// inserted and deleted lines. A carriage return's or a NUL's mark is in
// the page's muted color, var(--muted), in either theme.
func CSS() string {
	var b strings.Builder
	rules := func(name, prefix string) {
		var css strings.Builder
		if err := formatter.WriteCSS(&css, styles.Get(name)); err != nil {
			panic(err) // a registered style always writes
		}
		for _, m := range rule.FindAllStringSubmatch(css.String(), -1) {
			sels := strings.Split(strings.TrimSpace(m[1]), ",")
			for i, s := range sels {
				sels[i] = prefix + strings.TrimSpace(s)
			}
			// A background shades a delta, and nothing else on the page, so
			// only the tokens of a diff's inserted and deleted lines keep
			// theirs.
			decls := m[2]
			if s := strings.TrimSpace(m[1]); !strings.HasSuffix(s, " .gi") && !strings.HasSuffix(s, " .gd") {
				decls = background.ReplaceAllString(decls, "")
			}
			b.WriteString(strings.Join(sels, ", ") + " {" + decls + "}\n")
		}
	}
	rules(lightStyle, "")
	b.WriteString(".chroma span." + ControlClass + " { color: var(--muted) !important; }\n")
	// The dark style leaves some tokens to the text's color and
	// background, where the light style's rules would color them for a
	// light background, so the dark theme first takes every token back to
	// the text's.
	b.WriteString("@media (prefers-color-scheme: dark) {\n")
	b.WriteString(`:root:not([data-theme="light"]) .chroma span { color: inherit; background: none; font-weight: inherit; font-style: inherit; }` + "\n")
	rules(darkStyle, `:root:not([data-theme="light"]) `)
	b.WriteString("}\n")
	return b.String()
}
