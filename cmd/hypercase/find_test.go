package main

import (
	"encoding/json"
	"fmt"
	"os"
	"path/filepath"
	"strings"
	"testing"

	"github.com/sdboyer/hypercase/internal/diff"
	"github.com/sdboyer/hypercase/internal/gittest"
	"github.com/sdboyer/hypercase/internal/report"
	"github.com/sdboyer/hypercase/internal/view"
)

// TestFindGolden: what find finds of the code S101 in the sheets toy's
// step 11, read from the working tree, is testdata/sheets-find.txt, and,
// with --json, testdata/sheets-find.json: negative's gaps, the base's and
// its variants', each with its issue, and the inputs whose parse or calc
// records S101, each with those hypercases.
func TestFindGolden(t *testing.T) {
	t.Parallel()
	g := toy(t)
	golden(t, "sheets-find.txt", ok(t, g, "step11", "find", "--code", "S101"))
	golden(t, "sheets-find.json", ok(t, g, "step11", "find", "--json", "--code", "S101"))
}

// TestFindModel: find finds what view.Model.Find finds in the model of
// hypercase view, for each filter given once or more. A test given by its
// name and language finds that test's hypercases.
func TestFindModel(t *testing.T) {
	t.Parallel()
	g := toy(t)
	m, err := report.BuildView(report.ViewOptions{Dir: filepath.Join(g.Dir, "step11"), Env: gittest.Env()})
	if err != nil {
		t.Fatal(err)
	}
	for _, tt := range []struct {
		args []string
		q    view.Query
	}{
		{[]string{"--code", "S101", "--code", "S201"}, view.Query{Codes: []string{"S101", "S201"}}},
		{[]string{"--issue", "sheets#3", "--test", "calc/go"}, view.Query{Issues: []string{"sheets#3"}, Tests: []string{"calc/go"}}},
		{[]string{"--test", "parse/go", "--test", "resolve/go", "Cycle"}, view.Query{Tests: []string{"parse/go", "resolve/go"}, Words: []string{"Cycle"}}},
		{[]string{"negative", "variant"}, view.Query{Words: []string{"negative", "variant"}}},
	} {
		var got view.Found
		if err := json.Unmarshal([]byte(ok(t, g, "step11", append([]string{"find", "--json"}, tt.args...)...)), &got); err != nil {
			t.Fatal(err)
		}
		want := m.Find(tt.q)
		if a, b := found(t, got), found(t, want); a != b {
			t.Errorf("find %s (-model's +find's):\n%s", strings.Join(tt.args, " "), diff.Lines([]byte(b), []byte(a)))
		}
		if len(want.Gaps)+len(want.Inputs) == 0 {
			t.Errorf("find %s finds nothing in the toy, so it shows nothing of the filters", strings.Join(tt.args, " "))
		}
	}
}

// found is what find found, as the JSON it writes.
func found(t *testing.T, f view.Found) string {
	t.Helper()
	data, err := json.MarshalIndent(f, "", "  ")
	if err != nil {
		t.Fatal(err)
	}
	return string(data)
}

// TestFindNothing: where nothing matches, find writes both headings, each
// with none under it, and exits 0; with --json, empty lists.
func TestFindNothing(t *testing.T) {
	t.Parallel()
	g := toy(t)
	if got, want := ok(t, g, "step11", "find", "--code", "S999"), "gaps\n  none\ninputs\n  none\n"; got != want {
		t.Errorf("find --code S999 wrote %q, want %q", got, want)
	}
	got := ok(t, g, "step11", "find", "--json", "--code", "S999")
	if want := "{\n  \"root\": \"step11\",\n  \"gaps\": [],\n  \"inputs\": [],\n  \"problems\": []\n}\n"; got != want {
		t.Errorf("find --json --code S999 wrote %q, want %q", got, want)
	}
}

// TestFindWorkingTree: find reads the working tree, as it is on disk,
// committed or not.
func TestFindWorkingTree(t *testing.T) {
	t.Parallel()
	g := toy(t)
	g.Commit("the toy")
	const p = "step11/testdata/sheet/negative.txtar"
	raw, err := os.ReadFile(filepath.Join(g.Dir, filepath.FromSlash(p)))
	if err != nil {
		t.Fatal(err)
	}
	data := string(raw)
	const was, is = "Waits on sheets#3.", "Waits on sheets#4."
	if !strings.Contains(data, was) {
		t.Fatalf("%s has no gap that says %q", p, was)
	}
	write(t, g, map[string]string{p: strings.ReplaceAll(data, was, is)})
	got := ok(t, g, "step11", "find", "--issue", "sheets#4")
	if !strings.Contains(got, "  sheet/negative#parse/go: failed; codes S101\n    A negative number is valid, and evaluates to itself. "+is+"\n    issue sheets#4: https://example.com/sheets/issues/4\n") {
		t.Errorf("find --issue sheets#4 doesn't find the gap the working tree changed:\n%s", got)
	}
	if got := ok(t, g, "step11", "find", "--issue", "sheets#3"); !strings.HasPrefix(got, "gaps\n  none\n") {
		t.Errorf("find --issue sheets#3 finds a gap that only the commit has:\n%s", got)
	}
}

