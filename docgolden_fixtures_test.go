package hypercase_test

import (
	"os"
	"path/filepath"
	"regexp"
	"strings"
	"testing"

	"github.com/sdboyer/hypercase/internal/docmark"
	"github.com/sdboyer/hypercase/internal/subtree"
)

// docFixture writes files, by slash-separated path, under a new temporary
// directory, and returns the directory. A member's location, as
// subtree.SplitMember splits it, writes the member to its packed file.
func docFixture(t *testing.T, files map[string]string) string {
	t.Helper()
	root := t.TempDir()
	packed := map[string]map[string][]byte{}
	for name, data := range files {
		if file, member, ok := subtree.SplitMember(name); ok {
			if packed[file] == nil {
				packed[file] = map[string][]byte{}
			}
			packed[file][member] = []byte(data)
		}
	}
	for file, members := range packed {
		data, err := subtree.Pack(members)
		if err != nil {
			t.Fatal(err)
		}
		files[file] = string(data)
		for member := range members {
			delete(files, file+"/"+member)
		}
	}
	for name, data := range files {
		path := filepath.Join(root, filepath.FromSlash(name))
		if err := os.MkdirAll(filepath.Dir(path), 0o755); err != nil {
			t.Fatal(err)
		}
		if err := os.WriteFile(path, []byte(data), 0o644); err != nil {
			t.Fatal(err)
		}
	}
	return root
}

func readDoc(t *testing.T, root string) string {
	t.Helper()
	data, err := os.ReadFile(filepath.Join(root, "doc.md"))
	if err != nil {
		t.Fatal(err)
	}
	return string(data)
}

// checkDoc runs the doc golden on root/doc.md, and fails unless it reports
// exactly want.
func checkDoc(t *testing.T, root string, update bool, want ...string) {
	t.Helper()
	_, got := docGolden(root, "doc.md", update)
	if strings.Join(got, "\n--\n") != strings.Join(want, "\n--\n") {
		t.Errorf("update=%v: got problems:\n%s\nwant:\n%s", update, strings.Join(got, "\n--\n"), strings.Join(want, "\n--\n"))
	}
}

const docGoSource = "package a\n\nfunc g() {}\n"

func TestDocGoldenMatches(t *testing.T) {
	doc := "# Doc\n\n<!-- source: walkthrough/a/x.go -->\n```go\n" + docGoSource + "```\n\nProse.\n"
	root := docFixture(t, map[string]string{"doc.md": doc, "walkthrough/a/x.go": docGoSource})
	blocks, problems := docGolden(root, "doc.md", false)
	if blocks != 1 || len(problems) != 0 {
		t.Errorf("got %d blocks and problems %q, want 1 block and none", blocks, problems)
	}
	checkDoc(t, root, true)
	if got := readDoc(t, root); got != doc {
		t.Errorf("an update changed a doc that matches:\n%s", got)
	}
}

func TestDocGoldenDiffers(t *testing.T) {
	stale := "# Doc\n<!-- source: walkthrough/a/x.go -->\n```go\npackage a\n\nfunc f() {}\n```\n"
	root := docFixture(t, map[string]string{"doc.md": stale, "walkthrough/a/x.go": docGoSource})

	checkDoc(t, root, false, "doc.md:2: the block differs from walkthrough/a/x.go, first at line 6:\n"+
		"\tdoc:    \"func f() {}\\n\"\n"+
		"\tsource: \"func g() {}\\n\"\n"+
		"If the change is intended, run HYPERCASE_UPDATE_GOLDEN=1 go test ./... and read the diff before committing.")
	if got := readDoc(t, root); got != stale {
		t.Errorf("a check without update changed the doc:\n%s", got)
	}

	checkDoc(t, root, true)
	want := "# Doc\n<!-- source: walkthrough/a/x.go -->\n```go\n" + docGoSource + "```\n"
	if got := readDoc(t, root); got != want {
		t.Errorf("after the update:\ngot:\n%s\nwant:\n%s", got, want)
	}
	checkDoc(t, root, false)
}

func TestDocGoldenDiffersInLength(t *testing.T) {
	tests := []struct {
		name, block, want string
	}{
		{"block longer", docGoSource + "// more\n",
			"\tdoc:    \"// more\\n\"\n\tsource: (the source ends)\n"},
		{"source longer", "package a\n\n",
			"\tdoc:    (the block ends)\n\tsource: \"func g() {}\\n\"\n"},
		{"block empty", "",
			"\tdoc:    (the block ends)\n\tsource: \"package a\\n\"\n"},
	}
	for _, tt := range tests {
		t.Run(tt.name, func(t *testing.T) {
			doc := "<!-- source: walkthrough/a/x.go -->\n```go\n" + tt.block + "```\n"
			root := docFixture(t, map[string]string{"doc.md": doc, "walkthrough/a/x.go": docGoSource})
			_, got := docGolden(root, "doc.md", false)
			if len(got) != 1 || !strings.Contains(got[0], tt.want) {
				t.Errorf("got %q, want one problem holding %q", got, tt.want)
			}
		})
	}
}

