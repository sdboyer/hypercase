package main

import (
	"bytes"
	"fmt"
	"os"
	"path/filepath"
	"slices"
	"strings"
	"testing"

	"github.com/spf13/cobra"
	"github.com/spf13/pflag"

	"github.com/sdboyer/hypercase/internal/diff"
	"github.com/sdboyer/hypercase/internal/gittest"
)

// TestUsage: a command line the command doesn't take exits 2, and a
// revision that names no commit exits 1, each saying why. A range is no
// commit, though git rev-parse prints the commits it names.
func TestUsage(t *testing.T) {
	t.Parallel()
	g := gittest.New(t)
	c := revisions(t, g, module(nil), module(nil))
	const usage = "usage: hypercase report [--root dir] [--format text | --format markdown [--view-url url | --max-bytes n]] <a> <b>\n"
	const cobraUsage = "Usage:\n  hypercase report [--root dir] [--format text | --format markdown [--view-url url | --max-bytes n]] <a> <b>\n"
	// A line that names no command and asks for no help writes the usage
	// on stderr, and exits 2.
	for _, args := range [][]string{nil, {"--"}, {"--", "report"}, {"--help=false"}} {
		if r := hypercase(t, g, "", args...); r.code != 2 || r.stdout != "" || r.stderr != usageOf(t, nil) {
			t.Errorf("hypercase %s: exit %d, stdout %q, stderr (-want +got):\n%s", strings.Join(args, " "), r.code, r.stdout, diff.Lines([]byte(usageOf(t, nil)), []byte(r.stderr)))
		}
	}
	fails(t, g, "", 2, []string{"nope"}, "hypercase: unknown command \"nope\" for \"hypercase\"\n"+usageOf(t, nil))
	// The help command refuses a topic that names no command, and words
	// after a command's name.
	fails(t, g, "", 2, []string{"help", "nope"}, "hypercase help: unknown command \"nope\" for \"hypercase\"\n"+usageOf(t, []string{"help"}))
	fails(t, g, "", 2, []string{"help", "report", "extra"}, "hypercase help: a topic is a command's name alone, and \"extra\" follows \"hypercase report\"\n"+usageOf(t, []string{"help"}))
	fails(t, g, "", 2, []string{"help", "report", "--", "x"}, "hypercase help: a topic is a command's name alone, and \"--\" follows \"hypercase report\"\n"+usageOf(t, []string{"help"}))
	fails(t, g, "", 2, []string{"help", "report", "--help"}, "hypercase help: a topic is a command's name alone, and \"--help\" follows \"hypercase report\"\n"+usageOf(t, []string{"help"}))
	// hypercase has no completion command, and no hidden one of cobra's
	// for a shell's completion script.
	fails(t, g, "", 2, []string{"completion", "bash"}, "hypercase: unknown command \"completion\" for \"hypercase\"\n"+usageOf(t, nil))
	fails(t, g, "", 2, []string{"__complete", "strip", "--"}, "hypercase: unknown command \"__complete\" for \"hypercase\"\n"+usageOf(t, nil))
	fails(t, g, "", 2, []string{"__completeNoDesc", "strip", "--"}, "hypercase: unknown command \"__completeNoDesc\" for \"hypercase\"\n"+usageOf(t, nil))
	// A flag before the command's name is the root's, which takes none
	// but help.
	fails(t, g, "", 2, []string{"--format", "text", "report", c[0], c[1]}, "hypercase: unknown flag: --format\n"+usageOf(t, nil))
	fails(t, g, "", 2, []string{"--root", ".", "report", c[0], c[1]}, "hypercase: unknown flag: --root\n"+usageOf(t, nil))
	fails(t, g, "", 2, []string{"-x", "report", c[0], c[1]}, "hypercase: unknown shorthand flag: 'x' in -x\n"+usageOf(t, nil))
	fails(t, g, "", 2, []string{"report", c[0]}, "hypercase report takes two revisions, and was given 1.\n"+usage)
	// The flags' values are checked before the number of revisions.
	fails(t, g, "", 2, []string{"report", "--format", "md", c[0]}, "hypercase report: --format is html, text or markdown, not \"md\".\n"+usage)
	fails(t, g, "", 2, []string{"report", "--nope", c[0], c[0]}, "hypercase report: unknown flag: --nope\n"+cobraUsage)
	fails(t, g, "", 2, []string{"report", "-nope", c[0], c[0]}, "hypercase report: unknown shorthand flag: 'n' in -nope\n"+cobraUsage)
	fails(t, g, "", 2, []string{"report", "--format"}, "hypercase report: flag needs an argument: --format\n"+cobraUsage)
	fails(t, g, "", 2, []string{"report", "--max-bytes", "many", c[0], c[0]}, `hypercase report: invalid argument "many" for "--max-bytes" flag: `)
	// --help writes the help only if every flag parses, and after a flag
	// that takes a value, it is that value.
	fails(t, g, "", 2, []string{"report", "--nope", "--help"}, "hypercase report: unknown flag: --nope\n"+cobraUsage)
	fails(t, g, "", 2, []string{"report", "--help", "--nope"}, "hypercase report: unknown flag: --nope\n"+cobraUsage)
	fails(t, g, "", 2, []string{"report", "--format", "--help"}, "hypercase report: --format is html, text or markdown, not \"--help\".\n"+usage)
	fails(t, g, "", 1, []string{"report", c[0], "nope"}, "hypercase report: nope names no commit in this repository\n")
	fails(t, g, "", 1, []string{"report", "--", "-x", c[0]}, "hypercase report: -x names no commit in this repository\n")
	fails(t, g, "", 1, []string{"report", "--", c[0], "--all"}, "hypercase report: --all names no commit in this repository\n")
	// Flags end at the first revision, so an argument after it is one too.
	fails(t, g, "", 1, []string{"report", c[0], "-x"}, "hypercase report: -x names no commit in this repository\n")
	fails(t, g, "", 1, []string{"report", c[0], "--format"}, "hypercase report: --format names no commit in this repository\n")
	fails(t, g, "", 2, []string{"report", "-x", c[0]}, "hypercase report: unknown shorthand flag: 'x' in -x\n"+cobraUsage)
	fails(t, g, "", 2, []string{"report", c[0], "--format", "text", c[1]}, "hypercase report takes two revisions, and was given 4.\n"+usage)
	for _, r := range []string{c[0] + ".." + c[1], c[0] + "..." + c[1], "main~1..main"} {
		fails(t, g, "", 1, []string{"report", r, c[1]}, "hypercase report: "+r+" names no commit in this repository\n")
		fails(t, g, "", 1, []string{"report", c[0], r}, "hypercase report: "+r+" names no commit in this repository\n")
	}
	outside := &gittest.Repo{Dir: t.TempDir()}
	fails(t, outside, "", 1, []string{"report", "a", "b"}, "hypercase report: git rev-parse: fatal: not a git repository")
}

