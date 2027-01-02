// Ported from github.com/sdboyer/hypercase/internal/report/report_test.go (47c280d9).
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

use std::collections::BTreeMap;

use super::super::load::{HypercaseKey, InputKey, Snapshot, declare, load_harnessed};
use super::super::{
    DEFAULT_MAX_BYTES, Inputs, Map, MarkdownOptions, Segment, Text, describe, matrices, new_linker,
};
use super::{
    COMMAND, Change, FileChange, Located, Rank, Report, Rev, changes, variant_gap_changes,
};
use crate::archive::TestId;
use crate::internal::diff;
use crate::internal::registry::{
    self, Format, INPUTS_ALL, IssueLink, Output, Path, Registry, Suite, TypeName, Update,
};
use crate::internal::root::top_dir;
use crate::toolchain::LANG;

/// Go: TestChangeClosedGap. A changed hypercase that a gap marks at A, and that
/// no gap marks at B, whose outcome there says passed, shows A's gap as the
/// gap the change closed, with its link, and no gap at B. The test compares
/// the whole change, so the gap is in `closed` and nowhere else.
#[test]
fn test_change_closed_gap() {
    let a = closing_at(
        "a",
        "A1 is a negative number.\n-- in/sheet/A1 --\n-3\n-- gaps --\nparse/go A negative number is valid. Waits on sheets#3.\n-- out/parse/go/error.txt --\nA1: unexpected \"-\"\n-- out/parse/go/inputs --\nerror.txt\n-- out/parse/go/outcome --\nfailed\ncodes S101\n",
    );
    let b = closing_at(
        "b",
        "A1 is a negative number.\n-- in/sheet/A1 --\n-3\n-- out/parse/go/inputs --\n-- out/parse/go/outcome --\npassed\n",
    );
    let marked = HypercaseKey {
        c: InputKey::base("sheet", "negative"),
        test: TestId::new("parse", LANG.go),
    };
    assert!(
        a.gaps.len() == 1 && a.gaps.contains_key(&marked),
        "at a, the gaps mark {:?}, not negative's parse hypercase alone",
        a.gaps.keys().collect::<Vec<_>>()
    );
    let (links, bad) = new_linker(&b.links);
    assert!(bad.is_empty(), "{bad:?}");
    let got = changes(&a, &b, &b.flaws, &links);
    let seg = |text: &str, url: &str| Segment {
        text: text.as_bytes().to_vec(),
        url: url.as_bytes().to_vec(),
    };
    let want = vec![Change {
        rank: Rank::OutcomeChanged,
        input: "sheet/negative".to_owned(),
        test: "parse/go".to_owned(),
        test_id: TestId::new("parse", LANG.go),
        before: b"failed; codes S101".to_vec(),
        after: b"passed".to_vec(),
        files: vec![FileChange {
            path: "error.txt".to_owned(),
            how: "removed".to_owned(),
            diff: vec![diff::Line {
                kind: b'-',
                text: r#"A1: unexpected "-""#.to_owned(),
                ..diff::Line::default()
            }],
            removed: 1,
            inputs: Some(Inputs {
                maps: [
                    Some(Map {
                        at: "a".to_owned(),
                        ..Map::default()
                    }),
                    None,
                ],
                ..Inputs::default()
            }),
            ..FileChange::default()
        }],
        inputs: "changed".to_owned(),
        closed: Text(vec![
            seg("A negative number is valid. Waits on ", ""),
            seg("sheets#3", "https://example.com/sheets/issues/3"),
            seg(".", ""),
        ]),
        ..Change::default()
    }];
    assert_eq!(got, want, "the changes differ");
}

