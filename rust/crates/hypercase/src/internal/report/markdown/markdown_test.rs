// Ported from github.com/sdboyer/hypercase/internal/report/markdown_test.go (95db1046).
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

use super::super::{
    Change, FileChange, FindingsChange, Flaw, GIVEN, Hypercase, Matrix, Problem, RANGES_ONLY,
    RangeLine, Rank, Report, Rev, Row, Segment, Text,
};
use super::{DEFAULT_MAX_BYTES, MarkdownOptions, html_code, md_code, md_escape, md_url};
use crate::internal::diff;

fn seg(text: &str, url: &str) -> Segment {
    Segment {
        text: text.as_bytes().to_vec(),
        url: url.as_bytes().to_vec(),
    }
}

/// Text of one segment, linking nothing.
fn plain(text: &str) -> Text {
    Text(vec![seg(text, "")])
}

fn rev(name: &str, commit: &str) -> Rev {
    Rev {
        name: name.to_owned(),
        commit: commit.to_owned(),
    }
}

fn problem(at: &str, from_a: bool, r#where: &str, msg: &str) -> Problem {
    Problem {
        at: at.to_owned(),
        from_a,
        r#where: r#where.to_owned(),
        msg: msg.to_owned(),
        ..Problem::default()
    }
}

fn line(kind: u8, text: &str) -> diff::Line {
    diff::Line {
        kind,
        text: text.to_owned(),
        ..diff::Line::default()
    }
}

fn range(kind: u8, text: &str) -> RangeLine {
    RangeLine {
        kind,
        text: text.to_owned(),
    }
}

fn hypercase(test: &str, outcome: &str) -> Hypercase {
    Hypercase {
        test: test.to_owned(),
        present: true,
        outcome: outcome.as_bytes().to_vec(),
        state: outcome.split(' ').next().unwrap_or_default().to_owned(),
        ..Hypercase::default()
    }
}

fn strings(ss: &[&str]) -> Vec<String> {
    ss.iter().map(|s| (*s).to_owned()).collect()
}

/// The report as Markdown, which must be written without error.
fn markdown(r: &Report, opts: &MarkdownOptions) -> String {
    let mut b = Vec::new();
    r.write_markdown(&mut b, opts)
        .unwrap_or_else(|err| panic!("{err}"));
    String::from_utf8(b).expect("the report is UTF-8")
}

/// Options with the default cap and no view.
fn opts() -> MarkdownOptions {
    MarkdownOptions {
        max_bytes: DEFAULT_MAX_BYTES,
        ..MarkdownOptions::default()
    }
}

