// Ported from github.com/sdboyer/hypercase/step8_test.go (38d7609).
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

//! Step 8: outcomes, Codes, classifiers and corpus checks.

mod common;

use std::collections::BTreeMap;

use common::*;
use hypercase::archive::{self, InputId, OUTCOME_FILE, TestId};
use hypercase::internal::registry;
use hypercase::toolchain::LANG;
use hypercase_selftest::closings::rust_test;
use hypercase_selftest::sandbox::{drop_sections, insert, set};

const TWICE: &str = "testdata/script/twice.txtar";

fn text(data: Vec<u8>) -> String {
    String::from_utf8(data).expect("a UTF-8 file")
}

/// Every hypercase has an outcome, its test's verdict, whatever its state:
/// passed or failed, with the codes the project's Codes gives the error the
/// test wrote, sorted and each once, and the flaws the input states that
/// the test read; panicked; and skipped with the probe's reason. A
/// classifier adds a detail to a hypercase that ran and returned, from what it
/// consumed and what the run produced.
#[test]
fn test_outcomes() {
    run("TestOutcomes", || {
        let mut s = sandbox("TestOutcomes", "outcomes");
        let r = s.update("outcomes", &[]);
        s.passes(&r);
        for (name, outcome) in [
            ("passed", "passed\n"),
            ("codes", "passed\ncodes S1 S2\nreads circular\n"),
            ("no-codes", "passed\nreads circular\n"),
            ("panicked", "panicked\n"),
            ("skipped", "skipped the hypercase is for no one\n"),
            ("detail", "passed div-zero\n"),
            ("file-detail", "passed big\n"),
            (
                "error-detail",
                "passed saw-error\ncodes S1\nreads circular\n",
            ),
        ] {
            s.has_sections(
                &format!("testdata/script/{name}.txtar"),
                &[("out/echo/rust/outcome", outcome)],
                &[],
            );
        }
        s.has_sections("testdata/script/skipped.txtar", &[], &["out/echo/rust/"]);
        for name in ["passed", "codes", "skipped", "error-detail"] {
            s.cat_input(&format!("testdata/script/{name}.txtar"));
        }
        // The registry records the classifier, and that the project gives
        // Codes.
        s.cat("testdata/hypercase/rust/_top/registry.json");
        let reg = text(s.read("testdata/hypercase/rust/_top/registry.json"));
        for want in [
            r#""codes": true"#,
            r#""classifier": {"#,
            r#""name": "steered""#,
        ] {
            if !reg.contains(want) {
                s.error(format!("the registry doesn't hold {want}:\n{reg}"));
            }
        }
        let r = s.normal("outcomes", &[]);
        s.passes(&r);

        // The outcome is a golden.
        s.edit(
            "testdata/script/codes.txtar",
            "record another code",
            set(
                "out/echo/rust/outcome",
                "passed\ncodes S1\nreads circular\n",
            ),
        );
        let r = s.normal("outcomes", &[]);
        s.fails(
            &r,
            &["script/codes: echo errs with two codes, one of them twice.\n    echo: Does what the input's do/ tree says.\n    out/echo/outcome differs (-golden +got):\n      passed\n    - codes S1\n    + codes S1 S2\n      reads circular"],
        );
        s.edit(
            "testdata/script/skipped.txtar",
            "record another reason",
            set("out/echo/rust/outcome", "skipped no reason\n"),
        );
        let r = s.normal("outcomes", &[]);
        s.fails(
            &r,
            &["out/echo/outcome differs (-golden +got):\n    - skipped no reason\n    + skipped the hypercase is for no one"],
        );
        s.done();
    });
}

/// A classifier reads whether the hypercase's test failed, as it reads the error
/// and the files: here, on a known gap, whose test fails, and on one whose
/// test passes.
#[test]
fn test_classifier_reads_verdict() {
    run("TestClassifierReadsVerdict", || {
        let mut s = sandbox("TestClassifierReadsVerdict", "outcomes");
        let (failed, passed) = (
            "testdata/script/verdict-failed.txtar",
            "testdata/script/verdict-passed.txtar",
        );
        s.write(
            failed,
            b"echo's test fails, where a known gap marks the hypercase.\n-- in/cl/failed --\nyes\n-- in/do/errorf --\nthe values are wrong\n-- gaps --\necho/rust The values are wrong. Waits on sheets#9.\n",
            "a known gap, whose classifier reads the verdict",
        );
        s.write(
            passed,
            b"echo's test passes.\n-- in/cl/failed --\nyes\n",
            "a hypercase whose classifier reads the verdict",
        );
        let r = s.update("outcomes", &[]);
        s.passes(&r);
        s.has_sections(
            failed,
            &[("out/echo/rust/outcome", "failed saw-failure\n")],
            &[],
        );
        s.has_sections(
            passed,
            &[("out/echo/rust/outcome", "passed saw-pass\n")],
            &[],
        );
        let r = s.normal("outcomes", &[]);
        s.passes(&r);
        s.done();
    });
}

/// A hypercase's outcome lists the flaws its input states that its test read,
/// and no other. So when echo, which reads circular, starts reading
/// dangling too, the outcome of the sheet that states dangling changes,
/// and no other hypercase's file does: not the circular sheet's, nor the one
/// that states no flaw.
#[test]
fn test_reads_stated() {
    run("TestReadsStated", || {
        let mut s = sandbox("TestReadsStated", "empty");
        let (looped, calm, both) = (
            "testdata/script/loop.txtar",
            "testdata/script/calm.txtar",
            "testdata/script/both.txtar",
        );
        s.write(
            looped,
            b"A1 and B1 refer to each other.\n-- in/do/error --\nA1 -> B1 -> A1: cycle\n-- flaws --\ncircular\n",
            "a circular sheet",
        );
        s.write(
            calm,
            b"A1 is a number.\n-- in/do/out/values.txt --\nA1 1\n",
            "a sheet that states no flaw",
        );
        s.write(
            both,
            b"A1 refers to itself, and B1 to C1, which the sheet doesn't have.\n-- in/do/error --\nA1 -> A1: cycle\n-- flaws --\ncircular\ndangling\n",
            "a sheet that states both flaws",
        );
        let r = s.update("judged-circular", &[]);
        s.passes(&r);
        s.has_sections(
            looped,
            &[("out/echo/rust/outcome", "passed\nreads circular\n")],
            &[],
        );
        s.has_sections(calm, &[("out/echo/rust/outcome", "passed\n")], &[]);
        s.has_sections(
            both,
            &[("out/echo/rust/outcome", "passed\nreads circular\n")],
            &[],
        );
        let (before_loop, before_calm) = (s.merged(looped), s.merged(calm));
        let r = s.normal("judged", &[]);
        s.fails(
            &r,
            &["out/echo/outcome differs (-golden +got):\n      passed\n    - reads circular\n    + reads circular dangling"],
        );
        s.result(&r, "script/both/echo", Status::Fail);
        s.result(&r, "script/loop/echo", Status::Pass);
        s.result(&r, "script/calm/echo", Status::Pass);
        let r = s.update("judged", &[]);
        s.passes(&r);
        s.same_merged(looped, &before_loop);
        s.same_merged(calm, &before_calm);
        s.has_sections(
            both,
            &[("out/echo/rust/outcome", "passed\nreads circular dangling\n")],
            &[],
        );
        let r = s.normal("judged", &[]);
        s.passes(&r);
        s.done();
    });
}

/// Records what happens to a known gap whose committed outcome lists a
/// flaw its input doesn't state, as one committed when an outcome listed
/// every flaw its test read may: its run's outcome differs in its reads
/// alone, so the hypercase fails, and no update rewrites it. Once a person
/// deletes the outcome, the next update adds it. #203 asks whether an
/// update should rewrite such an outcome itself.
#[test]
fn test_known_gap_stale_reads() {
    run("TestKnownGapStaleReads", || {
        let mut s = sandbox("TestKnownGapStaleReads", "empty");
        let negative = "testdata/script/negative.txtar";
        s.write_merged(
            negative,
            b"A1 is a negative number, on which the code wrongly errs.\n-- in/do/error --\nA1: unexpected \"-\"\n-- gaps --\necho/rust A negative number is valid, and evaluates to itself. Waits on sheets#3.\n-- out/echo/rust/error.txt --\nA1: unexpected \"-\"\n-- out/echo/rust/failure --\nan error, and the input states none of circular, dangling: A1: unexpected \"-\"\n-- out/echo/rust/inputs --\nerror.txt\n-- out/echo/rust/outcome --\nfailed\nreads circular dangling\n",
            "a known gap whose outcome lists flaws its input doesn't state",
        );
        let stale = s.merged(negative);
        let want = "out/echo/outcome differs (-committed +got):\n  failed\n- reads circular dangling\nIf the gap is closed, remove the line. If the wrong behavior changed shape, delete the hypercase's files.";
        let r = s.update("judged", &[]);
        s.fails(&r, &[want]);
        s.same_merged(negative, &stale);
        let r = s.normal("judged", &[]);
        s.fails(&r, &[want]);
        s.edit(
            negative,
            "delete the known gap's outcome",
            drop_sections("out/echo/rust/outcome"),
        );
        let r = s.update("judged", &[]);
        s.passes(&r);
        s.has_sections(negative, &[("out/echo/rust/outcome", "failed\n")], &[]);
        let r = s.normal("judged", &[]);
        s.passes(&r);
        s.done();
    });
}

