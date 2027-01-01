// Ported from github.com/sdboyer/hypercase/step11_test.go (38d7609).
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

//! Step 11: inputs files, and the Inputs of output declarations.

mod common;

use std::collections::{BTreeMap, HashMap};
use std::panic::{self, AssertUnwindSafe};
use std::path::Path;
use std::sync::Arc;

use common::*;
use hypercase::archive::{self, View};
use hypercase::decl::Project;
use hypercase::internal::revmap;
use hypercase::testkit::{OBSERVE_ENV, Observed};
use hypercase_selftest::fixtures::FIXTURE_UPDATE;
use hypercase_selftest::fixtures::inputs::{
    ViewRecord, digest_of, project_no_positions, recording_views, view_digest,
};
use hypercase_selftest::sandbox::{HOOKS_ENV, drop_sections, insert, set};
use jenny::fs::Fs;
use jenny::quote::quote;

/// Registration refuses what an output declaration's Inputs states that
/// no declaration may, naming the declaration and what to state:
/// FromPositions on a pattern that isn't error.txt, or on a product file;
/// an InputsFunc on error.txt, or on a pattern that matches it; and a
/// value of the constants' kind that is none of them. Each holds for a
/// suite's declarations and a morphism's, owned or used.
///
/// Go's inputs-other and inputs-product-other state an Inputs that is none
/// of the three, which no value of Inputs is here, as a compile_fail
/// doctest of hypercase's shapes shows, and rules of the rewrite table drop
/// their runs from the transcript.
#[test]
fn test_inputs_refusals() {
    let mut s = sandbox("TestInputsRefusals", "chain");
    for (reg, want) in [
        (
            "inputs-positions-values",
            "hypercase: the suite echo declares the output \"values.txt\" with Inputs: decl.FromPositions, which only a declaration whose pattern is error.txt states: Positions finds where an error points, and only error.txt holds one. Give it a decl.InputsFunc or decl.AllInputs.",
        ),
        (
            "inputs-func-error",
            "hypercase: the suite echo declares the output error.txt with a decl.InputsFunc. Its ranges come from where the error points, through the project's Positions, or from the whole input view: state decl.FromPositions or decl.AllInputs.",
        ),
        (
            "inputs-func-star",
            "hypercase: the suite echo declares the output \"*.txt\" with a decl.InputsFunc, and the pattern matches error.txt, whose ranges come from the project's Positions or the whole input view, never from a function. State decl.AllInputs, or change the pattern so it doesn't match error.txt and declare error.txt on its own, with decl.FromPositions or decl.AllInputs.",
        ),
        (
            "inputs-morphism-positions",
            "hypercase: the morphism parse declares the output \"stderr.txt\" with Inputs: decl.FromPositions, which only a declaration whose pattern is error.txt states: Positions finds where an error points, and only error.txt holds one. Give it a decl.InputsFunc or decl.AllInputs.",
        ),
        (
            "inputs-morphism-func",
            "hypercase: the morphism parse declares the output \"*.txt\" with a decl.InputsFunc, and the pattern matches error.txt, whose ranges come from the project's Positions or the whole input view, never from a function.",
        ),
        (
            "inputs-product-positions",
            "hypercase: the morphism import declares the product file \"parse/*\" with Inputs: decl.FromPositions, and Positions finds where an error points, which a product file never holds. Give it a decl.InputsFunc or decl.AllInputs.",
        ),
    ] {
        let r = s.normal(reg, &[]);
        s.fails(&r, &[want]);
        s.no_results(&r);
    }
    s.done();
}

// TestInputsRequired: a run fails on each output declaration that states
// nothing in Inputs, naming it and what it may state, beside the check of
// descriptions: a suite's, a morphism's, owned or used, and a product
// file's, owned or used; and, at once, on the declarations that state
// FromPositions in a project with no Positions. The hypercases still run: the
// update still writes their outputs. A hypercase with a file of such a
// declaration, a product file among them, gets no inputs file, and every
// other hypercase gets its own. The update leaves an inputs file such a hypercase has
// as it is, as it leaves any output it doesn't write, while it rewrites the
// hypercase's other files.

const TWICE: &str = "testdata/script/twice.txtar";

/// Go: TestInputsRequired, its subtest suite.
#[test]
fn test_inputs_required_suite() {
    let mut s = sandbox("TestInputsRequired/suite", "basic");
    let want = [
        "the suite echo declares the output values.txt with no Inputs.\nState where its files come from: a decl.InputsFunc, which maps each file to the lines of the input view it comes from, or decl.AllInputs.",
        "the suite echo declares the output error.txt with no Inputs.\nState where its files come from: decl.FromPositions, which takes its ranges from where the error points, through the project's Positions, or decl.AllInputs.",
        "the suite echo declares the output e* with no Inputs, and the pattern matches error.txt.\nState decl.AllInputs, or change the pattern so it doesn't match error.txt and declare error.txt on its own, with decl.FromPositions or decl.AllInputs, and the rest with a decl.InputsFunc or decl.AllInputs.",
    ];
    s.edit(
        TWICE,
        "echo's outputs, for the update to write",
        drop_sections("out/echo/rust/"),
    );
    let r = s.update("inputs-none-suite", &[]);
    s.fails(&r, &want);
    s.has_sections(
        TWICE,
        &[
            ("out/echo/rust/outcome", "passed\n"),
            ("out/echo/rust/values.txt", "A1 6\nB1 3\n"),
        ],
        &["out/echo/rust/inputs"],
    );
    let r = s.normal("inputs-none-suite", &[]);
    s.fails(&r, &want);
    s.done();
}

