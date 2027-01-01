package report

import (
	"fmt"
	"html"
	"io"
	"strings"

	"github.com/sdboyer/hypercase/archive"
)

// DefaultMaxBytes is the length a Markdown report is capped at unless
// asked otherwise. A GitHub comment holds 65536 characters, and a
// character is at least one byte, so the cap fits one, with room for
// lines the caller adds, such as a marker to find the comment by.
const DefaultMaxBytes = 60000

// MarkdownOptions are what a Markdown report is asked for.
type MarkdownOptions struct {
	// ViewURL is the address of a page of hypercase view of the same
	// change, or "". Where it is given, the report is its head alone,
	// which links to it, since the view shows the details.
	ViewURL string
	// MaxBytes caps the length of a report with no ViewURL, in bytes.
	// A report with a ViewURL has no details to cut, and is not capped.
	MaxBytes int
}

// WriteMarkdown writes the report as Markdown, for a comment on a pull or
// merge request. It opens with the state, on one line: how many hypercases the
// run fails at B, how many of the hypercases at A changed, then, where there
// are any, how many hypercases appeared, how many known gaps the change
// closed, how many perturbations' variants' own gaps changed, how many
// corpus checks' findings changed, how many problems the report found at
// B, and how many at A, named.
// Where the report read nothing at A (Report.Unread), the state says it
// shows no change, in place of how many hypercases changed, and the next line
// says why. The link to opts.ViewURL follows, where it is given, then the
// revisions and the corpus root. These lines are the report's head.
// Where opts.ViewURL is given, the report is its head alone, since the
// view shows the details, and opts.MaxBytes is not read.
// Otherwise the details come next, each section folded in a details element:
// the hypercases the run fails at B, each with its outcome and the gap that marks
// it, labelled a closed gap where its test passed; the known gaps closed, each
// with its hypercase and its gap at A, both lists naming the base's variant/* line
// where it marks the hypercase; the variants whose own gap changed, each with how it
// changed, labelled a known, a closed or an unrecorded gap, and its text, at B,
// or at A for a gap removed; the corpus checks whose findings changed, each
// with its findings only at A, marked -, then those only at B, marked +; the
// problems at B, then those at A; the ranked changes to the hypercases at A, under a
// heading for each rank, each hypercase a list item with its outcomes, and under it
// its flaws, its gap at the revision its change is read at, labelled a closed
// gap where its test passed there and a misplaced gap where the hypercase ran
// nothing there, and named the base's variant/* line where that line marks it,
// the known gap it closed, named so too, each of its files that changed, by
// path, with how it changed and how many lines it adds and removes, or that it
// is partly unaligned, and whether its reverse map changed too, or that its
// reverse map alone changed, and how its inputs file changed; and last, the
// hypercases that appeared, a line for each input naming the tests of its hypercases that
// no gap marks, each with its outcome's state where that isn't passed, and a
// line for each hypercase a gap marks, with its outcome and its gap, labelled and
// named as a change's. It shows no line of a hypercase's files or of their reverse
// maps, since the change commits them, and leaves out the flaws and the files
// of the hypercases that appeared, the input lines each file comes from, the
// matrices and the descriptions, which the HTML page shows.
//
// Where the whole report is longer than opts.MaxBytes, the details stop
// before the first entry that doesn't fit, an entry being a hypercase, an
// input's hypercases that appeared, a problem, a check's findings, a known gap
// or a variant's gap, and a line says so, and that hypercase report writes
// the whole report as an HTML page. WriteMarkdown fails, writing nothing,
// where the state and that line alone are longer than the cap.
func (r *Report) WriteMarkdown(w io.Writer, opts MarkdownOptions) error {
	head := r.mdHead(opts.ViewURL)
	if opts.ViewURL != "" {
		_, err := io.WriteString(w, mdEnd(head))
		return err
	}
	sections := r.mdSections()
	var full strings.Builder
	full.WriteString(head)
	for _, s := range sections {
		full.WriteString(s.open())
		for _, e := range s.entries {
			full.WriteString(e)
		}
		full.WriteString(mdClose(s.entries[len(s.entries)-1]))
	}
	if whole := mdEnd(full.String()); len(whole) <= opts.MaxBytes {
		_, err := io.WriteString(w, whole)
		return err
	}
	note := fmt.Sprintf("The details stop here, to keep this comment within %d bytes. `hypercase report` writes the whole report as an HTML page.\n", opts.MaxBytes)
	if len(head)+len(note) > opts.MaxBytes {
		return fmt.Errorf("the state and the line that says where the details stop take %d bytes, more than the %d the report is capped at", len(head)+len(note), opts.MaxBytes)
	}
	var b strings.Builder
	b.WriteString(head)
	for _, s := range sections {
		for i, e := range s.entries {
			need := len(e) + len(mdClose(e)) + len(note)
			if i == 0 {
				need += len(s.open())
			}
			if b.Len()+need > opts.MaxBytes {
				if i > 0 {
					b.WriteString(mdClose(s.entries[i-1]))
				}
				b.WriteString(note)
				_, err := io.WriteString(w, mdEnd(b.String()))
				return err
			}
			if i == 0 {
				b.WriteString(s.open())
			}
			b.WriteString(e)
		}
		b.WriteString(mdClose(s.entries[len(s.entries)-1]))
	}
	// The whole report is longer than the cap, so some entry doesn't fit,
	// with the note, and the loop returns before it gets here.
	panic("unreachable")
}

