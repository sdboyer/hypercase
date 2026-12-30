package main

import (
	"fmt"
	"maps"
	"os"
	"path/filepath"
	"slices"
	"strings"
	"testing"

	"github.com/sdboyer/hypercase/internal/registry"
	"github.com/yuin/goldmark/ast"
)

// tutorialDoc returns a doc with intro before its one part, which has one
// step, whose section is body.
func tutorialDoc(intro, body string) string {
	return "# Tutorial\n\n" + intro + "\n# Part 1: A part\n\n## 1. A step\n\n" + body
}

// parseDoc parses the doc's intro and its first step, which has the files
// files, as generate does.
func parseDoc(t *testing.T, doc string, files []*file) (intro []block, s *step, err error) {
	t.Helper()
	d, introNodes, steps, err := splitDoc(doc)
	if err != nil {
		t.Fatalf("splitting the doc: %v", err)
	}
	s = &steps[0]
	s.dir, s.files = "step01", files
	if intro, err = parseBlocks(&step{}, d, introNodes); err != nil {
		return nil, s, err
	}
	s.blocks, err = parseBlocks(s, d, s.body)
	return intro, s, err
}

// prose returns the paragraph text, a step's prose, as the site renders
// it, where the step has the files files.
func prose(t *testing.T, text string, files []*file) string {
	t.Helper()
	_, s, err := parseDoc(t, tutorialDoc("Text.\n", text), files)
	if err != nil {
		t.Fatal(err)
	}
	if len(s.blocks) != 1 || s.blocks[0].kind != "p" {
		t.Fatalf("%q is %d blocks, not one paragraph", text, len(s.blocks))
	}
	return proseHTML(s.blocks[0].d, s.blocks[0].node, files, nil, nil)
}

// section returns the step's prose, body, as the site renders it.
func section(t *testing.T, body string) string {
	t.Helper()
	_, s, err := parseDoc(t, tutorialDoc("Text.\n", body), nil)
	if err != nil {
		t.Fatal(err)
	}
	var b strings.Builder
	writeBlocks(&b, s.blocks, nil, nil)
	return b.String()
}

// stepFile returns a file of step01, at rel from its directory.
func stepFile(rel string) *file {
	return &file{rel: rel, path: stepsDir + "/step01/" + rel, group: "code", kind: "go"}
}

// TestRef: a code block the site can't point to is refused, with its line
// of the doc, and not left for a page to fail on.
func TestRef(t *testing.T) {
	marker := "<!-- source: " + stepsDir + "/step01/evaluate_test.go -->\n"
	for _, c := range []struct {
		name, intro, body string
		want              string // the error, or "" for none
	}{
		{"commands", "Text.\n", "Run it:\n\n```\ngo test\n```\n", ""},
		{"intro commands", "Run it:\n\n```\ngo test\n```\n", "Text.\n", ""},
		{"intro source", "The test:\n\n" + marker + "```go\npackage step01\n```\n", "Text.\n",
			"TUTORIAL.md:5: the intro has a marked code block, and the site shows file blocks only in a step's files pane"},
		{"commands in a list", "Text.\n", "- Run:\n  ```\n  go test\n  ```\n  then this.\n- Next.\n",
			"TUTORIAL.md:10: the code block is indented, and the site shows a code block only at the margin"},
		{"indented commands", "Text.\n", "Run it:\n\n  ```\n  go test\n  ```\n",
			"TUTORIAL.md:11: the code block is indented, and the site shows a code block only at the margin"},
		{"intro commands in a list", "- Run:\n  ```\n  go test\n  ```\n", "Text.\n",
			"TUTORIAL.md:4: the intro has a code block, and the site shows code only in a step's files pane"},
		{"empty commands", "Text.\n", "Run nothing:\n\n```\n```\n",
			"TUTORIAL.md:11: the code block has no command"},
		{"blank commands", "Text.\n", "Run nothing:\n\n```\n   \n\n```\n",
			"TUTORIAL.md:12: the line is blank, and each line of a code block with no marker is a command"},
		{"blank line between commands", "Text.\n", "Run them:\n\n```\ngo test\n\ngo vet\n```\n",
			"TUTORIAL.md:13: the line is blank, and each line of a code block with no marker is a command"},
		{"sh commands", "Text.\n", "Run it:\n\n```sh\ngo test\n```\n", ""},
		{"go code with no marker", "Text.\n", "Code:\n\n```go\nfunc f() {}\n```\n",
			`TUTORIAL.md:11: the code block has no marker, so the site shows it as commands, and its info string is "go", not sh`},
		{"commands in a nested list", "Text.\n", "- Outer\n  - Inner:\n    ```\n    go test\n    ```\n",
			"TUTORIAL.md:11: the code block is indented, and the site shows a code block only at the margin"},
		{"intro commands in a nested list", "- Outer\n  - Inner:\n    ```\n    go test\n    ```\n", "Text.\n",
			"TUTORIAL.md:5: the intro has a code block, and the site shows code only in a step's files pane"},
		{"commands under a nested item after a blank line", "Text.\n", "- Outer\n  - Inner:\n\n    ```\n    go test\n    ```\n",
			"TUTORIAL.md:12: the code block is indented, and the site shows a code block only at the margin"},
		{"intro commands under a nested item after a blank line", "- Outer\n  - Inner:\n\n    ```\n    go test\n    ```\n", "Text.\n",
			"TUTORIAL.md:6: the intro has a code block, and the site shows code only in a step's files pane"},
		{"commands on a list item's line", "Text.\n", "- Run:\n- ```\n  go test\n- Next.\n",
			"TUTORIAL.md:10: the code block is indented, and the site shows a code block only at the margin"},
		{"intro commands on a list item's line", "- Run:\n- ```\n  go test\n", "Text.\n",
			"TUTORIAL.md:4: the intro has a code block, and the site shows code only in a step's files pane"},
		{"commands on a nested list item's line", "Text.\n", "- Run:\n  - ```\n    go test\n  - Next.\n",
			"TUTORIAL.md:10: the code block is indented, and the site shows a code block only at the margin"},
		{"a command going on past its block", "Text.\n", "Run:\n\n```\ngo test \\\n```\n",
			"TUTORIAL.md:12: the line ends in a backslash, and a command goes on no further than its code block"},
		{"a command ending in an escaped backslash", "Text.\n", "Run:\n\n```\necho a\\\\\n```\n", ""},
	} {
		t.Run(c.name, func(t *testing.T) {
			intro, s, err := parseDoc(t, tutorialDoc(c.intro, c.body), []*file{stepFile("evaluate_test.go")})
			switch {
			case c.want == "" && err != nil:
				t.Fatalf("got %v, want no error", err)
			case c.want != "" && (err == nil || err.Error() != c.want):
				t.Fatalf("got %v, want %q", err, c.want)
			case c.want == "" && c.name == "intro commands":
				if intro[len(intro)-1].kind != "code" {
					t.Errorf("the intro block kind is %q, want code", intro[len(intro)-1].kind)
				}
			case c.want == "" && s.blocks[len(s.blocks)-1].file != shellFile:
				t.Errorf("the block points to %q, want the commands", s.blocks[len(s.blocks)-1].file)
			}
		})
	}
}

