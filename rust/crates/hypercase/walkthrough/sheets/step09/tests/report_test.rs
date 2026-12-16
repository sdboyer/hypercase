// Ported from github.com/sdboyer/hypercase/walkthrough/sheets/step09/report_test.go (38d7609).
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

// walkthrough/sheets/step09/tests/report_test.rs

use std::collections::BTreeMap;
use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering};

use hypercase::archive::{self, Section};
use hypercase::internal::osfs;
use jenny::fs::{FileMode, Step, dir, join};
use jenny::quote::{quote, quote_bytes};

/// Go: TestReport. Runs hypercase report over a change to this corpus
/// root, as a person does on a branch. In a scratch repository, it runs the
/// update on the toy as it is on main and commits it, makes the change on
/// the branch change, runs the update there, commits again, and reports
/// from the merge base to HEAD, in step09. The ranked changes, as plain
/// text, are testdata/report.txt, and the page is testdata/report.html. The
/// update rewrites both.
///
/// The scratch repository's commits hold what the report reads, and nothing
/// else: Cargo.toml, which places the workspace root, the corpus root's
/// registries and archives, and its packages' corpus checks' findings. The
/// Rust source the update builds, and the Cargo.lock beside Cargo.toml, are
/// in its working tree, out of the commits. The scratch Cargo.toml names
/// the crates outside the toy by their absolute paths, which differ from
/// run to run, and so do the commits: the test names each commit by the
/// order in which the report first shows it, its hash as `[commit N]` and
/// the report's short form of it as `[commit N, short]`.
///
/// The toy is copied from this workspace's working tree, which, in the
/// workspace's update, another package's tests can be writing while this
/// test copies it. Each file is copied as it was before such a write or
/// after it, and the update before each commit rewrites what the toy's code
/// writes, so each revision holds what the code writes for it either way.
/// The test makes a case of the copy stale, as such a copy can find it, to
/// show that main's update rewrites it. After a strip, the copy can hold
/// none of that case's sections, and the test then adds the one it makes
/// stale.
///
/// It runs cargo in the scratch repository, with a target directory of its
/// own, so it is of the slow tier, which cargo test runs with --ignored.
#[test]
#[ignore = "slow: runs cargo test in a scratch copy of the toy"]
fn test_report() {
    let update = updating();
    let mut errs = Vec::new();
    let hypercase = build_hypercase();
    let tmp = TempDir::new();
    let repo = tmp.path();
    scratch(repo);
    stale(repo);
    run_update(repo);
    commit(repo, "main");

    git(repo, &["switch", "-q", "-c", "change"]);
    for e in change() {
        e.apply(repo);
    }
    run_update(repo);
    commit(repo, "change");

    let base = git(repo, &["merge-base", "main", "HEAD"]).trim().to_owned();
    let commits: Vec<String> = git(repo, &["rev-list", "--all"])
        .lines()
        .map(str::to_owned)
        .collect();
    let dir = join(&[repo, "step09"]);
    let text = report(
        &mut errs,
        &hypercase,
        &dir,
        &["--format", "text", &base, "HEAD"],
    );
    golden(
        &mut errs,
        update,
        "testdata/report.txt",
        &normalize_commits(&text, &commits),
    );
    let page = report(&mut errs, &hypercase, &dir, &[&base, "HEAD"]);
    golden(
        &mut errs,
        update,
        "testdata/report.html",
        &normalize_commits(&page, &commits),
    );
    assert!(errs.is_empty(), "{}", errs.join("\n"));
}

/// One change to a file of the scratch workspace, by slash path from its
/// root: the file renamed to `to`, or else `old` replaced by `new`, once.
/// Go: edit.
struct Edit {
    path: &'static str,
    to: &'static str,
    old: String,
    new: String,
}

