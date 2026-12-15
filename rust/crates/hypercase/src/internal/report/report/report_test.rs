// Ported from github.com/sdboyer/hypercase/internal/report/report_test.go (38d7609).
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

use std::collections::BTreeMap;

use super::super::load::{CaseKey, CellKey, Found, Kind, Snapshot, load};
use super::super::{Inputs, Map, new_linker};
use super::{Change, FileChange, Rank, Rev, changes};
use crate::archive::View;
use crate::internal::diff;
use crate::internal::registry::{IssueLink, Path, Registry, Suite, Type};

/// Go: TestChangeClosedGap. It records a known gap, #51: a changed cell
/// that a gaps line marks at A and none marks at B shows no gap, since a
/// change's gap is read at B. A change that closes the gap is such a
/// change, since it removes the line as it fixes the cell. What is right is
/// to show A's line, marked as closed, with its link. The test compares the
/// whole change, so a fix that shows the line in a field of its own fails
/// it too.
#[test]
fn test_change_closed_gap() {
    let reg = Registry {
        issue_links: vec![IssueLink {
            pattern: r"sheets#(\d+)".to_owned(),
            url: "https://example.com/sheets/issues/$1".to_owned(),
        }],
        types: vec![Type {
            dir: "sheet".to_owned(),
            description: "A sheet.".to_owned(),
            ..Type::default()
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
    let at = |name: &str, negative: &str| -> Snapshot {
        let tree = View::new(BTreeMap::from([(
            "testdata/sheet/negative.txtar".to_owned(),
            negative.as_bytes().to_vec(),
        )]));
        let regs = [Found {
            path: "testdata/hypercase.json".to_owned(),
            reg: reg.clone(),
        }];
        let rev = Rev {
            name: name.to_owned(),
            ..Rev::default()
        };
        let s = load(&rev, &tree, b".", &regs).unwrap_or_else(|err| panic!("{err}"));
        assert!(s.problems.is_empty(), "at {name}: {:?}", s.problems);
        s
    };
    let a = at(
        "a",
        "A1 is a negative number.\n-- in/sheet/A1 --\n-3\n-- gaps --\nparse A negative number is valid. Waits on sheets#3.\n-- out/parse/error.txt --\nA1: unexpected \"-\"\n-- out/parse/inputs --\nerror.txt\n-- out/parse/outcome --\nfailed\ncodes S101\n",
    );
    let b = at(
        "b",
        "A1 is a negative number.\n-- in/sheet/A1 --\n-3\n-- out/parse/inputs --\n-- out/parse/outcome --\npassed\n",
    );
    let marked = CellKey {
        c: CaseKey {
            corpus: "sheet".to_owned(),
            archive: "negative".to_owned(),
            kind: Kind::Base,
            name: String::new(),
        },
        column: "parse".to_owned(),
    };
    assert!(
        a.gaps.len() == 1 && a.gaps.contains_key(&marked),
        "at a, the gaps lines mark {:?}, not negative's parse cell alone",
        a.gaps.keys().collect::<Vec<_>>()
    );
    let (links, bad) = new_linker(&b.links);
    assert!(bad.is_empty(), "{bad:?}");
    let got = changes(&a, &b, &b.props, &links);
    let want = vec![Change {
        rank: Rank::OutcomeChanged,
        case: "sheet/negative".to_owned(),
        column: "parse".to_owned(),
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
        properties: Vec::new(),
        gap: Default::default(),
    }];
    assert_eq!(
        got, want,
        "the changes differ from today's: the change of outcome of negative's parse cell, with no gap (#51). If #51 is fixed, make this test show A's line, marked as closed."
    );
}
