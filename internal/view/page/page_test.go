package page

import (
	"encoding/json"
	"errors"
	"fmt"
	"html"
	"io/fs"
	"math"
	"os"
	"path"
	"reflect"
	"regexp"
	"slices"
	"strconv"
	"strings"
	"sync/atomic"
	"testing"
	"testing/fstest"
	"time"

	"github.com/alecthomas/chroma/v2"
	"github.com/alecthomas/chroma/v2/lexers"
	"golang.org/x/tools/txtar"

	"github.com/sdboyer/hypercase/archive"
	"github.com/sdboyer/hypercase/internal/lang"
	"github.com/sdboyer/hypercase/internal/view"
)

// TestMain turns off the match timeouts of chroma's lexers, as hypercase
// view's main does, so no test reads a highlighting that depends on the
// clock.
func TestMain(m *testing.M) {
	NoMatchTimeouts()
	os.Exit(m.Run())
}

// highlighted returns a file's HTML as Highlight does, and, where it shows
// the file as plain text for its lexer's failing, or fails, why, as an
// error. Its lexer's time has no bound, as a lexer that ends can take any
// time on a loaded machine, and what a test sees mustn't depend on it;
// TestHighlightBound tests the bound. A lexer stuck within one call holds
// its test until go test's timeout, which names the tests still running.
func highlighted(name, data string) (string, error) {
	f, err := highlight(name, data, 0)
	if err != nil {
		return "", err
	}
	if f.Plain != "" {
		return f.HTML, errors.New(f.Plain)
	}
	return f.HTML, nil
}

// TestHighlight: a file is highlighted by the lexer for its name's
// extension, and is plain text where the name has no extension or chroma
// has no lexer for it; every file's lines are numbered, and its text is
// escaped.
func TestHighlight(t *testing.T) {
	for _, tt := range []struct {
		name, data string
		token      string // a token's span, which only a lexer for the file's language gives
	}{
		{"out/format/go/sheet.go", "package sheet\n", `<span class="kn">package</span>`},
		{"in/sheet/schema.cue", "package sheet\n\nA1: 1\n", `<span class="k">package</span>`},
		{"out/calc/go/values.json", "{\"A1\": 1}\n", `<span class="nt">&#34;A1&#34;</span>`},
		{"in/sheet/style.yaml", "A1: bold\n", `<span class="nt">A1</span>`},
	} {
		got, err := highlighted(tt.name, tt.data)
		if err != nil {
			t.Fatalf("%s: %v", tt.name, err)
		}
		if !strings.Contains(got, tt.token) {
			t.Errorf("%s isn't highlighted as its extension says, with %s:\n%s", tt.name, tt.token, got)
		}
		if !strings.Contains(got, `<span class="ln">1</span>`) {
			t.Errorf("%s's lines aren't numbered:\n%s", tt.name, got)
		}
	}
	for _, name := range []string{"in/sheet/A1", "out/calc/go/stdout.zzz", "out/calc/go/error.txt"} {
		got, err := highlighted(name, "package <x> & y: 1\n")
		if err != nil {
			t.Fatalf("%s: %v", name, err)
		}
		for _, m := range regexp.MustCompile(`class="([^"]*)"`).FindAllStringSubmatch(got, -1) {
			if !slices.Contains([]string{"chroma", "line", "ln", "cl"}, m[1]) {
				t.Errorf("%s has a token of class %s, where it should be plain text:\n%s", name, m[1], got)
			}
		}
		if !strings.Contains(got, "package &lt;x&gt; &amp; y: 1") {
			t.Errorf("%s's text isn't escaped as plain text:\n%s", name, got)
		}
	}
}

// TestLines: a file's lines are the lines Highlight numbers, none for an
// empty file, each without a line feed, and they show the text Highlight's
// file shows, each byte but a line feed in spans of the same classes: a
// token across lines, as a block comment or a raw string is, has its class
// on its part of each line, and a carriage return or a NUL shows as its
// mark.
func TestLines(t *testing.T) {
	for _, tt := range []struct{ name, data string }{
		{"out/format/go/sheet.go", "package sheet\n\n/* a\nb */\nvar s = `x\ny`\n"},
		{"in/sheet/schema.cue", "package sheet\n\nA1: 1\n"},
		{"out/calc/go/values.json", "{\"A1\": 1}"},
		{"in/sheet/style.yaml", "A1: bold\r\nB1: <i>\r\n"},
		{"in/csv/sheet.csv", "4,6,=A1+B1\n\"tea, green\",2\n"},
		{"out/format/go/nul.go", "package x\x00\n// a\rb\n"},
		{"in/sheet/A1", "a <b> & c\n\n"},
		{"in/sheet/B1", "\n"},
	} {
		f, err := highlighted(tt.name, tt.data)
		if err != nil {
			t.Fatalf("%s: %v", tt.name, err)
		}
		lines, plain, err := linesOf(tt.name, tt.data, 0)
		if err != nil || plain != "" {
			t.Fatalf("%s: %v, %s", tt.name, err, plain)
		}
		n := strings.Count(tt.data, "\n")
		if !strings.HasSuffix(tt.data, "\n") {
			n++
		}
		if len(lines) != n {
			t.Errorf("%s has %d lines, want %d: %q", tt.name, len(lines), n, lines)
		}
		for i, l := range lines {
			if strings.Contains(l, "\n") {
				t.Errorf("%s's line %d has a line feed: %q", tt.name, i+1, l)
			}
		}
		joined := strings.Join(lines, "\n")
		if strings.HasSuffix(tt.data, "\n") {
			joined += "\n"
		}
		got, gotClasses := shown(joined)
		want, wantClasses := shown(f)
		if got != want {
			t.Errorf("%s's lines show %q, and Highlight's file %q", tt.name, got, want)
			continue
		}
		for i := range got {
			if got[i] != '\n' && gotClasses[i] != wantClasses[i] {
				t.Errorf("%s's lines put byte %d, of %q, in a span of class %q, and Highlight's file in one of %q", tt.name, i, got, gotClasses[i], wantClasses[i])
				break
			}
		}
	}
	if lines, plain, err := linesOf("out/format/go/empty.go", "", 0); lines != nil || plain != "" || err != nil {
		t.Errorf("an empty file: %q, %q, %v, want no lines", lines, plain, err)
	}
}

// TestHighlightCR: a file's lines are numbered by its line feeds, as an
// inputs file's ranges count them, so a carriage return, alone or before a
// line feed, starts no line, and shows as ␍, in its own span and in no
// error token, since it is none.
func TestHighlightCR(t *testing.T) {
	for name, data := range map[string]string{
		// A file of its lexer's own language, and two whose lexers hand
		// part of the file to another's: a code fence, a script block.
		"in/sheet/x.csv":          "a,b\r\nc\rd\n",
		"out/calc/go/values.json": "{\"A1\": 1,\r\n \"B1\": 2}\r\n",
		"in/doc/README.md":        "# T\n\n```go\npackage x\rvar y = 1\r\n```\nafter\n",
		"in/ui/App.svelte":        "<script lang=\"ts\">\r\nlet a = 1;\r</script>\n",
		"out/format/go/sheet.go":  "package sheet\r\n\r\n",
	} {
		got, err := highlighted(name, data)
		if err != nil {
			t.Fatal(err)
		}
		if n, want := strings.Count(got, `<span class="ln">`), strings.Count(data, "\n"); n != want {
			t.Errorf("%s: %d numbered lines, want %d:\n%s", name, n, want, got)
		}
		if n, want := strings.Count(got, `<span class="`+ControlClass+`">␍</span>`), strings.Count(data, "\r"); strings.Contains(got, "\r") || n != want {
			t.Errorf("%s: %d carriage returns show as ␍ in their own span, want %d:\n%q", name, n, want, got)
		}
		if strings.Contains(got, `<span class="err"><span class="`+ControlClass+`">`) {
			t.Errorf("%s: a carriage return shows as an error token:\n%q", name, got)
		}
	}
}