// mdEnd returns a report ending in one newline.
func mdEnd(s string) string {
	return strings.TrimRight(s, "\n") + "\n"
}

// An mdSection is a section of a Markdown report's details: its summary,
// as HTML, and its entries, each Markdown that stands alone.
type mdSection struct {
	summary string
	entries []string
}

func (s mdSection) open() string {
	return "<details><summary>" + s.summary + "</summary>\n\n"
}

// mdClose returns what closes a section after its entry e: a blank line,
// where e doesn't end with one, so that Markdown ends there, and the
// section's end tag.
func mdClose(e string) string {
	if strings.HasSuffix(e, "\n\n") {
		return "</details>\n\n"
	}
	return "\n</details>\n\n"
}

// mdHead returns the report's head: its title, its state, the line that
// says why it shows no change, where it says so, the link to the view,
// where there is one, and the revisions.
func (r *Report) mdHead(viewURL string) string {
	var b strings.Builder
	b.WriteString("### hypercase report\n\n")
	var parts []string
	for i, c := range r.mdCounts() {
		if c.n == 0 && !c.always {
			continue
		}
		part := c.String()
		if i == 0 && c.n > 0 {
			part = "**" + part + "**"
		}
		parts = append(parts, part)
	}
	b.WriteString(strings.Join(parts, " · ") + "\n\n")
	if r.Unread != "" {
		b.WriteString(mdEscape(r.Unread) + "\n\n")
	}
	if viewURL != "" {
		b.WriteString("[The view of this change](" + mdURL(viewURL) + ")\n\n")
	}
	b.WriteString("From " + mdRev(r.A) + " to " + mdRev(r.B) + ", over the corpus root " + mdCode(r.Root) + ".\n\n")
	return b.String()
}

// An mdCount is a count the state gives, with its noun phrase for one and
// for more or none, and whether the state gives it when it is none; or
// what the state gives in a count's place, where phrase isn't "".
type mdCount struct {
	n         int
	one, many string
	always    bool
	phrase    string
}

// String returns the count with its noun phrase.
func (c mdCount) String() string {
	if c.phrase != "" {
		return c.phrase
	}
	if c.n == 1 {
		return fmt.Sprintf("%d %s", c.n, c.one)
	}
	return fmt.Sprintf("%d %s", c.n, c.many)
}

// mdCounts returns the counts the state gives, in its order. The first
// is the hypercases the run fails, which the state marks where there are any.
// The hypercases changed are those that existed at A; those that appeared are
// counted apart.
// The problems at A are named for their revision, since they are not the
// state the change leaves. Where the report read nothing at A, the state
// says it shows no change, in place of how many hypercases changed.
func (r *Report) mdCounts() []mdCount {
	atA := " at " + mdRev(r.A)
	existing, appeared := r.split()
	changed := mdCount{n: len(existing), one: "hypercase changed", many: "hypercases changed", always: true}
	if r.Unread != "" {
		changed.phrase = "no change shown"
	}
	return []mdCount{
		{n: len(r.failing()), one: "hypercase fails", many: "hypercases fail", always: true},
		changed,
		{n: len(appeared), one: "hypercase appeared", many: "hypercases appeared"},
		{n: len(r.closed()), one: "known gap closed", many: "known gaps closed"},
		{n: len(r.VariantGaps), one: "variant's gap changed", many: "variants' gaps changed"},
		{n: len(r.Findings), one: "corpus check's findings changed", many: "corpus checks' findings changed"},
		{n: len(r.problemsAt(true)), one: "problem", many: "problems"},
		{n: len(r.problemsAt(false)), one: "problem" + atA, many: "problems" + atA},
	}
}

