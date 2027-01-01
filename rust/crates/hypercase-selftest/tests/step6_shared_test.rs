// Ported from github.com/sdboyer/hypercase/step6_shared_test.go (38d7609).
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

//! Step 6: morphisms across packages, over the fixture shared-ladder. The
//! root package, ., owns parse, resolve and evaluate, and ./b uses parse
//! for its suite outline.
//!
//! A package with tests is a directory with a manifest and a file under
//! tests/, where Go's has a _test.go file: the sandbox writes and removes
//! tests/corpus.rs where Go's writes and removes corpus_test.go.

mod common;

use common::*;
use hypercase_selftest::fixtures::morphisms::{GRID_SPELLING, GRID_TYPE};
use hypercase_selftest::fixtures::{SCRIPT_SPELLING, SCRIPT_TYPE};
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
        s.cat_input("testdata/script/x.txtar");
        let r = s.normal("ladder-a", &[]);
        s.passes(&r);
        let r = s.run("b", "ladder-b", false, &[]);
        s.passes(&r);

        // parse errs where no flaw says it should, so its test fails. Its
        // owner fails; b neither judges nor writes parse's hypercase, drops what
        // parse writes to stderr, and the input stops at parse, before its
        // hypercase past it.
        s.write(
            "testdata/script/bad.txtar",
            b"parse errs on the script, and nothing says it should.\n-- in/parse/error --\nA1: not a number\n-- in/parse/stderr --\nparse: a warning\n-- in/outline/out/values.txt --\noutline 2\n",
            "an input parse wrongly errs on",
        );
        let b = s.run("b", "ladder-b", true, &[]);
        s.passes(&b);
        s.contains(
            &b,
            &["script/bad: the input stopped at parse, on outline's path, where the morphism returned an error, so it has no product for the input."],
        );
        s.has_sections(
            "testdata/script/bad.txtar",
            &[("out/outline/rust/outcome", "stopped parse\n")],
            &["out/"],
        );
        let r = s.run("b", "ladder-b", false, &[]);
        s.passes(&r);
        let failed =
            "parse failed:\n  an error, and the input states none of malformed: A1: not a number";
        let r = s.normal("ladder-a", &[]);
        s.fails(&r, &[failed]);
        // The owner's update fails on the input too, and writes nothing for it,
        // only the outcomes of the hypercases past it.
        let r = s.update("ladder-a", &[]);
        s.fails(&r, &[failed]);
        s.has_sections(
            "testdata/script/bad.txtar",
            &[
                ("out/evaluate/rust/outcome", "stopped parse\n"),
                ("out/resolve/rust/outcome", "stopped parse\n"),
            ],
            &["out/parse/rust/"],
        );
        if find(&s.read("testdata/script/bad.txtar"), b"-- out/parse/").is_some() {
            s.error("the owner's update wrote parse's hypercase, whose test fails");
        }
        s.done();
    });
}

#[test]
fn test_root_check_morphisms() {
    run("TestRootCheckMorphisms", || {
        let mut s = sandbox("TestRootCheckMorphisms", "shared-ladder");
        let r = s.update("ladder-a", &[]);
        s.passes(&r);
        let r = s.run("b", "ladder-b-owns", true, &[]);
        s.passes(&r);
        let r = s.normal("ladder-a", &[]);
        s.fails(
            &r,
            &[&disagree(
                "the test parse/rust is owned by . and ./b, each as a morphism. Test names are unique per language per corpus root, and one package owns each test.",
                "Rename one of the morphisms, or remove one. Of . and ./b, which own the morphism, one that only reads its product stops owning it by giving the morphism to hypercase.Use in place of hypercase.Own.",
            )],
        );

        let r = s.run("b", "ladder-b", true, &[]);
        s.passes(&r);
        let r = s.update("ladder-a-useonly", &[]);
        s.passes(&r);
        let r = s.normal("ladder-a-useonly", &[]);
        s.fails(
            &r,
            &["the morphism parse/rust is used by . and ./b, and no package owns it, so its error is recorded nowhere.\nOwn the morphism in one of them: give it to hypercase.Own in place of hypercase.Use."],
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
            &[&disagree(
                "the test parse/rust is owned by ., ./b and ./c, each as a morphism. Test names are unique per language per corpus root, and one package owns each test.",
                "Rename or remove all but one of the morphisms. Of ., ./b and ./c, which own the morphism, one that only reads its product stops owning it by giving the morphism to hypercase.Use in place of hypercase.Own.",
            )],
        );
        s.done();
    });
}

