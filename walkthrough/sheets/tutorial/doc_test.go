package tutorial

import (
	"bytes"
	"fmt"
	"os"
	"path"
	"path/filepath"
	"regexp"
	"slices"
	"strconv"
	"strings"
	"testing"

	"github.com/sdboyer/hypercase/archive"
)

// The tutorial's doc is TUTORIAL.md, at the repository's root. A code block
// in it can name what it shows with a marker, an HTML comment on the line
// directly before the block's opening fence. Paths are relative to this
// directory.
//
//	<!-- tutorial: file step06/parse_test.go -->
//	<!-- tutorial: diff step06/evaluate_test.go -->
//	<!-- tutorial: sections step07/testdata/sheet/twice.txtar variant/cycle/ -->
//	<!-- tutorial: matrix step06 parse evaluate -->
//
// A file block shows the file whole. A diff block shows the file's unified
// diff from the previous step's file at the same path, with the previous
// step's name, such as step05, written as this step's throughout, so that
// the diff shows only what the step changes. A sections block shows the
// sections of an archive that the names given match, in the archive's
// order, as txtar writes them: a name ending in a slash matches every
// section under it, and any other name the section of that name. A matrix
// block shows the outcome of each case of the step's corpus root: a row
// for each input, by archive and variant, and an entry for each test
// named, in that order. A marker starts at the line's first column, in
// lower case; a line that starts as one otherwise is reported, not read as
// prose.
const docPath = "../../../TUTORIAL.md"

var (
	docMarkerStart = regexp.MustCompile(`(?i)^[ \t]*<!--\s*tutorial\b`)
	docMarker      = regexp.MustCompile(`^<!-- tutorial: (file|diff|sections|matrix) ([^ ]+(?: [^ ]+)*) -->$`)
	stepDir        = regexp.MustCompile(`^step(\d\d)$`)
	// A marked block opens with three backticks and an optional info
	// string, and any line that CommonMark reads as its closing fence
	// closes it: three backticks or more, indented by at most three spaces,
	// then only spaces or tabs.
	openFence  = regexp.MustCompile("^```[^`]*$")
	closeFence = regexp.MustCompile("^ {0,3}```+[ \t]*$")
)

// TestDoc checks that each marked block of TUTORIAL.md shows what its
// marker names. In the project's update, it rewrites the blocks that
// differ.
func TestDoc(t *testing.T) {
	update := false
	switch v := os.Getenv("SHEETS_UPDATE_GOLDEN"); v {
	case "":
	case "1":
		update = true
	default:
		t.Fatalf("SHEETS_UPDATE_GOLDEN is %q; set it to 1 to update, or leave it unset", v)
	}
	doc, err := os.ReadFile(docPath)
	if err != nil {
		t.Fatal(err)
	}
	out, blocks, problems := regenerate(doc)
	for _, p := range problems {
		t.Error(p)
	}
	if blocks == 0 && len(problems) == 0 {
		t.Error("TUTORIAL.md has no marked blocks, so nothing in it is checked")
	}
	if bytes.Equal(out, doc) {
		return
	}
	if update {
		if err := os.WriteFile(docPath, out, 0o644); err != nil {
			t.Fatal(err)
		}
		return
	}
	got, want := strings.Split(string(doc), "\n"), strings.Split(string(out), "\n")
	n := 0
	for n < len(got) && n < len(want) && got[n] == want[n] {
		n++
	}
	line := func(ls []string) string {
		if n < len(ls) {
			return strconv.Quote(ls[n])
		}
		return "<end>"
	}
	t.Errorf("TUTORIAL.md differs from the code it shows, first at line %d:\n\tdoc:  %s\n\tcode: %s\nIf the change is intended, run SHEETS_UPDATE_GOLDEN=1 go test -count=1 ./... in walkthrough/sheets until a run changes nothing, and read the diff: the update writes the steps' archives while this test reads them, and go test's cache doesn't recheck TUTORIAL.md, which is outside the module.", n+1, line(got), line(want))
}

