// Ported from github.com/sdboyer/hypercase/step5_rootcheck_test.go (38d7609).
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

//! Step 5: the root-package check, over the fixture shared.
//!
//! A package with tests is a directory with a manifest and a file under
//! tests/, where Go's has a _test.go file: the sandbox writes and removes
//! tests/corpus.rs where Go's writes and removes corpus_test.go.

mod common;

use common::*;
use hypercase::internal::registry;
use hypercase_selftest::fixtures::SCRIPT_TYPE;
use hypercase_selftest::sandbox::{PACKAGE_TEST_PATH, drop_sections, insert};

const TWICE: &str = "testdata/script/twice.txtar";

fn child(pkg: &'static str, registration: &'static str) -> ChildRun<'static> {
    ChildRun {
        pkg,
        registration,
        update: true,
    }
}

/// Runs the strip command a run's message names, with `flag`, and checks
/// it passed.
fn strip_printed(s: &mut Sandbox, r: &Run, flag: &[&str]) -> Vec<String> {
    let cmd = s.printed_strip(r, flag);
    let args: Vec<&str> = cmd.iter().map(String::as_str).collect();
    let out = s.strip(&args);
    s.passes(&out);
    cmd
}

#[test]
fn test_root_check_removed_suite() {
    run("TestRootCheckRemovedSuite", || {
        let mut s = sandbox("TestRootCheckRemovedSuite", "shared");
        let before = s.read(TWICE);
        let r = s.run("b", "pkg-b-gone", true, &[]);
        s.passes(&r);
        let want = "testdata/script/twice.txtar: no registry claims out/shout/inputs, out/shout/outcome and out/shout/values.txt: no column named shout runs over the corpus script.\nIf a column should write them, register the column. If not, run hypercase strip -root . -column shout at the workspace root. It removes shout's sections from every archive under the workspace-root corpus, but a frozen cell's, and lists what it leaves. Then run FIXTURE_UPDATE_GOLDEN=1 cargo test --workspace until it changes nothing, and read what it reports.";
        let r = s.normal("pkg-a", &[]);
        s.fails(&r, &[want]);
        let r = s.update("pkg-a", &[]);
        s.passes(&r);
        s.same(TWICE, &before);
        let r = s.normal("pkg-a", &[]);
        s.fails(&r, &[want]);
        // The command the message names, then the update, leave the check
        // passing.
        strip_printed(&mut s, &r, &["-column", "shout"]);
        for r in s.settle(&[child("", "pkg-a"), child("b", "pkg-b-gone")]) {
            s.passes(&r);
        }
        s.has_sections(TWICE, &[], &["out/shout/"]);
        let r = s.normal("pkg-a", &[]);
        s.passes(&r);
        s.done();
    });
}

/// Under a corpus root other than the workspace root, the message names it
/// with -root, as the workspace root sees it, and the command it names,
/// run there, strips that corpus root alone.
#[test]
fn test_root_check_removed_suite_root() {
    run("TestRootCheckRemovedSuiteRoot", || {
        let mut s = sandbox("TestRootCheckRemovedSuiteRoot", "shared");
        let corp = "corp/testdata/script/twice.txtar";
        let data = s.read(TWICE);
        s.write(
            corp,
            &data,
            "a corpus under the root corp, whose package registers echo alone",
        );
        let r = s.update("corp-a", &[]);
        s.passes(&r);
        let r = s.normal("corp-a", &[]);
        s.fails(
            &r,
            &[&format!("{corp}: no registry claims out/shout/inputs, out/shout/outcome and out/shout/values.txt: no column named shout runs over the corpus script.\nIf a column should write them, register the column. If not, run hypercase strip -root corp -column shout at the workspace root.")],
        );
        let before = s.read(TWICE);
        strip_printed(&mut s, &r, &["-column", "shout"]);
        for r in s.settle(&[child("", "corp-a")]) {
            s.passes(&r);
        }
        s.has_sections(corp, &[], &["out/shout/"]);
        s.same(TWICE, &before);
        let r = s.normal("corp-a", &[]);
        s.passes(&r);
        s.done();
    });
}

