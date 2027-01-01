package report

import (
	"fmt"
	"slices"
	"strings"
	"testing"

	"github.com/sdboyer/hypercase/internal/diff"
)

// mdReport is a report with an entry in each of the Markdown report's
// sections, and every kind of line a change shows.
func mdReport() *Report {
	issue := Text{{Text: "Waits on "}, {Text: "sheets#3", URL: "https://example.com/sheets/issues/3"}, {Text: "."}}
	return &Report{
		A:    Rev{Name: "main", Commit: "0123456789abcdef0123456789abcdef01234567"},
		B:    Rev{Name: "fedcba9876543210fedcba9876543210fedcba98", Commit: "fedcba9876543210fedcba9876543210fedcba98"},
		Root: "step09",
		Problems: []Problem{
			{At: "fedcba9876543210fedcba9876543210fedcba98", Where: "testdata/sheet/x.txtar, gaps, line 1", Msg: "the line names the test y."},
			{At: "fedcba9876543210fedcba9876543210fedcba98", Msg: "two registries claim calc."},
			{At: "main", FromA: true, Where: "testdata/sheet/", Msg: "the directory holds 1 hypercase of z."},
		},
		Findings: []FindingsChange{{Package: "step09", Check: "codes", Description: Text{{Text: "Every code is some hypercase's."}}, Disappeared: []string{"S101"}, Appeared: []string{"S202", "S203"}}},
		Changes: []Change{
			{Rank: OutcomeChanged, Input: "sheet/negative", Test: "parse", Before: "failed; codes S101", After: "passed", Inputs: "changed", Closed: issue,
				Files: []FileChange{{Path: "error.txt", How: "removed", Diff: []diff.Line{{Kind: '-', Text: "A1: unexpected \"-\"", NoNewline: true}}, Removed: 1}}},
			{Rank: Disappeared, Input: "sheet/blank", Test: "format", Before: "skipped no formulas", Gap: Text{{Text: "Waits on sheets#5."}}, GapMisplaced: true},
			{Rank: BytesChanged, Input: "sheet/loop", Test: "calc", Before: "passed; codes S201", After: "passed; codes S201", Gap: Text{{Text: "Waits on sheets#4."}},
				Files: []FileChange{
					{Path: "error.txt", How: "changed", Diff: []diff.Line{{Kind: '-', Text: "A1 -> B1"}, {Kind: '+', Text: "cycle: A1 -> B1"}, {Kind: ' ', Text: "  sheet/A1:1: =B1"}, {Kind: diff.Skip}}, Added: 1, Removed: 1,
						Ranges: []RangeLine{{Kind: '-', Text: "sheet/A1 1-1"}, {Kind: '+', Text: "sheet/A1 1-2"}}},
					{Path: "stdout.txt", How: "changed", Diff: []diff.Line{{Kind: diff.Unaligned, Old: 10000, New: 10000}}, Unaligned: true},
				}},
			{Rank: RangesChanged, Input: "sheet/div", Test: "calc", After: "passed", Inputs: "changed",
				Files: []FileChange{{Path: "stdout.txt", How: RangesOnly, Ranges: []RangeLine{{Kind: '+', Text: "sheet/C1 1-1"}}}}},
			{Rank: Appeared, Input: "sheet/twice/perturbation/looped/go", Test: "format", After: "passed", Inputs: "added", Gap: issue, GapClosed: true,
				Flaws: []Flaw{{Name: "circular", How: Given}},
				Files: []FileChange{{Path: "via/import/go/sheet/A1", Product: true, How: "added", Diff: []diff.Line{{Kind: '+', Text: "=A1"}}, Added: 1}}},
		},
		Matrices: []Matrix{{Corpus: "sheet", Rows: []Row{
			{Input: "sheet/div", Hypercases: []Hypercase{{Test: "calc", Present: true, Outcome: "passed", State: "passed"}, {Test: "evaluate", Present: true, Outcome: "panicked", State: "panicked", Fails: true}}},
			{Input: "sheet/twice/perturbation/looped/go", Hypercases: []Hypercase{{Test: "format", Present: true, Outcome: "passed", State: "passed", Gap: issue, Fails: true, Closed: true}}},
			// The run fails this hypercase, its line aside, yet it is
			// labelled a known gap, as the view labels it: #136.
			{Input: "sheet/twice/variant/skipped", Hypercases: []Hypercase{{Test: "format", Present: true, Outcome: "skipped no formulas", State: "skipped", Gap: issue, Fails: true}}},
		}}},
	}
}

