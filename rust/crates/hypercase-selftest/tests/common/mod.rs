// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

//! What every self-test file shares: the sandbox, run by this package's
//! child, and the pending baseline.

use std::any::Any;
use std::panic::{self, AssertUnwindSafe};
use std::path::Path;

use hypercase::internal::root::{RepoDir, parse_repo_dir};

#[allow(unused_imports)]
pub use hypercase::records::Status;
#[allow(unused_imports)]
pub use hypercase_selftest::sandbox::{ChildRun, Run, Sandbox};

/// The child's binary.
pub const CHILD: &str = env!("CARGO_BIN_EXE_hypercase-selftest-child");

/// The sandbox of the Go test `test`, a copy of the fixture `fixture`.
#[allow(dead_code)]
pub fn sandbox(test: &str, fixture: &str) -> Sandbox {
    Sandbox::new(CHILD, test, fixture)
}

/// The directory `dir`, a slash path from the sandbox's top, as a
/// directory of the repository. Go: repoDir.
#[allow(dead_code)]
pub fn repo_dir(dir: &str) -> RepoDir {
    parse_repo_dir(dir).unwrap_or_else(|err| panic!("{err}"))
}

/// The reason pending.txt gives for the Go test `test` of hypercase's root
/// package, `.`, if it lists it.
fn pending_reason(test: &str) -> Option<String> {
    let file = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../pending.txt");
    let text = std::fs::read_to_string(&file).unwrap_or_else(|e| panic!("{}: {e}", file.display()));
    let mut found = None;
    for (n, line) in text.lines().enumerate() {
        match line.split(' ').collect::<Vec<_>>()[..] {
            [s, t, reason] if !s.is_empty() && !t.is_empty() && !reason.is_empty() => {
                if s == "." && t == test {
                    found = Some(reason.to_string());
                }
            }
            _ => panic!(
                "{}:{}: not `<suite> <archive-or-test> <reason>`: {line:?}",
                file.display(),
                n + 1
            ),
        }
    }
    found
}

/// Runs `f`, the body of the Go test `test`. Where pending.txt lists the
/// test, it is expected to fail as its reason allows: its panic is caught,
/// and [`pending_verdict`] says whether the test passes.
#[allow(dead_code)]
pub fn run(test: &str, f: impl FnOnce()) {
    let Some(reason) = pending_reason(test) else {
        f();
        return;
    };
    let caught = panic::catch_unwind(AssertUnwindSafe(f)).err();
    let msg = caught.as_deref().map(panic_message);
    if let Err(e) = pending_verdict(test, &reason, msg.as_deref()) {
        panic!("{e}");
    }
}

/// The message of a panic, from its payload.
fn panic_message(payload: &(dyn Any + Send)) -> String {
    if let Some(s) = payload.downcast_ref::<String>() {
        s.clone()
    } else if let Some(s) = payload.downcast_ref::<&str>() {
        (*s).to_owned()
    } else {
        "a panic with no message".to_owned()
    }
}

/// Whether the Go test `test`, which pending.txt lists for `reason`, fails
/// as the reason allows: `panic` is the message its body panicked with, or
/// None where the body passed. A test that passes fails, so that its entry
/// is removed. A test listed as `form` must fail on its comparison with
/// its transcript: its panic is the report of [`Sandbox::done`], and one of
/// the report's errors is that the run differs from the transcript. The
/// errors the test noted before it aren't checked. A test listed for a
/// part of catching up waits on code not yet ported, which may fail
/// anywhere, so any panic will do. The error is the message the test fails
/// with.
pub fn pending_verdict(test: &str, reason: &str, panic: Option<&str>) -> Result<(), String> {
    let Some(msg) = panic else {
        return Err(format!(
            "{test} passes, but pending.txt lists it as pending ({reason}): remove its entry"
        ));
    };
    if reason != "form" {
        return Ok(());
    }
    let rel = format!("testdata/transcripts/{}.txt", test.replace('/', "-"));
    let differs = format!("the run differs from {rel}:");
    match msg.strip_prefix(&format!("{test}: ")) {
        Some(errors)
            if errors.starts_with(&differs) || errors.contains(&format!("\n\n{differs}")) =>
        {
            Ok(())
        }
        _ => Err(format!(
            "{test} fails, but pending.txt lists it as pending ({reason}), which requires it to fail on its comparison with {rel}. It panicked with:\n{msg}"
        )),
    }
}

