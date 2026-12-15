// Ported from github.com/sdboyer/hypercase/step6_shared_test.go (38d7609).
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

//! Step 6: lifts across packages, over the fixture shared-ladder. The root
//! package, ., owns parse, resolve and evaluate, and ./b uses parse for its
//! suite outline.
//!
//! A package with tests is a directory with a manifest and a file under
//! tests/, where Go's has a _test.go file: the sandbox writes and removes
//! tests/corpus.rs where Go's writes and removes corpus_test.go.

mod common;

use common::*;
use hypercase_selftest::fixtures::SCRIPT_TYPE;
use hypercase_selftest::fixtures::lifts::GRID_TYPE;
use hypercase_selftest::sandbox::{PACKAGE_TEST_PATH, drop_sections};

/// A package's file of tests, under its directory, as the sandbox writes
/// it.
fn tests_of(pkg: &str) -> String {
    format!("{pkg}/{PACKAGE_TEST_PATH}")
}

#[test]
fn test_use() {
    run("TestUse", || {
        let mut s = sandbox("TestUse", "shared-ladder");
        let r = s.update("ladder-a", &[]);
        s.passes(&r);
        let r = s.run("b", "ladder-b", true, &[]);
        s.passes(&r);
        s.cat("testdata/script/x.txtar");
        let r = s.normal("ladder-a", &[]);
        s.passes(&r);
        let r = s.run("b", "ladder-b", false, &[]);
        s.passes(&r);

        // parse errs where no property says it should, so its test fails. Its
        // owner fails; b neither judges nor writes parse's case, drops what
        // parse writes to stderr, and lifting stops at parse, before its case
        // past it.
        s.write(
            "testdata/script/bad.txtar",
            b"parse errs on the script, and nothing says it should.\n-- in/parse/error --\nA1: not a number\n-- in/parse/stderr --\nparse: a warning\n-- in/outline/out/values.txt --\noutline 2\n",
            "a case parse wrongly errs on",
        );
        let b = s.run("b", "ladder-b", true, &[]);
        s.passes(&b);
        s.contains(
            &b,
            &["script/bad: lifting stopped at parse, on outline's path, where the lift returned an error, so it has no product for the case."],
        );
        s.has_sections(
            "testdata/script/bad.txtar",
            &[("out/outline/outcome", "stopped parse\n")],
            &["out/"],
        );
        let r = s.run("b", "ladder-b", false, &[]);
        s.passes(&r);
        let failed =
            "parse failed:\n  an error, and the input states none of malformed: A1: not a number";
        let r = s.normal("ladder-a", &[]);
        s.fails(&r, &[failed]);
        // The owner's update fails on the case too, and writes nothing for it,
        // only the outcomes of the cases past it.
        let r = s.update("ladder-a", &[]);
        s.fails(&r, &[failed]);
        s.has_sections(
            "testdata/script/bad.txtar",
            &[
                ("out/evaluate/outcome", "stopped parse\n"),
                ("out/resolve/outcome", "stopped parse\n"),
            ],
            &["out/parse/"],
        );
        if find(&s.read("testdata/script/bad.txtar"), b"-- out/parse/").is_some() {
            s.error("the owner's update wrote parse's case, whose test fails");
        }
        s.done();
    });
}

#[test]
fn test_root_check_lifts() {
    run("TestRootCheckLifts", || {
        let mut s = sandbox("TestRootCheckLifts", "shared-ladder");
        let r = s.update("ladder-a", &[]);
        s.passes(&r);
        let r = s.run("b", "ladder-b-owns", true, &[]);
        s.passes(&r);
        let r = s.normal("ladder-a", &[]);
        s.fails(
            &r,
            &["the column parse is owned by . and ./b, each as a lift. Column names are unique per corpus root, and one package owns each column.\nRename one of the lifts, or remove one. Of . and ./b, which own the lift, one that only reads its product removes its column by giving the lift to hypercase.Use in place of hypercase.Own."],
        );

        let r = s.run("b", "ladder-b", true, &[]);
        s.passes(&r);
        let r = s.update("ladder-a-useonly", &[]);
        s.passes(&r);
        let r = s.normal("ladder-a-useonly", &[]);
        s.fails(
            &r,
            &["the lift parse is used by . and ./b, and no package owns it, so its error is recorded nowhere.\nOwn the lift in one of them: give it to hypercase.Own in place of hypercase.Use."],
        );

        // ., ./b and ./c own parse: one rename or removal leaves two owners.
        let r = s.update("ladder-a", &[]);
        s.passes(&r);
        let r = s.run("b", "ladder-b-owns", true, &[]);
        s.passes(&r);
        s.write_package_tests("c", "a package c over the corpus");
        let r = s.run("c", "ladder-b-owns", true, &[]);
        s.passes(&r);
        let r = s.normal("ladder-a", &[]);
        s.fails(
            &r,
            &["the column parse is owned by ., ./b and ./c, each as a lift. Column names are unique per corpus root, and one package owns each column.\nRename or remove all but one of the lifts. Of ., ./b and ./c, which own the lift, one that only reads its product removes its column by giving the lift to hypercase.Use in place of hypercase.Own."],
        );
        s.done();
    });
}