// TestWriteMarkdown: with no view, the Markdown report opens with the
// state and the revisions, a revision named by its hash shown by its
// commit alone, and follows with the details' sections, each folded: the
// hypercases the run fails at B, the known gaps closed, the changed findings,
// the problems at B, then those at A, which the state names for A, the
// ranked changes to the hypercases at A, each hypercase a list item with its files'
// paths and line counts, and last the hypercases that appeared. A gap on
// a hypercase whose test passed is labelled a closed gap, one on a hypercase that
// ran nothing a misplaced gap, and any other a known gap.
func TestWriteMarkdown(t *testing.T) {
	var b strings.Builder
	if err := mdReport().WriteMarkdown(&b, MarkdownOptions{MaxBytes: DefaultMaxBytes}); err != nil {
		t.Fatal(err)
	}
	const want = "### hypercase report\n\n" +
		"**3 hypercases fail** · 4 hypercases changed · 1 hypercase appeared · 1 known gap closed · 1 corpus check's findings changed · 2 problems · 1 problem at `main` (`0123456789ab`)\n\n" +
		"From `main` (`0123456789ab`) to `fedcba987654`, over the corpus root `step09`.\n\n" +
		"<details><summary>3 hypercases fail at <code>fedcba987654</code></summary>\n\n" +
		"- `sheet/div` `evaluate`: `panicked`\n" +
		"- `sheet/twice/perturbation/looped/go` `format`: `passed`, closed gap: Waits on [sheets\\#3](<https://example.com/sheets/issues/3>)\\.\n" +
		"- `sheet/twice/variant/skipped` `format`: `skipped no formulas`, known gap: Waits on [sheets\\#3](<https://example.com/sheets/issues/3>)\\.\n" +
		"\n</details>\n\n" +
		"<details><summary>1 known gap closed</summary>\n\n" +
		"- `sheet/negative` `parse`: Waits on [sheets\\#3](<https://example.com/sheets/issues/3>)\\.\n" +
		"\n</details>\n\n" +
		"<details><summary>1 corpus check's findings changed</summary>\n\n" +
		"`step09` `codes`: Every code is some hypercase\\'s\\.\n\n" +
		"```diff\n- S101\n+ S202\n+ S203\n```\n\n" +
		"</details>\n\n" +
		"<details><summary>2 problems at <code>fedcba987654</code></summary>\n\n" +
		"- `testdata/sheet/x.txtar, gaps, line 1`: the line names the test y\\.\n" +
		"- two registries claim calc\\.\n" +
		"\n</details>\n\n" +
		"<details><summary>1 problem at <code>main</code> (<code>0123456789ab</code>)</summary>\n\n" +
		"- `testdata/sheet/`: the directory holds 1 hypercase of z\\.\n" +
		"\n</details>\n\n" +
		"<details><summary>4 hypercases changed: 1 outcome changed, 1 disappeared, 1 bytes changed, 1 ranges changed</summary>\n\n" +
		"**outcome changed: 1**\n\n" +
		"- `sheet/negative` `parse`: `failed; codes S101` to `passed`\n" +
		"  - Known gap closed: Waits on [sheets\\#3](<https://example.com/sheets/issues/3>)\\.\n" +
		"  - `error.txt` removed, +0 -1\n" +
		"  - Its inputs file changed\n" +
		"\n**disappeared: 1**\n\n" +
		"- `sheet/blank` `format`: `skipped no formulas`\n" +
		"  - Misplaced gap: Waits on sheets\\#5\\.\n" +
		"\n**bytes changed: 1**\n\n" +
		"- `sheet/loop` `calc`: `passed; codes S201`\n" +
		"  - Known gap: Waits on sheets\\#4\\.\n" +
		"  - `error.txt` changed, +1 -1, and its reverse map changed\n" +
		"  - `stdout.txt` changed, partly unaligned\n" +
		"\n**ranges changed: 1**\n\n" +
		"- `sheet/div` `calc`: `passed`\n" +
		"  - `stdout.txt`: its reverse map changed\n" +
		"  - Its inputs file changed\n" +
		"\n</details>\n\n" +
		"<details><summary>1 hypercase appeared</summary>\n\n" +
		"- `sheet/twice/perturbation/looped/go` `format`: `passed`, closed gap: Waits on [sheets\\#3](<https://example.com/sheets/issues/3>)\\.\n" +
		"\n</details>\n"
	if got := b.String(); got != want {
		t.Errorf("the report differs (-want +got):\n%s", diff.Lines([]byte(want), []byte(got)))
	}
}

