// Ported from github.com/sdboyer/hypercase/internal/report/html_test.go (95db1046).
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

use super::super::{Change, Rank, Report, Segment, Text};
use super::diff_line;
use crate::internal::diff;

/// Go: TestHTMLChangeGap. A changed case that a gaps line marks shows the
/// line under the change, marked as a known gap, with its issue linked.
#[test]
fn test_html_change_gap() {
    let seg = |text: &str, url: &str| Segment {
        text: text.as_bytes().to_vec(),
        url: url.as_bytes().to_vec(),
    };
    let r = Report {
        changes: vec![Change {
            rank: Rank::OutcomeChanged,
            input: "sheet/negative".to_owned(),
            test: "parse".to_owned(),
            before: b"failed; codes S101".to_vec(),
            after: b"passed".to_vec(),
            gap: Text(vec![
                seg("A negative number is valid. Waits on ", ""),
                seg("sheets#3", "https://example.com/sheets/issues/3"),
                seg(".", ""),
            ]),
            ..Change::default()
        }],
        ..Report::default()
    };
    let mut b = Vec::new();
    r.write_html(&mut b).unwrap_or_else(|err| panic!("{err}"));
    let page = String::from_utf8(b).expect("the page is UTF-8");
    const WANT: &str = "<p class=\"gap\"><span class=\"badge\">known gap</span> A negative number is valid. Waits on <a href=\"https://example.com/sheets/issues/3\">sheets#3</a>.</p>\n</li>";
    assert!(
        page.contains(WANT),
        "the page doesn't show the change's gap as\n{WANT}\nIt is:\n{page}"
    );
}

/// Go: TestHTMLOutcomeState. An outcome's line is styled by its state,
/// which a space or, where the state stands alone on its line in the
/// outcome file, a semicolon ends.
#[test]
fn test_html_outcome_state() {
    let r = Report {
        changes: vec![Change {
            rank: Rank::OutcomeChanged,
            input: "sheet/div".to_owned(),
            test: "calc".to_owned(),
            before: b"passed div-zero".to_vec(),
            after: b"failed; codes S202".to_vec(),
            ..Change::default()
        }],
        ..Report::default()
    };
    let mut b = Vec::new();
    r.write_html(&mut b).unwrap_or_else(|err| panic!("{err}"));
    let page = String::from_utf8(b).expect("the page is UTF-8");
    for want in [
        r#"<span class="outcome s-passed">passed div-zero</span>"#,
        r#"<span class="outcome s-failed">failed; codes S202</span>"#,
    ] {
        assert!(
            page.contains(want),
            "the page doesn't show the outcome as\n{want}\nIt is:\n{page}"
        );
    }
}

/// Go: TestDiffLine. The line for a stretch the diff can't align says how
/// many lines it leaves out of each side, and, as a removed or added line
/// does, which of its sides leaves out a last line with no final newline.
#[test]
fn test_diff_line() {
    const NOTE: &str =
        "  ... left out: 1 line before and 2 lines after, which the diff can't align";
    let unaligned = |old_no_newline: bool, new_no_newline: bool| diff::Line {
        kind: diff::UNALIGNED,
        old: 1,
        new: 2,
        old_no_newline,
        new_no_newline,
        ..diff::Line::default()
    };
    for (line, class, text) in [
        (unaligned(false, false), "unaligned", NOTE.to_owned()),
        (
            unaligned(true, false),
            "unaligned",
            format!("{NOTE}\n- \\ no final newline"),
        ),
        (
            unaligned(false, true),
            "unaligned",
            format!("{NOTE}\n+ \\ no final newline"),
        ),
        (
            unaligned(true, true),
            "unaligned",
            format!("{NOTE}\n- \\ no final newline\n+ \\ no final newline"),
        ),
        (
            diff::Line {
                kind: b'-',
                text: "a".to_owned(),
                no_newline: true,
                ..diff::Line::default()
            },
            "del",
            "- a\n- \\ no final newline".to_owned(),
        ),
    ] {
        let (got_class, got_text) = diff_line(&line);
        assert!(
            got_class == class && got_text == text,
            "{line:?}: got {got_class} {got_text:?}, want {class} {text:?}"
        );
    }
}

/// Go: TestHTMLChangeGapLabel. A changed case's gaps line is labelled as
/// the view labels it: a closed gap where the case's test passed, which the
/// run fails until the line goes; a misplaced gaps line where the case ran
/// nothing, which the run refuses; and a known gap otherwise.
#[test]
fn test_html_change_gap_label() {
    for (label, after, closed, misplaced) in [
        ("closed gap", "passed", true, false),
        ("misplaced gaps line", "stopped import", false, true),
        ("known gap", "failed; codes S102", false, false),
    ] {
        let r = Report {
            changes: vec![Change {
                rank: Rank::OutcomeChanged,
                input: "sheet/negative".to_owned(),
                test: "parse".to_owned(),
                before: b"failed; codes S101".to_vec(),
                after: after.as_bytes().to_vec(),
                gap: Text(vec![Segment {
                    text: b"A negative number is valid.".to_vec(),
                    url: Vec::new(),
                }]),
                gap_closed: closed,
                gap_misplaced: misplaced,
                ..Change::default()
            }],
            ..Report::default()
        };
        let mut b = Vec::new();
        r.write_html(&mut b)
            .unwrap_or_else(|err| panic!("{label}: {err}"));
        let page = String::from_utf8(b).expect("the page is UTF-8");
        let want = format!(
            "<p class=\"gap\"><span class=\"badge\">{label}</span> A negative number is valid.</p>"
        );
        assert!(
            page.contains(&want),
            "{label}: the page doesn't show the change's gap as\n{want}\nIt is:\n{page}"
        );
    }
}
