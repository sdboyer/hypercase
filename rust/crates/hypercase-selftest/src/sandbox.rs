// Ported from github.com/sdboyer/hypercase/harness_test.go (8359db6).
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

//! The sandbox a self-test runs hypercase in: a copy of its fixture, small
//! archives under `testdata/fixtures/<fixture>/` that fail on purpose, in a
//! temp dir, as a Cargo workspace whose root is a package with tests. Each
//! run is a process of the child, `src/bin/child.rs`, started in one of
//! the sandbox's packages with a registration named by [`FIXTURE_ENV`]. So
//! a refusal at registration is observed as the child's refusal, and a
//! failure as the child's records.
//!
//! Each test records what it ran and saw, its steps, and [`Sandbox::done`]
//! compares them with the transcript of Go's test,
//! `testdata/transcripts/<test>.txt`: each run's records with those of
//! Go's run, as [`crate::records`] reads them; each edit, removal, file
//! and note as it is. Go's tests compare `go test -v`'s text, and rewrite
//! the transcripts when asked; here Go's transcripts are never rewritten.
//!
//! A run's records are normalized as Go's output was: the sandbox's path,
//! as given and with its links resolved, reads `$SANDBOX`.
//!
//! Each run of the child is bounded in time: the child ends itself, with
//! the status [`PAST_BOUND`], once it has run for [`CHILD_BOUND`], ten
//! minutes, or for the bound [`Sandbox::set_bound`] gives, which
//! [`BOUND_ENV`] passes it. It ends so whether or not the test that started
//! it still waits for it, so a child outlives no test by more than its
//! bound, however the test ended. A run that ends so fails its test with a
//! message that names the test, the registration and the package. Go's
//! child has no bound: it is the test binary, run without `-test.timeout`,
//! whose default of 0 disables the timeout.
//!
//! Go's sandbox also holds the helpers that other self-test files define on
//! it: catfiles_test.go's `harness_files_of`, `files_of`, `same_files`,
//! `restore` and `files_text`, step 6's `has_sections`, step 7's `edit`
//! with its `drop`, `set` and `insert`, and its `restore_merged`,
//! `same_merged`, `harness_file`, `write_merged` and `remove_archive`,
//! step 8's `test_paths` and `want_paths`, step 10's `under` and `move`,
//! step 12's `git`, `commit` and `findings_diff`, strip's `strip`,
//! `settle`, `printed_strip`, `link` and `unlink`, and subtree_test.go's
//! `files_under`, `remove_all`, `none_match` and `some_match`.

use std::collections::BTreeMap;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, ExitStatus, Stdio};
use std::sync::OnceLock;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use hypercase::archive::{self, Archive, Member, Section};
use hypercase::internal::root::{
    GIT_ENTRY, REGISTRIES, REGISTRY_FILE, package_of_harness_dir, parse_package, top_dir,
};
use hypercase::internal::{diff, gittest, osfs, registry, subtree};
use hypercase::records::{self, Record, Status};
use hypercase::testkit::{OBSERVE_ENV, REVERSE_ENV};
use hypercase::toolchain;

use crate::fixtures::FIXTURE_UPDATE;
use crate::records::{Messages, RunRecords};
use crate::rewrite::{self, RULES};
use crate::transcript::{self, GoRun, Step as GoStep};

/// The environment variable that names the registration the child runs.
/// Go: fixtureEnv.
pub const FIXTURE_ENV: &str = "HYPERCASE_SELFTEST";

/// The environment variable that, set to a file's path, has the child
/// record the views its project's positions receive. Go: hooksEnv.
pub const HOOKS_ENV: &str = "HYPERCASE_SELFTEST_HOOKS";

/// The environment variable that, set to a directory's path, has
/// [`Sandbox::done`] record there each transcript it compares, as an empty
/// file of the transcript's name. The `replayed` test reads the directory.
pub const REPLAYED_ENV: &str = "HYPERCASE_SELFTEST_REPLAYED";

/// How long one run of the child may take, unless its sandbox sets another
/// bound: ten minutes, the timeout `go test` gives a test binary by
/// default, and far more than any run of the self-tests takes.
pub const CHILD_BOUND: Duration = Duration::from_secs(600);

/// The environment variable that gives the child its bound, in
/// milliseconds. The sandbox always sets it, and the child requires it.
pub const BOUND_ENV: &str = "HYPERCASE_SELFTEST_BOUND_MS";

/// The status the child exits with once it has run past its bound. A run
/// of hypercase exits 0 or 101, as does a child that panics.
pub const PAST_BOUND: i32 = 124;

/// Has the child end itself, with [`PAST_BOUND`], once it has run for the
/// bound [`BOUND_ENV`] gives, by a thread of its own, so it ends however
/// its run is stuck, and whether or not its parent still waits for it. The
/// child calls it before anything else.
pub fn end_at_bound() {
    let ms = std::env::var(BOUND_ENV).unwrap_or_default();
    let Ok(ms) = ms.parse::<u64>() else {
        panic!("selftest: {BOUND_ENV} is {ms:?}, which is no bound in milliseconds");
    };
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(ms));
        // Its parent words the failure: the child says why it ends, and
        // ends even when no one reads what it says.
        let _ = writeln!(
            std::io::stderr(),
            "selftest: the child ran past its bound of {ms}ms, so it ends itself"
        );
        std::process::exit(PAST_BOUND);
    });
}

/// The manifest of the sandbox's root: the workspace's, and the root
/// package's. Go: the go.mod newSandbox writes.
const ROOT_MANIFEST: &str =
    "[workspace]\n\n[package]\nname = \"fixture\"\nversion = \"0.0.0\"\nedition = \"2024\"\n";

/// The file that marks a fixture's directory as a package with tests,
/// beside its manifest. The child runs the package's registration, so the
/// file is never compiled. Go: packageTestFile, at corpus_test.go.
pub const PACKAGE_TEST_FILE: &str = "// The fixture's corpus test target.\n";

/// Where a package's [`PACKAGE_TEST_FILE`] is, under its directory.
pub const PACKAGE_TEST_PATH: &str = "tests/corpus.rs";

/// The name of the file that marks a directory of Go's fixtures as a
/// package with tests, and what it holds: Go's packageTestFile. The
/// sandbox writes [`PACKAGE_TEST_PATH`] and a manifest in its place.
const GO_TEST_FILE: (&str, &str) = ("corpus_test.go", "package fixture\n");

/// The fixtures with a harness of each language, each named with the
/// directory of its Go harness, a module of its own, and that of its Rust
/// harness, a package of its own. The sandbox copies the Go harness's
/// files as they are, as the other language's harness, and Go's harness
/// directory of it as Rust's of the Rust harness. It writes no manifest at its root,
/// where such a fixture commits none, as it commits no go.mod there, so
/// the Rust harness's directory is its workspace's root. Go:
/// fixtureModules, which names the Go harness's directory.
const APART: &[(&str, &str, &str)] = &[("langs-apart", "go", "rust")];

/// The path, from the workspace root, of the Rust registry of the package
/// in `dir`, a path from the workspace root, where the workspace root is
/// the top of the repository: `""`, `.` and `./b` are paths as a package's
/// directory is given. Go: goRegistry.
pub fn rust_registry(dir: &str) -> String {
    let pkg = parse_package(&jenny::fs::clean(&format!("./{dir}")))
        .unwrap_or_else(|e| panic!("{dir}: {e}"));
    registry::path_of(toolchain::LANG.rust, &pkg)
}

/// The path, from the workspace root, of the findings file of the check
/// `check` of the Rust package in `dir`, a path from the workspace root, as
/// [`rust_registry`] takes it: in the checks/ of the package's harness
/// directory.
pub fn rust_checks(dir: &str, check: &str) -> String {
    let pkg = parse_package(&jenny::fs::clean(&format!("./{dir}")))
        .unwrap_or_else(|e| panic!("{dir}: {e}"));
    format!(
        "{}/{}/{check}.txt",
        registry::dir_of(toolchain::LANG.rust, &pkg),
        subtree::CHECKS_DIR
    )
}

/// The path, from the workspace root, of the harness directory of the
/// Rust package in `dir`, as [`rust_registry`] takes it, with a slash at
/// its end. Go: harnessDir.
pub fn rust_harness(dir: &str) -> String {
    let pkg = parse_package(&jenny::fs::clean(&format!("./{dir}")))
        .unwrap_or_else(|e| panic!("{dir}: {e}"));
    format!("{}/", registry::dir_of(toolchain::LANG.rust, &pkg))
}

/// A harness directory of the sandbox: its slash path from the sandbox's
/// top, and its language. Go: sandboxHarness.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SandboxHarness {
    /// Its slash path from the sandbox's top.
    pub dir: String,
    /// Its language.
    pub lang: String,
}

/// The corpus and the name of the archive at `rel`, a slash path:
/// `testdata/<corpus>/<name>.txtar`.
fn corpus_and_name(rel: &str) -> (&str, &str) {
    let (dir, file) = rel.rsplit_once('/').unwrap_or(("", rel));
    let corpus = dir.rsplit_once('/').map_or(dir, |(_, c)| c);
    (corpus, file.strip_suffix(".txtar").unwrap_or(file))
}