/// A hypercase whose code, classifier or probe gives what an outcome can't hold
/// fails, naming it, and so does a classifier or a Codes that fails or
/// panics, whether or not a gap marks the hypercase. An update writes
/// nothing for such a hypercase, nor asks for a golden it wouldn't write, and
/// the hypercase's committed outcome, if any, is left, not reported as an
/// orphan.
#[test]
fn test_outcome_failures() {
    run("TestOutcomeFailures", || {
        let mut s = sandbox("TestOutcomeFailures", "outcome-failures");
        let want = [
            "script/bad-code: Codes gives a code with a space in it.\n    echo: Does what the input's do/ tree says.\n    The project's Codes gave echo's error a code an outcome can't hold: the code \"a b\" can't be held in an outcome: a code is not empty, and holds no space, semicolon, carriage return or newline.\n    Fix Codes. An update writes nothing for this hypercase.",
            "script/codes-panic: Codes panics on echo's error.\n    echo: Does what the input's do/ tree says.\n    The project's Codes panicked on echo's error: codes boom\n    Fix Codes. An update writes nothing for this hypercase.",
            "script/cl-error: The classifier fails.\n    echo: Does what the input's do/ tree says.\n    echo's classifier steered failed: no detail today\n    Fix the classifier. An update writes nothing for this hypercase.",
            "script/cl-panic: The classifier panics.\n    echo: Does what the input's do/ tree says.\n    echo's classifier steered panicked: classifier boom\n    Fix the classifier. An update writes nothing for this hypercase.",
            "script/cl-bad: The classifier gives a detail with a space at its start.\n    echo: Does what the input's do/ tree says.\n    echo's classifier steered gave a detail an outcome can't hold: \" padded\" can't be held in an outcome: it is one line, not empty, with no space at either end.\n    Fix the classifier. An update writes nothing for this hypercase.",
            "script/reason: echo's probe says no with a reason of two lines.\n    echo: Does what the input's do/ tree says.\n    echo's probe said the input isn't for it, with a reason an outcome can't hold: \"two\\nlines\" can't be held in an outcome: it is one line, not empty, with no space at either end.\n    Fix the probe. An update writes nothing for this hypercase.",
        ];
        let failing = [
            "bad-code",
            "codes-panic",
            "cl-error",
            "cl-panic",
            "cl-bad",
            "reason",
        ];
        let r = s.update("outcomes", &[]);
        s.fails(&r, &want);
        for name in failing {
            let p = format!("testdata/script/{name}.txtar");
            s.has_sections(&p, &[], &["out/"]);
            if s.exists(&p) && holds(&s.merged(&p).format(), "-- out/") {
                s.error(format!("the update wrote to {name}, whose hypercase failed"));
            }
        }
        s.has_sections(
            "testdata/script/fine.txtar",
            &[("out/echo/rust/outcome", "passed\n")],
            &[],
        );
        let r = s.normal("outcomes", &[]);
        s.fails(&r, &want);
        // No update writes these hypercases, so no file of theirs is one to write,
        // and a file that differs from its golden says so.
        s.lacks(&r, &["has no golden"]);
        let cl_panic = s.merged("testdata/script/cl-panic.txtar");
        s.edit(
            "testdata/script/cl-panic.txtar",
            "commit a values.txt the run no longer gives",
            set("out/echo/rust/values.txt", "A1 7\n"),
        );
        let r = s.normal("outcomes", &[]);
        s.fails(
            &r,
            &["script/cl-panic: The classifier panics.\n    echo: Does what the input's do/ tree says.\n    echo's classifier steered panicked: classifier boom\n    Fix the classifier. An update writes nothing for this hypercase.\n    out/echo/values.txt differs (-golden +got):\n    - A1 7\n    + A1 6\n    Fix the problems above first. An update writes nothing for this hypercase."],
        );
        s.lacks(&r, &["has no golden", "If the change is intended"]);
        s.restore_merged(
            "testdata/script/cl-panic.txtar",
            &cl_panic,
            "restore the hypercase",
        );

        // A gap excuses none of these: each hypercase fails the same when one marks
        // it, and an update writes nothing for it.
        let mut unmarked = BTreeMap::new();
        for name in failing {
            let p = format!("testdata/script/{name}.txtar");
            unmarked.insert(name, s.merged(&p));
            s.edit(
                &p,
                "mark the hypercase",
                insert(
                    "gaps",
                    "echo/rust The hypercase has an outcome. Waits on sheets#10.\n",
                    "out/",
                ),
            );
        }
        for update in [false, true] {
            let r = s.run(".", "outcomes", update, &[]);
            s.fails(&r, &want);
            s.lacks(
                &r,
                &[
                    "has no golden",
                    "marks the hypercase: \"",
                    "If the change is intended",
                ],
            );
        }
        for name in failing {
            let p = format!("testdata/script/{name}.txtar");
            s.has_sections(&p, &[], &["out/"]);
            s.restore_merged(&p, &unmarked[name], "remove the line");
        }

        // Such a hypercase has no outcome to judge, so a committed one is no orphan,
        // whether or not, and the update leaves it.
        let cl_error = "testdata/script/cl-error.txtar";
        s.edit(
            cl_error,
            "commit the hypercase's files, as before the classifier failed",
            |a| {
                set("out/echo/rust/outcome", "passed\n")(a);
                set("out/echo/rust/values.txt", "A1 6\n")(a);
            },
        );
        let committed = s.merged(cl_error);
        let cl_fails = "script/cl-error: The classifier fails.\n    echo: Does what the input's do/ tree says.\n    echo's classifier steered failed: no detail today\n    Fix the classifier. An update writes nothing for this hypercase.";
        for update in [false, true] {
            let r = s.run(".", "outcomes", update, &[]);
            s.fails(&r, &[cl_fails]);
            s.lacks(
                &r,
                &[
                    "out/echo/outcome is an output the run no longer produces",
                    "has no golden",
                ],
            );
        }
        s.same_merged(cl_error, &committed);
        s.edit(
            cl_error,
            "mark the hypercase with a gap",
            insert(
                "gaps",
                "echo/rust The classifier gives a detail. Waits on sheets#10.\n",
                "out/",
            ),
        );
        let committed = s.merged(cl_error);
        for update in [false, true] {
            let r = s.run(".", "outcomes", update, &[]);
            s.fails(&r, &[cl_fails]);
            s.lacks(
                &r,
                &[
                    "out/echo/outcome is no longer produced",
                    "marks the hypercase: \"",
                ],
            );
        }
        s.same_merged(cl_error, &committed);

        // A known gap no update writes still reports what its run makes that
        // differs from what it holds, and promises no write: its problems keep
        // an update from writing it, and so does the line that marks it.
        let known = format!(
            "{cl_fails}\n    gaps, line 1, marks the hypercase: \"echo/rust The classifier gives a detail. Waits on sheets#10.\"\n    Its committed files record today's behavior, and the run now produces different ones:\n"
        );
        s.edit(
            cl_error,
            "commit a values.txt the run no longer gives",
            set("out/echo/rust/values.txt", "A1 7\n"),
        );
        let committed = s.merged(cl_error);
        for update in [false, true] {
            let r = s.run(".", "outcomes", update, &[]);
            s.fails(
                &r,
                &[&format!("{known}    out/echo/values.txt differs (-committed +got):\n    - A1 7\n    + A1 6\n    Fix the problems above. An update writes nothing for this hypercase, as a gap marks it while it has committed files.")],
            );
            s.lacks(&r, &["the next update writes"]);
        }
        s.same_merged(cl_error, &committed);
        s.edit(
            cl_error,
            "commit only the known gap's outcome",
            drop_sections("out/echo/rust/values.txt"),
        );
        let committed = s.merged(cl_error);
        for update in [false, true] {
            let r = s.run(".", "outcomes", update, &[]);
            s.fails(
                &r,
                &[&format!("{known}    out/echo/values.txt is new\n    Fix the problems above. An update writes nothing for this hypercase, as a gap marks it while it has committed files.")],
            );
            s.lacks(&r, &["the next update writes"]);
        }
        s.same_merged(cl_error, &committed);
        s.edit(
            cl_error,
            "commit a file the run doesn't give, and the values.txt it does",
            |a| {
                insert("out/echo/rust/g.txt", "x\n", "out/echo/rust/outcome")(a);
                set("out/echo/rust/values.txt", "A1 6\n")(a);
            },
        );
        let committed = s.merged(cl_error);
        for update in [false, true] {
            let r = s.run(".", "outcomes", update, &[]);
            s.fails(
                &r,
                &[&format!("{known}    out/echo/g.txt is no longer produced\n    Fix the problems above. An update writes nothing for this hypercase, as a gap marks it while it has committed files.")],
            );
            s.lacks(&r, &["the next update writes"]);
        }
        s.same_merged(cl_error, &committed);
        s.done();
    });
}