/// A package that uses a morphism reaches it from each corpus by the path
/// the morphism's owner records. Here . owns parse and resolve, and ./b
/// uses resolve, and reaches it through parse2, a copy of parse it owns, so
/// the hypercases of resolve that ./b's hypercases past it are built through are
/// hypercases no package writes, and the root-package check fails. The paths
/// check finds resolve's hypercase of the input built through parse, where ./b's
/// evaluate hypercase is built through parse2. The failure states the two ways
/// the conflict ends, and applying either makes every run pass: ./b reaches
/// resolve by .'s path, using parse in place of parse2, or . by ./b's,
/// using parse2 in place of parse. The update of the package that gives its
/// copy up deletes the copy's hypercases, which are files of its own harness
/// directory only.
#[test]
fn test_root_check_used_path() {
    run("TestRootCheckUsedPath", || {
        for (name, a, b, test) in [
            (
                "b_gives_up_parse2",
                "ladder-a-paths",
                "ladder-b-shared-producer",
                "parse2",
            ),
            (
                "a_gives_up_parse",
                "ladder-a-uses-producer",
                "ladder-b-producer",
                "parse",
            ),
        ] {
            let mut s = sandbox(&format!("TestRootCheckUsedPath/{name}"), "shared-ladder");
            let r = s.run("b", "ladder-b-producer", true, &[]);
            s.passes(&r);
            let r = s.update("ladder-a-paths", &[]);
            s.passes(&r);
            s.cat("testdata/hypercase/rust/_top/checks/paths.txt");
            // A check that reads the hypercases sees the break, whatever the
            // root-package check says.
            let built = "script evaluate/rust: resolve/rust's hypercase of script/x is built through parse/rust, and the hypercase through parse2/rust past it\n";
            if !holds(&s.read("testdata/hypercase/rust/_top/checks/paths.txt"), built) {
                s.error("the paths check finds no hypercase built otherwise than the hypercase past it");
            }
            let r = s.normal("ladder-a-paths", &[]);
            s.fails(
                &r,
                &["the morphism resolve/rust is used by ./b on the path testdata/script/ → parse2 → resolve, and ., which owns it, runs it on the path testdata/script/ → parse → resolve, so no package writes the hypercases of resolve that ./b's hypercases past it are built through.\nA package that uses a morphism reaches it from each corpus by the path the morphism's owner does: either ./b reaches resolve from testdata/script/ by .'s path, or . by ./b's. Making a way true may need other registrations to change, such as a morphism that would then close a cycle or give a type a second path. If they reach it alike already, a registry is stale. Each registry's update rewrites it: run FIXTURE_UPDATE_GOLDEN=1 cargo test --workspace at the repository's top."],
            );
            let n = r.count(" is used by ");
            if n != 1 {
                s.error(format!("the root-package check fails {n} times on morphisms used otherwise than their owner reaches them, and should fail once"));
            }
            let r = s.run("b", "ladder-b-producer", false, &[]);
            s.passes(&r);

            let r = s.run("b", b, true, &[]);
            s.passes(&r);
            let r = s.update(a, &[]);
            s.passes(&r);
            s.none_match(
                &format!("/script/x.hypercase/out/{test}/"),
                &format!("no package registers {test} now"),
            );
            s.cat("testdata/hypercase/rust/_top/checks/paths.txt");
            let r = s.normal(a, &[]);
            s.passes(&r);
            let r = s.run("b", b, false, &[]);
            s.passes(&r);
            s.done();
        }
    });
}