// TestHarnessRefs: a marker may name a file of the harness directory of the
// step's package, or a member of a packed file there, whose lines the
// reference focuses, and a tree marker a directory of the step's files,
// whose block lists the step's files under it, in their order, each by its
// path from the directory. The site shows a tree as its list, each line a
// reference to the file's pane. A block that lists other files than the
// step's under its directory, a tree of a directory with none of them, and
// a marker naming another step's harness directory's file are refused,
// with the line of the doc.
func TestHarnessRefs(t *testing.T) {
	const harness = "testdata/hypercase/go/walkthrough~sheets~tutorial~step01"
	files := []*file{
		stepFile("evaluate_test.go"),
		{rel: "go:registry.json", path: harness + "/registry.json", group: "harness", kind: "text", written: true},
		{rel: "go:sheet/x.hypercase", path: harness + "/sheet/x.hypercase", group: "harness", kind: "text", written: true,
			data: []byte("== out/evaluate/inputs 4 ==\nx.a\n\n== out/evaluate/outcome 7 ==\npassed\n\n")},
	}
	for _, c := range []struct {
		name, body string
		want       string // the error, or "" for none
		file       string // the file the block shows
		tree       []string
		html       string // what the page shows of the block
	}{
		{
			name: "a harness directory's file",
			body: "The outcome.\n\n<!-- source: " + harness + "/sheet/x.hypercase -->\n```\n== out/evaluate/outcome 7 ==\npassed\n\n```\n",
			file: "go:sheet/x.hypercase",
			html: `data-file="go:sheet/x.hypercase"`,
		},
		{
			name: "a member of a packed file",
			body: "The outcome.\n\n<!-- source: " + harness + "/sheet/x.hypercase#out/evaluate/outcome -->\n```\n== out/evaluate/outcome 7 ==\npassed\n\n```\n",
			file: "go:sheet/x.hypercase",
			html: `data-file="go:sheet/x.hypercase" data-focus="4-6"`,
		},
		{
			name: "a tree of the harness directory",
			body: "The files.\n\n<!-- tree: " + harness + " -->\n```\nregistry.json\nsheet/x.hypercase\n```\n",
			tree: []string{"go:registry.json", "go:sheet/x.hypercase"},
			html: `<pre class="tree" aria-label="the files under ` + harness + `"><code>` +
				`<span class="ref" role="button" tabindex="0" data-file="go:registry.json">registry.json</span>` + "\n" +
				`<span class="ref" role="button" tabindex="0" data-file="go:sheet/x.hypercase">sheet/x.hypercase</span>` + "\n" +
				"</code></pre>\n",
		},
		{
			name: "a tree of a directory under the harness directory",
			body: "The files.\n\n<!-- tree: " + harness + "/sheet -->\n```\nx.hypercase\n```\n",
			tree: []string{"go:sheet/x.hypercase"},
			html: `<span class="ref" role="button" tabindex="0" data-file="go:sheet/x.hypercase">x.hypercase</span>`,
		},
		{
			name: "a tree that lists a file the step lacks",
			body: "The files.\n\n<!-- tree: " + harness + " -->\n```\nregistry.json\nsheet/y.hypercase\n```\n",
			want: "TUTORIAL.md:11: the block lists:\nregistry.json\nsheet/y.hypercase\nand step 1's files under " + harness + " are:\nregistry.json\nsheet/x.hypercase",
		},
		{
			name: "a tree out of order",
			body: "The files.\n\n<!-- tree: " + harness + " -->\n```\nsheet/x.hypercase\nregistry.json\n```\n",
			want: "TUTORIAL.md:11: the block lists:\nsheet/x.hypercase\nregistry.json\nand step 1's files under " + harness + " are:\nregistry.json\nsheet/x.hypercase",
		},
		{
			name: "a tree of a directory with none of the step's files",
			body: "The files.\n\n<!-- tree: " + stepsDir + "/step01/testdata -->\n```\nsheet/x.txtar\n```\n",
			want: "TUTORIAL.md:11: the block lists " + stepsDir + "/step01/testdata, which has none of step 1's files",
		},
		{
			name: "another step's harness directory's file",
			body: "The registry.\n\n<!-- source: testdata/hypercase/go/walkthrough~sheets~tutorial~step02/registry.json -->\n```\n{}\n```\n",
			want: "TUTORIAL.md:11: the block shows testdata/hypercase/go/walkthrough~sheets~tutorial~step02/registry.json, which is not one of step 1's files",
		},
	} {
		t.Run(c.name, func(t *testing.T) {
			_, s, err := parseDoc(t, tutorialDoc("Text.\n", c.body), files)
			switch {
			case c.want != "":
				if err == nil || err.Error() != c.want {
					t.Fatalf("got %v, want %q", err, c.want)
				}
				return
			case err != nil:
				t.Fatalf("got %v, want no error", err)
			}
			bl := s.blocks[len(s.blocks)-1]
			if bl.file != c.file || !slices.Equal(bl.tree, c.tree) {
				t.Errorf("the block shows %q and lists %q, want %q and %q", bl.file, bl.tree, c.file, c.tree)
			}
			var b strings.Builder
			writeBlocks(&b, s.blocks, files, nil)
			if !strings.Contains(b.String(), c.html) {
				t.Errorf("the page shows:\n%s\nwant it to have:\n%s", b.String(), c.html)
			}
		})
	}
}

// TestIntroFirst: generate reads the intro's blocks before it reads any
// step, so a block refused in the intro is refused first.
func TestIntroFirst(t *testing.T) {
	repo := t.TempDir()
	doc := tutorialDoc("<div>\n</div>\n", "Text.\n")
	if err := os.WriteFile(filepath.Join(repo, "TUTORIAL.md"), []byte(doc), 0o644); err != nil {
		t.Fatal(err)
	}
	err := generate("hypercase", repo, filepath.Join(repo, "out"))
	if want := "TUTORIAL.md:3: the line starts an HTML block, which the site doesn't render"; err == nil || err.Error() != want {
		t.Errorf("got %v, want %q", err, want)
	}
}

// TestPartHeadings: a step is in the part whose heading is the last above
// it, and the paragraph under a part's heading is the part's text; a doc
// whose parts the site can't show is refused, with its line of the doc.
func TestPartHeadings(t *testing.T) {
	doc := "# Tutorial\n\nIntro.\n\n# Part 1: Building\n\nEach step\nbuilds.\n\n## 1. One\n\nText.\n\n## 2. Two\n\n" +
		"```\n# Part 9: In a block\n```\n\n# Part 2: Reading\n\n## 3. Three\n\nText.\n"
	d, intro, steps, err := splitDoc(doc)
	if err != nil {
		t.Fatal(err)
	}
	if len(intro) != 1 {
		t.Errorf("the intro is %d blocks, not the paragraph %q", len(intro), "Intro.")
	} else if p, ok := intro[0].(*ast.Paragraph); !ok || proseHTML(d, p, nil, nil, nil) != "Intro." {
		t.Errorf("the intro is a %s, not the paragraph %q", intro[0].Kind(), "Intro.")
	}
	var got []string
	for _, s := range steps {
		text := ""
		if s.part.text != nil {
			text = proseHTML(s.part.d, s.part.text, nil, nil, nil)
		}
		got = append(got, fmt.Sprintf("%d. %s in part %d: %s %q", s.num, s.title, s.part.num, s.part.title, text))
	}
	want := []string{
		`1. One in part 1: Building "Each step builds."`,
		`2. Two in part 1: Building "Each step builds."`,
		`3. Three in part 2: Reading ""`,
	}
	if strings.Join(got, "\n") != strings.Join(want, "\n") {
		t.Errorf("got steps\n%s\nwant\n%s", strings.Join(got, "\n"), strings.Join(want, "\n"))
	}
	if steps[0].part != steps[1].part {
		t.Error("steps 1 and 2 are in two parts of one heading")
	}
	if b := steps[1].body; len(b) != 1 || b[0].Kind() != ast.KindFencedCodeBlock {
		t.Errorf("step 2's section doesn't end at the code block before part 2's heading: %d blocks", len(b))
	}

	heading := `a heading of the first level, but the doc's title on its first line, is a part's, "# Part <n>: <title>"`
	paragraph := "under a part's heading, above its first step, is one paragraph at most"
	for _, c := range []struct{ name, doc, want string }{
		{"no part", "# T\n\n## 1. One\n",
			`TUTORIAL.md:3: step 1 is in no part; a part's heading, "# Part <n>: <title>", comes above its first step`},
		{"not a part", "# T\n\n# Part 1: P\n\n## 1. One\n\n# Interlude\n", "TUTORIAL.md:7: " + heading},
		{"not a part, after a tab", "# T\n\n# Part 1: P\n\n## 1. One\n\n#\tInterlude\n", "TUTORIAL.md:7: " + heading},
		{"a part on the first line", "# Part 1: P\n\n## 1. One\n",
			"TUTORIAL.md:1: the doc's first line is its title, and a part's heading comes below it"},
		{"a leading zero", "# T\n\n# Part 01: P\n\n## 1. One\n", "TUTORIAL.md:3: a part's number counts from 1, with no leading zero"},
		{"part 0", "# T\n\n# Part 0: P\n\n## 1. One\n", "TUTORIAL.md:3: a part's number counts from 1, with no leading zero"},
		{"part 0 on the first line", "# Part 0: P\n\n# Part 1: Q\n\n## 1. One\n",
			"TUTORIAL.md:1: the doc's first line is its title, and a part's heading comes below it"},
		{"a number past int", "# T\n\n# Part 1: P\n\n## 1. One\n\n# Part 99999999999999999999: Q\n\n## 2. Two\n",
			"TUTORIAL.md:7: part 99999999999999999999 follows part 1"},
		{"a code span in a title", "# T\n\n# Part 1: Reading `hypercase report`\n\n## 1. One\n",
			"TUTORIAL.md:3: a part's title is plain text, with no code span, emphasis, link, image or HTML"},
		{"a bold term in a title", "# T\n\n# Part 1: Reading **cells**\n\n## 1. One\n",
			"TUTORIAL.md:3: a part's title is plain text, with no code span, emphasis, link, image or HTML"},
		{"a link in a title", "# T\n\n# Part 1: Reading [the report](README.md)\n\n## 1. One\n",
			"TUTORIAL.md:3: a part's title is plain text, with no code span, emphasis, link, image or HTML"},
		{"emphasis in a title", "# T\n\n# Part 1: Reading *cells*\n\n## 1. One\n",
			"TUTORIAL.md:3: a part's title is plain text, with no code span, emphasis, link, image or HTML"},
		{"an indented part", "# T\n\n  # Part 1: P\n\n## 1. One\n",
			`TUTORIAL.md:5: step 1 is in no part; a part's heading, "# Part <n>: <title>", comes above its first step`},
		{"title below the first line", "\n# T\n\n# Part 1: P\n\n## 1. One\n", "TUTORIAL.md:2: " + heading},
		{"first part not 1", "# T\n\n# Part 2: P\n\n## 1. One\n", "TUTORIAL.md:3: part 2 follows part 0"},
		{"part skipped", "# T\n\n# Part 1: P\n\n## 1. One\n\n# Part 3: Q\n\n## 2. Two\n", "TUTORIAL.md:7: part 3 follows part 1"},
		{"part with no step", "# T\n\n# Part 1: P\n\n# Part 2: Q\n\n## 1. One\n", "TUTORIAL.md:3: part 1 has no step"},
		{"last part with no step", "# T\n\n# Part 1: P\n\n## 1. One\n\n# Part 2: Q\n", "TUTORIAL.md:7: part 2 has no step"},
		{"two paragraphs", "# T\n\n# Part 1: P\n\nOne.\n\nTwo.\n\n## 1. One\n", "TUTORIAL.md:7: " + paragraph},
		{"a list", "# T\n\n# Part 1: P\n\n- One.\n\n## 1. One\n", "TUTORIAL.md:5: " + paragraph},
		{"a code block", "# T\n\n# Part 1: P\n\n```\ngo test\n```\n\n## 1. One\n", "TUTORIAL.md:5: " + paragraph},
	} {
		t.Run(c.name, func(t *testing.T) {
			if _, _, _, err := splitDoc(c.doc); err == nil || err.Error() != c.want {
				t.Errorf("got %v, want %q", err, c.want)
			}
		})
	}
}