// TestHighlightCRLF: a file with CRLF line ends highlights as its form
// with LF ones does, each of its carriage returns shown as ␍ before its
// line feed, in files whose lexers stumble on a character they don't
// expect and those that hand part of a file to another lexer.
func TestHighlightCRLF(t *testing.T) {
	for name, lf := range map[string]string{
		"in/app.properties":   "key=value\nempty\n",
		"in/a.scss":           "$w: 1px;\n.a {\n  width: $w;\n}\n",
		"in/README.md":        "# T\n\n```go\npackage x\n```\nafter\n",
		"in/a.json":           "{\"a\": 1}x\n",
		"in/CMakeLists.cmake": "project(x)\nadd_executable(x a.c)\n",
		"in/ui/App.svelte":    "<script lang=\"ts\">\n// c\nlet a = 1;\n</script>\n<p>{a}</p>\n",
		"in/x.csv":            "a,b\nc,d\n",
	} {
		lfHTML, err := highlighted(name, lf)
		if err != nil {
			t.Fatal(err)
		}
		crlfHTML, err := highlighted(name, strings.ReplaceAll(lf, "\n", "\r\n"))
		if err != nil {
			t.Fatal(err)
		}
		lfText, lfClasses := shown(lfHTML)
		crlfText, crlfClasses := shown(crlfHTML)
		if crlfText != strings.ReplaceAll(lf, "\n", "␍\n") {
			t.Errorf("%s with CRLF line ends shows %q, want each carriage return as ␍ before its line feed", name, crlfText)
			continue
		}
		var classes []string
		for _, c := range crlfClasses {
			if c != ControlClass {
				classes = append(classes, c)
			}
		}
		if n := len(crlfClasses) - len(classes); n != len("␍")*strings.Count(lf, "\n") {
			t.Errorf("%s: %d bytes in spans of class %s, want each ␍'s", name, n, ControlClass)
		}
		if lfText != strings.ReplaceAll(crlfText, "␍", "") || !slices.Equal(classes, lfClasses) {
			t.Errorf("%s highlights with CRLF line ends unlike with LF ones:\n%q\n%q", name, crlfHTML, lfHTML)
		}
	}
}

// TestHighlightEmbedded: a lexer that hands an embedded block to another
// lexer can add a line feed to its end, which the file doesn't hold; the
// file shows as it is, with its own lines.
func TestHighlightEmbedded(t *testing.T) {
	const data = "<script lang=\"ts\">let n = 1; // count</script>\n<p>{n}</p>\n"
	got, err := highlighted("in/ui/App.svelte", data)
	if err != nil {
		t.Fatal(err)
	}
	if text, _ := shown(got); text != data || strings.Count(got, `<span class="ln">`) != 2 {
		t.Errorf("the file shows as %q, in %d lines, want %q, in 2:\n%s", text, strings.Count(got, `<span class="ln">`), data, got)
	}
}

// shown returns the text a highlighted file shows, less its line numbers,
// and the classes of the spans each byte of it is in, but a line's.
func shown(h string) (string, []string) {
	var text strings.Builder
	var classes, stack []string
	class := regexp.MustCompile(`class="([^"]*)"`)
	for h != "" {
		switch {
		case strings.HasPrefix(h, "<span"):
			end := strings.IndexByte(h, '>')
			cls := ""
			if m := class.FindStringSubmatch(h[:end]); m != nil {
				cls = m[1]
			}
			stack = append(stack, cls)
			h = h[end+1:]
		case strings.HasPrefix(h, "</span>"):
			stack = stack[:len(stack)-1]
			h = h[len("</span>"):]
		case strings.HasPrefix(h, "<"):
			h = h[strings.IndexByte(h, '>')+1:]
		default:
			n := strings.IndexByte(h, '<')
			if n < 0 {
				n = len(h)
			}
			s := html.UnescapeString(h[:n])
			h = h[n:]
			if slices.Contains(stack, "ln") {
				continue
			}
			var spans []string
			for _, c := range stack {
				if c != "line" && c != "cl" {
					spans = append(spans, c)
				}
			}
			cls := strings.Join(spans, " ")
			text.WriteString(s)
			for range len(s) {
				classes = append(classes, cls)
			}
		}
	}
	return text.String(), classes
}

// TestHighlightGlyphs: a file that holds the glyphs ␍ and ␀ shows them as
// text, apart from a carriage return and a NUL, and from the runes that
// stand in for them while the lexer runs.
func TestHighlightGlyphs(t *testing.T) {
	glyphs, err := highlighted("in/a.txt", "press ␍ or ␀ \ue000\ue001\n")
	if err != nil {
		t.Fatal(err)
	}
	bytes, err := highlighted("in/a.txt", "press \r or \x00 \ue000\ue001\n")
	if err != nil {
		t.Fatal(err)
	}
	if strings.Contains(glyphs, `class="`+ControlClass+`"`) || !strings.Contains(glyphs, "press ␍ or ␀ \ue000\ue001") {
		t.Errorf("the glyphs show as control characters:\n%q", glyphs)
	}
	if strings.Count(bytes, `class="`+ControlClass+`"`) != 2 || !strings.Contains(bytes, "\ue000\ue001") {
		t.Errorf("a carriage return and a NUL don't each show marked, apart from the runes the file holds:\n%q", bytes)
	}
}

// TestHighlightNUL: a NUL, which the page's HTML parser would drop, shows
// as ␀ in its own span, in no token of the lexer's, though a lexer can
// take it for an error.
func TestHighlightNUL(t *testing.T) {
	for name, data := range map[string]string{
		"in/csv/loop.csv":         "=B1\x00,=A1\n",
		"out/calc/go/values.json": "{\"A1\": 1}\x00\n",
	} {
		got, err := highlighted(name, data)
		if err != nil {
			t.Fatal(err)
		}
		text, classes := shown(got)
		i := strings.Index(text, "␀")
		if strings.Contains(got, "\x00") || i < 0 || classes[i] != ControlClass {
			t.Errorf("%s: the NUL doesn't show as ␀ in its own span alone:\n%q", name, got)
		}
	}
}

// A countLexer counts the reads of its configuration, which choosing a
// lexer for a file's name makes.
type countLexer struct{}

var countReads atomic.Int64

func (countLexer) Config() *chroma.Config {
	countReads.Add(1)
	return &chroma.Config{Name: "count", Filenames: []string{"*.hccount"}}
}
func (countLexer) Tokenise(_ *chroma.TokeniseOptions, text string) (chroma.Iterator, error) {
	return chroma.Literator(chroma.Token{Type: chroma.Text, Value: text}), nil
}
func (l countLexer) SetRegistry(*chroma.LexerRegistry) chroma.Lexer { return l }
func (l countLexer) SetAnalyser(func(string) float32) chroma.Lexer  { return l }
func (countLexer) AnalyseText(string) float32                       { return 0 }

var _ = lexers.Register(countLexer{})

// TestHighlightLexerOnce: the lexer for an extension is chosen once, as
// choosing one reads every lexer's configuration.
func TestHighlightLexerOnce(t *testing.T) {
	if _, err := highlighted("in/a.hccount", "a\n"); err != nil {
		t.Fatal(err)
	}
	before := countReads.Load()
	if _, err := highlighted("in/b.hccount", "b\n"); err != nil {
		t.Fatal(err)
	}
	if n := countReads.Load() - before; n != 0 {
		t.Errorf("a second file of the extension read the lexers' configurations %d times, want none", n)
	}
}

// A badLexer fails on every file of its extension: by panicking, by
// returning an error, or by returning tokens that leave out the file's
// first byte, that add one before it, or that change its last.
type badLexer struct {
	ext, fails string
}

func (l badLexer) Config() *chroma.Config {
	return &chroma.Config{Name: "bad" + l.ext, Filenames: []string{"*." + l.ext}}
}

func (l badLexer) Tokenise(_ *chroma.TokeniseOptions, text string) (chroma.Iterator, error) {
	switch l.fails {
	case "panic":
		panic("a lexer's bug")
	case "drop":
		return chroma.Literator(chroma.Token{Type: chroma.Text, Value: text[1:]}), nil
	case "add":
		return chroma.Literator(chroma.Token{Type: chroma.Text, Value: "x" + text}), nil
	case "swap":
		return chroma.Literator(chroma.Token{Type: chroma.Text, Value: text[:len(text)-1] + "y"}), nil
	}
	return nil, errors.New("a lexer's error")
}
func (l badLexer) SetRegistry(*chroma.LexerRegistry) chroma.Lexer { return l }
func (l badLexer) SetAnalyser(func(string) float32) chroma.Lexer  { return l }
func (badLexer) AnalyseText(string) float32                       { return 0 }

var _ = []chroma.Lexer{
	lexers.Register(badLexer{"hcpanic", "panic"}), lexers.Register(badLexer{"hcerror", "error"}),
	lexers.Register(badLexer{"hcdrop", "drop"}), lexers.Register(badLexer{"hcadd", "add"}), lexers.Register(badLexer{"hcswap", "swap"}),
}

// A hangLexer never ends on a file of its extension: its iterator never
// returns from its first call, and the goroutine it runs on is left
// blocked until the tests end.
type hangLexer struct{}

func (hangLexer) Config() *chroma.Config {
	return &chroma.Config{Name: "hang", Filenames: []string{"*.hchang"}}
}
func (hangLexer) Tokenise(*chroma.TokeniseOptions, string) (chroma.Iterator, error) {
	return func() chroma.Token { select {} }, nil
}
func (l hangLexer) SetRegistry(*chroma.LexerRegistry) chroma.Lexer { return l }
func (l hangLexer) SetAnalyser(func(string) float32) chroma.Lexer  { return l }
func (hangLexer) AnalyseText(string) float32                       { return 0 }

