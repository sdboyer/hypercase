package report

import (
	"fmt"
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
			{At: "main", FromA: true, Where: "testdata/sheet/", Msg: "the directory holds 1 case of z."},
		},
		Findings: []FindingsChange{{Package: "step09", Check: "codes", Description: Text{{Text: "Every code is some case's."}}, Disappeared: []string{"S101"}, Appeared: []string{"S202", "S203"}}},
		Changes: []Change{
			{Rank: OutcomeChanged, Input: "sheet/negative", Test: "parse", Before: "failed; codes S101", After: "passed", Inputs: "changed", Closed: issue,
				Files: []FileChange{{Path: "error.txt", How: "removed", Diff: []diff.Line{{Kind: '-', Text: "A1: unexpected \"-\"", NoNewline: true}}, Removed: 1}}},
			{Rank: Appeared, Input: "sheet/twice/perturbation/looped", Test: "format", After: "passed", Inputs: "added", Gap: issue, GapClosed: true,
				Flaws: []Flaw{{Name: "circular", How: Given}},
				Files: []FileChange{{Path: "via/import/sheet/A1", Product: true, How: "added", Diff: []diff.Line{{Kind: '+', Text: "=A1"}}, Added: 1}}},
			{Rank: Disappeared, Input: "sheet/blank", Test: "format", Before: "skipped no formulas", Gap: Text{{Text: "Waits on sheets#5."}}, GapMisplaced: true},
			{Rank: BytesChanged, Input: "sheet/loop", Test: "calc", Before: "passed; codes S201", After: "passed; codes S201", Gap: Text{{Text: "Waits on sheets#4."}},
				Files: []FileChange{
					{Path: "error.txt", How: "changed", Diff: []diff.Line{{Kind: '-', Text: "A1 -> B1"}, {Kind: '+', Text: "cycle: A1 -> B1"}, {Kind: ' ', Text: "  sheet/A1:1: =B1"}, {Kind: diff.Skip}}, Added: 1, Removed: 1,
						Ranges: []RangeLine{{Kind: '-', Text: "sheet/A1 1-1"}, {Kind: '+', Text: "sheet/A1 1-2"}}},
					{Path: "stdout.txt", How: "changed", Diff: []diff.Line{{Kind: diff.Unaligned, Old: 10000, New: 10000}}, Unaligned: true},
				}},
			{Rank: RangesChanged, Input: "sheet/div", Test: "calc", After: "passed", Inputs: "changed",
				Files: []FileChange{{Path: "stdout.txt", How: RangesOnly, Ranges: []RangeLine{{Kind: '+', Text: "sheet/C1 1-1"}}}}},
		},
		Matrices: []Matrix{{Corpus: "sheet", Rows: []Row{
			{Input: "sheet/div", Cases: []Case{{Test: "calc", Present: true, Outcome: "passed", State: "passed"}, {Test: "evaluate", Present: true, Outcome: "panicked", State: "panicked", Fails: true}}},
			{Input: "sheet/twice/perturbation/looped", Cases: []Case{{Test: "format", Present: true, Outcome: "passed", State: "passed", Gap: issue, Fails: true, Closed: true}}},
			// The run fails this case, and its line marks no known gap, yet it is
			// labelled a known gap, as the view labels it: #136.
			{Input: "sheet/twice/variant/skipped", Cases: []Case{{Test: "format", Present: true, Outcome: "skipped no formulas", State: "skipped", Gap: issue, Fails: true}}},
		}}},
	}
}

