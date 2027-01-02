// Ported from github.com/sdboyer/hypercase/step4_test.go (38d7609).
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

//! Step 4: errors and known gaps.

mod common;

use common::*;
use hypercase_selftest::sandbox::{insert, rust_harness};

/// The Rust arguments that select the hypercases of three of the gaps fixture's
/// inputs, as Go's `-run=TestCorpus/script/(negative|div-zero|missed-loop)/`
/// does: the rewrite table's selection.
const THREE_GAPS: &[&str] = &[
    "script/",
    "--skip",
    "script/other-test/",
    "--skip",
    "script/out-of-place/",
    "--skip",
    "script/unwritten/",
];

#[test]
fn test_expected_error() {
    run("TestExpectedError", || {
        let mut s = sandbox("TestExpectedError", "expected");
        let looped = s.read("testdata/script/loop.txtar");
        let r = s.normal("judged", &[]);
        s.fails(
            &r,
            &[
                "out/echo/error.txt differs (-golden +got):\n",
                "- A1 -> A1: cycle\n",
                "+ cycle: A1 -> A1\n",
            ],
        );
        s.result(&r, "script/loop/echo", Status::Pass);
        s.result(&r, "script/reworded/echo", Status::Fail);
        let r = s.update("judged", &[]);
        s.passes(&r);
        // The update leaves the flaws section as it was, and so the archive.
        s.same("testdata/script/loop.txtar", &looped);
        let r = s.normal("judged", &[]);
        s.passes(&r);
        // With its files removed, an update writes the same files again.
        let written = s.snapshot();
        s.remove(
            &format!("{}script/loop.hypercase", rust_harness(".")),
            "remove the files of loop's hypercases",
        );
        let r = s.update("judged", &[]);
        s.passes(&r);
        s.unchanged(&written);
        s.done();
    });
}

/// A test that fails on an error its input states nothing about fails its
/// hypercase, and the update writes nothing for it.
#[test]
fn test_unexpected_error() {
    run("TestUnexpectedError", || {
        let mut s = sandbox("TestUnexpectedError", "unexpected");
        let want = "echo failed:\n  an error, and the input states none of circular, dangling: A1: unexpected \"-\"\nFix the code or the test.";
        let negative = s.read("testdata/script/negative.txtar");
        let r = s.normal("judged", &[]);
        s.fails(
            &r,
            &[
                want,
                "negative: A1 is a negative number",
                "out/echo/values.txt differs",
            ],
        );
        s.lacks(&r, &["gaps"]);
        let r = s.update("judged", &[]);
        s.fails(
            &r,
            &[&format!("{want} An update writes nothing for this hypercase.")],
        );
        s.lacks(&r, &["gaps"]);
        s.same("testdata/script/negative.txtar", &negative);
        let r = s.normal("judged", &[]);
        s.fails(&r, &[want]);
        s.done();
    });
}

#[test]
fn test_missing_error() {
    run("TestMissingError", || {
        let mut s = sandbox("TestMissingError", "missing-error");
        let want = [
            "echo failed:\n  no error, and the input states one of circular, dangling\nFix the code or the test.",
        ];
        let r = s.normal("judged", &[]);
        s.fails(&r, &want);
        s.lacks(&r, &["gaps"]);
        let r = s.update("judged", &[]);
        s.fails(&r, &want);
        s.done();
    });
}

/// A flaw the input states and the test doesn't read changes nothing
/// of the test's verdict.
#[test]
fn test_flaw_unread() {
    run("TestFlawUnread", || {
        let mut s = sandbox("TestFlawUnread", "unread-flaw");
        let r = s.normal("judged", &[]);
        s.fails(
            &r,
            &["echo failed:\n  an error, and the input states none of circular, dangling: D1: not a number"],
        );
        s.result(&r, "script/calm/echo", Status::Pass);
        s.result(&r, "script/errs/echo", Status::Fail);
        s.done();
    });
}