/// The run refuses a registry in a package with no tests/*.rs file, though
/// the root package uses a morphism that only that registry owns. So the
/// run says nothing of a test the registry and another package both own,
/// and the root-package check, which would report the morphism as owned by
/// no package, doesn't run. With two such packages, the run refuses each
/// registry. An update fails on neither: it logs each.
#[test]
fn test_root_check_morphism_owner_untested() {
    run("TestRootCheckMorphismOwnerUntested", || {
        let mut s = sandbox("TestRootCheckMorphismOwnerUntested", "shared-ladder");
        let r = s.update("ladder-a", &[]);
        s.passes(&r);
        let r = s.run("b", "ladder-b-owns", true, &[]);
        s.passes(&r);
        let r = s.normal("ladder-a", &[]);
        s.fails(
            &r,
            &["the registries of the workspace-root corpus disagree: the test parse/rust is owned by . and ./b, each as a morphism."],
        );

        s.remove(&tests_of("b"), "remove b's tests, and leave its registry");
        let refused_b = untested_refusal("testdata/hypercase/rust/b/registry.json");
        let r = s.normal("ladder-a", &[]);
        s.fails(&r, &[&refused_b]);
        s.lacks(
            &r,
            &["the test parse/rust is owned by", "no registry claims"],
        );

        // The root package uses parse, which only b's registry owns.
        let logged_b = update_refusal(&[&format!(
            "testdata/hypercase/rust/b/registry.json: {UNTESTED_WHY}"
        )]);
        let r = s.update("ladder-a-useonly", &[]);
        s.passes(&r);
        s.contains(&r, &[&logged_b]);
        let r = s.normal("ladder-a-useonly", &[]);
        s.fails(&r, &[&refused_b]);
        s.lacks(
            &r,
            &["the morphism parse/rust is used by", "no registry claims"],
        );

        // A second package's registry owns parse too, and loses its tests.
        s.write_package_tests("c", "a package c over the corpus");
        let r = s.run("c", "ladder-b-owns", true, &[]);
        s.passes(&r);
        s.contains(&r, &[&logged_b]);
        s.remove(&tests_of("c"), "remove c's tests, and leave its registry");
        let r = s.normal("ladder-a-useonly", &[]);
        s.fails(
            &r,
            &[
                &refused_b,
                &untested_refusal("testdata/hypercase/rust/c/registry.json"),
            ],
        );
        s.lacks(&r, &["the morphism parse/rust is used by"]);
        s.done();
    });
}

/// Of a morphism that only packages with no tests/*.rs file use, the run
/// refuses those packages' registries, and reports nothing beyond.
#[test]
fn test_root_check_morphism_used_untested() {
    run("TestRootCheckMorphismUsedUntested", || {
        let mut s = sandbox("TestRootCheckMorphismUsedUntested", "shared-ladder");
        s.edit(
            "testdata/script/x.txtar",
            "remove the outcomes of the root package's morphisms, which it owns no longer",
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
            &["the morphism parse/rust is used by ./b, and no package owns it, so its error is recorded nowhere."],
        );

        s.remove(&tests_of("b"), "remove b's tests, and leave its registry");
        let r = s.normal("root-only", &[]);
        s.fails(
            &r,
            &[&untested_refusal("testdata/hypercase/rust/b/registry.json")],
        );
        s.lacks(&r, &["the morphism parse", "no registry claims"]);
        s.done();
    });
}

/// Morphisms share the suites' test names, so a suite named like a
/// morphism that another package uses collides with it, and is no owner of
/// the morphism, which no package then owns. The registries disagree: the
/// disagreement names the morphism's users in place of its owners, says
/// that owning the morphism would add a test of the name, and that
/// removing the morphism is dropping it from every user's hypercase.Use.
/// The users together count as one test, so two of them leave the fix at
/// one rename or removal. The root-package check, which would say no
/// package owns the morphism, doesn't run. A suite named like a morphism
/// another package owns is that test owned twice: the disagreement says
/// which package owns it as which, and offers hypercase.Use to no one,
/// since the morphism's one owner is the owner it needs.
#[test]
fn test_root_check_morphism_suite_name() {
    run("TestRootCheckMorphismSuiteName", || {
        let mut s = sandbox("TestRootCheckMorphismSuiteName", "shared-ladder");
        let r = s.update("ladder-a-useonly", &[]);
        s.passes(&r);
        let r = s.run("b", "ladder-b-suite", true, &[]);
        s.passes(&r);
        let r = s.normal("ladder-a-useonly", &[]);
        s.fails(
            &r,
            &[&disagree(
                "the test parse/rust is owned by ./b as a suite, and used by . as a morphism. Morphisms share the suites' test names, which are unique per language per corpus root. No package owns the morphism, and owning it would add a test of the name.",
                "Rename the suite or the morphism, or remove one. To remove the morphism, drop it from hypercase.Use in every package that uses it.",
            )],
        );
        s.lacks(
            &r,
            &[
                "the morphism parse/rust is used by",
                "Morphisms share the suites' test names, which are unique per language per corpus root, and one package owns each test.",
            ],
        );

        // ./c uses the morphism too.
        s.write_package_tests("c", "a package c over the corpus");
        let r = s.run("c", "ladder-b", true, &[]);
        s.passes(&r);
        let r = s.normal("ladder-a-useonly", &[]);
        s.fails(
            &r,
            &[&disagree(
                "the test parse/rust is owned by ./b as a suite, and used by . and ./c, each as a morphism. Morphisms share the suites' test names, which are unique per language per corpus root. No package owns the morphism, and owning it would add a test of the name.",
                "Rename the suite or the morphism, or remove one. To remove the morphism, drop it from hypercase.Use in every package that uses it.",
            )],
        );
        s.lacks(&r, &["all but one", "the morphism parse/rust is used by"]);

        // The root package owns parse. Its update writes parse's hypercase in its
        // own harness directory, and reads nothing of what b's suite of the
        // same name wrote in b's, so it passes, and logs the disagreement.
        let r = s.update("ladder-a", &[]);
        s.passes(&r);
        let r = s.normal("ladder-a", &[]);
        s.fails(
            &r,
            &[&disagree(
                "the test parse/rust is owned by ./b as a suite, and by . as a morphism. Morphisms share the suites' test names, which are unique per language per corpus root, and one package owns each test.",
                "Rename the suite or the morphism, or remove one.",
            )],
        );
        s.lacks(&r, &["hypercase.Use", "the morphism parse/rust is used by"]);
        s.done();
    });
}