// TestWriteMarkdown: the Markdown report opens with the state, the link
// to the view and the revisions, a revision named by its hash shown by its
// commit alone, and follows with the details' sections, each folded: the
// cases the run fails at B, the known gaps closed, the changed findings,
// the problems at B, then those at A, which the state names for A, and the
// ranked changes, each case folded on its own. A gaps line on a case whose
// test passed is labelled a closed gap, one on a case that ran nothing a
// misplaced gaps line, and any other a known gap.
func TestWriteMarkdown(t *testing.T) {
	var b strings.Builder
	if err := mdReport().WriteMarkdown(&b, MarkdownOptions{ViewURL: "https://example.com/view.html", MaxBytes: DefaultMaxBytes}); err != nil {
		t.Fatal(err)
	}
	const want = "### hypercase report\n\n" +
		"**3 cases fail** · 5 cases changed · 1 known gap closed · 1 corpus check's findings changed · 2 problems · 1 problem at `main` (`0123456789ab`)\n\n" +
		"[The view of this change](<https://example.com/view.html>)\n\n" +
		"From `main` (`0123456789ab`) to `fedcba987654`, over the corpus root `step09`.\n\n" +
		"<details><summary>3 cases fail at <code>fedcba987654</code></summary>\n\n" +
		"- `sheet/div` `evaluate`: `panicked`\n" +
		"- `sheet/twice/perturbation/looped` `format`: `passed`, closed gap: Waits on [sheets\\#3](<https://example.com/sheets/issues/3>)\\.\n" +
		"- `sheet/twice/variant/skipped` `format`: `skipped no formulas`, known gap: Waits on [sheets\\#3](<https://example.com/sheets/issues/3>)\\.\n" +
		"\n</details>\n\n" +
		"<details><summary>1 known gap closed</summary>\n\n" +
		"- `sheet/negative` `parse`: Waits on [sheets\\#3](<https://example.com/sheets/issues/3>)\\.\n" +
		"\n</details>\n\n" +
		"<details><summary>1 corpus check's findings changed</summary>\n\n" +
		"`step09` `codes`: Every code is some case\\'s\\.\n\n" +
		"```diff\n- S101\n+ S202\n+ S203\n```\n\n" +
		"</details>\n\n" +
		"<details><summary>2 problems at <code>fedcba987654</code></summary>\n\n" +
		"- `testdata/sheet/x.txtar, gaps, line 1`: the line names the test y\\.\n" +
		"- two registries claim calc\\.\n" +
		"\n</details>\n\n" +
		"<details><summary>1 problem at <code>main</code> (<code>0123456789ab</code>)</summary>\n\n" +
		"- `testdata/sheet/`: the directory holds 1 case of z\\.\n" +
		"\n</details>\n\n" +
		"<details><summary>5 cases changed: 1 outcome changed, 1 appeared, 1 disappeared, 1 bytes changed, 1 ranges changed</summary>\n\n" +
		"**outcome changed: 1**\n\n" +
		"<details><summary><code>sheet/negative</code> <code>parse</code>: <code>failed; codes S101</code> to <code>passed</code></summary>\n\n" +
		"Known gap closed: Waits on [sheets\\#3](<https://example.com/sheets/issues/3>)\\.\n\n" +
		"`error.txt` removed, +0 -1\n\n" +
		"```diff\n- A1: unexpected \"-\"\n- \\ no final newline\n```\n\n" +
		"Its inputs file changed.\n\n" +
		"</details>\n\n" +
		"**appeared: 1**\n\n" +
		"<details><summary><code>sheet/twice/perturbation/looped</code> <code>format</code>: <code>passed</code></summary>\n\n" +
		"Flaws: `circular` (given)\n\n" +
		"Closed gap: Waits on [sheets\\#3](<https://example.com/sheets/issues/3>)\\.\n\n" +
		"`via/import/sheet/A1` added, +1 -0\n\n" +
		"```diff\n+ =A1\n```\n\n" +
		"Its inputs file was added.\n\n" +
		"</details>\n\n" +
		"**disappeared: 1**\n\n" +
		"<details><summary><code>sheet/blank</code> <code>format</code>: <code>skipped no formulas</code></summary>\n\n" +
		"Misplaced gaps line: Waits on sheets\\#5\\.\n\n" +
		"No file other than its outcome changed.\n\n" +
		"</details>\n\n" +
		"**bytes changed: 1**\n\n" +
		"<details><summary><code>sheet/loop</code> <code>calc</code>: <code>passed; codes S201</code></summary>\n\n" +
		"Known gap: Waits on sheets\\#4\\.\n\n" +
		"`error.txt` changed, +1 -1\n\n" +
		"```diff\n- A1 -> B1\n+ cycle: A1 -> B1\n    sheet/A1:1: =B1\n  ...\n```\n\n" +
		"What changed in its reverse map:\n\n" +
		"```diff\n- sheet/A1 1-1\n+ sheet/A1 1-2\n```\n\n" +
		"`stdout.txt` changed, partly unaligned\n\n" +
		"```diff\n  ... left out: 10000 lines before and 10000 lines after, which the diff can't align\n```\n\n" +
		"</details>\n\n" +
		"**ranges changed: 1**\n\n" +
		"<details><summary><code>sheet/div</code> <code>calc</code>: <code>passed</code></summary>\n\n" +
		"`stdout.txt` ranges changed\n\n" +
		"```diff\n+ sheet/C1 1-1\n```\n\n" +
		"Its inputs file changed.\n\n" +
		"</details>\n\n" +
		"</details>\n"
	if got := b.String(); got != want {
		t.Errorf("the report differs (-want +got):\n%s", diff.Lines([]byte(want), []byte(got)))
	}
}