/// A classifier's name follows the naming rule, and it has a description.
///
/// Go's cl-no-classify gives a classifier no Classify, which doesn't
/// compile here, as hypercase's Classifier doctest shows, and a rule of
/// the rewrite table drops its run from the transcript.
#[test]
fn test_classifier_refusals() {
    run("TestClassifierRefusals", || {
        let mut s = sandbox("TestClassifierRefusals", "outcomes");
        let r = s.normal("cl-bad-name", &[]);
        s.fails(&r, &["hypercase: the name breaks the naming rule"]);
        s.no_results(&r);
        // The hypercases are written, so the run fails on the description alone.
        let r = s.update("outcomes", &[]);
        s.passes(&r);
        let r = s.normal("cl-no-description", &[]);
        s.fails(
            &r,
            &["the suite echo's classifier steered has no description.\nAdd one: it says what the classifier's details mean, in prose."],
        );
        s.done();
    });
}

/// A hypercase a gap marked before outcomes were written has none. A normal run fails
/// on it, and says to run the update, which adds the outcome and changes
/// nothing else, when the hypercase's other files match the run. A known gap
/// whose files differ gains nothing, and fails as before, and so does one
/// whose run fails in a way that keeps an update from writing a hypercase.
#[test]
fn test_known_gap_outcome() {
    run("TestKnownGapOutcome", || {
        let mut s = sandbox("TestKnownGapOutcome", "gaps");
        let negative = "testdata/script/negative.txtar";
        let before = s.merged(negative);
        s.edit(
            negative,
            "drop the known gap's outcome, as before outcomes were written",
            drop_sections("out/echo/rust/outcome"),
        );
        let r = s.normal("judged", &[]);
        s.fails(
        &r,
        &["script/negative: A1 is a negative number, on which the code wrongly errs.\n    echo: Does what the input's do/ tree says.\n    gaps, line 1, marks the hypercase: \"echo/rust A negative number is valid, and evaluates to itself. Waits on sheets#3.\"\n    Its committed files match the run, and it has no out/echo/outcome, which every hypercase that ran has.\n    Run FIXTURE_UPDATE_GOLDEN=1 cargo test --workspace to add it. The update adds the outcome and changes nothing else."],
    );
        let r = s.update("judged", &[]);
        s.passes(&r);
        s.same_merged(negative, &before);

        s.edit(
            negative,
            "drop the outcome, and change the recorded error",
            |a| {
                drop_sections("out/echo/rust/outcome")(a);
                set("out/echo/rust/error.txt", "A1: bad number\n")(a);
            },
        );
        let edited = s.merged(negative);
        let want = "Its committed files record today's behavior, and the run now produces different ones:\n    out/echo/error.txt differs (-committed +got):";
        let r = s.normal("judged", &[]);
        s.fails(&r, &[want]);
        s.lacks(&r, &["which every hypercase that ran has"]);
        let r = s.update("judged", &[]);
        s.fails(&r, &[want]);
        s.same_merged(negative, &edited);

        // A known gap whose run fails otherwise gains no outcome: an update
        // writes nothing for it, and no run says to add one.
        s.restore_merged(negative, &before, "restore the known gap");
        s.edit(
            negative,
            "drop the outcome, and give the run an undeclared output, committed too",
            |a| {
                drop_sections("out/echo/rust/outcome")(a);
                insert("in/do/out/zz.undeclared", "z\n", "gaps")(a);
                set("out/echo/rust/zz.undeclared", "z\n")(a);
            },
        );
        let edited = s.merged(negative);
        let undeclared = "out/echo/zz.undeclared is not declared.\n    Declare it in echo's Outputs, with a description, or fix the code. An update writes nothing for this hypercase.";
        let r = s.update("judged", &[]);
        s.fails(&r, &[undeclared]);
        s.lacks(&r, &["which every hypercase that ran has"]);
        s.same_merged(negative, &edited);
        let r = s.normal("judged", &[]);
        s.fails(&r, &[undeclared]);
        s.lacks(&r, &["which every hypercase that ran has"]);
        s.done();
    });
}

/// A project that starts supplying Codes changes the outcome of each hypercase
/// whose error Codes gives a code, a known gap included. The known gap
/// fails, and the update writes nothing for it, until a person deletes its
/// outcome: the next update adds it, and changes nothing else. A known gap
/// whose error Codes gives no code keeps its outcome.
#[test]
fn test_known_gap_outcome_codes() {
    run("TestKnownGapOutcomeCodes", || {
        let mut s = sandbox("TestKnownGapOutcomeCodes", "gaps");
        let negative = "testdata/script/negative.txtar";
        let original = s.merged(negative);
        s.remove_archive(
            "testdata/script/other-test.txtar",
            "remove the input whose gap fails every normal run",
        );
        s.edit(
            negative,
            "give the known gap an error that Codes, once supplied, gives the code S1",
            |a| {
                set("in/do/error", "codes S1\n")(a);
                set("out/echo/rust/error.txt", "codes S1\n")(a);
                set(
                    "out/echo/rust/failure",
                    "an error, and the input states none of circular, dangling: codes S1\n",
                )(a);
            },
        );
        let edited = s.merged(negative);
        let r = s.update("judged", &[]);
        s.passes(&r);
        s.same_merged(negative, &edited);
        let r = s.normal("judged", &[]);
        s.passes(&r);

        let want = "Its committed files record today's behavior, and the run now produces different ones:\n    out/echo/outcome differs (-committed +got):";
        let r = s.update("judged-codes", &[]);
        s.fails(&r, &[want]);
        s.same_merged(negative, &edited);
        let r = s.normal("judged-codes", &[]);
        s.fails(&r, &[want]);

        s.edit(
            negative,
            "drop the known gap's outcome",
            drop_sections("out/echo/rust/outcome"),
        );
        let mut files = s.snapshot();
        let outcome = s.harness_file(negative, "out/echo/rust/outcome");
        s.set_member(&mut files, &outcome, b"failed\ncodes S1\n");
        let r = s.update("judged-codes", &[]);
        s.passes(&r);
        s.unchanged(&files);
        let r = s.normal("judged-codes", &[]);
        s.passes(&r);

        s.restore_merged(
            negative,
            &original,
            "restore the known gap, whose error Codes gives no code",
        );
        let r = s.normal("judged-codes", &[]);
        s.passes(&r);
        s.done();
    });
}

/// The upgrade adds a missing outcome to a known gap of a hand-written
/// variant, and of a perturbation's variant, as it does to a base's, and
/// changes nothing else.
#[test]
fn test_known_gap_variant_outcome() {
    run("TestKnownGapVariantOutcome", || {
        let mut s = sandbox("TestKnownGapVariantOutcome", "check-gaps");
        let lp = "testdata/script/loop.txtar";
        let before = s.merged(lp);
        s.edit(
            lp,
            "drop the outcomes of the variants' known gaps, as before outcomes were written",
            |a| {
                drop_sections("variant/neg/out/echo/rust/outcome")(a);
                drop_sections("perturbation/looped/rust/out/echo/rust/outcome")(a);
            },
        );
        let r = s.normal("check-gaps", &[]);
        s.fails(
        &r,
        &[
            "script/loop/variant/neg: A1 is a negative number, on which the code wrongly errs.\n    echo: Does what the input's do/ tree says.\n    variant/neg/gaps, line 1, marks the hypercase: \"echo/rust A negative number is valid, and evaluates to itself. Waits on sheets#3.\"\n    Its committed files match the run, and it has no variant/neg/out/echo/outcome, which every hypercase that ran has.\n    Run FIXTURE_UPDATE_GOLDEN=1 cargo test --workspace to add it. The update adds the outcome and changes nothing else.",
            "script/loop/perturbation/looped/rust: Adds do/error and resolve/error, so echo and resolve err as on a cycle.\n    echo: Does what the input's do/ tree says.\n    gaps, line 1, marks the hypercase: \"perturbation/looped/rust echo/rust A cycle's error starts with the cell where it starts. Waits on sheets#4.\"\n    Its committed files match the run, and it has no perturbation/looped/out/echo/outcome, which every hypercase that ran has.\n    Run FIXTURE_UPDATE_GOLDEN=1 cargo test --workspace to add it. The update adds the outcome and changes nothing else.",
        ],
    );
        let r = s.update("check-gaps", &[]);
        s.passes(&r);
        s.same_merged(lp, &before);
        let r = s.normal("check-gaps", &[]);
        s.passes(&r);
        s.done();
    });
}