// usageOf is the usage cobra gives the command that the words name, from
// the root, nil naming the root itself.
func usageOf(t *testing.T, words []string) string {
	t.Helper()
	cmd, _, err := newCommands(t.TempDir(), nil).Find(words)
	if err != nil {
		t.Fatal(err)
	}
	return cmd.UsageString()
}

// TestMarkdownUsage: --format takes html, text or markdown, --view-url and
// --max-bytes are given only with --format markdown, and never together,
// --max-bytes is above 0 and --view-url is an absolute http or https URL;
// each is a usage error otherwise, checked before the revisions are read.
// --max-bytes is refused beside --view-url even at its default. A cap too
// small for the state and the line saying where the details stop fails the
// report, writing nothing.
func TestMarkdownUsage(t *testing.T) {
	t.Parallel()
	g := gittest.New(t)
	c := revisions(t, g, module(nil), module(map[string]string{"x": "An input.\n-- out/evaluate/go/outcome --\npassed\n"}))
	const usage = "usage: hypercase report [--root dir] [--format text | --format markdown [--view-url url | --max-bytes n]] <a> <b>"
	for _, tt := range []struct {
		flags []string
		want  string
	}{
		{[]string{"--format", "md"}, `hypercase report: --format is html, text or markdown, not "md".`},
		{[]string{"--format", "TEXT"}, `hypercase report: --format is html, text or markdown, not "TEXT".`},
		{[]string{"--format", ""}, `hypercase report: --format is html, text or markdown, not "".`},
		{[]string{"--view-url", "https://example.com/v"}, "hypercase report: --view-url and --max-bytes shape the Markdown report, and are given only with --format markdown."},
		{[]string{"--format", "html", "--max-bytes", "100"}, "hypercase report: --view-url and --max-bytes shape the Markdown report, and are given only with --format markdown."},
		{[]string{"--format", "text", "--max-bytes", "100"}, "hypercase report: --view-url and --max-bytes shape the Markdown report, and are given only with --format markdown."},
		{[]string{"--format", "text", "--view-url", "https://example.com/v"}, "hypercase report: --view-url and --max-bytes shape the Markdown report, and are given only with --format markdown."},
		{[]string{"--format", "markdown", "--view-url", "https://example.com/v", "--max-bytes", "100"}, "hypercase report: --view-url leaves the details out of the Markdown report, and --max-bytes caps them, so the two are not given together."},
		{[]string{"--format", "markdown", "--max-bytes", "60000", "--view-url", "https://example.com/v"}, "hypercase report: --view-url leaves the details out of the Markdown report, and --max-bytes caps them, so the two are not given together."},
		{[]string{"--format", "markdown", "--max-bytes", "0"}, "hypercase report: --max-bytes is a number of bytes above 0, not 0."},
		{[]string{"--format", "markdown", "--max-bytes", "-5"}, "hypercase report: --max-bytes is a number of bytes above 0, not -5."},
		{[]string{"--format", "markdown", "--view-url", "view.html"}, `hypercase report: --view-url "view.html" is not an absolute http or https URL.`},
		{[]string{"--format", "markdown", "--view-url", "javascript:alert(1)"}, `hypercase report: --view-url "javascript:alert(1)" is not an absolute http or https URL.`},
		{[]string{"--format", "markdown", "--view-url", "https://example.com/a b"}, `hypercase report: --view-url "https://example.com/a b" is not an absolute http or https URL.`},
		{[]string{"--format", "markdown", "--view-url", ""}, `hypercase report: --view-url "" is not an absolute http or https URL.`},
		{[]string{"--format", "markdown", "--view-url="}, `hypercase report: --view-url "" is not an absolute http or https URL.`},
	} {
		// The revisions name no commit, so a run that passed the flags
		// would fail with exit 1, not 2.
		fails(t, g, "", 2, append(append([]string{"report"}, tt.flags...), "nope", "nope"), tt.want+"\n"+usage+"\n")
	}
	fails(t, g, "", 1, []string{"report", "--format", "markdown", "--max-bytes", "100", c[0], c[1]},
		"hypercase report: writing the report: the state and the line that says where the details stop take ")
	if r := hypercase(t, g, "", "report", "--format", "markdown", "--max-bytes", "1000", c[0], c[1]); r.code != 0 || len(r.stdout) > 1000 {
		t.Errorf("report --format markdown --max-bytes 1000: exit %d, %d bytes:\n%s%s", r.code, len(r.stdout), r.stdout, r.stderr)
	}
}

