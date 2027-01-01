// Ported from github.com/sdboyer/hypercase/internal/report/html.go (95db1046).
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

// Go renders one fixed html/template page. The port renders the same page
// by hand: each value goes through the escapers html/template pipes it
// through in its context, which escape writes as Go's do, and the
// template's text is written as html/template writes it, its trim markers
// applied.

use std::io::Write;

use self::escape::{attr_escaper, html_escaper, rcdata_escaper, url_filter, url_normalizer};
use super::{
    Change, Cut, ExcerptLine, FileChange, Flaw, MAX_FILE_LINES, MAX_RANGE_LINES, OutputDescribed,
    Problem, RANGES_ONLY, RangeLine, Rank, Report, Text, class,
};
use crate::internal::brand::ICON_LINK;
use crate::internal::{diff, registry};

mod escape;
#[cfg(test)]
mod html_test;

impl Report {
    /// Writes the report as one static HTML page, which loads nothing: its
    /// style sheet and its icon, hypercase's mark, are inline, and it has no
    /// scripts. It holds the problems the report found, the corpus checks
    /// whose findings changed, the perturbations' variants whose own gap
    /// changed, the ranked changes with each changed file's line diff, what
    /// changed in its reverse map and the input lines it comes from, and each
    /// change's gap, labelled a closed gap where the hypercase's test passed and a
    /// misplaced gap where the test ran nothing, or the known gap it closed,
    /// then the matrix of each corpus at B, each input with the flaws it
    /// states and the gap that marks it, where it is a perturbation's variant
    /// a gap marks, labelled a known, a closed or an unrecorded gap, each
    /// known gap on the hypercase it marks, and each hypercase marked where the run
    /// fails it or it is a known gap, then the descriptions of what the registries declare. Where the
    /// report read nothing at A ([`Report::unread`]), what it says of A
    /// takes the changes' place. Text that names an issue links to it.
    ///
    /// Go's template writes the page to `w` as it runs; this writes it
    /// whole once it is made, so a writer that fails is left with none of
    /// it, or what it took before it failed, where Go's has the page up to
    /// the write that failed. Either returns the writer's error.
    pub fn write_html(&self, w: &mut dyn Write) -> std::io::Result<()> {
        w.write_all(&self.page())
    }