/// The path of `f`, a file of a Go fixture by its slash path from the
/// fixture's root, in the sandbox, where it is in a harness directory under
/// `testdata/hypercase/`, a language's: the same path in the other
/// language's harness directory of the same package, Go's being Rust's and
/// Rust's Go's, since the sandbox runs Rust's harness where the fixture's
/// test runs Go's. In a fixture of [`APART`], `apart`, the package is the
/// other harness's too. It is `None` for a file in no harness directory.
fn other_harness(f: &str, apart: Option<&(&str, &str, &str)>) -> Option<String> {
    let rest = f.strip_prefix(&format!("{REGISTRIES}/"))?;
    let [l, harness, rest] = rest.splitn(3, '/').collect::<Vec<_>>()[..] else {
        panic!("{f} is in no harness directory");
    };
    let other = match l {
        l if l == toolchain::LANG.go => toolchain::LANG.rust,
        l if l == toolchain::LANG.rust => toolchain::LANG.go,
        _ => panic!("{f} is in the harness directory of a language neither Go nor Rust"),
    };
    let mut pkg = package_of_harness_dir(harness)
        .unwrap_or_else(|| panic!("{f} is in no package's harness directory"));
    if let Some((_, go, rust)) = apart {
        if pkg.dir() == *go {
            pkg = parse_package(rust).unwrap_or_else(|e| panic!("{e}"));
        } else if pkg.dir() == *rust {
            pkg = parse_package(go).unwrap_or_else(|e| panic!("{e}"));
        }
    }
    Some(format!("{}/{rest}", registry::dir_of(other, &pkg)))
}

/// A package's manifest, for a package of the workspace below its root.
fn package_manifest(dir: &str) -> String {
    let name: String = dir
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
        .collect();
    format!("[package]\nname = \"fixture-{name}\"\nversion = \"0.0.0\"\nedition = \"2024\"\n")
}

/// One self-test's copy of its fixture, and what the test ran and saw.
pub struct Sandbox {
    /// The child's binary.
    child: PathBuf,
    /// The test's name, which names its transcript.
    test: String,
    /// The temp dir that holds the sandbox and the runs' record streams,
    /// removed when the sandbox is dropped.
    base: PathBuf,
    dir: PathBuf,
    /// The sandbox's paths, as given and with symlinks resolved, longest
    /// first.
    dirs: Vec<String>,
    runs: AtomicUsize,
    /// How long each run of the child may take.
    bound: Duration,
    steps: Vec<Step>,
    errors: Vec<String>,
    reported: bool,
}

/// One step of a self-test, as the Rust run took it.
#[derive(Clone, Debug)]
pub enum Step {
    /// A run of the child, and what it left.
    Run(Run),
    /// A run of the hypercase command: its command line, its output,
    /// normalized, and whether it exited 0.
    Command {
        line: String,
        output: String,
        ok: bool,
    },
    /// A person's edit of a file of the sandbox, and why.
    Edit { path: String, why: String },
    /// A person's removal of a file, and why.
    Remove { path: String, why: String },
    /// A file of the sandbox, and its text.
    Cat { path: String, text: String },
    /// A note.
    Note { text: String },
}

/// What one run of the child left: how it was run, its records, as Go's
/// transcript shows a run's, its exit code, and its output, for a failure's
/// message. Go: result.
#[derive(Clone, Debug)]
pub struct Run {
    pub env: Vec<String>,
    pub pkg: String,
    pub args: Vec<String>,
    pub registration: String,
    pub records: RunRecords,
    /// The run's record stream, normalized, each message with the node it
    /// is about: what Go's tests read of go test -v's output by the test
    /// each line follows.
    pub stream: Vec<Record>,
    pub code: i32,
    pub output: String,
}

impl Run {
    /// Whether the run passed: it exited 0.
    pub fn ok(&self) -> bool {
        self.code == 0
    }

    /// How many times the run's text holds `s`, its lines compared with
    /// their leading spaces removed. Go: strings.Count of flat output.
    pub fn count(&self, s: &str) -> usize {
        self.text().matches(&flat(s)).count()
    }

    /// The run's messages, then its refusal, as one text whose lines have
    /// no leading spaces: what [`Sandbox::contains`] searches. Go: the
    /// child's output, as flat leaves it.
    pub fn text(&self) -> String {
        let mut parts = self.records.messages.all();
        parts.extend(self.records.refusal.as_deref());
        flat(&parts.join("\n"))
    }

    /// The run's result for the node at `path`, slash-separated from the
    /// run's root, if the run reached the node.
    pub fn status(&self, path: &str) -> Option<Status> {
        let segs = segments(path);
        self.records
            .results
            .iter()
            .find(|r| r.path == segs)
            .map(|r| r.status)
    }
}

/// The segments of a node's path, as a run's records name the node: a
/// variant's segment, its input's name, `variant/<name>` or
/// `perturbation/<name>/<lang>`, is one.
fn segments(path: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let mut rest = path;
    while !rest.is_empty() {
        let (id, after) = archive::split_input(rest);
        if id.is_base() {
            let (seg, after) = rest.split_once('/').unwrap_or((rest, ""));
            out.push(seg.to_owned());
            rest = after;
        } else {
            out.push(id.to_string());
            rest = after;
        }
    }
    out
}

/// One child of a parallel run. Go: childRun.
#[derive(Clone, Copy, Debug)]
pub struct ChildRun<'a> {
    pub pkg: &'a str,
    pub registration: &'a str,
    pub update: bool,
}

impl ChildRun<'_> {
    fn env(&self) -> Vec<String> {
        if self.update {
            vec![format!("{FIXTURE_UPDATE}=1")]
        } else {
            Vec::new()
        }
    }
}

/// Each line of `s` without its leading spaces. Go: flat.
fn flat(s: &str) -> String {
    s.split('\n')
        .map(|l| l.trim_start_matches(' '))
        .collect::<Vec<_>>()
        .join("\n")
}

impl Sandbox {
    /// The sandbox of the test named `test`, as Go's testing names it, a
    /// copy of the fixture `fixture`, or empty for "", run by the child
    /// `child`, and the top of a git repository, as the .git directory it
    /// makes there makes it. Go: newSandbox.
    pub fn new(child: &str, test: &str, fixture: &str) -> Sandbox {
        static N: AtomicUsize = AtomicUsize::new(0);
        let base = std::env::temp_dir().join(format!(
            "hypercase-selftest-{}-{}-{}",
            test.replace('/', "-"),
            std::process::id(),
            N.fetch_add(1, Ordering::Relaxed)
        ));
        let _ = std::fs::remove_dir_all(&base);
        let dir = base.join("sandbox");
        mkdir_all(&dir.join(GIT_ENTRY));
        mkdir_all(&base.join("records"));
        // A message may name the sandbox by its path with symlinks
        // resolved, as on macOS, whose temp dirs are under /var, a link to
        // /private/var. The longer path is replaced first, so no part of it
        // is left behind.
        let given = utf8(&dir).to_owned();
        let real = std::fs::canonicalize(&dir).unwrap_or_else(|e| panic!("resolving {given}: {e}"));
        let mut dirs = vec![given.clone()];
        if utf8(&real) != given {
            dirs.push(utf8(&real).to_owned());
        }
        dirs.sort_by_key(|d| std::cmp::Reverse(d.len()));
        let s = Sandbox {
            child: PathBuf::from(child),
            test: test.to_owned(),
            base,
            dir,
            dirs,
            runs: AtomicUsize::new(0),
            bound: CHILD_BOUND,
            steps: Vec::new(),
            errors: Vec::new(),
            reported: false,
        };
        if !fixture.is_empty() {
            s.copy_fixture(fixture);
        }
        if APART.iter().any(|(f, _, _)| *f == fixture) {
            return s;
        }
        s.put(".", "Cargo.toml", ROOT_MANIFEST.as_bytes());
        // The root package's test file: the root-package check requires
        // one beside every registry. A fixture's other packages commit
        // their own.
        s.put(".", PACKAGE_TEST_PATH, PACKAGE_TEST_FILE.as_bytes());
        s
    }

    /// Copies Go's fixture into the sandbox, the rewrite table applied to
    /// each file's text, each of Go's package test files written as a
    /// package's manifest and test file, and each file of a harness
    /// directory written in the other language's harness directory of the
    /// same package, as [`other_harness`] and [`APART`] say.
    fn copy_fixture(&self, fixture: &str) {
        let rel = format!("testdata/fixtures/{fixture}");
        let src = crate::go_tree().join(&rel);
        let mut files = Vec::new();
        walk(&src, "", None, &mut files);
        assert!(!files.is_empty(), "the fixture {fixture} holds no file");
        let apart = APART.iter().find(|(f, _, _)| *f == fixture);
        let mut fired = vec![0; RULES.len()];
        for f in files {
            let data = std::fs::read(src.join(&f)).unwrap_or_else(|e| panic!("{rel}/{f}: {e}"));
            if let Some((_, go, _)) = apart
                && f.starts_with(&format!("{go}/"))
            {
                self.put(".", &f, &data);
                continue;
            }
            let (dir, name) = f.rsplit_once('/').unwrap_or(("", &f));
            if name == GO_TEST_FILE.0 {
                assert_eq!(
                    data,
                    GO_TEST_FILE.1.as_bytes(),
                    "{rel}/{f} is no package test file"
                );
                let dir = if dir.is_empty() { "." } else { dir };
                self.put(dir, "Cargo.toml", package_manifest(dir).as_bytes());
                self.put(dir, PACKAGE_TEST_PATH, PACKAGE_TEST_FILE.as_bytes());
                continue;
            }
            let data = match String::from_utf8(data) {
                Ok(text) => {
                    rewrite::apply(RULES, &format!("{rel}/{f}"), &text, &mut fired).into_bytes()
                }
                Err(e) => e.into_bytes(),
            };
            let f = other_harness(&f, apart).unwrap_or(f);
            self.put(".", &f, &data);
        }
    }

    /// Writes a file of the sandbox, at `rel` under the directory `dir`,
    /// noting nothing.
    fn put(&self, dir: &str, rel: &str, data: &[u8]) {
        let p = self.path(dir).join(rel);
        mkdir_all(p.parent().expect("a file's directory"));
        std::fs::write(&p, data).unwrap_or_else(|e| panic!("writing {}: {e}", p.display()));
    }

    /// The sandbox's directory.
    pub fn dir(&self) -> &Path {
        &self.dir
    }

    /// Bounds each later run of the child by `bound` in place of
    /// [`CHILD_BOUND`], for a test of the bound itself.
    pub fn set_bound(&mut self, bound: Duration) {
        self.bound = bound;
    }

