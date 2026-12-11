// Command hypercase is hypercase's command line.
//
// Usage:
//
//	hypercase report [-root dir] [-text | -format markdown [-view-url url] [-max-bytes n]] <a> <b>
//	hypercase strip [-root dir] [-test name] [-perturbation name] [-frozen]
//	hypercase view [-root dir] [-base rev] [-rev rev] [-json]
//
// report compares two git revisions of a corpus root, read from the
// repository's object store, never the working tree. A case exists at a
// revision when its outcome file does. The report writes one HTML page on
// stdout, which runs no script and loads nothing: the problems it found
// and doesn't pick between, a gaps line on a case that ran nothing, which
// the run refuses, among them; the corpus checks whose findings changed; the
// cases that changed, ranked, with changed outcomes first, then cases that
// appeared, then cases that disappeared, then files that changed under the
// same outcome, then inputs files that alone changed, each file with its
// line diff, what changed in its reverse map and the input lines it comes
// from, and each case with the gaps line that marks it, labelled a closed
// gap where its test passed, which the run fails until the line goes, and
// a misplaced gaps line where the case ran nothing, which the run refuses,
// or, where the change closed a known gap, the line that froze the case at
// <a>: no line marks it at <b>, and its outcome there says passed; the
// matrix of each corpus at <b>, each case marked where the run fails it or
// a gaps line freezes it; and the descriptions of what the registries and
// archives declare, from <b>, or from <a> for what <b> lacks. With -text it
// writes the problems, the changed findings and the ranked changes as
// plain text instead.
//
// With -format markdown, report writes the report as Markdown instead, for a
// comment on a pull or merge request, which the caller posts. It opens with
// the state, on one line: how many cases the run fails at <b>, as its test
// failed or panicked on one that no gaps line freezes, or a probe skipped
// one under a test with none, or a gaps line marks one whose test passed, a
// gap that is closed; how many cases changed; and, where there are any, how
// many known gaps the change closed, how many corpus checks' findings
// changed, how many problems the report found at <b>, and how many at <a>,
// named for it. A link to -view-url follows, where it is given: the address
// of a page of hypercase view of the same change, an absolute http or https
// URL. Then come the revisions and the details, each section folded in a
// details element, which GitHub and GitLab render: the cases the run fails
// at <b>, a gaps line on one whose test passed labelled a closed gap, the
// known gaps closed, the changed findings, the problems at <b>, then those
// at <a>, and the ranked changes, each case folded on its own, with its
// files' line diffs and its gaps line, labelled as the HTML labels it. It
// leaves out the input lines, the matrices and the descriptions. -max-bytes
// caps its length, at 60000 bytes unless given, which fits a GitHub comment,
// of at most 65536 characters, with room for lines the caller adds. Past the
// cap, the details stop before the first case, problem, check's findings or
// known gap that doesn't fit, and a line says so, pointing to -view-url
// where it is given. report fails, writing nothing, where the state and that
// line alone pass the cap.
//
// report exits 2 for a usage error: an unknown flag; -text and -format
// given together; -format other than html or markdown; -view-url or
// -max-bytes without -format markdown; -max-bytes below 1; -view-url that
// is no absolute http or https URL, or holds a space; or a number of
// revisions other than two. It exits 1, with the cause on stderr, where it
// can't build the report or write it.
//
// It reads registries of each format from the oldest this hypercase reads
// to its own, and refuses another: an older one giving its format and the
// oldest this hypercase reads, and a newer one naming the hypercase that
// reads it.
//
// report's -root names the corpus root, relative to the current directory
// and inside the repository; it refuses an absolute path. Without -root,
// the corpus root is the one the registry of the package in the current
// directory records, at <b>, or at <a> where <b> has no module there, or,
// with no registry there, the module root, from any directory of the
// module.
//
// strip removes update-written sections from the archives of a corpus root,
// telling them from hand-written ones by name alone, and leaves every
// hand-written section's bytes as they were. A person runs it, never an
// update; the update that follows writes the sections again from the inputs
// and the code. The archives are the *.txtar files directly in the
// directories directly under the corpus root's testdata/. Nothing under
// testdata/ that strip reaches, testdata/ itself included, is a symbolic
// link: a run reads through one, where strip, the root-package check and
// the report don't, so strip refuses one. It doesn't reach into a nested
// module or another corpus root. With no flags it strips every archive, and
// removes the registries that record the corpus root and the findings files
// in their packages' testdata/checks/. It keeps a package's registry while
// a findings file of the package is left, so that strip run again finds it,
// and every registry while it leaves a *.txtar file as it was, for a
// problem of form, a failed write or a place that is no archive's, so that
// strip run again reads the registries as this run did.
// -test limits it to a test's sections, at every level, and
// -perturbation to those under a perturbation's variant,
// perturbation/<name>/; given together, they limit it to the test's
// sections under that variant. Either leaves the registries and findings
// files as they are. It leaves a frozen case's sections in place, and lists
// the case; -frozen strips them too. It prints a line for each archive it
// changed, each frozen case it left and each file it left with a problem,
// then the update to run. A frozen case's line gives the command that
// strips it: -test with its test, -perturbation for a case of a
// perturbation's variant, and -frozen. No flag limits strip to one archive
// or to a hand-written variant, so that command strips the test's other
// frozen cases too. A line that says to run strip again gives the command,
// with -root unless strip ran at the module root on the module-root corpus
// and the registry there, if there is one, records that corpus. A command
// quotes the root's path where a shell would read it as other than itself.
//
// strip exits 1 having removed nothing when the testdata/ it reads first,
// -root's or else the current directory's, is a symbolic link; when it
// can't find the corpus root or the module root, or the corpus root holds
// no testdata/; when a registry under the module can't be read, or the
// registries that record the corpus root record different update variables;
// when reading the corpus root's testdata/ fails, or testdata/, or anything
// strip reaches under it, is a symbolic link; and when no archive that
// strip strips has a section -test or -perturbation selects, counting a
// frozen case's sections, which it leaves. It exits 1 too when it left an
// archive or a file in place for a problem, a failed write or removal
// included. It exits 2 for a usage error: a flag given twice, an unknown
// flag, an argument, an empty -root, or an empty or ill-formed -test or
// -perturbation.
//
// strip's -root names the corpus root, relative to the current directory,
// or by an absolute path. Without -root, the corpus root is the one the
// registry of the package in the current directory records, or, at the
// module root with no registry there, the module root. Anywhere else with
// no registry, strip asks for -root, and so it does for a registry's corpus
// root that lies inside a module nested in the package's. Before it reads
// anything, strip fails when the testdata/ it reads first is a symbolic
// link: -root's, or else the current directory's. Its line that says to run
// strip again then gives -root where it was given, naming the same
// directory, and, inside a module, away from its root, with no -root, says
// to name the root with -root if the current directory then holds no
// registry. Strip reads any other package's testdata/ through a link in its
// place, the current directory's under -root included, and removes a
// registry there that records the corpus root, and the package's findings
// file, through the link (#57).
//
// view writes one HTML page on stdout of what changed in a corpus root
// from one revision to another: from -base, the commit a revision names, to
// the working tree, as it is on disk, committed or not, or, with -rev, to
// the commit -rev names, each commit read from the repository's object
// store. It reads the working tree as it reads a commit, following no
// symbolic link, so a clean checkout shows as its commit does. It reads what report reads at each revision, through the same
// loader, and takes what changed from what report compares: the cases
// report ranks, with their files' diffs and the input lines they come
// from, and the corpus checks' findings that changed. Without -base, the
// page shows the one revision as it is. The page carries its model as
// JSON, the files of its cases highlighted, and its script and style sheet
// inline, and loads nothing. It draws hypercase's own
// words as chips, the project's names in monospace and its prose in a
// serif, and whatever a click acts on in one color, which
// nothing else takes. It opens on its matrix, and a switch shows lists of
// what a person has to do instead, below, which the page's address then
// names. Its matrix has a row for each input, an archive's
// base, grouped by its corpus's type, and runs across the tests, every
// lift and suite, grouped by the type each consumes, both in lift order, so
// each chain of lifts stays together. Where an input meets a test its
// corpus reaches is a hypercase: the cases the test ran on the input's
// variants, its base, its hand-written variants and its perturbations'
// variants. Each shows how many cases it has, marked failed where the
// run fails one that no gaps line freezes, as its test failed or panicked
// on it, or its outcome says a probe skipped it under a test with none, as
// a lift, or where a gaps line marks one whose test passed, a gap that is
// closed, else frozen where a gaps line freezes one, else passed; variants
// the test's probe skipped are counted apart, as n/a. An input's variants
// and its paths expand into rows below it, and a test's variants beside
// it, each axis of more than one member showing how many it has, and the
// input's and the test's totals stay; an axis of one member, as each
// test's variants and an input's paths to a test its type has one path
// to, doesn't expand. A
// variant that is no case of a hypercase says why: lifting stopped at a
// lift on the test's path, which points to the lift's entry in its row;
// skipped by the probe; no outcome, with the known gap that marks the case,
// if one does; or a perturbation's that made no variant: one that declined
// the base, with the reason the archive records, or, with neither a
// variant nor a declined section, missing where a package owns the
// perturbation, and with no variant where none does, as no archive then
// records a decline. Under a test that
// doesn't run over an input's corpus, a case or a gaps line in the input's
// archive reaches it alone. Entries next to each other that have no case for
// the same reason show as one, but for those the page opens, below, which
// show apart: among an input's variants and paths, and, under tests its
// corpus doesn't reach, across a corpus's inputs, and, where no chain of
// lifts goes to the tests, across a type's corpora. A switch picks what a
// click on a hypercase does: expand its axes of more than one member, or
// list each of its variants, as a case or with why it is none. A click
// expands its hypercase alone: each other hypercase the rows or tests it
// opens cross shows as one entry over them. Under the first, a hypercase
// with no such axis opens its one variant's case, where the page opens it,
// and under the second, one of whose variants the page opens one alone,
// whether its test ran on it or the probe skipped it, and whose other
// variants are each one where lifting stopped or a perturbation's that
// made no variant, opens that case, unless the hypercase changed since
// -base, where either lists its
// variants with their changes. Another switch shows one variant,
// such as a perturbation's, in every input that has it.
// Selecting a case opens it in a modal, which shows its known gap and its
// stages, on a rail: its input, its variant's, each lift's product on its
// test's path, the first where it has more than one, and its test's
// outputs. A value lift's stage shows the files its case wrote, as its
// product is a Go value. Two panes show the files of the two stages the
// rail's handles are at, the left one's before the right one's; a handle
// moves by a click on its track or on a stage, by a drag, or, focused, by
// the arrow keys, Home and End. Each file is highlighted, or plain text,
// marked so, where its lexer fails on it or gives tokens without end;
// where a lexer is stuck on a file for ten seconds, the command fails and
// writes no page. Under a file's name is the description of the output
// declaration of its test, or of its lift's product, that its path
// matches, where one alone does. A file on the right is marked by the
// files and lines on the left it comes from, as the inputs files map
// them, composed through the stages between: pointing at the file marks
// them, and a click on a line on the left marks the files on the right
// that come from it, until a second click. With -base, each file can show
// its diff since the base, and each stage the files it lost; two stages
// whose files are laid out alike can also diff file by file. The panes
// show the diff the reader picked where their two stages offer it, and
// else the first they offer. The four nearest cases are buttons in the
// modal's corner, which the arrow keys outside the panes press too, but
// for a case of the lists below while the page shows them, and the page's
// address names the case and its handles' stages. With -base, they are
// the four nearest cases that changed, from any case, and there are none
// where no case changed. Selecting a
// variant the probe skipped, or one where lifting stopped whose case a gaps
// line marks or has files, opens its case too, which ran nothing: it
// shows the variant's input, the gaps line, and the files an earlier run
// left beside it, an inputs file among them, each of which the run fails,
// but for the product of a file lift where lifting stopped, which it keeps
// where a gaps line marks the case. Selecting a variant's name shows its
// input; an input's name, its archive, its corpus and its variants, with
// each perturbation's description and what it gives and keeps; a test's
// name, what its registry declares of it: its description, its owner, a
// lift's users and the type it makes, the type it consumes, its paths,
// its probe and the reasons it gave, a suite's classifier, the tests whose
// input a lift makes, its variants, its outputs, and a file
// lift's product; and the page's problems, what the loader found that it
// can't show as it is.
//
// With -base, the page starts from what changed. A hypercase changed where
// one of its variants did, and each variant's change has kinds and a mark.
// Its kinds are first the rank report gives its case: its outcome changed,
// it appeared, it disappeared, its files' bytes changed, or its inputs file
// alone changed; then what report ranks no case on: its gaps line was
// added, removed or reworded, a perturbation's declined section changed, or its standing
// changed where no case records it, as a perturbation's that is added or
// removed where it makes no variant, a perturbation that made no variant at
// either revision counting as unchanged where either couldn't record
// whether it declined the base, and one in a hypercase only one revision
// has, of an input the other doesn't have or under a test the other doesn't
// have or doesn't reach the input from, as no change. Its mark is failed
// where the run fails its case at -rev, or in the working tree without
// it, frozen where a known gap opened or moved, or a gaps line was
// removed, and passed otherwise. Each kind is a glyph and each mark a
// dot, and a hypercase shows its most significant variant's mark and how
// many of its variants have each kind. The matrix keeps only the inputs and
// the tests with a hypercase that changed, and those only one revision has,
// and within an input, its variants that changed; each comes in order of
// its most significant change, by mark, failed, frozen, then passed, then by
// kind, in the order above, ties in the matrix's order, and an input or a
// test only one revision has with no change after those with one. The
// inputs at both revisions with no change fold into one row, the tests with
// none into one fold after the tests that changed, and an input's variants
// with none, those only -base has among them, into one row below the ones
// that changed, each closed until its handle opens it, and in a row it
// shows, what didn't change reads muted. Each fold counts apart, as
// unreached, what the change doesn't reach, and the rest as unchanged: a
// test reaches an input at a revision where their hypercase is reached, and
// an input is unreached where no test with a change reaches it at either
// revision, a test where it reaches no input with a change at either
// revision, and a variant where no test with a change reaches its input at
// a revision that has the variant; where no hypercase changed, nothing is
// unreached. What only one revision has is marked: an input, a test or a
// variant only -base has, and an input or a test -base doesn't have. A
// hypercase only -base reaches stays where it was. A changed case shows
// each file that changed as its diff from -base, with the input lines it
// comes from, or that only its inputs file changed, and its other files
// closed. The page's header counts the hypercases that changed by mark and
// the variants that changed by kind, each once, says what folds, and opens
// the corpus checks whose findings changed, the cases report ranks that are
// in no hypercase, and what the loader found at -base.
//
// The lists the switch shows are of what a person has to do about the
// revision, or, with -base, about the change, each list only where it has
// an item, in this order. With -base, first come the cases to approve:
// those that changed, but those a list after it takes, grouped by their
// most significant kind, those that appeared first, then those whose
// outcome, files' bytes or inputs file alone changed, those that
// disappeared, and those whose gaps line, declined section or standing
// changed, a perturbation's change where it made no variant at either
// revision showing once, with the tests it changed under. Then, with
// -base, the cases report ranks that are in no hypercase, each with its
// files, which open no case, and the corpus checks whose findings changed.
// Then, at -rev, or in
// the working tree without it, the cases the run fails that no gaps line
// marks, grouped by their outcome's state; the gaps lines that mark a case
// whose test passed, each a gap that is closed; the gaps lines that mark a
// case that ran nothing, which the run refuses, each with where it is; the
// cases with no outcome under a test their corpus reaches, then the
// perturbations whose variant is missing, each taking every change of its
// variant; what the loader found, but those gaps lines; and last, the known gaps no list before takes, grouped by
// the issue each gaps line first links, in the order of the links' text,
// numbers by value. A case is in one list at most. Each item is one line
// of its state, with its prose behind a disclosure, and selecting one
// opens its case with the rail's handles at its test's immediate input,
// the stage just before its test's first on its first path, and at its
// output: its test's stage that holds the first of its files that changed
// since -base, or else its test's last. While the page shows the lists,
// the modal of a case of theirs has two buttons in its corner, the cases
// before and after it in the lists, which the up and down arrow keys
// outside the panes press too.
//
// With -json, view writes the model instead, the page's whole input but
// the files' highlighting, which the page derives from the model's
// sections, for a tool to read.
//
// view's -root names the corpus root as report's does, at each revision
// view reads. view exits 0 when it writes the page or the model, 2 for a
// usage error: an unknown flag or an argument; and 1, with the cause on
// stderr, when it can't build the model: when it runs outside a git
// repository, -rev or -base names no commit, no registry records the corpus
// root at -rev, or in the working tree without -rev, a registry is of a
// format this hypercase doesn't read, or a file it reads can't be read or
// parsed, as an archive whose outcome file has no outcome can't.
package main

