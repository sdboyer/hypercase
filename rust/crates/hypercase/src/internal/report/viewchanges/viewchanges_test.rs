// Ported from github.com/sdboyer/hypercase/internal/report/viewchanges_test.go (14b8f25f).
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

use std::collections::BTreeMap;

use super::super::html::diff_line;
use super::super::load::{declare, load};
use super::super::report::{Located, Rev};
use super::super::view::{VIEW_COMMAND, new_model};
use super::super::{FileChange, RANGES_ONLY, Rank};
use super::{view_changes, view_file};
use crate::archive::{InputId, TestId, View};
use crate::internal::diff;
use crate::internal::registry::{self, Check, IssueLink, Path, Registry, Suite, Type};
use crate::internal::view::{
    self, Excerpt, FILE_RANGES_ONLY, FindingsChange, Inputs, InputsMap, KIND_GAP, KIND_OUTCOME,
    KINDS, LINE_ADD, LINE_CTX, LINE_DEL, LINE_SKIP, LINE_UNALIGNED, Line, MARK_GAP, Segment,
};
use crate::toolchain::LANG;

/// Go: TestViewKinds. The view's kinds begin with every rank the report
/// names, by the names the report gives them, in its order, so a member
/// whose case the report ranks sorts as the report ranks the case, and no
/// rank sorts as a kind the view doesn't know; and the view's names of how
/// a file and a line changed are the report's.
#[test]
fn test_view_kinds() {
    // Every rank. Go counts them from its rank names; the match fails to
    // build where a rank is added and isn't listed here. Each rank's kind
    // is the one at the rank's place in the report's order, as Go indexes
    // the kinds by the rank, so a rank moved in that order fails too.
    let ranks = [
        Rank::OutcomeChanged,
        Rank::Disappeared,
        Rank::BytesChanged,
        Rank::RangesChanged,
        Rank::Appeared,
    ];
    for r in ranks {
        match r {
            Rank::OutcomeChanged
            | Rank::Disappeared
            | Rank::BytesChanged
            | Rank::RangesChanged
            | Rank::Appeared => {}
        }
    }
    for r in ranks {
        let i = r as usize;
        assert_eq!(
            KINDS[i],
            r.to_string(),
            "the view's kind {i}, and the report's rank {i}"
        );
    }
    assert_eq!(
        FILE_RANGES_ONLY, RANGES_ONLY,
        "the view's file ranges only, and the report's"
    );
    for (kind, want) in [
        (b'+', LINE_ADD),
        (b'-', LINE_DEL),
        (b' ', LINE_CTX),
        (diff::SKIP, LINE_SKIP),
        (diff::UNALIGNED, LINE_UNALIGNED),
    ] {
        let l = diff::Line {
            kind,
            ..diff::Line::default()
        };
        assert_eq!(
            diff_line(&l).0,
            want,
            "a diff line of kind {:?}: the report's class, and the view's kind",
            char::from(kind)
        );
    }
}

/// A revision of the TestViewChanges tree, of the archive negative and the
/// findings given, and, at a, the archive stray. Go: TestViewChanges' at.
fn at(
    d: &registry::Declared,
    name: &str,
    negative: &str,
    findings: &str,
) -> super::super::load::Snapshot {
    let mut files = BTreeMap::from([
        (
            "testdata/sheet/negative.txtar".to_owned(),
            negative.as_bytes().to_vec(),
        ),
        (
            "testdata/checks/names.txt".to_owned(),
            findings.as_bytes().to_vec(),
        ),
    ]);
    if name == "a" {
        files.insert(
            "testdata/sheet/stray.txtar".to_owned(),
            b"A stray.\n-- in/sheet/A1 --\n1\n-- out/parse/go/stdout.txt --\n1\n".to_vec(),
        );
    }
    let rev = Rev {
        name: name.to_owned(),
        ..Rev::default()
    };
    load(
        VIEW_COMMAND,
        true,
        &rev,
        &View::new(files),
        &Located::at_workspace_root(),
        d.clone(),
    )
    .unwrap_or_else(|err| panic!("{err}"))
}

/// A segment of text, linked to the URL, or to none where it is empty.
fn segment(text: &str, url: &str) -> Segment {
    Segment {
        text: text.to_owned(),
        url: url.to_owned(),
    }
}

/// A line of a kind.
fn line(kind: &str, text: &str) -> Line {
    Line {
        kind: kind.to_owned(),
        text: text.to_owned(),
    }
}