    /// Runs each later run with the binary `child` in place of the child the
    /// sandbox was made with, as another test target of the same crate
    /// would run. Go has no counterpart: a Go package has one test binary.
    pub fn set_child(&mut self, child: &Path) {
        self.child = child.to_owned();
    }

    /// A directory of the test's own, beside the sandbox, which goes with
    /// it: Go's t.TempDir.
    pub fn temp_dir(&self) -> PathBuf {
        let d = self.base.join("tmp");
        mkdir_all(&d);
        d
    }

    /// The path of a file of the sandbox, by its slash path. Go: path.
    pub fn path(&self, rel: &str) -> PathBuf {
        if rel.is_empty() || rel == "." {
            return self.dir.clone();
        }
        self.dir.join(rel)
    }

    /// Fails the test, saying why, once it is done: Go's t.Errorf.
    pub fn error(&mut self, msg: impl Into<String>) {
        self.errors.push(msg.into());
    }

    /// Runs the child in the package directory `pkg`, relative to the
    /// sandbox, with the named registration, as a normal run or an
    /// update, and records it. `args` are the harness's. Go: run.
    pub fn run(&mut self, pkg: &str, registration: &str, update: bool, args: &[&str]) -> Run {
        let env = ChildRun {
            pkg,
            registration,
            update,
        }
        .env();
        let env: Vec<&str> = env.iter().map(String::as_str).collect();
        self.run_env(pkg, registration, &env, args)
    }

    /// Runs the child with extra environment variables, each `VAR=value`,
    /// and records it. Go: runEnv.
    pub fn run_env(&mut self, pkg: &str, registration: &str, env: &[&str], args: &[&str]) -> Run {
        let r = self.exec(pkg, registration, env, args);
        self.steps.push(Step::Run(r.clone()));
        r
    }

    /// A normal run in the root package. Go: normal.
    pub fn normal(&mut self, registration: &str, args: &[&str]) -> Run {
        self.run("", registration, false, args)
    }

    /// An update in the root package. Go: update.
    pub fn update(&mut self, registration: &str, args: &[&str]) -> Run {
        self.run("", registration, true, args)
    }