// TestTitles: a part's title and a step's are their headings' text after
// the number and the spaces after it; a step's page names the step, in
// its title and its row of steps, in plain text, and its heading renders
// the title as prose.
func TestTitles(t *testing.T) {
	d, _, steps, err := splitDoc("# T\n\n# Part 1:  Spaced\n\n## 1.  Run `go test` &amp; read\n\nText.\n")
	if err != nil {
		t.Fatal(err)
	}
	s := &steps[0]
	if s.part.title != "Spaced" || s.title != "Run go test & read" {
		t.Errorf("the part's title is %q and the step's %q, want %q and %q", s.part.title, s.title, "Spaced", "Run go test & read")
	}
	s.dir = "step01"
	if s.blocks, err = parseBlocks(s, d, s.body); err != nil {
		t.Fatal(err)
	}
	page := stepPage(steps, 0)
	for _, want := range []string{
		"<title>hypercase tutorial: 1. Run go test &amp; read</title>",
		`<h1 id="1--run-go-test--read">Run <code>go test</code> &amp; read</h1>`,
	} {
		if !strings.Contains(page, want) {
			t.Errorf("the step's page has no %s", want)
		}
	}
}

// TestFindFile: a code span names a file of the step by a trailing part of
// its path from the repository's root, starting at a slash; it names no
// file of another step, and no file it names ambiguously.
func TestFindFile(t *testing.T) {
	test, golden := stepFile("evaluate_test.go"), stepFile("testdata/sheet/twice.txtar")
	files := []*file{test, golden, stepFile("testdata/a/x.txt"), stepFile("testdata/b/x.txt"),
		{rel: shellFile, group: "code", kind: "shell"}}
	for _, c := range []struct {
		name string
		want *file
	}{
		{"evaluate_test.go", test},
		{"step01/evaluate_test.go", test},
		{stepsDir + "/step01/evaluate_test.go", test},
		{"twice.txtar", golden},
		{"sheet/twice.txtar", golden},
		{"testdata/sheet/twice.txtar", golden},
		{"step02/evaluate_test.go", nil},
		{"tutorial/step02/evaluate_test.go", nil},
		{"test.go", nil},
		{"x.txt", nil},
		{shellFile, nil},
	} {
		if got := findFile(files, c.name); got != c.want {
			t.Errorf("findFile(%q) = %v, want %v", c.name, got, c.want)
		}
	}
	if got := prose(t, "As in `step02/evaluate_test.go`.", files); strings.Contains(got, `class="ref"`) {
		t.Errorf("another step's file is a reference: %s", got)
	}
}

// TestCarriageReturn: a doc with a carriage return is refused, with the
// line of the first, as package docmark refuses one, since a line of the
// doc ends at a newline alone.
func TestCarriageReturn(t *testing.T) {
	_, _, _, err := splitDoc(tutorialDoc("Text.\n", "> [!NOTE]\r\n> Text.\r\n"))
	if want := "TUTORIAL.md:9: the line has a carriage return; a line ends with a newline alone, as CommonMark's fences are found here"; err == nil || err.Error() != want {
		t.Errorf("got %v, want %q", err, want)
	}
}

// TestUnclosedFence: a code block that never closes is refused, with its
// line, and the heading after it is no step's.
func TestUnclosedFence(t *testing.T) {
	_, _, _, err := splitDoc(tutorialDoc("Text.\n", "Text.\n\n```\nnever closed\n\n## 2. Inside the block\n"))
	if want := "TUTORIAL.md:11: the code block never closes"; err == nil || err.Error() != want {
		t.Errorf("got %v, want %q", err, want)
	}
}

// TestUnreadMarkdown: a block of Markdown the site doesn't render is
// refused, with its line, in a step's prose, a list item, the intro, or
// the paragraph under a part's heading: a heading other than a step's or a
// part's, a thematic break, a block quote but an alert at the margin of a
// step or the intro, a list whose bullet is * or +, a numbered list, an
// HTML block, and an indented code block. Within a paragraph, each starts
// one as CommonMark has it: a line of = or - under one makes it a heading,
// a list item starts one only where it has text, and a numbered one only
// at 1, and an indented line is the paragraph's.
func TestUnreadMarkdown(t *testing.T) {
	for _, c := range []struct {
		name, intro, body string
		want              string // the error, or "" for none
	}{
		{"heading of the third level", "Text.\n", "### Sub\n", "TUTORIAL.md:9: the line starts a heading other than a step's or a part's, which the site doesn't render"},
		{"intro heading", "### Sub\n", "Text.\n", "TUTORIAL.md:3: the line starts a heading other than a step's or a part's, which the site doesn't render"},
		{"numbered list", "Text.\n", "1. one\n2. two\n", "TUTORIAL.md:9: the line starts a numbered list, which the site doesn't render"},
		{"numbered list from 2", "Text.\n", "2) two\n", "TUTORIAL.md:9: the line starts a numbered list, which the site doesn't render"},
		{"block quote", "Text.\n", "> quoted\n", "TUTORIAL.md:9: the line starts a block quote, which the site renders only as an alert, \"> [!NOTE]\", at the margin of a step or the intro"},
		{"indented code block", "Text:\n\n    indented\n", "Text.\n", "TUTORIAL.md:5: the line starts an indented code block, which the site doesn't render"},
		{"heading within a paragraph", "Text.\n", "Text\n### Sub\n", "TUTORIAL.md:10: the line starts a heading other than a step's or a part's, which the site doesn't render"},
		{"block quote within a paragraph", "Text.\n", "Text\n> quoted\n", "TUTORIAL.md:10: the line starts a block quote, which the site renders only as an alert, \"> [!NOTE]\", at the margin of a step or the intro"},
		{"numbered list within a paragraph", "Text.\n", "Text\n1. one\n", "TUTORIAL.md:10: the line starts a numbered list, which the site doesn't render"},
		{"setext heading", "Text.\n", "Setup\n---\n", "TUTORIAL.md:10: the line starts a heading other than a step's or a part's, which the site doesn't render"},
		{"setext heading of =", "Text.\n", "Setup\n===\n", "TUTORIAL.md:10: the line starts a heading other than a step's or a part's, which the site doesn't render"},
		{"thematic break", "Text.\n", "* * *\n", "TUTORIAL.md:9: the line starts a thematic break, which the site doesn't render"},
		{"thematic break of dashes", "Text.\n", "---\n", "TUTORIAL.md:9: the line starts a thematic break, which the site doesn't render"},
		{"thematic break within a paragraph", "Text.\n", "Text\n___\n", "TUTORIAL.md:10: the line starts a thematic break, which the site doesn't render"},
		{"star bullets", "Text.\n", "* item\n", "TUTORIAL.md:9: the line starts a list whose bullet is * or +, which the site doesn't render"},
		{"plus bullet within a paragraph", "Text.\n", "Text\n+ item\n", "TUTORIAL.md:10: the line starts a list whose bullet is * or +, which the site doesn't render"},
		{"HTML block", "Text.\n", "<details>\n", "TUTORIAL.md:9: the line starts an HTML block, which the site doesn't render"},
		{"indented step heading", "Text.\n", "Text.\n\n   ## 2. Two\n", "TUTORIAL.md:11: the line starts a heading other than a step's or a part's, which the site doesn't render"},
		{"indented part heading", "Text.\n", "Text.\n\n  # Part 2: Q\n", "TUTORIAL.md:11: the line starts a heading other than a step's or a part's, which the site doesn't render"},
		{"heading after a tab in a list item", "Text.\n", "- a\n\n\t## x\n", "TUTORIAL.md:11: the line starts a heading other than a step's or a part's, which the site doesn't render"},
		{"setext heading in a list item", "Text.\n", "- a\n  ---\n", "TUTORIAL.md:10: the line starts a heading other than a step's or a part's, which the site doesn't render"},
		{"heading after a tab", "Text.\n", "###\tSub\n", "TUTORIAL.md:9: the line starts a heading other than a step's or a part's, which the site doesn't render"},
		{"numbered list after a tab", "Text.\n", "1.\tone\n", "TUTORIAL.md:9: the line starts a numbered list, which the site doesn't render"},
		{"code block indented by a tab", "Text:\n\n\tcode\n", "Text.\n", "TUTORIAL.md:5: the line starts an indented code block, which the site doesn't render"},
		{"numbered list from 01 within a paragraph", "Text.\n", "Text\n01. one\n", "TUTORIAL.md:10: the line starts a numbered list, which the site doesn't render"},
		{"numbered list in a list item", "Text.\n", "- Outer\n  1. first\n", "TUTORIAL.md:10: the line starts a numbered list, which the site doesn't render"},
		{"block quote as a list item", "Text.\n", "- > quoted\n", "TUTORIAL.md:9: the line starts a block quote, which the site renders only as an alert, \"> [!NOTE]\", at the margin of a step or the intro"},
		{"heading as a list item", "Text.\n", "- ### Sub\n", "TUTORIAL.md:9: the line starts a heading other than a step's or a part's, which the site doesn't render"},
		{"heading as a nested list item", "Text.\n", "- Outer\n  - ### Sub\n", "TUTORIAL.md:10: the line starts a heading other than a step's or a part's, which the site doesn't render"},
		{"numbered list as a nested list item", "Text.\n", "- Outer\n  - 2. two\n", "TUTORIAL.md:10: the line starts a numbered list, which the site doesn't render"},
		{"empty numbered item within a paragraph", "Text.\n", "Total\n1.\n", ""},
		{"empty bullet within a paragraph", "Text.\n", "Text\n*\n", ""},
		{"number within a paragraph", "Text.\n", "In\n2026. it ran\n", ""},
		{"indented line within a paragraph", "Text.\n", "Text\n    more\n", ""},
		{"hash with no space", "Text.\n", "#hashtag\n", ""},
		{"HTML comment", "Text.\n", "<!-- a note -->\n", "TUTORIAL.md:9: the line starts an HTML block, which the site doesn't render"},
		{"link reference definition", "Text.\n", "[readme]: README.md\n", "TUTORIAL.md:9: the line starts a link reference definition, which the site doesn't render"},
	} {
		t.Run(c.name, func(t *testing.T) {
			_, _, err := parseDoc(t, tutorialDoc(c.intro, c.body), nil)
			switch {
			case c.want == "" && err != nil:
				t.Errorf("got %v, want no error", err)
			case c.want != "" && (err == nil || err.Error() != c.want):
				t.Errorf("got %v, want %q", err, c.want)
			}
		})
	}
	// The paragraph under a part's heading is refused such lines too.
	for _, c := range []struct{ name, under, want string }{
		{"heading under a part", "### Sub\n", "TUTORIAL.md:5: the line starts a heading other than a step's or a part's, which the site doesn't render"},
		{"block quote under a part", "Text.\n> quoted\n", "TUTORIAL.md:6: the line starts a block quote, which the site renders only as an alert, \"> [!NOTE]\", at the margin of a step or the intro"},
		{"numbered list under a part", "1. one\n", "TUTORIAL.md:5: the line starts a numbered list, which the site doesn't render"},
		{"indented line under a part", "Text.\n    more\n", ""},
	} {
		t.Run(c.name, func(t *testing.T) {
			_, _, _, err := splitDoc("# T\n\n# Part 1: P\n\n" + c.under + "\n## 1. One\n")
			switch {
			case c.want == "" && err != nil:
				t.Errorf("got %v, want no error", err)
			case c.want != "" && (err == nil || err.Error() != c.want):
				t.Errorf("got %v, want %q", err, c.want)
			}
		})
	}
}