/// A known weakness of a test that judges an error by the flaws its
/// input states: it tests that the code errs, not why. An input with a cycle
/// that states dangling passes a test that fails on an error where neither
/// is stated. #19 records this.
#[test]
fn test_wrong_flaw_passes() {
    run("TestWrongFlawPasses", || {
        let mut s = sandbox("TestWrongFlawPasses", "weakness");
        let r = s.normal("judged", &[]);
        s.passes(&r);
        s.done();
    });
}

#[test]
fn test_unknown_flaw() {
    run("TestUnknownFlaw", || {
        let mut s = sandbox("TestUnknownFlaw", "unknown-flaw");
        let want = "testdata/script/loopy.txtar: flaws states loopy, and no registry under the workspace-root corpus lists a flaw of that name.\nDeclare the flaw, or correct the line.";
        let r = s.normal("judged", &[]);
        s.fails(&r, &[want, "out/echo/values.txt has no golden."]);
        let r = s.update("judged", &[]);
        s.passes(&r);
        s.cat_input("testdata/script/loopy.txtar");
        if !s.exists(&format!(
            "{}script/loopy.hypercase/out/echo/values.txt",
            rust_harness(".")
        )) {
            s.error("the update didn't write the hypercase's outputs");
        }
        s.done();
    });
}

#[test]
fn test_flaws_form() {
    run("TestFlawsForm", || {
        let mut s = sandbox("TestFlawsForm", "flaws-form");
        let lines = s.read("testdata/script/lines.txtar");
        let sections = s.read("testdata/script/sections.txtar");
        let want = [
            "testdata/script/lines.txtar has problems of form",
            "flaws, line 2: the line is blank",
            "flaws, line 3: circular is stated twice, on lines 1 and 3",
            r#"flaws, line 4: "Circular" is not one flaw's name"#,
            r#"flaws, line 5: "circular dangling" is not one flaw's name"#,
            "testdata/script/sections.txtar has problems of form",
            "flaws: the section is empty",
            "flaws/x: flaws is one section, with nothing below it",
            "gaps/x: gaps is one section, with nothing below it",
        ];
        let r = s.normal("judged", &[]);
        s.fails(&r, &want);
        let r = s.update("judged", &[]);
        s.contains(
            &r,
            &["testdata/script/lines.txtar has problems of form, so no test runs on it, and no update writes its files. The root-package check reports them."],
        );
        s.same("testdata/script/lines.txtar", &lines);
        s.same("testdata/script/sections.txtar", &sections);
        s.done();
    });
}

#[test]
fn test_gaps_form() {
    run("TestGapsForm", || {
        let mut s = sandbox("TestGapsForm", "gaps-form");
        let lines = s.read("testdata/script/lines.txtar");
        let want = [
            "gaps, line 1: the line names echo/rust and has no text: say what is right, and the issue it waits on",
            "gaps, line 2: the test is followed by more than one space",
            "gaps, line 3: the line is blank",
            "gaps, line 5: lines 4 and 5 both mark the hypercase of echo/rust",
            r#"gaps, line 6: the line starts with "perturbation/Looped/rust", which is not perturbation/<name>/<lang> for a perturbation's name"#,
            "gaps, line 7: the line names perturbation/looped/rust echo/rust and has no text",
            "testdata/script/empty.txtar has problems of form",
            "gaps: the section is empty",
        ];
        let r = s.normal("judged", &[]);
        s.fails(&r, &want);
        let r = s.update("judged", &[]);
        s.contains(
            &r,
            &["testdata/script/lines.txtar has problems of form, so no test runs on it, and no update writes its files. The root-package check reports them."],
        );
        s.same("testdata/script/lines.txtar", &lines);
        s.done();
    });
}

