// Ported from github.com/sdboyer/hypercase/layout_test.go (160facc3).
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

//! Where a run looks: the package's directory, which must be one where
//! hypercase registers packages, and the corpus root the package passes
//! to hypercase::root, whose testdata/hypercase/ has its registries. These
//! tests have no transcripts: each fails on any error it notes.

mod common;

use common::*;
use hypercase::internal::registry;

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

/// A package in a directory hypercase skips runs once its directory is a
/// workspace of its own, as the refusal of it says, and its update writes
/// its registry under its corpus root, the root of its workspace. Go:
/// TestRunPackageOwnModule.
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
        if !s.exists("testdata/p/testdata/hypercase/rust/..json") {
            s.error("the update wrote no registry under the package's corpus root");
        }
        s.finish();
    });
}

/// A package may pass hypercase::root a corpus root inside a workspace
/// nested in its own. Its registry is under that corpus root, named by the
/// package's path from it, .., where each reader of the corpus root finds
/// it, whatever workspace the corpus root lies in. The update writes it
/// there, and a normal run passes. Go: TestRunNestedCorpusRoot.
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
        let r = s.update("layout-nested", &[]);
        s.passes(&r);
        if !s.exists("sub/testdata/hypercase/rust/...json") {
            s.error("the update wrote no registry under the corpus root sub");
        }
        let r = s.normal("layout-nested", &[]);
        s.passes(&r);
        s.finish();
    });
}

/// A corpus root may lie in a git repository nested in the package's, as a
/// submodule does. Every reader of the corpus root's registries reads them
/// from the top of that repository, on disk as in the repository's tree,
/// so the package, outside it, is outside the tree each reads. The normal
/// run refuses the package's registry, as one it can't tell the owner of,
/// and the update logs it, and writes the registry still. With the corpus
/// root in the package's repository, the normal run passes. Go:
/// TestRunOtherRepository.
#[test]
fn test_run_other_repository() {
    run("TestRunOtherRepository", || {
        let mut s = sandbox("TestRunOtherRepository", "basic");
        s.write(
            "sub/.git",
            b"gitdir: ../.git/modules/sub\n",
            "a git repository at sub, nested in the fixture's, as a submodule is",
        );
        let twice = s.read("testdata/script/twice.txtar");
        s.write(
            "sub/testdata/script/twice.txtar",
            &twice,
            "an archive under the corpus root sub",
        );
        let outside = "sub/testdata/hypercase/rust/...json";
        let why = "its harness's directory, .., is outside the tree it is read from";
        let r = s.update("layout-nested", &[]);
        s.passes(&r);
        s.contains(&r, &[&update_refusal(&[&format!("  {outside}: {why}")])]);
        if !s.exists(outside) {
            s.error("the update wrote no registry under the corpus root sub");
        }
        let r = s.normal("layout-nested", &[]);
        s.fails(
            &r,
            &[&format!(
                "{outside} can't be read: {why}, so the run can't tell whose registry it is, or the update that writes it.\nFix the file, or delete it."
            )],
        );
        s.remove("sub/.git", "sub is a repository no more");
        let r = s.normal("layout-nested", &[]);
        s.passes(&r);
        s.finish();
    });
}

