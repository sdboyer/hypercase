// Ported from github.com/sdboyer/hypercase/internal/gittest/gittest_test.go (368a072).
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

use std::process::{Command, Stdio};

use jenny::fs::FileMode;

use super::{Repo, in_repo, temp_dir};
use crate::internal::{exec, osfs};

/// The variable that marks a process of this test binary that runs one
/// test under the PATH its parent gave it.
const CHILD: &str = "HYPERCASE_GITTEST_CHILD";

/// A temp dir, removed when dropped. Go: t.TempDir.
struct TempDir(String);

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = osfs::remove_all(&self.0);
    }
}

/// Runs the test `name` of this module again, in a process of this test
/// binary whose PATH has `dir` before this process's. Go's test sets PATH
/// with t.Setenv; Rust's tests share one process, whose environment a test
/// can't change without changing every other test's, so the test runs in
/// a process of its own.
fn rerun_with_path(name: &str, dir: &str) {
    let test = format!(
        "{}::{name}",
        module_path!().split_once("::").expect("a crate's module").1
    );
    // Go: filepath.ListSeparator, which is ':' on Unix.
    let path = format!("{dir}:{}", osfs::getenv("PATH"));
    let exe = std::env::current_exe().expect("the test binary");
    let out = Command::new(exe)
        .args([test.as_str(), "--exact", "--test-threads=1"])
        .env("PATH", path)
        .env(CHILD, "1")
        .stdin(Stdio::null())
        .output()
        .expect("run the test binary");
    let stdout = String::from_utf8_lossy(&out.stdout);
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        out.status.success() && stdout.contains("running 1 test"),
        "{test} under the wrapper: {}\nstdout:\n{stdout}\nstderr:\n{stderr}",
        out.status
    );
}

/// TestNewObjectFormat: a repository New makes is SHA-1 under a git whose
/// default is SHA-256, so no golden that holds a commit's name depends on
/// git's default (#50). The git on PATH is a wrapper that makes SHA-256 its
/// default, as GIT_DEFAULT_HASH does, since Env drops every GIT_ variable a
/// caller sets. It sets PATH, so it runs in a process of its own.
#[test]
fn test_new_object_format() {
    if std::env::var_os(CHILD).is_none() {
        let real = exec::look_path("git").unwrap_or_else(|err| panic!("{err}"));
        let dir = TempDir(temp_dir());
        let body = format!(
            "#!/bin/sh\n: \"${{GIT_DEFAULT_HASH:=sha256}}\"\nexport GIT_DEFAULT_HASH\nexec '{real}' \"$@\"\n"
        );
        let wrapper = jenny::fs::join(&[dir.0.as_str(), "git"]);
        if let Err(err) = osfs::write_file(&wrapper, body.as_bytes(), FileMode(0o755)) {
            panic!("{err}");
        }
        rerun_with_path("test_new_object_format", &dir.0);
        return;
    }

    // The wrapper's git makes a repository SHA-256 where nothing says
    // otherwise, or the test below shows nothing.
    let plain = Repo { dir: temp_dir() };
    plain.git(&["init", "-q"]);
    let got = plain.git(&["rev-parse", "--show-object-format"]);
    let got = got.trim();
    assert_eq!(
        got, "sha256",
        "under the wrapper, git init makes a {got} repository, want sha256"
    );

    let r = Repo::new();
    let got = r.git(&["rev-parse", "--show-object-format"]);
    let got = got.trim();
    assert_eq!(got, "sha1", "New made a {got} repository, want sha1");
}

/// in_no_repo fails a test whose directory has a .git above it, naming the
/// directory that has it. Go: TestInNoRepo.
#[test]
fn test_in_no_repo() {
    let top = TempDir(temp_dir());
    let dir = jenny::fs::join(&[&top.0, "a/b"]);
    std::fs::create_dir_all(&dir).unwrap_or_else(|err| panic!("{err}"));
    std::fs::write(jenny::fs::join(&[&top.0, ".git"]), "gitdir: elsewhere\n")
        .unwrap_or_else(|err| panic!("{err}"));
    let want = format!(
        "{} has a .git, so {dir} is in a git repository, and this test needs a directory in none.\nRun the tests with the temp dir, $TMPDIR, outside every git repository.",
        top.0
    );
    assert_eq!(in_repo(&dir), Some(want));
}
