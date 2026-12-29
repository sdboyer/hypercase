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
use hypercase_selftest::sandbox::{insert, set};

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
                "out/echo/rust/values.txt has no golden.",
                "Run FIXTURE_UPDATE_GOLDEN=1 cargo test --workspace to write it",
            ],
        );
        s.same("testdata/script/twice.txtar", &before);
        let r = s.update("echo", &[]);
        s.passes(&r);
        s.cat("testdata/script/twice.txtar");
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
                "out/echo/rust/values.txt differs (-golden +got):",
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
        let after = s.read("testdata/script/twice.txtar");
        let at = find(&before, b"-- out/").expect("the archive's outputs");
        if !after.starts_with(&before[..at]) {
            s.error(format!(
                "the update changed the comment or the inputs:\n{}",
                String::from_utf8_lossy(&after)
            ));
        }
        s.cat("testdata/script/twice.txtar");
        let r = s.normal("echo", &[]);
        s.passes(&r);
        s.done();
    });
}

/// The error a test writes is its case's error.txt, which an update writes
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
                "out/echo/rust/values.txt differs",
                "out/echo/rust/error.txt has no golden.",
            ],
        );
        let r = s.update("echo", &[]);
        s.passes(&r);
        s.cat("testdata/script/negative.txtar");
        if !holds(
            &s.read("testdata/script/negative.txtar"),
            "-- out/echo/rust/error.txt --\nA1: unexpected \"-\"\n",
        ) {
            s.error("the update didn't write error.txt with the error's text and a final newline");
        }
        let r = s.normal("echo", &[]);
        s.passes(&r);
        s.done();
    });
}

#[test]
fn test_panic_fails_its_case() {
    run("TestPanicFailsItsCase", || {
        let mut s = sandbox("TestPanicFailsItsCase", "panic");
        let r = s.normal("echo", &[]);
        s.fails(&r, &["echo panicked: index out of range"]);
        s.result(&r, "script/boom/echo", Status::Fail);
        s.result(&r, "script/calm/echo", Status::Pass);
        let boom = s.read("testdata/script/boom.txtar");
        let r = s.update("echo", &[]);
        s.fails(
            &r,
            &["echo panicked: index out of range\nFix the code. An update writes nothing for this case."],
        );
        s.same("testdata/script/boom.txtar", &boom);
        // Marked as a known gap, the case is written: its error.txt is the
        // panic's value, with no stack, the same from any process.
        let mut marked = boom;
        marked.extend_from_slice(
            b"-- gaps --\necho/rust Panics on a panic tree. Waits on sheets#9.\n",
        );
        s.write(
            "testdata/script/boom.txtar",
            &marked,
            "mark the case as a known gap",
        );
        let r = s.update("echo", &[]);
        s.passes(&r);
        s.cat("testdata/script/boom.txtar");
        let got = s.read("testdata/script/boom.txtar");
        // The stack hypercase captures is a std::backtrace::Backtrace's, whose
        // frames name it, as a Go stack names a goroutine.
        if !holds(&got, "-- out/echo/rust/error.txt --\nindex out of range\n")
            || holds(&got, "backtrace")
        {
            s.error("error.txt should hold the panic value and no stack");
        }
        let mut again = sandbox("TestPanicFailsItsCase", "panic");
        again.write(
            "testdata/script/boom.txtar",
            &marked,
            "mark the case as a known gap",
        );
        again.update("echo", &[]);
        let b = again.read("testdata/script/boom.txtar");
        if got != b {
            s.error(format!(
                "two processes wrote different archives:\n{}\nand:\n{}",
                String::from_utf8_lossy(&got),
                String::from_utf8_lossy(&b)
            ));
        }
        again.finish();
        let r = s.normal("echo", &[]);
        s.passes(&r);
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
                    "The test wrote a file at {name}, a name the framework owns under out/echo/rust/."
                )],
            );
        }
        // No update writes the case, so no file of it is one to write.
        s.lacks(&r, &["has no golden"]);
        let r = s.update("echo", &[]);
        s.fails(&r, &[]);
        s.same("testdata/script/names.txtar", &before);
        s.done();
    });
}

