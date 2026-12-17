// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

//! Every vendored transcript is replayed by a self-test, one that compares
//! its run with the transcript, but those `unreplayed.txt` lists, each with
//! a reason, and those of the tests `pending.txt` lists, some of which may
//! fail before they compare. Nothing else fails on a transcript that no
//! self-test replays.
//!
//! Which transcripts the self-tests replay is known only once they have
//! run, since some name theirs at run time: each sandbox that compares a
//! transcript records it in the directory [`REPLAYED_ENV`] names. So the
//! check is ignored by default, and runs after the workspace's tests have
//! run with the variable set to a new, empty directory:
//!
//! ```text
//! HYPERCASE_SELFTEST_REPLAYED=<dir> cargo test --workspace
//! HYPERCASE_SELFTEST_REPLAYED=<dir> cargo test -p hypercase-selftest --test replayed -- --ignored
//! ```

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

use hypercase_selftest::sandbox::REPLAYED_ENV;

/// The list of transcripts that no self-test replays, under rust/.
const LIST: &str = "unreplayed.txt";

/// The list of tests expected to fail, under rust/.
const PENDING: &str = "pending.txt";

/// The directory of the vendored transcripts, under third_party/hypercase/.
const DIR: &str = "testdata/transcripts";

fn rust_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn vendored() -> BTreeSet<String> {
    names(&rust_dir().join("third_party/hypercase").join(DIR))
}

/// The names of the transcripts in `dir`, each its file's name without
/// `.txt`.
fn names(dir: &Path) -> BTreeSet<String> {
    fs::read_dir(dir)
        .unwrap_or_else(|e| panic!("{}: {e}", dir.display()))
        .map(|e| {
            let file = e.unwrap().file_name().into_string().expect("a UTF-8 name");
            match file.strip_suffix(".txt") {
                Some(name) => name.to_owned(),
                None => panic!("{}: {file} is no transcript's name", dir.display()),
            }
        })
        .collect()
}

/// The text of the file `name` under rust/.
fn read(name: &str) -> String {
    let path = rust_dir().join(name);
    fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
}

/// The names of the transcripts of the tests that pending.txt's text lists
/// in hypercase's root package, `.`: each test's name, with / as -. The
/// self-tests read pending.txt, and fail on a line that is no entry.
fn pending(text: &str) -> BTreeSet<String> {
    text.lines()
        .filter_map(|line| match line.split(' ').collect::<Vec<_>>()[..] {
            [".", test, _] => Some(test.replace('/', "-")),
            _ => None,
        })
        .collect()
}

/// Whether `reason` is a reason of the list: a part of catching up, as
/// `C3`, or `form` and why.
fn is_reason(reason: &str) -> bool {
    match reason.split_once(' ') {
        Some(("form", why)) => !why.trim().is_empty(),
        Some(_) => false,
        None => reason
            .strip_prefix('C')
            .is_some_and(|p| !p.is_empty() && p.bytes().all(|b| b.is_ascii_alphanumeric())),
    }
}

/// The transcripts the list's text names, each with its line and reason,
/// and what is wrong with its lines: a line that is no entry, a transcript
/// listed twice, or one that isn't vendored.
fn read_list<'a>(
    text: &'a str,
    vendored: &BTreeSet<String>,
) -> (BTreeMap<&'a str, (usize, &'a str)>, Vec<String>) {
    let mut listed = BTreeMap::new();
    let mut problems = Vec::new();
    for (i, line) in text.lines().enumerate() {
        let n = i + 1;
        let (name, reason) = line.split_once(' ').unwrap_or((line, ""));
        if name.is_empty() || !is_reason(reason) {
            problems.push(format!(
                "{LIST}:{n}: not `<transcript> <part>` or `<transcript> form <why>`: {line:?}"
            ));
        } else if let Some((m, _)) = listed.get(name) {
            problems.push(format!("{LIST}:{n}: {name} is listed on line {m} too"));
        } else {
            if !vendored.contains(name) {
                problems.push(format!("{LIST}:{n}: {name} is no vendored transcript"));
            }
            listed.insert(name, (n, reason));
        }
    }
    (listed, problems)
}

/// What is wrong with the list, given the transcripts of pending tests,
/// the vendored transcripts and those the self-tests replayed: besides its
/// lines' problems, a transcript that no self-test replays and neither
/// list accounts for, and a listed transcript that a self-test replays or
/// whose test is pending.
fn problems(
    text: &str,
    pending: &BTreeSet<String>,
    vendored: &BTreeSet<String>,
    replayed: &BTreeSet<String>,
) -> Vec<String> {
    let (listed, mut problems) = read_list(text, vendored);
    for (name, (n, reason)) in &listed {
        if replayed.contains(*name) {
            problems.push(format!(
                "{LIST}:{n}: a self-test replays {name}, but the list has it ({reason}): remove its line"
            ));
        } else if pending.contains(*name) {
            problems.push(format!(
                "{LIST}:{n}: {PENDING} lists the test of {name}, but the list has it too ({reason}): remove its line"
            ));
        }
    }
    for name in vendored {
        if !replayed.contains(name)
            && !listed.contains_key(name.as_str())
            && !pending.contains(name)
        {
            problems.push(format!(
                "no self-test replays {DIR}/{name}.txt, {LIST} doesn't list it, and {PENDING} doesn't list its test: port its test, or list it with a reason"
            ));
        }
    }
    for name in replayed {
        if !vendored.contains(name) {
            problems.push(format!(
                "a self-test recorded {name}, which is no vendored transcript"
            ));
        }
    }
    problems
}