/// A corpus root whose path has a space is quoted in the strip command the
/// message names, so that a shell reads the path as one word.
#[test]
fn test_root_check_removed_suite_spaced() {
    run("TestRootCheckRemovedSuiteSpaced", || {
        let mut s = sandbox("TestRootCheckRemovedSuiteSpaced", "shared");
        let corp = "my corp/testdata/script/twice.txtar";
        let data = s.read(TWICE);
        s.write(
            corp,
            &data,
            "a corpus under the root \"my corp\", whose package registers echo alone",
        );
        let r = s.update("spaced-a", &[]);
        s.passes(&r);
        let r = s.normal("spaced-a", &[]);
        s.fails(
            &r,
            &[&format!("{corp}: no registry claims out/shout/inputs, out/shout/outcome and out/shout/values.txt: no column named shout runs over the corpus script.\nIf a column should write them, register the column. If not, run hypercase strip -root 'my corp' -column shout at the workspace root.")],
        );
        s.done();
    });
}

/// A removed suite's sections, in a cell a gaps line marks. Strip leaves a
/// marked cell's sections, so the message says to remove the line before
/// the strip. Strip run with the line still there leaves the sections, and
/// the check still fails on them; once the line is gone, strip and the
/// update leave the check passing.
#[test]
fn test_root_check_removed_suite_marked() {
    run("TestRootCheckRemovedSuiteMarked", || {
        let mut s = sandbox("TestRootCheckRemovedSuiteMarked", "shared");
        let r = s.run("b", "pkg-b-gone", true, &[]);
        s.passes(&r);
        s.edit(
            TWICE,
            "a gaps line marks shout's cell",
            insert(
                "gaps",
                "shout Prints A1 as SIX. Waits on sheets#15.\n",
                "out/",
            ),
        );
        let line = "testdata/script/twice.txtar: gaps, line 1, names shout, and no registry has a column of that name over the corpus script.\nRegister the column, or remove the line.";
        let want = "testdata/script/twice.txtar: no registry claims out/shout/inputs, out/shout/outcome and out/shout/values.txt: no column named shout runs over the corpus script.\nIf a column should write them, register the column. If not, remove gaps line 1, which marks a cell of theirs, so that strip removes them; then run hypercase strip -root . -column shout at the workspace root. It removes shout's sections from every archive under the workspace-root corpus, but a frozen cell's, and lists what it leaves. Then run FIXTURE_UPDATE_GOLDEN=1 cargo test --workspace until it changes nothing, and read what it reports.";
        let r = s.normal("pkg-a", &[]);
        s.fails(&r, &[line, want]);
        let cmd = s.printed_strip(&r, &["-column", "shout"]);
        let args: Vec<&str> = cmd.iter().map(String::as_str).collect();

        // Strip, with the line still there, leaves the sections.
        let r = s.strip(&args);
        s.passes(&r);
        s.contains(
            &r,
            &["testdata/script/twice.txtar: left the cell shout, frozen by its known gap, gaps line 1; hypercase strip -column shout -frozen strips it, and shout's other frozen cells\n"],
        );
        let r = s.normal("pkg-a", &[]);
        s.fails(&r, &[line, want]);

        s.edit(
            TWICE,
            "remove the line, as the message says",
            drop_sections("gaps"),
        );
        let r = s.strip(&args);
        s.passes(&r);
        for r in s.settle(&[child("", "pkg-a"), child("b", "pkg-b-gone")]) {
            s.passes(&r);
        }
        s.has_sections(TWICE, &[], &["out/shout/"]);
        let r = s.normal("pkg-a", &[]);
        s.passes(&r);
        s.done();
    });
}