/// The branch's change: three edits, each of which moves cases of one rank
/// or two.
fn change() -> Vec<Edit> {
    vec![
        // calc gains a classifier, which refines the outcome of each case
        // where calc warns: outcome changed. A Rust struct literal names
        // every field, so the classifier replaces calc's None, where Go's
        // is added.
        Edit {
            path: "step09/cli/tests/corpus_test.rs",
            to: "",
            old: format!("{CALC_RUN}{NO_CLASSIFIER}"),
            new: format!("{CALC_RUN}{WARNED}"),
        },
        // blank is renamed empty: the cases of blank disappear, and the
        // cases of empty appear.
        Edit {
            path: "step09/testdata/sheet/blank.txtar",
            to: "step09/testdata/sheet/empty.txtar",
            old: String::new(),
            new: String::new(),
        },
        // A file that is not a cell is worded otherwise, under the same
        // outcome: bytes changed.
        Edit {
            path: "sheet/src/lib.rs",
            to: "",
            old: r#""{}: not a cell name""#.to_owned(),
            new: r#""{}: not the name of a cell""#.to_owned(),
        },
    ]
}

/// Makes a case of the copy differ from what the code writes for it, as a
/// copy taken in the workspace's update can find a case the update has yet
/// to rewrite: it puts a line before whatever prices' calc stdout.txt
/// holds. In the update after a strip, the copy can be taken before
/// step09/cli, the package that writes the section, has written it back,
/// so where the copy has no such section, stale adds it in its place,
/// holding that line alone. The update before main's commit rewrites it, so
/// the report shows no change in it.
fn stale(repo: &str) {
    const SECTION: &str = "out/calc/stdout.txt";
    let p = join(&[repo, "step09", "testdata", "sheet", "prices.txtar"]);
    let data = osfs::read_file(&p).unwrap_or_else(|err| panic!("{err}"));
    let mut a = archive::parse(&data);
    let i = match a.sections.iter().position(|s| s.name == SECTION) {
        Some(i) => i,
        None => {
            a.sections.push(Section {
                name: SECTION.to_owned(),
                data: Vec::new(),
            });
            a.sections.len() - 1
        }
    };
    let mut data = b"stale\n".to_vec();
    data.extend_from_slice(&a.sections[i].data);
    a.sections[i].data = data;
    archive::write(&p, &a.place()).unwrap_or_else(|err| panic!("{err}"));
}

const CALC_RUN: &str = r#"        run: Rc::new(|t: &T, input: &Sheet| {
            let err = sheet::calc(input.view(), &mut t.stdout(), &mut t.stderr()).err();
            let msg = err.as_ref().map(|err| err.to_string());
            if let Some(err) = err {
                t.write_error(err);
            }
            let bad = t.has(&[step09::malformed(), step09::circular(), step09::dangling()]);
            match msg {
                Some(msg) if !bad => t.error(format!("calc failed: {msg}")),
                None if bad => t.error("calc ran a sheet it can't compute"),
                _ => {}
            }
        }),
"#;

const NO_CLASSIFIER: &str = "        classifier: None,
";

const WARNED: &str = r#"        classifier: Some(hypercase::Classifier {
            name: Name::new("warned"),
            description: "Adds warned when calc writes a warning.".to_owned(),
            classify: Rc::new(|_input: &Sheet, got: &hypercase::RunResult| {
                if !got.file("stderr.txt").unwrap_or_default().is_empty() {
                    return Ok(Some("warned".to_owned()));
                }
                Ok(None)
            }),
        }),
"#;

impl Edit {
    fn apply(&self, repo: &str) {
        let p = join(&[repo, self.path]);
        if !self.to.is_empty() {
            osfs::rename(&p, &join(&[repo, self.to])).unwrap_or_else(|err| panic!("{err}"));
            return;
        }
        let data = osfs::read_file(&p).unwrap_or_else(|err| panic!("{err}"));
        let data = String::from_utf8(data).unwrap_or_else(|_| panic!("{} is not UTF-8", self.path));
        let n = data.matches(self.old.as_str()).count();
        assert!(
            n == 1,
            "{} holds {} {n} times, and the change replaces it once",
            self.path,
            quote(&self.old)
        );
        osfs::write_file(
            &p,
            data.replacen(self.old.as_str(), &self.new, 1).as_bytes(),
            FileMode(0o644),
        )
        .unwrap_or_else(|err| panic!("{err}"));
    }
}