/// A package that uses a lift reaches it from each corpus by the path the
/// lift's owner records. Here . owns parse and resolve, and ./b uses
/// resolve, and reaches it through parse2, a copy of parse it owns, so the
/// cells of resolve that ./b's cells past it are built through are cells
/// no package writes, and the root-package check fails. The paths check
/// finds resolve's cell of the case built through parse, where ./b's
/// evaluate cell is built through parse2. The failure states the two ways
/// the conflict ends, and applying either makes every run pass: ./b
/// reaches resolve by .'s path, using parse in place of parse2, or . by
/// ./b's, using parse2 in place of parse, and the cells of the copy given
/// up, which no package writes then, are deleted. Until they are, the
/// root-package check fails on them, as sections no registry claims.
#[test]
fn test_root_check_used_path() {
    run("TestRootCheckUsedPath", || {
        for (name, a, b, drop) in [
            (
                "b_gives_up_parse2",
                "ladder-a-paths",
                "ladder-b-shared-producer",
                "out/parse2/",
            ),
            (
                "a_gives_up_parse",
                "ladder-a-uses-producer",
                "ladder-b-producer",
                "out/parse/",
            ),
        ] {
            let mut s = sandbox(&format!("TestRootCheckUsedPath/{name}"), "shared-ladder");
            let r = s.run("b", "ladder-b-producer", true, &[]);
            s.passes(&r);
            let r = s.update("ladder-a-paths", &[]);
            s.passes(&r);
            s.cat("testdata/checks/paths.txt");
            // A check that reads the cells sees the break, whatever the
            // root-package check says.
            let built = "script evaluate: resolve's cell of script/x is built through parse, and the cell through parse2 past it\n";
            if !holds(&s.read("testdata/checks/paths.txt"), built) {
                s.error("the paths check finds no cell built otherwise than the cell past it");
            }
            let r = s.normal("ladder-a-paths", &[]);
            s.fails(
                &r,
                &["the lift resolve is used by ./b on the path testdata/script/ → parse2 → resolve, and ., which owns it, runs it on the path testdata/script/ → parse → resolve, so no package writes the cells of resolve that ./b's cells past it are built through.\nA package that uses a lift reaches it from each corpus by the path the lift's owner does: either ./b reaches resolve from testdata/script/ by .'s path, or . by ./b's. Making a way true may need other registrations to change, such as a lift that would then close a cycle or give a type a second path. If they reach it alike already, a registry is stale: run FIXTURE_UPDATE_GOLDEN=1 cargo test --workspace, which rewrites the registry of every package with tests."],
            );
            let n = r.count(" is used by ");
            if n != 1 {
                s.error(format!("the root-package check fails {n} times on lifts used otherwise than their owner reaches them, and should fail once"));
            }
            let r = s.run("b", "ladder-b-producer", false, &[]);
            s.passes(&r);

            let r = s.run("b", b, true, &[]);
            s.passes(&r);
            let r = s.update(a, &[]);
            s.passes(&r);
            let col = drop
                .strip_prefix("out/")
                .and_then(|c| c.strip_suffix('/'))
                .expect("a column's prefix");
            let r = s.normal(a, &[]);
            s.fails(
                &r,
                &[&format!("testdata/script/x.txtar: no registry claims {drop}inputs and {drop}outcome: no column named {col} runs over the corpus script.")],
            );
            s.edit(
                "testdata/script/x.txtar",
                "delete the cells no package writes now",
                drop_sections(drop),
            );
            let r = s.update(a, &[]);
            s.passes(&r);
            s.cat("testdata/checks/paths.txt");
            let r = s.normal(a, &[]);
            s.passes(&r);
            let r = s.run("b", b, false, &[]);
            s.passes(&r);
            s.done();
        }
    });
}