var _ = lexers.Register(hangLexer{})

// A stuckLexer's iterator, in its first call, closes entered and waits on
// release; it gives a token from each of its first four calls and then
// ends, counting its calls.
type stuckLexer struct {
	entered, release chan struct{}
	calls            *atomic.Int32
}

func (stuckLexer) Config() *chroma.Config { return &chroma.Config{Name: "stuck"} }
func (l stuckLexer) Tokenise(*chroma.TokeniseOptions, string) (chroma.Iterator, error) {
	return func() chroma.Token {
		switch n := l.calls.Add(1); {
		case n == 1:
			close(l.entered)
			<-l.release
		case n > 4:
			return chroma.EOF
		}
		return chroma.Token{Type: chroma.Text, Value: "a"}
	}, nil
}
func (l stuckLexer) SetRegistry(*chroma.LexerRegistry) chroma.Lexer { return l }
func (l stuckLexer) SetAnalyser(func(string) float32) chroma.Lexer  { return l }
func (stuckLexer) AnalyseText(string) float32                       { return 0 }

// plainText reports whether a file's HTML shows a text as plain text:
// each of its bytes, in no token of a lexer's, but a carriage return or a
// NUL in its own span.
func plainText(h, text string) bool {
	got, classes := shown(h)
	return got == text && !slices.ContainsFunc(classes, func(c string) bool { return c != "" && c != ControlClass })
}

// TestHighlightFails: a file whose lexer panics, errs, or gives tokens
// that don't hold the file's text shows as plain text, and Highlight,
// Lines, Files and the page's files say why, naming the lexer.
func TestHighlightFails(t *testing.T) {
	for _, ext := range []string{"hcpanic", "hcerror", "hcdrop", "hcadd", "hcswap"} {
		name := "out/calc/go/x." + ext
		if f, err := Highlight(name, "a\n"); err != nil || !plainText(f.HTML, "a\n") || !strings.Contains(f.Plain, "chroma's bad"+ext+" lexer") {
			t.Errorf("%s: %+v, %v, want plain text and why, naming its lexer", name, f, err)
		}
		if lines, plain, err := Lines(name, "a\n"); err != nil || !slices.Equal(lines, []string{"a"}) || !strings.Contains(plain, "chroma's bad"+ext+" lexer") {
			t.Errorf("Lines of %s: %q, %q, %v, want plain text and why, naming its lexer", name, lines, plain, err)
		}
		m := &view.Model{Archives: []view.Archive{{Path: "testdata/sheet/a.txtar", Sections: []view.Section{{Name: name, Data: "a\n"}}}}}
		files, err := Files(m)
		if err != nil {
			t.Fatalf("Files with %s: %v", name, err)
		}
		if f := files["testdata/sheet/a.txtar"][name]; !plainText(f.HTML, "a\n") || !strings.Contains(f.Plain, "bad"+ext) {
			t.Errorf("Files with %s: %+v, want plain text and why", name, f)
		}
		m.Matrix = view.NewMatrix(m)
		var b strings.Builder
		if err := Write(&b, m); err != nil {
			t.Fatalf("Write with %s: %v", name, err)
		}
		_, after, _ := strings.Cut(b.String(), `<script type="application/json" id="`+FilesID+`">`)
		data, _, _ := strings.Cut(after, "</script>")
		var written map[string]map[string]File
		if err := json.Unmarshal([]byte(data), &written); err != nil {
			t.Fatalf("Write with %s: the page's files: %v", name, err)
		}
		if f := written["testdata/sheet/a.txtar"][name]; !plainText(f.HTML, "a\n") || !strings.Contains(f.Plain, "bad"+ext) {
			t.Errorf("Write with %s: the page's file is %+v, want plain text and why", name, f)
		}
	}
}

// TestHighlightBound: where a file's lexer doesn't end within the bound,
// highlighting fails, saying it took longer, and so do the file's lines
// and writing a page of the file's archive, which writes nothing.
func TestHighlightBound(t *testing.T) {
	t.Parallel()
	const bound = 20 * time.Millisecond
	f, err := highlight("in/a.hchang", "a\rb\n", bound)
	const want = "highlighting in/a.hchang with chroma's hang lexer took longer than 20ms"
	if err == nil || err.Error() != want || f != (File{}) {
		t.Errorf("%+v, %v, want no file, and %q", f, err, want)
	}
	if lines, plain, err := linesOf("in/a.hchang", "a\rb\n", bound); err == nil || err.Error() != want || lines != nil || plain != "" {
		t.Errorf("its lines: %q, %q, %v, want none, and %q", lines, plain, err, want)
	}
	m := &view.Model{Archives: []view.Archive{{Path: "testdata/sheet/a.txtar", Sections: []view.Section{{Name: "in/sheet/a.hchang", Data: "a\n"}}}}}
	m.Matrix = view.NewMatrix(m)
	var b strings.Builder
	if err := write(&b, m, bound); err == nil || !strings.HasPrefix(err.Error(), "testdata/sheet/a.txtar: highlighting in/sheet/a.hchang ") || b.Len() != 0 {
		t.Errorf("writing the page: %v, and %d bytes written; want an error naming the archive, and none", err, b.Len())
	}
}

// TestHighlightStops: past the bound, a lexer's iterator is called no
// more once it gives its next token, so what is rendered is the token it
// gives then. The bound passes while the lexer's first call waits, and
// the lexer would give four tokens in all.
func TestHighlightStops(t *testing.T) {
	l := stuckLexer{entered: make(chan struct{}), release: make(chan struct{}), calls: new(atomic.Int32)}
	late := make(chan time.Time)
	go func() { <-l.entered; close(late) }()
	rendered := make(chan []chroma.Token)
	_, err := run(l, "a", 1<<20, late, func(toks []chroma.Token) (string, error) {
		rendered <- toks
		return "", nil
	})
	if !errors.Is(err, errLate) {
		t.Errorf("run: %v, want errLate", err)
	}
	close(l.release)
	toks := <-rendered
	if n := l.calls.Load(); n != 1 || len(toks) != 1 {
		t.Errorf("the lexer's iterator was called %d times, and %d tokens were rendered; want 1 and 1", n, len(toks))
	}
}

// TestHighlightPlainUnbounded: a file of chroma's plaintext lexer, or one
// chroma has no lexer for, is plain text, which no lexer reads, so no
// bound applies to it and it is never marked as plain for a lexer's
// failing.
func TestHighlightPlainUnbounded(t *testing.T) {
	for _, name := range []string{"in/sheet/A1", "in/a.hcnolexer", "out/calc/go/stdout.txt"} {
		if f, err := highlight(name, "a\rb\n", 0); err != nil || f.Plain != "" || !plainText(f.HTML, "a␍b\n") {
			t.Errorf("%s: %+v, %v, want plain text, and no reason", name, f, err)
		}
	}
}

// A plainLexer is chroma's plaintext lexer under an extension of its own,
// so a file of it is read by the lexer, as any other lexer's is.
type plainLexer struct{ chroma.Lexer }

func (plainLexer) Config() *chroma.Config {
	return &chroma.Config{Name: "plain", Filenames: []string{"*.hcplain"}}
}

var _ = lexers.Register(plainLexer{lexers.Get("plaintext")})

// TestHighlightPlainAsLexed: a plain-text file, which no lexer reads, has
// the HTML chroma's plaintext lexer would give it, with CRLFs, CRs, NULs,
// a long line, no last line feed, and no text.
func TestHighlightPlainAsLexed(t *testing.T) {
	for _, data := range []string{"a\r\nb\n", "a\rb\x00c\n", strings.Repeat("x", 9000) + "\ny\n", "no line feed", "\n\n", ""} {
		plain, err1 := Highlight("in/a.txt", data)
		lexed, err2 := Highlight("in/a.hcplain", data)
		if err1 != nil || err2 != nil || lexed.Plain != "" || plain.HTML != lexed.HTML {
			t.Errorf("%.20q: plain %q, lexed %+v, want the same HTML", data, plain.HTML, lexed)
		}
	}
}

// TestHighlightLoops: chroma v2.27.0's Jungle and JSONata lexers never end
// on some ordinary text, giving empty tokens without end, so such a file
// shows as plain text once its lexer passes TokenBudget. When chroma's
// lexer ends, this fails, and the file highlights.
func TestHighlightLoops(t *testing.T) {
	for _, tc := range []struct{ name, data, why string }{
		{"in/monkey.jungle", "a = [b, c]\n", "chroma's Jungle lexer gave more than 48 tokens for the file's 11 bytes, 4 for each byte and 4 more"},
		{"in/q.jsonata", "a | b\n", "chroma's JSONata lexer gave more than 28 tokens for the file's 6 bytes, 4 for each byte and 4 more"},
	} {
		t.Run(tc.name, func(t *testing.T) {
			t.Parallel()
			f, err := highlight(tc.name, tc.data, 0)
			if err != nil || f.Plain != tc.why || !plainText(f.HTML, tc.data) {
				t.Errorf("%+v, %v, want plain text, and %q", f, err, tc.why)
			}
		})
	}
}

