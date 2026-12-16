// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

//! The walkthrough's toy commits Go's goldens. In each step of the toy,
//! crates/hypercase/walkthrough/sheets/stepNN, and of its tutorial,
//! crates/hypercase/walkthrough/sheets/tutorial/stepNN, every file under a
//! testdata/ directory is the file of Go's toy at its path, vendored under
//! third_party/hypercase/walkthrough/sheets/, as the rewrite table rewrites
//! it, and the step holds no other. So the toy's corpus tests, which
//! compare what each case and each package gives with those files, pass on
//! Go's goldens, and an update of the toy that changes one fails here.
//!
//! Where one of Go's goldens records behavior the Rust framework doesn't
//! have yet, [`WAITING`] lists it, with the catch-up part that brings the
//! behavior, and the test of that part compares it.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use hypercase::archive::LOCK_FILE;
use hypercase::internal::diff;
use hypercase_selftest::rewrite::{RULES, apply};

/// The toy's directory, as a slash path under crates/hypercase/ and under
/// third_party/hypercase/.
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
const WAITING: &[(&str, &str)] = &[];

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

/// The steps of the toy, the directories named step* in each of
/// [`STEP_DIRS`], as slash paths under the toy, sorted. Each of those
/// directories has one at least.
fn steps(toy: &Path) -> Vec<String> {
    let mut steps = Vec::new();
    for dir in STEP_DIRS {
        let d = toy.join(dir);
        let n = steps.len();
        for e in fs::read_dir(&d).unwrap_or_else(|e| panic!("{}: {e}", d.display())) {
            let e = e.unwrap();
            let name = e.file_name().into_string().expect("UTF-8 name");
            if e.path().is_dir() && name.starts_with("step") {
                steps.push(if dir.is_empty() {
                    name
                } else {
                    format!("{dir}/{name}")
                });
            }
        }
        assert!(steps.len() > n, "{} has no step", d.display());
    }
    steps.sort();
    steps
}

/// Compares the toy's goldens that wait on `part`, every golden that waits
/// on none where `part` is "", with Go's.
fn compare(part: &str) {
    let toy = workspace().join("crates/hypercase").join(TOY);
    let vendored = workspace().join("third_party/hypercase").join(TOY);
    let steps = steps(&toy);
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
