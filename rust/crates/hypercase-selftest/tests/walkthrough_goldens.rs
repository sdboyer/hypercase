// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

//! The walkthrough's toy has the steps of Go's toy, and no other, and
//! commits Go's goldens. In each step of the toy,
//! crates/hypercase/walkthrough/sheets/stepNN, and of its tutorial,
//! crates/hypercase/walkthrough/sheets/tutorial/stepNN, every file under a
//! testdata/ directory is the file of Go's toy at its path, under the Go
//! tree's walkthrough/sheets/, as the rewrite table rewrites it, and the
//! step has no other. A registry of a package of the toy is at the top of
//! the repository, in Rust's directory of them, named by the package's path
//! from there, where Go's toy has the registry of the package at the same
//! path below it in Go's. So the toy's corpus tests, which compare what each
//! hypercase and each package gives with those files, pass on Go's goldens, and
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
use hypercase::internal::root::REGISTRIES;
use hypercase::toolchain::LANG;
use hypercase_selftest::go_tree;
use hypercase_selftest::rewrite::{RULES, apply};

/// The toy's directory, as a slash path under crates/hypercase/ and under
/// the Go tree.
const TOY: &str = "walkthrough/sheets";

/// The toy's directory in the Rust tree, rust/, as a slash path from the
/// top of the repository, which is the Go tree.
const RUST_TOY: &str = "rust/crates/hypercase/walkthrough/sheets";

/// The directories under the toy whose steps the toy has, as slash paths
/// under it: the toy's own, and the tutorial's.
const STEP_DIRS: &[&str] = &["", "tutorial"];

/// The Rust tree, `rust/`, whose `crates/` has hypercase's crates.
fn rust_dir() -> PathBuf {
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

/// The path, from the top of the repository, of a file of the language
/// `lang`'s harness directory of a package below the toy at `toy`, `rest`
/// being the rest of the directory's name after the toy's path, then the
/// file's path in it, both slash paths, the toy's from the top: the
/// language's directory at the top, and the package's path from there,
/// each / written ~.
fn toy_registry(lang: &str, toy: &str, rest: &str) -> String {
    format!("{REGISTRIES}/{lang}/{}~{}", toy.replace('/', "~"), rest)
}

/// The files of the language `lang`'s harness directories of the packages
/// below the toy at `toy`, a slash path from the top of the repository,
/// their registries among them, each by the rest of its directory's name
/// after the toy's path, then its path in the directory, with their bytes.
fn toy_registries(lang: &str, toy: &str) -> BTreeMap<String, Vec<u8>> {
    let dir = go_tree().join(REGISTRIES).join(lang);
    let prefix = format!("{}~", toy.replace('/', "~"));
    let mut out = BTreeMap::new();
    for e in fs::read_dir(&dir).unwrap_or_else(|e| panic!("{}: {e}", dir.display())) {
        let e = e.unwrap();
        let name = e.file_name().into_string().expect("UTF-8 name");
        if let Some(rest) = name.strip_prefix(&prefix) {
            for (p, data) in files_under(&e.path()) {
                out.insert(format!("{rest}/{p}"), data);
            }
        }
    }
    out
}

/// The files under `dir`, by their slash paths from it, with their bytes.
fn files_under(dir: &Path) -> BTreeMap<String, Vec<u8>> {
    let mut out = BTreeMap::new();
    let mut dirs = vec![String::new()];
    while let Some(d) = dirs.pop() {
        let full = dir.join(&d);
        for e in fs::read_dir(&full).unwrap_or_else(|e| panic!("{}: {e}", full.display())) {
            let e = e.unwrap();
            let name = e.file_name().into_string().expect("UTF-8 name");
            let p = if d.is_empty() {
                name
            } else {
                format!("{d}/{name}")
            };
            if e.file_type()
                .unwrap_or_else(|e| panic!("{p}: {e}"))
                .is_dir()
            {
                dirs.push(p);
                continue;
            }
            let data = fs::read(e.path()).unwrap_or_else(|e| panic!("{p}: {e}"));
            out.insert(p, data);
        }
    }
    out
}

/// Each file of the harness directory of a package of the toy is Go's
/// toy's at the same path in the harness directory of the package at the
/// same path below it, as the rewrite table rewrites it, and the toy has
/// no other.
#[test]
fn the_toys_harness_directories_are_gos() {
    let got = toy_registries(LANG.rust, RUST_TOY);
    let want = toy_registries(LANG.go, TOY);
    assert!(!want.is_empty(), "Go's toy has no harness directory");
    let mut fired = vec![0; RULES.len()];
    let mut problems = Vec::new();
    for (rest, data) in &want {
        let rel = toy_registry(LANG.go, TOY, rest);
        let text = std::str::from_utf8(data).unwrap_or_else(|_| panic!("{rel} is not UTF-8"));
        let want = apply(RULES, &rel, text, &mut fired);
        let p = toy_registry(LANG.rust, RUST_TOY, rest);
        match got.get(rest) {
            None => problems.push(format!("the toy has no {p}")),
            Some(g) if g != want.as_bytes() => problems.push(format!(
                "the toy's {p} differs from Go's, as the rewrite table rewrites it (-Go's +the toy's):\n{}",
                diff::lines(want.as_bytes(), g)
            )),
            Some(_) => {}
        }
    }
    for rest in got.keys() {
        if !want.contains_key(rest) {
            problems.push(format!(
                "the toy's {} is no file of Go's toy's harness directories",
                toy_registry(LANG.rust, RUST_TOY, rest)
            ));
        }
    }
    assert!(
        problems.is_empty(),
        "the toy's harness directories are not Go's:\n{}",
        problems.join("\n")
    );
}

/// Each golden [`WAITING`] lists is one of Go's toy that the toy doesn't
/// match yet, as the rewrite table rewrites it. Once the toy matches it, or
/// Go's toy has no such golden, its line fails here, so that it is
/// removed, as a line of pending.txt is once its test passes.
#[test]
fn every_waiting_golden_still_differs() {
    let toy = rust_dir().join("crates/hypercase").join(TOY);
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
    let toy = rust_dir().join("crates/hypercase").join(TOY);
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
        let mut gos_files = BTreeSet::new();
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
            gos_files.insert(p.clone());
        }
        for p in got.keys() {
            if !gos_files.contains(p) {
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