    /// Runs several children at once, as `cargo test --workspace` runs
    /// packages, and records them in the order given. Go: parallel.
    pub fn parallel(&mut self, runs: &[ChildRun<'_>]) -> Vec<Run> {
        let results = self.exec_parallel(runs);
        self.steps.extend(results.iter().cloned().map(Step::Run));
        results
    }

    /// Runs several children at once, and records nothing. Go:
    /// execParallel.
    pub fn exec_parallel(&self, runs: &[ChildRun<'_>]) -> Vec<Run> {
        std::thread::scope(|scope| {
            let handles: Vec<_> = runs
                .iter()
                .map(|c| {
                    scope.spawn(move || {
                        let env = c.env();
                        let env: Vec<&str> = env.iter().map(String::as_str).collect();
                        self.exec(c.pkg, c.registration, &env, &[])
                    })
                })
                .collect();
            handles
                .into_iter()
                .map(|h| h.join().expect("a child's run"))
                .collect()
        })
    }

    /// Records the children of a parallel run, in the order given. Go:
    /// recordAll.
    pub fn record_all(&mut self, results: &[Run]) {
        self.steps.extend(results.iter().cloned().map(Step::Run));
    }

    /// Runs the child, and returns what it left, its records normalized.
    /// It records nothing, so it can run on any thread. A child that runs
    /// past its bound panics the thread, naming the test, the registration
    /// and the package. Go: exec.
    pub fn exec(&self, pkg: &str, registration: &str, env: &[&str], args: &[&str]) -> Run {
        let n = self.runs.fetch_add(1, Ordering::Relaxed);
        let stream = self.base.join("records").join(format!("{n}.jsonl"));
        let mut cmd = Command::new(&self.child);
        cmd.args(args)
            .current_dir(self.path(pkg))
            .stdin(Stdio::null());
        // What would steer the child: the self-tests' and the updates'
        // variables, and PWD. Go's childEnv drops GOFLAGS too.
        for k in [
            FIXTURE_ENV,
            REVERSE_ENV,
            OBSERVE_ENV,
            HOOKS_ENV,
            FIXTURE_UPDATE,
            records::ENV,
            "PWD",
        ] {
            cmd.env_remove(k);
        }
        cmd.env(FIXTURE_ENV, registration)
            .env(records::ENV, &stream)
            .env(BOUND_ENV, self.bound.as_millis().to_string());
        for kv in env {
            let (k, v) = kv.split_once('=').expect("a VAR=value");
            cmd.env(k, v);
        }
        let out = cmd
            .output()
            .unwrap_or_else(|e| panic!("running the child {}: {e}", self.child.display()));
        let mut output = String::from_utf8_lossy(&out.stdout).into_owned();
        output.push_str(&String::from_utf8_lossy(&out.stderr));
        // Before its records, which a child that ended itself may have left
        // cut short.
        if out.status.code() == Some(PAST_BOUND) {
            let at = if pkg.is_empty() || pkg == "." {
                ".".to_owned()
            } else {
                format!("./{pkg}")
            };
            panic!(
                "{}: the child's run of the registration {registration}, in the package {at}, went past its bound of {:?}, so the child ended itself. Its output:\n{output}",
                self.test, self.bound
            );
        }
        let data = std::fs::read_to_string(&stream).unwrap_or_default();
        let stream = match records::parse(&data) {
            Ok(rs) => rs,
            Err(e) => panic!("the child's records: {e}\n{data}"),
        };
        let stream: Vec<Record> = stream.into_iter().map(|r| self.normalize(r)).collect();
        let records =
            RunRecords::from_stream(&stream).unwrap_or_else(|e| panic!("the child's records: {e}"));
        Run {
            env: env.iter().map(|s| s.to_string()).collect(),
            pkg: pkg.to_owned(),
            args: args.iter().map(|s| s.to_string()).collect(),
            registration: registration.to_owned(),
            records,
            stream,
            code: out.status.code().unwrap_or(-1),
            output,
        }
    }

    /// A record with the sandbox's paths in its text as `$SANDBOX`. Go:
    /// normalize, whose other rules, for go test's own lines, timings and
    /// locations, and for a stack, have no counterpart in the records or
    /// are [`RunRecords::from_stream`]'s.
    fn normalize(&self, r: Record) -> Record {
        match r {
            Record::Message { path, text } => Record::Message {
                path,
                text: self.sandboxed(&text),
            },
            Record::Refusal { text } => Record::Refusal {
                text: self.sandboxed(&text),
            },
            r => r,
        }
    }

    /// A text with each of the sandbox's paths as `$SANDBOX`.
    pub fn sandboxed(&self, text: &str) -> String {
        let mut text = text.to_owned();
        for d in &self.dirs {
            text = text.replace(d.as_str(), "$SANDBOX");
        }
        text
    }

    /// Returns a file in the sandbox, or a member of a packed file, by its
    /// location, as [`subtree::split_member`] splits it. Go: read.
    pub fn read(&self, rel: &str) -> Vec<u8> {
        if let Some(data) = self.member(rel) {
            return data;
        }
        std::fs::read(self.path(rel)).unwrap_or_else(|e| panic!("{rel}: {e}"))
    }

    /// The bytes of the member of a packed file at `rel`, by its location,
    /// as [`subtree::split_member`] splits it, where `rel` is a member's
    /// location. It panics where the packed file has no such member. Go:
    /// member.
    fn member(&self, rel: &str) -> Option<Vec<u8>> {
        let (file, name) = subtree::split_member(rel)?;
        let data = self.packed(file).remove(name);
        Some(data.unwrap_or_else(|| panic!("{file} has no member {name}")))
    }

    /// The members of the packed file at `rel`, by name, or none where it
    /// isn't there. Go: packed.
    pub fn packed(&self, rel: &str) -> BTreeMap<String, Vec<u8>> {
        let data = match std::fs::read(self.path(rel)) {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return BTreeMap::new(),
            Err(e) => panic!("{rel}: {e}"),
            Ok(data) => data,
        };
        subtree::unpack(&data)
            .unwrap_or_else(|e| panic!("{rel}: {e}"))
            .into_iter()
            .map(|m| (m.name, m.data))
            .collect()
    }

    /// Sets the member at `loc`, a location as [`subtree::split_member`]
    /// splits it, to `data` in its packed file in a snapshot. Go:
    /// setMember.
    pub fn set_member(&self, files: &mut BTreeMap<String, Vec<u8>>, loc: &str, data: &[u8]) {
        let (file, name) =
            subtree::split_member(loc).unwrap_or_else(|| panic!("{loc} is no member of a packed file"));
        let old = files.get(file).map(Vec::as_slice).unwrap_or_default();
        let mut members: BTreeMap<String, Vec<u8>> = subtree::unpack(old)
            .unwrap_or_else(|e| panic!("{file}: {e}"))
            .into_iter()
            .map(|m| (m.name, m.data))
            .collect();
        members.insert(name.to_owned(), data.to_vec());
        let packed = subtree::pack(&members).unwrap_or_else(|e| panic!("{e}"));
        files.insert(file.to_owned(), packed);
    }

    /// Rewrites the packed file at `file`, a slash path from the sandbox's
    /// top, as `edit` changes its members.
    fn rewrite(&self, file: &str, edit: impl FnOnce(&mut BTreeMap<String, Vec<u8>>)) {
        subtree::rewrite(utf8(&self.path(file)), edit).unwrap_or_else(|e| panic!("{e}"));
    }

    /// Writes a file in the sandbox, or a member of a packed file, by its
    /// location, as [`subtree::split_member`] splits it, as a person's
    /// edit, and notes it. Go: write.
    pub fn write(&mut self, rel: &str, data: &[u8], why: &str) {
        match subtree::split_member(rel) {
            Some((file, name)) => self.rewrite(file, |m| {
                m.insert(name.to_owned(), data.to_vec());
            }),
            None => self.put(".", rel, data),
        }
        self.steps.push(Step::Edit {
            path: rel.to_owned(),
            why: why.to_owned(),
        });
    }

    /// Makes the directory `dir` a package with tests, as a person's edit,
    /// and notes it: it writes the package's manifest, when the directory
    /// has none, and its test file. Go writes the one file that does both,
    /// a _test.go file, packageTestFile.
    pub fn write_package_tests(&mut self, dir: &str, why: &str) {
        if !self.exists(&format!("{dir}/Cargo.toml")) {
            self.put(dir, "Cargo.toml", package_manifest(dir).as_bytes());
        }
        self.write(
            &format!("{dir}/{PACKAGE_TEST_PATH}"),
            PACKAGE_TEST_FILE.as_bytes(),
            why,
        );
    }

    /// Records a file in the transcript. Go: cat.
    pub fn cat(&mut self, rel: &str) {
        let text = String::from_utf8_lossy(&self.read(rel)).into_owned();
        self.steps.push(Step::Cat {
            path: rel.to_owned(),
            text,
        });
    }

    /// Removes a file in the sandbox, an empty directory, or a member of a
    /// packed file, by its location, as [`subtree::split_member`] splits
    /// it, as a person's edit, and notes it. Go: remove.
    pub fn remove(&mut self, rel: &str, why: &str) {
        if let Some((file, name)) = subtree::split_member(rel) {
            if !self.packed(file).contains_key(name) {
                panic!("{file} has no member {name}");
            }
            self.rewrite(file, |m| {
                m.remove(name);
            });
        } else {
            let p = self.path(rel);
            let removed = if std::fs::symlink_metadata(&p).is_ok_and(|m| m.is_dir()) {
                std::fs::remove_dir(&p)
            } else {
                std::fs::remove_file(&p)
            };
            removed.unwrap_or_else(|e| panic!("removing {rel}: {e}"));
        }
        self.steps.push(Step::Remove {
            path: rel.to_owned(),
            why: why.to_owned(),
        });
    }

    /// Notes an error unless `reg`, a slash path from the sandbox's top, is
    /// a registry that records the corpus root `root`. Go: namesRoot.
    pub fn names_root(&mut self, reg: &str, root: &str) {
        if !self.exists(reg) {
            self.error(format!("the update wrote no registry {reg}"));
            return;
        }
        let g = registry::parse(&self.read(reg)).unwrap_or_else(|err| panic!("{err}"));
        let got = g.corpus_root.dir();
        if got != root {
            self.error(format!("{reg} records the corpus root {got}, want {root}"));
        }
    }

    /// Whether a file is in the sandbox, or a member of a packed file, by
    /// its location, as [`subtree::split_member`] splits it. Go: exists.
    pub fn exists(&self, rel: &str) -> bool {
        if let Some((file, name)) = subtree::split_member(rel) {
            return self.packed(file).contains_key(name);
        }
        std::fs::metadata(self.path(rel)).is_ok()
    }

    /// Every file of the sandbox's work tree, by slash path: every file in
    /// the sandbox but those in its .git directory. What git writes there,
    /// as its background maintenance does after a commit, can change while
    /// a test runs, and is no file of the work tree. Go: snapshot.
    pub fn snapshot(&self) -> BTreeMap<String, Vec<u8>> {
        let mut files = Vec::new();
        walk(&self.dir, "", Some(GIT_ENTRY), &mut files);
        files
            .into_iter()
            .map(|f| {
                let data = self.read(&f);
                (f, data)
            })
            .collect()
    }

    /// Checks the sandbox's work tree has the files of a snapshot, and no
    /// others. Go: unchanged.
    pub fn unchanged(&mut self, before: &BTreeMap<String, Vec<u8>>) {
        let after = self.snapshot();
        for (p, data) in before {
            match after.get(p) {
                None => self.error(format!("{p} was removed")),
                Some(got) if got != data => self.error(format!(
                    "{p} changed (-before +after):\n{}",
                    diff::lines(data, got)
                )),
                Some(_) => {}
            }
        }
        for p in after.keys() {
            if !before.contains_key(p) {
                self.error(format!("{p} was created"));
            }
        }
    }

    /// Records a note in the transcript. Go: note.
    pub fn note(&mut self, text: &str) {
        self.steps.push(Step::Note {
            text: text.to_owned(),
        });
    }

    /// Forgets the steps so far: Go's s.transcript.Reset.
    pub fn reset(&mut self) {
        self.steps.clear();
    }

    /// Takes another sandbox's steps after this one's, and its errors: Go's
    /// s.transcript.WriteString of the other's transcript, where the other
    /// sandbox's t is the same test's.
    pub fn take_steps(&mut self, mut other: Sandbox) {
        self.steps.append(&mut other.steps);
        self.errors.append(&mut other.errors);
        other.reported = true;
    }

    /// Checks a run passed. Go: passes.
    pub fn passes(&mut self, r: &Run) {
        if !r.ok() {
            self.error(format!("the run failed, and should pass:\n{}", show(r)));
        }
    }

    /// Checks a run failed, and its messages hold each string. Go: fails.
    pub fn fails(&mut self, r: &Run, want: &[&str]) {
        if r.ok() {
            self.error(format!("the run passed, and should fail:\n{}", show(r)));
        }
        self.contains(r, want);
    }

    /// Checks a run's messages, or its refusal, hold each string. Lines are
    /// compared with their leading spaces removed, as a message's lines
    /// after the first may be indented. Go: contains.
    pub fn contains(&mut self, r: &Run, want: &[&str]) {
        let text = r.text();
        for w in want {
            if !text.contains(&flat(w)) {
                self.error(format!("the output doesn't hold {w:?}:\n{}", show(r)));
            }
        }
    }

    /// Checks no message of a run, nor its refusal, holds any of the
    /// strings. Go: lacks.
    pub fn lacks(&mut self, r: &Run, unwanted: &[&str]) {
        let text = r.text();
        for w in unwanted {
            if text.contains(&flat(w)) {
                self.error(format!(
                    "the output holds {w:?}, and shouldn't:\n{}",
                    show(r)
                ));
            }
        }
    }

    /// Checks a run's result for the node at `path`, as Go's tests check
    /// for its `--- PASS`, `--- FAIL` or `--- SKIP` line.
    pub fn result(&mut self, r: &Run, path: &str, status: Status) {
        let got = r.status(path);
        if got != Some(status) {
            self.error(format!(
                "{path} is {got:?}, and should be {status:?}:\n{}",
                show(r)
            ));
        }
    }

    /// Checks a run reached no node at `path`, nor below it, as Go's tests
    /// check that its output lacks the test's name.
    pub fn no_result(&mut self, r: &Run, path: &str) {
        let segs = segments(path);
        if let Some(n) = r.records.results.iter().find(|n| n.path.starts_with(&segs)) {
            self.error(format!(
                "the run reached {:?}, and shouldn't:\n{}",
                n.path,
                show(r)
            ));
        }
    }

    /// Checks no node strictly below `path` has the status, as Go's tests
    /// check that the output lacks `--- PASS: TestCorpus/<path>/`, or
    /// `--- PASS: TestCorpus/` for the run's root, "".
    pub fn none_below(&mut self, r: &Run, path: &str, status: Status) {
        let segs = segments(path);
        if let Some(n) =
            r.records.results.iter().find(|n| {
                n.path.len() > segs.len() && n.path.starts_with(&segs) && n.status == status
            })
        {
            self.error(format!(
                "{} is {status:?}, and nothing below {path:?} should be:\n{}",
                n.path.join("/"),
                show(r)
            ));
        }
    }

    /// Checks a run gave no result, as Go's tests check its output holds no
    /// `--- ` line: it was refused before any test ran.
    pub fn no_results(&mut self, r: &Run) {
        if !r.records.results.is_empty() {
            self.error(format!("the run gave results, and shouldn't:\n{}", show(r)));
        }
    }

    /// Checks a file's bytes are what they were. Go: same.
    pub fn same(&mut self, rel: &str, before: &[u8]) {
        let got = self.read(rel);
        if got != before {
            self.error(format!(
                "{rel} changed (-before +after):\n{}",
                diff::lines(before, &got)
            ));
        }
    }

    /// Checks a file of the sandbox, or a member of a packed file, has
    /// exactly the bytes `want`. Go: bytesAre.
    pub fn bytes_are(&mut self, rel: &str, want: &str) {
        if !self.exists(rel) {
            self.error(format!("{rel} should have been written"));
            return;
        }
        let got = self.read(rel);
        if got != want.as_bytes() {
            self.error(format!(
                "{rel} is {:?}, want {want:?}",
                String::from_utf8_lossy(&got)
            ));
        }
    }

    /// Rewrites an archive in the sandbox, and the members of its packed
    /// files in the harness directories, as a person's edit: `f` changes
    /// the archive merged with those members, as [`Sandbox::merged_from`]
    /// merges them. The sections people write go back to the archive, and
    /// each update-written one to its member, in the harness directory it
    /// came from, or, for one `f` adds, that of the package whose update
    /// writes it. Go: step7_test.go's edit.
    pub fn edit(&mut self, rel: &str, why: &str, f: impl FnOnce(&mut Archive)) {
        let (mut a, from) = self.merged_from(rel);
        let before: BTreeMap<String, Vec<u8>> = a
            .sections
            .iter()
            .filter(|sec| from.contains_key(&sec.name))
            .map(|sec| (sec.name.clone(), sec.data.clone()))
            .collect();
        f(&mut a);
        let (corpus, name) = corpus_and_name(rel);
        let mut hand = Archive {
            comment: a.comment.clone(),
            sections: Vec::new(),
        };
        let mut after: BTreeMap<String, Vec<u8>> = BTreeMap::new();
        for sec in a.sections {
            match archive::parse_member(&sec.name) {
                Ok(m) if !m.hand_written() => {
                    after.insert(sec.name, sec.data);
                }
                _ => hand.sections.push(sec),
            }
        }
        let file_of = |s: &Sandbox, n: &str| {
            let m = archive::parse_member(n).unwrap_or_else(|e| panic!("{n}: {e}"));
            let h = from
                .get(n)
                .cloned()
                .unwrap_or_else(|| s.owner_of(corpus, &m));
            format!(
                "{}/{}/{}",
                h.dir,
                subtree::packed_file(corpus, name),
                m.harness_path()
            )
        };
        let data = hand.format();
        if data != self.read(rel) {
            self.write(rel, &data, why);
        }
        for n in before.keys() {
            if !after.contains_key(n) {
                let p = file_of(self, n);
                self.remove(&p, why);
            }
        }
        for (n, data) in &after {
            if before.get(n) != Some(data) {
                let p = file_of(self, n);
                self.write(&p, data, why);
            }
        }
    }

    /// Puts an archive and the members of its packed files in the harness
    /// directories back to what was, an archive merged with them as
    /// [`Sandbox::merged`] returns it, as a person's edit. Go:
    /// step7_test.go's restoreMerged.
    pub fn restore_merged(&mut self, rel: &str, was: &Archive, why: &str) {
        self.edit(rel, why, |a| {
            a.comment = was.comment.clone();
            a.sections = was.sections.clone();
        });
    }

    /// Checks an archive merged with the members of its packed files in the
    /// harness directories is what it was. Go: step7_test.go's sameMerged.
    pub fn same_merged(&mut self, rel: &str, before: &Archive) {
        let (got, want) = (self.merged(rel).format(), before.format());
        if got != want {
            self.error(format!(
                "{rel}, with the files of its harness directories, changed (-before +after):\n{}",
                diff::lines(&want, &got)
            ));
        }
    }

    /// The location, from the sandbox's top, of the member of `name`, an
    /// update-written section of the archive at `rel`, in its packed file in
    /// the harness directory of the package whose update writes it, as
    /// [`Sandbox::owner_of`] finds it, and as [`subtree::split_member`]
    /// splits it. Go: step7_test.go's harnessFile.
    pub fn harness_file(&self, rel: &str, name: &str) -> String {
        let m = archive::parse_member(name).unwrap_or_else(|e| panic!("{name}: {e}"));
        let (corpus, base) = corpus_and_name(rel);
        format!(
            "{}/{}/{}",
            self.owner_of(corpus, &m).dir,
            subtree::packed_file(corpus, base),
            m.harness_path()
        )
    }

    /// Writes an archive that `data` gives merged with the files of its
    /// directory in the harness directories, as a person's edit: the
    /// sections people write to the archive at `rel`, and each
    /// update-written one to its file, in the harness directory of the
    /// package whose update writes it, as [`Sandbox::harness_file`] finds
    /// it. Go: step7_test.go's writeMerged.
    pub fn write_merged(&mut self, rel: &str, data: &[u8], why: &str) {
        let a = archive::parse(data);
        let mut hand = Archive {
            comment: a.comment.clone(),
            sections: Vec::new(),
        };
        let mut written = Vec::new();
        for sec in a.sections {
            match archive::parse_member(&sec.name) {
                Ok(m) if !m.hand_written() => written.push(sec),
                _ => hand.sections.push(sec),
            }
        }
        self.write(rel, &hand.format(), why);
        for sec in written {
            let p = self.harness_file(rel, &sec.name);
            self.write(&p, &sec.data, why);
        }
    }

    /// Removes an archive in the sandbox, and its packed file in every
    /// harness directory, as a person's edit that deletes an input and the
    /// files updates wrote for it. Go: step7_test.go's removeArchive.
    pub fn remove_archive(&mut self, rel: &str, why: &str) {
        self.remove(rel, why);
        let (corpus, name) = corpus_and_name(rel);
        for h in self.harness_dirs() {
            let file = format!("{}/{}", h.dir, subtree::packed_file(corpus, name));
            if self.exists(&file) {
                self.remove(&file, why);
            }
        }
    }

    /// Removes a directory in the sandbox, as a person does, and notes it.
    /// Go: subtree_test.go's removeAll.
    pub fn remove_all(&mut self, rel: &str, why: &str) {
        std::fs::remove_dir_all(self.path(rel)).unwrap_or_else(|e| panic!("removing {rel}: {e}"));
        self.steps.push(Step::Remove {
            path: format!("-r {rel}"),
            why: why.to_owned(),
        });
    }

    /// The harness directories of the sandbox, in order. Go: harnessDirs.
    pub fn harness_dirs(&self) -> Vec<SandboxHarness> {
        let mut hs = Vec::new();
        let Ok(langs) = std::fs::read_dir(self.path(REGISTRIES)) else {
            return hs;
        };
        let mut langs: Vec<String> = langs
            .map(|e| {
                e.expect("a directory entry")
                    .file_name()
                    .into_string()
                    .expect("a UTF-8 name")
            })
            .collect();
        langs.sort();
        for l in langs {
            let Ok(entries) = std::fs::read_dir(self.path(&format!("{REGISTRIES}/{l}"))) else {
                continue;
            };
            let mut names: Vec<String> = entries
                .map(|e| e.expect("a directory entry"))
                .filter(|e| e.file_type().is_ok_and(|t| t.is_dir()))
                .map(|e| e.file_name().into_string().expect("a UTF-8 name"))
                .collect();
            names.sort();
            for n in names {
                hs.push(SandboxHarness {
                    dir: format!("{REGISTRIES}/{l}/{n}"),
                    lang: l.clone(),
                });
            }
        }
        hs
    }

    /// The archive at `rel` merged with the files of its directory in
    /// every harness directory of the sandbox, under the names an archive's
    /// grammar gives them, as a run reads its input, and the harness
    /// directory each update-written section's file is in. Go: mergedFrom.
    pub fn merged_from(&self, rel: &str) -> (Archive, BTreeMap<String, SandboxHarness>) {
        let a = archive::parse(&self.read(rel));
        let (corpus, name) = corpus_and_name(rel);
        let fsys = osfs::dir_fs(self.dir.to_str().expect("a UTF-8 sandbox"));
        let mut from = BTreeMap::new();
        let mut files = Vec::new();
        for h in self.harness_dirs() {
            let f = subtree::read(&fsys, &h.dir, &h.lang, corpus, name)
                .unwrap_or_else(|e| panic!("{e}"));
            for sec in &f.sections {
                from.insert(sec.name.clone(), h.clone());
            }
            files.push(f.sections);
        }
        let m = subtree::merge(&a, &files).unwrap_or_else(|e| panic!("merging {rel}: {e}"));
        (m, from)
    }

    /// The archive at `rel` merged with the files of its directory in
    /// every harness directory of the sandbox, as [`Sandbox::merged_from`]
    /// gives it. Go: merged.
    pub fn merged(&self, rel: &str) -> Archive {
        self.merged_from(rel).0
    }

    /// The harness directory of the sandbox whose registry says its
    /// package's update writes the file of `m`, an update-written section
    /// of an archive of the corpus, or the root package's of `m`'s
    /// language where none does. Go: ownerOf.
    pub fn owner_of(&self, corpus: &str, m: &Member) -> SandboxHarness {
        let by_test = m.top() == archive::OUT || m.top() == archive::VIA;
        let l = if by_test {
            m.test().lang()
        } else {
            m.input().lang()
        };
        for h in self.harness_dirs() {
            if h.lang != l {
                continue;
            }
            let Ok(data) = std::fs::read(self.path(&format!("{}/{REGISTRY_FILE}", h.dir))) else {
                continue;
            };
            let Ok(g) = registry::parse(&data) else {
                continue;
            };
            let owns = if by_test {
                g.suites.iter().any(|su| su.name == m.test().name())
                    || g.converters
                        .iter()
                        .any(|c| c.owned && c.name == m.test().name())
            } else {
                g.types.iter().any(|ty| {
                    ty.dir == corpus
                        && ty
                            .perturbations
                            .iter()
                            .any(|tr| tr.owned && tr.name == m.input().name())
                })
            };
            if owns {
                return h;
            }
        }
        SandboxHarness {
            dir: registry::dir_of(l, &top_dir()),
            lang: l.to_owned(),
        }
    }

    /// Records in the transcript the archive at `rel`, then each file of
    /// its directory in each harness directory of the sandbox, in path
    /// order: the archive's hand-written sections, and what the updates
    /// wrote for its cases. Go: catInput.
    pub fn cat_input(&mut self, rel: &str) {
        self.cat(rel);
        for p in self.harness_files_of(rel) {
            self.cat(&p);
        }
    }

    /// The members of an archive's packed file in every harness directory
    /// of the sandbox, by location from the sandbox's top, in order. Go:
    /// catfiles_test.go's harnessFilesOf.
    pub fn harness_files_of(&self, rel: &str) -> Vec<String> {
        let (corpus, name) = corpus_and_name(rel);
        self.harness_dirs()
            .into_iter()
            .flat_map(|h| {
                self.files_under(&format!("{}/{}", h.dir, subtree::packed_file(corpus, name)))
            })
            .collect()
    }

    /// An archive and the members of its packed file in every harness
    /// directory of the sandbox, by location from the sandbox's top. Go:
    /// catfiles_test.go's filesOf.
    pub fn files_of(&self, rel: &str) -> BTreeMap<String, Vec<u8>> {
        let mut files = BTreeMap::from([(rel.to_owned(), self.read(rel))]);
        for p in self.harness_files_of(rel) {
            let data = self.read(&p);
            files.insert(p, data);
        }
        files
    }

    /// Checks an archive and the members of its packed file in the harness
    /// directories are those [`Sandbox::files_of`] gave before, byte for
    /// byte, with none added and none gone. Go: catfiles_test.go's
    /// sameFiles.
    pub fn same_files(&mut self, rel: &str, before: &BTreeMap<String, Vec<u8>>) {
        let after = self.files_of(rel);
        for (p, data) in before {
            match after.get(p) {
                None => self.error(format!("{p} is gone")),
                Some(got) if got != data => {
                    self.error(format!("{p} changed:\n{}", String::from_utf8_lossy(got)))
                }
                Some(_) => {}
            }
        }
        for p in after.keys() {
            if !before.contains_key(p) {
                self.error(format!("{p} was written"));
            }
        }
    }

    /// Writes an archive and the members of its packed files in the
    /// harness directories back to those [`Sandbox::files_of`] gave before,
    /// as a person's edit, and removes each member written since, then
    /// notes it. A packed file left with no members goes, as an update
    /// removes it. Go: catfiles_test.go's restore.
    pub fn restore(&mut self, rel: &str, before: &BTreeMap<String, Vec<u8>>, why: &str) {
        for p in self.harness_files_of(rel) {
            if !before.contains_key(&p) {
                let (file, name) = subtree::split_member(&p)
                    .unwrap_or_else(|| panic!("{p} is no member of a packed file"));
                self.rewrite(file, |m| {
                    m.remove(name);
                });
            }
        }
        for (p, data) in before {
            match subtree::split_member(p) {
                Some((file, name)) => self.rewrite(file, |m| {
                    m.insert(name.to_owned(), data.clone());
                }),
                None => self.put(".", p, data),
            }
        }
        self.steps.push(Step::Edit {
            path: format!("{rel} and its files"),
            why: why.to_owned(),
        });
    }

    /// An archive and the members of its packed files in the harness
    /// directories as one text to diff: each under a line that names it by
    /// its location from the sandbox's top. Go: catfiles_test.go's
    /// filesText.
    pub fn files_text(&self, rel: &str) -> Vec<u8> {
        let mut b = Vec::new();
        for (p, data) in self.files_of(rel) {
            b.extend_from_slice(format!("=== {p}\n").as_bytes());
            b.extend_from_slice(&data);
        }
        b
    }

    /// The sandbox's files below a directory, or in a packed file, by
    /// slash path from the sandbox, sorted. A packed file under
    /// testdata/hypercase/ is given as the locations of its members. Go:
    /// subtree_test.go's filesUnder.
    pub fn files_under(&self, dir: &str) -> Vec<String> {
        let p = self.path(dir);
        let mut files = Vec::new();
        if p.is_dir() {
            walk(&p, dir, None, &mut files);
        } else if p.is_file() {
            files.push(dir.to_owned());
        }
        files
            .into_iter()
            .flat_map(|f| {
                if f.starts_with("testdata/hypercase/") && f.ends_with(subtree::EXT) {
                    let names: Vec<String> = self.packed(&f).into_keys().collect();
                    names.into_iter().map(|n| format!("{f}/{n}")).collect()
                } else {
                    vec![f]
                }
            })
            .collect()
    }

    /// Checks no file under the sandbox's testdata/hypercase/ has a path
    /// with `part` in it, saying `why` of each that does. Go:
    /// subtree_test.go's noneMatch.
    pub fn none_match(&mut self, part: &str, why: &str) {
        for p in self.files_under("testdata/hypercase") {
            if p.contains(part) {
                self.error(format!("{p} is left, and {why}"));
            }
        }
    }

    /// Checks some file under the sandbox's testdata/hypercase/ has a path
    /// with `part` in it. Go: subtree_test.go's someMatch.
    pub fn some_match(&mut self, part: &str, why: &str) {
        if !self
            .files_under("testdata/hypercase")
            .iter()
            .any(|p| p.contains(part))
        {
            self.error(format!(
                "no file under testdata/hypercase/ has {part} in its path, and {why}"
            ));
        }
    }

    /// Checks an archive, merged with the files of its directory in the
    /// harness directories, has each section, with its bytes, and lacks
    /// each section whose name starts with one in `lacking`, but a case's
    /// outcome, which every case has, and the sections `want` names. Go:
    /// step6_test.go's hasSections.
    pub fn has_sections(&mut self, rel: &str, want: &[(&str, &str)], lacking: &[&str]) {
        let a = self.merged(rel);
        let data = a.format();
        let text = String::from_utf8_lossy(&data).into_owned();
        for (name, body) in want {
            if !text.contains(&format!("-- {name} --\n{body}")) {
                self.error(format!(
                    "{rel} lacks the section {name} holding {body:?}:\n{text}"
                ));
            }
        }
        for name in lacking {
            if a.sections.iter().any(|sec| {
                sec.name.starts_with(name)
                    && !is_outcome(&sec.name)
                    && !want.iter().any(|(w, _)| *w == sec.name)
            }) {
                self.error(format!("{rel} holds {name}, and shouldn't:\n{text}"));
            }
        }
    }

    /// Runs the hypercase command's strip at the sandbox's workspace root,
    /// as a person does, and records it. The command is the hypercase-cli
    /// crate's binary, `hypercase`, beside this test's in the target
    /// directory. Go: strip_test.go's strip, which builds the command once.
    pub fn strip(&mut self, args: &[&str]) -> Run {
        let bin = hypercase_bin();
        let out = Command::new(bin)
            .arg("strip")
            .args(args)
            .current_dir(&self.dir)
            .stdin(Stdio::null())
            .output()
            .unwrap_or_else(|e| panic!("running hypercase strip, {}: {e}", bin.display()));
        let mut output = String::from_utf8_lossy(&out.stdout).into_owned();
        output.push_str(&String::from_utf8_lossy(&out.stderr));
        let output = self.sandboxed(&output);
        let code = out.status.code().unwrap_or(-1);
        let mut line = vec!["hypercase", "strip"];
        line.extend(args);
        self.steps.push(Step::Command {
            line: line.join(" "),
            output: output.clone(),
            ok: code == 0,
        });
        Run {
            env: Vec::new(),
            pkg: String::new(),
            args: args.iter().map(|s| s.to_string()).collect(),
            registration: String::new(),
            records: RunRecords {
                messages: Messages::InOrder(vec![output.clone()]),
                ..RunRecords::default()
            },
            stream: Vec::new(),
            code,
            output,
        }
    }

    /// Runs git in the sandbox, with none of the machine's configuration,
    /// and records the command and what it wrote, which it returns. A git
    /// that fails stops the test. Go: step 12's git.
    pub fn git(&mut self, args: &[&str]) -> String {
        let (output, ok) = self.git_may(args);
        assert!(ok, "git {}: it failed\n{output}", args.join(" "));
        output
    }

    /// Runs git in the sandbox as [`Sandbox::git`] does, and records it,
    /// but returns whether it exited 0, where a git that fails stops the
    /// test there. Go: subtree_test.go's gitMay.
    pub fn git_may(&mut self, args: &[&str]) -> (String, bool) {
        let line = format!("git {}", args.join(" "));
        let mut cmd = Command::new("git");
        cmd.args(args)
            .current_dir(&self.dir)
            .env_clear()
            .envs(gittest::env().iter().filter_map(|kv| kv.split_once('=')))
            .stdin(Stdio::null());
        let (status, out) = combined_output(cmd).unwrap_or_else(|e| panic!("running {line}: {e}"));
        let output = String::from_utf8_lossy(&out).into_owned();
        let ok = status.success();
        self.steps.push(Step::Command {
            line,
            output: output.clone(),
            ok,
        });
        (output, ok)
    }

    /// Commits everything in the sandbox, in a repository it makes on the
    /// first commit, in the sandbox's .git. Go: step 12's commit.
    pub fn commit(&mut self, msg: &str) {
        if !self.exists(".git/HEAD") {
            self.git(&["init", "-q", "-b", "main", "--object-format=sha1"]);
        }
        self.git(&["add", "-A"]);
        self.git(&["commit", "-q", "-m", msg]);
    }

    /// The diff of the findings between the last two commits. Go: step
    /// 12's findingsDiff.
    pub fn findings_diff(&mut self) -> String {
        self.git(&["diff", "HEAD~1", "HEAD", "--", "testdata/hypercase/rust/_top/checks"])
    }

    /// Runs the update, its packages at once, until a pass changes nothing,
    /// and returns that pass's results. How many passes write depends on
    /// how the packages' runs interleave, so only the last pass, which
    /// changes nothing, is recorded. Go: strip_test.go's settle.
    pub fn settle(&mut self, runs: &[ChildRun<'_>]) -> Vec<Run> {
        for pass in 1.. {
            let before = self.snapshot();
            let rs = self.exec_parallel(runs);
            if before == self.snapshot() {
                self.note("the update, run until a pass changes nothing; that pass:");
                self.record_all(&rs);
                return rs;
            }
            if pass == 5 {
                self.error(format!(
                    "the update still changes files after {pass} passes"
                ));
                return rs;
            }
        }
        unreachable!()
    }

    /// The arguments of the hypercase strip command that a root-package
    /// check's message in `r` says to run at the workspace root, for the
    /// sections the flag given selects, as a person pastes it. The tests
    /// that read it name roots no shell quotes. Go: strip_test.go's
    /// printedStrip.
    pub fn printed_strip(&mut self, r: &Run, flag: &[&str]) -> Vec<String> {
        let start = "run hypercase strip -";
        let end = format!(" at the {}", toolchain::ROOT.rust);
        for m in r.records.messages.all() {
            for line in m.split('\n') {
                let mut rest = line;
                while let Some(i) = rest.find(start) {
                    let after = &rest[i + start.len() - 1..];
                    let Some(j) = after.find(&end) else {
                        break;
                    };
                    let args: Vec<String> =
                        after[..j].split_whitespace().map(str::to_owned).collect();
                    if args.len() >= flag.len() && args[args.len() - flag.len()..] == *flag {
                        return args;
                    }
                    rest = &after[j..];
                }
            }
        }
        self.error(format!(
            "no message says to run hypercase strip {} at the {}:\n{}",
            flag.join(" "),
            toolchain::ROOT.rust,
            show(r)
        ));
        Vec::new()
    }

    /// Puts a symbolic link in place of `rel`, a file or directory it moves
    /// into shared/, as `<name>.d`, where no run reads it. The link names
    /// the moved `rel`, or, given one, `target`. It returns false, having
    /// noted nothing, when the link can't be made, as Go's skips the test.
    /// Go: strip_test.go's link.
    #[must_use]
    pub fn link(&mut self, rel: &str, target: &str) -> bool {
        let p = self.path(rel);
        let to = self.path(&moved(rel));
        mkdir_all(to.parent().expect("shared/"));
        std::fs::rename(&p, &to).unwrap_or_else(|e| panic!("moving {rel}: {e}"));
        let target = if target.is_empty() {
            osfs::rel(&jenny::fs::dir(utf8(&p)), utf8(&to)).unwrap_or_else(|e| panic!("{e}"))
        } else {
            target.to_owned()
        };
        if let Err(e) = std::os::unix::fs::symlink(&target, &p) {
            eprintln!("making a symbolic link failed: {e}");
            return false;
        }
        self.note(&format!(
            "{rel} moves to shared/, and a symbolic link to {target} takes its place"
        ));
        true
    }

    /// Moves `rel` back from shared/, in place of the link
    /// [`Sandbox::link`] made. Go: strip_test.go's unlink.
    pub fn unlink(&mut self, rel: &str) {
        let p = self.path(rel);
        std::fs::remove_file(&p).unwrap_or_else(|e| panic!("removing the link {rel}: {e}"));
        std::fs::rename(self.path(&moved(rel)), &p)
            .unwrap_or_else(|e| panic!("moving {rel} back: {e}"));
        self.note(&format!("{rel} moves back, in place of the link"));
    }

    /// The paths a registry records for its test of the given kind, suite
    /// or converter, and name. Go: step8_test.go's testPaths.
    pub fn test_paths(&self, reg: &str, kind: &str, name: &str) -> Vec<registry::Path> {
        let g = registry::parse(&self.read(reg)).unwrap_or_else(|e| panic!("{reg}: {e}"));
        let found = if kind == "converter" {
            g.converters
                .iter()
                .find(|l| l.name == name)
                .map(|l| l.paths.clone())
        } else {
            g.suites
                .iter()
                .find(|c| c.name == name)
                .map(|c| c.paths.clone())
        };
        found.unwrap_or_else(|| panic!("{reg} records no {kind} {name}"))
    }

    /// Checks the paths a registry records for each test, by its kind and
    /// name, as `<kind> <name>`. Go: step8_test.go's wantPaths.
    pub fn want_paths(&mut self, reg: &str, want: &[(&str, Vec<registry::Path>)]) {
        let mut want = want.to_vec();
        want.sort_by(|a, b| a.0.cmp(b.0));
        for (test, paths) in want {
            let (kind, name) = test.split_once(' ').unwrap_or((test, ""));
            let got = self.test_paths(reg, kind, name);
            if got != paths {
                self.error(format!(
                    "{reg} records the paths of the {test} as {got:?}, want {paths:?}"
                ));
            }
        }
    }

    /// The names of an archive's sections, merged with the files of its
    /// directory in the harness directories, that start with `prefix`. Go:
    /// step10_test.go's under.
    pub fn under(&self, rel: &str, prefix: &str) -> Vec<String> {
        self.merged(rel)
            .sections
            .into_iter()
            .filter(|sec| sec.name.starts_with(prefix))
            .map(|sec| sec.name)
            .collect()
    }

    /// Compares the test's steps with its transcript, Go's, and fails the
    /// test on any difference, or on any error it noted. The transcript is
    /// named from the test, and is read with the rewrite table applied.
    /// Where [`REPLAYED_ENV`] names a directory, the comparison is recorded
    /// there. Go: done, which rewrites the transcript when asked.
    pub fn done(mut self) {
        let name = format!("{}.txt", self.test.replace('/', "-"));
        let rel = format!("testdata/transcripts/{name}");
        let raw = std::fs::read_to_string(crate::go_tree().join(&rel))
            .unwrap_or_else(|e| panic!("{rel}: {e}"));
        let mut fired = vec![0; RULES.len()];
        let want = transcript::read(&rel, &raw, RULES, &mut fired)
            .unwrap_or_else(|e| panic!("{rel}: {e}"));
        if let Some(dir) = std::env::var_os(REPLAYED_ENV).filter(|d| !d.is_empty()) {
            let record = Path::new(&dir).join(&name);
            std::fs::write(&record, "")
                .unwrap_or_else(|e| panic!("recording {}: {e}", record.display()));
        }
        let diffs = compare_steps(&want.steps, &self.steps);
        if !diffs.is_empty() {
            self.errors.push(format!(
                "the run differs from {rel}:\n\n{}",
                diffs.join("\n\n")
            ));
        }
        self.finish();
    }

    /// Fails the test on any error it noted, comparing no transcript: for
    /// a test that has none, or a sandbox whose steps no transcript holds.
    pub fn finish(mut self) {
        self.reported = true;
        if !self.errors.is_empty() {
            panic!("{}: {}", self.test, self.errors.join("\n\n"));
        }
    }
}

impl Drop for Sandbox {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.base);
        if !self.reported && !self.errors.is_empty() && !std::thread::panicking() {
            panic!("{}: {}", self.test, self.errors.join("\n\n"));
        }
    }
}

/// Runs `cmd` with its stdout and stderr on one pipe, and returns how it
/// ended and what it wrote, the two streams' writes in the order it made
/// them. Go: exec.Cmd's CombinedOutput.
fn combined_output(mut cmd: Command) -> std::io::Result<(ExitStatus, Vec<u8>)> {
    let (mut reader, writer) = std::io::pipe()?;
    let mut child = cmd.stdout(writer.try_clone()?).stderr(writer).spawn()?;
    // The command keeps its copies of the pipe's writing end until it is
    // dropped, and the read ends only once every copy is closed.
    drop(cmd);
    let mut out = Vec::new();
    reader.read_to_end(&mut out)?;
    Ok((child.wait()?, out))
}

/// Where [`Sandbox::link`] moves `rel`: shared/<name>.d, where no run
/// reads it.
fn moved(rel: &str) -> String {
    format!("shared/{}.d", jenny::fs::base(rel))
}

/// Whether a section is a case's outcome: `out/<test>/<lang>/outcome`, under
/// an input's prefix. Go: step6_test.go's isOutcome.
pub fn is_outcome(section: &str) -> bool {
    archive::parse_member(section)
        .is_ok_and(|m| m.top() == archive::OUT && m.path() == archive::OUTCOME_FILE)
}

/// Removes the sections whose names start with `prefix`. Go:
/// step7_test.go's drop.
pub fn drop_sections(prefix: &str) -> impl FnOnce(&mut Archive) + '_ {
    move |a| a.sections.retain(|s| !s.name.starts_with(prefix))
}

