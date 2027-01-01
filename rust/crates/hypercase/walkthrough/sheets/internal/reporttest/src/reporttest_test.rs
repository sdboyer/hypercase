// Ported from github.com/sdboyer/hypercase/walkthrough/sheets/internal/reporttest/reporttest_test.go (95db1046).
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

use std::collections::BTreeMap;
use std::process::Command;

use hypercase::archive;
use hypercase::internal::osfs;
use hypercase::records::{Record, Status};
use jenny::fs::{Step as Walk, join};
use jenny::quote::quote_bytes;

use super::{
    Edit, GIT_INIT, KEEP, Step, TOY, TempDir, copy_dir, copy_tree, copy_tutorial, git, git_env,
    notes, scratch_manifest, scratch_repo, write_file,
};

// Go's TestGoEnv checks that the go env file applies to the go commands the
// test runs, but for what goEnv sets. It has no counterpart here: the only
// setting cargo_env makes is CARGO_TARGET_DIR, which Cargo documents as
// overriding a config file's build.target-dir, and --offline is a flag.

/// The toy's directory, which this crate's tests, run in its own
/// directory, internal/reporttest, find two levels up.
fn toy() -> String {
    osfs::abs("../..").unwrap_or_else(|err| panic!("{err}"))
}

/// The workspace root of hypercase's crates, where the command is built,
/// has their Cargo.lock, and TOY, by path from it, is the toy, where a
/// report test that fails says to run the update. The step's directory is
/// this crate's, where its tests run. Go has no such test: Go's toy is
/// walkthrough/sheets in hypercase's own module.
#[test]
fn test_toy_path() {
    let step = Step {
        dir: "internal/reporttest",
        ..Step::default()
    };
    let ws = step.hypercase_workspace();
    let lock = join(&[&ws, "Cargo.lock"]);
    assert!(osfs::stat(&lock).is_ok(), "{lock} doesn't exist");
    let at = join(&[&ws, TOY]);
    assert!(at == toy(), "TOY, from {ws}, is {at}, want {}", toy());
}

/// Go: TestScratchModfile. Cargo reads each path of the scratch manifest
/// as the path it was given, a space in it included: in a workspace of the
/// scratch manifest, over a copy of the toy's crates whose crates outside
/// it are stubs at those paths, each of the stubs is the package of its
/// name.
#[test]
fn test_scratch_manifest() {
    let toy = toy();
    let manifest =
        osfs::read_file(&join(&[&toy, "Cargo.toml"])).unwrap_or_else(|err| panic!("{err}"));
    let manifest = String::from_utf8(manifest).expect("the toy's Cargo.toml is UTF-8");
    let tmp = TempDir::new();
    let top = join(&[tmp.path(), "a dir"]);
    let toy_at = join(&[&top, "ws", "crates", "hypercase", "walkthrough", "sheets"]);
    let dirs = ["sheet", "internal/reporttest"];
    let manifest =
        scratch_manifest(&manifest, &toy_at, &dirs).unwrap_or_else(|err| panic!("{err}"));
    let mut stubs = Vec::new();
    for (dir, name) in [
        ("ws/crates/hypercase", "hypercase"),
        ("ws/crates/jenny", "jenny"),
    ] {
        let dir = join(&[&top, dir]);
        let stub =
            format!("[package]\nname = \"{name}\"\nversion = \"0.0.0\"\nedition = \"2024\"\n");
        for (file, data) in [("Cargo.toml", stub.as_str()), ("src/lib.rs", "")] {
            write_file(&join(&[&dir, file]), data.as_bytes()).unwrap_or_else(|err| panic!("{err}"));
        }
        stubs.push(join(&[&dir, "Cargo.toml"]));
    }
    let repo = join(&[tmp.path(), "repo"]);
    for d in dirs {
        copy_dir(&join(&[&toy, d]), &join(&[&repo, d]));
    }
    write_file(&join(&[&repo, "Cargo.toml"]), manifest.as_bytes())
        .unwrap_or_else(|err| panic!("{err}"));

    // cargo metadata builds nothing, so the step needs no target_tmpdir.
    let step = Step {
        update_var: "SHEETS_UPDATE_GOLDEN".to_owned(),
        ..Step::default()
    };
    let cargo = std::env::var_os("CARGO").unwrap_or_else(|| "cargo".into());
    let out = Command::new(cargo)
        .args(["metadata", "--format-version", "1", "--offline"])
        .current_dir(&repo)
        .env_clear()
        .envs(step.cargo_env(false, None))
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

/// The scratch manifest's members are the toy's members in the
/// directories the copy contains, a corpus root's packages below it among
/// them, in the toy's order. Go's scratch go.mod lists no packages, so Go
/// has no such test.
#[test]
fn test_scratch_manifest_members() {
    let manifest = "[workspace]\nmembers = [\n    \"cmd/calc\",\n    \"sheet\",\n    \"step09\",\n    \"step09/cli\",\n    \"step090\",\n    \"internal/reporttest\",\n]\n\n[workspace.dependencies]\nhypercase = { path = \"../..\" }\n";
    let got = scratch_manifest(
        manifest,
        "/toy",
        &["sheet", "internal/reporttest", "step09"],
    )
    .unwrap_or_else(|err| panic!("{err}"));
    let want = "[workspace]\nmembers = [\n    \"sheet\",\n    \"step09\",\n    \"step09/cli\",\n    \"internal/reporttest\",\n]\n\n[workspace.dependencies]\nhypercase = { path = \"/\" }\n";
    assert_eq!(got, want);
}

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
        quote_bytes(got.trim().as_bytes())
    );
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
            return Ok(Walk::Continue);
        }
        let rel = osfs::rel(to.path(), p)?;
        let data = osfs::read_file(p)?;
        got.insert(rel, String::from_utf8(data).expect("UTF-8"));
        Ok(Walk::Continue)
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
            quote_bytes(want.as_bytes())
        );
    }
}