// problemsAt returns the problems the report found at B, or at A.
func (r *Report) problemsAt(b bool) []Problem {
	var out []Problem
	for _, p := range r.Problems {
		if p.FromA != b {
			out = append(out, p)
		}
	}
	return out
}

// A failure is a hypercase the run fails at B, with its input.
type failure struct {
	input string
	Hypercase
}

// failing returns the hypercases the run fails at B, in the matrices' order.
func (r *Report) failing() []failure {
	var out []failure
	for _, m := range r.Matrices {
		for _, row := range m.Rows {
			for _, c := range row.Hypercases {
				if c.Fails {
					out = append(out, failure{input: row.Input, Hypercase: c})
				}
			}
		}
	}
	return out
}

// split returns the changes to hypercases that existed at A, in rank order,
// and the hypercases that appeared, in the inputs' order.
func (r *Report) split() (existing, appeared []Change) {
	for _, ch := range r.Changes {
		if ch.Rank == Appeared {
			appeared = append(appeared, ch)
		} else {
			existing = append(existing, ch)
		}
	}
	return existing, appeared
}

// closed returns the changes that closed a known gap, in rank order.
func (r *Report) closed() []Change {
	var out []Change
	for _, ch := range r.Changes {
		if ch.Closed != nil {
			out = append(out, ch)
		}
	}
	return out
}

// mdSections returns the details' sections that have entries, in order.
func (r *Report) mdSections() []mdSection {
	var out []mdSection
	add := func(s mdSection) {
		if len(s.entries) > 0 {
			out = append(out, s)
		}
	}
	counts := r.mdCounts()
	summary := func(i int) string { return counts[i].String() }

	fails := mdSection{summary: summary(0) + " at " + htmlRev(r.B)}
	for _, f := range r.failing() {
		e := "- " + mdCode(f.input) + " " + mdCode(f.Test) + ": " + mdCode(f.Outcome)
		shared := ""
		if f.Shared {
			shared = " (the base's `variant/*` line)"
		}
		switch {
		case f.Closed:
			e += ", closed gap" + shared + ": " + mdText(f.Gap)
		case f.Gap != nil:
			e += ", known gap" + shared + ": " + mdText(f.Gap)
		}
		fails.entries = append(fails.entries, e+"\n")
	}
	add(fails)

	closed := mdSection{summary: summary(3)}
	for _, ch := range r.closed() {
		e := "- " + mdCode(ch.Input) + " " + mdCode(ch.Test) + ": "
		if ch.ClosedShared {
			e += "the base's `variant/*` line: "
		}
		closed.entries = append(closed.entries, e+mdText(ch.Closed)+"\n")
	}
	add(closed)

	variantGaps := mdSection{summary: summary(4)}
	for _, ch := range r.VariantGaps {
		variantGaps.entries = append(variantGaps.entries, "- "+mdCode(ch.Input)+": "+ch.Words()+": "+mdText(ch.Gap().Text)+"\n")
	}
	add(variantGaps)

	findings := mdSection{summary: summary(5)}
	for _, fc := range r.Findings {
		e := mdCode(fc.Package) + " " + mdCode(fc.Check)
		if fc.Description != nil {
			e += ": " + mdText(fc.Description)
		}
		var lines []string
		for _, f := range fc.Disappeared {
			lines = append(lines, "- "+f)
		}
		for _, f := range fc.Appeared {
			lines = append(lines, "+ "+f)
		}
		findings.entries = append(findings.entries, e+"\n\n"+mdBlock(lines)+"\n")
	}
	add(findings)

	for _, at := range []struct {
		b   bool
		rev Rev
	}{{true, r.B}, {false, r.A}} {
		ps := r.problemsAt(at.b)
		problems := mdSection{summary: mdCount{n: len(ps), one: "problem", many: "problems"}.String() + " at " + htmlRev(at.rev)}
		for _, p := range ps {
			e := "- "
			if p.Where != "" {
				e += mdCode(p.Where) + ": "
			}
			problems.entries = append(problems.entries, e+mdEscape(p.Msg)+"\n")
		}
		add(problems)
	}

	existing, appeared := r.split()
	var ranks []string
	for _, g := range groups(existing) {
		ranks = append(ranks, fmt.Sprintf("%d %s", len(g.Changes), g.Rank))
	}
	changes := mdSection{summary: summary(1)}
	if len(ranks) > 0 {
		changes.summary += ": " + html.EscapeString(strings.Join(ranks, ", "))
	}
	for gi, g := range groups(existing) {
		for i, ch := range g.Changes {
			var e string
			if i == 0 {
				// A blank line ends the list of the rank before.
				if gi > 0 {
					e = "\n"
				}
				e += fmt.Sprintf("**%s: %d**\n\n", g.Rank, len(g.Changes))
			}
			changes.entries = append(changes.entries, e+mdChange(ch))
		}
	}
	add(changes)

	news := mdSection{summary: summary(2)}
	for i := 0; i < len(appeared); {
		j := i + 1
		for j < len(appeared) && appeared[j].Input == appeared[i].Input {
			j++
		}
		news.entries = append(news.entries, mdAppeared(appeared[i:j]))
		i = j
	}
	add(news)
	return out
}