func TestDocGoldenRegion(t *testing.T) {
	source := "package a\n" +
		"\n" +
		"func f() {\n" +
		"\t// doc:begin loop\n" +
		"\tfor {\n" +
		"\t\t// doc:begin inner\n" +
		"\t\tx()\n" +
		"\t\t// doc:end inner\n" +
		"\t}\n" +
		"\t// doc:end loop\n" +
		"}\n" +
		"// doc:begin empty\n" +
		"// doc:end empty\n"
	block := func(src string) string { return "<!-- source: walkthrough/a/x.go" + src + " -->\n```go\nstale\n```\n" }
	doc := block("#loop") + block("#inner") + block("#empty") + block("")
	root := docFixture(t, map[string]string{"doc.md": doc, "walkthrough/a/x.go": source})

	checkDoc(t, root, true)
	want := "<!-- source: walkthrough/a/x.go#loop -->\n```go\n\tfor {\n\t\tx()\n\t}\n```\n" +
		"<!-- source: walkthrough/a/x.go#inner -->\n```go\n\t\tx()\n```\n" +
		"<!-- source: walkthrough/a/x.go#empty -->\n```go\n```\n" +
		"<!-- source: walkthrough/a/x.go -->\n```go\npackage a\n\nfunc f() {\n\tfor {\n\t\tx()\n\t}\n}\n```\n"
	if got := readDoc(t, root); got != want {
		t.Errorf("got:\n%s\nwant:\n%s", got, want)
	}
	checkDoc(t, root, false)
}

// A region is shown without the blank lines at its start and end, which
// gofmt puts between a declaration and a delimiter after it, and with those
// inside it. Blank lines that a nested delimiter leaves at an edge go too.
func TestDocGoldenRegionTrimsBlankLines(t *testing.T) {
	source := "package a\n" +
		"\n" +
		"// doc:begin f\n" +
		"\n" +
		"// doc:begin g\n" +
		"func f() {\n" +
		"\tx()\n" +
		"\n" +
		"\ty()\n" +
		"}\n" +
		" \t\n" +
		"// doc:end g\n" +
		"\n" +
		"// doc:end f\n"
	block := func(src string) string { return "<!-- source: walkthrough/a/x.go" + src + " -->\n```go\nstale\n```\n" }
	root := docFixture(t, map[string]string{"doc.md": block("#f") + block("#g"), "walkthrough/a/x.go": source})

	checkDoc(t, root, true)
	shown := "```go\nfunc f() {\n\tx()\n\n\ty()\n}\n```\n"
	want := "<!-- source: walkthrough/a/x.go#f -->\n" + shown + "<!-- source: walkthrough/a/x.go#g -->\n" + shown
	if got := readDoc(t, root); got != want {
		t.Errorf("got:\n%s\nwant:\n%s", got, want)
	}
	checkDoc(t, root, false)
}

// An update rewrites the marked blocks and nothing else: prose, unmarked
// blocks and the doc's last line, without a newline, keep their bytes.
func TestDocGoldenUpdateKeepsTheRest(t *testing.T) {
	pieces := []string{
		"# Doc  \n\nProse with trailing spaces,  \n\ta tab, and <!-- a comment -->.\n\n",
		"<!-- source: walkthrough/a/x.go -->\n```go\n",
		"", // the first marked block
		"```\n\nAn unmarked block, stale and checked by nothing:\n\n```go\npackage stale\n```\n\n" +
			"A marker inside a block is part of the block:\n\n" +
			"````md\n<!-- source: walkthrough/a/none.go -->\n```go\n```\n````\n\n" +
			"~~~\n<!-- source: walkthrough/a/none.go -->\n~~~\n\n" +
			"- A list item, with its block indented:\n\n" +
			"  <!-- source: walkthrough/a/x.go -->\n  ```go\n",
		"", // the second marked block
		"  ```\n\n<!-- source: walkthrough/a/y.txt -->\n~~~~\n",
		"", // the third marked block
		"~~~~\nThe end, with no newline.",
	}
	stale := []string{"package old\n", "  package old\n", "old\n"}
	want := []string{docGoSource, "  package a\n\n  func g() {}\n", "```\nnot a fence here\n```\n"}
	join := func(blocks []string) string {
		p := append([]string(nil), pieces...)
		p[2], p[4], p[6] = blocks[0], blocks[1], blocks[2]
		return strings.Join(p, "")
	}
	root := docFixture(t, map[string]string{
		"doc.md":              join(stale),
		"walkthrough/a/x.go":  docGoSource,
		"walkthrough/a/y.txt": "```\nnot a fence here\n```\n",
	})

	blocks, problems := docGolden(root, "doc.md", false)
	if blocks != 3 || len(problems) != 3 {
		t.Fatalf("got %d blocks and problems:\n%s\nwant 3 blocks, each differing", blocks, strings.Join(problems, "\n--\n"))
	}
	checkDoc(t, root, true)
	if got, want := readDoc(t, root), join(want); got != want {
		t.Errorf("after the update:\ngot:\n%s\nwant:\n%s", got, want)
	}
	checkDoc(t, root, false)
}

