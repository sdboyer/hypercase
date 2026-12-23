// Ported from github.com/sdboyer/hypercase/layout_test.go (160facc3).
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

//! Where a run looks: the package's directory, which hypercase must read
//! registries in, and the corpus root, which must lie in the package's
//! workspace. These tests have no transcripts: each fails on any error it
//! notes.

mod common;

use common::*;

/// The refusal of a package in a directory where hypercase registers none,
/// after why it skips it.
const SKIPPED: &str = ". The run writes nothing.\nMove the package to a directory hypercase registers packages in, or make its directory a workspace of its own, with a workspace table in its Cargo.toml.";

/// A run refuses a package in a directory where hypercase registers none:
/// below testdata/ or a directory whose name starts with ., where no
/// reader finds a registry, or below target/, Cargo's build output. An
/// update writes no registry, and a normal run fails the same way, saying
/// which directory hypercase skips, and why. Go: TestRunSkippedPackage,
/// whose directories whose names start with _, and vendor/, are target/
/// here.
#[test]
fn test_run_skipped_package() {
    run("TestRunSkippedPackage", || {
        for (pkg, why) in [
            (
                "testdata/p",
                "hypercase registers no package in testdata, or in testdata/p below it: it skips each directory named testdata",
            ),
            (
                "target",
                "hypercase registers no package in target: it skips each directory named target",
            ),
            (
                "a/target/p",
                "hypercase registers no package in a/target, or in a/target/p below it: it skips each directory named target",
            ),
            (
                "a/.x/p",
                "hypercase registers no package in a/.x, or in a/.x/p below it: it skips each directory whose name starts with .",
            ),
            (
                "target/v",
                "hypercase registers no package in target, or in target/v below it: it skips each directory named target",
            ),
        ] {
            let mut s = sandbox(&format!("TestRunSkippedPackage/{pkg}"), "basic");
            s.write_package_tests(pkg, "a package with tests, in a directory hypercase skips");
            let want = format!("{why}{SKIPPED}");
            let before = s.snapshot();
            let r = s.run(pkg, "layout-echo", true, &[]);
            s.fails(&r, &[&want]);
            s.unchanged(&before);
            let r = s.run(pkg, "layout-echo", false, &[]);
            s.fails(&r, &[&want]);
            s.finish();
        }
    });
}

/// A run refuses a package whose manifest gives a test target a file
/// outside the package's directory, as `../shared/it.rs`: Cargo builds and
/// runs it, but a reader matches the registry's test file patterns under
/// the package's directory, where no pattern could match it, so the
/// registry an update wrote would be stale as soon as it was written. An
/// update writes nothing, and a normal run fails the same way, naming the
/// path. Go has no counterpart: go test compiles only the files in a
/// package's directory.
#[test]
fn test_run_test_target_outside() {
    let mut s = sandbox("TestRunTestTargetOutside", "basic");
    s.write(
        "p/Cargo.toml",
        b"[package]\nname = \"fixture-p\"\nversion = \"0.0.0\"\nedition = \"2024\"\n\n[[test]]\nname = \"it\"\npath = \"../shared/it.rs\"\n",
        "a package whose one test target's file is outside its directory",
    );
    s.write(
        "shared/it.rs",
        b"// The package's test target.\n",
        "the file of its test target",
    );
    let refusal = "p/Cargo.toml: a [[test]] target's path is \"../shared/it.rs\", which is no relative path inside the package's directory. A harness's test files are inside its directory, where the readers of its registry match its test file patterns, so the run writes nothing.\nMove the test file into the package's directory, and give its path relative to it.";
    let before = s.snapshot();
    let r = s.run("p", "layout-echo", true, &[]);
    s.fails(&r, &[refusal]);
    s.unchanged(&before);
    let r = s.run("p", "layout-echo", false, &[]);
    s.fails(&r, &[refusal]);
    s.finish();
}

/// A package in a directory hypercase skips runs once its
/// directory is a workspace of its own, as the refusal of it says, and its
/// update writes its registry where the readers of its workspace find it.
/// Go: TestRunPackageOwnModule.
#[test]
fn test_run_package_own_module() {
    run("TestRunPackageOwnModule", || {
        let mut s = sandbox("TestRunPackageOwnModule", "basic");
        s.write(
            "testdata/p/Cargo.toml",
            b"[workspace]\n\n[package]\nname = \"p\"\nversion = \"0.0.0\"\nedition = \"2024\"\n",
            "the package's directory, a workspace of its own",
        );
        s.write_package_tests("testdata/p", "a package with tests, below testdata/");
        let twice = s.read("testdata/script/twice.txtar");
        s.write(
            "testdata/p/testdata/script/twice.txtar",
            &twice,
            "an archive of the package's workspace",
        );
        let r = s.run("testdata/p", "echo", true, &[]);
        s.passes(&r);
        if !s.exists("testdata/p/testdata/hypercase.json") {
            s.error("the update wrote no registry in the package's workspace");
        }
        s.finish();
    });
}

/// A run refuses a corpus root that lies inside a workspace nested in the
/// package's, since the report, the view and strip read a corpus root's
/// registries in the workspace it lies in, and the package's is another:
/// an update writes nothing, and a normal run fails the same way. Go:
/// TestRunNestedCorpusRoot.
#[test]
fn test_run_nested_corpus_root() {
    run("TestRunNestedCorpusRoot", || {
        let mut s = sandbox("TestRunNestedCorpusRoot", "basic");
        s.write(
            "sub/Cargo.toml",
            b"[workspace]\n",
            "a workspace nested in the fixture's",
        );
        let twice = s.read("testdata/script/twice.txtar");
        s.write(
            "sub/testdata/script/twice.txtar",
            &twice,
            "an archive under the corpus root sub",
        );
        let refusal = "the corpus root sub lies inside the workspace at sub, nested in the workspace the corpus root is relative to: the package passes it to hypercase.Root, and the report, the view and hypercase strip read a corpus root's registries in the workspace it lies in, so none of them would find the package's registry.\nMove the corpus root out of the workspace at sub, or move the package into that workspace.";
        let before = s.snapshot();
        let r = s.update("layout-nested", &[]);
        s.fails(&r, &[refusal]);
        s.unchanged(&before);
        let r = s.normal("layout-nested", &[]);
        s.fails(&r, &[refusal]);
        s.finish();
    });
}

/// The run reads a registry whose corpus root is no slash path relative to
/// the workspace root, such as sheets/, as no registry, and fails on it. It
/// can't tell which corpus root the registry records, so it names no update
/// to write it. Go: TestRootCheckBadCorpusRoot.
#[test]
fn test_root_check_bad_corpus_root() {
    run("TestRootCheckBadCorpusRoot", || {
        let mut s = sandbox("TestRootCheckBadCorpusRoot", "basic");
        s.write_package_tests("c", "a package with tests");
        let reg = String::from_utf8(s.read("testdata/hypercase.json"))
            .expect("a UTF-8 registry")
            .replacen(r#""corpusRoot": ".""#, r#""corpusRoot": "sheets/""#, 1);
        s.write(
            "c/testdata/hypercase.json",
            reg.as_bytes(),
            "a registry whose corpus root is no slash path relative to the workspace root",
        );
        let r = s.normal("echo", &[]);
        s.fails(
            &r,
            &["c/testdata/hypercase.json can't be read: it is not a registry: the corpus root \"sheets/\" isn't a slash path relative to the workspace root, such as walkthrough/step05, so the run can't tell which corpus root it records, or the update that writes it.\nFix the file, or delete it."],
        );
        s.finish();
    });
}
