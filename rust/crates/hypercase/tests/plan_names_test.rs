// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

//! The workspace's crates, the walkthrough's toy among them, name no part
//! of a plan that nothing in the repository defines. The README lists the parts of catching up with Go
//! hypercase, such as `C8`, and a test that waits on one gives it as its
//! reason; a part with a letter after its number, such as `C8` and then
//! `c`, is a name from a plan the README doesn't have, so a comment names
//! what it means instead: the Go function still to port, the step, or the
//! part.

use std::fs;
use std::path::{Path, PathBuf};

/// Adds to `out` the `.rs` files under `dir`, but those of a build's
/// target directory.
fn walk(dir: &Path, out: &mut Vec<PathBuf>) {
    for entry in fs::read_dir(dir).unwrap_or_else(|e| panic!("{}: {e}", dir.display())) {
        let entry = entry.unwrap_or_else(|e| panic!("{}: {e}", dir.display()));
        let path = entry.path();
        let ty = entry
            .file_type()
            .unwrap_or_else(|e| panic!("{}: {e}", path.display()));
        if ty.is_dir() {
            if entry.file_name() != "target" {
                walk(&path, out);
            }
        } else if path.extension().is_some_and(|x| x == "rs") {
            out.push(path);
        }
    }
}

/// The words of `line` that are a part's number with a letter after it: C,
/// digits, and one lowercase letter, with no letter, digit or underscore on
/// either side.
fn plan_names(line: &str) -> Vec<&str> {
    line.split(|c: char| !(c.is_ascii_alphanumeric() || c == '_'))
        .filter(|w| {
            let Some(rest) = w.strip_prefix('C') else {
                return false;
            };
            let Some(digits) = rest.strip_suffix(|c: char| c.is_ascii_lowercase()) else {
                return false;
            };
            !digits.is_empty() && digits.bytes().all(|b| b.is_ascii_digit())
        })
        .collect()
}

/// A part with a letter after its number is a plan name; the README's
/// parts, the sheet's cells, and a commit's hash are not. The names are
/// made, so this file has none.
#[test]
fn test_plan_names() {
    let (c8c, c10b) = ("C8".to_owned() + "c", "C10".to_owned() + "b");
    let line = format!(
        "{c8c} ports it ({c10b}); catch-up: C8; C1, C103 and cf468afac8d7, {c8c}_y, {c8c}c"
    );
    assert_eq!(plan_names(&line), [c8c, c10b]);
}

/// No `.rs` file under the workspace's crates names a part with a letter
/// after its number.
#[test]
fn test_no_plan_names() {
    let root = &Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    let mut files = Vec::new();
    walk(root, &mut files);
    files.sort();
    let mut found = Vec::new();
    for f in &files {
        let text = fs::read_to_string(f).unwrap_or_else(|e| panic!("{}: {e}", f.display()));
        for (i, line) in text.lines().enumerate() {
            for w in plan_names(line) {
                let rel = f.strip_prefix(root).unwrap_or(f);
                found.push(format!("{}:{}: {w}", rel.display(), i + 1));
            }
        }
    }
    assert!(
        found.is_empty(),
        "names of parts that the README doesn't list:\n{}",
        found.join("\n")
    );
}