// TestStepNumbers: a step's number counts from 1, with no leading zero,
// and one out of order is quoted as written.
func TestStepNumbers(t *testing.T) {
	for _, c := range []struct{ name, body, want string }{
		{"a leading zero", "Text.\n\n## 02. Two\n", "TUTORIAL.md:11: a step's number counts from 1, with no leading zero"},
		{"step 0", "Text.\n\n## 0. Zero\n", "TUTORIAL.md:11: a step's number counts from 1, with no leading zero"},
		{"a number past int", "Text.\n\n## 99999999999999999999. Two\n", "TUTORIAL.md:11: step 99999999999999999999 follows step 1"},
		{"step skipped", "Text.\n\n## 3. Three\n", "TUTORIAL.md:11: step 3 follows step 1"},
	} {
		t.Run(c.name, func(t *testing.T) {
			if _, _, _, err := splitDoc(tutorialDoc("Text.\n", c.body)); err == nil || err.Error() != c.want {
				t.Errorf("got %v, want %q", err, c.want)
			}
		})
	}
}

// TestCommandContinuation: a command's continuation line, after one that
// ends in a backslash no backslash escapes, has no prompt of its own.
func TestCommandContinuation(t *testing.T) {
	_, s, err := parseDoc(t, tutorialDoc("Text.\n", "Run it:\n\n```\ngo test \\\n  ./...\necho a\\\\\ngo vet\n```\n"), nil)
	if err != nil {
		t.Fatal(err)
	}
	pane := parseHTML(t, []byte(stepPage([]step{*s}, 0))).panel(shellFile)
	if pane == nil {
		t.Fatal("the step has no pane of its commands")
	}
	// Each line's text, with its prompt where a span of class prompt
	// opens it. A backslash a backslash escapes continues nothing.
	var got []string
	for _, ln := range pane.find(func(n *node) bool { return n.hasClass("ln") }) {
		for _, tx := range ln.elements() {
			if !tx.hasClass("tx") {
				continue
			}
			l := tx.text()
			if es := tx.elements(); len(es) == 0 || !es[0].hasClass("prompt") || !strings.HasPrefix(l, "$ ") {
				l = "(no prompt) " + l
			}
			got = append(got, l)
		}
	}
	want := []string{`$ go test \`, "(no prompt)   ./...", `$ echo a\\`, "$ go vet"}
	if !slices.Equal(got, want) {
		t.Errorf("the commands' lines are %q, want %q", got, want)
	}
}

// TestInlineCodeSpans: a link or a bold term may have a code span inside
// it. In a bold term, a span that names a file is a reference to it; in a
// link's text, it is code alone, since a link holds no button.
func TestInlineCodeSpans(t *testing.T) {
	files := []*file{stepFile("evaluate_test.go")}
	ref := `<span class="ref" role="button" tabindex="0" data-file="evaluate_test.go"><code>evaluate_test.go</code></span>`
	for _, c := range []struct{ in, want string }{
		{"[`sheet.Eval`](https://pkg.go.dev/x)", `<a href="https://pkg.go.dev/x"><code>sheet.Eval</code></a>`},
		{"[the `Eval` func](https://pkg.go.dev/x)", `<a href="https://pkg.go.dev/x">the <code>Eval</code> func</a>`},
		{"[`evaluate_test.go`](walkthrough/x.go)", `<a href="` + sourceBase + `walkthrough/x.go"><code>evaluate_test.go</code></a>`},
		{"**`sheet.Eval`**", `<strong class="term"><code>sheet.Eval</code></strong>`},
		{"**`evaluate_test.go`**", `<strong class="term">` + ref + `</strong>`},
		{"See `evaluate_test.go` and `a<b`.", "See " + ref + " and <code>a&lt;b</code>."},
		// A NUL renders as the replacement character, in text and in a
		// code span, as CommonMark has it.
		{"a\x00b `c\x00d`", "a\uFFFDb <code>c\uFFFDd</code>"},
	} {
		if got := prose(t, c.in, files); got != c.want {
			t.Errorf("the prose %q renders as %s, want %s", c.in, got, c.want)
		}
	}
}

// TestColonReference: a paragraph that ends in a colon and has a reference
// to the file the next block shows stands for the block's pointer, which
// is left out; a code span naming the file in a link's text is no
// reference, so the pointer stays.
func TestColonReference(t *testing.T) {
	files := []*file{stepFile("evaluate_test.go")}
	block := "\n\n<!-- source: " + stepsDir + "/step01/evaluate_test.go -->\n```go\npackage step01\n```\n"
	chip := `<button class="chip" data-file="evaluate_test.go">`
	for _, c := range []struct {
		name, text string
		chip       bool
	}{
		{"reference", "The test, `evaluate_test.go`:", false},
		{"period", "The test, `evaluate_test.go`.", false},
		{"link", "The test, [`evaluate_test.go`](walkthrough/x.go):", true},
		{"no reference", "The test.", true},
	} {
		t.Run(c.name, func(t *testing.T) {
			_, s, err := parseDoc(t, tutorialDoc("Text.\n", c.text+block), files)
			if err != nil {
				t.Fatal(err)
			}
			var b strings.Builder
			writeBlocks(&b, s.blocks, files, nil)
			if got := strings.Contains(b.String(), chip); got != c.chip {
				t.Errorf("the block's pointer is there: %v, want %v:\n%s", got, c.chip, b.String())
			}
			if c.name == "reference" && strings.Contains(b.String(), ":</p>") {
				t.Errorf("trailing colon was not replaced with period:\n%s", b.String())
			}
		})
	}
}

// TestAlerts: a block quote at the margin of a step or the intro whose
// first line is [!NOTE], in any case, alone but for spaces after it,
// renders as GitHub's alert of that type, with its text after that line,
// which is paragraphs alone, as prose. Any other block quote is refused,
// with its line: one that GitHub renders as a block quote, an alert of
// another type GitHub renders, and an alert with a block in it but a
// paragraph.
func TestAlerts(t *testing.T) {
	note := "<div class=\"alert alert-note\" role=\"note\">\n<p class=\"alert-title\">Note</p>\n"
	quote := func(no int) string {
		return fmt.Sprintf(`TUTORIAL.md:%d: the line starts a block quote, which the site renders only as an alert, "> [!NOTE]", at the margin of a step or the intro`, no)
	}
	noText := "TUTORIAL.md:9: the alert has no text, so GitHub renders a block quote, which the site doesn't render"
	for _, c := range []struct {
		name, intro, body string
		want              string // the error, or the intro and the section as the site renders them
	}{
		{"alert", "Text.\n", "> [!NOTE]\n> Names to keep: the test `evaluate`.\n",
			"<p>Text.</p>\n" + note + "<p>Names to keep: the test <code>evaluate</code>.</p>\n</div>\n"},
		{"in lower case", "Text.\n", "> [!note]\n> Text.\n", "<p>Text.</p>\n" + note + "<p>Text.</p>\n</div>\n"},
		// Two spaces after the marker make a hard line break, which goes
		// with the marker.
		{"spaces after the marker", "Text.\n", "> [!NOTE]  \n> Text.\n", "<p>Text.</p>\n" + note + "<p>Text.</p>\n</div>\n"},
		{"a tab after the marker", "Text.\n", "> [!NOTE]\t\n> Text.\n", "<p>Text.</p>\n" + note + "<p>Text.</p>\n</div>\n"},
		{"text after a blank line", "Text.\n", "> [!NOTE]\n>\n> One.\n>\n> Two.\n",
			"<p>Text.</p>\n" + note + "<p>One.</p>\n<p>Two.</p>\n</div>\n"},
		{"a lazy line", "Text.\n", "> [!NOTE]\n> One\ntwo.\n", "<p>Text.</p>\n" + note + "<p>One two.</p>\n</div>\n"},
		{"prose after", "Text.\n", "> [!NOTE]\n> One.\n\nTwo.\n", "<p>Text.</p>\n" + note + "<p>One.</p>\n</div>\n<p>Two.</p>\n"},
		{"in the intro", "> [!NOTE]\n> One.\n", "Text.\n", note + "<p>One.</p>\n</div>\n<p>Text.</p>\n"},
		// The marker is the first paragraph's first line, after any
		// blank line of the block quote, as GitHub reads it.
		{"a blank line before the marker", "Text.\n", ">\n> [!NOTE]\n> Text.\n", "<p>Text.</p>\n" + note + "<p>Text.</p>\n</div>\n"},
		{"a block quote", "Text.\n", "> quoted\n", quote(9)},
		{"an empty block quote", "Text.\n", ">\n", quote(9)},
		{"a type GitHub hasn't", "Text.\n", "> [!FOO]\n> Text.\n",
			"TUTORIAL.md:9: GitHub has no alert [!FOO], so it renders a block quote, which the site doesn't render"},
		{"another type", "Text.\n", "> [!TIP]\n> Text.\n", "TUTORIAL.md:9: the line starts the alert [!TIP], and the site renders only [!NOTE]"},
		{"another type in lower case", "Text.\n", "> [!warning]\n> Text.\n",
			"TUTORIAL.md:9: the line starts the alert [!warning], and the site renders only [!NOTE]"},
		// An error about the marker gives the marker's line, after any
		// blank line of the block quote.
		{"another type after a blank line", "Text.\n", ">\n> [!TIP]\n> Text.\n",
			"TUTORIAL.md:10: the line starts the alert [!TIP], and the site renders only [!NOTE]"},
		{"a type GitHub hasn't, after a blank line", "Text.\n", ">\n> [!FOO]\n> Text.\n",
			"TUTORIAL.md:10: GitHub has no alert [!FOO], so it renders a block quote, which the site doesn't render"},
		{"text after the marker, after a blank line", "Text.\n", ">\n> [!NOTE] Text.\n",
			"TUTORIAL.md:10: the line has text after [!NOTE], so GitHub renders a block quote, not an alert, which the site doesn't render"},
		{"no text, after a blank line", "Text.\n", ">\n> [!NOTE]\n",
			"TUTORIAL.md:10: the alert has no text, so GitHub renders a block quote, which the site doesn't render"},
		// GitHub renders a marker of another type with no text after it as
		// a block quote, too, so it is no alert of that type.
		{"another type with no text", "Text.\n", "> [!TIP]\n", noText},
		{"text after the marker", "Text.\n", "> [!NOTE] Text.\n",
			"TUTORIAL.md:9: the line has text after [!NOTE], so GitHub renders a block quote, not an alert, which the site doesn't render"},
		{"no text", "Text.\n", "> [!NOTE]\n", noText},
		{"no text but a blank line", "Text.\n", "> [!NOTE]\n>\n", noText},
		{"in a list item", "Text.\n", "- > [!NOTE]\n  > Text.\n", quote(9)},
		{"in a block quote", "Text.\n", "> > [!NOTE]\n> > Text.\n", quote(9)},
		{"in the intro, in a block quote", "> > [!NOTE]\n> > Text.\n", "Text.\n", quote(3)},
		{"a list in it", "Text.\n", "> [!NOTE]\n> One.\n>\n> - item\n",
			"<p>Text.</p>\n<div class=\"alert alert-note\" role=\"note\">\n<p class=\"alert-title\">Note</p>\n<p>One.</p>\n<ul>\n<li>item</li>\n</ul>\n</div>\n"},
		{"a code block in it", "Text.\n", "> [!NOTE]\n> One.\n>\n> ```\n> go test\n> ```\n",
			"TUTORIAL.md:12: the line starts a code block in an alert, which the site renders with paragraphs and lists alone"},
		{"a block quote in it", "Text.\n", "> [!NOTE]\n> One.\n>\n> > Two.\n", quote(12)},
		{"a heading in it", "Text.\n", "> [!NOTE]\n> ### Sub\n",
			"TUTORIAL.md:10: the line starts a heading other than a step's or a part's, which the site doesn't render"},
		{"emphasis in it", "Text.\n", "> [!NOTE]\n> *So*.\n", "TUTORIAL.md:10: the line has emphasis, which the site doesn't render"},
	} {
		t.Run(c.name, func(t *testing.T) {
			intro, s, err := parseDoc(t, tutorialDoc(c.intro, c.body), nil)
			var got string
			if err != nil {
				got = err.Error()
			} else {
				var b strings.Builder
				writeBlocks(&b, intro, nil, nil)
				writeBlocks(&b, s.blocks, nil, nil)
				got = b.String()
			}
			if got != c.want {
				t.Errorf("got %q, want %q", got, c.want)
			}
		})
	}
	// An alert's block that is no paragraph is named for its kind; no
	// block of a kind but a list and a code block gets past unread, and
	// the rest are named alike.
	for _, c := range []struct {
		n    ast.Node
		want string
	}{
		{ast.NewList('-'), "a list"},
		{ast.NewFencedCodeBlock(nil), "a code block"},
		{ast.NewHTMLBlock(ast.HTMLBlockType2), "a block other than a paragraph"},
	} {
		if got := blockName(c.n); got != c.want {
			t.Errorf("blockName(%s) = %q, want %q", c.n.Kind(), got, c.want)
		}
	}
	// Under a part's heading is one paragraph at most, and an alert is
	// none.
	if _, _, _, err := splitDoc("# T\n\n# Part 1: P\n\n> [!NOTE]\n> Text.\n\n## 1. One\n"); err == nil || err.Error() != quote(5) {
		t.Errorf("an alert under a part's heading: got %v, want %q", err, quote(5))
	}
}

// TestHandleSpans: a code span that names one of the step's names to keep
// is boxed as a handle, in a paragraph, a list item, a bold term and an
// alert, whatever the sentence means by it; one that names a file of the
// step is a reference to the file, even where it names a name to keep too;
// one in a link's text is code alone; and any other is code.
func TestHandleSpans(t *testing.T) {
	files := []*file{stepFile("evaluate_test.go")}
	names := map[string]bool{"evaluate": true, "sheet": true, "evaluate_test.go": true}
	handle := func(name string) string {
		return `<button class="handle" data-name="` + name + `"><code>` + name + `</code></button>`
	}
	ref := `<span class="ref" role="button" tabindex="0" data-file="evaluate_test.go"><code>evaluate_test.go</code></span>`
	for _, c := range []struct{ body, want string }{
		{"The test `evaluate` runs on the corpus `sheet`.\n",
			"<p>The test " + handle("evaluate") + " runs on the corpus " + handle("sheet") + ".</p>\n"},
		{"`values.txt`, `sheet.Eval` and `Evaluate`.\n", "<p><code>values.txt</code>, <code>sheet.Eval</code> and <code>Evaluate</code>.</p>\n"},
		{"See `evaluate_test.go`.\n", "<p>See " + ref + ".</p>\n"},
		{"[`evaluate`](README.md)\n", `<p><a href="` + sourceBase + `README.md"><code>evaluate</code></a></p>` + "\n"},
		{"**`evaluate`**\n", `<p><strong class="term">` + handle("evaluate") + "</strong></p>\n"},
		// A span is boxed by its text alone, whatever the sentence means by
		// it, so the doc names the package sheet otherwise.
		{"The package `sheet` has a bug.\n", "<p>The package " + handle("sheet") + " has a bug.</p>\n"},
		{"- `evaluate`\n  - `sheet`\n", "<ul>\n<li>" + handle("evaluate") + "\n<ul>\n<li>" + handle("sheet") + "</li>\n</ul>\n</li>\n</ul>\n"},
		{"> [!NOTE]\n> Names to keep: the test `evaluate`.\n",
			"<div class=\"alert alert-note\" role=\"note\">\n<p class=\"alert-title\">Note</p>\n<p>Names to keep: the test " + handle("evaluate") + ".</p>\n</div>\n"},
	} {
		_, s, err := parseDoc(t, tutorialDoc("Text.\n", c.body), files)
		if err != nil {
			t.Fatal(err)
		}
		var b strings.Builder
		writeBlocks(&b, s.blocks, files, names)
		if b.String() != c.want {
			t.Errorf("%q renders as\n%s\nwant\n%s", c.body, b.String(), c.want)
		}
	}
}

// TestNamesToKeep: a registry's names to keep are its corpora, by the
// directories of its corpus types and of its suites' raw inputs; its
// tests, the converters and the suites; and its hypotheses and its cross-checks; each
// with the word for its kind, as the doc names it. A corpus check, a flaw, a property
// and a perturbation are none, and a step with no registry has none. A
// converter's corpora are corpus types', as every step's registry shows, so
// the names to keep have them.
func TestNamesToKeep(t *testing.T) {
	r := &registry.Registry{
		Flaws:      []registry.Flaw{{Name: "circular"}},
		Properties: []registry.Property{{Name: "cyclic"}},
		Types:      []registry.Type{{Dir: "csv", Perturbations: []registry.Perturbation{{Name: "looped"}}}},
		Converters: []registry.Converter{
			{Name: "import", File: true, Corpora: []string{"csv"}},
			{Name: "parse", Corpora: []string{"csv", "sheet"}},
		},
		Suites: []registry.Suite{{Name: "evaluate", Corpora: []string{"csv", "sheet"}}},
		Checks: []registry.Check{
			{Name: "parse-ignores-cycles", Hypothesis: &registry.Hypothesis{Property: "cyclic"}},
			{Name: "every-cell-parsed"},
			{Name: "evaluators-agree", CrossCheck: &registry.CrossCheck{Tests: []string{"evaluate", "evaluate-iterative"}}},
		},
	}
	want := map[string][]string{
		"csv":                  {"corpus"},
		"evaluate":             {"test"},
		"evaluators-agree":     {"cross-check"},
		"import":               {"file converter"},
		"parse":                {"value converter"},
		"parse-ignores-cycles": {"hypothesis"},
		"sheet":                {"corpus"},
	}
	if got := nameKinds(r); !maps.EqualFunc(got, want, slices.Equal) {
		t.Errorf("nameKinds = %v, want %v", got, want)
	}
	if got := slices.Sorted(maps.Keys(namesToKeep(r))); !slices.Equal(got, slices.Sorted(maps.Keys(want))) {
		t.Errorf("namesToKeep = %v, want %v", got, slices.Sorted(maps.Keys(want)))
	}
	if got := namesToKeep(nil); len(got) != 0 {
		t.Errorf("namesToKeep of no registry = %v, want none", got)
	}
	for k := range tutorialSteps(t) {
		r := stepRegistry(t, k)
		if r == nil {
			continue
		}
		dirs := map[string]bool{}
		for _, ty := range r.Types {
			dirs[ty.Dir] = true
		}
		for _, l := range r.Converters {
			for _, c := range l.Corpora {
				if !dirs[c] {
					t.Errorf("%s's converter %s reaches the corpus %s, which is no corpus type's", stepDir(k), l.Name, c)
				}
			}
		}
	}
}

// TestCommonMark: the site reads the doc as CommonMark, as a reader of its
// own didn't (#119). Each of these forms, which that reader read
// otherwise, is refused as the block or the inline Markdown it is, or
// rendered as CommonMark has it.
func TestCommonMark(t *testing.T) {
	for _, c := range []struct {
		name, body string
		want       string // the error, or the section as the site renders it
	}{
		{"spaced thematic break", "- - -\n",
			"TUTORIAL.md:9: the line starts a thematic break, which the site doesn't render"},
		// A "- " under a paragraph's line is a setext heading's underline;
		// an empty item starts no list within a paragraph.
		{"setext heading of a dash", "Text\n- \n",
			"TUTORIAL.md:10: the line starts a heading other than a step's or a part's, which the site doesn't render"},
		{"HTML within a paragraph", "Text\n<div>\n",
			"TUTORIAL.md:10: the line starts an HTML block, which the site doesn't render"},
		{"nested list", "- Outer\n  - Inner\n", "<ul>\n<li>Outer\n<ul>\n<li>Inner</li>\n</ul>\n</li>\n</ul>\n"},
		{"item after a tab", "-\titem\n", "<ul>\n<li>item</li>\n</ul>\n"},
		{"autolink starting a paragraph", "<https://example.com> is the site.\n",
			"TUTORIAL.md:9: the line has an autolink, which the site doesn't render"},
		{"autolink within a line", "The site is\nat <https://example.com>.\n",
			"TUTORIAL.md:10: the line has an autolink, which the site doesn't render"},
		// A line under an item, four columns or more past its text, goes
		// on with the item's paragraph.
		{"deep continuation", "- Outer\n      ### not a heading\n", "<ul>\n<li>Outer ### not a heading</li>\n</ul>\n"},
		// After a blank line, a line indented to an item's text is a
		// paragraph of the item, which makes the list loose.
		{"loose item", "- Outer\n\n    more outer text\n", "<ul>\n<li><p>Outer</p><p>more outer text</p></li>\n</ul>\n"},
		// A link's destination ends before a backtick past it can pair
		// with one inside it.
		{"backtick in a link's destination", "[a](x`y) b`\n", `<p><a href="` + sourceBase + "x%60y\">a</a> b`</p>\n"},
	} {
		t.Run(c.name, func(t *testing.T) {
			_, s, err := parseDoc(t, tutorialDoc("Text.\n", c.body), nil)
			var got string
			if err != nil {
				got = err.Error()
			} else {
				var b strings.Builder
				writeBlocks(&b, s.blocks, nil, nil)
				got = b.String()
			}
			if got != c.want {
				t.Errorf("got %q, want %q", got, c.want)
			}
		})
	}
}