/// Go: TestChangeNoClosedGap. A change closes no gap where a line still
/// marks the hypercase at B, even where its test passed there; where its outcome
/// at B says other than passed, as when the line went and the hypercase still
/// fails, or the hypercase is gone; or where A's line marked no known gap: on a
/// hypercase that ran nothing, on one whose test passed, a gap already closed,
/// which the run failed, or on no hypercase.
#[test]
fn test_change_no_closed_gap() {
    const HEAD: &str = "A1 is a negative number.\n-- in/sheet/A1 --\n-3\n";
    let failed_a = format!(
        "{HEAD}-- gaps --\nparse/go Waits on sheets#3.\n-- out/parse/go/error.txt --\nA1: unexpected \"-\"\n-- out/parse/go/inputs --\nerror.txt\n-- out/parse/go/outcome --\nfailed\ncodes S101\n"
    );
    for (name, a, b) in [
        (
            "the line reworded, the hypercase passing",
            failed_a.clone(),
            format!(
                "{HEAD}-- gaps --\nparse/go Still waits on sheets#3.\n-- out/parse/go/inputs --\n-- out/parse/go/outcome --\npassed\n"
            ),
        ),
        (
            "the line reworded, the hypercase failing",
            failed_a.clone(),
            format!(
                "{HEAD}-- gaps --\nparse/go Still waits on sheets#3.\n-- out/parse/go/error.txt --\nA1: unexpected \"-\"\n-- out/parse/go/inputs --\nerror.txt\n-- out/parse/go/outcome --\nfailed\ncodes S102\n"
            ),
        ),
        (
            "the line gone, the hypercase failing",
            failed_a.clone(),
            format!(
                "{HEAD}-- out/parse/go/error.txt --\nA1: no\n-- out/parse/go/inputs --\nerror.txt\n-- out/parse/go/outcome --\nfailed\ncodes S101\n"
            ),
        ),
        (
            "the line gone, the hypercase panicking",
            failed_a.clone(),
            format!("{HEAD}-- out/parse/go/inputs --\n-- out/parse/go/outcome --\npanicked\n"),
        ),
        (
            "the hypercase gone",
            failed_a.clone(),
            "A1 is a negative number.\n-- in/sheet/A1 --\n-3\n".to_owned(),
        ),
        (
            "a line on a hypercase where the input stopped",
            format!(
                "{HEAD}-- gaps --\nparse/go Waits on sheets#3.\n-- out/parse/go/outcome --\nstopped import\n"
            ),
            format!("{HEAD}-- out/parse/go/inputs --\n-- out/parse/go/outcome --\npassed\n"),
        ),
        (
            "a line on a hypercase whose test passed",
            format!(
                "{HEAD}-- gaps --\nparse/go Waits on sheets#3.\n-- out/parse/go/inputs --\n-- out/parse/go/outcome --\npassed\n"
            ),
            format!(
                "{HEAD}-- out/parse/go/inputs --\n-- out/parse/go/outcome --\npassed\ncodes S1\n"
            ),
        ),
        (
            "a line on no hypercase",
            format!("{HEAD}-- gaps --\nparse/go Waits on sheets#3.\n"),
            format!("{HEAD}-- out/parse/go/inputs --\n-- out/parse/go/outcome --\npassed\n"),
        ),
    ] {
        let (a, b) = (closing_at("a", &a), closing_at("b", &b));
        let (links, bad) = new_linker(&b.links);
        assert!(bad.is_empty(), "{name}: {bad:?}");
        let chs = changes(&a, &b, &b.flaws, &links);
        assert!(
            chs.len() == 1,
            "{name}: {} changes, want 1: {chs:?}",
            chs.len()
        );
        assert!(
            chs[0].closed.0.is_empty(),
            "{name}: the change closes the gap {:?}, want none",
            chs[0].closed
        );
    }
}

/// Go: closingAt. Loads a revision of a corpus of one archive, negative,
/// with a test, parse, over it, and fails the test on a problem.
fn closing_at(name: &str, negative: &str) -> Snapshot {
    let reg = Registry {
        issue_links: vec![IssueLink {
            pattern: r"sheets#(\d+)".to_owned(),
            url: "https://example.com/sheets/issues/$1".to_owned(),
        }],
        formats: vec![Format {
            dir: "sheet".to_owned(),
            description: "A sheet.".to_owned(),
            ..Format::default()
        }],
        suites: vec![Suite {
            name: "parse".to_owned(),
            description: "Parses the sheet.".to_owned(),
            corpora: vec!["sheet".to_owned()],
            paths: vec![Path {
                corpus: "sheet".to_owned(),
                ..Path::default()
            }],
            probe: Some(false),
            ..Suite::default()
        }],
        ..Registry::default()
    };
    // Go's tree is an fstest.MapFS; a View is a tree of the files given.
    let tree = BTreeMap::from([(
        "testdata/sheet/negative.txtar".to_owned(),
        negative.as_bytes().to_vec(),
    )]);
    let d = declare(vec![(".", reg)]);
    let rev = Rev {
        name: name.to_owned(),
        ..Rev::default()
    };
    let s = load_harnessed(COMMAND, true, &rev, tree, &Located::at_workspace_root(), d)
        .unwrap_or_else(|err| panic!("{err}"));
    assert!(s.problems.is_empty(), "at {name}: {:?}", s.problems);
    s
}