/// Go: TestInputsRequired, its subtest kept.
#[test]
fn test_inputs_required_kept() {
    run("TestInputsRequired/kept", || {
        let mut s = sandbox("TestInputsRequired/kept", "basic");
        let want = "the suite echo declares the output values.txt with no Inputs.";
        s.edit(
            TWICE,
            "echo's values.txt, for the update to write, beside the inputs file of an older map",
            |a| {
                drop_sections("out/echo/rust/values.txt")(a);
                set(
                    "out/echo/rust/inputs",
                    "values.txt\n  in/do/out/values.txt:1-1\n",
                )(a);
            },
        );
        let r = s.update("inputs-none-suite", &[]);
        s.fails(&r, &[want]);
        s.has_sections(
            TWICE,
            &[
                ("out/echo/rust/values.txt", "A1 6\nB1 3\n"),
                (
                    "out/echo/rust/inputs",
                    "values.txt\n  in/do/out/values.txt:1-1\n",
                ),
            ],
            &[],
        );
        let r = s.normal("inputs-none-suite", &[]);
        s.fails(&r, &[want]);
        s.done();
    });
}

/// Go: TestInputsRequired, its subtest morphism.
#[test]
fn test_inputs_required_morphism() {
    run("TestInputsRequired/morphism", || {
        let mut s = sandbox("TestInputsRequired/morphism", "shared-ladder");
        let want = [
            "the morphism parse declares the output error.txt with no Inputs.\nState where its files come from: decl.FromPositions, which takes its ranges from where the error points, through the project's Positions, or decl.AllInputs.",
            "the morphism parse declares the output stderr.txt with no Inputs.\nState where its files come from: a decl.InputsFunc, which maps each file to the lines of the input view it comes from, or decl.AllInputs.",
        ];
        let (x, noisy) = ("testdata/script/x.txtar", "testdata/script/noisy.txtar");
        s.write(
            noisy,
            b"parse writes to stderr.\n-- in/parse/stderr --\nparse: a warning\n-- in/evaluate/out/values.txt --\nevaluate 2\n-- in/outline/out/values.txt --\noutline 2\n",
            "an input whose parse hypercase has a file of a declaration that states nothing",
        );
        let r = s.update("inputs-none-morphism-a", &[]);
        s.fails(&r, &want);
        s.has_sections(
            noisy,
            &[
                ("out/parse/rust/stderr.txt", "parse: a warning\n"),
                ("out/evaluate/rust/values.txt", "evaluate 2\n"),
                ("out/evaluate/rust/inputs", "values.txt\n"),
            ],
            &["out/parse/rust/inputs"],
        );
        s.has_sections(
            x,
            &[
                ("out/parse/rust/inputs", ""),
                ("out/evaluate/rust/values.txt", "evaluate 1\n"),
                ("out/evaluate/rust/inputs", "values.txt\n"),
            ],
            &[],
        );
        let r = s.run("b", "inputs-none-morphism-b", true, &[]);
        s.fails(&r, &want);
        s.has_sections(
            x,
            &[
                ("out/outline/rust/values.txt", "outline 1\n"),
                ("out/outline/rust/inputs", "values.txt\n"),
            ],
            &[],
        );
        let r = s.normal("inputs-none-morphism-a", &[]);
        s.fails(&r, &want);
        let r = s.run("b", "inputs-none-morphism-b", false, &[]);
        s.fails(&r, &want);
        s.done();
    });
}

/// Go: TestInputsRequired, its subtest product.
#[test]
fn test_inputs_required_product() {
    run("TestInputsRequired/product", || {
        let mut s = sandbox("TestInputsRequired/product", "chain-shared");
        let want = [
            "the morphism import declares the product file parse/* with no Inputs.\nState where its files come from: a decl.InputsFunc, which maps each file to the lines of the morphism's input view it comes from, or decl.AllInputs.",
        ];
        let prices = "testdata/export/prices.txtar";
        let r = s.update("inputs-none-product-a", &[]);
        s.fails(&r, &want);
        s.has_sections(
            prices,
            &[
                ("via/import/rust/quote/A1", "3\n"),
                ("out/parse/rust/inputs", ""),
            ],
            &["out/import/rust/inputs"],
        );
        let r = s.run("b", "inputs-none-product-b", true, &[]);
        s.fails(&r, &want);
        s.has_sections(
            prices,
            &[
                ("out/list/rust/files.txt", "3 files\n"),
                (
                    "out/list/rust/inputs",
                    "files.txt\n  via/import/evaluate/out/values.txt\n  via/import/quote/A1\n",
                ),
            ],
            &[],
        );
        let r = s.normal("inputs-none-product-a", &[]);
        s.fails(&r, &want);
        let r = s.run("b", "inputs-none-product-b", false, &[]);
        s.fails(&r, &want);
        s.done();
    });
}

