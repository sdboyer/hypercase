// Ported from github.com/sdboyer/jenny/fs_conflict_test.go (0b7b485).
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

// TestMergeSelf is not ported: merging an FS into itself does not compile,
// as a compile_fail doctest on FS::merge checks. Nor is
// TestMergeWhileSourceChanges, of Merge reading an FS that another
// goroutine adds to: an FS can't be shared between threads.

use jenny::new_file;

use crate::common::{fs_with, src};

/// Go: TestFSCaseInsensitiveConflicts.
#[test]
fn test_fs_case_insensitive_conflicts() {
    let mut jfs = fs_with(&[new_file("pkg/Types.go", "", &[src("first")]).into()]);

    let err = jfs
        .add(&[new_file("pkg/types.go", "", &[src("second")]).into()])
        .expect_err("Add accepted a path differing only by case from an existing one");
    assert!(
        err.to_string()
            .contains("differs only by case from pkg/Types.go"),
        "error doesn't name the conflicting path: {err}"
    );

    let other = fs_with(&[new_file("PKG/types.go", "", &[src("third")]).into()]);
    assert!(
        jfs.merge(&other).is_err(),
        "Merge accepted a path differing only by case from an existing one"
    );

    assert_eq!(jfs.len(), 1, "failed Add/Merge changed the FS");
}