// TestUnreadInline: inline Markdown the site doesn't render is refused,
// with its line, in a step's prose, a list item, a link's text, a step's
// title, the paragraph under a part's heading, and the doc's title, whose
// text GitHub ids it by: emphasis, an image, an autolink, inline HTML, a
// hard line break, and a link's title.
func TestUnreadInline(t *testing.T) {
	refused := func(no int, what string) string {
		return fmt.Sprintf("TUTORIAL.md:%d: the line has %s, which the site doesn't render", no, what)
	}
	for _, c := range []struct{ name, doc, want string }{
		{"emphasis", tutorialDoc("Text.\n", "*So* it runs.\n"), refused(9, "emphasis")},
		{"emphasis of underscores", tutorialDoc("Text.\n", "It\nruns _so_.\n"), refused(10, "emphasis")},
		{"image", tutorialDoc("Text.\n", "![a sheet](sheet.png)\n"), refused(9, "an image")},
		{"autolink", tutorialDoc("Text.\n", "<https://example.com>\n"), refused(9, "an autolink")},
		{"inline HTML", tutorialDoc("Text.\n", "A <b>bold</b> claim.\n"), refused(9, "inline HTML")},
		{"hard line break of spaces", tutorialDoc("Text.\n", "One  \ntwo\n"), refused(9, "a hard line break")},
		{"hard line break of a backslash", tutorialDoc("Text.\n", "One\\\ntwo\n"), refused(9, "a hard line break")},
		{"link's title", tutorialDoc("Text.\n", "[a](README.md \"the readme\")\n"), refused(9, "a link's title")},
		{"emphasis in a list item", tutorialDoc("Text.\n", "- *So*\n"), refused(9, "emphasis")},
		{"emphasis in a nested item", tutorialDoc("Text.\n", "- Outer\n  - *So*\n"), refused(10, "emphasis")},
		{"emphasis in a link's text", tutorialDoc("Text.\n", "[*a*](README.md)\n"), refused(9, "emphasis")},
		{"emphasis in the intro", tutorialDoc("*So*.\n", "Text.\n"), refused(3, "emphasis")},
		{"emphasis in a step's title", "# T\n\n# Part 1: P\n\n## 1. A *step*\n", refused(5, "emphasis")},
		{"emphasis under a part", "# T\n\n# Part 1: P\n\n*So*.\n\n## 1. One\n", refused(5, "emphasis")},
		{"an autolink in the title", "# Tutorial <https://example.com>\n\n# Part 1: P\n\n## 1. One\n", refused(1, "an autolink")},
		{"an image in the title", "# Tutorial ![a sheet](sheet.png)\n\n# Part 1: P\n\n## 1. One\n", refused(1, "an image")},
	} {
		t.Run(c.name, func(t *testing.T) {
			d, intro, steps, err := splitDoc(c.doc)
			if err == nil {
				s := &steps[0]
				s.dir = "step01"
				if _, err = parseBlocks(s, d, s.body); err == nil {
					_, err = parseBlocks(&step{}, d, intro)
				}
			}
			if err == nil || err.Error() != c.want {
				t.Errorf("got %v, want %q", err, c.want)
			}
		})
	}
}