    /// The page. Go: page.Execute, of pageTemplate.
    fn page(&self) -> Vec<u8> {
        let mut p = Page(Vec::new());
        let a_name = self.a.name.as_bytes();
        p.lit("<!doctype html>\n<html lang=\"en\">\n<head>\n<meta charset=\"utf-8\">\n<meta name=\"viewport\" content=\"width=device-width, initial-scale=1\">\n<title>hypercase report: ");
        p.rcdata(a_name);
        p.lit(" to ");
        p.rcdata(self.b.name.as_bytes());
        p.lit("</title>\n");
        p.lit(&ICON_LINK);
        p.lit("\n<style>");
        p.lit(PAGE_STYLE);
        p.lit("</style>\n</head>\n<body>\n<header>\n<h1>hypercase report</h1>\n<p class=\"revs\"><span class=\"rev\">");
        p.html(a_name);
        p.lit("</span> <code>");
        p.html(short(&self.a.commit).as_bytes());
        p.lit("</code> to <span class=\"rev\">");
        p.html(self.b.name.as_bytes());
        p.lit("</span> <code>");
        p.html(short(&self.b.commit).as_bytes());
        p.lit("</code>, over the corpus root <code>");
        p.html(&self.root);
        p.lit("</code></p>\n</header>\n<main>");
        if !self.problems.is_empty() {
            p.lit("\n<section id=\"problems\">\n<h2>Problems <span class=\"count\">");
            p.html(self.problems.len().to_string().as_bytes());
            p.lit("</span></h2>");
            for g in problem_groups(&self.problems) {
                p.lit("\n<h3>At <span class=\"rev\">");
                p.html(g.at.as_bytes());
                p.lit("</span></h3>\n<ul class=\"problems\">");
                for pr in g.problems {
                    p.lit("\n<li>");
                    if !pr.r#where.is_empty() {
                        p.lit("<code>");
                        p.html(pr.r#where.as_bytes());
                        p.lit("</code>: ");
                    }
                    p.html(pr.msg.as_bytes());
                    p.lit("</li>");
                }
                p.lit("\n</ul>");
            }
            p.lit("\n</section>");
        }
        p.lit("\n<section id=\"changes\">\n<h2>Changes</h2>");
        if !self.findings.is_empty() {
            p.lit("\n<h3 class=\"rank findings-changed\">findings changed <span class=\"count\">");
            p.html(self.findings.len().to_string().as_bytes());
            p.lit("</span></h3>\n<ul class=\"changes\">");
            for fc in &self.findings {
                p.lit("\n<li class=\"change findings-changed\">\n<div class=\"line\"><span class=\"pkg\">");
                p.html(fc.package.as_bytes());
                p.lit("</span> <span class=\"check\">");
                p.html(fc.check.as_bytes());
                p.lit("</span>");
                if !fc.description.is_empty() {
                    p.lit(": ");
                    p.text(&fc.description);
                }
                p.lit("</div>\n<pre class=\"findings\">");
                for f in &fc.disappeared {
                    p.lit("<span class=\"del\">");
                    p.html(format!("- {f}").as_bytes());
                    p.lit("</span>");
                }
                for f in &fc.appeared {
                    p.lit("<span class=\"add\">");
                    p.html(format!("+ {f}").as_bytes());
                    p.lit("</span>");
                }
                p.lit("</pre>\n</li>");
            }
            p.lit("\n</ul>");
        }
        if !self.variant_gaps.is_empty() {
            p.lit("\n<h3 class=\"rank variant-gaps-changed\">variants' gaps changed <span class=\"count\">");
            p.html(self.variant_gaps.len().to_string().as_bytes());
            p.lit("</span></h3>\n<ul class=\"changes\">");
            for ch in &self.variant_gaps {
                p.lit("\n<li class=\"change variant-gaps-changed\">\n<div class=\"line\"><span class=\"input\">");
                p.html(ch.input.as_bytes());
                p.lit("</span></div>\n<p class=\"gap\"><span class=\"badge\">");
                p.html(ch.words().as_bytes());
                p.lit("</span> ");
                p.text(&ch.gap().text);
                p.lit("</p>\n</li>");
            }
            p.lit("\n</ul>");
        }
        if !self.unread.is_empty() {
            p.lit("\n<p class=\"unread\">");
            p.html(self.unread.as_bytes());
            p.lit("</p>");
        } else if self.changes.is_empty() {
            p.lit("\n<p class=\"none\">No hypercase changed.</p>");
        }
        for g in groups(&self.changes) {
            p.lit("\n<h3 class=\"rank ");
            p.attr(g.rank.class().as_bytes());
            p.lit("\">");
            p.html(g.rank.to_string().as_bytes());
            p.lit(" <span class=\"count\">");
            p.html(g.changes.len().to_string().as_bytes());
            p.lit("</span></h3>\n<ul class=\"changes\">");
            for ch in g.changes {
                p.change(ch);
            }
            p.lit("\n</ul>");
        }
        p.lit("\n</section>");
        for m in &self.matrices {
            p.lit("\n<section class=\"matrix\" id=\"corpus-");
            p.attr(m.corpus.as_bytes());
            p.lit("\">\n<h2>");
            p.html(m.corpus.as_bytes());
            p.lit("</h2>");
            if !m.description.is_empty() {
                p.lit("\n<p class=\"desc\">");
                p.text(&m.description);
                p.lit("</p>");
            }
            p.lit("\n<div class=\"scroll\">\n<table>\n<thead>\n<tr><th scope=\"col\">input</th>");
            for test in &m.tests {
                p.lit("<th scope=\"col\" title=\"");
                p.attr(&plain(&test.description));
                p.lit("\">");
                p.html(test.name.as_bytes());
                p.lit("</th>");
            }
            p.lit("</tr>\n</thead>\n<tbody>");
            for row in &m.rows {
                p.lit("\n<tr>\n<th scope=\"row\"><span class=\"input\">");
                p.html(row.input.as_bytes());
                p.lit("</span>");
                p.flaws(&row.flaws);
                if !row.description.is_empty() {
                    p.lit("<div class=\"desc\">");
                    p.text(&row.description);
                    p.lit("</div>");
                }
                if let Some(gap) = &row.gap {
                    p.lit("<div class=\"gap\"><span class=\"badge\">");
                    p.lit(gap.label());
                    p.lit("</span> ");
                    p.text(&gap.text);
                    p.lit("</div>");
                }
                p.lit("</th>");
                for hc in &row.hypercases {
                    p.lit("\n<td class=\"hypercase s-");
                    if hc.present {
                        p.attr(hc.state.as_bytes());
                    } else {
                        p.lit("empty");
                    }
                    if hc.changed {
                        p.lit(" ");
                        p.attr(hc.change.class().as_bytes());
                    }
                    if hc.known_gap {
                        p.lit(" known-gap");
                    }
                    if hc.fails {
                        p.lit(" fails");
                    }
                    p.lit("\">");
                    if hc.present {
                        p.lit("<span class=\"outcome\">");
                        p.html(&hc.outcome);
                        p.lit("</span>");
                    }
                    if hc.known_gap {
                        p.lit(" <span class=\"badge\">known gap</span>");
                    }
                    if hc.fails {
                        p.lit(" <span class=\"badge fails\">fails</span>");
                    }
                    if hc.changed {
                        p.lit(" <span class=\"badge\">");
                        p.html(hc.change.to_string().as_bytes());
                        p.lit("</span>");
                    }
                    if !hc.gap.is_empty() {
                        p.lit("<div class=\"gap\">");
                        if hc.shared {
                            p.shared_note();
                        }
                        p.text(&hc.gap);
                        p.lit("</div>");
                    }
                    p.lit("</td>");
                }
                p.lit("\n</tr>");
            }
            p.lit("\n</tbody>\n</table>\n</div>\n</section>");
        }
        p.lit("\n<section id=\"descriptions\">\n<h2>Descriptions</h2>");
        // Go: the template's badge of what is only at A.
        let only_at_a = |p: &mut Page| {
            p.lit(" <span class=\"badge\">only at ");
            p.html(a_name);
            p.lit("</span>");
        };
        for c in &self.corpora {
            let d = &c.described;
            p.lit("\n<section class=\"corpus\" id=\"describe-");
            p.attr(d.name.as_bytes());
            p.lit("\">\n<h3>");
            p.html(d.name.as_bytes());
            if d.only_at_a {
                only_at_a(&mut p);
            }
            p.lit("</h3>");
            if !d.description.is_empty() {
                p.lit("\n<p>");
                p.text(&d.description);
                p.lit("</p>");
            }
            if !c.tests.is_empty() {
                p.lit("\n<h4>Tests</h4>\n<dl class=\"tests\">");
                for test in &c.tests {
                    let only = test.described.only_at_a;
                    p.lit("\n<dt>");
                    p.html(test.described.name.as_bytes());
                    if only {
                        only_at_a(&mut p);
                    }
                    p.lit("</dt><dd>");
                    p.text(&test.described.description);
                    if !test.outputs.is_empty() {
                        p.lit("<ul class=\"outputs\">");
                        for o in &test.outputs {
                            p.lit("<li><code>");
                            p.html(o.described.name.as_bytes());
                            p.lit("</code>");
                            if o.described.only_at_a && !only {
                                only_at_a(&mut p);
                            }
                            p.lit(": ");
                            p.text(&o.described.description);
                            p.lit(" <span class=\"statement\">");
                            p.html(statement(o).as_bytes());
                            p.lit("</span>");
                            p.lit("</li>");
                        }
                        p.lit("</ul>");
                    }
                    if let Some(cl) = &test.classifier {
                        p.lit("<p class=\"classifier\">Its classifier, <code>");
                        p.html(cl.name.as_bytes());
                        p.lit("</code>");
                        if cl.only_at_a && !only {
                            only_at_a(&mut p);
                        }
                        p.lit(": ");
                        p.text(&cl.description);
                        p.lit("</p>");
                    }
                    p.lit("</dd>");
                }
                p.lit("\n</dl>");
            }
            if !c.perturbations.is_empty() {
                p.lit("\n<h4>Perturbations</h4>\n<dl class=\"perturbations\">");
                for tr in &c.perturbations {
                    p.lit("\n<dt>");
                    p.html(tr.described.name.as_bytes());
                    if tr.described.only_at_a {
                        only_at_a(&mut p);
                    }
                    p.lit("</dt><dd>");
                    p.text(&tr.described.description);
                    for (verb, flaws) in [("Gives ", &tr.gives), ("Keeps ", &tr.keeps)] {
                        if flaws.is_empty() {
                            continue;
                        }
                        p.lit("<p>");
                        p.lit(verb);
                        for (i, flaw) in flaws.iter().enumerate() {
                            if i > 0 {
                                p.lit(", ");
                            }
                            p.lit("<span class=\"flaw\">");
                            p.html(flaw.as_bytes());
                            p.lit("</span>");
                        }
                        p.lit(".</p>");
                    }
                    p.lit("</dd>");
                }
                p.lit("\n</dl>");
            }
            if !c.inputs.is_empty() {
                p.lit("\n<h4>Inputs only at <span class=\"rev\">");
                p.html(a_name);
                p.lit("</span></h4>\n<dl class=\"inputs-only\">");
                for k in &c.inputs {
                    p.lit("\n<dt><span class=\"input\">");
                    p.html(k.name.as_bytes());
                    p.lit("</span></dt><dd>");
                    p.text(&k.description);
                    p.lit("</dd>");
                }
                p.lit("\n</dl>");
            }
            p.lit("\n</section>");
        }
        if !self.flaws.is_empty() {
            p.lit("\n<section class=\"flaws\" id=\"flaws\">\n<h3>Flaws</h3>\n<dl class=\"flaws\">");
            for d in &self.flaws {
                p.lit("\n<dt>");
                p.html(d.name.as_bytes());
                if d.only_at_a {
                    only_at_a(&mut p);
                }
                p.lit("</dt><dd>");
                p.text(&d.description);
                p.lit("</dd>");
            }
            p.lit("\n</dl>\n</section>");
        }
        p.lit("\n</section>\n</main>\n</body>\n</html>\n");
        p.0
    }
}

