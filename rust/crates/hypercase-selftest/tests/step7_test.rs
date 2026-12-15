// Ported from github.com/sdboyer/hypercase/step7_test.go (38d7609).
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

//! Step 7: variants and perturbations.
//!
//! Go's edit, drop, set and insert are the sandbox's, as
//! [`Sandbox::edit`] and [`hypercase_selftest::sandbox`]'s
//! `drop_sections`, `set` and `insert`.

mod common;

use common::*;
use hypercase_selftest::fixtures::SCRIPT_TYPE;
use hypercase_selftest::sandbox::{PACKAGE_TEST_PATH, drop_sections, insert, set};

const TWICE: &str = "testdata/script/twice.txtar";

/// TestVariants: each hand-written variant is a case, laid over the base,
/// whose cells run as subtests named for it, and whose outputs an update
/// writes beside its hand-written sections.
#[test]
fn test_variants() {
    run("TestVariants", || {
        let mut s = sandbox("TestVariants", "variants");
        let u = s.update("variants", &[]);
        s.passes(&u);
        for cell in [
            "script/twice/echo",
            "script/twice/variant/cycle/echo",
            "script/twice/variant/blank/echo",
            "script/twice/variant/more/echo",
        ] {
            s.result(&u, cell, Status::Pass);
        }
        s.cat(TWICE);
        s.has_sections(
            TWICE,
            &[
                ("out/echo/values.txt", "a1 six\n"),
                (
                    "variant/cycle/out/echo/error.txt",
                    "A1 -> B1 -> A1: cycle\n",
                ),
                ("variant/cycle/out/echo/values.txt", "a1 six\n"),
                ("variant/more/out/echo/b.txt", "b1 three\n"),
                ("variant/more/out/echo/values.txt", "a1 six\n"),
                ("variant/blank/out/echo/inputs", ""),
                ("variant/blank/out/echo/outcome", "passed\n"),
            ],
            &["variant/blank/out/"],
        );
        let r = s.normal("variants", &[]);
        s.passes(&r);

        // The harness's filter picks a variant's cell by its name.
        let r = s.normal("variants", &["script/twice/variant/cycle/echo"]);
        s.passes(&r);
        s.result(&r, "script/twice/variant/cycle/echo", Status::Pass);
        s.no_result(&r, "script/twice/echo");
        s.no_result(&r, "script/twice/variant/more");
        s.lacks(&r, &["variant/more"]);

        // A variant inherits none of the base's properties: each case states
        // its own.
        s.edit(TWICE, "move cycle's properties to the base", |a| {
            drop_sections("variant/cycle/properties")(a);
            insert("properties", "circular\n", "out/")(a);
        });
        let r = s.normal("variants", &[]);
        s.fails(
        &r,
        &[
            "script/twice: A1 is twice B1, which echo prints in words.\n    echo: Does what the case's do/ tree says.\n    echo failed:\n      no error, and the input states one of circular, dangling\n    Fix the code or the test.",
            "script/twice/variant/cycle: The do/ tree errs, as on a cycle.\n    echo: Does what the case's do/ tree says.\n    echo failed:\n      an error, and the input states none of circular, dangling: A1 -> B1 -> A1: cycle\n    Fix the code or the test.",
        ],
    );
        s.done();
    });
}

/// TestVariantGaps: a hand-written variant's gaps mark its own cells, and
/// freeze them as the base's do.
#[test]
fn test_variant_gaps() {
    run("TestVariantGaps", || {
        let mut s = sandbox("TestVariantGaps", "variants");
        let r = s.update("variants", &[]);
        s.passes(&r);
        s.edit(
            TWICE,
            "mark more's cell, and change what it prints, which its test fails",
            |a| {
                insert(
                    "variant/more/gaps",
                    "echo b1 is three, in digits. Waits on sheets#3.\n",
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
            &["script/twice/variant/more: The do/ tree gains a second output.\n    echo: Does what the case's do/ tree says.\n    The cell is frozen by its known gap, variant/more/gaps line 1: \"echo b1 is three, in digits. Waits on sheets#3.\"\n    Its committed files record today's behavior, and the run now produces different ones:\n    variant/more/out/echo/b.txt differs (-committed +got):"],
        );
        if r.status("script/twice/echo") == Some(Status::Fail) {
            s.error("script/twice/echo fails, and shouldn't");
        }
        // An update leaves the frozen cell as it is.
        let before = s.read(TWICE);
        let r = s.update("variants", &[]);
        s.fails(&r, &["The cell is frozen by its known gap"]);
        s.same(TWICE, &before);
        s.done();
    });
}

/// TestVariantRootCheck: the root-package check reads each variant's
/// description, properties and gaps, and the sections no registry claims
/// in any case.
#[test]
fn test_variant_root_check() {
    run("TestVariantRootCheck", || {
        let mut s = sandbox("TestVariantRootCheck", "variants");
        let r = s.update("variants", &[]);
        s.passes(&r);
        s.edit(
            TWICE,
            "a variant with no about, states and lines nothing declares, and sections no registry claims",
            |a| {
                drop_sections("variant/blank/about")(a);
                insert("variant/more/properties", "loopy\n", "variant/more/out/")(a);
                insert(
                    "variant/more/gaps",
                    "format b1 prints wrongly. Waits on sheets#3.\n",
                    "variant/more/out/",
                )(a);
                insert("gaps", "perturbation/nope echo Waits on sheets#4.\n", "out/")(a);
                set("variant/more/out/shout/values.txt", "B1 THREE\n")(a);
                set("perturbation/nope/in/do/out/values.txt", "nope\n")(a);
                set("perturbation/nope/out/echo/values.txt", "nope\n")(a);
            },
        );
        let r = s.normal("variants", &[]);
        s.fails(
            &r,
            &[
                "testdata/script/twice.txtar: variant/blank/about: the variant has no description: its about section is missing or empty\nWrite each variant's description, in prose, in its about section.",
                "testdata/script/twice.txtar: variant/more/properties states loopy, and no registry under the workspace-root corpus lists a property of that name.",
                "testdata/script/twice.txtar: variant/more/gaps, line 1, names format, and no registry has a column of that name over the corpus script.",
                "testdata/script/twice.txtar: gaps, line 1, names perturbation/nope, and no corpus type of testdata/script/ lists a perturbation of that name.\nList the perturbation, or remove the line.",
                "testdata/script/twice.txtar: no registry claims variant/more/out/shout/values.txt: no column named shout runs over the corpus script.",
                "testdata/script/twice.txtar: no registry claims perturbation/nope/in/do/out/values.txt and perturbation/nope/out/echo/values.txt: no corpus type of testdata/script/ lists a perturbation named nope.\nIf a perturbation should make the variant, list it in its corpus type's Perturbations. If not, remove gaps line 1, which marks a cell of theirs, so that strip removes them; then run hypercase strip -root . -perturbation nope at the workspace root.",
            ],
        );
        s.done();
    });
}

/// TestVariantForm: a variant's problems of form stop the archive's cells,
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
                    "echo Waits on sheets#5.\n",
                    "variant/more/about",
                )(a);
            },
        );
        let before = s.read(TWICE);
        let r = s.normal("variants", &[]);
        s.fails(
            &r,
            &["testdata/script/twice.txtar has problems of form, so none of its cells run, and no update writes it:\n  variant/blank/delete, line 2: the base has no do/out/gone.txt to remove\n  variant/cycle/gaps: the section sits apart from variant/cycle's other hand-written sections; each case's hand-written sections sit together"],
        );
        let r = s.update("variants", &[]);
        s.contains(
            &r,
            &["testdata/script/twice.txtar has problems of form, so none of its cells run, and no update writes it. The root-package check reports them."],
        );
        s.same(TWICE, &before);
        s.done();
    });
}

