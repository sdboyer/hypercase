// Ported from github.com/sdboyer/hypercase/step5_rootcheck_test.go (14b8f25f).
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

//! Step 5: the root-package check, over the fixture shared.
//!
//! A package with tests is a directory with a manifest and a file under
//! tests/, where Go's has a _test.go file: the sandbox writes and removes
//! tests/corpus.rs where Go's writes and removes corpus_test.go.

mod common;

use common::*;
use hypercase::internal::registry::{self, Registry, Update};
use hypercase::internal::root::top_dir;
use hypercase::toolchain::{LANG, TEST_COMMAND, TEST_FILES};
use hypercase_selftest::fixtures::{FIXTURE_UPDATE, SCRIPT_SPELLING, SCRIPT_TYPE};
use hypercase_selftest::sandbox::{PACKAGE_TEST_PATH, drop_sections, rust_harness, set};

const TWICE: &str = "testdata/script/twice.txtar";

/// A removed suite's files, in a hypercase a gap marks. The gap keeps none of
/// them: the update of the package whose harness directory has them
/// deletes them, as it does any file of a test it no longer owns. The
/// root-package check fails on the gap's line, which names a test no
/// registry has, until a person removes the line.
#[test]
fn test_root_check_removed_suite_marked() {
    run("TestRootCheckRemovedSuiteMarked", || {
        let mut s = sandbox("TestRootCheckRemovedSuiteMarked", "shared");
        s.edit(
            TWICE,
            "a gap marks shout's hypercase",
            set("gaps", "shout/rust Prints A1 as SIX. Waits on sheets#15.\n"),
        );
        s.note("b's code drops shout");
        let r = s.run("b", "pkg-b-gone", false, &[]);
        s.fails(
            &r,
            &["testdata/hypercase/rust/b/script/ is left by an update, and no update of the package writes it any longer: the package registers no format of testdata/script/.\nRun FIXTURE_UPDATE_GOLDEN=1 cargo test --workspace to delete it."],
        );
        let r = s.run("b", "pkg-b-gone", true, &[]);
        s.passes(&r);
        s.none_match(
            "/rust/b/script/",
            "b's update deletes the files of shout, which b no longer owns, though a gap marks its hypercase",
        );
        let r = s.normal("pkg-a", &[]);
        s.fails(
            &r,
            &["testdata/script/twice.txtar: gaps, line 1, names shout/rust, and no rust registry has a test named shout over the corpus script.\nRegister the test, or remove the line."],
        );
        s.lacks(&r, &["hypercase strip"]);
        s.edit(
            TWICE,
            "remove the line, as the message says",
            drop_sections("gaps"),
        );
        let r = s.normal("pkg-a", &[]);
        s.passes(&r);
        let r = s.run("b", "pkg-b-gone", false, &[]);
        s.passes(&r);
        s.done();
    });
}

/// A suite two packages own is one rename or removal from a unique name,
/// and one three own is two. The registries disagree, which fails the
/// normal run of every package over the corpus root, not only the root
/// package's, and no update.
#[test]
fn test_root_check_test_twice() {
    run("TestRootCheckTestTwice", || {
        let mut s = sandbox("TestRootCheckTestTwice", "shared");
        let r = s.run("b", "pkg-b-echo", true, &[]);
        s.passes(&r);
        let twice = disagree(
            "the test echo/rust is owned by . and ./b, each as a suite. Test names are unique per language per corpus root, and one package owns each test.",
            "Rename one of the suites, or remove one.",
        );
        let r = s.normal("pkg-a", &[]);
        s.fails(&r, &[&twice]);
        s.lacks(&r, &["hypercase.Use"]);
        let r = s.run("b", "pkg-b-echo", false, &[]);
        s.fails(&r, &[&twice]);
        let r = s.update("pkg-a", &[]);
        s.passes(&r);
        s.contains(
            &r,
            &["The update fails on none of the disagreements of the registries of the workspace-root corpus:\n  the test echo/rust is owned by . and ./b, each as a suite."],
        );

        s.write_package_tests("c", "a package c over the corpus");
        s.run("c", "pkg-b-echo", true, &[]);
        let r = s.normal("pkg-a", &[]);
        s.fails(
            &r,
            &[&disagree(
                "the test echo/rust is owned by ., ./b and ./c, each as a suite. Test names are unique per language per corpus root, and one package owns each test.",
                "Rename or remove all but one of the suites.",
            )],
        );
        s.lacks(&r, &["hypercase.Use"]);
        s.done();
    });
}