// A countLexer gives a file's text as one token, then empty tokens, n in
// all.
type countedLexer struct{ n int }

func (l countedLexer) Config() *chroma.Config {
	return &chroma.Config{Name: "counted", Filenames: []string{"*.hccounted"}}
}
func (l countedLexer) Tokenise(_ *chroma.TokeniseOptions, text string) (chroma.Iterator, error) {
	toks := []chroma.Token{{Type: chroma.Keyword, Value: text}}
	for len(toks) < l.n {
		toks = append(toks, chroma.Token{Type: chroma.Keyword})
	}
	return chroma.Literator(toks...), nil
}
func (l countedLexer) SetRegistry(*chroma.LexerRegistry) chroma.Lexer { return l }
func (l countedLexer) SetAnalyser(func(string) float32) chroma.Lexer  { return l }
func (countedLexer) AnalyseText(string) float32                       { return 0 }

// TestHighlightBudget: a lexer may give TokenBudget tokens for each byte
// of a file and TokenBudget more, the empty file's among them; one more,
// and the file shows as plain text, saying how many.
func TestHighlightBudget(t *testing.T) {
	t.Parallel()
	for _, data := range []string{"", "a\n", "a,b,c\n"} {
		n := TokenBudget * (len(data) + 1)
		h, err := run(countedLexer{n}, data, n, nil, func(toks []chroma.Token) (string, error) {
			var b strings.Builder
			for _, t := range toks {
				b.WriteString(t.Value)
			}
			return b.String(), nil
		})
		if err != nil || h != data {
			t.Errorf("%q, %d tokens: %q, %v; want the file's text rendered", data, n, h, err)
		}
		_, err = run(countedLexer{n + 1}, data, n, nil, func([]chroma.Token) (string, error) { return "", nil })
		want := fmt.Sprintf("chroma's counted lexer gave more than %d tokens for the file's %d bytes, %d for each byte and %d more", n, len(data), TokenBudget, TokenBudget)
		if err == nil || err.Error() != want {
			t.Errorf("%q, %d tokens: %v, want %q", data, n+1, err, want)
		}
	}
}

// slowA is a run of a's and a !, which slowLexer's rule takes longer than
// chroma's match timeout of 250ms to match: its first alternative
// backtracks through each of the 2^24 ways to split the a's before its
// second matches. On an M5 Pro that takes about 1.8s, and the timeout
// stops the rule from 23 a's, so the test shows NoMatchTimeouts at work
// on a machine up to about four times as fast.
var slowA = strings.Repeat("a", 25) + "!"

// slowLexer makes a keyword of a run of a's ending in a !.
var _ = lexers.Register(chroma.MustNewLexer(&chroma.Config{Name: "slow", Filenames: []string{"*.hcslow"}}, func() chroma.Rules {
	return chroma.Rules{"root": {{Pattern: `(?:(a+)+b|a+!)`, Type: chroma.Keyword}, {Pattern: `\n`, Type: chroma.Text}}}
}))

// TestHighlightNoMatchTimeout: a rule of a lexer that takes longer than
// chroma's match timeout of 250ms still matches, as NoMatchTimeouts makes
// it, so the run of a's highlights as one keyword. With the timeout, the
// rule doesn't match there: chroma makes each a it stops at a token of its
// error type and tries again past it, until the a's left are few enough
// to match in time, so the a's aren't one keyword.
func TestHighlightNoMatchTimeout(t *testing.T) {
	t.Parallel()
	h, err := highlighted("in/a.hcslow", slowA+"\n")
	if err != nil || !strings.Contains(h, `<span class="k">`+slowA+`</span>`) {
		t.Errorf("%s, %v, want the a's as one keyword", h, err)
	}
}

// An lfLexer adds a line feed before each rune of the private use area,
// such as one that stands for a carriage return or a NUL, as a lexer of
// embedded languages can add one before a block's end.
type lfLexer struct{}

func (lfLexer) Config() *chroma.Config {
	return &chroma.Config{Name: "lf", Filenames: []string{"*.hclf"}}
}
func (lfLexer) Tokenise(_ *chroma.TokeniseOptions, text string) (chroma.Iterator, error) {
	var b strings.Builder
	for _, r := range text {
		if r >= 0xE000 && r <= 0xF8FF {
			b.WriteByte('\n')
		}
		b.WriteRune(r)
	}
	return chroma.Literator(chroma.Token{Type: chroma.Text, Value: b.String()}), nil
}
func (l lfLexer) SetRegistry(*chroma.LexerRegistry) chroma.Lexer { return l }
func (l lfLexer) SetAnalyser(func(string) float32) chroma.Lexer  { return l }
func (lfLexer) AnalyseText(string) float32                       { return 0 }

var _ = lexers.Register(lfLexer{})

// TestHighlightAddedLineFeed: a line feed a lexer adds before a lone
// carriage return or a NUL is dropped, as one it adds anywhere else is.
func TestHighlightAddedLineFeed(t *testing.T) {
	for _, tt := range []struct{ data, want string }{{"a\rb", "a␍b"}, {"a\x00b", "a␀b"}} {
		got, err := highlighted("in/a.hclf", tt.data)
		if err != nil {
			t.Errorf("%q: %v", tt.data, err)
			continue
		}
		if text, _ := shown(got); text != tt.want {
			t.Errorf("%q shows as %q, want %q", tt.data, text, tt.want)
		}
	}
}

// TestHighlightWhere: where tokens differ from a file, the reason the file
// shows as plain text names the byte of the file, which a carriage return
// of a CRLF, which the lexer doesn't read, and the runes that stand in for
// a carriage return or a NUL, which are longer, would move.
func TestHighlightWhere(t *testing.T) {
	for _, tt := range []struct{ name, data, want string }{
		{"in/a.hcswap", "a\r\n\x00\rb", "differ from the file at byte 5"},
		{"in/a.hcdrop", "a\r\n", "end at byte 0 of the file's 3"},
		{"in/a.hcdrop", "\r\n\r\n", "end at byte 2 of the file's 4"},
		{"in/a.hcswap", "a\r", "differ from the file at byte 1"},
		{"in/a.hcswap", "a\x00", "differ from the file at byte 1"},
		{"in/a.hcswap", "\r\na\r", "differ from the file at byte 3"},
		{"in/a.hcswap", "\x00a\r", "differ from the file at byte 2"},
	} {
		if _, err := highlighted(tt.name, tt.data); err == nil || !strings.Contains(err.Error(), tt.want) {
			t.Errorf("%s of %q: %v, want an error whose tokens %s", tt.name, tt.data, err, tt.want)
		}
	}
}

// TestHighlightDevicetreeDrops: chroma v2.27.0's Devicetree lexer drops
// the semicolon after a status value it doesn't name, so such a file shows
// as plain text, as for any lexer whose tokens don't hold the file's text.
// When chroma's lexer holds the text, this fails, and the file highlights.
func TestHighlightDevicetreeDrops(t *testing.T) {
	for _, tt := range []struct{ data, want string }{
		{"/ {\n\tstatus = \"ok\";\n};\n", "differ from the file at byte 18"},
		{"/ {\n\tstatus = \"okay\";\n};\n", ""},
	} {
		h, err := highlighted("in/board.dts", tt.data)
		if tt.want == "" && err != nil {
			t.Errorf("%q: %v, want none", tt.data, err)
		}
		if tt.want != "" && (err == nil || !strings.Contains(err.Error(), tt.want) || !plainText(h, tt.data)) {
			t.Errorf("%q: %v, want plain text, its tokens %s:\n%s", tt.data, err, tt.want, h)
		}
	}
}

// TestLabel: a page's title names a revision by the name it was given,
// unless that is its commit's hash, which names it by its subject.
func TestLabel(t *testing.T) {
	t.Parallel()
	const c = "8c1f0e2a9b7d4c3e5f6a1b2c3d4e5f6a7b8c9d0e"
	for _, tt := range []struct {
		rev  view.Rev
		want string
	}{
		{view.Rev{Name: "HEAD~1", Commit: c, Subject: "Add a sheet"}, "HEAD~1"},
		{view.Rev{Name: "main", Commit: c, Subject: "Add a sheet"}, "main"},
		{view.Rev{Name: c, Commit: c, Subject: "Add a sheet"}, "Add a sheet"},
		{view.Rev{Name: "8C1F0E2", Commit: c, Subject: "Add a sheet"}, "Add a sheet"},
		{view.Rev{Name: c[:7], Commit: c}, c[:12]},
		// A name of hex digits that isn't the commit's hash is a name.
		{view.Rev{Name: "deadbeef", Commit: c, Subject: "Add a sheet"}, "deadbeef"},
		{view.Rev{Name: "the working tree"}, "the working tree"},
	} {
		if got := Label(tt.rev); got != tt.want {
			t.Errorf("Label(%+v) = %q, want %q", tt.rev, got, tt.want)
		}
	}
}

