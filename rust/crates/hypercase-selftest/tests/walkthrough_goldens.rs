// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

//! The walkthrough's toy has the steps of Go's toy, and no other, and
//! commits Go's goldens. In each step of the toy,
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

use std::collections::{BTreeMap, BTreeSet};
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

/// The steps of the toy at `toy` and of Go's toy at `vendored`: the
/// directories named step* in each of [`STEP_DIRS`], as slash paths under
/// the toy, sorted, with a problem for each step that only one of the two
/// has. Go's toy has the steps `vendored` has a directory of, and those of
/// `no_goldens`, whose directories it doesn't vendor, since they have no
/// goldens: a step of `no_goldens` that `vendored` has is a problem too.
fn steps(toy: &Path, vendored: &Path, no_goldens: &[&str]) -> (Vec<String>, Vec<String>) {
    let ours = step_dirs(toy);
    let vendored = step_dirs(vendored);
    let mut gos = vendored.clone();
    gos.extend(no_goldens.iter().map(|s| (*s).to_owned()));
    let all: BTreeSet<String> = ours.union(&gos).cloned().collect();
    let mut problems = Vec::new();
    for step in &all {
        if no_goldens.contains(&step.as_str()) && vendored.contains(step) {
            problems.push(format!(
                "Go's toy vendors {step}, which NO_GOLDENS lists as a step with no goldens"
            ));
        }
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

/// A step only the toy has, or only Go's toy, is a problem, whether or not
/// it has goldens, as is a step listed as having no goldens that Go's toy
/// vendors, and the steps compared are those of both.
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
        "go/step03/testdata",
        "go/step04/testdata",
        "go/tutorial/step01/testdata",
        "go/tutorial/step02/testdata",
    ] {
        let d = base.join(dir);
        fs::create_dir_all(&d).unwrap_or_else(|e| panic!("{}: {e}", d.display()));
    }
    let no_goldens = ["step01", "step05", "tutorial/step01"];
    let (steps, problems) = steps(&base.join("toy"), &base.join("go"), &no_goldens);
    fs::remove_dir_all(&base).unwrap_or_else(|e| panic!("{}: {e}", base.display()));
    let want_steps = [
        "step01",
        "step02",
        "step03",
        "step04",
        "step05",
        "tutorial/step01",
        "tutorial/step02",
        "tutorial/step03",
    ];
    assert!(steps == want_steps, "steps {steps:?}, want {want_steps:?}");
    let want_problems = [
        "the toy has step02, and Go's toy has no such step",
        "Go's toy has step03, and the toy has no such step",
        "Go's toy has step05, and the toy has no such step",
        "Go's toy vendors tutorial/step01, which NO_GOLDENS lists as a step with no goldens",
        "Go's toy has tutorial/step02, and the toy has no such step",
        "the toy has tutorial/step03, and Go's toy has no such step",
    ];
    assert!(
        problems == want_problems,
        "problems {problems:#?}, want {want_problems:#?}"
    );
}

/// The steps of Go's toy that have no goldens, the first of the walkthrough
/// and of the tutorial, so that third_party/hypercase has no directory of
/// theirs.
const NO_GOLDENS: &[&str] = &["step01", "tutorial/step01"];

/// Compares the toy's goldens that wait on `part`, every golden that waits
/// on none where `part` is "", with Go's.
fn compare(part: &str) {
    let toy = workspace().join("crates/hypercase").join(TOY);
    let vendored = workspace().join("third_party/hypercase").join(TOY);
    let (steps, mut problems) = steps(&toy, &vendored, NO_GOLDENS);
    let mut fired = vec![0; RULES.len()];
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
