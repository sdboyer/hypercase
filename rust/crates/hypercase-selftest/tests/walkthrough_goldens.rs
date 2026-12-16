// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

//! The walkthrough's toy commits Go's goldens. In each step of the toy,
//! crates/hypercase/walkthrough/sheets/stepNN, every file under a testdata/
//! directory is the file of Go's toy at its path, vendored under
//! third_party/hypercase/walkthrough/sheets/, as the rewrite table rewrites
//! it, and the step holds no other. So the toy's corpus tests, which
//! compare what each case and each package gives with those files, pass on
//! Go's goldens, and an update of the toy that changes one fails here.
//!
//! A few of Go's goldens record behavior the Rust framework doesn't have
//! yet. [`WAITING`] lists them, each with the catch-up part that brings the
//! behavior, and the test of that part compares them.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use hypercase::archive::LOCK_FILE;
use hypercase::internal::diff;
use hypercase_selftest::rewrite::{RULES, apply};

/// The toy's directory, as a slash path under crates/hypercase/ and under
/// third_party/hypercase/.
const TOY: &str = "walkthrough/sheets";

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
    // An archive's hand-written variants, and the gaps lines of the form
    // variant/*, which the runner reads from C3 on.
    ("step07/testdata/sheet/negative.txtar", "C3"),
    ("step08/testdata/sheet/negative.txtar", "C3"),
    ("step09/testdata/sheet/negative.txtar", "C3"),
    ("step10/testdata/sheet/negative.txtar", "C3"),
    ("step11/testdata/sheet/negative.txtar", "C3"),
    ("step12/testdata/sheet/negative.txtar", "C3"),
    // Step 9 to 12's report pages, whose matrices have a row for each
    // hand-written variant of negative.txtar. Each needs its step's slow
    // report test's update once the step has Go's negative.txtar.
    ("step09/testdata/report.html", "C3"),
    ("step10/testdata/report.html", "C3"),
    ("step11/testdata/report.html", "C3"),
    ("step12/testdata/report.html", "C3"),
    // The findings of step 12's hypothesis circular, which has a polarity
    // line for each hand-written variant of negative.txtar. It needs the
    // step's update once the step has Go's negative.txtar.
    ("step12/testdata/checks/circular.txt", "C3"),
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

/// Step 7 to 12's negative.txtar, with its hand-written variants, is Go's,
/// and so are step 9 to 12's report pages and step 12's findings of
/// circular, which show them.
#[test]
#[ignore = "catch-up: C3"]
fn the_toys_goldens_are_gos_after_c3() {
    compare("C3");
}

/// Compares the toy's goldens that wait on `part`, every golden that waits
/// on none where `part` is "", with Go's.
fn compare(part: &str) {
    let toy = workspace().join("crates/hypercase").join(TOY);
    let vendored = workspace().join("third_party/hypercase").join(TOY);
    let mut steps: Vec<String> = fs::read_dir(&toy)
        .unwrap_or_else(|e| panic!("{}: {e}", toy.display()))
        .map(|e| e.unwrap())
        .filter(|e| e.path().is_dir())
        .map(|e| e.file_name().into_string().expect("UTF-8 name"))
        .filter(|n| n.starts_with("step"))
        .collect();
    steps.sort();
    assert!(
        !steps.is_empty(),
        "the toy at {} has no step",
        toy.display()
    );
    let mut fired = vec![0; RULES.len()];
    let mut problems = Vec::new();
    let mut compared = 0;
    for step in &steps {
        let ours = |p: &String| waits_on(&format!("{step}/{p}")) == part;
        let mut got = testdata_files(&toy.join(step));
        let mut want = testdata_files(&vendored.join(step));
        got.retain(|p, _| ours(p));
        want.retain(|p, _| ours(p));
        compared += want.len();
        for (p, data) in &want {
            let vpath = format!("{TOY}/{step}/{p}");
            let text = std::str::from_utf8(data).unwrap_or_else(|_| panic!("{vpath} is not UTF-8"));
            let want = apply(RULES, &vpath, text, &mut fired);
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