// TestWriteMarkdownView: with a view, the Markdown report is its head
// alone: the state, the line saying why it shows no change, where it says
// so, the link to the view and the revisions. The view shows the details,
// so there are none to cut, and the cap is not read: under a cap below the
// head's length, or none, the report is the same.
func TestWriteMarkdownView(t *testing.T) {
	const view = "https://example.com/view.html"
	const link = "[The view of this change](<https://example.com/view.html>)\n\n"
	const revs = "From `main` (`0123456789ab`) to `fedcba987654`, over the corpus root `step09`.\n"
	// A report that read nothing at A has no changes or changed findings,
	// and only the problems at B, as Build makes it.
	unread := mdReport()
	unread.Changes, unread.Findings, unread.Problems = nil, nil, unread.Problems[:2]
	unread.Unread = "testdata/hypercase.json at main has registry format 1, so the report shows no change since main."
	for _, tt := range []struct {
		r    *Report
		want string
	}{
		{mdReport(), "### hypercase report\n\n" +
			"**3 hypercases fail** · 4 hypercases changed · 1 hypercase appeared · 1 known gap closed · 1 corpus check's findings changed · 2 problems · 1 problem at `main` (`0123456789ab`)\n\n" +
			link + revs},
		{unread, "### hypercase report\n\n" +
			"**3 hypercases fail** · no change shown · 2 problems\n\n" +
			"testdata\\/hypercase\\.json at main has registry format 1\\, so the report shows no change since main\\.\n\n" +
			link + revs},
	} {
		for _, limit := range []int{DefaultMaxBytes, 1, 0} {
			var b strings.Builder
			if err := tt.r.WriteMarkdown(&b, MarkdownOptions{ViewURL: view, MaxBytes: limit}); err != nil {
				t.Fatalf("under a cap of %d: %v", limit, err)
			}
			if got := b.String(); got != tt.want {
				t.Errorf("under a cap of %d, the report differs (-want +got):\n%s", limit, diff.Lines([]byte(tt.want), []byte(got)))
			}
		}
	}
}

