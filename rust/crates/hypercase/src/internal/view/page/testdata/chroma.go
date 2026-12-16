// Command chroma writes what the Rust implementation's page module
// reproduces of Go's internal/view/page and of chroma: ../chroma.css, the
// style sheet page.CSS returns, which the module includes, and
// highlight.json, which its tests read: the HTML that page.Highlight and
// page.Lines give for each input of a plain-text file and of a CSV file,
// and the tokens of chroma's CSV lexer for a few texts. The inputs reach
// each rule of chroma's plaintext and CSV lexers, each of the page's ways
// with a carriage return and a NUL, and each of chroma's formatter's: line
// numbers of more than one digit, escaped text, and tokens past the length
// at which chroma stops coalescing them. Run it from this directory, after
// a change to the Go page or to the chroma it requires:
//
//	go run chroma.go
//
// It is in a directory named testdata, so the Go module's ./... leaves it
// out.
package main

import (
	"bytes"
	"encoding/json"
	"log"
	"os"
	"strings"

	"github.com/alecthomas/chroma/v2"
	"github.com/alecthomas/chroma/v2/lexers"

	"github.com/sdboyer/hypercase/internal/view/page"
)

// A file is one file's highlighting, as page.Highlight and page.Lines give
// it.
type file struct {
	Name  string   `json:"name"`
	Data  string   `json:"data"`
	HTML  string   `json:"html"`
	Plain string   `json:"plain"`
	Lines []string `json:"lines"`
}

// A lexing is the tokens chroma's CSV lexer gives for a text, uncoalesced,
// each its type's name and its text.
type lexing struct {
	Data   string      `json:"data"`
	Tokens [][2]string `json:"tokens"`
}

// The names of a file of chroma's plaintext lexer, one without an
// extension and one with .txt, and of a file of its CSV lexer.
const (
	bare = "in/sheet/A1"
	txt  = "out/calc/stdout.txt"
	csv  = "in/csv/sheet.csv"
)

var files = []struct{ name, data string }{
	{bare, ""},
	{bare, "1\n"},
	{bare, "no line feed"},
	{bare, "\n\n"},
	{bare, "\x00"},
	{txt, "a <b> & \"c\" 'd'\n"},
	{txt, "a\rb\n"},
	{txt, "a\r\nb\r\n"},
	{txt, "a\x00b\n"},
	{txt, "a\r"},
	{txt, "\r\n"},
	{txt, "\r\r\n\n\r"},
	{txt, "press ␍ or ␀ \n"},
	{txt, "press \r or \x00 \n"},
	{txt, "café ☕\tend\n"},
	{txt, "1\n2\n3\n4\n5\n6\n7\n8\n9\n10\n"},
	{txt, strings.Repeat("x\n", 100)},
	{txt, strings.Repeat("x", 9000) + "\ny\n"},
	{csv, ""},
	{csv, "\n"},
	{csv, ","},
	{csv, "a,b\n"},
	{csv, "a,b"},
	{csv, "a,b\n\n"},
	{csv, "4,6,=A1+B1\n\"tea, green\",2\n"},
	{csv, ",,\n"},
	{csv, "a,,b\n"},
	{csv, "\"x\",\"y, z\"\n"},
	{csv, "\"a\"\"b\"\n"},
	{csv, "\"\"\n"},
	{csv, "\"\"\"\"\n"},
	{csv, "\"a\"\"\""},
	{csv, "\"a\nb\",c\n"},
	{csv, "\"a\r\nb\",c\r\n"},
	{csv, "\"abc\n"},
	{csv, "\"a\"b,c\n"},
	{csv, "a\"b,c\n"},
	{csv, "\"x\"\r\n"},
	{csv, "a,b\r\nc,d\r\n"},
	{csv, "\r\n\r\n"},
	{csv, "a,b\r"},
	{csv, "a\rb,c\n"},
	{csv, "\"a\rb\",c\n"},
	{csv, "=B1\x00,=A1\n"},
	{csv, "\"\x00\"\n"},
	{csv, "a,\n"},
	{csv, "<a>,&b,'c'\n"},
	{csv, "1,2\n3,4\n5,6\n7,8\n9,10\n11,12\n13,14\n15,16\n17,18\n19,20\n"},
	{csv, "\"" + strings.Repeat("x", 9000) + "\"\n"},
	{csv, strings.Repeat(",", 9000) + "\n"},
	{csv, strings.Repeat("y", 9000) + "\n"},
	// chroma matches a lexer's patterns with an editor's backup suffix, ~,
	// as well, so these are a CSV file and a plain-text one.
	{csv + "~", "a,\"b\"\n"},
	{txt + "~", "a <b>\n"},
}

// lexed are texts for chroma's CSV lexer alone, which reach what the page
// never gives it: a carriage return, alone or before a line feed.
var lexed = []string{
	"a\rb,\"c\rd\"\r\n",
	"\r",
	"a,b\r\nc\n",
}

func main() {
	page.NoMatchTimeouts()
	if err := os.WriteFile("../chroma.css", []byte(page.CSS()), 0o644); err != nil {
		log.Fatal(err)
	}
	var out struct {
		Files []file   `json:"files"`
		Lexed []lexing `json:"lexed"`
	}
	for _, f := range files {
		h, err := page.Highlight(f.name, f.data)
		if err != nil {
			log.Fatal(err)
		}
		lines, plain, err := page.Lines(f.name, f.data)
		if err != nil {
			log.Fatal(err)
		}
		if plain != h.Plain {
			log.Fatalf("%s of %q: Lines says %q and Highlight %q", f.name, f.data, plain, h.Plain)
		}
		out.Files = append(out.Files, file{Name: f.name, Data: f.data, HTML: h.HTML, Plain: h.Plain, Lines: lines})
	}
	for _, text := range lexed {
		toks, err := chroma.Tokenise(lexers.Get("csv"), &chroma.TokeniseOptions{State: "root"}, text)
		if err != nil {
			log.Fatal(err)
		}
		l := lexing{Data: text, Tokens: [][2]string{}}
		for _, t := range toks {
			l.Tokens = append(l.Tokens, [2]string{t.Type.String(), t.Value})
		}
		out.Lexed = append(out.Lexed, l)
	}
	var b bytes.Buffer
	enc := json.NewEncoder(&b)
	enc.SetEscapeHTML(false)
	enc.SetIndent("", "  ")
	if err := enc.Encode(out); err != nil {
		log.Fatal(err)
	}
	if err := os.WriteFile("highlight.json", b.Bytes(), 0o644); err != nil {
		log.Fatal(err)
	}
}