// regenerate returns doc with each marked block's contents regenerated, how
// many marked blocks it has, and a message for each problem, in doc order.
// A doc with a carriage return is returned as it is, with a problem for
// each line that has one: CommonMark ends a line at one, so its fences
// can't be found by splitting at newlines.
func regenerate(doc []byte) (out []byte, blocks int, problems []string) {
	lines := strings.SplitAfter(string(doc), "\n")
	for i, l := range lines {
		if strings.ContainsRune(l, '\r') {
			problems = append(problems, fmt.Sprintf("TUTORIAL.md:%d: the line has a carriage return; a line ends with a newline alone, as CommonMark's fences are found here", i+1))
		}
	}
	if problems != nil {
		return doc, 0, problems
	}
	var b strings.Builder
	for i := 0; i < len(lines); i++ {
		b.WriteString(lines[i])
		line := strings.TrimSuffix(lines[i], "\n")
		if !docMarkerStart.MatchString(line) {
			continue
		}
		fail := func(format string, args ...any) {
			problems = append(problems, fmt.Sprintf("TUTORIAL.md:%d: ", i+1)+fmt.Sprintf(format, args...))
		}
		m := docMarker.FindStringSubmatch(line)
		if m == nil {
			fail("malformed marker; want <!-- tutorial: file|diff|sections|matrix <args> -->")
			continue
		}
		if i+1 >= len(lines) || !openFence.MatchString(strings.TrimSuffix(lines[i+1], "\n")) {
			fail("the marker is not directly followed by a code block that opens with three backticks")
			continue
		}
		end := i + 2
		for end < len(lines) && !closeFence.MatchString(strings.TrimSuffix(lines[end], "\n")) {
			end++
		}
		if end == len(lines) {
			fail("its code block never closes")
			continue
		}
		blocks++
		body, err := generate(m[1], strings.Fields(m[2]))
		switch {
		case err != nil:
		case bytes.ContainsRune(body, '\r'):
			err = fmt.Errorf("what the marker names has a carriage return; a line ends with a newline alone, as CommonMark's fences are found here")
		case len(body) > 0 && body[len(body)-1] != '\n':
			err = fmt.Errorf("what the marker names doesn't end with a newline, and the block's closing fence starts a line")
		case slices.ContainsFunc(strings.Split(string(body), "\n"), closeFence.MatchString):
			err = fmt.Errorf("what the marker names has a line that is a closing fence, which would end the block early")
		}
		if err != nil {
			fail("%v", err)
			body = []byte(strings.Join(lines[i+2:end], ""))
		}
		b.WriteString(lines[i+1])
		b.Write(body)
		b.WriteString(lines[end])
		i = end
	}
	return []byte(b.String()), blocks, problems
}

// generate returns the contents of a block whose marker is of the kind
// given, with its arguments.
func generate(kind string, args []string) ([]byte, error) {
	switch kind {
	case "file":
		if len(args) != 1 {
			return nil, fmt.Errorf("a file marker names one file")
		}
		return os.ReadFile(filepath.FromSlash(args[0]))
	case "diff":
		if len(args) != 1 {
			return nil, fmt.Errorf("a diff marker names one file")
		}
		return stepDiff(args[0])
	case "sections":
		if len(args) < 2 {
			return nil, fmt.Errorf("a sections marker names an archive and its sections")
		}
		return sections(args[0], args[1:])
	default:
		if len(args) < 2 {
			return nil, fmt.Errorf("a matrix marker names a step and its tests")
		}
		return matrix(args[0], args[1:])
	}
}