func TestDocGoldenUnmarked(t *testing.T) {
	doc := "# Doc\n\n```go\nanything at all\n```\n\n```sh\ngo test ./...\n```\n\n" +
		"```\n<!-- source: walkthrough/none.go -->\n```go\n```\n"
	root := docFixture(t, map[string]string{"doc.md": doc})
	blocks, problems := docGolden(root, "doc.md", false)
	if blocks != 0 || len(problems) != 0 {
		t.Errorf("got %d blocks and problems %q, want none", blocks, problems)
	}
	checkDoc(t, root, true)
	if got := readDoc(t, root); got != doc {
		t.Errorf("an update changed a doc with no marked blocks:\n%s", got)
	}
}

// Problems come in doc order, and an update rewrites the blocks it can while
// reporting the ones it can't.
func TestDocGoldenSeveral(t *testing.T) {
	doc := "<!-- source: walkthrough/a/none.go -->\n```go\n```\n" +
		"<!-- source: walkthrough/a/x.go -->\n```go\nstale\n```\n" +
		"<!-- source: walkthrough/a/x.go#none -->\n```go\n```\n"
	root := docFixture(t, map[string]string{"doc.md": doc, "walkthrough/a/x.go": docGoSource})
	missing := "doc.md:1: walkthrough/a/none.go doesn't exist"
	region := `doc.md:8: walkthrough/a/x.go has no region "none"`
	_, got := docGolden(root, "doc.md", false)
	if len(got) != 3 || got[0] != missing || !strings.HasPrefix(got[1], "doc.md:4: the block differs") || got[2] != region {
		t.Errorf("got problems:\n%s", strings.Join(got, "\n--\n"))
	}
	checkDoc(t, root, true, missing, region)
	want := strings.Replace(doc, "stale\n", docGoSource, 1)
	if got := readDoc(t, root); got != want {
		t.Errorf("after the update:\ngot:\n%s\nwant:\n%s", got, want)
	}
}