// mdAppeared returns the hypercases of one input that appeared as an entry: a
// line naming the input and the tests of its hypercases that no gap
// marks, where there are any, each with its outcome's state where that
// isn't passed, then a line for each hypercase a gap marks, with its
// outcome and its gap, labelled as a change labels it. It leaves out the
// hypercases' flaws and files, which the change commits.
func mdAppeared(chs []Change) string {
	var b strings.Builder
	var tests []string
	for _, ch := range chs {
		if ch.Gap == nil {
			test := mdCode(ch.Test)
			if state := stateOf(ch.After); state != archive.Passed {
				test += " (" + state + ")"
			}
			tests = append(tests, test)
		}
	}
	if len(tests) > 0 {
		b.WriteString("- " + mdCode(chs[0].Input) + ": " + strings.Join(tests, ", ") + "\n")
	}
	for _, ch := range chs {
		if ch.Gap == nil {
			continue
		}
		label := "known gap"
		switch {
		case ch.GapMisplaced:
			label = "misplaced gap"
		case ch.GapClosed:
			label = "closed gap"
		}
		if ch.GapShared {
			label += " (the base's `variant/*` line)"
		}
		b.WriteString("- " + mdCode(ch.Input) + " " + mdCode(ch.Test) + ": " + mdCode(ch.After) + ", " + label + ": " + mdText(ch.Gap) + "\n")
	}
	return b.String()
}

// mdChange returns a change as an entry: a list item naming its hypercase and
// its outcomes, with an item under it for each of its flaws, its gap,
// the known gap it closed, each of its files that changed, with
// how it changed, how many lines it adds and removes and whether its
// reverse map changed too, and how its inputs file changed. It shows no file's lines, nor what changed in a
// file's reverse map, since each is a file the change commits, and the
// page and the view show them.
func mdChange(ch Change) string {
	var b strings.Builder
	b.WriteString("- " + mdCode(ch.Input) + " " + mdCode(ch.Test) + ":")
	for i, o := range ch.Outcomes() {
		if i > 0 {
			b.WriteString(" to")
		}
		b.WriteString(" " + mdCode(o))
	}
	b.WriteString("\n")
	item := func(s string) { b.WriteString("  - " + s + "\n") }
	if len(ch.Flaws) > 0 {
		var flaws []string
		for _, f := range ch.Flaws {
			s := mdCode(f.Name)
			if f.How != "" {
				s += " (" + f.How + ")"
			}
			flaws = append(flaws, s)
		}
		item("Flaws: " + strings.Join(flaws, ", "))
	}
	shared := ""
	if ch.GapShared {
		shared = " (the base's `variant/*` line)"
	}
	switch {
	case ch.GapMisplaced:
		item("Misplaced gap" + shared + ": " + mdText(ch.Gap))
	case ch.GapClosed:
		item("Closed gap" + shared + ": " + mdText(ch.Gap))
	case ch.Gap != nil:
		item("Known gap" + shared + ": " + mdText(ch.Gap))
	}
	if ch.Closed != nil {
		closedShared := ""
		if ch.ClosedShared {
			closedShared = " (the base's `variant/*` line)"
		}
		item("Known gap closed" + closedShared + ": " + mdText(ch.Closed))
	}
	for _, f := range ch.Files {
		if f.How == RangesOnly {
			item(mdCode(f.Path) + ": its reverse map changed")
			continue
		}
		line := fmt.Sprintf("%s %s, +%d -%d", mdCode(f.Path), f.How, f.Added, f.Removed)
		if f.Unaligned {
			line = mdCode(f.Path) + " " + f.How + ", partly unaligned"
		}
		if len(f.Ranges) > 0 {
			line += ", and its reverse map changed"
		}
		item(line)
	}
	switch ch.Inputs {
	case "added", "removed":
		item("Its inputs file was " + ch.Inputs)
	case "changed":
		item("Its inputs file changed")
	}
	return b.String()
}

