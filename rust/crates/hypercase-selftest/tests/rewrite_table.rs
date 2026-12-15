// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

//! The rewrite table holds over the vendored files: every rule fires
//! exactly as often as it says, so none is unused.

use std::fs;
use std::path::{Path, PathBuf};

use hypercase_selftest::rewrite::{RULES, check};

fn vendored() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../third_party/hypercase")
}

/// The slash paths of the files under `dir`, relative to `base`, sorted.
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
            out.push(parts.join("/"));
        }
    }
}

#[test]
fn every_rule_fires_as_it_says() {
    let base = vendored();
    let mut paths = Vec::new();
    walk(&base, &base, &mut paths);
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