func TestDocGoldenBroken(t *testing.T) {
	marked := func(src string) string { return "<!-- source: " + src + " -->\n```go\n```\n" }
	tests := []struct {
		name   string
		doc    string
		source string // walkthrough/a/x.go
		want   string
	}{
		{"missing file", marked("walkthrough/a/none.go"), docGoSource,
			"doc.md:1: walkthrough/a/none.go doesn't exist"},
		{"missing region", marked("walkthrough/a/x.go#loop"), docGoSource,
			`doc.md:1: walkthrough/a/x.go has no region "loop"`},
		{"outside walkthrough", marked("a/x.go"), docGoSource,
			"doc.md:1: the marker names a/x.go, which is not under walkthrough/ or testdata/hypercase/<lang>/walkthrough~<path>/, the harness directory of a package under walkthrough/"},
		{"out of the tree", marked("walkthrough/../go.mod"), docGoSource,
			"doc.md:1: the marker names walkthrough/../go.mod, which is not under walkthrough/ or testdata/hypercase/<lang>/walkthrough~<path>/, the harness directory of a package under walkthrough/"},
		{"the harness directory of a package outside walkthrough", marked("testdata/hypercase/go/cmd/registry.json"), docGoSource,
			"doc.md:1: the marker names testdata/hypercase/go/cmd/registry.json, which is not under walkthrough/ or testdata/hypercase/<lang>/walkthrough~<path>/, the harness directory of a package under walkthrough/"},
		{"the top's harness directory", "<!-- tree: testdata/hypercase/go/_top -->\n```\n```\n", docGoSource,
			"doc.md:1: the marker names testdata/hypercase/go/_top, which is not under walkthrough/ or testdata/hypercase/<lang>/walkthrough~<path>/, the harness directory of a package under walkthrough/"},
		{"the directory of every harness directory", "<!-- tree: testdata/hypercase/go -->\n```\n```\n", docGoSource,
			"doc.md:1: the marker names testdata/hypercase/go, which is not under walkthrough/ or testdata/hypercase/<lang>/walkthrough~<path>/, the harness directory of a package under walkthrough/"},
		{"a harness directory's path out of the tree", marked("testdata/hypercase/go/walkthrough~a/../x"), docGoSource,
			"doc.md:1: the marker names testdata/hypercase/go/walkthrough~a/../x, which is not under walkthrough/ or testdata/hypercase/<lang>/walkthrough~<path>/, the harness directory of a package under walkthrough/"},
		{"sections of a harness directory's file", "<!-- sections: testdata/hypercase/go/walkthrough~a/x.txtar in/ -->\n```\n```\n", docGoSource,
			"doc.md:1: the marker names testdata/hypercase/go/walkthrough~a/x.txtar, which is not under walkthrough/"},
		{"tree of a file", "<!-- tree: walkthrough/a/x.go -->\n```\n```\n", docGoSource,
			"doc.md:1: walkthrough/a/x.go is not a directory"},
		{"tree of nothing", "<!-- tree: walkthrough/b -->\n```\n```\n", docGoSource,
			"doc.md:1: walkthrough/b doesn't exist"},
		{"tree with two paths", "<!-- tree: walkthrough/a walkthrough/b -->\n```\n```\n", docGoSource,
			"doc.md:1: malformed marker; want " + docmark.Forms},
		{"a corpus root out of the tree", "<!-- matrix: walkthrough/.. evaluate -->\n```\n```\n", docGoSource,
			"doc.md:1: the marker names walkthrough/.., which is not under walkthrough/"},
		{"no space", "<!-- source:walkthrough/a/x.go -->\n```go\n```\n", docGoSource,
			"doc.md:1: malformed marker; want " + docmark.Forms},
		{"capitalized", "<!-- Source: walkthrough/a/x.go -->\n```go\n```\n", docGoSource,
			"doc.md:1: malformed marker; want " + docmark.Forms},
		{"no colon", "<!-- source walkthrough/a/x.go -->\n```go\n```\n", docGoSource,
			"doc.md:1: malformed marker; want " + docmark.Forms},
		{"fence indented four spaces", "<!-- source: walkthrough/a/x.go -->\n    ```go\n    ```\n", docGoSource,
			"doc.md:1: the marker is not directly followed by a code block"},
		{"header names another file", marked("walkthrough/a/x.go"), "// walkthrough/a/y.go: a test\npackage a\n",
			"doc.md:1: walkthrough/a/x.go:1 names walkthrough/a/y.go; the file is walkthrough/a/x.go"},
		{"indented with a tab", "\t<!-- source: walkthrough/a/x.go -->\n```go\n```\n", docGoSource,
			"doc.md:1: malformed marker; want " + docmark.Forms},
		{"sections without a name", "<!-- sections: walkthrough/a/x.go -->\n```\n```\n", docGoSource,
			"doc.md:1: malformed marker; want " + docmark.Forms},
		{"matrix without a test", "<!-- matrix: walkthrough/a -->\n```\n```\n", docGoSource,
			"doc.md:1: malformed marker; want " + docmark.Forms},
		{"source with two paths", "<!-- source: walkthrough/a/x.go walkthrough/a/y.go -->\n```\n```\n", docGoSource,
			"doc.md:1: malformed marker; want " + docmark.Forms},
		{"source has a carriage return", marked("walkthrough/a/x.go"), "package a\r\n",
			"doc.md:1: walkthrough/a/x.go has a carriage return; a line ends with a newline alone, as CommonMark's fences are found here"},
		{"source has a carriage return outside its region", marked("walkthrough/a/x.go#r"), "// doc:begin r\npackage a\n// doc:end r\n\r\n",
			"doc.md:1: walkthrough/a/x.go has a carriage return; a line ends with a newline alone, as CommonMark's fences are found here"},
		{"doc has a carriage return", "<!-- source: walkthrough/a/x.go -->\n```go\n```\r\n", docGoSource,
			"doc.md:3: the line has a carriage return; a line ends with a newline alone, as CommonMark's fences are found here"},
		{"carriage return on a fence after a stale block", "<!-- source: walkthrough/a/x.go -->\n```go\nold\n```\r\nprose\n", docGoSource,
			"doc.md:4: the line has a carriage return; a line ends with a newline alone, as CommonMark's fences are found here"},
		{"no final newline", marked("walkthrough/a/x.go"), "package a",
			"doc.md:1: walkthrough/a/x.go doesn't end with a newline, and the block's closing fence starts a line"},
		{"empty region", marked("walkthrough/a/x.go#"), docGoSource,
			"doc.md:1: malformed marker; want " + docmark.Forms},
		{"no path", marked(""), docGoSource,
			"doc.md:1: malformed marker; want " + docmark.Forms},
		{"blank line before the block", "<!-- source: walkthrough/a/x.go -->\n\n```go\n```\n", docGoSource,
			"doc.md:1: the marker is not directly followed by a code block"},
		{"two markers", "<!-- source: walkthrough/a/x.go -->\n" + marked("walkthrough/a/x.go"), "",
			"doc.md:1: the marker is not directly followed by a code block"},
		{"at the end", "Prose.\n<!-- source: walkthrough/a/x.go -->\n", docGoSource,
			"doc.md:2: the marker is not directly followed by a code block"},
		{"block never closes", "<!-- source: walkthrough/a/x.go -->\n```go\npackage a\n", docGoSource,
			"doc.md:1: its code block never closes"},
		{"unmarked block never closes", "Text.\n\n```\ngo test\n", docGoSource,
			"doc.md:3: the code block never closes"},
		{"region never ends", marked("walkthrough/a/x.go#loop"), "package a\n// doc:begin loop\n",
			`doc.md:1: walkthrough/a/x.go:2: region "loop" never ends`},
		{"region begins twice", marked("walkthrough/a/x.go"), "// doc:begin loop\n// doc:end loop\n// doc:begin loop\n",
			`doc.md:1: walkthrough/a/x.go:3: region "loop" begins twice`},
		{"region ends first", marked("walkthrough/a/x.go"), "// doc:end loop\n",
			`doc.md:1: walkthrough/a/x.go:1: region "loop" ends, but doesn't begin before it`},
		{"region ends twice", marked("walkthrough/a/x.go"), "// doc:begin loop\n// doc:end loop\n// doc:end loop\n",
			`doc.md:1: walkthrough/a/x.go:3: region "loop" ends, but doesn't begin before it`},
		{"delimiter without a name", marked("walkthrough/a/x.go"), "// doc:begin\n",
			"doc.md:1: walkthrough/a/x.go:1: malformed region delimiter; want // doc:begin <name> or // doc:end <name>"},
		{"delimiter with two names", marked("walkthrough/a/x.go"), "\t//  doc:end a b\n",
			"doc.md:1: walkthrough/a/x.go:1: malformed region delimiter; want // doc:begin <name> or // doc:end <name>"},
		{"source closes the fence", marked("walkthrough/a/x.go"), "a\n   ````  \nb\n",
			"doc.md:1: walkthrough/a/x.go: line 2 of the block would close it; give the block a longer fence"},
		{"source closes the fence, then a tab", marked("walkthrough/a/x.go"), "a\n```\t\nb\n",
			"doc.md:1: walkthrough/a/x.go: line 2 of the block would close it; give the block a longer fence"},
		{"region closes the fence", marked("walkthrough/a/x.go#r"), "a\n// doc:begin r\nb\n```\n// doc:end r\n",
			"doc.md:1: walkthrough/a/x.go#r: line 2 of the block would close it; give the block a longer fence"},
		{"sections of no archive", "<!-- sections: walkthrough/a/x.go in/ -->\n```\n```\n", docGoSource,
			"doc.md:1: walkthrough/a/x.go is no archive of a corpus, at <corpus root>/testdata/<corpus>/<name>.txtar"},
	}
	for _, tt := range tests {
		t.Run(tt.name, func(t *testing.T) {
			root := docFixture(t, map[string]string{"doc.md": tt.doc, "walkthrough/a/x.go": tt.source})
			checkDoc(t, root, false, tt.want)
			checkDoc(t, root, true, tt.want)
			if got := readDoc(t, root); got != tt.doc {
				t.Errorf("an update changed the doc:\n%s", got)
			}
		})
	}
}