/// Where `what` first occurs in `data`.
#[allow(dead_code)]
pub fn find(data: &[u8], what: &[u8]) -> Option<usize> {
    data.windows(what.len()).position(|w| w == what)
}

/// The files under `dir`, a directory of the sandbox, or the members of
/// the packed file `dir`, each by its path below `dir`, with its text. Go:
/// step3_test.go's filesOf.
#[allow(dead_code)]
pub fn files_in(s: &Sandbox, dir: &str) -> std::collections::BTreeMap<String, String> {
    s.files_under(dir)
        .into_iter()
        .map(|p| {
            let text = String::from_utf8_lossy(&s.read(&p)).into_owned();
            let rel = p.strip_prefix(&format!("{dir}/")).unwrap_or(&p).to_string();
            (rel, text)
        })
        .collect()
}

/// Whether `data` holds `what`. Go: bytes.Contains.
#[allow(dead_code)]
pub fn holds(data: &[u8], what: &str) -> bool {
    find(data, what.as_bytes()).is_some()
}

/// The run's refusal of the registry `reg`, by slash path from the
/// workspace root, when its package has no tests. Go: untestedRefusal.
#[allow(dead_code)]
pub fn untested_refusal(reg: &str) -> String {
    let dir = reg.rsplit_once('/').map_or(".", |(d, _)| d);
    format!(
        "{reg} is a registry, and {UNTESTED_WHY}.\nDelete its harness directory, {dir}/, or restore its package's tests."
    )
}

/// What a normal run says of the workspace-root corpus's registries that
/// disagree, as registry::declare words it: what they disagree on, `fact`,
/// and how to end it, `fix`. Go: disagree.
#[allow(dead_code)]
pub fn disagree(fact: &str, fix: &str) -> String {
    format!("the registries of the workspace-root corpus disagree: {fact}\n{fix}")
}

/// Why the run refuses a registry in a package with no tests. Go:
/// untestedWhy.
#[allow(dead_code)]
pub const UNTESTED_WHY: &str = "its test file patterns, tests/[^.]*.rs and tests/[^.]*/main.rs, match no regular file, or link to one, in its package's directory, so no test compares it with what the package registers";

/// What an update logs of the registries the run refuses, each given as
/// its path, a colon and why. Go: updateRefusal.
#[allow(dead_code)]
pub fn update_refusal(regs: &[&str]) -> String {
    format!(
        "The update fails on none of the registries the run refuses:\n{}\nThe workspace's update runs packages one after another, and a later package's update may yet write some of them. The normal run after it fails on each still refused, and says how to end it: cargo test --workspace",
        regs.join("\n")
    )
}

/// What a normal run says of the language `lang` of the registries of the
/// corpus root it names `root`, none of which records the root-package
/// check. Go: uncheckedRefusal.
#[allow(dead_code)]
pub fn unchecked_refusal(root: &str, lang: &str) -> String {
    format!(
        "for {root}, no {lang} registry records a root-package check, so no run of that language reports what no test there owns. A corpus root has a root package in each language whose tests run over it.\nRegister the root-package check in one {lang} package over the corpus root, then run that package's update, which records the check in its registry."
    )
}

/// What the workspace-root corpus's corpus check `name` says in an update
/// while the run refuses registries of the corpus root. Go: skippedCheck.
#[allow(dead_code)]
pub fn skipped_check(name: &str) -> String {
    format!(
        "the corpus check {name} can't read its hypercases yet: the run refuses registries of the workspace-root corpus, and says why of each.\nThe workspace's update runs packages one after another, so a later package's update may yet write some of them, and this update writes no findings for the check. An update runs it once the registries can be read, and until then a normal run fails on them."
    )
}

/// What the workspace-root corpus's corpus check `name` says while a
/// normal run refuses registries of the corpus root. Go: refusedCheck.
#[allow(dead_code)]
pub fn refused_check(name: &str) -> String {
    format!(
        "the corpus check {name} can't read its hypercases: the run refuses registries of the workspace-root corpus, and says why of each. No check runs, and an update writes no findings."
    )
}
