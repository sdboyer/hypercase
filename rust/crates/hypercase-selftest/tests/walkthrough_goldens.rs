// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

//! The walkthrough's toy has the steps of Go's toy, and no other, and
//! commits Go's goldens. In each step of the toy,
//! crates/hypercase/walkthrough/sheets/stepNN, and of its tutorial,
//! crates/hypercase/walkthrough/sheets/tutorial/stepNN, every file under a
//! testdata/ directory is the file of Go's toy at its path, under the Go
//! tree's walkthrough/sheets/, as the rewrite table rewrites it, and the
//! step has no other. So the toy's corpus tests, which compare what each
//! case and each package gives with those files, pass on Go's goldens, and
//! an update of the toy that changes one fails here.
//!
//! Where one of Go's goldens records behavior the Rust framework doesn't
//! have yet, [`WAITING`] lists it, with the catch-up part that brings the
//! behavior, and the test of that part compares it.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

use hypercase::archive::LOCK_FILE;
use hypercase::internal::diff;
use hypercase_selftest::go_tree;
use hypercase_selftest::rewrite::{RULES, apply};

/// The toy's directory, as a slash path under crates/hypercase/ and under
/// the Go tree.
const TOY: &str = "walkthrough/sheets";

/// The directories under the toy whose steps the toy has, as slash paths
/// under it: the toy's own, and the tutorial's.
const STEP_DIRS: &[&str] = &["", "tutorial"];

fn workspace() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// The files under a testdata/ directory below `dir`, by their slash paths
/// relative to `dir`, with their bytes: none when `dir` doesn't exist. It
/// leaves out build output, under target/, and the lock file, which git
/// ignores.
fn testdata_files(dir: &Path) -> BTreeMap<String, Vec<u8>> {
    let mut out = BTreeMap::new();
    if dir.exists() {
        walk(dir, dir, &mut out);
    }
    out
}