/// A registry in a package with no tests/*.rs file owns nothing, though it
/// still claims its sections. A column it and another package own is the
/// other's alone, and a lift it alone owns, which the root package uses, is
/// owned by no package, which the failure says, naming the package, or
/// each of them when two such packages own it. Nor does such a package use
/// a lift, so the failure never sends a person to it to own the lift, and
/// a suite it owns of the lift's name isn't named as the lift's owner.
#[test]
fn test_root_check_lift_owner_untested() {
    run("TestRootCheckLiftOwnerUntested", || {
        let mut s = sandbox("TestRootCheckLiftOwnerUntested", "shared-ladder");
        let r = s.update("ladder-a", &[]);
        s.passes(&r);
        let r = s.run("b", "ladder-b-owns", true, &[]);
        s.passes(&r);
        let r = s.normal("ladder-a", &[]);
        s.fails(
            &r,
            &["the column parse is owned by . and ./b, each as a lift."],
        );

        s.remove(&tests_of("b"), "remove b's tests, and leave its registry");
        let untested = "b/testdata/hypercase.json is a registry, and b holds no tests/*.rs file, so no test compares it, and it still claims sections.";
        let r = s.normal("ladder-a", &[]);
        s.fails(&r, &[untested]);
        s.lacks(&r, &["the column parse is owned by", "no registry claims"]);

        // The root package uses parse, which only b's registry owns.
        let r = s.update("ladder-a-useonly", &[]);
        s.passes(&r);
        let r = s.normal("ladder-a-useonly", &[]);
        s.fails(
            &r,
            &[
                untested,
                "the lift parse is used by ., and no package owns it, so its error is recorded nowhere. The registry of ./b records that its package owns the lift, and ./b holds no tests/*.rs file, so no test runs the lift there.\nRestore the tests of ./b, or delete its registry and own the lift in one of the packages that use it: give it to hypercase.Own in place of hypercase.Use.",
            ],
        );
        s.lacks(&r, &["no registry claims"]);

        // A second package's registry owns parse too, and loses its tests.
        s.write_package_tests("c", "a package c over the corpus");
        let r = s.run("c", "ladder-b-owns", true, &[]);
        s.passes(&r);
        s.remove(&tests_of("c"), "remove c's tests, and leave its registry");
        let r = s.normal("ladder-a-useonly", &[]);
        s.fails(
            &r,
            &["the lift parse is used by ., and no package owns it, so its error is recorded nowhere. The registries of ./b and ./c record that their packages own the lift, and they hold no tests/*.rs file, so no test runs the lift there.\nRestore the tests of one of them and delete the others' registries, or delete all their registries and own the lift in one of the packages that use it: give it to hypercase.Own in place of hypercase.Use."],
        );

        // b uses parse in place of owning it, and loses its tests again: only
        // c's registry owns parse, and b's use counts for nothing.
        s.write_package_tests("b", "restore b's tests");
        let r = s.run("b", "ladder-b", true, &[]);
        s.passes(&r);
        s.remove(&tests_of("b"), "remove b's tests, and leave its registry");
        let only = "the lift parse is used by ., and no package owns it, so its error is recorded nowhere. The registry of ./c records that its package owns the lift, and ./c holds no tests/*.rs file, so no test runs the lift there.\nRestore the tests of ./c, or delete its registry and own the lift in one of the packages that use it: give it to hypercase.Own in place of hypercase.Use.";
        let r = s.normal("ladder-a-useonly", &[]);
        s.fails(&r, &[only]);

        // b owns a suite named parse, and loses its tests again: the failure
        // still names only c as the lift's owner.
        s.write_package_tests("b", "restore b's tests");
        let r = s.run("b", "ladder-b-suite", true, &[]);
        s.passes(&r);
        s.remove(&tests_of("b"), "remove b's tests, and leave its registry");
        let r = s.normal("ladder-a-useonly", &[]);
        s.fails(&r, &[only]);
        s.done();
    });
}

