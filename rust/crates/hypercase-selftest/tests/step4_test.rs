// Ported from github.com/sdboyer/hypercase/step4_test.go (38d7609).
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

//! Step 4: errors and known gaps.

mod common;

use common::*;
use hypercase_selftest::sandbox::insert;

/// The Rust arguments that select the cells of three of the gaps fixture's
/// cases, as Go's `-run=TestCorpus/script/(negative|div-zero|missed-loop)/`
/// does: the rewrite table's selection.
const THREE_GAPS: &[&str] = &[
    "script/",
    "--skip",
    "script/other-column/",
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
        // The update leaves the properties section as it was, and so the case.
        s.same("testdata/script/loop.txtar", &looped);
        let r = s.normal("judged", &[]);
        s.passes(&r);
        // With its outputs stripped, an update writes the same archive again.
        let at = find(&looped, b"-- out/").expect("the archive's outputs");
        s.write(
            "testdata/script/loop.txtar",
            &looped[..at],
            "strip the outputs",
        );
        let r = s.update("judged", &[]);
        s.passes(&r);
        s.same("testdata/script/loop.txtar", &looped);
        s.done();
    });
}

/// A test that fails on an error its input states nothing about fails its
/// case, and the update writes nothing for it.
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
            &[&format!("{want} An update writes nothing for this cell.")],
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

/// A property the input states and the test doesn't read changes nothing
/// of the test's verdict.
#[test]
fn test_flaw_unread() {
    run("TestFlawUnread", || {
        let mut s = sandbox("TestFlawUnread", "unread-property");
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

/// A known weakness of a test that judges an error by the properties its
/// input states: it tests that the code errs, not why. A case with a cycle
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
        let mut s = sandbox("TestUnknownFlaw", "unknown-property");
        let want = "testdata/script/loopy.txtar: properties states loopy, and no registry under the workspace-root corpus lists a property of that name.\nDeclare the property, or correct the line.";
        let r = s.normal("judged", &[]);
        s.fails(&r, &[want, "out/echo/values.txt has no golden."]);
        let r = s.update("judged", &[]);
        s.passes(&r);
        s.cat("testdata/script/loopy.txtar");
        if !holds(
            &s.read("testdata/script/loopy.txtar"),
            "-- out/echo/values.txt --",
        ) {
            s.error("the update didn't write the case's outputs");
        }
        s.done();
    });
}