// TestFindUsage: a command line find doesn't take exits 2, saying why,
// and so does one that asks for nothing. find exits 1 where it can't
// build the model, as view does.
func TestFindUsage(t *testing.T) {
	t.Parallel()
	g := toy(t)
	const usage = "\nusage: hypercase find [--root dir] [--code code]... [--issue ref]... [--test name/lang]... [--json] [word...]\n"
	cobraUsage := usageOf(t, []string{"find"})
	for _, tt := range []struct {
		args []string
		want string
	}{
		{nil, "hypercase find: find needs something to find: a --code, an --issue, a --test or a word." + usage},
		{[]string{"--json"}, "hypercase find: find needs something to find: a --code, an --issue, a --test or a word." + usage},
		{[]string{"--root", "step11"}, "hypercase find: find needs something to find: a --code, an --issue, a --test or a word." + usage},
		{[]string{""}, "hypercase find: a word to find is empty, or only white space." + usage},
		{[]string{"negative", " \t"}, "hypercase find: a word to find is empty, or only white space." + usage},
		{[]string{"--code", "", "negative"}, "hypercase find: --code names an error code, and was given an empty name, or only white space." + usage},
		{[]string{"--issue", "", "negative"}, "hypercase find: --issue names an issue, and was given an empty name, or only white space." + usage},
		{[]string{"--test", "", "negative"}, "hypercase find: --test names a test, and was given an empty name, or only white space." + usage},
		{[]string{"--issue", " ", "negative"}, "hypercase find: --issue names an issue, and was given an empty name, or only white space." + usage},
		{[]string{"--code", " S101"}, "hypercase find: --code names an error code, and was given \" S101\", with white space around it." + usage},
		{[]string{"--issue", "sheets#3\n"}, "hypercase find: --issue names an issue, and was given \"sheets#3\\n\", with white space around it." + usage},
		{[]string{"--test", "parse/go "}, "hypercase find: --test names a test, and was given \"parse/go \", with white space around it." + usage},
		{[]string{"--root", "", "negative"}, "hypercase find: --root names the corpus root, and was given an empty name." + usage},
		{[]string{"--test", "calc", "negative"}, `hypercase find: --test "calc" names no test: a test is written <name>/<lang>, its name and the language of the hypercase that runs it, as evaluate/go or evaluate/rust.` + usage},
		{[]string{"--test", "calc/go", "--test", "variant/go"}, `hypercase find: --test "variant/go" names no test: a test's name is`},
		{[]string{"--root", "step11", "--root", "step11", "negative"}, "hypercase find: --root is given twice, and each flag may be given once\n" + cobraUsage},
		{[]string{"--json", "--json", "negative"}, "hypercase find: --json is given twice, and each flag may be given once\n" + cobraUsage},
		{[]string{"--code"}, "hypercase find: flag needs an argument: --code\n" + cobraUsage},
		{[]string{"--nope", "negative"}, "hypercase find: unknown flag: --nope\n" + cobraUsage},
	} {
		r := hypercase(t, g, "step11", append([]string{"find"}, tt.args...)...)
		if r.code != 2 || r.stdout != "" || !strings.HasPrefix(r.stderr, tt.want) {
			t.Errorf("hypercase find %s: exit %d, stdout %q, stderr (-want +got):\n%s", strings.Join(tt.args, " "), r.code, r.stdout, diff.Lines([]byte(tt.want), []byte(r.stderr)))
		}
	}
	// Flags end at the first word, so find refuses a word after it that
	// starts with a dash, as a flag would, but after a -- that comes
	// before the first word. A -- after it is a word too.
	const dash = "hypercase find: find reads flags only before its first word, and %q, after it, starts with a dash. Give flags before the words, and words that start with a dash after --, as in hypercase find -- -3." + usage
	for _, tt := range []struct {
		args []string
		word string
	}{
		{[]string{"negative", "--code", "S101"}, "--code"},
		{[]string{"S101", "--json"}, "--json"},
		{[]string{"negative", "-3"}, "-3"},
		{[]string{"negative", "--", "-3"}, "--"},
		{[]string{"--code", "S101", "negative", "-"}, "-"},
	} {
		want := fmt.Sprintf(dash, tt.word)
		if r := hypercase(t, g, "step11", append([]string{"find"}, tt.args...)...); r.code != 2 || r.stdout != "" || r.stderr != want {
			t.Errorf("hypercase find %s: exit %d, stdout %q, stderr (-want +got):\n%s", strings.Join(tt.args, " "), r.code, r.stdout, diff.Lines([]byte(want), []byte(r.stderr)))
		}
	}
	if r := hypercase(t, g, "step11", "find", "-3"); r.code != 2 || !strings.HasPrefix(r.stderr, "hypercase find: unknown shorthand flag: '3' in -3\n") {
		t.Errorf("find -3: exit %d, stderr %q, want the usage error of an unknown flag", r.code, r.stderr)
	}
	if got := ok(t, g, "step11", "find", "--", "-quote"); !strings.Contains(got, "\ninputs\n  csv/open-quote: ") {
		t.Errorf("find -- -quote doesn't find the input open-quote:\n%s", got)
	}
	// find fails as view does, saying so in view's words, which name the
	// view: a known gap, hypercase#230.
	fails(t, g, "step11", 1, []string{"find", "--root", "nope", "negative"}, "hypercase find: no registry in testdata/hypercase/ names the corpus root step11/nope at the working tree.\nName a corpus root with --root, relative to the current directory, or run the view inside one\n")
	outside := &gittest.Repo{Dir: t.TempDir()}
	fails(t, outside, "", 1, []string{"find", "negative"}, "hypercase find: git rev-parse: fatal: not a git repository")
}