/// A suite named like a used morphism, beside an owner of the morphism
/// with no tests/*.rs file: the run refuses the owner's registry, and says
/// nothing of the collision, or of the morphism owned by no package. An
/// update fails on the registry not at all: it logs it.
#[test]
fn test_root_check_morphism_suite_name_untested() {
    run("TestRootCheckMorphismSuiteNameUntested", || {
        let mut s = sandbox("TestRootCheckMorphismSuiteNameUntested", "shared-ladder");
        let r = s.update("ladder-a-useonly", &[]);
        s.passes(&r);
        s.write_package_tests("c", "a package c over the corpus");
        let r = s.run("c", "ladder-b-owns", true, &[]);
        s.passes(&r);
        s.remove(&tests_of("c"), "remove c's tests, and leave its registry");
        let refused_c = untested_refusal("testdata/hypercase/rust/c/registry.json");
        let r = s.run("b", "ladder-b-suite", true, &[]);
        s.passes(&r);
        s.contains(
            &r,
            &[&update_refusal(&[&format!(
                "testdata/hypercase/rust/c/registry.json: {UNTESTED_WHY}"
            )])],
        );
        let r = s.normal("ladder-a-useonly", &[]);
        s.fails(&r, &[&refused_c]);
        s.lacks(
            &r,
            &[
                "Morphisms share the suites' test names",
                "the morphism parse/rust is used by",
            ],
        );
        s.done();
    });
}

/// A name that three or four tests hold fails once, naming each package's
/// kind: a suite and two owners of the morphism; two suites and one owner;
/// two suites and a morphism only used, whose user counts as one test; and
/// two suites and two owners. One rename or removal leaves two tests of the
/// name or more, so the fix is to rename or remove all but one. When two or
/// more packages own the morphism, they are named, and told that one that
/// only reads its product removes its test with hypercase.Use.
#[test]
fn test_root_check_morphism_suite_name_many() {
    run("TestRootCheckMorphismSuiteNameMany", || {
        let mut s = sandbox("TestRootCheckMorphismSuiteNameMany", "shared-ladder");
        let r = s.update("ladder-a", &[]);
        s.passes(&r);
        s.write_package_tests("c", "a package c over the corpus");

        // ./b owns a suite named parse, and . and ./c own the morphism. Each
        // package's update writes only its own harness directory, so none
        // reads another's files of the name, and each passes.
        let r = s.run("b", "ladder-b-suite", true, &[]);
        s.passes(&r);
        let r = s.run("c", "ladder-b-owns", true, &[]);
        s.passes(&r);
        let r = s.normal("ladder-a", &[]);
        s.fails(
            &r,
            &[&disagree(
                "the test parse/rust is owned by ./b as a suite, and by . and ./c, each as a morphism. Morphisms share the suites' test names, which are unique per language per corpus root, and one package owns each test.",
                "Rename or remove all but one of the tests. Of . and ./c, which own the morphism, one that only reads its product stops owning it by giving the morphism to hypercase.Use in place of hypercase.Own.",
            )],
        );

        // ./b and ./c own suites named parse, and . owns the morphism.
        let r = s.run("c", "ladder-b-suite", true, &[]);
        s.passes(&r);
        let r = s.normal("ladder-a", &[]);
        s.fails(
            &r,
            &[&disagree(
                "the test parse/rust is owned by ./b and ./c, each as a suite, and by . as a morphism. Morphisms share the suites' test names, which are unique per language per corpus root, and one package owns each test.",
                "Rename or remove all but one of the tests.",
            )],
        );
        s.lacks(
            &r,
            &[
                "hypercase.Use",
                "Test names are unique per language per corpus root, and one package owns each test.",
            ],
        );

        // . uses the morphism, which no package owns, and ./b and ./c own
        // suites of its name: the same failure, with the morphism's user
        // in place of its owner.
        let r = s.update("ladder-a-useonly", &[]);
        s.passes(&r);
        let r = s.normal("ladder-a-useonly", &[]);
        s.fails(
            &r,
            &[&disagree(
                "the test parse/rust is owned by ./b and ./c, each as a suite, and used by . as a morphism. Morphisms share the suites' test names, which are unique per language per corpus root. No package owns the morphism, and owning it would add a test of the name.",
                "Rename or remove all but one of the suites and the morphism. To remove the morphism, drop it from hypercase.Use in every package that uses it.",
            )],
        );
        s.lacks(
            &r,
            &[
                "Test names are unique per language per corpus root, and one package owns each test.",
                "hypercase.Use in place of hypercase.Own",
                "the morphism parse/rust is used by",
            ],
        );

        // ./b and ./c own suites named parse, and . and ./d own the
        // morphism.
        s.write_package_tests("d", "a package d over the corpus");
        let r = s.run("d", "ladder-b-owns", true, &[]);
        s.passes(&r);
        let r = s.update("ladder-a", &[]);
        s.passes(&r);
        let r = s.normal("ladder-a", &[]);
        s.fails(
            &r,
            &[&disagree(
                "the test parse/rust is owned by ./b and ./c, each as a suite, and by . and ./d, each as a morphism. Morphisms share the suites' test names, which are unique per language per corpus root, and one package owns each test.",
                "Rename or remove all but one of the tests. Of . and ./d, which own the morphism, one that only reads its product stops owning it by giving the morphism to hypercase.Use in place of hypercase.Own.",
            )],
        );
        s.done();
    });
}

