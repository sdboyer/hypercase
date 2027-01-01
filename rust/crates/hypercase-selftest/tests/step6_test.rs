// Ported from github.com/sdboyer/hypercase/step6_test.go (38d7609).
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

//! Step 6: corpus types and morphisms, over the ladder of the fixtures'
//! morphisms.

mod common;

use std::collections::BTreeMap;

use common::*;
use hypercase::testkit::REVERSE_ENV;
use hypercase_selftest::fixtures::{self, FIXTURE_UPDATE};
use hypercase_selftest::sandbox::{drop_sections, insert, set};

#[test]
fn test_ladder() {
    run("TestLadder", || {
        let mut s = sandbox("TestLadder", "ladder");
        let r = s.update("ladder", &[]);
        s.passes(&r);
        for a in ["fine", "stray", "loop", "both", "noisy"] {
            s.cat_input(&format!("testdata/script/{a}.txtar"));
        }
        // A morphism's hypercase records its function's error once, and its
        // stderr.
        s.has_sections(
            "testdata/script/stray.txtar",
            &[
                (
                    "out/parse/rust/error.txt",
                    "D1: not a number or a formula: \"total\"\n",
                ),
                ("out/parse/rust/outcome", "passed\nreads malformed\n"),
                (
                    "out/calc/rust/error.txt",
                    "D1: not a number or a formula: \"total\"\n",
                ),
                ("out/evaluate/rust/outcome", "stopped parse\n"),
                ("out/format/rust/outcome", "stopped parse\n"),
                ("out/resolve/rust/outcome", "stopped parse\n"),
            ],
            &[
                "out/evaluate/rust/",
                "out/format/rust/",
                "out/resolve/rust/",
            ],
        );
        s.has_sections(
            "testdata/script/loop.txtar",
            &[
                ("out/resolve/rust/error.txt", "A1 -> A1: cycle\n"),
                ("out/format/rust/trail.txt", "parse\n"),
                ("out/evaluate/rust/outcome", "stopped resolve\n"),
                ("out/parse/rust/inputs", ""),
                ("out/parse/rust/outcome", "passed\n"),
            ],
            &["out/evaluate/rust/", "out/parse/rust/"],
        );
        s.has_sections(
            "testdata/script/both.txtar",
            &[
                ("out/parse/rust/error.txt", "D1: not a number\n"),
                ("out/resolve/rust/outcome", "stopped parse\n"),
            ],
            &["out/resolve/rust/"],
        );
        s.has_sections(
            "testdata/script/noisy.txtar",
            &[("out/parse/rust/stderr.txt", "parse: a warning\n")],
            &["out/parse/rust/error.txt"],
        );
        // A morphism and a suite's run receive the archive's name.
        s.has_sections(
            "testdata/script/fine.txtar",
            &[
                ("out/parse/rust/stderr.txt", "archive: fine\n"),
                ("out/evaluate/rust/archive.txt", "fine\n"),
                ("out/format/rust/trail.txt", "parse\n"),
            ],
            &[],
        );

        let r = s.normal("ladder", &[]);
        s.passes(&r);
        s.result(&r, "script/stray/calc", Status::Pass);
        s.result(&r, "script/stray/parse", Status::Pass);
        s.result(&r, "script/stray/evaluate", Status::Skip);
        s.contains(
            &r,
            &[
                "script/stray: the input stopped at parse, on evaluate's path, where the morphism returned an error, so it has no product for the input, and testdata/script/stray.txtar, out/parse/error.txt, records the error.",
                "script/stray: the input stopped at parse, on format's path, where the morphism returned an error",
                "script/stray: the input stopped at parse, on resolve's path, where the morphism returned an error",
                "script/loop: the input stopped at resolve, on evaluate's path, where the morphism returned an error, so it has no product for the input, and testdata/script/loop.txtar, out/resolve/error.txt, records the error.",
                // The input stopped before it, so resolve's hypercase isn't
                // checked for the error both states.
                "script/both: the input stopped at parse, on resolve's path, where the morphism returned an error",
            ],
        );
        s.result(&r, "script/loop/format", Status::Pass);
        s.result(&r, "script/loop/resolve", Status::Pass);
        // The probe of a suite before which the input stopped isn't
        // called.
        s.lacks(&r, &["evaluate's probe says no"]);
        s.done();
    });
}

/// The tests of script/fine whose hypercases the run reached, in the order
/// they ran, with their statuses.
fn fine_hypercases(r: &Run) -> Vec<(String, Status)> {
    r.records
        .results
        .iter()
        .filter(|n| n.path.len() == 3 && n.path[..2] == ["script", "fine"])
        .map(|n| (n.path[2].clone(), n.status))
        .collect()
}

/// Checks the run reached the hypercases of script/fine in the order of
/// `tests`, each passing.
fn ran_in_order(s: &mut Sandbox, r: &Run, tests: &[&str]) {
    let want: Vec<(String, Status)> = tests
        .iter()
        .map(|c| (c.to_string(), Status::Pass))
        .collect();
    let got = fine_hypercases(r);
    if got != want {
        s.error(format!(
            "the hypercases of script/fine ran as {got:?}, and should run as {want:?}"
        ));
    }
}

/// An input's hypercases run in test-name order, whatever order they were
/// registered in, and each morphism's function runs once per input, when
/// the first hypercase that needs its product runs.
#[test]
fn test_hypercase_order() {
    run("TestHypercaseOrder", || {
        let mut s = sandbox("TestHypercaseOrder", "ladder");
        let r = s.update("ladder", &[]);
        s.passes(&r);
        let hypercases = ["calc", "evaluate", "format", "parse", "resolve"];
        let ran = "what ran, in order:\ncalc ran on fine\nparse ran on fine\nresolve ran on fine\nevaluate's probe ran\nevaluate ran on fine\nformat's probe ran\nformat ran on fine";
        for reg in ["ladder", "ladder-shuffled"] {
            let r = s.normal(reg, &["script/fine/"]);
            s.passes(&r);
            s.contains(&r, &[ran]);
            ran_in_order(&mut s, &r, &hypercases);
        }
        // The internal switch runs them in reverse.
        let reverse = format!("{REVERSE_ENV}=1");
        let r = s.run_env("", "ladder", &[&reverse], &["script/fine/"]);
        s.passes(&r);
        s.contains(
            &r,
            &["what ran, in order:\nparse ran on fine\nresolve ran on fine\nformat's probe ran\nformat ran on fine\nevaluate's probe ran\nevaluate ran on fine\ncalc ran on fine"],
        );
        ran_in_order(
            &mut s,
            &r,
            &["resolve", "parse", "format", "evaluate", "calc"],
        );
        s.done();
    });
}

