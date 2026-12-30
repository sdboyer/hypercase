// Ported from github.com/sdboyer/hypercase/internal/tempwrite/tempwrite_test.go.
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

use std::os::unix::fs::PermissionsExt;
use std::rc::Rc;

use super::{synced, unsynced, unsynced_with_dir};
use crate::internal::hooks;
use crate::internal::testutil::TempDir;

/// [`synced`] and [`unsynced`] each write a new file as 0644, rewrite a
/// file keeping its mode, and, where the write fails before its rename,
/// leave the file as it was and no temp file beside it. Go: TestWrite.
#[test]
fn test_write() {
    type Write = fn(&str, &[u8]) -> Result<(), jenny::Error>;
    for (which, write) in [("synced", synced as Write), ("unsynced", unsynced as Write)] {
        let dir = TempDir::new();
        let name = dir.join("outcome");
        let check = |when: &str, want: &str, mode: u32| {
            let data = std::fs::read(&name).unwrap_or_else(|err| panic!("{which}: {err}"));
            assert_eq!(
                String::from_utf8_lossy(&data),
                want,
                "{which}: {when}, the file has other bytes"
            );
            let perm = std::fs::metadata(&name)
                .unwrap_or_else(|err| panic!("{which}: {err}"))
                .permissions()
                .mode()
                & 0o777;
            assert_eq!(perm, mode, "{which}: {when}, the file's mode is {perm:o}");
            let entries = std::fs::read_dir(dir.path())
                .unwrap_or_else(|err| panic!("{which}: {err}"))
                .count();
            assert_eq!(
                entries, 1,
                "{which}: {when}, the directory has {entries} entries, not the file alone"
            );
        };

        write(&name, b"passed\n").unwrap_or_else(|err| panic!("{which}: {err}"));
        check("after a write of a new file", "passed\n", 0o644);

        std::fs::set_permissions(&name, std::fs::Permissions::from_mode(0o600))
            .unwrap_or_else(|err| panic!("{which}: {err}"));
        write(&name, b"failed\n").unwrap_or_else(|err| panic!("{which}: {err}"));
        check("after a rewrite", "failed\n", 0o600);

        hooks::AFTER_TEMP.set(Some(Rc::new(|_: &str| {
            Err(jenny::Error::new("the disk is full"))
        })));
        let err = write(&name, b"passed\n");
        hooks::AFTER_TEMP.set(None);
        assert!(
            err.is_err(),
            "{which}: a write whose temp file failed returned no error"
        );
        check(
            "after a write that failed before its rename",
            "failed\n",
            0o600,
        );
    }
}

/// [`unsynced_with_dir`] makes a missing directory, its parents among
/// them, with the file in it, 0755 and 0644, and leaves no temp directory
/// beside it; where the write fails before its rename, it leaves no
/// directory and no temp directory; and where the directory is there, it
/// writes as [`unsynced`] does. Go: TestWriteWithDir.
#[test]
fn test_write_with_dir() {
    let top = TempDir::new();
    let parent = top.join("go");
    let dir = format!("{parent}/b");
    let name = format!("{dir}/registry.json");
    let entries = |d: &str| -> Vec<String> {
        let mut names: Vec<String> = std::fs::read_dir(d)
            .unwrap_or_else(|err| panic!("{d}: {err}"))
            .map(|e| {
                e.expect("an entry")
                    .file_name()
                    .to_string_lossy()
                    .into_owned()
            })
            .collect();
        names.sort();
        names
    };
    let mode = |p: &str| {
        std::fs::metadata(p)
            .unwrap_or_else(|err| panic!("{p}: {err}"))
            .permissions()
            .mode()
            & 0o777
    };

    hooks::AFTER_TEMP.set(Some(Rc::new(|_: &str| {
        Err(jenny::Error::new("the disk is full"))
    })));
    let failed = unsynced_with_dir(&name, b"{}\n");
    hooks::AFTER_TEMP.set(None);
    assert!(
        failed.is_err(),
        "a write whose temp directory failed returned no error"
    );
    assert_eq!(
        entries(&parent),
        Vec::<String>::new(),
        "after a write that failed before its rename, {parent} has entries"
    );

    unsynced_with_dir(&name, b"{}\n").expect("the write");
    assert_eq!(
        entries(&parent),
        vec!["b".to_owned()],
        "after a write that made the directory"
    );
    assert_eq!(mode(&dir), 0o755, "the directory's mode");
    assert_eq!(mode(&name), 0o644, "the file's mode");

    unsynced_with_dir(&name, b"{\"x\": 1}\n").expect("the rewrite");
    assert_eq!(
        std::fs::read(&name).expect("the file"),
        b"{\"x\": 1}\n",
        "after a rewrite, the file's bytes"
    );
    assert_eq!(
        entries(&dir).len(),
        1,
        "after a rewrite, {dir} has the file alone"
    );
}
