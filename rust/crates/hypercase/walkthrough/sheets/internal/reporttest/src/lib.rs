// Ported from github.com/sdboyer/hypercase/walkthrough/sheets/internal/reporttest/reporttest.go (95db1046).
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

//! Runs hypercase report over a change to a corpus root of the sheets toy,
//! as a person does on a branch, for the steps whose report tests show the
//! report's goldens. It also runs a corpus root's tests on a change they
//! fail on, for the steps that show what a failing run reports.
//!
//! Three things differ from Go's package:
//!
//! - The toy is a Cargo workspace, where Go's is a module, so a scratch
//!   copy of the toy builds with a manifest of its own, a Cargo.toml that
//!   names the crates outside the toy by absolute paths, where Go's builds
//!   with a go.mod outside the copy, which -modfile names. The commits
//!   contain that manifest, so their hashes differ from run to run, and
//!   [`Step::report`] names each commit the report names by its order of
//!   appearance.
//! - [`Step::fails`] reads the messages of a failing run from the record
//!   stream, hypercase's own structured output of a run, where Go's reads
//!   go test's output.
//! - A directory to keep the scratch repository in is named by the
//!   environment variable [`KEEP`], where Go's is a flag of the test binary,
//!   which Rust's test harness has no place for.

use std::collections::HashSet;
use std::ffi::OsString;
use std::process::{Command, Output};
use std::sync::atomic::{AtomicUsize, Ordering};

use hypercase::archive;
use hypercase::internal::osfs;
use hypercase::internal::subtree;
use hypercase::records::{self, Record, Status};
use jenny::fs::{FileMode, Step as Walk, dir, is_abs, join};
use jenny::quote::quote_bytes;

/// A corpus root of the toy, and the change its report test reports on.
#[derive(Clone, Debug, Default)]
pub struct Step {
    /// The corpus root, by slash path from the workspace root. The test
    /// runs in it.
    pub dir: &'static str,
    /// The project's update variable.
    pub update_var: String,
    /// What the report reads, as pathspecs from the workspace root:
    /// everything the scratch commits contain, but for Cargo.toml, which
    /// every commit contains.
    pub read: &'static [&'static str],
    /// The packages whose update writes the corpus root, by name. Updates
    /// of them write it all. Go: Packages, a go test pattern.
    pub packages: &'static [&'static str],
    /// The corpus test target each of the packages has, which each run of
    /// them runs and no other. Go: the -run=^TestCorpus$ of each go test.
    pub test: &'static str,
    /// How many updates of the packages write the corpus root, one when it
    /// is 0. The update runs the packages one after another, so a corpus
    /// check or a hypothesis that reads a later package's hypercases can read
    /// them before that package writes them, and its findings take a
    /// second update to settle.
    pub updates: usize,
    /// If set, changes the scratch workspace before main's update.
    pub prepare: Option<fn(&str)>,
    /// The branch's change.
    pub change: Vec<Edit>,
    /// The directory Cargo gives the test's package for its tests' temp
    /// files, `env!("CARGO_TARGET_TMPDIR")`. The cargo commands the test
    /// runs build in a target directory of their own there, so that they
    /// don't wait on the build that runs the test, and what they build from
    /// paths that stay the same, hypercase's crates and the ones they
    /// depend on, is built once. Go's go commands share go's build cache.
    pub target_tmpdir: &'static str,
}

/// The environment variable that names a directory for [`Step::report`]
/// to make its scratch repository in, and to leave there when the test
/// ends, for a tool that reads the two revisions after it. Go: the flag
/// -reporttest.keep.
///
/// The path is absolute, and names a directory that doesn't exist, in one
/// that does, so that one report keeps its repository there, and a second
/// fails.
pub const KEEP: &str = "REPORTTEST_KEEP";

/// One change to a file of the scratch workspace, by slash path from its
/// root: the file, or a directory and everything below it, deleted where
/// `delete` says so, the file renamed to `to`, or else `old` replaced by
/// `new`, once. A path may be a member of a packed file in a harness
/// directory, by its location, as [`subtree::split_member`] splits it,
/// which is deleted, or has `old` replaced, as a file is.
#[derive(Clone, Debug, Default)]
pub struct Edit {
    pub path: &'static str,
    pub delete: bool,
    pub to: &'static str,
    pub old: String,
    pub new: String,
}