/// A report with an entry in each of the Markdown report's sections, and
/// every kind of line a change shows. Go: mdReport.
fn md_report() -> Report {
    let issue = Text(vec![
        seg("Waits on ", ""),
        seg("sheets#3", "https://example.com/sheets/issues/3"),
        seg(".", ""),
    ]);
    const B: &str = "fedcba9876543210fedcba9876543210fedcba98";
    Report {
        a: rev("main", "0123456789abcdef0123456789abcdef01234567"),
        b: rev(B, B),
        root: b"step09".to_vec(),
        problems: vec![
            problem(
                B,
                false,
                "testdata/sheet/x.txtar, gaps, line 1",
                "the line names the test y.",
            ),
            problem(B, false, "", "two registries claim calc."),
            problem(
                "main",
                true,
                "testdata/sheet/",
                "the directory holds 1 hypercase of z.",
            ),
        ],
        findings: vec![FindingsChange {
            package: "step09".to_owned(),
            check: "codes".to_owned(),
            description: plain("Every code is some hypercase's."),
            disappeared: strings(&["S101"]),
            appeared: strings(&["S202", "S203"]),
        }],
        changes: vec![
            Change {
                rank: Rank::OutcomeChanged,
                input: "sheet/negative".to_owned(),
                test: "parse".to_owned(),
                before: b"failed; codes S101".to_vec(),
                after: b"passed".to_vec(),
                inputs: "changed".to_owned(),
                closed: issue.clone(),
                files: vec![FileChange {
                    path: "error.txt".to_owned(),
                    how: "removed".to_owned(),
                    diff: vec![diff::Line {
                        no_newline: true,
                        ..line(b'-', "A1: unexpected \"-\"")
                    }],
                    removed: 1,
                    ..FileChange::default()
                }],
                ..Change::default()
            },
            Change {
                rank: Rank::Disappeared,
                input: "sheet/blank".to_owned(),
                test: "format".to_owned(),
                before: b"skipped no formulas".to_vec(),
                gap: plain("Waits on sheets#5."),
                gap_misplaced: true,
                ..Change::default()
            },
            Change {
                rank: Rank::BytesChanged,
                input: "sheet/loop".to_owned(),
                test: "calc".to_owned(),
                before: b"passed; codes S201".to_vec(),
                after: b"passed; codes S201".to_vec(),
                gap: plain("Waits on sheets#4."),
                files: vec![
                    FileChange {
                        path: "error.txt".to_owned(),
                        how: "changed".to_owned(),
                        diff: vec![
                            line(b'-', "A1 -> B1"),
                            line(b'+', "cycle: A1 -> B1"),
                            line(b' ', "  sheet/A1:1: =B1"),
                            line(diff::SKIP, ""),
                        ],
                        added: 1,
                        removed: 1,
                        ranges: vec![range(b'-', "sheet/A1 1-1"), range(b'+', "sheet/A1 1-2")],
                        ..FileChange::default()
                    },
                    FileChange {
                        path: "stdout.txt".to_owned(),
                        how: "changed".to_owned(),
                        diff: vec![diff::Line {
                            kind: diff::UNALIGNED,
                            old: 10000,
                            new: 10000,
                            ..diff::Line::default()
                        }],
                        unaligned: true,
                        ..FileChange::default()
                    },
                ],
                ..Change::default()
            },
            Change {
                rank: Rank::RangesChanged,
                input: "sheet/div".to_owned(),
                test: "calc".to_owned(),
                after: b"passed".to_vec(),
                inputs: "changed".to_owned(),
                files: vec![FileChange {
                    path: "stdout.txt".to_owned(),
                    how: RANGES_ONLY.to_owned(),
                    ranges: vec![range(b'+', "sheet/C1 1-1")],
                    ..FileChange::default()
                }],
                ..Change::default()
            },
            Change {
                rank: Rank::Appeared,
                input: "sheet/twice/perturbation/looped/go".to_owned(),
                test: "format".to_owned(),
                after: b"passed".to_vec(),
                inputs: "added".to_owned(),
                gap: issue.clone(),
                gap_closed: true,
                flaws: vec![Flaw {
                    name: "circular".to_owned(),
                    how: GIVEN.to_owned(),
                    ..Flaw::default()
                }],
                files: vec![FileChange {
                    path: "via/import/go/sheet/A1".to_owned(),
                    product: true,
                    how: "added".to_owned(),
                    diff: vec![line(b'+', "=A1")],
                    added: 1,
                    ..FileChange::default()
                }],
                ..Change::default()
            },
        ],
        matrices: vec![Matrix {
            corpus: "sheet".to_owned(),
            rows: vec![
                Row {
                    input: "sheet/div".to_owned(),
                    hypercases: vec![
                        hypercase("calc", "passed"),
                        Hypercase {
                            fails: true,
                            ..hypercase("evaluate", "panicked")
                        },
                    ],
                    ..Row::default()
                },
                Row {
                    input: "sheet/twice/perturbation/looped/go".to_owned(),
                    hypercases: vec![Hypercase {
                        gap: issue.clone(),
                        fails: true,
                        closed: true,
                        ..hypercase("format", "passed")
                    }],
                    ..Row::default()
                },
                // The run fails this hypercase, its line aside, yet it is
                // labelled a known gap, as the view labels it: #136.
                Row {
                    input: "sheet/twice/variant/skipped".to_owned(),
                    hypercases: vec![Hypercase {
                        gap: issue,
                        fails: true,
                        ..hypercase("format", "skipped no formulas")
                    }],
                    ..Row::default()
                },
            ],
            ..Matrix::default()
        }],
        ..Report::default()
    }
}

