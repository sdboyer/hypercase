// Ported from github.com/sdboyer/hypercase/internal/report/markdown.go (95db1046).
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

// The report is bytes, as Go's strings are: an archive's text needn't be
// UTF-8, and a code span, a code block, a link's destination and a
// summary's HTML keep each byte as it is. Prose reads its text as Go's
// range over a string does, each byte that starts no valid character
// U+FFFD, and writes that, as Go's WriteRune does.

use std::io::{self, Write};

use super::html::{groups, short, state_of};
use super::{Change, FindingsChange, Hypercase, Problem, RANGES_ONLY, Rank, Report, Rev, Text};
use crate::archive::PASSED;
use crate::internal::utf8;

#[cfg(test)]
mod markdown_test;

/// The length a Markdown report is capped at unless asked otherwise. A
/// GitHub comment takes at most 65536 characters, and a character is at
/// least one byte, so the cap fits one, with room for lines the caller
/// adds, such as a marker to find the comment by. Go: DefaultMaxBytes.
pub const DEFAULT_MAX_BYTES: i64 = 60000;

/// What a Markdown report is asked for.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct MarkdownOptions {
    /// The address of a page of hypercase view of the same change, or
    /// empty. Where it is given, the report is its head alone, which links
    /// to it, since the view shows the details.
    pub view_url: String,
    /// The cap on the length of a report with no `view_url`, in bytes. A
    /// report with a `view_url` has no details to cut, and is not capped.
    /// Go's is an int, as this is.
    pub max_bytes: i64,
}

impl Report {
    /// Writes the report as Markdown, for a comment on a pull or merge request.
    /// It opens with the state, on one line: how many hypercases the run fails at B,
    /// how many of the hypercases at A changed, then, where there are any, how many
    /// hypercases appeared, how many known gaps the change closed, how many
    /// perturbations' variants' own gaps changed, how many corpus checks'
    /// findings changed, how many problems the report found at B, and how many
    /// at A, named. Where the report read nothing at A ([`Report::unread`]),
    /// the state says it shows no change, in place of how many hypercases changed,
    /// and the next line says why. The link to `opts.view_url` follows, where
    /// it is given, then the revisions and the corpus root. These lines are the
    /// report's head. Where `opts.view_url` is given, the report is its head
    /// alone, since the view shows the details, and `opts.max_bytes` is not
    /// read.
    ///
    /// Otherwise the details come next, each section folded in a details
    /// element: the hypercases the run fails at B, each with its outcome and the gap
    /// that marks it, labelled a closed gap where its test passed; the known
    /// gaps closed, each with its hypercase and its gap at A, both lists naming the
    /// base's `variant/*` line where it marks the hypercase; the variants whose own
    /// gap changed, each with how it changed, labelled a known, a closed or an
    /// unrecorded gap, and its text, at B, or at A for a gap removed; the
    /// corpus checks whose findings changed, each with its findings only at A,
    /// marked `-`, then those only at B, marked `+`; the problems at B, then
    /// those at A; the ranked changes to the hypercases at A, under a heading for
    /// each rank, each hypercase a list item with its outcomes, and under it its
    /// flaws, its gap at the revision its change is read at, labelled a closed
    /// gap where its test passed there and a misplaced gap where the hypercase ran
    /// nothing there, and named the base's `variant/*` line where that line
    /// marks it, the known gap it closed, named so too, each of its files that
    /// changed, by path, with how it changed and how many lines it adds and
    /// removes, or that it is partly unaligned, and whether its reverse map
    /// changed too, or that its reverse map alone changed, and how its inputs
    /// file changed; and last, the hypercases that appeared, a line for each input
    /// naming the tests of its hypercases that no gap marks, each with its outcome's
    /// state where that isn't passed, and a line for each hypercase a gap marks,
    /// with its outcome and its gap, labelled and named as a change's. It shows
    /// no line of a hypercase's files or of their reverse maps, since the change
    /// commits them, and leaves out the flaws and the files of the hypercases that
    /// appeared, the input lines each file comes from, the matrices and the
    /// descriptions, which the HTML page shows.
    ///
    /// Where the whole report is longer than `opts.max_bytes`, the details stop
    /// before the first entry that doesn't fit, an entry being a hypercase, an
    /// input's hypercases that appeared, a problem, a check's findings, a known gap
    /// or a variant's gap, and a line says so, and that `hypercase report`
    /// writes the whole report as an HTML page. It fails, writing nothing,
    /// where the state and that line alone are longer than the cap, with an
    /// error of [`io::ErrorKind::Other`] that says so. The report is written in
    /// one write, and a writer's error is returned as it is.
    pub fn write_markdown(&self, w: &mut dyn Write, opts: &MarkdownOptions) -> io::Result<()> {
        let head = self.md_head(&opts.view_url);
        if !opts.view_url.is_empty() {
            return w.write_all(&md_end(&head));
        }
        let sections = self.md_sections();
        let mut full = head.clone();
        for s in &sections {
            full.extend(s.open());
            for e in &s.entries {
                full.extend_from_slice(e);
            }
            full.extend_from_slice(md_close(last(&s.entries)));
        }
        let whole = md_end(&full);
        if fits(whole.len(), opts.max_bytes) {
            return w.write_all(&whole);
        }
        let note = format!(
            "The details stop here, to keep this comment within {} bytes. `hypercase report` writes the whole report as an HTML page.\n",
            opts.max_bytes
        )
        .into_bytes();
        if !fits(head.len() + note.len(), opts.max_bytes) {
            return Err(io::Error::other(format!(
                "the state and the line that says where the details stop take {} bytes, more than the {} the report is capped at",
                head.len() + note.len(),
                opts.max_bytes
            )));
        }
        let mut b = head;
        for s in &sections {
            for (i, e) in s.entries.iter().enumerate() {
                let mut need = e.len() + md_close(e).len() + note.len();
                if i == 0 {
                    need += s.open().len();
                }
                if !fits(b.len() + need, opts.max_bytes) {
                    if i > 0 {
                        b.extend_from_slice(md_close(&s.entries[i - 1]));
                    }
                    b.extend(note);
                    return w.write_all(&md_end(&b));
                }
                if i == 0 {
                    b.extend(s.open());
                }
                b.extend_from_slice(e);
            }
            b.extend_from_slice(md_close(last(&s.entries)));
        }
        unreachable!(
            "the whole report is longer than the cap, so some entry doesn't fit, with the note, and the loop returns before it gets here"
        )
    }