/// Every vendored transcript is replayed or accounted for, and none listed
/// is replayed, by the records of a run of the workspace's tests.
#[test]
#[ignore = "reads the records of a run of the workspace's tests with HYPERCASE_SELFTEST_REPLAYED set"]
fn every_transcript_is_replayed() {
    let Some(dir) = std::env::var_os(REPLAYED_ENV).filter(|d| !d.is_empty()) else {
        panic!(
            "{REPLAYED_ENV} names no directory: set it to the one a run of the workspace's tests, with it set, recorded in"
        );
    };
    let problems = problems(
        &read(LIST),
        &pending(&read(PENDING)),
        &vendored(),
        &names(Path::new(&dir)),
    );
    assert!(
        problems.is_empty(),
        "the transcripts the self-tests replay don't agree with {LIST} and {PENDING}:\n{}",
        problems.join("\n")
    );
}

/// Every line of the list names a vendored transcript once, with a reason.
#[test]
fn the_list_names_vendored_transcripts() {
    let text = read(LIST);
    let (_, problems) = read_list(&text, &vendored());
    assert!(problems.is_empty(), "{}", problems.join("\n"));
}

fn set(names: &[&str]) -> BTreeSet<String> {
    names.iter().map(|n| (*n).to_owned()).collect()
}

#[test]
fn a_transcript_no_test_replays_fails_unless_accounted_for() {
    let vendored = set(&["TestA", "TestB", "TestC-sub", "TestD"]);
    let replayed = set(&["TestA"]);
    assert_eq!(
        problems("", &set(&[]), &vendored, &replayed),
        [
            "no self-test replays testdata/transcripts/TestB.txt, unreplayed.txt doesn't list it, and pending.txt doesn't list its test: port its test, or list it with a reason",
            "no self-test replays testdata/transcripts/TestC-sub.txt, unreplayed.txt doesn't list it, and pending.txt doesn't list its test: port its test, or list it with a reason",
            "no self-test replays testdata/transcripts/TestD.txt, unreplayed.txt doesn't list it, and pending.txt doesn't list its test: port its test, or list it with a reason",
        ]
    );
    assert_eq!(
        problems(
            "TestB C3\nTestC-sub form Rust's converters can't return neither a product nor an error\n",
            &set(&["TestD"]),
            &vendored,
            &replayed
        ),
        Vec::<String>::new()
    );
}

#[test]
fn a_listed_transcript_a_test_replays_or_pending_lists_fails() {
    let vendored = set(&["TestA", "TestB", "TestC"]);
    assert_eq!(
        problems(
            "TestA C4\nTestB C3\nTestC form why\n",
            &set(&["TestA", "TestC"]),
            &vendored,
            &set(&["TestA"])
        ),
        [
            "unreplayed.txt:1: a self-test replays TestA, but the list has it (C4): remove its line",
            "unreplayed.txt:3: pending.txt lists the test of TestC, but the list has it too (form why): remove its line",
        ]
    );
}

#[test]
fn a_line_that_is_no_entry_fails() {
    let vendored = set(&["TestA", "TestB"]);
    let text = "TestA\nTestA form\nTestA form \nTestA C3 too\nTestA c3\nTestA C\n TestA C3\nTestB C3\nTestB C4\nTestZ C3\n";
    assert_eq!(
        problems(text, &set(&[]), &vendored, &set(&["TestA", "TestY"])),
        [
            "unreplayed.txt:1: not `<transcript> <part>` or `<transcript> form <why>`: \"TestA\"",
            "unreplayed.txt:2: not `<transcript> <part>` or `<transcript> form <why>`: \"TestA form\"",
            "unreplayed.txt:3: not `<transcript> <part>` or `<transcript> form <why>`: \"TestA form \"",
            "unreplayed.txt:4: not `<transcript> <part>` or `<transcript> form <why>`: \"TestA C3 too\"",
            "unreplayed.txt:5: not `<transcript> <part>` or `<transcript> form <why>`: \"TestA c3\"",
            "unreplayed.txt:6: not `<transcript> <part>` or `<transcript> form <why>`: \"TestA C\"",
            "unreplayed.txt:7: not `<transcript> <part>` or `<transcript> form <why>`: \" TestA C3\"",
            "unreplayed.txt:9: TestB is listed on line 8 too",
            "unreplayed.txt:10: TestZ is no vendored transcript",
            "a self-test recorded TestY, which is no vendored transcript",
        ]
    );
}

#[test]
fn pending_names_the_root_packages_tests_transcripts() {
    assert_eq!(
        pending(". TestA form\n. TestB/sub C3\nother TestC C3\n"),
        set(&["TestA", "TestB-sub"])
    );
}