/// The format of the sheet corpus, m.Sheet, as a Go registry records
/// it.
fn m_sheet() -> TypeName {
    TypeName {
        spelling: "m.Sheet".to_owned(),
        path: "example.com/m.Sheet".to_owned(),
    }
}

/// Go: TestReportVariantGap. A change that adds a gap marking a
/// perturbation's variant itself, and changes nothing else, shows it: the
/// text, under its heading, as a known gap added, with its text; the
/// Markdown, in its state's count and in its details; and the HTML page,
/// among the changes and on the variant's row of the matrix. A change that
/// removes it shows it removed, with its text at A. A change of the gap's
/// text alone shows it reworded, with its text at B, and a change of how
/// the run judges it, as unrecorded where the variant's in/ tree goes,
/// shows its state at B now.
#[test]
fn test_report_variant_gap() {
    let reg = Registry {
        issue_links: vec![IssueLink {
            pattern: r"sheets#(\d+)".to_owned(),
            url: "https://example.com/sheets/issues/$1".to_owned(),
        }],
        formats: vec![Format {
            dir: "sheet".to_owned(),
            description: "A sheet.".to_owned(),
            perturbations: vec![registry::Perturbation {
                name: "looped".to_owned(),
                description: "Puts A1 on a cycle.".to_owned(),
                owned: true,
                ..registry::Perturbation::default()
            }],
            ..Format::default()
        }],
        ..Registry::default()
    };
    const WITHOUT: &str =
        "A sheet.\n-- in/sheet/A1 --\n1\n-- perturbation/looped/go/in/sheet/A1 --\n=A1\n";
    let with = format!(
        "{WITHOUT}-- gaps --\nperturbation/looped/go * looped should make a cycle of two. Waits on sheets#4.\n"
    );
    let at = |name: &str, x: &str| {
        let tree = BTreeMap::from([("testdata/sheet/x.txtar".to_owned(), x.as_bytes().to_vec())]);
        let rev = Rev {
            name: name.to_owned(),
            commit: format!("{name}0000000000"),
        };
        let s = load_harnessed(
            COMMAND,
            true,
            &rev,
            tree,
            &Located::at_workspace_root(),
            declare(vec![(".", reg.clone())]),
        )
        .unwrap_or_else(|err| panic!("{err}"));
        assert!(s.problems.is_empty(), "at {name}: {:?}", s.problems);
        s
    };
    let report = |a: Snapshot, mut b: Snapshot| {
        let links = b.linker();
        let mut r = Report {
            a: a.rev.clone(),
            b: b.rev.clone(),
            root: b".".to_vec(),
            ..Report::default()
        };
        r.variant_gaps = variant_gap_changes(&a, &b, &links);
        r.changes = changes(&a, &b, &b.flaws, &links);
        r.matrices = matrices(&b, &r.changes, &b.flaws, &links);
        r
    };
    const LOOPED: &str = "sheet/x/perturbation/looped/go";
    let added = report(at("a", WITHOUT), at("b", &with));
    let mut text = Vec::new();
    added.write_text(&mut text).expect("the text");
    assert_eq!(
        String::from_utf8_lossy(&text),
        format!(
            "variants' gaps changed\n  {LOOPED}: known gap added: looped should make a cycle of two. Waits on sheets#4.\n"
        ),
        "the text"
    );
    let mut md = Vec::new();
    added
        .write_markdown(
            &mut md,
            &MarkdownOptions {
                max_bytes: DEFAULT_MAX_BYTES,
                ..MarkdownOptions::default()
            },
        )
        .expect("the Markdown");
    let md = String::from_utf8_lossy(&md);
    for want in [
        "0 hypercases fail · 0 hypercases changed · 1 variant's gap changed\n".to_owned(),
        format!(
            "<details><summary>1 variant's gap changed</summary>\n\n- `{LOOPED}`: known gap added: looped should make a cycle of two\\. Waits on [sheets\\#4](<https://example.com/sheets/issues/4>)\\.\n"
        ),
    ] {
        assert!(md.contains(&want), "the Markdown lacks\n{want}\nin\n{md}");
    }
    let mut page = Vec::new();
    added.write_html(&mut page).expect("the page");
    let page = String::from_utf8_lossy(&page);
    for want in [
        format!(
            "<div class=\"line\"><span class=\"input\">{LOOPED}</span></div>\n<p class=\"gap\"><span class=\"badge\">known gap added</span> looped should make a cycle of two."
        ),
        format!(
            "<span class=\"input\">{LOOPED}</span><div class=\"gap\"><span class=\"badge\">known gap</span> looped should make a cycle of two."
        ),
    ] {
        assert!(page.contains(&want), "the page lacks\n{want}");
    }
    let mut text = Vec::new();
    report(at("a", &with), at("b", WITHOUT))
        .write_text(&mut text)
        .expect("the text");
    assert_eq!(
        String::from_utf8_lossy(&text),
        format!(
            "variants' gaps changed\n  {LOOPED}: known gap removed: looped should make a cycle of two. Waits on sheets#4.\n"
        ),
        "where the gap goes, the text"
    );
    let reworded = format!(
        "{WITHOUT}-- gaps --\nperturbation/looped/go * looped should make a cycle of three. Waits on sheets#4.\n"
    );
    let mut text = Vec::new();
    report(at("a", &with), at("b", &reworded))
        .write_text(&mut text)
        .expect("the text");
    assert_eq!(
        String::from_utf8_lossy(&text),
        format!(
            "variants' gaps changed\n  {LOOPED}: known gap reworded: looped should make a cycle of three. Waits on sheets#4.\n"
        ),
        "where the gap's text changes, the text"
    );
    const UNRECORDED: &str = "A sheet.\n-- in/sheet/A1 --\n1\n-- gaps --\nperturbation/looped/go * looped should make a cycle of two. Waits on sheets#4.\n";
    let mut text = Vec::new();
    report(at("a", &with), at("b", UNRECORDED))
        .write_text(&mut text)
        .expect("the text");
    assert_eq!(
        String::from_utf8_lossy(&text),
        format!(
            "variants' gaps changed\n  {LOOPED}: unrecorded gap now: looped should make a cycle of two. Waits on sheets#4.\n"
        ),
        "where the variant's in/ tree goes, the text"
    );
}