    /// The report's head: its title, its state, the line that says why it
    /// shows no change, where it says so, the link to the view, where there
    /// is one, and the revisions. Go: mdHead.
    fn md_head(&self, view_url: &str) -> Vec<u8> {
        let mut b = b"### hypercase report\n\n".to_vec();
        let mut parts: Vec<Vec<u8>> = Vec::new();
        for (i, c) in self.md_counts().iter().enumerate() {
            if c.n == 0 && !c.always {
                continue;
            }
            let mut part = c.string();
            if i == 0 && c.n > 0 {
                part = cat(&[b"**", &part, b"**"]);
            }
            parts.push(part);
        }
        b.extend(parts.join(" · ".as_bytes()));
        b.extend_from_slice(b"\n\n");
        if !self.unread.is_empty() {
            b.extend(md_escape(self.unread.as_bytes()));
            b.extend_from_slice(b"\n\n");
        }
        if !view_url.is_empty() {
            b.extend(cat(&[
                b"[The view of this change](",
                &md_url(view_url.as_bytes()),
                b")\n\n",
            ]));
        }
        b.extend(cat(&[
            b"From ",
            &md_rev(&self.a),
            b" to ",
            &md_rev(&self.b),
            b", over the corpus root ",
            &md_code(&self.root),
            b".\n\n",
        ]));
        b
    }