/// TestVariantsShared: a variant's cells are each column's, in the package
/// that owns the column.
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
                ("variant/cycle/out/shout/values.txt", "A1 CYCLE\n"),
                ("out/shout/inputs", ""),
                ("variant/more/out/shout/inputs", ""),
            ],
            &["out/shout/", "variant/more/out/shout/"],
        );
        let r = s.normal("variants", &[]);
        s.passes(&r);
        let r = s.run("b", "variants-b", false, &[]);
        s.passes(&r);
        s.done();
    });
}

/// TestPerturbations: an update writes each perturbation's variant of each base
/// it doesn't decline, and each column's cells on it; a normal run checks
/// them like goldens. For each base a perturbation declines, the update writes
/// why, in its declined section: the probe's reason as the probe gives it,
/// or, for a base that states a property the perturbation neither gives nor
/// keeps, that property.
#[test]
fn test_perturbations() {
    run("TestPerturbations", || {
        let mut s = sandbox("TestPerturbations", "perturbations");
        let u = s.update("perturbations", &[]);
        s.passes(&u);
        s.result(&u, "script/twice/perturbation/looped/echo", Status::Pass);
        s.result(&u, "script/twice/perturbation/upper/echo", Status::Pass);
        s.result(&u, "script/errs/perturbation/upper/echo", Status::Pass);
        s.result(&u, "script/errs/perturbation/looped", Status::Skip);
        s.result(&u, "script/garbled/perturbation/looped", Status::Skip);
        s.contains(
        &u,
        &[
            "script/errs/perturbation/looped: looped declines the base: the base's do/ tree already errs",
            "script/garbled/perturbation/looped: looped declines the base: the base states malformed, which looped neither gives nor keeps",
            "script/garbled/perturbation/upper: upper declines the base: the base states malformed, which upper neither gives nor keeps",
        ],
    );
        s.has_sections(
            "testdata/script/errs.txtar",
            &[(
                "perturbation/looped/declined",
                "the base's do/ tree already errs\n",
            )],
            &["perturbation/looped/", "perturbation/upper/declined"],
        );
        s.has_sections(
            "testdata/script/garbled.txtar",
            &[
                (
                    "perturbation/looped/declined",
                    "the base states malformed, which looped neither gives nor keeps\n",
                ),
                (
                    "perturbation/upper/declined",
                    "the base states malformed, which upper neither gives nor keeps\n",
                ),
            ],
            &["perturbation/"],
        );
        s.has_sections(
            TWICE,
            &[],
            &[
                "perturbation/looped/declined",
                "perturbation/upper/declined",
            ],
        );
        for a in ["twice", "errs", "garbled"] {
            s.cat(&format!("testdata/script/{a}.txtar"));
        }
        s.cat("testdata/hypercase.json");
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
        let fresh = s.read(TWICE);

        s.edit(
            TWICE,
            "edit upper's input by hand, and add one it doesn't make",
            |a| {
                set("perturbation/upper/in/do/out/values.txt", "A1 SEVEN\n")(a);
                insert(
                    "perturbation/upper/in/do/out/z.txt",
                    "Z\n",
                    "perturbation/upper/out/",
                )(a);
            },
        );
        let r = s.normal("perturbations", &[]);
        s.fails(
            &r,
            &[
                "script/twice/perturbation/upper: Uppercases every file under do/out/.\n    upper's variant of the base differs from its committed inputs:\n    perturbation/upper/in/do/out/values.txt differs (-committed +made):",
                "perturbation/upper/in/do/out/z.txt is no longer made\n    If the change is intended, run FIXTURE_UPDATE_GOLDEN=1 cargo test --workspace and read the diff before committing.",
                // The cells read the committed inputs.
                "perturbation/upper/out/echo/values.txt differs (-golden +got):",
                "perturbation/upper/out/echo/z.txt has no golden.",
            ],
        );
        let r = s.update("perturbations", &[]);
        s.passes(&r);
        s.same(TWICE, &fresh);

        s.edit(
            TWICE,
            "remove upper's inputs, and leave its outputs",
            drop_sections("perturbation/upper/in/"),
        );
        let r = s.normal("perturbations", &[]);
        s.fails(
            &r,
            &["script/twice/perturbation/upper: Uppercases every file under do/out/.\n    upper's variant of the base isn't written: the archive holds none of its inputs.\n    Run FIXTURE_UPDATE_GOLDEN=1 cargo test --workspace to write them, and read them before committing."],
        );
        let r = s.update("perturbations", &[]);
        s.passes(&r);
        s.same(TWICE, &fresh);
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
            &[("perturbation/trim/delete", "do/out/values.txt\n")],
            &[],
        );
        s.edit(
            TWICE,
            "rename the base's values.txt, which trim's delete names, and its golden",
            |a| {
                for sec in &mut a.sections {
                    match sec.name.as_str() {
                        "in/do/out/values.txt" => sec.name = "in/do/out/v.txt".to_owned(),
                        "out/echo/values.txt" => sec.name = "out/echo/v.txt".to_owned(),
                        _ => {}
                    }
                }
            },
        );
        let r = s.normal("trim", &[]);
        s.fails(
        &r,
        &["script/twice/perturbation/trim: Removes do/out/values.txt, and adds do/out/k.txt.\n    trim's variant of the base differs from its committed inputs:\n    perturbation/trim/delete is no longer made"],
    );
        s.lacks(&r, &["problems of form"]);
        let r = s.update("trim", &[]);
        s.passes(&r);
        s.has_sections(
            TWICE,
            &[("perturbation/trim/out/echo/v.txt", "a1 six\n")],
            &["perturbation/trim/delete"],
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
                drop_sections("perturbation/trim/"),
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
                insert("properties", "circular\n", "out/")(a);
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
        s.has_sections(TWICE, &[], &["perturbation/looped/in/"]);
        s.done();
    });
}

/// TestPerturbationInvalidInputs: a perturbation's committed inputs edited by
/// hand into ones that make no input view are judged as inputs, never as
/// problems of form: a normal run, in any package, would read them, so it
/// fails the variant's cells, and the owner's update rewrites them. When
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
        let fresh = s.read(TWICE);
        let failure = "script/twice/perturbation/looped: Adds do/error and resolve/error, so echo and resolve err as on a cycle.\n    The archive's inputs for looped's variant are invalid, and no cell runs on them:\n      ";
        let repair = "\n    The workspace's update, FIXTURE_UPDATE_GOLDEN=1 cargo test --workspace, rewrites them, in the package that owns looped.";
        for (desc, section, data, before, problem) in [
            (
                "lay a file over looped's view below the base's values.txt",
                "perturbation/looped/in/do/out/values.txt/x",
                "x\n",
                "perturbation/looped/in/resolve/",
                "perturbation/looped: the variant's input view holds do/out/values.txt, and do/out/values.txt/x below it",
            ),
            (
                "give looped a delete line that is no path",
                "perturbation/looped/delete",
                "../x\n",
                "perturbation/looped/out/",
                r#"perturbation/looped/delete, line 1: "../x" is not a path in the input view"#,
            ),
            (
                "give looped a delete line twice",
                "perturbation/looped/delete",
                "do/out/values.txt\ndo/out/values.txt\n",
                "perturbation/looped/out/",
                "perturbation/looped/delete, line 2: do/out/values.txt is listed twice, on lines 1 and 2",
            ),
            (
                "give looped an empty delete",
                "perturbation/looped/delete",
                "",
                "perturbation/looped/out/",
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
            s.same(TWICE, &fresh);
            let r = s.normal("perturbations", &[]);
            s.passes(&r);
            let r = s.run("b", "tr-b", false, &[]);
            s.passes(&r);
        }

        // Inputs for a base the perturbation declines are read by no cell. The
        // owner's normal run fails on them, valid or not, and its update
        // removes them; another package's run passes the variant by.
        let errs = "testdata/script/errs.txtar";
        let before = s.read(errs);
        s.edit(
            errs,
            "give looped, which declines errs, an empty delete",
            insert(
                "perturbation/looped/delete",
                "",
                "perturbation/looped/declined",
            ),
        );
        let r = s.normal("perturbations", &[]);
        s.fails(
            &r,
            &["script/errs/perturbation/looped: Adds do/error and resolve/error, so echo and resolve err as on a cycle.\n    perturbation/looped/delete is written, and looped declines the base: the base's do/ tree already errs\n    Run FIXTURE_UPDATE_GOLDEN=1 cargo test --workspace to remove them."],
        );
        s.lacks(&r, &["are invalid"]);
        let b = s.run("b", "tr-b", false, &[]);
        s.passes(&b);
        s.contains(
            &b,
            &["script/errs/perturbation/looped: looped declines the base: the base's do/ tree already errs"],
        );
        let r = s.update("perturbations", &[]);
        s.passes(&r);
        s.same(errs, &before);
        let r = s.normal("perturbations", &[]);
        s.passes(&r);
        s.done();
    });
}

