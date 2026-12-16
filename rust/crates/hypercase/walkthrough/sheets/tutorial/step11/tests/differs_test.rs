// Ported from github.com/sdboyer/hypercase/walkthrough/sheets/tutorial/step11/differs_test.go (95db1046).
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

// walkthrough/sheets/tutorial/step11/tests/differs_test.rs

use reporttest::{Edit, Step};

/// This step's corpus root, as reporttest reads it. Go: step.
fn step() -> Step {
    Step {
        dir: "tutorial/step11",
        update_var: tutorial::project().update_var.as_str().to_owned(),
        packages: &["tutorial-step11"],
        test: "evaluate_test",
        target_tmpdir: env!("CARGO_TARGET_TMPDIR"),
        ..Step::default()
    }
}

/// Go: TestDiffers. Shows what happens when the two evaluators disagree.
/// It copies the toy into a temporary directory and changes the second
/// evaluator so that, for a sheet with a cycle, it reports every cell it
/// could not evaluate instead of only the cells on the cycle. It then
/// records the notes of two test runs in that copy:
///
/// - a normal run, where two evaluate-iterative cases fail because their
///   error.txt no longer matches the committed one
///   (testdata/differs-run.txt);
/// - an update, which rewrites those files and then fails on the
///   cross-check evaluators-agree (testdata/differs-update.txt).
///
/// It runs cargo in the scratch copy, so it is of the slow tier, which
/// cargo test runs with --ignored.
#[test]
#[ignore = "slow: runs cargo test in a scratch copy of the toy"]
fn test_differs() {
    step().fails(
        "testdata/differs-run.txt",
        "testdata/differs-update.txt",
        &[Edit {
            path: "sheet/src/iterative.rs",
            old: ON_THE_CYCLE.to_owned(),
            new: NOT_VALUED.to_owned(),
            ..Edit::default()
        }],
    );
}

/// The cells the iterative evaluator's cycle error names: those on the
/// cycle its walk ends on.
const ON_THE_CYCLE: &str = r#"    let from = walk.iter().position(|&w| w == c).expect("on the walk");
    let cells: Vec<&Cell> = walk[from..].iter().map(|&w| &*p.cells[w]).collect();
"#;

/// What the change names in their place: every cell with no value.
const NOT_VALUED: &str = r#"    let cells: Vec<&Cell> = p.cells.iter().filter(|c| !valued(&c.name)).map(|c| &**c).collect();
"#;