/// A case whose outputs an update won't write, for any of the reasons the
/// run gives, fails on that reason first. A file of it with no golden isn't
/// asked for, and one that differs from its golden says to fix the
/// problems above first, and that an update writes nothing for the case.
/// An orphan is reported as in any other case.
#[test]
fn test_unwritable_case() {
    run("TestUnwritableCase", || {
        let mut s = sandbox("TestUnwritableCase", "basic");
        s.remove(
            "testdata/script/twice.txtar",
            "leave only the unwritable cases",
        );
        let causes: &[(&str, &str, &str, &str)] = &[
            (
                "framework",
                "The run returns an output at a name the framework owns.",
                "-- in/do/out/outcome --\nx\n",
                "The test wrote a file at outcome, a name the framework owns under out/echo/rust/.",
            ),
            (
                "doubled",
                "The run returns two outputs at one path.",
                "-- in/do/twice/b.txt --\nx\n",
                "The test wrote two files at b.txt.",
            ),
            (
                "up",
                "The run returns an output outside its case's directory.",
                "-- in/do/up/b.txt --\nx\n",
                r#"The test wrote a file at "../b.txt", which is not a valid slash path under out/echo/rust/."#,
            ),
            (
                "via",
                "The run returns an output under via/.",
                "-- in/do/out/via/echo/b.txt --\nx\n",
                "The test wrote a file at via/echo/b.txt, under via/, where an inputs file names a file converter's product.",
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
                "out/echo/rust/c.txt can't be held in an archive: the section is also the directory of out/echo/rust/c.txt/d.",
            ),
            (
                "undeclared",
                "The run returns an output no declaration matches.",
                "-- in/do/out/notes.txt --\nx\n",
                "out/echo/rust/notes.txt is not declared.",
            ),
            (
                "matched",
                "The run returns an output two declarations match.",
                "-- in/do/out/a.txt --\nx\n",
                "out/echo/rust/a.txt matches two of echo's output declarations, ?.txt and a.txt.",
            ),
            (
                "unheld",
                "The run returns an output with no final newline.",
                "-- in/do/nonl/b.txt --\nx\n",
                "out/echo/rust/b.txt can't be held in an archive: it has no final newline, which an archive adds.",
            ),
        ];
        let mut want = Vec::new();
        for (name, comment, input, w) in causes {
            s.write(
                &format!("testdata/script/{name}.txtar"),
                format!("{comment}\n{input}-- in/do/out/values.txt --\nA1 6\n").as_bytes(),
                "a case the run can't write, which also gives values.txt",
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
        // The update writes the registry, and nothing for these cases.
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
        let differs = "out/echo/rust/values.txt differs (-golden +got):\n- A1 7\n+ A1 6\nFix the problems above first. An update writes nothing for this case.";
        let r = s.normal("unwritable", &[]);
        s.fails(&r, &want);
        let n = r.count(differs);
        if n != causes.len() {
            s.error(format!(
                "{n} cases say their values.txt differs, and the update writes nothing for them, want {}:\n{}",
                causes.len(),
                r.text()
            ));
        }
        s.lacks(&r, &["has no golden", "If the change is intended"]);
        let r = s.update("unwritable", &[]);
        s.fails(&r, &want);
        same(&mut s, &kept);
        // An orphan is still reported, in every run: no update removes a file,
        // so a person deletes it, whatever keeps the update from the case.
        for (name, ..) in causes {
            s.edit(
                &format!("testdata/script/{name}.txtar"),
                "commit a file the run doesn't give",
                insert("out/echo/rust/g.txt", "x\n", "out/echo/rust/values.txt"),
            );
        }
        kept = committed(&s);
        let orphan = "out/echo/rust/g.txt is an output the run no longer produces.";
        for update in [false, true] {
            let r = s.run(".", "unwritable", update, &[]);
            s.fails(&r, &want);
            let n = r.count(orphan);
            if n != causes.len() {
                s.error(format!(
                    "{n} cases say g.txt is an output the run no longer produces, want {}:\n{}",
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
            &["echo failed:\n  the fixture's database won't start\nFix the code or the test. An update writes nothing for this case."],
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
    s.fails(&r, &["out/echo/rust/dir.txt differs"]);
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
            "out/echo/rust/old.txt is an output the run no longer produces.",
            "out/echo/rust/error.txt records an error, but the run has none.",
            "out/echo/rust/stdout.txt records output, but the run wrote nothing to stdout.",
            "out/echo/rust/stderr.txt records output, but the run wrote nothing to stderr.",
            "If not, delete the section by hand; FIXTURE_UPDATE_GOLDEN=1 cargo test --workspace leaves it in place.",
        ];
        // A section under a test nothing registers is the root-package
        // check's to report, in a normal run.
        let unclaimed = "testdata/script/gone.txtar: no registry claims out/other/rust/values.txt: no rust test named other runs over the corpus script.\nIf a test should write them, register the test. If not, run hypercase strip --root . --test other/rust at the workspace root.";
        let r = s.normal("echo", &[]);
        let mut all = want.to_vec();
        all.push(unclaimed);
        s.fails(&r, &all);
        let r = s.update("echo", &[]);
        s.fails(&r, &want);
        s.same("testdata/script/gone.txtar", &gone);
        s.same("testdata/script/quiet.txtar", &quiet);
        s.done();
    });
}

#[test]
fn test_section_order() {
    run("TestSectionOrder", || {
        let mut s = sandbox("TestSectionOrder", "order");
        let inputs = |s: &Sandbox, rel: &str| -> Vec<String> {
            String::from_utf8_lossy(&s.read(rel))
                .split('\n')
                .filter(|l| l.starts_with("-- in/"))
                .map(str::to_owned)
                .collect()
        };
        let between_in = inputs(&s, "testdata/script/between.txtar");
        let r = s.normal("echo", &[]);
        s.fails(
            &r,
            &[
                "testdata/script/unsorted.txtar has update-written sections out of their place.\n",
                "testdata/script/between.txtar has update-written sections out of their place.\n",
                "Run FIXTURE_UPDATE_GOLDEN=1 cargo test --workspace to put them in place.",
            ],
        );
        let r = s.update("echo", &[]);
        s.passes(&r);
        s.cat("testdata/script/unsorted.txtar");
        s.cat("testdata/script/between.txtar");
        let got = inputs(&s, "testdata/script/between.txtar");
        if got != between_in {
            s.error(format!(
                "the update moved inputs: {between_in:?}, then {got:?}"
            ));
        }
        let unsorted = s.read("testdata/script/unsorted.txtar");
        let between = s.read("testdata/script/between.txtar");
        let r = s.update("echo", &[]);
        s.passes(&r);
        s.same("testdata/script/unsorted.txtar", &unsorted);
        s.same("testdata/script/between.txtar", &between);
        let r = s.normal("echo", &[]);
        s.passes(&r);
        s.done();
    });
}

#[test]
fn test_regeneration() {
    run("TestRegeneration", || {
        let mut s = sandbox("TestRegeneration", "regen");
        let r = s.update("echo", &[]);
        s.passes(&r);
        s.cat("testdata/script/stale.txtar");
        let a = s.read("testdata/script/stale.txtar");
        let b = s.read("testdata/script/stripped.txtar");
        if a != b {
            s.error(format!(
                "updating stale goldens and updating none gave two archives:\n{}\nand:\n{}",
                String::from_utf8_lossy(&a),
                String::from_utf8_lossy(&b)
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
        // An update writes the cases, and the root-package check, which
        // reports the descriptions, runs in the normal run after it.
        let r = s.update("echo", &[]);
        s.passes(&r);
        for name in ["empty", "blank", "key-value"] {
            if !holds(
                &s.read(&format!("testdata/script/{name}.txtar")),
                "-- out/echo/rust/values.txt --\nA1 6\n",
            ) {
                s.error(format!("the update didn't write {name}'s outputs"));
            }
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
        s.cat("testdata/script/twice.txtar");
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
            "testdata/script/typo.txtar has problems of form, so none of its cases run, and no update writes it:\n",
            "ni/do/out/values.txt: ni is not one of the framework's top-level names",
            "via/A1: a product belongs under its converter and the language of the hypercase that ran it, as via/<converter>/<lang>/<tree>/<file>",
            "via/import/rust/A1: a product's file belongs in a tree, as via/import/rust/<tree>/<file>",
            "via/import/rust/params/x: the tree name params is reserved in every input view, a product's included",
            "in/do/out/values.txt: the section appears twice",
            "in/../x: the name is not a valid slash path",
            "in//x: the name is not a valid slash path",
            "in/A1: an input belongs in a tree",
            "out/values.txt: an output belongs under its test",
            "in/do/out/values.txt: the section is also the directory of in/do/out/values.txt/x",
        ];
        let r = s.normal("echo", &[]);
        s.fails(&r, &want);
        s.no_result(&r, "script/typo/echo");
        s.lacks(&r, &["script/typo/echo"]);
        // The package runs no case of an archive with a problem of form, and
        // leaves the report to the root-package check.
        let u = s.update("echo", &[]);
        s.passes(&u);
        s.contains(
            &u,
            &["testdata/script/typo.txtar has problems of form, so none of its cases run, and no update writes it. The root-package check reports them."],
        );
        for (n, data) in names.iter().zip(&before) {
            s.same(&format!("testdata/script/{n}.txtar"), data);
        }
        s.done();
    });
}

#[test]
fn test_outputs_an_archive_cant_hold() {
    run("TestOutputsAnArchiveCantHold", || {
        let mut s = sandbox("TestOutputsAnArchiveCantHold", "cant-hold");
        let no_newline = s.read("testdata/script/no-newline.txtar");
        let marker = s.read("testdata/script/marker.txtar");
        let want = [
            "out/echo/rust/values.txt can't be held in an archive: it has no final newline, which an archive adds.",
            "out/echo/rust/values.txt can't be held in an archive: its line 2 is shaped like a section marker",
        ];
        let r = s.normal("echo", &[]);
        s.fails(&r, &want);
        s.lacks(&r, &["has no golden"]);
        let r = s.update("echo", &[]);
        s.fails(&r, &want);
        s.same("testdata/script/no-newline.txtar", &no_newline);
        s.same("testdata/script/marker.txtar", &marker);
        s.done();
    });
}

/// A case's files, the framework's included, can't hold a file that is
/// also the directory of another, which no archive can hold.
#[test]
fn test_outputs_file_and_directory() {
    run("TestOutputsFileAndDirectory", || {
        let mut s = sandbox("TestOutputsFileAndDirectory", "file-dir");
        let stream = s.read("testdata/script/stream.txtar");
        let outputs = s.read("testdata/script/outputs.txtar");
        let want = [
            "out/echo/rust/stdout.txt can't be held in an archive: the section is also the directory of out/echo/rust/stdout.txt/a.\nFix the code. An update writes nothing for this case.",
            "out/echo/rust/a.txt can't be held in an archive: the section is also the directory of out/echo/rust/a.txt/b.\nFix the code. An update writes nothing for this case.",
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

/// A test that skips its case fails it: a probe decides which inputs are
/// for a suite.
///
/// hypercase's T has no way to skip a case, as its compile_fail doctest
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
            &["The test skipped its case: not today.\nA test can't skip a case: a probe decides which inputs are for a suite."],
        );
        s.result(&r, "script/skip/echo", Status::Fail);
        s.done();
    });
}

/// A test that writes two errors, or asks Has of no flaw, misuses T, a
/// fault of its case; and one that fails through Fail fails with no
/// message, which says so. Each fails its case, and the update writes
/// nothing for it. A test that fails and misuses T has its failure reported
/// beside the misuse.
///
/// Go's subtest, subtest-marked and parallel call T.Run and T.Parallel,
/// which hypercase's T has none of, and its nil-error writes a nil error,
/// which T's write_error takes none of, as the compile_fail doctests of
/// hypercase's T show: the rewrite table drops their cases.
#[test]
fn test_t_misuse() {
    run("TestTMisuse", || {
        let mut s = sandbox("TestTMisuse", "basic");
        let misuses: &[(&str, &str, &str)] = &[
            (
                "error-twice",
                "-- in/do/error-twice --\nA1: unexpected \"-\"\n",
                "The test called WriteError twice, and a case has one error.txt.\nFix the test: write the error the code under test returned, once. An update writes nothing for this case.",
            ),
            (
                "has-none",
                "-- in/do/has-none --\nyes\n",
                "The test called Has with no flaw.\nFix the test: give Has the flaws it reads. An update writes nothing for this case.",
            ),
            (
                "fail",
                "-- in/do/fail --\nyes\n",
                "echo failed, with no message.\nFix the code or the test. An update writes nothing for this case.",
            ),
            (
                "fail-and-misuse",
                "-- in/do/errorf --\nwrong value\n-- in/do/has-none --\nyes\n",
                "The test called Has with no flaw.\nFix the test: give Has the flaws it reads. An update writes nothing for this case.\necho failed too:\n  wrong value\nFix the code or the test. An update writes nothing for this case.",
            ),
            (
                "fail-only-and-misuse",
                "-- in/do/fail --\nyes\n-- in/do/has-none --\nyes\n",
                "The test called Has with no flaw.\nFix the test: give Has the flaws it reads. An update writes nothing for this case.\necho failed too, with no message.\nFix the code or the test. An update writes nothing for this case.",
            ),
        ];
        let mut want = Vec::new();
        for (name, instruction, w) in misuses {
            s.write(
                &format!("testdata/script/{name}.txtar"),
                format!("{}{instruction}", misuse_about(name)).as_bytes(),
                "a case whose test misuses T, or fails with no message",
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
            "a case whose test fails from goroutines",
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
/// registered first, before the case's verdict is made, so a failure in one
/// fails the case. A cleanup's fatal ends only that cleanup. The first
/// panic, the run's or a cleanup's, is the case's, and a later one a fault
/// that names both.
///
/// Go's timed reads the test's Context, which hypercase's T has none of;
/// its exitpanic, exits, exitfailed, tbfailed, exitfail, exitfatal and
/// exitskip call a runtime.Goexit T didn't make, which Rust has no
/// counterpart of; its misusepanic and misusexit call T.Parallel, which
/// hypercase's T has none of; and its tbexit, tbleak, tbskip, tbskipped and
/// tbpanic call the FailNow, SkipNow or Errorf of the testing.TB T embeds,
/// which hypercase's T doesn't: the rewrite table drops their cases.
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
                "a case whose test has cleanups",
            );
        }
        let r = s.update("echo", &[]);
        s.fails(
            &r,
            &[
                "echo failed:\n  leaked\nFix the code or the test. An update writes nothing for this case.",
                "A cleanup of echo's run panicked, after an earlier panic: cleanup: boom\nFix the code. An update writes nothing for this case.",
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
/// since the case's files and verdict are made: what it says names the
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
            "a case whose test leaves a goroutine running",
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
/// write that was cut short, fails a normal run before any case runs.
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
/// fails the run before any case runs, in a normal run and in an update,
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
        let want = r#"testdata/script/Thrice.txtar is no archive a run reads: the archive's name, "Thrice", breaks the naming rule: lowercase ASCII letters and digits, in words joined by single hyphens, starting with a letter, so none of its cases run, and no update writes it.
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
/// reads before any case runs or anything is written. It passes over an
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
fn test_run_selects_one_case() {
    run("TestRunSelectsOneCase", || {
        let mut s = sandbox("TestRunSelectsOneCase", "panic");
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
