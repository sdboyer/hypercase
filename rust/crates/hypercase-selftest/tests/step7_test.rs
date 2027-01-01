// Ported from github.com/sdboyer/hypercase/step7_test.go (38d7609).
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

//! Step 7: variants and perturbations.
//!
//! Go's edit, drop, set and insert are the sandbox's, as
//! [`Sandbox::edit`] and [`hypercase_selftest::sandbox`]'s
//! `drop_sections`, `set` and `insert`.

mod common;

use common::*;
use hypercase::archive::InputId;
use hypercase::toolchain::LANG;
use hypercase_selftest::closings::rust_test;
use hypercase_selftest::fixtures::{SCRIPT_SPELLING, SCRIPT_TYPE};
use hypercase_selftest::sandbox::{PACKAGE_TEST_PATH, drop_sections, insert, set};

const TWICE: &str = "testdata/script/twice.txtar";

/// TestVariants: each hand-written variant is an input, laid over the base,
/// whose hypercases run as subtests named for it, and whose outputs an update
/// writes beside its hand-written sections.
#[test]
fn test_variants() {
    run("TestVariants", || {
        let mut s = sandbox("TestVariants", "variants");
        let u = s.update("variants", &[]);
        s.passes(&u);
        for hc in [
            "script/twice/echo",
            "script/twice/variant/cycle/echo",
            "script/twice/variant/blank/echo",
            "script/twice/variant/more/echo",
        ] {
            s.result(&u, hc, Status::Pass);
        }
        s.cat_input(TWICE);
        s.has_sections(
            TWICE,
            &[
                ("out/echo/rust/values.txt", "a1 six\n"),
                (
                    "variant/cycle/out/echo/rust/error.txt",
                    "A1 -> B1 -> A1: cycle\n",
                ),
                ("variant/cycle/out/echo/rust/values.txt", "a1 six\n"),
                ("variant/more/out/echo/rust/b.txt", "b1 three\n"),
                ("variant/more/out/echo/rust/values.txt", "a1 six\n"),
                ("variant/blank/out/echo/rust/inputs", ""),
                ("variant/blank/out/echo/rust/outcome", "passed\n"),
            ],
            &["variant/blank/out/"],
        );
        let r = s.normal("variants", &[]);
        s.passes(&r);

        // The harness's filter picks a variant's hypercase by its name.
        let r = s.normal("variants", &["script/twice/variant/cycle/echo"]);
        s.passes(&r);
        s.result(&r, "script/twice/variant/cycle/echo", Status::Pass);
        s.no_result(&r, "script/twice/echo");
        s.no_result(&r, "script/twice/variant/more");
        s.lacks(&r, &["variant/more"]);

        // A variant inherits none of the base's flaws: each input states
        // its own.
        s.edit(TWICE, "move cycle's flaws to the base", |a| {
            drop_sections("variant/cycle/flaws")(a);
            insert("flaws", "circular\n", "out/")(a);
        });
        let r = s.normal("variants", &[]);
        s.fails(
        &r,
        &[
            "script/twice: A1 is twice B1, which echo prints in words.\n    echo: Does what the input's do/ tree says.\n    echo failed:\n      no error, and the input states one of circular, dangling\n    Fix the code or the test.",
            "script/twice/variant/cycle: The do/ tree errs, as on a cycle.\n    echo: Does what the input's do/ tree says.\n    echo failed:\n      an error, and the input states none of circular, dangling: A1 -> B1 -> A1: cycle\n    Fix the code or the test.",
        ],
    );
        s.done();
    });
}

/// TestVariantGaps: a hand-written variant's gaps mark its own hypercases, as
/// known gaps as the base's do.
#[test]
fn test_variant_gaps() {
    run("TestVariantGaps", || {
        let mut s = sandbox("TestVariantGaps", "variants");
        let r = s.update("variants", &[]);
        s.passes(&r);
        s.edit(
            TWICE,
            "mark more's hypercase, and change what it prints, which its test fails",
            |a| {
                insert(
                    "variant/more/gaps",
                    "echo/rust b1 is three, in digits. Waits on sheets#3.\n",
                    "variant/more/out/",
                )(a);
                set("variant/more/in/do/out/b.txt", "b1 3\n")(a);
                insert(
                    "variant/more/in/do/fail-on",
                    "3\n",
                    "variant/more/in/do/out/",
                )(a);
            },
        );
        let r = s.normal("variants", &[]);
        s.fails(
            &r,
            &["script/twice/variant/more: The do/ tree gains a second output.\n    echo: Does what the input's do/ tree says.\n    variant/more/gaps, line 1, marks the hypercase: \"echo/rust b1 is three, in digits. Waits on sheets#3.\"\n    Its committed files record today's behavior, and the run now produces different ones:\n    variant/more/out/echo/b.txt differs (-committed +got):"],
        );
        if r.status("script/twice/echo") == Some(Status::Fail) {
            s.error("script/twice/echo fails, and shouldn't");
        }
        // An update leaves the known gap as it is.
        let before = s.merged(TWICE);
        let r = s.update("variants", &[]);
        s.fails(&r, &["marks the hypercase: \""]);
        s.same_merged(TWICE, &before);
        s.done();
    });
}

/// Checks the node at `path` didn't fail, as Go's tests check that the
/// output lacks its `--- FAIL` line.
fn not_failed(s: &mut Sandbox, r: &Run, path: &str) {
    if r.status(path) == Some(Status::Fail) {
        s.error(format!("{path} fails, and shouldn't"));
    }
}