/// A page as it is written: each value escaped as html/template escapes
/// it in its context, and the template's text as it is.
struct Page(Vec<u8>);

impl Page {
    /// The template's text.
    fn lit(&mut self, s: &str) {
        self.0.extend_from_slice(s.as_bytes());
    }

    /// A value in HTML text. Go: htmlEscaper.
    fn html(&mut self, s: &[u8]) {
        self.0.extend_from_slice(&html_escaper(s));
    }

    /// A value in an RCDATA element's text, the title's. Go: rcdataEscaper.
    fn rcdata(&mut self, s: &[u8]) {
        self.0.extend_from_slice(&rcdata_escaper(s));
    }

    /// A value in a quoted attribute. Go: attrEscaper.
    fn attr(&mut self, s: &[u8]) {
        self.0.extend_from_slice(&attr_escaper(s));
    }

    /// A value that starts a quoted URL attribute, href. Go: urlFilter,
    /// then urlNormalizer, then attrEscaper.
    fn url(&mut self, s: &[u8]) {
        self.0
            .extend_from_slice(&attr_escaper(&url_normalizer(&url_filter(s))));
    }

    /// Text that may link to issues. Go: the template "text".
    fn text(&mut self, t: &Text) {
        for s in &t.0 {
            if s.url.is_empty() {
                self.html(&s.text);
                continue;
            }
            self.lit("<a href=\"");
            self.url(&s.url);
            self.lit("\">");
            self.html(&s.text);
            self.lit("</a>");
        }
    }