// TestWriteMarkdownCut: under every cap from the least that holds the
// state and the line saying where the details stop, the report is no
// longer than the cap; it is the whole report where that fits, and
// otherwise the whole report's state, then its details up to an entry,
// each section it opens closed, then the line, which names the HTML page
// hypercase report writes. Under a smaller cap, it fails and writes
// nothing.
func TestWriteMarkdownCut(t *testing.T) {
	r := mdReport()
	write := func(limit int) (string, error) {
		var b strings.Builder
		err := r.WriteMarkdown(&b, MarkdownOptions{MaxBytes: limit})
		return b.String(), err
	}
	full, err := write(DefaultMaxBytes)
	if err != nil {
		t.Fatal(err)
	}
	head := r.mdHead("")
	note := func(limit int) string {
		return fmt.Sprintf("The details stop here, to keep this comment within %d bytes. `hypercase report` writes the whole report as an HTML page.\n", limit)
	}
	least := 1
	for len(head)+len(note(least)) > least {
		least++
	}
	if got, err := write(least - 1); err == nil || got != "" {
		t.Errorf("under a cap of %d, below the state and the line, the report is %q, with the error %v, want none and an error", least-1, got, err)
	}
	var cuts int
	for limit := least; limit <= len(full)+1; limit++ {
		got, err := write(limit)
		if err != nil {
			t.Fatalf("under a cap of %d: %v", limit, err)
		}
		if len(got) > limit {
			t.Fatalf("under a cap of %d, the report is %d bytes", limit, len(got))
		}
		if limit >= len(full) {
			if got != full {
				t.Errorf("under a cap of %d, which the whole report fits, the report is\n%s", limit, got)
			}
			continue
		}
		cuts++
		body, ok := strings.CutSuffix(got, note(limit))
		if !ok || !strings.HasPrefix(body, head) {
			t.Fatalf("under a cap of %d, the report doesn't start with the state and end with the line:\n%s", limit, got)
		}
		// What comes before the line is the whole report's, up to the
		// end of an entry, then the end tags of the sections it opened.
		details := strings.TrimSuffix(body, "\n")
		opened := strings.Count(details, "<details>")
		if closed := strings.Count(details, "</details>"); opened != closed {
			t.Fatalf("under a cap of %d, the report opens %d details and closes %d:\n%s", limit, opened, closed, got)
		}
		if n := strings.Count(details, "```"); n%2 != 0 {
			t.Fatalf("under a cap of %d, the report leaves a code block open:\n%s", limit, got)
		}
		kept := strings.TrimSuffix(strings.TrimSuffix(details, "</details>\n"), "\n")
		if !strings.HasPrefix(full, kept) {
			t.Fatalf("under a cap of %d, the report's details aren't the whole report's, up to an entry:\n%s", limit, got)
		}
	}
	if cuts == 0 {
		t.Error("no cap cut the report")
	}
}

// TestWriteMarkdownProblemsAtA: a problem found only at A, as where the
// change fixes it, is not counted as the state's problems: the state names
// it for A.
func TestWriteMarkdownProblemsAtA(t *testing.T) {
	r := &Report{
		A:        Rev{Name: "main", Commit: "0123456789abcdef0123456789abcdef01234567"},
		B:        Rev{Name: "HEAD", Commit: "fedcba9876543210fedcba9876543210fedcba98"},
		Root:     "step09",
		Problems: []Problem{{At: "main", FromA: true, Msg: "two registries claim calc."}},
	}
	var b strings.Builder
	if err := r.WriteMarkdown(&b, MarkdownOptions{MaxBytes: DefaultMaxBytes}); err != nil {
		t.Fatal(err)
	}
	const want = "### hypercase report\n\n" +
		"0 hypercases fail · 0 hypercases changed · 1 problem at `main` (`0123456789ab`)\n\n" +
		"From `main` (`0123456789ab`) to `HEAD` (`fedcba987654`), over the corpus root `step09`.\n\n" +
		"<details><summary>1 problem at <code>main</code> (<code>0123456789ab</code>)</summary>\n\n" +
		"- two registries claim calc\\.\n" +
		"\n</details>\n"
	if got := b.String(); got != want {
		t.Errorf("the report differs (-want +got):\n%s", diff.Lines([]byte(want), []byte(got)))
	}
}