fn walk(base: &Path, dir: &Path, out: &mut BTreeMap<String, Vec<u8>>) {
    for entry in fs::read_dir(dir).unwrap_or_else(|e| panic!("{}: {e}", dir.display())) {
        let path = entry.unwrap().path();
        let name = path
            .file_name()
            .and_then(|n| n.to_str())
            .expect("UTF-8 name");
        if path.is_dir() {
            if name != "target" {
                walk(base, &path, out);
            }
            continue;
        }
        let rel: Vec<&str> = path
            .strip_prefix(base)
            .unwrap()
            .components()
            .map(|c| c.as_os_str().to_str().expect("UTF-8 path"))
            .collect();
        if name == LOCK_FILE || !rel[..rel.len() - 1].contains(&"testdata") {
            continue;
        }
        let data = fs::read(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
        out.insert(rel.join("/"), data);
    }
}

/// The goldens of Go's toy that the toy doesn't match yet, by slash path
/// under the toy, with the catch-up part each waits on.
const WAITING: &[(&str, &str)] = &[
    ("step03/testdata/hypercase.json", "C9"),
    ("step03/testdata/sheet/prices.txtar", "C9"),
    ("step03/testdata/sheet/twice.txtar", "C9"),
    ("step04/testdata/hypercase.json", "C9"),
    ("step04/testdata/sheet/loop.txtar", "C9"),
    ("step04/testdata/sheet/negative.txtar", "C12"),
    ("step04/testdata/sheet/twice.txtar", "C12"),
    ("step05/cli/testdata/hypercase.json", "C9"),
    ("step05/format/testdata/hypercase.json", "C9"),
    ("step05/testdata/hypercase.json", "C9"),
    ("step05/testdata/sheet/divide.txtar", "C12"),
    ("step05/testdata/sheet/loop.txtar", "C12"),
    ("step05/testdata/sheet/missing.txtar", "C12"),
    ("step05/testdata/sheet/negative.txtar", "C12"),
    ("step05/testdata/sheet/prices.txtar", "C12"),
    ("step05/testdata/sheet/stray.txtar", "C12"),
    ("step05/testdata/sheet/twice.txtar", "C12"),
    ("step06/cli/testdata/hypercase.json", "C9"),
    ("step06/format/testdata/hypercase.json", "C9"),
    ("step06/testdata/hypercase.json", "C9"),
    ("step06/testdata/sheet/blank.txtar", "C12"),
    ("step06/testdata/sheet/divide.txtar", "C12"),
    ("step06/testdata/sheet/loop.txtar", "C12"),
    ("step06/testdata/sheet/missing.txtar", "C12"),
    ("step06/testdata/sheet/negative.txtar", "C12"),
    ("step06/testdata/sheet/notes.txtar", "C12"),
    ("step06/testdata/sheet/prices.txtar", "C12"),
    ("step06/testdata/sheet/stray.txtar", "C12"),
    ("step06/testdata/sheet/twice.txtar", "C12"),
    ("step07/cli/testdata/hypercase.json", "C9"),
    ("step07/format/testdata/hypercase.json", "C9"),
    ("step07/testdata/hypercase.json", "C9"),
    ("step07/testdata/sheet/blank.txtar", "C12"),
    ("step07/testdata/sheet/divide.txtar", "C12"),
    ("step07/testdata/sheet/last-row-ref.txtar", "C12"),
    ("step07/testdata/sheet/last-row.txtar", "C12"),
    ("step07/testdata/sheet/loop.txtar", "C12"),
    ("step07/testdata/sheet/missing.txtar", "C12"),
    ("step07/testdata/sheet/negative.txtar", "C12"),
    ("step07/testdata/sheet/notes.txtar", "C12"),
    ("step07/testdata/sheet/prices.txtar", "C12"),
    ("step07/testdata/sheet/stray.txtar", "C12"),
    ("step07/testdata/sheet/twice.txtar", "C12"),
    ("step08/cli/testdata/hypercase.json", "C9"),
    ("step08/format/testdata/hypercase.json", "C9"),
    ("step08/testdata/hypercase.json", "C9"),
    ("step08/testdata/sheet/blank.txtar", "C12"),
    ("step08/testdata/sheet/divide.txtar", "C12"),
    ("step08/testdata/sheet/last-row-ref.txtar", "C12"),
    ("step08/testdata/sheet/last-row.txtar", "C12"),
    ("step08/testdata/sheet/loop.txtar", "C12"),
    ("step08/testdata/sheet/missing.txtar", "C12"),
    ("step08/testdata/sheet/negative.txtar", "C12"),
    ("step08/testdata/sheet/notes.txtar", "C12"),
    ("step08/testdata/sheet/prices.txtar", "C12"),
    ("step08/testdata/sheet/stray.txtar", "C12"),
    ("step08/testdata/sheet/twice.txtar", "C12"),
    ("step09/cli/testdata/hypercase.json", "C9"),
    ("step09/format/testdata/hypercase.json", "C9"),
    ("step09/testdata/hypercase.json", "C9"),
    ("step09/testdata/report.html", "C12"),
    ("step09/testdata/report.txt", "C12"),
    ("step09/testdata/sheet/blank.txtar", "C12"),
    ("step09/testdata/sheet/divide.txtar", "C12"),
    ("step09/testdata/sheet/last-row-ref.txtar", "C12"),
    ("step09/testdata/sheet/last-row.txtar", "C12"),
    ("step09/testdata/sheet/loop.txtar", "C12"),
    ("step09/testdata/sheet/missing.txtar", "C12"),
    ("step09/testdata/sheet/negative.txtar", "C12"),
    ("step09/testdata/sheet/notes.txtar", "C12"),
    ("step09/testdata/sheet/prices.txtar", "C12"),
    ("step09/testdata/sheet/stray.txtar", "C12"),
    ("step09/testdata/sheet/twice.txtar", "C12"),
    ("step10/cli/testdata/hypercase.json", "C9"),
    ("step10/format/testdata/hypercase.json", "C9"),
    ("step10/testdata/csv/loop.txtar", "C12"),
    ("step10/testdata/csv/open-quote.txtar", "C12"),
    ("step10/testdata/csv/past-xfd.txtar", "C12"),
    ("step10/testdata/csv/prices.txtar", "C12"),
    ("step10/testdata/csv/stray-quote.txtar", "C12"),
    ("step10/testdata/hypercase.json", "C9"),
    ("step10/testdata/report.html", "C12"),
    ("step10/testdata/report.txt", "C12"),
    ("step10/testdata/sheet/blank.txtar", "C12"),
    ("step10/testdata/sheet/divide.txtar", "C12"),
    ("step10/testdata/sheet/last-row-ref.txtar", "C12"),
    ("step10/testdata/sheet/last-row.txtar", "C12"),
    ("step10/testdata/sheet/loop.txtar", "C12"),
    ("step10/testdata/sheet/missing.txtar", "C12"),
    ("step10/testdata/sheet/negative.txtar", "C12"),
    ("step10/testdata/sheet/notes.txtar", "C12"),
    ("step10/testdata/sheet/prices.txtar", "C12"),
    ("step10/testdata/sheet/stray.txtar", "C12"),
    ("step10/testdata/sheet/twice.txtar", "C12"),
    ("step11/cli/testdata/hypercase.json", "C9"),
    ("step11/format/testdata/hypercase.json", "C9"),
    ("step11/testdata/csv/loop.txtar", "C12"),
    ("step11/testdata/csv/open-quote.txtar", "C12"),
    ("step11/testdata/csv/past-xfd.txtar", "C12"),
    ("step11/testdata/csv/prices.txtar", "C12"),
    ("step11/testdata/csv/stray-quote.txtar", "C12"),
    ("step11/testdata/csv/wrapped.txtar", "C12"),
    ("step11/testdata/hypercase.json", "C9"),
    ("step11/testdata/report.html", "C12"),
    ("step11/testdata/report.txt", "C12"),
    ("step11/testdata/sheet/blank.txtar", "C12"),
    ("step11/testdata/sheet/directory.txtar", "C12"),
    ("step11/testdata/sheet/divide.txtar", "C12"),
    ("step11/testdata/sheet/last-row-ref.txtar", "C12"),
    ("step11/testdata/sheet/last-row.txtar", "C12"),
    ("step11/testdata/sheet/loop.txtar", "C12"),
    ("step11/testdata/sheet/missing.txtar", "C12"),
    ("step11/testdata/sheet/negative.txtar", "C12"),
    ("step11/testdata/sheet/notes-directory.txtar", "C12"),
    ("step11/testdata/sheet/notes.txtar", "C12"),
    ("step11/testdata/sheet/prices.txtar", "C12"),
    ("step11/testdata/sheet/stray.txtar", "C12"),
    ("step11/testdata/sheet/twice.txtar", "C12"),
    ("step12/cli/testdata/hypercase.json", "C9"),
    ("step12/format/testdata/hypercase.json", "C9"),
    ("step12/testdata/checks/circular.txt", "C9"),
    ("step12/testdata/csv/loop.txtar", "C12"),
    ("step12/testdata/csv/open-quote.txtar", "C12"),
    ("step12/testdata/csv/past-xfd.txtar", "C12"),
    ("step12/testdata/csv/prices.txtar", "C12"),
    ("step12/testdata/csv/stray-quote.txtar", "C12"),
    ("step12/testdata/csv/wrapped.txtar", "C12"),
    ("step12/testdata/hypercase.json", "C9"),
    ("step12/testdata/report.html", "C12"),
    ("step12/testdata/report.txt", "C12"),
    ("step12/testdata/sheet/blank.txtar", "C12"),
    ("step12/testdata/sheet/directory.txtar", "C12"),
    ("step12/testdata/sheet/divide.txtar", "C12"),
    ("step12/testdata/sheet/last-row-ref.txtar", "C12"),
    ("step12/testdata/sheet/last-row.txtar", "C12"),
    ("step12/testdata/sheet/loop.txtar", "C12"),
    ("step12/testdata/sheet/missing.txtar", "C12"),
    ("step12/testdata/sheet/negative.txtar", "C12"),
    ("step12/testdata/sheet/notes-directory.txtar", "C12"),
    ("step12/testdata/sheet/notes.txtar", "C12"),
    ("step12/testdata/sheet/prices.txtar", "C12"),
    ("step12/testdata/sheet/stray.txtar", "C12"),
    ("step12/testdata/sheet/twice.txtar", "C12"),
    ("tutorial/step03/testdata/hypercase.json", "C9"),
    ("tutorial/step03/testdata/sheet/prices.txtar", "C9"),
    ("tutorial/step03/testdata/sheet/twice.txtar", "C9"),
    ("tutorial/step04/testdata/hypercase.json", "C9"),
    ("tutorial/step04/testdata/sheet/loop.txtar", "C9"),
    ("tutorial/step04/testdata/sheet/prices.txtar", "C12"),
    ("tutorial/step04/testdata/sheet/twice.txtar", "C12"),
    ("tutorial/step05/testdata/hypercase.json", "C9"),
    ("tutorial/step05/testdata/sheet/loop.txtar", "C9"),
    ("tutorial/step05/testdata/sheet/negative.txtar", "C12"),
    ("tutorial/step05/testdata/sheet/prices.txtar", "C12"),
    ("tutorial/step05/testdata/sheet/twice.txtar", "C12"),
    ("tutorial/step06/testdata/hypercase.json", "C9"),
    ("tutorial/step06/testdata/sheet/loop.txtar", "C9"),
    ("tutorial/step06/testdata/sheet/negative.txtar", "C9"),
    ("tutorial/step06/testdata/sheet/prices.txtar", "C12"),
    ("tutorial/step06/testdata/sheet/twice.txtar", "C12"),
    ("tutorial/step07/testdata/hypercase.json", "C9"),
    ("tutorial/step07/testdata/sheet/loop.txtar", "C9"),
    ("tutorial/step07/testdata/sheet/negative.txtar", "C9"),
    ("tutorial/step07/testdata/sheet/prices.txtar", "C12"),
    ("tutorial/step07/testdata/sheet/twice.txtar", "C12"),
    ("tutorial/step08/testdata/hypercase.json", "C9"),
    ("tutorial/step08/testdata/sheet/loop.txtar", "C9"),
    ("tutorial/step08/testdata/sheet/negative.txtar", "C9"),
    ("tutorial/step08/testdata/sheet/prices.txtar", "C12"),
    ("tutorial/step08/testdata/sheet/twice.txtar", "C12"),
    ("tutorial/step09/testdata/hypercase.json", "C9"),
    ("tutorial/step09/testdata/report.html", "C12"),
    ("tutorial/step09/testdata/report.txt", "C12"),
    ("tutorial/step09/testdata/sheet/loop.txtar", "C9"),
    ("tutorial/step09/testdata/sheet/negative.txtar", "C9"),
    ("tutorial/step09/testdata/sheet/prices.txtar", "C12"),
    ("tutorial/step09/testdata/sheet/twice.txtar", "C12"),
    ("tutorial/step10/testdata/checks/evaluators-agree.txt", "C9"),
    ("tutorial/step10/testdata/hypercase.json", "C9"),
    ("tutorial/step10/testdata/sheet/loop.txtar", "C9"),
    ("tutorial/step10/testdata/sheet/negative.txtar", "C9"),
    ("tutorial/step10/testdata/sheet/prices.txtar", "C12"),
    ("tutorial/step10/testdata/sheet/twice.txtar", "C12"),
    ("tutorial/step11/testdata/checks/evaluators-agree.txt", "C9"),
    ("tutorial/step11/testdata/differs-run.txt", "C9"),
    ("tutorial/step11/testdata/differs-update.txt", "C9"),
    ("tutorial/step11/testdata/hypercase.json", "C9"),
    ("tutorial/step11/testdata/sheet/loop.txtar", "C9"),
    ("tutorial/step11/testdata/sheet/negative.txtar", "C9"),
    ("tutorial/step11/testdata/sheet/prices.txtar", "C12"),
    ("tutorial/step11/testdata/sheet/twice.txtar", "C12"),
];

/// The catch-up part the toy's file at `path`, a slash path under the toy,
/// waits on, or "" for a file that doesn't wait.
fn waits_on(path: &str) -> &'static str {
    WAITING
        .iter()
        .find(|(p, _)| *p == path)
        .map_or("", |(_, part)| part)
}

