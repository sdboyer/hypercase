// Ported from github.com/sdboyer/hypercase/internal/tempwrite/tempwrite_test.go.
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

use std::os::unix::fs::PermissionsExt;
use std::rc::Rc;

use super::{synced, unsynced};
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