    /// The counts the state gives, in its order. The first is the hypercases the
    /// run fails, which the state marks where there are any. The hypercases
    /// changed are those that existed at A; those that appeared are counted
    /// apart. The problems at A are named for their revision, since they
    /// are not the state the change leaves. Where the report read nothing
    /// at A, the state says it shows no change, in place of how many hypercases
    /// changed. Go: mdCounts.
    fn md_counts(&self) -> Vec<MdCount> {
        let at_a = cat(&[b" at ", &md_rev(&self.a)]);
        let (existing, appeared) = self.split();
        let mut changed = MdCount::new(
            existing.len(),
            b"hypercase changed",
            b"hypercases changed",
            true,
        );
        if !self.unread.is_empty() {
            changed.phrase = b"no change shown".to_vec();
        }
        vec![
            MdCount::new(
                self.failing().len(),
                b"hypercase fails",
                b"hypercases fail",
                true,
            ),
            changed,
            MdCount::new(
                appeared.len(),
                b"hypercase appeared",
                b"hypercases appeared",
                false,
            ),
            MdCount::new(
                self.closed().len(),
                b"known gap closed",
                b"known gaps closed",
                false,
            ),
            MdCount::new(
                self.variant_gaps.len(),
                b"variant's gap changed",
                b"variants' gaps changed",
                false,
            ),
            MdCount::new(
                self.findings.len(),
                b"corpus check's findings changed",
                b"corpus checks' findings changed",
                false,
            ),
            MdCount::new(self.problems_at(true).len(), b"problem", b"problems", false),
            MdCount::new(
                self.problems_at(false).len(),
                &cat(&[b"problem", &at_a]),
                &cat(&[b"problems", &at_a]),
                false,
            ),
        ]
    }

    /// The problems the report found at B, or at A. Go: problemsAt.
    fn problems_at(&self, b: bool) -> Vec<&Problem> {
        self.problems.iter().filter(|p| p.from_a != b).collect()
    }

    /// The hypercases the run fails at B, each with its input, in the matrices'
    /// order. Go: failing.
    fn failing(&self) -> Vec<(&str, &Hypercase)> {
        let mut out = Vec::new();
        for m in &self.matrices {
            for row in &m.rows {
                for c in &row.hypercases {
                    if c.fails {
                        out.push((row.input.as_str(), c));
                    }
                }
            }
        }
        out
    }

    /// The changes to hypercases that existed at A, in rank order, and the hypercases
    /// that appeared, in the inputs' order. Go: split.
    fn split(&self) -> (Vec<&Change>, Vec<&Change>) {
        self.changes
            .iter()
            .partition(|ch| ch.rank != Rank::Appeared)
    }

    /// The changes that closed a known gap, in rank order. Go: closed.
    fn closed(&self) -> Vec<&Change> {
        self.changes
            .iter()
            .filter(|ch| !ch.closed.is_empty())
            .collect()
    }