// A line indented four spaces is not a fence, so it can't swallow the marked
// block after it.
func TestDocGoldenIndentedNotAFence(t *testing.T) {
	doc := "Prose.\n\n    ```\n\n<!-- source: walkthrough/a/x.go -->\n```go\nstale\n```\n"
	root := docFixture(t, map[string]string{"doc.md": doc, "walkthrough/a/x.go": docGoSource})
	blocks, got := docGolden(root, "doc.md", false)
	if blocks != 1 || len(got) != 1 || !strings.HasPrefix(got[0], "doc.md:5: the block differs") {
		t.Errorf("got %d blocks and problems %q, want 1 block that differs", blocks, got)
	}
}

// Only a Go file and a packed file have regions. Any other file is shown
// whole, delimiter-like lines and all.
func TestDocGoldenRegionsOnlyInGo(t *testing.T) {
	source := "# doc:begin notes\n// doc:begin x\n// doc:end x\n# doc:end notes\n"
	doc := "<!-- source: walkthrough/a/x.md -->\n````md\n" + source + "````\n"
	root := docFixture(t, map[string]string{"doc.md": doc, "walkthrough/a/x.md": source})
	checkDoc(t, root, false)

	doc = "<!-- source: walkthrough/a/x.md#x -->\n```md\n```\n"
	root = docFixture(t, map[string]string{"doc.md": doc, "walkthrough/a/x.md": source})
	checkDoc(t, root, false, "doc.md:1: walkthrough/a/x.md is neither a Go file nor a packed file, so it has no regions")
}

// A packed file's region is the member it names, or, named with a final
// slash, the members under it, each as it is in the file: its header, its
// bytes and the newline after them, the blank line that newline makes
// included. A name that matches no member is a problem, and so is a packed
// file that can't be read as one.
func TestDocGoldenPackedRegion(t *testing.T) {
	file := docHarness + "sheet/x.hypercase"
	block := func(region string) string { return "<!-- source: " + file + region + " -->\n```\nstale\n```\n" }
	doc := block("#out/evaluate/") + block("#out/parse/outcome") + block("#variant/")
	root := docFixture(t, docCorpusRootFiles(map[string]string{
		"doc.md":                                 doc,
		"walkthrough/s/testdata/sheet/x.txtar":   "A comment.\n-- in/sheet/A1 --\n1\n",
		file + "/out/evaluate/outcome":           "passed\n",
		file + "/out/evaluate/table.txt":         "A1 1\n",
		file + "/out/parse/outcome":              "passed\n",
		file + "/variant/v/out/evaluate/outcome": "failed\n",
	}))
	checkDoc(t, root, true)
	want := "<!-- source: " + file + "#out/evaluate/ -->\n```\n== out/evaluate/outcome 7 ==\npassed\n\n== out/evaluate/table.txt 5 ==\nA1 1\n\n```\n" +
		"<!-- source: " + file + "#out/parse/outcome -->\n```\n== out/parse/outcome 7 ==\npassed\n\n```\n" +
		"<!-- source: " + file + "#variant/ -->\n```\n== variant/v/out/evaluate/outcome 7 ==\nfailed\n\n```\n"
	if got := readDoc(t, root); got != want {
		t.Errorf("got:\n%s\nwant:\n%s", got, want)
	}
	checkDoc(t, root, false)

	if err := os.WriteFile(filepath.Join(root, "doc.md"), []byte(block("#out/calc/")), 0o644); err != nil {
		t.Fatal(err)
	}
	checkDoc(t, root, false, "doc.md:1: "+file+" has no member out/calc/")
	if err := os.WriteFile(filepath.Join(root, filepath.FromSlash(file)), []byte("-- out/parse/outcome --\npassed\n"), 0o644); err != nil {
		t.Fatal(err)
	}
	checkDoc(t, root, false, "doc.md:1: "+file+", at byte 0: the line is no header: a header is == <name> <length in bytes> ==")
}