// stepDiff returns the unified diff of the file at p, under a step's
// directory, from the previous step's file at the same path.
func stepDiff(p string) ([]byte, error) {
	step, rest, _ := strings.Cut(p, "/")
	m := stepDir.FindStringSubmatch(step)
	if m == nil || rest == "" {
		return nil, fmt.Errorf("%s is not a file under a step's directory", p)
	}
	n, _ := strconv.Atoi(m[1])
	prev := fmt.Sprintf("step%02d", n-1)
	old, err := os.ReadFile(filepath.FromSlash(path.Join(prev, rest)))
	if err != nil {
		return nil, err
	}
	cur, err := os.ReadFile(filepath.FromSlash(p))
	if err != nil {
		return nil, err
	}
	for _, f := range []struct {
		name string
		data []byte
	}{{path.Join(prev, rest), old}, {p, cur}} {
		if len(f.data) > 0 && f.data[len(f.data)-1] != '\n' {
			return nil, fmt.Errorf("%s doesn't end with a newline, and a diff block shows only whole lines", f.name)
		}
	}
	old = bytes.ReplaceAll(old, []byte(prev), []byte(step))
	d := unified(path.Join(prev, rest), old, p, cur)
	if d == nil {
		return nil, fmt.Errorf("%s is the same as %s, but for the step's name", p, path.Join(prev, rest))
	}
	return d, nil
}

// unified returns the unified diff of old and cur, with three lines of
// context, or nil when they are the same. Its edits are a longest common
// subsequence of their lines, with each change's deletions before its
// insertions. Each text ends with a newline.
func unified(oldName string, old []byte, curName string, cur []byte) []byte {
	a, b := strings.SplitAfter(string(old), "\n"), strings.SplitAfter(string(cur), "\n")
	a, b = a[:len(a)-1], b[:len(b)-1] // the empty string after the last newline
	// lcs[i][j] is the length of a longest common subsequence of a[i:] and
	// b[j:].
	lcs := make([][]int, len(a)+1)
	for i := range lcs {
		lcs[i] = make([]int, len(b)+1)
	}
	for i := len(a) - 1; i >= 0; i-- {
		for j := len(b) - 1; j >= 0; j-- {
			if a[i] == b[j] {
				lcs[i][j] = lcs[i+1][j+1] + 1
			} else {
				lcs[i][j] = max(lcs[i+1][j], lcs[i][j+1])
			}
		}
	}
	type edit struct {
		op   byte // ' ', '-' or '+'
		line string
		i, j int // the edit's line in a and in b, counted from 0
	}
	var edits []edit
	i, j := 0, 0
	for i < len(a) || j < len(b) {
		switch {
		case i < len(a) && j < len(b) && a[i] == b[j]:
			edits = append(edits, edit{' ', a[i], i, j})
			i, j = i+1, j+1
		case j == len(b) || i < len(a) && lcs[i+1][j] >= lcs[i][j+1]:
			edits = append(edits, edit{'-', a[i], i, j})
			i++
		default:
			edits = append(edits, edit{'+', b[j], i, j})
			j++
		}
	}
	const context = 3
	var out bytes.Buffer
	for k := 0; k < len(edits); {
		if edits[k].op == ' ' {
			k++
			continue
		}
		// A hunk runs from context lines before this change to context
		// lines after its last change, taking in each later change that at
		// most twice context unchanged lines separate from the one before.
		start, end := max(0, k-context), k
		for n := k; n < len(edits); n++ {
			if edits[n].op != ' ' {
				end = n + 1
			} else if n-end >= 2*context {
				break
			}
		}
		end = min(len(edits), end+context)
		var na, nb int
		for _, e := range edits[start:end] {
			if e.op != '+' {
				na++
			}
			if e.op != '-' {
				nb++
			}
		}
		at := func(line, n int) int { // a hunk's start, counted from 1, or the line before it when it has none
			if n == 0 {
				return line
			}
			return line + 1
		}
		if out.Len() == 0 {
			fmt.Fprintf(&out, "--- %s\n+++ %s\n", oldName, curName)
		}
		fmt.Fprintf(&out, "@@ -%d,%d +%d,%d @@\n", at(edits[start].i, na), na, at(edits[start].j, nb), nb)
		for _, e := range edits[start:end] {
			out.WriteByte(e.op)
			out.WriteString(e.line)
		}
		k = end
	}
	if out.Len() == 0 {
		return nil
	}
	return out.Bytes()
}