/// The project's update variable. Go: sheetcorpus.Project.UpdateVar.
fn update_var() -> String {
    step09::project().update_var.as_str().to_owned()
}

/// Reports whether the test runs in the project's update.
fn updating() -> bool {
    let var = update_var();
    match osfs::getenv(&var).as_str() {
        "" => false,
        "1" => true,
        v => panic!(
            "{var} is set to {}; set it to 1 to run an update, or unset it",
            quote(v)
        ),
    }
}

/// The command that runs this test in the update. The test is of the slow
/// tier, so the update of the whole workspace doesn't run it. Go: go test
/// ./..., which does.
const UPDATE_RUN: &str = "cargo test -p step09 --test report_test -- --ignored";

/// Compares `got` with the file at `name`, a slash path from this package,
/// or writes it there in an update. A difference is added to `errs`.
fn golden(errs: &mut Vec<String>, update: bool, name: &str, got: &[u8]) {
    let p = join(&[env!("CARGO_MANIFEST_DIR"), name]);
    if update {
        osfs::write_file(&p, got, FileMode(0o644)).unwrap_or_else(|err| panic!("{err}"));
        return;
    }
    let var = update_var();
    let want = osfs::read_file(&p)
        .unwrap_or_else(|err| panic!("{err}\nRun {var}=1 {UPDATE_RUN} to write it, and read it."));
    if got != want.as_slice() {
        let (n, g, w) = first_diff(got, &want);
        errs.push(format!(
            "{name} differs from the report, first at line {n}:\n\treport: {g}\n\tgolden: {w}\nIf the change is intended, run {var}=1 {UPDATE_RUN} and read the diff."
        ));
    }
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
/// doesn't show takes no number.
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

/// The environment of each cargo command the test runs: this process's,
/// without PWD, CARGO_TARGET_DIR and the update variable, with the target
/// directory of the test's own, and the update variable set to 1 in an
/// update. Go: goEnv, whose go commands leave out GOFLAGS too, and set
/// GOWORK, GOPROXY and GOTOOLCHAIN, which Cargo has no counterpart of. The
/// cargo commands run with --offline, as Go's with GOPROXY=off: a crate
/// missing from Cargo's cache fails the build.
fn cargo_env(update: bool) -> Vec<(String, String)> {
    let var = update_var();
    let mut env: Vec<(String, String)> = std::env::vars()
        .filter(|(k, _)| !matches!(k.as_str(), "PWD" | "CARGO_TARGET_DIR") && *k != var)
        .collect();
    env.push(("CARGO_TARGET_DIR".to_owned(), target_dir()));
    if update {
        env.push((var, "1".to_owned()));
    }
    env
}

/// The target directory of the cargo commands the test runs: one of their
/// own, in the directory Cargo gives this package's integration tests, so
/// that they don't wait on the build that runs this test, and what they
/// build from paths that stay the same, hypercase's crates and the ones
/// they depend on, is built once.
fn target_dir() -> String {
    join(&[env!("CARGO_TARGET_TMPDIR"), "report-scratch"])
}

/// Runs cargo in `dir` with `args`, in the environment [`cargo_env`] gives,
/// and fails the test unless it exits 0, saying what it was for. Its cargo
/// is the one that runs this test, which Cargo names by CARGO, or else the
/// cargo on PATH.
fn cargo(dir: &str, args: &[&str], update: bool, what: &str) {
    let cargo = std::env::var("CARGO").unwrap_or_else(|_| "cargo".to_owned());
    let out = Command::new(cargo)
        .args(args)
        .current_dir(dir)
        .env_clear()
        .envs(cargo_env(update))
        .output()
        .unwrap_or_else(|err| panic!("{what}: cargo {}: {err}", args.join(" ")));
    assert!(
        out.status.success(),
        "{what}: {}\n{}{}",
        out.status,
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
}

// Go's TestGoEnv checks that the go env file applies to the go commands the
// test runs, but for what goEnv sets. It has no counterpart here: the only
// setting cargo_env makes is CARGO_TARGET_DIR, which Cargo documents as
// overriding a config file's build.target-dir, and --offline is a flag.

/// Builds the hypercase command, and returns its path. It builds in the
/// workspace that holds hypercase's crates, whose Cargo.lock lists what the
/// command needs, where the toy's lists what the toy needs.
fn build_hypercase() -> String {
    cargo(
        &hypercase_workspace(),
        &[
            "build",
            "-q",
            "--offline",
            "-p",
            "hypercase-cli",
            "--bin",
            "hypercase",
        ],
        false,
        "building hypercase",
    );
    join(&[
        target_dir().as_str(),
        "debug",
        &format!("hypercase{}", std::env::consts::EXE_SUFFIX),
    ])
}

/// The toy's directory, the workspace this package is a member of.
fn toy() -> String {
    join(&[env!("CARGO_MANIFEST_DIR"), ".."])
}

/// The directory of the workspace that holds hypercase's crates, which the
/// toy's manifest takes hypercase from. Go: hypercaseRoot, hypercase's own
/// module.
fn hypercase_workspace() -> String {
    join(&[toy().as_str(), "..", "..", "..", ".."])
}

/// Copies the toy into `repo`, a new git repository on the branch main: the
/// sheet package and step09, with the toy's manifest, which
/// [`scratch_manifest`] rewrites, and its Cargo.lock beside it. Go:
/// scratch, whose copy builds with a go.mod and go.sum outside the
/// repository, which Cargo has no counterpart of.
fn scratch(repo: &str) {
    let toy = toy();
    for dir in ["sheet", "step09"] {
        copy_dir(&join(&[toy.as_str(), dir]), &join(&[repo, dir]));
    }
    let manifest =
        osfs::read_file(&join(&[toy.as_str(), "Cargo.toml"])).unwrap_or_else(|err| panic!("{err}"));
    let manifest = String::from_utf8(manifest).expect("the toy's Cargo.toml is UTF-8");
    let manifest = scratch_manifest(&manifest, &toy).unwrap_or_else(|err| panic!("{err}"));
    write_file(&join(&[repo, "Cargo.toml"]), manifest.as_bytes())
        .unwrap_or_else(|err| panic!("{err}"));
    copy_file(
        &join(&[toy.as_str(), "Cargo.lock"]),
        &join(&[repo, "Cargo.lock"]),
    );
    git(repo, GIT_INIT);
}

/// The members of the scratch workspace: the packages the copy holds.
const SCRATCH_MEMBERS: [&str; 4] = ["sheet", "step09", "step09/cli", "step09/format"];

/// The toy's manifest, `manifest`, as the scratch workspace's: its members
/// are [`SCRATCH_MEMBERS`], and each path out of the toy, relative to it,
/// is the path it names from `toy`, quoted, so that every character of
/// `toy` is part of it. Go: scratchModfile.
fn scratch_manifest(manifest: &str, toy: &str) -> Result<String, String> {
    const MEMBERS: &str = "members = [\n";
    let n = manifest.matches(MEMBERS).count();
    if n != 1 {
        return Err(format!(
            "Cargo.toml holds {} {n} times, and the copy rewrites it once",
            quote(MEMBERS)
        ));
    }
    let start = manifest.find(MEMBERS).expect("the members, counted once");
    let Some(len) = manifest[start..].find("]\n") else {
        return Err("Cargo.toml's members have no end".to_owned());
    };
    let mut members = MEMBERS.to_owned();
    for m in SCRATCH_MEMBERS {
        members.push_str(&format!("    \"{m}\",\n"));
    }
    members.push_str("]\n");
    let manifest = format!(
        "{}{members}{}",
        &manifest[..start],
        &manifest[start + len + 2..]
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
                quote(line)
            ));
        };
        let rel = &line[from..from + len];
        let abs = join(&[toy, rel]);
        out.push_str(&line[..from - 1]);
        out.push_str(&toml_quote(&abs));
        out.push_str(&line[from + len + 1..]);
        rewritten += 1;
    }
    if rewritten == 0 {
        return Err(
            "Cargo.toml holds no path out of the toy, and the copy rewrites each".to_owned(),
        );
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

/// Go: TestScratchModfile. Cargo reads each path of the scratch manifest
/// as the path it was given, a space in it included: in a workspace of the
/// scratch manifest, over a copy of the toy whose crates outside it are
/// stubs at those paths, each of the stubs is the package of its name.
#[test]
fn test_scratch_manifest() {
    let manifest = osfs::read_file(&join(&[toy().as_str(), "Cargo.toml"]))
        .unwrap_or_else(|err| panic!("{err}"));
    let manifest = String::from_utf8(manifest).expect("the toy's Cargo.toml is UTF-8");
    let tmp = TempDir::new();
    let top = join(&[tmp.path(), "a dir"]);
    let toy_at = join(&[
        top.as_str(),
        "ws",
        "crates",
        "hypercase",
        "walkthrough",
        "sheets",
    ]);
    let manifest = scratch_manifest(&manifest, &toy_at).unwrap_or_else(|err| panic!("{err}"));
    let mut stubs = Vec::new();
    for (dir, name) in [
        ("ws/crates/hypercase", "hypercase"),
        ("ws/crates/jenny", "jenny"),
    ] {
        let dir = join(&[top.as_str(), dir]);
        let stub =
            format!("[package]\nname = \"{name}\"\nversion = \"0.0.0\"\nedition = \"2024\"\n");
        for (file, data) in [("Cargo.toml", stub.as_str()), ("src/lib.rs", "")] {
            write_file(&join(&[dir.as_str(), file]), data.as_bytes())
                .unwrap_or_else(|err| panic!("{err}"));
        }
        stubs.push(join(&[dir.as_str(), "Cargo.toml"]));
    }
    let repo = join(&[tmp.path(), "repo"]);
    for dir in ["sheet", "step09"] {
        copy_dir(&join(&[toy().as_str(), dir]), &join(&[repo.as_str(), dir]));
    }
    write_file(&join(&[repo.as_str(), "Cargo.toml"]), manifest.as_bytes())
        .unwrap_or_else(|err| panic!("{err}"));

    let cargo = std::env::var("CARGO").unwrap_or_else(|_| "cargo".to_owned());
    let out = Command::new(cargo)
        .args(["metadata", "--format-version", "1", "--offline"])
        .current_dir(&repo)
        .env_clear()
        .envs(cargo_env(false))
        .output()
        .unwrap_or_else(|err| panic!("cargo metadata: {err}"));
    assert!(
        out.status.success(),
        "cargo metadata: {}\n{}",
        out.status,
        String::from_utf8_lossy(&out.stderr)
    );
    let got = String::from_utf8_lossy(&out.stdout);
    for stub in &stubs {
        assert!(!stub.contains(['"', '\\']), "{stub} needs escaping in JSON");
        let want = format!("\"manifest_path\":\"{stub}\"");
        assert!(
            got.contains(&want),
            "cargo reads the scratch manifest's paths otherwise: its metadata has no {want}:\n{got}"
        );
    }
}

/// Makes the scratch repository, on main, with its objects named by SHA-1
/// whatever git's default, so that a commit's hash has the same form
/// wherever the test runs.
const GIT_INIT: &[&str] = &["init", "-q", "-b", "main", "--object-format=sha1"];

/// Go: TestGitInit. The scratch repository names its objects by SHA-1
/// where git's default is SHA-256.
#[test]
fn test_git_init() {
    let tmp = TempDir::new();
    let repo = tmp.path();
    let out = Command::new("git")
        .args(GIT_INIT)
        .current_dir(repo)
        .env_clear()
        .envs(git_env())
        .env("GIT_DEFAULT_HASH", "sha256")
        .output()
        .unwrap_or_else(|err| panic!("git {}: {err}", GIT_INIT.join(" ")));
    assert!(
        out.status.success(),
        "git {}: {}\n{}{}",
        GIT_INIT.join(" "),
        out.status,
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    let got = git(repo, &["rev-parse", "--show-object-format"]);
    assert!(
        got == "sha1\n",
        "the repository's object format is {}, not sha1",
        quote(got.trim())
    );
}

/// Copies the files under `from` to the same paths under `to`. In the
/// workspace's update, another package's tests can be writing them, each
/// through a temp file that it renames over the file it replaces, so each
/// file is as it was before such a write or after it. A listed temp file
/// can be renamed away before it is read, and one copied is refused by the
/// scratch update's root check, so copy_dir skips temp files. It refuses
/// what is neither a directory nor a regular file, a symlink among them,
/// which the toy holds none of. Go: copyDir.
fn copy_dir(from: &str, to: &str) {
    copy_tree(from, to).unwrap_or_else(|err| panic!("{err}"));
}

/// [`copy_dir`], returning the error it fails on. Go: copyTree.
fn copy_tree(from: &str, to: &str) -> Result<(), jenny::Error> {
    osfs::walk_dir(from, &mut |p, d, err| {
        if let Some(err) = err {
            return Err(err);
        }
        let d = d.expect("an entry the walk read");
        if d.is_dir() || archive::is_temp(d.name()) {
            return Ok(Step::Continue);
        }
        if !d.type_bits().is_regular() {
            return Err(jenny::Error::new(format!(
                "{p} is not a regular file, and the copy refuses it"
            )));
        }
        let data = osfs::read_file(p)?;
        let rel = osfs::rel(from, p)?;
        write_file(&join(&[to, &rel]), &data)?;
        Ok(Step::Continue)
    })
}

/// Go: TestCopyTree. The copy leaves out a temp file of a write and copies
/// the rest, and refuses a symlink, whether to a file, to a directory or to
/// nothing.
#[test]
fn test_copy_tree() {
    let (from, to) = (TempDir::new(), TempDir::new());
    let tmp = join(&["sheet", ".hypercase-tmp-divide.txtar-123"]);
    assert!(
        archive::is_temp(&tmp),
        "{tmp} is not the name of a temp file"
    );
    let divide = join(&["sheet", "divide.txtar"]);
    for name in ["hypercase.json", divide.as_str(), tmp.as_str()] {
        write_file(&join(&[from.path(), name]), name.as_bytes())
            .unwrap_or_else(|err| panic!("{err}"));
    }
    copy_tree(from.path(), to.path()).unwrap_or_else(|err| panic!("{err}"));
    let mut got = BTreeMap::new();
    osfs::walk_dir(to.path(), &mut |p, d, err| {
        if let Some(err) = err {
            return Err(err);
        }
        if d.expect("an entry the walk read").is_dir() {
            return Ok(Step::Continue);
        }
        let rel = osfs::rel(to.path(), p)?;
        let data = osfs::read_file(p)?;
        got.insert(rel, String::from_utf8(data).expect("UTF-8"));
        Ok(Step::Continue)
    })
    .unwrap_or_else(|err| panic!("{err}"));
    let want = BTreeMap::from([
        ("hypercase.json".to_owned(), "hypercase.json".to_owned()),
        (divide.clone(), divide.clone()),
    ]);
    assert!(got == want, "copied {got:?}, want {want:?}");

    for target in ["divide.txtar", ".", "gone.txtar"] {
        let from = TempDir::new();
        write_file(&join(&[from.path(), "sheet", "divide.txtar"]), b"divide\n")
            .unwrap_or_else(|err| panic!("{err}"));
        let link = join(&[from.path(), "sheet", "link"]);
        osfs::symlink(target, &link).unwrap_or_else(|err| panic!("{err}"));
        let to = TempDir::new();
        let err = copy_tree(from.path(), to.path());
        let want = format!("{link} is not a regular file");
        assert!(
            matches!(&err, Err(e) if e.to_string().starts_with(&want)),
            "copying a symlink to {target}: got {err:?}, want an error that starts {}",
            quote(&want)
        );
    }
}

fn copy_file(from: &str, to: &str) {
    let data = osfs::read_file(from).unwrap_or_else(|err| panic!("{err}"));
    write_file(to, &data).unwrap_or_else(|err| panic!("{err}"));
}

/// Writes `data` to the file at `name`, making its directory first.
fn write_file(name: &str, data: &[u8]) -> Result<(), jenny::Error> {
    osfs::mkdir_all(&dir(name), FileMode(0o755))?;
    osfs::write_file(name, data, FileMode(0o644))
}

/// What the report reads, as pathspecs: everything the commits hold.
const READ: &[&str] = &[
    "Cargo.toml",
    ":(glob)step09/**/testdata/hypercase.json",
    ":(glob)step09/testdata/*/*.txtar",
    ":(glob)step09/**/testdata/checks/*",
];

/// Commits what the report reads, as it is in the working tree.
fn commit(repo: &str, msg: &str) {
    let mut add = vec!["add", "-A", "--"];
    add.extend(READ);
    git(repo, &add);
    git(repo, &["commit", "-q", "-m", msg]);
}

/// Go: TestCommit. A commit holds Cargo.toml, the registries, the archives
/// and the corpus check's findings, and none of the rest of the toy: its
/// Rust source, the Cargo.lock beside Cargo.toml, and the report's own
/// goldens.
#[test]
fn test_commit() {
    let tmp = TempDir::new();
    let repo = tmp.path();
    git(repo, GIT_INIT);
    for name in [
        "Cargo.toml",
        "Cargo.lock",
        "sheet/src/lib.rs",
        "step09/tests/corpus_test.rs",
        "step09/cli/testdata/hypercase.json",
        "step09/testdata/hypercase.json",
        "step09/testdata/checks/codes.txt",
        "step09/testdata/report.txt",
        "step09/testdata/sheet/notes.txtar",
    ] {
        write_file(&join(&[repo, name]), format!("{name}\n").as_bytes())
            .unwrap_or_else(|err| panic!("{err}"));
    }
    commit(repo, "main");
    let got = git(repo, &["ls-tree", "-r", "--name-only", "HEAD"]);
    const WANT: &str = "Cargo.toml\nstep09/cli/testdata/hypercase.json\nstep09/testdata/checks/codes.txt\nstep09/testdata/hypercase.json\nstep09/testdata/sheet/notes.txtar\n";
    assert!(got == WANT, "the commit holds:\n{got}\nwant:\n{WANT}");
}

/// Runs the update of step09's packages in the scratch workspace, then
/// their normal run, which fails unless the update wrote everything. One
/// pass is enough: neither the toy as copied nor the change moves a code
/// that the corpus check codes counts, so its findings don't depend on
/// which package writes first. Go's runs build with -trimpath, which keeps
/// the scratch module's directory out of the build cache's keys; Cargo
/// builds the scratch packages again in each run, and what they depend on
/// once, in the target directory of [`cargo_env`].
fn run_update(repo: &str) {
    const ARGS: &[&str] = &[
        "test",
        "--offline",
        "-p",
        "step09",
        "-p",
        "step09-cli",
        "-p",
        "step09-format",
        "--test",
        "corpus_test",
    ];
    cargo(repo, ARGS, true, "the update");
    cargo(repo, ARGS, false, "the normal run after the update");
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
            let dir =
                std::env::temp_dir().join(format!("step09-report-test-{}-{n}", std::process::id()));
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
