// Ported from github.com/sdboyer/hypercase/concurrent_test.go.
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

//! A package that registers hypercase::concurrent_inputs runs a corpus's
//! inputs at once.

mod common;

use common::*;
use hypercase::internal::diff;
use hypercase::records::{Record, Status};
use hypercase_selftest::fixtures::FIXTURE_UPDATE;
use hypercase_selftest::sandbox::{rust_checks, rust_harness};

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
/// runs a corpus's inputs at once. The hypercases of a and b each wait at a
/// meeting until both have come, which they can only where their inputs
/// run at once. Then a's hypercase fails, and each hypercase writes its values and
/// its stderr: each hypercase's messages are its own, and the update writes b's
/// hypercase, to b's archive alone, and nothing of a's, whose hypercase fails.
#[test]
fn test_concurrent_inputs_meet() {
    run("TestConcurrentInputsMeet", || {
        let mut s = sandbox("TestConcurrentInputsMeet", "concurrent-meet");
        let (a, b) = (
            s.read("testdata/script/a.txtar"),
            s.read("testdata/script/b.txtar"),
        );
        let own = |s: &mut Sandbox, r: &Run| {
            let got = messages_of(r, "script/a/echo");
            if !got.contains("a fails on purpose") {
                s.error(format!("a's hypercase doesn't say it fails:\n{got}"));
            }
            let got = messages_of(r, "script/b/echo");
            if got.contains("a fails on purpose") || got.contains("written by a") {
                s.error(format!("b's hypercase says what a's hypercase did:\n{got}"));
            }
        };
        let r = s.normal("concurrent-meet", &["--test-threads=2"]);
        s.fails(&r, &["a fails on purpose"]);
        own(&mut s, &r);
        let r = s.update("concurrent-meet", &["--test-threads=2"]);
        s.fails(&r, &["a fails on purpose"]);
        own(&mut s, &r);
        s.same("testdata/script/a.txtar", &a);
        s.same("testdata/script/b.txtar", &b);
        s.cat_input("testdata/script/b.txtar");
        let dir = rust_harness(".");
        s.bytes_are(&format!("{dir}script/b.hypercase/out/echo/stderr.txt"), "written by b\n");
        for p in s.files_under(&format!("{dir}script/b.hypercase")) {
            if String::from_utf8_lossy(&s.read(&p)).contains("written by a") {
                s.error(format!("the update wrote what a's hypercase did to b's file {p}"));
            }
        }
        s.none_match("/script/a.hypercase/", "the update writes nothing of a's hypercase, which fails");
        let r = s.normal("concurrent-meet", &["--test-threads=2"]);
        s.fails(&r, &["a fails on purpose"]);
        own(&mut s, &r);
        s.done();
    });
}