/// A via/ of no column, in a cell a gaps line marks. No registry says the
/// column is no file lift, so strip reads the via/ as part of the marked
/// cell and leaves it, and the message says to remove the line before the
/// strip, as for a removed suite's sections. Once the line is gone, strip
/// and the update leave the check passing.
#[test]
fn test_root_check_via_marked() {
    run("TestRootCheckViaMarked", || {
        let mut s = sandbox("TestRootCheckViaMarked", "shared");
        s.edit(
            TWICE,
            "a product no file lift makes, in a cell a gaps line marks",
            |a| {
                insert(
                    "gaps",
                    "nobody Writes A1's product. Waits on sheets#16.\n",
                    "out/",
                )(a);
                insert("via/nobody/script/A1", "3\n", "out/")(a);
            },
        );
        let line = "testdata/script/twice.txtar: gaps, line 1, names nobody, and no registry has a column of that name over the corpus script.\nRegister the column, or remove the line.";
        let want = "testdata/script/twice.txtar: no registry claims via/nobody/script/A1: no file lift named nobody runs over the corpus script.\nIf a file lift should write them, register it. If not, remove gaps line 1, which marks a cell of theirs, so that strip removes them; then run hypercase strip -root . -column nobody at the workspace root.";
        let r = s.normal("pkg-a", &[]);
        s.fails(&r, &[line, want]);
        let cmd = s.printed_strip(&r, &["-column", "nobody"]);
        let args: Vec<&str> = cmd.iter().map(String::as_str).collect();

        // Strip, with the line still there, leaves the section.
        let r = s.strip(&args);
        s.passes(&r);
        s.contains(
            &r,
            &["testdata/script/twice.txtar: left the cell nobody, frozen by its known gap, gaps line 1; "],
        );
        let r = s.normal("pkg-a", &[]);
        s.fails(&r, &[line, want]);

        s.edit(
            TWICE,
            "remove the line, as the message says",
            drop_sections("gaps"),
        );
        let r = s.strip(&args);
        s.passes(&r);
        for r in s.settle(&[child("", "pkg-a")]) {
            s.passes(&r);
        }
        s.has_sections(TWICE, &[], &["via/nobody/"]);
        let r = s.normal("pkg-a", &[]);
        s.passes(&r);
        s.done();
    });
}

/// A suite two packages own is one rename or removal from a unique name,
/// and one three own is two.
#[test]
fn test_root_check_test_twice() {
    run("TestRootCheckTestTwice", || {
        let mut s = sandbox("TestRootCheckTestTwice", "shared");
        s.run("b", "pkg-b-echo", true, &[]);
        let r = s.normal("pkg-a", &[]);
        s.fails(
            &r,
            &["the column echo is owned by . and ./b, each as a suite. Column names are unique per corpus root, and one package owns each column.\nRename one of the suites, or remove one."],
        );
        s.lacks(&r, &["hypercase.Use"]);

        s.write_package_tests("c", "a package c over the corpus");
        s.run("c", "pkg-b-echo", true, &[]);
        let r = s.normal("pkg-a", &[]);
        s.fails(
            &r,
            &["the column echo is owned by ., ./b and ./c, each as a suite. Column names are unique per corpus root, and one package owns each column.\nRename or remove all but one of the suites."],
        );
        s.lacks(&r, &["hypercase.Use"]);
        s.done();
    });
}

/// What the root-package check adds to the fix of two registries' entries
/// that differ: they may differ where the packages' code agrees, in a
/// registry that is stale.
const STALE_REGISTRY: &str = " If they register one declaration already, a registry is stale: run FIXTURE_UPDATE_GOLDEN=1 cargo test --workspace, which rewrites the registry of every package with tests.";

#[test]
fn test_root_check_flaw_entries() {
    run("TestRootCheckFlawEntries", || {
        let mut s = sandbox("TestRootCheckFlawEntries", "shared");
        let r = s.update("pkg-a-circular", &[]);
        s.passes(&r);
        let r = s.run("b", "pkg-b-circular", true, &[]);
        s.passes(&r);
        // One property declared once and registered by both is one property.
        let r = s.normal("pkg-a-circular", &[]);
        s.passes(&r);
        let r = s.run("b", "pkg-b-loop", true, &[]);
        s.passes(&r);
        let r = s.normal("pkg-a-circular", &[]);
        s.fails(
            &r,
            &[&format!("the property circular has two different entries:\n  .: \"Some cell's formula refers back to itself, directly or through other cells.\"\n  ./b: \"A loop.\"\nDeclare the property once, in a package the others import, and register that declaration.{STALE_REGISTRY}")],
        );
        s.done();
    });
}