/// Go: TestInputsRequired, its subtest no-positions.
#[test]
fn test_inputs_required_no_positions() {
    run("TestInputsRequired/no-positions", || {
        let mut s = sandbox("TestInputsRequired/no-positions", "ladder");
        let want = "the project has no Positions, and the suite calc's error.txt, the suite evaluate's error.txt, the suite format's error.txt, the morphism parse's error.txt and the morphism resolve's error.txt state decl.FromPositions, which takes error.txt's ranges from it.\nGive the decl.Project its Positions, which finds where an error points, or state decl.AllInputs in place of decl.FromPositions.";
        let (fine, both) = ("testdata/script/fine.txtar", "testdata/script/both.txtar");
        let r = s.update("inputs-no-positions", &[]);
        s.fails(&r, &[want]);
        s.has_sections(
            fine,
            &[
                ("out/calc/rust/values.txt", "calc 1\n"),
                ("out/calc/rust/inputs", "values.txt\n"),
            ],
            &[],
        );
        s.has_sections(
            both,
            &[("out/parse/rust/error.txt", "D1: not a number\n")],
            &["out/parse/rust/inputs"],
        );
        let r = s.normal("inputs-no-positions", &[]);
        s.fails(&r, &[want]);
        s.done();
    });
}

// TestInputsFaults: a range that names no lines of the view the hypercase ran
// on, an Inputs that fails or panics, and a Positions that panics or gives
// such a range, each fail the hypercase in a note that names the file, what gave
// its ranges, and the range, and says to fix it. An update writes nothing
// for the hypercase, and writes the others. Each holds for a suite's output, a
// value morphism's error.txt and a file morphism's product file.

/// Go: TestInputsFaults, its subtest suite.
#[test]
fn test_inputs_faults_suite() {
    run("TestInputsFaults/suite", || {
        let mut s = sandbox("TestInputsFaults/suite", "basic");
        s.edit(
            TWICE,
            "echo's outputs, for the update to write",
            drop_sections("out/echo/rust/"),
        );
        let faults = [
            (
                "range",
                "A range past its file's last line, after one that holds.\n-- in/do/out/values.txt --\nA1 6\n-- in/do/ranges/values.txt --\n1 1 do/out/values.txt\n1 2 do/out/values.txt\n",
                "The Inputs of echo's output values.txt gave out/echo/values.txt the range decl.Range{Path: \"do/out/values.txt\", Start: 1, End: 2}, and its End, 2, is past the last line of do/out/values.txt, which has 1 line.\n    Fix values.txt's Inputs. An update writes nothing for this hypercase.",
            ),
            (
                "failing",
                "An Inputs that fails.\n-- in/do/out/values.txt --\nA1 6\n-- in/do/ranges/values.txt --\nerror the map is lost\n",
                "The Inputs of echo's output values.txt failed on out/echo/values.txt: the map is lost\n    Fix values.txt's Inputs. An update writes nothing for this hypercase.",
            ),
            (
                "panicking",
                "An Inputs that panics.\n-- in/do/out/a.txt --\na\n-- in/do/ranges/a.txt --\npanic the map panicked\n",
                "The Inputs of echo's output ?.txt panicked on out/echo/a.txt: the map panicked\n    Fix ?.txt's Inputs. An update writes nothing for this hypercase.",
            ),
            (
                "finder",
                "A Positions that panics.\n-- in/do/error --\nA1 -> A1: cycle\nat panic the finder panicked\n-- flaws --\ncircular\n",
                "The project's Positions panicked on echo's error: the finder panicked\n    Fix Positions. An update writes nothing for this hypercase.",
            ),
            (
                "pointing",
                "A Positions that gives a range past its file's last line.\n-- in/do/error --\nA1 -> A1: cycle\nat 1 3 do/error\n-- flaws --\ncircular\n",
                "The project's Positions, on echo's error, gave out/echo/error.txt the range decl.Range{Path: \"do/error\", Start: 1, End: 3}, and its End, 3, is past the last line of do/error, which has 2 lines.\n    Fix Positions. An update writes nothing for this hypercase.",
            ),
        ];
        let mut want = Vec::new();
        for (name, archive, w) in faults {
            s.write(
                &format!("testdata/script/{name}.txtar"),
                archive.as_bytes(),
                "an input whose echo hypercase has a fault in its inputs",
            );
            want.push(w);
        }
        let r = s.update("judged", &[]);
        s.fails(&r, &want);
        for (name, archive, _) in faults {
            s.same(&format!("testdata/script/{name}.txtar"), archive.as_bytes());
        }
        s.has_sections(
            TWICE,
            &[
                ("out/echo/rust/outcome", "passed\n"),
                (
                    "out/echo/rust/inputs",
                    "values.txt\n  in/do/out/values.txt\n",
                ),
            ],
            &[],
        );
        let r = s.normal("judged", &[]);
        s.fails(&r, &want);
        s.done();
    });
}