import (
	"errors"
	"flag"
	"fmt"
	"io"
	"net/url"
	"os"
	"strings"

	"github.com/sdboyer/hypercase/internal/report"
	"github.com/sdboyer/hypercase/internal/view/page"
)

func main() {
	// The view's highlighting matches with no time limit, so its page
	// doesn't depend on how fast the machine is.
	page.NoMatchTimeouts()
	os.Exit(run(".", nil, os.Args[1:], os.Stdout, os.Stderr))
}

const (
	reportUsage = `hypercase report [-root dir] [-text | -format markdown [-view-url url] [-max-bytes n]] <a> <b>`
	stripUsage  = `hypercase strip [-root dir] [-test name] [-perturbation name] [-frozen]`
	viewUsage   = `hypercase view [-root dir] [-base rev] [-rev rev] [-json]`
	usage       = "usage: " + reportUsage + "\n       " + stripUsage + "\n       " + viewUsage
)

// run runs the command in dir, with git's environment env, or this
// process's when env is nil, and returns its exit code: 2 for a usage
// error, 1 for a failure.
func run(dir string, env []string, args []string, stdout, stderr io.Writer) int {
	if len(args) == 0 {
		fmt.Fprintln(stderr, usage)
		return 2
	}
	switch args[0] {
	case "report":
		return runReport(dir, env, args[1:], stdout, stderr)
	case "strip":
		return runStrip(dir, args[1:], stdout, stderr)
	case "view":
		return runView(dir, env, args[1:], stdout, stderr)
	}
	fmt.Fprintf(stderr, "hypercase: no command %q\n%s\n", args[0], usage)
	return 2
}