// sections returns the sections of the archive at p that names match, in
// the archive's order, as txtar writes them. Each name matches at least one
// section.
func sections(p string, names []string) ([]byte, error) {
	data, err := os.ReadFile(filepath.FromSlash(p))
	if err != nil {
		return nil, err
	}
	a := archive.Parse(data)
	var b bytes.Buffer
	matched := make([]bool, len(names))
	for _, s := range a.Sections {
		hit := false
		for i, n := range names {
			if s.Name == n || strings.HasSuffix(n, "/") && strings.HasPrefix(s.Name, n) {
				matched[i], hit = true, true
			}
		}
		if hit {
			fmt.Fprintf(&b, "-- %s --\n", s.Name)
			b.Write(s.Data)
		}
	}
	for i, n := range names {
		if !matched[i] {
			return nil, fmt.Errorf("%s has no section %s", p, n)
		}
	}
	return b.Bytes(), nil
}

// matrix returns the outcome of each case of the step's corpus root, for
// the tests named: one row per input, each base followed by its variants
// in the archive's order, and one entry per test. A case with no outcome
// is "-", and one a gaps line marks says so. A perturbation's variant that
// the perturbation declines, one with a declined section and no inputs
// beside it, is "declined" for each test; the reason is in the archive.
// One with neither is one the update has yet to write. Each archive is one
// archive.Check accepts, each perturbation's variant has inputs or a
// declined section, and each test named has an outcome in some row.
func matrix(step string, tests []string) ([]byte, error) {
	archives, err := filepath.Glob(filepath.Join(step, "testdata", "*", "*.txtar"))
	if err != nil {
		return nil, err
	}
	if len(archives) == 0 {
		return nil, fmt.Errorf("%s has no archive", step)
	}
	slices.Sort(archives)
	rows := [][]string{append([]string{"input"}, tests...)}
	ran := make([]bool, len(tests))
	for _, p := range archives {
		data, err := os.ReadFile(p)
		if err != nil {
			return nil, err
		}
		a := archive.Parse(data)
		if ps := a.Check(); len(ps) > 0 {
			msgs := make([]string, len(ps))
			for i, pr := range ps {
				msgs[i] = pr.String()
			}
			return nil, fmt.Errorf("%s has problems of form:\n\t%s", p, strings.Join(msgs, "\n\t"))
		}
		name := filepath.Base(filepath.Dir(p)) + "/" + strings.TrimSuffix(filepath.Base(p), ".txtar")
		inputs := []archive.VariantCase{{}} // the base, whose prefix is ""
		inputs = append(inputs, a.Variants()...)
		for _, v := range inputs {
			prefix, label := "", name
			if v.Kind != "" {
				prefix, label = v.Prefix(), name+"/"+v.Case()
			}
			row := []string{label}
			_, declined := a.Section(prefix + archive.Declined)
			if v.Kind == archive.Perturbation && !v.Inputs && !declined {
				return nil, fmt.Errorf("%s: %s has neither inputs nor a declined section, so the update has yet to write it", p, v.Case())
			}
			if v.Kind == archive.Perturbation && !v.Inputs {
				for range tests {
					row = append(row, archive.Declined)
				}
				rows = append(rows, row)
				continue
			}
			for i, test := range tests {
				data, ok := a.Section(prefix + archive.Out + "/" + test + "/" + archive.OutcomeFile)
				if !ok {
					row = append(row, "-")
					continue
				}
				o, err := archive.ParseOutcome(data)
				if err != nil {
					return nil, fmt.Errorf("%s: %s's %s case: %v", p, label, test, err)
				}
				ran[i] = true
				state := o.State
				if o.Detail != "" {
					state += " " + o.Detail
				}
				if marked(a, v, test) {
					state += " (known gap)"
				}
				row = append(row, state)
			}
			rows = append(rows, row)
		}
	}
	for i, test := range tests {
		if !ran[i] {
			return nil, fmt.Errorf("%s's corpus has no case of a test named %s", step, test)
		}
	}
	widths := make([]int, len(rows[0]))
	for _, r := range rows {
		for i, c := range r {
			widths[i] = max(widths[i], len(c))
		}
	}
	var b bytes.Buffer
	for _, r := range rows {
		var line string
		for i, c := range r {
			if i < len(r)-1 {
				c += strings.Repeat(" ", widths[i]-len(c)+2)
			}
			line += c
		}
		b.WriteString(strings.TrimRight(line, " ") + "\n")
	}
	return b.Bytes(), nil
}