/// Go: TestInputsFaults, its subtest morphism.
#[test]
fn test_inputs_faults_morphism() {
    run("TestInputsFaults/morphism", || {
        let mut s = sandbox("TestInputsFaults/morphism", "ladder");
        let finder = "testdata/script/finder.txtar";
        s.write(
            finder,
            b"A Positions that panics on parse's error.\n-- in/calc/error --\nD1: not a number\n-- in/parse/error --\nD1: not a number\nat panic the finder panicked\n-- flaws --\nmalformed\n",
            "an input whose parse hypercase's Positions panics",
        );
        let want = "The project's Positions panicked on parse's error: the finder panicked\n    Fix Positions. An update writes nothing for this hypercase.";
        let r = s.update("ladder", &[]);
        s.fails(&r, &[want]);
        s.has_sections(
            finder,
            &[
                ("out/calc/rust/outcome", "passed\nreads malformed\n"),
                ("out/resolve/rust/outcome", "stopped parse\n"),
            ],
            &[],
        );
        if holds(&s.read(finder), "-- out/parse/") {
            s.error("the update wrote parse's hypercase, whose Positions panicked");
        }
        let r = s.normal("ladder", &[]);
        s.fails(&r, &[want]);
        s.done();
    });
}

/// Go: TestInputsFaults, its subtest product.
#[test]
fn test_inputs_faults_product() {
    run("TestInputsFaults/product", || {
        let mut s = sandbox("TestInputsFaults/product", "chain");
        let r = s.update("chain", &[]);
        s.passes(&r);
        let prices = "testdata/export/prices.txtar";
        s.edit(
            prices,
            "import's map of quote/A1 gives a range past its last line",
            insert(
                "in/import/ranges/quote/A1",
                "1 5 import/out/quote/A1\n",
                "in/import/out/quote/",
            ),
        );
        let before = s.read(prices);
        let want = "The Inputs of import's product file quote/* gave via/import/quote/A1 the range decl.Range{Path: \"import/out/quote/A1\", Start: 1, End: 5}, and its End, 5, is past the last line of import/out/quote/A1, which has 1 line.\n    Fix quote/*'s Inputs. An update writes nothing for this hypercase.";
        let r = s.update("chain", &[]);
        s.fails(&r, &[want]);
        s.same(prices, &before);
        let r = s.normal("chain", &[]);
        s.fails(&r, &[want]);
        s.done();
    });
}

