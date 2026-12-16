// Ported from github.com/sdboyer/hypercase/walkthrough/sheets/cmd/calc/main_test.go (368a072).
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

use std::os::unix::fs::MetadataExt;
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};

use jenny::fs::{FileMode, join};

use super::{Mount, run};

/// A new, empty directory, removed when dropped. Go: t.TempDir.
struct TempDir(PathBuf);

impl TempDir {
    fn new() -> TempDir {
        static N: AtomicUsize = AtomicUsize::new(0);
        let n = N.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!("calc-test-{}-{n}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("create the temporary directory");
        TempDir(dir)
    }

    fn path(&self) -> String {
        self.0.to_str().expect("a UTF-8 path").to_owned()
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// Go: os.WriteFile, failing the test on an error.
fn write_file(name: &str, data: &[u8], perm: u32) {
    jenny::fs::write_file(name, data, FileMode(perm)).unwrap_or_else(|err| panic!("{err}"));
}

/// Go: run, with its output gathered as a strings.Builder gathers it.
fn run_strings(args: &[String]) -> (i32, String, String) {
    let (mut stdout, mut stderr) = (Vec::new(), Vec::new());
    let code = run(args, &mut stdout, &mut stderr);
    let text = |b: Vec<u8>| String::from_utf8(b).expect("UTF-8 output");
    (code, text(stdout), text(stderr))
}

/// Go: TestRun.
#[test]
fn test_run() {
    struct Test {
        name: &'static str,
        cells: &'static [(&'static str, &'static str)],
        code: i32,
        stdout: &'static str,
        stderr: &'static str,
    }
    let test = |name, cells, code, stdout, stderr| Test {
        name,
        cells,
        code,
        stdout,
        stderr,
    };
    let tests = [
        test("empty", &[], 0, "", ""),
        test("twice", &[("A1", "=B1*2\n"), ("B1", "3\n")], 0, "6,3\n", ""),
        test(
            "divides by zero",
            &[("A1", "1\n"), ("B1", "0\n"), ("C1", "=A1/B1\n")],
            0,
            "1,0,#DIV/0!\n",
            "C1: divides by zero\n",
        ),
        test(
            "malformed",
            &[("A1", "4\n"), ("D1", "total\n")],
            1,
            "",
            "calc: D1: not a number or a formula: \"total\"\n",
        ),
        test(
            "cycle",
            &[("A1", "=B1\n"), ("B1", "=A1\n")],
            1,
            "",
            "calc: A1 -> B1 -> A1: cycle\n",
        ),
    ];
    for tt in &tests {
        let name = tt.name;
        let dir = TempDir::new();
        for (cell, data) in tt.cells {
            write_file(&join(&[dir.path().as_str(), cell]), data.as_bytes(), 0o644);
        }
        let (code, stdout, stderr) = run_strings(&[dir.path()]);
        assert_eq!(code, tt.code, "{name}: exit status");
        assert_eq!(stdout, tt.stdout, "{name}: stdout");
        assert_eq!(stderr, tt.stderr, "{name}: stderr");
    }
}

/// Go: TestRunArgs.
#[test]
fn test_run_args() {
    let dir = TempDir::new();
    let dir = dir.path();
    let file = join(&[dir.as_str(), "A1"]);
    write_file(&file, b"1\n", 0o644);
    let missing = join(&[dir.as_str(), "missing"]);
    // Each wants a prefix of stderr.
    let tests: Vec<(&str, Vec<String>, i32, String)> = vec![
        ("no sheet", vec![], 2, "usage: calc DIR\n".to_owned()),
        (
            "two sheets",
            vec![dir.clone(), dir.clone()],
            2,
            "usage: calc DIR\n".to_owned(),
        ),
        (
            "missing",
            vec![missing.clone()],
            1,
            format!("calc: stat {missing}: "),
        ),
        (
            "not a directory",
            vec![file.clone()],
            1,
            format!("calc: {file} is not a directory\n"),
        ),
    ];
    for (name, args, want_code, want_stderr) in tests {
        let (code, stdout, stderr) = run_strings(&args);
        assert_eq!(code, want_code, "{name}: exit status");
        assert!(
            stderr.starts_with(&want_stderr),
            "{name}: stderr: got {stderr:?}, want it to start {want_stderr:?}"
        );
        assert_eq!(stdout, "", "{name}: stdout");
    }
}

/// Whether the tests run as root, who reads a file of mode 000: the owner
/// of a file they create. Go: os.Getuid() == 0, which needs unsafe code in
/// Rust.
fn is_root(dir: &TempDir) -> bool {
    let probe = join(&[dir.path().as_str(), ".uid"]);
    write_file(&probe, b"", 0o644);
    let uid = std::fs::metadata(&probe).expect("stat the file").uid();
    std::fs::remove_file(&probe).expect("remove the file");
    uid == 0
}

/// A cell calc can't read is named by its path on disk. Go:
/// TestRunUnreadable.
#[test]
fn test_run_unreadable() {
    let dir = TempDir::new();
    if is_root(&dir) {
        eprintln!("skipped: root reads a file of mode 000");
        return;
    }
    let cell = join(&[dir.path().as_str(), "A1"]);
    write_file(&cell, b"1\n", 0o000);
    let (code, _, stderr) = run_strings(&[dir.path()]);
    assert_eq!(code, 1, "exit status");
    assert_eq!(stderr, format!("calc: open {cell}: permission denied\n"));
}

/// The mount serves the directory at sheet/ and nothing else. Go:
/// TestMount.
#[test]
fn test_mount() {
    let dir = TempDir::new();
    write_file(&join(&[dir.path().as_str(), "A1"]), b"1\n", 0o644);
    let m = Mount { dir: dir.path() };
    for name in ["sheet", "sheet/A1"] {
        if let Err(err) = m.open(name) {
            panic!("open({name:?}): {err}");
        }
    }
    for name in [".", "A1", "sheets/A1", "sheet/../A1", "sheet/"] {
        assert!(m.open(name).is_err(), "open({name:?}) succeeded");
    }
}