/// The self-test corpus, updated in test-name order and in reverse,
/// gives every hypercase the same bytes. A suite that changes the product it
/// shares makes them differ.
#[test]
fn test_two_orders() {
    run("TestTwoOrders", || {
        let test = "TestTwoOrders";
        let update = format!("{FIXTURE_UPDATE}=1");
        let reverse_update = [update.as_str(), &format!("{REVERSE_ENV}=1")].map(str::to_owned);
        let reverse_update: Vec<&str> = reverse_update.iter().map(String::as_str).collect();
        let mut errors = Vec::new();
        for (fixture, reg) in [
            ("ladder", "ladder"),
            ("morphism-errors", "ladder"),
            ("render", "ladder-render"),
            ("chain", "chain"),
            ("chain-past", "chain-past"),
        ] {
            // A run of a registration the fixtures lack is refused, and
            // leaves both sandboxes as they were, which would pass.
            if fixtures::registration(reg).is_none() {
                errors.push(format!(
                    "{fixture}: the fixtures have no registration {reg}"
                ));
                continue;
            }
            let (mut forward, mut reverse) = (sandbox(test, fixture), sandbox(test, fixture));
            forward.update(reg, &[]);
            reverse.run_env("", reg, &reverse_update, &[]);
            if reverse.snapshot() != forward.snapshot() {
                errors.push(format!(
                    "{fixture}: the update in reverse order wrote other bytes than in test-name order"
                ));
            }
            forward.finish();
            reverse.finish();
        }
        let (mut forward, mut reverse) = (sandbox(test, "ladder"), sandbox(test, "ladder"));
        forward.update("ladder-mutate", &[]);
        reverse.run_env("", "ladder-mutate", &reverse_update, &[]);
        if reverse.snapshot() == forward.snapshot() {
            errors.push(
                "a suite that appends to the shared Parsed should make the two orders differ"
                    .to_owned(),
            );
        }
        let got = String::from_utf8_lossy(
            &reverse.read("testdata/hypercase/rust/_top/script/fine.hypercase/out/format/trail.txt"),
        )
        .into_owned();
        if got != "parse mutate\n" {
            errors.push(format!(
                "in reverse, format should see mutate's change:\n{got}"
            ));
        }
        forward.finish();
        reverse.finish();
        assert!(errors.is_empty(), "{}", errors.join("\n"));
    });
}

/// A morphism's test judges its hypercase as a suite's does, and a hypercase before
/// which the input stopped runs no test. The update writes no hypercase whose
/// test fails or panics, but one a gap marks.
#[test]
fn test_morphism_errors() {
    run("TestMorphismErrors", || {
        let mut s = sandbox("TestMorphismErrors", "morphism-errors");
        let gapped = s.read("testdata/script/gapped.txtar");
        let gapped_files = s.files_of("testdata/script/gapped.txtar");
        let panics_gapped = s.files_of("testdata/script/panics-gapped.txtar");
        let orphan = s.files_of("testdata/script/stopped-orphan.txtar");
        let unstated_files = s.files_of("testdata/script/unstated.txtar");
        let panics_files = s.files_of("testdata/script/panics.txtar");
        let unstated = "script/unstated: parse errs on a script that states nothing.\nparse: Parses the script, as its parse/ tree says.\nparse failed:\n  an error, and the input states none of malformed: A1: not a number\nFix the code or the test. An update writes nothing for this hypercase.";
        let quiet = "parse failed:\n  no error, and the input states one of malformed\nFix the code or the test. An update writes nothing for this hypercase.";
        let stopped_gap = "gaps, line 1, marks the hypercase, and the input stopped at resolve, on evaluate's path, where the morphism has no product for it, so the hypercase runs nothing.\nRemove the line, or fix the morphism or the input.";
        let stopped_orphan = "out/evaluate/values.txt is recorded, and the input stopped at resolve, on evaluate's path, where the morphism has no product for it.\nIf the hypercase should run, fix the morphism or the input. If not, delete the file by hand; FIXTURE_UPDATE_GOLDEN=1 cargo test --workspace leaves it in place.";
        let panics =
            "parse panicked: parse: boom\nFix the code. An update writes nothing for this hypercase.";
        for update in [false, true] {
            let r = s.run("", "ladder", update, &[]);
            s.fails(
                &r,
                &[
                    unstated,
                    quiet,
                    stopped_gap,
                    stopped_orphan,
                    panics,
                    "script/panics: the input stopped at parse, on evaluate's path, where the morphism panicked on the input.",
                ],
            );
            s.result(&r, "script/gapped/parse", Status::Pass);
            s.result(&r, "script/panics-gapped/parse", Status::Pass);
            s.none_below(&r, "script/gapped", Status::Fail);
            s.none_below(&r, "script/panics-gapped", Status::Fail);
        }
        // The update writes nothing of the hypercases that fail or panic, keeps the
        // known gaps' files, and leaves the orphan of the hypercase before which
        // the input stopped in place.
        s.same_files("testdata/script/unstated.txtar", &unstated_files);
        s.same_files("testdata/script/panics.txtar", &panics_files);
        s.same_files("testdata/script/gapped.txtar", &gapped_files);
        s.same_files("testdata/script/panics-gapped.txtar", &panics_gapped);
        s.same_files("testdata/script/stopped-orphan.txtar", &orphan);

        // The known gap fails once its error text changes.
        let reworded = String::from_utf8(gapped)
            .expect("a UTF-8 archive")
            .replacen(
                "-- in/parse/error --\nA1: wrongly an error\n",
                "-- in/parse/error --\nA1: wrongly an error, reworded\n",
                1,
            );
        s.write(
            "testdata/script/gapped.txtar",
            reworded.as_bytes(),
            "parse's wrong error is reworded",
        );
        for update in [false, true] {
            let r = s.run("", "ladder", update, &["gapped/"]);
            s.fails(&r, &["gaps, line 1, marks the hypercase: \""]);
        }
        s.done();
    });
}