/// A package reached through a symbolic link, as a run from a link to its
/// directory reaches it, would have its registry named by the link's path,
/// which every reader refuses: a revision's tree has no files under a link.
/// So the run refuses the package, in an update and a normal run, writes
/// nothing, and says to run it by its real path. By its real path, its
/// update writes its registry, and a normal run passes. A registry named
/// by the link's path, as another hypercase may have written it, fails the
/// normal run, which says what every reader says of it. Go:
/// TestRunLinkedPackage.
#[test]
fn test_run_linked_package() {
    run("TestRunLinkedPackage", || {
        let mut s = sandbox("TestRunLinkedPackage", "basic");
        s.write_package_tests("real", "a package with tests");
        if let Err(err) = std::os::unix::fs::symlink("real", s.path("link")) {
            eprintln!("skipped: making a symbolic link failed: {err}");
            return;
        }
        s.note("link is a symbolic link to real");
        // The child's working directory is the link's target, unless PWD
        // names the link, as a shell in the link sets it.
        let pwd = format!("PWD={}", s.path("link").display());
        let why = "its harness's path, link, goes through the symbolic link link, and a revision's tree has no files under a link, so only a reader of the files on disk would find the harness's test files";
        let refusal = format!(
            "every reader would refuse the package's registry: {why}. The run writes nothing.\nRun the package's tests by its real path."
        );
        let r = s.run_env("link", "pkg-b", &[&pwd, "FIXTURE_UPDATE_GOLDEN=1"], &[]);
        s.fails(&r, &[&refusal]);
        if s.exists("testdata/hypercase/rust/link.json") {
            s.error("the refused update wrote the registry named by the link's path");
        }
        let r = s.run_env("link", "pkg-b", &[&pwd], &[]);
        s.fails(&r, &[&refusal]);
        let r = s.run("real", "pkg-b", true, &[]);
        s.passes(&r);
        if !s.exists("testdata/hypercase/rust/real.json") {
            s.error("the update by the package's real path wrote no registry");
        }
        let r = s.run("real", "pkg-b", false, &[]);
        s.passes(&r);
        s.write(
            "testdata/hypercase/rust/link.json",
            format!(
                "{{\"format\": {}, \"harness\": \"link\", \"testFiles\": [\"tests/[^.]*.rs\"]}}\n",
                registry::FORMAT
            )
            .as_bytes(),
            "a registry named by the link's path",
        );
        let r = s.run("real", "pkg-b", false, &[]);
        s.fails(
            &r,
            &[&format!(
                "testdata/hypercase/rust/link.json is a registry, and {why}.\nDelete it, and run its harness's tests by the harness's real path."
            )],
        );
        s.finish();
    });
}

/// A run that can't find its corpus root fails, saying where it looked,
/// and writes nothing. An update looks for the directory the package passes
/// to hypercase::root. A normal run reads the corpus root's registries, so
/// it looks for the corpus root's testdata/hypercase/, and says to run the
/// update where the corpus root is new, which writes the package's
/// registry there. Then a normal run passes. Go: TestRunNoCorpusRoot.
#[test]
fn test_run_no_corpus_root() {
    run("TestRunNoCorpusRoot", || {
        let mut s = sandbox("TestRunNoCorpusRoot", "basic");
        let before = s.snapshot();
        let r = s.update("layout-gone", &[]);
        s.fails(
            &r,
            &["the run can't find the corpus root gone, which the package passes to hypercase.Root: it looked for the directory gone, from the workspace root, and none is there, so it writes nothing. A package download has no files outside its package, so a run from one finds no corpus root outside it.\nMake the directory, or pass hypercase.Root the corpus root's path from the workspace root."],
        );
        s.unchanged(&before);
        let r = s.normal("layout-gone", &[]);
        s.fails(
            &r,
            &["the run can't find the corpus root gone: it looked for gone/testdata/hypercase/, from the workspace root, the directory of the corpus root's registries, and none is there. A package download has no files outside its package, so a run from one finds no corpus root outside it.\nIf the corpus root is new, run FIXTURE_UPDATE_GOLDEN=1 cargo test --workspace to write the package's registry there."],
        );
        let twice = s.read("testdata/script/twice.txtar");
        s.write(
            "gone/testdata/script/twice.txtar",
            &twice,
            "the corpus root gone, new, with an archive",
        );
        let r = s.normal("layout-gone", &[]);
        s.fails(
            &r,
            &["the run can't find the corpus root gone: it looked for gone/testdata/hypercase/, from the workspace root"],
        );
        let r = s.update("layout-gone", &[]);
        s.passes(&r);
        if !s.exists("gone/testdata/hypercase/rust/...json") {
            s.error("the update wrote no registry under the corpus root gone");
        }
        let r = s.normal("layout-gone", &[]);
        s.passes(&r);
        s.finish();
    });
}