    /// What an input states. Go: the template "flaws".
    fn flaws(&mut self, flaws: &[Flaw]) {
        if flaws.is_empty() {
            return;
        }
        self.lit(" <span class=\"stated-flaws\">");
        for pr in flaws {
            self.lit("<span class=\"flaw");
            if !pr.how.is_empty() {
                self.lit(" ");
                self.attr(pr.how.as_bytes());
            }
            self.lit("\" title=\"");
            self.attr(&plain(&pr.description));
            self.lit("\">");
            self.html(pr.name.as_bytes());
            if !pr.how.is_empty() {
                self.lit(" <span class=\"how\">");
                self.html(pr.how.as_bytes());
                self.lit("</span>");
            }
            self.lit("</span>");
        }
        self.lit("</span>");
    }

    /// The note that a gap is a `variant/*` line of the base's. Go:
    /// the template's span of class note, before such a line.
    fn shared_note(&mut self) {
        self.lit("<span class=\"note\">the base's <code>variant/*</code> line:</span> ");
    }

    /// One change of a rank's list. Go: the template's range over a
    /// group's Changes.
    fn change(&mut self, ch: &Change) {
        self.lit("\n<li class=\"change ");
        self.attr(ch.rank.class().as_bytes());
        self.lit("\">\n<div class=\"line\"><span class=\"input\">");
        self.html(ch.input.as_bytes());
        self.lit("</span> <span class=\"test\">");
        self.html(ch.test.as_bytes());
        self.lit("</span>");
        for (i, o) in ch.outcomes().into_iter().enumerate() {
            if i > 0 {
                self.lit(" <span class=\"arrow\">to</span>");
            }
            self.lit(" <span class=\"outcome s-");
            self.attr(state_of(o));
            self.lit("\">");
            self.html(o);
            self.lit("</span>");
        }
        self.flaws(&ch.flaws);
        self.lit("</div>");
        if !ch.files.is_empty() {
            self.lit("\n<ul class=\"files\">");
            for f in &ch.files {
                self.file(f);
            }
            self.lit("\n</ul>");
        }
        if !ch.gap.is_empty() {
            self.lit("\n<p class=\"gap\"><span class=\"badge\">");
            self.lit(if ch.gap_misplaced {
                "misplaced gap"
            } else if ch.gap_closed {
                "closed gap"
            } else {
                "known gap"
            });
            self.lit("</span> ");
            if ch.gap_shared {
                self.shared_note();
            }
            self.text(&ch.gap);
            self.lit("</p>");
        }
        if !ch.closed.is_empty() {
            self.lit("\n<p class=\"gap\"><span class=\"badge\">known gap closed</span> ");
            if ch.closed_shared {
                self.shared_note();
            }
            self.text(&ch.closed);
            self.lit("</p>");
        }
        self.lit("\n</li>");
    }