/// An update that rewrites a perturbation's stale inputs runs the variant's
/// known gap on what the perturbation makes now, and adds its missing
/// outcome when its files match that run. A hypercase whose files match only the
/// old inputs gains nothing, and fails.
#[test]
fn test_known_gap_outcome_stale_inputs() {
    run("TestKnownGapOutcomeStaleInputs", || {
        let mut s = sandbox("TestKnownGapOutcomeStaleInputs", "perturbations");
        let r = s.update("perturbations", &[]);
        s.passes(&r);
        let settled = s.merged(TWICE);
        // The known gap's test fails on what upper makes, which is in upper
        // case, as a person who marked it would have found.
        let mark_gap = |values: &'static str| {
            move |a: &mut archive::Archive| {
                insert("in/do/fail-on/echo", "SIX\n", "in/do/out/")(a);
                insert(
                    "gaps",
                    "perturbation/upper/rust echo/rust The values are printed once. Waits on sheets#9.\n",
                    "out/",
                )(a);
                drop_sections("perturbation/upper/rust/out/echo/rust/outcome")(a);
                set("perturbation/upper/rust/out/echo/rust/values.txt", values)(a);
                insert(
                    "perturbation/upper/rust/out/echo/rust/failure",
                    "values.txt contains SIX\n",
                    "perturbation/upper/rust/out/echo/rust/inputs",
                )(a);
            }
        };
        let doubled = "A1 SIX\nA1 SIX\n";

        // upper's jenny now doubles what it uppercases, and the known gap
        // commits what the variant's hypercase gives on the doubled inputs.
        s.edit(
            TWICE,
            "mark upper's echo hypercase as a known gap as before outcomes were written, with the values the changed jenny's variant gives",
            mark_gap(doubled),
        );
        let r = s.update("tr-jenny", &[]);
        s.passes(&r);
        s.has_sections(
            TWICE,
            &[
                ("perturbation/upper/rust/in/do/out/values.txt", doubled),
                ("perturbation/upper/rust/out/echo/rust/outcome", "failed\n"),
                ("perturbation/upper/rust/out/echo/rust/values.txt", doubled),
            ],
            &[],
        );
        let r = s.normal("tr-jenny", &[]);
        s.passes(&r);

        // The known gap commits what the old inputs gave.
        s.restore_merged(TWICE, &settled, "restore the settled archive");
        s.edit(
            TWICE,
            "mark upper's echo hypercase as a known gap as before outcomes were written, with the values the old inputs give",
            mark_gap("A1 SIX\n"),
        );
        let r = s.update("tr-jenny", &[]);
        s.fails(
            &r,
            &["gaps, line 1, marks the hypercase: \"perturbation/upper/rust echo/rust The values are printed once. Waits on sheets#9.\"\n    Its committed files record today's behavior, and the run now produces different ones:\n    perturbation/upper/out/echo/values.txt differs (-committed +got):\n      A1 SIX\n    + A1 SIX"],
        );
        s.has_sections(
            TWICE,
            &[
                ("perturbation/upper/rust/in/do/out/values.txt", doubled),
                (
                    "perturbation/upper/rust/out/echo/rust/values.txt",
                    "A1 SIX\n",
                ),
            ],
            &["perturbation/upper/rust/out/echo/rust/outcome"],
        );
        s.done();
    });
}

/// A skipped or stopped hypercase that a gap marks, with committed files,
/// is a known gap like any other: an update leaves its outcome as committed,
/// though the hypercase now runs nothing.
#[test]
fn test_marked_ran_nothing() {
    run("TestMarkedRanNothing", || {
        // skipped.
        let mut s = sandbox("TestMarkedRanNothing/skipped", "probes");
        for a in ["marked", "no", "noreason", "panics", "stale"] {
            s.remove_archive(
                &format!("testdata/script/{a}.txtar"),
                "leave yes, which echo runs on",
            );
        }
        let gapped = "testdata/script/gapped.txtar";
        s.write_merged(
            gapped,
            b"The probe now says no to a hypercase a gap marks.\n-- in/do/probe --\nno formulas\n-- gaps --\necho/rust A1 should be 7. Waits on sheets#13.\n-- out/echo/rust/outcome --\npassed\n",
            "a hypercase a gap marks, which the probe now skips",
        );
        let before = s.merged(gapped);
        let skipped = "gaps, line 1, marks the hypercase, and echo's probe says the input isn't for it: no formulas\n    Remove the line, or fix the probe.";
        let r = s.update("probe", &[]);
        s.fails(&r, &[skipped]);
        s.same_merged(gapped, &before);
        let r = s.normal("probe", &[]);
        s.fails(&r, &[skipped]);
        s.lacks(&r, &["out/echo/outcome differs"]);
        s.done();

        // stopped.
        let mut s = sandbox("TestMarkedRanNothing/stopped", "perturbations");
        s.remove_archive(
            "testdata/script/errs.txtar",
            "leave twice, whose inputs the morphisms run on as they should",
        );
        s.remove_archive(
            "testdata/script/garbled.txtar",
            "leave twice, whose inputs the morphisms run on as they should",
        );
        let r = s.update("tr-ladder-eval", &[]);
        s.passes(&r);
        s.edit(
            TWICE,
            "mark looped's stopped hypercase, and record another outcome for it",
            |a| {
                insert(
                    "gaps",
                    "perturbation/looped/rust evaluate/rust Waits on sheets#9.\n",
                    "out/",
                )(a);
                set(
                    "perturbation/looped/rust/out/evaluate/rust/outcome",
                    "passed\n",
                )(a);
            },
        );
        let before = s.merged(TWICE);
        let stopped = "gaps, line 1, marks the hypercase, and the input stopped at resolve, on evaluate's path, where the morphism has no product for it, so the hypercase runs nothing.";
        let r = s.update("tr-ladder-eval", &[]);
        s.fails(&r, &[stopped]);
        s.same_merged(TWICE, &before);
        let r = s.normal("tr-ladder-eval", &[]);
        s.fails(&r, &[stopped]);
        s.lacks(
            &r,
            &["perturbation/looped/out/evaluate/outcome differs"],
        );
        s.done();
    });
}

/// A test's output under outcome/ is one no archive can hold beside the
/// hypercase's outcome.
#[test]
fn test_outcome_clash() {
    run("TestOutcomeClash", || {
        let mut s = sandbox("TestOutcomeClash", "file-dir");
        let clash = "testdata/script/clash.txtar";
        s.write(
            clash,
            b"echo writes a file under outcome/.\n-- in/do/out/outcome/x --\nx\n",
            "a hypercase whose output is outcome/x",
        );
        let r = s.update("nested", &[]);
        s.fails(
            &r,
            &["script/clash: echo writes a file under outcome/.\n    echo: Does what the input's do/ tree says.\n    out/echo/outcome can't be written: it is also the directory of out/echo/outcome/x.\n    Fix the code. An update writes nothing for this hypercase."],
        );
        s.has_sections(clash, &[], &["out/"]);
        s.done();
    });
}

/// A variant's hypercases have outcomes too, under its prefix, and an error.txt
/// where the code erred. A perturbation's variant the perturbation declines
/// has no hypercases, so no outcome: the archive has its declined section alone.
#[test]
fn test_variant_outcomes() {
    run("TestVariantOutcomes", || {
        let mut s = sandbox("TestVariantOutcomes", "perturbations");
        let r = s.update("perturbations", &[]);
        s.passes(&r);
        s.has_sections(
            TWICE,
            &[
                ("out/echo/rust/outcome", "passed\n"),
                (
                    "perturbation/looped/rust/out/echo/rust/error.txt",
                    "A1 -> A1: cycle\n",
                ),
                (
                    "perturbation/looped/rust/out/echo/rust/outcome",
                    "passed\nreads circular\n",
                ),
                ("perturbation/upper/rust/out/echo/rust/outcome", "passed\n"),
            ],
            &[],
        );
        s.has_sections(
            "testdata/script/errs.txtar",
            &[
                (
                    "perturbation/upper/rust/out/echo/rust/error.txt",
                    "A1 -> A1: cycle\n",
                ),
                (
                    "perturbation/upper/rust/out/echo/rust/outcome",
                    "passed\nreads circular\n",
                ),
                (
                    "perturbation/looped/rust/declined",
                    "the base's do/ tree already errs\n",
                ),
            ],
            &["perturbation/looped/rust/"],
        );
        s.done();
    });
}

/// Removes errs and garbled from the fixture perturbations, leaving twice,
/// whose hypercases the morphisms run on as they should.
fn twice_only(s: &mut Sandbox) {
    for a in ["errs", "garbled"] {
        s.remove_archive(
            &format!("testdata/script/{a}.txtar"),
            "leave twice, whose inputs the morphisms run on as they should",
        );
    }
}

/// A stopped hypercase of a perturbation's variant says to fix the morphism or the
/// perturbation's jenny, which makes the variant's inputs, where an input's says
/// to fix the input.
#[test]
fn test_stopped_perturbation_variant() {
    run("TestStoppedPerturbationVariant", || {
        let mut s = sandbox("TestStoppedPerturbationVariant", "perturbations");
        twice_only(&mut s);
        let r = s.update("tr-ladder-eval", &[]);
        s.passes(&r);
        s.has_sections(
            TWICE,
            &[(
                "perturbation/looped/rust/out/evaluate/rust/outcome",
                "stopped resolve\n",
            )],
            &[],
        );
        s.edit(
            TWICE,
            "mark looped's stopped hypercase, and record a file for it",
            |a| {
                insert(
                    "gaps",
                    "perturbation/looped/rust evaluate/rust Waits on sheets#9.\n",
                    "out/",
                )(a);
                insert(
                    "perturbation/looped/rust/out/evaluate/rust/a.txt",
                    "a\n",
                    "perturbation/looped/rust/out/evaluate/rust/outcome",
                )(a);
            },
        );
        let r = s.normal("tr-ladder-eval", &[]);
        s.fails(
            &r,
            &[
                "gaps, line 1, marks the hypercase, and the input stopped at resolve, on evaluate's path, where the morphism has no product for it, so the hypercase runs nothing.\n    Remove the line, or fix the morphism or looped's jenny, which makes the variant.",
                "perturbation/looped/out/evaluate/a.txt is recorded, and the input stopped at resolve, on evaluate's path, where the morphism has no product for it.\n    If the hypercase should run, fix the morphism or looped's jenny, which makes the variant. If not, delete the file by hand;",
            ],
        );
        s.lacks(
            &r,
            &["fix the morphism or the input"],
        );
        s.done();
    });
}

