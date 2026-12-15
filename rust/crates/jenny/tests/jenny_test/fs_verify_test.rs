// Ported from github.com/sdboyer/jenny/fs_verify_test.go (0b7b485).
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

// TestWriteVerifyHonorContext is not ported: Write and Verify take no
// context. TestVerifyEmptyPrefixIsWorkingDir, which changes the working
// directory, is in verify_cwd_test.rs, a test binary of its own.

use std::error::Error as _;

use jenny::fs::{DirEntry, FileInfo, Fs, MapFs, PathError};
use jenny::{DriftError, Error, File, new_file};

use crate::common::{TempDir, fs_with, is, src};

/// Go: TestVerifyErrorOrderIsDeterministic.
#[test]
fn test_verify_error_order_is_deterministic() {
    let fl: Vec<File> = (0..100)
        .map(|i| new_file(format!("f{i:03}"), "x", &[src("test")]).into())
        .collect();
    let jfs = fs_with(&fl);
    let dir = TempDir::new();
    let mut first = String::new();
    for i in 0..5 {
        let err = jfs.verify(dir.path()).expect_err("expected errors");
        if i == 0 {
            first = err.to_string();
            let lines: Vec<&str> = first.split('\n').collect();
            assert!(
                lines.is_sorted(),
                "Verify errors are not in path order:\n{first}"
            );
        } else {
            assert_eq!(
                err.to_string(),
                first,
                "Verify error text differs between runs"
            );
        }
    }
}

/// Go: TestVerifyFSDriftErrors.
#[test]
fn test_verify_fs_drift_errors() {
    let jfs = fs_with(&[
        new_file("a/missing.txt", "a", &[src("test")]).into(),
        new_file("b/changed.txt", "new\n", &[src("test")]).into(),
        new_file("c/same.txt", "c", &[src("test")]).into(),
    ]);
    let persisted: MapFs = [
        ("b/changed.txt", "old\n"),
        ("c/same.txt", "c"),
        ("d/extra.txt", "not generated"),
    ]
    .iter()
    .map(|(p, d)| ((*p).to_owned(), d.as_bytes().to_vec()))
    .collect();

    let err = jfs.verify_fs(&persisted).unwrap_err();
    // A joined error wraps errors and has no source; a wrapping error has
    // the one it wraps as its source.
    let joined = err.wrapped();
    if joined.is_empty() || err.source().is_some() {
        panic!("VerifyFS returned {err:?}, want joined DriftErrors: {err}");
    }
    let got: Vec<DriftError> = joined
        .iter()
        .map(|e| match e.find::<DriftError>() {
            Some(de) => de.clone(),
            None => panic!("joined error {e:?} is not a DriftError: {e}"),
        })
        .collect();
    assert_eq!(got.len(), 2, "DriftErrors: {err}");
    assert_eq!(
        got[0],
        DriftError {
            path: "a/missing.txt".to_owned(),
            missing: true,
            diff: String::new(),
        }
    );
    assert!(
        got[1].path == "b/changed.txt"
            && !got[1].missing
            && got[1].diff.contains('-')
            && got[1].diff.contains("old")
            && got[1].diff.contains("new"),
        "second DriftError = {:?}, want a diff of b/changed.txt from old to new",
        got[1]
    );
}

/// Go: TestVerifyFSMatches.
#[test]
fn test_verify_fs_matches() {
    let jfs = fs_with(&[
        new_file("a.txt", "a", &[src("test")]).into(),
        new_file("d/b.txt", "b", &[src("test")]).into(),
    ]);
    if let Err(err) = jfs.verify_fs(&jfs) {
        panic!("FS doesn't verify against itself: {err}");
    }
    let persisted: MapFs = [("a.txt", "a"), ("d/b.txt", "b")]
        .iter()
        .map(|(p, d)| ((*p).to_owned(), d.as_bytes().to_vec()))
        .collect();
    if let Err(err) = jfs.verify_fs(&persisted) {
        panic!("FS doesn't verify against an equal MapFS: {err}");
    }
}

/// errFS fails to read one name with err, and reads the rest from fsys.
/// Go's has only Open, through which io/fs reads files.
struct ErrFs {
    fsys: MapFs,
    name: &'static str,
    err: Error,
}

impl ErrFs {
    fn check(&self, name: &str) -> Result<(), Error> {
        if name == self.name {
            return Err(PathError::new("open", name, self.err.clone()).into());
        }
        Ok(())
    }
}

impl Fs for ErrFs {
    fn read_file(&self, name: &str) -> Result<Vec<u8>, Error> {
        self.check(name)?;
        self.fsys.read_file(name)
    }

    fn read_dir(&self, name: &str) -> Result<Vec<DirEntry>, Error> {
        self.check(name)?;
        self.fsys.read_dir(name)
    }

    fn stat(&self, name: &str) -> Result<FileInfo, Error> {
        self.check(name)?;
        self.fsys.stat(name)
    }

    fn os_root(&self) -> Option<&str> {
        None
    }
}

/// A failure to read the persisted copy is not drift, and replaces any
/// drift found, as it would otherwise hide which files could not be
/// checked. Go: TestVerifyFSReadErrorIsNotDrift.
#[test]
fn test_verify_fs_read_error_is_not_drift() {
    let jfs = fs_with(&[
        new_file("a.txt", "a", &[src("test")]).into(),
        new_file("b.txt", "b", &[src("test")]).into(),
    ]);
    let err_broken = Error::new("broken");
    let err = jfs
        .verify_fs(&ErrFs {
            fsys: MapFs::default(),
            name: "b.txt",
            err: err_broken.clone(),
        })
        .unwrap_err();
    assert!(
        is(&err, &err_broken),
        "VerifyFS returned {err}, want the read error"
    );
    if let Some(de) = err.find::<DriftError>() {
        panic!("read error reported alongside drift {de:?}");
    }
}

/// Verify reads the directory through fs::dir_fs, so DriftError paths are
/// slash-separated names relative to the directory, on every OS. Go:
/// TestVerifyDriftPathsAreSlashSeparated.
#[test]
fn test_verify_drift_paths_are_slash_separated() {
    let jfs = fs_with(&[new_file("sub/dir/a.txt", "a", &[src("test")]).into()]);
    let dir = TempDir::new();
    std::fs::create_dir_all(dir.join("sub/dir")).unwrap();
    std::fs::write(dir.join("sub/dir/a.txt"), b"changed").unwrap();
    let err = jfs.verify(dir.path()).unwrap_err();
    let Some(de) = err.find::<DriftError>() else {
        panic!("Verify returned {err}, want a DriftError");
    };
    assert!(
        de.path == "sub/dir/a.txt" && !de.missing,
        "DriftError = {de:?}, want a diff at sub/dir/a.txt"
    );
}