    /// One changed file of a change. Go: the template's range over a
    /// change's Files.
    fn file(&mut self, f: &FileChange) {
        self.lit("\n<li class=\"");
        self.attr(class(&f.how).as_bytes());
        self.lit("\">");
        if f.how == RANGES_ONLY {
            self.lit("<code>");
            self.html(f.path.as_bytes());
            self.lit("</code> ");
            self.html(f.how.as_bytes());
        } else {
            self.lit("<details><summary><code>");
            self.html(f.path.as_bytes());
            self.lit("</code> ");
            self.html(f.how.as_bytes());
            self.lit(" ");
            self.stat(f.unaligned, f.added, f.removed);
            self.lit("</summary>\n");
            self.diff(&f.diff);
            self.lit("</details>");
        }
        if !f.ranges.is_empty() {
            self.lit("\n<pre class=\"ranges\">");
            for l in &f.ranges {
                self.lit("<span class=\"");
                self.attr(range_class(l).as_bytes());
                self.lit("\">");
                self.html(range_text(l).as_bytes());
                self.lit("</span>");
            }
            self.lit("</pre>");
        }
        if let Some(inp) = &f.inputs {
            self.lit("\n<details class=\"inputs\"><summary>input lines</summary>");
            for m in inp.maps.iter().flatten() {
                if m.all {
                    self.lit("\n<p class=\"map\">At <span class=\"rev\">");
                    self.html(m.at.as_bytes());
                    self.lit("</span>: all inputs.</p>");
                } else if !m.ranges {
                    self.lit("\n<p class=\"map\">At <span class=\"rev\">");
                    self.html(m.at.as_bytes());
                    self.lit("</span>: no ranges.</p>");
                }
                if !m.note.is_empty() {
                    self.lit("\n<p class=\"note\">At <span class=\"rev\">");
                    self.html(m.at.as_bytes());
                    self.lit("</span>: ");
                    self.html(m.note.as_bytes());
                    self.lit("</p>");
                }
            }
            for e in &inp.excerpts {
                self.lit("\n<div class=\"excerpt\"><code>");
                self.html(e.section.as_bytes());
                self.lit("</code> at ");
                for (i, r) in e.at.iter().enumerate() {
                    if i > 0 {
                        self.lit(" and ");
                    }
                    self.lit("<span class=\"rev\">");
                    self.html(r.as_bytes());
                    self.lit("</span>");
                }
                self.lit("\n<pre class=\"lines\">");
                for l in &e.lines {
                    self.lit("<span class=\"");
                    self.attr(excerpt_class(l).as_bytes());
                    self.lit("\">");
                    self.html(excerpt_text(l).as_bytes());
                    self.lit("</span>");
                }
                self.lit("</pre>");
                if !e.note.is_empty() {
                    self.lit("\n<p class=\"note\">");
                    self.html(e.note.as_bytes());
                    self.lit("</p>");
                }
                if !e.diff.is_empty() {
                    self.lit("\n<details><summary><code>");
                    self.html(e.section.as_bytes());
                    self.lit("</code> changed ");
                    self.stat(e.unaligned, e.added, e.removed);
                    self.lit("</summary>\n");
                    self.diff(&e.diff);
                    self.lit("</details>");
                } else if !e.diff_at.is_empty() {
                    self.lit("\n<p class=\"note\">What changed in <code>");
                    self.html(e.section.as_bytes());
                    self.lit("</code> is shown under <code>");
                    self.html(e.diff_at.as_bytes());
                    self.lit("</code>.</p>");
                }
                self.lit("</div>");
            }
            if let Some(c) = &inp.cut {
                self.lit("\n<p class=\"note\">");
                self.html(cut_note(c).as_bytes());
                self.lit("</p>");
            }
            self.lit("\n</details>");
        }
        self.lit("</li>");
    }

    /// How many lines a diff adds and removes, or that it is partly
    /// unaligned. Go: the template's span of class stat.
    fn stat(&mut self, unaligned: bool, added: usize, removed: usize) {
        self.lit("<span class=\"stat\">");
        if unaligned {
            self.lit("partly unaligned");
        } else {
            self.lit("<span class=\"add\">+");
            self.html(added.to_string().as_bytes());
            self.lit("</span> <span class=\"del\">-");
            self.html(removed.to_string().as_bytes());
            self.lit("</span>");
        }
        self.lit("</span>");
    }

