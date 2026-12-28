// Ported from github.com/sdboyer/jenny/fs_verify_test.go (0b7b485):
// TestVerifyEmptyPrefixIsWorkingDir, which changes the working directory of
// the process, and so runs in a test binary of its own.
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

use std::sync::Arc;

use jenny::{NamedJenny, new_file, new_fs};

struct Src;

impl NamedJenny for Src {
    fn jenny_name(&self) -> String {
        "test".to_owned()
    }
}

/// Go: TestVerifyEmptyPrefixIsWorkingDir.
#[test]
fn test_verify_empty_prefix_is_working_dir() {
    let mut jfs = new_fs();
    let src: Arc<dyn NamedJenny> = Arc::new(Src);
    jfs.add(&[new_file("sub/a.txt", "a", &[src]).into()])
        .unwrap();

    // Go: t.TempDir.
    let dir = std::env::temp_dir().join(format!("jenny-verify-cwd-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let dir = std::fs::canonicalize(&dir).unwrap();
    let result = (|| {
        jfs.write(dir.to_str().unwrap())?;
        // Go: t.Chdir.
        std::env::set_current_dir(&dir).unwrap();
        jfs.verify("")
    })();
    std::fs::remove_dir_all(&dir).unwrap();
    if let Err(err) = result {
        panic!("Verify with empty prefix didn't read the working directory: {err}");
    }
}
