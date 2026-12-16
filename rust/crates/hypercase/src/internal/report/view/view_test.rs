// Ported from github.com/sdboyer/hypercase/internal/report/view_test.go (47c280d9).
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

// Go's view_test.go tests the view's model, which the port doesn't have
// yet, and misplacedGaps, which the report shares. These are the tests of
// misplacedGaps.

use std::collections::BTreeMap;

use super::super::load::{Found, Snapshot, load};
use super::super::report::Rev;
use super::misplaced_gaps;
use crate::archive::View;
use crate::internal::registry::{self, Lift, Path, Registry, Suite, Type};

/// Go: viewCommand.
const VIEW_COMMAND: &str = "view";

/// The registry both tests load: a corpus type, sheet, and a lift, parse,
/// that the package owns, from it.
fn sheet_registry(suites: Vec<Suite>) -> Registry {
    Registry {
        format: registry::FORMAT,
        types: vec![Type {
            dir: "sheet".to_owned(),
            description: "A sheet.".to_owned(),
            go_type: "a.Sheet".to_owned(),
            ..Type::default()
        }],
        lifts: vec![Lift {
            name: "parse".to_owned(),
            description: "Parses.".to_owned(),
            input: "a.Sheet".to_owned(),
            product: "a.Parsed".to_owned(),
            owned: true,
            corpora: vec!["sheet".to_owned()],
            paths: vec![Path {
                corpus: "sheet".to_owned(),
                ..Path::default()
            }],
            ..Lift::default()
        }],
        suites,
        ..Registry::default()
    }
}

/// A suite over parse's product, with a probe.
fn format_suite(name: &str) -> Suite {
    Suite {
        name: name.to_owned(),
        description: "Formats.".to_owned(),
        consumes: "a.Parsed".to_owned(),
        corpora: vec!["sheet".to_owned()],
        paths: vec![Path {
            corpus: "sheet".to_owned(),
            lifts: vec!["parse".to_owned()],
        }],
        probe: Some(true),
        ..Suite::default()
    }
}

/// Loads a revision, a, whose one archive is `testdata/sheet/x.txtar`.
fn load_x(reg: Registry, x: &str) -> Snapshot {
    let regs = [Found {
        path: "testdata/hypercase.json".to_owned(),
        reg,
    }];
    let tree = View::new(BTreeMap::from([(
        "testdata/sheet/x.txtar".to_owned(),
        x.as_bytes().to_vec(),
    )]));
    let rev = Rev {
        name: "a".to_owned(),
        ..Rev::default()
    };
    load(VIEW_COMMAND, false, &rev, &tree, b".", &regs).unwrap_or_else(|err| panic!("{err}"))
}

/// Go: TestMisplacedSharedGapsOrder. A `variant/*` line that marks the
/// cases of many hand-written variants, each where lifting stopped, gives a
/// problem of each case at the one line, and the problems come by the
/// case's address, whatever order the archive has the variants in.
#[test]
fn test_misplaced_shared_gaps_order() {
    let reg = sheet_registry(vec![format_suite("format")]);
    let mut x = "A sheet.\n-- in/sheet/A1 --\n1\n".to_owned()
        + "-- gaps --\nformat format should take a sheet of one cell\nvariant/* format format should take a sheet of one cell\n"
        + "-- out/format/failure --\nwrong\n-- out/format/inputs --\n-- out/format/outcome --\nfailed\n";
    let mut want = Vec::new();
    for i in (1..=20).rev() {
        let v = format!("v{i:02}");
        x += &format!(
            "-- variant/{v}/about --\nA1 is another number.\n-- variant/{v}/in/sheet/A1 --\n2\n-- variant/{v}/out/format/failure --\nwrong\n-- variant/{v}/out/format/outcome --\nstopped parse\n"
        );
        want.push(format!("sheet/x/variant/{v}#format"));
    }
    want.sort();
    let s = load_x(reg, &x);
    let mut got = Vec::new();
    for p in misplaced_gaps(&s) {
        assert_eq!(
            p.r#where, "testdata/sheet/x.txtar, gaps, line 2",
            "a problem not at the variant/* line: {p:?}"
        );
        got.push(p.case);
    }
    assert_eq!(
        got, want,
        "the problems are of the wrong cases, or out of order"
    );
}

/// Go: TestMisplacedGapsLineOrder. The problems of an archive's misplaced
/// gaps lines come in the text order of where each line is, so line 10
/// comes before line 2. That is wrong: they should come by line number,
/// which waits on hypercase#181. The test records today's order.
#[test]
fn test_misplaced_gaps_line_order() {
    let mut suites = Vec::new();
    let mut gaps = String::new();
    let mut outs = String::new();
    for i in 1..=10 {
        let name = format!("format{i}");
        suites.push(format_suite(&name));
        gaps += &format!("{name} {name} should run where parse fails\n");
        outs += &format!("-- out/{name}/outcome --\nstopped parse\n");
    }
    let reg = sheet_registry(suites);
    let x = format!("A sheet.\n-- in/sheet/A1 --\n1\n-- gaps --\n{gaps}{outs}");
    let s = load_x(reg, &x);
    let got: Vec<String> = misplaced_gaps(&s).into_iter().map(|p| p.r#where).collect();
    let want: Vec<String> = [1, 10, 2, 3, 4, 5, 6, 7, 8, 9]
        .iter()
        .map(|n| format!("testdata/sheet/x.txtar, gaps, line {n}"))
        .collect();
    assert_eq!(got, want, "the problems are out of today's order");
}