/// A normal run reads a perturbation's variant's committed inputs, and an
/// update what the perturbation makes. When they differ, a hypercase before which
/// the input stops on the committed inputs may be one the update runs: the
/// normal run stages the variant as the update does, and when the update
/// runs the hypercase, says so, of its outcome and its files (#44). Here upper's
/// committed inputs hold a resolve/error that upper doesn't make.
#[test]
fn test_stopped_stale_perturbation_variant() {
    run("TestStoppedStalePerturbationVariant", || {
        let mut s = sandbox("TestStoppedStalePerturbationVariant", "perturbations");
        twice_only(&mut s);
        s.edit(
            TWICE,
            "evaluate writes a file",
            set("in/evaluate/out/values.txt", "a1 six\n"),
        );
        let r = s.update("tr-ladder-eval", &[]);
        s.passes(&r);
        let clean = s.merged(TWICE);
        s.edit(
            TWICE,
            "upper's committed inputs hold a resolve/error upper doesn't make",
            insert(
                "perturbation/upper/rust/in/resolve/error",
                "A1 -> A1: cycle\n",
                "perturbation/upper/rust/out/",
            ),
        );
        let why = "it runs the variant on what upper makes now, where a normal run reads the variant's committed inputs";
        let r = s.normal("tr-ladder-eval", &[]);
        s.fails(
            &r,
            &[
                "upper's variant of the base differs from its committed inputs:\nperturbation/upper/in/resolve/error is no longer made",
                &format!("perturbation/upper/out/evaluate/outcome differs (-golden +got):\n- passed\n+ stopped resolve\nFIXTURE_UPDATE_GOLDEN=1 cargo test --workspace runs evaluate: {why}. What it writes for the hypercase, if anything, is its run's."),
                &format!("perturbation/upper/out/evaluate/values.txt is recorded, and the input stopped at resolve, on evaluate's path, where the morphism has no product for it.\nFIXTURE_UPDATE_GOLDEN=1 cargo test --workspace runs evaluate: {why}. Delete nothing by hand before it has run."),
            ],
        );
        s.lacks(&r, &["delete the file by hand"]);
        let r = s.update("tr-ladder-eval", &[]);
        s.passes(&r);
        s.same_merged(TWICE, &clean);
        s.done();
    });
}

/// As TestStoppedStalePerturbationVariant, for a hypercase that runs on the
/// committed inputs, and no longer produces a file it commits, which its
/// run on what the perturbation makes, in the update, still writes. Here a
/// stale delete hides the evaluate/out/values.txt that upper's variant
/// keeps from the base.
#[test]
fn test_orphan_stale_perturbation_variant() {
    run("TestOrphanStalePerturbationVariant", || {
        let mut s = sandbox("TestOrphanStalePerturbationVariant", "perturbations");
        twice_only(&mut s);
        s.edit(
            TWICE,
            "evaluate writes a file",
            set("in/evaluate/out/values.txt", "a1 six\n"),
        );
        let r = s.update("tr-ladder-eval", &[]);
        s.passes(&r);
        let clean = s.merged(TWICE);
        s.edit(
            TWICE,
            "a stale delete hides evaluate/out/values.txt from upper's variant",
            insert(
                "perturbation/upper/rust/delete",
                "evaluate/out/values.txt\n",
                "perturbation/upper/rust/out/",
            ),
        );
        let r = s.normal("tr-ladder-eval", &[]);
        s.fails(
            &r,
            &[
                "upper's variant of the base differs from its committed inputs:\nperturbation/upper/delete is no longer made",
                "perturbation/upper/out/evaluate/values.txt is an output the run no longer produces.\nFIXTURE_UPDATE_GOLDEN=1 cargo test --workspace runs evaluate on another value than this run: it runs the variant on what upper makes now, where a normal run reads the variant's committed inputs. Its run may still write the file: delete nothing by hand before it has run.",
            ],
        );
        s.lacks(&r, &["delete the file by hand"]);
        let r = s.update("tr-ladder-eval", &[]);
        s.passes(&r);
        s.same_merged(TWICE, &clean);
        s.done();
    });
}

/// Committed inputs that differ from what the perturbation makes only in a
/// delete line naming a path the base lacks give the input view the
/// perturbation makes, so the update runs each hypercase on the value the normal
/// run does, and a file the hypercase no longer produces is its orphan in both.
/// Here such a delete line sits beside a stray file in evaluate's hypercase of
/// upper's variant.
#[test]
fn test_orphan_same_view_perturbation_variant() {
    run("TestOrphanSameViewPerturbationVariant", || {
        let mut s = sandbox("TestOrphanSameViewPerturbationVariant", "perturbations");
        twice_only(&mut s);
        s.edit(
            TWICE,
            "evaluate writes a file",
            set("in/evaluate/out/values.txt", "a1 six\n"),
        );
        let r = s.update("tr-ladder-eval", &[]);
        s.passes(&r);
        s.edit(
            TWICE,
            "upper's committed inputs delete a path the base lacks, and evaluate's hypercase of upper's variant commits a stray file",
            |a| {
                insert("perturbation/upper/rust/delete", "nothing/here\n", "perturbation/upper/rust/out/")(a);
                insert(
                    "perturbation/upper/rust/out/evaluate/rust/stray.txt",
                    "a stray\n",
                    "perturbation/upper/rust/out/evaluate/rust/values.txt",
                )(a);
            },
        );
        let orphan = "perturbation/upper/out/evaluate/stray.txt is an output the run no longer produces.\nIf the run should still write it, fix the code. If not, delete the file by hand; FIXTURE_UPDATE_GOLDEN=1 cargo test --workspace leaves it in place.";
        let r = s.normal("tr-ladder-eval", &[]);
        s.fails(
            &r,
            &[
                "upper's variant of the base differs from its committed inputs:\nperturbation/upper/delete is no longer made",
                orphan,
            ],
        );
        s.lacks(&r, &["on another value"]);
        let r = s.update("tr-ladder-eval", &[]);
        s.fails(&r, &[orphan]);
        s.has_sections(
            TWICE,
            &[(
                "perturbation/upper/rust/out/evaluate/rust/stray.txt",
                "a stray\n",
            )],
            &["perturbation/upper/rust/delete"],
        );
        s.done();
    });
}

/// As TestStoppedStalePerturbationVariant, for a hypercase whose probe says no on
/// the committed inputs, where the update's probe reads what the perturbation
/// makes. Here upper's committed inputs hold an evaluate/probe that upper
/// doesn't make, so the normal run's probe says the input isn't for
/// evaluate, and the update runs evaluate.
#[test]
fn test_skipped_stale_perturbation_variant() {
    run("TestSkippedStalePerturbationVariant", || {
        let mut s = sandbox("TestSkippedStalePerturbationVariant", "perturbations");
        twice_only(&mut s);
        s.edit(
            TWICE,
            "evaluate writes a file",
            set("in/evaluate/out/values.txt", "a1 six\n"),
        );
        let r = s.update("tr-ladder-eval", &[]);
        s.passes(&r);
        let clean = s.merged(TWICE);
        s.edit(
            TWICE,
            "upper's committed inputs hold an evaluate/probe upper doesn't make",
            insert(
                "perturbation/upper/rust/in/evaluate/probe",
                "a stale reason\n",
                "perturbation/upper/rust/out/",
            ),
        );
        let runs = "FIXTURE_UPDATE_GOLDEN=1 cargo test --workspace runs evaluate: it runs the variant on what upper makes now, where a normal run reads the variant's committed inputs.";
        let r = s.normal("tr-ladder-eval", &[]);
        s.fails(
            &r,
            &[
                "upper's variant of the base differs from its committed inputs:\nperturbation/upper/in/evaluate/probe is no longer made",
                &format!("perturbation/upper/out/evaluate/outcome differs (-golden +got):\n- passed\n+ skipped a stale reason\n{runs} What it writes for the hypercase, if anything, is its run's."),
                &format!("perturbation/upper/out/evaluate/values.txt is recorded, and evaluate's probe says the input isn't for it: a stale reason\n{runs} Delete nothing by hand before it has run."),
            ],
        );
        s.lacks(&r, &["delete the file by hand"]);
        let r = s.update("tr-ladder-eval", &[]);
        s.passes(&r);
        s.same_merged(TWICE, &clean);
        s.done();
    });
}