/// Sets a section, adding it at the end when the archive lacks it. Go:
/// step7_test.go's set.
pub fn set<'a>(name: &'a str, data: &'a str) -> impl FnOnce(&mut Archive) + 'a {
    move |a| {
        if let Some(s) = a.sections.iter_mut().find(|s| s.name == name) {
            s.data = data.as_bytes().to_vec();
            return;
        }
        a.sections.push(Section {
            name: name.to_owned(),
            data: data.as_bytes().to_vec(),
        });
    }
}

/// Adds a section before the first whose name starts with `before`. Go:
/// step7_test.go's insert.
pub fn insert<'a>(name: &'a str, data: &'a str, before: &'a str) -> impl FnOnce(&mut Archive) + 'a {
    move |a| {
        let s = Section {
            name: name.to_owned(),
            data: data.as_bytes().to_vec(),
        };
        match a.sections.iter().position(|s| s.name.starts_with(before)) {
            Some(i) => a.sections.insert(i, s),
            None => a.sections.push(s),
        }
    }
}

/// Moves the section `name` before the first whose name starts with
/// `before`. Go: step10_test.go's move.
pub fn r#move<'a>(name: &'a str, before: &'a str) -> impl FnOnce(&mut Archive) + 'a {
    move |a| {
        let i = a
            .sections
            .iter()
            .position(|s| s.name == name)
            .unwrap_or_else(|| panic!("the archive has no section {name}"));
        let sec = a.sections.remove(i);
        // Go's insert of the section's name and data, which keeps its
        // bytes.
        match a.sections.iter().position(|s| s.name.starts_with(before)) {
            Some(j) => a.sections.insert(j, sec),
            None => a.sections.push(sec),
        }
    }
}