/// Every file the toy doesn't wait on is Go's.
#[test]
fn the_toys_goldens_are_gos() {
    compare("");
}

/// Every file the toy waits on C9 for is Go's.
#[test]
#[ignore = "catch-up: C9"]
fn the_toys_goldens_that_wait_on_c9_are_gos() {
    compare("C9");
}

/// Every file the toy waits on C12 for is Go's.
#[test]
#[ignore = "catch-up: C12"]
fn the_toys_goldens_that_wait_on_c12_are_gos() {
    compare("C12");
}

/// Each golden [`WAITING`] lists is one of Go's toy that the toy doesn't
/// match yet, as the rewrite table rewrites it. Once the toy matches it, or
/// Go's toy has no such golden, its line fails here, so that it is
/// removed, as a line of pending.txt is once its test passes.
#[test]
fn every_waiting_golden_still_differs() {
    let toy = workspace().join("crates/hypercase").join(TOY);
    let gos = go_tree().join(TOY);
    let mut fired = vec![0; RULES.len()];
    let mut problems = Vec::new();
    for (path, part) in WAITING {
        let rel = format!("{TOY}/{path}");
        let data = match fs::read(gos.join(path)) {
            Ok(data) => data,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                problems.push(format!(
                    "Go's toy has no {path}, which WAITING lists as waiting on {part}: remove its line"
                ));
                continue;
            }
            Err(e) => panic!("{rel}: {e}"),
        };
        let text = std::str::from_utf8(&data).unwrap_or_else(|_| panic!("{rel} is not UTF-8"));
        let want = apply(RULES, &rel, text, &mut fired);
        if fs::read(toy.join(path)).is_ok_and(|got| got == want.as_bytes()) {
            problems.push(format!(
                "the toy's {path} is Go's, and WAITING lists it as waiting on {part}: remove its line"
            ));
        }
    }
    assert!(
        problems.is_empty(),
        "WAITING lists goldens that wait on nothing:\n{}",
        problems.join("\n")
    );
}