/// A corpus check reads every hypercase over the corpus root, from the
/// committed files, whichever package owns the test, and its findings
/// are a golden: sorted, each once, written by an update and compared by a
/// normal run. No check sees what another changed.
#[test]
fn test_checks() {
    run("TestChecks", || {
        let mut s = sandbox("TestChecks", "perturbations");
        s.write_package_tests("b", "a package b over the corpus");
        let r = s.update("tr-checks", &[]);
        s.passes(&r);
        let r = s.run("b", "tr-b-checks", true, &[]);
        s.passes(&r);
        // A check reads what is committed when it runs: the root's ran before
        // b wrote its hypercases, and the next update settles it.
        let r = s.normal("tr-checks", &[]);
        s.fails(
        &r,
        &["testdata/hypercase/rust/_top/checks/hypercases.txt, the corpus check hypercases's findings, differs (-golden +got):"],
    );
        let r = s.update("tr-checks", &[]);
        s.passes(&r);
        let r = s.normal("tr-checks", &[]);
        s.passes(&r);
        let r = s.run("b", "tr-b-checks", false, &[]);
        s.passes(&r);
        s.cat("testdata/hypercase/rust/_top/checks/hypercases.txt");
        let (root, b) = (
            s.read("testdata/hypercase/rust/_top/checks/hypercases.txt"),
            s.read("testdata/hypercase/rust/b/checks/hypercases.txt"),
        );
        if root != b {
            s.error(format!(
                "two packages' hypercases checks found different hypercases:\n{}\n{}",
                String::from_utf8_lossy(&root),
                String::from_utf8_lossy(&b)
            ));
        }
        for (name, want) in [("unsorted", "a\nb\n"), ("alters", "")] {
            let got = text(s.read(&format!("testdata/hypercase/rust/_top/checks/{name}.txt")));
            if got != want {
                s.error(format!("{name}'s findings are {got:?}, want {want:?}"));
            }
        }

        // The findings are a golden.
        let hypercases = s.read("testdata/hypercase/rust/_top/checks/hypercases.txt");
        let mut by_hand = b"a finding by hand\n".to_vec();
        by_hand.extend_from_slice(&hypercases);
        s.write(
            "testdata/hypercase/rust/_top/checks/hypercases.txt",
            &by_hand,
            "add a finding by hand",
        );
        let r = s.normal("tr-checks", &[]);
        s.fails(
        &r,
        &["testdata/hypercase/rust/_top/checks/hypercases.txt, the corpus check hypercases's findings, differs (-golden +got):\n    - a finding by hand"],
    );
        let r = s.update("tr-checks", &[]);
        s.passes(&r);
        s.same("testdata/hypercase/rust/_top/checks/hypercases.txt", &hypercases);
        s.remove("testdata/hypercase/rust/_top/checks/unsorted.txt", "remove a check's findings");
        let r = s.normal("tr-checks", &[]);
        s.fails(
        &r,
        &["testdata/hypercase/rust/_top/checks/unsorted.txt, the corpus check unsorted's findings, has no golden.\n    Run FIXTURE_UPDATE_GOLDEN=1 cargo test --workspace to write it, and read it before committing."],
    );
        let r = s.update("tr-checks", &[]);
        s.passes(&r);
        let r = s.normal("tr-checks", &[]);
        s.passes(&r);

        // A findings file no check writes is a stale entry: it fails a normal
        // run, and an update deletes it.
        s.write(
            "testdata/hypercase/rust/_top/checks/gone.txt",
            b"x\n",
            "leave the findings of a check that is gone",
        );
        let r = s.normal("tr-checks", &[]);
        s.fails(
            &r,
            &["testdata/hypercase/rust/_top/checks/gone.txt is left by an update, and no update of the package writes it any longer: the package registers no corpus check, hypothesis or cross-check gone.\n    Run FIXTURE_UPDATE_GOLDEN=1 cargo test --workspace to delete it."],
        );
        let r = s.update("tr-checks", &[]);
        s.passes(&r);
        if s.exists("testdata/hypercase/rust/_top/checks/gone.txt") {
            s.error("the update left testdata/hypercase/rust/_top/checks/gone.txt");
        }

        // A check reads committed files: a hand edit to an outcome moves the
        // findings, as well as failing the hypercase.
        s.edit(
            TWICE,
            "record another outcome by hand",
            set("out/echo/rust/outcome", "passed\nreads circular\n"),
        );
        let r = s.normal("tr-checks", &[]);
        s.fails(
        &r,
        &[
            "out/echo/outcome differs (-golden +got):",
            "testdata/hypercase/rust/_top/checks/hypercases.txt, the corpus check hypercases's findings, differs (-golden +got):",
            "- script/twice echo/rust: passed; the suite echo of .",
            "+ script/twice echo/rust: passed; reads circular; the suite echo of .",
        ],
    );
        let r = s.update("tr-checks", &[]);
        s.passes(&r);
        let r = s.normal("tr-checks", &[]);
        s.passes(&r);

        // An archive no check can read fails every check, and an update writes
        // no findings.
        let findings = s.read("testdata/hypercase/rust/_top/checks/hypercases.txt");
        s.write(
            "testdata/script/broken.txtar",
            b"A section twice.\n-- in/do/out/values.txt --\nx\n-- in/do/out/values.txt --\ny\n",
            "an archive with a problem of form",
        );
        let unreadable = "can't read its hypercases: testdata/script/broken.txtar has problems of form:\n      in/do/out/values.txt: the section appears twice\n    Fix what the message names. No check runs, and an update writes no findings.";
        let every = |why: &str| {
            ["alters", "hypercases", "unsorted"].map(|c| format!("the corpus check {c} {why}"))
        };
        let r = s.update("tr-checks", &[]);
        let want = every(unreadable);
        s.fails(&r, &want.each_ref().map(String::as_str));
        s.same("testdata/hypercase/rust/_top/checks/hypercases.txt", &findings);
        s.remove_archive("testdata/script/broken.txtar", "remove the broken archive");

        // A declined section beside the variant's inputs records no decline:
        // the checks read the variant's hypercases as committed, and the owner's
        // run fails on the section.
        let settled = s.merged(TWICE);
        s.edit(
            TWICE,
            "write a declined section beside looped's inputs",
            insert(
                "perturbation/looped/rust/declined",
                "x\n",
                "perturbation/looped/rust/out/",
            ),
        );
        let r = s.normal("tr-checks", &[]);
        s.fails(
        &r,
        &["perturbation/looped/declined is written, and looped doesn't decline the base: it makes its variant."],
    );
        s.lacks(&r, &["the corpus check hypercases's findings, differs"]);
        s.same("testdata/hypercase/rust/_top/checks/hypercases.txt", &findings);
        s.restore_merged(TWICE, &settled, "remove the section");

        // The hypercases of a perturbation no corpus type lists are a stale entry
        // of the harness directory they are in: no check reads them, a normal
        // run fails on the entry, and an update deletes it.
        s.edit(
            TWICE,
            "leave the hypercases of a perturbation no corpus type lists",
            insert(
                "perturbation/gone/rust/out/echo/rust/outcome",
                "passed\n",
                "perturbation/looped/rust/",
            ),
        );
        let r = s.normal("tr-checks", &[]);
        s.fails(
            &r,
            &["testdata/hypercase/rust/_top/script/twice.hypercase/perturbation/gone/ is left by an update, and no update of the package writes it any longer: the corpus type of testdata/script/ lists no perturbation gone."],
        );
        s.lacks(
            &r,
            &[
                "can't read its hypercases",
                "the corpus check hypercases's findings, differs",
            ],
        );
        let r = s.update("tr-checks", &[]);
        s.passes(&r);
        s.same("testdata/hypercase/rust/_top/checks/hypercases.txt", &findings);
        s.has_sections(TWICE, &[], &["perturbation/gone/"]);

        // A perturbation's variant whose flaws can't be known, one its
        // perturbation declines for the flaws the base states, where the
        // committed files record no decline, fails every check.
        s.edit(
            TWICE,
            "state a flaw each perturbation declines",
            insert("flaws", "malformed\n", "out/"),
        );
        let declined = "can't read its hypercases: testdata/script/twice.txtar: perturbation/looped/rust has committed files, and looped declines the base: the base states malformed, which looped neither gives nor keeps. Its committed files don't record the decline: the update of the package that owns looped records it\n    Fix what the message names. No check runs, and an update writes no findings.";
        let r = s.normal("tr-checks", &[]);
        let want = every(declined);
        s.fails(&r, &want.each_ref().map(String::as_str));
        s.same("testdata/hypercase/rust/_top/checks/hypercases.txt", &findings);
        // A declined section beside the variant's inputs records no decline
        // either, and the failure says so.
        let unrecorded = s.merged(TWICE);
        s.edit(
            TWICE,
            "write a declined section beside looped's inputs",
            insert(
                "perturbation/looped/rust/declined",
                "the base states malformed, which looped neither gives nor keeps\n",
                "perturbation/looped/rust/out/",
            ),
        );
        let beside = "can't read its hypercases: testdata/script/twice.txtar: perturbation/looped/rust has committed files, and looped declines the base: the base states malformed, which looped neither gives nor keeps. Its declined file sits beside the variant's inputs, so it records no decline: the update of the package that owns looped records it\n    Fix what the message names. No check runs, and an update writes no findings.";
        let r = s.normal("tr-checks", &[]);
        let want = every(beside);
        s.fails(&r, &want.each_ref().map(String::as_str));
        s.same("testdata/hypercase/rust/_top/checks/hypercases.txt", &findings);
        s.restore_merged(TWICE, &unrecorded, "remove the section");
        // The update records each decline, so the checks read the hypercases, and
        // a variant whose decline the archive records has none: its hypercases'
        // sections are orphans, which the run fails on until a person deletes
        // them.
        let r = s.update("tr-checks", &[]);
        s.fails(
        &r,
        &["perturbation/looped/out/echo/outcome is recorded, and looped declines the base: the base states malformed, which looped neither gives nor keeps"],
    );
        s.lacks(&r, &["can't read its hypercases"]);
        s.has_sections(
            TWICE,
            &[
                (
                    "perturbation/looped/rust/declined",
                    "the base states malformed, which looped neither gives nor keeps\n",
                ),
                (
                    "perturbation/upper/rust/declined",
                    "the base states malformed, which upper neither gives nor keeps\n",
                ),
            ],
            &[],
        );
        let hypercases = text(s.read("testdata/hypercase/rust/_top/checks/hypercases.txt"));
        if hypercases.contains("script/twice/perturbation/")
            || !hypercases.contains(&format!("script/twice {}:", rust_test("echo")))
        {
            s.error(format!("the hypercases check should list twice's base hypercase, and none of its declined variants:\n{hypercases}"));
        }
        s.done();
    });
}

