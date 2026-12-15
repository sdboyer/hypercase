// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

//! The files vendored from hypercase under `third_party/hypercase` are exactly
//! those its MANIFEST lists, byte for byte, so that no golden of Go's can be
//! changed or blessed in place.

use std::fs;
use std::path::{Path, PathBuf};

use sha2::{Digest, Sha256};

/// The files of `third_party/hypercase` that are not vendored from hypercase.
const OWN_FILES: &[&str] = &["MANIFEST", "README.md"];

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../third_party/hypercase")
}

/// The slash-separated paths of the files under `dir`, relative to `base`.
fn walk(base: &Path, dir: &Path, out: &mut Vec<String>) {
    for entry in fs::read_dir(dir).unwrap_or_else(|e| panic!("{}: {e}", dir.display())) {
        let entry = entry.unwrap();
        let path = entry.path();
        let ty = entry.file_type().unwrap();
        if ty.is_dir() {
            walk(base, &path, out);
        } else {
            assert!(
                ty.is_file(),
                "{} is neither a file nor a directory",
                path.display()
            );
            let rel = path.strip_prefix(base).unwrap();
            let parts: Vec<&str> = rel
                .components()
                .map(|c| c.as_os_str().to_str().expect("UTF-8 path"))
                .collect();
            out.push(parts.join("/"));
        }
    }
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

#[test]
fn vendored_files_match_manifest() {
    let root = root();
    let manifest = fs::read_to_string(root.join("MANIFEST")).expect("read MANIFEST");

    let mut listed = Vec::new();
    for (i, line) in manifest.lines().enumerate() {
        let (sum, path) = line
            .split_once("  ")
            .unwrap_or_else(|| panic!("MANIFEST:{}: not `<sha256>  <path>`: {line:?}", i + 1));
        assert!(
            sum.len() == 64 && sum.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')),
            "MANIFEST:{}: not a sha256 in lowercase hex: {sum:?}",
            i + 1
        );
        listed.push((path.to_string(), sum.to_string()));
    }
    assert!(
        manifest.ends_with('\n'),
        "MANIFEST does not end with a newline"
    );
    for w in listed.windows(2) {
        assert!(
            w[0].0 < w[1].0,
            "MANIFEST is not sorted by path, or lists a path twice: {:?} before {:?}",
            w[0].0,
            w[1].0
        );
    }

    let mut found = Vec::new();
    walk(&root, &root, &mut found);
    found.retain(|p| !OWN_FILES.contains(&p.as_str()));
    found.sort();

    let names: Vec<&str> = listed.iter().map(|(p, _)| p.as_str()).collect();
    let unlisted: Vec<&String> = found
        .iter()
        .filter(|p| !names.contains(&p.as_str()))
        .collect();
    let missing: Vec<&str> = names
        .iter()
        .copied()
        .filter(|p| found.binary_search_by(|f| f.as_str().cmp(p)).is_err())
        .collect();
    assert!(
        unlisted.is_empty(),
        "files that MANIFEST does not list: {unlisted:?}"
    );
    assert!(
        missing.is_empty(),
        "files that MANIFEST lists but are absent: {missing:?}"
    );

    let mut changed = Vec::new();
    for (path, sum) in &listed {
        let data = fs::read(root.join(path)).unwrap_or_else(|e| panic!("{path}: {e}"));
        if hex(&Sha256::digest(&data)) != *sum {
            changed.push(path.as_str());
        }
    }
    assert!(
        changed.is_empty(),
        "vendored files that differ from MANIFEST: {changed:?}"
    );
}