/// TestPerturbationDeclines: when a perturbation no longer applies to a
/// base, its owner's update replaces the variant's inputs with its declined
/// section, which says why, in one update, and what is left under
/// perturbation/<name>/out/ is each column's orphan. When it applies again,
/// the update replaces the declined section with the variant's inputs.
#[test]
fn test_perturbation_declines() {
    run("TestPerturbationDeclines", || {
        let mut s = sandbox("TestPerturbationDeclines", "perturbations");
        let r = s.update("perturbations", &[]);
        s.passes(&r);
        let fresh = s.read(TWICE);
        s.edit(TWICE, "make the base err, so looped declines it", |a| {
            insert("in/do/error", "A1 -> B1 -> A1: cycle\n", "out/")(a);
            insert("properties", "circular\n", "out/")(a);
        });
        let erring = s.read(TWICE);
        let r = s.normal("perturbations", &[]);
        s.fails(
        &r,
        &[
            "script/twice/perturbation/looped: Adds do/error and resolve/error, so echo and resolve err as on a cycle.\n    perturbation/looped/in/do/error and perturbation/looped/in/resolve/error are written, and looped declines the base: the base's do/ tree already errs\n    Run FIXTURE_UPDATE_GOLDEN=1 cargo test --workspace to remove them.",
            "    perturbation/looped/declined has no golden, and looped declines the base: the base's do/ tree already errs\n    Run FIXTURE_UPDATE_GOLDEN=1 cargo test --workspace to write it, and read it before committing.",
            "perturbation/looped/out/echo/error.txt is recorded, and looped declines the base: the base's do/ tree already errs\n    If the perturbation should make the variant, fix it. If not, delete the section by hand; FIXTURE_UPDATE_GOLDEN=1 cargo test --workspace leaves it in place.",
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
                "perturbation/looped/declined",
                "the base's do/ tree already errs\n",
            )],
            &["perturbation/looped/in/", "perturbation/looped/delete"],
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
            drop_sections("perturbation/looped/out/"),
        );
        let r = s.normal("perturbations", &[]);
        s.passes(&r);
        let declined = s.read(TWICE);

        // A hand edit of the section fails a normal run, and so does its
        // removal, and the update writes it again.
        s.edit(
            TWICE,
            "edit looped's declined section by hand",
            set("perturbation/looped/declined", "the base errs\n"),
        );
        let r = s.normal("perturbations", &[]);
        s.fails(
        &r,
        &["script/twice/perturbation/looped: Adds do/error and resolve/error, so echo and resolve err as on a cycle.\n    perturbation/looped/declined differs (-golden +got):\n    - the base errs\n    + the base's do/ tree already errs\n    If the change is intended, run FIXTURE_UPDATE_GOLDEN=1 cargo test --workspace and read the diff before committing."],
    );
        let r = s.update("perturbations", &[]);
        s.passes(&r);
        s.same(TWICE, &declined);
        s.edit(
            TWICE,
            "remove looped's declined section",
            drop_sections("perturbation/looped/declined"),
        );
        let r = s.normal("perturbations", &[]);
        s.fails(
        &r,
        &["script/twice/perturbation/looped: Adds do/error and resolve/error, so echo and resolve err as on a cycle.\n    perturbation/looped/declined has no golden, and looped declines the base: the base's do/ tree already errs\n    Run FIXTURE_UPDATE_GOLDEN=1 cargo test --workspace to write it, and read it before committing."],
    );
        let r = s.update("perturbations", &[]);
        s.passes(&r);
        s.same(TWICE, &declined);

        // When looped applies again, the update replaces the declined section
        // with the variant's inputs, and writes its cells. The base doesn't
        // err, and the archive records that looped declines it, as it did.
        s.write(
            TWICE,
            &fresh,
            "the base as it was, which looped doesn't decline",
        );
        s.edit(
            TWICE,
            "record that looped declines the base, in place of its variant",
            |a| {
                drop_sections("perturbation/looped/")(a);
                insert(
                    "perturbation/looped/declined",
                    "the base's do/ tree already errs\n",
                    "perturbation/upper/",
                )(a);
            },
        );
        let r = s.normal("perturbations", &[]);
        s.fails(
        &r,
        &[
            "script/twice/perturbation/looped: Adds do/error and resolve/error, so echo and resolve err as on a cycle.\n    perturbation/looped/declined is written, and looped doesn't decline the base: it makes its variant.\n    Run FIXTURE_UPDATE_GOLDEN=1 cargo test --workspace, which removes it, and read the diff before committing.",
            "    looped's variant of the base isn't written: the archive holds none of its inputs.\n    Run FIXTURE_UPDATE_GOLDEN=1 cargo test --workspace to write them, and read them before committing.",
        ],
    );
        let r = s.update("perturbations", &[]);
        s.passes(&r);
        s.same(TWICE, &fresh);
        let r = s.normal("perturbations", &[]);
        s.passes(&r);

        // And the reverse, from the archive the update wrote, in one update:
        // the inputs go, and the declined section comes, beside the orphans.
        s.write(TWICE, &erring, "make the base err again");
        let r = s.update("perturbations", &[]);
        s.fails(
            &r,
            &["perturbation/looped/out/echo/error.txt is recorded, and looped declines the base"],
        );
        s.has_sections(
            TWICE,
            &[(
                "perturbation/looped/declined",
                "the base's do/ tree already errs\n",
            )],
            &["perturbation/looped/in/", "perturbation/looped/delete"],
        );
        s.done();
    });
}
/// TestPerturbationGaps: a known gap in a cell of a perturbation's variant is a
/// line of the base's gaps that names the perturbation, and freezes the
/// cell, whose test fails on the variant and passes on the base.
#[test]
fn test_perturbation_gaps() {
    run("TestPerturbationGaps", || {
        let mut s = sandbox("TestPerturbationGaps", "perturbations");
        let errs = "testdata/script/errs.txtar";
        s.edit(
            errs,
            "mark upper's cell of echo, whose test fails on what upper makes",
            |a| {
                insert(
                    "gaps",
                    "perturbation/upper echo partial stays lowercase. Waits on sheets#7.\n",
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
                    "perturbation/upper/out/echo/failure",
                    "values.txt contains PARTIAL\n",
                ),
                ("out/echo/values.txt", "partial\n"),
            ],
            &["out/echo/failure"],
        );
        let r = s.normal("perturbations", &[]);
        s.passes(&r);

        // The frozen cell's files record today's behavior, so one edited by
        // hand fails it, and no other cell.
        s.edit(
            errs,
            "edit what upper's cell of echo records",
            set("perturbation/upper/out/echo/values.txt", "partial\n"),
        );
        let r = s.normal("perturbations", &[]);
        s.fails(
            &r,
            &["script/errs/perturbation/upper: Uppercases every file under do/out/.\n    echo: Does what the case's do/ tree says.\n    The cell is frozen by its known gap, gaps line 1: \"perturbation/upper echo partial stays lowercase. Waits on sheets#7.\""],
        );
        if r.status("script/errs/echo") == Some(Status::Fail) {
            s.error("script/errs/echo fails, and shouldn't");
        }
        s.edit(
            errs,
            "put it back",
            set("perturbation/upper/out/echo/values.txt", "PARTIAL\n"),
        );

        // A line that marks a cell of a variant its perturbation declines
        // fails.
        s.edit(
            "testdata/script/garbled.txtar",
            "mark looped's cell of echo",
            insert(
                "gaps",
                "perturbation/looped echo Waits on sheets#8.\n",
                "out/",
            ),
        );
        let r = s.normal("perturbations", &[]);
        s.fails(
        &r,
        &["script/garbled/perturbation/looped: Adds do/error and resolve/error, so echo and resolve err as on a cycle.\n    gaps, line 1, marks the cell of perturbation/looped echo, and looped declines the base: the base states malformed, which looped neither gives nor keeps\n    Remove the line, or fix the perturbation."],
    );
        s.done();
    });
}