func runReport(dir string, env []string, args []string, stdout, stderr io.Writer) int {
	fs := flag.NewFlagSet("report", flag.ContinueOnError)
	fs.SetOutput(stderr)
	fs.Usage = func() {
		fmt.Fprintln(stderr, "usage: "+reportUsage)
		fs.PrintDefaults()
	}
	root := fs.String("root", "", "the corpus root, relative to the current directory")
	text := fs.Bool("text", false, "write the ranked changes as plain text instead of the page")
	format := fs.String("format", "html", "the report's format: html, or markdown, for a comment on a pull or merge request")
	viewURL := fs.String("view-url", "", "with -format markdown, the address of a page of hypercase view of the same change, which the report links to")
	maxBytes := fs.Int("max-bytes", report.DefaultMaxBytes, "with -format markdown, the report's length in bytes, past which its details stop")
	if err := fs.Parse(args); err != nil {
		if errors.Is(err, flag.ErrHelp) {
			return 0
		}
		return 2
	}
	set := map[string]bool{}
	fs.Visit(func(f *flag.Flag) { set[f.Name] = true })
	usageErr := func(msg string) int {
		fmt.Fprintf(stderr, "hypercase report: %s\nusage: %s\n", msg, reportUsage)
		return 2
	}
	switch {
	case *format != "html" && *format != "markdown":
		return usageErr(fmt.Sprintf("-format is html or markdown, not %q.", *format))
	case *text && set["format"]:
		return usageErr("-text and -format each choose the format; give one.")
	case *format != "markdown" && (set["view-url"] || set["max-bytes"]):
		return usageErr("-view-url and -max-bytes shape the Markdown report, and are given only with -format markdown.")
	case *maxBytes <= 0:
		return usageErr(fmt.Sprintf("-max-bytes is a number of bytes above 0, not %d.", *maxBytes))
	case set["view-url"] && !absoluteURL(*viewURL):
		return usageErr(fmt.Sprintf("-view-url %q is not an absolute http or https URL.", *viewURL))
	}
	if fs.NArg() != 2 {
		fmt.Fprintf(stderr, "hypercase report takes two revisions, and was given %d.\nusage: %s\n", fs.NArg(), reportUsage)
		return 2
	}
	r, err := report.Build(report.Options{Dir: dir, Env: env, Root: *root, A: fs.Arg(0), B: fs.Arg(1)})
	if err != nil {
		fmt.Fprintf(stderr, "hypercase report: %v\n", err)
		return 1
	}
	switch {
	case *text:
		err = r.WriteText(stdout)
	case *format == "markdown":
		err = r.WriteMarkdown(stdout, report.MarkdownOptions{ViewURL: *viewURL, MaxBytes: *maxBytes})
	default:
		err = r.WriteHTML(stdout)
	}
	if err != nil {
		fmt.Fprintf(stderr, "hypercase report: writing the report: %v\n", err)
		return 1
	}
	return 0
}