#[test]
fn test_known_gaps() {
    run("TestKnownGaps", || {
        let mut s = sandbox("TestKnownGaps", "gaps");
        let r = s.normal("judged", &[]);
        // A marked hypercase passes while its run reproduces its files and its test
        // still fails: one that errs wrongly, one that doesn't err though the
        // input states circular, and one whose test finds its output wrong.
        s.result(&r, "script/negative/echo", Status::Pass);
        s.result(&r, "script/missed-loop/echo", Status::Pass);
        s.result(&r, "script/div-zero/echo", Status::Pass);
        s.fails(
            &r,
            &[
                "testdata/script/other-test.txtar: gaps, line 1, names format/rust, and no rust registry has a test named format over the corpus script.\nRegister the test, or remove the line.",
                // unwritten: a marked hypercase with no files is written like any
                // other.
                "out/echo/values.txt has no golden.",
            ],
        );
        let negative = s.read("testdata/script/negative.txtar");
        let div_zero = s.read("testdata/script/div-zero.txtar");
        let out_of_place = format!("{}script/out-of-place.hypercase", rust_harness("."));
        let known = files_in(&s, &out_of_place);

        let r = s.update("judged", &[]);
        s.passes(&r);
        s.same("testdata/script/negative.txtar", &negative);
        s.same("testdata/script/div-zero.txtar", &div_zero);
        // The update never changes a known gap's files.
        let got = files_in(&s, &out_of_place);
        if got != known {
            s.error(format!(
                "the update changed the known gap's files:\n{got:?}\nnot:\n{known:?}"
            ));
        }
        // A marked hypercase with no committed files is written by an update, its
        // test's failure with it.
        s.cat_input("testdata/script/unwritten.txtar");
        let h = rust_harness(".");
        s.bytes_are(
            &format!("{h}script/unwritten.hypercase/out/echo/values.txt"),
            "A1 0.3333\n",
        );
        s.bytes_are(
            &format!("{h}script/unwritten.hypercase/out/echo/failure"),
            "A1 is 0.3333, and should round to 0.33.\n",
        );
        s.done();
    });
}