/// Go: TestDescribeOutputsOfOnePattern. A test's output declarations come
/// by pattern, and those of one pattern as their registry lists them, since
/// the registry's parser takes a test that declares one pattern more than
/// once. Here B's registry lists its declarations by pattern, as an update
/// writes them, and A's of a pattern B lacks come after them, so the
/// declarations reach the sort out of order, and each pattern's keep their
/// registry's order.
#[test]
fn test_describe_outputs_of_one_pattern() {
    let at = |name: &str, patterns: &[&str]| -> (Snapshot, Vec<String>) {
        let mut outputs = Vec::new();
        let mut described = Vec::new();
        for p in patterns {
            for i in 0..5 {
                let d = format!("Declaration {} of {p} at {name}.", i + 1);
                outputs.push(Output {
                    pattern: (*p).to_owned(),
                    description: d.clone(),
                    inputs: INPUTS_ALL.to_owned(),
                });
                described.push(format!("{p}: {d}"));
            }
        }
        let reg = registry::parse(
            &Registry {
                corpus_root: top_dir(),
                test_files: vec!["tests/x.rs".to_owned()],
                update: Update {
                    dir: top_dir(),
                    command: "M_UPDATE_GOLDEN=1 cargo test --workspace".to_owned(),
                },
                formats: vec![Format {
                    dir: "sheet".to_owned(),
                    description: "A sheet.".to_owned(),
                    r#type: m_sheet(),
                    ..Format::default()
                }],
                suites: vec![Suite {
                    name: "parse".to_owned(),
                    description: "Parses the sheet.".to_owned(),
                    consumes: m_sheet(),
                    corpora: vec!["sheet".to_owned()],
                    paths: vec![Path {
                        corpus: "sheet".to_owned(),
                        ..Path::default()
                    }],
                    outputs,
                    probe: Some(false),
                    ..Suite::default()
                }],
                ..Registry::default()
            }
            .marshal(),
        )
        .unwrap_or_else(|err| panic!("{err}"));
        let d = declare(vec![(".", reg)]);
        let rev = Rev {
            name: name.to_owned(),
            ..Rev::default()
        };
        let s = load_harnessed(
            COMMAND,
            true,
            &rev,
            BTreeMap::new(),
            &Located::at_workspace_root(),
            d.clone(),
        )
        .unwrap_or_else(|err| panic!("{err}"));
        (s, described)
    };
    let (a, only_a) = at("a", &["y.txt"]);
    let (b, at_b) = at("b", &["x.txt", "z.txt"]);
    let (links, bad) = new_linker(&[]);
    assert!(bad.is_empty(), "{bad:?}");
    let (corpora, _) = describe(&a, &b, &links);
    let got: Vec<String> = corpora[0].tests[0]
        .outputs
        .iter()
        .map(|o| {
            let plain: Vec<u8> = o
                .described
                .description
                .0
                .iter()
                .flat_map(|s| s.text.iter().copied())
                .collect();
            format!("{}: {}", o.described.name, String::from_utf8_lossy(&plain))
        })
        .collect();
    let want: Vec<String> = [&at_b[..5], &only_a[..], &at_b[5..]].concat();
    assert_eq!(got, want, "the output declarations differ");
}

