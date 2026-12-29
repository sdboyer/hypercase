// Ported from github.com/sdboyer/hypercase/walkthrough/sheets/step12/report_test.go (95db1046).
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

// walkthrough/sheets/step12/tests/report_test.rs

use hypercase::internal::osfs;
use jenny::fs::{FileMode, dir, join};
use reporttest::{Edit, Step};

/// This corpus root, and the branch's change: six changes. Each of the first
/// three moves cases of one rank or two, as at step 9. The last three move
/// what step 11 adds to the report: input lines, ranges alone, and
/// findings. Two updates write the corpus root, for the toy as copied and
/// for the change, as the normal run after them shows: the hypothesis
/// circular predicts format's outcomes, which step12-format writes after
/// step12 runs, so where the copy has none, as after a strip, its findings
/// take the second. Go: step.
fn step() -> Step {
    Step {
        dir: "step12",
        update_var: step12::project().update_var.as_str().to_owned(),
        read: &[
            ":(glob)testdata/hypercase/*/step12/**",
            ":(glob)testdata/hypercase/*/step12~*/**",
            ":(glob)step12/**/Cargo.toml",
            ":(glob)step12/**/tests/*.rs",
            ":(glob)step12/testdata/*/*.txtar",
        ],
        packages: &["step12", "step12-cli", "step12-format"],
        test: "corpus_test",
        updates: 2,
        prepare: Some(stale),
        change: vec![
            // calc gains a classifier, which refines the outcome of each
            // case where calc warns: outcome changed. A Rust struct literal
            // names every field, so the classifier replaces calc's None,
            // where Go's is added.
            Edit {
                path: "step12/cli/tests/corpus_test.rs",
                old: format!("{CALC_RUN}{NO_CLASSIFIER}"),
                new: format!("{CALC_RUN}{WARNED}"),
                ..Edit::default()
            },
            // blank is renamed empty, and its files in the harness
            // directories go: the cases of blank disappear, and the cases of
            // empty appear.
            Edit {
                path: "step12/testdata/sheet/blank.txtar",
                to: "step12/testdata/sheet/empty.txtar",
                ..Edit::default()
            },
            Edit {
                path: "testdata/hypercase/rust/step12/sheet/blank",
                delete: true,
                ..Edit::default()
            },
            Edit {
                path: "testdata/hypercase/rust/step12~cli/sheet/blank",
                delete: true,
                ..Edit::default()
            },
            Edit {
                path: "testdata/hypercase/rust/step12~format/sheet/blank",
                delete: true,
                ..Edit::default()
            },
            // A file that is not a cell is worded otherwise, under the same
            // outcome: bytes changed.
            Edit {
                path: "sheet/src/lib.rs",
                old: r#""{}: not a cell name""#.to_owned(),
                new: r#""{}: not the name of a cell""#.to_owned(),
                ..Edit::default()
            },
            // wrapped's A1 becomes a formula the export wraps onto a second
            // line, as it wraps B1: import's A1 and the CSV lines it comes
            // from change, and B1 moves down a line while its file doesn't.
            // The sheet's first cell of more than one line is A1 now, so
            // each error points there.
            Edit {
                path: "step12/testdata/csv/wrapped.txtar",
                old: "A price and a formula the export wrapped onto a second line, in a quoted field.\n-- in/csv/wrapped.csv --\n4,\"=A1*\n2\"\n".to_owned(),
                new: "Two formulas the export wrapped onto a second line each, in quoted fields.\n-- in/csv/wrapped.csv --\n\"=1+\n3\",\"=A1*\n2\"\n".to_owned(),
                ..Edit::default()
            },
            // twice's variant cycle writes out A1 too, as the base has it:
            // its cases' files don't change, and each range that named the
            // base's A1 names the variant's, so they change their ranges
            // alone.
            Edit {
                path: "step12/testdata/sheet/twice.txtar",
                old: "-- variant/cycle/in/sheet/B1 --\n".to_owned(),
                new: "-- variant/cycle/in/sheet/A1 --\n=B1*2\n-- variant/cycle/in/sheet/B1 --\n".to_owned(),
                ..Edit::default()
            },
            // The importer's code for a field out of the sheet's range is
            // renumbered: past-xfd's import errs under the new code, and the
            // findings of codes trade the old code for the new.
            Edit {
                path: "sheet/src/error.rs",
                old: r#"CODE_TOO_LARGE: &str = "C103""#.to_owned(),
                new: r#"CODE_TOO_LARGE: &str = "C104""#.to_owned(),
                ..Edit::default()
            },
        ],
        target_tmpdir: env!("CARGO_TARGET_TMPDIR"),
    }
}