// TestWriteMarkdownEscapes: what an archive or a registry holds, and a
// revision's name, reads as itself in the Markdown report, never as
// markup: in a summary, it is escaped as HTML; in a code span or a code
// block, its fences are longer than its runs of backticks; in prose, each
// ASCII punctuation character is escaped; and a line break becomes a space
// wherever one would end a line.
func TestWriteMarkdownEscapes(t *testing.T) {
	const evil = "</details><script>alert(1)</script> *a* `b` ``` $x$ :smile: @me #1\nnext"
	r := &Report{
		A: Rev{Name: "a", Commit: "a"}, B: Rev{Name: "x</summary><b>&amp;", Commit: "b"}, Root: ".",
		Problems: []Problem{{At: "x</summary><b>&amp;", Where: evil, Msg: evil}},
		Findings: []FindingsChange{{Package: "step09", Check: "codes", Appeared: []string{"```` " + evil}}},
		Changes: []Change{
			{Rank: BytesChanged, Input: "sheet/x", Test: "calc", Before: "passed " + evil, After: "passed " + evil, Gap: Text{{Text: evil, URL: "https://example.com/a b<c>(d)\n"}},
				Files: []FileChange{{Path: "out " + evil, How: "added", Diff: []diff.Line{{Kind: '+', Text: "x"}}, Added: 1}}},
			{Rank: Appeared, Input: "sheet/" + evil, Test: evil, After: "passed"},
			{Rank: Appeared, Input: "sheet/" + evil, Test: "calc", After: "passed " + evil, Gap: Text{{Text: evil}}},
		},
	}
	var b strings.Builder
	if err := r.WriteMarkdown(&b, MarkdownOptions{MaxBytes: DefaultMaxBytes}); err != nil {
		t.Fatal(err)
	}
	got := b.String()
	for _, want := range []string{
		"<details><summary>1 problem at <code>x&lt;/summary&gt;&lt;b&gt;&amp;amp;</code> (<code>b</code>)</summary>\n",
		"From `a` to `x</summary><b>&amp;` (`b`)",
		"- `sheet/x` `calc`: ```` passed </details><script>alert(1)</script> *a* `b` ``` $x$ :smile: @me #1 next ````\n",
		"  - ```` out </details><script>alert(1)</script> *a* `b` ``` $x$ :smile: @me #1 next ```` added, +1 -0\n",
		"- ```` </details><script>alert(1)</script> *a* `b` ``` $x$ :smile: @me #1 next ````: \\<\\/details\\>\\<script\\>alert\\(1\\)\\<\\/script\\> \\*a\\* \\`b\\` \\`\\`\\` \\$x\\$ \\:smile\\: \\@me \\#1 next\n",
		"  - Known gap: [\\<\\/details\\>", "](<https://example.com/a%20b%3Cc%3E(d)%0A>)",
		"`````diff\n+ ```` </details><script>alert(1)</script> *a* `b` ``` $x$ :smile: @me #1\nnext\n`````\n",
		"- ```` sheet/</details><script>alert(1)</script> *a* `b` ``` $x$ :smile: @me #1 next ````: ```` </details><script>alert(1)</script> *a* `b` ``` $x$ :smile: @me #1 next ````\n" +
			"- ```` sheet/</details><script>alert(1)</script> *a* `b` ``` $x$ :smile: @me #1 next ```` `calc`: ```` passed </details><script>alert(1)</script> *a* `b` ``` $x$ :smile: @me #1 next ````, known gap: \\<\\/details\\>",
	} {
		if !strings.Contains(got, want) {
			t.Errorf("the report doesn't hold\n%s\nIt is:\n%s", want, got)
		}
	}
	if n := strings.Count(got, "<details>"); n != strings.Count(got, "</details>")-8 {
		t.Errorf("the report has %d details tags and %d end tags, where the archive's text adds eight end tags, each escaped or in code:\n%s", n, strings.Count(got, "</details>"), got)
	}
}

// TestMDCodeBlank records a known gap, #130: a code span of an empty
// string is two backticks, which Markdown reads as no code span, and one
// of spaces alone keeps its padding. No caller passes either today. What
// is right is a span that reads as the string; a fix makes this test
// require it.
func TestMDCodeBlank(t *testing.T) {
	for _, tt := range []struct{ in, want string }{
		{"", "``"},
		{"   ", "`     `"},
	} {
		if got := mdCode(tt.in); got != tt.want {
			t.Errorf("mdCode(%q) is %q, where today it is %q (#130). If #130 is fixed, make this test require a span that reads as the string.", tt.in, got, tt.want)
		}
	}
}