// mdBlock returns lines as a fenced code block that diff highlighting
// colors, its fence longer than any run of backticks in them, so that no
// line ends it.
func mdBlock(lines []string) string {
	fence := strings.Repeat("`", max(3, longestRun(strings.Join(lines, "\n"), '`')+1))
	return fence + "diff\n" + strings.Join(lines, "\n") + "\n" + fence + "\n"
}

// longestRun returns the length of the longest run of c in s.
func longestRun(s string, c byte) int {
	longest, run := 0, 0
	for i := 0; i < len(s); i++ {
		if s[i] == c {
			run++
			longest = max(longest, run)
		} else {
			run = 0
		}
	}
	return longest
}

// mdCode returns s as a Markdown code span, on one line.
func mdCode(s string) string {
	s = oneLine(s)
	run := longestRun(s, '`')
	fence := strings.Repeat("`", run+1)
	if run > 0 || strings.HasPrefix(s, " ") || strings.HasSuffix(s, " ") {
		return fence + " " + s + " " + fence
	}
	return fence + s + fence
}

// mdEscape returns s as Markdown text that reads as s, on one line: each
// ASCII punctuation character is escaped, so none starts Markdown's
// markup, an HTML tag or entity, or math.
func mdEscape(s string) string {
	var b strings.Builder
	for _, r := range oneLine(s) {
		if r < 0x80 && strings.ContainsRune("!\"#$%&'()*+,-./:;<=>?@[\\]^_`{|}~", r) {
			b.WriteByte('\\')
		}
		b.WriteRune(r)
	}
	return b.String()
}

// mdText returns text as Markdown, each linked segment a link.
func mdText(t Text) string {
	var b strings.Builder
	for _, s := range t {
		if s.URL == "" {
			b.WriteString(mdEscape(s.Text))
			continue
		}
		b.WriteString("[" + mdEscape(s.Text) + "](" + mdURL(s.URL) + ")")
	}
	return b.String()
}

// mdURL returns a link's destination, in angle brackets, with each byte
// that can't stand there, or that would read as something else, percent
// encoded.
func mdURL(u string) string {
	var b strings.Builder
	b.WriteByte('<')
	for i := 0; i < len(u); i++ {
		c := u[i]
		if c <= ' ' || c == 0x7f || c == '<' || c == '>' || c == '\\' {
			fmt.Fprintf(&b, "%%%02X", c)
			continue
		}
		b.WriteByte(c)
	}
	b.WriteByte('>')
	return b.String()
}

// oneLine returns s with each line break a space.
func oneLine(s string) string {
	return strings.NewReplacer("\r\n", " ", "\n", " ", "\r", " ").Replace(s)
}

// htmlCode returns s as HTML code, for a summary, which Markdown doesn't
// reach.
func htmlCode(s string) string {
	return "<code>" + html.EscapeString(oneLine(s)) + "</code>"
}

// mdRev and htmlRev return a revision as the report names it: by its
// name, then its commit, short, or by its commit alone where its name is
// the commit's hash.
func mdRev(r Rev) string {
	if r.Name == r.Commit {
		return mdCode(short(r.Commit))
	}
	return mdCode(r.Name) + " (" + mdCode(short(r.Commit)) + ")"
}

func htmlRev(r Rev) string {
	if r.Name == r.Commit {
		return htmlCode(short(r.Commit))
	}
	return htmlCode(r.Name) + " (" + htmlCode(short(r.Commit)) + ")"
}