/// For a step of the tutorial, the scratch copy takes the tutorial crate
/// whole, a build script and a module it adds included, and none of the
/// steps' directories below it, each a package of its own.
#[test]
fn test_copy_tutorial() {
    let (toy, repo) = (TempDir::new(), TempDir::new());
    let copied = [
        "tutorial/Cargo.toml",
        "tutorial/build.rs",
        "tutorial/files/mod.rs",
        "tutorial/files/step.rs",
        "tutorial/project.rs",
        "tutorial/step.rs",
    ];
    let steps = [
        "tutorial/step01/Cargo.toml",
        "tutorial/step09/tests/report_test.rs",
    ];
    for name in copied.iter().chain(&steps) {
        write_file(&join(&[toy.path(), name]), name.as_bytes())
            .unwrap_or_else(|err| panic!("{err}"));
    }
    copy_tutorial(toy.path(), repo.path()).unwrap_or_else(|err| panic!("{err}"));
    let mut got = BTreeMap::new();
    osfs::walk_dir(repo.path(), &mut |p, d, err| {
        if let Some(err) = err {
            return Err(err);
        }
        if d.expect("an entry the walk read").is_dir() {
            return Ok(Walk::Continue);
        }
        let rel = osfs::rel(repo.path(), p)?;
        let data = osfs::read_file(p)?;
        got.insert(rel, String::from_utf8(data).expect("UTF-8"));
        Ok(Walk::Continue)
    })
    .unwrap_or_else(|err| panic!("{err}"));
    let want: BTreeMap<String, String> = copied
        .iter()
        .map(|&name| (name.to_owned(), name.to_owned()))
        .collect();
    assert!(got == want, "copied {got:?}, want {want:?}");
}

/// Go: TestEditDelete. An edit that deletes removes the file it names, or
/// the directory and everything below it, and leaves the rest of the
/// workspace.
#[test]
fn test_edit_delete() {
    let repo = TempDir::new();
    for name in ["a/x.txt", "b/c/y.txt", "b/z.txt", "kept.txt"] {
        write_file(&join(&[repo.path(), name]), format!("{name}\n").as_bytes())
            .unwrap_or_else(|err| panic!("{err}"));
    }
    for path in ["a/x.txt", "b"] {
        Edit {
            path,
            delete: true,
            ..Edit::default()
        }
        .apply(repo.path());
    }
    let mut left = Vec::new();
    osfs::walk_dir(repo.path(), &mut |p, _, err| {
        if let Some(err) = err {
            return Err(err);
        }
        if p != repo.path() {
            left.push(osfs::rel(repo.path(), p)?);
        }
        Ok(Walk::Continue)
    })
    .unwrap_or_else(|err| panic!("{err}"));
    assert_eq!(left, ["a", "kept.txt"], "what the workspace has");
}

