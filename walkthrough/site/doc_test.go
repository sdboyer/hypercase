package main

import (
	"flag"
	"path/filepath"
	"slices"
	"strings"
	"testing"
)

// tutorialDoc returns a doc with intro before its one step, whose section
// is body.
func tutorialDoc(intro, body string) string {
	return "# Tutorial\n\n" + intro + "\n## 1. A step\n\n" + body
}

// parseDoc parses the doc's intro and its first step, which has the files
// files, as generate does.
func parseDoc(t *testing.T, doc string, files []*file) (intro []block, s *step, err error) {
	t.Helper()
	introLines, steps, err := splitDoc(doc)
	if err != nil {
		t.Fatalf("splitting the doc: %v", err)
	}
	s = &steps[0]
	s.dir, s.files = "step01", files
	if s.blocks, err = parseBlocks(s, s.body); err != nil {
		return nil, s, err
	}
	intro, err = parseBlocks(&step{}, introLines)
	return intro, s, err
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
			"TUTORIAL.md:8: the code block is indented, and the site shows a code block only at the margin"},
		{"indented commands", "Text.\n", "Run it:\n\n  ```\n  go test\n  ```\n",
			"TUTORIAL.md:9: the code block is indented, and the site shows a code block only at the margin"},
		{"intro commands in a list", "- Run:\n  ```\n  go test\n  ```\n", "Text.\n",
			"TUTORIAL.md:4: the intro has a code block, and the site shows code only in a step's files pane"},
		{"empty commands", "Text.\n", "Run nothing:\n\n```\n```\n",
			"TUTORIAL.md:9: the code block has no command"},
		{"blank commands", "Text.\n", "Run nothing:\n\n```\n   \n\n```\n",
			"TUTORIAL.md:10: the line is blank, and each line of a code block with no marker is a command"},
		{"blank line between commands", "Text.\n", "Run them:\n\n```\ngo test\n\ngo vet\n```\n",
			"TUTORIAL.md:11: the line is blank, and each line of a code block with no marker is a command"},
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
	if got := inline("As in `step02/evaluate_test.go`.", files, nil); strings.Contains(got, `class="ref"`) {
		t.Errorf("another step's file is a reference: %s", got)
	}
}

// TestKnownGaps records what the site does today where it is wrong, each
// waiting on #119. Two of its gaps have no test here: the arrow keys, which
// only a browser runs, and the update rewriting TUTORIAL.md while the
// site's tests read it, which no test can order.
func TestKnownGaps(t *testing.T) {
	t.Run("unclosed fence", func(t *testing.T) {
		// A fence that never closes runs to the doc's end, where the site
		// should refuse it; today the heading after it is a step's.
		_, steps, err := splitDoc(tutorialDoc("Text.\n", "Text.\n\n```\nnever closed\n\n## 2. Inside the block\n"))
		if err != nil || len(steps) != 2 {
			t.Errorf("got %d steps and %v, want today's 2 steps and no error", len(steps), err)
		}
	})
	t.Run("commands", func(t *testing.T) {
		// A block with no marker is commands whatever its info string, and
		// a command's continuation line gets a prompt of its own.
		doc := tutorialDoc("Text.\n", "Code:\n\n```go\nfunc f() {}\n```\n\nRun it:\n\n```\ngo test \\\n  ./...\n```\n")
		_, s, err := parseDoc(t, doc, nil)
		if err != nil {
			t.Fatal(err)
		}
		if got := s.blocks[1].file; got != shellFile {
			t.Errorf("a go block with no marker points to %q, want today's commands", got)
		}
		page := stepPage([]step{*s}, 0)
		for _, l := range []string{"func f() {}", "  ./..."} {
			if !strings.Contains(page, `<span class="prompt">$ </span>`+l) {
				t.Errorf("%q has no prompt, which it has today", l)
			}
		}
	})
	t.Run("nested list fence", func(t *testing.T) {
		// A fence indented four spaces, under a nested list item, is no
		// code block docmark finds, so no check sees it, in the intro or
		// in a step, and the fence and its commands are item text.
		list := "- Outer\n  - Inner:\n    ```\n    go test\n    ```\n"
		intro, s, err := parseDoc(t, tutorialDoc(list, list), nil)
		if err != nil {
			t.Fatalf("got %v, want today's no error", err)
		}
		for _, blocks := range [][]block{intro, s.blocks} {
			if len(blocks) != 1 || blocks[0].kind != "ul" || !slices.Contains(blocks[0].items[0], "```") || !slices.Contains(blocks[0].items[0], "go test") {
				t.Errorf("got %+v, want today's one list, whose item has the fence and the command as text", blocks)
			}
		}
	})
	t.Run("markdown", func(t *testing.T) {
		// A heading of the third level, an ordered list, a quote and an
		// indented code block are paragraphs, of their literal text.
		doc := tutorialDoc("Text.\n", "### Sub\n\n1. one\n2. two\n\n> quoted\n\nText:\n\n    indented\n")
		_, s, err := parseDoc(t, doc, nil)
		if err != nil {
			t.Fatal(err)
		}
		var got []string
		for _, b := range s.blocks {
			got = append(got, b.kind+" "+b.lines[0])
		}
		want := []string{"p ### Sub", "p 1. one", "p > quoted", "p Text:", "p     indented"}
		if strings.Join(got, "\n") != strings.Join(want, "\n") {
			t.Errorf("got blocks %q, want today's %q", got, want)
		}
	})
	t.Run("code span in a link", func(t *testing.T) {
		// A link or a bold term around a code span is split at it, and
		// renders as its literal text.
		for _, s := range []string{"[`sheet.Eval`](https://pkg.go.dev/x)", "**`sheet.Eval`**"} {
			if got := inline(s, nil, nil); strings.Contains(got, "<a ") || strings.Contains(got, "<strong") {
				t.Errorf("inline(%q) = %s, want today's literal text", s, got)
			}
		}
	})
	t.Run("intro hint", func(t *testing.T) {
		// The intro says the view pane starts at step 3, whichever step has
		// the first view.
		page := introPage(nil, []step{{num: 1, dir: "step01", title: "A step", view: view{pane: true}}})
		if !strings.Contains(page, "from step 3 on") {
			t.Error(`the intro's hint doesn't say "from step 3 on", which it says today`)
		}
	})
	t.Run("default out", func(t *testing.T) {
		// The default -out is from the working directory, not from -repo.
		if got, want := flag.Lookup("out").DefValue, filepath.Join("walkthrough", "site", "public"); got != want {
			t.Errorf("the default -out is %q, want today's %q", got, want)
		}
	})
}