/// Go: TestWriteMarkdown. With no view, the Markdown report opens with the
/// state and the revisions, a revision named by its hash shown by its commit
/// alone, and follows with the details' sections, each folded: the hypercases the
/// run fails at B, the known gaps closed, the changed findings, the problems at
/// B, then those at A, which the state names for A, the ranked changes to the
/// hypercases at A, each hypercase a list item with its files' paths and line counts, and
/// last the hypercases that appeared. A gap on a hypercase whose test passed is labelled
/// a closed gap, one on a hypercase that ran nothing a misplaced gap, and any other
/// a known gap.
#[test]
fn test_write_markdown() {
    let got = markdown(&md_report(), &opts());
    let want = concat!(
        "### hypercase report\n\n",
        "**3 hypercases fail** · 4 hypercases changed · 1 hypercase appeared · 1 known gap closed · 1 corpus check's findings changed · 2 problems · 1 problem at `main` (`0123456789ab`)\n\n",
        "From `main` (`0123456789ab`) to `fedcba987654`, over the corpus root `step09`.\n\n",
        "<details><summary>3 hypercases fail at <code>fedcba987654</code></summary>\n\n",
        "- `sheet/div` `evaluate`: `panicked`\n",
        "- `sheet/twice/perturbation/looped/go` `format`: `passed`, closed gap: Waits on [sheets\\#3](<https://example.com/sheets/issues/3>)\\.\n",
        "- `sheet/twice/variant/skipped` `format`: `skipped no formulas`, known gap: Waits on [sheets\\#3](<https://example.com/sheets/issues/3>)\\.\n",
        "\n</details>\n\n",
        "<details><summary>1 known gap closed</summary>\n\n",
        "- `sheet/negative` `parse`: Waits on [sheets\\#3](<https://example.com/sheets/issues/3>)\\.\n",
        "\n</details>\n\n",
        "<details><summary>1 corpus check's findings changed</summary>\n\n",
        "`step09` `codes`: Every code is some hypercase\\'s\\.\n\n",
        "```diff\n- S101\n+ S202\n+ S203\n```\n\n",
        "</details>\n\n",
        "<details><summary>2 problems at <code>fedcba987654</code></summary>\n\n",
        "- `testdata/sheet/x.txtar, gaps, line 1`: the line names the test y\\.\n",
        "- two registries claim calc\\.\n",
        "\n</details>\n\n",
        "<details><summary>1 problem at <code>main</code> (<code>0123456789ab</code>)</summary>\n\n",
        "- `testdata/sheet/`: the directory holds 1 hypercase of z\\.\n",
        "\n</details>\n\n",
        "<details><summary>4 hypercases changed: 1 outcome changed, 1 disappeared, 1 bytes changed, 1 ranges changed</summary>\n\n",
        "**outcome changed: 1**\n\n",
        "- `sheet/negative` `parse`: `failed; codes S101` to `passed`\n",
        "  - Known gap closed: Waits on [sheets\\#3](<https://example.com/sheets/issues/3>)\\.\n",
        "  - `error.txt` removed, +0 -1\n",
        "  - Its inputs file changed\n",
        "\n**disappeared: 1**\n\n",
        "- `sheet/blank` `format`: `skipped no formulas`\n",
        "  - Misplaced gap: Waits on sheets\\#5\\.\n",
        "\n**bytes changed: 1**\n\n",
        "- `sheet/loop` `calc`: `passed; codes S201`\n",
        "  - Known gap: Waits on sheets\\#4\\.\n",
        "  - `error.txt` changed, +1 -1, and its reverse map changed\n",
        "  - `stdout.txt` changed, partly unaligned\n",
        "\n**ranges changed: 1**\n\n",
        "- `sheet/div` `calc`: `passed`\n",
        "  - `stdout.txt`: its reverse map changed\n",
        "  - Its inputs file changed\n",
        "\n</details>\n\n",
        "<details><summary>1 hypercase appeared</summary>\n\n",
        "- `sheet/twice/perturbation/looped/go` `format`: `passed`, closed gap: Waits on [sheets\\#3](<https://example.com/sheets/issues/3>)\\.\n",
        "\n</details>\n",
    );
    assert!(
        got == want,
        "the report differs (-want +got):\n{}",
        diff::lines(want.as_bytes(), got.as_bytes())
    );
}