impl Step {
    /// Runs the report. In a scratch repository, it runs the step's
    /// updates on the toy as it is on main and commits it, makes the change
    /// on the branch change, runs the updates there, commits again, and
    /// reports from the merge base to HEAD, in the corpus root. The ranked
    /// changes, as plain text, are testdata/report.txt, and the page is
    /// testdata/report.html. The update rewrites both. The scratch
    /// repository is a temp dir, or the one [`KEEP`] names, which the test
    /// leaves behind.
    ///
    /// The scratch repository's commits contain what the report reads, and
    /// nothing else: Cargo.toml, which places the workspace root, and the
    /// step's `read`. The Rust source the update builds, and the Cargo.lock
    /// beside Cargo.toml, are in its working tree, out of the commits, so
    /// what the report shows moves only when what it reads does. The
    /// scratch Cargo.toml names the crates outside the toy by absolute
    /// paths, which differ from run to run, and so do the commits: the
    /// report's text names each commit by the order in which the report
    /// first shows it, its hash as `[commit N]` and the report's short form
    /// of it as `[commit N, short]`.
    ///
    /// The toy is copied from this workspace's working tree, which, in the
    /// workspace's update, another package's tests can be writing while the
    /// test copies it. Each file is copied as it was before such a write or
    /// after it, and the updates before each commit rewrite what the toy's
    /// code writes, so each revision contains what the code writes for it
    /// either way.
    pub fn report(&self) {
        let update = self.updating();
        let hypercase = self.build_hypercase();
        let mut temp = None;
        let repo = scratch_repo(&osfs::getenv(KEEP), || {
            temp.insert(TempDir::new()).path().to_owned()
        })
        .unwrap_or_else(|err| panic!("{err}"));
        self.scratch(&repo);
        if let Some(prepare) = self.prepare {
            prepare(&repo);
        }
        self.run_update(&repo);
        self.commit_in(&repo, "main");

        git(&repo, &["switch", "-q", "-c", "change"]);
        for e in &self.change {
            e.apply(&repo);
        }
        self.run_update(&repo);
        self.commit_in(&repo, "change");

        let base = git(&repo, &["merge-base", "main", "HEAD"])
            .trim()
            .to_owned();
        let commits: Vec<String> = git(&repo, &["rev-list", "--all"])
            .lines()
            .map(str::to_owned)
            .collect();
        let dir = join(&[&repo, self.dir]);
        let mut errs = Vec::new();
        let text = report(
            &mut errs,
            &hypercase,
            &dir,
            &["--format", "text", &base, "HEAD"],
        );
        self.golden(
            &mut errs,
            update,
            "testdata/report.txt",
            &normalize_commits(&text, &commits),
        );
        let page = report(&mut errs, &hypercase, &dir, &[&base, "HEAD"]);
        self.golden(
            &mut errs,
            update,
            "testdata/report.html",
            &normalize_commits(&page, &commits),
        );
        assert!(errs.is_empty(), "{}", errs.join("\n"));
    }

    /// Records what the corpus root's tests report when a change makes
    /// them fail. It copies the toy into a scratch directory and brings the
    /// copy's outputs up to date with the step's updates. It then applies
    /// the change and runs the step's packages twice: first as a normal
    /// run, then as an update. Both runs must fail. The messages each run
    /// logged, as [`notes`] returns them, are compared with a golden file:
    /// `run` for the normal run, and `update` for the update, both by path
    /// from the corpus root. The workspace's own update rewrites both
    /// goldens.
    pub fn fails(&self, run: &str, update: &str, change: &[Edit]) {
        let updating = self.updating();
        let tmp = TempDir::new();
        let repo = tmp.path();
        self.scratch(repo);
        self.run_update(repo);
        for e in change {
            e.apply(repo);
        }
        let streams = TempDir::new();
        let mut errs = Vec::new();
        for (what, name, update) in [("the normal run", run, false), ("the update", update, true)] {
            let stream = join(&[streams.path(), if update { "update" } else { "run" }]);
            let mut args = self.test_args();
            args.push("--no-fail-fast");
            let out = self.cargo(repo, &args, update, Some(&stream));
            // A run whose build fails writes no records.
            let data = osfs::read_file(&stream).unwrap_or_default();
            let data = String::from_utf8(data).expect("the records are UTF-8");
            let got = notes(&data).unwrap_or_else(|err| panic!("the records of {what}: {err}"));
            if out.status.success() || got.is_empty() {
                panic!(
                    "{what} on the change: {}, and it reports {} bytes of notes; want one that fails, and reports why\n{}{}",
                    out.status,
                    got.len(),
                    String::from_utf8_lossy(&out.stdout),
                    String::from_utf8_lossy(&out.stderr)
                );
            }
            if updating {
                osfs::write_file(name, &got, FileMode(0o644)).unwrap_or_else(|err| panic!("{err}"));
                continue;
            }
            let want = osfs::read_file(name).unwrap_or_else(|err| {
                panic!(
                    "{err}\nRun {}=1 {UPDATE_RUN} in {TOY} to write it, and read it.",
                    self.update_var
                )
            });
            if got != want {
                let (n, g, w) = first_diff(&got, &want);
                errs.push(format!(
                    "{name} differs from what {what} reports, first at line {n}:\n\trun: {g}\n\tgolden: {w}\nIf the change is intended, run {}=1 {UPDATE_RUN} in {TOY} and read the diff.",
                    self.update_var
                ));
            }
        }
        assert!(errs.is_empty(), "{}", errs.join("\n"));
    }