#[test]
fn test_known_gap_changes() {
    run("TestKnownGapChanges", || {
        let mut s = sandbox("TestKnownGapChanges", "gaps");
        let negative = s.read("testdata/script/negative.txtar");
        let edits = [
            (
                "negative",
                "-- in/do/error --\nA1: unexpected \"-\"\n",
                "-- in/do/error --\nA1: bad number\n",
                "the code's error is worded differently",
            ),
            (
                "div-zero",
                "-- in/do/out/values.txt --\nA1 0\n",
                "-- in/do/out/values.txt --\nA1 0.0\n",
                "the code's wrong output changes",
            ),
            (
                "missed-loop",
                "-- in/do/out/values.txt --\n",
                "-- in/do/out/c.txt --\nx\n-- in/do/out/values.txt --\n",
                "the code writes a new file",
            ),
        ];
        for (name, old, new, why) in edits {
            let rel = format!("testdata/script/{name}.txtar");
            let text = String::from_utf8(s.read(&rel)).expect("a UTF-8 archive");
            s.write(&rel, text.replacen(old, new, 1).as_bytes(), why);
        }
        let edited: Vec<Vec<u8>> = edits
            .iter()
            .map(|e| s.read(&format!("testdata/script/{}.txtar", e.0)))
            .collect();
        let want = [
            r#"gaps, line 1, marks the hypercase: "echo/rust A negative number is valid, and evaluates to itself. Waits on sheets#3.""#,
            "out/echo/error.txt differs (-committed +got):",
            "out/echo/values.txt differs (-committed +got):",
            "out/echo/c.txt is new",
            "If the gap is closed, remove the line. If the wrong behavior changed shape, delete the hypercase's files.",
        ];
        let failed = |s: &mut Sandbox, r: &Run| {
            for hc in [
                "script/negative/echo",
                "script/div-zero/echo",
                "script/missed-loop/echo",
            ] {
                s.result(r, hc, Status::Fail);
            }
        };
        let r = s.normal("judged", THREE_GAPS);
        s.fails(&r, &want);
        failed(&mut s, &r);
        let r = s.update("judged", THREE_GAPS);
        s.fails(&r, &want);
        failed(&mut s, &r);
        for (e, data) in edits.iter().zip(&edited) {
            s.same(&format!("testdata/script/{}.txtar", e.0), data);
        }

        // A hypercase whose test now passes fails, saying the gap closed.
        s.write(
            "testdata/script/negative.txtar",
            &negative,
            "restore negative",
        );
        let negative = String::from_utf8(negative).expect("a UTF-8 archive");
        s.write(
            "testdata/script/negative.txtar",
            negative
                .replacen("-- in/do/error --\nA1: unexpected \"-\"\n", "", 1)
                .as_bytes(),
            "the code stops erring",
        );
        let stopped = s.read("testdata/script/negative.txtar");
        let r = s.update("judged", &["script/negative/"]);
        s.fails(
            &r,
            &["gaps, line 1, marks the hypercase, and its test passes.\nIf the gap is closed, remove the line."],
        );
        s.same("testdata/script/negative.txtar", &stopped);

        // The gap closed: with the line removed, a normal run says the update
        // removes the failure file, which is the verdict's, and leaves the
        // error.txt the code no longer writes to a person. The update writes
        // the hypercase.
        let no_gap = String::from_utf8(stopped).expect("a UTF-8 archive").replacen(
            "-- gaps --\necho/rust A negative number is valid, and evaluates to itself. Waits on sheets#3.\n",
            "",
            1,
        );
        s.write(
            "testdata/script/negative.txtar",
            no_gap.as_bytes(),
            "remove the gap",
        );
        let r = s.normal("judged", &["script/negative/"]);
        s.fails(
            &r,
            &[
                "out/echo/error.txt records an error, but the run has none.",
                "out/echo/failure records a failure, and the test reported none.\nRun FIXTURE_UPDATE_GOLDEN=1 cargo test --workspace, which removes it, and read the diff before committing.",
            ],
        );
        let r = s.update("judged", &["script/negative/"]);
        s.fails(
            &r,
            &["out/echo/error.txt records an error, but the run has none."],
        );
        s.lacks(&r, &["out/echo/failure"]);
        s.has_sections(
            "testdata/script/negative.txtar",
            &[("out/echo/rust/outcome", "passed\n")],
            &["out/echo/rust/failure"],
        );
        s.note("the orphaned error.txt is a person's to remove");

        // The wrong behavior changed shape: with the files deleted and the line
        // kept, the next update writes them, and the input is a known gap again.
        s.remove(
            &format!("{}script/div-zero.hypercase", rust_harness(".")),
            "delete the known gap's files",
        );
        let r = s.update("judged", &["script/div-zero/"]);
        s.passes(&r);
        s.cat_input("testdata/script/div-zero.txtar");
        // The root-package check fails on the fixture's other archives,
        // whatever the harness's filter selects.
        let r = s.normal("judged", &["script/div-zero/"]);
        s.result(&r, "script/div-zero/echo", Status::Pass);
        s.done();
    });
}