// marked reports whether a gaps line marks the test's case of the input v
// of the archive: a line of a hand-written variant's own gaps, or of the
// base's, which also marks its perturbations' variants.
func marked(a *archive.Archive, v archive.VariantCase, test string) bool {
	gaps, perturbation := a.Gaps(), ""
	switch v.Kind {
	case archive.Variant:
		gaps = v.Gaps
	case archive.Perturbation:
		perturbation = v.Name
	}
	for _, g := range gaps {
		if g.Perturbation == perturbation && g.Column == test {
			return true
		}
	}
	return false
}

// TestUnified: a diff of two changes far apart is two hunks, and of two
// changes close together one, as diff -U3 writes them; and texts that are
// the same have none.
func TestUnified(t *testing.T) {
	old := "a\nb\nc\nd\ne\nf\ng\nh\ni\nj\nk\nl\nm\nn\n"
	tests := []struct {
		name, cur, want string
	}{
		{
			name: "far apart",
			cur:  "a\nB\nc\nd\ne\nf\ng\nh\ni\nj\nk\nl\nM\nn\n",
			want: "--- old\n+++ cur\n" +
				"@@ -1,5 +1,5 @@\n a\n-b\n+B\n c\n d\n e\n" +
				"@@ -10,5 +10,5 @@\n j\n k\n l\n-m\n+M\n n\n",
		},
		{
			name: "close together",
			cur:  "a\nB\nc\nd\ne\nf\ng\nh\nI\nj\nk\nl\nm\nn\n",
			want: "--- old\n+++ cur\n" +
				"@@ -1,12 +1,12 @@\n a\n-b\n+B\n c\n d\n e\n f\n g\n h\n-i\n+I\n j\n k\n l\n",
		},
		{
			name: "seven lines apart",
			cur:  "A\nb\nc\nd\ne\nf\ng\nh\nI\nj\nk\nl\nm\nn\n",
			want: "--- old\n+++ cur\n" +
				"@@ -1,4 +1,4 @@\n-a\n+A\n b\n c\n d\n" +
				"@@ -6,7 +6,7 @@\n f\n g\n h\n-i\n+I\n j\n k\n l\n",
		},
		{
			name: "added at the start, deleted at the end",
			cur:  "0\na\nb\nc\nd\ne\nf\ng\nh\ni\nj\nk\nl\nm\n",
			want: "--- old\n+++ cur\n" +
				"@@ -1,3 +1,4 @@\n+0\n a\n b\n c\n" +
				"@@ -11,4 +12,3 @@\n k\n l\n m\n-n\n",
		},
	}
	for _, tt := range tests {
		if got := string(unified("old", []byte(old), "cur", []byte(tt.cur))); got != tt.want {
			t.Errorf("%s: got\n%s\nwant\n%s", tt.name, got, tt.want)
		}
	}
	if got := unified("old", []byte(old), "cur", []byte(old)); got != nil {
		t.Errorf("the same texts: got\n%s\nwant none", got)
	}
}

