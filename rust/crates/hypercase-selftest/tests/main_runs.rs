// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

//! hypercase::main runs a registration end to end: a minimal one, a suite
//! over a corpus's raw input views and a corpus check, plans and runs, as
//! an update and then as a normal run, which passes, with the check's
//! findings written by the first and compared by the second.
//!
//! A run takes the package's directory from the working directory, and the
//! update from the project's update variable, and both belong to the whole
//! process; this workspace forbids the unsafe code that sets an
//! environment variable. So each run is a process of this test binary,
//! started in the sandbox's package, that runs the registration through
//! hypercase::testkit::run and returns its status.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Arc;

use hypercase::archive::{Name, View};
use hypercase::decl::{Inputs, Output, Project, UpdateVar};
use hypercase::internal::subtree;
use hypercase::records::{self, Record, Status};
use hypercase::testkit::{OBSERVE_ENV, REVERSE_ENV};
use hypercase::{Check, Registration, Suite, root_package};
use hypercase_selftest::sandbox::rust_checks;

/// Marks a process this test started to run the registration.
const CHILD: &str = "HYPERCASE_MAIN_RUNS_CHILD";

/// The registration's update variable.
const UPDATE: &str = "MAIN_RUNS_UPDATE";

/// The registration: a project, the root-package check, a suite that
/// prints each hypercase's in/greeting/msg, and a corpus check that lists each
/// hypercase's outcome.
fn registration() -> Registration {
    let echo: Suite<View> = Suite {
        name: Name::new("echo"),
        description: "Prints the hypercase's message.".to_owned(),
        probe: None,
        outputs: vec![Output {
            pattern: "stdout.txt".to_owned(),
            description: "The message.".to_owned(),
            inputs: Some(Inputs::All),
        }],
        run: Arc::new(|t, view: &View| {
            use jenny::fs::Fs;
            use std::io::Write;
            match view.read_file("greeting/msg") {
                Ok(msg) => t
                    .stdout()
                    .write_all(&msg)
                    .expect("a write to the run's stdout"),
                Err(err) => t.write_error(err),
            }
        }),
        classifier: None,
    };
    let outcomes = Check {
        name: Name::new("outcomes"),
        description: "Lists each hypercase's outcome.".to_owned(),
        run: Arc::new(|hypercases| {
            Ok(hypercases
                .iter()
                .map(|c| {
                    let state = c.outcome.as_ref().map_or("none", |o| o.state());
                    format!("{}/{} {}: {state}", c.corpus, c.archive, c.test)
                })
                .collect())
        }),
    };
    let mut r = Registration::new();
    r.register([
        Project {
            update_var: UpdateVar::new(UPDATE),
            render_error: None,
            codes: None,
            positions: None,
            issue_links: Vec::new(),
        }
        .into(),
        root_package().into(),
        echo.raw(Name::new("script")).into(),
        outcomes.into(),
    ]);
    r
}

/// A new directory, its path's links resolved, removed when dropped: the
/// top of a git repository, as the .git directory it makes there makes it,
/// since a run refuses a package in none.
struct Sandbox(PathBuf);

