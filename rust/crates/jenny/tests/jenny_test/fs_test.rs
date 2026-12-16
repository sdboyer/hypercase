// Ported from github.com/sdboyer/jenny/fs_test.go (0b7b485).
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

use jenny::{File, Files, bytes_mapper, new_file, new_fs};

use crate::common::{TempDir, contents, fs_with, src, strmap};

/// Go: TestWriteVerify.
#[test]
fn test_write_verify() {
    let dir = TempDir::new();
    let jfs = fs_with(&[
        new_file("a.txt", "a", &[src("test")]).into(),
        new_file("sub/b.txt", "b", &[src("test")]).into(),
    ]);

    assert!(
        jfs.verify(dir.path()).is_err(),
        "expected Verify to fail before Write"
    );
    jfs.write(dir.path()).unwrap();
    if let Err(err) = jfs.verify(dir.path()) {
        panic!("Verify after Write: {err}");
    }

    std::fs::write(dir.join("sub/b.txt"), b"changed").unwrap();
    std::fs::remove_file(dir.join("a.txt")).unwrap();
    let err = jfs.verify(dir.path()).expect_err("expected Verify to fail");
    assert!(
        err.to_string()
            .contains("a.txt: generated file should exist"),
        "missing file not reported: {err}"
    );
    assert!(
        err.to_string().contains("b.txt would have changed"),
        "changed file not reported: {err}"
    );
}

/// Go: TestVerifyManyMismatches, which runs with -race to check that
/// Verify collects errors from concurrent goroutines.
#[test]
fn test_verify_many_mismatches() {
    let fl: Vec<File> = (0..200)
        .map(|i| new_file(format!("f{i:03}"), "x", &[src("test")]).into())
        .collect();
    let dir = TempDir::new();
    let err = fs_with(&fl)
        .verify(dir.path())
        .expect_err("expected errors");
    assert_eq!(
        err.to_string().matches("should exist").count(),
        fl.len(),
        "missing-file errors"
    );
}

/// Go: TestWriteCannotEscapeRoot.
#[test]
fn test_write_cannot_escape_root() {
    let mut jfs = new_fs();
    assert!(
        jfs.add(&[new_file("../escaped.txt", "x", &[src("test")]).into()])
            .is_err(),
        "FS accepted a File whose path escapes the root"
    );
}

/// Go: TestMergeMap.
#[test]
fn test_merge_map() {
    let mut a = fs_with(&[new_file("a", "a", &[src("test")]).into()]);
    let b = fs_with(&[new_file("b", "b", &[src("test")]).into()]);
    a.merge(&b).unwrap();
    assert!(
        a.merge(&b).is_err(),
        "expected duplicate path error on second Merge"
    );

    let m = a
        .map(bytes_mapper(|_: &File, data: Vec<u8>| {
            let mut out = b"!".to_vec();
            out.extend(data);
            Ok(out)
        }))
        .unwrap();
    assert_eq!(contents(&m.as_files()), strmap(&[("a", "!a"), ("b", "!b")]));
}

/// Go: TestFilesValidate, whose case "nil" has no counterpart: a Files
/// cannot hold a nil.
#[test]
fn test_files_validate() {
    let f = |p: &str| -> File { new_file(p, "", &[src("t")]).into() };
    let tests: Vec<(&str, Files, bool)> = vec![
        ("ok", Files(vec![f("a"), f("b")]), false),
        ("duplicate", Files(vec![f("a"), f("a")]), true),
        ("case-insensitive dupe", Files(vec![f("a"), f("A")]), true),
        ("absolute", Files(vec![f("/a")]), true),
        ("nested", Files(vec![f("a/b/c.go")]), false),
        ("parent escape", Files(vec![f("../a")]), true),
        ("inner parent escape", Files(vec![f("a/../../b")]), true),
        ("dot element", Files(vec![f("./a")]), true),
        ("empty element", Files(vec![f("a//b")]), true),
        ("trailing slash", Files(vec![f("a/")]), true),
        ("backslash", Files(vec![f(r"a\..\..\b")]), true),
        ("no From", Files(vec![new_file("a", "", &[]).into()]), true),
        ("empty path", Files(vec![f("")]), true),
    ];
    for (name, fl, want_err) in tests {
        let err = fl.validate();
        assert_eq!(
            err.is_err(),
            want_err,
            "{name}: Validate() = {err:?}, wantErr {want_err}"
        );
    }
}