// TestHelp: --help, -h and the help command each write a command's help,
// cobra's, on stdout, and exit 0, writing nothing on stderr, and so does
// --help before the command's name. The goldens record each command's.
func TestHelp(t *testing.T) {
	t.Parallel()
	for _, words := range [][]string{nil, {"find"}, {"report"}, {"sections"}, {"strip"}, {"view"}} {
		name := "help"
		if len(words) > 0 {
			name += "-" + words[0]
		}
		t.Run(name, func(t *testing.T) {
			t.Parallel()
			var first string
			for i, args := range [][]string{append(slices.Clone(words), "--help"), append(slices.Clone(words), "-h"), append([]string{"help"}, words...), append([]string{"--help"}, words...)} {
				var stdout, stderr bytes.Buffer
				code := run(t.TempDir(), nil, args, &stdout, &stderr)
				if code != 0 || stderr.Len() > 0 {
					t.Errorf("hypercase %s: exit %d, stderr %q", strings.Join(args, " "), code, stderr.String())
				}
				if i == 0 {
					first = stdout.String()
					golden(t, name+".txt", first)
				} else if stdout.String() != first {
					t.Errorf("hypercase %s wrote another help than --help (-want +got):\n%s", strings.Join(args, " "), diff.Lines([]byte(first), stdout.Bytes()))
				}
			}
		})
	}
	// --help and -h among a command's flags write its help whatever
	// arguments follow: arguments the command refuses, and the help
	// command's topic, where they write the help command's own help.
	for _, tt := range []struct {
		args []string
		want string
	}{
		{[]string{"report", "--help", "x", "y", "z"}, "hypercase report [--root dir]"},
		{[]string{"strip", "--gaps", "-h", "x"}, "hypercase strip [--root dir]"},
		{[]string{"help", "--help", "nope"}, "hypercase help [command]"},
		{[]string{"-h", "help", "nope"}, "hypercase help [command]"},
	} {
		var stdout, stderr bytes.Buffer
		code := run(t.TempDir(), nil, tt.args, &stdout, &stderr)
		if code != 0 || stderr.Len() > 0 || !strings.Contains(stdout.String(), "Usage:\n  "+tt.want) {
			t.Errorf("hypercase %s: exit %d, stdout %q, stderr %q", strings.Join(tt.args, " "), code, stdout.String(), stderr.String())
		}
	}
}

