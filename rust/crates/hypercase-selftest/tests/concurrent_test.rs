// Ported from github.com/sdboyer/hypercase/concurrent_test.go.
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

//! A package that registers hypercase::concurrent_inputs runs a corpus's
//! inputs at once.

mod common;

use common::*;
use hypercase::internal::diff;
use hypercase::records::{Record, Status};
use hypercase_selftest::fixtures::FIXTURE_UPDATE;

/// The messages the test at `path`, slash-separated from the run's root,
/// gave, each on lines of its own. Go: messagesOf, which reads them from
/// an output byTest gives; here each message of the record stream names
/// its node.
fn messages_of(r: &Run, path: &str) -> String {
    let segs: Vec<&str> = path.split('/').collect();
    r.stream
        .iter()
        .filter_map(|rec| match rec {
            Record::Message { path, text } if *path == segs => Some(format!("{text}\n")),
            _ => None,
        })
        .collect()
}

/// TestConcurrentInputsMeet: a package that registers concurrent_inputs
/// runs a corpus's inputs at once. The cases of a and b each wait at a
/// meeting until both have come, which they can only where their inputs
/// run at once. Then a's case fails, and each case writes its values and
/// its stderr: each case's messages are its own, and the update writes b's
/// case, to b's archive alone, and nothing of a's, whose case fails.
#[test]
fn test_concurrent_inputs_meet() {
    run("TestConcurrentInputsMeet", || {
        let mut s = sandbox("TestConcurrentInputsMeet", "concurrent-meet");
        let a = s.read("testdata/script/a.txtar");
        let own = |s: &mut Sandbox, r: &Run| {
            let got = messages_of(r, "script/a/echo");
            if !got.contains("a fails on purpose") {
                s.error(format!("a's case doesn't say it fails:\n{got}"));
            }
            let got = messages_of(r, "script/b/echo");
            if got.contains("a fails on purpose") || got.contains("written by a") {
                s.error(format!("b's case says what a's case did:\n{got}"));
            }
        };
        let r = s.normal("concurrent-meet", &["--test-threads=2"]);
        s.fails(&r, &["a fails on purpose"]);
        own(&mut s, &r);
        let r = s.update("concurrent-meet", &["--test-threads=2"]);
        s.fails(&r, &["a fails on purpose"]);
        own(&mut s, &r);
        s.same("testdata/script/a.txtar", &a);
        s.cat("testdata/script/b.txtar");
        let b = String::from_utf8_lossy(&s.read("testdata/script/b.txtar")).into_owned();
        if !b.contains("-- out/echo/rust/stderr.txt --\nwritten by b\n")
            || b.contains("written by a")
        {
            s.error(format!(
                "the update didn't write b's case alone to b's archive:\n{b}"
            ));
        }
        let r = s.normal("concurrent-meet", &["--test-threads=2"]);
        s.fails(&r, &["a fails on purpose"]);
        own(&mut s, &r);
        s.done();
    });
}