// TestWriteMarkdownZeroCap records a known gap, #130: options with no
// ViewURL and no MaxBytes cap the report at 0 bytes, so WriteMarkdown
// fails, writing nothing, though DefaultMaxBytes exists. Only the command
// sets the options today, and it always sets the cap. What is right is
// undecided: a zero cap that means the default, or one refused as unset.
func TestWriteMarkdownZeroCap(t *testing.T) {
	var b strings.Builder
	err := mdReport().WriteMarkdown(&b, MarkdownOptions{})
	if err == nil || b.Len() > 0 {
		t.Errorf("with no cap, WriteMarkdown wrote %d bytes and returned %v, where today it fails, writing nothing (#130). If #130 is fixed, make this test require what it decides.", b.Len(), err)
	}
}

// TestWriteMarkdownAppearedCrowdsNothingOut: a change that adds many
// hypercases, each with a long outcome and long files, leaves the report room
// for the changes to hypercases that existed. Those come first; the hypercases that
// appeared come last, one line per input naming its tests, without their
// outcomes or files, so 400 of them fit under the cap, and a bytes changed
// hypercase is shown whole.
func TestWriteMarkdownAppearedCrowdsNothingOut(t *testing.T) {
	long := strings.Repeat("A1 =B1 + C1 ", 7)
	var added []diff.Line
	for range 60 {
		added = append(added, diff.Line{Kind: '+', Text: long})
	}
	outcome := "passed; reads " + strings.Repeat("circular dangling malformed ", 10)
	tests := []string{"calc", "evaluate", "format", "parse", "resolve"}
	r := &Report{A: Rev{Name: "main", Commit: "main"}, B: Rev{Name: "HEAD", Commit: "HEAD"}, Root: "step09"}
	for i := range 80 {
		for _, test := range tests {
			r.Changes = append(r.Changes, Change{Rank: Appeared, Input: fmt.Sprintf("sheet/new%02d", i), Test: test, After: outcome, Inputs: "added",
				Files: []FileChange{{Path: "stdout.txt", How: "added", Diff: added, Added: len(added)}}})
		}
	}
	r.Changes = append(r.Changes, Change{Rank: BytesChanged, Input: "sheet/loop", Test: "calc", Before: "passed; codes S201", After: "passed; codes S201",
		Files: []FileChange{{Path: "error.txt", How: "changed", Diff: []diff.Line{{Kind: '-', Text: "A1 -> B1"}, {Kind: '+', Text: "cycle: A1 -> B1"}}, Added: 1, Removed: 1}}})
	slices.SortStableFunc(r.Changes, func(x, y Change) int { return int(x.Rank) - int(y.Rank) })
	var b strings.Builder
	if err := r.WriteMarkdown(&b, MarkdownOptions{MaxBytes: DefaultMaxBytes}); err != nil {
		t.Fatal(err)
	}
	got := b.String()
	wants := []string{
		"0 hypercases fail · 1 hypercase changed · 400 hypercases appeared\n",
		"<details><summary>1 hypercase changed: 1 bytes changed</summary>\n\n**bytes changed: 1**\n\n- `sheet/loop` `calc`: `passed; codes S201`\n  - `error.txt` changed, +1 -1\n",
		"<details><summary>400 hypercases appeared</summary>\n\n",
	}
	for i := range 80 {
		wants = append(wants, fmt.Sprintf("- `sheet/new%02d`: `calc`, `evaluate`, `format`, `parse`, `resolve`\n", i))
	}
	for _, want := range wants {
		if !strings.Contains(got, want) {
			t.Errorf("the report doesn't hold\n%s", want)
		}
	}
	if strings.Contains(got, "details stop here") || strings.Contains(got, long) || strings.Contains(got, outcome) {
		t.Errorf("the report is cut, or shows an appeared hypercase's outcome or file, in %d bytes", len(got))
	}
	if t.Failed() {
		t.Logf("the report, %d bytes:\n%s", len(got), got[:min(len(got), 1500)])
	}
}