// TestFiles: the files a page holds are each variant's input files and
// each case's outputs, under out/ and via/, but its outcome and inputs
// files; no other section, and none that isn't UTF-8 or that the loader
// dropped. An inputs file a case lists among its files, beside a case the
// run doesn't run, is one, though the loader drops it.
func TestFiles(t *testing.T) {
	sections := []view.Section{
		{Name: "in/sheet/A1", Data: "1\n"},
		{Name: "gaps", Data: "calc A gap (#1)\n"},
		{Name: "flaws", Data: "malformed\n"},
		{Name: "out/calc/go/outcome", Data: "passed\n"},
		{Name: "out/calc/go/inputs", Data: "stdout.txt\n  all inputs\n"},
		{Name: "out/calc/go/stdout.txt", Data: "1\n"},
		{Name: "out/calc/go/sub/outcome", Data: "a file named outcome\n"},
		{Name: "via/import/go/sheet/A1", Data: "1\n"},
		{Name: "variant/cycle/about", Data: "A cycle.\n"},
		{Name: "variant/cycle/in/sheet/B1", Data: "=A1\n"},
		{Name: "variant/cycle/delete", Data: "sheet/C1\n"},
		{Name: "variant/cycle/out/calc/go/error.txt", Data: "cycle\n"},
		{Name: "variant/cycle/out/calc/go/outcome", Data: "failed\n"},
		{Name: "variant/cycle/out/calc/go/failure", Data: "calc missed the cycle\n"},
		{Name: "perturbation/looped/go/declined", Data: "no cell\n"},
		{Name: "perturbation/renamed/go/in/sheet/A2", Data: "1\n"},
		{Name: "perturbation/renamed/go/via/import/go/sheet/A2", Data: "1\n"},
		{Name: "perturbation/renamed/go/out/calc/go/inputs", Data: "stdout.txt\n  all inputs\n", Dropped: true},
		{Name: "perturbation/renamed/go/out/calc/go/outcome", Data: "skipped no formulas\n"},
		{Name: "perturbation/renamed/go/out/import/go/inputs", Data: "stdout.txt\n  all inputs\n", Dropped: true},
		{Name: "out/calc/go/data.bin", Data: "AAEC", Base64: true},
		{Name: "out/calc/go/dropped.txt", Data: "x\n", Dropped: true},
	}
	// kase is a case of a test of the Go registries, as the loader builds
	// it.
	kase := func(test string, files ...string) view.Case {
		id := archive.NewTestID(test, lang.Go)
		return view.Case{Test: id.String(), TestID: id, Files: files}
	}
	// The skipped calc case of perturbation/renamed/go lists its inputs file;
	// no case lists import's, nor the base's calc's, which ran.
	rows := []view.Row{
		{Input: "sheet/a", ID: archive.NewCaseID("sheet", "a", archive.InputID{}, archive.TestID{}), Archive: "testdata/sheet/a.txtar", Cases: []view.Case{kase("calc", "stdout.txt")}},
		{Input: "sheet/a/perturbation/renamed/go", ID: archive.NewCaseID("sheet", "a", archive.PerturbationID("renamed", lang.Go), archive.TestID{}), Archive: "testdata/sheet/a.txtar", Prefix: "perturbation/renamed/go/", Cases: []view.Case{kase("calc", "inputs"), kase("import")}},
	}
	files, err := Files(&view.Model{Corpora: []view.Corpus{{Rows: rows}}, Archives: []view.Archive{{Path: "testdata/sheet/a.txtar", Sections: sections}}})
	if err != nil {
		t.Fatal(err)
	}
	var got []string
	for _, s := range sections {
		if _, ok := files["testdata/sheet/a.txtar"][s.Name]; ok {
			got = append(got, s.Name)
		}
	}
	want := []string{"in/sheet/A1", "out/calc/go/stdout.txt", "out/calc/go/sub/outcome", "via/import/go/sheet/A1", "variant/cycle/in/sheet/B1",
		"variant/cycle/out/calc/go/error.txt", "variant/cycle/out/calc/go/failure", "perturbation/renamed/go/in/sheet/A2", "perturbation/renamed/go/via/import/go/sheet/A2", "perturbation/renamed/go/out/calc/go/inputs"}
	if !reflect.DeepEqual(got, want) {
		t.Errorf("the page's files are\n %q\nwant\n %q", got, want)
	}
	if len(files["testdata/sheet/a.txtar"]) != len(want) {
		t.Errorf("the page holds %d files, want %d", len(files["testdata/sheet/a.txtar"]), len(want))
	}
}