    /// Writes each file named, by slash path, in a new scratch repository,
    /// commits what the report reads, and fails unless the commit contains
    /// exactly the files listed in `want`, one per line, in git's order. Go:
    /// Commit, beside commit.
    pub fn commit(&self, files: &[&str], want: &str) {
        let tmp = TempDir::new();
        let repo = tmp.path();
        git(repo, GIT_INIT);
        for name in files {
            write_file(&join(&[repo, name]), format!("{name}\n").as_bytes())
                .unwrap_or_else(|err| panic!("{err}"));
        }
        self.commit_in(repo, "main");
        let got = git(repo, &["ls-tree", "-r", "--name-only", "HEAD"]);
        assert!(got == want, "the commit contains:\n{got}\nwant:\n{want}");
    }

    /// Reports whether the test runs in the project's update.
    fn updating(&self) -> bool {
        let var = &self.update_var;
        match osfs::getenv(var).as_str() {
            "" => false,
            "1" => true,
            v => panic!(
                "{var} is set to {}; set it to 1 to run an update, or unset it",
                quote_bytes(v.as_bytes())
            ),
        }
    }

    /// Compares `got` with the file at `name`, by path from the corpus
    /// root, or writes it there in an update. A difference is added to
    /// `errs`.
    fn golden(&self, errs: &mut Vec<String>, update: bool, name: &str, got: &[u8]) {
        if update {
            osfs::write_file(name, got, FileMode(0o644)).unwrap_or_else(|err| panic!("{err}"));
            return;
        }
        let var = &self.update_var;
        let want = osfs::read_file(name).unwrap_or_else(|err| {
            panic!("{err}\nRun {var}=1 {UPDATE_RUN} in {TOY} to write it, and read it.")
        });
        if got != want.as_slice() {
            let (n, g, w) = first_diff(got, &want);
            errs.push(format!(
                "{name} differs from the report, first at line {n}:\n\treport: {g}\n\tgolden: {w}\nIf the change is intended, run {var}=1 {UPDATE_RUN} in {TOY} and read the diff."
            ));
        }
    }

    /// The arguments of each cargo test of the step's packages: their
    /// corpus test target, offline, as Go's go commands run with
    /// GOPROXY=off, so that a crate missing from Cargo's cache fails the
    /// build.
    fn test_args(&self) -> Vec<&str> {
        let mut args = vec!["test", "--offline"];
        for p in self.packages {
            args.extend(["-p", p]);
        }
        args.extend(["--test", self.test]);
        args
    }

    /// Runs cargo in `dir` with `args`, in the environment
    /// [`Step::cargo_env`] gives. Its cargo is the one that runs this test,
    /// which Cargo names by CARGO, or else the cargo on PATH.
    fn cargo(&self, dir: &str, args: &[&str], update: bool, stream: Option<&str>) -> Output {
        let cargo = std::env::var_os("CARGO").unwrap_or_else(|| "cargo".into());
        Command::new(cargo)
            .args(args)
            .current_dir(dir)
            .env_clear()
            .envs(self.cargo_env(update, stream))
            .output()
            .unwrap_or_else(|err| panic!("cargo {}: {err}", args.join(" ")))
    }