/// Go: TestChangeGapClosed. A changed hypercase whose test passes at B under a
/// gap has the gap marked closed, as the shared judgement says; one that
/// ran nothing at B has it marked misplaced; and one whose test fails under
/// the gap has it as a known gap, marked neither. So does one skipped under
/// parse, which has no probe, though the run fails it, so it is no known
/// gap: a gap of this package's, #136, which this row records.
#[test]
fn test_change_gap_closed() {
    const HEAD: &str = "A1 is a negative number.\n-- in/sheet/A1 --\n-3\n";
    let a = closing_at(
        "a",
        &format!(
            "{HEAD}-- gaps --\nparse/go Waits on sheets#3.\n-- out/parse/go/error.txt --\nA1: unexpected \"-\"\n-- out/parse/go/inputs --\nerror.txt\n-- out/parse/go/outcome --\nfailed\ncodes S101\n"
        ),
    );
    for (name, b, closed, misplaced) in [
        (
            "passing",
            format!(
                "{HEAD}-- gaps --\nparse/go Waits on sheets#3.\n-- out/parse/go/inputs --\n-- out/parse/go/outcome --\npassed\n"
            ),
            true,
            false,
        ),
        (
            "stopped",
            format!(
                "{HEAD}-- gaps --\nparse/go Waits on sheets#3.\n-- out/parse/go/outcome --\nstopped import\n"
            ),
            false,
            true,
        ),
        (
            "skipped, no probe",
            format!(
                "{HEAD}-- gaps --\nparse/go Waits on sheets#3.\n-- out/parse/go/inputs --\n-- out/parse/go/outcome --\nskipped no formulas\n"
            ),
            false,
            false,
        ),
        (
            "failing",
            format!(
                "{HEAD}-- gaps --\nparse/go Waits on sheets#3.\n-- out/parse/go/error.txt --\nA1: no\n-- out/parse/go/inputs --\nerror.txt\n-- out/parse/go/outcome --\nfailed\ncodes S101\n"
            ),
            false,
            false,
        ),
    ] {
        let b = closing_at("b", &b);
        let (links, bad) = new_linker(&b.links);
        assert!(bad.is_empty(), "{name}: {bad:?}");
        let chs = changes(&a, &b, &b.flaws, &links);
        assert!(
            chs.len() == 1
                && !chs[0].gap.0.is_empty()
                && chs[0].gap_closed == closed
                && chs[0].gap_misplaced == misplaced,
            "{name}: the changes are {chs:?}, want one with a gap, closed {closed}, misplaced {misplaced}"
        );
    }
}