#[test]
fn test_flaws_form() {
    run("TestFlawsForm", || {
        let mut s = sandbox("TestFlawsForm", "properties-form");
        let lines = s.read("testdata/script/lines.txtar");
        let sections = s.read("testdata/script/sections.txtar");
        let want = [
            "testdata/script/lines.txtar has problems of form",
            "properties, line 2: the line is blank",
            "properties, line 3: circular is stated twice, on lines 1 and 3",
            r#"properties, line 4: "Circular" is not one property's name"#,
            r#"properties, line 5: "circular dangling" is not one property's name"#,
            "testdata/script/sections.txtar has problems of form",
            "properties: the section is empty",
            "properties/x: properties is one section, with nothing below it",
            "gaps/x: gaps is one section, with nothing below it",
        ];
        let r = s.normal("judged", &[]);
        s.fails(&r, &want);
        let r = s.update("judged", &[]);
        s.contains(
            &r,
            &["testdata/script/lines.txtar has problems of form, so none of its cells run, and no update writes it. The root-package check reports them."],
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
            "gaps, line 1: the line names echo and has no text: say what is right, and the issue it waits on",
            "gaps, line 2: the column's name is followed by more than one space",
            "gaps, line 3: the line is blank",
            "gaps, line 5: lines 4 and 5 both mark the cell of echo",
            r#"gaps, line 6: the line starts with "perturbation/Looped", which is not perturbation/<name> for a perturbation's name"#,
            "gaps, line 7: the line names perturbation/looped echo and has no text",
            "testdata/script/empty.txtar has problems of form",
            "gaps: the section is empty",
        ];
        let r = s.normal("judged", &[]);
        s.fails(&r, &want);
        let r = s.update("judged", &[]);
        s.contains(
            &r,
            &["testdata/script/lines.txtar has problems of form, so none of its cells run, and no update writes it. The root-package check reports them."],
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
        // A marked case passes while its run reproduces its files and its test
        // still fails: one that errs wrongly, one that doesn't err though the
        // input states circular, and one whose test finds its output wrong.
        s.result(&r, "script/negative/echo", Status::Pass);
        s.result(&r, "script/missed-loop/echo", Status::Pass);
        s.result(&r, "script/div-zero/echo", Status::Pass);
        s.fails(
            &r,
            &[
                "testdata/script/other-column.txtar: gaps, line 1, names format, and no registry has a column of that name over the corpus script.\nRegister the column, or remove the line.",
                "testdata/script/out-of-place.txtar has update-written sections out of their place.",
                // unwritten: a marked cell with no files is written like any
                // other.
                "out/echo/values.txt has no golden.",
            ],
        );
        let negative = s.read("testdata/script/negative.txtar");
        let div_zero = s.read("testdata/script/div-zero.txtar");
        let out_of_place = s.read("testdata/script/out-of-place.txtar");

        let r = s.update("judged", &[]);
        s.passes(&r);
        s.same("testdata/script/negative.txtar", &negative);
        s.same("testdata/script/div-zero.txtar", &div_zero);
        // The update moves a frozen cell's sections into place, and never
        // changes their bytes.
        s.cat("testdata/script/out-of-place.txtar");
        let got = s.read("testdata/script/out-of-place.txtar");
        if got == out_of_place
            || !got.ends_with(b"-- out/echo/a.txt --\na\n-- out/echo/b.txt --\nb\n-- out/echo/failure --\nb.txt says b, and should say a.\n-- out/echo/inputs --\na.txt\n  in/do/out/a.txt\nb.txt\n  in/do/out/b.txt\n-- out/echo/outcome --\nfailed\nreads circular dangling\n")
        {
            s.error("the update didn't put the frozen cell's sections in place, as they were");
        }
        // A marked case with no committed files is written by an update, its
        // test's failure with it.
        s.cat("testdata/script/unwritten.txtar");
        let got = s.read("testdata/script/unwritten.txtar");
        if !holds(&got, "-- out/echo/values.txt --\nA1 0.3333\n")
            || !holds(
                &got,
                "-- out/echo/failure --\nA1 is 0.3333, and should round to 0.33.\n",
            )
        {
            s.error("the update didn't write the marked case that had no files");
        }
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
            r#"The cell is frozen by its known gap, gaps line 1: "echo A negative number is valid, and evaluates to itself. Waits on sheets#3.""#,
            "out/echo/error.txt differs (-committed +got):",
            "out/echo/values.txt differs (-committed +got):",
            "out/echo/c.txt is new",
            "If the gap is closed, remove the line. If the wrong behavior changed shape, delete the cell's files.",
        ];
        let failed = |s: &mut Sandbox, r: &Run| {
            for cell in [
                "script/negative/echo",
                "script/div-zero/echo",
                "script/missed-loop/echo",
            ] {
                s.result(r, cell, Status::Fail);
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

        // A case whose test now passes fails, saying the gap closed.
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
            &["gaps, line 1, marks the cell, and its test passes.\nIf the gap is closed, remove the line."],
        );
        s.same("testdata/script/negative.txtar", &stopped);

        // The gap closed: with the line removed, a normal run says the update
        // removes the failure file, which is the verdict's, and leaves the
        // error.txt the code no longer writes to a person. The update writes
        // the case.
        let no_gap = String::from_utf8(stopped).expect("a UTF-8 archive").replacen(
            "-- gaps --\necho A negative number is valid, and evaluates to itself. Waits on sheets#3.\n",
            "",
            1,
        );
        s.write(
            "testdata/script/negative.txtar",
            no_gap.as_bytes(),
            "remove the gaps line",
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
            &[("out/echo/outcome", "passed\nreads circular dangling\n")],
            &["out/echo/failure"],
        );
        s.note("the orphaned error.txt is a person's to remove");

        // The wrong behavior changed shape: with the files deleted and the line
        // kept, the next update writes them, and the cell is frozen again.
        let div_zero = String::from_utf8(edited[1].clone()).expect("a UTF-8 archive").replacen(
            "-- out/echo/failure --\nA1 is 0, and should be #DIV/0!.\n-- out/echo/inputs --\nvalues.txt\n  in/do/out/values.txt\n-- out/echo/outcome --\nfailed\nreads circular dangling\n-- out/echo/values.txt --\nA1 0\n",
            "",
            1,
        );
        s.write(
            "testdata/script/div-zero.txtar",
            div_zero.as_bytes(),
            "delete the frozen cell's files",
        );
        let r = s.update("judged", &["script/div-zero/"]);
        s.passes(&r);
        s.cat("testdata/script/div-zero.txtar");
        // The root-package check fails on the fixture's other archives,
        // whatever the harness's filter selects.
        let r = s.normal("judged", &["script/div-zero/"]);
        s.result(&r, "script/div-zero/echo", Status::Pass);
        s.done();
    });
}

#[test]
fn test_panic_is_never_expected() {
    run("TestPanicIsNeverExpected", || {
        let mut s = sandbox("TestPanicIsNeverExpected", "panic-states");
        // A panic fails its case though the input states a property the test
        // reads, and the update writes nothing for it.
        let want =
            "echo panicked: stack overflow\nFix the code. An update writes nothing for this cell.";
        let looped = s.read("testdata/script/loop.txtar");
        let r = s.normal("judged", &[]);
        s.fails(&r, &[want]);
        let r = s.update("judged", &[]);
        s.fails(&r, &[want]);
        s.same("testdata/script/loop.txtar", &looped);
        // With a gaps line, the update writes the case, and it passes while its
        // error.txt matches.
        let mut marked = looped;
        marked.extend_from_slice(
            b"-- gaps --\necho A cycle is an error, not a crash. Waits on sheets#9.\n",
        );
        s.write(
            "testdata/script/loop.txtar",
            &marked,
            "mark the cell as a known gap",
        );
        let r = s.update("judged", &[]);
        s.passes(&r);
        s.cat("testdata/script/loop.txtar");
        if !holds(
            &s.read("testdata/script/loop.txtar"),
            "-- out/echo/error.txt --\nstack overflow\n",
        ) {
            s.error("the update didn't write the panic's value as error.txt");
        }
        let r = s.normal("judged", &[]);
        s.passes(&r);
        s.done();
    });
}

/// A test that asks Has of a property the package doesn't register, or
/// registers with another description, fails its case, and no update writes
/// it. Only a call that runs is checked: a test whose call of Has with an
/// unregistered property runs on one input fails that case alone.
#[test]
fn test_has_relations() {
    run("TestHasRelations", || {
        let mut s = sandbox("TestHasRelations", "expected");
        let looped = s.read("testdata/script/loop.txtar");
        let unregistered = "The test called Has with the property circular, and the package registers no property of that name.\nRegister the property, or fix the test. An update writes nothing for this cell.";
        let r = s.normal("has-unregistered", &[]);
        s.fails(&r, &[unregistered]);
        s.result(&r, "script/loop/echo", Status::Fail);
        let r = s.update("has-unregistered", &[]);
        s.fails(&r, &[unregistered]);
        s.same("testdata/script/loop.txtar", &looped);
        let r = s.normal("has-other-description", &[]);
        s.fails(
            &r,
            &["The test called Has with a property named circular, which the package registers with another description.\nKeep one declaration of circular, with one description: register it, and give it to Has."],
        );
        // A property registered in a later register call, as from a file
        // initialized after the suite's, is accepted.
        let r = s.normal("has-registered-later", &[]);
        s.result(&r, "script/loop/echo", Status::Pass);
        s.edit(
            "testdata/script/loop.txtar",
            "echo asks Has of an unregistered property on loop alone",
            insert("in/do/has", "typo\n", "out/"),
        );
        let r = s.update("judged", &[]);
        s.fails(
            &r,
            &["The test called Has with the property typo, and the package registers no property of that name."],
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
                "two-properties",
                "hypercase: two properties are named circular. Register each property once.",
            ),
            (
                "bad-property-name",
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
        let mut s = sandbox("TestFlawWithoutDescription", "unknown-property");
        let want = "the property circular has no description.";
        let r = s.update("property-nodesc", &[]);
        s.fails(&r, &[want]);
        if !holds(
            &s.read("testdata/script/loopy.txtar"),
            "-- out/echo/values.txt --",
        ) {
            s.error("the update didn't write outputs");
        }
        let r = s.normal("property-nodesc", &[]);
        s.fails(&r, &[want]);
        s.done();
    });
}