    /// The environment of each cargo command the test runs: this process's,
    /// without PWD, CARGO_TARGET_DIR, the update variable and the variable
    /// that names a record stream, with the target directory of the test's
    /// own, the update variable set to 1 in an update, and the record
    /// stream `stream` names, if any. Go: goEnv, whose go commands leave out
    /// GOFLAGS too, and set GOWORK, GOPROXY and GOTOOLCHAIN, which Cargo
    /// has no counterpart of.
    fn cargo_env(&self, update: bool, stream: Option<&str>) -> Vec<(OsString, OsString)> {
        let var = self.update_var.as_str();
        let mut env: Vec<(OsString, OsString)> = std::env::vars_os()
            .filter(|(k, _)| k != "PWD" && k != "CARGO_TARGET_DIR" && k != records::ENV && k != var)
            .collect();
        env.push(("CARGO_TARGET_DIR".into(), self.target_dir().into()));
        if update {
            env.push((var.into(), "1".into()));
        }
        if let Some(stream) = stream {
            env.push((records::ENV.into(), stream.into()));
        }
        env
    }

    /// The target directory of the cargo commands the test runs.
    fn target_dir(&self) -> String {
        join(&[self.target_tmpdir, "report-scratch"])
    }

    /// Builds the hypercase command, and returns its path. It builds in the
    /// workspace of hypercase's crates, whose Cargo.lock lists what the
    /// command needs, where the toy's lists what the toy needs.
    fn build_hypercase(&self) -> String {
        let args = [
            "build",
            "-q",
            "--offline",
            "-p",
            "hypercase-cli",
            "--bin",
            "hypercase",
        ];
        let out = self.cargo(&self.hypercase_workspace(), &args, false, None);
        assert!(
            out.status.success(),
            "building hypercase: {}\n{}{}",
            out.status,
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        );
        join(&[
            &self.target_dir(),
            "debug",
            &format!("hypercase{}", std::env::consts::EXE_SUFFIX),
        ])
    }

    /// The directory of the toy's workspace, which the test, run in the
    /// corpus root, finds by going up from it. Go: moduleRoot.
    fn toy(&self) -> String {
        let up = "../".repeat(jenny::fs::clean(self.dir).matches('/').count() + 1);
        osfs::abs(&up).unwrap_or_else(|err| panic!("{err}"))
    }

    /// The workspace root of hypercase's crates, the repository's root,
    /// where [`Step::build_hypercase`] builds the command. Go:
    /// hypercaseRoot, hypercase's own module, which the toy's go.mod
    /// replaces hypercase by.
    fn hypercase_workspace(&self) -> String {
        join(&[&self.toy(), "..", "..", "..", "..", ".."])
    }

    /// Copies the toy into `repo`, a new git repository on the branch main:
    /// the sheet crate, this crate, which the corpus root's report test
    /// depends on, and the corpus root, with the toy's manifest, which
    /// [`scratch_manifest`] rewrites, and its Cargo.lock beside it. For a
    /// step of the tutorial, it also copies the tutorial crate, which the
    /// step's packages depend on: the tutorial directory but its steps'
    /// directories, of which the corpus root is the one copied. The crate
    /// is a member of the scratch workspace as a path dependency in its
    /// directory. Go: scratch, whose copy builds with a go.mod and go.sum
    /// outside the repository, which Cargo has no counterpart of.
    fn scratch(&self, repo: &str) {
        let toy = self.toy();
        let dirs = ["sheet", "internal/reporttest", self.dir];
        for d in dirs {
            copy_dir(&join(&[&toy, d]), &join(&[repo, d]));
        }
        if self.dir.starts_with("tutorial/") {
            copy_tutorial(&toy, repo).unwrap_or_else(|err| panic!("{err}"));
        }
        let manifest =
            osfs::read_file(&join(&[&toy, "Cargo.toml"])).unwrap_or_else(|err| panic!("{err}"));
        let manifest = String::from_utf8(manifest).expect("the toy's Cargo.toml is UTF-8");
        let manifest =
            scratch_manifest(&manifest, &toy, &dirs).unwrap_or_else(|err| panic!("{err}"));
        write_file(&join(&[repo, "Cargo.toml"]), manifest.as_bytes())
            .unwrap_or_else(|err| panic!("{err}"));
        copy_file(&join(&[&toy, "Cargo.lock"]), &join(&[repo, "Cargo.lock"]));
        git(repo, GIT_INIT);
    }

    /// Commits what the report reads, as it is in the working tree. Go:
    /// commit, beside Commit.
    fn commit_in(&self, repo: &str, msg: &str) {
        let mut add = vec!["add", "-A", "--", "Cargo.toml"];
        add.extend(self.read);
        git(repo, &add);
        git(repo, &["commit", "-q", "-m", msg]);
    }