// TestWriteMarkdownNoFileLines: the Markdown report shows no line of a
// hypercase's files, nor of their reverse maps, under any rank: each file is
// its path, how it changed, how many lines it adds and removes and
// whether its reverse map changed too, or, for a file whose reverse map
// alone changed, that it did. The change commits
// every such file, and the page and the view show its lines.
func TestWriteMarkdownNoFileLines(t *testing.T) {
	lines := []diff.Line{{Kind: '-', Text: "a file's removed line"}, {Kind: '+', Text: "a file's added line"}, {Kind: ' ', Text: "a file's context line"}, {Kind: diff.Skip}}
	ranges := []RangeLine{{Kind: '-', Text: "sheet/A1 1-1 a map's removed range"}, {Kind: '+', Text: "sheet/A1 1-2 a map's added range"}}
	files := func(how string) []FileChange {
		return []FileChange{
			{Path: "error.txt", How: how, Diff: lines, Added: 1, Removed: 1, Ranges: ranges},
			{Path: "via/import/go/sheet/A1", Product: true, How: how, Diff: lines, Added: 1, Removed: 1},
			{Path: "stdout.txt", How: RangesOnly, Ranges: ranges},
		}
	}
	r := &Report{A: Rev{Name: "main", Commit: "main"}, B: Rev{Name: "HEAD", Commit: "HEAD"}, Root: "step09"}
	for _, rank := range []Rank{OutcomeChanged, Disappeared, BytesChanged, RangesChanged, Appeared} {
		r.Changes = append(r.Changes, Change{Rank: rank, Input: "sheet/" + strings.ReplaceAll(rank.String(), " ", "-"), Test: "calc", Before: "passed", After: "passed warned", Inputs: "changed", Files: files("changed")})
	}
	var b strings.Builder
	if err := r.WriteMarkdown(&b, MarkdownOptions{MaxBytes: DefaultMaxBytes}); err != nil {
		t.Fatal(err)
	}
	got := b.String()
	for _, never := range []string{"a file's", "a map's", "```"} {
		if strings.Contains(got, never) {
			t.Errorf("the report shows %q:\n%s", never, got)
		}
	}
	for _, want := range []string{
		"- `sheet/bytes-changed` `calc`: `passed warned`\n" +
			"  - `error.txt` changed, +1 -1, and its reverse map changed\n" +
			"  - `via/import/go/sheet/A1` changed, +1 -1\n" +
			"  - `stdout.txt`: its reverse map changed\n" +
			"  - Its inputs file changed\n",
		"- `sheet/appeared`: `calc`\n",
	} {
		if !strings.Contains(got, want) {
			t.Errorf("the report doesn't hold\n%s\nIt is:\n%s", want, got)
		}
	}
}

// TestWriteMarkdownAppearedStates: an appeared hypercase that no gap
// marks is listed by its test, with its outcome's state where that isn't
// passed, so a new input that stops at a morphism reads otherwise than one
// whose hypercases all pass, though its outcomes are left out.
func TestWriteMarkdownAppearedStates(t *testing.T) {
	r := &Report{A: Rev{Name: "main", Commit: "main"}, B: Rev{Name: "HEAD", Commit: "HEAD"}, Root: "step09"}
	for _, c := range []struct{ test, outcome string }{
		{"calc", "passed; codes S101; reads circular dangling malformed"},
		{"evaluate", "stopped parse"},
		{"format", "skipped no formulas"},
		{"parse", "passed; codes S101; reads malformed"},
		{"resolve", "failed"},
	} {
		r.Changes = append(r.Changes, Change{Rank: Appeared, Input: "sheet/empty", Test: c.test, After: c.outcome})
	}
	var b strings.Builder
	if err := r.WriteMarkdown(&b, MarkdownOptions{MaxBytes: DefaultMaxBytes}); err != nil {
		t.Fatal(err)
	}
	if want := "- `sheet/empty`: `calc`, `evaluate` (stopped), `format` (skipped), `parse`, `resolve` (failed)\n"; !strings.Contains(b.String(), want) {
		t.Errorf("the report doesn't hold\n%s\nIt is:\n%s", want, b.String())
	}
}