/// An archive whose base's known gap three of its hand-written variants
/// keep, two of which a variant/* line marks: kept has a line of its own,
/// moved fails otherwise, with a line of its own, and fixed passes. Go:
/// negativeShared.
const NEGATIVE_SHARED: &str = "A1 is a negative number, on which echo errs.
-- in/do/error --
A1: unexpected \"-\"
-- gaps --
echo/rust A negative number is valid. Waits on sheets#3.
variant/* echo/rust A negative number is valid. Waits on sheets#3.
-- variant/doubled/about --
B1 doubles A1, and echo errs on A1 as on the base.
-- variant/doubled/in/do/out/b.txt --
b1 is twice a1
-- variant/summed/about --
C1 sums A1 and B1, and echo errs on A1 as on the base.
-- variant/summed/in/do/out/c.txt --
c1 is a1 plus b1
-- variant/kept/about --
B1 is a number too, and echo errs on A1 as on the base.
-- variant/kept/gaps --
echo/rust A negative number beside another is valid. Waits on sheets#4.
-- variant/kept/in/do/out/b.txt --
b1 4
-- variant/moved/about --
The number is in B1, so echo errs on B1.
-- variant/moved/gaps --
echo/rust A negative number in B1 is valid. Waits on sheets#3.
-- variant/moved/in/do/error --
B1: unexpected \"-\"
-- variant/fixed/about --
A1 is positive, so echo errs on nothing.
-- variant/fixed/delete --
do/error
-- variant/fixed/in/do/out/values.txt --
a1 3
";

/// TestSharedGaps: a variant/* line of the base's gaps marks each
/// hand-written variant's hypercase of its test whose failure is the base's,
/// where the variant's own gaps don't mark it, as a known gap. A hypercase that
/// passes, or fails otherwise, it doesn't mark. Removing it unmarks every
/// hypercase it marked, and a line that marks no hypercase fails.
#[test]
fn test_shared_gaps() {
    run("TestSharedGaps", || {
        let mut s = sandbox("TestSharedGaps", "variants");
        let negative = "testdata/script/negative.txtar";
        s.write(
            negative,
            NEGATIVE_SHARED.as_bytes(),
            "a base whose gap its variants share",
        );
        let r = s.update("variants", &[]);
        s.passes(&r);
        s.cat_input(negative);
        let failure =
            "an error, and the input states none of circular, dangling: A1: unexpected \"-\"\n";
        s.has_sections(
            negative,
            &[
                ("out/echo/rust/failure", failure),
                ("variant/doubled/out/echo/rust/failure", failure),
                ("variant/summed/out/echo/rust/failure", failure),
                ("variant/kept/out/echo/rust/failure", failure),
                (
                    "variant/moved/out/echo/rust/failure",
                    "an error, and the input states none of circular, dangling: B1: unexpected \"-\"\n",
                ),
            ],
            &["variant/fixed/out/echo/rust/failure"],
        );
        let written = s.merged(negative);
        let r = s.normal("variants", &[]);
        s.passes(&r);

        // A hypercase the line marks is a known gap.
        s.edit(
            negative,
            "edit what doubled's hypercase of echo records",
            set(
                "variant/doubled/out/echo/rust/b.txt",
                "b1 is three times a1\n",
            ),
        );
        let want = "script/negative/variant/doubled: B1 doubles A1, and echo errs on A1 as on the base.\n    echo: Does what the input's do/ tree says.\n    gaps, line 2, marks the hypercase: \"variant/* echo/rust A negative number is valid. Waits on sheets#3.\"\n    Its committed files record today's behavior, and the run now produces different ones:\n    variant/doubled/out/echo/b.txt differs (-committed +got):";
        let r = s.normal("variants", &[]);
        s.fails(&r, &[want]);
        not_failed(&mut s, &r, "script/negative/echo");
        not_failed(&mut s, &r, "script/negative/variant/summed/echo");
        let before = s.merged(negative);
        let r = s.update("variants", &[]);
        s.fails(&r, &[want]);
        s.same_merged(negative, &before);
        s.restore_merged(negative, &written, "put it back");

        // A variant's own line outranks it, whatever the hypercase's failure.
        s.edit(
            negative,
            "edit what kept's hypercase of echo records",
            set("variant/kept/out/echo/rust/b.txt", "b1 5\n"),
        );
        let r = s.normal("variants", &[]);
        s.fails(
            &r,
            &["variant/kept/gaps, line 1, marks the hypercase: \"echo/rust A negative number beside another is valid. Waits on sheets#4.\""],
        );
        s.restore_merged(negative, &written, "put it back");

        // A hypercase that fails otherwise isn't marked, and fails as an
        // unmarked hypercase does, naming the line and the failure it marks.
        s.edit(
            negative,
            "summed errs otherwise",
            insert(
                "variant/summed/in/do/error",
                "A1: bad number\n",
                "variant/summed/in/",
            ),
        );
        let r = s.normal("variants", &[]);
        s.fails(
            &r,
            &["script/negative/variant/summed: C1 sums A1 and B1, and echo errs on A1 as on the base.\n    echo: Does what the input's do/ tree says.\n    echo failed:\n      an error, and the input states none of circular, dangling: A1: bad number\n    gaps, line 2, marks the hypercase where it fails with the base's failure, which is:\n      an error, and the input states none of circular, dangling: A1: unexpected \"-\"\n    Fix the code or the test, or give the variant a gap of its own."],
        );
        not_failed(&mut s, &r, "script/negative/variant/doubled/echo");
        let before = s.merged(negative);
        let r = s.update("variants", &[]);
        s.fails(
            &r,
            &["Fix the code or the test, or give the variant a gap of its own."],
        );
        s.same_merged(negative, &before);
        s.restore_merged(negative, &written, "put it back");

        // Removing the line unmarks every hypercase it marked.
        s.edit(
            negative,
            "remove the variant/* line",
            set(
                "gaps",
                "echo/rust A negative number is valid. Waits on sheets#3.\n",
            ),
        );
        let r = s.normal("variants", &[]);
        s.fails(
            &r,
            &["script/negative/variant/doubled: B1 doubles A1, and echo errs on A1 as on the base.\n    echo: Does what the input's do/ tree says.\n    echo failed:\n      an error, and the input states none of circular, dangling: A1: unexpected \"-\"\n    Fix the code or the test."],
        );
        s.result(&r, "script/negative/variant/doubled/echo", Status::Fail);
        s.result(&r, "script/negative/variant/summed/echo", Status::Fail);
        not_failed(&mut s, &r, "script/negative/variant/kept/echo");
        not_failed(&mut s, &r, "script/negative/variant/moved/echo");
        s.restore_merged(negative, &written, "put it back");

        // Where the base's hypercase passes, its own line is closed, and the
        // variant/* line marks no hypercase, which fails too.
        s.edit(
            negative,
            "the base states circular, so its hypercase passes",
            insert("flaws", "circular\n", "gaps"),
        );
        let r = s.normal("variants", &[]);
        s.fails(
            &r,
            &[
                "gaps, line 1, marks the hypercase, and its test passes.\n    If the gap is closed, remove the line.",
                "script/negative: A1 is a negative number, on which echo errs.\n    gaps, line 2, marks the hypercase of echo/rust in each hand-written variant whose failure is the base's, and it marks none: the base's hypercase of echo/rust has no failure.\n    If the gap is closed, remove the line.",
                "gaps, line 2, marks the hypercase where it fails with the base's failure, and the base's hypercase has none.",
            ],
        );
        s.restore_merged(negative, &written, "put it back");

        // A line that marks no hypercase fails, in every run, updates included.
        s.edit(negative, "drop the variants the line marks", |a| {
            drop_sections("variant/doubled/")(a);
            drop_sections("variant/summed/")(a);
        });
        let marks_none = "script/negative: A1 is a negative number, on which echo errs.\n    gaps, line 2, marks the hypercase of echo/rust in each hand-written variant whose failure is the base's, and it marks none: no hand-written variant's hypercase of echo/rust that the variant's own gaps don't mark fails with the base's failure.\n    If no variant shares the base's gap, remove the line.";
        let r = s.normal("variants", &[]);
        s.fails(&r, &[marks_none]);
        let r = s.update("variants", &[]);
        s.fails(&r, &[marks_none]);
        // A run that leaves a hand-written variant's hypercase out doesn't judge
        // it.
        let r = s.normal("variants", &["script/negative/variant/kept/"]);
        s.passes(&r);
        s.edit(
            negative,
            "remove the line",
            set(
                "gaps",
                "echo/rust A negative number is valid. Waits on sheets#3.\n",
            ),
        );
        let r = s.normal("variants", &[]);
        s.passes(&r);
        s.restore_merged(negative, &written, "put it back");

        // The harness's filter can pick a marked hypercase alone: the base's
        // committed failure stands in for its run's.
        let r = s.normal("variants", &["script/negative/variant/doubled/echo"]);
        s.passes(&r);
        s.result(&r, "script/negative/variant/doubled/echo", Status::Pass);
        s.no_result(&r, "script/negative/echo");

        // A base's hypercase that panics without failing has no failure for the
        // line to match, so the line marks none, and says why.
        let panics = "testdata/script/panics.txtar";
        s.write(
            panics,
            b"A1 is a negative number, on which echo panics.
-- in/do/panic --
unexpected \"-\"
-- gaps --
echo/rust A negative number is valid. Waits on sheets#3.
variant/* echo/rust A negative number is valid. Waits on sheets#3.
-- variant/doubled/about --
B1 doubles A1, and echo panics on A1 as on the base.
-- variant/doubled/in/do/out/b.txt --
b1 is twice a1
",
            "a base whose hypercase panics, as its variant's does",
        );
        let panics_none = "script/panics: A1 is a negative number, on which echo panics.\n    gaps, line 2, marks the hypercase of echo/rust in each hand-written variant whose failure is the base's, and it marks none: the base's hypercase of echo/rust panicked without failing, and the line matches only a failure.\n    Give each variant that panics as the base does a gap of its own, and remove this one.";
        let r = s.update("variants", &["script/panics/"]);
        s.fails(&r, &[panics_none]);
        let r = s.normal("variants", &["script/panics/"]);
        s.fails(&r, &[panics_none]);
        s.result(&r, "script/panics/variant/doubled/echo", Status::Fail);
        not_failed(&mut s, &r, "script/panics/echo");
        s.remove_archive(panics, "remove it");

        // A hypercase that fails with the base's failure and then panics isn't
        // marked: the panic is no part of the base's gap.
        s.edit(
            negative,
            "summed fails as the base does, then panics",
            |a| {
                insert("variant/summed/in/do/errorf", failure, "variant/summed/in/")(a);
                insert("variant/summed/in/do/panic", "boom\n", "variant/summed/in/")(a);
            },
        );
        let r = s.normal("variants", &["script/negative/"]);
        s.fails(&r, &["echo panicked: boom"]);
        s.result(&r, "script/negative/variant/summed/echo", Status::Fail);
        not_failed(&mut s, &r, "script/negative/variant/doubled/echo");
        s.restore_merged(negative, &written, "put it back");

        // Where the base and its one variant each fail and then panic, the
        // line marks no hypercase, and says the variant's hypercase panicked too.
        let boom = "testdata/script/boom.txtar";
        s.write(
            boom,
            b"A1 is a negative number, on which echo fails, then panics.
-- in/do/errorf --
A1: unexpected \"-\"
-- in/do/panic --
boom
-- gaps --
echo/rust A negative number is valid. Waits on sheets#3.
variant/* echo/rust A negative number is valid. Waits on sheets#3.
-- variant/doubled/about --
B1 doubles A1, and echo fails, then panics, as on the base.
-- variant/doubled/in/do/out/b.txt --
b1 is twice a1
",
            "a base that fails, then panics, as its variant does",
        );
        let r = s.normal("variants", &["script/boom/"]);
        s.fails(
            &r,
            &["script/boom: A1 is a negative number, on which echo fails, then panics.\n    gaps, line 2, marks the hypercase of echo/rust in each hand-written variant whose failure is the base's, and it marks none: each hand-written variant's hypercase of echo/rust that fails with the base's failure panicked too, and the line marks no hypercase that panicked.\n    Fix what panics, or give each such variant a gap of its own, and remove this one."],
        );
        s.lacks(
            &r,
            &["no hand-written variant's hypercase of echo/rust that the variant's own gaps don't mark fails"],
        );
        s.remove_archive(boom, "remove it");

        // A variant whose hypercase panics without failing didn't fail with the
        // base's failure, even where the base's has no text.
        let mute = "testdata/script/mute.txtar";
        s.write(
            mute,
            b"A1 is a negative number, on which echo fails with no text.
-- in/do/fail --
-- gaps --
echo/rust A negative number is valid. Waits on sheets#3.
variant/* echo/rust A negative number is valid. Waits on sheets#3.
-- variant/doubled/about --
B1 doubles A1, and echo panics without failing.
-- variant/doubled/in/do/panic --
boom
-- variant/doubled/delete --
do/fail
",
            "a base that fails with no text, and a variant that panics without failing",
        );
        let r = s.normal("variants", &["script/mute/"]);
        s.fails(
            &r,
            &["gaps, line 2, marks the hypercase of echo/rust in each hand-written variant whose failure is the base's, and it marks none: no hand-written variant's hypercase of echo/rust that the variant's own gaps don't mark fails with the base's failure."],
        );
        s.lacks(&r, &["panicked too"]);
        s.remove_archive(mute, "remove it");

        // The files of a test no registry has are stale entries of the
        // harness directory they are in, though lines of the gaps mark them:
        // a gap keeps no file that no update writes any longer, and each of
        // its lines names a test no registry has.
        s.edit(
            negative,
            "files and lines of a test no registry has",
            |a| {
                set(
                    "gaps",
                    "echo/rust A negative number is valid. Waits on sheets#3.\nvariant/* echo/rust A negative number is valid. Waits on sheets#3.\nshout/rust A negative number is valid. Waits on sheets#3.\nvariant/* shout/rust A negative number is valid. Waits on sheets#3.\n",
                )(a);
                insert("out/shout/rust/failure", "shouted\n", "variant/doubled/about")(a);
                insert(
                    "variant/doubled/out/shout/rust/failure",
                    "shouted\n",
                    "variant/summed/about",
                )(a);
            },
        );
        let r = s.normal("variants", &[]);
        s.fails(
            &r,
            &[
                "testdata/script/negative.txtar: gaps, line 3, names shout/rust, and no rust registry has a test named shout over the corpus script.",
                "testdata/script/negative.txtar: gaps, line 4, names shout/rust, and no rust registry has a test named shout over the corpus script.",
                "testdata/hypercase/rust/_top/script/negative.hypercase/out/shout/ is left by an update, and no update of the package writes it any longer: the package owns no test shout over testdata/script/.",
                "testdata/hypercase/rust/_top/script/negative.hypercase/variant/doubled/out/shout/ is left by an update, and no update of the package writes it any longer: the package owns no test shout over testdata/script/.",
            ],
        );
        let r = s.update("variants", &[]);
        s.passes(&r);
        s.has_sections(negative, &[], &["out/shout/", "variant/doubled/out/shout/"]);
        s.done();
    });
}

/// TestSharedGapsHandWritten: a variant/* line marks no hypercase of a
/// perturbation's variant, even one whose test fails with the base's
/// failure: a line of the base's that names the perturbation marks that.
#[test]
fn test_shared_gaps_hand_written() {
    run("TestSharedGapsHandWritten", || {
        let mut s = sandbox("TestSharedGapsHandWritten", "perturbations");
        let negative = "testdata/script/negative.txtar";
        s.write(
            negative,
            b"A1 is a negative number, on which echo errs, beside the values it prints.
-- in/do/error --
A1: unexpected \"-\"
-- in/do/out/values.txt --
partial
-- gaps --
echo/rust A negative number is valid. Waits on sheets#3.
variant/* echo/rust A negative number is valid. Waits on sheets#3.
-- variant/doubled/about --
B1 doubles A1, and echo errs on A1 as on the base.
-- variant/doubled/in/do/out/b.txt --
b1 is twice a1
",
            "a base whose gap a hand-written variant and upper's variant share",
        );
        let r = s.update("perturbations", &[]);
        s.fails(
            &r,
            &["script/negative/perturbation/upper/rust: Uppercases every file under do/out/.\n    echo: Does what the input's do/ tree says.\n    echo failed:\n      an error, and the input states none of circular, dangling: A1: unexpected \"-\"\n"],
        );
        not_failed(&mut s, &r, "script/negative/variant/doubled/echo");
        not_failed(&mut s, &r, "script/negative/echo");
        s.edit(
            negative,
            "mark upper's hypercase by a line that names upper",
            set(
                "gaps",
                "echo/rust A negative number is valid. Waits on sheets#3.\nvariant/* echo/rust A negative number is valid. Waits on sheets#3.\nperturbation/upper/rust echo/rust A negative number is valid. Waits on sheets#3.\n",
            ),
        );
        let r = s.update("perturbations", &[]);
        s.passes(&r);
        let r = s.normal("perturbations", &[]);
        s.passes(&r);
        s.has_sections(
            negative,
            &[
                (
                    "variant/doubled/out/echo/rust/failure",
                    "an error, and the input states none of circular, dangling: A1: unexpected \"-\"\n",
                ),
                (
                    "perturbation/upper/rust/out/echo/rust/failure",
                    "an error, and the input states none of circular, dangling: A1: unexpected \"-\"\n",
                ),
            ],
            &[],
        );
        s.done();
    });
}

/// TestVariantRootCheck: the root-package check reads each variant's
/// description, flaws and gaps. A variant's files that no update of the
/// package writes, of a test it doesn't own or a perturbation its corpus
/// type doesn't list, are stale entries of its harness directory.
#[test]
fn test_variant_root_check() {
    run("TestVariantRootCheck", || {
        let mut s = sandbox("TestVariantRootCheck", "variants");
        let r = s.update("variants", &[]);
        s.passes(&r);
        s.edit(
            TWICE,
            "a variant with no about, states and lines nothing declares, and files no update writes",
            |a| {
                drop_sections("variant/blank/about")(a);
                insert("variant/more/flaws", "loopy\n", "variant/more/out/")(a);
                insert(
                    "variant/more/gaps",
                    "format/rust b1 prints wrongly. Waits on sheets#3.\n",
                    "variant/more/out/",
                )(a);
                insert("gaps", "perturbation/nope/rust echo/rust Waits on sheets#4.\n", "out/")(a);
                set("variant/more/out/shout/rust/values.txt", "B1 THREE\n")(a);
                set("perturbation/nope/rust/in/do/out/values.txt", "nope\n")(a);
                set("perturbation/nope/rust/out/echo/rust/values.txt", "nope\n")(a);
            },
        );
        let r = s.normal("variants", &[]);
        s.fails(
            &r,
            &[
                "testdata/script/twice.txtar: variant/blank/about: the variant has no description: its about section is missing or empty\nWrite each variant's description, in prose, in its about section.",
                "testdata/script/twice.txtar: variant/more/flaws states loopy, and no registry under the workspace-root corpus lists a flaw of that name.",
                "testdata/script/twice.txtar: variant/more/gaps, line 1, names format/rust, and no rust registry has a test named format over the corpus script.",
                "testdata/script/twice.txtar: gaps, line 1, names perturbation/nope/rust, and no corpus type of testdata/script/ in a rust registry lists a perturbation named nope.\nList the perturbation, or remove the line.",
                "testdata/hypercase/rust/_top/script/twice.hypercase/variant/more/out/shout/ is left by an update, and no update of the package writes it any longer: the package owns no test shout over testdata/script/.\nRun FIXTURE_UPDATE_GOLDEN=1 cargo test --workspace to delete it.",
                "testdata/hypercase/rust/_top/script/twice.hypercase/perturbation/nope/ is left by an update, and no update of the package writes it any longer: the corpus type of testdata/script/ lists no perturbation nope.\nRun FIXTURE_UPDATE_GOLDEN=1 cargo test --workspace to delete it.",
            ],
        );
        s.done();
    });
}

/// TestVariantForm: a variant's problems of form stop the archive's hypercases,
/// as the base's do, and an update writes nothing to it.
#[test]
fn test_variant_form() {
    run("TestVariantForm", || {
        let mut s = sandbox("TestVariantForm", "variants");
        let r = s.update("variants", &[]);
        s.passes(&r);
        s.edit(
            TWICE,
            "delete a path the base lacks, and split cycle's hand-written sections",
            |a| {
                set(
                    "variant/blank/delete",
                    "do/out/values.txt\ndo/out/gone.txt\n",
                )(a);
                insert(
                    "variant/cycle/gaps",
                    "echo/rust Waits on sheets#5.\n",
                    "variant/more/about",
                )(a);
            },
        );
        let before = s.merged(TWICE);
        let r = s.normal("variants", &[]);
        s.fails(
            &r,
            &["testdata/script/twice.txtar has problems of form, so no test runs on it, and no update writes its files:\n  variant/blank/delete, line 2: the base has no do/out/gone.txt to remove\n  variant/cycle/gaps: the section sits apart from variant/cycle's other hand-written sections; each input's hand-written sections sit together"],
        );
        let r = s.update("variants", &[]);
        s.contains(
            &r,
            &["testdata/script/twice.txtar has problems of form, so no test runs on it, and no update writes its files. The root-package check reports them."],
        );
        s.same_merged(TWICE, &before);
        s.done();
    });
}

/// TestVariantsShared: a variant's hypercases are each test's, in the package
/// that owns the test.
#[test]
fn test_variants_shared() {
    run("TestVariantsShared", || {
        let mut s = sandbox("TestVariantsShared", "variants");
        s.write_package_tests("b", "a package b over the corpus");
        s.edit(TWICE, "give the variants shout/ trees", |a| {
            insert(
                "variant/cycle/in/shout/out/values.txt",
                "A1 CYCLE\n",
                "variant/blank/about",
            )(a);
        });
        let r = s.update("variants", &[]);
        s.passes(&r);
        let r = s.run("b", "variants-b", true, &[]);
        s.passes(&r);
        s.has_sections(
            TWICE,
            &[
                ("variant/cycle/out/shout/rust/values.txt", "A1 CYCLE\n"),
                ("out/shout/rust/inputs", ""),
                ("variant/more/out/shout/rust/inputs", ""),
            ],
            &["out/shout/rust/", "variant/more/out/shout/rust/"],
        );
        let r = s.normal("variants", &[]);
        s.passes(&r);
        let r = s.run("b", "variants-b", false, &[]);
        s.passes(&r);
        s.done();
    });
}

/// TestPerturbations: an update writes each perturbation's variant of each base
/// it doesn't decline, and each test's hypercases on it; a normal run checks
/// them like goldens. For each base a perturbation declines, the update writes
/// why, in its declined section: the probe's reason as the probe gives it,
/// or, for a base that states a flaw the perturbation neither gives nor
/// keeps, that flaw.
#[test]
fn test_perturbations() {
    run("TestPerturbations", || {
        let mut s = sandbox("TestPerturbations", "perturbations");
        let u = s.update("perturbations", &[]);
        s.passes(&u);
        s.result(
            &u,
            "script/twice/perturbation/looped/rust/echo",
            Status::Pass,
        );
        s.result(
            &u,
            "script/twice/perturbation/upper/rust/echo",
            Status::Pass,
        );
        s.result(&u, "script/errs/perturbation/upper/rust/echo", Status::Pass);
        s.result(&u, "script/errs/perturbation/looped/rust", Status::Skip);
        s.result(&u, "script/garbled/perturbation/looped/rust", Status::Skip);
        s.contains(
        &u,
        &[
            "script/errs/perturbation/looped/rust: looped declines the base: the base's do/ tree already errs",
            "script/garbled/perturbation/looped/rust: looped declines the base: the base states malformed, which looped neither gives nor keeps",
            "script/garbled/perturbation/upper/rust: upper declines the base: the base states malformed, which upper neither gives nor keeps",
        ],
    );
        s.has_sections(
            "testdata/script/errs.txtar",
            &[(
                "perturbation/looped/rust/declined",
                "the base's do/ tree already errs\n",
            )],
            &[
                "perturbation/looped/rust/",
                "perturbation/upper/rust/declined",
            ],
        );
        s.has_sections(
            "testdata/script/garbled.txtar",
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
            &["perturbation/"],
        );
        s.has_sections(
            TWICE,
            &[],
            &[
                "perturbation/looped/rust/declined",
                "perturbation/upper/rust/declined",
            ],
        );
        for a in ["twice", "errs", "garbled"] {
            s.cat_input(&format!("testdata/script/{a}.txtar"));
        }
        s.cat("testdata/hypercase/rust/_top/registry.json");
        let r = s.normal("perturbations", &[]);
        s.passes(&r);
        s.done();
    });
}

/// TestPerturbationInputs: the package that owns a perturbation judges its
/// variants' inputs like goldens, and an update replaces them whole.
#[test]
fn test_perturbation_inputs() {
    run("TestPerturbationInputs", || {
        let mut s = sandbox("TestPerturbationInputs", "perturbations");
        let r = s.update("perturbations", &[]);
        s.passes(&r);
        let fresh = s.merged(TWICE);

        s.edit(
            TWICE,
            "edit upper's input by hand, and add one it doesn't make",
            |a| {
                set("perturbation/upper/rust/in/do/out/values.txt", "A1 SEVEN\n")(a);
                insert(
                    "perturbation/upper/rust/in/do/out/z.txt",
                    "Z\n",
                    "perturbation/upper/rust/out/",
                )(a);
            },
        );
        let r = s.normal("perturbations", &[]);
        s.fails(
            &r,
            &[
                "script/twice/perturbation/upper/rust: Uppercases every file under do/out/.\n    upper's variant of the base differs from its committed inputs:\n    perturbation/upper/in/do/out/values.txt differs (-committed +made):",
                "perturbation/upper/in/do/out/z.txt is no longer made\n    If the change is intended, run FIXTURE_UPDATE_GOLDEN=1 cargo test --workspace and read the diff before committing.",
                // The hypercases read the committed inputs.
                "perturbation/upper/out/echo/values.txt differs (-golden +got):",
                "perturbation/upper/out/echo/z.txt has no golden.",
            ],
        );
        let r = s.update("perturbations", &[]);
        s.passes(&r);
        s.same_merged(TWICE, &fresh);

        s.edit(
            TWICE,
            "remove upper's inputs, and leave its outputs",
            drop_sections("perturbation/upper/rust/in/"),
        );
        let r = s.normal("perturbations", &[]);
        s.fails(
            &r,
            &["script/twice/perturbation/upper/rust: Uppercases every file under do/out/.\n    upper's variant of the base isn't written: its owner's harness directory has none of its inputs.\n    Run FIXTURE_UPDATE_GOLDEN=1 cargo test --workspace to write them, and read them before committing."],
        );
        let r = s.update("perturbations", &[]);
        s.passes(&r);
        s.same_merged(TWICE, &fresh);
        s.done();
    });
}

/// TestPerturbationBaseEdited: a base edited by hand can leave a perturbation's
/// committed inputs ones no update would write: a delete line naming a
/// path the base no longer has, or a view equal to the base's. Those are
/// inputs that differ from what the perturbation makes, which its owner
/// judges and its update rewrites, never problems of form, which stop the
/// archive and which no update repairs.
#[test]
fn test_perturbation_base_edited() {
    run("TestPerturbationBaseEdited", || {
        let mut s = sandbox("TestPerturbationBaseEdited", "perturbations");
        let r = s.update("trim", &[]);
        s.passes(&r);
        s.has_sections(
            TWICE,
            &[("perturbation/trim/rust/delete", "do/out/values.txt\n")],
            &[],
        );
        s.edit(
            TWICE,
            "rename the base's values.txt, which trim's delete names, and its golden",
            |a| {
                for sec in &mut a.sections {
                    match sec.name.as_str() {
                        "in/do/out/values.txt" => sec.name = "in/do/out/v.txt".to_owned(),
                        "out/echo/rust/values.txt" => sec.name = "out/echo/rust/v.txt".to_owned(),
                        _ => {}
                    }
                }
            },
        );
        let r = s.normal("trim", &[]);
        s.fails(
        &r,
        &["script/twice/perturbation/trim/rust: Removes do/out/values.txt, and adds do/out/k.txt.\n    trim's variant of the base differs from its committed inputs:\n    perturbation/trim/delete is no longer made"],
    );
        s.lacks(&r, &["problems of form"]);
        let r = s.update("trim", &[]);
        s.passes(&r);
        s.has_sections(
            TWICE,
            &[("perturbation/trim/rust/out/echo/rust/v.txt", "a1 six\n")],
            &["perturbation/trim/rust/delete"],
        );
        let r = s.normal("trim", &[]);
        s.passes(&r);

        for a in [
            TWICE,
            "testdata/script/errs.txtar",
            "testdata/script/garbled.txtar",
        ] {
            s.edit(
                a,
                "drop trim's variant, which the next registrations don't list",
                drop_sections("perturbation/trim/rust/"),
            );
        }
        let r = s.update("perturbations", &[]);
        s.passes(&r);
        s.edit(
            TWICE,
            "give the base what looped adds, so looped's committed variant equals it",
            |a| {
                insert("in/do/error", "A1 -> A1: cycle\n", "in/do/out/")(a);
                insert("in/resolve/error", "A1 -> A1: cycle\n", "out/")(a);
                insert("flaws", "circular\n", "out/")(a);
            },
        );
        let r = s.normal("perturbations", &[]);
        s.fails(
        &r,
        &["perturbation/looped/in/do/error and perturbation/looped/in/resolve/error are written, and looped declines the base: the base's do/ tree already errs\n    Run FIXTURE_UPDATE_GOLDEN=1 cargo test --workspace to remove them."],
    );
        s.lacks(&r, &["problems of form"]);
        let r = s.update("perturbations", &[]);
        s.fails(
            &r,
            &["perturbation/looped/out/echo/error.txt is recorded, and looped declines the base"],
        );
        s.has_sections(TWICE, &[], &["perturbation/looped/rust/in/"]);
        s.done();
    });
}

/// TestPerturbationInvalidInputs: a perturbation's committed inputs edited by
/// hand into ones that make no input view are judged as inputs, never as
/// problems of form: a normal run, in any package, would read them, so it
/// fails the variant's hypercases, and the owner's update rewrites them. When
/// the perturbation declines the base, no run reads them, and only the
/// owner's fails, on their being there at all.
#[test]
fn test_perturbation_invalid_inputs() {
    run("TestPerturbationInvalidInputs", || {
        let mut s = sandbox("TestPerturbationInvalidInputs", "perturbations");
        s.write_package_tests("b", "a package b over the corpus");
        let r = s.update("perturbations", &[]);
        s.passes(&r);
        let r = s.run("b", "tr-b", true, &[]);
        s.passes(&r);
        let fresh = s.merged(TWICE);
        let failure = "script/twice/perturbation/looped/rust: Adds do/error and resolve/error, so echo and resolve err as on a cycle.\n    The committed inputs for looped's variant are invalid, and no test runs on them:\n      ";
        let repair = "\n    The workspace's update, FIXTURE_UPDATE_GOLDEN=1 cargo test --workspace, rewrites them, in the package that owns looped.";
        for (desc, section, data, before, problem) in [
            (
                "lay a file over looped's view below the base's values.txt",
                "perturbation/looped/rust/in/do/out/values.txt/x",
                "x\n",
                "perturbation/looped/rust/in/resolve/",
                "perturbation/looped/rust: the variant's input view holds do/out/values.txt, and do/out/values.txt/x below it",
            ),
            (
                "give looped a delete line that is no path",
                "perturbation/looped/rust/delete",
                "../x\n",
                "perturbation/looped/rust/out/",
                r#"perturbation/looped/delete, line 1: "../x" is not a path in the input view"#,
            ),
            (
                "give looped a delete line twice",
                "perturbation/looped/rust/delete",
                "do/out/values.txt\ndo/out/values.txt\n",
                "perturbation/looped/rust/out/",
                "perturbation/looped/delete, line 2: do/out/values.txt is listed twice, on lines 1 and 2",
            ),
            (
                "give looped an empty delete",
                "perturbation/looped/rust/delete",
                "",
                "perturbation/looped/rust/out/",
                "perturbation/looped/delete: the section is empty; a variant that removes nothing has no delete section",
            ),
        ] {
            let want = format!("{failure}{problem}{repair}");
            s.edit(TWICE, desc, insert(section, data, before));
            let r = s.normal("perturbations", &[]);
            s.fails(&r, &[&want]);
            s.lacks(
                &r,
                &[
                    "problems of form",
                    "differs from its committed inputs",
                    "If no package owns",
                ],
            );
            let r = s.run("b", "tr-b", false, &[]);
            s.fails(&r, &[&want]);
            // b's update reads what looped makes, and leaves the inputs to
            // looped's owner, whose update rewrites them.
            let r = s.run("b", "tr-b", true, &[]);
            s.passes(&r);
            let r = s.update("perturbations", &[]);
            s.passes(&r);
            s.same_merged(TWICE, &fresh);
            let r = s.normal("perturbations", &[]);
            s.passes(&r);
            let r = s.run("b", "tr-b", false, &[]);
            s.passes(&r);
        }

        // Inputs for a base the perturbation declines are read by no hypercase. The
        // owner's normal run fails on them, valid or not, and its update
        // removes them; another package's run passes the variant by.
        let errs = "testdata/script/errs.txtar";
        let before = s.merged(errs);
        s.edit(
            errs,
            "give looped, which declines errs, an empty delete",
            insert(
                "perturbation/looped/rust/delete",
                "",
                "perturbation/looped/rust/declined",
            ),
        );
        let r = s.normal("perturbations", &[]);
        s.fails(
            &r,
            &["script/errs/perturbation/looped/rust: Adds do/error and resolve/error, so echo and resolve err as on a cycle.\n    perturbation/looped/delete is written, and looped declines the base: the base's do/ tree already errs\n    Run FIXTURE_UPDATE_GOLDEN=1 cargo test --workspace to remove them."],
        );
        s.lacks(&r, &["are invalid"]);
        let b = s.run("b", "tr-b", false, &[]);
        s.passes(&b);
        s.contains(
            &b,
            &["script/errs/perturbation/looped/rust: looped declines the base: the base's do/ tree already errs"],
        );
        let r = s.update("perturbations", &[]);
        s.passes(&r);
        s.same_merged(errs, &before);
        let r = s.normal("perturbations", &[]);
        s.passes(&r);
        s.done();
    });
}

/// TestPerturbationDeclines: when a perturbation no longer applies to a base,
/// its owner's update replaces the variant's inputs with its declined section,
/// which says why, in one update, and what is left under
/// perturbation/<name>/<lang>/out/ is each test's orphan. When it applies
/// again, the update replaces the declined section with the variant's inputs.
#[test]
fn test_perturbation_declines() {
    run("TestPerturbationDeclines", || {
        let mut s = sandbox("TestPerturbationDeclines", "perturbations");
        let r = s.update("perturbations", &[]);
        s.passes(&r);
        let fresh = s.merged(TWICE);
        s.edit(TWICE, "make the base err, so looped declines it", |a| {
            insert("in/do/error", "A1 -> B1 -> A1: cycle\n", "out/")(a);
            insert("flaws", "circular\n", "out/")(a);
        });
        let erring = s.merged(TWICE);
        let r = s.normal("perturbations", &[]);
        s.fails(
        &r,
        &[
            "script/twice/perturbation/looped/rust: Adds do/error and resolve/error, so echo and resolve err as on a cycle.\n    perturbation/looped/in/do/error and perturbation/looped/in/resolve/error are written, and looped declines the base: the base's do/ tree already errs\n    Run FIXTURE_UPDATE_GOLDEN=1 cargo test --workspace to remove them.",
            "    perturbation/looped/declined has no golden, and looped declines the base: the base's do/ tree already errs\n    Run FIXTURE_UPDATE_GOLDEN=1 cargo test --workspace to write it, and read it before committing.",
            "perturbation/looped/out/echo/error.txt is recorded, and looped declines the base: the base's do/ tree already errs\n    If the perturbation should make the variant, fix it. If not, delete the file by hand; FIXTURE_UPDATE_GOLDEN=1 cargo test --workspace leaves it in place.",
        ],
    );
        // The update replaces the inputs with the declined section, and fails
        // on the orphans.
        let r = s.update("perturbations", &[]);
        s.fails(
            &r,
            &["perturbation/looped/out/echo/error.txt is recorded, and looped declines the base"],
        );
        s.has_sections(
            TWICE,
            &[(
                "perturbation/looped/rust/declined",
                "the base's do/ tree already errs\n",
            )],
            &[
                "perturbation/looped/rust/in/",
                "perturbation/looped/rust/delete",
            ],
        );
        let r = s.normal("perturbations", &[]);
        s.lacks(
            &r,
            &[
                "are written, and looped declines the base",
                "perturbation/looped/declined",
            ],
        );
        s.edit(
            TWICE,
            "delete looped's outputs by hand",
            drop_sections("perturbation/looped/rust/out/"),
        );
        let r = s.normal("perturbations", &[]);
        s.passes(&r);
        let declined = s.merged(TWICE);

        // A hand edit of the section fails a normal run, and so does its
        // removal, and the update writes it again.
        s.edit(
            TWICE,
            "edit looped's declined section by hand",
            set("perturbation/looped/rust/declined", "the base errs\n"),
        );
        let r = s.normal("perturbations", &[]);
        s.fails(
        &r,
        &["script/twice/perturbation/looped/rust: Adds do/error and resolve/error, so echo and resolve err as on a cycle.\n    perturbation/looped/declined differs (-golden +got):\n    - the base errs\n    + the base's do/ tree already errs\n    If the change is intended, run FIXTURE_UPDATE_GOLDEN=1 cargo test --workspace and read the diff before committing."],
    );
        let r = s.update("perturbations", &[]);
        s.passes(&r);
        s.same_merged(TWICE, &declined);
        s.edit(
            TWICE,
            "remove looped's declined section",
            drop_sections("perturbation/looped/rust/declined"),
        );
        let r = s.normal("perturbations", &[]);
        s.fails(
        &r,
        &["script/twice/perturbation/looped/rust: Adds do/error and resolve/error, so echo and resolve err as on a cycle.\n    perturbation/looped/declined has no golden, and looped declines the base: the base's do/ tree already errs\n    Run FIXTURE_UPDATE_GOLDEN=1 cargo test --workspace to write it, and read it before committing."],
    );
        let r = s.update("perturbations", &[]);
        s.passes(&r);
        s.same_merged(TWICE, &declined);

        // When looped applies again, the update replaces the declined section
        // with the variant's inputs, and writes its hypercases. The base doesn't
        // err, and the archive records that looped declines it, as it did.
        s.restore_merged(
            TWICE,
            &fresh,
            "the base as it was, which looped doesn't decline",
        );
        s.edit(
            TWICE,
            "record that looped declines the base, in place of its variant",
            |a| {
                drop_sections("perturbation/looped/rust/")(a);
                insert(
                    "perturbation/looped/rust/declined",
                    "the base's do/ tree already errs\n",
                    "perturbation/upper/rust/",
                )(a);
            },
        );
        let r = s.normal("perturbations", &[]);
        s.fails(
        &r,
        &[
            "script/twice/perturbation/looped/rust: Adds do/error and resolve/error, so echo and resolve err as on a cycle.\n    perturbation/looped/declined is written, and looped doesn't decline the base: it makes its variant.\n    Run FIXTURE_UPDATE_GOLDEN=1 cargo test --workspace, which removes it, and read the diff before committing.",
            "    looped's variant of the base isn't written: its owner's harness directory has none of its inputs.\n    Run FIXTURE_UPDATE_GOLDEN=1 cargo test --workspace to write them, and read them before committing.",
        ],
    );
        let r = s.update("perturbations", &[]);
        s.passes(&r);
        s.same_merged(TWICE, &fresh);
        let r = s.normal("perturbations", &[]);
        s.passes(&r);

        // And the reverse, from the archive the update wrote, in one update:
        // the inputs go, and the declined section comes, beside the orphans.
        s.restore_merged(TWICE, &erring, "make the base err again");
        let r = s.update("perturbations", &[]);
        s.fails(
            &r,
            &["perturbation/looped/out/echo/error.txt is recorded, and looped declines the base"],
        );
        s.has_sections(
            TWICE,
            &[(
                "perturbation/looped/rust/declined",
                "the base's do/ tree already errs\n",
            )],
            &[
                "perturbation/looped/rust/in/",
                "perturbation/looped/rust/delete",
            ],
        );
        s.done();
    });
}
/// TestPerturbationGaps: a known gap in a hypercase of a perturbation's variant is a
/// line of the base's gaps that names the perturbation, and marks the
/// hypercase, whose test fails on the variant and passes on the base.
#[test]
fn test_perturbation_gaps() {
    run("TestPerturbationGaps", || {
        let mut s = sandbox("TestPerturbationGaps", "perturbations");
        let errs = "testdata/script/errs.txtar";
        s.edit(
            errs,
            "mark upper's hypercase of echo, whose test fails on what upper makes",
            |a| {
                insert(
                    "gaps",
                    "perturbation/upper/rust echo/rust partial stays lowercase. Waits on sheets#7.\n",
                    "out/",
                )(a);
                insert("in/do/fail-on", "PARTIAL\n", "in/do/out/")(a);
            },
        );
        let r = s.update("perturbations", &[]);
        s.passes(&r);
        s.has_sections(
            errs,
            &[
                (
                    "perturbation/upper/rust/out/echo/rust/failure",
                    "values.txt contains PARTIAL\n",
                ),
                ("out/echo/rust/values.txt", "partial\n"),
            ],
            &["out/echo/rust/failure"],
        );
        let r = s.normal("perturbations", &[]);
        s.passes(&r);

        // The known gap's files record today's behavior, so one edited by
        // hand fails it, and no other hypercase.
        s.edit(
            errs,
            "edit what upper's hypercase of echo records",
            set(
                "perturbation/upper/rust/out/echo/rust/values.txt",
                "partial\n",
            ),
        );
        let r = s.normal("perturbations", &[]);
        s.fails(
            &r,
            &["script/errs/perturbation/upper/rust: Uppercases every file under do/out/.\n    echo: Does what the input's do/ tree says.\n    gaps, line 1, marks the hypercase: \"perturbation/upper/rust echo/rust partial stays lowercase. Waits on sheets#7.\""],
        );
        if r.status("script/errs/echo") == Some(Status::Fail) {
            s.error("script/errs/echo fails, and shouldn't");
        }
        s.edit(
            errs,
            "put it back",
            set(
                "perturbation/upper/rust/out/echo/rust/values.txt",
                "PARTIAL\n",
            ),
        );

        // A line that marks a hypercase of a variant its perturbation declines
        // fails.
        s.edit(
            "testdata/script/garbled.txtar",
            "mark looped's hypercase of echo",
            insert(
                "gaps",
                "perturbation/looped/rust echo/rust Waits on sheets#8.\n",
                "out/",
            ),
        );
        let r = s.normal("perturbations", &[]);
        s.fails(
        &r,
        &["script/garbled/perturbation/looped/rust: Adds do/error and resolve/error, so echo and resolve err as on a cycle.\n    gaps, line 1, marks perturbation/looped/rust echo/rust, where no hypercase exists, since looped declines the base: the base states malformed, which looped neither gives nor keeps\n    Remove the line, or fix the perturbation."],
    );
        s.done();
    });
}

/// TestPerturbationVariantGap: a line of the base's gaps that names a
/// perturbation's variant, and then no test, marks the variant itself,
/// whose committed sections record today's behavior. No update rewrites
/// them, and every run's hypercases read them. The owner's runs, normal and
/// update alike, fail where what the perturbation makes of the base differs
/// from them, as a run fails where a known gap's hypercase changes: here upper's
/// jenny doubles what it uppercases, and looped declines a base whose
/// variant the archive commits, then makes the variant of a base the
/// archive records it declining. A marked variant whose sections are gone
/// is one the update writes, as it writes one no gap marks.
#[test]
fn test_perturbation_variant_gap() {
    run("TestPerturbationVariantGap", || {
        let mut s = sandbox("TestPerturbationVariantGap", "perturbations");
        let r = s.update("perturbations", &[]);
        s.passes(&r);
        s.edit(
            TWICE,
            "mark upper's variant",
            insert(
                "gaps",
                "perturbation/upper/rust * upper keeps the case of each letter. Waits on sheets#11.\n",
                "out/",
            ),
        );
        let marked = s.merged(TWICE);
        let r = s.normal("perturbations", &[]);
        s.passes(&r);
        let r = s.update("perturbations", &[]);
        s.passes(&r);
        s.same_merged(TWICE, &marked);

        // upper's jenny now doubles what it uppercases. The update fails on
        // the change, and writes nothing to the variant; the normal run
        // fails on it too, and its hypercase reads the committed inputs.
        let changed = "script/twice/perturbation/upper/rust: Uppercases every file under do/out/.\n\
            gaps, line 1, marks the variant: \"perturbation/upper/rust * upper keeps the case of each letter. Waits on sheets#11.\"\n\
            Its committed files record today's behavior, and upper now gives different ones:\n\
            perturbation/upper/in/do/out/values.txt differs (-committed +made):\n  \
            A1 SIX\n+ A1 SIX\n\
            If the gap is closed, remove the line. If the wrong behavior changed shape, delete the variant's in/, delete and declined files.";
        let r = s.update("tr-jenny", &[]);
        s.fails(&r, &[changed]);
        s.same_merged(TWICE, &marked);
        let r = s.normal("tr-jenny", &[]);
        s.fails(&r, &[changed]);
        s.result(
            &r,
            "script/twice/perturbation/upper/rust/echo",
            Status::Pass,
        );

        // A person deletes the variant's inputs, and the update writes them
        // as upper makes them now.
        s.edit(
            TWICE,
            "delete upper's variant's inputs",
            drop_sections("perturbation/upper/rust/in/"),
        );
        let r = s.update("tr-jenny", &[]);
        s.passes(&r);
        s.has_sections(
            TWICE,
            &[
                (
                    "perturbation/upper/rust/in/do/out/values.txt",
                    "A1 SIX\nA1 SIX\n",
                ),
                (
                    "perturbation/upper/rust/out/echo/rust/values.txt",
                    "A1 SIX\nA1 SIX\n",
                ),
            ],
            &[],
        );
        let r = s.normal("tr-jenny", &[]);
        s.passes(&r);

        // A person gives the marked variant inputs that make no input view.
        // Every run fails on them, and no test runs on them; the update
        // leaves them, for a person to fix.
        s.edit(
            TWICE,
            "give upper an empty delete",
            insert(
                "perturbation/upper/rust/delete",
                "",
                "perturbation/upper/rust/out/",
            ),
        );
        let invalid = s.merged(TWICE);
        let broken = "The committed inputs for upper's variant are invalid, and no test runs on them:\n\
            perturbation/upper/delete: the section is empty; a variant that removes nothing has no delete section\n\
            A gap marks the variant: fix them by hand.";
        let r = s.update("tr-jenny", &[]);
        s.fails(&r, &[broken]);
        s.same_merged(TWICE, &invalid);
        let r = s.normal("tr-jenny", &[]);
        s.fails(&r, &[broken]);
        s.no_result(&r, "script/twice/perturbation/upper/rust/echo");
        s.edit(
            TWICE,
            "remove upper's empty delete",
            drop_sections("perturbation/upper/rust/delete"),
        );
        let r = s.normal("tr-jenny", &[]);
        s.passes(&r);

        // looped's variant, marked, and a base that errs, which looped
        // declines. The update fails on the change and leaves the variant's
        // inputs, which its hypercases read, in place of a declined section.
        s.restore_merged(TWICE, &marked, "upper's variant as upper made it");
        s.edit(
            TWICE,
            "mark looped's variant, and make the base err, so looped declines it",
            |a| {
                set(
                    "gaps",
                    "perturbation/looped/rust * looped makes a variant of a base that errs. Waits on sheets#12.\n",
                )(a);
                insert("in/do/error", "A1 -> B1 -> A1: cycle\n", "out/")(a);
                insert("flaws", "circular\n", "out/")(a);
            },
        );
        let declines = "script/twice/perturbation/looped/rust: Adds do/error and resolve/error, so echo and resolve err as on a cycle.\n\
            gaps, line 1, marks the variant: \"perturbation/looped/rust * looped makes a variant of a base that errs. Waits on sheets#12.\"\n\
            Its committed files record today's behavior, and looped now gives different ones:\n\
            perturbation/looped/declined is new\n\
            perturbation/looped/in/do/error is no longer made\n\
            perturbation/looped/in/resolve/error is no longer made\n";
        let r = s.update("perturbations", &[]);
        s.fails(&r, &[declines]);
        s.has_sections(
            TWICE,
            &[("perturbation/looped/rust/in/do/error", "A1 -> A1: cycle\n")],
            &["perturbation/looped/rust/declined"],
        );
        let r = s.normal("perturbations", &[]);
        s.fails(&r, &[declines]);
        s.result(
            &r,
            "script/twice/perturbation/looped/rust/echo",
            Status::Pass,
        );

        // Without the variant's sections, the update records that looped
        // declines the base, and leaves that in place after.
        s.edit(
            TWICE,
            "delete looped's variant's sections",
            drop_sections("perturbation/looped/rust/"),
        );
        let r = s.update("perturbations", &[]);
        s.passes(&r);
        s.has_sections(
            TWICE,
            &[(
                "perturbation/looped/rust/declined",
                "the base's do/ tree already errs\n",
            )],
            &["perturbation/looped/rust/in/"],
        );
        let r = s.normal("perturbations", &[]);
        s.passes(&r);
        let recorded = s.merged(TWICE);
        let r = s.update("perturbations", &[]);
        s.passes(&r);
        s.same_merged(TWICE, &recorded);

        // The archive records that looped declines a base that doesn't err,
        // and a gap marks the variant: looped makes it. The update fails on
        // the change, and leaves the declined section in place; once the
        // line is gone, it writes the variant.
        s.restore_merged(
            TWICE,
            &marked,
            "upper's variant as upper made it, and a base that doesn't err",
        );
        s.edit(
            TWICE,
            "mark looped's variant, and record that looped declines the base, in place of the variant",
            |a| {
                set(
                    "gaps",
                    "perturbation/looped/rust * looped makes a variant of a base that errs. Waits on sheets#12.\n",
                )(a);
                drop_sections("perturbation/looped/rust/")(a);
                insert(
                    "perturbation/looped/rust/declined",
                    "the base's do/ tree already errs\n",
                    "perturbation/upper/rust/",
                )(a);
            },
        );
        let makes = "script/twice/perturbation/looped/rust: Adds do/error and resolve/error, so echo and resolve err as on a cycle.\n\
            gaps, line 1, marks the variant: \"perturbation/looped/rust * looped makes a variant of a base that errs. Waits on sheets#12.\"\n\
            Its committed files record today's behavior, and looped now gives different ones:\n\
            perturbation/looped/in/do/error is new\n\
            perturbation/looped/in/resolve/error is new\n\
            perturbation/looped/declined is no longer made\n";
        let r = s.update("perturbations", &[]);
        s.fails(&r, &[makes]);
        s.has_sections(
            TWICE,
            &[(
                "perturbation/looped/rust/declined",
                "the base's do/ tree already errs\n",
            )],
            &["perturbation/looped/rust/in/"],
        );
        let r = s.normal("perturbations", &[]);
        s.fails(&r, &[makes]);
        s.edit(TWICE, "remove the line", drop_sections("gaps"));
        let r = s.update("perturbations", &[]);
        s.passes(&r);
        s.has_sections(
            TWICE,
            &[("perturbation/looped/rust/in/do/error", "A1 -> A1: cycle\n")],
            &["perturbation/looped/rust/declined"],
        );
        let r = s.normal("perturbations", &[]);
        s.passes(&r);
        s.done();
    });
}

/// TestPerturbationMorphisms: a morphism is a test on every variant too:
/// resolve errs on each of looped's variants, which give circular, and
/// the input stops at parse, on a variant it errs on, before the hypercases
/// past it.
#[test]
fn test_perturbation_morphisms() {
    run("TestPerturbationMorphisms", || {
        let mut s = sandbox("TestPerturbationMorphisms", "perturbations");
        s.remove_archive("testdata/script/errs.txtar", "");
        s.remove_archive("testdata/script/garbled.txtar", "");
        s.edit(TWICE, "a hand-written variant parse errs on", |a| {
            set("variant/bad/about", "parse errs on the variant.\n")(a);
            set("variant/bad/flaws", "malformed\n")(a);
            set("variant/bad/in/parse/error", "A1: not a number\n")(a);
        });
        let r = s.update("tr-ladder", &[]);
        s.passes(&r);
        s.contains(
            &r,
            &["script/twice/variant/bad: the input stopped at parse, on resolve's path, where the morphism returned an error, so it has no product for the input."],
        );
        s.has_sections(
            TWICE,
            &[
                ("variant/bad/out/parse/rust/error.txt", "A1: not a number\n"),
                (
                    "perturbation/looped/rust/out/resolve/rust/error.txt",
                    "A1 -> A1: cycle\n",
                ),
                ("out/parse/rust/inputs", ""),
                ("out/resolve/rust/inputs", ""),
                ("perturbation/upper/rust/out/parse/rust/inputs", ""),
                ("perturbation/upper/rust/out/resolve/rust/inputs", ""),
            ],
            &["perturbation/upper/rust/out/", "out/"],
        );
        let r = s.normal("tr-ladder", &[]);
        s.passes(&r);
        s.done();
    });
}

/// TestPerturbationExpectedErrors: a perturbation's variant states what the
/// perturbation gives and keeps, so a failure of a test that read the
/// variant's flaws says what the variant states, and names the
/// perturbation's jenny, Gives and Keeps, where a hypercase's names its
/// flaws.
#[test]
fn test_perturbation_expected_errors() {
    run("TestPerturbationExpectedErrors", || {
        let mut s = sandbox("TestPerturbationExpectedErrors", "perturbations");
        let r = s.update("tr-flaws", &[]);
        s.fails(
            &r,
            &[
                "script/twice/perturbation/looped/rust: Adds do/error and resolve/error, so echo and resolve err as on a cycle.\n    echo: Does what the input's do/ tree says.\n    echo failed:\n      an error, and the input states none of circular, dangling: A1 -> A1: cycle\n    The variant states what looped gives, and each flaw it keeps that the base states. Here, that is nothing.\n    Fix the code or the test, or looped's jenny, Gives or Keeps.",
                "script/twice/perturbation/upper/rust: Uppercases every file under do/out/.\n    echo: Does what the input's do/ tree says.\n    echo failed:\n      no error, and the input states one of circular, dangling\n    The variant states what upper gives, and each flaw it keeps that the base states. Here, that is circular.\n    Fix the code or the test, or upper's jenny, Gives or Keeps.",
            ],
        );
        s.lacks(&r, &["the input's flaws", "state the flaw on the input"]);
        s.done();
    });
}

/// TestPerturbationsShared: one package owns each perturbation, and writes and
/// judges its variants' inputs. Every package that runs the type runs each
/// variant's hypercases: an update on what the perturbation makes, and a normal
/// run on the committed inputs.
#[test]
fn test_perturbations_shared() {
    run("TestPerturbationsShared", || {
        let mut s = sandbox("TestPerturbationsShared", "perturbations");
        s.write_package_tests("b", "a package b over the corpus");
        let r = s.update("perturbations", &[]);
        s.passes(&r);
        let r = s.run("b", "tr-b", true, &[]);
        s.passes(&r);
        s.has_sections(
            TWICE,
            &[
                (
                    "perturbation/upper/rust/out/copy/rust/values.txt",
                    "A1 SIX\n",
                ),
                (
                    "perturbation/looped/rust/out/copy/rust/error.txt",
                    "A1 -> A1: cycle\n",
                ),
            ],
            &[],
        );
        let r = s.normal("perturbations", &[]);
        s.passes(&r);
        let r = s.run("b", "tr-b", false, &[]);
        s.passes(&r);

        s.edit(
            TWICE,
            "edit upper's input by hand",
            set("perturbation/upper/rust/in/do/out/values.txt", "A1 SEVEN\n"),
        );
        let b = s.run("b", "tr-b", false, &[]);
        s.fails(
            &b,
            &[
                "perturbation/upper/out/copy/values.txt differs (-golden +got):",
                "A hypercase of the variant failed, and the committed inputs for upper's variant, which a normal run reads, differ from what upper makes now:\nperturbation/upper/in/do/out/values.txt differs (-committed +made):\n- A1 SEVEN\n+ A1 SIX\nThe workspace's update, FIXTURE_UPDATE_GOLDEN=1 cargo test --workspace, rewrites them, in the package that owns upper.",
            ],
        );
        s.lacks(&b, &["differs from its committed inputs"]);
        // b's update runs the hypercases on what upper makes, and leaves the inputs
        // to upper's owner, so b's normal run fails until the owner's update
        // rewrites them.
        let r = s.run("b", "tr-b", true, &[]);
        s.passes(&r);
        s.has_sections(
            TWICE,
            &[
                ("perturbation/upper/rust/in/do/out/values.txt", "A1 SEVEN\n"),
                (
                    "perturbation/upper/rust/out/copy/rust/values.txt",
                    "A1 SIX\n",
                ),
            ],
            &[],
        );
        let r = s.run("b", "tr-b", false, &[]);
        s.fails(
            &r,
            &["perturbation/upper/out/copy/values.txt differs (-golden +got):"],
        );
        let r = s.update("perturbations", &[]);
        s.passes(&r);
        let r = s.run("b", "tr-b", false, &[]);
        s.passes(&r);
        s.done();
    });
}

/// The child runs of the root package's and b's updates, at once.
fn both(root: &'static str, b: &'static str) -> [ChildRun<'static>; 2] {
    [
        ChildRun {
            pkg: ".",
            registration: root,
            update: true,
        },
        ChildRun {
            pkg: "b",
            registration: b,
            update: true,
        },
    ]
}

/// TestPerturbationJennyChanges: when a perturbation's jenny changes, every
/// package's update runs the hypercases on the variant it now makes, so the
/// workspace's update settles in one pass, in either order or at once.
/// Another package's update alone leaves its normal run failing on the
/// inputs the archive holds, and the failure names the workspace's update.
#[test]
fn test_perturbation_jenny_changes() {
    run("TestPerturbationJennyChanges", || {
        let mut s = sandbox("TestPerturbationJennyChanges", "perturbations");
        s.write_package_tests("b", "a package b over the corpus");
        let r = s.update("perturbations", &[]);
        s.passes(&r);
        let r = s.run("b", "tr-b", true, &[]);
        s.passes(&r);
        let before = s.merged(TWICE);

        // upper's jenny now doubles what it uppercases. b's update alone
        // writes its hypercases on what upper makes, and b's normal run, on the
        // committed inputs, fails and names the workspace's update.
        let r = s.run("b", "tr-b-jenny", true, &[]);
        s.passes(&r);
        s.has_sections(
            TWICE,
            &[
                ("perturbation/upper/rust/in/do/out/values.txt", "A1 SIX\n"),
                (
                    "perturbation/upper/rust/out/copy/rust/values.txt",
                    "A1 SIX\nA1 SIX\n",
                ),
            ],
            &[],
        );
        let r = s.run("b", "tr-b-jenny", false, &[]);
        s.fails(
        &r,
        &[
            "perturbation/upper/out/copy/values.txt differs (-golden +got):",
            "A hypercase of the variant failed, and the committed inputs for upper's variant, which a normal run reads, differ from what upper makes now:\nperturbation/upper/in/do/out/values.txt differs (-committed +made):\n  A1 SIX\n+ A1 SIX\nThe workspace's update, FIXTURE_UPDATE_GOLDEN=1 cargo test --workspace, rewrites them, in the package that owns upper.",
        ],
    );
        // The rest of the workspace's update, the owner's, settles it.
        let r = s.update("tr-jenny", &[]);
        s.passes(&r);
        s.has_sections(
            TWICE,
            &[
                (
                    "perturbation/upper/rust/in/do/out/values.txt",
                    "A1 SIX\nA1 SIX\n",
                ),
                (
                    "perturbation/upper/rust/out/echo/rust/values.txt",
                    "A1 SIX\nA1 SIX\n",
                ),
                (
                    "perturbation/upper/rust/out/copy/rust/values.txt",
                    "A1 SIX\nA1 SIX\n",
                ),
            ],
            &[],
        );
        let settled = s.merged(TWICE);
        let r = s.normal("tr-jenny", &[]);
        s.passes(&r);
        let r = s.run("b", "tr-b-jenny", false, &[]);
        s.passes(&r);

        // From before the change, one pass of the workspace's update settles
        // it with the owner first too, and with both at once.
        s.restore_merged(
            TWICE,
            &before,
            "restore the archive from before the jenny changed",
        );
        let r = s.update("tr-jenny", &[]);
        s.passes(&r);
        // The owner's update alone rewrites the inputs, so its normal run,
        // which reads them, passes.
        let r = s.normal("tr-jenny", &[]);
        s.passes(&r);
        let r = s.run("b", "tr-b-jenny", true, &[]);
        s.passes(&r);
        s.same_merged(TWICE, &settled);
        s.restore_merged(
            TWICE,
            &before,
            "restore the archive from before the jenny changed",
        );
        for r in s.parallel(&both("tr-jenny", "tr-b-jenny")) {
            s.passes(&r);
        }
        s.same_merged(TWICE, &settled);
        // A further pass changes nothing.
        let r = s.update("tr-jenny", &[]);
        s.passes(&r);
        let r = s.run("b", "tr-b-jenny", true, &[]);
        s.passes(&r);
        s.same_merged(TWICE, &settled);
        let r = s.normal("tr-jenny", &[]);
        s.passes(&r);
        let r = s.run("b", "tr-b-jenny", false, &[]);
        s.passes(&r);
        s.done();
    });
}

/// TestPerturbationJennyKnownGap: a known gap is the exception to one pass of
/// the workspace's update settling a jenny's change. No update writes it, so
/// when the change moves its output, every update of the package that owns its
/// test fails on it, and so does each of that package's normal runs once the
/// perturbation's owner has rewritten the inputs. Before that, the hypercase reads
/// the old inputs, and that package's run of the known gap passes, while the
/// perturbation owner's normal run fails on the inputs, which differ from what
/// the perturbation makes. It fails until a person deletes its files, or fixes
/// its test and removes its gap, and then the package that owns its test runs
/// its update, which writes the hypercase, and removes the failure file of one whose
/// test passes. Until then, that package's normal run still fails on it, since
/// no other package's update writes it.
#[test]
fn test_perturbation_jenny_known_gap() {
    run("TestPerturbationJennyKnownGap", || {
        let mut s = sandbox("TestPerturbationJennyKnownGap", "perturbations");
        s.remove_archive(
            "testdata/script/errs.txtar",
            "leave twice, whose known gaps this follows",
        );
        s.remove_archive(
            "testdata/script/garbled.txtar",
            "leave twice, whose known gaps this follows",
        );
        s.write_package_tests("b", "a package b over the corpus");
        s.edit(
            TWICE,
            "mark upper's hypercases of echo and copy, whose tests fail on what upper makes",
            |a| {
                insert("in/do/fail-on/copy", "SIX\n", "in/do/out/")(a);
                insert("in/do/fail-on/echo", "SIX\n", "in/do/out/")(a);
                insert(
                    "gaps",
                    "perturbation/upper/rust echo/rust Waits on sheets#9.\nperturbation/upper/rust copy/rust Waits on sheets#10.\n",
                    "out/",
                )(a);
            },
        );
        let r = s.update("perturbations", &[]);
        s.passes(&r);
        let r = s.run("b", "tr-b", true, &[]);
        s.passes(&r);
        s.has_sections(
            TWICE,
            &[
                (
                    "perturbation/upper/rust/out/echo/rust/failure",
                    "values.txt contains SIX\n",
                ),
                (
                    "perturbation/upper/rust/out/copy/rust/failure",
                    "values.txt contains SIX\n",
                ),
            ],
            &["out/echo/rust/failure", "out/copy/rust/failure"],
        );
        let r = s.normal("perturbations", &[]);
        s.passes(&r);
        let r = s.run("b", "tr-b", false, &[]);
        s.passes(&r);

        // upper's jenny now doubles what it uppercases. b's update fails on
        // its known gap, and b's normal run, on the old inputs, passes it.
        let known = |test: &str, line: &str| {
            format!(
                "script/twice/perturbation/upper/rust: Uppercases every file under do/out/.\n    {test}: Does what the input's do/ tree says.\n    gaps, line {line}, marks the hypercase: \"perturbation/upper/rust {} Waits on sheets#",
                rust_test(test)
            )
        };
        let r = s.run("b", "tr-b-jenny", true, &[]);
        s.fails(&r, &[&known("copy", "2")]);
        let r = s.run("b", "tr-b-jenny", false, &[]);
        s.passes(&r);
        s.result(
            &r,
            "script/twice/perturbation/upper/rust/copy",
            Status::Pass,
        );
        // The owner's normal run, on the old inputs too, passes its known
        // gap, and fails on the inputs.
        let r = s.normal("tr-jenny", &[]);
        s.fails(
            &r,
            &["upper's variant of the base differs from its committed inputs:"],
        );
        s.result(
            &r,
            "script/twice/perturbation/upper/rust/echo",
            Status::Pass,
        );
        s.lacks(&r, &["marks the hypercase: \""]);

        // The owner's update rewrites the inputs, and leaves its known gap.
        let r = s.update("tr-jenny", &[]);
        s.fails(&r, &[&known("echo", "1")]);
        s.has_sections(
            TWICE,
            &[
                (
                    "perturbation/upper/rust/in/do/out/values.txt",
                    "A1 SIX\nA1 SIX\n",
                ),
                (
                    "perturbation/upper/rust/out/echo/rust/values.txt",
                    "A1 SIX\n",
                ),
                (
                    "perturbation/upper/rust/out/copy/rust/values.txt",
                    "A1 SIX\n",
                ),
            ],
            &[],
        );
        let r = s.update("tr-jenny", &[]);
        s.fails(&r, &[&known("echo", "1")]);
        let r = s.normal("tr-jenny", &[]);
        s.fails(&r, &[&known("echo", "1")]);
        let r = s.run("b", "tr-b-jenny", false, &[]);
        s.fails(&r, &[&known("copy", "2")]);

        // A person deletes echo's known gap alone. The root package's
        // normal run fails on the input, and b's update, which fails on its own
        // known gap, leaves echo's unwritten too.
        let echo_missing = "echo: Does what the input's do/ tree says.\n    perturbation/upper/out/echo/failure has no golden.\n    Run FIXTURE_UPDATE_GOLDEN=1 cargo test --workspace to write it, and read it before committing.\n    perturbation/upper/out/echo/inputs has no golden.\n    Run FIXTURE_UPDATE_GOLDEN=1 cargo test --workspace to write it, and read it before committing.\n    perturbation/upper/out/echo/outcome has no golden.\n    Run FIXTURE_UPDATE_GOLDEN=1 cargo test --workspace to write it, and read it before committing.\n    perturbation/upper/out/echo/values.txt has no golden.";
        let both_gaps = s.merged(TWICE);
        s.edit(
            TWICE,
            "delete upper's known gap of echo",
            drop_sections("perturbation/upper/rust/out/echo/rust/"),
        );
        let r = s.normal("tr-jenny", &[]);
        s.fails(&r, &[echo_missing]);
        let r = s.run("b", "tr-b-jenny", true, &[]);
        s.fails(&r, &[&known("copy", "2")]);
        s.has_sections(TWICE, &[], &["perturbation/upper/rust/out/echo/rust/"]);
        s.restore_merged(TWICE, &both_gaps, "restore echo's known gap");

        // A person deletes echo's known gap, and fixes copy's test and
        // removes its gap, so no package's update fails on a known
        // gap. Each package's normal run fails on its own hypercase until its
        // update writes it, and the other package's update, which passes,
        // leaves that hypercase as it is: first with the root package's update
        // first, then with b's. b's update removes copy's failure file.
        s.edit(
            TWICE,
            "delete upper's known gap of echo, and close copy's gap",
            |a| {
                drop_sections("perturbation/upper/rust/out/echo/rust/")(a);
                drop_sections("in/do/fail-on/copy")(a);
                set(
                    "gaps",
                    "perturbation/upper/rust echo/rust Waits on sheets#9.\n",
                )(a);
            },
        );
        let edited = s.merged(TWICE);
        let copy_differs =
            "perturbation/upper/out/copy/values.txt differs (-golden +got):";
        let r = s.normal("tr-jenny", &[]);
        s.fails(&r, &[echo_missing]);
        let r = s.run("b", "tr-b-jenny", false, &[]);
        s.fails(&r, &[copy_differs]);
        let r = s.update("tr-jenny", &[]);
        s.passes(&r);
        s.has_sections(
            TWICE,
            &[
                (
                    "perturbation/upper/rust/out/echo/rust/values.txt",
                    "A1 SIX\nA1 SIX\n",
                ),
                (
                    "perturbation/upper/rust/out/copy/rust/values.txt",
                    "A1 SIX\n",
                ),
            ],
            &[],
        );
        let r = s.run("b", "tr-b-jenny", false, &[]);
        s.fails(&r, &[copy_differs]);
        let r = s.run("b", "tr-b-jenny", true, &[]);
        s.passes(&r);
        s.has_sections(
            TWICE,
            &[(
                "perturbation/upper/rust/out/copy/rust/values.txt",
                "A1 SIX\nA1 SIX\n",
            )],
            &["perturbation/upper/rust/out/copy/rust/failure"],
        );
        let r = s.normal("tr-jenny", &[]);
        s.passes(&r);
        let r = s.run("b", "tr-b-jenny", false, &[]);
        s.passes(&r);

        s.restore_merged(
            TWICE,
            &edited,
            "restore the edited archive, for b's update first",
        );
        let r = s.run("b", "tr-b-jenny", true, &[]);
        s.passes(&r);
        s.has_sections(
            TWICE,
            &[(
                "perturbation/upper/rust/out/copy/rust/values.txt",
                "A1 SIX\nA1 SIX\n",
            )],
            &[
                "perturbation/upper/rust/out/echo/rust/",
                "perturbation/upper/rust/out/copy/rust/failure",
            ],
        );
        let r = s.normal("tr-jenny", &[]);
        s.fails(&r, &[echo_missing]);
        let r = s.update("tr-jenny", &[]);
        s.passes(&r);
        s.has_sections(
            TWICE,
            &[(
                "perturbation/upper/rust/out/echo/rust/values.txt",
                "A1 SIX\nA1 SIX\n",
            )],
            &[],
        );
        let r = s.normal("tr-jenny", &[]);
        s.passes(&r);
        let r = s.run("b", "tr-b-jenny", false, &[]);
        s.passes(&r);
        s.done();
    });
}

/// TestPerturbationStaleInputs: another package's normal run on a variant
/// whose committed inputs differ from what its perturbation makes notes it
/// once for the variant, however a hypercase fails: here a test that fails, a
/// probe that says no with no reason, and a known gap. The variant's note
/// says what an update does with the inputs, and each hypercase's own note what
/// it does with the hypercase, which it runs on what the perturbation makes,
/// whether or not a gap marks it, so the variant's note names no
/// hypercase.
#[test]
fn test_perturbation_stale_inputs() {
    run("TestPerturbationStaleInputs", || {
        let mut s = sandbox("TestPerturbationStaleInputs", "perturbations");
        s.write_package_tests("b", "a package b over the corpus");
        let r = s.update("perturbations", &[]);
        s.passes(&r);
        let r = s.run("b", "tr-b", true, &[]);
        s.passes(&r);
        let settled = s.merged(TWICE);
        let restaged = "FIXTURE_UPDATE_GOLDEN=1 cargo test --workspace runs copy on another value than this run: it runs the variant on what upper makes now, where a normal run reads the variant's committed inputs. Run it, fix what it reports, and read the diff before committing.";

        s.edit(
            TWICE,
            "add a fatal instruction to upper's input by hand",
            insert(
                "perturbation/upper/rust/in/do/fatal",
                "stop\n",
                "perturbation/upper/rust/in/do/out/",
            ),
        );
        let r = s.run("b", "tr-b", false, &[]);
        s.fails(
            &r,
            &[
                &format!("copy failed:\n  stop\n{restaged}"),
                "A hypercase of the variant failed, and the committed inputs for upper's variant, which a normal run reads, differ from what upper makes now:\nperturbation/upper/in/do/fatal is no longer made\nThe workspace's update, FIXTURE_UPDATE_GOLDEN=1 cargo test --workspace, rewrites them, in the package that owns upper.",
            ],
        );

        s.restore_merged(TWICE, &settled, "restore the settled archive");
        let r = s.run("b", "tr-b-probe", true, &[]);
        s.passes(&r);
        s.edit(
            TWICE,
            "add an empty probe instruction to upper's input by hand",
            insert(
                "perturbation/upper/rust/in/do/probe",
                "",
                "perturbation/upper/rust/out/",
            ),
        );
        let r = s.run("b", "tr-b-probe", false, &[]);
        s.fails(
            &r,
            &[
                "copy's probe said the input isn't for it, and gave no reason.",
                "A hypercase of the variant failed, and the committed inputs for upper's variant, which a normal run reads, differ from what upper makes now:\nperturbation/upper/in/do/probe is no longer made\nThe workspace's update, FIXTURE_UPDATE_GOLDEN=1 cargo test --workspace, rewrites them, in the package that owns upper.",
            ],
        );

        // A known gap's own note says the update runs it on what upper
        // makes.
        s.restore_merged(TWICE, &settled, "restore the settled archive");
        s.edit(
            TWICE,
            "mark upper's hypercase of copy, whose test fails on what upper makes, and delete its files",
            |a| {
                insert("in/do/fail-on/copy", "A1\n", "in/do/out/")(a);
                insert(
                    "gaps",
                    "perturbation/upper/rust copy/rust Waits on sheets#9.\n",
                    "out/",
                )(a);
                drop_sections("perturbation/upper/rust/out/copy/rust/")(a);
            },
        );
        let r = s.run("b", "tr-b", true, &[]);
        s.passes(&r);
        s.edit(
            TWICE,
            "edit upper's input by hand",
            set("perturbation/upper/rust/in/do/out/values.txt", "A1 SEVEN\n"),
        );
        let rewrites = "The workspace's update, FIXTURE_UPDATE_GOLDEN=1 cargo test --workspace, rewrites them, in the package that owns upper. If no package owns upper, no update rewrites the inputs.";
        let r = s.run("b", "tr-b", false, &[]);
        s.fails(
            &r,
            &[
                &format!("gaps, line 1, marks the hypercase: \"perturbation/upper/rust copy/rust Waits on sheets#9.\"\nIts committed files record today's behavior, and the run now produces different ones:\nperturbation/upper/out/copy/values.txt differs (-committed +got):\n- A1 SIX\n+ A1 SEVEN\n{restaged}"),
                &format!("A hypercase of the variant failed, and the committed inputs for upper's variant, which a normal run reads, differ from what upper makes now:\nperturbation/upper/in/do/out/values.txt differs (-committed +made):\n- A1 SEVEN\n+ A1 SIX\n{rewrites}"),
            ],
        );
        s.lacks(&r, &["known gaps", "copy's"]);

        // Only the hypercases that failed are noted: not a known gap that passes.
        s.restore_merged(TWICE, &settled, "restore the settled archive");
        s.edit(
            TWICE,
            "mark upper's hypercase of keep, whose test fails on what upper makes",
            |a| {
                insert("in/do/fail-on/keep", "A1\n", "in/do/out/")(a);
                insert(
                    "gaps",
                    "perturbation/upper/rust keep/rust Waits on sheets#10.\n",
                    "out/",
                )(a);
            },
        );
        let r = s.run("b", "tr-b-keep", true, &[]);
        s.passes(&r);
        s.edit(
            TWICE,
            "mark upper's hypercase of copy too, and add a probe instruction to upper's input by hand",
            |a| {
                set(
                    "gaps",
                    "perturbation/upper/rust copy/rust Waits on sheets#9.\nperturbation/upper/rust keep/rust Waits on sheets#10.\n",
                )(a);
                insert(
                    "perturbation/upper/rust/in/do/probe",
                    "not for copy\n",
                    "perturbation/upper/rust/out/",
                )(a);
            },
        );
        let r = s.run("b", "tr-b-keep", false, &[]);
        s.fails(
            &r,
            &[
                "gaps, line 1, marks the hypercase, and copy's probe says the input isn't for it: not for copy",
                rewrites,
            ],
        );
        s.lacks(&r, &["keep:"]);
        if r.status("script/twice/perturbation/upper/rust/keep") == Some(Status::Fail) {
            s.error("script/twice/perturbation/upper/keep fails, and shouldn't");
        }
        s.done();
    });
}

/// TestPerturbationUnowned: a perturbation's variants' inputs are in the
/// harness directory of the package that owns it, so where no package
/// does, none has them: every package runs the variants' hypercases on what the
/// perturbation makes, and the registries disagree, which every normal run
/// says. Here the root package gives its perturbations up, and its update
/// removes their variants' inputs from its harness directory. Inputs a
/// person writes there are a stale entry, which the root package's normal
/// run fails on, b's runs don't read, and the root package's update
/// removes. So it is when the owner dropped the perturbation from Own
/// (TestPerturbationOwnerDropped), once its update runs; until then that
/// package's normal run fails on its registry. With no root-package
/// check registered, the normal run says so all the same
/// (TestPerturbationUnownedNoRootCheck).
#[test]
fn test_perturbation_unowned() {
    run("TestPerturbationUnowned", || {
        let mut s = sandbox("TestPerturbationUnowned", "perturbations");
        s.write_package_tests("b", "a package b over the corpus");
        let r = s.update("perturbations", &[]);
        s.passes(&r);
        let r = s.run("b", "tr-b", true, &[]);
        s.passes(&r);
        // The root package gives up its perturbations, and its update records it.
        let r = s.update("tr-unowned", &[]);
        s.passes(&r);
        s.has_sections(
            TWICE,
            &[],
            &["perturbation/upper/rust/in/", "perturbation/looped/rust/in/"],
        );
        let unowned = "the registries of the workspace-root corpus disagree: the perturbation upper/rust, of testdata/script/, is owned by no package";
        let r = s.normal("tr-unowned", &[]);
        s.fails(&r, &[unowned]);
        let r = s.run("b", "tr-b", false, &[]);
        s.fails(&r, &[unowned]);
        s.result(&r, "script/twice/perturbation/upper/rust/copy", Status::Pass);

        s.edit(
            TWICE,
            "write upper's input by hand",
            set("perturbation/upper/rust/in/do/out/values.txt", "A1 SEVEN\n"),
        );
        let r = s.normal("tr-unowned", &[]);
        s.fails(
            &r,
            &[
                unowned,
                "testdata/hypercase/rust/_top/script/twice.hypercase/perturbation/upper/in/ is left by an update, and no update of the package writes it any longer: the package doesn't own the perturbation upper, so its update writes none of its variants' inputs.",
            ],
        );
        let r = s.run("b", "tr-b", false, &[]);
        s.fails(&r, &[unowned]);
        s.result(&r, "script/twice/perturbation/upper/rust/copy", Status::Pass);
        s.lacks(&r, &["perturbation/upper/out/copy/values.txt differs"]);
        let r = s.update("tr-unowned", &[]);
        s.passes(&r);
        s.has_sections(TWICE, &[], &["perturbation/upper/rust/in/"]);
        s.done();
    });
}

/// TestPerturbationUnownedNoRootCheck: a perturbation no package owns is
/// registries that disagree, and fails every normal run, with no
/// root-package check registered as with one. While the registries
/// disagree, the run says nothing of the missing check. No harness
/// directory has the variant's inputs in either state, and every package
/// runs its hypercases on what the perturbation makes.
#[test]
fn test_perturbation_unowned_no_root_check() {
    run("TestPerturbationUnownedNoRootCheck", || {
        let mut s = sandbox("TestPerturbationUnownedNoRootCheck", "perturbations");
        s.write_package_tests("b", "a package b over the corpus");
        let r = s.update("perturbations", &[]);
        s.passes(&r);
        let r = s.run("b", "tr-b", true, &[]);
        s.passes(&r);
        // The root package gives up its perturbations and the root-package check.
        let r = s.update("tr-unowned-noroot", &[]);
        s.passes(&r);
        let missing = "no rust registry records a root-package check";
        let unowned = "the registries of the workspace-root corpus disagree: the perturbation upper/rust, of testdata/script/, is owned by no package";
        let r = s.normal("tr-unowned-noroot", &[]);
        s.fails(&r, &[unowned]);
        s.lacks(&r, &[missing]);
        let r = s.run("b", "tr-b", false, &[]);
        s.fails(&r, &[unowned]);
        s.result(&r, "script/twice/perturbation/upper/rust/copy", Status::Pass);
        s.lacks(&r, &[missing]);
        s.has_sections(TWICE, &[], &["perturbation/upper/rust/in/"]);

        // The root package registers the check again, and the run reports
        // upper as before.
        let r = s.update("tr-unowned", &[]);
        s.passes(&r);
        let r = s.normal("tr-unowned", &[]);
        s.fails(&r, &[unowned]);
        s.lacks(&r, &[missing]);
        s.has_sections(TWICE, &[], &["perturbation/upper/rust/in/"]);
        s.done();
    });
}

/// A package's file of tests, under its directory, as the sandbox writes
/// it.
fn tests_of(pkg: &str) -> String {
    format!("{pkg}/{PACKAGE_TEST_PATH}")
}

/// TestPerturbationOwnerUntested: a registry in a package with no tests/*.rs
/// file records what no test runs, so the run refuses it, each such
/// registry when two packages lose their tests, and says nothing of the
/// perturbation the registry owns, which no other package owns. An update
/// fails on such a registry not at all: it logs it, writes its outputs, and
/// rewrites no variant's inputs of the perturbation, which the root package
/// doesn't own.
#[test]
fn test_perturbation_owner_untested() {
    run("TestPerturbationOwnerUntested", || {
        let mut s = sandbox("TestPerturbationOwnerUntested", "perturbations");
        s.write_package_tests("b", "a package b over the corpus");
        let r = s.update("tr-owns-looped", &[]);
        s.passes(&r);
        let r = s.run("b", "tr-b-owns", true, &[]);
        s.passes(&r);
        let r = s.normal("tr-owns-looped", &[]);
        s.passes(&r);
        let r = s.run("b", "tr-b-owns", false, &[]);
        s.passes(&r);

        s.remove(&tests_of("b"), "remove b's tests, and leave its registry");
        let refused_b = untested_refusal("testdata/hypercase/rust/b/registry.json");
        let r = s.normal("tr-owns-looped", &[]);
        s.fails(&r, &[&refused_b]);
        s.lacks(&r, &["is owned by no package"]);
        s.edit(
            TWICE,
            "edit upper's input by hand",
            set("perturbation/upper/rust/in/do/out/values.txt", "A1 SEVEN\n"),
        );
        let logged_b =
            update_refusal(&[&format!("testdata/hypercase/rust/b/registry.json: {UNTESTED_WHY}")]);
        let r = s.update("tr-owns-looped", &[]);
        s.passes(&r);
        s.contains(&r, &[&logged_b]);
        s.has_sections(
            TWICE,
            &[("perturbation/upper/rust/in/do/out/values.txt", "A1 SEVEN\n")],
            &[],
        );

        // A second package's registry records it too, and loses its tests.
        s.write_package_tests("c", "a package c over the corpus");
        let r = s.run("c", "tr-b-owns", true, &[]);
        s.passes(&r);
        s.contains(&r, &[&logged_b]);
        s.remove(&tests_of("c"), "remove c's tests, and leave its registry");
        let r = s.normal("tr-owns-looped", &[]);
        s.fails(
            &r,
            &[
                &refused_b,
                &untested_refusal("testdata/hypercase/rust/c/registry.json"),
            ],
        );
        s.lacks(&r, &["is owned by no package"]);
        s.done();
    });
}

/// TestPerturbationListedUntested: of a perturbation that only packages
/// with no tests/*.rs file list, in their corpus types, the run refuses
/// those packages' registries, as it does those of packages that only use
/// a morphism, and reports nothing beyond.
#[test]
fn test_perturbation_listed_untested() {
    run("TestPerturbationListedUntested", || {
        let mut s = sandbox("TestPerturbationListedUntested", "perturbations");
        s.write_package_tests("b", "a package b over the corpus");
        // The root package registers no corpus type, and b lists upper and
        // looped, and owns neither.
        let r = s.update("root-only", &[]);
        s.passes(&r);
        let r = s.run("b", "tr-b", true, &[]);
        s.passes(&r);
        let unowned = "the registries of the workspace-root corpus disagree: the perturbation upper/rust, of testdata/script/, is owned by no package";
        let r = s.normal("root-only", &[]);
        s.fails(&r, &[unowned]);

        s.remove(&tests_of("b"), "remove b's tests, and leave its registry");
        let r = s.normal("root-only", &[]);
        s.fails(&r, &[&untested_refusal("testdata/hypercase/rust/b/registry.json")]);
        s.lacks(
            &r,
            &[
                "is owned by no package",
                "is left by an update",
                "lists a perturbation",
            ],
        );
        s.done();
    });
}

/// TestPerturbationOwnerDropped: a package that drops a perturbation from Own,
/// with no update, leaves its registry recording that it owns it, so every
/// run, which reads the registries, still counts it as the owner. The state
/// reports itself: the package's own normal run fails on its registry, and
/// names the update, which removes the variant's inputs from the package's
/// harness directory, after which every normal run reports the
/// perturbation owned by no package.
#[test]
fn test_perturbation_owner_dropped() {
    run("TestPerturbationOwnerDropped", || {
        let mut s = sandbox("TestPerturbationOwnerDropped", "perturbations");
        s.write_package_tests("b", "a package b over the corpus");
        let r = s.update("tr-owns-looped", &[]);
        s.passes(&r);
        let r = s.run("b", "tr-b-owns", true, &[]);
        s.passes(&r);
        let r = s.normal("tr-owns-looped", &[]);
        s.passes(&r);

        // b drops upper from Own, and runs no update.
        let r = s.run("b", "tr-b", false, &[]);
        s.fails(
            &r,
            &[
                "testdata/hypercase/rust/b/registry.json differs from what the package registers (-committed +registered):",
                "-           \"owned\": true\n+           \"owned\": false",
                "Run FIXTURE_UPDATE_GOLDEN=1 cargo test --workspace to write it, and read the diff before committing.",
            ],
        );
        let r = s.normal("tr-owns-looped", &[]);
        s.passes(&r);
        let r = s.run("b", "tr-b", true, &[]);
        s.passes(&r);
        let r = s.normal("tr-owns-looped", &[]);
        s.fails(
            &r,
            &["the registries of the workspace-root corpus disagree: the perturbation upper/rust, of testdata/script/, is owned by no package"],
        );
        let r = s.run("b", "tr-b", false, &[]);
        s.fails(
            &r,
            &["the registries of the workspace-root corpus disagree: the perturbation upper/rust, of testdata/script/, is owned by no package"],
        );
        s.has_sections(TWICE, &[], &["perturbation/upper/rust/in/"]);
        s.done();
    });
}

/// TestPerturbationOwners: a perturbation no package owns, or two own, and
/// a corpus type two packages list differently, are registries that
/// disagree, which fails the normal run.
#[test]
fn test_perturbation_owners() {
    run("TestPerturbationOwners", || {
        let mut s = sandbox("TestPerturbationOwners", "perturbations");
        s.write_package_tests("b", "a package b over the corpus");
        let r = s.update("tr-unowned", &[]);
        s.passes(&r);
        let r = s.run("b", "tr-b", true, &[]);
        s.passes(&r);
        let r = s.normal("tr-unowned", &[]);
        s.fails(
            &r,
            &[
                &disagree(
                    "the perturbation looped/rust, of testdata/script/, is owned by no package, so nothing writes its variants' inputs, or judges them against what it makes.",
                    "Give it to hypercase.Own in one package that registers its corpus type.",
                ),
                "the registries of the workspace-root corpus disagree: the perturbation upper/rust, of testdata/script/, is owned by no package",
            ],
        );
        let r = s.update("perturbations", &[]);
        s.passes(&r);
        let r = s.run("b", "tr-b-owns", true, &[]);
        s.passes(&r);
        let r = s.normal("perturbations", &[]);
        s.fails(
            &r,
            &[&disagree(
                "the perturbation upper/rust, of testdata/script/, is owned by . and ./b. One package owns each perturbation.",
                "Own it in one of them.",
            )],
        );
        let r = s.run("b", "tr-b-differs", true, &[]);
        s.passes(&r);
        let r = s.normal("perturbations", &[]);
        s.fails(
            &r,
            &[&format!("the registries of the workspace-root corpus disagree: the corpus directory script has two different corpus types:\n  . in rust: {SCRIPT_SPELLING} ({SCRIPT_TYPE}): \"Trees of instructions, under in/<tree>/, that the fixtures' tests follow.\"; the perturbation looped: \"Adds do/error and resolve/error, so echo and resolve err as on a cycle.\", gives [circular], keeps [], with a probe; the perturbation upper: \"Uppercases every file under do/out/.\", gives [], keeps [circular dangling], with a probe\n  ./b in rust: {SCRIPT_SPELLING} ({SCRIPT_TYPE}): \"Trees of instructions, under in/<tree>/, that the fixtures' tests follow.\"; the perturbation looped: \"Adds do/error and resolve/error, so echo and resolve err as on a cycle.\", gives [circular], keeps [], with a probe\n")],
        );
        s.done();
    });
}

/// TestPerturbationFailures: a perturbation that fails on a base, or makes a
/// variant that can't be one, fails in the package that owns it, and is
/// skipped in the others, in their updates and their normal runs.
#[test]
fn test_perturbation_failures() {
    run("TestPerturbationFailures", || {
        let mut s = sandbox("TestPerturbationFailures", "perturbation-failures");
        s.write_package_tests("b", "a package b over the corpus");
        let want = [
            "script/error/perturbation/poke/rust: Adds do/out/p.txt.\n    poke failed on the base: poke: the base is too big\n    Fix its jenny, or make its probe decline such a base.",
            "script/panic/perturbation/poke/rust: Adds do/out/p.txt.\n    poke panicked on the base: boom\n    Fix its jenny.",
            "script/same/perturbation/poke/rust: Adds do/out/p.txt.\n    poke made an input view equal to the base's. A variant changes the base.\n    Make its probe decline such a base.",
            "script/flat/perturbation/poke/rust: Adds do/out/p.txt.\n    poke made a variant with problems of form:\n      perturbation/poke/in/flat: an input belongs in a tree, as perturbation/poke/in/<tree>/<file>",
            "script/nest/perturbation/poke/rust: Adds do/out/p.txt.\n    poke made an input view no file tree holds: it holds tr/nest, and tr/nest/x below it.\n    Fix its jenny.",
            "script/newline/perturbation/poke/rust: Adds do/out/p.txt.\n    poke made a variant with problems of form:\n      \"perturbation/poke/in/do/out/a\\nb.txt\": a packed file can't have a member of that name: it has a newline, which would end the member's header",
            "script/probe-panic/perturbation/poke/rust: Adds do/out/p.txt.\n    poke's probe panicked on the base: probe boom\n    Fix the probe.",
            "script/probe-none/perturbation/poke/rust: Adds do/out/p.txt.\n    poke's probe said the base isn't for it, and gave no reason.\n    Fix the probe: when it says no, it says why.",
            "script/probe-lines/perturbation/poke/rust: Adds do/out/p.txt.\n    poke's probe said the base isn't for it, and \"the base is\\ntoo small\" can't be a declined section's reason: a reason is one line, not empty, with no space at either end\n    Fix the probe.",
        ];
        let r = s.update("poke", &[]);
        s.fails(&r, &want);
        // A member of a packed file is bytes of the length its header gives,
        // so a line shaped like a section marker is a line like any other,
        // and its name is any name, one a Go module can't have as a file's
        // and one that starts with the prefix of hypercase's temp files among
        // them.
        s.result(&r, "script/marker/perturbation/poke/rust/echo", Status::Pass);
        s.result(&r, "script/question/perturbation/poke/rust/echo", Status::Pass);
        s.result(&r, "script/temp/perturbation/poke/rust/echo", Status::Pass);
        let r = s.normal("poke", &[]);
        s.fails(&r, &want);
        s.fails(
            &r,
            &["script/probe-no/perturbation/poke/rust: poke declines the base: the base is too small"],
        );
        for a in ["error", "same", "probe-no"] {
            s.cat_input(&format!("testdata/script/{a}.txtar"));
        }
        // A package that doesn't own the perturbation skips the variant on
        // every failure, in its update and in its normal run, and leaves the
        // owner to report why.
        let skipped: Vec<String> = [
            "error",
            "panic",
            "same",
            "flat",
            "nest",
            "newline",
            "probe-panic",
            "probe-none",
            "probe-lines",
        ]
        .iter()
        .map(|a| {
            format!(
                "script/{a}/{}: the perturbation poke failed on the base, and the package that owns it reports why.",
                InputId::perturbation("poke", LANG.rust)
            )
        })
        .collect();
        let skipped: Vec<&str> = skipped.iter().map(String::as_str).collect();
        for update in [true, false] {
            let b = s.run("b", "poke-b", update, &[]);
            s.passes(&b);
            s.contains(&b, &skipped);
        }
        s.done();
    });
}

/// Go's tr-bare and tr-use are refusals of misuses that don't compile
/// here, as hypercase's compile_fail doctests show, and rules of the
/// rewrite table drop their runs from the transcript.
#[test]
fn test_perturbation_refusals() {
    run("TestPerturbationRefusals", || {
        let mut s = sandbox("TestPerturbationRefusals", "perturbations");
        let reserved = |kind: &str, name: &str| {
            format!(
                "hypercase: the {kind} name {name} is reserved: an input's subtests name its variants variant/<name> and perturbation/<name>/<lang>. Rename the {kind}."
            )
        };
        for (reg, want) in [
            (
                "tr-own-twice",
                "hypercase: the perturbation looped is given to hypercase.Own twice. Own it once.".to_owned(),
            ),
            (
                "tr-bad-name",
                "hypercase: the name breaks the naming rule".to_owned(),
            ),
            (
                "tr-two-names",
                format!("hypercase: the corpus type {SCRIPT_TYPE} lists two perturbations named looped. Perturbation names are unique per corpus type; rename one."),
            ),
            (
                "tr-no-jenny",
                format!("hypercase: the perturbation looped, of the corpus type {SCRIPT_TYPE}, has no Jenny. Give it the jenny that makes its variant's input view from the base's."),
            ),
            (
                "tr-gives-keeps",
                "hypercase: the perturbation looped both gives and keeps circular. Every variant has a flaw the perturbation gives: list it in Gives alone.".to_owned(),
            ),
            (
                "tr-gives-twice",
                "hypercase: the perturbation looped gives circular twice. List each flaw once.".to_owned(),
            ),
            (
                "tr-keeps-twice",
                "hypercase: the perturbation upper keeps dangling twice. List each flaw once.".to_owned(),
            ),
            ("suite-variant", reserved("suite", "variant")),
            ("suite-perturbation", reserved("suite", "perturbation")),
            ("morphism-variant", reserved("morphism", "variant")),
            ("morphism-perturbation", reserved("morphism", "perturbation")),
        ] {
            let r = s.normal(reg, &[]);
            s.fails(&r, &[&want]);
            s.no_results(&r);
        }
        s.done();
    });
}

/// TestPerturbationRelations: what relates a perturbation to the rest of the
/// registrations is checked once the registration is built, before any
/// hypercase runs.
#[test]
fn test_perturbation_relations() {
    run("TestPerturbationRelations", || {
        let mut s = sandbox("TestPerturbationRelations", "perturbations");
        for (reg, want) in [
            (
                "tr-own-unlisted",
                format!(
                    "the package owns the perturbation upper, and the corpus type {SCRIPT_TYPE} lists no perturbation of that name.\nList the perturbation in the type's Perturbations, or remove it from hypercase.Own."
                ),
            ),
            (
                "tr-own-no-type",
                format!(
                    "the package owns the perturbation looped, of the corpus type {SCRIPT_TYPE}, and registers no such corpus type.\nRegister the corpus type, which lists the perturbation in its Perturbations."
                ),
            ),
            (
                "tr-own-differs",
                format!(
                    "the package owns a perturbation named looped that differs from the one the corpus type {SCRIPT_TYPE} lists.\nOwn the declaration the type lists: declare the perturbation once, and use that declaration in both places."
                ),
            ),
            (
                "tr-unregistered-gives",
                format!(
                    "the perturbation looped, of the corpus type {SCRIPT_TYPE}, gives circular, and the package registers no flaw of that name.\nRegister the flaw, or remove it from looped's Gives."
                ),
            ),
            (
                "tr-unregistered-keeps",
                format!(
                    "the perturbation upper, of the corpus type {SCRIPT_TYPE}, keeps circular, and the package registers no flaw of that name.\nRegister the flaw, or remove it from upper's Keeps."
                ),
            ),
            (
                "tr-other-description",
                format!(
                    "the perturbation upper, of the corpus type {SCRIPT_TYPE}, keeps a flaw named circular, which the package registers with another description.\nKeep one declaration of circular, with one description: register it, and list it in upper's Keeps."
                ),
            ),
            (
                "tr-other-gives",
                format!(
                    "the perturbation looped, of the corpus type {SCRIPT_TYPE}, gives a flaw named circular, which the package registers with another description.\nKeep one declaration of circular, with one description: register it, and list it in looped's Gives."
                ),
            ),
        ] {
            let r = s.normal(reg, &[]);
            s.fails(&r, &[&want, "No test runs until the registrations agree."]);
            s.no_result(&r, "script");
        }
        // A perturbation with no description fails the run, and its
        // variants run.
        let r = s.normal("tr-no-description", &[]);
        s.fails(
        &r,
        &[&format!("the perturbation looped, of the corpus type {SCRIPT_TYPE}, has no description.\nAdd one: it says what the perturbation changes, in prose, and it describes each variant the perturbation makes.")],
    );
        s.result(
            &r,
            "script/twice/perturbation/looped/rust/echo",
            Status::Fail,
        );
        s.done();
    });
}

/// TestSharedGapsRanNothing: a hand-written variant's hypercase that a variant/*
/// line marks by its committed failure stays marked when its test no
/// longer runs, as everything that reads the archive sees it: where its
/// probe skips it, the run fails the hypercase as one a gap marks and
/// that ran nothing, and an update leaves its files as they are.
#[test]
fn test_shared_gaps_ran_nothing() {
    run("TestSharedGapsRanNothing", || {
        let mut s = sandbox("TestSharedGapsRanNothing", "probes");
        let negative = "testdata/script/negative.txtar";
        s.write(
            negative,
            b"A1 is a negative number, on which echo errs.
-- in/do/error --
A1: unexpected \"-\"
-- gaps --
echo/rust A negative number is valid. Waits on sheets#3.
variant/* echo/rust A negative number is valid. Waits on sheets#3.
-- variant/doubled/about --
B1 doubles A1, and echo errs on A1 as on the base.
-- variant/doubled/in/do/out/b.txt --
b1 is twice a1
",
            "a base whose gap its variant shares",
        );
        let only: &[&str] = &["script/negative/"];
        let r = s.update("probe", only);
        s.result(&r, "script/negative/variant/doubled/echo", Status::Pass);
        s.has_sections(
            negative,
            &[(
                "variant/doubled/out/echo/rust/failure",
                "an error, and the input states none of circular: A1: unexpected \"-\"\n",
            )],
            &[],
        );
        s.edit(
            negative,
            "doubled's probe now skips its hypercase",
            insert(
                "variant/doubled/in/do/probe",
                "B1 doubles nothing yet\n",
                "variant/doubled/in/do/out/",
            ),
        );
        let marked = "script/negative/variant/doubled: B1 doubles A1, and echo errs on A1 as on the base.\n    echo: Does what the input's do/ tree says.\n    gaps, line 2, marks the hypercase, and echo's probe says the input isn't for it: B1 doubles nothing yet\n    Remove the line, or fix the probe.";
        let r = s.normal("probe", only);
        s.fails(&r, &[marked]);
        // The line marks doubled's hypercase, so it marks one.
        s.lacks(&r, &["and it marks none"]);
        let before = s.merged(negative);
        let r = s.update("probe", only);
        s.fails(&r, &[marked]);
        s.same_merged(negative, &before);

        // Where its committed outcome says panicked, the line doesn't mark
        // it, though its failure is the base's. Nothing panicked in this
        // run, which skipped the hypercase, so the line that marks none gives
        // the run's reason.
        s.edit(
            negative,
            "doubled's committed outcome says panicked",
            set("variant/doubled/out/echo/rust/outcome", "panicked\n"),
        );
        let r = s.normal("probe", only);
        s.fails(
            &r,
            &["gaps, line 2, marks the hypercase of echo/rust in each hand-written variant whose failure is the base's, and it marks none: no hand-written variant's hypercase of echo/rust that the variant's own gaps don't mark fails with the base's failure."],
        );
        s.lacks(&r, &["panicked too"]);
        // So it does where the probe panics: the hypercase's test didn't run,
        // and the hypercase reports the probe's panic.
        s.edit(negative, "doubled's probe now panics", |a| {
            drop_sections("variant/doubled/in/do/probe")(a);
            insert(
                "variant/doubled/in/do/probe-panic",
                "probe boom\n",
                "variant/doubled/in/do/out/",
            )(a);
        });
        let r = s.normal("probe", only);
        s.fails(
            &r,
            &[
                "echo's probe panicked: probe boom",
                "gaps, line 2, marks the hypercase of echo/rust in each hand-written variant whose failure is the base's, and it marks none: no hand-written variant's hypercase of echo/rust that the variant's own gaps don't mark fails with the base's failure.\n    If no variant shares the base's gap, remove the line.",
            ],
        );
        s.lacks(&r, &["panicked too"]);
        s.restore_merged(negative, &before, "put it back");

        // So does a probe that says no with no reason, which the run fails.
        s.edit(
            negative,
            "doubled's probe now says no with no reason",
            set("variant/doubled/in/do/probe", ""),
        );
        // Go's text ends with a newline, which is the end of the run's last
        // message, which the run's text doesn't end with.
        let probe_failed = "script/negative/variant/doubled: B1 doubles A1, and echo errs on A1 as on the base.\n    echo: Does what the input's do/ tree says.\n    echo's probe said the input isn't for it, and gave no reason.\n    Fix the probe: when it says no, it says why.";
        let r = s.normal("probe", only);
        s.fails(&r, &[probe_failed]);
        s.lacks(&r, &["and it marks none"]);
        let before = s.merged(negative);
        let r = s.update("probe", only);
        s.fails(&r, &[probe_failed]);
        s.same_merged(negative, &before);

        // And one whose probe panics: the line marks the hypercase by its
        // committed files, as it would the hypercase of an own line, so the run
        // fails the hypercase as a known gap whose run differs.
        s.edit(negative, "doubled's probe now panics", |a| {
            drop_sections("variant/doubled/in/do/probe")(a);
            insert(
                "variant/doubled/in/do/probe-panic",
                "probe boom\n",
                "variant/doubled/in/do/out/",
            )(a);
        });
        let r = s.normal("probe", only);
        s.fails(
            &r,
            &["script/negative/variant/doubled: B1 doubles A1, and echo errs on A1 as on the base.\n    echo: Does what the input's do/ tree says.\n    gaps, line 2, marks the hypercase: \"variant/* echo/rust A negative number is valid. Waits on sheets#3.\"\n    Its committed files record today's behavior, and the run now produces different ones:\n    variant/doubled/out/echo/error.txt differs (-committed +got):"],
        );
        s.lacks(&r, &["and it marks none", "echo's probe panicked"]);
        s.edit(
            negative,
            "doubled's own line marks the hypercase",
            insert(
                "variant/doubled/gaps",
                "echo/rust A negative number is valid. Waits on sheets#3.\n",
                "variant/doubled/in/",
            ),
        );
        let r = s.normal("probe", only);
        s.fails(
            &r,
            &["variant/doubled/gaps, line 1, marks the hypercase: \"echo/rust A negative number is valid. Waits on sheets#3.\"\n    Its committed files record today's behavior, and the run now produces different ones:\n    variant/doubled/out/echo/error.txt differs (-committed +got):"],
        );
        s.lacks(&r, &["echo's probe panicked"]);

        // A base whose probe panics ran nothing, and its test didn't panic.
        let probed = "testdata/script/probed.txtar";
        s.write(
            probed,
            b"A1 is a negative number, on which echo's probe panics.
-- in/do/probe-panic --
unexpected \"-\"
-- gaps --
echo/rust A negative number is valid. Waits on sheets#3.
variant/* echo/rust A negative number is valid. Waits on sheets#3.
-- variant/doubled/about --
B1 doubles A1, and echo's probe panics as on the base.
-- variant/doubled/in/do/out/b.txt --
b1 is twice a1
",
            "a base whose probe panics, as its variant's does",
        );
        let r = s.normal("probe", &["script/probed/"]);
        s.fails(
            &r,
            &["gaps, line 2, marks the hypercase of echo/rust in each hand-written variant whose failure is the base's, and it marks none: the base's hypercase of echo/rust ran nothing, and commits no failure.\n    Fix what keeps the base's hypercase from running, or remove the line."],
        );
        s.lacks(&r, &["panicked without failing", "If the gap is closed"]);

        // A filter that leaves the base's hypercase out doesn't say it ran
        // nothing.
        let r = s.normal("probe", &["script/probed/variant/"]);
        s.fails(
            &r,
            &["gaps, line 2, marks the hypercase of echo/rust in each hand-written variant whose failure is the base's, and it marks none: the base's hypercase of echo/rust commits no failure, and this run left it out.\n    Run the base's hypercase too, to learn why."],
        );
        s.lacks(&r, &["ran nothing", "If the gap is closed"]);
        s.done();
    });
}

/// TestSharedGapsStopped: where the input stops before a hand-written
/// variant's hypercase, the base's variant/* line marks it by its committed
/// failure, as everything that reads the archive does, so the update keeps
/// its files and the run fails it as a marked hypercase that ran nothing; and so
/// it does where the input stops before the base's hypercase too, with no
/// committed failure of the base's lost, and where the base's hypercase passes,
/// whose closed line keeps its committed failure, so that a second update
/// changes nothing.
#[test]
fn test_shared_gaps_stopped() {
    run("TestSharedGapsStopped", || {
        let mut s = sandbox("TestSharedGapsStopped", "ladder");
        let neg = "testdata/script/neg.txtar";
        s.write(
            neg,
            b"A1 is a negative number, on which evaluate fails.
-- in/evaluate/errorf --
A1: unexpected \"-\"
-- gaps --
evaluate/rust A negative number is valid. Waits on sheets#3.
variant/* evaluate/rust A negative number is valid. Waits on sheets#3.
-- variant/doubled/about --
B1 doubles A1, and evaluate fails on A1 as on the base.
-- variant/doubled/in/sheet/B1 --
=A1*2
",
            "a base whose gap its variant shares",
        );
        let only: &[&str] = &["script/neg/"];
        s.update("ladder", only);
        s.cat_input(neg);
        let written = s.merged(neg);
        let failure = "A1: unexpected \"-\"\n";
        s.has_sections(
            neg,
            &[
                ("out/evaluate/rust/failure", failure),
                ("variant/doubled/out/evaluate/rust/failure", failure),
            ],
            &[],
        );

        // The input stops at parse on doubled alone.
        s.edit(neg, "parse errs on doubled", |a| {
            insert(
                "variant/doubled/flaws",
                "malformed\n",
                "variant/doubled/in/sheet/B1",
            )(a);
            insert(
                "variant/doubled/in/parse/error",
                "B1: bad\n",
                "variant/doubled/out/",
            )(a);
        });
        let stopped = "script/neg/variant/doubled: B1 doubles A1, and evaluate fails on A1 as on the base.\n    evaluate: Does what the input's evaluate/ tree says, from the stage it consumes.\n    gaps, line 2, marks the hypercase, and the input stopped at parse, on evaluate's path, where the morphism has no product for it, so the hypercase runs nothing.\n    Remove the line, or fix the morphism or the input.";
        let r = s.update("ladder", only);
        s.fails(&r, &[stopped]);
        s.lacks(&r, &["and it marks none"]);
        s.cat_input(neg);
        s.has_sections(
            neg,
            &[("variant/doubled/out/evaluate/rust/failure", failure)],
            &[],
        );
        s.restore_merged(neg, &written, "put it back");

        // The input stops at parse on the base, and so on doubled, which
        // keeps the base's input.
        s.edit(neg, "parse errs on the base", |a| {
            insert("flaws", "malformed\n", "gaps")(a);
            insert("in/parse/error", "A1: bad\n", "gaps")(a);
            insert(
                "variant/doubled/flaws",
                "malformed\n",
                "variant/doubled/in/sheet/B1",
            )(a);
        });
        let r = s.update("ladder", only);
        s.fails(&r, &[stopped]);
        s.lacks(&r, &["and it marks none"]);
        s.cat_input(neg);
        s.has_sections(
            neg,
            &[
                ("out/evaluate/rust/failure", failure),
                ("variant/doubled/out/evaluate/rust/failure", failure),
            ],
            &[],
        );
        s.restore_merged(neg, &written, "put it back");

        // The base's hypercase passes, while the input stops before doubled's.
        // The base's closed line keeps its hypercase as committed, with its
        // failure, so the variant/* line still marks doubled's hypercase, and a
        // second update changes nothing.
        s.edit(
            neg,
            "the base's hypercase passes, and parse errs on doubled",
            |a| {
                drop_sections("in/evaluate/errorf")(a);
                insert(
                    "variant/doubled/flaws",
                    "malformed\n",
                    "variant/doubled/in/sheet/B1",
                )(a);
                insert(
                    "variant/doubled/in/parse/error",
                    "B1: bad\n",
                    "variant/doubled/out/",
                )(a);
            },
        );
        let r = s.update("ladder", only);
        s.fails(&r, &[stopped]);
        s.lacks(&r, &["and it marks none"]);
        s.has_sections(
            neg,
            &[
                ("out/evaluate/rust/failure", failure),
                ("variant/doubled/out/evaluate/rust/failure", failure),
            ],
            &[],
        );
        let before = s.merged(neg);
        let r = s.update("ladder", only);
        s.fails(&r, &[stopped]);
        s.same_merged(neg, &before);
        s.done();
    });
}
