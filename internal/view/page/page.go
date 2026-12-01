// Package page renders a view's model as one static HTML page: the model
// embedded as JSON, the files of its cases highlighted, and the script and
// style sheet that render them, inline. The page loads nothing, so it works
// opened from disk and kept as a CI artifact. It reads nothing but the
// model and the highlighting of the model's sections, which Files derives
// from the model: another page or tool can render the same model. The
// highlighting is done here, when the page is written, so the page's
// script only places it.
package page

import (
	_ "embed"
	"encoding/json"
	"fmt"
	"html"
	"io"
	"path"
	"regexp"
	"strings"
	"sync"

	"github.com/alecthomas/chroma/v2"
	chromahtml "github.com/alecthomas/chroma/v2/formatters/html"
	"github.com/alecthomas/chroma/v2/lexers"
	"github.com/alecthomas/chroma/v2/styles"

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

// Write writes the page of a model. The model and the files are JSON with
// every <, > and & escaped, so no text in them can end the element that
// holds it.
func Write(w io.Writer, m *view.Model) error {
	data, err := json.Marshal(m) // escapes <, > and & for HTML
	if err != nil {
		return err
	}
	fs, err := Files(m)
	if err != nil {
		return err
	}
	files, err := json.Marshal(fs)
	if err != nil {
		return err
	}
	title := "hypercase view: " + m.Rev.Name
	if m.Changes != nil {
		title = "hypercase view: " + m.Changes.Base.Name + " to " + m.Rev.Name
	}
	var b strings.Builder
	b.WriteString(`<!doctype html>
<html lang="en">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<title>` + html.EscapeString(title) + `</title>
<style>
` + style + chromaCSS() + `</style>
</head>
<body>
<header id="top"></header>
<div id="controls"></div>
<main id="app">
<section id="matrix-pane" aria-label="Hypercases"><div id="matrix"></div><div id="legend"></div></section>
<aside id="detail-pane" aria-label="A case's files"><div id="detail"></div></aside>
</main>
<div id="pop" popover></div>
<noscript><p>The page renders its model with a script, which this browser doesn't run. hypercase view -json writes the model as JSON.</p></noscript>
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

// Files returns, for each archive, by path, the HTML of each of its
// sections that is a file a case shows, by section name, highlighted:
// each file of a variant's input, under in/, and each file of a cell,
// under out/<column>/ and via/<lift>/, but its outcome and inputs files,
// which hold no output. A section that isn't UTF-8, or that the loader
// dropped, is left out. A file a lexer fails on is an error, naming it.
func Files(m *view.Model) (map[string]map[string]string, error) {
	out := map[string]map[string]string{}
	for _, a := range m.Archives {
		secs := map[string]string{}
		for _, s := range a.Sections {
			if s.Dropped || s.Base64 || !isFile(s.Name) {
				continue
			}
			h, err := Highlight(s.Name, s.Data)
			if err != nil {
				return nil, fmt.Errorf("%s, section %s: %w", a.Path, s.Name, err)
			}
			secs[s.Name] = h
		}
		out[a.Path] = secs
	}
	return out, nil
}

// isFile reports whether a section is a file a case shows.
func isFile(name string) bool {
	rest := name
	for _, kind := range []string{view.HandVariant, view.TransformVariant} {
		if r, ok := strings.CutPrefix(name, kind+"/"); ok {
			_, rest, _ = strings.Cut(r, "/")
		}
	}
	parts := strings.Split(rest, "/")
	switch parts[0] {
	case "in", "via":
		return len(parts) > 1
	case "out":
		return len(parts) > 2 && !(len(parts) == 3 && (parts[2] == "outcome" || parts[2] == "inputs"))
	}
	return false
}

// Highlight returns a file's HTML, highlighted by chroma's lexer for the
// extension of the file's name, or as plain text where chroma has none or
// the name has no extension, with its lines numbered as an inputs file's
// ranges count them: a line ends at a line feed, or at the end of a file
// with none. A carriage return shows as ␍ and a NUL as ␀, each in a span
// of class ControlClass, apart from those glyphs in the file, since a
// lexer could make a carriage return a line feed and the page's HTML
// parser would make it a line break, or drop a NUL. The lexer reads each
// CRLF as a line feed, so a file with CRLF line ends highlights as its
// form with LF ones does. A lexer that errs or panics on the file, or
// whose tokens don't hold the file's text, is an error.
func Highlight(name, data string) (out string, err error) {
	lexer := lexerFor(name)
	defer func() {
		if r := recover(); r != nil {
			err = fmt.Errorf("chroma's %s lexer panicked: %v", lexer.Config().Name, r)
		}
	}()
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
	it, err := chroma.Coalesce(lexer).Tokenise(&chroma.TokeniseOptions{State: "root"}, lexed.String())
	if err != nil {
		return "", fmt.Errorf("chroma's %s lexer: %w", lexer.Config().Name, err)
	}
	toks, err := restore(it.Tokens(), lexed.String(), len(data), crs, cr, nul)
	if err != nil {
		return "", fmt.Errorf("chroma's %s lexer: %w", lexer.Config().Name, err)
	}
	var b strings.Builder
	if err := formatter.Format(&b, styles.Get(lightStyle), chroma.Literator(toks...)); err != nil {
		return "", fmt.Errorf("chroma's %s lexer: %w", lexer.Config().Name, err)
	}
	marks := strings.NewReplacer(cr, `<span class="`+ControlClass+`">␍</span>`, nul, `<span class="`+ControlClass+`">␀</span>`)
	return marks.Replace(b.String()), nil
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
	lexer := lexers.Get("plaintext")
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

// chromaCSS returns the style sheet of highlighted files: the light
// style's rules, and the dark style's under the page's dark theme. Each
// leaves the background of a file to the page.
func chromaCSS() string {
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
			decls := m[2]
			if s := strings.TrimSpace(m[1]); s == ".bg" || s == ".chroma" {
				decls = background.ReplaceAllString(decls, "")
			}
			b.WriteString(strings.Join(sels, ", ") + " {" + decls + "}\n")
		}
	}
	rules(lightStyle, "")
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