/// Go: TestReport. Runs hypercase report over the change, as
/// [`Step::report`] describes. The scratch commits also contain the corpus
/// root's archives and its packages' harness directories: their
/// registries, their cases' files and their corpus checks' findings. The
/// test makes a case of the copy stale, to show that main's update
/// rewrites it.
#[test]
fn test_report() {
    step().report();
}

/// Makes a case of the copy differ from what the code writes for it: it
/// writes prices' calc stdout.txt, in the harness directory of step12-cli,
/// the package whose update writes it, as the line stale alone, as a run
/// before can leave a file. The update before main's commit rewrites it, so
/// the report shows no change in it.
fn stale(repo: &str) {
    let p = join(&[
        repo,
        "testdata/hypercase/rust/step12~cli/sheet/prices/out/calc/stdout.txt",
    ]);
    osfs::mkdir_all(&dir(&p), FileMode(0o755)).unwrap_or_else(|err| panic!("{err}"));
    osfs::write_file(&p, b"stale\n", FileMode(0o644)).unwrap_or_else(|err| panic!("{err}"));
}

const CALC_RUN: &str = r#"        run: Arc::new(|t: &T, input: &Sheet| {
            let err = sheet::calc(input.view(), &mut t.stdout(), &mut t.stderr()).err();
            let msg = err.as_ref().map(|err| err.to_string());
            if let Some(err) = err {
                t.write_error(err);
            }
            let bad = t.has(&[step12::malformed(), step12::circular(), step12::dangling()]);
            match msg {
                Some(msg) if !bad => t.error(format!("calc failed: {msg}")),
                None if bad => t.error("calc ran a sheet it can't compute"),
                _ => {}
            }
        }),
"#;

const NO_CLASSIFIER: &str = "        classifier: None,
";

const WARNED: &str = r#"        classifier: Some(hypercase::Classifier {
            name: Name::new("warned"),
            description: "Adds warned when calc writes a warning.".to_owned(),
            classify: Arc::new(|_input: &Sheet, got: &hypercase::RunResult| {
                if !got.file("stderr.txt").unwrap_or_default().is_empty() {
                    return Ok(Some("warned".to_owned()));
                }
                Ok(None)
            }),
        }),
"#;

/// Go: TestCommit. A commit contains Cargo.toml, the packages' harness
/// directories, with their registries, their cases' files and the corpus
/// checks' findings, the packages' Cargo.toml and tests/*.rs files and the
/// archives, and none of the rest of the toy: its other Rust source, the
/// Cargo.lock beside Cargo.toml, and the report's own goldens.
#[test]
fn test_commit() {
    step().commit(
        &[
            "Cargo.toml",
            "Cargo.lock",
            "sheet/src/lib.rs",
            "internal/reporttest/src/lib.rs",
            "step12/Cargo.toml",
            "step12/tests/corpus_test.rs",
            "step12/cli/Cargo.toml",
            "step12/cli/tests/corpus_test.rs",
            "testdata/hypercase/rust/step12/registry.json",
            "testdata/hypercase/rust/step12~cli/registry.json",
            "testdata/hypercase/rust/step12/checks/circular.txt",
            "testdata/hypercase/rust/step12/checks/codes.txt",
            "testdata/hypercase/rust/step12~cli/sheet/notes/out/calc/outcome",
            "step12/testdata/report.txt",
            "step12/testdata/sheet/notes.txtar",
        ],
        "Cargo.toml\nstep12/Cargo.toml\nstep12/cli/Cargo.toml\nstep12/cli/tests/corpus_test.rs\nstep12/testdata/sheet/notes.txtar\nstep12/tests/corpus_test.rs\ntestdata/hypercase/rust/step12/checks/circular.txt\ntestdata/hypercase/rust/step12/checks/codes.txt\ntestdata/hypercase/rust/step12/registry.json\ntestdata/hypercase/rust/step12~cli/registry.json\ntestdata/hypercase/rust/step12~cli/sheet/notes/out/calc/outcome\n",
    );
}