/// The steps of the toy at `toy` and of Go's toy at `gos`: the directories
/// named step* in each of [`STEP_DIRS`], as slash paths under the toy,
/// sorted, with a problem for each step that only one of the two has.
fn steps(toy: &Path, gos: &Path) -> (Vec<String>, Vec<String>) {
    let ours = step_dirs(toy);
    let gos = step_dirs(gos);
    let all: BTreeSet<String> = ours.union(&gos).cloned().collect();
    let mut problems = Vec::new();
    for step in &all {
        match (ours.contains(step), gos.contains(step)) {
            (true, false) => {
                problems.push(format!("the toy has {step}, and Go's toy has no such step"))
            }
            (false, true) => {
                problems.push(format!("Go's toy has {step}, and the toy has no such step"))
            }
            _ => {}
        }
    }
    (all.into_iter().collect(), problems)
}

/// The directories named step* in each of [`STEP_DIRS`] under `toy`, as
/// slash paths under it. Each of those directories has one at least.
fn step_dirs(toy: &Path) -> BTreeSet<String> {
    let mut steps = BTreeSet::new();
    for dir in STEP_DIRS {
        let d = toy.join(dir);
        let n = steps.len();
        for e in fs::read_dir(&d).unwrap_or_else(|e| panic!("{}: {e}", d.display())) {
            let e = e.unwrap();
            let name = e.file_name().into_string().expect("UTF-8 name");
            if e.path().is_dir() && name.starts_with("step") {
                steps.insert(if dir.is_empty() {
                    name
                } else {
                    format!("{dir}/{name}")
                });
            }
        }
        assert!(steps.len() > n, "{} has no step", d.display());
    }
    steps
}