// TestFirstSentence: an input's line gives its description up to the
// first full stop, question mark or exclamation mark, with the closing
// quotes and brackets that follow it, that ends the text or that white
// space follows, on one line.
func TestFirstSentence(t *testing.T) {
	t.Parallel()
	for _, tt := range []struct{ in, want string }{
		{"A1 is a negative number.", "A1 is a negative number."},
		{"A1 is a negative number. B1 is empty.", "A1 is a negative number."},
		{"A books API with a tip at\n0.1, which cuts. Its lineages are book.", "A books API with a tip at 0.1, which cuts."},
		{"Is A1 negative?\tYes.", "Is A1 negative?"},
		{"A1 is -3!\nB1 is 4.", "A1 is -3!"},
		{"See example.com/a.b for the rule", "See example.com/a.b for the rule"},
		// An abbreviation's full stop that white space follows ends the
		// sentence too.
		{"A cell, e.g. A1, that holds -3.", "A cell, e.g."},
		// The closing quotes and brackets after the mark are the
		// sentence's.
		{"A1 is negative (see sheets#3.) B1 is empty.", "A1 is negative (see sheets#3.)"},
		{"It says \"no.\" Then more.", "It says \"no.\""},
		{"It says “no.” Then more.", "It says “no.”"},
		{"A1 holds \"x.\"y", "A1 holds \"x.\"y"},
		{"  A1 is\n\n  a number  ", "A1 is a number"},
		{"", ""},
	} {
		if got := firstSentence(tt.in); got != tt.want {
			t.Errorf("firstSentence(%q) = %q, want %q", tt.in, got, tt.want)
		}
	}
}