// slugCases are headings' texts, each with the id GitHub's Markdown API
// gave the heading, in a file's rendering, on 2026-12-11.
var slugCases = []struct{ text, id string }{
	{"Part 1: Building the matrix", "part-1-building-the-matrix"},
	{"3. Foo  Bar", "3-foo--bar"},
	{"4. Foo - Bar", "4-foo---bar"},
	{"5. Ünïcödé ÄB", "5-ünïcödé-äb"},
	{`6. under_score and a.b, c/d (e) [f] {g} 'h' "i" !?`, "6-under_score-and-ab-cd-e-f-g-h-i-"},
	{"7. Emoji 😄 and :smile: shortcode", "7-emoji--and-smile-shortcode"},
	{"8. Tab\tinside", "8-tabinside"},
	{"9. nbsp\u00a0here", "9-nbsphere"},
	{"10. En – dash — em ‐ hyphen", "10-en--dash--em--hyphen"},
	{"11. Digits ٣ and ½ and Ⅻ and ‿ tie", "11-digits-٣-and--and-ⅻ-and-‿-tie"},
	{"12. İstanbul ẞtraße ΣΑΣ", "12-i\u0307stanbul-ßtraße-σασ"},
	{"13. Combining e\u0301 (e + U+0301)", "13-combining-e\u0301-e--u0301"},
	{"14. Ends in a hyphen -", "14-ends-in-a-hyphen--"},
	{"15. Ｆｕｌｌｗｉｄｔｈ and 漢字 and ㋐ and Ⓐ", "15-ｆｕｌｌｗｉｄｔｈ-and-漢字-and--and-ⓐ"},
	{"16. Zero\u200dwidth, non\u200cjoiner and soft\u00adhyphen", "16-zero\u200dwidth-non\u200cjoiner-and-softhyphen"},
}

// TestSlug: a heading's id is the one GitHub gives it, for each of
// slugCases.
func TestSlug(t *testing.T) {
	for _, c := range slugCases {
		if got := slug(c.text); got != c.id {
			t.Errorf("slug(%q) = %q, want GitHub's %q", c.text, got, c.id)
		}
	}
}

// headingIDsDoc is the doc of TestHeadingIDs, whose ids GitHub's Markdown
// API gave on 2026-12-11.
const headingIDsDoc = "# 2. [Two](README.md)\n\n# Part 1: P\n\n## 1. Run `go test` &amp; read **it** \\* now\n\n" +
	"### 2. [Two](README.md)\n\n### Repeat\n\n### Repeat\n\n### Repeat-1\n\n### Repeat\n\n## 2. Two\n\nText.\n"