/// A step only the toy has, or only Go's toy, is a problem, and the steps
/// compared are those of both.
#[test]
fn a_step_only_one_toy_has_fails() {
    let base = Path::new(env!("CARGO_TARGET_TMPDIR"))
        .join(format!("walkthrough-goldens-steps-{}", std::process::id()));
    let _ = fs::remove_dir_all(&base);
    for dir in [
        "toy/step01",
        "toy/step02",
        "toy/step04",
        "toy/tutorial/step01",
        "toy/tutorial/step03",
        "go/step01",
        "go/step03/testdata",
        "go/step04/testdata",
        "go/tutorial/step01",
        "go/tutorial/step02/testdata",
    ] {
        let d = base.join(dir);
        fs::create_dir_all(&d).unwrap_or_else(|e| panic!("{}: {e}", d.display()));
    }
    let (steps, problems) = steps(&base.join("toy"), &base.join("go"));
    fs::remove_dir_all(&base).unwrap_or_else(|e| panic!("{}: {e}", base.display()));
    let want_steps = [
        "step01",
        "step02",
        "step03",
        "step04",
        "tutorial/step01",
        "tutorial/step02",
        "tutorial/step03",
    ];
    assert!(steps == want_steps, "steps {steps:?}, want {want_steps:?}");
    let want_problems = [
        "the toy has step02, and Go's toy has no such step",
        "Go's toy has step03, and the toy has no such step",
        "Go's toy has tutorial/step02, and the toy has no such step",
        "the toy has tutorial/step03, and Go's toy has no such step",
    ];
    assert!(
        problems == want_problems,
        "problems {problems:#?}, want {want_problems:#?}"
    );
}

