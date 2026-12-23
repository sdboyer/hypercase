// Ported from github.com/sdboyer/hypercase/walkthrough/sheets/tutorial/step09/report_test.go (95db1046).
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

// walkthrough/sheets/tutorial/step09/tests/report_test.rs

use reporttest::{Edit, Step};

/// This corpus root and the branch change that closes the gap on
/// negative's parse case. Go: step.
fn step() -> Step {
    Step {
        dir: "tutorial/step09",
        update_var: tutorial::project().update_var.as_str().to_owned(),
        read: &[
            "tutorial/step09/testdata/hypercase.json",
            "tutorial/step09/Cargo.toml",
            ":(glob)tutorial/step09/tests/*.rs",
            ":(glob)tutorial/step09/testdata/*/*.txtar",
        ],
        packages: &["tutorial-step09"],
        test: "evaluate_test",
        updates: 0,
        prepare: None,
        change: vec![
            Edit {
                path: "sheet/src/lib.rs",
                old: NOT_A_NUMBER.to_owned(),
                new: format!("{NEGATIVE}{NOT_A_NUMBER}"),
                ..Edit::default()
            },
            Edit {
                path: "tutorial/step09/testdata/sheet/negative.txtar",
                old: "-- gaps --\nparse A negative number is valid, and parses as a number. Waits on sheets#3.\n".to_owned(),
                ..Edit::default()
            },
            Edit {
                path: "tutorial/step09/testdata/sheet/negative.txtar",
                old: "-- out/parse/error.txt --\nparse: A1: unexpected \"-\"\n-- out/parse/failure --\ncan't parse the sheet: parse: A1: unexpected \"-\"\n".to_owned(),
                ..Edit::default()
            },
        ],
        target_tmpdir: env!("CARGO_TARGET_TMPDIR"),
    }
}

/// The branch of the sheet crate's parse_file for a value whose first
/// token is no number.
const NOT_A_NUMBER: &str = "    } else if toks[0].kind != TokenKind::Number {\n";

/// The branch the change adds before it, which reads a minus sign and a
/// number as a negative number.
const NEGATIVE: &str = r#"    } else if toks.len() == 2 && toks[0].text == b"-" && toks[1].kind == TokenKind::Number {
        match parse_number(&[b"-", toks[1].text].concat()) {
            Ok(v) => {
                c.value = v;
                return Ok(c);
            }
            Err(bad) => bad,
        }
"#;

/// Go: TestReport. Runs hypercase report over the change, as
/// [`Step::report`] describes.
///
/// It runs cargo in the scratch repository, so it is of the slow tier,
/// which cargo test runs with --ignored.
#[test]
#[ignore = "slow: runs cargo test in a scratch copy of the toy"]
fn test_report() {
    step().report();
}

/// Go: TestCommit. A commit contains Cargo.toml, the registry, its
/// package's Cargo.toml and tests/*.rs files and the archives, and none of
/// the rest of the toy: its other Rust source, the tutorial crate's
/// included, the Cargo.lock beside Cargo.toml, and the report's own
/// goldens.
#[test]
fn test_commit() {
    step().commit(
        &[
            "Cargo.toml",
            "Cargo.lock",
            "sheet/src/lib.rs",
            "internal/reporttest/src/lib.rs",
            "tutorial/Cargo.toml",
            "tutorial/project.rs",
            "tutorial/step09/Cargo.toml",
            "tutorial/step09/tests/evaluate_test.rs",
            "tutorial/step09/testdata/hypercase.json",
            "tutorial/step09/testdata/report.txt",
            "tutorial/step09/testdata/sheet/negative.txtar",
        ],
        "Cargo.toml\ntutorial/step09/Cargo.toml\ntutorial/step09/testdata/hypercase.json\ntutorial/step09/testdata/sheet/negative.txtar\ntutorial/step09/tests/evaluate_test.rs\n",
    );
}