/// Go: TestViewChanges. A view's changes have the report's change of each
/// case, in the member of its hypercase, its file with the section that
/// contains it, its diff and its input lines; a known gap the change
/// closes, which the report shows none of (hypercase#51), as the member's;
/// the base's problems; and the findings changes.
#[test]
fn test_view_changes() {
    let reg = Registry {
        format: registry::FORMAT,
        issue_links: vec![IssueLink {
            pattern: r"sheets#(\d+)".to_owned(),
            url: "https://example.com/sheets/issues/$1".to_owned(),
        }],
        types: vec![Type {
            dir: "sheet".to_owned(),
            description: "A sheet.".to_owned(),
            r#type: registry::TypeName {
                spelling: "a.Sheet".to_owned(),
                path: "a.Sheet".to_owned(),
            },
            ..Type::default()
        }],
        suites: vec![Suite {
            name: "parse".to_owned(),
            description: "Parses the sheet.".to_owned(),
            consumes: registry::TypeName {
                spelling: "a.Sheet".to_owned(),
                path: "a.Sheet".to_owned(),
            },
            corpora: vec!["sheet".to_owned()],
            paths: vec![Path {
                corpus: "sheet".to_owned(),
                ..Path::default()
            }],
            probe: Some(false),
            ..Suite::default()
        }],
        checks: Some(vec![Check {
            name: "names".to_owned(),
            description: "Checks the names.".to_owned(),
            ..Check::default()
        }]),
        ..Registry::default()
    };
    let d = declare(vec![(".", reg)]);
    let a = at(
        &d,
        "a",
        "A1 is a negative number.\n-- in/sheet/A1 --\n-3\n-- gaps --\nparse/go A negative number is valid. Waits on sheets#3.\n-- out/parse/go/error.txt --\nA1: unexpected \"-\"\n-- out/parse/go/failure --\nparse refused a negative number\n-- out/parse/go/inputs --\nerror.txt\n  in/sheet/A1\n-- out/parse/go/outcome --\nfailed\ncodes S101\n",
        "sheet/negative is negative\n",
    );
    let mut b = at(
        &d,
        "b",
        "A1 is a negative number.\n-- in/sheet/A1 --\n-3\n-- out/parse/go/inputs --\n-- out/parse/go/outcome --\npassed\n",
        "",
    );
    let links = b.linker();
    let (am, mut bm) = (new_model(&a, &links), new_model(&b, &links));
    let ch = view_changes(&a, &b, &am, &mut bm, &links);
    // stray, which only the base has, is a hypercase too, after negative's.
    assert!(
        ch.hypercases.len() == 2
            && ch.hypercases[0].archive == "testdata/sheet/negative.txtar"
            && ch.hypercases[0].members.len() == 1,
        "hypercases {:?}, want negative × parse's, then stray's",
        ch.hypercases
    );
    let m = &ch.hypercases[0].members[0];
    assert!(
        m.input == "sheet/negative"
            && m.kinds == [KIND_OUTCOME, KIND_GAP]
            && m.mark == MARK_GAP
            && plain_text(&m.from_gap) == "A negative number is valid. Waits on sheets#3."
            && m.from_gap.len() == 3
            && m.from_gap[1].url == "https://example.com/sheets/issues/3",
        "negative under parse: {m:?}, want outcome changed, its known gap closed, with its link, marked gap"
    );
    let want = vec![
        view::FileChange {
            path: "error.txt".to_owned(),
            section: "out/parse/go/error.txt".to_owned(),
            how: "removed".to_owned(),
            diff: vec![line(LINE_DEL, r#"- A1: unexpected "-""#)],
            removed: 1,
            inputs: Some(Inputs {
                maps: [
                    Some(InputsMap {
                        at: "a".to_owned(),
                        ranges: true,
                        ..InputsMap::default()
                    }),
                    None,
                ],
                excerpts: vec![Excerpt {
                    section: "in/sheet/A1".to_owned(),
                    at: vec!["a".to_owned()],
                    lines: vec![line(LINE_CTX, "   1  -3")],
                    ..Excerpt::default()
                }],
                ..Inputs::default()
            }),
            ..view::FileChange::default()
        },
        view::FileChange {
            path: "failure".to_owned(),
            section: "out/parse/go/failure".to_owned(),
            how: "removed".to_owned(),
            diff: vec![line(LINE_DEL, "- parse refused a negative number")],
            removed: 1,
            ..view::FileChange::default()
        },
    ];
    assert_eq!(m.files, want, "negative under parse's files");
    assert!(
        ch.problems.len() == 1
            && ch.problems[0].r#where == "testdata/sheet/stray.txtar, out/parse/go/",
        "the base's problems {:?}, want stray's case with no outcome file",
        ch.problems
    );
    let want = vec![FindingsChange {
        package: ".".to_owned(),
        check: "names".to_owned(),
        description: vec![segment("Checks the names.", "")],
        disappeared: vec!["sheet/negative is negative".to_owned()],
        appeared: Vec::new(),
    }];
    assert_eq!(ch.findings, want, "findings");
}

/// Go: TestViewFile. A changed file's section is under its input's prefix,
/// in its test's out/ directory, or, for a file of a file converter's
/// product, in its via/ directory, an output under a directory named via/
/// included.
#[test]
fn test_view_file() {
    for (path, product, input, test, section) in [
        (
            "error.txt",
            false,
            InputId::BASE,
            "parse",
            "out/parse/go/error.txt",
        ),
        (
            "tables/a.csv",
            false,
            InputId::variant("two"),
            "calc",
            "variant/two/out/calc/go/tables/a.csv",
        ),
        (
            "via/import/go/sheet/A1",
            true,
            InputId::perturbation("t", LANG.go),
            "import",
            "perturbation/t/go/via/import/go/sheet/A1",
        ),
        (
            "via.txt",
            false,
            InputId::BASE,
            "calc",
            "out/calc/go/via.txt",
        ),
        (
            "via/notes.txt",
            false,
            InputId::BASE,
            "calc",
            "out/calc/go/via/notes.txt",
        ),
        (
            "via/calc/x",
            false,
            InputId::BASE,
            "calc",
            "out/calc/go/via/calc/x",
        ),
    ] {
        let f = FileChange {
            path: path.to_owned(),
            product,
            ..FileChange::default()
        };
        assert_eq!(
            view_file(&f, &input, &TestId::new(test, LANG.go)).section,
            section,
            "{path} of {:?} under {test}: section",
            input.to_string()
        );
    }
}

/// The text of a run of segments, less its links. Go: plainText.
fn plain_text(t: &[Segment]) -> String {
    t.iter().map(|seg| seg.text.as_str()).collect()
}

/// Go: TestViewCompares. The view's problems say what it compares where it
/// compares the revision with a base, as the report's do: no change in a
/// check's findings it can't read, rather than none of them, and no change
/// in a product it leaves out.
#[test]
fn test_view_compares() {
    let reg = Registry {
        format: registry::FORMAT,
        types: vec![Type {
            dir: "sheet".to_owned(),
            description: "A sheet.".to_owned(),
            r#type: registry::TypeName {
                spelling: "a.Sheet".to_owned(),
                path: "a.Sheet".to_owned(),
            },
            ..Type::default()
        }],
        suites: vec![Suite {
            name: "parse".to_owned(),
            description: "Parses the sheet.".to_owned(),
            consumes: registry::TypeName {
                spelling: "a.Sheet".to_owned(),
                path: "a.Sheet".to_owned(),
            },
            corpora: vec!["sheet".to_owned()],
            paths: vec![Path {
                corpus: "sheet".to_owned(),
                ..Path::default()
            }],
            probe: Some(false),
            ..Suite::default()
        }],
        checks: Some(vec![Check {
            name: "names".to_owned(),
            description: "Checks the names.".to_owned(),
            ..Check::default()
        }]),
        ..Registry::default()
    };
    let d = declare(vec![(".", reg)]);
    let tree = View::new(BTreeMap::from([(
        "testdata/sheet/x.txtar".to_owned(),
        b"A sheet.\n-- in/sheet/A1 --\n1\n-- via/parse/go/sheet/A1 --\n1\n".to_vec(),
    )]));
    for (compares, want) in [
        (
            false,
            [
                "So the view shows none of its findings here.",
                "so the view leaves it out.",
            ],
        ),
        (
            true,
            [
                "So the view shows no change in its findings here.",
                "so the view leaves it out, and doesn't compare its case's product.",
            ],
        ),
    ] {
        let rev = Rev {
            name: "a".to_owned(),
            ..Rev::default()
        };
        let s = load(
            VIEW_COMMAND,
            compares,
            &rev,
            &tree,
            &Located::at_workspace_root(),
            d.clone(),
        )
        .unwrap_or_else(|err| panic!("{err}"));
        let msgs: Vec<&str> = s.problems.iter().map(|p| p.msg.as_str()).collect();
        for w in want {
            assert!(
                msgs.iter().any(|m| m.ends_with(w)),
                "comparing {compares}: no problem ends {w:?} in {msgs:?}"
            );
        }
    }
}