/// Go: TestWriteMarkdownView. With a view, the Markdown report is its head
/// alone: the state, the line saying why it shows no change, where it says
/// so, the link to the view and the revisions. The view shows the details,
/// so there are none to cut, and the cap is not read: under a cap below the
/// head's length, or none, the report is the same.
#[test]
fn test_write_markdown_view() {
    const VIEW: &str = "https://example.com/view.html";
    const LINK: &str = "[The view of this change](<https://example.com/view.html>)\n\n";
    const REVS: &str =
        "From `main` (`0123456789ab`) to `fedcba987654`, over the corpus root `step09`.\n";
    // A report that read nothing at A has no changes or changed findings,
    // and only the problems at B, as build makes it.
    let mut unread = md_report();
    unread.changes = Vec::new();
    unread.findings = Vec::new();
    unread.problems.truncate(2);
    unread.unread = "testdata/hypercase.json at main has registry format 1, so the report shows no change since main.".to_owned();
    let cases = [
        (
            md_report(),
            [
                "### hypercase report\n\n",
                "**3 hypercases fail** · 4 hypercases changed · 1 hypercase appeared · 1 known gap closed · 1 corpus check's findings changed · 2 problems · 1 problem at `main` (`0123456789ab`)\n\n",
                LINK,
                REVS,
            ]
            .concat(),
        ),
        (
            unread,
            [
                "### hypercase report\n\n",
                "**3 hypercases fail** · no change shown · 2 problems\n\n",
                "testdata\\/hypercase\\.json at main has registry format 1\\, so the report shows no change since main\\.\n\n",
                LINK,
                REVS,
            ]
            .concat(),
        ),
    ];
    for (r, want) in &cases {
        for limit in [DEFAULT_MAX_BYTES, 1, 0] {
            let mut b = Vec::new();
            r.write_markdown(
                &mut b,
                &MarkdownOptions {
                    view_url: VIEW.to_owned(),
                    max_bytes: limit,
                },
            )
            .unwrap_or_else(|err| panic!("under a cap of {limit}: {err}"));
            let got = String::from_utf8(b).expect("the report is UTF-8");
            assert!(
                got == *want,
                "under a cap of {limit}, the report differs (-want +got):\n{}",
                diff::lines(want.as_bytes(), got.as_bytes())
            );
        }
    }
}

/// Go: TestWriteMarkdownCut. Under every cap from the least that has room
/// for the state and the line saying where the details stop, the report is
/// no longer than the cap; it is the whole report where that fits, and
/// otherwise the whole report's state, then its details up to an entry,
/// each section it opens closed, then the line, which names the HTML page
/// hypercase report writes. Under a smaller cap, it fails and writes
/// nothing.
#[test]
fn test_write_markdown_cut() {
    let r = md_report();
    let write = |limit: i64| -> (String, std::io::Result<()>) {
        let mut b = Vec::new();
        let err = r.write_markdown(
            &mut b,
            &MarkdownOptions {
                max_bytes: limit,
                ..MarkdownOptions::default()
            },
        );
        (String::from_utf8(b).expect("the report is UTF-8"), err)
    };
    let (full, err) = write(DEFAULT_MAX_BYTES);
    err.unwrap_or_else(|err| panic!("{err}"));
    let head = String::from_utf8(r.md_head("")).expect("the state is UTF-8");
    let note = |limit: i64| {
        format!(
            "The details stop here, to keep this comment within {limit} bytes. `hypercase report` writes the whole report as an HTML page.\n"
        )
    };
    let len = |s: &str| i64::try_from(s.len()).expect("a length fits an i64");
    let mut least = 1;
    while len(&head) + len(&note(least)) > least {
        least += 1;
    }
    let (got, err) = write(least - 1);
    assert!(
        err.is_err() && got.is_empty(),
        "under a cap of {}, below the state and the line, the report is {got:?}, with the error {err:?}, want none and an error",
        least - 1
    );
    let mut cuts = 0;
    for limit in least..=len(&full) + 1 {
        let (got, err) = write(limit);
        err.unwrap_or_else(|err| panic!("under a cap of {limit}: {err}"));
        assert!(
            len(&got) <= limit,
            "under a cap of {limit}, the report is {} bytes",
            got.len()
        );
        if limit >= len(&full) {
            assert!(
                got == full,
                "under a cap of {limit}, which the whole report fits, the report is\n{got}"
            );
            continue;
        }
        cuts += 1;
        let body = got
            .strip_suffix(&note(limit))
            .filter(|body| body.starts_with(&head))
            .unwrap_or_else(|| {
                panic!(
                    "under a cap of {limit}, the report doesn't start with the state and end with the line:\n{got}"
                )
            });
        // What comes before the line is the whole report's, up to the end
        // of an entry, then the end tags of the sections it opened.
        let details = body.strip_suffix('\n').unwrap_or(body);
        let (opened, closed) = (
            details.matches("<details>").count(),
            details.matches("</details>").count(),
        );
        assert!(
            opened == closed,
            "under a cap of {limit}, the report opens {opened} details and closes {closed}:\n{got}"
        );
        assert!(
            details.matches("```").count() % 2 == 0,
            "under a cap of {limit}, the report leaves a code block open:\n{got}"
        );
        let kept = details.strip_suffix("</details>\n").unwrap_or(details);
        let kept = kept.strip_suffix('\n').unwrap_or(kept);
        assert!(
            full.starts_with(kept),
            "under a cap of {limit}, the report's details aren't the whole report's, up to an entry:\n{got}"
        );
    }
    assert!(cuts > 0, "no cap cut the report");
}