// A Go file's header comment may name the file, and is shown with it.
func TestDocGoldenHeader(t *testing.T) {
	source := "// walkthrough/a/x.go: what it holds\npackage a\n"
	doc := "<!-- source: walkthrough/a/x.go -->\n```go\n" + source + "```\n"
	root := docFixture(t, map[string]string{"doc.md": doc, "walkthrough/a/x.go": source})
	checkDoc(t, root, false)
}

// A line that doesn't close the block's fence is shown as it is.
func TestDocGoldenNotAFence(t *testing.T) {
	source := "```\n    ```\n```go\n``x\n"
	for _, fence := range []string{"````", "~~~"} {
		doc := "<!-- source: walkthrough/a/x.md -->\n" + fence + "md\n" + source + fence + "\n"
		root := docFixture(t, map[string]string{"doc.md": doc, "walkthrough/a/x.md": source})
		checkDoc(t, root, false)
	}
	doc := "<!-- source: walkthrough/a/x.md -->\n```md\n    ```\n```\n"
	root := docFixture(t, map[string]string{"doc.md": doc, "walkthrough/a/x.md": "    ```\n"})
	checkDoc(t, root, false)
}

// A marker naming something that can't be read fails, naming it. The reason
// after it is the operating system's.
func TestDocGoldenUnreadable(t *testing.T) {
	doc := "<!-- source: walkthrough/a -->\n```\n```\n"
	root := docFixture(t, map[string]string{"doc.md": doc, "walkthrough/a/x.go": docGoSource})
	for _, update := range []bool{false, true} {
		_, got := docGolden(root, "doc.md", update)
		if len(got) != 1 || !strings.HasPrefix(got[0], "doc.md:1: can't read walkthrough/a: ") {
			t.Errorf("update=%v: got %q, want one problem naming walkthrough/a", update, got)
		}
	}
	if got := readDoc(t, root); got != doc {
		t.Errorf("an update changed the doc:\n%s", got)
	}
}

func TestDocUpdateMode(t *testing.T) {
	tests := []struct {
		value  string
		update bool
		err    string
	}{
		{"", false, ""},
		{"1", true, ""},
		{"0", false, `HYPERCASE_UPDATE_GOLDEN is "0"; set it to 1 to update the docs' blocks, or leave it unset`},
		{"true", false, `HYPERCASE_UPDATE_GOLDEN is "true"; set it to 1 to update the docs' blocks, or leave it unset`},
	}
	for _, tt := range tests {
		update, err := docUpdateMode(tt.value)
		msg := ""
		if err != nil {
			msg = err.Error()
		}
		if update != tt.update || msg != tt.err {
			t.Errorf("%q: got %v, %q; want %v, %q", tt.value, update, msg, tt.update, tt.err)
		}
	}
}

// docRegistry is the registry of the package walkthrough/s, over its own
// directory as corpus root, which declares the corpus type sheet with the
// perturbation looped, which it owns, the value morphism parse, and the
// suite evaluate, which parse's product reaches.
const docRegistry = `{"format": 24, "corpusRoot": "walkthrough/s", "testFiles": ["[^._]*_test.go"],
  "update": {"dir": ".", "command": "UPDATE=1 go test ./..."},
  "rootPackage": true, "codes": false, "positions": false, "issueLinks": [], "flaws": [], "properties": [],
  "types": [{"dir": "sheet", "description": "A sheet.", "type": {"spelling": "s.Sheet", "path": "example.com/s.Sheet"},
    "perturbations": [{"name": "looped", "description": "A1 refers to itself.", "gives": [], "keeps": [], "probe": false, "owned": true}]}],
  "morphisms": [{"name": "parse", "description": "Parses the sheet.", "input": {"spelling": "s.Sheet", "path": "example.com/s.Sheet"},
    "product": {"spelling": "s.Parsed", "path": "example.com/s.Parsed"}, "owned": true, "file": false,
    "corpora": ["sheet"], "paths": [{"corpus": "sheet", "morphisms": []}], "outputs": [], "productFiles": []}],
  "suites": [{"name": "evaluate", "description": "Evaluates the sheet.", "consumes": {"spelling": "s.Parsed", "path": "example.com/s.Parsed"},
    "corpora": ["sheet"], "paths": [{"corpus": "sheet", "morphisms": ["parse"]}], "probe": false, "outputs": [], "classifier": null}],
  "checks": []}
`

