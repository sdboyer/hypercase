// Ported from github.com/sdboyer/hypercase/walkthrough/sheets/step09/report_test.go (95db1046).
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

// walkthrough/sheets/step09/tests/report_test.rs

use hypercase::internal::osfs;
use jenny::fs::{FileMode, dir, join};
use reporttest::{Edit, Step};

/// This corpus root, and the branch's change: three changes, each of
/// which moves cases of one rank or two. Two updates write the corpus root:
/// stale writes a file in step09-cli's harness directory before the first,
/// which has no registry until step09-cli's update writes one, so the corpus
/// check codes can find the registries refused, and skip, in the first. Go:
/// step.
fn step() -> Step {
    Step {
        dir: "step09",
        update_var: step09::project().update_var.as_str().to_owned(),
        read: &[
            ":(glob)testdata/hypercase/*/step09/**",
            ":(glob)testdata/hypercase/*/step09~*/**",
            ":(glob)step09/**/Cargo.toml",
            ":(glob)step09/**/tests/*.rs",
            ":(glob)step09/testdata/*/*.txtar",
        ],
        packages: &["step09", "step09-cli", "step09-format"],
        test: "corpus_test",
        updates: 2,
        prepare: Some(stale),
        change: vec![
            // calc gains a classifier, which refines the outcome of each
            // case where calc warns: outcome changed. A Rust struct literal
            // names every field, so the classifier replaces calc's None,
            // where Go's is added.
            Edit {
                path: "step09/cli/tests/corpus_test.rs",
                old: format!("{CALC_RUN}{NO_CLASSIFIER}"),
                new: format!("{CALC_RUN}{WARNED}"),
                ..Edit::default()
            },
            // blank is renamed empty, and its files in the harness
            // directories go: the cases of blank disappear, and the cases of
            // empty appear.
            Edit {
                path: "step09/testdata/sheet/blank.txtar",
                to: "step09/testdata/sheet/empty.txtar",
                ..Edit::default()
            },
            Edit {
                path: "testdata/hypercase/rust/step09/sheet/blank",
                delete: true,
                ..Edit::default()
            },
            Edit {
                path: "testdata/hypercase/rust/step09~cli/sheet/blank",
                delete: true,
                ..Edit::default()
            },
            Edit {
                path: "testdata/hypercase/rust/step09~format/sheet/blank",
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
/// writes prices' calc stdout.txt, in the harness directory of step09-cli,
/// the package whose update writes it, as the line stale alone, as a run
/// before can leave a file. The update before main's commit rewrites it, so
/// the report shows no change in it.
fn stale(repo: &str) {
    let p = join(&[
        repo,
        "testdata/hypercase/rust/step09~cli/sheet/prices/out/calc/stdout.txt",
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
            let bad = t.has(&[step09::malformed(), step09::circular(), step09::dangling()]);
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
            "step09/Cargo.toml",
            "step09/tests/corpus_test.rs",
            "step09/cli/Cargo.toml",
            "step09/cli/tests/corpus_test.rs",
            "testdata/hypercase/rust/step09/registry.json",
            "testdata/hypercase/rust/step09~cli/registry.json",
            "testdata/hypercase/rust/step09/checks/codes.txt",
            "testdata/hypercase/rust/step09~cli/sheet/notes/out/calc/outcome",
            "step09/testdata/report.txt",
            "step09/testdata/sheet/notes.txtar",
        ],
        "Cargo.toml\nstep09/Cargo.toml\nstep09/cli/Cargo.toml\nstep09/cli/tests/corpus_test.rs\nstep09/testdata/sheet/notes.txtar\nstep09/tests/corpus_test.rs\ntestdata/hypercase/rust/step09/checks/codes.txt\ntestdata/hypercase/rust/step09/registry.json\ntestdata/hypercase/rust/step09~cli/registry.json\ntestdata/hypercase/rust/step09~cli/sheet/notes/out/calc/outcome\n",
    );
}
