// Ported from github.com/sdboyer/jenny/paths_test.go (0b7b485).
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

use std::path::{Component, Path, PathBuf};

use jenny::{Error, File, new_file};

use crate::common::{TempDir, fs_with, src};

/// pathCases are File paths and whether File.validate accepts them.
/// Validate uses slash semantics on every OS, so each case has the same
/// answer everywhere; the inputs that path/filepath reads differently on
/// Windows are written out explicitly rather than built with filepath.
const PATH_CASES: &[(&str, &str, bool)] = &[
    ("plain", "a.go", true),
    ("nested", "a/b/c.go", true),
    ("absolute", "/x", false),
    ("parent", "../x", false),
    ("inner parent", "a/../../x", false),
    ("dot", "./x", false),
    ("empty element", "a//b", false),
    ("trailing slash", "a/", false),
    ("backslash separator", r"a\b", false),
    ("backslash escape", r"a\..\..\b", false),
    ("UNC", r"\\host\share\x", false),
    ("drive absolute", "C:/x", false),
    ("drive relative", "C:x", false),
    ("drive only", "C:", false),
    ("stream name", "a.go:stream", false),
    ("NUL byte", "a\x00b", false),
    ("device", "nul", false),
    ("device upper", "CON", false),
    ("device in dir", "pkg/aux/x.go", false),
    ("device with extension", "aux.go", false),
    ("device with two exts", "prn.tar.gz", false),
    ("device trailing space", "con .txt", false),
    ("COM port", "com1", false),
    ("LPT port with extension", "LPT9.txt", false),
    ("superscript port", "COM\u{b9}", false),
    ("console input", "CONIN$", false),
    ("console output", "conout$.log", false),
    ("device prefix", "console.go", true),
    ("device suffix", "auxiliary/x.go", true),
    ("device in name", "nul_test.go", true),
    ("COM port zero", "com0", true),
    ("COM port two digits", "com10", true),
    ("dotfile", ".gitignore", true),
    ("device as later extension", "x.nul", true),
];

/// Go: TestFileValidatePaths.
#[test]
fn test_file_validate_paths() {
    for &(name, path, valid) in PATH_CASES {
        let err = new_file(path, "", &[src("t")]).validate();
        assert_eq!(
            err.is_ok(),
            valid,
            "{name}: Validate({path:?}) = {err:?}, want valid {valid}"
        );
    }
}

/// Every path Validate accepts must be writable on the OS running the test,
/// and stay beneath the directory it's written to. Go:
/// TestValidPathsLocalize, which asks path/filepath's Localize and IsLocal
/// of each path. Here FS::write, which localizes the path, writes it
/// beneath a directory, and the path's OS form must be local and name the
/// file written.
#[test]
fn test_valid_paths_localize() {
    for &(name, path, valid) in PATH_CASES {
        if !valid {
            continue;
        }
        let dir = TempDir::new();
        let jfs = fs_with(&[new_file(path, "x", &[src("t")]).into()]);
        if let Err(err) = jfs.write(dir.path()) {
            panic!("{name}: Validate accepts {path:?}, but Write rejects it: {err}");
        }
        let local: PathBuf = path.split('/').collect();
        assert!(
            local
                .components()
                .all(|c| matches!(c, Component::Normal(_)))
                && std::fs::read(Path::new(dir.path()).join(&local)).is_ok_and(|d| d == b"x"),
            "{name}: Validate accepts {path:?}, but it localizes to non-local {local:?}"
        );
    }
}

/// Prefix joins with slash semantics, so a prefix that only means a
/// directory on some OSes is caught on every OS. Go:
/// TestPrefixRejectsNonPortableDir.
#[test]
fn test_prefix_rejects_non_portable_dir() {
    let j = jenny::r#for::<String>([]).new("J", |s: &String| -> Result<Option<File>, Error> {
        Ok(Some(new_file(s.as_str(), "", &[]).into()))
    });
    let x = ["x.go".to_owned()];
    for dir in [r"pkg\api", "C:", "C:/pkg", "/abs", "../up", "nul"] {
        assert!(
            j.clone().prefix(dir).generate(&x).is_err(),
            "Prefix({dir:?}) produced a valid path"
        );
    }
    let fl = j.prefix("pkg/api").generate(&x).unwrap();
    assert_eq!(fl[0].path(), "pkg/api/x.go");
}