/// Where a gap marks a perturbation's variant, the archive keeps the
/// variant's committed inputs after the perturbation comes to decline the
/// base for a flaw it states, and no update records the decline while the
/// gap stands. The checks read the variant's hypercases as committed, and the
/// run of the package that owns the perturbation fails on the change. Go:
/// TestChecksVariantGapDecline.
#[test]
fn test_checks_variant_gap_decline() {
    run("TestChecksVariantGapDecline", || {
        let mut s = sandbox("TestChecksVariantGapDecline", "perturbations");
        let r = s.update("tr-checks", &[]);
        s.passes(&r);
        s.edit(
            TWICE,
            "gaps mark both variants, and the base states a flaw each perturbation declines",
            |a| {
                insert(
                    "gaps",
                    "perturbation/looped/rust * looped makes a variant of a malformed base. Waits on sheets#15.\nperturbation/upper/rust * upper makes a variant of a malformed base. Waits on sheets#15.\n",
                    "out/",
                )(a);
                insert("flaws", "malformed\n", "out/")(a);
            },
        );
        for update in [false, true] {
            let r = s.run(".", "tr-checks", update, &[]);
            s.fails(
                &r,
                &[
                    "Its committed files record today's behavior, and looped now gives different ones:",
                    "Its committed files record today's behavior, and upper now gives different ones:",
                ],
            );
            s.lacks(&r, &["can't read its hypercases"]);
        }
        s.done();
    });
}

/// A hypercase carries the text of the gap that marks it: the input's own,
/// or for a perturbation's variant, the base's line that names the
/// perturbation. The check's findings record every hypercase's gap, so no line
/// reaches a hypercase it doesn't mark: not the base's, nor another
/// perturbation's variant's. The framework exempts no known gap from a
/// check, and a check that excuses a known gap passes while each hypercase that
/// violates it is a known gap, and fails once a line is removed.
#[test]
fn test_check_gaps() {
    run("TestCheckGaps", || {
        let mut s = sandbox("TestCheckGaps", "check-gaps");
        let r = s.normal("check-gaps", &[]);
        s.passes(&r);
        s.cat("testdata/hypercase/rust/_top/checks/located.txt");
        for (archive, why, prefix, hc) in [
            (
                "negative",
                "remove the line that marks the base's hypercase",
                "gaps",
                "script/negative echo/rust",
            ),
            (
                "loop",
                "remove the line that marks the hand-written variant's hypercase",
                "variant/neg/gaps",
                "script/loop/variant/neg echo/rust",
            ),
            (
                "loop",
                "remove the base's line that marks looped's hypercase",
                "gaps",
                "script/loop/perturbation/looped/rust echo/rust",
            ),
        ] {
            let p = format!("testdata/script/{archive}.txtar");
            let before = s.read(&p);
            s.edit(&p, why, drop_sections(prefix));
            let r = s.normal("check-gaps", &[]);
            s.fails(
            &r,
            &[&format!("the corpus check located fails: the error.txt of {hc} starts with no cell\n    The hypercases violate what the check requires.")],
        );
            s.write(&p, &before, "restore the line");
        }
        let r = s.normal("check-gaps", &[]);
        s.passes(&r);
        s.done();
    });
}

/// TestCheckSharedGaps: a hand-written variant's hypercase that a variant/* line
/// of the base's marks carries the line's text, as a check sees it, and
/// one the line doesn't mark carries none.
#[test]
fn test_check_shared_gaps() {
    run("TestCheckSharedGaps", || {
        let mut s = sandbox("TestCheckSharedGaps", "check-gaps");
        let negative = "testdata/script/negative.txtar";
        s.edit(
            negative,
            "a variant that keeps the base's gap, which a variant/* line marks",
            |a| {
                set(
                    "gaps",
                    "echo/rust A negative number is valid, and evaluates to itself. Waits on sheets#3.\nvariant/* echo/rust A negative number beside a formula is valid. Waits on sheets#3.\n",
                )(a);
                insert(
                    "variant/doubled/about",
                    "B1 doubles A1, and the code errs on A1 as on the base.\n",
                    "perturbation/",
                )(a);
                insert(
                    "variant/doubled/in/do/out/b.txt",
                    "b1 is twice a1\n",
                    "perturbation/",
                )(a);
            },
        );
        let r = s.update("check-gaps", &[]);
        s.passes(&r);
        let r = s.normal("check-gaps", &[]);
        s.passes(&r);
        s.cat("testdata/hypercase/rust/_top/checks/located.txt");
        let got = text(s.read("testdata/hypercase/rust/_top/checks/located.txt"));
        if !got.contains("script/negative/variant/doubled echo/rust is a known gap: A negative number beside a formula is valid. Waits on sheets#3.\n")
            || got.contains("variant/dangling")
        {
            s.error(format!(
                "the findings don't give doubled's hypercase the variant/* line's text, and dangling's none:\n{got}"
            ));
        }
        s.done();
    });
}