/// Go: TestWriteMarkdownProblemsAtA. A problem found only at A, as where
/// the change fixes it, is not counted as the state's problems: the state
/// names it for A.
#[test]
fn test_write_markdown_problems_at_a() {
    let r = Report {
        a: rev("main", "0123456789abcdef0123456789abcdef01234567"),
        b: rev("HEAD", "fedcba9876543210fedcba9876543210fedcba98"),
        root: b"step09".to_vec(),
        problems: vec![problem("main", true, "", "two registries claim calc.")],
        ..Report::default()
    };
    let got = markdown(&r, &opts());
    let want = concat!(
        "### hypercase report\n\n",
        "0 hypercases fail · 0 hypercases changed · 1 problem at `main` (`0123456789ab`)\n\n",
        "From `main` (`0123456789ab`) to `HEAD` (`fedcba987654`), over the corpus root `step09`.\n\n",
        "<details><summary>1 problem at <code>main</code> (<code>0123456789ab</code>)</summary>\n\n",
        "- two registries claim calc\\.\n",
        "\n</details>\n",
    );
    assert!(
        got == want,
        "the report differs (-want +got):\n{}",
        diff::lines(want.as_bytes(), got.as_bytes())
    );
}

/// Go: TestWriteMarkdownEscapes. What an archive or a registry has, and a
/// revision's name, reads as itself in the Markdown report, never as
/// markup: in a summary, it is escaped as HTML; in a code span or a code
/// block, its fences are longer than its runs of backticks; in prose, each
/// ASCII punctuation character is escaped; and a line break becomes a space
/// wherever one would end a line.
#[test]
fn test_write_markdown_escapes() {
    const EVIL: &str = "</details><script>alert(1)</script> *a* `b` ``` $x$ :smile: @me #1\nnext";
    const B: &str = "x</summary><b>&amp;";
    let sheet_evil = format!("sheet/{EVIL}");
    let r = Report {
        a: rev("a", "a"),
        b: rev(B, "b"),
        root: b".".to_vec(),
        problems: vec![problem(B, false, EVIL, EVIL)],
        findings: vec![FindingsChange {
            package: "step09".to_owned(),
            check: "codes".to_owned(),
            appeared: vec![format!("```` {EVIL}")],
            ..FindingsChange::default()
        }],
        changes: vec![
            Change {
                rank: Rank::BytesChanged,
                input: "sheet/x".to_owned(),
                test: "calc".to_owned(),
                before: format!("passed {EVIL}").into_bytes(),
                after: format!("passed {EVIL}").into_bytes(),
                gap: Text(vec![seg(EVIL, "https://example.com/a b<c>(d)\n")]),
                files: vec![FileChange {
                    path: format!("out {EVIL}"),
                    how: "added".to_owned(),
                    diff: vec![line(b'+', "x")],
                    added: 1,
                    ..FileChange::default()
                }],
                ..Change::default()
            },
            Change {
                rank: Rank::Appeared,
                input: sheet_evil.clone(),
                test: EVIL.to_owned(),
                after: b"passed".to_vec(),
                ..Change::default()
            },
            Change {
                rank: Rank::Appeared,
                input: sheet_evil,
                test: "calc".to_owned(),
                after: format!("passed {EVIL}").into_bytes(),
                gap: plain(EVIL),
                ..Change::default()
            },
        ],
        ..Report::default()
    };
    let got = markdown(&r, &opts());
    for want in [
        "<details><summary>1 problem at <code>x&lt;/summary&gt;&lt;b&gt;&amp;amp;</code> (<code>b</code>)</summary>\n",
        "From `a` to `x</summary><b>&amp;` (`b`)",
        "- `sheet/x` `calc`: ```` passed </details><script>alert(1)</script> *a* `b` ``` $x$ :smile: @me #1 next ````\n",
        "  - ```` out </details><script>alert(1)</script> *a* `b` ``` $x$ :smile: @me #1 next ```` added, +1 -0\n",
        "- ```` </details><script>alert(1)</script> *a* `b` ``` $x$ :smile: @me #1 next ````: \\<\\/details\\>\\<script\\>alert\\(1\\)\\<\\/script\\> \\*a\\* \\`b\\` \\`\\`\\` \\$x\\$ \\:smile\\: \\@me \\#1 next\n",
        "  - Known gap: [\\<\\/details\\>",
        "](<https://example.com/a%20b%3Cc%3E(d)%0A>)",
        "`````diff\n+ ```` </details><script>alert(1)</script> *a* `b` ``` $x$ :smile: @me #1\nnext\n`````\n",
        concat!(
            "- ```` sheet/</details><script>alert(1)</script> *a* `b` ``` $x$ :smile: @me #1 next ````: ```` </details><script>alert(1)</script> *a* `b` ``` $x$ :smile: @me #1 next ````\n",
            "- ```` sheet/</details><script>alert(1)</script> *a* `b` ``` $x$ :smile: @me #1 next ```` `calc`: ```` passed </details><script>alert(1)</script> *a* `b` ``` $x$ :smile: @me #1 next ````, known gap: \\<\\/details\\>",
        ),
    ] {
        assert!(
            got.contains(want),
            "the report lacks\n{want}\nIt is:\n{got}"
        );
    }
    let (n, ends) = (
        got.matches("<details>").count(),
        got.matches("</details>").count(),
    );
    assert!(
        n + 8 == ends,
        "the report has {n} details tags and {ends} end tags, where the archive's text adds eight end tags, each escaped or in code:\n{got}"
    );
}