/// A lift that only packages with no tests/*.rs file use needs no owner, as
/// a perturbation that only they list doesn't: nothing beyond their
/// registries' failures is reported.
#[test]
fn test_root_check_lift_used_untested() {
    let mut s = sandbox("TestRootCheckLiftUsedUntested", "shared-ladder");
    s.edit(
        "testdata/script/x.txtar",
        "remove the outcomes of the root package's lifts, which it owns no longer",
        drop_sections("out/"),
    );
    // The root package registers no corpus type, and b uses parse, which
    // no package owns.
    let r = s.update("root-only", &[]);
    s.passes(&r);
    let r = s.run("b", "ladder-b", true, &[]);
    s.passes(&r);
    let r = s.normal("root-only", &[]);
    s.fails(
        &r,
        &["the lift parse is used by ./b, and no package owns it, so its error is recorded nowhere."],
    );

    s.remove(&tests_of("b"), "remove b's tests, and leave its registry");
    let r = s.normal("root-only", &[]);
    s.fails(
        &r,
        &["b/testdata/hypercase.json is a registry, and b holds no tests/*.rs file, so no test compares it, and it still claims sections."],
    );
    s.lacks(&r, &["the lift parse", "no registry claims"]);
    s.done();
}

/// Lifts share the suites' column names, so a suite named like a lift that
/// another package uses collides with it, and is no owner of the lift,
/// which no package then owns. The collision names the lift's users in
/// place of its owners, says that owning the lift would add a column of
/// the name, and that removing the lift is dropping it from every user's
/// hypercase.Use. The users together count as one column, so two of them
/// leave the fix at one rename or removal. Owning the lift while the suite
/// holds its name would make the column owned twice, so the no-owner
/// failure says to own it once no suite shares its name. A suite named
/// like a lift another package owns is that column owned twice: the
/// failure says which owner holds which, and offers hypercase.Use to no
/// one, since the lift's one owner is the owner it needs.
#[test]
fn test_root_check_lift_suite_name() {
    run("TestRootCheckLiftSuiteName", || {
        let mut s = sandbox("TestRootCheckLiftSuiteName", "shared-ladder");
        let r = s.update("ladder-a-useonly", &[]);
        s.passes(&r);
        let r = s.run("b", "ladder-b-suite", true, &[]);
        s.passes(&r);
        let r = s.normal("ladder-a-useonly", &[]);
        s.fails(
            &r,
            &[
                "the column parse is owned by ./b as a suite, and used by . as a lift. Lifts share the suites' column names, which are unique per corpus root. No package owns the lift, and owning it would add a column of the name.\nRename the suite or the lift, or remove one. To remove the lift, drop it from hypercase.Use in every package that uses it.",
                "the lift parse is used by ., and no package owns it, so its error is recorded nowhere.\nOnce no suite shares the lift's name, own the lift in one of them: give it to hypercase.Own in place of hypercase.Use.",
            ],
        );
        s.lacks(
            &r,
            &[
                "\nOwn the lift",
                "Lifts share the suites' column names, which are unique per corpus root, and one package owns each column.",
            ],
        );

        // ./c uses the lift too.
        s.write_package_tests("c", "a package c over the corpus");
        let r = s.run("c", "ladder-b", true, &[]);
        s.passes(&r);
        let r = s.normal("ladder-a-useonly", &[]);
        s.fails(
            &r,
            &[
                "the column parse is owned by ./b as a suite, and used by . and ./c, each as a lift. Lifts share the suites' column names, which are unique per corpus root. No package owns the lift, and owning it would add a column of the name.\nRename the suite or the lift, or remove one. To remove the lift, drop it from hypercase.Use in every package that uses it.",
                "the lift parse is used by . and ./c, and no package owns it, so its error is recorded nowhere.\nOnce no suite shares the lift's name, own the lift in one of them: give it to hypercase.Own in place of hypercase.Use.",
            ],
        );
        s.lacks(&r, &["all but one"]);

        // The root package owns parse, and its update fails on what b's suite
        // wrote under the same name.
        let r = s.update("ladder-a", &[]);
        s.fails(
            &r,
            &["out/parse/values.txt is an output the run no longer produces."],
        );
        let r = s.normal("ladder-a", &[]);
        s.fails(
            &r,
            &["the column parse is owned by ./b as a suite, and by . as a lift. Lifts share the suites' column names, which are unique per corpus root, and one package owns each column.\nRename the suite or the lift, or remove one."],
        );
        s.lacks(&r, &["hypercase.Use", "the lift parse is used by"]);
        s.done();
    });
}