/// An archive may have files another language's hypercase writes, in that
/// language's harness directory: its tests' outputs, and a perturbation's
/// variant it made; and, in the archive, gaps lines that name its tests.
/// The Rust hypercase runs none of those hypercases: its looped variant reads
/// its own inputs, not the Go variant's, which differ. No gaps line of
/// another language's tests marks a hypercase of its own: a variant/* line of
/// Go's echo leaves Rust's echo hypercase of a hand-written variant that fails
/// as the base's does unmarked, and failing. The update writes its own
/// files, here none it hasn't, and leaves the others byte for byte. The Go
/// harness directory has no registry here, so every run refuses it, and
/// the corpus checks don't run. How the hypercases of two languages share
/// one corpus waits on hypercase#212.
#[test]
fn test_other_language_sections() {
    run("TestOtherLanguageSections", || {
        let mut s = sandbox("TestOtherLanguageSections", "check-gaps");
        let (lp, negative) = (
            "testdata/script/loop.txtar",
            "testdata/script/negative.txtar",
        );
        let (echo, looped) = (
            TestId::new("echo", LANG.go),
            InputId::perturbation("looped", LANG.go),
        );
        let (base, neg, doubled) = (
            InputId::BASE,
            InputId::variant("neg"),
            InputId::variant("doubled"),
        );
        let go = [
            (base.out(&echo, OUTCOME_FILE), "passed\n"),
            (base.out(&echo, "values.txt"), "A1 one\n"),
            (neg.out(&echo, OUTCOME_FILE), "failed\n"),
            (looped.r#in("do/error"), "cycle: A1 -> A1\n"),
            (looped.out(&echo, OUTCOME_FILE), "failed\nreads circular\n"),
        ];
        s.edit(
            lp,
            "files the Go hypercase writes: echo's outputs, in the base and the hand-written variant, looped's variant, whose error differs from the Rust one's, and gaps lines that name them",
            |a| {
                for (name, data) in &go {
                    set(&name.to_string(), data)(a);
                }
                set(
                    &neg.section(archive::GAPS).to_string(),
                    &format!(
                        "{} A negative number is valid, and evaluates to itself. Waits on sheets#3.\n{echo} A negative number is valid, and evaluates to itself. Waits on sheets#3.\n",
                        rust_test("echo")
                    ),
                )(a);
                set(
                    &base.section(archive::GAPS).to_string(),
                    &format!(
                        "{} {} A cycle's error starts with the cell where it starts. Waits on sheets#4.\n{looped} {echo} A cycle's error starts with the cell where it starts. Waits on sheets#4.\n",
                        InputId::perturbation("looped", LANG.rust),
                        rust_test("echo")
                    ),
                )(a);
                *a = a.place();
            },
        );
        s.edit(
            negative,
            "a variant that keeps the base's failure, and lines of Go's echo, a variant/* line among them",
            |a| {
                set(
                    &base.section(archive::GAPS).to_string(),
                    &format!(
                        "{} A negative number is valid, and evaluates to itself. Waits on sheets#3.\n{echo} A negative number is valid, and evaluates to itself. Waits on sheets#3.\nvariant/* {echo} A negative number beside a formula is valid. Waits on sheets#3.\n",
                        rust_test("echo")
                    ),
                )(a);
                set(
                    &doubled.section(archive::ABOUT).to_string(),
                    "B1 doubles A1, and the code errs on A1 as on the base.\n",
                )(a);
                set(&doubled.r#in("do/out/b.txt").to_string(), "b1 is twice a1\n")(a);
                *a = a.place();
            },
        );
        let (loop_edited, negative_edited) = (s.merged(lp), s.merged(negative));
        let r = s.update("check-gaps", &[]);
        s.fails(&r, &[]);
        s.same_merged(lp, &loop_edited);
        s.same_merged(negative, &negative_edited);
        let r = s.normal("check-gaps", &[]);
        s.fails(&r, &[]);
        s.done();
    });
}

fn path(corpus: &str, morphisms: &[&str]) -> registry::Path {
    registry::Path {
        corpus: corpus.to_owned(),
        morphisms: morphisms.iter().map(|l| l.to_string()).collect(),
    }
}

/// A hypercase carries the path of morphisms its test's input passes through
/// from the hypercase's corpus type, nearest the test first, and none for a test
/// that consumes its corpus type. The update records a test's path from
/// each of its corpora in its registry entry, which a normal run compares
/// like a golden, and a check reads the path there, as the registry commits
/// it. So a test over two corpus types has a path from each, and each of
/// its hypercases the one from the hypercase's corpus type. No check sees a path
/// another changed.
#[test]
fn test_check_paths() {
    run("TestCheckPaths", || {
        let mut s = sandbox("TestCheckPaths", "two-types");
        let r = s.update("two-types-paths", &[]);
        s.passes(&r);
        let r = s.normal("two-types-paths", &[]);
        s.passes(&r);
        let (reg, findings) = (
            "testdata/hypercase/rust/_top/registry.json",
            "testdata/hypercase/rust/_top/checks/paths.txt",
        );
        s.cat(findings);
        let want = "grid format/rust: through grid-parse/rust\ngrid grid-parse/rust: through no morphism\nscript format/rust: through parse/rust\nscript parse/rust: through no morphism\n";
        let got = text(s.read(findings));
        if got != want {
            s.error(format!("the hypercases' paths are\n{got}\nwant\n{want}"));
        }
        let got = text(s.read("testdata/hypercase/rust/_top/checks/alters-paths.txt"));
        if !got.is_empty() {
            s.error(format!("alters-paths found {got:?}, want nothing"));
        }
        s.want_paths(
            reg,
            &[
                (
                    "suite format",
                    vec![path("grid", &["grid-parse"]), path("script", &["parse"])],
                ),
                ("morphism grid-parse", vec![path("grid", &[])]),
                ("morphism parse", vec![path("script", &[])]),
            ],
        );

        // A path the registry records by hand fails a normal run, which
        // compares the registry like a golden, and the check reads it:
        // format's hypercases of a script are built through grid-parse, which has
        // none.
        let clean = s.read(reg);
        let mut g = registry::parse(&clean).unwrap_or_else(|e| panic!("{reg}: {e}"));
        let format = g
            .suites
            .iter_mut()
            .find(|c| c.name == "format")
            .expect("the suite format");
        format.paths[1].morphisms = vec!["grid-parse".to_owned()];
        s.write(
            reg,
            &g.marshal(),
            "record format's path from script as grid-parse's, by hand",
        );
        let r = s.normal("two-types-paths", &[]);
        s.fails(
            &r,
            &[
                "testdata/hypercase/rust/_top/registry.json differs from what the package registers (-committed +registered):",
                "-             \"grid-parse\"\n+             \"parse\"",
                "testdata/hypercase/rust/_top/checks/paths.txt, the corpus check paths's findings, differs (-golden +got):",
                "- script format/rust: through parse/rust\n+ script format/rust: grid-parse/rust has no hypercase of script/a\n+ script format/rust: through grid-parse/rust",
            ],
        );
        s.write(reg, &clean, "restore it");
        let r = s.normal("two-types-paths", &[]);
        s.passes(&r);
        s.done();
    });
}

/// A check that makes a page of evaluate's hypercases leaves out, by each hypercase's
/// Path, a hypercase built through a morphism's hypercase that a gap marks, as well
/// as a hypercase a gap marks. The gap marks the morphism's hypercase, whose test
/// fails, and the morphism's product still reaches evaluate's hypercase, which
/// runs on it. A gap on a test off evaluate's path leaves nothing out, and
/// nor does a gap on another hypercase.
#[test]
fn test_check_path_gaps() {
    run("TestCheckPathGaps", || {
        let mut s = sandbox("TestCheckPathGaps", "ladder");
        let gapped = |s: &mut Sandbox, name: &str, tests: &[&str]| {
            let gaps: String = tests
                .iter()
                .map(|c| {
                    format!(
                        "{} The script is one {c} should treat otherwise. Waits on sheets#5.\n",
                        rust_test(c)
                    )
                })
                .collect();
            let fails: String = tests
                .iter()
                .map(|c| format!("-- in/{c}/errorf --\n{c} treats the script wrongly\n"))
                .collect();
            let both = tests.join(" and ");
            s.write(
                &format!("testdata/script/{name}.txtar"),
                format!("A script whose hypercases of {both} a gap marks, and whose tests fail on it.\n{fails}-- in/evaluate/out/values.txt --\nevaluate 1\n-- gaps --\n{gaps}").as_bytes(),
                &format!("a script whose hypercases of {both} a gap marks, and whose tests fail on it"),
            );
        };
        for c in ["parse", "resolve", "evaluate", "format", "calc"] {
            gapped(&mut s, &format!("gapped-{c}"), &[c]);
        }
        gapped(&mut s, "gapped-both", &["parse", "resolve"]);
        let r = s.update("ladder-page", &[]);
        s.passes(&r);
        let r = s.normal("ladder-page", &[]);
        s.passes(&r);
        let findings = "testdata/hypercase/rust/_top/checks/page.txt";
        s.cat(findings);
        let want = "script/fine: shown\n\
            script/gapped-both: left out, built through the known gaps of resolve/rust, parse/rust\n\
            script/gapped-calc: shown\n\
            script/gapped-evaluate: left out, a known gap\n\
            script/gapped-format: shown\n\
            script/gapped-parse: left out, built through the known gaps of parse/rust\n\
            script/gapped-resolve: left out, built through the known gaps of resolve/rust\n\
            script/noisy: shown\n";
        let got = text(s.read(findings));
        if got != want {
            s.error(format!("the page is\n{got}\nwant\n{want}"));
        }
        s.done();
    });
}

/// A check that errs or panics, or gives a finding that is empty or holds a
/// newline, fails every run, and an update writes no findings for it. A
/// check that finds nothing writes an empty file.
#[test]
fn test_check_failures() {
    run("TestCheckFailures", || {
        let mut s = sandbox("TestCheckFailures", "basic");
        for (reg, check, want) in [
            (
                "check-error",
                "fails",
                "the corpus check fails fails: no hypercase failed\n    The hypercases violate what the check requires. Fix the code or the corpus, or the check. An update writes no findings.",
            ),
            (
                "check-panic",
                "boom",
                "the corpus check boom panicked: check boom\n    Fix the check. An update writes no findings.",
            ),
            (
                "check-newline",
                "lines",
                "the corpus check lines gave a finding that holds a newline: \"one\\ntwo\".\n    Fix the check: a finding is one line. An update writes no findings.",
            ),
            (
                "check-empty",
                "empty",
                "the corpus check empty gave an empty finding.\n    Fix the check: a finding says something, on one line. An update writes no findings.",
            ),
        ] {
            let r = s.update(reg, &[]);
            s.fails(&r, &[want]);
            s.result(&r, &format!("checks/{check}"), Status::Fail);
            if s.exists(&format!("testdata/hypercase/rust/_top/checks/{check}.txt")) {
                s.error(format!("{reg}'s update wrote findings"));
            }
            let r = s.normal(reg, &[]);
            s.fails(&r, &[want]);
        }
        let r = s.update("check-none", &[]);
        s.passes(&r);
        let got = text(s.read("testdata/hypercase/rust/_top/checks/none.txt"));
        if !got.is_empty() {
            s.error(format!("none's findings are {got:?}, want an empty file"));
        }
        let r = s.normal("check-none", &[]);
        s.passes(&r);
        s.done();
    });
}

/// A check's name follows the naming rule, and is the only one of its name
/// in the package; it has a description.
///
/// Go's check-no-run gives a check no Run, which doesn't compile here, as a
/// compile_fail doctest of hypercase's shapes shows, and a rule of the
/// rewrite table drops its run from the transcript.
#[test]
fn test_check_refusals() {
    run("TestCheckRefusals", || {
        let mut s = sandbox("TestCheckRefusals", "basic");
        for (reg, want) in [
            (
                "check-bad-name",
                "hypercase: the name breaks the naming rule",
            ),
            (
                "check-twice",
                "hypercase: two corpus checks are named none. Check names are unique per package; rename one.",
            ),
        ] {
            let r = s.normal(reg, &[]);
            s.fails(&r, &[want]);
            s.no_results(&r);
        }
        let r = s.normal("check-no-description", &[]);
        s.fails(
            &r,
            &["the corpus check none has no description.\nAdd one: it says what the check asserts, in prose."],
        );
        s.done();
    });
}