// TestWriteMarkdownCut: under every cap from the least that holds the
// state and the line saying where the details stop, the report is no
// longer than the cap; it is the whole report where that fits, and
// otherwise the whole report's state, then its details up to an entry,
// each section it opens closed, then the line, which points to the view.
// Under a smaller cap, it fails and writes nothing.
func TestWriteMarkdownCut(t *testing.T) {
	const view = "https://example.com/view.html"
	r := mdReport()
	write := func(limit int) (string, error) {
		var b strings.Builder
		err := r.WriteMarkdown(&b, MarkdownOptions{ViewURL: view, MaxBytes: limit})
		return b.String(), err
	}
	full, err := write(DefaultMaxBytes)
	if err != nil {
		t.Fatal(err)
	}
	head := r.mdHead(view)
	note := func(limit int) string {
		return fmt.Sprintf("The details stop here, to keep this comment within %d bytes. The rest is in [the view of this change](<%s>).\n", limit, view)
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

// TestWriteMarkdownCutNoView: with no view to point to, the line saying
// where the details stop names the page hypercase report writes.
func TestWriteMarkdownCutNoView(t *testing.T) {
	var b strings.Builder
	if err := mdReport().WriteMarkdown(&b, MarkdownOptions{MaxBytes: 1000}); err != nil {
		t.Fatal(err)
	}
	const want = "\n\nThe details stop here, to keep this comment within 1000 bytes. `hypercase report` writes the whole report as an HTML page.\n"
	if got := b.String(); !strings.HasSuffix(got, want) || len(got) > 1000 || strings.Contains(got, "[The view") {
		t.Errorf("the report doesn't end with\n%s\nwithin 1000 bytes, with no link. It is:\n%s", want, got)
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
		"0 cases fail · 0 cases changed · 1 problem at `main` (`0123456789ab`)\n\n" +
		"From `main` (`0123456789ab`) to `HEAD` (`fedcba987654`), over the corpus root `step09`.\n\n" +
		"<details><summary>1 problem at <code>main</code> (<code>0123456789ab</code>)</summary>\n\n" +
		"- two registries claim calc\\.\n" +
		"\n</details>\n"
	if got := b.String(); got != want {
		t.Errorf("the report differs (-want +got):\n%s", diff.Lines([]byte(want), []byte(got)))
	}
}

// TestWriteMarkdownEscapes: what an archive or a registry holds reads as
// itself in the Markdown report, never as markup: in a summary, it is
// escaped as HTML; in a code span or a code block, its fences are longer
// than its runs of backticks; in prose, each ASCII punctuation character
// is escaped; and a line break becomes a space wherever one would end a
// line.
func TestWriteMarkdownEscapes(t *testing.T) {
	const evil = "</details><script>alert(1)</script> *a* `b` ``` $x$ :smile: @me #1\nnext"
	r := &Report{
		A: Rev{Name: "a", Commit: "a"}, B: Rev{Name: "b", Commit: "b"}, Root: ".",
		Problems: []Problem{{At: "b", Where: evil, Msg: evil}},
		Changes: []Change{{Rank: Appeared, Input: "sheet/x", Test: "calc", After: "passed " + evil, Gap: Text{{Text: evil, URL: "https://example.com/a b<c>(d)\n"}},
			Files: []FileChange{{Path: "stdout.txt", How: "added", Diff: []diff.Line{{Kind: '+', Text: "```` " + evil}}, Added: 1}}}},
	}
	var b strings.Builder
	if err := r.WriteMarkdown(&b, MarkdownOptions{MaxBytes: DefaultMaxBytes}); err != nil {
		t.Fatal(err)
	}
	got := b.String()
	for _, want := range []string{
		"<summary><code>sheet/x</code> <code>calc</code>: <code>passed &lt;/details&gt;&lt;script&gt;alert(1)&lt;/script&gt; *a* `b` ``` $x$ :smile: @me #1 next</code></summary>",
		"- ```` </details><script>alert(1)</script> *a* `b` ``` $x$ :smile: @me #1 next ````: \\<\\/details\\>\\<script\\>alert\\(1\\)\\<\\/script\\> \\*a\\* \\`b\\` \\`\\`\\` \\$x\\$ \\:smile\\: \\@me \\#1 next\n",
		"Known gap: [\\<\\/details\\>", "](<https://example.com/a%20b%3Cc%3E(d)%0A>)",
		"`````diff\n+ ```` </details><script>alert(1)</script> *a* `b` ``` $x$ :smile: @me #1\nnext\n`````\n",
	} {
		if !strings.Contains(got, want) {
			t.Errorf("the report doesn't hold\n%s\nIt is:\n%s", want, got)
		}
	}
	if n := strings.Count(got, "<details>"); n != strings.Count(got, "</details>")-2 {
		t.Errorf("the report has %d details tags and %d end tags, where the archive's text adds two end tags, each escaped or in code:\n%s", n, strings.Count(got, "</details>"), got)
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
// MaxBytes cap the report at 0 bytes, so WriteMarkdown fails, writing
// nothing, though DefaultMaxBytes exists. Only the command sets the
// options today, and it always sets the cap. What is right is undecided:
// a zero cap that means the default, or one refused as unset.
func TestWriteMarkdownZeroCap(t *testing.T) {
	var b strings.Builder
	err := mdReport().WriteMarkdown(&b, MarkdownOptions{ViewURL: "https://example.com/view.html"})
	if err == nil || b.Len() > 0 {
		t.Errorf("with no cap, WriteMarkdown wrote %d bytes and returned %v, where today it fails, writing nothing (#130). If #130 is fixed, make this test require what it decides.", b.Len(), err)
	}
}