/// Go: staleRegistry, step5_rootcheck_test.go's.
const STALE_REGISTRY: &str = " If they register one declaration already, a registry is stale. Each registry's update rewrites it: run FIXTURE_UPDATE_GOLDEN=1 cargo test --workspace at the repository's top.";

/// Two corpus types of one directory under one corpus root are registries
/// that disagree, which fails the run. Once the package of one loses its
/// tests, the run refuses its registry, and says nothing of the types.
/// Under two roots, neither refuses: once b runs over the corpus root
/// other, its update rewrites its one registry to name other, and leaves
/// none that names the workspace-root corpus, so the disagreement ends.
#[test]
fn test_root_check_corpus_types() {
    run("TestRootCheckCorpusTypes", || {
        let mut s = sandbox("TestRootCheckCorpusTypes", "shared-ladder");
        let r = s.update("ladder-a", &[]);
        s.passes(&r);
        let r = s.run("b", "ladder-b-grid", true, &[]);
        s.passes(&r);
        let two_types = disagree(
            &format!(
                "the corpus directory script has two different corpus types:\n  . in rust: {SCRIPT_SPELLING} ({SCRIPT_TYPE}): \"Trees of instructions, under in/<tree>/, that the fixtures' tests follow.\"\n  ./b in rust: {GRID_SPELLING} ({GRID_TYPE}): \"A grid, in the script directory.\"\nAn archive's directory gives its type."
            ),
            &format!(
                "Declare the type once, in a package the others import, and register that declaration.{STALE_REGISTRY}"
            ),
        );
        let r = s.normal("ladder-a", &[]);
        s.fails(&r, &[&two_types]);
        s.remove(&tests_of("b"), "remove b's tests, and leave its registry");
        let r = s.normal("ladder-a", &[]);
        s.fails(
            &r,
            &[&untested_refusal("testdata/hypercase/rust/b/registry.json")],
        );
        s.lacks(&r, &["two different corpus types"]);
        s.write_package_tests("b", "restore b's tests");
        std::fs::create_dir(s.path("other"))
            .unwrap_or_else(|e| panic!("making the directory other: {e}"));
        s.note("other is a directory, the corpus root b's registration names");
        s.run("b", "ladder-b-grid-other", true, &[]);
        s.names_root("testdata/hypercase/rust/b/registry.json", "other");
        s.none_match("/rust/b/script/x.hypercase/", "b runs over no archive x now");
        let r = s.normal("ladder-a", &[]);
        s.lacks(&r, &["two different corpus types"]);
        s.done();
    });
}