/// What a disagreement adds to the fix of two registries' entries that
/// differ: they may differ where the packages' code agrees, in a registry
/// that is stale.
const STALE_REGISTRY: &str = " If they register one declaration already, a registry is stale. Each registry's update rewrites it: run FIXTURE_UPDATE_GOLDEN=1 cargo test --workspace at the repository's top.";

#[test]
fn test_root_check_flaw_entries() {
    run("TestRootCheckFlawEntries", || {
        let mut s = sandbox("TestRootCheckFlawEntries", "shared");
        let r = s.update("pkg-a-circular", &[]);
        s.passes(&r);
        let r = s.run("b", "pkg-b-circular", true, &[]);
        s.passes(&r);
        // One flaw declared once and registered by both is one flaw.
        let r = s.normal("pkg-a-circular", &[]);
        s.passes(&r);
        let r = s.run("b", "pkg-b-loop", true, &[]);
        s.passes(&r);
        let r = s.normal("pkg-a-circular", &[]);
        s.fails(
            &r,
            &[&disagree(
                "the flaw circular has two different entries:\n  . in rust: \"Some cell's formula refers back to itself, directly or through other cells.\"\n  ./b in rust: \"A loop.\"",
                &format!("Declare the flaw once, in a package the others import, and register that declaration.{STALE_REGISTRY}"),
            )],
        );
        s.done();
    });
}