/// The hypercase command's binary, built once per test process from the
/// workspace's hypercase-cli crate, in the target directory and the
/// profile this test's binary was built in: `<target>/<profile>/hypercase`.
/// The target directory is the one of the test binary's directories that
/// cargo marks with CACHEDIR.TAG, and the profile's directory is in it.
/// Go: strip_test.go's hypercaseBinary, which builds ./cmd/hypercase once.
fn hypercase_bin() -> &'static Path {
    static BIN: OnceLock<Result<PathBuf, String>> = OnceLock::new();
    let bin = BIN.get_or_init(|| {
        let exe = std::env::current_exe().map_err(|e| format!("the test's binary: {e}"))?;
        let (dir, target) = exe
            .ancestors()
            .skip(1)
            .filter_map(|d| Some((d, d.parent()?)))
            .find(|(_, t)| t.join("CACHEDIR.TAG").is_file())
            .ok_or_else(|| {
                format!(
                    "{} is in no target directory: none of its directories holds CACHEDIR.TAG",
                    exe.display()
                )
            })?;
        let profile = match dir.file_name().and_then(|n| n.to_str()) {
            Some("debug") => "dev",
            Some(p) => p,
            None => return Err(format!("{} names no profile", dir.display())),
        };
        let out = Command::new(env!("CARGO"))
            .args([
                "build",
                "-q",
                "-p",
                "hypercase-cli",
                "--bin",
                "hypercase",
                "--profile",
                profile,
                "--target-dir",
            ])
            .arg(target)
            .current_dir(env!("CARGO_MANIFEST_DIR"))
            .stdin(Stdio::null())
            .output()
            .map_err(|e| format!("cargo build -p hypercase-cli: {e}"))?;
        if !out.status.success() {
            return Err(format!(
                "cargo build -p hypercase-cli: {}\n{}",
                out.status,
                String::from_utf8_lossy(&out.stderr)
            ));
        }
        Ok(dir.join("hypercase"))
    });
    match bin {
        Ok(bin) => bin,
        Err(e) => panic!("{e}"),
    }
}