/// Go: TestMDCodeBlank. It records a known gap, #130: a code span of an
/// empty string is two backticks, which Markdown reads as no code span, and
/// one of spaces alone keeps its padding. No caller passes either today.
/// What is right is a span that reads as the string; a fix makes this test
/// require it.
#[test]
fn test_md_code_blank() {
    for (input, want) in [("", "``"), ("   ", "`     `")] {
        let got = md_code(input.as_bytes());
        assert!(
            got == want.as_bytes(),
            "md_code({input:?}) is {:?}, where today it is {want:?} (#130). If #130 is fixed, make this test require a span that reads as the string.",
            String::from_utf8_lossy(&got)
        );
    }
}

/// Go: TestWriteMarkdownZeroCap. It records a known gap, #130: options
/// with no view and no cap, as their default has, cap the report at 0
/// bytes, so write_markdown fails, writing nothing, though
/// DEFAULT_MAX_BYTES exists. Only the command sets the options today, and
/// it always sets the cap. What is right is undecided: a zero cap that
/// means the default, or one refused as unset.
#[test]
fn test_write_markdown_zero_cap() {
    let mut b = Vec::new();
    let err = md_report().write_markdown(&mut b, &MarkdownOptions::default());
    assert!(
        err.is_err() && b.is_empty(),
        "with no cap, write_markdown wrote {} bytes and returned {err:?}, where today it fails, writing nothing (#130). If #130 is fixed, make this test require what it decides.",
        b.len()
    );
}

/// Go: TestWriteMarkdownAppearedCrowdsNothingOut. A change that adds many
/// hypercases, each with a long outcome and long files, leaves the report room
/// for the changes to hypercases that existed. Those come first; the hypercases that
/// appeared come last, one line per input naming its tests, without their
/// outcomes or files, so 400 of them fit under the cap, and a bytes changed
/// hypercase is shown whole.
#[test]
fn test_write_markdown_appeared_crowds_nothing_out() {
    let long = "A1 =B1 + C1 ".repeat(7);
    let added: Vec<diff::Line> = (0..60).map(|_| line(b'+', &long)).collect();
    let outcome = format!(
        "passed; reads {}",
        "circular dangling malformed ".repeat(10)
    );
    let tests = ["calc", "evaluate", "format", "parse", "resolve"];
    let mut r = Report {
        a: rev("main", "main"),
        b: rev("HEAD", "HEAD"),
        root: b"step09".to_vec(),
        ..Report::default()
    };
    for i in 0..80 {
        for test in tests {
            r.changes.push(Change {
                rank: Rank::Appeared,
                input: format!("sheet/new{i:02}"),
                test: test.to_owned(),
                after: outcome.as_bytes().to_vec(),
                inputs: "added".to_owned(),
                files: vec![FileChange {
                    path: "stdout.txt".to_owned(),
                    how: "added".to_owned(),
                    diff: added.clone(),
                    added: added.len(),
                    ..FileChange::default()
                }],
                ..Change::default()
            });
        }
    }
    r.changes.push(Change {
        rank: Rank::BytesChanged,
        input: "sheet/loop".to_owned(),
        test: "calc".to_owned(),
        before: b"passed; codes S201".to_vec(),
        after: b"passed; codes S201".to_vec(),
        files: vec![FileChange {
            path: "error.txt".to_owned(),
            how: "changed".to_owned(),
            diff: vec![line(b'-', "A1 -> B1"), line(b'+', "cycle: A1 -> B1")],
            added: 1,
            removed: 1,
            ..FileChange::default()
        }],
        ..Change::default()
    });
    // Go: slices.SortStableFunc by rank; sort_by_key is stable.
    r.changes.sort_by_key(|ch| ch.rank);
    let got = markdown(&r, &opts());
    let mut wants = vec![
        "0 hypercases fail · 1 hypercase changed · 400 hypercases appeared\n".to_owned(),
        "<details><summary>1 hypercase changed: 1 bytes changed</summary>\n\n**bytes changed: 1**\n\n- `sheet/loop` `calc`: `passed; codes S201`\n  - `error.txt` changed, +1 -1\n".to_owned(),
        "<details><summary>400 hypercases appeared</summary>\n\n".to_owned(),
    ];
    for i in 0..80 {
        wants.push(format!(
            "- `sheet/new{i:02}`: `calc`, `evaluate`, `format`, `parse`, `resolve`\n"
        ));
    }
    let missing: Vec<&String> = wants.iter().filter(|w| !got.contains(*w)).collect();
    assert!(
        missing.is_empty(),
        "the report lacks {missing:?}; the report, {} bytes:\n{}",
        got.len(),
        &got[..got.len().min(1500)]
    );
    assert!(
        !got.contains("details stop here") && !got.contains(&long) && !got.contains(&outcome),
        "the report is cut, or shows an appeared hypercase's outcome or file, in {} bytes",
        got.len()
    );
}

