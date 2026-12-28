// Ported from github.com/sdboyer/hypercase/concurrent_test.go.
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

//! A package that registers hypercase::concurrent_inputs runs a corpus's
//! inputs at once.

mod common;

use common::*;
use hypercase::internal::diff;
use hypercase::records::Record;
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