/// TestPerturbationLifts: a lift is a test on every variant too: resolve
/// errs on each of looped's variants, which give circular, and lifting
/// stops at parse, on a variant it errs on, before the cases past it.
#[test]
fn test_perturbation_lifts() {
    run("TestPerturbationLifts", || {
        let mut s = sandbox("TestPerturbationLifts", "perturbations");
        s.remove("testdata/script/errs.txtar", "");
        s.remove("testdata/script/garbled.txtar", "");
        s.edit(TWICE, "a hand-written variant parse errs on", |a| {
            set("variant/bad/about", "parse errs on the variant.\n")(a);
            set("variant/bad/properties", "malformed\n")(a);
            set("variant/bad/in/parse/error", "A1: not a number\n")(a);
        });
        let r = s.update("tr-ladder", &[]);
        s.passes(&r);
        s.contains(
            &r,
            &["script/twice/variant/bad: lifting stopped at parse, on resolve's path, where the lift returned an error, so it has no product for the case."],
        );
        s.has_sections(
            TWICE,
            &[
                ("variant/bad/out/parse/error.txt", "A1: not a number\n"),
                (
                    "perturbation/looped/out/resolve/error.txt",
                    "A1 -> A1: cycle\n",
                ),
                ("out/parse/inputs", ""),
                ("out/resolve/inputs", ""),
                ("perturbation/upper/out/parse/inputs", ""),
                ("perturbation/upper/out/resolve/inputs", ""),
            ],
            &["perturbation/upper/out/", "out/"],
        );
        let r = s.normal("tr-ladder", &[]);
        s.passes(&r);
        s.done();
    });
}

/// TestPerturbationExpectedErrors: a perturbation's variant states what the
/// perturbation gives and keeps, so a failure of a test that read the
/// variant's properties says what the variant states, and names the
/// perturbation's jenny, Gives and Keeps, where a case's names its
/// properties.
#[test]
fn test_perturbation_expected_errors() {
    run("TestPerturbationExpectedErrors", || {
        let mut s = sandbox("TestPerturbationExpectedErrors", "perturbations");
        let r = s.update("tr-props", &[]);
        s.fails(
            &r,
            &[
                "script/twice/perturbation/looped: Adds do/error and resolve/error, so echo and resolve err as on a cycle.\n    echo: Does what the case's do/ tree says.\n    echo failed:\n      an error, and the input states none of circular, dangling: A1 -> A1: cycle\n    The variant states what looped gives, and each property it keeps that the base states. Here, that is nothing.\n    Fix the code or the test, or looped's jenny, Gives or Keeps.",
                "script/twice/perturbation/upper: Uppercases every file under do/out/.\n    echo: Does what the case's do/ tree says.\n    echo failed:\n      no error, and the input states one of circular, dangling\n    The variant states what upper gives, and each property it keeps that the base states. Here, that is circular.\n    Fix the code or the test, or upper's jenny, Gives or Keeps.",
            ],
        );
        s.lacks(
            &r,
            &["the case's properties", "state the property on the case"],
        );
        s.done();
    });
}

/// TestPerturbationsShared: one package owns each perturbation, and writes and
/// judges its variants' inputs. Every package that runs the type runs each
/// variant's cells: an update on what the perturbation makes, and a normal
/// run on the inputs the archive holds.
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
                ("perturbation/upper/out/copy/values.txt", "A1 SIX\n"),
                (
                    "perturbation/looped/out/copy/error.txt",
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
            set("perturbation/upper/in/do/out/values.txt", "A1 SEVEN\n"),
        );
        let b = s.run("b", "tr-b", false, &[]);
        s.fails(
            &b,
            &[
                "perturbation/upper/out/copy/values.txt differs (-golden +got):",
                "A cell of the variant failed, and the archive's inputs for upper's variant, which a normal run reads, differ from what upper makes now:\nperturbation/upper/in/do/out/values.txt differs (-committed +made):\n- A1 SEVEN\n+ A1 SIX\nThe workspace's update, FIXTURE_UPDATE_GOLDEN=1 cargo test --workspace, rewrites them, in the package that owns upper.",
            ],
        );
        s.lacks(&b, &["differs from its committed inputs"]);
        // b's update runs the cells on what upper makes, and leaves the inputs
        // to upper's owner, so b's normal run fails until the owner's update
        // rewrites them.
        let r = s.run("b", "tr-b", true, &[]);
        s.passes(&r);
        s.has_sections(
            TWICE,
            &[
                ("perturbation/upper/in/do/out/values.txt", "A1 SEVEN\n"),
                ("perturbation/upper/out/copy/values.txt", "A1 SIX\n"),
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
/// package's update runs the cells on the variant it now makes, so the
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
        let before = s.read(TWICE);

        // upper's jenny now doubles what it uppercases. b's update alone
        // writes its cells on what upper makes, and b's normal run, on the
        // inputs the archive holds, fails and names the workspace's update.
        let r = s.run("b", "tr-b-jenny", true, &[]);
        s.passes(&r);
        s.has_sections(
            TWICE,
            &[
                ("perturbation/upper/in/do/out/values.txt", "A1 SIX\n"),
                ("perturbation/upper/out/copy/values.txt", "A1 SIX\nA1 SIX\n"),
            ],
            &[],
        );
        let r = s.run("b", "tr-b-jenny", false, &[]);
        s.fails(
        &r,
        &[
            "perturbation/upper/out/copy/values.txt differs (-golden +got):",
            "A cell of the variant failed, and the archive's inputs for upper's variant, which a normal run reads, differ from what upper makes now:\nperturbation/upper/in/do/out/values.txt differs (-committed +made):\n  A1 SIX\n+ A1 SIX\nThe workspace's update, FIXTURE_UPDATE_GOLDEN=1 cargo test --workspace, rewrites them, in the package that owns upper.",
        ],
    );
        // The rest of the workspace's update, the owner's, settles it.
        let r = s.update("tr-jenny", &[]);
        s.passes(&r);
        s.has_sections(
            TWICE,
            &[
                (
                    "perturbation/upper/in/do/out/values.txt",
                    "A1 SIX\nA1 SIX\n",
                ),
                ("perturbation/upper/out/echo/values.txt", "A1 SIX\nA1 SIX\n"),
                ("perturbation/upper/out/copy/values.txt", "A1 SIX\nA1 SIX\n"),
            ],
            &[],
        );
        let settled = s.read(TWICE);
        let r = s.normal("tr-jenny", &[]);
        s.passes(&r);
        let r = s.run("b", "tr-b-jenny", false, &[]);
        s.passes(&r);

        // From before the change, one pass of the workspace's update settles
        // it with the owner first too, and with both at once.
        s.write(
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
        s.same(TWICE, &settled);
        s.write(
            TWICE,
            &before,
            "restore the archive from before the jenny changed",
        );
        for r in s.parallel(&both("tr-jenny", "tr-b-jenny")) {
            s.passes(&r);
        }
        s.same(TWICE, &settled);
        // A further pass changes nothing.
        let r = s.update("tr-jenny", &[]);
        s.passes(&r);
        let r = s.run("b", "tr-b-jenny", true, &[]);
        s.passes(&r);
        s.same(TWICE, &settled);
        let r = s.normal("tr-jenny", &[]);
        s.passes(&r);
        let r = s.run("b", "tr-b-jenny", false, &[]);
        s.passes(&r);
        s.done();
    });
}