/// Go: TestWriteMarkdownNoFileLines. The Markdown report shows no line of
/// a hypercase's files, nor of their reverse maps, under any rank: each file is
/// its path, how it changed, how many lines it adds and removes and
/// whether its reverse map changed too, or, for a file whose reverse map
/// alone changed, that it did. The change commits every such file, and the
/// page and the view show its lines.
#[test]
fn test_write_markdown_no_file_lines() {
    let lines = vec![
        line(b'-', "a file's removed line"),
        line(b'+', "a file's added line"),
        line(b' ', "a file's context line"),
        line(diff::SKIP, ""),
    ];
    let ranges = vec![
        range(b'-', "sheet/A1 1-1 a map's removed range"),
        range(b'+', "sheet/A1 1-2 a map's added range"),
    ];
    let files = |how: &str| {
        vec![
            FileChange {
                path: "error.txt".to_owned(),
                how: how.to_owned(),
                diff: lines.clone(),
                added: 1,
                removed: 1,
                ranges: ranges.clone(),
                ..FileChange::default()
            },
            FileChange {
                path: "via/import/go/sheet/A1".to_owned(),
                product: true,
                how: how.to_owned(),
                diff: lines.clone(),
                added: 1,
                removed: 1,
                ..FileChange::default()
            },
            FileChange {
                path: "stdout.txt".to_owned(),
                how: RANGES_ONLY.to_owned(),
                ranges: ranges.clone(),
                ..FileChange::default()
            },
        ]
    };
    let mut r = Report {
        a: rev("main", "main"),
        b: rev("HEAD", "HEAD"),
        root: b"step09".to_vec(),
        ..Report::default()
    };
    for rank in [
        Rank::OutcomeChanged,
        Rank::Disappeared,
        Rank::BytesChanged,
        Rank::RangesChanged,
        Rank::Appeared,
    ] {
        r.changes.push(Change {
            rank,
            input: format!("sheet/{}", rank.to_string().replace(' ', "-")),
            test: "calc".to_owned(),
            before: b"passed".to_vec(),
            after: b"passed warned".to_vec(),
            inputs: "changed".to_owned(),
            files: files("changed"),
            ..Change::default()
        });
    }
    let got = markdown(&r, &opts());
    for never in ["a file's", "a map's", "```"] {
        assert!(!got.contains(never), "the report shows {never:?}:\n{got}");
    }
    for want in [
        concat!(
            "- `sheet/bytes-changed` `calc`: `passed warned`\n",
            "  - `error.txt` changed, +1 -1, and its reverse map changed\n",
            "  - `via/import/go/sheet/A1` changed, +1 -1\n",
            "  - `stdout.txt`: its reverse map changed\n",
            "  - Its inputs file changed\n",
        ),
        "- `sheet/appeared`: `calc`\n",
    ] {
        assert!(
            got.contains(want),
            "the report lacks\n{want}\nIt is:\n{got}"
        );
    }
}