// TestHeadingIDs: each heading has the id GitHub gives it, from the text
// it renders as, a link's text included, in order: a repeat takes the first of -1, -2 and so on
// that no heading before it has. Its page is the intro for the title's and
// a part's, and its page for a step's, and the page gives the heading the
// id.
func TestHeadingIDs(t *testing.T) {
	d, _, steps, err := splitDoc(headingIDsDoc)
	if err != nil {
		t.Fatal(err)
	}
	want := map[string]string{
		"2-two":                       "intro.html",
		"part-1-p":                    "intro.html",
		"1-run-go-test--read-it--now": "step01.html",
		"2-two-1":                     "",
		"repeat":                      "",
		"repeat-1":                    "",
		"repeat-1-1":                  "",
		"repeat-2":                    "",
		"2-two-2":                     "step02.html",
	}
	if !maps.Equal(d.pages, want) {
		t.Errorf("the headings' pages, by id, are %v, want %v", d.pages, want)
	}
	if d.title != "2-two" || steps[0].part.id != "part-1-p" || steps[0].id != "1-run-go-test--read-it--now" || steps[1].id != "2-two-2" {
		t.Errorf("the title's id is %q, the part's %q, and the steps' %q and %q", d.title, steps[0].part.id, steps[0].id, steps[1].id)
	}
	steps[0].dir, steps[1].dir = "step01", "step02"
	for _, c := range []struct{ page, want string }{
		{introPage(d.title, nil, steps), `<h1 id="2-two">Tutorial</h1>`},
		{stepPage(steps, 1), `<h1 id="2-two-2">Two</h1>`},
	} {
		if !strings.Contains(c.page, c.want) {
			t.Errorf("the page has no %s", c.want)
		}
	}
}

// TestHeadingWithNoID: a heading whose slug is empty has no id, as GitHub
// gives it none, but counts toward a repeat's: the next takes -1, as
// GitHub's Markdown API gave on 2026-12-11.
func TestHeadingWithNoID(t *testing.T) {
	d, _, steps, err := splitDoc("# 🎉\n\n# Part 1: P\n\n## 1. One\n\n### 🎉\n")
	if err != nil {
		t.Fatal(err)
	}
	if _, ok := d.pages["-1"]; d.title != "" || !ok {
		t.Errorf("the title's id is %q, and the pages, by id, are %v; want no id and -1's", d.title, d.pages)
	}
	if page := introPage(d.title, nil, steps); !strings.Contains(page, "<h1>Tutorial</h1>") {
		t.Errorf("the intro's heading has an id, where the title has none")
	}
}

// TestPortableLinks: a link lands where it does on GitHub. One of a URL
// scheme GitHub links goes where it says, in any case, and so does a
// network path. An anchor goes to the page of the heading
// GitHub gives that id, at the id: another step's page, the step's own,
// or the intro, for the title's and a part's, and a repeated heading's id
// is told apart as GitHub tells it, from the paragraph under a part to a
// step's heading after it, too. A destination is read with its backslash
// escapes and character references resolved, an escaped & starting one
// too, as GitHub's Markdown API resolved #1-a\&#45;step to #1-a-step on
// 2026-12-11; and an anchor names its heading percent-encoded too, as a
// browser finds it. Any other link is to a path in the repository, its
// fragment with it, from the repository's root where it starts with a
// slash, as github.com linked /docs/contributing/test.md in moby/moby's
// hack/README.md to its blob at the root on 2026-12-11.
func TestPortableLinks(t *testing.T) {
	doc := "# 2. Another\n\nSee [the step](#2-another-1).\n\n# Part 1: A part\n\nIt leads to [another](#2-another-1).\n\n## 1. A step\n\n" +
		"[a](mailto:a@b.example) [b](https://example.com/x?y#z) [c](xmpp:a@b.example) [d](README.md) [e](walkthrough/README.md#a-section)\n\n" +
		"[f](#2-another-1) [g](#1-a-step) [h](#2-another) [i](#part-1-a-part)\n\n" +
		"[j](#1-a\\-step) [k](#1-a&#45;step) [l](#1%2Da-step) [m](mailto&#58;a@b.example) [n](#1-a\\&#45;step)\n\n" +
		"[o](HTTPS://example.com) [p](github-mac:x) [q](//example.com/x) [r](/README.md) [s](/walkthrough/README.md#a-section) [t](README.md?plain=1)\n\n## 2. Another\n\nText.\n"
	d, introNodes, steps, err := splitDoc(doc)
	if err != nil {
		t.Fatal(err)
	}
	s := &steps[0]
	s.dir = "step01"
	intro, err := parseBlocks(&step{}, d, introNodes)
	if err != nil {
		t.Fatal(err)
	}
	if s.blocks, err = parseBlocks(s, d, s.body); err != nil {
		t.Fatal(err)
	}
	for _, c := range []struct{ got, want string }{
		{proseHTML(d, intro[0].node, nil, nil, nil), `See <a href="step02.html#2-another-1">the step</a>.`},
		{proseHTML(d, s.part.text, nil, nil, nil), `It leads to <a href="step02.html#2-another-1">another</a>.`},
		{proseHTML(d, s.blocks[0].node, nil, nil, nil), `<a href="mailto:a@b.example">a</a> <a href="https://example.com/x?y#z">b</a> <a href="xmpp:a@b.example">c</a> ` +
			`<a href="` + sourceBase + `README.md">d</a> <a href="` + sourceBase + `walkthrough/README.md#a-section">e</a>`},
		{proseHTML(d, s.blocks[1].node, nil, nil, nil), `<a href="step02.html#2-another-1">f</a> <a href="step01.html#1-a-step">g</a> ` +
			`<a href="intro.html#2-another">h</a> <a href="intro.html#part-1-a-part">i</a>`},
		{proseHTML(d, s.blocks[2].node, nil, nil, nil), `<a href="step01.html#1-a-step">j</a> <a href="step01.html#1-a-step">k</a> ` +
			`<a href="step01.html#1-a-step">l</a> <a href="mailto:a@b.example">m</a> <a href="step01.html#1-a-step">n</a>`},
		{proseHTML(d, s.blocks[3].node, nil, nil, nil), `<a href="HTTPS://example.com">o</a> <a href="github-mac:x">p</a> <a href="//example.com/x">q</a> ` +
			`<a href="` + sourceBase + `README.md">r</a> <a href="` + sourceBase + `walkthrough/README.md#a-section">s</a> <a href="` + sourceBase + `README.md?plain=1">t</a>`},
	} {
		if c.got != c.want {
			t.Errorf("got\n%s\nwant\n%s", c.got, c.want)
		}
	}
}

// TestUnknownAnchor: a link to an anchor that names no heading, by the id
// GitHub gives it, is refused, with its line, wherever the doc has links:
// in a step's prose, the intro, the paragraph under a part, and the doc's
// title. An empty anchor names no heading, though GitHub's slug of a
// heading is empty.
func TestUnknownAnchor(t *testing.T) {
	refused := func(no int, anchor string) string {
		return fmt.Sprintf("TUTORIAL.md:%d: the link to %s names no heading by the id GitHub gives it", no, anchor)
	}
	for _, c := range []struct{ name, doc, want string }{
		{"in a step's prose", tutorialDoc("Text.\n", "See\n[it](#nowhere).\n"), refused(10, "#nowhere")},
		{"in a list item", tutorialDoc("Text.\n", "- Outer\n  - [it](#nowhere)\n"), refused(10, "#nowhere")},
		{"in a link's text", tutorialDoc("Text.\n", "[it `x`](#nowhere)\n"), refused(9, "#nowhere")},
		{"in the intro", tutorialDoc("See [it](#nowhere).\n", "Text.\n"), refused(3, "#nowhere")},
		{"under a part", "# T\n\n# Part 1: P\n\nSee [it](#nowhere).\n\n## 1. One\n", refused(5, "#nowhere")},
		{"in capitals", tutorialDoc("Text.\n", "[it](#Tutorial)\n"), refused(9, "#Tutorial")},
		{"empty", tutorialDoc("Text.\n", "[it](#)\n"), refused(9, "#")},
		{"empty, though a heading has an empty slug", "# 🎉\n\n# Part 1: P\n\n## 1. One\n\n[it](#)\n", refused(7, "#")},
		{"in the title", "# See [it](#nowhere)\n\n# Part 1: P\n\n## 1. One\n", refused(1, "#nowhere")},
		{"escaped", tutorialDoc("Text.\n", "[it](#no\\-where)\n"), refused(9, "#no-where")},
		{"an escaped backslash", tutorialDoc("Text.\n", "[it](#1-a\\\\&#45;step)\n"), refused(9, `#1-a\-step`)},
	} {
		t.Run(c.name, func(t *testing.T) {
			d, intro, steps, err := splitDoc(c.doc)
			if err == nil {
				s := &steps[0]
				s.dir = "step01"
				if _, err = parseBlocks(s, d, s.body); err == nil {
					_, err = parseBlocks(&step{}, d, intro)
				}
			}
			if err == nil || err.Error() != c.want {
				t.Errorf("got %v, want %q", err, c.want)
			}
		})
	}
}