/// TestPerturbationJennyKnownGap: a frozen case is the exception to one pass
/// of the workspace's update settling a jenny's change. No update writes
/// it, so when the change moves its output, every update of the package
/// that owns its test fails on it, and so does each of that package's
/// normal runs once the perturbation's owner has rewritten the inputs.
/// Before that, the case reads the old inputs, and that package's run of
/// the frozen case passes, while the perturbation owner's normal run fails
/// on the inputs, which differ from what the perturbation makes. It fails
/// until a person deletes its files, or fixes its test and removes its gaps
/// line, and then the package that owns its test runs its update, which
/// writes the case, and removes the failure file of one whose test passes.
/// Until then, that package's normal run still fails on it, since no other
/// package's update writes it.
#[test]
fn test_perturbation_jenny_known_gap() {
    run("TestPerturbationJennyKnownGap", || {
        let mut s = sandbox("TestPerturbationJennyKnownGap", "perturbations");
        s.remove(
            "testdata/script/errs.txtar",
            "leave twice, whose frozen cells this follows",
        );
        s.remove(
            "testdata/script/garbled.txtar",
            "leave twice, whose frozen cells this follows",
        );
        s.write_package_tests("b", "a package b over the corpus");
        s.edit(
            TWICE,
            "mark upper's cells of echo and copy, whose tests fail on what upper makes",
            |a| {
                insert("in/do/fail-on/copy", "SIX\n", "in/do/out/")(a);
                insert("in/do/fail-on/echo", "SIX\n", "in/do/out/")(a);
                insert(
                    "gaps",
                    "perturbation/upper echo Waits on sheets#9.\nperturbation/upper copy Waits on sheets#10.\n",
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
                    "perturbation/upper/out/echo/failure",
                    "values.txt contains SIX\n",
                ),
                (
                    "perturbation/upper/out/copy/failure",
                    "values.txt contains SIX\n",
                ),
            ],
            &["out/echo/failure", "out/copy/failure"],
        );
        let r = s.normal("perturbations", &[]);
        s.passes(&r);
        let r = s.run("b", "tr-b", false, &[]);
        s.passes(&r);

        // upper's jenny now doubles what it uppercases. b's update fails on
        // its frozen cell, and b's normal run, on the old inputs, passes it.
        let frozen = |col: &str, line: &str| {
            format!(
                "script/twice/perturbation/upper: Uppercases every file under do/out/.\n    {col}: Does what the case's do/ tree says.\n    The cell is frozen by its known gap, gaps line {line}: \"perturbation/upper {col} Waits on sheets#"
            )
        };
        let r = s.run("b", "tr-b-jenny", true, &[]);
        s.fails(&r, &[&frozen("copy", "2")]);
        let r = s.run("b", "tr-b-jenny", false, &[]);
        s.passes(&r);
        s.result(&r, "script/twice/perturbation/upper/copy", Status::Pass);
        // The owner's normal run, on the old inputs too, passes its frozen
        // cell, and fails on the inputs.
        let r = s.normal("tr-jenny", &[]);
        s.fails(
            &r,
            &["upper's variant of the base differs from its committed inputs:"],
        );
        s.result(&r, "script/twice/perturbation/upper/echo", Status::Pass);
        s.lacks(&r, &["The cell is frozen by its known gap"]);

        // The owner's update rewrites the inputs, and leaves its frozen cell.
        let r = s.update("tr-jenny", &[]);
        s.fails(&r, &[&frozen("echo", "1")]);
        s.has_sections(
            TWICE,
            &[
                (
                    "perturbation/upper/in/do/out/values.txt",
                    "A1 SIX\nA1 SIX\n",
                ),
                ("perturbation/upper/out/echo/values.txt", "A1 SIX\n"),
                ("perturbation/upper/out/copy/values.txt", "A1 SIX\n"),
            ],
            &[],
        );
        let r = s.update("tr-jenny", &[]);
        s.fails(&r, &[&frozen("echo", "1")]);
        let r = s.normal("tr-jenny", &[]);
        s.fails(&r, &[&frozen("echo", "1")]);
        let r = s.run("b", "tr-b-jenny", false, &[]);
        s.fails(&r, &[&frozen("copy", "2")]);

        // A person deletes echo's frozen files alone. The root package's
        // normal run fails on the cell, and b's update, which fails on its own
        // frozen cell, leaves echo's unwritten too.
        let echo_missing = "echo: Does what the case's do/ tree says.\n    perturbation/upper/out/echo/failure has no golden.\n    Run FIXTURE_UPDATE_GOLDEN=1 cargo test --workspace to write it, and read it before committing.\n    perturbation/upper/out/echo/inputs has no golden.\n    Run FIXTURE_UPDATE_GOLDEN=1 cargo test --workspace to write it, and read it before committing.\n    perturbation/upper/out/echo/outcome has no golden.\n    Run FIXTURE_UPDATE_GOLDEN=1 cargo test --workspace to write it, and read it before committing.\n    perturbation/upper/out/echo/values.txt has no golden.";
        let frozen_both = s.read(TWICE);
        s.edit(
            TWICE,
            "delete upper's frozen cell of echo",
            drop_sections("perturbation/upper/out/echo/"),
        );
        let r = s.normal("tr-jenny", &[]);
        s.fails(&r, &[echo_missing]);
        let r = s.run("b", "tr-b-jenny", true, &[]);
        s.fails(&r, &[&frozen("copy", "2")]);
        s.has_sections(TWICE, &[], &["perturbation/upper/out/echo/"]);
        s.write(TWICE, &frozen_both, "restore echo's frozen cell");

        // A person deletes echo's frozen files, and fixes copy's test and
        // removes its gaps line, so no package's update fails on a frozen
        // case. Each package's normal run fails on its own case until its
        // update writes it, and the other package's update, which passes,
        // leaves that case as it is: first with the root package's update
        // first, then with b's. b's update removes copy's failure file.
        s.edit(
            TWICE,
            "delete upper's frozen cell of echo, and close copy's gap",
            |a| {
                drop_sections("perturbation/upper/out/echo/")(a);
                drop_sections("in/do/fail-on/copy")(a);
                set("gaps", "perturbation/upper echo Waits on sheets#9.\n")(a);
            },
        );
        let edited = s.read(TWICE);
        let copy_differs = "perturbation/upper/out/copy/values.txt differs (-golden +got):";
        let r = s.normal("tr-jenny", &[]);
        s.fails(&r, &[echo_missing]);
        let r = s.run("b", "tr-b-jenny", false, &[]);
        s.fails(&r, &[copy_differs]);
        let r = s.update("tr-jenny", &[]);
        s.passes(&r);
        s.has_sections(
            TWICE,
            &[
                ("perturbation/upper/out/echo/values.txt", "A1 SIX\nA1 SIX\n"),
                ("perturbation/upper/out/copy/values.txt", "A1 SIX\n"),
            ],
            &[],
        );
        let r = s.run("b", "tr-b-jenny", false, &[]);
        s.fails(&r, &[copy_differs]);
        let r = s.run("b", "tr-b-jenny", true, &[]);
        s.passes(&r);
        s.has_sections(
            TWICE,
            &[("perturbation/upper/out/copy/values.txt", "A1 SIX\nA1 SIX\n")],
            &["perturbation/upper/out/copy/failure"],
        );
        let r = s.normal("tr-jenny", &[]);
        s.passes(&r);
        let r = s.run("b", "tr-b-jenny", false, &[]);
        s.passes(&r);

        s.write(
            TWICE,
            &edited,
            "restore the edited archive, for b's update first",
        );
        let r = s.run("b", "tr-b-jenny", true, &[]);
        s.passes(&r);
        s.has_sections(
            TWICE,
            &[("perturbation/upper/out/copy/values.txt", "A1 SIX\nA1 SIX\n")],
            &[
                "perturbation/upper/out/echo/",
                "perturbation/upper/out/copy/failure",
            ],
        );
        let r = s.normal("tr-jenny", &[]);
        s.fails(&r, &[echo_missing]);
        let r = s.update("tr-jenny", &[]);
        s.passes(&r);
        s.has_sections(
            TWICE,
            &[("perturbation/upper/out/echo/values.txt", "A1 SIX\nA1 SIX\n")],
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
/// once for the variant, however a case fails: here a test that fails, a
/// probe that says no with no reason, and a frozen case. The variant's note
/// says what an update does with the inputs, and each case's own note what
/// it does with the case, which it runs on what the perturbation makes,
/// frozen or not, so the variant's note names no case.
#[test]
fn test_perturbation_stale_inputs() {
    run("TestPerturbationStaleInputs", || {
        let mut s = sandbox("TestPerturbationStaleInputs", "perturbations");
        s.write_package_tests("b", "a package b over the corpus");
        let r = s.update("perturbations", &[]);
        s.passes(&r);
        let r = s.run("b", "tr-b", true, &[]);
        s.passes(&r);
        let settled = s.read(TWICE);
        let restaged = "FIXTURE_UPDATE_GOLDEN=1 cargo test --workspace runs copy on another value than this run: it runs the variant on what upper makes now, where a normal run reads the inputs the archive holds. Run it, fix what it reports, and read the diff before committing.";

        s.edit(
            TWICE,
            "add a fatal instruction to upper's input by hand",
            insert(
                "perturbation/upper/in/do/fatal",
                "stop\n",
                "perturbation/upper/in/do/out/",
            ),
        );
        let r = s.run("b", "tr-b", false, &[]);
        s.fails(
            &r,
            &[
                &format!("copy failed:\n  stop\n{restaged}"),
                "A cell of the variant failed, and the archive's inputs for upper's variant, which a normal run reads, differ from what upper makes now:\nperturbation/upper/in/do/fatal is no longer made\nThe workspace's update, FIXTURE_UPDATE_GOLDEN=1 cargo test --workspace, rewrites them, in the package that owns upper.",
            ],
        );

        s.write(TWICE, &settled, "restore the settled archive");
        let r = s.run("b", "tr-b-probe", true, &[]);
        s.passes(&r);
        s.edit(
            TWICE,
            "add an empty probe instruction to upper's input by hand",
            insert(
                "perturbation/upper/in/do/probe",
                "",
                "perturbation/upper/out/",
            ),
        );
        let r = s.run("b", "tr-b-probe", false, &[]);
        s.fails(
            &r,
            &[
                "copy's probe said the case isn't for it, and gave no reason.",
                "A cell of the variant failed, and the archive's inputs for upper's variant, which a normal run reads, differ from what upper makes now:\nperturbation/upper/in/do/probe is no longer made\nThe workspace's update, FIXTURE_UPDATE_GOLDEN=1 cargo test --workspace, rewrites them, in the package that owns upper.",
            ],
        );

        // A frozen case's own note says the update runs it on what upper
        // makes.
        s.write(TWICE, &settled, "restore the settled archive");
        s.edit(
            TWICE,
            "mark upper's cell of copy, whose test fails on what upper makes, and delete its files",
            |a| {
                insert("in/do/fail-on/copy", "A1\n", "in/do/out/")(a);
                insert(
                    "gaps",
                    "perturbation/upper copy Waits on sheets#9.\n",
                    "out/",
                )(a);
                drop_sections("perturbation/upper/out/copy/")(a);
            },
        );
        let r = s.run("b", "tr-b", true, &[]);
        s.passes(&r);
        s.edit(
            TWICE,
            "edit upper's input by hand",
            set("perturbation/upper/in/do/out/values.txt", "A1 SEVEN\n"),
        );
        let rewrites = "The workspace's update, FIXTURE_UPDATE_GOLDEN=1 cargo test --workspace, rewrites them, in the package that owns upper. If no package owns upper, no update rewrites the inputs.";
        let r = s.run("b", "tr-b", false, &[]);
        s.fails(
            &r,
            &[
                &format!("The cell is frozen by its known gap, gaps line 1: \"perturbation/upper copy Waits on sheets#9.\"\nIts committed files record today's behavior, and the run now produces different ones:\nperturbation/upper/out/copy/values.txt differs (-committed +got):\n- A1 SIX\n+ A1 SEVEN\n{restaged}"),
                &format!("A cell of the variant failed, and the archive's inputs for upper's variant, which a normal run reads, differ from what upper makes now:\nperturbation/upper/in/do/out/values.txt differs (-committed +made):\n- A1 SEVEN\n+ A1 SIX\n{rewrites}"),
            ],
        );
        s.lacks(&r, &["frozen ones", "copy's"]);

        // Only the cases that failed are noted: not a frozen one that passes.
        s.write(TWICE, &settled, "restore the settled archive");
        s.edit(
            TWICE,
            "mark upper's cell of keep, whose test fails on what upper makes",
            |a| {
                insert("in/do/fail-on/keep", "A1\n", "in/do/out/")(a);
                insert(
                    "gaps",
                    "perturbation/upper keep Waits on sheets#10.\n",
                    "out/",
                )(a);
            },
        );
        let r = s.run("b", "tr-b-keep", true, &[]);
        s.passes(&r);
        s.edit(
            TWICE,
            "mark upper's cell of copy too, and add a probe instruction to upper's input by hand",
            |a| {
                set(
                    "gaps",
                    "perturbation/upper copy Waits on sheets#9.\nperturbation/upper keep Waits on sheets#10.\n",
                )(a);
                insert(
                    "perturbation/upper/in/do/probe",
                    "not for copy\n",
                    "perturbation/upper/out/",
                )(a);
            },
        );
        let r = s.run("b", "tr-b-keep", false, &[]);
        s.fails(
            &r,
            &[
                "gaps, line 1, marks the cell, and copy's probe says the case isn't for it: not for copy",
                rewrites,
            ],
        );
        s.lacks(&r, &["keep:"]);
        if r.status("script/twice/perturbation/upper/keep") == Some(Status::Fail) {
            s.error("script/twice/perturbation/upper/keep fails, and shouldn't");
        }
        s.done();
    });
}

/// TestPerturbationUnowned: a package that doesn't own a perturbation can't
/// know whether another does, so a message that names the update in the
/// package that owns it adds what happens when none does: the root-package
/// check says so, and no update rewrites the inputs. Here the root package
/// gives its perturbations up, its check reports them, and neither
/// package's update rewrites the inputs. Both halves also hold when the
/// only owner's package has no tests (TestPerturbationOwnerUntested), and
/// when the owner dropped the perturbation from Own
/// (TestPerturbationOwnerDropped), once its update runs; until then that
/// package's normal run fails on its registry. With no root-package check
/// registered, nothing says so, and every normal run fails for the missing
/// check instead, until the check reports the perturbation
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
        let r = s.normal("tr-unowned", &[]);
        s.fails(
            &r,
            &["the perturbation upper, of testdata/script/, is owned by no package"],
        );
        let settled = s.read(TWICE);

        s.edit(
            TWICE,
            "edit upper's input by hand",
            set("perturbation/upper/in/do/out/values.txt", "A1 SEVEN\n"),
        );
        let r = s.run("b", "tr-b", false, &[]);
        s.fails(
            &r,
            &[
                "perturbation/upper/out/copy/values.txt differs (-golden +got):",
                "The workspace's update, FIXTURE_UPDATE_GOLDEN=1 cargo test --workspace, rewrites them, in the package that owns upper. If no package owns upper, no update rewrites the inputs.",
            ],
        );
        let r = s.update("tr-unowned", &[]);
        s.passes(&r);
        let r = s.run("b", "tr-b", true, &[]);
        s.passes(&r);
        s.has_sections(
            TWICE,
            &[("perturbation/upper/in/do/out/values.txt", "A1 SEVEN\n")],
            &[],
        );

        s.write(TWICE, &settled, "restore the archive");
        s.edit(
            TWICE,
            "give upper an empty delete by hand",
            insert("perturbation/upper/delete", "", "perturbation/upper/out/"),
        );
        let r = s.run("b", "tr-b", false, &[]);
        s.fails(
            &r,
            &["script/twice/perturbation/upper: Uppercases every file under do/out/.\n    The archive's inputs for upper's variant are invalid, and no cell runs on them:\n      perturbation/upper/delete: the section is empty; a variant that removes nothing has no delete section\n    The workspace's update, FIXTURE_UPDATE_GOLDEN=1 cargo test --workspace, rewrites them, in the package that owns upper. If no package owns upper, no update rewrites the inputs."],
        );
        s.done();
    });
}

/// TestPerturbationUnownedNoRootCheck: with no root-package check registered,
/// nothing reports a perturbation no package owns, and every normal run fails
/// for the missing check instead, beside the note that says no update
/// rewrites the variant's inputs if no package owns the perturbation. Once the
/// check is registered, it reports the perturbation. No update rewrites the
/// variant's inputs in either state.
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
        let missing = "no registry records a root-package check for the workspace-root corpus, so nothing reports what no column there owns.";
        let unowned = "the perturbation upper, of testdata/script/, is owned by no package";
        let r = s.normal("tr-unowned-noroot", &[]);
        s.fails(&r, &[missing]);
        s.lacks(&r, &[unowned]);

        s.edit(
            TWICE,
            "edit upper's input by hand",
            set("perturbation/upper/in/do/out/values.txt", "A1 SEVEN\n"),
        );
        let r = s.run("b", "tr-b", false, &[]);
        s.fails(
            &r,
            &[
                missing,
                "perturbation/upper/out/copy/values.txt differs (-golden +got):",
                "If no package owns upper, no update rewrites the inputs.",
            ],
        );
        s.lacks(&r, &[unowned]);
        let r = s.update("tr-unowned-noroot", &[]);
        s.passes(&r);
        let r = s.run("b", "tr-b", true, &[]);
        s.passes(&r);
        s.has_sections(
            TWICE,
            &[("perturbation/upper/in/do/out/values.txt", "A1 SEVEN\n")],
            &[],
        );

        // The root package registers the check again, and it reports upper.
        let r = s.update("tr-unowned", &[]);
        s.passes(&r);
        let r = s.normal("tr-unowned", &[]);
        s.fails(&r, &[unowned]);
        s.lacks(&r, &[missing]);
        s.has_sections(
            TWICE,
            &[("perturbation/upper/in/do/out/values.txt", "A1 SEVEN\n")],
            &[],
        );
        s.done();
    });
}