/// A run's records and output, for a failure's message. Go: shown.
pub fn show(r: &Run) -> String {
    let mut s = format!(
        "messages: {:#?}\nresults: {:?}\nrefusal: {:?}\nexit {}",
        r.records.messages,
        r.records
            .results
            .iter()
            .map(|n| format!("{} {}", n.status.as_str(), n.path.join("/")))
            .collect::<Vec<_>>(),
        r.records.refusal,
        r.code
    );
    let lines: Vec<&str> = r.output.lines().collect();
    if lines.len() > 60 {
        s.push_str(&format!(
            "\noutput, its last 60 lines:\n{}",
            lines[lines.len() - 60..].join("\n")
        ));
    } else {
        s.push_str(&format!("\noutput:\n{}", r.output));
    }
    s
}

/// How the steps `got` differ from Go's, `want`: each difference a
/// paragraph, up to the first step whose kind differs, after which the
/// steps no longer line up.
pub fn compare_steps(want: &[GoStep], got: &[Step]) -> Vec<String> {
    let mut diffs = Vec::new();
    for i in 0..want.len().max(got.len()) {
        let at = format!("step {} of {} wanted, {} got", i + 1, want.len(), got.len());
        let (w, g) = match (want.get(i), got.get(i)) {
            (Some(w), Some(g)) => (w, g),
            (w, g) => {
                diffs.push(format!(
                    "{at}:\n  want {}\n  got  {}",
                    w.map_or_else(|| "none".to_owned(), go_summary),
                    g.map_or_else(|| "none".to_owned(), summary)
                ));
                break;
            }
        };
        match (w, g) {
            (GoStep::Run(w), Step::Run(g)) => {
                let mut d = compare_run(w, g);
                if !d.is_empty() {
                    d.insert(
                        0,
                        format!("{at}, {}, differs:", summary(&Step::Run(g.clone()))),
                    );
                    d.push(format!("the Rust run's output:\n{}", tail(&g.output)));
                    diffs.push(d.join("\n"));
                }
            }
            (
                GoStep::Command { line, output, exit },
                Step::Command {
                    line: gl,
                    output: go,
                    ok,
                },
            ) => {
                if line != gl || output != go || (*exit == 0) != *ok {
                    diffs.push(format!(
                        "{at}: the command differs:\n  want {line:?} exit {exit}\n{output}\n  got  {gl:?} ok {ok}\n{go}"
                    ));
                }
            }
            (GoStep::Edit { path, why }, Step::Edit { path: p, why: y })
            | (GoStep::Remove { path, why }, Step::Remove { path: p, why: y }) => {
                if path != p || why != y {
                    diffs.push(format!(
                        "{at} differs:\n  want {}\n  got  {}",
                        go_summary(w),
                        summary(g)
                    ));
                }
            }
            (GoStep::Cat { path, text }, Step::Cat { path: p, text: t }) => {
                if path != p || text != t {
                    diffs.push(format!(
                        "{at}: cat {path} differs (-want +got):\n{}",
                        diff::lines(text.as_bytes(), t.as_bytes())
                    ));
                }
            }
            (GoStep::Note { text }, Step::Note { text: t }) => {
                if text != t {
                    diffs.push(format!(
                        "{at}: the note differs:\n  want {text:?}\n  got  {t:?}"
                    ));
                }
            }
            _ => {
                diffs.push(format!(
                    "{at}, of another kind:\n  want {}\n  got  {}",
                    go_summary(w),
                    summary(g)
                ));
                break;
            }
        }
    }
    diffs
}