// docHarness is the harness directory of walkthrough/s's package.
const docHarness = "testdata/hypercase/go/walkthrough~s/"

// docCorpusRootFiles returns files with walkthrough/s's test file and
// registry added.
func docCorpusRootFiles(files map[string]string) map[string]string {
	files["walkthrough/s/x_test.go"] = "package s\n"
	files[docHarness+"registry.json"] = docRegistry
	return files
}

// A sections block shows the sections the names match, in the archive's
// order: a name ending in a slash matches every section under it. The
// archive is merged with the files of its hypercases in its corpus root's
// harness directories, so a name may be that of an update-written
// section, a value morphism's among them. A block closes at a longer
// fence indented less than four spaces, with a tab after it. A name that
// matches no section, and an archive with an update-written section, are
// each a problem.
func TestDocGoldenSections(t *testing.T) {
	archive := "A comment.\n-- in/sheet/A1 --\n1\n-- in/sheet/B1 --\n=A1\n-- flaws --\ncircular\n"
	doc := "<!-- sections: walkthrough/s/testdata/sheet/x.txtar out/evaluate/go/outcome out/parse/go/ in/ -->\n```\nstale\n  ````\t\n"
	root := docFixture(t, docCorpusRootFiles(map[string]string{
		"doc.md":                               doc,
		"walkthrough/s/testdata/sheet/x.txtar": archive,
		docHarness + "sheet/x.hypercase/out/evaluate/outcome": "passed\n",
		docHarness + "sheet/x.hypercase/out/parse/outcome":    "passed\n",
	}))
	checkDoc(t, root, true)
	want := "<!-- sections: walkthrough/s/testdata/sheet/x.txtar out/evaluate/go/outcome out/parse/go/ in/ -->\n```\n" +
		"-- in/sheet/A1 --\n1\n-- in/sheet/B1 --\n=A1\n-- out/evaluate/go/outcome --\npassed\n-- out/parse/go/outcome --\npassed\n  ````\t\n"
	if got := readDoc(t, root); got != want {
		t.Errorf("got:\n%s\nwant:\n%s", got, want)
	}
	checkDoc(t, root, false)

	doc = "<!-- sections: walkthrough/s/testdata/sheet/x.txtar out/format/go/ -->\n```\n```\n"
	root = docFixture(t, docCorpusRootFiles(map[string]string{"doc.md": doc, "walkthrough/s/testdata/sheet/x.txtar": archive}))
	checkDoc(t, root, false, "doc.md:1: walkthrough/s/testdata/sheet/x.txtar has no section out/format/go/")

	doc = "<!-- sections: walkthrough/s/testdata/sheet/x.txtar in/ -->\n```\n```\n"
	root = docFixture(t, docCorpusRootFiles(map[string]string{"doc.md": doc, "walkthrough/s/testdata/sheet/x.txtar": archive + "-- out/parse/go/outcome --\npassed\n"}))
	checkDoc(t, root, false, "doc.md:1: walkthrough/s/testdata/sheet/x.txtar has problems of form:\n\tout/parse/go/outcome: it goes in a packed file in a harness directory under testdata/hypercase/, and an archive has only what people write")
}

// A tree block lists the files under the directory its marker names, a
// harness directory or one under walkthrough/, one to a line, each by its
// path from the directory, in the order of the paths, as the update
// writes it. A source block may show a harness directory's file, a packed
// file among them, as it is on disk. A directory with no file under it is
// a problem.
func TestDocGoldenTree(t *testing.T) {
	doc := "<!-- tree: " + strings.TrimSuffix(docHarness, "/") + " -->\n```\nstale\n```\n\n" +
		"<!-- source: " + docHarness + "sheet/x.hypercase -->\n```\n```\n\n" +
		"<!-- tree: walkthrough/s/testdata -->\n```\n```\n"
	root := docFixture(t, docCorpusRootFiles(map[string]string{
		"doc.md":                                                doc,
		"walkthrough/s/testdata/sheet/x.txtar":                  "A comment.\n-- in/sheet/A1 --\n1\n",
		"walkthrough/s/testdata/sheet.txt":                      "a file beside the corpus\n",
		docHarness + "sheet/x.hypercase/out/evaluate/outcome":   "passed\n",
		docHarness + "sheet/x.hypercase/out/evaluate/table.txt": "A1 1\n",
	}))
	checkDoc(t, root, true)
	want := "<!-- tree: " + strings.TrimSuffix(docHarness, "/") + " -->\n```\n" +
		"registry.json\nsheet/x.hypercase\n```\n\n" +
		"<!-- source: " + docHarness + "sheet/x.hypercase -->\n```\n== out/evaluate/outcome 7 ==\npassed\n\n== out/evaluate/table.txt 5 ==\nA1 1\n\n```\n\n" +
		"<!-- tree: walkthrough/s/testdata -->\n```\nsheet.txt\nsheet/x.txtar\n```\n"
	if got := readDoc(t, root); got != want {
		t.Errorf("got:\n%s\nwant:\n%s", got, want)
	}
	checkDoc(t, root, false)

	root = docFixture(t, map[string]string{"doc.md": "<!-- tree: walkthrough/s -->\n```\n```\n", "walkthrough/s/x/.keep": ""})
	if err := os.Remove(filepath.Join(root, "walkthrough", "s", "x", ".keep")); err != nil {
		t.Fatal(err)
	}
	checkDoc(t, root, false, "doc.md:1: walkthrough/s has no file")
}