/// Two registries whose entries of a format or a flaw differ disagree,
/// which fails a normal run, though the packages register one declaration,
/// when one registry is stale, as after a hand edit. The fix says so, and
/// names the update of each registry, which differ where one registry
/// records another workspace's update, and the workspace's update, which
/// rewrites the registries, ends it. Two registries whose updates run in one
/// directory but record different commands disagree too, and the
/// workspace's update ends that as well.
#[test]
fn test_root_check_stale_entries() {
    run("TestRootCheckStaleEntries", || {
        let mut s = sandbox("TestRootCheckStaleEntries", "shared");
        // The workspace's update, one package after the other, ./b's first,
        // so the root package's reads the registry ./b's rewrites. Run at
        // once, the root package's update would log the disagreement or not
        // by which of them reads or writes the registry first.
        let update = |s: &mut Sandbox| {
            let r = s.run("b", "pkg-b-circular", true, &[]);
            s.passes(&r);
            let r = s.update("pkg-a-circular", &[]);
            s.passes(&r);
        };
        update(&mut s);
        let r = s.normal("pkg-a-circular", &[]);
        s.passes(&r);
        let reg = "testdata/hypercase/rust/b/registry.json";
        let clean = s.read(reg);
        type Change = fn(&mut registry::Registry);
        let cases: [(&str, Change, String); 4] = [
            (
                "the format script's description",
                |g| g.formats[0].description = "Scripts.".to_owned(),
                disagree(
                    &format!(
                        "the corpus directory script has two different formats:\n  . in rust: {SCRIPT_SPELLING} ({SCRIPT_TYPE}): \"Trees of instructions, under in/<tree>/, that the fixtures' tests follow.\"\n  ./b in rust: {SCRIPT_SPELLING} ({SCRIPT_TYPE}): \"Scripts.\"\nAn archive's directory gives its type."
                    ),
                    &format!(
                        "Declare the type once, in a package the others import, and register that declaration.{STALE_REGISTRY}"
                    ),
                ),
            ),
            (
                "the flaw circular's description",
                |g| g.flaws[0].description = "A loop.".to_owned(),
                disagree(
                    "the flaw circular has two different entries:\n  . in rust: \"Some cell's formula refers back to itself, directly or through other cells.\"\n  ./b in rust: \"A loop.\"",
                    &format!(
                        "Declare the flaw once, in a package the others import, and register that declaration.{STALE_REGISTRY}"
                    ),
                ),
            ),
            // b's registry records another update, as a package of a
            // workspace of its own in b would, which the fix names beside
            // the root package's.
            (
                "update, and flaw circular's description",
                |g| {
                    g.update = Update {
                        dir: repo_dir("b"),
                        command: "B_UPDATE_GOLDEN=1 cargo test --workspace".to_owned(),
                    };
                    g.flaws[0].description = "A loop.".to_owned();
                },
                disagree(
                    "the flaw circular has two different entries:\n  . in rust: \"Some cell's formula refers back to itself, directly or through other cells.\"\n  ./b in rust: \"A loop.\"",
                    "Declare the flaw once, in a package the others import, and register that declaration. If they register one declaration already, a registry is stale. Each registry's update rewrites it: run FIXTURE_UPDATE_GOLDEN=1 cargo test --workspace at the repository's top and B_UPDATE_GOLDEN=1 cargo test --workspace in b.",
                ),
            ),
            // b's registry records another command for the update that runs
            // where the root package's does, as a package of the workspace
            // given another decl.Project would: each command's update would
            // rewrite only the registries that record it.
            (
                "update command, run where the root package's is",
                |g| {
                    g.update = Update {
                        dir: top_dir(),
                        command: "B_UPDATE_GOLDEN=1 cargo test --workspace".to_owned(),
                    };
                },
                disagree(
                    "the rust registries whose updates run at the repository's top record different commands: B_UPDATE_GOLDEN=1 cargo test --workspace, in testdata/hypercase/rust/b/registry.json; FIXTURE_UPDATE_GOLDEN=1 cargo test --workspace, in testdata/hypercase/rust/_top/registry.json.",
                    "Packages whose updates run in one directory have one update, which rewrites each of their registries: give them one decl.Project, and run its update.",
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

/// A package checks its hypercases against the flaws an input states and the
/// gaps naming its own tests, and leaves the rest to the package
/// that registers them.
#[test]
fn test_statements_of_another_package() {
    run("TestStatementsOfAnotherPackage", || {
        let mut s = sandbox("TestStatementsOfAnotherPackage", "shared");
        s.write(
            "testdata/script/loop.txtar",
            b"A1 refers to itself, and only b's shout reads circular.\n-- in/do/out/values.txt --\nA1 0\n-- in/shout/error --\nA1 -> A1: cycle\n-- flaws --\ncircular\n",
            "an input that states a flaw only b registers",
        );
        s.write(
            "testdata/script/gapped.txtar",
            b"shout prints A1 wrongly, which its test finds, a known gap in b's hypercase.\n-- in/do/out/values.txt --\nA1 6\n-- in/shout/errorf --\nA1 is not SIX.\n-- in/shout/out/values.txt --\nA1 SEVEN\n-- gaps --\nshout/rust A1 is SIX. Waits on sheets#15.\n",
            "a gap naming b's test, whose hypercase now differs",
        );
        let gapped = format!("{}script/gapped.hypercase/out/shout/", rust_harness("b"));
        let why = "b's committed hypercase of it, from before the hypercase changed";
        s.write(&format!("{gapped}failure"), b"A1 is not SIX.\n", why);
        s.write(&format!("{gapped}outcome"), b"failed\n", why);
        s.write(&format!("{gapped}values.txt"), b"A1 SIX\n", why);
        let r = s.update("pkg-a", &[]);
        s.passes(&r);
        // b's update writes loop's hypercase, and fails on its known gap, as
        // committed.
        let r = s.run("b", "pkg-b-circular", true, &[]);
        s.fails(&r, &["marks the hypercase: \""]);
        s.cat_input("testdata/script/gapped.txtar");
        let r = s.normal("pkg-a", &[]);
        s.passes(&r);
        let r = s.run("b", "pkg-b-circular", false, &[]);
        s.fails(&r, &["marks the hypercase: \""]);
        s.result(&r, "script/loop/shout", Status::Pass);
        s.result(&r, "script/gapped/shout", Status::Fail);
        s.done();
    });
}

/// The problems of an archive as a whole fail the root-package check
/// alone, and no package's hypercases.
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
            b"An input that states a flaw nothing declares.\n-- in/do/out/values.txt --\nA1 6\n-- flaws --\nloopy\n-- gaps --\nprint/rust A1 prints as =6. Waits on sheets#8.\n",
            "an input with a flaw and a gap nothing declares",
        );
        s.write(
            "testdata/script/typo.txtar",
            b"A section outside the closed set.\n-- ni/do/out/values.txt --\nA1 6\n",
            "an archive with a problem of form",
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
        let r = s.update("pkg-a", &[]);
        s.passes(&r);
        let r = s.run("b", "pkg-b", true, &[]);
        s.passes(&r);
        s.same("testdata/script/typo.txtar", &typo);
        let b = s.run("b", "pkg-b", false, &[]);
        s.passes(&b);
        s.contains(
            &b,
            &["testdata/script/typo.txtar has problems of form, so no test runs on it, and no update writes its files. The root-package check reports them."],
        );
        let r = s.normal("pkg-a", &[]);
        s.fails(
            &r,
            &[
                "testdata/script/nameless.txtar: the archive has no description",
                "testdata/script/loopy.txtar: flaws states loopy, and no registry under the workspace-root corpus lists a flaw of that name.",
                "testdata/script/loopy.txtar: gaps, line 1, names print/rust, and no rust registry has a test named print over the corpus script.",
                "testdata/script/typo.txtar has problems of form, so no test runs on it, and no update writes its files:\n  ni/do/out/values.txt: ni is not one of the framework's top-level names",
                "testdata/renamed/ holds archives, and no registry declares the directory: no format has it as its Dir, and no suite names it as its Corpus.\nDeclare a decl.Format with that Dir, or move or delete the archives.",
                "testdata/ holds archives directly, and an archive belongs in a corpus's directory, testdata/<corpus>/.\nMove the archives into one, or delete them.",
            ],
        );
        s.result(&r, "script/nameless/echo", Status::Pass);
        s.result(&r, "script/loopy/echo", Status::Pass);
        s.done();
    });
}

/// A directory a registry declares, and that doesn't exist yet, is fine.
#[test]
fn test_root_check_declared_directory() {
    run("TestRootCheckDeclaredDirectory", || {
        let mut s = sandbox("TestRootCheckDeclaredDirectory", "shared");
        s.run("b", "pkg-b-later", true, &[]);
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
        let untested = untested_refusal("testdata/hypercase/rust/b/registry.json");
        let r = s.normal("pkg-a", &[]);
        s.fails(&r, &[&untested]);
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
        let later = registry::VERSION + 1;
        s.write(
            "testdata/hypercase/rust/b/registry.json",
            format!("{{\n  \"version\": {later}\n}}\n").as_bytes(),
            "a registry from a later hypercase",
        );
        let later_why = format!(
            "it records version {later}, and this hypercase reads version {}.\n",
            registry::VERSION
        );
        let other = format!(
            "testdata/hypercase/rust/b/registry.json can't be read: {later_why}Run the update of the rust package in b to write it."
        );
        let r = s.normal("pkg-a", &[]);
        s.fails(&r, &[&other]);
        let own = "testdata/hypercase/rust/_top/registry.json";
        let version = |n: i64| format!("\"version\": {n},");
        let data = String::from_utf8(s.read(own)).unwrap().replacen(
            &version(registry::VERSION),
            &version(later),
            1,
        );
        s.write(
            own,
            data.as_bytes(),
            "the root package's own registry, from a later hypercase",
        );
        let r = s.normal("pkg-a", &[]);
        s.fails(
            &r,
            &[
                &format!(
                    "{own} can't be read: {later_why}Run FIXTURE_UPDATE_GOLDEN=1 cargo test --workspace to write it."
                ),
                &other,
            ],
        );
        s.done();
    });
}

/// The archives under another corpus root are that root's check's to
/// read, so the root-package check of a corpus root passes over each
/// directory below its testdata/ that a registry names as another corpus
/// root, and over each with a testdata/hypercase/ of its own, the top of
/// another repository, or of a copy of one, as each of hypercase's
/// fixtures is. Archives under either, in a directory no registry of the
/// workspace-root corpus declares, add no archive to the workspace-root
/// corpus's check: its update and its normal run pass. Without the
/// registry's harness directory, the directory of the corpus root's
/// archives is one no registry declares, and the normal run fails on it.
#[test]
fn test_root_check_other_roots() {
    run("TestRootCheckOtherRoots", || {
        let mut s = sandbox("TestRootCheckOtherRoots", "shared");
        s.write_package_tests("sib", "a package over the corpus root testdata/sib");
        let test_files: Vec<String> = TEST_FILES.rust.iter().map(|p| p.to_string()).collect();
        let update = Update {
            dir: top_dir(),
            command: format!("{FIXTURE_UPDATE}=1 {}", TEST_COMMAND.rust),
        };
        let sib = Registry {
            corpus_root: repo_dir("testdata/sib"),
            test_files: test_files.clone(),
            update: update.clone(),
            ..Registry::default()
        };
        s.write(
            "testdata/hypercase/rust/sib/registry.json",
            &sib.marshal(),
            "sib's registry, which names the corpus root testdata/sib",
        );
        let twice = s.read(TWICE);
        s.write(
            "testdata/sib/testdata/script/twice.txtar",
            &twice,
            "an archive under the corpus root testdata/sib",
        );
        let fx = Registry {
            corpus_root: top_dir(),
            test_files,
            update,
            ..Registry::default()
        };
        s.write(
            "testdata/fx/testdata/hypercase/rust/_top/registry.json",
            &fx.marshal(),
            "a registry at testdata/fx, so testdata/fx is the top of a repository's copy",
        );
        s.write(
            "testdata/fx/testdata/script/twice.txtar",
            &twice,
            "an archive of the copy's corpus root",
        );
        let r = s.update("pkg-a", &[]);
        s.passes(&r);
        let r = s.normal("pkg-a", &[]);
        s.passes(&r);
        let r = s.run("b", "pkg-b", false, &[]);
        s.passes(&r);
        s.remove_all(
            &rust_harness("sib"),
            "sib's harness directory, with its registry, is deleted",
        );
        let r = s.normal("pkg-a", &[]);
        s.fails(
            &r,
            &["testdata/sib/testdata/script/ holds archives, and no registry declares the directory"],
        );
        s.done();
    });
}

/// A registry of another corpus root is in the repository's one directory
/// of registries, which every reader reads whole, so one in a version this
/// hypercase doesn't read, an older one or a newer one, fails the normal
/// run over the workspace-root corpus as one of its own would, and names the
/// update that writes it, sib's.
#[test]
fn test_root_check_other_roots_version() {
    run("TestRootCheckOtherRootsVersion", || {
        let mut s = sandbox("TestRootCheckOtherRootsVersion", "shared");
        s.write_package_tests("sib", "a package over the corpus root sib");
        s.write(
            "sib/README",
            b"The corpus root sib.\n",
            "the corpus root sib",
        );
        let later = format!(
            "{{\"version\": {}, \"corpusRoot\": \"sib\", \"a field of a later hypercase\": {{}}}}\n",
            registry::VERSION + 1
        );
        let cases = [
            (
                "its registry, in version 1",
                1,
                concat!(
                    r#"{"version": 1, "updateVar": "FIXTURE_UPDATE_GOLDEN", "corpusRoot": "sib", "rootPackage": true, "flaws": [],"#,
                    r#" "suites": [{"name": "calc", "description": "Runs calc.", "corpus": "sheet", "outputs": [], "judged": []}]}"#,
                    "\n"
                )
                .to_owned(),
            ),
            ("its registry, from a later hypercase", registry::VERSION + 1, later),
        ];
        for (why, version, data) in cases {
            s.write(
                "testdata/hypercase/rust/sib/registry.json",
                data.as_bytes(),
                why,
            );
            let want = format!(
                "testdata/hypercase/rust/sib/registry.json can't be read: it records version {version}, and this hypercase reads version {}.\nRun the update of the rust package in sib to write it.",
                registry::VERSION
            );
            let r = s.normal("pkg-a", &[]);
            s.fails(&r, &[&want]);
            let r = s.run("b", "pkg-b", false, &[]);
            s.fails(&r, &[&want]);
        }
        s.done();
    });
}

/// Every package's normal run over a corpus root fails while no registry
/// of its language records a root-package check for it. A package's update
/// over another corpus root rewrites its one registry, and leaves none that
/// names the corpus root it left.
#[test]
fn test_root_check_required() {
    run("TestRootCheckRequired", || {
        let mut s = sandbox("TestRootCheckRequired", "shared");
        let want = unchecked_refusal("the workspace-root corpus", LANG.rust);
        let r = s.update("pkg-a-noroot", &[]);
        s.passes(&r);
        let r = s.normal("pkg-a-noroot", &[]);
        s.fails(&r, &[&want]);
        let r = s.run("b", "pkg-b", false, &[]);
        s.fails(&r, &[&want]);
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
            &[&unchecked_refusal("the corpus root other", LANG.rust)],
        );
        // b's update rewrote its one registry to name the corpus root
        // other, and left nothing that names the workspace-root corpus. a's
        // root has its check, and b's files are in b's harness directory,
        // which a's run leaves to b's.
        s.names_root("testdata/hypercase/rust/b/registry.json", "other");
        let r = s.normal("pkg-a", &[]);
        s.passes(&r);
        s.done();
    });
}

/// A registry that records the root-package check, in a package with no
/// tests, records a check that no test runs, so every other package's
/// normal run refuses it, as any registry of the corpus root in a package
/// with no tests.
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
            &[&untested_refusal("testdata/hypercase/rust/_top/registry.json")],
        );
        s.lacks(&r, &["root-package check"]);
        s.done();
    });
}

#[test]
fn test_two_root_packages() {
    run("TestTwoRootPackages", || {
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
            &[". and ./b, each in a rust registry, register the root-package check for the corpus root corp. It runs once per corpus root in each language.\nRegister it in one package of the language."],
        );
        s.done();
    });
}