impl Sandbox {
    fn new() -> Sandbox {
        let dir = std::env::temp_dir().join(format!("hypercase-main-runs-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join(".git")).expect("create the sandbox");
        Sandbox(std::fs::canonicalize(&dir).expect("resolve the sandbox's path"))
    }

    fn write(&self, name: &str, data: &str) {
        let p = self.0.join(name);
        std::fs::create_dir_all(p.parent().expect("a file's directory"))
            .expect("create a directory");
        std::fs::write(&p, data).expect("write a file");
    }

    /// The text of the file at `name`, or of a member of a packed file, by
    /// its location, as [`subtree::split_member`] splits it.
    fn read(&self, name: &str) -> String {
        let Some((file, member)) = subtree::split_member(name) else {
            return std::fs::read_to_string(self.0.join(name))
                .unwrap_or_else(|e| panic!("{name}: {e}"));
        };
        let data = std::fs::read(self.0.join(file)).unwrap_or_else(|e| panic!("{file}: {e}"));
        let m = subtree::unpack(&data)
            .unwrap_or_else(|e| panic!("{file}: {e}"))
            .into_iter()
            .find(|m| m.name == member)
            .unwrap_or_else(|| panic!("{file} has no member {member}"));
        String::from_utf8(m.data).unwrap_or_else(|e| panic!("{name}: {e}"))
    }
}

impl Drop for Sandbox {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// Runs the registration in a process of this test binary, in the
/// workspace `dir`, as an update or not, and returns its records. It fails
/// unless the run passes.
fn run(dir: &Path, update: bool) -> Vec<Record> {
    let stream = dir.join(if update {
        "update.records"
    } else {
        "normal.records"
    });
    let mut cmd = Command::new(std::env::current_exe().expect("the test binary"));
    cmd.args(["minimal_registration_runs", "--exact", "--test-threads=1"])
        .current_dir(dir)
        .env(CHILD, "1")
        .env(records::ENV, &stream)
        .env_remove(REVERSE_ENV)
        .env_remove(OBSERVE_ENV)
        .stdin(Stdio::null());
    if update {
        cmd.env(UPDATE, "1");
    } else {
        cmd.env_remove(UPDATE);
    }
    let out = cmd.output().expect("run the test binary");
    let stdout = String::from_utf8_lossy(&out.stdout);
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        out.status.success() && stdout.contains("running 1 test"),
        "the run, update {update}: {}\nstdout:\n{stdout}\nstderr:\n{stderr}",
        out.status
    );
    let data = std::fs::read_to_string(&stream).expect("the run's records");
    records::parse(&data).expect("records")
}

fn result(path: &[&str], status: Status) -> Record {
    Record::Result {
        path: path.iter().map(|s| s.to_string()).collect(),
        status,
    }
}

#[test]
fn minimal_registration_runs() {
    if std::env::var_os(CHILD).is_some() {
        let code = hypercase::testkit::run(registration, &["main_runs", "--color", "never"]);
        assert_eq!(code, 0, "the run's status");
        return;
    }
    let sb = Sandbox::new();
    sb.write(
        "Cargo.toml",
        "[workspace]\n\n[package]\nname = \"corpus\"\nversion = \"0.0.0\"\nedition = \"2024\"\n",
    );
    sb.write("tests/corpus.rs", "// The corpus test target.\n");
    sb.write(
        "testdata/script/hello.txtar",
        "Prints a greeting.\n-- in/greeting/msg --\nhello\n",
    );

    let update = run(&sb.0, true);
    for want in [
        result(&["script", "hello", "echo"], Status::Pass),
        result(&["checks", "outcomes"], Status::Pass),
        result(&[], Status::Pass),
    ] {
        assert!(
            update.contains(&want),
            "the update's records lack {want:?}: {update:#?}"
        );
    }
    assert_eq!(
        sb.read(&rust_checks("", "outcomes")),
        "script/hello echo/rust: passed\n"
    );
    assert_eq!(
        sb.read("testdata/hypercase/rust/_top/script/hello.hypercase/out/echo/stdout.txt"),
        "hello\n"
    );
    assert_eq!(
        sb.read("testdata/script/hello.txtar"),
        "Prints a greeting.\n-- in/greeting/msg --\nhello\n",
        "the update changed the archive, whose sections are all hand-written"
    );

    let normal = run(&sb.0, false);
    for want in [
        result(&["script", "hello", "echo"], Status::Pass),
        result(&["checks", "outcomes"], Status::Pass),
        result(&["checks"], Status::Pass),
        result(&[], Status::Pass),
    ] {
        assert!(
            normal.contains(&want),
            "the normal run's records lack {want:?}: {normal:#?}"
        );
    }
    let failed: Vec<&Record> = normal
        .iter()
        .filter(|r| {
            matches!(
                r,
                Record::Result {
                    status: Status::Fail,
                    ..
                }
            )
        })
        .collect();
    assert!(failed.is_empty(), "the normal run's failures: {normal:#?}");
}