    /// A line diff. Go: the template's pre of class diff.
    fn diff(&mut self, lines: &[diff::Line]) {
        self.lit("<pre class=\"diff\">");
        for l in lines {
            let (class, text) = diff_line(l);
            self.lit("<span class=\"");
            self.attr(class.as_bytes());
            self.lit("\">");
            self.html(text.as_bytes());
            self.lit("</span>");
        }
        self.lit("</pre>");
    }
}

/// The changes of one rank, for the page. Go: rankGroup.
pub(super) struct RankGroup<'a> {
    pub(super) rank: Rank,
    pub(super) changes: Vec<&'a Change>,
}

/// The changes, by their rank, in their order. Go: groups.
pub(super) fn groups<'a>(changes: impl IntoIterator<Item = &'a Change>) -> Vec<RankGroup<'a>> {
    let mut out: Vec<RankGroup<'_>> = Vec::new();
    for ch in changes {
        match out.last_mut() {
            Some(g) if g.rank == ch.rank => g.changes.push(ch),
            _ => out.push(RankGroup {
                rank: ch.rank,
                changes: vec![ch],
            }),
        }
    }
    out
}

/// How many lines there are, in words. Go: lines.
pub(super) fn lines(n: usize) -> String {
    if n == 1 {
        return "1 line".to_owned();
    }
    format!("{n} lines")
}

/// The problems at one revision, for the page. Go: problemGroup.
pub(super) struct ProblemGroup<'a> {
    pub(super) at: &'a str,
    pub(super) problems: Vec<&'a Problem>,
}

/// The problems, by the revision they are at, in their order. Go:
/// problemGroups.
pub(super) fn problem_groups(ps: &[Problem]) -> Vec<ProblemGroup<'_>> {
    let mut out: Vec<ProblemGroup<'_>> = Vec::new();
    for p in ps {
        match out.last_mut() {
            Some(g) if g.at == p.at => g.problems.push(p),
            _ => out.push(ProblemGroup {
                at: &p.at,
                problems: vec![p],
            }),
        }
    }
    out
}

/// The state of an outcome, as [`Outcome::line`](crate::archive::Outcome::line)
/// gives it: its first word, which a space or a semicolon ends. Go:
/// stateOf.
pub(super) fn state_of(outcome: &[u8]) -> &[u8] {
    outcome
        .split(|&c| c == b' ' || c == b';')
        .next()
        .unwrap_or(outcome)
}

/// The text of a Text, less its links. Go: plain.
fn plain(t: &Text) -> Vec<u8> {
    t.0.iter().flat_map(|s| s.text.iter().copied()).collect()
}

/// A commit's first twelve bytes. Go: short.
pub(super) fn short(commit: &str) -> &str {
    if commit.len() > 12 {
        // A commit is hex, so its twelfth byte ends a character.
        return &commit[..12];
    }
    commit
}

/// A diff line as the page shows it, and the class that styles it. Go:
/// diffLine.
pub(super) fn diff_line(l: &diff::Line) -> (&'static str, String) {
    let class = match l.kind {
        diff::SKIP => return ("skip", "  ...".to_owned()),
        diff::UNALIGNED => {
            let mut text = format!(
                "  ... left out: {} before and {} after, which the diff can't align",
                lines(l.old),
                lines(l.new)
            );
            if l.old_no_newline {
                text.push_str("\n- \\ no final newline");
            }
            if l.new_no_newline {
                text.push_str("\n+ \\ no final newline");
            }
            return ("unaligned", text);
        }
        b'+' => "add",
        b'-' => "del",
        _ => "ctx",
    };
    let kind = char::from(l.kind);
    let mut text = format!("{kind} {}", l.text);
    if l.no_newline {
        text.push_str(&format!("\n{kind} \\ no final newline"));
    }
    (class, text)
}

/// The class that styles a line of a reverse map that one revision's map
/// lacks, as a diff line's. Go: rangeClass.
pub(super) fn range_class(l: &RangeLine) -> &'static str {
    if l.kind == b'-' { "del" } else { "add" }
}

/// A line of a reverse map that one revision's map lacks, as the page
/// shows it. Go: the template's rangeText.
fn range_text(l: &RangeLine) -> String {
    format!("{} {}", char::from(l.kind), l.text)
}