/// Two registries whose entries of a corpus type or a property differ fail
/// the root-package check, though the packages register one declaration,
/// when one registry is stale, as after a hand edit. The fix says so, and
/// the workspace's update, which rewrites the registries, ends it.
#[test]
fn test_root_check_stale_entries() {
    run("TestRootCheckStaleEntries", || {
        let mut s = sandbox("TestRootCheckStaleEntries", "shared");
        let update = |s: &mut Sandbox| {
            for r in s.parallel(&[
                ChildRun {
                    pkg: "",
                    registration: "pkg-a-circular",
                    update: true,
                },
                ChildRun {
                    pkg: "b",
                    registration: "pkg-b-circular",
                    update: true,
                },
            ]) {
                s.passes(&r);
            }
        };
        update(&mut s);
        let r = s.normal("pkg-a-circular", &[]);
        s.passes(&r);
        let reg = "b/testdata/hypercase.json";
        let clean = s.read(reg);
        type Change = fn(&mut registry::Registry);
        let cases: [(&str, Change, String); 2] = [
            (
                "the corpus type script's description",
                |g| g.types[0].description = "Scripts.".to_owned(),
                format!(
                    "the corpus directory script has two different corpus types:\n  .: {SCRIPT_TYPE}: \"Trees of instructions, under in/<tree>/, that the fixtures' columns follow.\"\n  ./b: {SCRIPT_TYPE}: \"Scripts.\"\nAn archive's directory gives its type. Declare the type once, in a package the others import, and register that declaration.{STALE_REGISTRY}"
                ),
            ),
            (
                "the property circular's description",
                |g| g.properties[0].description = "A loop.".to_owned(),
                format!(
                    "the property circular has two different entries:\n  .: \"Some cell's formula refers back to itself, directly or through other cells.\"\n  ./b: \"A loop.\"\nDeclare the property once, in a package the others import, and register that declaration.{STALE_REGISTRY}"
                ),
            ),
        ];
        for (what, change, want) in cases {
            let mut g = registry::parse(&clean).unwrap_or_else(|e| panic!("{reg}: {e}"));
            change(&mut g);
            s.write(
                reg,
                &g.marshal(),
                &format!("b's registry records another {what}, which b's code doesn't"),
            );
            let r = s.normal("pkg-a-circular", &[]);
            s.fails(&r, &[&want]);
            update(&mut s);
            s.same(reg, &clean);
            let r = s.normal("pkg-a-circular", &[]);
            s.passes(&r);
        }
        s.done();
    });
}

/// A package checks its cells against the properties a case states and the
/// gaps lines naming its own columns, and leaves the rest to the package
/// that registers them.
#[test]
fn test_statements_of_another_package() {
    run("TestStatementsOfAnotherPackage", || {
        let mut s = sandbox("TestStatementsOfAnotherPackage", "shared");
        s.write(
            "testdata/script/loop.txtar",
            b"A1 refers to itself, and only b's shout reads circular.\n-- in/do/out/values.txt --\nA1 0\n-- in/shout/error --\nA1 -> A1: cycle\n-- properties --\ncircular\n-- out/echo/inputs --\nvalues.txt\n  in/do/out/values.txt\n-- out/echo/outcome --\npassed\n-- out/echo/values.txt --\nA1 0\n-- out/shout/error.txt --\nA1 -> A1: cycle\n-- out/shout/outcome --\npassed\nreads circular\n",
            "a case that states a property only b registers",
        );
        s.write(
            "testdata/script/gapped.txtar",
            b"shout prints A1 wrongly, which its test finds, a known gap in b's cell.\n-- in/do/out/values.txt --\nA1 6\n-- in/shout/errorf --\nA1 is not SIX.\n-- in/shout/out/values.txt --\nA1 SEVEN\n-- gaps --\nshout A1 is SIX. Waits on sheets#15.\n-- out/echo/inputs --\nvalues.txt\n  in/do/out/values.txt\n-- out/echo/outcome --\npassed\n-- out/echo/values.txt --\nA1 6\n-- out/shout/failure --\nA1 is not SIX.\n-- out/shout/outcome --\nfailed\nreads circular\n-- out/shout/values.txt --\nA1 SIX\n",
            "a gaps line naming b's column, whose cell now differs",
        );
        // b's update writes loop's cell, and fails on its frozen one, as
        // committed.
        let r = s.run("b", "pkg-b-circular", true, &[]);
        s.fails(&r, &["The cell is frozen by its known gap"]);
        s.cat("testdata/script/gapped.txtar");
        let r = s.normal("pkg-a", &[]);
        s.passes(&r);
        let r = s.run("b", "pkg-b-circular", false, &[]);
        s.fails(&r, &["The cell is frozen by its known gap"]);
        s.result(&r, "script/loop/shout", Status::Pass);
        s.result(&r, "script/gapped/shout", Status::Fail);
        s.done();
    });
}