// TestRepeatedFlags records today's behaviour, a known gap, #150: report
// and view take a flag given twice, the last value winning, and an empty
// --base, as if none were given, where strip refuses both.
func TestRepeatedFlags(t *testing.T) {
	t.Parallel()
	g := gittest.New(t)
	c := revisions(t, g, module(nil), module(map[string]string{"x": "An input.\n-- out/evaluate/go/outcome --\npassed\n"}))
	if got, want := ok(t, g, "", "report", "--format", "html", "--format", "text", c[0], c[1]), ok(t, g, "", "report", "--format", "text", c[0], c[1]); got != want {
		t.Errorf("report --format html --format text wrote:\n%s\nwant the plain text:\n%s", got, want)
	}
	if got, want := ok(t, g, "", "view", "--base=", "--json"), ok(t, g, "", "view", "--json"); got != want {
		t.Errorf("view --base= --json wrote another model than view --json (-want +got):\n%s", diff.Lines([]byte(want), []byte(got)))
	}
}

// TestSingleDash: every long flag of every command, help's among them,
// given with one dash, as -format, is a usage error, which cobra reports as
// shorthand flags that aren't defined: it exits 2, writes the error and
// the command's usage on stderr, and nothing on stdout. The flags are
// found by walking the command tree, so a flag added later is covered.
func TestSingleDash(t *testing.T) {
	t.Parallel()
	var n int
	walkCommands(newCommands(t.TempDir(), nil), func(cmd *cobra.Command) {
		words := strings.Fields(cmd.CommandPath())[1:]
		cmd.Flags().VisitAll(func(f *pflag.Flag) {
			n++
			lines := [][]string{append(slices.Clone(words), "-"+f.Name)}
			if !cmd.HasSubCommands() {
				// With a value, as -format markdown.
				lines = append(lines, append(slices.Clone(words), "-"+f.Name, "x"))
			}
			// pflag reads -help as -h, the help flag's shorthand, then
			// fails on the rest, -elp.
			rest := f.Name
			if f.Shorthand == f.Name[:1] {
				rest = f.Name[1:]
			}
			want := fmt.Sprintf("%s: unknown shorthand flag: '%c' in -%s\n%s", cmd.CommandPath(), rest[0], rest, usageOf(t, words))
			for _, args := range lines {
				var stdout, stderr bytes.Buffer
				code := run(t.TempDir(), nil, args, &stdout, &stderr)
				if code != 2 || stdout.Len() > 0 || stderr.String() != want {
					t.Errorf("hypercase %s: exit %d, stdout %q, stderr (-want +got):\n%s", strings.Join(args, " "), code, stdout.String(), diff.Lines([]byte(want), stderr.Bytes()))
				}
			}
		})
	})
	if n == 0 {
		t.Fatal("the command tree has no flags")
	}
}

// cobrasOwn reports whether cmd is cobra's help command, which cobra adds
// itself, and which takes none of hypercase's inputs.
func cobrasOwn(cmd *cobra.Command) bool {
	return cmd.HasParent() && !cmd.Parent().HasParent() && cmd.Name() == "help"
}

// TestCommandSettings: every command, cobra's help among them, leaves its
// errors and usage to exit, keeps its usage line as its Use writes it,
// without cobra's [flags], and reads its flags only before its first
// argument. Each of hypercase's own commands runs with RunE, which returns
// its error, and every command has an Args validator, without which cobra
// takes any arguments.
func TestCommandSettings(t *testing.T) {
	t.Parallel()
	var leaves int
	walkCommands(newCommands(t.TempDir(), nil), func(cmd *cobra.Command) {
		if ends := flagsEndAtArgument(cmd); !cmd.SilenceErrors || !cmd.SilenceUsage || !cmd.DisableFlagsInUseLine || !ends {
			t.Errorf("%s: SilenceErrors %v, SilenceUsage %v, DisableFlagsInUseLine %v, flags end at the first argument %v, want all true",
				cmd.CommandPath(), cmd.SilenceErrors, cmd.SilenceUsage, cmd.DisableFlagsInUseLine, ends)
		}
		if cmd.HasSubCommands() {
			return
		}
		if cmd.Args == nil {
			t.Errorf("%s has no Args validator", cmd.CommandPath())
		}
		if cobrasOwn(cmd) {
			return
		}
		leaves++
		if cmd.Run != nil || cmd.RunE == nil {
			t.Errorf("%s runs with Run, want RunE", cmd.CommandPath())
		}
	})
	if leaves != 5 {
		t.Errorf("the tree has %d commands of hypercase's own, want find, report, sections, strip and view", leaves)
	}
}

