// Ported from github.com/sdboyer/hypercase/internal/gittest/gittest.go (368a072).
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

use std::collections::BTreeMap;
use std::sync::atomic::{AtomicUsize, Ordering};

use jenny::fs::{FileMode, OsError};

use crate::internal::exec::{self, ExitError};
use crate::internal::osfs;

#[cfg(test)]
mod gittest_test;

// Go's Repo holds the test's testing.TB, through which a failure fails the
// test, and makes its directory with t.TempDir, which the test's cleanup
// removes. Here a failure panics, failing the test that runs it, and the
// Repo owns its temp dir and removes it when it is dropped.

/// A test's repository.
pub struct Repo {
    /// The top of its working tree.
    pub dir: String,
}

// No Default: making a Repo runs git init.
#[allow(clippy::new_without_default)]
impl Repo {
    /// An empty repository in a temp dir of its own, on the branch `main`,
    /// whose objects are named by SHA-1 whatever git's default object
    /// format. Go: New.
    pub fn new() -> Repo {
        let r = Repo { dir: temp_dir() };
        r.git(&["init", "-q", "-b", "main", "--object-format=sha1"]);
        r
    }

    /// Runs git in the repository, and returns its stdout. A failure
    /// panics with git's command line, error and stderr.
    ///
    /// Go returns the bytes git wrote as a string; this panics on bytes
    /// that are not UTF-8, which no test here has git write, rather than
    /// change them. Go's ExitError holds at most 32 KiB of stderr, its
    /// start and its end; the panic here holds all of it.
    pub fn git(&self, args: &[&str]) -> String {
        let mut cmd = exec::command("git", args);
        cmd.dir = self.dir.clone();
        cmd.env = Some(env());
        match cmd.output_and_stderr() {
            (out, _, None) => String::from_utf8(out).unwrap_or_else(|e| {
                panic!(
                    "git {} wrote a stdout that is not UTF-8: {e}",
                    args.join(" ")
                )
            }),
            (_, stderr, Some(err)) => {
                let mut msg = err.to_string();
                if err.downcast_ref::<ExitError>().is_some() {
                    msg.push_str(": ");
                    msg.push_str(&String::from_utf8_lossy(&stderr));
                }
                panic!("git {}: {msg}", args.join(" "));
            }
        }
    }

    /// Writes files in the working tree, by slash path relative to its top,
    /// in path order.
    pub fn write(&self, files: &BTreeMap<String, String>) {
        for (p, data) in files {
            // Go's filepath.FromSlash, the identity on Unix.
            let full = jenny::fs::join(&[self.dir.as_str(), p.as_str()]);
            if let Err(err) = osfs::mkdir_all(&jenny::fs::dir(&full), FileMode(0o755)) {
                panic!("{err}");
            }
            if let Err(err) = osfs::write_file(&full, data.as_bytes(), FileMode(0o644)) {
                panic!("{err}");
            }
        }
    }

    /// Removes files from the working tree.
    pub fn remove(&self, paths: &[&str]) {
        for p in paths {
            let full = jenny::fs::join(&[self.dir.as_str(), p]);
            if let Err(err) = osfs::remove_all(&full) {
                panic!("{err}");
            }
        }
    }

    /// Commits everything in the working tree, and returns the commit.
    pub fn commit(&self, msg: &str) -> String {
        self.git(&["add", "-A"]);
        self.git(&["commit", "-q", "--allow-empty", "-m", msg]);
        self.git(&["rev-parse", "HEAD"]).trim().to_owned()
    }
}

/// Go: t.TempDir's cleanup, which fails the test if the directory can't be
/// removed. A Repo dropped while its thread panics leaves a failure to
/// remove it unreported, so as not to panic twice.
impl Drop for Repo {
    fn drop(&mut self) {
        if let Err(err) = osfs::remove_all(&self.dir)
            && !std::thread::panicking()
        {
            panic!("TempDir RemoveAll cleanup: {err}");
        }
    }
}

/// A new, empty directory under [`osfs::temp_dir`]. Go: t.TempDir, which
/// names it after the test, where this names it after the process.
fn temp_dir() -> String {
    static N: AtomicUsize = AtomicUsize::new(0);
    loop {
        let n = N.fetch_add(1, Ordering::Relaxed);
        let dir = jenny::fs::join(&[
            osfs::temp_dir().as_str(),
            &format!("hypercase-gittest-{}-{n}", std::process::id()),
        ]);
        match std::fs::create_dir(&dir) {
            Ok(()) => return dir,
            // One left by an earlier process of the same id.
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => panic!("TempDir: {}", OsError(e)),
        }
    }
}

/// The environment every git command of a test runs with: this process's,
/// less every `GIT_` variable and the locale, with git's configuration
/// files switched off, its automatic maintenance off, the author,
/// committer and dates fixed, messages in English, and no repository found
/// above the temp dir. Git otherwise starts maintenance after a commit, in
/// a process detached from the commit's.
pub fn env() -> Vec<String> {
    let mut env: Vec<String> = osfs::environ()
        .into_iter()
        .filter(|kv| !kv.starts_with("GIT_") && !kv.starts_with("LC_") && !kv.starts_with("LANG"))
        .collect();
    env.extend([
        "LC_ALL=C".to_owned(),
        format!("GIT_CEILING_DIRECTORIES={}", osfs::temp_dir()),
        format!("GIT_CONFIG_GLOBAL={}", osfs::DEV_NULL),
        "GIT_CONFIG_NOSYSTEM=1".to_owned(),
        "GIT_CONFIG_COUNT=2".to_owned(),
        "GIT_CONFIG_KEY_0=maintenance.auto".to_owned(),
        "GIT_CONFIG_VALUE_0=false".to_owned(),
        "GIT_CONFIG_KEY_1=gc.auto".to_owned(),
        "GIT_CONFIG_VALUE_1=0".to_owned(),
        "GIT_AUTHOR_NAME=Test".to_owned(),
        "GIT_AUTHOR_EMAIL=test@example.com".to_owned(),
        "GIT_AUTHOR_DATE=2026-01-01T00:00:00Z".to_owned(),
        "GIT_COMMITTER_NAME=Test".to_owned(),
        "GIT_COMMITTER_EMAIL=test@example.com".to_owned(),
        "GIT_COMMITTER_DATE=2026-01-01T00:00:00Z".to_owned(),
    ]);
    env
}

/// Panics, failing the test, unless `dir` is in no git repository, by the
/// rule hypercase finds a repository with: no directory, from `dir` upward,
/// has a `.git`. A test of a directory in no repository depends on what is
/// above the temp dir, which a `.git` there breaks, as of a home directory
/// kept in git that has the temp dir in it, so it checks that first. Go:
/// InNoRepo.
pub fn in_no_repo(dir: &str) {
    if let Some(why) = in_repo(dir) {
        panic!("{why}");
    }
}

/// Why `dir` is in a git repository, or can't be told to be in none, for
/// [`in_no_repo`]; or None, where it is in none.
fn in_repo(dir: &str) -> Option<String> {
    let mut d = dir.to_owned();
    loop {
        match osfs::lstat(&jenny::fs::join(&[&d, ".git"])) {
            Ok(_) => {
                return Some(format!(
                    "{d} has a .git, so {dir} is in a git repository, and this test needs a directory in none.\nRun the tests with the temp dir, $TMPDIR, outside every git repository."
                ));
            }
            Err(err) if err.is_not_exist() => {}
            Err(err) => return Some(err.to_string()),
        }
        let up = jenny::fs::dir(&d);
        if up == d {
            return None;
        }
        d = up;
    }
}