/// The class that styles a line of an excerpt: as a diff line's, by whose
/// ranges hold it, where both revisions' do, and as the line that stands
/// for lines left out. Go: excerptClass.
pub(super) fn excerpt_class(l: &ExcerptLine) -> &'static str {
    if l.n == 0 {
        "skip"
    } else if l.mark == "-" {
        "del"
    } else if l.mark == "+" {
        "add"
    } else {
        "ctx"
    }
}

/// A line of an excerpt as the page shows it: its mark, where it has one,
/// its number, and its text, or, for a line that stands for others, how
/// many lines of a range it leaves out, if any. Go: excerptText.
pub(super) fn excerpt_text(l: &ExcerptLine) -> String {
    if l.n == 0 && l.cut > 0 {
        return format!(
            "  ... left out: {} past the first {MAX_RANGE_LINES} of a range",
            lines(l.cut)
        );
    }
    if l.n == 0 {
        return "  ...".to_owned();
    }
    let mark = if l.mark.is_empty() {
        String::new()
    } else {
        format!("{} ", l.mark)
    };
    let mut text = format!("{mark}{:4}  {}", l.n, l.text);
    if l.no_newline {
        text.push_str(&format!("\n{mark}{:4}  \\ no final newline", ""));
    }
    text
}

/// Where an output declaration's ranges come from, as its inputs states.
/// Go: statement.
fn statement(o: &OutputDescribed) -> &'static str {
    match o.inputs.as_str() {
        registry::INPUTS_FUNC => "Its ranges come from a function.",
        registry::INPUTS_POSITIONS if o.positions => {
            "Its ranges come from Positions, which the project supplies."
        }
        registry::INPUTS_POSITIONS => {
            "Its ranges come from Positions, which the project doesn't supply."
        }
        registry::INPUTS_ALL => "It depends on all inputs.",
        registry::INPUTS_NONE => "It states no source of ranges.",
        _ => "", // no registry the report reads records another statement
    }
}

/// What [`MAX_FILE_LINES`] leaves out of a file's input lines. Go: cutNote.
pub(super) fn cut_note(c: &Cut) -> String {
    let mut s = format!(
        "The page shows the first {MAX_FILE_LINES} lines the file's ranges hold, and leaves out {} more, of {} section",
        c.lines, c.sections
    );
    if c.sections != 1 {
        s.push('s');
    }
    if c.diffs > 0 {
        s.push_str(&format!(", and what changed in {} of them", c.diffs));
    }
    s + "."
}

/// The page's style sheet. Go: pageStyle.
const PAGE_STYLE: &str = r#"
:root {
  color-scheme: light dark;
  --bg: #fdfdfc; --fg: #1d1d1b; --muted: #6b6b66; --line: #deddd8; --head: #f3f2ee;
  --passed: #e3f1e4; --failed: #fbecd6; --panicked: #f8dcdc; --stopped: #e9e4f3; --skipped: #ecebe8;
  --changed: #c0392b; --appeared: #1f7a3f; --bytes: #9a6b00; --ranges: #2f7f86; --link: #1f5fa8;
  --add: #e3f1e4; --del: #f8dcdc;
}
@media (prefers-color-scheme: dark) {
  :root {
    --bg: #171716; --fg: #e8e7e3; --muted: #a09f99; --line: #3a3936; --head: #22221f;
    --passed: #1f3a24; --failed: #44341a; --panicked: #4a2222; --stopped: #322b45; --skipped: #2b2a27;
    --changed: #ff7b6b; --appeared: #6fd08f; --bytes: #e0b24a; --ranges: #6cc4c9; --link: #8cbcff;
    --add: #1f3a24; --del: #4a2222;
  }
}
* { box-sizing: border-box; }
body { margin: 0; padding: 0 16px 48px; background: var(--bg); color: var(--fg);
  font: 15px/1.45 system-ui, -apple-system, "Segoe UI", sans-serif; }