/// Go: TestWriteMarkdownAppearedStates. An appeared hypercase that no gap
/// marks is listed by its test, with its outcome's state where that isn't
/// passed, so a new input that stops at a morphism reads otherwise than
/// one whose hypercases all pass, though its outcomes are left out.
#[test]
fn test_write_markdown_appeared_states() {
    let mut r = Report {
        a: rev("main", "main"),
        b: rev("HEAD", "HEAD"),
        root: b"step09".to_vec(),
        ..Report::default()
    };
    for (test, outcome) in [
        (
            "calc",
            "passed; codes S101; reads circular dangling malformed",
        ),
        ("evaluate", "stopped parse"),
        ("format", "skipped no formulas"),
        ("parse", "passed; codes S101; reads malformed"),
        ("resolve", "failed"),
    ] {
        r.changes.push(Change {
            rank: Rank::Appeared,
            input: "sheet/empty".to_owned(),
            test: test.to_owned(),
            after: outcome.as_bytes().to_vec(),
            ..Change::default()
        });
    }
    let got = markdown(&r, &opts());
    const WANT: &str = "- `sheet/empty`: `calc`, `evaluate` (stopped), `format` (skipped), `parse`, `resolve` (failed)\n";
    assert!(
        got.contains(WANT),
        "the report lacks\n{WANT}\nIt is:\n{got}"
    );
}

/// Rust-only: prose, code spans, a summary's code and a link's destination
/// take bytes that aren't UTF-8, line breaks and control characters as Go
/// does. Prose reads each byte that starts no valid character as U+FFFD;
/// the rest keep every byte, but for what each escapes. Each want is what
/// Go 1.27.3 gives through markdown.go's mdEscape, mdCode, htmlCode and
/// mdURL.
#[test]
fn test_md_bytes() {
    let inputs: [&[u8]; 6] = [
        b"a\xe2\x82b",
        b"\xf0\x9f\x98.",
        b"\xff\xe2\x82\xac!",
        b"\xc3\xa9\xc3",
        b"x\x0d\x0ay\x0a\x0dz\x0dw\x0a",
        b"\x00\x01 \x7f",
    ];
    let escaped: [&[u8]; 6] = [
        b"a\xef\xbf\xbd\xef\xbf\xbdb",
        b"\xef\xbf\xbd\xef\xbf\xbd\xef\xbf\xbd\\.",
        b"\xef\xbf\xbd\xe2\x82\xac\\!",
        b"\xc3\xa9\xef\xbf\xbd",
        b"x y  z w ",
        b"\x00\x01 \x7f",
    ];
    let code: [&[u8]; 6] = [
        b"`a\xe2\x82b`",
        b"`\xf0\x9f\x98.`",
        b"`\xff\xe2\x82\xac!`",
        b"`\xc3\xa9\xc3`",
        b"` x y  z w  `",
        b"`\x00\x01 \x7f`",
    ];
    let html: [&[u8]; 6] = [
        b"<code>a\xe2\x82b</code>",
        b"<code>\xf0\x9f\x98.</code>",
        b"<code>\xff\xe2\x82\xac!</code>",
        b"<code>\xc3\xa9\xc3</code>",
        b"<code>x y  z w </code>",
        b"<code>\x00\x01 \x7f</code>",
    ];
    let url: [&[u8]; 6] = [
        b"<a\xe2\x82b>",
        b"<\xf0\x9f\x98.>",
        b"<\xff\xe2\x82\xac!>",
        b"<\xc3\xa9\xc3>",
        b"<x%0D%0Ay%0A%0Dz%0Dw%0A>",
        b"<%00%01%20%7F>",
    ];
    for (i, s) in inputs.into_iter().enumerate() {
        assert_eq!(md_escape(s), escaped[i], "md_escape({s:?})");
        assert_eq!(md_code(s), code[i], "md_code({s:?})");
        assert_eq!(html_code(s), html[i], "html_code({s:?})");
        assert_eq!(md_url(s), url[i], "md_url({s:?})");
    }
    assert_eq!(
        html_code(b"<a href=\"x\">&'</a>"),
        b"<code>&lt;a href=&#34;x&#34;&gt;&amp;&#39;&lt;/a&gt;</code>"
    );
    assert_eq!(
        md_url(b"https://x/a b<c>(d)\\e\x7f\x80"),
        b"<https://x/a%20b%3Cc%3E(d)%5Ce%7F\x80>"
    );
    let ascii: Vec<u8> = (0x20..0x7f).collect();
    assert_eq!(
        md_escape(&ascii),
        b" \\!\\\"\\#\\$\\%\\&\\'\\(\\)\\*\\+\\,\\-\\.\\/0123456789\\:\\;\\<\\=\\>\\?\\@ABCDEFGHIJKLMNOPQRSTUVWXYZ\\[\\\\\\]\\^\\_\\`abcdefghijklmnopqrstuvwxyz\\{\\|\\}\\~",
        "md_escape of printable ASCII"
    );
}