/// A package's file of tests, under its directory, as the sandbox writes
/// it.
fn tests_of(pkg: &str) -> String {
    format!("{pkg}/{PACKAGE_TEST_PATH}")
}

/// TestPerturbationOwnerUntested: a registry in a package with no tests/*.rs
/// file records what no test runs, so its package owns no perturbation: the
/// root-package check reports the perturbation as owned by no package, beside
/// the registry no test compares, and names each package whose registry
/// records that it owns the perturbation, so the fix restores its tests or
/// moves the Own, and makes no second owner. No update rewrites the
/// variant's inputs.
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
        let r = s.normal("tr-owns-looped", &[]);
        s.fails(
            &r,
            &[
                "b/testdata/hypercase.json is a registry, and b holds no tests/*.rs file, so no test compares it, and it still claims sections.",
                "the perturbation upper, of testdata/script/, is owned by no package, so nothing writes its variants' inputs, or judges them against what it makes. The registry of ./b records that its package owns the perturbation, and ./b holds no tests/*.rs file, so no test runs the perturbation there.\nRestore the tests of ./b, or delete its registry and give the perturbation to hypercase.Own in another package that registers its corpus type.",
            ],
        );
        s.lacks(
            &r,
            &["the perturbation looped, of testdata/script/, is owned by no package"],
        );
        s.edit(
            TWICE,
            "edit upper's input by hand",
            set("perturbation/upper/in/do/out/values.txt", "A1 SEVEN\n"),
        );
        let r = s.update("tr-owns-looped", &[]);
        s.passes(&r);
        s.has_sections(
            TWICE,
            &[("perturbation/upper/in/do/out/values.txt", "A1 SEVEN\n")],
            &[],
        );

        // A second package's registry records it too, and loses its tests.
        s.write_package_tests("c", "a package c over the corpus");
        let r = s.run("c", "tr-b-owns", true, &[]);
        s.passes(&r);
        s.remove(&tests_of("c"), "remove c's tests, and leave its registry");
        let r = s.normal("tr-owns-looped", &[]);
        s.fails(
            &r,
            &["the perturbation upper, of testdata/script/, is owned by no package, so nothing writes its variants' inputs, or judges them against what it makes. The registries of ./b and ./c record that their packages own the perturbation, and they hold no tests/*.rs file, so no test runs the perturbation there.\nRestore the tests of one of them and delete the others' registries, or delete all their registries and give the perturbation to hypercase.Own in another package that registers its corpus type."],
        );
        s.done();
    });
}