#[test]
fn test_render_error() {
    run("TestRenderError", || {
        let mut s = sandbox("TestRenderError", "render");
        let before: Vec<(&str, BTreeMap<String, Vec<u8>>)> = ["render-panic", "render-nonl"]
            .into_iter()
            .map(|a| (a, s.files_of(&format!("testdata/script/{a}.txtar"))))
            .collect();
        for update in [true, false] {
            let r = s.run("", "ladder-render", update, &[]);
            s.fails(
                &r,
                &[
                    "The project's RenderError panicked on parse's error: render: boom\nFix RenderError. An update writes nothing for this hypercase.",
                    "The project's RenderError returned \"rendered: A1: not a number\" for parse's error, which doesn't end with a newline.\nIts output must end with a newline: fix RenderError. An update writes nothing for this hypercase.",
                ],
            );
            s.result(&r, "script/quoted/parse", Status::Pass);
            s.result(&r, "script/quoted-other/parse", Status::Pass);
            s.result(&r, "script/suite-error/calc", Status::Pass);
        }
        // RenderError gets each input's own view, renders suites' errors too,
        // and never a panic's.
        s.has_sections(
            "testdata/script/quoted.txtar",
            &[(
                "out/parse/rust/error.txt",
                "rendered: A1: not a number\n  quote: A1 holds one\n",
            )],
            &[],
        );
        s.has_sections(
            "testdata/script/quoted-other.txtar",
            &[(
                "out/parse/rust/error.txt",
                "rendered: A1: not a number\n  quote: A1 holds two\n",
            )],
            &[],
        );
        s.has_sections(
            "testdata/script/suite-error.txtar",
            &[
                ("out/calc/rust/error.txt", "rendered: D1: not a number\n"),
                ("out/parse/rust/error.txt", "parse: boom\n"),
            ],
            &[],
        );
        for (a, files) in &before {
            s.same_files(&format!("testdata/script/{a}.txtar"), files);
        }
        s.done();
    });
}

/// An error that is a decl::InputFault, itself or wrapped, says the hypercase's
/// input can't be judged, whether a morphism returns it or a suite's test
/// writes it. The hypercase fails with a note that quotes the error and says to
/// fix the input, in every run, whatever flaws the input states and whether or
/// not a gap marks it, and no note of the gap. The project's render_error,
/// codes and positions never receive the error, and the test's verdict on it,
/// as whether it states a flaw, isn't reported: each test here fails on an
/// error where the input states no flaw it reads. Nor are the files it wrote
/// checked, and what it wrote to stdout and stderr is logged. The faults T
/// records and the test's panic are reported. A reason of more than one line is
/// indented under the note's first. The update writes nothing for the
/// hypercase, and the hypercases past the morphism stop there, for the fault. A
/// faulted hypercase's committed files stay as they are, and no note names
/// them.
#[test]
fn test_input_fault() {
    run("TestInputFault", || {
        let mut s = sandbox("TestInputFault", "input-fault");
        let no_tree = "parse says the input can't be judged: the view has no sheet/ tree\nFix the input. An update writes nothing for this hypercase.";
        let two_files = "calc says the input can't be judged: reading the view: the view has two index files\nFix the input.";
        let calc_fault = format!("{two_files} An update writes nothing for this hypercase.");
        let faults: [(&str, &str, Vec<&str>); 5] = [
            ("calc-fault", "calc", vec![&calc_fault]),
            ("flawed-fault", "parse", vec![no_tree]),
            ("gapped-fault", "parse", vec![no_tree]),
            (
                "noisy-fault",
                "calc",
                vec![
                    "calc says the input can't be judged: reading the view: the view has two index files\n  and no sheet/ tree\nFix the input.",
                    "The test called Has with no flaw.",
                    "calc panicked too: calc panics",
                ],
            ),
            ("parse-fault", "parse", vec![no_tree]),
        ];
        for update in [true, false] {
            let r = s.run("", "ladder-input-fault", update, &[]);
            for (a, _, notes) in &faults {
                let header = format!("script/{a}: ");
                let mut want = vec![header.as_str()];
                want.extend(notes.iter().copied());
                s.fails(&r, &want);
            }
            s.lacks(
                &r,
                &[
                    "The project's",
                    "received the input's fault",
                    "failed",
                    "gaps, line 1, marks the hypercase",
                    "a name the framework owns",
                ],
            );
            for a in ["parse-fault", "flawed-fault", "gapped-fault"] {
                s.contains(
                    &r,
                    &[&format!("script/{a}: the input stopped at parse, on evaluate's path, where the morphism says the input can't be judged, so it has no product for the input.")],
                );
            }
            s.contains(
                &r,
                &[
                    "stack of the panic:",
                    "calc wrote to stdout:",
                    "read the view",
                    "calc wrote to stderr:",
                    "found index.txt and index.csv",
                ],
            );
            s.result(&r, "script/parse-fault/calc", Status::Pass);
            s.result(&r, "script/flawed-fault/calc", Status::Pass);
            s.result(&r, "script/calc-fault/parse", Status::Pass);
        }
        // The update wrote nothing for the faulted hypercases, and the rest as
        // on any input: the hypercases past parse stopped there.
        for (a, test, _) in &faults {
            let rel = format!("testdata/script/{a}.txtar");
            s.cat_input(&rel);
            let prefix = format!("out/{test}/");
            let written: Vec<String> = s
                .merged(&rel)
                .sections
                .iter()
                .filter(|sec| sec.name.starts_with(&prefix))
                .map(|sec| sec.name.clone())
                .collect();
            for name in written {
                s.error(format!(
                    "{rel} holds {name}, which the update should not write"
                ));
            }
        }
        s.has_sections(
            "testdata/script/gapped-fault.txtar",
            &[
                (
                    "gaps",
                    "parse/rust A view with no sheet/ tree can't be judged. Waits on sheets#6.\n",
                ),
                ("out/evaluate/rust/outcome", "stopped parse\n"),
            ],
            &[],
        );

        // Files committed from before the fault stay, and no note names
        // them: once the input is fixed, the hypercase is judged against them.
        // The hypercases past parse stop for the fault, not for the committed
        // error.
        let parse_fault = "testdata/script/parse-fault.txtar";
        s.edit(
            parse_fault,
            "commit an outcome for parse's hypercase, as a run before the fault wrote it",
            insert("out/parse/rust/outcome", "passed\n", ""),
        );
        s.edit(
            parse_fault,
            "commit an error for parse's hypercase, as a run before the fault wrote it",
            insert("out/parse/rust/error.txt", "A1: unexpected \"-\"\n", ""),
        );
        let before = s.files_of(parse_fault);
        for update in [false, true] {
            let r = s.run("", "ladder-input-fault", update, &[]);
            s.fails(
                &r,
                &[
                    "script/parse-fault: parse finds no tree it reads, which no flaw states.",
                    no_tree,
                ],
            );
            s.contains(
                &r,
                &["script/parse-fault: the input stopped at parse, on evaluate's path, where the morphism says the input can't be judged, so it has no product for the input."],
            );
            s.lacks(
                &r,
                &["out/parse/outcome", "out/parse/error.txt", "records the error"],
            );
        }
        s.same_files(parse_fault, &before);
        s.done();
    });
}