// TestStyleContrast: in each theme, the page's marks meet WCAG's
// contrast: the act color, which draws whatever a click acts on, 4.5:1 on
// the page, the panel and each delta's shade; a chip's text, each
// outcome's and the gap mark's too, 4.5:1 on the page and the panel;
// the text and the muted text 4.5:1 on each delta's shade, and a diff
// line's own color on its shade; a mark's glyph and a selected or flashed
// matrix entry's outline 3:1, the selection's 60° of hue at least from the act
// color; and each handle's color 4.5:1 on the panel. The rules draw them
// with those colors, chips in capitals, an open or picked control with a
// heavier line and no fill; no rule draws in the act color what a click
// doesn't act on; a matrix entry a click acts on outlines in the act color
// under the pointer, and has no mark of it at rest; a dimmed matrix
// entry fades its body alone, so no opacity fades its outline. On the
// surface of each step of an entry's height, at its top and at its end,
// the text, the muted text, the act color and each chip's text keep 4.5:1.
// The shadow a step casts lies over a lower neighbour's words and its
// ground alike, the page or a lower step's surface: where it is darkest
// on the words, the text keeps 4.5:1, and every other color of words 3:1.
func TestStyleContrast(t *testing.T) {
	themes := themeTokens(t)
	for name, tk := range themes {
		for _, c := range []struct {
			fg, bg string
			min    float64
		}{
			{"act", "bg", 4.5}, {"act", "panel", 4.5}, {"act", "d-add", 4.5}, {"act", "d-del", 4.5}, {"act", "d-chg", 4.5},
			{"fw-fg", "bg", 4.5}, {"fw-fg", "panel", 4.5}, {"gap", "bg", 4.5}, {"gap", "panel", 4.5},
			{"bad", "bg", 4.5}, {"bad", "panel", 4.5},
			{"s-passed", "bg", 4.5}, {"s-failed", "bg", 4.5}, {"s-stopped", "bg", 4.5}, {"s-skipped", "bg", 4.5}, {"s-panicked", "bg", 4.5},
			{"s-passed", "panel", 4.5}, {"s-failed", "panel", 4.5}, {"s-stopped", "panel", 4.5}, {"s-skipped", "panel", 4.5}, {"s-panicked", "panel", 4.5},
			{"fg", "d-add", 4.5}, {"fg", "d-del", 4.5}, {"fg", "d-chg", 4.5},
			{"muted", "d-add", 4.5}, {"muted", "d-del", 4.5}, {"muted", "d-chg", 4.5},
			{"d-add-fg", "d-add", 4.5}, {"d-del-fg", "d-del", 4.5}, {"d-chg-fg", "d-chg", 4.5},
			{"ok", "bg", 3}, {"hl", "panel", 4.5}, {"side-r", "panel", 4.5},
			{"hl", "bg", 3}, {"flash", "bg", 3},
		} {
			if r := contrast(t, tk[c.fg], tk[c.bg]); r < c.min {
				t.Errorf("%s theme: --%s (%s) on --%s (%s) is %.2f:1, want %.1f:1", name, c.fg, tk[c.fg], c.bg, tk[c.bg], r, c.min)
			}
		}
	}
	for _, rule := range []struct{ sel, want, not string }{
		{"button.ax.open {", "box-shadow: inset 0 0 0 1px var(--act)", "background"},
		{".toggle button.on {", "box-shadow: inset 0 -2px 0 var(--act)", "background"},
		{"table.hx td.flash {", "var(--flash)", ""},
		{".fw {", "text-transform: uppercase", ""},
		{".fw.gap {", "color: var(--gap)", "background"},
		{"table.hx td.act:hover {", "box-shadow: inset 0 0 0 1px var(--act)", "background"},
		{"table.hx td.dim > .cb {", "opacity: .4", ""},
	} {
		i := strings.Index(style, "\n"+rule.sel)
		if i < 0 {
			t.Errorf("the style sheet has no rule %q", rule.sel)
			continue
		}
		body, _, _ := strings.Cut(style[i+1:], "}")
		if rule.want != "" && !strings.Contains(body, rule.want) || rule.not != "" && strings.Contains(body, rule.not) {
			t.Errorf("%s}: want %q in it and no %q", body, rule.want, rule.not)
		}
	}
	if m := regexp.MustCompile(`td\.act::?(before|after)[^{}]*\{[^}]*\}`).FindString(style); m != "" {
		t.Errorf("%s: a matrix entry a click acts on has a mark at rest, want none", m)
	}
	if m := regexp.MustCompile(`td\.dim[^>{}]*\{[^}]*opacity[^}]*\}`).FindString(style); m != "" {
		t.Errorf("%s: an opacity on a dimmed matrix entry fades its outline too", m)
	}
	m := regexp.MustCompile(`\ntable\.hx th, table\.hx td \{[^}]*padding: (\d+)px (\d+)px;`).FindStringSubmatch(style)
	if m == nil {
		t.Fatal("the style sheet gives a matrix entry no padding of two lengths in px")
	}
	pv, _ := strconv.ParseFloat(m[1], 64)
	ph, _ := strconv.ParseFloat(m[2], 64)
	pad, drops := min(pv, ph), raisedDrops(t)
	for name, tk := range themes {
		for step := 1; step <= 3; step++ {
			for _, at := range []string{"top", "end"} {
				tok := fmt.Sprintf("raised-%d-%s", step, at)
				surface := over(t, tk[tok], tk["bg"])
				for _, fg := range []string{"fg", "muted", "act", "fw-fg", "gap", "bad", "s-passed", "s-failed", "s-stopped", "s-skipped", "s-panicked"} {
					if r := contrast(t, tk[fg], surface); r < 4.5 {
						t.Errorf("%s theme: --%s (%s) on --%s (%s) over --bg, %s, is %.2f:1, want 4.5:1", name, fg, tk[fg], tok, tk[tok], surface, r)
					}
				}
			}
			// The shadow reaches past the entry by its offset and its
			// spread, and fades out from there as a Gaussian whose
			// deviation is half its blur, as CSS draws a blur: it is
			// darkest on a neighbour's words where they come nearest the
			// entry, at a matrix entry's least padding from its edge.
			d, ok := drops[name][step]
			if !ok {
				continue // TestRaisedSteps reports it
			}
			x, y, blur, spread := d[0], d[1], d[2], d[3]
			tok := fmt.Sprintf("raised-%d-shade", step)
			a, _ := strconv.ParseUint(tk[tok][7:], 16, 8)
			k := (1 + math.Erf((max(x, y)+spread-pad)/(blur/2)/math.Sqrt2)) / 2
			shade := fmt.Sprintf("%s%02x", tk[tok][:7], int(math.Round(float64(a)*k)))
			grounds := map[string]string{"--bg": tk["bg"]}
			for below := 1; below < step; below++ {
				for _, at := range []string{"top", "end"} {
					g := fmt.Sprintf("raised-%d-%s", below, at)
					grounds["--"+g+" over --bg"] = over(t, tk[g], tk["bg"])
				}
			}
			for ground, g := range grounds {
				for _, fg := range []string{"fg", "muted", "act", "fw-fg", "gap", "bad", "s-passed", "s-failed", "s-stopped", "s-skipped", "s-panicked"} {
					want := 3.0
					if fg == "fg" {
						want = 4.5
					}
					if r := contrast(t, over(t, shade, tk[fg]), over(t, shade, g)); r < want {
						t.Errorf("%s theme: --%s (%s) on %s, under --%s (%s) at %.2f of its alpha, %s, is %.2f:1, want %.1f:1", name, fg, tk[fg], ground, tok, tk[tok], k, shade, r, want)
					}
				}
			}
		}
		d := math.Abs(hue(t, tk["hl"]) - hue(t, tk["act"]))
		if d = min(d, 360-d); d < 60 {
			t.Errorf("%s theme: the selection's outline, %s, is %.0f° of hue from the act color, %s, want 60° at least", name, tk["hl"], d, tk["act"])
		}
	}
	acts := regexp.MustCompile(`(^|[\s>])(button|a)\b|summary|td\.act|\.it\.act|\.toggle|\.level`)
	for _, m := range regexp.MustCompile(`([^{}]+)\{([^{}]*)\}`).FindAllStringSubmatch(style, -1) {
		if !strings.Contains(m[2], "var(--act") {
			continue
		}
		sels := m[1]
		if i := strings.LastIndex(sels, "*/"); i >= 0 {
			sels = sels[i+2:]
		}
		for _, sel := range strings.Split(sels, ",") {
			if sel = strings.TrimSpace(sel); !acts.MatchString(sel) {
				t.Errorf("%s draws in the act color, and a click doesn't act on it", sel)
			}
		}
	}
}

// themeTokens are the style sheet's color tokens, by name, in each
// theme, light and dark, each #rgb, #rrggbb, or #rrggbbaa, which has an
// alpha.
func themeTokens(t *testing.T) map[string]map[string]string {
	t.Helper()
	tokens := func(block string) map[string]string {
		out := map[string]string{}
		for _, m := range regexp.MustCompile(`--([\w-]+):\s*(#[0-9a-fA-F]{3,8});`).FindAllStringSubmatch(block, -1) {
			out[m[1]] = m[2]
		}
		return out
	}
	light, dark, ok := strings.Cut(style, "@media (prefers-color-scheme: dark) {")
	if !ok {
		t.Fatal("the style sheet has no dark theme")
	}
	dark, _, _ = strings.Cut(dark, "\n}\n")
	return map[string]map[string]string{"light": tokens(light[:strings.Index(light, "}")]), "dark": tokens(dark)}
}

// over is the color a, #rrggbbaa, laid over the opaque color b, as the
// page composites them, as #rrggbb.
func over(t *testing.T, a, b string) string {
	t.Helper()
	if len(a) != 9 {
		t.Fatalf("%q is no color with an alpha", a)
	}
	alpha, err := strconv.ParseUint(a[7:], 16, 8)
	if err != nil {
		t.Fatalf("%q is no color with an alpha", a)
	}
	f, g := rgb(t, a[:7]), rgb(t, b)
	k := float64(alpha) / 255
	out := "#"
	for i := range f {
		out += fmt.Sprintf("%02x", int(math.Round((f[i]*k+g[i]*(1-k))*255)))
	}
	return out
}

// raisedDrops are the offsets, blur and spread, in px, of the shadow each
// step of an entry's height casts, by step, in each theme, light and dark.
func raisedDrops(t *testing.T) map[string]map[int][4]float64 {
	t.Helper()
	light, dark, ok := strings.Cut(style, "@media (prefers-color-scheme: dark) {")
	if !ok {
		t.Fatal("the style sheet has no dark theme")
	}
	dark, _, _ = strings.Cut(dark, "\n}\n")
	out := map[string]map[int][4]float64{}
	for name, block := range map[string]string{"light": light[:strings.Index(light, "}")], "dark": dark} {
		out[name] = map[int][4]float64{}
		for _, m := range regexp.MustCompile(`--raised-(\d)-drop:\s*(-?\d+)px (-?\d+)px (-?\d+)px (-?\d+)px;`).FindAllStringSubmatch(block, -1) {
			var d [4]float64
			for i := range d {
				d[i], _ = strconv.ParseFloat(m[i+2], 64)
			}
			step, _ := strconv.Atoi(m[1])
			out[name][step] = d
		}
	}
	return out
}

