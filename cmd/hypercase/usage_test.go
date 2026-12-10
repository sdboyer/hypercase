package main

import (
	"os"
	"path/filepath"
	"strings"
	"testing"

	"github.com/sdboyer/hypercase/internal/gittest"
)

// TestUsage: a command line the command doesn't take exits 2, and a
// revision that names no commit exits 1, each saying why. A range is no
// commit, though git rev-parse prints the commits it names.
func TestUsage(t *testing.T) {
	t.Parallel()
	g := gittest.New(t)
	c := revisions(t, g, module(nil), module(nil))
	const usage = "usage: hypercase report [-root dir] [-text | -format markdown [-view-url url] [-max-bytes n]] <a> <b>"
	const both = usage + "\n       hypercase strip [-root dir] [-test name] [-perturbation name] [-frozen]\n       hypercase view [-root dir] [-base rev] [-rev rev] [-json]\n"
	fails(t, g, "", 2, nil, both)
	fails(t, g, "", 2, []string{"nope"}, `hypercase: no command "nope"`, both)
	fails(t, g, "", 2, []string{"report", c[0]}, "hypercase report takes two revisions, and was given 1.", usage)
	fails(t, g, "", 2, []string{"report", "-nope", c[0], c[0]}, "flag provided but not defined: -nope", usage)
	fails(t, g, "", 1, []string{"report", c[0], "nope"}, "hypercase report: nope names no commit in this repository\n")
	fails(t, g, "", 1, []string{"report", "--", "-x", c[0]}, "hypercase report: -x names no commit in this repository\n")
	fails(t, g, "", 1, []string{"report", "--", c[0], "--all"}, "hypercase report: --all names no commit in this repository\n")
	// Flags end at the first revision, so an argument after it is one too.
	fails(t, g, "", 1, []string{"report", c[0], "-x"}, "hypercase report: -x names no commit in this repository\n")
	fails(t, g, "", 2, []string{"report", "-x", c[0]}, "flag provided but not defined: -x", usage)
	fails(t, g, "", 2, []string{"report", c[0], "-text", c[1]}, "hypercase report takes two revisions, and was given 3.", usage)
	for _, r := range []string{c[0] + ".." + c[1], c[0] + "..." + c[1], "main~1..main"} {
		fails(t, g, "", 1, []string{"report", r, c[1]}, "hypercase report: "+r+" names no commit in this repository\n")
		fails(t, g, "", 1, []string{"report", c[0], r}, "hypercase report: "+r+" names no commit in this repository\n")
	}
	if r := hypercase(t, g, "", "report", "-h"); r.code != 0 || r.stdout != "" {
		t.Errorf("report -h: exit %d, stdout %q", r.code, r.stdout)
	}
	outside := &gittest.Repo{Dir: t.TempDir()}
	fails(t, outside, "", 1, []string{"report", "a", "b"}, "hypercase report: git rev-parse: fatal: not a git repository")
}

// TestMarkdownUsage: -format takes html or markdown, -text and -format
// aren't given together, -view-url and -max-bytes are given only with
// -format markdown, -max-bytes is above 0 and -view-url is an absolute
// http or https URL; each is a usage error otherwise, checked before the
// revisions are read. A cap too small for the state and the line saying
// where the details stop fails the report, writing nothing.
func TestMarkdownUsage(t *testing.T) {
	t.Parallel()
	g := gittest.New(t)
	c := revisions(t, g, module(nil), module(map[string]string{"x": "An input.\n-- out/evaluate/outcome --\npassed\n"}))
	const usage = "usage: hypercase report [-root dir] [-text | -format markdown [-view-url url] [-max-bytes n]] <a> <b>"
	for _, tt := range []struct {
		flags []string
		want  string
	}{
		{[]string{"-format", "md"}, `hypercase report: -format is html or markdown, not "md".`},
		{[]string{"-format", "text"}, `hypercase report: -format is html or markdown, not "text".`},
		{[]string{"-text", "-format", "markdown"}, "hypercase report: -text and -format each choose the format; give one."},
		{[]string{"-text", "-format", "html"}, "hypercase report: -text and -format each choose the format; give one."},
		{[]string{"-view-url", "https://example.com/v"}, "hypercase report: -view-url and -max-bytes shape the Markdown report, and are given only with -format markdown."},
		{[]string{"-format", "html", "-max-bytes", "100"}, "hypercase report: -view-url and -max-bytes shape the Markdown report, and are given only with -format markdown."},
		{[]string{"-text", "-max-bytes", "100"}, "hypercase report: -view-url and -max-bytes shape the Markdown report, and are given only with -format markdown."},
		{[]string{"-format", "markdown", "-max-bytes", "0"}, "hypercase report: -max-bytes is a number of bytes above 0, not 0."},
		{[]string{"-format", "markdown", "-max-bytes", "-5"}, "hypercase report: -max-bytes is a number of bytes above 0, not -5."},
		{[]string{"-format", "markdown", "-view-url", "view.html"}, `hypercase report: -view-url "view.html" is not an absolute http or https URL.`},
		{[]string{"-format", "markdown", "-view-url", "javascript:alert(1)"}, `hypercase report: -view-url "javascript:alert(1)" is not an absolute http or https URL.`},
		{[]string{"-format", "markdown", "-view-url", "https://example.com/a b"}, `hypercase report: -view-url "https://example.com/a b" is not an absolute http or https URL.`},
		{[]string{"-format", "markdown", "-view-url", ""}, `hypercase report: -view-url "" is not an absolute http or https URL.`},
	} {
		// The revisions name no commit, so a run that passed the flags
		// would fail with exit 1, not 2.
		fails(t, g, "", 2, append(append([]string{"report"}, tt.flags...), "nope", "nope"), tt.want+"\n"+usage+"\n")
	}
	fails(t, g, "", 1, []string{"report", "-format", "markdown", "-max-bytes", "100", c[0], c[1]},
		"hypercase report: writing the report: the state and the line that says where the details stop take ")
	if r := hypercase(t, g, "", "report", "-format", "markdown", "-max-bytes", "1000", c[0], c[1]); r.code != 0 || len(r.stdout) > 1000 {
		t.Errorf("report -format markdown -max-bytes 1000: exit %d, %d bytes:\n%s%s", r.code, len(r.stdout), r.stdout, r.stderr)
	}
}