/// TestPerturbationListedUntested: a perturbation that only packages with no
/// tests/*.rs file list, in their corpus types, needs no owner, as a lift
/// that only they use doesn't: nothing beyond their registries' failures
/// is reported.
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
        let unowned = "the perturbation upper, of testdata/script/, is owned by no package";
        let r = s.normal("root-only", &[]);
        s.fails(&r, &[unowned]);

        s.remove(&tests_of("b"), "remove b's tests, and leave its registry");
        let r = s.normal("root-only", &[]);
        s.fails(
            &r,
            &["b/testdata/hypercase.json is a registry, and b holds no tests/*.rs file, so no test compares it, and it still claims sections."],
        );
        s.lacks(
            &r,
            &[
                "is owned by no package",
                "no registry claims",
                "lists a perturbation",
            ],
        );
        s.done();
    });
}

/// TestPerturbationOwnerDropped: a package that drops a perturbation from Own,
/// with no update, leaves its registry recording that it owns it, so the
/// root-package check, which reads the registries, still counts it as the
/// owner. The state reports itself: the package's own normal run fails on
/// its registry, and names the update, after which the root-package check
/// reports the perturbation owned by no package, and no update rewrites the
/// variant's inputs.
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
                "b/testdata/hypercase.json differs from what the package registers (-committed +registered):",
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
            &["the perturbation upper, of testdata/script/, is owned by no package"],
        );
        s.edit(
            TWICE,
            "edit upper's input by hand",
            set("perturbation/upper/in/do/out/values.txt", "A1 SEVEN\n"),
        );
        let r = s.update("tr-owns-looped", &[]);
        s.passes(&r);
        let r = s.run("b", "tr-b", true, &[]);
        s.passes(&r);
        s.has_sections(
            TWICE,
            &[("perturbation/upper/in/do/out/values.txt", "A1 SEVEN\n")],
            &[],
        );
        s.done();
    });
}