    /// Runs the step's updates of its packages in the scratch workspace, at
    /// least one, then their normal run, which fails unless the updates
    /// wrote everything. Go's runs build with -trimpath, which keeps the
    /// scratch module's directory out of the build cache's keys; Cargo
    /// builds the scratch packages again in each run, and what they depend
    /// on once, in the target directory of [`Step::cargo_env`].
    fn run_update(&self, repo: &str) {
        let args = self.test_args();
        let check = |out: Output, what: &str| {
            assert!(
                out.status.success(),
                "{what}: {}\n{}{}",
                out.status,
                String::from_utf8_lossy(&out.stdout),
                String::from_utf8_lossy(&out.stderr)
            );
        };
        for _ in 0..self.updates.max(1) {
            check(self.cargo(repo, &args, true, None), "the update");
        }
        check(
            self.cargo(repo, &args, false, None),
            "the normal run after the update",
        );
    }
}

/// The toy's directory, by path from the repository's root, the workspace
/// root of hypercase's crates. The toy's update runs in it.
const TOY: &str = "rust/crates/hypercase/walkthrough/sheets";

/// The update of the whole toy, which rewrites every golden the tests of
/// this crate compare. Go: go test -count=1 ./..., in walkthrough/sheets.
const UPDATE_RUN: &str = "cargo test";

/// The messages the tests of a run logged, from the record stream the run
/// wrote, as Go's notes gives them from what go test printed: each message
/// of a node that failed, in the order the run gave them, its first line as
/// it is, then its further lines, indented four spaces, but for an empty
/// one, which notes gives as an empty line. A message that ends with a
/// newline loses it, as go test prints it.
///
/// It leaves out the rest, as go test does: the messages of a node that
/// passed or skipped, and the nodes' results. The stream may be the records
/// of several processes, one after another, and a node is one process's:
/// each process's records end with the result of its run's root, or are a
/// refusal alone.
pub fn notes(stream: &str) -> Result<Vec<u8>, String> {
    let records = records::parse(stream)?;
    let mut b = Vec::new();
    let mut start = 0;
    for (i, r) in records.iter().enumerate() {
        let ends = match r {
            Record::Result { path, .. } => path.is_empty(),
            Record::Refusal { .. } => true,
            Record::Message { .. } => false,
        };
        if ends || i + 1 == records.len() {
            note_process(&records[start..=i], &mut b);
            start = i + 1;
        }
    }
    Ok(b)
}

/// Adds to `b` the notes of one process's records.
fn note_process(records: &[Record], b: &mut Vec<u8>) {
    let failed: HashSet<&[String]> = records
        .iter()
        .filter_map(|r| match r {
            Record::Result {
                path,
                status: Status::Fail,
            } => Some(path.as_slice()),
            _ => None,
        })
        .collect();
    for r in records {
        let Record::Message { path, text } = r else {
            continue;
        };
        if !failed.contains(path.as_slice()) {
            continue;
        }
        let text = text.strip_suffix('\n').unwrap_or(text);
        let mut lines = text.split('\n');
        b.extend_from_slice(lines.next().unwrap_or_default().as_bytes());
        b.push(b'\n');
        for line in lines {
            if !line.is_empty() {
                b.extend_from_slice(b"    ");
                b.extend_from_slice(line.as_bytes());
            }
            b.push(b'\n');
        }
    }
}

/// Writes `data` as the member of a packed file at `p`, a member's location
/// from the scratch workspace's root `repo`, as [`subtree::split_member`]
/// splits it, as a run before can leave a member. Go: WriteMember.
pub fn write_member(repo: &str, p: &str, data: &[u8]) {
    let (file, name) =
        subtree::split_member(p).unwrap_or_else(|| panic!("{p} is no member's location"));
    subtree::rewrite(&join(&[repo, file]), |m| {
        m.insert(name.to_owned(), data.to_vec());
    })
    .unwrap_or_else(|err| panic!("{err}"));
}

/// The directory a report makes its scratch repository in: `keep`, made
/// new, where it is set, or else a new directory `temp` returns.
fn scratch_repo(keep: &str, temp: impl FnOnce() -> String) -> Result<String, String> {
    if keep.is_empty() {
        return Ok(temp());
    }
    if !is_abs(keep) {
        return Err(format!("{KEEP} is {keep}, which is not an absolute path"));
    }
    osfs::mkdir(keep, FileMode(0o755)).map_err(|err| format!("{KEEP}: {err}"))?;
    Ok(keep.to_owned())
}