// TestMissingBlob: an archive whose blob the object store has lost fails
// the report, naming the archive, the revision and the object, and writes
// nothing on stdout.
func TestMissingBlob(t *testing.T) {
	t.Parallel()
	g := gittest.New(t)
	c := revisions(t, g, module(nil), module(map[string]string{"x": "An input.\n-- out/calc/outcome --\npassed\n"}))
	hash := strings.TrimSpace(g.Git("rev-parse", c[1]+":testdata/sheet/x.txtar"))
	if err := os.Remove(filepath.Join(g.Dir, ".git", "objects", hash[:2], hash[2:])); err != nil {
		t.Fatal(err)
	}
	fails(t, g, "", 1, []string{"report", c[0], c[1]},
		"hypercase report: reading testdata/sheet/x.txtar at "+c[1]+": readfile testdata/sheet/x.txtar: git cat-file finds no object "+hash+" in the repository\n")
}

// TestArchiveForm: the report fails on a section it places, and whose form
// it can't read, naming the archive, the revision and the section. A
// section it can't place is a problem instead (TestProblems).
func TestArchiveForm(t *testing.T) {
	t.Parallel()
	const head = "An input.\n-- in/sheet/A1 --\n1\n"
	for _, tt := range []struct{ name, archive, want string }{
		{"empty", head + "-- out/calc/outcome --\n-- out/calc/stdout.txt --\n1\n", "out/calc/outcome: an outcome is lines, each ending with a newline, with no carriage return"},
		{"two states", head + "-- out/calc/outcome --\npassed\npassed\n", `out/calc/outcome: the outcome line "passed" is not one an outcome file holds: the state's line is followed by a line of codes, then a line of reads, each at most once`},
		{"no state", head + "-- out/calc/outcome --\nfine\n", `out/calc/outcome: an outcome starts with its state, one of passed, failed, panicked, stopped, skipped, not "fine"`},
		{"the word blocked, which no outcome states", head + "-- out/calc/outcome --\nblocked parse\n", `out/calc/outcome: an outcome starts with its state, one of passed, failed, panicked, stopped, skipped, not "blocked"`},
		{"panicked with detail", head + "-- out/calc/outcome --\npanicked boom\n", "out/calc/outcome: panicked has no detail"},
		{"stopped at nothing", head + "-- out/calc/outcome --\nstopped\n", "out/calc/outcome: stopped is followed by the lift where lifting stopped"},
		{"skipped for no reason", head + "-- out/calc/outcome --\nskipped\n", "out/calc/outcome: skipped is followed by the probe's reason"},
		{"codes out of order", head + "-- out/calc/outcome --\nfailed\ncodes S2 S1\n", "out/calc/outcome: an outcome's codes are sorted byte by byte, each once, and S1 follows S2"},
		{"a detail with a space at its end", head + "-- out/calc/outcome --\npassed div-zero \n", `out/calc/outcome: "div-zero " can't be held in an outcome: it is one line, not empty, with no space at either end`},
		{"a variant's outcome", head + "-- variant/v/out/calc/outcome --\npassed \n", "variant/v/out/calc/outcome: "},
		{"a section twice", head + "-- out/calc/outcome --\npassed\n-- out/calc/outcome --\npassed\n", "out/calc/outcome: the section appears twice"},
		{"a blank flaws line", head + "-- flaws --\ncircular\n\n", "flaws, line 2: the line is blank"},
		{"a gaps line with no text", head + "-- gaps --\ncalc Waits on sheets#1.\nevaluate\n", "gaps, line 2: the line names evaluate and has no text"},
		{"two gaps lines for one case", head + "-- gaps --\ncalc Waits on sheets#1.\ncalc Waits on sheets#2.\n", "gaps, line 2: lines 1 and 2 both mark the case of calc"},
		{"a perturbation's gaps line with no test", head + "-- gaps --\nperturbation/t Waits.\n", `gaps, line 1: the line names perturbation/t, then "Waits.", which is not a test's name`},
		{"a perturbation's line in a variant's gaps", head + "-- variant/v/gaps --\nperturbation/t calc Waits.\n", "variant/v/gaps, line 1: the line starts with perturbation/t, and a hand-written variant's gaps mark its own cases"},
		{"a blank line in a variant's flaws", head + "-- variant/v/flaws --\ncircular\n\n", "variant/v/flaws, line 2: the line is blank"},
	} {
		t.Run(tt.name, func(t *testing.T) {
			t.Parallel()
			g := gittest.New(t)
			c := revisions(t, g, module(nil), module(map[string]string{"x": tt.archive}))
			fails(t, g, "", 1, []string{"report", c[0], c[1]}, "hypercase report: testdata/sheet/x.txtar at "+c[1]+": "+tt.want)
		})
	}
}
