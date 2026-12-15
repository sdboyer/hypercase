// Ported from github.com/sdboyer/jenny/fs_iofs_test.go (0b7b485).
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

use jenny::fs::{Fs, Step, walk_dir};
use jenny::{FS, new_file};

use crate::common::{fs_with, src};

/// Checks that fsys holds exactly the regular files expected, and that what
/// it says of them, and of the directories it walks through, agrees. Go's
/// test checks the files with fstest.TestFS, which is not ported.
fn check_fs(fsys: &dyn Fs, expected: &[&str]) {
    let mut files = Vec::new();
    walk_dir(fsys, ".", &mut |path, d, err| {
        if let Some(err) = err {
            return Err(err);
        }
        let d = d.expect("an entry without an error");
        let info = fsys.stat(path)?;
        assert_eq!(info.is_dir(), d.is_dir(), "{path}: stat and entry disagree");
        if d.is_dir() {
            for e in fsys.read_dir(path)? {
                let name = if path == "." {
                    e.name().to_owned()
                } else {
                    format!("{path}/{}", e.name())
                };
                let info = fsys.stat(&name)?;
                assert_eq!(e.is_dir(), info.is_dir(), "{name}");
                assert_eq!(e.info().size(), info.size(), "{name}");
            }
        } else {
            let data = fsys.read_file(path)?;
            assert_eq!(info.size(), data.len() as i64, "{path}: size");
            files.push(path.to_owned());
        }
        Ok(Step::Continue)
    })
    .expect("WalkDir");
    assert_eq!(files, expected);
}

/// Go: TestFSConformsToIOFS.
#[test]
fn test_fs_conforms_to_iofs() {
    let jfs = fs_with(&[
        new_file("a.txt", "a", &[src("test")]).into(),
        new_file("d/b.txt", "b", &[src("test")]).into(),
        new_file("d/e/c.txt", "c", &[src("test")]).into(),
    ]);
    check_fs(&jfs, &["a.txt", "d/b.txt", "d/e/c.txt"]);
    assert_eq!(jfs.glob("*.txt").unwrap(), ["a.txt"]);
    assert_eq!(jfs.glob("d/*").unwrap(), ["d/b.txt", "d/e"]);
    assert_eq!(jfs.glob("*/*/c.txt").unwrap(), ["d/e/c.txt"]);
    assert_eq!(jfs.glob("d/b.txt").unwrap(), ["d/b.txt"]);
    assert!(jfs.glob("x").unwrap().is_empty());
    assert!(jfs.glob("[").is_err(), "bad pattern");

    let sub = jfs.sub("d").unwrap();
    check_fs(&*sub, &["b.txt", "e/c.txt"]);
    // Go's *fs.subFS: it reports a name it can't read with the op of the
    // method, and stat's op is open.
    assert_eq!(
        sub.stat("..").unwrap_err().to_string(),
        "open ..: invalid argument"
    );
    assert_eq!(
        sub.read_file("x").unwrap_err().to_string(),
        "open x: file does not exist"
    );
    assert_eq!(
        sub.read_file("../a.txt").unwrap_err().to_string(),
        "read ../a.txt: invalid argument"
    );
    let Err(err) = jfs.sub("/d") else {
        panic!("Sub of an invalid directory");
    };
    assert_eq!(err.to_string(), "sub /d: invalid argument");
    let root = jfs.sub(".").unwrap();
    // The FS itself, Go's jenny.fsOnly, and not a subFS: it reads a name it
    // can't read as one that doesn't exist.
    assert_eq!(
        root.read_file("../a.txt").unwrap_err().to_string(),
        "open ../a.txt: file does not exist"
    );
    check_fs(&*root, &["a.txt", "d/b.txt", "d/e/c.txt"]);
}

/// Every read sees the files added before it. Go: TestFSReadsDuringAdd,
/// which runs with -race to check that every io/fs method is safe to call
/// while another goroutine adds to the FS: an FS can't be shared between
/// threads, so here the reads and additions take turns.
#[test]
fn test_fs_reads_during_add() {
    let mut jfs: FS = fs_with(&[new_file("d/seed", "x", &[src("test")]).into()]);

    for i in 0..20 {
        let name = format!("d/f{}", "x".repeat(i));
        jfs.add(&[new_file(name.as_str(), "x", &[src("test")]).into()])
            .unwrap();
        assert_eq!(jfs.read_file("d/seed").unwrap(), b"x");
        assert_eq!(jfs.read_file(&name).unwrap(), b"x");
        assert!(jfs.stat("d").unwrap().is_dir());
        assert_eq!(jfs.read_dir("d").unwrap().len(), i + 2);
        assert_eq!(jfs.glob("d/*").unwrap().len(), i + 2);
        let sub = jfs.sub("d").unwrap();
        assert_eq!(sub.read_dir(".").unwrap().len(), i + 2);
    }
}