impl Edit {
    fn apply(&self, repo: &str) {
        if let Some((file, name)) = subtree::split_member(self.path).filter(|_| self.to.is_empty())
        {
            subtree::rewrite(&join(&[repo, file]), |m| match m.get(name) {
                None => panic!("{file} has no member {name}"),
                Some(_) if self.delete => {
                    m.remove(name);
                }
                Some(data) => {
                    let data = self.replaced(data);
                    m.insert(name.to_owned(), data);
                }
            })
            .unwrap_or_else(|err| panic!("{err}"));
            return;
        }
        let p = join(&[repo, self.path]);
        if self.delete {
            osfs::lstat(&p).unwrap_or_else(|err| panic!("{err}"));
            osfs::remove_all(&p).unwrap_or_else(|err| panic!("{err}"));
            return;
        }
        if !self.to.is_empty() {
            osfs::rename(&p, &join(&[repo, self.to])).unwrap_or_else(|err| panic!("{err}"));
            return;
        }
        let data = osfs::read_file(&p).unwrap_or_else(|err| panic!("{err}"));
        let data = self.replaced(&data);
        osfs::write_file(&p, &data, FileMode(0o644)).unwrap_or_else(|err| panic!("{err}"));
    }

    /// `data` with `old` replaced by `new`, which fails unless `data`
    /// contains `old` once.
    fn replaced(&self, data: &[u8]) -> Vec<u8> {
        let old = self.old.as_bytes();
        let n = count(data, old);
        assert!(
            n == 1,
            "{} contains {} {n} times, and the change replaces it once",
            self.path,
            quote_bytes(old)
        );
        let at = find(data, old).expect("the text, counted once");
        [&data[..at], self.new.as_bytes(), &data[at + old.len()..]].concat()
    }
}

/// The index of the first instance of `sep` in `s`. Go: bytes.Index, for a
/// `sep` that isn't empty.
fn find(s: &[u8], sep: &[u8]) -> Option<usize> {
    s.windows(sep.len()).position(|w| w == sep)
}

/// The number of instances of `sep` in `s` that don't overlap, counted
/// from the left. Go: bytes.Count, for a `sep` that isn't empty.
fn count(s: &[u8], sep: &[u8]) -> usize {
    let mut n = 0;
    let mut rest = s;
    while let Some(i) = find(rest, sep) {
        n += 1;
        rest = &rest[i + sep.len()..];
    }
    n
}

/// The first line, counted from 1, at which `got` and `want` differ, and
/// that line of each, quoted, or `<end>` where one has no such line. Go:
/// firstDiff.
fn first_diff(got: &[u8], want: &[u8]) -> (usize, String, String) {
    let gl: Vec<&[u8]> = got.split_inclusive(|&b| b == b'\n').collect();
    let wl: Vec<&[u8]> = want.split_inclusive(|&b| b == b'\n').collect();
    let mut n = 0;
    while n < gl.len() && n < wl.len() && gl[n] == wl[n] {
        n += 1;
    }
    let line = |lines: &[&[u8]]| match lines.get(n) {
        Some(l) if !l.is_empty() => quote_bytes(l),
        _ => "<end>".to_owned(),
    };
    (n + 1, line(&gl), line(&wl))
}

/// The length of the short form of a commit's hash that the report shows.
const SHORT: usize = 12;

/// The report, with each of `commits` named by the order in which the
/// report first shows it, in full or in short: its hash as `[commit N]`,
/// and the short form of it as `[commit N, short]`. A commit the report
/// doesn't show takes no number. Go's report test has none of this: its
/// commits are the same from run to run.
fn normalize_commits(report: &[u8], commits: &[String]) -> Vec<u8> {
    let mut out = String::from_utf8(report.to_vec()).expect("the report is UTF-8");
    let mut shown: Vec<(usize, &str)> = commits
        .iter()
        .filter_map(|c| out.find(&c[..SHORT]).map(|i| (i, c.as_str())))
        .collect();
    shown.sort();
    for (n, (_, c)) in shown.iter().enumerate() {
        out = out.replace(c, &format!("[commit {}]", n + 1));
        out = out.replace(&c[..SHORT], &format!("[commit {}, short]", n + 1));
    }
    out.into_bytes()
}