// TestRaisedSteps: in each theme, each step of an entry's height stands
// higher than the step below it, the page itself below the first. Its
// surface, lit from above, is lighter at its top than at its end, and is
// measurably lighter than the step below's, by a luminance ratio of 1.005
// at least. Its shadow is darker, softer, with a wider blur, and reaches
// farther, cast down and right, and never above or left of the entry: its offsets and its
// negative spread together reach its blur. No rule that draws a height
// draws a line.
func TestRaisedSteps(t *testing.T) {
	themes, drops := themeTokens(t), raisedDrops(t)
	lum := func(c string) float64 { return contrast(t, c, "#000000")*0.05 - 0.05 }
	for name, tk := range themes {
		below, belowShade, belowReach, belowBlur := lum(tk["bg"]), 0.0, 0.0, 0.0
		for step := 1; step <= 3; step++ {
			top, end := over(t, tk[fmt.Sprintf("raised-%d-top", step)], tk["bg"]), over(t, tk[fmt.Sprintf("raised-%d-end", step)], tk["bg"])
			if lum(top) <= lum(end) {
				t.Errorf("%s theme: step %d's surface is %s at its top and %s at its end, want it lighter at its top", name, step, top, end)
			}
			l := (lum(top) + lum(end)) / 2
			if r := (l + 0.05) / (below + 0.05); r < 1.005 {
				t.Errorf("%s theme: step %d's surface, from %s to %s, is %.4f times as light as the step below's, want 1.005 at least", name, step, top, end, r)
			}
			below = l
			shade := tk[fmt.Sprintf("raised-%d-shade", step)]
			a, _ := strconv.ParseUint(shade[7:], 16, 8)
			if float64(a) <= belowShade {
				t.Errorf("%s theme: step %d's shadow, %s, is no darker than the step below's", name, step, shade)
			}
			belowShade = float64(a)
			d, ok := drops[name][step]
			if !ok {
				t.Errorf("%s theme: no --raised-%d-drop of four lengths in px", name, step)
				continue
			}
			x, y, blur, spread := d[0], d[1], d[2], d[3]
			if x <= 0 || y <= 0 || spread > 0 || x-spread < blur || y-spread < blur {
				t.Errorf("%s theme: step %d's shadow, %v, isn't cast down and right alone: want offsets above 0, a spread of 0 or less, and each offset less the spread at least the blur", name, step, d)
			}
			reach := x + spread + blur
			if reach <= belowReach {
				t.Errorf("%s theme: step %d's shadow, %v, reaches %.0fpx past the entry, no farther than the step below's", name, step, d, reach)
			}
			belowReach = reach
			if blur <= belowBlur {
				t.Errorf("%s theme: step %d's shadow, %v, is no softer than the step below's: want a wider blur", name, step, d)
			}
			belowBlur = blur
		}
	}
	for _, m := range regexp.MustCompile(`([^{}]+)\{([^{}]*)\}`).FindAllStringSubmatch(style, -1) {
		sels := m[1]
		if i := strings.LastIndex(sels, "*/"); i >= 0 {
			sels = sels[i+2:]
		}
		if strings.Contains(sels, "[data-h") && regexp.MustCompile(`border|outline`).MatchString(m[2]) {
			t.Errorf("%s{%s}: a rule that draws a height draws a line", strings.TrimSpace(sels), m[2])
		}
	}
}

// TestBackgroundsAreDeltas: a background shades a delta, and nothing else
// on the page has one but the page itself, its two surfaces, the popover
// and the modal, the modal's backdrop, and what sticks over the scrolled
// matrix or pane, each in the color of what it lies on, and a raised
// entry, which lies on the page, its surface lit by its height's tokens;
// and a delta's shade is on a delta's class alone: the shaded names, and
// a diff's added and removed lines.
func TestBackgroundsAreDeltas(t *testing.T) {
	surfaces := map[string]bool{"body": true, "table.hx thead th": true, "table.hx th.rh": true, "#pop": true, "#case": true, "#case::backdrop": true, "#case .phead": true}
	shade := regexp.MustCompile(`var\(--d-(add|del|chg)\)`)
	deltaClass := regexp.MustCompile(`\.(dl-(add|del|chg)|d-add|d-del|rm)\b`)
	n := 0
	for _, m := range regexp.MustCompile(`([^{}]+)\{([^{}]*)\}`).FindAllStringSubmatch(style, -1) {
		sels := m[1]
		if i := strings.LastIndex(sels, "*/"); i >= 0 {
			sels = sels[i+2:]
		}
		for _, d := range regexp.MustCompile(`background(?:-color|-image)?\s*:\s*([^;]+)`).FindAllStringSubmatch(m[2], -1) {
			v := strings.TrimSpace(d[1])
			if v == "none" || v == "transparent" {
				continue
			}
			for _, sel := range strings.Split(sels, ",") {
				sel = strings.TrimSpace(sel)
				switch {
				case shade.MatchString(v):
					n++
					if !deltaClass.MatchString(sel) {
						t.Errorf("%s shades with a delta's background, and is no delta", sel)
					}
				case strings.Contains(sel, "[data-h]"):
					if v != "var(--bg)" && !regexp.MustCompile(`^linear-gradient\(.*var\(--raised-(top|end)\).*\)$`).MatchString(v) {
						t.Errorf("%s, a raised entry, has the background %s, want the page's, or a gradient of its height's tokens", sel, v)
					}
				case !surfaces[sel]:
					t.Errorf("%s has a background, %s, and is no delta", sel, v)
				}
			}
		}
	}
	if n == 0 {
		t.Error("no rule shades a delta")
	}
	if strings.Contains(script, "background") {
		t.Error("the script sets a background")
	}
}

// rgb returns a hex color's channels, each from 0 to 1.
func rgb(t *testing.T, c string) [3]float64 {
	t.Helper()
	c = strings.TrimPrefix(c, "#")
	if len(c) == 3 {
		c = string([]byte{c[0], c[0], c[1], c[1], c[2], c[2]})
	}
	v, err := strconv.ParseUint(c, 16, 32)
	if len(c) != 6 || err != nil {
		t.Fatalf("%q is no color", c)
	}
	return [3]float64{float64(v>>16&0xff) / 255, float64(v>>8&0xff) / 255, float64(v&0xff) / 255}
}

// hue returns a hex color's hue, in degrees.
func hue(t *testing.T, c string) float64 {
	t.Helper()
	ch := rgb(t, c)
	r, g, b := ch[0], ch[1], ch[2]
	hi, lo := max(r, g, b), min(r, g, b)
	var h float64
	switch d := hi - lo; {
	case d == 0:
		return 0
	case hi == r:
		h = math.Mod((g-b)/d, 6)
	case hi == g:
		h = (b-r)/d + 2
	default:
		h = (r-g)/d + 4
	}
	return math.Mod(h*60+360, 360)
}

// contrast is WCAG's contrast ratio of two colors, each #rgb or #rrggbb.
func contrast(t *testing.T, a, b string) float64 {
	t.Helper()
	lum := func(c string) float64 {
		ch := func(s float64) float64 {
			if s <= 0.03928 {
				return s / 12.92
			}
			return math.Pow((s+0.055)/1.055, 2.4)
		}
		v := rgb(t, c)
		return 0.2126*ch(v[0]) + 0.7152*ch(v[1]) + 0.0722*ch(v[2])
	}
	la, lb := lum(a), lum(b)
	if la < lb {
		la, lb = lb, la
	}
	return (la + 0.05) / (lb + 0.05)
}

// TestCSS: the dark style's rules apply under the page's dark theme
// alone, after a rule that takes every token back to the text's color and
// background, so no light rule colors a token the dark style leaves
// alone, as the light style's color of an error token; neither style
// gives a file or a token a background, which shades a delta alone, but
// a diff's inserted and deleted lines; and the marks of a carriage return
// and a NUL are muted.
func TestCSS(t *testing.T) {
	css := CSS()
	light, dark, ok := strings.Cut(css, "@media (prefers-color-scheme: dark) {\n")
	if !ok {
		t.Fatalf("the style sheet has no dark theme:\n%s", css)
	}
	const scope = `:root:not([data-theme="light"]) `
	lines := strings.Split(strings.TrimSuffix(dark, "}\n"), "\n")
	if lines[0] != scope+".chroma span { color: inherit; background: none; font-weight: inherit; font-style: inherit; }" {
		t.Errorf("the dark theme starts %q, not by taking tokens back to the text's color and background", lines[0])
	}
	if i := strings.Index(light, ".chroma .err {"); i < 0 || !strings.Contains(strings.SplitN(light[i:], "\n", 2)[0], "color") {
		t.Errorf("the light style no longer gives an error token a color, which the dark theme's first rule takes away:\n%s", light)
	}
	for _, l := range lines {
		if l != "" && !strings.HasPrefix(l, scope) {
			t.Errorf("a dark rule applies outside the dark theme: %q", l)
		}
	}
	if strings.Contains(light, scope) {
		t.Errorf("a light rule is scoped to the dark theme:\n%s", light)
	}
	for _, l := range strings.Split(css, "\n") {
		sel, _, _ := strings.Cut(l, " {")
		if strings.Contains(l, "background-color") && !strings.HasSuffix(sel, " .gi") && !strings.HasSuffix(sel, " .gd") {
			t.Errorf("a style gives a file or a token a background, which shades a delta alone: %q", l)
		}
	}
	if !strings.Contains(light, ".chroma .gi {") || !strings.Contains(strings.SplitN(light[strings.Index(light, ".chroma .gi {"):], "\n", 2)[0], "background-color") {
		t.Errorf("the light style no longer shades a diff's inserted lines:\n%s", light)
	}
	if !strings.Contains(light, ".chroma .k {") || !strings.Contains(dark, scope+".chroma .k {") {
		t.Errorf("a style's keyword rule is missing:\n%s", css)
	}
	// A page that has the style sheet without the view's own, as the
	// tutorial's site does, shows the marks muted too.
	if !strings.Contains(light, ".chroma span."+ControlClass+" { color: var(--muted) !important; }\n") {
		t.Errorf("the style sheet doesn't mute the marks of a carriage return and a NUL:\n%s", css)
	}
}

