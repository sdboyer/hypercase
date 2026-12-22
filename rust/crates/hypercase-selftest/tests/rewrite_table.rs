// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

//! The rewrite table is right for the Go tree's files the self-tests read:
//! every rule fires exactly as often as it says, so none is unused.

use std::fs;
use std::path::Path;

use hypercase::archive::LOCK_FILE;
use hypercase_selftest::go_tree;
use hypercase_selftest::rewrite::{RULES, check};

/// The directories of the Go tree whose testdata/ files the self-tests
/// read: the root package's fixtures and transcripts, and the walkthrough
/// toy's goldens.
const DIRS: &[&str] = &["testdata", "walkthrough/sheets"];

/// The slash paths, relative to `base`, of the files under `dir` that lie
/// in a testdata/ directory. It leaves out the lock file, which git
/// ignores.
fn walk(base: &Path, dir: &Path, out: &mut Vec<String>) {
    for entry in fs::read_dir(dir).unwrap_or_else(|e| panic!("{}: {e}", dir.display())) {
        let path = entry.unwrap().path();
        if path.is_dir() {
            walk(base, &path, out);
        } else {
            let rel = path.strip_prefix(base).unwrap();
            let parts: Vec<&str> = rel
                .components()
                .map(|c| c.as_os_str().to_str().expect("UTF-8 path"))
                .collect();
            if parts[parts.len() - 1] != LOCK_FILE && parts[..parts.len() - 1].contains(&"testdata")
            {
                out.push(parts.join("/"));
            }
        }
    }
}

#[test]
#[ignore = "catch-up: C12"]
fn every_rule_fires_as_it_says() {
    let base = go_tree();
    let mut paths = Vec::new();
    for dir in DIRS {
        walk(&base, &base.join(dir), &mut paths);
    }
    paths.sort();
    // Only the files some rule applies to are read, and each is text.
    let texts: Vec<(String, String)> = paths
        .into_iter()
        .filter(|p| RULES.iter().any(|r| p.starts_with(r.scope)))
        .map(|p| {
            let data = fs::read(base.join(&p)).unwrap_or_else(|e| panic!("{p}: {e}"));
            let text = String::from_utf8(data).unwrap_or_else(|_| panic!("{p} is not UTF-8"));
            (p, text)
        })
        .collect();
    let problems = check(RULES, texts.iter().map(|(p, t)| (p.as_str(), t.as_str())));
    assert!(
        problems.is_empty(),
        "the rewrite table doesn't hold:\n{}",
        problems.join("\n")
    );
}