/// The toy's manifest, `manifest`, as the scratch workspace's: its members
/// are the toy's members in the directories `dirs` the copy contains, and
/// each path out of the toy, relative to it, is the path it names from
/// `toy`, quoted, so that every character of `toy` is part of it. Go:
/// scratchModfile.
fn scratch_manifest(manifest: &str, toy: &str, dirs: &[&str]) -> Result<String, String> {
    const MEMBERS: &str = "members = [\n";
    let n = manifest.matches(MEMBERS).count();
    if n != 1 {
        return Err(format!(
            "Cargo.toml contains {} {n} times, and the copy rewrites it once",
            quote_bytes(MEMBERS.as_bytes())
        ));
    }
    let start = manifest.find(MEMBERS).expect("the members, counted once") + MEMBERS.len();
    let Some(len) = manifest[start..].find("]\n") else {
        return Err("Cargo.toml's members have no end".to_owned());
    };
    let mut members = String::new();
    for line in manifest[start..start + len].lines() {
        let Some(m) = line
            .trim()
            .strip_suffix(',')
            .and_then(|m| m.strip_prefix('"'))
            .and_then(|m| m.strip_suffix('"'))
        else {
            return Err(format!(
                "Cargo.toml's member line {} is no quoted path and a comma",
                quote_bytes(line.as_bytes())
            ));
        };
        if dirs
            .iter()
            .any(|d| m == *d || m.strip_prefix(d).is_some_and(|rest| rest.starts_with('/')))
        {
            members.push_str(&format!("    \"{m}\",\n"));
        }
    }
    let manifest = format!(
        "{}{members}{}",
        &manifest[..start],
        &manifest[start + len..]
    );

    const PATH: &str = "path = \"../";
    let mut out = String::new();
    let mut rewritten = 0;
    for line in manifest.split_inclusive('\n') {
        let Some(i) = line.find(PATH) else {
            out.push_str(line);
            continue;
        };
        let from = i + PATH.len() - "../".len();
        let Some(len) = line[from..].find('"') else {
            return Err(format!(
                "Cargo.toml's line {} has no end to its path",
                quote_bytes(line.as_bytes())
            ));
        };
        let abs = join(&[toy, &line[from..from + len]]);
        out.push_str(&line[..from - 1]);
        out.push_str(&toml_quote(&abs));
        out.push_str(&line[from + len + 1..]);
        rewritten += 1;
    }
    if rewritten == 0 {
        return Err("Cargo.toml has no path out of the toy, and the copy rewrites each".to_owned());
    }
    Ok(out)
}

/// `s` as a TOML basic string. Go: strconv.Quote, as go.mod reads a Go
/// string.
fn toml_quote(s: &str) -> String {
    let mut q = String::from("\"");
    for c in s.chars() {
        match c {
            '"' => q.push_str("\\\""),
            '\\' => q.push_str("\\\\"),
            c if c.is_control() => q.push_str(&format!("\\u{:04X}", c as u32)),
            c => q.push(c),
        }
    }
    q.push('"');
    q
}

/// Makes the scratch repository, on main, with its objects named by SHA-1
/// whatever git's default, so that a commit's hash has the same form
/// wherever the test runs.
const GIT_INIT: &[&str] = &["init", "-q", "-b", "main", "--object-format=sha1"];

/// Copies the files under `from` to the same paths under `to`. In the
/// workspace's update, another package's tests can be writing them, each
/// through a temp file that it renames over the file it replaces, so each
/// file is as it was before such a write or after it. A listed temp file
/// can be renamed away before it is read, and one copied is refused by the
/// scratch update's root check, so copy_dir skips temp files. It refuses
/// what is neither a directory nor a regular file, a symlink among them,
/// which the toy has none of.
fn copy_dir(from: &str, to: &str) {
    copy_tree(from, to).unwrap_or_else(|err| panic!("{err}"));
}

/// [`copy_dir`], returning the error it fails on. Go: copyTree.
fn copy_tree(from: &str, to: &str) -> Result<(), jenny::Error> {
    copy_tree_but(from, to, |_| false)
}

/// [`copy_tree`], but for each directory for which `skip`, given its slash
/// path relative to `from`, returns true, and what is under it.
fn copy_tree_but(from: &str, to: &str, skip: impl Fn(&str) -> bool) -> Result<(), jenny::Error> {
    osfs::walk_dir(from, &mut |p, d, err| {
        if let Some(err) = err {
            return Err(err);
        }
        let d = d.expect("an entry the walk read");
        if d.is_dir() && skip(&osfs::rel(from, p)?) {
            return Ok(Walk::SkipDir);
        }
        if d.is_dir() || archive::is_temp(d.name()) {
            return Ok(Walk::Continue);
        }
        if !d.type_bits().is_regular() {
            return Err(jenny::Error::new(format!(
                "{p} is not a regular file, and the copy refuses it"
            )));
        }
        let data = osfs::read_file(p)?;
        let rel = osfs::rel(from, p)?;
        write_file(&join(&[to, &rel]), &data)?;
        Ok(Walk::Continue)
    })
}