// TestWriteFound: each part of the text find writes. A closed and a misplaced
// gap say so, as does a gap the run fails, and a hypercase with no outcome. A gap
// that marks a perturbation's variant says it marks the variant, and says so
// where it is a closed gap or the archive doesn't record the variant. The
// problems come last, each with its place where it has one. A link whose text
// is its URL shows once. An input's issues come before its flaws, a flaw a
// perturbation gives or keeps says so, and an input with no description shows
// its name alone.
func TestWriteFound(t *testing.T) {
	t.Parallel()
	issue := view.Segment{Text: "sheets#3", URL: "https://example.com/sheets/issues/3"}
	bare := view.Segment{Text: "https://example.com/sheets/issues/4", URL: "https://example.com/sheets/issues/4"}
	f := view.Found{
		Gaps: []view.FoundGap{
			{Address: "sheet/negative#parse/go", Outcome: "failed; codes S101", Gap: "A negative number is valid.", Issues: []view.Segment{}},
			{Address: "sheet/closed#calc/go", Outcome: "passed", Gap: "calc fails on closed.", Issues: []view.Segment{}, Closed: true},
			{Address: "sheet/stopped#calc/go", Outcome: "stopped parse", Gap: "calc fails on stopped.", Issues: []view.Segment{}, Misplaced: true},
			{Address: "sheet/wide#calc/go", Gap: "calc fails on wide.", Issues: []view.Segment{}},
			{Address: "sheet/blank#evaluate/go", Outcome: "skipped no formulas", Gap: "evaluate runs on every sheet.", Issues: []view.Segment{}, Fails: true},
			{Address: "sheet/negative/variant/doubled#parse/go", Outcome: "failed; codes S101", Gap: "Waits on sheets#3, or https://example.com/sheets/issues/4.", Issues: []view.Segment{issue, bare}, Shared: true},
			{Address: "sheet/twice/perturbation/looped/go", Gap: "looped declines a sheet of one formula. Waits on sheets#3.", Issues: []view.Segment{issue}, Variant: true, KnownGap: true},
			{Address: "sheet/twice/perturbation/upper/go", Gap: "upper makes A1 SIX.", Issues: []view.Segment{}, Variant: true, Fails: true, Closed: true},
			{Address: "sheet/twice/perturbation/renamed/go", Gap: "renamed keeps A1.", Issues: []view.Segment{}, Variant: true, Unrecorded: true},
		},
		Inputs: []view.FoundInput{
			{Input: "sheet/twice/variant/cycle", Description: "B1 refers back to A1,\nso the sheet has a cycle; see sheets#3. It has two cells.", Issues: []view.Segment{issue}, Flaws: []view.Stated{{Name: "circular"}, {Name: "dangling"}}},
			{Input: "sheet/twice/perturbation/renamed/go", Flaws: []view.Stated{{Name: "circular", How: "kept"}}, Hypercases: []view.FoundHypercase{
				{Test: "parse/go", Outcome: "passed"},
				{Test: "calc/go"},
			}},
		},
		Problems: []view.Problem{
			{Where: "testdata/sheet/x.txtar, gaps, line 1", Msg: "the line names nope/go."},
			{Msg: "a problem of the corpus root."},
		},
	}
	var b strings.Builder
	if err := writeFound(&b, f); err != nil {
		t.Fatal(err)
	}
	want := `gaps
  sheet/negative#parse/go: failed; codes S101
    A negative number is valid.
  sheet/closed#calc/go: passed, a closed gap
    calc fails on closed.
  sheet/stopped#calc/go: stopped parse, a misplaced gap
    calc fails on stopped.
  sheet/wide#calc/go: no outcome
    calc fails on wide.
  sheet/blank#evaluate/go: skipped no formulas, which the run fails
    evaluate runs on every sheet.
  sheet/negative/variant/doubled#parse/go: failed; codes S101
    the base's variant/* line: Waits on sheets#3, or https://example.com/sheets/issues/4.
    issue sheets#3: https://example.com/sheets/issues/3
    issue https://example.com/sheets/issues/4
  sheet/twice/perturbation/looped/go: the variant
    looped declines a sheet of one formula. Waits on sheets#3.
    issue sheets#3: https://example.com/sheets/issues/3
  sheet/twice/perturbation/upper/go: the variant, a closed gap
    upper makes A1 SIX.
  sheet/twice/perturbation/renamed/go: the variant, which the archive doesn't record
    renamed keeps A1.
inputs
  sheet/twice/variant/cycle: B1 refers back to A1, so the sheet has a cycle; see sheets#3.
    issue sheets#3: https://example.com/sheets/issues/3
    flaws: circular, dangling
  sheet/twice/perturbation/renamed/go
    flaws: circular (kept)
    parse/go: passed
    calc/go: no outcome
problems
  testdata/sheet/x.txtar, gaps, line 1: the line names nope/go.
  a problem of the corpus root.
`
	if got := b.String(); got != want {
		t.Errorf("writeFound wrote (-want +got):\n%s", diff.Lines([]byte(want), []byte(got)))
	}
}

// TestFindProblems: find lists the problems the loader found, whatever it
// is asked, after the items: here, that a gap names a test no registry
// claims, which find lists as a gap on a hypercase with no outcome.
func TestFindProblems(t *testing.T) {
	t.Parallel()
	g := gittest.New(t)
	write(t, g, module(map[string]string{"x": "An input.\n-- gaps --\nnope/go The input is valid. Waits on sheets#1.\n-- out/calc/go/outcome --\npassed\n"}))
	want := `gaps
  sheet/x#nope/go: no outcome
    The input is valid. Waits on sheets#1.
    issue sheets#1: https://example.com/sheets/issues/1
inputs
  none
problems
  testdata/sheet/x.txtar, gaps, line 1: the line names the test nope/go, and no go registry claims a test named nope over testdata/sheet/.
`
	if got := ok(t, g, "", "find", "--issue", "sheets#1"); got != want {
		t.Errorf("find --issue sheets#1 wrote (-want +got):\n%s", diff.Lines([]byte(want), []byte(got)))
	}
	if got := ok(t, g, "", "find", "--code", "S999"); !strings.HasSuffix(got, "problems\n  testdata/sheet/x.txtar, gaps, line 1: the line names the test nope/go, and no go registry claims a test named nope over testdata/sheet/.\n") {
		t.Errorf("find --code S999 doesn't list the problem, which no item shows:\n%s", got)
	}
}
