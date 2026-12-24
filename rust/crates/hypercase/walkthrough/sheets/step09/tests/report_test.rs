// Ported from github.com/sdboyer/hypercase/walkthrough/sheets/step09/report_test.go (95db1046).
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

// walkthrough/sheets/step09/tests/report_test.rs

use hypercase::archive::{self, Section};
use hypercase::internal::osfs;
use jenny::fs::join;
use reporttest::{Edit, Step};

/// This corpus root, and the branch's change: three edits, each of which
/// moves cases of one rank or two. One update writes the corpus root, since
/// neither the toy as copied nor the change moves a code that the corpus
/// check codes counts, so its findings don't depend on which package writes
/// first. Go: step.
fn step() -> Step {
    Step {
        dir: "step09",
        update_var: step09::project().update_var.as_str().to_owned(),
        read: &[
            ":(glob)step09/testdata/hypercase/*/*.json",
            ":(glob)step09/**/Cargo.toml",
            ":(glob)step09/**/tests/*.rs",
            ":(glob)step09/testdata/*/*.txtar",
            ":(glob)step09/**/testdata/checks/*",
        ],
        packages: &["step09", "step09-cli", "step09-format"],
        test: "corpus_test",
        updates: 0,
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
            // blank is renamed empty: the cases of blank disappear, and the
            // cases of empty appear.
            Edit {
                path: "step09/testdata/sheet/blank.txtar",
                to: "step09/testdata/sheet/empty.txtar",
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
/// step09/cli, the package that writes the section, has written it back,
/// so where the copy has no such section, stale adds it in its place, with
/// that line alone. The update before main's commit rewrites it, so the
/// report shows no change in it.
fn stale(repo: &str) {
    const SECTION: &str = "out/calc/rust/stdout.txt";
    let p = join(&[repo, "step09", "testdata", "sheet", "prices.txtar"]);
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
            "step09/Cargo.toml",
            "step09/tests/corpus_test.rs",
            "step09/cli/Cargo.toml",
            "step09/cli/tests/corpus_test.rs",
            "step09/testdata/hypercase/rust/..json",
            "step09/testdata/hypercase/rust/cli.json",
            "step09/testdata/checks/codes.txt",
            "step09/testdata/report.txt",
            "step09/testdata/sheet/notes.txtar",
        ],
        "Cargo.toml\nstep09/Cargo.toml\nstep09/cli/Cargo.toml\nstep09/cli/tests/corpus_test.rs\nstep09/testdata/checks/codes.txt\nstep09/testdata/hypercase/rust/..json\nstep09/testdata/hypercase/rust/cli.json\nstep09/testdata/sheet/notes.txtar\nstep09/tests/corpus_test.rs\n",
    );
}