/// A base's `variant/*` line marks a hand-written variant's hypercase by how it
/// fails, which a variant whose input can't be judged doesn't tell. Where the
/// line marks no hypercase, and some variant says its input can't be judged,
/// the line's note says so, and advises fixing those inputs before removing the
/// line. A variant whose own gaps mark the hypercase doesn't count: the line
/// can't mark it. A variant that fails otherwise, beside a base whose input
/// can't be judged, is told the failure the base commits, as where the base's
/// hypercase ran nothing.
#[test]
fn test_input_fault_variants() {
    run("TestInputFaultVariants", || {
        let mut s = sandbox("TestInputFaultVariants", "input-fault");
        let shared = "testdata/script/shared.txtar";
        let only = ["script/shared/"];
        s.write(
            shared,
            br#"calc errs on A1, which the input doesn't state, and its variants share the gap.
-- in/calc/error --
A1: unexpected "-"
-- gaps --
calc/rust A negative number is valid. Waits on sheets#3.
variant/* calc/rust A negative number is valid. Waits on sheets#3.
-- variant/unread/about --
calc can't judge the variant, whose view has two index files.
-- variant/unread/delete --
calc/error
-- variant/unread/in/calc/input-fault --
the view has two index files
"#,
            "a base whose gap its variant would share, if calc could judge it",
        );
        let faulted_variant = "and it marks none: no hand-written variant's hypercase of calc/rust that the variant's own gaps don't mark fails with the base's failure, and some say their input can't be judged.";
        let r = s.update("ladder-input-fault", &only);
        s.fails(
            &r,
            &[
                "calc says the input can't be judged: reading the view: the view has two index files",
                faulted_variant,
                "Fix those variants' inputs. If no variant shares the base's gap then, remove the line.",
            ],
        );
        s.lacks(&r, &["If no variant shares the base's gap, remove the line."]);

        s.edit(
            shared,
            "the base's input can't be judged now, and a new variant errs otherwise",
            |a| {
                drop_sections("in/calc/error")(a);
                insert("in/calc/input-fault", "the view has no sheet/ tree\n", "gaps")(a);
                drop_sections("variant/unread/delete")(a);
                insert(
                    "variant/tripled/about",
                    "B1 triples A1, and calc errs on B1, not as the base did.\n",
                    "variant/unread/",
                )(a);
                insert("variant/tripled/delete", "calc/input-fault\n", "variant/unread/")(a);
                insert(
                    "variant/tripled/in/calc/error",
                    "B1: unexpected \"*\"\n",
                    "variant/unread/",
                )(a);
            },
        );
        for update in [true, false] {
            let r = s.run("", "ladder-input-fault", update, &only);
            s.fails(
                &r,
                &[
                    "calc says the input can't be judged: reading the view: the view has no sheet/ tree",
                    "gaps, line 2, marks the hypercase where it fails with the base's failure, which is:",
                    "Fix the code or the test, or give the variant a gap of its own.",
                    faulted_variant,
                ],
            );
        }
        s.cat_input(shared);
        let written: Vec<String> = s
            .merged(shared)
            .sections
            .iter()
            .filter(|sec| {
                sec.name.starts_with("variant/unread/out/calc/")
                    || sec.name.starts_with("variant/tripled/out/calc/")
            })
            .map(|sec| sec.name.clone())
            .collect();
        for name in written {
            s.error(format!(
                "{shared} holds {name}, which the update should not write"
            ));
        }

        s.edit(
            shared,
            "a gap of unread's own marks its hypercase of calc",
            insert(
                "variant/unread/gaps",
                "calc/rust A view with two index files can't be judged. Waits on sheets#7.\n",
                "variant/unread/in/",
            ),
        );
        let r = s.run("", "ladder-input-fault", false, &only);
        s.fails(
            &r,
            &[
                "and it marks none: no hand-written variant's hypercase of calc/rust that the variant's own gaps don't mark fails with the base's failure.",
                "If no variant shares the base's gap, remove the line.",
            ],
        );
        s.lacks(&r, &["some say their input can't be judged"]);
        s.done();
    });
}

/// A hand-written variant whose hypercase of a base's `variant/*` line stops
/// past a value morphism that says the variant's input can't be judged
/// counts as any stopped hypercase, and the line's note advises removing the
/// line, where fixing the input may let the line mark the hypercase
/// (#333). This records today's note.
#[test]
fn test_input_fault_stopped_variant() {
    run("TestInputFaultStoppedVariant", || {
        let mut s = sandbox("TestInputFaultStoppedVariant", "input-fault");
        let stalled = "testdata/script/stalled.txtar";
        s.write(
            stalled,
            br#"evaluate fails on A1, and its variant would share the gap, if parse could judge it.
-- in/evaluate/errorf --
A1 is negative
-- gaps --
evaluate/rust A negative number is valid. Waits on sheets#3.
variant/* evaluate/rust A negative number is valid. Waits on sheets#3.
-- variant/unparsed/about --
parse can't judge the variant, whose view has no sheet/ tree, so evaluate stops at parse.
-- variant/unparsed/in/parse/input-fault --
the view has no sheet/ tree
"#,
            "a base whose gap its variant would share, if parse could judge it",
        );
        let r = s.update("ladder-input-fault", &["script/stalled/"]);
        s.fails(
            &r,
            &[
                "parse says the input can't be judged: the view has no sheet/ tree",
                "and it marks none: no hand-written variant's hypercase of evaluate/rust that the variant's own gaps don't mark fails with the base's failure.",
                "If no variant shares the base's gap, remove the line.",
            ],
        );
        s.done();
    });
}

/// A base's run that says its input can't be judged tells nothing of how
/// its hypercase fails, so a `variant/*` line of its gaps marks each
/// hand-written variant's hypercase by the failure the base commits, as where
/// the base's hypercase ran nothing. Where the base commits none, the line's
/// note, and the variant's, say that its input can't be judged.
#[test]
fn test_input_fault_shared_gap() {
    run("TestInputFaultSharedGap", || {
        let mut s = sandbox("TestInputFaultSharedGap", "input-fault");
        let shared = "testdata/script/shared.txtar";
        let only = ["script/shared/"];
        s.write(
            shared,
            br#"calc errs on A1, which the input doesn't state, and its variant shares the gap.
-- in/calc/error --
A1: unexpected "-"
-- gaps --
calc/rust A negative number is valid. Waits on sheets#3.
variant/* calc/rust A negative number is valid. Waits on sheets#3.
-- variant/doubled/about --
B1 doubles A1, and calc errs on A1 as on the base.
-- variant/doubled/in/calc/out/b.txt --
b1 is twice a1
"#,
            "a base whose gap its variant shares",
        );
        let r = s.update("ladder-input-fault", &only);
        s.passes(&r);
        s.edit(
            shared,
            "the base's input can't be judged now, and doubled errs as the base did",
            |a| {
                drop_sections("in/calc/error")(a);
                insert("in/calc/input-fault", "the view has no sheet/ tree\n", "gaps")(a);
                insert("variant/doubled/delete", "calc/input-fault\n", "variant/doubled/in/")(a);
                insert(
                    "variant/doubled/in/calc/error",
                    "A1: unexpected \"-\"\n",
                    "variant/doubled/in/",
                )(a);
            },
        );
        let before = s.files_of(shared);
        for update in [false, true] {
            let r = s.run("", "ladder-input-fault", update, &only);
            s.fails(
                &r,
                &["calc says the input can't be judged: reading the view: the view has no sheet/ tree"],
            );
            s.result(&r, "script/shared/variant/doubled/calc", Status::Pass);
            s.lacks(&r, &["the base's failure"]);
        }
        s.same_files(shared, &before);

        // With no committed failure, the base's faulted hypercase has none for
        // the variant/* line to match, and the line's note says why.
        s.edit(
            shared,
            "remove the base's committed failure, as though its input never could be judged",
            drop_sections("out/calc/rust/failure"),
        );
        let before = s.files_of(shared);
        for update in [false, true] {
            let r = s.run("", "ladder-input-fault", update, &only);
            s.fails(
                &r,
                &[
                    "calc says the input can't be judged: reading the view: the view has no sheet/ tree",
                    "and it marks none: the base's hypercase of calc/rust says its input can't be judged, and commits no failure.",
                    "Fix the base's input, or remove the line.",
                    "gaps, line 2, marks the hypercase where it fails with the base's failure, and the base's hypercase says its input can't be judged, and commits none.",
                    "Fix the base's input, or give the variant a gap of its own.",
                ],
            );
            s.lacks(&r, &["ran nothing", "the base's hypercase has none"]);
        }
        s.same_files(shared, &before);
        s.done();
    });
}

/// There is exactly one path to each type a test consumes, or the run
/// fails before any hypercase runs.
#[test]
fn test_paths() {
    run("TestPaths", || {
        let mut s = sandbox("TestPaths", "ladder");
        let two_paths = "from the corpus type hypercase_selftest::fixtures::Script, of testdata/script/, hypercase_selftest::fixtures::morphisms::Graph, which the suite evaluate consumes, is reached by 2 paths:\n  hypercase_selftest::fixtures::Script → direct → hypercase_selftest::fixtures::morphisms::Graph\n  hypercase_selftest::fixtures::Script → parse → hypercase_selftest::fixtures::morphisms::Parsed → resolve → hypercase_selftest::fixtures::morphisms::Graph\nThere must be exactly one path to each type a test consumes. Remove a morphism, or give the paths distinct product types.";
        for reg in ["two-paths", "split"] {
            let r = s.normal(reg, &[]);
            s.fails(
                &r,
                &[
                    two_paths,
                    "No test runs until each type a test consumes is reached by one path.",
                ],
            );
            s.none_below(&r, "", Status::Pass);
        }
        let r = s.update("split-second", &[]);
        s.passes(&r);
        // Under ladder, the input stops before the hypercases of evaluate that
        // direct let run, so their inputs files are orphans, for a person
        // to delete.
        for a in ["both", "loop"] {
            s.edit(
                &format!("testdata/script/{a}.txtar"),
                "delete the inputs of evaluate's hypercase, before which the input stops under ladder",
                drop_sections("out/evaluate/rust/inputs"),
            );
        }
        let r = s.update("ladder", &[]);
        s.passes(&r);
        let r = s.normal("cycle", &[]);
        s.fails(
            &r,
            &["hypercase_selftest::fixtures::morphisms::Graph, which the morphism back and the suite evaluate consume, is reached through the cycle resolve, back, so by more than one path:\n  hypercase_selftest::fixtures::Script → parse → hypercase_selftest::fixtures::morphisms::Parsed → resolve → hypercase_selftest::fixtures::morphisms::Graph"],
        );
        s.none_below(&r, "", Status::Pass);
        let r = s.normal("unreached", &[]);
        s.fails(
            &r,
            &["the suite evaluate consumes hypercase_selftest::fixtures::morphisms::Graph, which no registered corpus type reaches.\nRegister the morphism that produces it, or the corpus type."],
        );
        let r = s.normal("fs-morphism", &[]);
        s.fails(
            &r,
            &["the morphism parse-raw consumes fs.FS, which no corpus type is. A morphism consumes a corpus type, for the raw trees, or a stage another morphism reaches; only a suite runs over the raw input view, by naming a Corpus.\nDeclare a decl.Type for the archives' directory, and consume it."],
        );
        s.done();
    });
}

/// Two corpus types may each reach one type by a path of their own, and a
/// suite over it runs over both directories.
#[test]
fn test_two_corpus_types() {
    run("TestTwoCorpusTypes", || {
        let mut s = sandbox("TestTwoCorpusTypes", "two-types");
        let r = s.update("two-types", &[]);
        s.passes(&r);
        let r = s.normal("two-types", &[]);
        s.passes(&r);
        for hc in [
            "grid/b/format",
            "grid/b/grid-parse",
            "script/a/format",
            "script/a/parse",
        ] {
            s.result(&r, hc, Status::Pass);
        }
        s.has_sections(
            "testdata/grid/b.txtar",
            &[("out/format/rust/trail.txt", "grid-parse\n")],
            &[],
        );
        s.cat("testdata/hypercase/rust/_top/registry.json");
        s.done();
    });
}

/// A morphism that returns no product and no error fails at its own hypercase,
/// and the input stops there, before the tests over its product, whose
/// type is an interface: a suite with a probe, and a morphism. Its hypercase
/// fails whether or not a gap marks it: it has no outcome, so no
/// verdict to mark.
///
/// A morphism's run here returns its product or an error, so it can't
/// return neither, and pick returns its product: pending.txt lists the
/// test, by the reason form.
#[test]
fn test_morphism_no_product() {
    run("TestMorphismNoProduct", || {
        let mut s = sandbox("TestMorphismNoProduct", "no-product");
        let none = s.files_of("testdata/script/none.txtar");
        let marked = s.files_of("testdata/script/marked.txtar");
        let no_product = "pick: Picks the script's view, as its pick/ tree says.\npick returned no product and no error, so the hypercase has no outcome.\nFix the morphism: it returns its product, or an error that says why the input has none. An update writes nothing for this hypercase.";
        let none_msg = format!("script/none: pick returns no product.\n{no_product}");
        let marked_msg = format!(
            "script/marked: pick returns no product, and a gap marks its hypercase.\n{no_product}"
        );
        let want = [
            none_msg.as_str(),
            marked_msg.as_str(),
            "script/none: the input stopped at pick, on walk's path, where the morphism has no product for the input: it returned no product and no error.",
            "script/none: the input stopped at pick, on unpick's path, where the morphism has no product for the input: it returned no product and no error.",
            "script/none: the input stopped at pick, on format's path, where the morphism has no product for the input: it returned no product and no error.",
        ];
        let hypercases = |s: &mut Sandbox, r: &Run| {
            s.result(r, "script/marked/pick", Status::Fail);
            s.result(r, "script/marked/walk", Status::Skip);
            s.result(r, "script/none/pick", Status::Fail);
            s.result(r, "script/none/walk", Status::Skip);
            s.result(r, "script/none/unpick", Status::Skip);
            s.result(r, "script/none/format", Status::Skip);
            s.result(r, "script/some/walk", Status::Pass);
            s.result(r, "script/some/format", Status::Pass);
        };
        let r = s.normal("picked", &[]);
        s.fails(&r, &want);
        hypercases(&mut s, &r);
        let r = s.update("picked", &[]);
        s.fails(&r, &want);
        hypercases(&mut s, &r);
        s.same_files("testdata/script/none.txtar", &none);
        s.same_files("testdata/script/marked.txtar", &marked);

        // A committed file makes the marked hypercase a known gap, and it fails the same.
        s.edit(
            "testdata/script/marked.txtar",
            "commit an outcome for the marked hypercase",
            insert("out/pick/rust/outcome", "passed\n", "out/unpick/rust/"),
        );
        let marked = s.files_of("testdata/script/marked.txtar");
        for update in [false, true] {
            let r = s.run(".", "picked", update, &[]);
            s.fails(&r, &[&marked_msg]);
            s.lacks(&r, &["marks the hypercase: \"", "out/pick/outcome is"]);
        }
        s.same_files("testdata/script/marked.txtar", &marked);
        s.done();
    });
}

/// A value morphism writes files with t.write_file, a rendering of its product
/// among them, as a suite's test does: they are its hypercase's, under
/// out/<morphism>/<lang>/, its outputs declare them, and a normal run compares
/// each with its golden, apart from the product the tests past it read.
#[test]
fn test_morphism_write_file() {
    run("TestMorphismWriteFile", || {
        let mut s = sandbox("TestMorphismWriteFile", "ladder");
        let fine = "testdata/script/fine.txtar";
        let r = s.update("ladder", &[]);
        s.passes(&r);
        s.edit(
            fine,
            "parse writes a rendering",
            insert("in/parse/write/render/trail", "parsed\n", "out/"),
        );
        let r = s.normal("ladder", &[]);
        s.fails(
            &r,
            &["out/parse/render/trail is not declared.\nDeclare it in parse's Outputs, with a description, or fix the code."],
        );
        let r = s.update("ladder-writes", &[]);
        s.passes(&r);
        s.has_sections(
            fine,
            &[
                ("out/parse/rust/render/trail", "parsed\n"),
                (
                    "out/parse/rust/inputs",
                    "render/trail\n  in/parse/write/render/trail\n",
                ),
                ("out/parse/rust/outcome", "passed\n"),
            ],
            &[],
        );
        let r = s.normal("ladder-writes", &[]);
        s.passes(&r);
        s.edit(
            fine,
            "parse writes another rendering",
            set("in/parse/write/render/trail", "reparsed\n"),
        );
        let r = s.normal("ladder-writes", &[]);
        s.fails(
            &r,
            &["out/parse/render/trail differs (-golden +got):\n- parsed\n+ reparsed"],
        );
        s.result(&r, "script/fine/parse", Status::Fail);
        s.result(&r, "script/fine/format", Status::Pass);
        s.result(&r, "script/fine/evaluate", Status::Pass);
        s.done();
    });
}

/// A morphism whose run ends through t.fatal returns no product and no
/// error, a fault of its hypercase, whose message quotes what the morphism
/// said. An update writes nothing for the hypercase, and the input stops at the
/// morphism for the hypercases past it. t.fatal ends the run whether or not the
/// code under test catches its unwind.
///
/// Go's step that calls a runtime.Goexit T didn't make has no counterpart:
/// hypercase's T models no Go testing package, so the rewrite table drops
/// it.
#[test]
fn test_morphism_fatal() {
    run("TestMorphismFatal", || {
        let mut s = sandbox("TestMorphismFatal", "ladder");
        let fine = "testdata/script/fine.txtar";
        let r = s.update("ladder", &[]);
        s.passes(&r);
        s.edit(
            fine,
            "parse ends its run through t.Fatal",
            insert("in/parse/fatal", "can't read the script\n", "out/"),
        );
        let fault = "parse ended its run through FailNow, as t.Fatal does, so it returned no product and no error. It failed:\n  can't read the script\nFix the morphism: it returns its product, or an error that says why the input has none. An update writes nothing for this hypercase.";
        let r = s.update("ladder", &[]);
        s.fails(&r, &[fault]);
        s.result(&r, "script/fine/parse", Status::Fail);
        s.has_sections(
            fine,
            &[
                ("out/parse/rust/outcome", "passed\n"),
                ("out/format/rust/outcome", "stopped parse\n"),
                ("out/resolve/rust/outcome", "stopped parse\n"),
            ],
            &[],
        );
        let r = s.normal("ladder", &[]);
        s.fails(&r, &[fault]);
        s.result(&r, "script/fine/parse", Status::Fail);
        s.edit(fine, "parse calls t.Fatal under a recover", |a| {
            drop_sections("in/parse/fatal")(a);
            insert("in/parse/recover-fatal", "can't read the script\n", "out/")(a);
        });
        let r = s.normal("ladder", &[]);
        s.fails(&r, &[fault]);
        s.result(&r, "script/fine/parse", Status::Fail);
        // FailNow with no message is one fault: the failure it records is the
        // fault's.
        s.edit(fine, "parse calls t.FailNow", |a| {
            drop_sections("in/parse/recover-fatal")(a);
            insert("in/parse/failnow", "yes\n", "out/")(a);
        });
        let r = s.normal("ladder", &[]);
        s.fails(
            &r,
            &["parse ended its run through FailNow, as t.Fatal does, so it returned no product and no error.\nFix the morphism: it returns its product, or an error that says why the input has none. An update writes nothing for this hypercase."],
        );
        s.result(&r, "script/fine/parse", Status::Fail);
        s.lacks(&r, &["parse failed too"]);
        s.done();
    });
}

/// A morphism's cleanups run when its input's run ends, once every hypercase
/// past the morphism has read its product. They come after the morphism's
/// verdict, so a failure from one panics, and says so. The panic fails the
/// input's archive, which reports it, and the other inputs run on.
///
/// Go's cleanup also logs whether the morphism's Context is canceled, in
/// its run and in the cleanup: hypercase's T has no Context, so the fixture
/// logs neither, as rules of the rewrite table say.
#[test]
fn test_morphism_cleanup() {
    run("TestMorphismCleanup", || {
        let mut s = sandbox("TestMorphismCleanup", "ladder");
        let fine = "testdata/script/fine.txtar";
        s.edit(
            fine,
            "parse registers a cleanup",
            insert("in/parse/cleanup", "yes\n", "out/"),
        );
        let r = s.update("ladder", &[]);
        s.fails(
            &r,
            &["A cleanup of the morphism parse on fine panicked: hypercase: a failure came on the T of parse on fine after its run returned. Wait for the goroutines the run starts before it returns. A morphism's cleanups run when its input's run ends, after the morphism's verdict, so they call nothing of T's that writes."],
        );
        s.result(&r, "script/fine", Status::Fail);
        s.result(&r, "script/fine/format", Status::Pass);
        s.result(&r, "script/noisy/parse", Status::Pass);
        s.contains(
            &r,
            &["calc ran on fine\nparse ran on fine\nresolve ran on fine\nevaluate's probe ran\nevaluate ran on fine\nformat's probe ran\nformat ran on fine\nparse's cleanup ran on fine\ncalc ran on loop\n"],
        );
        s.done();
    });
}

/// A base input's run ends after its archive's variants, so the cleanups of
/// its morphisms run once the variants' hypercases have run too. Not in Go's
/// tests: Go's variants are subtests of the archive's Go test, whose end
/// runs the base input's morphisms' cleanups.
#[test]
fn test_morphism_cleanup_after_variants() {
    let mut s = sandbox("TestMorphismCleanupAfterVariants", "ladder");
    let fine = "testdata/script/fine.txtar";
    s.edit(
        fine,
        "parse registers a cleanup, and a variant drops it",
        |a| {
            insert("in/parse/cleanup", "yes\n", "out/")(a);
            set(
                "variant/plain/about",
                "The parse/ tree registers no cleanup.\n",
            )(a);
            set("variant/plain/delete", "parse/cleanup\n")(a);
        },
    );
    let r = s.update("ladder", &[]);
    s.fails(
        &r,
        &["A cleanup of the morphism parse on fine panicked: hypercase: a failure came on the T of parse on fine after its run returned."],
    );
    s.result(&r, "script/fine", Status::Fail);
    s.result(&r, "script/fine/variant/plain/format", Status::Pass);
    s.contains(
        &r,
        &["format ran on fine\ncalc ran on fine\nparse ran on fine\nresolve ran on fine\nevaluate's probe ran\nevaluate ran on fine\nformat's probe ran\nformat ran on fine\nparse's cleanup ran on fine\ncalc ran on loop\n"],
    );
    s.finish();
}

/// A morphism's error is the one its run returns, and a morphism writes
/// no stdout.txt, so a morphism that calls t.write_error or t.stdout
/// misuses T, a fault of its hypercase. The update writes nothing for the hypercase,
/// and the input stops at the morphism for the hypercases past it.
#[test]
fn test_morphism_t_misuse() {
    run("TestMorphismTMisuse", || {
        let mut s = sandbox("TestMorphismTMisuse", "ladder");
        let misuses = [
            (
                "write-error",
                "-- in/parse/write-error --\nA1: unexpected \"-\"\n",
                "The morphism parse called WriteError, and a morphism's error is the one its Run returns.\nFix the morphism. An update writes nothing for this hypercase.",
            ),
            (
                "stdout",
                "-- in/parse/stdout --\nparsed\n",
                "The morphism parse called Stdout, and a morphism writes no stdout.txt.\nFix the morphism: what it writes to Stderr is its stderr.txt. An update writes nothing for this hypercase.",
            ),
        ];
        for (name, instruction, _) in misuses {
            s.write(
                &format!("testdata/script/{name}.txtar"),
                format!("A morphism that misuses T: {name}.\n{instruction}").as_bytes(),
                "a hypercase whose morphism misuses T",
            );
        }
        let want: Vec<&str> = misuses.iter().map(|m| m.2).collect();
        let check = |s: &mut Sandbox, r: &Run| {
            for (name, _, _) in misuses {
                s.result(r, &format!("script/{name}/parse"), Status::Fail);
            }
        };
        let r = s.update("ladder", &[]);
        s.fails(&r, &want);
        check(&mut s, &r);
        for (name, _, _) in misuses {
            let rel = format!("testdata/script/{name}.txtar");
            s.has_sections(&rel, &[], &["out/parse/rust/"]);
            if s.merged(&rel).section("out/parse/rust/outcome").is_some() {
                s.error(format!(
                    "the update wrote parse's outcome for {name}, whose morphism misuses T"
                ));
            }
        }
        let r = s.normal("ladder", &[]);
        s.fails(&r, &want);
        check(&mut s, &r);
        s.done();
    });
}

/// Go's morphism-no-run, bare-morphism, use-suite and own-other are
/// refusals of misuses that don't compile here, as hypercase's compile_fail
/// doctests show, and rules of the rewrite table drop their runs from the
/// transcript.
#[test]
fn test_morphism_refusals() {
    run("TestMorphismRefusals", || {
        let mut s = sandbox("TestMorphismRefusals", "ladder");
        for (reg, want) in [
            (
                "fs-product",
                "hypercase: the morphism copy is a hypercase.Morphism, and its product, hypercase_selftest::fixtures::Other, is shaped as a corpus type, whose input view is files. Declare it as a hypercase.FileMorphism, whose Run makes the product's files, or make the product a stage, a type that isn't a named fs.FS wrapper.",
            ),
            (
                "morphism-stdout",
                "hypercase: the morphism parse declares the output stdout.txt, which a morphism never writes: what it writes to t.Stderr is its stderr.txt. Remove the declaration.",
            ),
            (
                "morphism-via",
                r#"hypercase: the morphism import declares an output with the pattern "via/import/parse/*", under via/, where an inputs file names a file morphism's product. Declare the output outside via/."#,
            ),
            (
                "morphism-bad-name",
                "hypercase: the name breaks the naming rule",
            ),
            (
                "checks-dir",
                "hypercase: the corpus type hypercase_selftest::fixtures::Script declares the directory checks, a name reserved for corpus checks' findings. Name another directory.",
            ),
            (
                "hypercase-dir",
                "hypercase: the corpus type hypercase_selftest::fixtures::Script declares the directory hypercase, a name reserved for the repository's registries. Name another directory.",
            ),
            (
                "type-twice",
                "hypercase: the corpus type hypercase_selftest::fixtures::Script is registered twice. Register it once.",
            ),
            (
                "type-two-dirs",
                "hypercase: the corpus type hypercase_selftest::fixtures::Script is declared twice, with the directories script and grid. A corpus type has one directory; register one declaration.",
            ),
            (
                "dir-twice",
                "hypercase: two corpus types declare the directory script: hypercase_selftest::fixtures::Script and hypercase_selftest::fixtures::morphisms::Grid. An archive's directory gives its type; declare another directory for one of them.",
            ),
            (
                "dir-twice-calls",
                "hypercase: two corpus types declare the directory script: hypercase_selftest::fixtures::Script and hypercase_selftest::fixtures::morphisms::Grid.",
            ),
            (
                "morphism-suite-name",
                "hypercase: two tests are named parse: the morphism parse, from hypercase_selftest::fixtures::Script to hypercase_selftest::fixtures::morphisms::Parsed, and the suite parse, over hypercase_selftest::fixtures::Script. Test names are unique; rename one.",
            ),
            (
                "morphism-suite-name-calls",
                "hypercase: two tests are named parse: the suite parse, over hypercase_selftest::fixtures::Script, and the morphism parse, from hypercase_selftest::fixtures::Script to hypercase_selftest::fixtures::morphisms::Parsed. Test names are unique; rename one.",
            ),
            (
                "two-morphisms-name",
                "hypercase: two tests are named parse: the morphism parse, from hypercase_selftest::fixtures::Script to hypercase_selftest::fixtures::morphisms::Parsed, and the morphism parse, from hypercase_selftest::fixtures::morphisms::Grid to hypercase_selftest::fixtures::morphisms::Parsed. Test names are unique; rename one.",
            ),
            (
                "own-and-use",
                "hypercase: the morphism parse is given to both hypercase.Own and hypercase.Use. A package owns a morphism, or only uses it: pass it to one.",
            ),
            (
                "own-and-use-calls",
                "hypercase: the morphism parse is given to both hypercase.Own and hypercase.Use.",
            ),
        ] {
            let r = s.normal(reg, &[]);
            s.fails(&r, &[want]);
            s.no_results(&r);
        }
        // A pattern that matches stdout.txt among others, as one for the
        // morphism's renderings does, is accepted.
        let r = s.normal("morphism-txt", &[]);
        if let Some(refusal) = &r.records.refusal {
            s.error(format!(
                "morphism-txt is refused, and shouldn't be: {refusal}"
            ));
        }
        s.done();
    });
}

/// A morphism's test that no archive reaches is no failure; a suite's is.
/// A morphism's test that asks has of a flaw the package doesn't register
/// fails each hypercase it runs on, and one registered in a later register call
/// is found.
#[test]
fn test_morphism_relations() {
    run("TestMorphismRelations", || {
        let mut s = sandbox("TestMorphismRelations", "no-archive");
        let r = s.normal("morphism-only", &[]);
        s.passes(&r);
        let r = s.update("calc-only", &[]);
        s.fails(
            &r,
            &["the suite calc applies to no input: its corpus, testdata/script/, holds no archive whose hypercases run."],
        );
        s.cat("testdata/hypercase/rust/_top/registry.json");
        s.write(
            "testdata/script/fine.txtar",
            b"A script parse reads.\n",
            "an archive parse runs on",
        );
        let r = s.update("morphism-only", &[]);
        s.passes(&r);
        let r = s.normal("morphism-reads-unregistered", &[]);
        s.fails(
            &r,
            &["The test called Has with the flaw malformed, and the package registers no flaw of that name.\nRegister the flaw, or fix the test."],
        );
        s.result(&r, "script/fine/parse", Status::Fail);
        let r = s.normal("morphism-reads-later", &[]);
        s.passes(&r);
        s.done();
    });
}

#[test]
fn test_morphism_descriptions() {
    run("TestMorphismDescriptions", || {
        let mut s = sandbox("TestMorphismDescriptions", "ladder");
        let want = [
            "the corpus type hypercase_selftest::fixtures::Script, of testdata/script/, has no description.\nAdd one: it says what the type's inputs are, in prose.",
            "the morphism parse has no description.\nAdd one: it says what the morphism does, in prose.",
            "the morphism parse declares the output error.txt with no description.\nAdd one: it says what the files hold, in prose.",
        ];
        let r = s.normal("morphism-nodesc", &[]);
        s.fails(&r, &want);
        // An update fails too, and still writes the outputs.
        let r = s.update("morphism-nodesc", &[]);
        s.fails(&r, &want);
        s.has_sections(
            "testdata/script/stray.txtar",
            &[(
                "out/parse/rust/error.txt",
                "D1: not a number or a formula: \"total\"\n",
            )],
            &[],
        );
        s.done();
    });
}

/// An archive with an in/params/ tree is a problem of the archive itself.
#[test]
fn test_params_reserved() {
    run("TestParamsReserved", || {
        let mut s = sandbox("TestParamsReserved", "params");
        let r = s.normal("calc-only", &[]);
        s.fails(
            &r,
            &["testdata/script/params.txtar has problems of form, so no test runs on it, and no update writes its files:\n  in/params/x: the tree name params is reserved: a test's parameters are fixed in Go, or derived from the archive's name, and an archive carries none\nFix the archive by hand."],
        );
        s.result(&r, "script/fine/calc", Status::Pass);
        s.no_result(&r, "script/params");
        s.done();
    });
}