/// A suite named like a used lift, and an owner of the lift with no
/// tests/*.rs file, fail together: the collision, and the lift owned by no
/// package, naming the untested owner, whose fix waits on the collision's.
/// So they do with two untested owners, whose fix the wait leads too.
#[test]
fn test_root_check_lift_suite_name_untested() {
    run("TestRootCheckLiftSuiteNameUntested", || {
        let mut s = sandbox("TestRootCheckLiftSuiteNameUntested", "shared-ladder");
        let r = s.update("ladder-a-useonly", &[]);
        s.passes(&r);
        s.write_package_tests("c", "a package c over the corpus");
        let r = s.run("c", "ladder-b-owns", true, &[]);
        s.passes(&r);
        s.remove(&tests_of("c"), "remove c's tests, and leave its registry");
        let r = s.run("b", "ladder-b-suite", true, &[]);
        s.passes(&r);
        let collision = "the column parse is owned by ./b as a suite, and used by . as a lift. Lifts share the suites' column names, which are unique per corpus root. No package owns the lift, and owning it would add a column of the name.\nRename the suite or the lift, or remove one. To remove the lift, drop it from hypercase.Use in every package that uses it.";
        let r = s.normal("ladder-a-useonly", &[]);
        s.fails(
            &r,
            &[
                collision,
                "the lift parse is used by ., and no package owns it, so its error is recorded nowhere. The registry of ./c records that its package owns the lift, and ./c holds no tests/*.rs file, so no test runs the lift there.\nOnce no suite shares the lift's name, restore the tests of ./c, or delete its registry and own the lift in one of the packages that use it: give it to hypercase.Own in place of hypercase.Use.",
            ],
        );

        s.write_package_tests("d", "a package d over the corpus");
        let r = s.run("d", "ladder-b-owns", true, &[]);
        s.fails(
            &r,
            &["out/parse/values.txt is an output the run no longer produces."],
        );
        s.remove(&tests_of("d"), "remove d's tests, and leave its registry");
        let r = s.normal("ladder-a-useonly", &[]);
        s.fails(
            &r,
            &[
                collision,
                "the lift parse is used by ., and no package owns it, so its error is recorded nowhere. The registries of ./c and ./d record that their packages own the lift, and they hold no tests/*.rs file, so no test runs the lift there.\nOnce no suite shares the lift's name, restore the tests of one of them and delete the others' registries, or delete all their registries and own the lift in one of the packages that use it: give it to hypercase.Own in place of hypercase.Use.",
            ],
        );
        s.done();
    });
}