/// TestUndecidedHypercase: a hypercase whose test passes, and whose right behavior
/// waits on a decision, takes a gap once its input states a flaw its test
/// reads, and its files are written again; the gap then marks it as a known
/// gap, and withdrawing the flaw closes the gap. A gap alone, or with a
/// flaw no test reads, is closed at once, and one on the hypercase's files from
/// when it passed fails as a known gap that differs.
#[test]
fn test_undecided_hypercase() {
    run("TestUndecidedHypercase", || {
        let mut s = sandbox("TestUndecidedHypercase", "gaps");
        let ghost = "testdata/script/ghost.txtar";
        let comment = "A1 doubles B1, which the sheet doesn't have, and the code reads B1 as 0.\n";
        let input = "-- in/do/out/values.txt --\nA1 0\n";
        let line = "-- gaps --\necho/rust A reference to a missing cell is likely an error. Waits on sheets#5.\n";
        // The root-package check fails on the fixture's other archives,
        // whatever the harness's filter selects, so each run selects
        // ghost's hypercase and reads its verdict.
        let only: &[&str] = &["script/ghost/"];
        s.write(
            ghost,
            format!("{comment}{input}").as_bytes(),
            "a hypercase that passes, whose right behavior is undecided",
        );
        let r = s.update("judged", only);
        s.result(&r, "script/ghost/echo", Status::Pass);
        s.has_sections(
            ghost,
            &[("out/echo/rust/outcome", "passed\n")],
            &["out/echo/rust/failure"],
        );
        s.bytes_are(ghost, &format!("{comment}{input}"));
        let ghost_file = format!("{}script/ghost.hypercase", rust_harness("."));

        let closed = "gaps, line 1, marks the hypercase, and its test passes.\nIf the gap is closed, remove the line.";
        s.write(
            ghost,
            format!("{comment}{input}{line}").as_bytes(),
            "mark the hypercase with a line alone",
        );
        let r = s.normal("judged", only);
        s.fails(&r, &[closed]);
        s.write(
            ghost,
            format!("{comment}{input}-- flaws --\nmalformed\n{line}").as_bytes(),
            "state a flaw echo's test doesn't read",
        );
        let r = s.normal("judged", only);
        s.fails(&r, &[closed]);

        // A flaw the test reads fails the hypercase, and the line marks it as a
        // known gap on the files from when it passed, which differ from its
        // run.
        let stated = format!("{comment}{input}-- flaws --\ndangling\n{line}");
        s.write(
            ghost,
            stated.as_bytes(),
            "state the flaw the decision would most likely need",
        );
        let known = r#"gaps, line 1, marks the hypercase: "echo/rust A reference to a missing cell is likely an error. Waits on sheets#5.""#;
        let r = s.normal("judged", only);
        s.fails(&r, &[known]);
        let before = files_in(&s, &ghost_file);
        let r = s.update("judged", only);
        s.fails(&r, &[known]);
        let got = files_in(&s, &ghost_file);
        if got != before {
            s.error(format!(
                "the update changed the files of a known gap that differs:\n{got:?}\nnot:\n{before:?}"
            ));
        }

        // With the hypercase's files deleted, the update writes them, and the
        // line marks the hypercase.
        s.remove(&ghost_file, "delete the hypercase's files");
        let r = s.update("judged", only);
        s.result(&r, "script/ghost/echo", Status::Pass);
        s.has_sections(
            ghost,
            &[
                (
                    "out/echo/rust/failure",
                    "no error, and the input states one of circular, dangling\n",
                ),
                ("out/echo/rust/outcome", "failed\nreads dangling\n"),
            ],
            &[],
        );
        let r = s.normal("judged", only);
        s.result(&r, "script/ghost/echo", Status::Pass);

        // The decision goes the other way: withdrawing the flaw closes the
        // gap, and with the line removed, the update writes the hypercase as
        // passed.
        s.bytes_are(ghost, &stated);
        s.write(
            ghost,
            format!("{comment}{input}{line}").as_bytes(),
            "withdraw the flaw",
        );
        let r = s.normal("judged", only);
        s.fails(&r, &[closed]);
        s.write(
            ghost,
            format!("{comment}{input}").as_bytes(),
            "remove the line",
        );
        let r = s.update("judged", only);
        s.result(&r, "script/ghost/echo", Status::Pass);
        s.has_sections(
            ghost,
            &[("out/echo/rust/outcome", "passed\n")],
            &["out/echo/rust/failure"],
        );
        let r = s.normal("judged", only);
        s.result(&r, "script/ghost/echo", Status::Pass);
        s.done();
    });
}