    /// The details' sections that have entries, in order. Go: mdSections.
    fn md_sections(&self) -> Vec<MdSection> {
        let mut out = Vec::new();
        let mut add = |s: MdSection| {
            if !s.entries.is_empty() {
                out.push(s);
            }
        };
        let counts = self.md_counts();
        let summary = |i: usize| counts[i].string();

        let mut fails = MdSection::new(cat(&[&summary(0), b" at ", &html_rev(&self.b)]));
        for (input, f) in self.failing() {
            let mut e = cat(&[
                b"- ",
                &md_code(input.as_bytes()),
                b" ",
                &md_code(f.test.as_bytes()),
                b": ",
                &md_code(&f.outcome),
            ]);
            let shared: &[u8] = if f.shared { SHARED } else { b"" };
            if f.closed {
                e.extend(cat(&[b", closed gap", shared, b": ", &md_text(&f.gap)]));
            } else if !f.gap.is_empty() {
                e.extend(cat(&[b", known gap", shared, b": ", &md_text(&f.gap)]));
            }
            e.push(b'\n');
            fails.entries.push(e);
        }
        add(fails);

        let mut closed = MdSection::new(summary(3));
        for ch in self.closed() {
            let mut e = cat(&[
                b"- ",
                &md_code(ch.input.as_bytes()),
                b" ",
                &md_code(ch.test.as_bytes()),
                b": ",
            ]);
            if ch.closed_shared {
                e.extend_from_slice(b"the base's `variant/*` line: ");
            }
            e.extend(md_text(&ch.closed));
            e.push(b'\n');
            closed.entries.push(e);
        }
        add(closed);

        let mut variant_gaps = MdSection::new(summary(4));
        for ch in &self.variant_gaps {
            variant_gaps.entries.push(cat(&[
                b"- ",
                &md_code(ch.input.as_bytes()),
                b": ",
                ch.words().as_bytes(),
                b": ",
                &md_text(&ch.gap().text),
                b"\n",
            ]));
        }
        add(variant_gaps);

        let mut findings = MdSection::new(summary(5));
        for fc in &self.findings {
            findings.entries.push(md_findings(fc));
        }
        add(findings);

        for (b, rev) in [(true, &self.b), (false, &self.a)] {
            let ps = self.problems_at(b);
            let mut problems = MdSection::new(cat(&[
                &MdCount::new(ps.len(), b"problem", b"problems", false).string(),
                b" at ",
                &html_rev(rev),
            ]));
            for p in ps {
                let mut e = b"- ".to_vec();
                if !p.r#where.is_empty() {
                    e.extend(cat(&[&md_code(p.r#where.as_bytes()), b": "]));
                }
                e.extend(md_escape(p.msg.as_bytes()));
                e.push(b'\n');
                problems.entries.push(e);
            }
            add(problems);
        }

        let (existing, appeared) = self.split();
        let ranked = groups(existing.iter().copied());
        let ranks: Vec<String> = ranked
            .iter()
            .map(|g| format!("{} {}", g.changes.len(), g.rank))
            .collect();
        let mut changes = MdSection::new(summary(1));
        if !ranks.is_empty() {
            changes.summary.extend_from_slice(b": ");
            changes
                .summary
                .extend(escape_string(ranks.join(", ").as_bytes()));
        }
        for (gi, g) in ranked.iter().enumerate() {
            for (i, ch) in g.changes.iter().enumerate() {
                let mut e = Vec::new();
                if i == 0 {
                    // A blank line ends the list of the rank before.
                    if gi > 0 {
                        e.push(b'\n');
                    }
                    e.extend(format!("**{}: {}**\n\n", g.rank, g.changes.len()).into_bytes());
                }
                e.extend(md_change(ch));
                changes.entries.push(e);
            }
        }
        add(changes);

        let mut news = MdSection::new(summary(2));
        for chs in appeared.chunk_by(|x, y| x.input == y.input) {
            news.entries.push(md_appeared(chs));
        }
        add(news);
        out
    }
}

/// Whether a report of `len` bytes fits under the cap `max`.
fn fits(len: usize, max: i64) -> bool {
    i64::try_from(len).is_ok_and(|n| n <= max)
}

/// The pieces, one after another.
fn cat(parts: &[&[u8]]) -> Vec<u8> {
    parts.concat()
}

/// The last of a section's entries, of which it has at least one.
fn last(entries: &[Vec<u8>]) -> &[u8] {
    entries.last().expect("a section has entries")
}

/// The report, ending in one newline. Go: mdEnd.
fn md_end(s: &[u8]) -> Vec<u8> {
    let end = s.iter().rposition(|&c| c != b'\n').map_or(0, |i| i + 1);
    cat(&[&s[..end], b"\n"])
}

/// A section of a Markdown report's details: its summary, as HTML, and its
/// entries, each Markdown that stands alone. Go: mdSection.
struct MdSection {
    summary: Vec<u8>,
    entries: Vec<Vec<u8>>,
}

impl MdSection {
    fn new(summary: Vec<u8>) -> MdSection {
        MdSection {
            summary,
            entries: Vec::new(),
        }
    }

    /// What opens the section. Go: mdSection.open.
    fn open(&self) -> Vec<u8> {
        cat(&[b"<details><summary>", &self.summary, b"</summary>\n\n"])
    }
}

/// What closes a section after its entry `e`: a blank line, where `e`
/// doesn't end with one, so that Markdown ends there, and the section's end
/// tag. Go: mdClose.
fn md_close(e: &[u8]) -> &'static [u8] {
    if e.ends_with(b"\n\n") {
        b"</details>\n\n"
    } else {
        b"\n</details>\n\n"
    }
}

/// A count the state gives, with its noun phrase for one and for more or
/// none, and whether the state gives it when it is none; or what the state
/// gives in a count's place, where `phrase` isn't empty. Go: mdCount.
struct MdCount {
    n: usize,
    one: Vec<u8>,
    many: Vec<u8>,
    always: bool,
    phrase: Vec<u8>,
}

impl MdCount {
    fn new(n: usize, one: &[u8], many: &[u8], always: bool) -> MdCount {
        MdCount {
            n,
            one: one.to_vec(),
            many: many.to_vec(),
            always,
            phrase: Vec::new(),
        }
    }

    /// The count with its noun phrase. Go: mdCount.String.
    fn string(&self) -> Vec<u8> {
        if !self.phrase.is_empty() {
            return self.phrase.clone();
        }
        let noun = if self.n == 1 { &self.one } else { &self.many };
        cat(&[self.n.to_string().as_bytes(), b" ", noun])
    }
}

/// What labels a gap whose line is a `variant/*` line of the base's.
const SHARED: &[u8] = b" (the base's `variant/*` line)";

/// A check's changed findings as an entry: its package and name, its
/// description, where it has one, then its findings only at A, marked `-`,
/// then those only at B, marked `+`, as a code block. Go: the loop over
/// r.Findings in mdSections.
fn md_findings(fc: &FindingsChange) -> Vec<u8> {
    let mut e = cat(&[
        &md_code(fc.package.as_bytes()),
        b" ",
        &md_code(fc.check.as_bytes()),
    ]);
    if !fc.description.is_empty() {
        e.extend(cat(&[b": ", &md_text(&fc.description)]));
    }
    let mut lines: Vec<String> = Vec::new();
    for f in &fc.disappeared {
        lines.push(format!("- {f}"));
    }
    for f in &fc.appeared {
        lines.push(format!("+ {f}"));
    }
    cat(&[&e, b"\n\n", &md_block(&lines), b"\n"])
}

/// The hypercases of one input that appeared as an entry: a line naming the
/// input and the tests of its hypercases that no gap marks, where there are any,
/// each with its outcome's state where that isn't passed, then a line for
/// each hypercase a gap marks, with its outcome and its gap, labelled as a
/// change labels it. It leaves out the hypercases' flaws and files, which the
/// change commits. Go: mdAppeared.
fn md_appeared(chs: &[&Change]) -> Vec<u8> {
    let mut b = Vec::new();
    let mut tests: Vec<Vec<u8>> = Vec::new();
    for ch in chs {
        if ch.gap.is_empty() {
            let mut test = md_code(ch.test.as_bytes());
            let state = state_of(&ch.after);
            if state != PASSED.as_bytes() {
                test.extend(cat(&[b" (", state, b")"]));
            }
            tests.push(test);
        }
    }
    if !tests.is_empty() {
        b.extend(cat(&[
            b"- ",
            &md_code(chs[0].input.as_bytes()),
            b": ",
            &tests.join(&b", "[..]),
            b"\n",
        ]));
    }
    for ch in chs {
        if ch.gap.is_empty() {
            continue;
        }
        let mut label: Vec<u8> = if ch.gap_misplaced {
            b"misplaced gap".to_vec()
        } else if ch.gap_closed {
            b"closed gap".to_vec()
        } else {
            b"known gap".to_vec()
        };
        if ch.gap_shared {
            label.extend_from_slice(SHARED);
        }
        b.extend(cat(&[
            b"- ",
            &md_code(ch.input.as_bytes()),
            b" ",
            &md_code(ch.test.as_bytes()),
            b": ",
            &md_code(&ch.after),
            b", ",
            &label,
            b": ",
            &md_text(&ch.gap),
            b"\n",
        ]));
    }
    b
}

/// A change as an entry: a list item naming its hypercase and its outcomes, with
/// an item under it for each of its flaws, its gap, the known gap it
/// closed, each of its files that changed, with how it changed, how many
/// lines it adds and removes and whether its reverse map changed too, and
/// how its inputs file changed. It shows no file's lines, nor what changed
/// in a file's reverse map, since each is a file the change commits, and
/// the page and the view show them. Go: mdChange.
fn md_change(ch: &Change) -> Vec<u8> {
    let mut b = cat(&[
        b"- ",
        &md_code(ch.input.as_bytes()),
        b" ",
        &md_code(ch.test.as_bytes()),
        b":",
    ]);
    for (i, o) in ch.outcomes().into_iter().enumerate() {
        if i > 0 {
            b.extend_from_slice(b" to");
        }
        b.extend(cat(&[b" ", &md_code(o)]));
    }
    b.push(b'\n');
    let mut item = |s: &[u8]| b.extend(cat(&[b"  - ", s, b"\n"]));
    if !ch.flaws.is_empty() {
        let flaws: Vec<Vec<u8>> = ch
            .flaws
            .iter()
            .map(|f| {
                let mut s = md_code(f.name.as_bytes());
                if !f.how.is_empty() {
                    s.extend(cat(&[b" (", f.how.as_bytes(), b")"]));
                }
                s
            })
            .collect();
        item(&cat(&[b"Flaws: ", &flaws.join(&b", "[..])]));
    }
    let shared: &[u8] = if ch.gap_shared { SHARED } else { b"" };
    if ch.gap_misplaced {
        item(&cat(&[b"Misplaced gap", shared, b": ", &md_text(&ch.gap)]));
    } else if ch.gap_closed {
        item(&cat(&[b"Closed gap", shared, b": ", &md_text(&ch.gap)]));
    } else if !ch.gap.is_empty() {
        item(&cat(&[b"Known gap", shared, b": ", &md_text(&ch.gap)]));
    }
    if !ch.closed.is_empty() {
        let closed_shared: &[u8] = if ch.closed_shared { SHARED } else { b"" };
        item(&cat(&[
            b"Known gap closed",
            closed_shared,
            b": ",
            &md_text(&ch.closed),
        ]));
    }
    for f in &ch.files {
        let path = md_code(f.path.as_bytes());
        if f.how == RANGES_ONLY {
            item(&cat(&[&path, b": its reverse map changed"]));
            continue;
        }
        let mut line = cat(&[
            &path,
            format!(" {}, +{} -{}", f.how, f.added, f.removed).as_bytes(),
        ]);
        if f.unaligned {
            line = cat(&[&path, b" ", f.how.as_bytes(), b", partly unaligned"]);
        }
        if !f.ranges.is_empty() {
            line.extend_from_slice(b", and its reverse map changed");
        }
        item(&line);
    }
    match ch.inputs.as_str() {
        "added" | "removed" => item(&cat(&[b"Its inputs file was ", ch.inputs.as_bytes()])),
        "changed" => item(b"Its inputs file changed"),
        _ => {}
    }
    b
}

/// Lines as a fenced code block that diff highlighting colors, its fence
/// longer than any run of backticks in them, so that no line ends it. Go:
/// mdBlock.
fn md_block(lines: &[String]) -> Vec<u8> {
    let joined = lines.join("\n");
    let fence = vec![b'`'; 3.max(longest_run(joined.as_bytes(), b'`') + 1)];
    cat(&[&fence, b"diff\n", joined.as_bytes(), b"\n", &fence, b"\n"])
}

/// The length of the longest run of `c` in `s`. Go: longestRun.
fn longest_run(s: &[u8], c: u8) -> usize {
    let (mut longest, mut run) = (0, 0);
    for &b in s {
        if b == c {
            run += 1;
            longest = longest.max(run);
        } else {
            run = 0;
        }
    }
    longest
}

/// `s` as a Markdown code span, on one line. Go: mdCode.
fn md_code(s: &[u8]) -> Vec<u8> {
    let s = one_line(s);
    let run = longest_run(&s, b'`');
    let fence = vec![b'`'; run + 1];
    if run > 0 || s.starts_with(b" ") || s.ends_with(b" ") {
        return cat(&[&fence, b" ", &s, b" ", &fence]);
    }
    cat(&[&fence, &s, &fence])
}

/// `s` as Markdown text that reads as `s`, on one line: each ASCII
/// punctuation character is escaped, so none starts Markdown's markup, an
/// HTML tag or entity, or math. Each byte that starts no valid character is
/// U+FFFD, as Go's range over the string reads it. Go: mdEscape.
fn md_escape(s: &[u8]) -> Vec<u8> {
    let mut b = String::new();
    for c in utf8::to_string(&one_line(s)).chars() {
        if c.is_ascii_punctuation() {
            b.push('\\');
        }
        b.push(c);
    }
    b.into_bytes()
}

/// Text as Markdown, each linked segment a link. Go: mdText.
fn md_text(t: &Text) -> Vec<u8> {
    let mut b = Vec::new();
    for s in &t.0 {
        if s.url.is_empty() {
            b.extend(md_escape(&s.text));
            continue;
        }
        b.extend(cat(&[
            b"[",
            &md_escape(&s.text),
            b"](",
            &md_url(&s.url),
            b")",
        ]));
    }
    b
}

/// A link's destination, in angle brackets, with each byte that can't
/// stand there, or that would read as something else, percent encoded, in
/// upper case. Go: mdURL.
fn md_url(u: &[u8]) -> Vec<u8> {
    let mut b = vec![b'<'];
    for &c in u {
        if c <= b' ' || c == 0x7f || c == b'<' || c == b'>' || c == b'\\' {
            b.extend(format!("%{c:02X}").into_bytes());
            continue;
        }
        b.push(c);
    }
    b.push(b'>');
    b
}

/// `s` with each line break, `\r\n`, `\n` or `\r`, a space. Go: oneLine.
fn one_line(s: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(s.len());
    let mut i = 0;
    while i < s.len() {
        match s[i] {
            b'\r' if s.get(i + 1) == Some(&b'\n') => {
                out.push(b' ');
                i += 1;
            }
            b'\r' | b'\n' => out.push(b' '),
            c => out.push(c),
        }
        i += 1;
    }
    out
}

/// `s` with each of `&`, `'`, `<`, `>` and `"` written as a character
/// reference, as `&amp;`, `&#39;`, `&lt;`, `&gt;` and `&#34;`, and every
/// other byte as it is. Go: html.EscapeString.
fn escape_string(s: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(s.len());
    for &c in s {
        match c {
            b'&' => out.extend_from_slice(b"&amp;"),
            b'\'' => out.extend_from_slice(b"&#39;"),
            b'<' => out.extend_from_slice(b"&lt;"),
            b'>' => out.extend_from_slice(b"&gt;"),
            b'"' => out.extend_from_slice(b"&#34;"),
            _ => out.push(c),
        }
    }
    out
}

/// `s` as HTML code, for a summary, which Markdown doesn't reach. Go:
/// htmlCode.
fn html_code(s: &[u8]) -> Vec<u8> {
    cat(&[b"<code>", &escape_string(&one_line(s)), b"</code>"])
}

/// A revision as the report names it in Markdown: by its name, then its
/// commit, short, or by its commit alone where its name is the commit's
/// hash. Go: mdRev.
fn md_rev(r: &Rev) -> Vec<u8> {
    let commit = md_code(short(&r.commit).as_bytes());
    if r.name == r.commit {
        return commit;
    }
    cat(&[&md_code(r.name.as_bytes()), b" (", &commit, b")"])
}

/// A revision as [`md_rev`] names it, in HTML. Go: htmlRev.
fn html_rev(r: &Rev) -> Vec<u8> {
    let commit = html_code(short(&r.commit).as_bytes());
    if r.name == r.commit {
        return commit;
    }
    cat(&[&html_code(r.name.as_bytes()), b" (", &commit, b")"])
}
