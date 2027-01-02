// Ported from github.com/sdboyer/hypercase/step3_test.go (14b8f25f).
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

//! Step 3: archives.
//!
//! Go's TestTRunOffGoroutine has no counterpart: hypercase's T has no
//! T.Run, as its compile_fail doctest shows. Go's TestRunCantSkip and
//! TestTAfterReturn can't be written so that they pass, and pending.txt
//! lists them, by the reason form.

mod common;

use common::*;
use hypercase_selftest::sandbox::{drop_sections, insert, rust_harness, set};

#[test]
fn test_matching_golden_passes() {
    run("TestMatchingGoldenPasses", || {
        let mut s = sandbox("TestMatchingGoldenPasses", "basic");
        let r = s.normal("echo", &[]);
        s.passes(&r);
        s.done();
    });
}

#[test]
fn test_newline_and_line_ending_differ() {
    run("TestNewlineAndLineEndingDiffer", || {
        let mut s = sandbox("TestNewlineAndLineEndingDiffer", "newline");
        let r = s.normal("echo", &[]);
        s.fails(&r, &[r#"+ "A1 6\r""#]);
        s.result(&r, "script/extra-newline/echo", Status::Fail);
        s.result(&r, "script/line-ending/echo", Status::Fail);
        s.done();
    });
}

#[test]
fn test_missing_golden() {
    run("TestMissingGolden", || {
        let mut s = sandbox("TestMissingGolden", "missing-golden");
        let before = s.read("testdata/script/twice.txtar");
        let r = s.normal("echo", &[]);
        s.fails(
            &r,
            &[
                "out/echo/values.txt has no golden.",
                "Run FIXTURE_UPDATE_GOLDEN=1 cargo test --workspace to write it",
            ],
        );
        s.same("testdata/script/twice.txtar", &before);
        let r = s.update("echo", &[]);
        s.passes(&r);
        s.same("testdata/script/twice.txtar", &before);
        s.cat_input("testdata/script/twice.txtar");
        let r = s.normal("echo", &[]);
        s.passes(&r);
        s.done();
    });
}

#[test]
fn test_changed_output() {
    run("TestChangedOutput", || {
        let mut s = sandbox("TestChangedOutput", "changed");
        let before = s.read("testdata/script/twice.txtar");
        let r = s.normal("echo", &[]);
        s.fails(
            &r,
            &[
                "out/echo/values.txt differs (-golden +got):",
                "- B1 3\n",
                "+ B1 3.0\n",
                "If the change is intended, run FIXTURE_UPDATE_GOLDEN=1 cargo test --workspace and read the diff before committing.",
            ],
        );
        // The message names the input and the test, with both descriptions.
        s.contains(
            &r,
            &[
                "script/twice: A1 is twice B1, and the code now prints B1 as a decimal.\n",
                "echo: Does what the input's do/ tree says.\n",
            ],
        );
        // The message reads the same in another process.
        let again = s.normal("echo", &[]);
        if again.records != r.records {
            s.error(format!(
                "a second process gave other records:\n{:#?}\nthen:\n{:#?}",
                r.records, again.records
            ));
        }
        let u = s.update("echo", &[]);
        s.passes(&u);
        s.same("testdata/script/twice.txtar", &before);
        s.cat_input("testdata/script/twice.txtar");
        let r = s.normal("echo", &[]);
        s.passes(&r);
        s.done();
    });
}

/// The error a test writes is its hypercase's error.txt, which an update writes
/// like any other output. The error fails nothing: what it means is the
/// test's to decide.
#[test]
fn test_error_is_written() {
    run("TestErrorIsWritten", || {
        let mut s = sandbox("TestErrorIsWritten", "error");
        let r = s.normal("echo", &[]);
        s.fails(
            &r,
            &[
                "out/echo/values.txt differs",
                "out/echo/error.txt has no golden.",
            ],
        );
        let r = s.update("echo", &[]);
        s.passes(&r);
        s.cat_input("testdata/script/negative.txtar");
        s.bytes_are(
            &format!("{}script/negative.hypercase/out/echo/error.txt", rust_harness(".")),
            "A1: unexpected \"-\"\n",
        );
        let r = s.normal("echo", &[]);
        s.passes(&r);
        s.done();
    });
}

#[test]
fn test_panic_fails_its_hypercase() {
    run("TestPanicFailsItsHypercase", || {
        let mut s = sandbox("TestPanicFailsItsHypercase", "panic");
        let r = s.normal("echo", &[]);
        s.fails(&r, &["echo panicked: index out of range"]);
        s.result(&r, "script/boom/echo", Status::Fail);
        s.result(&r, "script/calm/echo", Status::Pass);
        let boom = s.read("testdata/script/boom.txtar");
        let r = s.update("echo", &[]);
        s.fails(
            &r,
            &["echo panicked: index out of range\nFix the code. An update writes nothing for this hypercase."],
        );
        s.same("testdata/script/boom.txtar", &boom);
        // Marked as a known gap, the hypercase is written: its error.txt is
        // the panic's value, then the function it came from, with no stack,
        // the same from any process.
        let mut marked = boom;
        marked.extend_from_slice(
            b"-- gaps --\necho/rust Panics on a panic tree. Waits on sheets#9.\n",
        );
        s.write(
            "testdata/script/boom.txtar",
            &marked,
            "mark the hypercase as a known gap",
        );
        let r = s.update("echo", &[]);
        s.passes(&r);
        s.cat_input("testdata/script/boom.txtar");
        let boom_dir = format!("{}script/boom.hypercase", rust_harness("."));
        let error_txt = format!("{boom_dir}/out/echo/error.txt");
        const RECORDED: &str = "index out of range\nin hypercase_selftest::fixtures::run_steered\n";
        s.bytes_are(&error_txt, RECORDED);
        let mut again = sandbox("TestPanicFailsItsHypercase", "panic");
        again.write(
            "testdata/script/boom.txtar",
            &marked,
            "mark the hypercase as a known gap",
        );
        again.update("echo", &[]);
        let (a, b) = (files_in(&s, &boom_dir), files_in(&again, &boom_dir));
        if a != b {
            s.error(format!(
                "two processes wrote different files:\n{a:?}\nand:\n{b:?}"
            ));
        }
        again.finish();
        let r = s.normal("echo", &[]);
        s.passes(&r);
        // A gap whose error.txt has the panic's value alone, as hypercase
        // wrote it before error.txt named the function: the file differs
        // from the run's, so the gap fails, and the update leaves it.
        // Deleting the hypercase's files lets the update write them again.
        s.write(
            &error_txt,
            b"index out of range\n",
            "the panic's value alone",
        );
        let value_alone = "Its committed files record today's behavior, and the run now produces different ones:\nout/echo/error.txt differs (-committed +got):\n  index out of range\n+ in hypercase_selftest::fixtures::run_steered\n";
        let r = s.normal("echo", &[]);
        s.fails(&r, &[value_alone]);
        s.result(&r, "script/boom/echo", Status::Fail);
        let r = s.update("echo", &[]);
        s.fails(&r, &[value_alone]);
        s.result(&r, "script/boom/echo", Status::Fail);
        s.bytes_are(&error_txt, "index out of range\n");
        for m in s.packed(&boom_dir).into_keys() {
            if m.starts_with("out/echo/") {
                s.remove(&format!("{boom_dir}/{m}"), "delete the hypercase's files");
            }
        }
        let r = s.update("echo", &[]);
        s.passes(&r);
        s.bytes_are(&error_txt, RECORDED);
        // The same value, panicked from another function: error.txt
        // differs, and the gap fails, in a normal run and in the update,
        // which leaves the file as it was.
        s.edit(
            "testdata/script/boom.txtar",
            "move the panic to another function",
            |a| {
                drop_sections("in/do/panic")(a);
                insert("in/do/panic-deeper", "index out of range\n", "gaps")(a);
            },
        );
        let moved = "Its committed files record today's behavior, and the run now produces different ones:\nout/echo/error.txt differs (-committed +got):\n  index out of range\n- in hypercase_selftest::fixtures::run_steered\n+ in hypercase_selftest::fixtures::panic_deeper";
        let r = s.normal("echo", &[]);
        s.fails(&r, &[moved]);
        s.result(&r, "script/boom/echo", Status::Fail);
        let r = s.update("echo", &[]);
        s.fails(&r, &[moved]);
        s.result(&r, "script/boom/echo", Status::Fail);
        s.bytes_are(&error_txt, RECORDED);
        s.done();
    });
}

#[test]
fn test_framework_names_fail() {
    run("TestFrameworkNamesFail", || {
        let mut s = sandbox("TestFrameworkNamesFail", "framework-names");
        let before = s.read("testdata/script/names.txtar");
        let r = s.normal("echo", &[]);
        for name in ["error.txt", "inputs", "outcome", "stderr.txt", "stdout.txt"] {
            s.contains(
                &r,
                &[&format!(
                    "The test wrote a file at {name}, a name the framework owns under out/echo/."
                )],
            );
        }
        // No update writes the hypercase, so no file of it is one to write.
        s.lacks(&r, &["has no golden"]);
        let r = s.update("echo", &[]);
        s.fails(&r, &[]);
        s.same("testdata/script/names.txtar", &before);
        s.done();
    });
}

/// A hypercase whose outputs an update won't write, for any of the reasons the
/// run gives, fails on that reason first. A file of it with no golden isn't
/// asked for, and one that differs from its golden says to fix the
/// problems above first, and that an update writes nothing for the hypercase.
/// An orphan is reported as in any other case.
#[test]
fn test_unwritable_hypercase() {
    run("TestUnwritableHypercase", || {
        let mut s = sandbox("TestUnwritableHypercase", "basic");
        s.remove(
            "testdata/script/twice.txtar",
            "leave only the unwritable hypercases",
        );
        let causes: &[(&str, &str, &str, &str)] = &[
            (
                "framework",
                "The run returns an output at a name the framework owns.",
                "-- in/do/out/outcome --\nx\n",
                "The test wrote a file at outcome, a name the framework owns under out/echo/.",
            ),
            (
                "doubled",
                "The run returns two outputs at one path.",
                "-- in/do/twice/b.txt --\nx\n",
                "The test wrote two files at b.txt.",
            ),
            (
                "up",
                "The run returns an output outside its hypercase's directory.",
                "-- in/do/up/b.txt --\nx\n",
                r#"The test wrote a file at "../b.txt", which is not a valid slash path under out/echo/."#,
            ),
            (
                "via",
                "The run returns an output under via/.",
                "-- in/do/out/via/echo/b.txt --\nx\n",
                "The test wrote a file at via/echo/b.txt, under via/, where an inputs file names a file morphism's product.",
            ),
            (
                "render",
                "RenderError panics on the run's error.",
                "-- in/do/error --\nboom\n-- in/render/panic --\nrender boom\n",
                "The project's RenderError panicked on echo's error: render boom",
            ),
            (
                "render-nonl",
                "RenderError gives the run's error with no final newline.",
                "-- in/do/error --\nboom\n-- in/render/nonl --\n",
                r#"The project's RenderError returned "rendered: boom" for echo's error, which doesn't end with a newline."#,
            ),
            (
                "conflict",
                "The run returns c.txt, and c.txt/d below it.",
                "-- in/do/extranl/c.txt/d --\nx\n-- in/do/out/c.txt --\nx\n",
                "out/echo/c.txt can't be written: it is also the directory of out/echo/c.txt/d.",
            ),
            (
                "undeclared",
                "The run returns an output no declaration matches.",
                "-- in/do/out/notes.txt --\nx\n",
                "out/echo/notes.txt is not declared.",
            ),
            (
                "matched",
                "The run returns an output two declarations match.",
                "-- in/do/out/a.txt --\nx\n",
                "out/echo/a.txt matches two of echo's output declarations, ?.txt and a.txt.",
            ),
        ];
        let mut want = Vec::new();
        for (name, comment, input, w) in causes {
            s.write(
                &format!("testdata/script/{name}.txtar"),
                format!("{comment}\n{input}-- in/do/out/values.txt --\nA1 6\n").as_bytes(),
                "a hypercase the run can't write, which also gives values.txt",
            );
            want.push(format!(
                "script/{name}: {comment}\n    echo: Does what the input's do/ tree says."
            ));
            want.push(w.to_string());
        }
        let want: Vec<&str> = want.iter().map(String::as_str).collect();
        let committed = |s: &Sandbox| -> Vec<Vec<u8>> {
            causes
                .iter()
                .map(|c| s.read(&format!("testdata/script/{}.txtar", c.0)))
                .collect()
        };
        let same = |s: &mut Sandbox, committed: &[Vec<u8>]| {
            for (c, data) in causes.iter().zip(committed) {
                s.same(&format!("testdata/script/{}.txtar", c.0), data);
            }
        };
        let mut kept = committed(&s);
        // The update writes the registry, and nothing for these hypercases.
        let r = s.update("unwritable", &[]);
        s.fails(&r, &want);
        same(&mut s, &kept);
        let r = s.normal("unwritable", &[]);
        s.fails(&r, &want);
        s.lacks(&r, &["has no golden"]);
        for (name, ..) in causes {
            s.edit(
                &format!("testdata/script/{name}.txtar"),
                "commit a values.txt the run no longer gives",
                set("out/echo/rust/values.txt", "A1 7\n"),
            );
        }
        kept = committed(&s);
        let differs = "out/echo/values.txt differs (-golden +got):\n- A1 7\n+ A1 6\nFix the problems above first. An update writes nothing for this hypercase.";
        let r = s.normal("unwritable", &[]);
        s.fails(&r, &want);
        let n = r.count(differs);
        if n != causes.len() {
            s.error(format!(
                "{n} hypercases say their values.txt differs, and the update writes nothing for them, want {}:\n{}",
                causes.len(),
                r.text()
            ));
        }
        s.lacks(&r, &["has no golden", "If the change is intended"]);
        let r = s.update("unwritable", &[]);
        s.fails(&r, &want);
        same(&mut s, &kept);
        // An orphan is still reported, in every run: no update removes a file,
        // so a person deletes it, whatever keeps the update from the hypercase.
        for (name, ..) in causes {
            s.edit(
                &format!("testdata/script/{name}.txtar"),
                "commit a file the run doesn't give",
                insert("out/echo/rust/g.txt", "x\n", "out/echo/rust/values.txt"),
            );
        }
        kept = committed(&s);
        let orphan = "out/echo/g.txt is an output the run no longer produces.";
        for update in [false, true] {
            let r = s.run(".", "unwritable", update, &[]);
            s.fails(&r, &want);
            let n = r.count(orphan);
            if n != causes.len() {
                s.error(format!(
                    "{n} hypercases say g.txt is an output the run no longer produces, want {}:\n{}",
                    causes.len(),
                    r.text()
                ));
            }
        }
        same(&mut s, &kept);
        s.done();
    });
}

#[test]
fn test_failed_test_writes_nothing() {
    run("TestFailedTestWritesNothing", || {
        let mut s = sandbox("TestFailedTestWritesNothing", "fatal");
        let before = s.read("testdata/script/fatal.txtar");
        let r = s.normal("echo", &[]);
        s.fails(&r, &["the fixture's database won't start"]);
        let r = s.update("echo", &[]);
        s.fails(
            &r,
            &["echo failed:\n  the fixture's database won't start\nFix the code or the test. An update writes nothing for this hypercase."],
        );
        s.same("testdata/script/fatal.txtar", &before);
        s.done();
    });
}

#[test]
fn test_nothing_scrubs_output() {
    let mut s = sandbox("TestNothingScrubsOutput", "tempdir");
    let r = s.update("echo", &[]);
    s.passes(&r);
    let r = s.normal("echo", &[]);
    s.fails(&r, &["out/echo/dir.txt differs"]);
    // The transcript can't hold the temp paths, which change on every run.
    s.reset();
    s.note("an update, then a normal run that fails on dir.txt");
    s.done();
}

#[test]
fn test_orphans() {
    run("TestOrphans", || {
        let mut s = sandbox("TestOrphans", "orphans");
        let gone = s.read("testdata/script/gone.txtar");
        let quiet = s.read("testdata/script/quiet.txtar");
        let want = [
            "out/echo/old.txt is an output the run no longer produces.",
            "out/echo/error.txt records an error, but the run has none.",
            "out/echo/stdout.txt records output, but the run wrote nothing to stdout.",
            "out/echo/stderr.txt records output, but the run wrote nothing to stderr.",
            "If not, delete the file by hand; FIXTURE_UPDATE_GOLDEN=1 cargo test --workspace leaves it in place.",
        ];
        // The files of a test the package doesn't own are a stale entry of
        // its harness directory: a normal run fails on them, and the update
        // deletes them. It leaves each orphan of a test the package owns.
        let h = rust_harness(".");
        let other = format!("{h}script/gone.hypercase/out/other/");
        let stale = format!(
            "{other} is left by an update, and no update of the package writes it any longer: the package owns no test other over testdata/script/.\nRun FIXTURE_UPDATE_GOLDEN=1 cargo test --workspace to delete it."
        );
        let r = s.normal("echo", &[]);
        let mut all = want.to_vec();
        all.push(&stale);
        s.fails(&r, &all);
        let r = s.update("echo", &[]);
        s.fails(&r, &want);
        s.lacks(&r, &[&stale]);
        if s.exists(&other) {
            s.error(format!("the update left {other}, a stale entry"));
        }
        for p in [
            "gone.hypercase/out/echo/old.txt",
            "quiet.hypercase/out/echo/error.txt",
            "quiet.hypercase/out/echo/stdout.txt",
            "quiet.hypercase/out/echo/stderr.txt",
        ] {
            if !s.exists(&format!("{h}script/{p}")) {
                s.error(format!(
                    "the update deleted {p}, an orphan of a test the package owns"
                ));
            }
        }
        s.same("testdata/script/gone.txtar", &gone);
        s.same("testdata/script/quiet.txtar", &quiet);
        let r = s.normal("echo", &[]);
        s.fails(&r, &want);
        s.done();
    });
}

/// An update over stale files writes the same files as one over none:
/// stale.txtar and stripped.txtar have the same inputs, and only stale's
/// files are there before the update.
#[test]
fn test_regeneration() {
    run("TestRegeneration", || {
        let mut s = sandbox("TestRegeneration", "regen");
        let r = s.update("echo", &[]);
        s.passes(&r);
        s.cat_input("testdata/script/stale.txtar");
        let h = rust_harness(".");
        let a = files_in(&s, &format!("{h}script/stale.hypercase"));
        let b = files_in(&s, &format!("{h}script/stripped.hypercase"));
        if a != b {
            s.error(format!(
                "updating stale goldens and updating none wrote different files:\n{a:?}\nand:\n{b:?}"
            ));
        }
        s.done();
    });
}

#[test]
fn test_descriptions() {
    run("TestDescriptions", || {
        let mut s = sandbox("TestDescriptions", "descriptions");
        let r = s.normal("echo", &[]);
        s.fails(
            &r,
            &[
                "testdata/script/empty.txtar: the archive has no description",
                "testdata/script/blank.txtar: the archive has no description",
                r#"testdata/script/key-value.txtar: line 2 of the comment is a key: value line, and the comment is prose: "cells: 1""#,
            ],
        );
        // An update writes the hypercases, and the root-package check, which
        // reports the descriptions, runs in the normal run after it.
        let r = s.update("echo", &[]);
        s.passes(&r);
        for name in ["empty", "blank", "key-value"] {
            s.bytes_are(
                &format!("{}script/{name}.hypercase/out/echo/values.txt", rust_harness(".")),
                "A1 6\n",
            );
        }
        s.done();
    });
}

#[test]
fn test_suite_without_description() {
    run("TestSuiteWithoutDescription", || {
        let mut s = sandbox("TestSuiteWithoutDescription", "missing-golden");
        let r = s.update("echo-nodesc", &[]);
        s.fails(&r, &["the suite echo has no description."]);
        s.cat_input("testdata/script/twice.txtar");
        let r = s.normal("echo-nodesc", &[]);
        s.fails(&r, &["the suite echo has no description."]);
        s.done();
    });
}

#[test]
fn test_problems_of_form() {
    run("TestProblemsOfForm", || {
        let mut s = sandbox("TestProblemsOfForm", "form");
        let names = ["duplicate", "paths", "products", "shape", "typo"];
        let before: Vec<Vec<u8>> = names
            .iter()
            .map(|n| s.read(&format!("testdata/script/{n}.txtar")))
            .collect();
        let want = [
            "testdata/script/typo.txtar has problems of form, so no test runs on it, and no update writes its files:\n",
            "ni/do/out/values.txt: ni is not one of the framework's top-level names",
            "via/A1: a product belongs under its morphism and the language of the hypercase that ran it, as via/<morphism>/<lang>/<tree>/<file>",
            "via/import/rust/A1: a product's file belongs in a tree, as via/import/rust/<tree>/<file>",
            "via/import/rust/params/x: the tree name params is reserved in every input view, a product's included",
            "in/do/out/values.txt: the section appears twice",
            "in/../x: the name is not a valid slash path",
            "in//x: the name is not a valid slash path",
            "in/A1: an input belongs in a tree",
            "out/values.txt: an output belongs under its test",
            "in/do/out/values.txt: it is also the directory of in/do/out/values.txt/x",
        ];
        let r = s.normal("echo", &[]);
        s.fails(&r, &want);
        s.no_result(&r, "script/typo/echo");
        s.lacks(&r, &["script/typo/echo"]);
        // The package runs no hypercase of an archive with a problem of form, and
        // leaves the report to the root-package check.
        let u = s.update("echo", &[]);
        s.passes(&u);
        s.contains(
            &u,
            &["testdata/script/typo.txtar has problems of form, so no test runs on it, and no update writes its files. The root-package check reports them."],
        );
        for (n, data) in names.iter().zip(&before) {
            s.same(&format!("testdata/script/{n}.txtar"), data);
        }
        s.done();
    });
}

/// A hypercase's files, the framework's included, can't hold a file that is
/// also the directory of another, which no archive can hold.
#[test]
fn test_outputs_file_and_directory() {
    run("TestOutputsFileAndDirectory", || {
        let mut s = sandbox("TestOutputsFileAndDirectory", "file-dir");
        let stream = s.read("testdata/script/stream.txtar");
        let outputs = s.read("testdata/script/outputs.txtar");
        let want = [
            "out/echo/stdout.txt can't be written: it is also the directory of out/echo/stdout.txt/a.\nFix the code. An update writes nothing for this hypercase.",
            "out/echo/a.txt can't be written: it is also the directory of out/echo/a.txt/b.\nFix the code. An update writes nothing for this hypercase.",
        ];
        let r = s.normal("nested", &[]);
        s.fails(&r, &want);
        s.lacks(&r, &["has no golden"]);
        let r = s.update("nested", &[]);
        s.fails(&r, &want);
        s.same("testdata/script/stream.txtar", &stream);
        s.same("testdata/script/outputs.txtar", &outputs);
        let r = s.normal("nested", &[]);
        s.fails(&r, &want);
        s.done();
    });
}

/// A test that skips its hypercase fails it: a probe decides which inputs are
/// for a suite.
///
/// hypercase's T has no way to skip a hypercase, as its compile_fail doctest
/// shows, so the fixture's do/skip, which Go's test gives to t.Skip, is no
/// instruction here, and the run fails on it as on any file that isn't
/// one, with another message: pending.txt lists the test, by the reason
/// form.
#[test]
fn test_run_cant_skip() {
    run("TestRunCantSkip", || {
        let mut s = sandbox("TestRunCantSkip", "skip");
        let r = s.normal("echo", &[]);
        s.fails(
            &r,
            &["The test skipped its hypercase: not today.\nA test can't skip a hypercase: a probe decides which inputs are for a suite."],
        );
        s.result(&r, "script/skip/echo", Status::Fail);
        s.done();
    });
}

/// A test that writes two errors, or asks Has of no flaw, misuses T, a
/// fault of its hypercase; and one that fails through Fail fails with no
/// message, which says so. Each fails its hypercase, and the update writes
/// nothing for it. A test that fails and misuses T has its failure reported
/// beside the misuse.
///
/// Go's subtest, subtest-marked and parallel call T.Run and T.Parallel,
/// which hypercase's T has none of, and its nil-error writes a nil error,
/// which T's write_error takes none of, as the compile_fail doctests of
/// hypercase's T show: the rewrite table drops their hypercases.
#[test]
fn test_t_misuse() {
    run("TestTMisuse", || {
        let mut s = sandbox("TestTMisuse", "basic");
        let misuses: &[(&str, &str, &str)] = &[
            (
                "error-twice",
                "-- in/do/error-twice --\nA1: unexpected \"-\"\n",
                "The test called WriteError twice, and a hypercase has one error.txt.\nFix the test: write the error the code under test returned, once. An update writes nothing for this hypercase.",
            ),
            (
                "has-none",
                "-- in/do/has-none --\nyes\n",
                "The test called Has with no flaw.\nFix the test: give Has the flaws it reads. An update writes nothing for this hypercase.",
            ),
            (
                "fail",
                "-- in/do/fail --\nyes\n",
                "echo failed, with no message.\nFix the code or the test. An update writes nothing for this hypercase.",
            ),
            (
                "fail-and-misuse",
                "-- in/do/errorf --\nwrong value\n-- in/do/has-none --\nyes\n",
                "The test called Has with no flaw.\nFix the test: give Has the flaws it reads. An update writes nothing for this hypercase.\necho failed too:\n  wrong value\nFix the code or the test. An update writes nothing for this hypercase.",
            ),
            (
                "fail-only-and-misuse",
                "-- in/do/fail --\nyes\n-- in/do/has-none --\nyes\n",
                "The test called Has with no flaw.\nFix the test: give Has the flaws it reads. An update writes nothing for this hypercase.\necho failed too, with no message.\nFix the code or the test. An update writes nothing for this hypercase.",
            ),
        ];
        let mut want = Vec::new();
        for (name, instruction, w) in misuses {
            s.write(
                &format!("testdata/script/{name}.txtar"),
                format!("{}{instruction}", misuse_about(name)).as_bytes(),
                "a hypercase whose test misuses T, or fails with no message",
            );
            want.push(*w);
        }
        let r = s.update("echo", &[]);
        s.fails(&r, &want);
        for (name, ..) in misuses {
            s.result(&r, &format!("script/{name}/echo"), Status::Fail);
        }
        for (name, instruction, _) in misuses {
            s.same(
                &format!("testdata/script/{name}.txtar"),
                format!("{}{instruction}", misuse_about(name)).as_bytes(),
            );
        }
        let r = s.normal("echo", &[]);
        s.fails(&r, &want);
        for (name, ..) in misuses {
            s.result(&r, &format!("script/{name}/echo"), Status::Fail);
        }
        s.done();
    });
}

/// The description of test_t_misuse's input of an instruction.
fn misuse_about(name: &str) -> String {
    match name {
        "fail" => "A test that fails with no message.\n".to_owned(),
        "fail-and-misuse" | "fail-only-and-misuse" => {
            "A test that fails, and misuses T.\n".to_owned()
        }
        _ => format!("A test that misuses T: {name}.\n"),
    }
}

/// A test may fail, read flaws and write to stderr from threads it
/// starts: T takes each call whole. A known gap records every failure,
/// and its stderr.txt every write.
#[test]
fn test_t_concurrent() {
    run("TestTConcurrent", || {
        let mut s = sandbox("TestTConcurrent", "expected");
        let fanout = "testdata/script/fanout.txtar";
        s.write(
            fanout,
            b"A test that fans out to goroutines.\n-- gaps --\necho/rust Fails from goroutines of its own, as it should.\n-- in/do/concurrent --\nraced\n",
            "a hypercase whose test fails from goroutines",
        );
        let r = s.update("judged", &[]);
        s.passes(&r);
        s.has_sections(
            fanout,
            &[
                ("out/echo/rust/failure", &"raced\n".repeat(1024)),
                ("out/echo/rust/stderr.txt", &".\n".repeat(1024)),
                ("out/echo/rust/outcome", "failed\n"),
            ],
            &[],
        );
        let r = s.normal("judged", &[]);
        s.passes(&r);
        s.done();
    });
}

/// A test's cleanups run once its run has ended, however it ended, last
/// registered first, before the hypercase's verdict is made, so a failure in one
/// fails the hypercase. A cleanup's fatal ends only that cleanup. The first
/// panic, the run's or a cleanup's, is the hypercase's, and a later one a fault
/// that names both.
///
/// Go's timed reads the test's Context, which hypercase's T has none of;
/// its exitpanic, exits, exitfailed, tbfailed, exitfail, exitfatal and
/// exitskip call a runtime.Goexit T didn't make, which Rust has no
/// counterpart of; its misusepanic and misusexit call T.Parallel, which
/// hypercase's T has none of; and its tbexit, tbleak, tbskip, tbskipped and
/// tbpanic call the FailNow, SkipNow or Errorf of the testing.TB T embeds,
/// which hypercase's T doesn't: the rewrite table drops their hypercases.
#[test]
fn test_t_cleanup() {
    run("TestTCleanup", || {
        let mut s = sandbox("TestTCleanup", "basic");
        let cases = [
            (
                "leaky",
                "A test whose cleanup finds a leak.",
                "-- in/do/cleanup --\nleaked\n",
            ),
            (
                "ordered",
                "A test with three cleanups.",
                "-- in/do/cleanup-order --\nyes\n",
            ),
            (
                "fatal",
                "A test that calls Fatal after it registers a cleanup.\n-- gaps --\necho/rust Fails, as it should.",
                "-- in/do/cleanup-fatal --\nbroke\n",
            ),
            (
                "panicky",
                "A test that panics after it registers a cleanup.\n-- gaps --\necho/rust Panics, as it should.",
                "-- in/do/cleanup-panic --\nboom\n",
            ),
            (
                "stopper",
                "A test whose cleanup calls Fatal, before another cleanup.\n-- gaps --\necho/rust Fails, as it should.",
                "-- in/do/cleanup-failnow --\nbroke in cleanup\n",
            ),
            (
                "twopanics",
                "A test whose cleanup panics after the test panicked.",
                "-- in/do/cleanup-panics --\nboom\n",
            ),
        ];
        for (name, desc, body) in cases {
            s.write(
                &format!("testdata/script/{name}.txtar"),
                format!("{desc}\n{body}").as_bytes(),
                "a hypercase whose test has cleanups",
            );
        }
        let r = s.update("echo", &[]);
        s.fails(
            &r,
            &[
                "echo failed:\n  leaked\nFix the code or the test. An update writes nothing for this hypercase.",
                "A cleanup of echo's run panicked, after an earlier panic: cleanup: boom\nFix the code. An update writes nothing for this hypercase.",
                "echo panicked too: boom\nFix the code.",
            ],
        );
        s.result(&r, "script/leaky/echo", Status::Fail);
        s.result(&r, "script/twopanics/echo", Status::Fail);
        s.has_sections(
            "testdata/script/ordered.txtar",
            &[
                (
                    "out/echo/rust/stderr.txt",
                    "cleanup 3\ncleanup 2\ncleanup 1\n",
                ),
                ("out/echo/rust/outcome", "passed\n"),
            ],
            &[],
        );
        s.has_sections(
            "testdata/script/fatal.txtar",
            &[
                ("out/echo/rust/stderr.txt", "cleaned up\n"),
                ("out/echo/rust/failure", "broke\n"),
                ("out/echo/rust/outcome", "failed\n"),
            ],
            &[],
        );
        s.has_sections(
            "testdata/script/panicky.txtar",
            &[
                ("out/echo/rust/stderr.txt", "cleaned up\n"),
                ("out/echo/rust/error.txt", "boom\n"),
                ("out/echo/rust/outcome", "panicked\n"),
            ],
            &[],
        );
        s.has_sections(
            "testdata/script/stopper.txtar",
            &[
                ("out/echo/rust/stderr.txt", "the next cleanup ran\n"),
                ("out/echo/rust/failure", "broke in cleanup\n"),
                ("out/echo/rust/outcome", "failed\n"),
            ],
            &[],
        );
        s.done();
    });
}

/// A thread of the test's that calls T once the run has returned panics,
/// since the hypercase's files and verdict are made: what it says names the
/// test and the archive.
///
/// T is borrowed for the run, so no thread of a test's outlives it, as
/// hypercase's T documents, and the fixture's do/late, whose goroutine in
/// Go's test calls T once the run has returned, is no instruction here:
/// the run fails on it as on any file that isn't one. pending.txt lists the
/// test, by the reason form.
#[test]
fn test_t_after_return() {
    run("TestTAfterReturn", || {
        let mut s = sandbox("TestTAfterReturn", "basic");
        s.write(
            "testdata/script/straggler.txtar",
            b"A test whose goroutine outlives its run.\n-- in/do/late --\ntoo late\n",
            "a hypercase whose test leaves a goroutine running",
        );
        let r = s.update("echo", &[]);
        s.passes(&r);
        s.contains(
            &r,
            &["hypercase: a failure came on the T of echo on straggler after its run returned. Wait for the goroutines the run starts before it returns."],
        );
        s.done();
    });
}

/// Go: TestLeftoverTempFile. A temp file beside an archive, left by a
/// write that was cut short, fails a normal run before any hypercase runs.
/// Other packages' writes are in flight during an update, so an update
/// passes over it.
#[test]
fn test_leftover_temp_file() {
    run("TestLeftoverTempFile", || {
        let mut s = sandbox("TestLeftoverTempFile", "temp-left");
        let want = "testdata/script/.hypercase-tmp-twice.txtar-1234 is a temp file left by a write that was cut short.\nDelete it.";
        let r = s.normal("echo", &[]);
        s.fails(&r, &[want]);
        s.lacks(&r, &["TestCorpus/script/twice/echo"]);
        let r = s.update("echo", &[]);
        s.passes(&r);
        s.done();
    });
}

/// Go: TestArchiveNameRule. An archive whose name breaks the naming rule
/// fails the run before any hypercase runs, in a normal run and in an update,
/// which writes nothing, whether or not the package registers the
/// root-package check. Go's names the archive Twice.txtar, which a file
/// system that ignores case takes for the fixture's twice.txtar; the
/// rewrite table names it Thrice.txtar.
#[test]
fn test_archive_name_rule() {
    run("TestArchiveNameRule", || {
        let mut s = sandbox("TestArchiveNameRule", "basic");
        s.write(
            "testdata/script/Thrice.txtar",
            b"An archive whose name breaks the naming rule.\n-- in/do/out/values.txt --\nA1 6\n",
            "an archive whose name breaks the naming rule",
        );
        let want = r#"testdata/script/Thrice.txtar is no archive a run reads: the archive's name, "Thrice", breaks the naming rule: lowercase ASCII letters and digits, in words joined by single hyphens, starting with a letter, so no test runs on it, and no update writes its files.
Rename the archive."#;
        let r = s.normal("echo", &[]);
        s.fails(&r, &[want]);
        let before = s.snapshot();
        let r = s.update("no-root-check", &[]);
        s.fails(&r, &[want]);
        s.unchanged(&before);
        s.done();
    });
}

/// Go: TestRunListsCorpora. The run lists the inputs of each corpus it
/// reads before any hypercase runs or anything is written. It passes over an
/// entry whose name the Go toolchain ignores, macOS's .DS_Store and a
/// directory of drafts, _drafts/. A file that is no archive fails it, and
/// so does a directory, in a normal run and in an update, which writes
/// nothing.
#[test]
fn test_run_lists_corpora() {
    run("TestRunListsCorpora", || {
        let mut s = sandbox("TestRunListsCorpora", "basic");
        s.write(
            "testdata/script/.DS_Store",
            b"Finder's settings.\n",
            "a file whose name Go ignores",
        );
        s.write(
            "testdata/script/_drafts/draft.txtar",
            b"A draft.\n",
            "a directory whose name Go ignores",
        );
        let r = s.normal("echo", &[]);
        s.passes(&r);
        let table = [
            (
                "testdata/script/notes.md",
                "a file that is no archive",
                "testdata/script/notes.md is no archive a run reads: an archive's file name ends in .txtar, and notes.md doesn't.\nIf it is an archive, give its name the extension .txtar. If not, move it out of the corpus's directory, or delete it.",
            ),
            (
                "testdata/script/old/twice.txtar",
                "a directory, with an archive in it",
                "testdata/script/old is no archive a run reads: it is a directory, and an archive is a regular file directly in its corpus's directory.\nMove it out of the corpus's directory, or delete it.",
            ),
        ];
        for (entry, why, want) in table {
            s.write(entry, b"An archive, or notes.\n", why);
            let r = s.normal("echo", &[]);
            s.fails(&r, &[want]);
            s.lacks(&r, &["TestCorpus/script/"]);
            let before = s.snapshot();
            let r = s.update("echo", &[]);
            s.fails(&r, &[want]);
            s.unchanged(&before);
            s.remove(entry, "the entry removed again");
        }
        s.done();
    });
}

#[test]
fn test_run_selects_one_hypercase() {
    run("TestRunSelectsOneHypercase", || {
        let mut s = sandbox("TestRunSelectsOneHypercase", "panic");
        let r = s.normal("echo", &["script/calm/echo"]);
        s.passes(&r);
        s.lacks(&r, &["boom"]);
        s.done();
    });
}

#[test]
fn test_update_var_value() {
    let mut s = sandbox("TestUpdateVarValue", "basic");
    let r = s.run_env("", "echo", &["FIXTURE_UPDATE_GOLDEN=yes"], &[]);
    s.fails(
        &r,
        &[
            r#"FIXTURE_UPDATE_GOLDEN is set to "yes"."#,
            "Set it to 1 to run an update, or unset it.",
        ],
    );
    s.done();
}

/// Go's no-run and unknown register what doesn't compile here, as the
/// compile_fail doctests of hypercase's Suite and Registration show, and
/// its late registers once a test started, which a registration that main
/// builds before any test can't: the rewrite table drops their runs. Go's
/// bad-name names the suite in its refusal, where Name::new's names no
/// name.
#[test]
fn test_registration_refusals() {
    run("TestRegistrationRefusals", || {
        let mut s = sandbox("TestRegistrationRefusals", "basic");
        for (reg, want) in [
            (
                "bad-name",
                "hypercase: the name breaks the naming rule: lowercase ASCII letters and digits, in words joined by single hyphens, starting with a letter",
            ),
            (
                "two-names",
                "hypercase: two tests are named echo: the suite echo, over hypercase_selftest::fixtures::Script, and the suite echo, over hypercase_selftest::fixtures::Script. Test names are unique; rename one.",
            ),
            (
                "two-projects",
                "hypercase: Register was given a decl.Project a second time.",
            ),
        ] {
            let r = s.normal(reg, &[]);
            s.fails(&r, &[want]);
            s.no_results(&r);
            // The refusal doesn't depend on the harness's filter.
            let r = s.normal(reg, &["--exact", ""]);
            s.fails(&r, &[want]);
        }
        let r = s.normal("no-project", &[]);
        s.fails(&r, &["the package registered no decl.Project."]);
        s.done();
    });
}