// absoluteURL reports whether s is an absolute http or https URL, with a
// host, and no space or control character.
func absoluteURL(s string) bool {
	u, err := url.Parse(s)
	return err == nil && (u.Scheme == "http" || u.Scheme == "https") && u.Host != "" &&
		!strings.ContainsFunc(s, func(r rune) bool { return r <= ' ' || r == 0x7f })
}

func runView(dir string, env []string, args []string, stdout, stderr io.Writer) int {
	fs := flag.NewFlagSet("view", flag.ContinueOnError)
	fs.SetOutput(stderr)
	fs.Usage = func() {
		fmt.Fprintln(stderr, "usage: "+viewUsage)
		fs.PrintDefaults()
	}
	root := fs.String("root", "", "the corpus root, relative to the current directory")
	base := fs.String("base", "", "the revision the page shows what changed since; without it, the page shows one revision as it is")
	rev := fs.String("rev", "", "the revision to compare with -base, or to show, instead of the working tree")
	asJSON := fs.Bool("json", false, "write the page's model as JSON instead of the page")
	if err := fs.Parse(args); err != nil {
		if errors.Is(err, flag.ErrHelp) {
			return 0
		}
		return 2
	}
	if fs.NArg() != 0 {
		fmt.Fprintf(stderr, "hypercase view takes no arguments, and was given %d; name the revision to compare with -base, or the one to show with -rev.\nusage: %s\n", fs.NArg(), viewUsage)
		return 2
	}
	m, err := report.BuildView(report.ViewOptions{Dir: dir, Env: env, Root: *root, Rev: *rev, Base: *base})
	if err != nil {
		fmt.Fprintf(stderr, "hypercase view: %v\n", err)
		return 1
	}
	if *asJSON {
		_, err = stdout.Write(m.JSON())
	} else {
		err = page.Write(stdout, m)
	}
	if err != nil {
		fmt.Fprintf(stderr, "hypercase view: writing the view: %v\n", err)
		return 1
	}
	return 0
}