#[test]
fn test_panic_is_never_expected() {
    run("TestPanicIsNeverExpected", || {
        let mut s = sandbox("TestPanicIsNeverExpected", "panic-states");
        // A panic fails its hypercase though the input states a flaw the test
        // reads, and the update writes nothing for it.
        let want =
            "echo panicked: stack overflow\nFix the code. An update writes nothing for this hypercase.";
        let looped = s.read("testdata/script/loop.txtar");
        let r = s.normal("judged", &[]);
        s.fails(&r, &[want]);
        let r = s.update("judged", &[]);
        s.fails(&r, &[want]);
        s.same("testdata/script/loop.txtar", &looped);
        // With a gap, the update writes the hypercase, and it passes while its
        // error.txt matches.
        let mut marked = looped;
        marked.extend_from_slice(
            b"-- gaps --\necho/rust A cycle is an error, not a crash. Waits on sheets#9.\n",
        );
        s.write(
            "testdata/script/loop.txtar",
            &marked,
            "mark the hypercase as a known gap",
        );
        let r = s.update("judged", &[]);
        s.passes(&r);
        s.cat_input("testdata/script/loop.txtar");
        s.bytes_are(
            &format!("{}script/loop.hypercase/out/echo/error.txt", rust_harness(".")),
            "stack overflow\nin hypercase_selftest::fixtures::run_steered\n",
        );
        let r = s.normal("judged", &[]);
        s.passes(&r);
        s.done();
    });
}

/// A test that asks Has of a flaw the package doesn't register, or
/// registers with another description, fails its hypercase, and no update writes
/// it. Only a call that runs is checked: a test whose call of Has with an
/// unregistered flaw runs on one input fails that hypercase alone.
#[test]
fn test_has_relations() {
    run("TestHasRelations", || {
        let mut s = sandbox("TestHasRelations", "expected");
        let looped = s.read("testdata/script/loop.txtar");
        let unregistered = "The test called Has with the flaw circular, and the package registers no flaw of that name.\nRegister the flaw, or fix the test. An update writes nothing for this hypercase.";
        let r = s.normal("has-unregistered", &[]);
        s.fails(&r, &[unregistered]);
        s.result(&r, "script/loop/echo", Status::Fail);
        let r = s.update("has-unregistered", &[]);
        s.fails(&r, &[unregistered]);
        s.same("testdata/script/loop.txtar", &looped);
        let r = s.normal("has-other-description", &[]);
        s.fails(
            &r,
            &["The test called Has with a flaw named circular, which the package registers with another description.\nKeep one declaration of circular, with one description: register it, and give it to Has."],
        );
        // A flaw registered in a later register call, as from a file
        // initialized after the suite's, is accepted.
        let r = s.normal("has-registered-later", &[]);
        s.result(&r, "script/loop/echo", Status::Pass);
        s.edit(
            "testdata/script/loop.txtar",
            "echo asks Has of an unregistered flaw on loop alone",
            insert("in/do/has", "typo\n", "out/"),
        );
        let r = s.update("judged", &[]);
        s.fails(
            &r,
            &["The test called Has with the flaw typo, and the package registers no flaw of that name."],
        );
        s.result(&r, "script/loop/echo", Status::Fail);
        s.result(&r, "script/reworded/echo", Status::Pass);
        s.done();
    });
}

#[test]
fn test_flaw_refusals() {
    run("TestFlawRefusals", || {
        let mut s = sandbox("TestFlawRefusals", "expected");
        for (reg, want) in [
            (
                "two-flaws",
                "hypercase: two flaws are named circular. Register each flaw once.",
            ),
            (
                "bad-flaw-name",
                "hypercase: the name breaks the naming rule",
            ),
        ] {
            let r = s.normal(reg, &[]);
            s.fails(&r, &[want]);
        }
        s.done();
    });
}

#[test]
fn test_flaw_without_description() {
    run("TestFlawWithoutDescription", || {
        let mut s = sandbox("TestFlawWithoutDescription", "unknown-flaw");
        let want = "the flaw circular has no description.";
        let r = s.update("flaw-nodesc", &[]);
        s.fails(&r, &[want]);
        if !s.exists(&format!(
            "{}script/loopy.hypercase/out/echo/values.txt",
            rust_harness(".")
        )) {
            s.error("the update didn't write outputs");
        }
        let r = s.normal("flaw-nodesc", &[]);
        s.fails(&r, &[want]);
        s.done();
    });
}