/// The problems of an archive as a whole fail the root-package check
/// alone, and no package's cells.
#[test]
fn test_root_check_archives() {
    run("TestRootCheckArchives", || {
        let mut s = sandbox("TestRootCheckArchives", "shared");
        let data = s.read(TWICE);
        let at = find(&data, b"-- ").expect("a section");
        s.write(
            "testdata/script/nameless.txtar",
            &data[at..],
            "an archive with no description",
        );
        s.write(
            "testdata/script/loopy.txtar",
            b"A case that states a property nothing declares.\n-- in/do/out/values.txt --\nA1 6\n-- properties --\nloopy\n-- gaps --\nformat A1 prints as =6. Waits on sheets#8.\n-- out/echo/inputs --\nvalues.txt\n  in/do/out/values.txt\n-- out/echo/outcome --\npassed\n-- out/echo/values.txt --\nA1 6\n-- out/shout/inputs --\n-- out/shout/outcome --\npassed\n",
            "a case with a property and a gaps line nothing declares",
        );
        s.write(
            "testdata/script/typo.txtar",
            b"A section outside the closed set.\n-- ni/do/out/values.txt --\nA1 6\n",
            "an archive with a problem of form",
        );
        s.write(
            "testdata/script/old/x.txtar",
            b"An archive in a directory below a corpus's.\n",
            "an archive in no corpus's directory",
        );
        s.write(
            "testdata/renamed/x.txtar",
            b"An archive of a corpus whose directory was renamed in Go.\n",
            "an archive in a directory no registry declares",
        );
        s.write(
            "testdata/x.txtar",
            b"An archive directly in testdata/.\n",
            "an archive directly in testdata/",
        );
        let typo = s.read("testdata/script/typo.txtar");
        let b = s.run("b", "pkg-b", false, &[]);
        s.passes(&b);
        s.contains(
            &b,
            &["testdata/script/typo.txtar has problems of form, so none of its cells run, and no update writes it. The root-package check reports them."],
        );
        let r = s.normal("pkg-a", &[]);
        s.fails(
            &r,
            &[
                "testdata/script/nameless.txtar: the archive has no description",
                "testdata/script/loopy.txtar: properties states loopy, and no registry under the workspace-root corpus lists a property of that name.",
                "testdata/script/loopy.txtar: gaps, line 1, names format, and no registry has a column of that name over the corpus script.",
                "testdata/script/typo.txtar has problems of form, so none of its cells run, and no update writes it:\n  ni/do/out/values.txt: ni is not one of the framework's top-level names",
                "testdata/script/old/ holds archives, and no registry declares the directory: no corpus type has it as its Dir, and no suite names it as its Corpus.",
                "testdata/renamed/ holds archives, and no registry declares the directory: no corpus type has it as its Dir, and no suite names it as its Corpus.\nDeclare a decl.Type with that Dir, or move or delete the archives.",
                "testdata/ holds archives directly, and an archive belongs in a corpus's directory, testdata/<corpus>/.\nMove the archives into one, or delete them.",
            ],
        );
        s.result(&r, "script/nameless/echo", Status::Pass);
        s.result(&r, "script/loopy/echo", Status::Pass);
        let r = s.run("b", "pkg-b", true, &[]);
        s.passes(&r);
        s.same("testdata/script/typo.txtar", &typo);
        s.done();
    });
}