// archiveFile is an archive of the repository, by its slash-separated
// path, and its bytes.
type archiveFile struct {
	path string
	data []byte
}

// readArchives reads the .txtar files of fsys, in lexical order. It
// passes over .git, .claude, which holds other checkouts, and whatever a
// .gitignore in the tree ignores: a build's output, whose files the build
// writes and removes while a test reads, and which the walk never opens.
// Only the tree's own .gitignore files count, what the repository
// declares, never .git/info/exclude or a user's excludes. Of a .gitignore,
// it reads the two forms of a line this repository uses: a path from the
// file's directory, /<path>, or /<path>/ for a directory only, and a name,
// ignored at any depth below it. Any other line is an error, never a
// pattern misread.
func readArchives(fsys fs.FS) ([]archiveFile, error) {
	type name struct{ dir, name string }
	var (
		out      []archiveFile
		anyPaths = map[string]bool{}
		dirPaths = map[string]bool{}
		names    []name
	)
	ignored := func(p string, dir bool) bool {
		if anyPaths[p] || dir && dirPaths[p] {
			return true
		}
		for _, n := range names {
			if n.name == path.Base(p) && (n.dir == "." || strings.HasPrefix(p, n.dir+"/")) {
				return true
			}
		}
		return false
	}
	err := fs.WalkDir(fsys, ".", func(p string, d fs.DirEntry, err error) error {
		if err != nil {
			return err
		}
		if p != "." && ignored(p, d.IsDir()) {
			if d.IsDir() {
				return fs.SkipDir
			}
			return nil
		}
		if d.IsDir() {
			if d.Name() == ".git" || d.Name() == ".claude" {
				return fs.SkipDir
			}
			rules, err := fs.ReadFile(fsys, path.Join(p, ".gitignore"))
			if errors.Is(err, fs.ErrNotExist) {
				return nil
			}
			if err != nil {
				return err
			}
			for _, line := range strings.Split(string(rules), "\n") {
				rest, anchored := strings.CutPrefix(line, "/")
				rest, dirOnly := strings.CutSuffix(rest, "/")
				switch {
				case line == "" || strings.HasPrefix(line, "#"):
				case rest == "" || strings.ContainsAny(rest, " \t\r*?[]\\!") || !anchored && strings.Contains(line, "/"):
					return fmt.Errorf("%s: %q is no line readArchives reads: it reads /<path>, /<path>/ and a name with no slash, none with whitespace or any of * ? [ ] \\ !", path.Join(p, ".gitignore"), line)
				case anchored && dirOnly:
					dirPaths[path.Join(p, rest)] = true
				case anchored:
					anyPaths[path.Join(p, rest)] = true
				default:
					names = append(names, name{p, rest})
				}
			}
			return nil
		}
		if path.Ext(p) != ".txtar" {
			return nil
		}
		data, err := fs.ReadFile(fsys, p)
		if err != nil {
			return err
		}
		out = append(out, archiveFile{p, data})
		return nil
	})
	return out, err
}

// vanishing is a tree whose listings name directories, gone, that are no
// longer there when a reader opens them, as a build's are when the build
// removes them.
type vanishing struct {
	fstest.MapFS
	gone map[string]bool
}

func (v vanishing) ReadDir(name string) ([]fs.DirEntry, error) {
	if v.gone[name] {
		return nil, &fs.PathError{Op: "open", Path: name, Err: fs.ErrNotExist}
	}
	return v.MapFS.ReadDir(name)
}

// TestReadArchives: readArchives reads a tree's archives but those in .git,
// in .claude, and in what its .gitignore files ignore: an anchored path,
// file or directory; an anchored path with a trailing slash, a directory
// only, so a file of that name is read; and a name, at any depth below its
// .gitignore and nowhere else, not even in a directory the walk reaches
// after it. It never opens an ignored directory, so a directory a build
// removes there, as rustc removes its temporary ones, is nothing to it.
// One removed elsewhere fails it, as does a .gitignore line of a form it
// doesn't read.
func TestReadArchives(t *testing.T) {
	t.Parallel()
	tree := func() fstest.MapFS {
		return fstest.MapFS{
			".gitignore":                  {Data: []byte("# Build output.\n.hypercase.lock\n/walkthrough/site/public/\n/rust/target/\n/drop.txtar\n/kept.txtar/\nskip.txtar\n")},
			"drop.txtar":                  {Data: []byte("drop")},
			"kept.txtar":                  {Data: []byte("kept")},
			"skip.txtar":                  {Data: []byte("skip")},
			"sub/deep/skip.txtar":         {Data: []byte("skip")},
			"zoo/local.txtar":             {Data: []byte("local")},
			"toy/x/local.txtar":           {Data: []byte("local")},
			"a.txtar":                     {Data: []byte("a")},
			"sub/b.txtar":                 {Data: []byte("b")},
			"sub/c.txt":                   {Data: []byte("c")},
			".git/d.txtar":                {Data: []byte("d")},
			".claude/worktrees/x/e.txtar": {Data: []byte("e")},
			"rust/target/debug/deps/rustc1XVjWR/f.txtar": {Data: []byte("f")},
			"rust/target/g.txtar":                        {Data: []byte("g")},
			"walkthrough/site/public/h.txtar":            {Data: []byte("h")},
			"walkthrough/site/public.txtar":              {Data: []byte("i")},
			"toy/.gitignore":                             {Data: []byte("/target\nlocal.txtar\n")},
			"toy/target/tmp/j.txtar":                     {Data: []byte("j")},
			"target/k.txtar":                             {Data: []byte("k")},
			"toy/testdata/.hypercase.lock":               {Data: []byte("l")},
		}
	}
	got, err := readArchives(vanishing{MapFS: tree(), gone: map[string]bool{"rust/target/debug/deps/rustc1XVjWR": true}})
	if err != nil {
		t.Fatal(err)
	}
	want := []archiveFile{{"a.txtar", []byte("a")}, {"kept.txtar", []byte("kept")}, {"sub/b.txtar", []byte("b")}, {"target/k.txtar", []byte("k")}, {"walkthrough/site/public.txtar", []byte("i")}, {"zoo/local.txtar", []byte("local")}}
	if !reflect.DeepEqual(got, want) {
		t.Errorf("readArchives read %q, want %q", got, want)
	}
	if _, err := readArchives(vanishing{MapFS: tree(), gone: map[string]bool{"sub": true}}); !errors.Is(err, fs.ErrNotExist) {
		t.Errorf("readArchives of a tree whose sub is gone when it opens it gave the error %v, want one that says it doesn't exist", err)
	}
	for _, line := range []string{"*.log", "!keep", "a/b", "/", "/a b", "/a*/"} {
		fsys := tree()
		fsys["toy/.gitignore"] = &fstest.MapFile{Data: []byte(line + "\n")}
		want := "toy/.gitignore: " + strconv.Quote(line) + " is no line readArchives reads"
		if _, err := readArchives(fsys); err == nil || !strings.HasPrefix(err.Error(), want) {
			t.Errorf("readArchives with the .gitignore line %q gave the error %v, want one that begins %q", line, err, want)
		}
	}
}

// TestTokenBudgetCorpora: no file of an archive in this repository's
// working tree that its .gitignore files don't ignore, the walkthrough's
// and the self-tests', comes near TokenBudget: each gives at most one
// token for each of its bytes and one more, which the budget's doc says, a
// quarter of the budget. It reads the archives readArchives reads.
func TestTokenBudgetCorpora(t *testing.T) {
	t.Parallel()
	archives, err := readArchives(os.DirFS("../../.."))
	if err != nil {
		t.Fatal(err)
	}
	lexed := 0
	for _, a := range archives {
		p := a.path
		for _, f := range txtar.Parse(a.data).Files {
			l := lexerFor(f.Name)
			if !isFile(f.Name) || l == plaintext {
				continue
			}
			it, err := l.Tokenise(&chroma.TokeniseOptions{State: "root"}, string(f.Data))
			if err != nil {
				t.Errorf("%s: %s: %v", p, f.Name, err)
				continue
			}
			n := 0
			for tok := it(); tok != chroma.EOF && n <= TokenBudget*(len(f.Data)+1); tok = it() {
				n++
			}
			if n > len(f.Data)+1 {
				t.Errorf("%s: %s gives %d tokens for its %d bytes, more than one for each byte and one more", p, f.Name, n, len(f.Data))
			}
			lexed++
		}
	}
	if lexed == 0 {
		t.Error("no archive in the repository has a file a lexer reads")
	}
}