/// TestConcurrentInputsAsOneAtATime: a package that runs its inputs at once
/// gives each case the messages, and writes the files, that the package
/// that runs them one at a time does, byte for byte, in normal runs and
/// updates, and gives its run's own messages in the same order: the
/// root-package check's before the cases, an update's note, and the corpus
/// check's after them. The corpus's archives fail, write and are marked by
/// gaps in each way the run tells apart, with hand-written variants and
/// perturbations' variants, which run in order after their base.
///
/// Go compares the runs' output by test, since go test prints the messages
/// of tests that run at once in the order they give them; the Rust run
/// reports its cases in the order a run of one input at a time does, so
/// here the two runs' record streams are the same, in order.
#[test]
fn test_concurrent_inputs_as_one_at_a_time() {
    run("TestConcurrentInputsAsOneAtATime", || {
        let test = "TestConcurrentInputsAsOneAtATime";
        let (mut on, off) = (sandbox(test, "concurrent"), sandbox(test, "concurrent"));
        let update = format!("{FIXTURE_UPDATE}=1");
        let update: &[&str] = &[&update];
        let same = |on: &mut Sandbox, r: &Run, one: &Run| {
            let show = |r: &Run| -> Vec<u8> {
                r.stream
                    .iter()
                    .map(|rec| format!("{rec:?}\n"))
                    .collect::<String>()
                    .into_bytes()
            };
            if r.stream != one.stream || r.code != one.code {
                on.error(format!(
                    "the run one at a time differs (-at once +one at a time):\n{}\nexit {} and {}",
                    diff::lines(&show(r), &show(one)),
                    r.code,
                    one.code
                ));
            }
        };
        let r = on.normal("concurrent", &[]);
        on.fails(
            &r,
            &[
                "echo fails on purpose",
                "no registry claims out/gone/rust/values.txt",
                "out/echo/rust/values.txt has no golden.",
            ],
        );
        same(&mut on, &r, &off.exec(".", "one-at-a-time", &[], &[]));
        let r = on.update("concurrent", &[]);
        on.fails(
            &r,
            &["The root-package check for the workspace-root corpus runs in normal runs"],
        );
        same(&mut on, &r, &off.exec(".", "one-at-a-time", update, &[]));
        let (on_files, off_files) = (on.snapshot(), off.snapshot());
        for (p, data) in &on_files {
            match off_files.get(p) {
                Some(one) if one == data => {}
                Some(one) => on.error(format!(
                    "{p} differs from what the update one at a time wrote (-at once +one at a time):\n{}",
                    diff::lines(data, one)
                )),
                None => on.error(format!(
                    "{p} differs from what the update one at a time wrote (-at once +one at a time):\n{}",
                    diff::lines(data, b"")
                )),
            }
        }
        for p in off_files.keys() {
            if !on_files.contains_key(p) {
                on.error(format!(
                    "the update one at a time wrote {p}, and the update at once didn't"
                ));
            }
        }
        on.cat("testdata/script/new.txtar");
        on.cat("testdata/checks/cases.txt");
        let r = on.normal("concurrent", &[]);
        on.fails(&r, &["echo fails on purpose"]);
        same(&mut on, &r, &off.exec(".", "one-at-a-time", &[], &[]));
        on.note("The registration one-at-a-time, which runs the inputs one at a time, gives each run the same output, by test, and each update writes the same files.");
        on.done();
    });
}

/// TestConcurrentInputsTwice: a package registers concurrent_inputs once.
#[test]
fn test_concurrent_inputs_twice() {
    run("TestConcurrentInputsTwice", || {
        let mut s = sandbox("TestConcurrentInputsTwice", "basic");
        let r = s.normal("concurrent-twice", &[]);
        s.fails(
            &r,
            &["hypercase: Register was given hypercase.ConcurrentInputs a second time. Pass it once."],
        );
        s.done();
    });
}

/// The archives of test_view_panic_fails_its_archive, by path: a's view
/// panics, as does that of c, a later archive, and that of d's variant v,
/// after d's base's cases. b, and d's base and its variant w, are plain.
const VIEW_PANICS: &[(&str, &str)] = &[
    (
        "testdata/script/a.txtar",
        "a's view panics.\n-- in/do/out/values.txt --\nA1 a\n-- in/view/panics --\nthe view of a panics\n",
    ),
    (
        "testdata/script/b.txtar",
        "echo prints b's values.\n-- in/do/out/values.txt --\nB1 b\n",
    ),
    (
        "testdata/script/c.txtar",
        "c's view panics.\n-- in/do/out/values.txt --\nC1 c\n-- in/view/panics --\nthe view of c panics\n",
    ),
    (
        "testdata/script/d.txtar",
        "echo prints d's values, and the view of d's variant v panics.\n-- in/do/out/values.txt --\nD1 d\n-- variant/v/about --\nThe view panics.\n-- variant/v/in/view/panics --\nthe view of d's variant v panics\n-- variant/w/about --\necho prints w's values.\n-- variant/w/in/do/out/values.txt --\nW1 w\n",
    ),
];