/// Go: TestScratchRepo. A report's scratch repository is a new temp dir, or
/// the directory KEEP names, which it makes, refusing a path that is
/// relative or names one that exists, so a second report can't share it.
#[test]
fn test_scratch_repo() {
    let temp = TempDir::new();
    let got = scratch_repo("", || temp.path().to_owned());
    assert!(
        got.as_deref() == Ok(temp.path()),
        "with no keep: got {got:?}; want {}",
        temp.path()
    );
    let none = || -> String { panic!("made a temp dir, though keep was set") };
    let parent = TempDir::new();
    let keep = join(&[parent.path(), "repo"]);
    let got = scratch_repo(&keep, none);
    assert!(
        got.as_deref() == Ok(keep.as_str()),
        "keeping in {keep}: got {got:?}; want the directory itself"
    );
    let made = osfs::stat(&keep);
    assert!(
        made.as_ref().is_ok_and(|fi| fi.is_dir()),
        "keeping in {keep} didn't make the directory: {made:?}"
    );
    let again = scratch_repo(&keep, none);
    assert!(
        matches!(&again, Err(e) if e.starts_with(&format!("{KEEP}: "))),
        "keeping in {keep} a second time: got {again:?}, want an error that it exists"
    );
    let relative = scratch_repo("repo", none);
    assert!(
        relative.as_deref() == Err(&format!("{KEEP} is repo, which is not an absolute path")),
        "keeping in a relative path: got {relative:?}, want it refused"
    );
}

fn message(path: &[&str], text: &str) -> Record {
    Record::Message {
        path: path.iter().map(|s| s.to_string()).collect(),
        text: text.to_owned(),
    }
}

fn result(path: &[&str], status: Status) -> Record {
    Record::Result {
        path: path.iter().map(|s| s.to_string()).collect(),
        status,
    }
}

fn stream(records: &[Record]) -> String {
    let data: Vec<u8> = records.iter().flat_map(Record::encode).collect();
    String::from_utf8(data).expect("UTF-8")
}

/// Go: TestNotes. notes returns each message of a node that failed, at any
/// depth, its first line as it is, its further lines indented four spaces,
/// an empty further line empty, and a last newline dropped; none of a node
/// that passed or skipped, nor any result; and, of the records of several
/// processes, each process's own, so that the root of a process that passed
/// gives none, though another process's root failed.
#[test]
fn test_notes() {
    let pass = Status::Pass;
    let fail = Status::Fail;
    let records = [
        message(
            &[],
            "the registry differs:\n  {\n-   \"format\": 14,\nRun the update.",
        ),
        message(
            &["sheet", "fine"],
            "sheet/fine/perturbation/looped: looped declines the base",
        ),
        result(&["sheet", "fine", "evaluate"], pass),
        result(&["sheet", "fine"], pass),
        message(
            &["sheet", "loop", "evaluate"],
            "sheet/loop: A loop.\nevaluate: Evaluates.\n- A1 -> A1: cycle",
        ),
        message(&["sheet", "loop", "evaluate"], "a second message"),
        result(&["sheet", "loop", "evaluate"], fail),
        message(&["sheet", "loop", "format"], "a message of a skip"),
        result(&["sheet", "loop", "format"], Status::Skip),
        message(
            &["sheet", "loop", "parse"],
            "a message of a hypercase that passed",
        ),
        result(&["sheet", "loop", "parse"], pass),
        message(
            &["sheet", "loop", "resolve"],
            "a message with an empty line\n\nafter it\n",
        ),
        result(&["sheet", "loop", "resolve"], fail),
        result(&["sheet", "loop"], fail),
        result(&["sheet"], fail),
        result(&[], fail),
        // A second process, whose root passed.
        message(&[], "a message of a root that passed"),
        result(&[], pass),
        // A third, which hypercase refused.
        Record::Refusal {
            text: "hypercase: a refusal".to_owned(),
        },
    ];
    let want = "the registry differs:\n      {\n    -   \"format\": 14,\n    Run the update.\nsheet/loop: A loop.\n    evaluate: Evaluates.\n    - A1 -> A1: cycle\na second message\na message with an empty line\n\n    after it\n";
    let got = notes(&stream(&records)).unwrap_or_else(|err| panic!("{err}"));
    assert!(
        got == want.as_bytes(),
        "the notes:\n{}\nwant:\n{want}",
        String::from_utf8_lossy(&got)
    );
    let passed = stream(&[result(&["sheet", "loop", "parse"], pass), result(&[], pass)]);
    let got = notes(&passed).unwrap_or_else(|err| panic!("{err}"));
    assert!(
        got.is_empty(),
        "the notes of a run that passes: {}, want none",
        quote_bytes(&got)
    );
}
