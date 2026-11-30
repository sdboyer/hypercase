package page

import (
	"reflect"
	"regexp"
	"slices"
	"strings"
	"testing"

	"github.com/sdboyer/hypercase/internal/view"
)

// TestHighlight: a file is highlighted by the lexer for its name's
// extension, and is plain text where the name has no extension or chroma
// has no lexer for it; every file's lines are numbered, and its text is
// escaped.
func TestHighlight(t *testing.T) {
	for _, tt := range []struct {
		name, data string
		token      string // a token's span, which only a lexer for the file's language gives
	}{
		{"out/format/sheet.go", "package sheet\n", `<span class="kn">package</span>`},
		{"in/sheet/schema.cue", "package sheet\n\nA1: 1\n", `<span class="k">package</span>`},
		{"out/calc/values.json", "{\"A1\": 1}\n", `<span class="nt">&#34;A1&#34;</span>`},
		{"in/sheet/style.yaml", "A1: bold\n", `<span class="nt">A1</span>`},
	} {
		got := Highlight(tt.name, tt.data)
		if !strings.Contains(got, tt.token) {
			t.Errorf("%s isn't highlighted as its extension says, with %s:\n%s", tt.name, tt.token, got)
		}
		if !strings.Contains(got, `<span class="ln">1</span>`) {
			t.Errorf("%s's lines aren't numbered:\n%s", tt.name, got)
		}
	}
	for _, name := range []string{"in/sheet/A1", "out/calc/stdout.zzz", "out/calc/error.txt"} {
		got := Highlight(name, "package <x> & y: 1\n")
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

// TestFiles: the files a page holds are each variant's input files and
// each cell's outputs, under out/ and via/, but its outcome and inputs
// files; no other section, and none that isn't UTF-8 or that the loader
// dropped.
func TestFiles(t *testing.T) {
	sections := []view.Section{
		{Name: "in/sheet/A1", Data: "1\n"},
		{Name: "gaps", Data: "calc A gap (#1)\n"},
		{Name: "properties", Data: "malformed\n"},
		{Name: "out/calc/outcome", Data: "accepted\n"},
		{Name: "out/calc/inputs", Data: "stdout.txt\n  all inputs\n"},
		{Name: "out/calc/stdout.txt", Data: "1\n"},
		{Name: "out/calc/sub/outcome", Data: "a file named outcome\n"},
		{Name: "via/import/sheet/A1", Data: "1\n"},
		{Name: "variant/cycle/about", Data: "A cycle.\n"},
		{Name: "variant/cycle/in/sheet/B1", Data: "=A1\n"},
		{Name: "variant/cycle/delete", Data: "sheet/C1\n"},
		{Name: "variant/cycle/out/calc/error.txt", Data: "cycle\n"},
		{Name: "variant/cycle/out/calc/outcome", Data: "rejected\n"},
		{Name: "transform/looped/declined", Data: "no cell\n"},
		{Name: "transform/renamed/in/sheet/A2", Data: "1\n"},
		{Name: "transform/renamed/via/import/sheet/A2", Data: "1\n"},
		{Name: "out/calc/data.bin", Data: "AAEC", Base64: true},
		{Name: "out/calc/dropped.txt", Data: "x\n", Dropped: true},
	}
	files := Files(&view.Model{Archives: []view.Archive{{Path: "testdata/sheet/a.txtar", Sections: sections}}})
	var got []string
	for _, s := range sections {
		if _, ok := files["testdata/sheet/a.txtar"][s.Name]; ok {
			got = append(got, s.Name)
		}
	}
	want := []string{"in/sheet/A1", "out/calc/stdout.txt", "out/calc/sub/outcome", "via/import/sheet/A1", "variant/cycle/in/sheet/B1",
		"variant/cycle/out/calc/error.txt", "transform/renamed/in/sheet/A2", "transform/renamed/via/import/sheet/A2"}
	if !reflect.DeepEqual(got, want) {
		t.Errorf("the page's files are\n %q\nwant\n %q", got, want)
	}
	if len(files["testdata/sheet/a.txtar"]) != len(want) {
		t.Errorf("the page holds %d files, want %d", len(files["testdata/sheet/a.txtar"]), len(want))
	}
}

// TestChromaCSS: the dark style's rules apply under the page's dark theme
// alone, after a rule that takes every token back to the text's color and
// background, so no light rule colors a token the dark style leaves
// alone, as the light style's background of an error token; neither style
// gives a file a background.
func TestChromaCSS(t *testing.T) {
	css := chromaCSS()
	light, dark, ok := strings.Cut(css, "@media (prefers-color-scheme: dark) {\n")
	if !ok {
		t.Fatalf("the style sheet has no dark theme:\n%s", css)
	}
	const scope = `:root:not([data-theme="light"]) `
	lines := strings.Split(strings.TrimSuffix(dark, "}\n"), "\n")
	if lines[0] != scope+".chroma span { color: inherit; background: none; font-weight: inherit; font-style: inherit; }" {
		t.Errorf("the dark theme starts %q, not by taking tokens back to the text's color and background", lines[0])
	}
	if i := strings.Index(light, ".chroma .err {"); i < 0 || !strings.Contains(strings.SplitN(light[i:], "\n", 2)[0], "background-color") {
		t.Errorf("the light style no longer gives an error token a background, which the dark theme's first rule takes away:\n%s", light)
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
		if (strings.HasSuffix(sel, ".chroma") || strings.HasSuffix(sel, ".bg")) && strings.Contains(l, "background") {
			t.Errorf("a style gives files a background: %q", l)
		}
	}
	if !strings.Contains(light, ".chroma .k {") || !strings.Contains(dark, scope+".chroma .k {") {
		t.Errorf("a style's keyword rule is missing:\n%s", css)
	}
}