// TestRegenerate: a near miss of a marker, a block that opens with more
// than three backticks, contents that don't end with a newline, have a
// line CommonMark reads as a closing fence, or have a carriage return, and
// a matrix of a test with no case are each a problem, and leave the block
// as it was. A carriage return in the doc is a problem, and leaves the
// whole doc as it was. A block ends at the first line CommonMark reads as
// its closing fence, and contents with
// lines that only look like one are shown. A case with files runs in a
// temp directory that holds them.
func TestRegenerate(t *testing.T) {
	tests := []struct {
		name, doc string
		want      string // the doc regenerated, when not the doc as it was
		problem   string // the start of the one problem, or "" for none
		files     map[string]string
	}{
		{
			name:  "closed by an indented, longer fence",
			doc:   "<!-- tutorial: file f.txt -->\n```\nold\n  ````\t\n",
			want:  "<!-- tutorial: file f.txt -->\n```\nnew\n  ````\t\n",
			files: map[string]string{"f.txt": "new\n"},
		},
		{
			name:  "lines that are no closing fence",
			doc:   "<!-- tutorial: file f.txt -->\n```\nold\n```\n",
			want:  "<!-- tutorial: file f.txt -->\n```\n    ```\n```go\n`` \n```\n",
			files: map[string]string{"f.txt": "    ```\n```go\n`` \n"},
		},
		{
			name:    "a closing fence then a tab",
			doc:     "<!-- tutorial: file fence.txt -->\n```\nx\n```\n",
			problem: "TUTORIAL.md:1: what the marker names has a line that is a closing fence",
			files:   map[string]string{"fence.txt": "a\n```\t\nb\n"},
		},
		{
			name:    "a marker in upper case",
			doc:     "<!-- Tutorial: file step01/evaluate_test.go -->\n```\nx\n```\n",
			problem: "TUTORIAL.md:1: malformed marker",
		},
		{
			name:    "an indented marker",
			doc:     "  <!-- tutorial: file step01/evaluate_test.go -->\n```\nx\n```\n",
			problem: "TUTORIAL.md:1: malformed marker",
		},
		{
			name:    "no final newline",
			doc:     "<!-- tutorial: file nonl.txt -->\n```\nx\n```\n",
			problem: "TUTORIAL.md:1: what the marker names doesn't end with a newline",
			files:   map[string]string{"nonl.txt": "no newline"},
		},
		{
			name:    "a closing fence",
			doc:     "<!-- tutorial: file fence.txt -->\n```\nx\n```\n",
			problem: "TUTORIAL.md:1: what the marker names has a line that is a closing fence",
			files:   map[string]string{"fence.txt": "a\n```\nb\n"},
		},
		{
			name:    "an indented closing fence",
			doc:     "<!-- tutorial: file fence.txt -->\n```\nx\n```\n",
			problem: "TUTORIAL.md:1: what the marker names has a line that is a closing fence",
			files:   map[string]string{"fence.txt": "a\n ```` \nb\n"},
		},
		{
			name:    "a marker indented with a tab",
			doc:     "\t<!-- tutorial: file step01/evaluate_test.go -->\n```\nx\n```\n",
			problem: "TUTORIAL.md:1: malformed marker",
		},
		{
			name:    "four backticks",
			doc:     "<!-- tutorial: file step01/evaluate_test.go -->\n````\nx\n````\n",
			problem: "TUTORIAL.md:1: the marker is not directly followed by a code block that opens with three backticks",
		},
		{
			name:    "a carriage return in the doc",
			doc:     "prose\r\n",
			problem: "TUTORIAL.md:1: the line has a carriage return",
		},
		{
			name:    "a carriage return on a fence",
			doc:     "<!-- tutorial: file f.txt -->\n```\nold\n```\r\nprose\n\n```\nunmarked\n```\n",
			problem: "TUTORIAL.md:4: the line has a carriage return",
			files:   map[string]string{"f.txt": "new\n"},
		},
		{
			name:    "a carriage return in a file",
			doc:     "<!-- tutorial: file crlf.txt -->\n```\nx\n```\n",
			problem: "TUTORIAL.md:1: what the marker names has a carriage return",
			files:   map[string]string{"crlf.txt": "a\n```\r\nb\n"},
		},
		{
			name:    "a test with no case",
			doc:     "<!-- tutorial: matrix step06 evalute -->\n```\nx\n```\n",
			problem: "TUTORIAL.md:1: step06's corpus has no case of a test named evalute",
		},
	}
	for _, tt := range tests {
		t.Run(tt.name, func(t *testing.T) {
			if tt.files != nil {
				t.Chdir(t.TempDir())
				for name, data := range tt.files {
					if err := os.WriteFile(name, []byte(data), 0o644); err != nil {
						t.Fatal(err)
					}
				}
			}
			out, _, problems := regenerate([]byte(tt.doc))
			switch {
			case tt.problem == "" && len(problems) != 0:
				t.Errorf("got problems %q, want none", problems)
			case tt.problem != "" && (len(problems) != 1 || !strings.HasPrefix(problems[0], tt.problem)):
				t.Errorf("got problems %q, want one starting %q", problems, tt.problem)
			}
			want := tt.want
			if want == "" {
				want = tt.doc
			}
			if string(out) != want {
				t.Errorf("got\n%s\nwant\n%s", out, want)
			}
		})
	}
}