// A matrix has a row per input and an entry per test, of each archive
// merged with the files of its hypercases in its corpus root's harness
// directories: a value morphism's, as parse is, among them. A
// perturbation's variant that the perturbation declines, one with a
// declined file and no inputs, has an entry for each test, as every other
// row does; one whose declined file sits beside its inputs is an input like
// any other. A hypercase a gap marks says so. An archive that archive.Check
// refuses, an update-written section among its problems, a perturbation's
// variant with neither inputs nor a declined file, and a test with no hypercase
// are each a problem.
func TestDocGoldenMatrix(t *testing.T) {
	matrix := func(t *testing.T, archives, harness map[string]string, tests ...string) (string, error) {
		t.Helper()
		files := docCorpusRootFiles(map[string]string{})
		for name, data := range archives {
			files["walkthrough/s/testdata/sheet/"+name] = data
		}
		for name, data := range harness {
			file, member, _ := strings.Cut(name, "/")
			files[docHarness+"sheet/"+file+subtree.Ext+"/"+member] = data
		}
		got, err := docMatrix(os.DirFS(docFixture(t, files)), "walkthrough/s", tests)
		return string(got), err
	}
	t.Run("declined", func(t *testing.T) {
		got, err := matrix(t, map[string]string{
			"self.txtar": "-- in/sheet/A1 --\n=A1\n" +
				"-- gaps --\nevaluate/go A1 evaluates to an error. Waits on sheets#1.\n",
			"two.txtar": "-- in/sheet/A1 --\n2\n",
		}, map[string]string{
			"self/out/evaluate/outcome":                    "failed\n",
			"self/out/parse/outcome":                       "passed\n",
			"self/perturbation/looped/declined":            "A1 already refers to itself.\n",
			"two/out/evaluate/outcome":                     "passed\n",
			"two/out/parse/outcome":                        "passed\n",
			"two/perturbation/looped/in/sheet/A1":          "=A1\n",
			"two/perturbation/looped/declined":             "A1 already refers to itself.\n",
			"two/perturbation/looped/out/evaluate/outcome": "passed\n",
			"two/perturbation/looped/out/parse/outcome":    "passed\n",
		}, "parse", "evaluate")
		if err != nil {
			t.Fatal(err)
		}
		want := "input                              parse     evaluate\n" +
			"sheet/self                         passed    failed (known gap)\n" +
			"sheet/self/perturbation/looped/go  declined  declined\n" +
			"sheet/two                          passed    passed\n" +
			"sheet/two/perturbation/looped/go   passed    passed\n"
		if got != want {
			t.Errorf("got\n%s\nwant\n%s", got, want)
		}
	})
	t.Run("refused", func(t *testing.T) {
		_, err := matrix(t, map[string]string{
			"self.txtar": "-- in/sheet/A1 --\n1\n" +
				"-- declined --\nnot a perturbation's\n" +
				"-- delete --\nA1\n" +
				"-- out/parse/go/outcome --\npassed\n",
		}, nil, "parse")
		if err == nil || !regexp.MustCompile(`self\.txtar has problems of form:\n\tdeclined: .*\n\tdelete: .*\n\tout/parse/go/outcome: it goes in a packed file in a harness directory`).MatchString(err.Error()) {
			t.Errorf("got error %v, want the archive's problems with its declined, delete and update-written sections", err)
		}
	})
	t.Run("unwritten", func(t *testing.T) {
		_, err := matrix(t, map[string]string{"self.txtar": "-- in/sheet/A1 --\n1\n"}, map[string]string{
			"self/out/parse/outcome":                     "passed\n",
			"self/perturbation/looped/out/parse/outcome": "passed\n",
		}, "parse")
		if err == nil || !strings.Contains(err.Error(), "perturbation/looped/go has neither inputs nor a declined file") {
			t.Errorf("got error %v, want the unwritten variant named", err)
		}
	})
	t.Run("a test with no hypercase", func(t *testing.T) {
		_, err := matrix(t, map[string]string{"self.txtar": "-- in/sheet/A1 --\n1\n"}, map[string]string{"self/out/parse/outcome": "passed\n"}, "parse", "evalute")
		if want := "walkthrough/s's corpus has no hypercase of a test named evalute"; err == nil || err.Error() != want {
			t.Errorf("got error %v, want %q", err, want)
		}
	})
}