/// A directory a registry declares, and that doesn't exist yet, is fine.
#[test]
fn test_root_check_declared_directory() {
    run("TestRootCheckDeclaredDirectory", || {
        let mut s = sandbox("TestRootCheckDeclaredDirectory", "shared");
        s.run("b", "pkg-b-later", true, &[]);
        s.remove("testdata/script/twice.txtar", "");
        s.write(
            TWICE,
            b"A1 is twice B1, and only echo prints it.\n-- in/do/out/values.txt --\nA1 6\n-- out/echo/inputs --\nvalues.txt\n  in/do/out/values.txt\n-- out/echo/outcome --\npassed\n-- out/echo/values.txt --\nA1 6\n",
            "",
        );
        let r = s.normal("pkg-a", &[]);
        s.passes(&r);
        s.done();
    });
}

/// A corpus root with no testdata/ holds no archive, and the root-package
/// check passes over it.
#[test]
fn test_root_check_no_testdata() {
    let mut s = sandbox("TestRootCheckNoTestdata", "shared");
    s.write(
        "corp/README",
        b"A corpus root with no testdata/ yet.\n",
        "a corpus root, corp, with no testdata/",
    );
    let r = s.update("corp-root-only", &[]);
    s.passes(&r);
    let r = s.normal("corp-root-only", &[]);
    s.passes(&r);
    s.done();
}

/// Go's files that Go ignores, by a leading _ or ., have no counterpart:
/// Cargo ignores no file of a package's tests/ by its name, so the rewrite
/// table drops their steps. A build constraint's counterpart is a cfg
/// attribute that excludes the whole file.
#[test]
fn test_root_check_registries() {
    run("TestRootCheckRegistries", || {
        let mut s = sandbox("TestRootCheckRegistries", "shared");
        s.remove(
            &format!("b/{PACKAGE_TEST_PATH}"),
            "b's tests are deleted, and its registry left behind",
        );
        let untested = "b/testdata/hypercase.json is a registry, and b holds no tests/*.rs file, so no test compares it, and it still claims sections.\nDelete it, or restore the package's tests.";
        let r = s.normal("pkg-a", &[]);
        s.fails(&r, &[untested]);
        // The check reads no cfg attributes, so a test file they exclude still
        // counts.
        s.write(
            "b/tests/x.rs",
            b"#![cfg(any())]\n",
            "a test file a cfg attribute excludes",
        );
        let r = s.normal("pkg-a", &[]);
        s.passes(&r);
        s.remove("b/tests/x.rs", "remove the excluded file");
        s.write_package_tests("b", "restore b's tests");
        let later = registry::FORMAT + 1;
        s.write(
            "b/testdata/hypercase.json",
            format!("{{\n  \"format\": {later}\n}}\n").as_bytes(),
            "a registry from a later hypercase",
        );
        let r = s.normal("pkg-a", &[]);
        s.fails(
            &r,
            &[&format!(
                "b/testdata/hypercase.json can't be read: it holds format {later}, and this hypercase reads format {}.\nRun FIXTURE_UPDATE_GOLDEN=1 cargo test --workspace to write it.",
                registry::FORMAT
            )],
        );
        s.done();
    });
}

/// A registry of another corpus root is that root's check's to read,
/// whatever its format: an older one, as an earlier step's example
/// commits, or a newer one. This root's update and its normal run agree on
/// it, and pass.
#[test]
fn test_root_check_other_roots() {
    run("TestRootCheckOtherRoots", || {
        let mut s = sandbox("TestRootCheckOtherRoots", "shared");
        s.write_package_tests("sib", "a package over the corpus root sib");
        let later = format!(
            "{{\"format\": {}, \"corpusRoot\": \"sib\", \"a field of a later hypercase\": {{}}}}\n",
            registry::FORMAT + 1
        );
        let cases = [
            (
                "its registry, in format 1",
                concat!(
                    r#"{"format": 1, "updateVar": "FIXTURE_UPDATE_GOLDEN", "corpusRoot": "sib", "rootPackage": true, "properties": [],"#,
                    r#" "suites": [{"name": "calc", "description": "Runs calc.", "corpus": "sheet", "outputs": [], "judged": []}]}"#,
                    "\n"
                )
                .to_owned(),
            ),
            ("its registry, from a later hypercase", later),
        ];
        for (why, data) in cases {
            s.write("sib/testdata/hypercase.json", data.as_bytes(), why);
            let r = s.update("pkg-a", &[]);
            s.passes(&r);
            let r = s.normal("pkg-a", &[]);
            s.passes(&r);
            let r = s.run("b", "pkg-b", false, &[]);
            s.passes(&r);
        }
        s.done();
    });
}