// TestTitleLink: a step's title has no link, since the site writes it
// inside links of its own to the step, in the intro and the pager, and
// HTML has no place for a link inside a link. One is refused at its
// heading's line, inside a bold term too, and before the link's anchor is
// checked. A part's title, plain text, has none either.
func TestTitleLink(t *testing.T) {
	refused := "a step's title has no link, since the site writes it inside links of its own to the step"
	for _, c := range []struct{ name, doc, want string }{
		{"a link", "# T\n\n# Part 1: P\n\n## 1. Read [the report](README.md)\n\nText.\n", "TUTORIAL.md:5: " + refused},
		{"a link in a bold term", "# T\n\n# Part 1: P\n\nIntro.\n\n## 1. Read **[the report](README.md)**\n", "TUTORIAL.md:7: " + refused},
		{"a later step's anchor", "# T\n\n# Part 1: P\n\n## 1. Before [two](#2-two)\n\nText.\n\n## 2. Two\n", "TUTORIAL.md:5: " + refused},
		{"an anchor naming no heading", "# T\n\n# Part 1: P\n\n## 1. See [it](#nowhere)\n", "TUTORIAL.md:5: " + refused},
		{"a part's", "# T\n\n# Part 1: Reading [the report](README.md)\n\n## 1. One\n",
			"TUTORIAL.md:3: a part's title is plain text, with no code span, emphasis, link, image or HTML"},
	} {
		t.Run(c.name, func(t *testing.T) {
			if _, _, _, err := splitDoc(c.doc); err == nil || err.Error() != c.want {
				t.Errorf("got %v, want %q", err, c.want)
			}
		})
	}
}

// TestUnlinkedLinks: a link that goes nowhere GitHub's goes is refused,
// with its line: one of a scheme GitHub renders as plain text, as its
// Markdown API rendered tel:, javascript:, ftp:, data: and irc: on
// 2026-12-11; one with an empty destination; a network path with no host;
// a backslash outside a URL; and a path that, without its fragment and
// query and percent-decoded, isn't a plain path below the repository's
// root: the root, a path above it, or one with an empty, . or .. element,
// a backslash, or an encoded slash.
func TestUnlinkedLinks(t *testing.T) {
	plain := func(no int, dest string) string {
		return fmt.Sprintf("TUTORIAL.md:%d: the link to %s has a scheme GitHub renders as plain text, with no link", no, dest)
	}
	empty := func(no int) string { return fmt.Sprintf("TUTORIAL.md:%d: the link has an empty destination", no) }
	const notPlain = " is no plain path in the repository"
	for _, c := range []struct{ name, doc, want string }{
		{"tel", tutorialDoc("Text.\n", "Call\n[us](tel:+15550100).\n"), plain(10, "tel:+15550100")},
		{"javascript", tutorialDoc("Text.\n", "[run](javascript:alert(1))\n"), plain(9, "javascript:alert(1)")},
		{"ftp, in capitals", tutorialDoc("Text.\n", "[get](FTP://example.com/x)\n"), plain(9, "FTP://example.com/x")},
		{"data, in a list item", tutorialDoc("Text.\n", "- [see](data:text/plain,x)\n"), plain(9, "data:text/plain,x")},
		{"irc, in the intro", tutorialDoc("[chat](irc://example.com/x)\n", "Text.\n"), plain(3, "irc://example.com/x")},
		{"an empty destination", tutorialDoc("Text.\n", "[it]()\n"), empty(9)},
		{"an empty destination in brackets", tutorialDoc("Text.\n", "[it](<>)\n"), empty(9)},
		{"an empty destination under a part", "# T\n\n# Part 1: P\n\nSee [it]().\n\n## 1. One\n", empty(5)},
		{"a network path with no host", tutorialDoc("Text.\n", "[it](//)\n"), "TUTORIAL.md:9: the link to // has no host after its //"},
		{"a network path of three slashes", tutorialDoc("Text.\n", "[it](///x)\n"), "TUTORIAL.md:9: the link to ///x has no host after its //"},
		{"a network path of a fragment", tutorialDoc("Text.\n", "[it](//#a)\n"), "TUTORIAL.md:9: the link to //#a has no host after its //"},
		{"a network path of a query", tutorialDoc("Text.\n", "[it](//?x)\n"), "TUTORIAL.md:9: the link to //?x has no host after its //"},
		{"a network path of a user", tutorialDoc("Text.\n", "[it](//@example.com)\n"), "TUTORIAL.md:9: the link to //@example.com has no host after its //"},
		{"a network path of a port", tutorialDoc("Text.\n", "[it](//:80/x)\n"), "TUTORIAL.md:9: the link to //:80/x has no host after its //"},
		{"an encoded backslash", tutorialDoc("Text.\n", "[it](walkthrough%5CREADME.md)\n"), "TUTORIAL.md:9: the link to walkthrough%5CREADME.md" + notPlain},
		{"an encoded slash", tutorialDoc("Text.\n", "[it](walkthrough%2FREADME.md)\n"), "TUTORIAL.md:9: the link to walkthrough%2FREADME.md" + notPlain},
		{"a backslash for a host", tutorialDoc("Text.\n", "[it](/\\example.com)\n"), `TUTORIAL.md:9: the link to /\example.com has a backslash, which a browser reads as a slash`},
		{"a backslash in a path", tutorialDoc("Text.\n", "[it](walkthrough\\README.md)\n"), `TUTORIAL.md:9: the link to walkthrough\README.md has a backslash, which a browser reads as a slash`},
		{"the root", tutorialDoc("Text.\n", "[it](/)\n"), "TUTORIAL.md:9: the link to /" + notPlain},
		{"the root with a fragment", tutorialDoc("Text.\n", "[it](/#a)\n"), "TUTORIAL.md:9: the link to /#a" + notPlain},
		{"the root by a dot", tutorialDoc("Text.\n", "[it](./?x)\n"), "TUTORIAL.md:9: the link to ./?x" + notPlain},
		{"the root, percent-encoded", tutorialDoc("Text.\n", "[it](%2e)\n"), "TUTORIAL.md:9: the link to %2e" + notPlain},
		{"above the root", tutorialDoc("Text.\n", "[it](../README.md)\n"), "TUTORIAL.md:9: the link to ../README.md" + notPlain},
		{"above the root from a slash", tutorialDoc("Text.\n", "[it](/../README.md)\n"), "TUTORIAL.md:9: the link to /../README.md" + notPlain},
		{"above the root by a detour", tutorialDoc("Text.\n", "[it](walkthrough/../../x.md)\n"), "TUTORIAL.md:9: the link to walkthrough/../../x.md" + notPlain},
		{"above the root, percent-encoded", tutorialDoc("Text.\n", "[it](%2e%2E/README.md)\n"), "TUTORIAL.md:9: the link to %2e%2E/README.md" + notPlain},
		{"a dot element", tutorialDoc("Text.\n", "[it](./README.md)\n"), "TUTORIAL.md:9: the link to ./README.md" + notPlain},
		{"a dot-dot element inside", tutorialDoc("Text.\n", "[it](walkthrough/../README.md)\n"), "TUTORIAL.md:9: the link to walkthrough/../README.md" + notPlain},
		{"an empty element", tutorialDoc("Text.\n", "[it](walkthrough//README.md)\n"), "TUTORIAL.md:9: the link to walkthrough//README.md" + notPlain},
		{"a trailing slash", tutorialDoc("Text.\n", "[it](walkthrough/)\n"), "TUTORIAL.md:9: the link to walkthrough/" + notPlain},
		{"a stray percent", tutorialDoc("Text.\n", "[it](100%.md)\n"), "TUTORIAL.md:9: the link to 100%.md" + notPlain},
	} {
		t.Run(c.name, func(t *testing.T) {
			d, intro, steps, err := splitDoc(c.doc)
			if err == nil {
				s := &steps[0]
				s.dir = "step01"
				if _, err = parseBlocks(s, d, s.body); err == nil {
					_, err = parseBlocks(&step{}, d, intro)
				}
			}
			if err == nil || err.Error() != c.want {
				t.Errorf("got %v, want %q", err, c.want)
			}
		})
	}
}

// TestKnownGaps records what the site does today where the reviews of
// #145 found it wrong, waiting on #119.
func TestKnownGaps(t *testing.T) {
	// A fence on a list item's line is refused for the item's closing
	// fence, which docmark, reading no containers, takes for a fence that
	// never closes, not as a code block in a list item.
	_, _, _, err := splitDoc(tutorialDoc("Text.\n", "- ```\n  x\n  ```\n"))
	if want := "TUTORIAL.md:11: the code block never closes"; err == nil || err.Error() != want {
		t.Errorf("got %v, want today's %q", err, want)
	}
}

// TestIntroPage: the intro renders its prose, any unmarked code block, and
// a link to step 1, with no table of contents or pane explanation.
func TestIntroPage(t *testing.T) {
	intro, _, err := parseDoc(t, tutorialDoc("Welcome.\n\n```\n  | A |\n```\n", "Text.\n"), nil)
	if err != nil {
		t.Fatal(err)
	}
	p := &part{num: 1, title: "A part"}
	steps := []step{{num: 1, dir: "step01", title: "A step", part: p}}
	page := introPage("", intro, steps)
	for _, want := range []string{
		"<p>Welcome.</p>",
		`<pre class="intro-code"><code>  | A |`,
		`<a rel="next" href="step01.html">Start with step 1 →</a>`,
	} {
		if !strings.Contains(page, want) {
			t.Errorf("the intro page lacks %q:\n%s", want, page)
		}
	}
	if strings.Contains(page, "<ol") || strings.Contains(page, `class="hint"`) {
		t.Errorf("the intro page has a ToC or pane hint:\n%s", page)
	}
}

// TestDefaultOut: the site is written under -repo unless -out names where.
func TestDefaultOut(t *testing.T) {
	if got, want := outFor("/repo", ""), filepath.Join("/repo", "walkthrough", "site", "public"); got != want {
		t.Errorf("outFor with no -out = %q, want %q", got, want)
	}
	if got := outFor("/repo", "elsewhere"); got != "elsewhere" {
		t.Errorf("outFor with -out elsewhere = %q, want it", got)
	}
}