/// How a Rust run differs from Go's: how each was run, and what each did.
fn compare_run(want: &GoRun, got: &Run) -> Vec<String> {
    let mut d = Vec::new();
    let pkg = (!got.pkg.is_empty() && got.pkg != ".").then(|| got.pkg.clone());
    if want.pkg != pkg {
        d.push(format!("  the package: want {:?}, got {:?}", want.pkg, pkg));
    }
    if want.registration != got.registration {
        d.push(format!(
            "  the registration: want {}, got {}",
            want.registration, got.registration
        ));
    }
    if want.env != got.env {
        d.push(format!("  the env: want {:?}, got {:?}", want.env, got.env));
    }
    match rewrite::selection(&want.args) {
        Ok(args) if args == got.args => {}
        Ok(args) => d.push(format!(
            "  the arguments: Go's {:?} select as {:?}, and the run's are {:?}",
            want.args, args, got.args
        )),
        Err(e) => d.push(format!("  the arguments: {e}")),
    }
    if (want.exit == 0) != got.ok() {
        d.push(format!(
            "  Go's run exits {}, and the Rust run {}",
            want.exit, got.code
        ));
    }
    // Go's output of a run whose tests ran at once is by test, and so is
    // what the Rust run's is compared with.
    let by_test;
    let records = match want.records.messages {
        Messages::InOrder(_) => &got.records,
        Messages::ByTest(_) => {
            by_test = RunRecords::from_stream_by_test(&got.stream)
                .unwrap_or_else(|e| panic!("the child's records: {e}"));
            &by_test
        }
    };
    for p in crate::records::compare(&want.records, records) {
        d.push(format!("  {}", p.replace('\n', "\n  ")));
    }
    d
}

fn tail(output: &str) -> String {
    let lines: Vec<&str> = output.lines().collect();
    lines[lines.len().saturating_sub(40)..].join("\n")
}

fn go_summary(s: &GoStep) -> String {
    match s {
        GoStep::Run(r) => format!(
            "run {} {:?} {:?} {:?}",
            r.registration, r.pkg, r.env, r.args
        ),
        GoStep::Command { line, .. } => format!("$ {line}"),
        GoStep::Edit { path, why } => format!("edit {path}  # {why}"),
        GoStep::Remove { path, why } => format!("rm {path}  # {why}"),
        GoStep::Cat { path, .. } => format!("cat {path}"),
        GoStep::Note { text } => format!("# {text}"),
    }
}

fn summary(s: &Step) -> String {
    match s {
        Step::Run(r) => format!(
            "run {} {:?} {:?} {:?}",
            r.registration, r.pkg, r.env, r.args
        ),
        Step::Command { line, .. } => format!("$ {line}"),
        Step::Edit { path, why } => format!("edit {path}  # {why}"),
        Step::Remove { path, why } => format!("rm {path}  # {why}"),
        Step::Cat { path, .. } => format!("cat {path}"),
        Step::Note { text } => format!("# {text}"),
    }
}

fn mkdir_all(p: &Path) {
    std::fs::create_dir_all(p).unwrap_or_else(|e| panic!("making {}: {e}", p.display()));
}

fn utf8(p: &Path) -> &str {
    p.to_str().expect("a UTF-8 path")
}

/// The slash paths of the files under `dir`, below `prefix`, sorted. The
/// directory whose path, so given, is `skip` is left out, with every file
/// in it.
fn walk(dir: &Path, prefix: &str, skip: Option<&str>, out: &mut Vec<String>) {
    let mut entries: Vec<_> = std::fs::read_dir(dir)
        .unwrap_or_else(|e| panic!("{}: {e}", dir.display()))
        .map(|e| e.expect("a directory entry"))
        .collect();
    entries.sort_by_key(|e| e.file_name());
    for e in entries {
        let name = e.file_name().into_string().expect("a UTF-8 name");
        let rel = if prefix.is_empty() {
            name
        } else {
            format!("{prefix}/{name}")
        };
        let ty = e.file_type().expect("a file type");
        if ty.is_dir() {
            if skip != Some(rel.as_str()) {
                walk(&e.path(), &rel, skip, out);
            }
        } else {
            out.push(rel);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A command's writes to stdout and stderr come in the order it made
    /// them, as Go's CombinedOutput gives them: one pipe takes both.
    #[test]
    fn combined_output_keeps_the_order_of_writes() {
        let mut cmd = Command::new("sh");
        cmd.args(["-c", "echo one; echo two >&2; echo three"]);
        let (status, out) = combined_output(cmd).unwrap();
        assert!(status.success(), "{status}");
        assert_eq!(String::from_utf8_lossy(&out), "one\ntwo\nthree\n");
    }

    /// A snapshot is of the sandbox's work tree, so what git writes in the
    /// sandbox's .git, as the lock its background maintenance makes after
    /// a commit, changes none. Go: TestSnapshotLeavesOutGit.
    #[test]
    fn snapshot_leaves_out_git() {
        let mut s = Sandbox::new("", "TestSnapshotLeavesOutGit", "");
        s.write("a.txt", b"a\n", "a file of the work tree");
        let before = s.snapshot();
        let got = before.get("a.txt").map(|d| String::from_utf8_lossy(d));
        if got.as_deref() != Some("a\n") {
            s.error(format!(
                "the snapshot has a.txt as {got:?}, want {:?}",
                "a\n"
            ));
        }
        s.write(
            ".git/objects/maintenance.lock",
            b"",
            "the lock git's maintenance makes, as after a commit",
        );
        s.unchanged(&before);
        s.finish();
    }
}