/// Every package's normal run over a corpus root fails while no registry
/// records a root-package check for it.
#[test]
fn test_root_check_required() {
    run("TestRootCheckRequired", || {
        let mut s = sandbox("TestRootCheckRequired", "shared");
        let want = "no registry records a root-package check for the workspace-root corpus, so nothing reports what no column there owns.\nRegister hypercase.RootPackage() in one package over it, then run FIXTURE_UPDATE_GOLDEN=1 cargo test --workspace to record it in the package's registry.";
        let r = s.update("pkg-a-noroot", &[]);
        s.passes(&r);
        let r = s.normal("pkg-a-noroot", &[]);
        s.fails(&r, &[want]);
        let r = s.run("b", "pkg-b", false, &[]);
        s.fails(&r, &[want]);
        let r = s.run("b", "pkg-b", true, &[]);
        s.passes(&r);

        // A package over another corpus root needs that root's check.
        let data = s.read(TWICE);
        s.write(
            "other/testdata/script/twice.txtar",
            &data,
            "a corpus under the root other",
        );
        let r = s.update("pkg-a", &[]);
        s.passes(&r);
        let r = s.run("b", "pkg-b-other", true, &[]);
        s.passes(&r);
        let r = s.run("b", "pkg-b-other", false, &[]);
        s.fails(
            &r,
            &["no registry records a root-package check for the corpus root other"],
        );
        // a's root has its check. What it reports is b's sections, which no
        // column over it claims now.
        let r = s.normal("pkg-a", &[]);
        s.fails(
            &r,
            &["no registry claims out/shout/inputs, out/shout/outcome and out/shout/values.txt"],
        );
        s.lacks(&r, &["no registry records a root-package check"]);
        s.done();
    });
}

/// A registry that records the root-package check, in a package with no
/// tests, records a check that no test runs, so every other package's
/// normal run fails, naming it.
#[test]
fn test_root_check_stale() {
    run("TestRootCheckStale", || {
        let mut s = sandbox("TestRootCheckStale", "shared");
        let r = s.normal("pkg-a", &[]);
        s.passes(&r);
        let r = s.run("b", "pkg-b", false, &[]);
        s.passes(&r);
        s.remove(
            PACKAGE_TEST_PATH,
            "the root package's tests are deleted, and its registry left behind",
        );
        let r = s.run("b", "pkg-b", false, &[]);
        s.fails(
            &r,
            &["testdata/hypercase.json records the root-package check for the workspace-root corpus, and . holds no tests/*.rs file, so no test runs the check, and nothing reports what no column there owns.\nRestore the package's tests, or register hypercase.RootPackage() in another package over it, then run FIXTURE_UPDATE_GOLDEN=1 cargo test --workspace to record it in that package's registry."],
        );
        s.done();
    });
}

#[test]
fn test_two_root_packages() {
    let mut s = sandbox("TestTwoRootPackages", "shared");
    let data = s.read(TWICE);
    s.write(
        "corp/testdata/script/twice.txtar",
        &data,
        "a corpus under the root corp",
    );
    let r = s.update("corp-a", &[]);
    s.passes(&r);
    let r = s.run("b", "corp-b", true, &[]);
    s.passes(&r);
    let r = s.normal("corp-a", &[]);
    s.fails(
        &r,
        &[". and ./b register the root-package check for the corpus root corp. It runs once per corpus root.\nRegister it in one package."],
    );
    s.done();
}