// flagsEndAtArgument reports whether cmd's flag set reads flags only before
// its first argument: one that reads them after it fails on the unknown
// flag behind the word.
func flagsEndAtArgument(cmd *cobra.Command) bool {
	fs := cmd.Flags()
	err := fs.Parse([]string{"word", "--no-such-flag"})
	return err == nil && fs.NArg() == 2
}

// TestMissingBlob: an archive whose blob the object store has lost fails
// the report, naming the archive, the revision and the object, and writes
// nothing on stdout.
func TestMissingBlob(t *testing.T) {
	t.Parallel()
	g := gittest.New(t)
	c := revisions(t, g, module(nil), module(map[string]string{"x": "An input.\n-- out/calc/go/outcome --\npassed\n"}))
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
		{"empty", head + "-- out/calc/go/outcome --\n-- out/calc/go/stdout.txt --\n1\n", "out/calc/go/outcome: an outcome is lines, each ending with a newline, with no carriage return"},
		{"two states", head + "-- out/calc/go/outcome --\npassed\npassed\n", `out/calc/go/outcome: the outcome line "passed" is not one an outcome file holds: the state's line is followed by a line of codes, then a line of reads, each at most once`},
		{"no state", head + "-- out/calc/go/outcome --\nfine\n", `out/calc/go/outcome: an outcome starts with its state, one of passed, failed, panicked, stopped, skipped, not "fine"`},
		{"the word blocked, which no outcome states", head + "-- out/calc/go/outcome --\nblocked parse\n", `out/calc/go/outcome: an outcome starts with its state, one of passed, failed, panicked, stopped, skipped, not "blocked"`},
		{"panicked with detail", head + "-- out/calc/go/outcome --\npanicked boom\n", "out/calc/go/outcome: panicked has no detail"},
		{"stopped at nothing", head + "-- out/calc/go/outcome --\nstopped\n", "out/calc/go/outcome: stopped is followed by the morphism where the input stopped"},
		{"skipped for no reason", head + "-- out/calc/go/outcome --\nskipped\n", "out/calc/go/outcome: skipped is followed by the probe's reason"},
		{"codes out of order", head + "-- out/calc/go/outcome --\nfailed\ncodes S2 S1\n", "out/calc/go/outcome: an outcome's codes are sorted byte by byte, each once, and S1 follows S2"},
		{"a detail with a space at its end", head + "-- out/calc/go/outcome --\npassed div-zero \n", `out/calc/go/outcome: "div-zero " can't be held in an outcome: it is one line, not empty, with no space at either end`},
		{"a variant's outcome", head + "-- variant/v/about --\nA variant.\n-- variant/v/in/sheet/A1 --\n2\n-- variant/v/out/calc/go/outcome --\npassed \n", "variant/v/out/calc/go/outcome: "},
		{"a section twice", head + "-- in/sheet/A1 --\n2\n-- out/calc/go/outcome --\npassed\n", "in/sheet/A1: the section appears twice"},
		{"a blank flaws line", head + "-- flaws --\ncircular\n\n", "flaws, line 2: the line is blank"},
		{"a gap with no text", head + "-- gaps --\ncalc/go Waits on sheets#1.\nevaluate/go\n", "gaps, line 2: the line names evaluate/go and has no text"},
		{"two gaps for one hypercase", head + "-- gaps --\ncalc/go Waits on sheets#1.\ncalc/go Waits on sheets#2.\n", "gaps, line 2: lines 1 and 2 both mark the hypercase of calc/go"},
		{"a perturbation's gap with no test", head + "-- gaps --\nperturbation/t/go Waits.\n", `gaps, line 1: the line names perturbation/t/go, then "Waits.", which is not a test: one is written <name>/<lang>`},
		{"a perturbation's gap with no text", head + "-- gaps --\nperturbation/t/go *\n", "gaps, line 1: the line names perturbation/t/go * and has no text"},
		{"a perturbation's line in a variant's gaps", head + "-- variant/v/gaps --\nperturbation/t/go calc/go Waits.\n", "variant/v/gaps, line 1: the line starts with perturbation/t/go, and a hand-written variant's gaps mark its own hypercases"},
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
