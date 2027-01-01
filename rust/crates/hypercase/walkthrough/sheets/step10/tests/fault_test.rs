// Ported from github.com/sdboyer/hypercase/walkthrough/sheets/step10/sheetcorpus/fault_test.go (95db1046).
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

// walkthrough/sheets/step10/tests/fault_test.rs

use std::path::PathBuf;
use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering};

use hypercase::records::{self, Record};
use jenny::fs::{FileMode, dir, join, mkdir_all, write_file};

/// The fault test's child, the step's binary step10-throwaway: a run of the
/// framework over the throwaway root the test makes. Go's child is the test
/// binary itself, with SHEETS_STEP10_THROWAWAY set.
const CHILD: &str = env!("CARGO_BIN_EXE_step10-throwaway");

/// Go: TestImportFault. A CSV archive with two CSVs is a fault of import's
/// hypercase, not a failure of its test: import ends its run through T::fatal
/// on an error that isn't the importer's own, and an update writes nothing
/// for the hypercase. The test runs an update over a throwaway root, whose one
/// archive is that one, in the child. The throwaway's package has a
/// tests/*.rs file, as a package whose tests run has, since a run refuses a
/// registry in a package with none, and the throwaway is the top of a git
/// repository, as its .git directory makes it, since a run refuses a
/// package in none.
#[test]
fn test_import_fault() {
    let tmp = TempDir::new();
    let root = join(&[&tmp.path(), "throwaway"]);
    let two = "Two CSVs.\n-- in/csv/a.csv --\n4\n-- in/csv/b.csv --\n6\n";
    for (name, data) in [
        (
            "Cargo.toml",
            "[package]\nname = \"throwaway\"\nedition = \"2024\"\n\n[workspace]\n",
        ),
        ("tests/throwaway.rs", ""),
        ("testdata/csv/two.txtar", two),
    ] {
        let p = join(&[&root, name]);
        mkdir_all(&dir(&p), FileMode(0o755)).unwrap_or_else(|err| panic!("{err}"));
        write_file(&p, data.as_bytes(), FileMode(0o644)).unwrap_or_else(|err| panic!("{err}"));
    }
    mkdir_all(&join(&[&root, ".git"]), FileMode(0o755)).unwrap_or_else(|err| panic!("{err}"));
    // The child's records, which it appends to a file outside the root.
    let stream = join(&[&tmp.path(), "records"]);
    // The child's environment is these two variables alone, so nothing of
    // the test's own environment reaches it.
    let out = Command::new(CHILD)
        .current_dir(&root)
        .env_clear()
        .env(step10::project().update_var.as_str(), "1")
        .env(records::ENV, &stream)
        .output()
        .unwrap_or_else(|err| panic!("running the update: {err}"));
    let output = || {
        format!(
            "{}{}",
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        )
    };
    if out.status.success() {
        panic!("the update passed:\n{}", output());
    }
    if out.status.code().is_none() {
        panic!("running the update: {}\n{}", out.status, output());
    }
    // The child fails import's hypercase, and the nodes above it, and nothing
    // else: any other failure adds records.
    let data = std::fs::read_to_string(&stream).unwrap_or_else(|err| panic!("{stream}: {err}"));
    let got = render(&records::parse(&data).unwrap_or_else(|err| panic!("{stream}: {err}")));
    assert!(
        got == IMPORT_FAULT,
        "the update's records:\n{got}\nwant:\n{IMPORT_FAULT}"
    );
    let archive = join(&[&root, "testdata", "csv", "two.txtar"]);
    match std::fs::read_to_string(&archive) {
        Err(err) => panic!("{archive}: {err}"),
        Ok(got) => assert!(got == two, "the update wrote the archive:\n{got}"),
    }
}

/// The records of a run, in order, one a line: a result as `result`, its
/// node's path and its status, and a message as `message` and its node's
/// path, then its text, each line indented four spaces, less the newline
/// it ends with. Go's test compares go test's output, less what changes
/// from run to run, which its strip drops and TestStrip tests; the record
/// stream has none of that.
fn render(records: &[Record]) -> String {
    let mut out = String::new();
    for r in records {
        match r {
            Record::Message { path, text } => {
                out.push_str(&format!("message {path:?}\n"));
                for line in text.strip_suffix('\n').unwrap_or(text).split('\n') {
                    out.push_str(&format!("    {line}\n"));
                }
            }
            Record::Result { path, status } => {
                out.push_str(&format!("result {path:?} {}\n", status.as_str()));
            }
            Record::Refusal { text } => out.push_str(&format!("refusal {text}\n")),
        }
    }
    out
}

/// The child's records, whose one failure is import's hypercase. The corpus
/// sheet, which has no archive in the throwaway root, passes, as Go's
/// subtest of it does, which go test prints nothing of.
const IMPORT_FAULT: &str = r#"message ["csv", "two", "import"]
    csv/two: Two CSVs.
    import: Turns each CSV field into a cell: row 1, field 2 is B1.
    import ended its run through FailNow, as t.Fatal does, so it returned no product and no error. It failed:
      can't read the export: import: the input holds ["csv/a.csv" "csv/b.csv"], and a CSV export is one file, csv/<name>.csv, with a name holding a character that is neither white space nor a format character
    Fix the morphism: it returns its product, or an error that says why the input has none. An update writes nothing for this hypercase.
result ["csv", "two", "import"] fail
result ["csv", "two"] fail
result ["csv"] fail
result ["sheet"] pass
result [] fail
"#;

/// A new, empty directory, removed when dropped. Go: t.TempDir.
struct TempDir(PathBuf);

impl TempDir {
    fn new() -> TempDir {
        static N: AtomicUsize = AtomicUsize::new(0);
        let n = N.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!("step10-test-{}-{n}", std::process::id()));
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
