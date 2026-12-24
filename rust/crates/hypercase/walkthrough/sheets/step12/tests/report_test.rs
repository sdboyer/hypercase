// Ported from github.com/sdboyer/hypercase/walkthrough/sheets/step12/report_test.go (95db1046).
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

// walkthrough/sheets/step12/tests/report_test.rs

use hypercase::archive::{self, Section};
use hypercase::internal::osfs;
use jenny::fs::join;
use reporttest::{Edit, Step};

/// This corpus root, and the branch's change: six edits. Each of the first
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
            ":(glob)step12/testdata/hypercase/*/*.json",
            ":(glob)step12/**/Cargo.toml",
            ":(glob)step12/**/tests/*.rs",
            ":(glob)step12/testdata/*/*.txtar",
            ":(glob)step12/**/testdata/checks/*",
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
            // blank is renamed empty: the cases of blank disappear, and the
            // cases of empty appear.
            Edit {
                path: "step12/testdata/sheet/blank.txtar",
                to: "step12/testdata/sheet/empty.txtar",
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
/// root's archives, its packages' registries and their corpus checks'
/// findings. The test makes a case of the copy stale, as a copy taken in
/// the workspace's update can find it, to show that main's update rewrites
/// it.
///
/// It runs cargo in the scratch repository, so it is of the slow tier,
/// which cargo test runs with --ignored.
#[test]
#[ignore = "slow: runs cargo test in a scratch copy of the toy"]
fn test_report() {
    step().report();
}

/// Makes a case of the copy differ from what the code writes for it, as a
/// copy taken in the workspace's update can find a case the update has yet
/// to rewrite: it puts a line before whatever prices' calc stdout.txt
/// contains. In the update after a strip, the copy can be taken before
/// step12/cli, the package that writes the section, has written it back,
/// so where the copy has no such section, stale adds it in its place, with
/// that line alone. The update before main's commit rewrites it, so the
/// report shows no change in it.
fn stale(repo: &str) {
    const SECTION: &str = "out/calc/rust/stdout.txt";
    let p = join(&[repo, "step12", "testdata", "sheet", "prices.txtar"]);
    let data = osfs::read_file(&p).unwrap_or_else(|err| panic!("{err}"));
    let mut a = archive::parse(&data);
    let i = match a.sections.iter().position(|s| s.name == SECTION) {
        Some(i) => i,
        None => {
            a.sections.push(Section {
                name: SECTION.to_owned(),
                data: Vec::new(),
            });
            a.sections.len() - 1
        }
    };
    let mut data = b"stale\n".to_vec();
    data.extend_from_slice(&a.sections[i].data);
    a.sections[i].data = data;
    archive::write(&p, &a.place()).unwrap_or_else(|err| panic!("{err}"));
}

const CALC_RUN: &str = r#"        run: Rc::new(|t: &T, input: &Sheet| {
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
            classify: Rc::new(|_input: &Sheet, got: &hypercase::RunResult| {
                if !got.file("stderr.txt").unwrap_or_default().is_empty() {
                    return Ok(Some("warned".to_owned()));
                }
                Ok(None)
            }),
        }),
"#;

/// Go: TestCommit. A commit contains Cargo.toml, the registries, their
/// packages' Cargo.toml and tests/*.rs files, the archives and the corpus
/// check's findings, and none of the rest of the toy: its other Rust
/// source, the Cargo.lock beside Cargo.toml, and the report's own goldens.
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
            "step12/testdata/hypercase/rust/..json",
            "step12/testdata/hypercase/rust/cli.json",
            "step12/testdata/checks/circular.txt",
            "step12/testdata/checks/codes.txt",
            "step12/testdata/report.txt",
            "step12/testdata/sheet/notes.txtar",
        ],
        "Cargo.toml\nstep12/Cargo.toml\nstep12/cli/Cargo.toml\nstep12/cli/tests/corpus_test.rs\nstep12/testdata/checks/circular.txt\nstep12/testdata/checks/codes.txt\nstep12/testdata/hypercase/rust/..json\nstep12/testdata/hypercase/rust/cli.json\nstep12/testdata/sheet/notes.txtar\nstep12/tests/corpus_test.rs\n",
    );
}