/// A known gap that ran and lacks its inputs file, as a hypercase a gap
/// marked before inputs files were written does, fails each normal run,
/// which says to run the update; when the hypercase's other files match the
/// run, the update adds it, as the run made it, and changes nothing else.
/// A hypercase that lacks the outcome too gains both in one update. A known gap
/// whose inputs file differs from the run's, as one does when an edit moves
/// the lines it maps, fails as a known gap whose files differ does, and
/// gains nothing, until a person deletes its files.
#[test]
fn test_known_gap_inputs() {
    run("TestKnownGapInputs", || {
        let mut s = sandbox("TestKnownGapInputs", "gaps");
        let r#loop = "testdata/script/missed-loop.txtar";
        let head = "script/missed-loop: A1 and B1 refer to each other, and the code wrongly evaluates the sheet with no error.\n    echo: Does what the input's do/ tree says.\n    gaps, line 1, marks the hypercase: \"echo/rust A cycle is an error. Waits on sheets#4.\"\n    ";
        let before = s.read(r#loop);

        s.edit(
            r#loop,
            "drop the known gap's inputs, as before inputs files were written",
            drop_sections("out/echo/rust/inputs"),
        );
        let r = s.normal("judged", &[]);
        s.fails(
            &r,
            &[&format!("{head}Its committed files match the run, and it has no out/echo/inputs, which every hypercase that ran has.\n    Run FIXTURE_UPDATE_GOLDEN=1 cargo test --workspace to add it. The update adds the inputs file and changes nothing else.")],
        );
        let r = s.update("judged", &[]);
        s.passes(&r);
        s.same(r#loop, &before);

        s.edit(
            r#loop,
            "drop the known gap's outcome and inputs, as before outcomes were written",
            |a| {
                drop_sections("out/echo/rust/inputs")(a);
                drop_sections("out/echo/rust/outcome")(a);
            },
        );
        let r = s.normal("judged", &[]);
        s.fails(
            &r,
            &[&format!("{head}Its committed files match the run, and it has no out/echo/outcome or out/echo/inputs, which every hypercase that ran has.\n    Run FIXTURE_UPDATE_GOLDEN=1 cargo test --workspace to add them. The update adds the outcome and the inputs file and changes nothing else.")],
        );
        let r = s.update("judged", &[]);
        s.passes(&r);
        s.same(r#loop, &before);

        s.edit(
            r#loop,
            "the code now maps values.txt to its first line alone",
            insert(
                "in/do/ranges/values.txt",
                "1 1 do/out/values.txt\n",
                "flaws",
            ),
        );
        let edited = s.read(r#loop);
        let want = format!(
            "{head}Its committed files record today's behavior, and the run now produces different ones:\n    out/echo/inputs differs (-committed +got):\n      values.txt\n    -   in/do/out/values.txt\n    +   in/do/out/values.txt:1-1\n    If the gap is closed, remove the line. If the wrong behavior changed shape, delete the hypercase's files."
        );
        let r = s.normal("judged", &[]);
        s.fails(&r, &[&want]);
        let r = s.update("judged", &[]);
        s.fails(&r, &[&want]);
        s.same(r#loop, &edited);
        s.edit(
            r#loop,
            "delete the known gap's files",
            drop_sections("out/echo/rust/"),
        );
        let r = s.update("judged", &[]);
        s.passes(&r);
        s.has_sections(
            r#loop,
            &[
                (
                    "out/echo/rust/inputs",
                    "values.txt\n  in/do/out/values.txt:1-1\n",
                ),
                ("out/echo/rust/outcome", "failed\nreads circular\n"),
            ],
            &[],
        );
        s.done();
    });
}

/// Each package's update writes the inputs files of its own tests' hypercases
/// in an archive both run over, and leaves the other's; each normal run
/// fails on its own hypercases' missing inputs alone.
#[test]
fn test_inputs_two_packages() {
    run("TestInputsTwoPackages", || {
        let mut s = sandbox("TestInputsTwoPackages", "shared");
        let before = s.read(TWICE);
        s.edit(TWICE, "drop both hypercases' inputs", |a| {
            drop_sections("out/echo/rust/inputs")(a);
            drop_sections("out/shout/rust/inputs")(a);
        });
        let r = s.normal("pkg-a", &[]);
        s.fails(&r, &["out/echo/inputs has no golden."]);
        s.lacks(&r, &["out/shout/rust/inputs"]);
        let r = s.run("b", "pkg-b", false, &[]);
        s.fails(&r, &["out/shout/inputs has no golden."]);
        s.lacks(&r, &["out/echo/rust/inputs"]);
        let r = s.update("pkg-a", &[]);
        s.passes(&r);
        s.has_sections(
            TWICE,
            &[(
                "out/echo/rust/inputs",
                "values.txt\n  in/do/out/values.txt\n",
            )],
            &["out/shout/rust/inputs"],
        );
        let r = s.run("b", "pkg-b", true, &[]);
        s.passes(&r);
        s.same(TWICE, &before);
        let r = s.normal("pkg-a", &[]);
        s.passes(&r);
        let r = s.run("b", "pkg-b", false, &[]);
        s.passes(&r);
        s.done();
    });
}

/// One output declaration, of a morphism and of a suite, maps each one's
/// files against the view its own hypercase ran on: the base's in/, and a
/// variant's own in/ where it replaces the file.
#[test]
fn test_inputs_shared() {
    run("TestInputsShared", || {
        let mut s = sandbox("TestInputsShared", "ladder");
        for a in ["both", "fine", "loop", "noisy", "stray"] {
            s.remove(&format!("testdata/script/{a}.txtar"), "");
        }
        let shared = "testdata/script/shared.txtar";
        s.write(
            shared,
            b"parse and chatty each write parse/stderr to stderr.\n-- in/parse/stderr --\nparse: a warning\n-- variant/quiet/about --\nAnother warning.\n-- variant/quiet/in/parse/stderr --\nparse: another warning\n",
            "an input whose parse/ tree writes to stderr, and a variant with another warning",
        );
        let r = s.update("inputs-shared", &[]);
        s.passes(&r);
        s.has_sections(
            shared,
            &[
                ("out/parse/rust/inputs", "stderr.txt\n  in/parse/stderr\n"),
                ("out/chatty/rust/inputs", "stderr.txt\n  in/parse/stderr\n"),
                (
                    "variant/quiet/out/parse/rust/inputs",
                    "stderr.txt\n  variant/quiet/in/parse/stderr\n",
                ),
                (
                    "variant/quiet/out/chatty/rust/inputs",
                    "stderr.txt\n  variant/quiet/in/parse/stderr\n",
                ),
            ],
            &[],
        );
        let r = s.normal("inputs-shared", &[]);
        s.passes(&r);
        s.done();
    });
}

/// A package that uses a file morphism holds the hypercases past it back on
/// what keeps the update from writing the morphism's hypercase under any
/// Project, and its own Positions is no part of that. Here Positions panics
/// on import's error in both packages: the owner's update writes nothing
/// for import's hypercase, whose committed outcome stays accepted, and b's
/// writes its hypercases past import as stopped at it, as it does when the
/// owner's renderer panics.
#[test]
fn test_inputs_positions_of_another_package() {
    run("TestInputsPositionsOfAnotherPackage", || {
        let mut s = sandbox("TestInputsPositionsOfAnotherPackage", "chain-shared");
        let prices = "testdata/export/prices.txtar";
        for r in s.parallel(&[
            ChildRun {
                pkg: "",
                registration: "chain-a",
                update: true,
            },
            ChildRun {
                pkg: "b",
                registration: "chain-b",
                update: true,
            },
        ]) {
            s.passes(&r);
        }
        s.edit(
            prices,
            "import now rejects prices, with an error whose positions panic",
            |a| {
                insert("flaws", "unterminated\n", "in/")(a);
                insert(
                    "in/import/error",
                    "line 1: unclosed quote\nat panic the finder panicked\n",
                    "in/import/out/",
                )(a);
            },
        );
        let r = s.update("chain-a", &[]);
        s.fails(
            &r,
            &["The project's Positions panicked on import's error: the finder panicked\n    Fix Positions. An update writes nothing for this hypercase."],
        );
        let r = s.run("b", "chain-b", true, &[]);
        s.fails(
            &r,
            &["out/list/files.txt is recorded, and the input stopped at import, on list's path, where the morphism has no product for it."],
        );
        s.has_sections(
            prices,
            &[
                ("out/import/rust/outcome", "passed\n"),
                ("out/evaluate/rust/outcome", "stopped import\n"),
                ("out/list/rust/outcome", "stopped import\n"),
            ],
            &[],
        );
        s.done();
    });
}

/// Positions receives the hypercase's input view, and can read it to turn where
/// an error points into a path in the view. Here the error names its file
/// by an absolute path, under the root that the view's file loader/root
/// names, and a variant that moves the root overlays a root of its own,
/// which its hypercase's Positions reads.
#[test]
fn test_inputs_positions_read_the_view() {
    run("TestInputsPositionsReadTheView", || {
        let mut s = sandbox("TestInputsPositionsReadTheView", "basic");
        let rooted = "testdata/script/rooted.txtar";
        s.write(
            rooted,
            b"The error names its file by an absolute path, under the root the view names.\n-- in/do/error --\nA1 -> A1: cycle\nat 2 2 /sheets@v1/do/error\n-- in/loader/root --\n/sheets@v1\n-- flaws --\ncircular\n-- variant/moved/about --\nThe root moves, and the error names its file under the new one.\n-- variant/moved/flaws --\ncircular\n-- variant/moved/in/do/error --\nA1 -> A1: cycle\nat 1 2 /sheets@v2/do/error\n-- variant/moved/in/loader/root --\n/sheets@v2\n",
            "a hypercase whose error names its file under the root its view names",
        );
        let r = s.update("judged", &[]);
        s.passes(&r);
        s.has_sections(
            rooted,
            &[
                ("out/echo/rust/inputs", "error.txt\n  in/do/error:2-2\n"),
                (
                    "variant/moved/out/echo/rust/inputs",
                    "error.txt\n  variant/moved/in/do/error:1-2\n",
                ),
            ],
            &[],
        );
        let r = s.normal("judged", &[]);
        s.passes(&r);
        s.done();
    });
}

/// Positions receives the hypercase's input view, the one RenderError receives,
/// at every hypercase of the chain, variant and perturbation fixtures. It runs each
/// under recording_views, in an update and then a normal run, and requires
/// the calls of Positions and the hypercases whose error.txt takes its ranges
/// from Positions to match one to one: each hypercase has a call whose error,
/// rendered on the view the call received, is the hypercase's error.txt, and
/// whose view is the hypercase's input view, as its Observed records them. It
/// doesn't check RenderError's view: TestChainRenderError finds RenderError
/// alone receiving another view past a file morphism, and at a variant's or a
/// perturbation's hypercases no test does (#77). Among the hypercases it checks are a
/// base's, a hand-written variant's, a perturbation's variant's, one past a
/// file morphism, and a file morphism's own.
///
/// Go's subtests fixtures/<fixture> run here one after another, and have
/// no transcript, as Go's, whose runs record nothing, have none.
#[test]
fn test_inputs_positions_view() {
    run("TestInputsPositionsView", || {
        let mut checked: BTreeMap<&str, bool> = BTreeMap::new();
        let mut errors = Vec::new();
        for fixture in ["chain", "variants", "perturbations"] {
            let s = sandbox(
                &format!("TestInputsPositionsView/fixtures/{fixture}"),
                fixture,
            );
            let dir = s.temp_dir();
            for run in ["update", "normal"] {
                let hooks = dir.join(format!("{run}-hooks.jsonl"));
                let observed = dir.join(format!("{run}-observed.jsonl"));
                let mut env = vec![
                    format!("{HOOKS_ENV}={}", hooks.display()),
                    format!("{OBSERVE_ENV}={}", observed.display()),
                ];
                if run == "update" {
                    env.push(format!("{FIXTURE_UPDATE}=1"));
                }
                let env: Vec<&str> = env.iter().map(String::as_str).collect();
                let r = s.exec("", fixture, &env, &[]);
                assert!(
                    r.ok(),
                    "{fixture}: the {run} run failed:\n{}{}",
                    r.text(),
                    r.output
                );
                let hypercases: Vec<Observed> = read_observed(&observed)
                    .into_iter()
                    .filter(|o| o.record == "hypercase" && positioned(o))
                    .collect();
                let (uncalled, unclaimed) = unmatched(&read_view_records(&hooks), &hypercases);
                for o in uncalled {
                    errors.push(format!(
                        "{fixture}: in the {run} run, {}: no call of Positions received the hypercase's error.txt and input view",
                        hypercase_name(&o)
                    ));
                }
                for rec in unclaimed {
                    errors.push(format!(
                        "{fixture}: the {run} run called Positions on the error {}, on the view {}, which no hypercase checked has with that error.txt",
                        quote(&rec.error),
                        rec.positions.chars().take(12).collect::<String>()
                    ));
                }
                for o in &hypercases {
                    for k in view_kinds(o) {
                        checked.insert(k, true);
                    }
                }
            }
            s.finish();
        }
        for k in [
            "a base's",
            "a hand-written variant's",
            "a perturbation's variant's",
            "one past a file morphism",
            "a file morphism's own",
        ] {
            if !checked.get(k).copied().unwrap_or(false) {
                errors.push(format!("no hypercase checked is {k}"));
            }
        }
        assert!(errors.is_empty(), "{}", errors.join("\n"));
    });
}

/// Matches the calls of Positions the records give to the hypercases, each to
/// one with its rendered error.txt and its input view's digest. It gives
/// the hypercases left with no call of their own, in order of package, input,
/// prefix and test, the order the hypercases take the calls in; and the
/// records of the calls no hypercase takes, in order of what they rendered, then
/// of their view. Go: unmatched.
fn unmatched(records: &[ViewRecord], hypercases: &[Observed]) -> (Vec<Observed>, Vec<ViewRecord>) {
    let mut calls: HashMap<(String, String), usize> = HashMap::new();
    for rec in records {
        *calls
            .entry((rec.rendered.clone(), rec.positions.clone()))
            .or_default() += 1;
    }
    let mut hypercases = hypercases.to_vec();
    hypercases.sort_by(|a, b| {
        (&a.pkg, &a.input, &a.prefix, &a.test).cmp(&(&b.pkg, &b.input, &b.prefix, &b.test))
    });
    let mut uncalled = Vec::new();
    for o in hypercases {
        let c = (
            o.files.get("error.txt").cloned().unwrap_or_default(),
            view_digest(&o.view),
        );
        match calls.get_mut(&c) {
            Some(n) if *n > 0 => *n -= 1,
            _ => uncalled.push(o),
        }
    }
    let mut records = records.to_vec();
    records.sort_by(|a, b| (&a.rendered, &a.positions).cmp(&(&b.rendered, &b.positions)));
    let mut unclaimed = Vec::new();
    for rec in records {
        let c = (rec.rendered.clone(), rec.positions.clone());
        if let Some(n) = calls.get_mut(&c)
            && *n > 0
        {
            unclaimed.push(rec);
            *n -= 1;
        }
    }
    (uncalled, unclaimed)
}

/// A hypercase, by its Observed, in a message. Go: hypercaseName.
fn hypercase_name(o: &Observed) -> String {
    format!(
        "{} {}{}, in the package {}",
        o.input, o.prefix, o.test, o.pkg
    )
}

/// Of two hypercases with one error.txt on one view, and one call of Positions
/// on them, the second, in order of input, takes no call; and a call on
/// another view is taken by no hypercase.
#[test]
fn test_unmatched() {
    let files = |pairs: &[(&str, &str)]| -> BTreeMap<String, String> {
        pairs
            .iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect()
    };
    let view = files(&[("do/error", "boom\n")]);
    let other = files(&[("do/error", "boom\n"), ("do/x", "x\n")]);
    let hc = |c: &str| Observed {
        pkg: ".".to_owned(),
        input: c.to_owned(),
        test: "echo".to_owned(),
        files: files(&[("error.txt", "boom\n")]),
        view: view.clone(),
        ..Observed::default()
    };
    let records = [
        ViewRecord {
            error: "boom".to_owned(),
            rendered: "boom\n".to_owned(),
            positions: view_digest(&view),
        },
        ViewRecord {
            error: "boom".to_owned(),
            rendered: "boom\n".to_owned(),
            positions: view_digest(&other),
        },
    ];
    let (uncalled, unclaimed) = unmatched(&records, &[hc("script/b"), hc("script/a")]);
    assert!(
        uncalled.len() == 1 && uncalled[0].input == "script/b",
        "the hypercases with no call are {:?}, want script/b's alone",
        uncalled.iter().map(hypercase_name).collect::<Vec<_>>()
    );
    assert_eq!(unclaimed, records[1..2], "the calls no hypercase takes");
}

/// recording_views records each call of Positions with the error, the
/// error rendered on the view the call received, by the project's
/// RenderError or, where the project has none, as the framework renders it,
/// and a digest of that view; and it refuses a project with no Positions.
#[test]
fn test_recording_views() {
    let s = sandbox("TestRecordingViews", "");
    let dir = s.temp_dir();
    let view = View::new(BTreeMap::from([("do/a".to_owned(), b"a\n".to_vec())]));
    type Render = Option<hypercase::decl::RenderErrorFn>;
    let project_render: Render = Some(Arc::new(|input: &View, err| {
        let data = input.read_file("do/a").unwrap_or_default();
        format!("{err} on {}", String::from_utf8_lossy(&data)).into_bytes()
    }));
    for (name, render, want) in [
        ("framework", None, "boom\n"),
        ("project", project_render, "boom on a\n"),
    ] {
        let path = dir.join(format!("{name}.jsonl"));
        let p = Project {
            positions: Some(Arc::new(|_: &View, _| Vec::new())),
            render_error: render,
            ..project_no_positions()
        };
        let p = recording_views(p, path.to_str().expect("a UTF-8 path"));
        let err: hypercase::Error = "boom".into();
        let positions = p.positions.expect("recording_views supplies positions");
        positions(&view, &*err);
        let (got, want) = (
            read_view_records(&path),
            vec![ViewRecord {
                error: "boom".to_owned(),
                rendered: want.to_owned(),
                positions: digest_of(&view),
            }],
        );
        assert_eq!(
            got, want,
            "with the {name}'s rendering, recording_views recorded"
        );
    }

    let none = dir.join("none.jsonl");
    let refused = panic::catch_unwind(AssertUnwindSafe(|| {
        recording_views(project_no_positions(), none.to_str().expect("a UTF-8 path"))
    }));
    assert!(
        refused.is_err(),
        "recording_views took a project with no Positions"
    );
    s.finish();
}

/// Whether a hypercase's Observed records a call of Positions: the hypercase has an
/// error.txt, which no panic gave it, and an inputs file, which doesn't map
/// error.txt to all inputs. Go: positioned.
fn positioned(o: &Observed) -> bool {
    let Some(inputs) = o.files.get("inputs") else {
        return false;
    };
    if !o.files.contains_key("error.txt")
        || o.files.get("outcome").map(String::as_str) == Some(&format!("{}\n", archive::PANICKED))
    {
        return false;
    }
    let files = revmap::parse(inputs.as_bytes())
        .unwrap_or_else(|e| panic!("{} {}{}: its inputs file: {e}", o.input, o.prefix, o.test));
    files
        .iter()
        .find(|f| f.path == b"error.txt")
        .is_some_and(|f| !f.all)
}

/// The kinds of input view a hypercase's Observed records, as
/// TestInputsPositionsView requires some hypercase of each. Go: viewKinds.
fn view_kinds(o: &Observed) -> Vec<&'static str> {
    let mut kinds = Vec::new();
    if o.prefix.starts_with("variant/") {
        kinds.push("a hand-written variant's");
    } else if o.prefix.starts_with("perturbation/") {
        kinds.push("a perturbation's variant's");
    } else if o.path.is_empty() && !o.via {
        kinds.push("a base's");
    }
    if !o.path.is_empty() {
        kinds.push("one past a file morphism");
    }
    if o.via {
        kinds.push("a file morphism's own");
    }
    kinds
}

/// What recording_views wrote to the file at `path`. Go: readViewRecords.
fn read_view_records(path: &Path) -> Vec<ViewRecord> {
    let data = match std::fs::read(path) {
        Ok(data) => data,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Vec::new(),
        Err(e) => panic!("{}: {e}", path.display()),
    };
    data.split_inclusive(|b| *b == b'\n')
        .map(|line| ViewRecord::parse(line).unwrap_or_else(|e| panic!("{e}")))
        .collect()
}

/// What a run wrote to the file OBSERVE_ENV names, a record a line. Go:
/// closings_test.go's readObserved, whose bufio.Scanner splits the lines.
fn read_observed(path: &Path) -> Vec<Observed> {
    let data = match std::fs::read(path) {
        Ok(data) => data,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Vec::new(),
        Err(e) => panic!("{}: {e}", path.display()),
    };
    let mut lines: Vec<&[u8]> = data.split(|b| *b == b'\n').collect();
    if lines.last().is_some_and(|l| l.is_empty()) {
        lines.pop();
    }
    lines
        .into_iter()
        .map(|line| {
            let line = line.strip_suffix(b"\r").unwrap_or(line);
            Observed::parse(line).unwrap_or_else(|e| panic!("{e}"))
        })
        .collect()
}

/// A test's output under inputs/ is one no harness directory can keep
/// beside the hypercase's inputs file, as one under outcome/ is beside its
/// outcome (TestOutcomeClash).
#[test]
fn test_inputs_clash() {
    run("TestInputsClash", || {
        let mut s = sandbox("TestInputsClash", "file-dir");
        let clash = "testdata/script/clash.txtar";
        s.write(
            clash,
            b"echo writes a file under inputs/.\n-- in/do/out/inputs/x --\nx\n",
            "a hypercase whose output is inputs/x",
        );
        let r = s.update("nested", &[]);
        s.fails(
            &r,
            &["script/clash: echo writes a file under inputs/.\n    echo: Does what the input's do/ tree says.\n    out/echo/inputs can't be written: it is also the directory of out/echo/inputs/x.\n    Fix the code. An update writes nothing for this hypercase."],
        );
        s.has_sections(clash, &[], &["out/"]);
        s.done();
    });
}