// TestMatrix: a perturbation's variant that the perturbation declines, one
// with a declined section and no inputs, has an entry for each test, as
// every other row does; one whose declined section sits beside its inputs
// is a case like any other. An archive that archive.Check refuses, and a
// perturbation's variant with neither, are each a problem.
func TestMatrix(t *testing.T) {
	write := func(t *testing.T, archives map[string]string) {
		t.Chdir(t.TempDir())
		dir := filepath.Join("step07", "testdata", "sheet")
		if err := os.MkdirAll(dir, 0o755); err != nil {
			t.Fatal(err)
		}
		for name, data := range archives {
			if err := os.WriteFile(filepath.Join(dir, name), []byte(data), 0o644); err != nil {
				t.Fatal(err)
			}
		}
	}
	t.Run("declined", func(t *testing.T) {
		write(t, map[string]string{
			"self.txtar": "-- in/sheet/A1 --\n=A1\n" +
				"-- out/evaluate/outcome --\nfailed\n" +
				"-- out/parse/outcome --\npassed\n" +
				"-- perturbation/looped/declined --\nA1 already refers to itself.\n",
			"two.txtar": "-- in/sheet/A1 --\n2\n" +
				"-- out/evaluate/outcome --\npassed\n" +
				"-- out/parse/outcome --\npassed\n" +
				"-- perturbation/looped/in/sheet/A1 --\n=A1\n" +
				"-- perturbation/looped/declined --\nA1 already refers to itself.\n" +
				"-- perturbation/looped/out/evaluate/outcome --\npassed\n" +
				"-- perturbation/looped/out/parse/outcome --\npassed\n",
		})
		got, err := matrix("step07", []string{"parse", "evaluate"})
		if err != nil {
			t.Fatal(err)
		}
		want := "input                           parse     evaluate\n" +
			"sheet/self                      passed    failed\n" +
			"sheet/self/perturbation/looped  declined  declined\n" +
			"sheet/two                       passed    passed\n" +
			"sheet/two/perturbation/looped   passed    passed\n"
		if string(got) != want {
			t.Errorf("got\n%s\nwant\n%s", got, want)
		}
	})
	t.Run("refused", func(t *testing.T) {
		write(t, map[string]string{
			"self.txtar": "-- in/sheet/A1 --\n1\n" +
				"-- declined --\nnot a perturbation's\n" +
				"-- delete --\nA1\n" +
				"-- out/parse/outcome --\npassed\n",
		})
		_, err := matrix("step07", []string{"parse"})
		if err == nil || !regexp.MustCompile(`self\.txtar has problems of form:\n\tdeclined: .*\n\tdelete: `).MatchString(err.Error()) {
			t.Errorf("got error %v, want the archive's problems with its declined and delete sections", err)
		}
	})
	t.Run("unwritten", func(t *testing.T) {
		write(t, map[string]string{
			"self.txtar": "-- in/sheet/A1 --\n1\n" +
				"-- out/parse/outcome --\npassed\n" +
				"-- perturbation/looped/out/parse/outcome --\npassed\n",
		})
		_, err := matrix("step07", []string{"parse"})
		if err == nil || !strings.Contains(err.Error(), "perturbation/looped has neither inputs nor a declined section") {
			t.Errorf("got error %v, want the unwritten variant named", err)
		}
	})
}