/// TestConcurrentInputsAsOneAtATime: a package that runs its inputs at once
/// gives each hypercase the messages, and writes the files, that the package
/// that runs them one at a time does, byte for byte, in normal runs and
/// updates, and gives its run's own messages in the same order: the
/// root-package check's before the hypercases, an update's note, and the corpus
/// check's after them. The corpus's archives fail, write and are marked by
/// gaps in each way the run tells apart, with hand-written variants and
/// perturbations' variants, which run in order after their base.
///
/// Go compares the runs' output by test, since go test prints the messages
/// of tests that run at once in the order they give them; the Rust run
/// reports its hypercases in the order a run of one input at a time does, so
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
        let gone = format!(
            "{}script/calm.hypercase/out/gone/ is left by an update, and no update of the package writes it any longer: the package owns no test gone over testdata/script/.",
            rust_harness(".")
        );
        on.fails(
            &r,
            &[
                "echo fails on purpose",
                &gone,
                "out/echo/values.txt has no golden.",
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
        on.cat_input("testdata/script/new.txtar");
        on.cat(&rust_checks(".", "hypercases"));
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
/// after d's base's hypercases. b, and d's base and its variant w, are plain.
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

/// A run's record stream, with each message that gives a panic's stack cut
/// to its first line, since a stack differs from thread to thread.
fn unstacked(r: &Run) -> Vec<Record> {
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
}

/// Checks that `r`, a run of a package that runs its inputs at once, gives
/// the records and the status that `one`, its twin's run one input at a
/// time, gives, as [`unstacked`] gives them.
fn same_run(on: &mut Sandbox, r: &Run, one: &Run) {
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
}

/// Checks that the files of `on`, whose package runs its inputs at once,
/// are those of `off`, whose package runs them one at a time, byte for
/// byte.
fn same_files(on: &mut Sandbox, off: &Sandbox) {
    let (on_files, off_files) = (on.snapshot(), off.snapshot());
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

/// Checks that the test at `path` failed with the panic `panic`, as
/// libtest-mimic gives it.
fn panicked_in(on: &mut Sandbox, r: &Run, path: &str, panic: &str) {
    let failed = format!("---- {path} ----\ntest panicked: {panic}\n");
    if !r.output.contains(&failed) {
        on.error(format!(
            "{path} didn't fail with the panic {panic:?}:\n{}",
            r.output
        ));
    }
}

/// A corpus type's from_view that panics fails the input it panicked on,
/// and so its archive, and nothing after it in the archive runs: each later
/// hypercase skips, and so does each later variant, saying why, and an update
/// writes nothing of the archive. The run goes on with the next archive.
/// The view of a, the first archive, panics, as does that of c, a later
/// one, and that of d's variant v, after d's base's hypercase ran. A package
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
    let ty = "hypercase_selftest::fixtures::concurrent::ViewPanics";
    let panicked = |input: &str, text: &str| {
        format!("The corpus type {ty}'s from_view panicked on {input}: {text}")
    };
    let skipped = |test: &str, input: &str| {
        format!(
            "{test}'s hypercase doesn't run, since the corpus type {ty}'s from_view panicked on {input}."
        )
    };
    let threads = ["--test-threads=4"];
    let r = on.normal("view-panics-at-once", &threads);
    same_run(&mut on, &r, &off.normal("view-panics", &[]));
    let before = on.snapshot();
    let r = on.update("view-panics-at-once", &threads);
    same_run(&mut on, &r, &off.update("view-panics", &[]));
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
    same_files(&mut on, &off);
    let on_files = on.snapshot();
    let dir = rust_harness(".");
    for name in ["a", "c", "d"] {
        let (p, files) = (
            format!("testdata/script/{name}.txtar"),
            format!("{dir}script/{name}.hypercase"),
        );
        let wrote = |f: &String| f == &p || f == &files;
        if on_files.iter().filter(|(f, _)| wrote(f)).ne(before.iter().filter(|(f, _)| wrote(f))) {
            on.error(format!("the update wrote {p}'s files, whose archive stopped"));
        }
    }
    for name in ["b", "twice"] {
        let p = format!("{dir}script/{name}.hypercase/out/echo/values.txt");
        if !on.exists(&p) {
            on.error(format!("the update didn't write echo's hypercase of {name}: {p}"));
        }
    }
    let r = on.normal("view-panics-at-once", &threads);
    same_run(&mut on, &r, &off.normal("view-panics", &[]));
    off.finish();
    on.finish();
}

/// The archives of testdata/export/ that
/// [`test_product_view_panic_fails_its_hypercase`] adds: import makes of a a product
/// whose view panics, and of b one whose view doesn't.
const PRODUCT_PANICS: &[(&str, &str)] = &[
    (
        "testdata/export/a.txtar",
        "plain prints a's values, and the view of import's product of a panics.\n-- in/do/out/values.txt --\nA1 a\n-- in/import/out/do/out/values.txt --\nA2 a\n-- in/import/out/view/panics --\nthe view of a's product panics\n",
    ),
    (
        "testdata/export/b.txtar",
        "plain prints b's values, and echo those of import's product of b.\n-- in/do/out/values.txt --\nB1 b\n-- in/import/out/do/out/values.txt --\nB2 b\n",
    ),
];

/// A file morphism's product type whose from_view panics fails the hypercase
/// that asks for the product's value, as a hypercase that panics fails, and
/// nothing else: the input's other hypercases run, and an update writes the
/// archive. In the update, echo asks first, so it fails, and import, whose
/// run made the product, passes, and the update writes its product; in the
/// normal run after it, each of them reads the product, and fails. plain,
/// over the export, passes in each. A package that runs its inputs at once
/// gives the records one that runs them one at a time gives, in normal runs
/// and updates, and its updates write the same files. Go has no
/// counterpart: hypercase makes a Go product's value itself. The test has
/// no transcript: it fails on any error it notes.
#[test]
fn test_product_view_panic_fails_its_hypercase() {
    let test = "TestProductViewPanicFailsItsHypercase";
    let (mut on, mut off) = (sandbox(test, "basic"), sandbox(test, "basic"));
    for s in [&mut on, &mut off] {
        for (path, text) in PRODUCT_PANICS {
            s.write(path, text.as_bytes(), "an archive of the test's");
        }
    }
    let threads = ["--test-threads=4"];
    let r = on.normal("product-panics-at-once", &threads);
    same_run(&mut on, &r, &off.normal("product-panics", &[]));
    let r = on.update("product-panics-at-once", &threads);
    same_run(&mut on, &r, &off.update("product-panics", &[]));
    panicked_in(
        &mut on,
        &r,
        "export/a/echo",
        "the view of a's product panics",
    );
    for (path, status) in [
        ("export/a/echo", Status::Fail),
        ("export/a/import", Status::Pass),
        ("export/a/plain", Status::Pass),
        ("export/b/echo", Status::Pass),
        ("export/b/import", Status::Pass),
        ("export/b/plain", Status::Pass),
    ] {
        on.result(&r, path, status);
    }
    same_files(&mut on, &off);
    for (p, name, want) in [
        ("testdata/export/a.txtar", "out/plain/rust/values.txt", Some("A1 a\n")),
        ("testdata/export/a.txtar", "via/import/rust/view/panics", None),
        ("testdata/export/b.txtar", "out/echo/rust/values.txt", Some("B2 b\n")),
    ] {
        let merged = on.merged(p);
        match merged.section(name) {
            Some(got) if want.is_none_or(|w| got == w.as_bytes()) => {}
            got => on.error(format!(
                "the update didn't write {name} of {p}, {want:?}: it has {:?}",
                got.map(String::from_utf8_lossy)
            )),
        }
    }
    let r = on.normal("product-panics-at-once", &threads);
    same_run(&mut on, &r, &off.normal("product-panics", &[]));
    for path in ["export/a/echo", "export/a/import"] {
        panicked_in(&mut on, &r, path, "the view of a's product panics");
    }
    on.result(&r, "export/a/plain", Status::Pass);
    off.finish();
    on.finish();
}

/// What [`test_stale_variant_view_panic_fails_its_hypercase`] changes of
/// testdata/script/e.txtar's base, once an update has written panicky's
/// variant of it: its values, and tr/panics, so the variant panicky makes
/// now panics, and its committed inputs are stale.
const STALE: (&str, &str) = (
    "-- in/do/out/values.txt --\nE1 e\n",
    "-- in/do/out/values.txt --\nE2 e\n-- in/tr/panics --\nthe view panicky makes of e panics\n",
);

/// A perturbation's variant whose committed inputs differ from what the
/// perturbation makes now, on which the corpus type's from_view panics: a
/// normal run, which reads the committed inputs, fails the variant's hypercase
/// where it tells what the update does with it, and so stages what the
/// perturbation makes, as a hypercase that panics fails; an update, which reads
/// what the perturbation makes, stops the archive, as on any input's view
/// that panics. A package that runs its inputs at once gives the records
/// one that runs them one at a time gives, and its updates write the same
/// files. Go has no counterpart: hypercase makes a Go corpus type's value
/// itself. The test has no transcript: it fails on any error it notes.
#[test]
fn test_stale_variant_view_panic_fails_its_hypercase() {
    let test = "TestStaleVariantViewPanicFailsItsHypercase";
    let e = "testdata/script/e.txtar";
    let (mut on, mut off) = (sandbox(test, "basic"), sandbox(test, "basic"));
    for s in [&mut on, &mut off] {
        s.write(
            e,
            format!("echo prints e's values.\n{}", STALE.0).as_bytes(),
            "an archive of the test's",
        );
    }
    let threads = ["--test-threads=4"];
    let r = on.update("panicky-at-once", &threads);
    same_run(&mut on, &r, &off.update("panicky", &[]));
    on.passes(&r);
    for s in [&mut on, &mut off] {
        let text = String::from_utf8_lossy(&s.read(e)).into_owned();
        let stale = text.replacen(STALE.0, STALE.1, 1);
        s.write(
            e,
            stale.as_bytes(),
            "its base changed, so its variant's inputs are stale",
        );
    }
    let r = on.normal("panicky-at-once", &threads);
    same_run(&mut on, &r, &off.normal("panicky", &[]));
    on.fails(
        &r,
        &["panicky's variant of the base differs from its committed inputs:\nperturbation/panicky/in/view/panics is new"],
    );
    panicked_in(
        &mut on,
        &r,
        "script/e/perturbation/panicky/rust/echo",
        "the view panicky makes of e panics",
    );
    let before = on.snapshot();
    let r = on.update("panicky-at-once", &threads);
    same_run(&mut on, &r, &off.update("panicky", &[]));
    on.fails(
        &r,
        &["The corpus type hypercase_selftest::fixtures::concurrent::ViewPanics's from_view panicked on script/e/perturbation/panicky/rust: the view panicky makes of e panics"],
    );
    on.result(&r, "script/e/perturbation/panicky/rust/echo", Status::Skip);
    same_files(&mut on, &off);
    let files = format!("{}script/e.hypercase", rust_harness("."));
    let wrote = |f: &String| f == e || f == &files;
    if on.snapshot().iter().filter(|(f, _)| wrote(f)).ne(before.iter().filter(|(f, _)| wrote(f))) {
        on.error(format!("the update wrote {e}'s files, whose archive stopped"));
    }
    off.finish();
    on.finish();
}