fn copy_file(from: &str, to: &str) {
    let data = osfs::read_file(from).unwrap_or_else(|err| panic!("{err}"));
    write_file(to, &data).unwrap_or_else(|err| panic!("{err}"));
}

/// Copies the tutorial crate of the toy at `toy` to the same path under
/// `repo`, as [`copy_tree`] copies, but for the steps' directories directly
/// under it, tutorial/step*, each a package of its own.
fn copy_tutorial(toy: &str, repo: &str) -> Result<(), jenny::Error> {
    copy_tree_but(
        &join(&[toy, "tutorial"]),
        &join(&[repo, "tutorial"]),
        |rel| !rel.contains('/') && rel.starts_with("step"),
    )
}

/// Writes `data` to the file at `name`, making its directory first.
fn write_file(name: &str, data: &[u8]) -> Result<(), jenny::Error> {
    osfs::mkdir_all(&dir(name), FileMode(0o755))?;
    osfs::write_file(name, data, FileMode(0o644))
}

/// The environment of each git command, the report's included: git's
/// configuration files switched off, the author, committer and dates fixed,
/// and messages in English, so that what the report writes is the same
/// wherever the test runs.
fn git_env() -> Vec<(&'static str, String)> {
    vec![
        ("PATH", osfs::getenv("PATH")),
        ("LC_ALL", "C".to_owned()),
        ("GIT_CEILING_DIRECTORIES", osfs::temp_dir()),
        ("GIT_CONFIG_GLOBAL", osfs::DEV_NULL.to_owned()),
        ("GIT_CONFIG_NOSYSTEM", "1".to_owned()),
        ("GIT_AUTHOR_NAME", "Sheets".to_owned()),
        ("GIT_AUTHOR_EMAIL", "sheets@example.com".to_owned()),
        ("GIT_AUTHOR_DATE", "2026-01-01T00:00:00Z".to_owned()),
        ("GIT_COMMITTER_NAME", "Sheets".to_owned()),
        ("GIT_COMMITTER_EMAIL", "sheets@example.com".to_owned()),
        ("GIT_COMMITTER_DATE", "2026-01-01T00:00:00Z".to_owned()),
    ]
}

fn git(dir: &str, args: &[&str]) -> String {
    let out = Command::new("git")
        .args(args)
        .current_dir(dir)
        .env_clear()
        .envs(git_env())
        .output()
        .unwrap_or_else(|err| panic!("git {}: {err}", args.join(" ")));
    assert!(
        out.status.success(),
        "git {}: {}\n{}",
        args.join(" "),
        out.status,
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8(out.stdout).expect("git writes UTF-8")
}

/// Runs hypercase report in `dir`, and returns what it writes on stdout. It
/// fails the test unless the command exits 0, and adds to `errs` what it
/// writes on stderr.
fn report(errs: &mut Vec<String>, hypercase: &str, dir: &str, args: &[&str]) -> Vec<u8> {
    let out = Command::new(hypercase)
        .arg("report")
        .args(args)
        .current_dir(dir)
        .env_clear()
        .envs(git_env())
        .output()
        .unwrap_or_else(|err| panic!("hypercase report {}: {err}", args.join(" ")));
    assert!(
        out.status.success(),
        "hypercase report {}: {}\n{}",
        args.join(" "),
        out.status,
        String::from_utf8_lossy(&out.stderr)
    );
    if !out.stderr.is_empty() {
        errs.push(format!(
            "hypercase report {} wrote to stderr:\n{}",
            args.join(" "),
            String::from_utf8_lossy(&out.stderr)
        ));
    }
    out.stdout
}

/// A new, empty directory under the temp dir, with symlinks in its path
/// resolved, which is removed when dropped. Go: t.TempDir.
struct TempDir(String);

impl TempDir {
    fn new() -> TempDir {
        static N: AtomicUsize = AtomicUsize::new(0);
        loop {
            let n = N.fetch_add(1, Ordering::Relaxed);
            let dir = std::env::temp_dir().join(format!("reporttest-{}-{n}", std::process::id()));
            match std::fs::create_dir(&dir) {
                Ok(()) => {
                    let dir = std::fs::canonicalize(&dir).expect("the temp dir, resolved");
                    return TempDir(dir.to_str().expect("a UTF-8 path").to_owned());
                }
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(e) => panic!("TempDir: {e}"),
            }
        }
    }

    fn path(&self) -> &str {
        &self.0
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[cfg(test)]
mod reporttest_test;