/// A name that three or four columns hold fails once, naming each
/// package's kind: a suite and two owners of the lift; two suites and one
/// owner; two suites and a lift only used, whose user counts as one
/// column; and two suites and two owners. One rename or removal leaves two
/// columns of the name or more, so the fix is to rename or remove all but
/// one. When two or more packages own the lift, they are named, and told
/// that one that only reads its product removes its column with
/// hypercase.Use.
#[test]
fn test_root_check_lift_suite_name_many() {
    run("TestRootCheckLiftSuiteNameMany", || {
        let mut s = sandbox("TestRootCheckLiftSuiteNameMany", "shared-ladder");
        let r = s.update("ladder-a", &[]);
        s.passes(&r);
        s.write_package_tests("c", "a package c over the corpus");

        // ./b owns a suite named parse, and . and ./c own the lift.
        let r = s.run("b", "ladder-b-suite", true, &[]);
        s.passes(&r);
        let r = s.run("c", "ladder-b-owns", true, &[]);
        s.fails(
            &r,
            &["out/parse/values.txt is an output the run no longer produces."],
        );
        let r = s.normal("ladder-a", &[]);
        s.fails(
            &r,
            &["the column parse is owned by ./b as a suite, and by . and ./c, each as a lift. Lifts share the suites' column names, which are unique per corpus root, and one package owns each column.\nRename or remove all but one of the columns. Of . and ./c, which own the lift, one that only reads its product removes its column by giving the lift to hypercase.Use in place of hypercase.Own."],
        );

        // ./b and ./c own suites named parse, and . owns the lift.
        let r = s.run("c", "ladder-b-suite", true, &[]);
        s.passes(&r);
        let r = s.normal("ladder-a", &[]);
        s.fails(
            &r,
            &["the column parse is owned by ./b and ./c, each as a suite, and by . as a lift. Lifts share the suites' column names, which are unique per corpus root, and one package owns each column.\nRename or remove all but one of the columns."],
        );
        s.lacks(
            &r,
            &[
                "hypercase.Use",
                "Column names are unique per corpus root, and one package owns each column.",
            ],
        );

        // . uses the lift, which no package owns, and ./b and ./c own suites
        // of its name: the same failure, with the lift's user in place of its
        // owner.
        let r = s.update("ladder-a-useonly", &[]);
        s.passes(&r);
        let r = s.normal("ladder-a-useonly", &[]);
        s.fails(
            &r,
            &[
                "the column parse is owned by ./b and ./c, each as a suite, and used by . as a lift. Lifts share the suites' column names, which are unique per corpus root. No package owns the lift, and owning it would add a column of the name.\nRename or remove all but one of the suites and the lift. To remove the lift, drop it from hypercase.Use in every package that uses it.",
                "the lift parse is used by ., and no package owns it, so its error is recorded nowhere.\nOnce no suite shares the lift's name, own the lift in one of them: give it to hypercase.Own in place of hypercase.Use.",
            ],
        );
        s.lacks(
            &r,
            &[
                "Column names are unique per corpus root, and one package owns each column.",
                "hypercase.Use in place of hypercase.Own",
            ],
        );

        // ./b and ./c own suites named parse, and . and ./d own the lift.
        s.write_package_tests("d", "a package d over the corpus");
        let r = s.run("d", "ladder-b-owns", true, &[]);
        s.fails(
            &r,
            &["out/parse/values.txt is an output the run no longer produces."],
        );
        let r = s.update("ladder-a", &[]);
        s.fails(
            &r,
            &["out/parse/values.txt is an output the run no longer produces."],
        );
        let r = s.normal("ladder-a", &[]);
        s.fails(
            &r,
            &["the column parse is owned by ./b and ./c, each as a suite, and by . and ./d, each as a lift. Lifts share the suites' column names, which are unique per corpus root, and one package owns each column.\nRename or remove all but one of the columns. Of . and ./d, which own the lift, one that only reads its product removes its column by giving the lift to hypercase.Use in place of hypercase.Own."],
        );
        s.done();
    });
}

/// Go: staleRegistry, step5_rootcheck_test.go's.
const STALE_REGISTRY: &str = " If they register one declaration already, a registry is stale: run FIXTURE_UPDATE_GOLDEN=1 cargo test --workspace, which rewrites the registry of every package with tests.";

/// Two corpus types of one directory under one corpus root fail the
/// root-package check, even when one is a registry's in a package with no
/// tests/*.rs file. Under two roots, neither refuses.
#[test]
fn test_root_check_corpus_types() {
    run("TestRootCheckCorpusTypes", || {
        let mut s = sandbox("TestRootCheckCorpusTypes", "shared-ladder");
        let r = s.update("ladder-a", &[]);
        s.passes(&r);
        let r = s.run("b", "ladder-b-grid", true, &[]);
        s.passes(&r);
        let two_types = format!(
            "the corpus directory script has two different corpus types:\n  .: {SCRIPT_TYPE}: \"Trees of instructions, under in/<tree>/, that the fixtures' columns follow.\"\n  ./b: {GRID_TYPE}: \"A grid, in the script directory.\"\nAn archive's directory gives its type. Declare the type once, in a package the others import, and register that declaration.{STALE_REGISTRY}"
        );
        let r = s.normal("ladder-a", &[]);
        s.fails(&r, &[&two_types]);
        s.remove(&tests_of("b"), "remove b's tests, and leave its registry");
        let r = s.normal("ladder-a", &[]);
        s.fails(
            &r,
            &[
                "b/testdata/hypercase.json is a registry, and b holds no tests/*.rs file, so no test compares it, and it still claims sections.",
                &two_types,
            ],
        );
        s.write_package_tests("b", "restore b's tests");
        s.run("b", "ladder-b-grid-other", true, &[]);
        let r = s.normal("ladder-a", &[]);
        s.lacks(&r, &["two different corpus types"]);
        s.done();
    });
}