/// TestPerturbationOwners: the root-package check fails a perturbation no
/// package owns, or two own, and a corpus type two packages list
/// differently.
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
                "the perturbation looped, of testdata/script/, is owned by no package, so nothing writes its variants' inputs, or judges them against what it makes.\nGive it to hypercase.Own in one package that registers its corpus type.",
                "the perturbation upper, of testdata/script/, is owned by no package",
            ],
        );
        let r = s.update("perturbations", &[]);
        s.passes(&r);
        let r = s.run("b", "tr-b-owns", true, &[]);
        s.passes(&r);
        let r = s.normal("perturbations", &[]);
        s.fails(
            &r,
            &["the perturbation upper, of testdata/script/, is owned by . and ./b. One package owns each perturbation.\nOwn it in one of them."],
        );
        let r = s.run("b", "tr-b-differs", true, &[]);
        s.passes(&r);
        let r = s.normal("perturbations", &[]);
        s.fails(
            &r,
            &[&format!("the corpus directory script has two different corpus types:\n  .: {SCRIPT_TYPE}: \"Trees of instructions, under in/<tree>/, that the fixtures' columns follow.\"; the perturbation looped: \"Adds do/error and resolve/error, so echo and resolve err as on a cycle.\", gives [circular], keeps [], with a probe; the perturbation upper: \"Uppercases every file under do/out/.\", gives [], keeps [circular dangling], with a probe\n  ./b: {SCRIPT_TYPE}: \"Trees of instructions, under in/<tree>/, that the fixtures' columns follow.\"; the perturbation looped: \"Adds do/error and resolve/error, so echo and resolve err as on a cycle.\", gives [circular], keeps [], with a probe\n")],
        );
        s.done();
    });
}

/// TestPerturbationFailures: a perturbation that fails on a base, or makes a
/// variant that can't be one, fails in the package that owns it, and is
/// skipped in the others, in their updates and their normal runs.
#[test]
fn test_perturbation_failures() {
    let mut s = sandbox("TestPerturbationFailures", "perturbation-failures");
    s.write_package_tests("b", "a package b over the corpus");
    let want = [
        "script/error/perturbation/poke: Adds do/out/p.txt.\n    poke failed on the base: poke: the base is too big\n    Fix its jenny, or make its probe decline such a base.",
        "script/panic/perturbation/poke: Adds do/out/p.txt.\n    poke panicked on the base: boom\n    Fix its jenny.",
        "script/same/perturbation/poke: Adds do/out/p.txt.\n    poke made an input view equal to the base's. A variant changes the base.\n    Make its probe decline such a base.",
        "script/flat/perturbation/poke: Adds do/out/p.txt.\n    poke made a variant an archive can't hold:\n      perturbation/poke/in/flat: an input belongs in a tree, as perturbation/poke/in/<tree>/<file>",
        "script/marker/perturbation/poke: Adds do/out/p.txt.\n    poke made files an archive can't hold:\n      do/out/m.txt: its line 2 is shaped like a section marker",
        "script/nest/perturbation/poke: Adds do/out/p.txt.\n    poke made an input view no file tree holds: it holds tr/nest, and tr/nest/x below it.\n    Fix its jenny.",
        "script/probe-panic/perturbation/poke: Adds do/out/p.txt.\n    poke's probe panicked on the base: probe boom\n    Fix the probe.",
        "script/probe-none/perturbation/poke: Adds do/out/p.txt.\n    poke's probe said the base isn't for it, and gave no reason.\n    Fix the probe: when it says no, it says why.",
        "script/probe-lines/perturbation/poke: Adds do/out/p.txt.\n    poke's probe said the base isn't for it, and \"the base is\\ntoo small\" can't be held in a declined section: a reason is one line, not empty, with no space at either end\n    Fix the probe.",
    ];
    let r = s.update("poke", &[]);
    s.fails(&r, &want);
    let r = s.normal("poke", &[]);
    s.fails(&r, &want);
    s.fails(
        &r,
        &["script/probe-no/perturbation/poke: poke declines the base: the base is too small"],
    );
    for a in ["error", "same", "probe-no"] {
        s.cat(&format!("testdata/script/{a}.txtar"));
    }
    // A package that doesn't own the perturbation skips the variant on every
    // failure, in its update and in its normal run, and leaves the owner
    // to report why.
    let skipped: Vec<String> = [
        "error",
        "panic",
        "same",
        "flat",
        "marker",
        "nest",
        "probe-panic",
        "probe-none",
        "probe-lines",
    ]
    .iter()
    .map(|a| {
        format!(
            "script/{a}/perturbation/poke: the perturbation poke failed on the base, and the package that owns it reports why."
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
                "hypercase: the {kind} name {name} is reserved: a case's subtests name its variants variant/<name> and perturbation/<name>. Rename the {kind}."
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
                "hypercase: the perturbation looped both gives and keeps circular. Every variant has a property the perturbation gives: list it in Gives alone.".to_owned(),
            ),
            (
                "tr-gives-twice",
                "hypercase: the perturbation looped gives circular twice. List each property once.".to_owned(),
            ),
            (
                "tr-keeps-twice",
                "hypercase: the perturbation upper keeps dangling twice. List each property once.".to_owned(),
            ),
            ("col-variant", reserved("suite", "variant")),
            ("col-perturbation", reserved("suite", "perturbation")),
            ("lift-variant", reserved("lift", "variant")),
            ("lift-perturbation", reserved("lift", "perturbation")),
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
/// case runs.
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
                    "the perturbation looped, of the corpus type {SCRIPT_TYPE}, gives circular, and the package registers no property of that name.\nRegister the property, or remove it from looped's Gives."
                ),
            ),
            (
                "tr-unregistered-keeps",
                format!(
                    "the perturbation upper, of the corpus type {SCRIPT_TYPE}, keeps circular, and the package registers no property of that name.\nRegister the property, or remove it from upper's Keeps."
                ),
            ),
            (
                "tr-other-description",
                format!(
                    "the perturbation upper, of the corpus type {SCRIPT_TYPE}, keeps a property named circular, which the package registers with another description.\nKeep one declaration of circular, with one description: register it, and list it in upper's Keeps."
                ),
            ),
            (
                "tr-other-gives",
                format!(
                    "the perturbation looped, of the corpus type {SCRIPT_TYPE}, gives a property named circular, which the package registers with another description.\nKeep one declaration of circular, with one description: register it, and list it in looped's Gives."
                ),
            ),
        ] {
            let r = s.normal(reg, &[]);
            s.fails(&r, &[&want, "No case runs until the registrations agree."]);
            s.no_result(&r, "script");
        }
        // A perturbation with no description fails the run, and its
        // variants run.
        let r = s.normal("tr-no-description", &[]);
        s.fails(
        &r,
        &[&format!("the perturbation looped, of the corpus type {SCRIPT_TYPE}, has no description.\nAdd one: it says what the perturbation changes, in prose, and it describes each variant the perturbation makes.")],
    );
        s.result(&r, "script/twice/perturbation/looped/echo", Status::Fail);
        s.done();
    });
}