/// Compares the toy's goldens that wait on `part`, every golden that waits
/// on none where `part` is "", with Go's.
fn compare(part: &str) {
    let toy = workspace().join("crates/hypercase").join(TOY);
    let gos = go_tree().join(TOY);
    let (steps, mut problems) = steps(&toy, &gos);
    let mut fired = vec![0; RULES.len()];
    let mut compared = 0;
    for step in &steps {
        let ours = |p: &String| waits_on(&format!("{step}/{p}")) == part;
        let mut got = testdata_files(&toy.join(step));
        let mut want = testdata_files(&gos.join(step));
        got.retain(|p, _| ours(p));
        want.retain(|p, _| ours(p));
        compared += want.len();
        for (p, data) in &want {
            let rel = format!("{TOY}/{step}/{p}");
            let text = std::str::from_utf8(data).unwrap_or_else(|_| panic!("{rel} is not UTF-8"));
            let want = apply(RULES, &rel, text, &mut fired);
            match got.get(p) {
                None => problems.push(format!("the toy has no {step}/{p}")),
                Some(g) if g != want.as_bytes() => problems.push(format!(
                    "the toy's {step}/{p} differs from Go's, as the rewrite table rewrites it (-Go's +the toy's):\n{}",
                    diff::lines(want.as_bytes(), g)
                )),
                Some(_) => {}
            }
        }
        for p in got.keys() {
            if !want.contains_key(p) {
                problems.push(format!("the toy's {step}/{p} is no golden of Go's toy"));
            }
        }
    }
    if !part.is_empty() {
        let n = WAITING.iter().filter(|(_, p)| *p == part).count();
        assert!(
            compared == n,
            "Go's toy has {compared} of the {n} goldens that wait on {part}"
        );
    }
    assert!(
        problems.is_empty(),
        "the toy's goldens are not Go's:\n{}",
        problems.join("\n")
    );
}