header, main { max-width: 1200px; margin: 0 auto; }
h1 { font-size: 1.5rem; margin: 24px 0 4px; }
h2 { font-size: 1.2rem; margin: 32px 0 8px; border-bottom: 1px solid var(--line); padding-bottom: 4px; }
h3 { font-size: 1rem; margin: 20px 0 6px; }
h4 { font-size: 0.95rem; margin: 12px 0 4px; color: var(--muted); }
code, pre, .input, .test, .pkg, .check, .outcome, .flaw { font-family: ui-monospace, SFMono-Regular, Menlo, Consolas, monospace; font-size: 0.9em; }
a { color: var(--link); }
.revs { color: var(--muted); margin: 0; }
.rev { font-weight: 600; }
.count { color: var(--muted); font-weight: normal; }
ul.problems { padding-left: 20px; }
ul.problems li { margin: 2px 0; overflow-wrap: anywhere; }
.rank.outcome-changed { color: var(--changed); }
.rank.appeared, .rank.disappeared { color: var(--appeared); }
.rank.bytes-changed { color: var(--bytes); }
.rank.ranges-changed { color: var(--ranges); }
ul.changes { list-style: none; padding: 0; margin: 0; }
li.change { padding: 6px 0; border-bottom: 1px solid var(--line); }
.line { overflow-wrap: anywhere; }
.test, .check { font-weight: 600; }
.outcome { padding: 1px 6px; border-radius: 4px; background: var(--head); }
.s-passed .outcome, .outcome.s-passed { background: var(--passed); }
.s-failed .outcome, .outcome.s-failed { background: var(--failed); }
.s-panicked .outcome, .outcome.s-panicked { background: var(--panicked); }
.s-stopped .outcome, .outcome.s-stopped { background: var(--stopped); }
.s-skipped .outcome, .outcome.s-skipped { background: var(--skipped); }
.arrow { color: var(--muted); }
ul.files { list-style: none; margin: 4px 0 0 20px; padding: 0; color: var(--muted); }
summary { cursor: pointer; }
.stat .add { color: var(--appeared); }
.stat .del { color: var(--changed); }
pre.diff, pre.ranges, pre.lines, pre.findings { margin: 4px 0 8px; padding: 6px 0; overflow-x: auto; color: var(--fg); background: var(--head); border-radius: 4px; }
pre.diff span, pre.ranges span, pre.lines span, pre.findings span { display: block; padding: 0 8px; white-space: pre; }
pre.diff .add, pre.ranges .add, pre.lines .add, pre.findings .add { background: var(--add); }
pre.diff .del, pre.ranges .del, pre.lines .del, pre.findings .del { background: var(--del); }
pre.diff .skip, pre.diff .unaligned, pre.lines .skip { color: var(--muted); }
details.inputs { margin: 2px 0 6px; }
details.inputs > summary, .excerpt { color: var(--muted); }
.excerpt { margin: 4px 0 0 16px; overflow-wrap: anywhere; }
.map { margin: 4px 0 0 16px; }
.stated-flaws { margin-left: 6px; }
.flaw { display: inline-block; margin: 0 4px 0 0; padding: 0 6px; border: 1px solid var(--line); border-radius: 10px; color: var(--muted); }
.flaw.kept { border-style: dashed; }
.how { font-size: 0.85em; font-style: italic; }
.badge { display: inline-block; padding: 0 6px; border-radius: 10px; font-size: 0.8em; font-weight: normal; background: var(--head); color: var(--muted); border: 1px solid var(--line); }
.gap { margin: 4px 0 0; font-size: 0.9em; }
.scroll { overflow-x: auto; }
table { border-collapse: collapse; min-width: 100%; }
th, td { border: 1px solid var(--line); padding: 6px 8px; vertical-align: top; text-align: left; }
thead th { background: var(--head); white-space: nowrap; }
tbody th { font-weight: normal; min-width: 220px; }
.desc { color: var(--muted); font-size: 0.9em; margin-top: 2px; }
td.hypercase { min-width: 120px; }
td.s-passed { background: var(--passed); }
td.s-failed { background: var(--failed); }
td.s-panicked { background: var(--panicked); }
td.s-stopped { background: var(--stopped); }
td.s-skipped { background: var(--skipped); }
td.hypercase .outcome { background: transparent; padding: 0; }
td.outcome-changed { box-shadow: inset 0 0 0 2px var(--changed); }
td.appeared { box-shadow: inset 0 0 0 2px var(--appeared); }
td.bytes-changed { box-shadow: inset 0 0 0 2px var(--bytes); }
td.ranges-changed { box-shadow: inset 0 0 0 2px var(--ranges); }
td.fails .badge.fails { color: var(--changed); border-color: var(--changed); }
td.known-gap { background-image: repeating-linear-gradient(135deg, transparent 0 8px, rgba(127,127,127,0.12) 8px 16px); }
dl { display: grid; grid-template-columns: max-content 1fr; gap: 4px 16px; margin: 4px 0 0; }
dt { font-family: ui-monospace, SFMono-Regular, Menlo, Consolas, monospace; font-weight: 600; }
dd { margin: 0; color: var(--muted); }
dd p, dd ul { margin: 2px 0 0; }
ul.outputs { padding-left: 18px; }
.statement { color: var(--muted); }
.none, .note { color: var(--muted); }
.unread { border-left: 3px solid var(--changed); padding-left: 8px; }
"#;