/// A corpus type's from_view that panics fails the input it panicked on,
/// and so its archive, and nothing after it in the archive runs: each later
/// case skips, and so does each later variant, saying why, and an update
/// writes nothing of the archive. The run goes on with the next archive.
/// The view of a, the first archive, panics, as does that of c, a later
/// one, and that of d's variant v, after d's base's case ran. A package
/// that runs its inputs at once gives the records one that runs them one at
/// a time gives, in normal runs and updates, and its updates write the same
/// files. Go has no counterpart: hypercase makes a Go corpus type's value
/// itself, and nothing of the package's runs as it does. The test has no
/// transcript: it fails on any error it notes.
#[test]
fn test_view_panic_fails_its_archive() {
    let test = "TestViewPanicFailsItsArchive";
    let (mut on, mut off) = (sandbox(test, "basic"), sandbox(test, "basic"));
    for s in [&mut on, &mut off] {
        for (path, text) in VIEW_PANICS {
            s.write(path, text.as_bytes(), "an archive of the test's");
        }
    }
    // A stack of a panic differs from thread to thread: each message that
    // gives one is cut to its first line.
    let unstacked = |r: &Run| -> Vec<Record> {
        r.stream
            .iter()
            .map(|rec| match rec {
                Record::Message { path, text } if text.starts_with("stack of the panic:\n") => {
                    Record::Message {
                        path: path.clone(),
                        text: "stack of the panic:".to_owned(),
                    }
                }
                rec => rec.clone(),
            })
            .collect()
    };
    let same = |on: &mut Sandbox, r: &Run, one: &Run| {
        let show = |rs: &[Record]| -> Vec<u8> {
            rs.iter()
                .map(|rec| format!("{rec:?}\n"))
                .collect::<String>()
                .into_bytes()
        };
        let (got, want) = (unstacked(r), unstacked(one));
        if got != want || r.code != one.code {
            on.error(format!(
                "the run one at a time differs (-at once +one at a time):\n{}\nexit {} and {}",
                diff::lines(&show(&got), &show(&want)),
                r.code,
                one.code
            ));
        }
    };
    let ty = "hypercase_selftest::fixtures::concurrent::ViewPanics";
    let panicked = |input: &str, text: &str| {
        format!("The corpus type {ty}'s from_view panicked on {input}: {text}")
    };
    let skipped = |case: &str, input: &str| {
        format!(
            "{case}'s case doesn't run, since the corpus type {ty}'s from_view panicked on {input}."
        )
    };
    let threads = ["--test-threads=4"];
    let r = on.normal("view-panics-at-once", &threads);
    same(&mut on, &r, &off.normal("view-panics", &[]));
    let before = on.snapshot();
    let r = on.update("view-panics-at-once", &threads);
    same(&mut on, &r, &off.update("view-panics", &[]));
    on.fails(
        &r,
        &[
            &panicked("script/a", "the view of a panics"),
            &panicked("script/c", "the view of c panics"),
            &panicked("script/d/variant/v", "the view of d's variant v panics"),
            &format!("script/a: {}", skipped("echo", "script/a")),
            &format!("script/c: {}", skipped("echo", "script/c")),
            &format!(
                "script/d/variant/v: {}",
                skipped("echo", "script/d/variant/v")
            ),
            &format!(
                "script/d/variant/w doesn't run, since the corpus type {ty}'s from_view panicked on script/d/variant/v."
            ),
            &format!(
                "script/d/variant/w: {}",
                skipped("echo", "script/d/variant/v")
            ),
        ],
    );
    for (path, status) in [
        ("script/a", Status::Fail),
        ("script/a/echo", Status::Skip),
        ("script/b/echo", Status::Pass),
        ("script/c", Status::Fail),
        ("script/c/echo", Status::Skip),
        ("script/d/echo", Status::Pass),
        ("script/d/variant/v", Status::Fail),
        ("script/d/variant/v/echo", Status::Skip),
        ("script/d/variant/w", Status::Skip),
        ("script/d/variant/w/echo", Status::Skip),
        ("script/twice/echo", Status::Pass),
    ] {
        on.result(&r, path, status);
    }
    let (on_files, off_files) = (on.snapshot(), off.snapshot());
    if on_files != off_files {
        let paths: std::collections::BTreeSet<&String> =
            on_files.keys().chain(off_files.keys()).collect();
        for p in paths {
            let (a, b) = (on_files.get(p), off_files.get(p));
            if a != b {
                on.error(format!(
                    "{p} differs from what the update one at a time wrote (-at once +one at a time):\n{}",
                    diff::lines(a.map_or(&b""[..], |v| v), b.map_or(&b""[..], |v| v))
                ));
            }
        }
    }
    for p in [
        "testdata/script/a.txtar",
        "testdata/script/c.txtar",
        "testdata/script/d.txtar",
    ] {
        if on_files.get(p) != before.get(p) {
            on.error(format!("the update wrote {p}, whose archive stopped"));
        }
    }
    for p in ["testdata/script/b.txtar", "testdata/script/twice.txtar"] {
        let text = String::from_utf8_lossy(&on.read(p)).into_owned();
        if !text.contains("-- out/echo/rust/values.txt --\n") {
            on.error(format!(
                "the update didn't write echo's case to {p}:\n{text}"
            ));
        }
    }
    let r = on.normal("view-panics-at-once", &threads);
    same(&mut on, &r, &off.normal("view-panics", &[]));
    off.finish();
    on.finish();
}
