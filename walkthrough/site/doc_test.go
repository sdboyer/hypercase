package main

import (
	"fmt"
	"os"
	"path/filepath"
	"strings"
	"testing"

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
	return proseHTML(s.blocks[0].src, s.blocks[0].node, files, nil)
}

// section returns the step's prose, body, as the site renders it.
func section(t *testing.T, body string) string {
	t.Helper()
	_, s, err := parseDoc(t, tutorialDoc("Text.\n", body), nil)
	if err != nil {
		t.Fatal(err)
	}
	var b strings.Builder
	writeBlocks(&b, s.blocks, nil)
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
		{"intro commands", "Run it:\n\n```\ngo test\n```\n", "Text.\n",
			"TUTORIAL.md:5: the intro has a code block, and the site shows code only in a step's files pane"},
		{"intro source", "The test:\n\n" + marker + "```go\npackage step01\n```\n", "Text.\n",
			"TUTORIAL.md:5: the intro has a code block, and the site shows code only in a step's files pane"},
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
			_, s, err := parseDoc(t, tutorialDoc(c.intro, c.body), []*file{stepFile("evaluate_test.go")})
			switch {
			case c.want == "" && err != nil:
				t.Fatalf("got %v, want no error", err)
			case c.want != "" && (err == nil || err.Error() != c.want):
				t.Fatalf("got %v, want %q", err, c.want)
			case c.want == "" && s.blocks[len(s.blocks)-1].file != shellFile:
				t.Errorf("the block points to %q, want the commands", s.blocks[len(s.blocks)-1].file)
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
	} else if p, ok := intro[0].(*ast.Paragraph); !ok || proseHTML(d.src, p, nil, nil) != "Intro." {
		t.Errorf("the intro is a %s, not the paragraph %q", intro[0].Kind(), "Intro.")
	}
	var got []string
	for _, s := range steps {
		text := ""
		if s.part.text != nil {
			text = proseHTML(s.part.src, s.part.text, nil, nil)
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
		`title="1. Run go test &amp; read"`,
		"<h1>Run <code>go test</code> &amp; read</h1>",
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
// part's, a thematic break, a block quote, a list whose bullet is * or +,
// a numbered list, an HTML block, and an indented code block. Within a
// paragraph, each starts one as CommonMark has it: a line of = or - under
// one makes it a heading, a list item starts one only where it has text,
// and a numbered one only at 1, and an indented line is the paragraph's.
func TestUnreadMarkdown(t *testing.T) {
	for _, c := range []struct {
		name, intro, body string
		want              string // the error, or "" for none
	}{
		{"heading of the third level", "Text.\n", "### Sub\n", "TUTORIAL.md:9: the line starts a heading other than a step's or a part's, which the site doesn't render"},
		{"intro heading", "### Sub\n", "Text.\n", "TUTORIAL.md:3: the line starts a heading other than a step's or a part's, which the site doesn't render"},
		{"numbered list", "Text.\n", "1. one\n2. two\n", "TUTORIAL.md:9: the line starts a numbered list, which the site doesn't render"},
		{"numbered list from 2", "Text.\n", "2) two\n", "TUTORIAL.md:9: the line starts a numbered list, which the site doesn't render"},
		{"block quote", "Text.\n", "> quoted\n", "TUTORIAL.md:9: the line starts a block quote, which the site doesn't render"},
		{"indented code block", "Text:\n\n    indented\n", "Text.\n", "TUTORIAL.md:5: the line starts an indented code block, which the site doesn't render"},
		{"heading within a paragraph", "Text.\n", "Text\n### Sub\n", "TUTORIAL.md:10: the line starts a heading other than a step's or a part's, which the site doesn't render"},
		{"block quote within a paragraph", "Text.\n", "Text\n> quoted\n", "TUTORIAL.md:10: the line starts a block quote, which the site doesn't render"},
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
		{"block quote as a list item", "Text.\n", "- > quoted\n", "TUTORIAL.md:9: the line starts a block quote, which the site doesn't render"},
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
		{"block quote under a part", "Text.\n> quoted\n", "TUTORIAL.md:6: the line starts a block quote, which the site doesn't render"},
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
	page := stepPage([]step{*s}, 0)
	// A backslash a backslash escapes continues nothing.
	for _, l := range []string{`go test \`, `echo a\\`, "go vet"} {
		if !strings.Contains(page, `<span class="prompt">$ </span>`+l) {
			t.Errorf("%q has no prompt", l)
		}
	}
	if strings.Contains(page, `<span class="prompt">$ </span>  ./...`) {
		t.Error("the continuation line has a prompt")
	}
}

// TestInlineCodeSpans: a link or a bold term may have a code span inside
// it. In a bold term, a span that names a file is a reference to it; in a
// link's text, it is code alone, since a link holds no button.
func TestInlineCodeSpans(t *testing.T) {
	files := []*file{stepFile("evaluate_test.go")}
	ref := `<button class="ref" data-file="evaluate_test.go"><code>evaluate_test.go</code></button>`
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
		{"link", "The test, [`evaluate_test.go`](walkthrough/x.go):", true},
		{"no colon", "The test, `evaluate_test.go`.", true},
	} {
		t.Run(c.name, func(t *testing.T) {
			_, s, err := parseDoc(t, tutorialDoc("Text.\n", c.text+block), files)
			if err != nil {
				t.Fatal(err)
			}
			var b strings.Builder
			writeBlocks(&b, s.blocks, files)
			if got := strings.Contains(b.String(), chip); got != c.chip {
				t.Errorf("the block's pointer is there: %v, want %v:\n%s", got, c.chip, b.String())
			}
		})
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
				writeBlocks(&b, s.blocks, nil)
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
// title, and the paragraph under a part's heading: emphasis, an image, an
// autolink, inline HTML, a hard line break, and a link's title.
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
// #145 found it wrong, each waiting on #119.
func TestKnownGaps(t *testing.T) {
	// A link to an anchor, or of a scheme but a site's, is taken for a
	// path in the repository.
	if got, want := prose(t, "[a](#x) [b](mailto:a@b.example)", nil),
		`<a href="`+sourceBase+`#x">a</a> <a href="`+sourceBase+`mailto:a@b.example">b</a>`; got != want {
		t.Errorf("the links render as %s, want today's %s", got, want)
	}
	// A fence on a list item's line is refused for the item's closing
	// fence, which docmark, reading no containers, takes for a fence that
	// never closes, not as a code block in a list item.
	_, _, _, err := splitDoc(tutorialDoc("Text.\n", "- ```\n  x\n  ```\n"))
	if want := "TUTORIAL.md:11: the code block never closes"; err == nil || err.Error() != want {
		t.Errorf("got %v, want today's %q", err, want)
	}
	// A link in a step's title is a link inside the intro's link to the
	// step, and the pager's, which HTML has no place for.
	_, _, steps, err := splitDoc("# T\n\n# Part 1: P\n\n## 1. Read [the report](README.md)\n\nText.\n")
	if err != nil {
		t.Fatal(err)
	}
	steps[0].dir = "step01"
	if want := `<a href="step01.html"><span class="num">1</span><span class="t">Read <a href="` + sourceBase + `README.md">the report</a></span></a>`; !strings.Contains(introPage(nil, steps), want) {
		t.Errorf("the intro doesn't have today's nested link, %s", want)
	}
}

// TestIntroHint: the intro names the first step that has a view pane, and
// speaks of two panes where none has one.
func TestIntroHint(t *testing.T) {
	p := &part{num: 1, title: "A part"}
	steps := []step{{num: 1, dir: "step01", title: "A step", part: p}, {num: 2, dir: "step02", title: "Another", part: p, view: view{pane: true}}}
	if page := introPage(nil, steps); !strings.Contains(page, "three panes:") || !strings.Contains(page, "from step 2 on") {
		t.Errorf("the intro's hint doesn't name step 2's view:\n%s", page)
	}
	if page := introPage(nil, steps[:1]); !strings.Contains(page, "two panes:") || strings.Contains(page, "hypercase view") {
		t.Errorf("the intro's hint speaks of a view no step has:\n%s", page)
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
