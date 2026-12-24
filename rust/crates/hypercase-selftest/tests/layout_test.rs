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

/// A package whose manifest turns off the test targets of its tests
/// directory, with `autotests = false`, has the test targets its
/// `[[test]]` tables give, a path-less table's at the files Cargo finds it
/// at by its name, and its registry records those files' patterns alone,
/// not the tests directory's, whose other files Cargo makes no target of.
/// So once the target's file is gone, the run refuses the package, as
/// every reader would refuse its registry, though another file of the
/// tests directory is left. Go has no counterpart: go test compiles each
/// _test.go file of a package.
#[test]
fn test_run_autotests_off() {
    let mut s = sandbox("TestRunAutotestsOff", "basic");
    s.write(
        "p/Cargo.toml",
        b"[package]\nname = \"fixture-p\"\nversion = \"0.0.0\"\nedition = \"2024\"\nautotests = false\n\n[[test]]\nname = \"corpus\"\nharness = false\n",
        "a package whose one test target is the one its [[test]] table names",
    );
    s.write(
        "p/tests/corpus.rs",
        b"// The package's test target.\n",
        "the file of its test target",
    );
    s.write(
        "p/tests/helper.rs",
        b"// A module of the test target, which Cargo makes no target of.\n",
        "a file of its tests directory that is no test target",
    );
    let r = s.run("p", "pkg-b", true, &[]);
    s.passes(&r);
    let reg = s.read("testdata/hypercase/rust/p.json");
    match registry::peek(&reg) {
        Ok(h) if h.test_files == ["tests/corpus.rs", "tests/corpus/main.rs"] => {}
        got => s.error(format!(
            "the update's registry of p: got {:?}, want the test files of the target corpus alone",
            got.map(|h| h.test_files).map_err(|e| e.to_string())
        )),
    }
    s.remove("p/tests/corpus.rs", "the test target is gone");
    let refusal = "every reader would refuse the package's registry: its test file patterns, tests/corpus.rs and tests/corpus/main.rs, match no regular file, or link to one, in its harness's directory, so no test compares it with what the harness registers. The run writes nothing.\nRun hypercase::main from a test file those patterns cover.";
    let r = s.run("p", "pkg-b", false, &[]);
    s.fails(&r, &[refusal]);
    s.finish();
}

/// A run refuses a package whose manifest gives a key that decides its
/// test targets in a form hypercase's line-by-line scan doesn't read, as
/// an inline array of test targets, rather than record patterns that
/// leave out a target's file: the update writes nothing, and a normal run
/// fails the same way, naming the line. Go has no counterpart: go test
/// compiles each _test.go file of a package.
#[test]
fn test_run_unread_manifest() {
    let mut s = sandbox("TestRunUnreadManifest", "basic");
    s.write(
        "p/Cargo.toml",
        b"test = [{ name = \"corpus\", path = \"check/corpus.rs\", harness = false }]\n\n[package]\nname = \"fixture-p\"\nversion = \"0.0.0\"\nedition = \"2024\"\n",
        "a package that gives its test target in an inline array",
    );
    s.write(
        "p/check/corpus.rs",
        b"// The package's test target.\n",
        "the file of its test target",
    );
    let refusal = "p/Cargo.toml: its line 1, \"test = [{ name = \\\"corpus\\\", path = \\\"check/corpus.rs\\\", harness = false }]\", gives a key that decides the package's test targets in a form hypercase doesn't read. hypercase reads a manifest's lines, not its whole TOML, so the run writes nothing, rather than record test file patterns that may not be the package's.\nGive each test target a [[test]] table, with its name and path each a string on a line of its own, and give autotests as true or false, and the edition as a string or edition.workspace = true, in the [package] table. Where that table has a workspace key, give autotests, or the edition as a string.";
    let before = s.snapshot();
    let r = s.run("p", "pkg-b", true, &[]);
    s.fails(&r, &[refusal]);
    s.unchanged(&before);
    let r = s.run("p", "pkg-b", false, &[]);
    s.fails(&r, &[refusal]);
    s.finish();
}

/// A run refuses a package that inherits its edition and gives its
/// workspace's path, as `workspace = "../ws"`, where the edition decides
/// whether Cargo makes a test target of each file of its tests directory:
/// hypercase reads the edition of the nearest workspace above the package,
/// and Cargo that of the workspace the path names, which may differ, as
/// 2015 does from 2021, where a `[[test]]` table turns those targets off.
/// So the update writes nothing, rather than record the tests directory's
/// patterns for a package Cargo makes no target of them in, and a normal
/// run fails the same way, naming the line. Given autotests, as the
/// refusal says, the update writes the package's registry, with the files
/// of its one target. Go has no counterpart: a Go package has no edition.
#[test]
fn test_run_workspace_key() {
    let mut s = sandbox("TestRunWorkspaceKey", "basic");
    let mut root = s.read("Cargo.toml");
    root.extend_from_slice(b"\n[workspace.package]\nedition = \"2021\"\n");
    s.write(
        "Cargo.toml",
        &root,
        "the edition the fixture's workspace gives its packages",
    );
    s.write(
        "ws/Cargo.toml",
        b"[workspace]\nmembers = [\"../p\"]\n\n[workspace.package]\nedition = \"2015\"\n",
        "a workspace of the edition 2015",
    );
    let manifest = |autotests: &str| {
        format!(
            "[package]\nname = \"fixture-p\"\nversion = \"0.0.0\"\nworkspace = \"../ws\"\nedition.workspace = true\n{autotests}\n[[test]]\nname = \"corpus\"\nharness = false\n"
        )
    };
    s.write(
        "p/Cargo.toml",
        manifest("").as_bytes(),
        "a package of the workspace ws, whose one test target is the one its [[test]] table names",
    );
    s.write(
        "p/tests/corpus.rs",
        b"// The package's test target.\n",
        "the file of its test target",
    );
    let refusal = "p/Cargo.toml: its line 4, \"workspace = \\\"../ws\\\"\", gives a key that decides the package's test targets in a form hypercase doesn't read. hypercase reads a manifest's lines, not its whole TOML, so the run writes nothing, rather than record test file patterns that may not be the package's.\nGive each test target a [[test]] table, with its name and path each a string on a line of its own, and give autotests as true or false, and the edition as a string or edition.workspace = true, in the [package] table. Where that table has a workspace key, give autotests, or the edition as a string.";
    let before = s.snapshot();
    let r = s.run("p", "pkg-b", true, &[]);
    s.fails(&r, &[refusal]);
    s.unchanged(&before);
    let r = s.run("p", "pkg-b", false, &[]);
    s.fails(&r, &[refusal]);
    s.write(
        "p/Cargo.toml",
        manifest("autotests = false\n").as_bytes(),
        "the package gives autotests",
    );
    let r = s.run("p", "pkg-b", true, &[]);
    s.passes(&r);
    let reg = s.read("testdata/hypercase/rust/p.json");
    match registry::peek(&reg) {
        Ok(h) if h.test_files == ["tests/corpus.rs", "tests/corpus/main.rs"] => {}
        got => s.error(format!(
            "the update's registry of p: got {:?}, want the test files of the target corpus alone",
            got.map(|h| h.test_files).map_err(|e| e.to_string())
        )),
    }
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
/// so the package, outside it, is outside the tree each reads, and each
/// would refuse the package's registry, as one it can't tell the owner of.
/// So the run refuses the package, in an update and a normal run, writes
/// nothing, and says to pass a corpus root in the package's repository. The
/// normal run refuses it so too where another hypercase wrote its registry.
/// With the corpus root in the package's repository, the update writes the
/// registry, and a normal run passes. Go: TestRunOtherRepository.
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
        let refusal = "every reader would refuse the package's registry: its harness's directory, .., is outside the tree it is read from, the corpus root's repository, sub. The run writes nothing.\nPass hypercase.Root a corpus root in the package's repository.";
        let before = s.snapshot();
        let r = s.update("layout-nested", &[]);
        s.fails(&r, &[refusal]);
        s.unchanged(&before);
        s.write(
            outside,
            format!(
                "{{\"format\": {}, \"harness\": \"..\", \"testFiles\": [\"tests/[^.]*.rs\"]}}\n",
                registry::FORMAT
            )
            .as_bytes(),
            "a registry of the package, as another hypercase may have written it",
        );
        let r = s.normal("layout-nested", &[]);
        s.fails(&r, &[refusal]);
        s.remove("sub/.git", "sub is a repository no more");
        let r = s.update("layout-nested", &[]);
        s.passes(&r);
        let r = s.normal("layout-nested", &[]);
        s.passes(&r);
        s.finish();
    });
}

/// A package may lie in a git repository nested in its corpus root's, as a
/// submodule does. Its test files are on disk, and in no commit of the
/// corpus root's repository, which records only the nested repository's
/// commit, so every reader of the corpus root's registries refuses the
/// package's, as one it can't tell the owner of. So the run refuses the
/// package, in an update and a normal run, writes nothing, and says to pass
/// a corpus root in the package's repository. A registry of the package, as
/// another hypercase may have written it, fails the root package's normal
/// run, which says what every reader says of it. With the package in the
/// corpus root's repository, its update writes its registry, and a normal
/// run passes. Go: TestRunNestedRepository.
#[test]
fn test_run_nested_repository() {
    run("TestRunNestedRepository", || {
        let mut s = sandbox("TestRunNestedRepository", "basic");
        s.write(
            "sub/.git",
            b"gitdir: ../.git/modules/sub\n",
            "a git repository at sub, nested in the fixture's, as a submodule is",
        );
        s.write_package_tests("sub/pkg", "a package with tests, in sub");
        let nested = "testdata/hypercase/rust/sub~pkg.json";
        let why = "its harness's directory, sub/pkg, is outside the tree it is read from, in the git repository sub nested in it, and no revision of the tree has that repository's files";
        let refusal = format!(
            "every reader would refuse the package's registry: {why}. The run writes nothing.\nPass hypercase.Root a corpus root in the package's repository."
        );
        let before = s.snapshot();
        let r = s.run("sub/pkg", "pkg-b", true, &[]);
        s.fails(&r, &[&refusal]);
        s.unchanged(&before);
        let r = s.run("sub/pkg", "pkg-b", false, &[]);
        s.fails(&r, &[&refusal]);
        s.write(
            nested,
            format!(
                "{{\"format\": {}, \"harness\": \"sub/pkg\", \"testFiles\": [\"tests/[^.]*.rs\"]}}\n",
                registry::FORMAT
            )
            .as_bytes(),
            "a registry of the package, as another hypercase may have written it",
        );
        let r = s.normal("echo", &[]);
        s.fails(
            &r,
            &[&format!(
                "{nested} can't be read: {why}, so the run can't tell whose registry it is, or the update that writes it.\nFix the file, or delete it."
            )],
        );
        s.remove("sub/.git", "sub is a repository no more");
        let r = s.run("sub/pkg", "pkg-b", true, &[]);
        s.passes(&r);
        let r = s.run("sub/pkg", "pkg-b", false, &[]);
        s.passes(&r);
        s.finish();
    });
}

/// The run refuses a package whose repository isn't its corpus root's,
/// where the nearest directory with a .git, from the package's directory
/// upward, isn't the nearest from the corpus root's, wherever the .git
/// that parts them lies: at the package's directory or one above it, below
/// the corpus root or beside it, and at the corpus root's directory or one
/// above it, below the package's. The run tells it by the readers' rules,
/// as a harness outside the tree they read, or in a repository nested in
/// it, and refuses each such package, in the words of the rule that finds
/// it, and writes nothing. A .git off the package's path, or above both,
/// parts nothing, and the update writes the package's registry. The test
/// checks each layout's refusal, or none, against the nearest .git of
/// each, so the readers' rules and that one agree on each. Go:
/// TestRunPackageRepository.
#[test]
fn test_run_package_repository() {
    // The nearest directory of `gits` from `dir` upward, or None where none
    // is.
    fn nearest<'a>(gits: &[&'a str], dir: &str) -> Option<&'a str> {
        let mut d = dir.to_owned();
        loop {
            if let Some(g) = gits.iter().find(|g| **g == d) {
                return Some(g);
            }
            if d == "." {
                return None;
            }
            d = jenny::fs::dir(&d);
        }
    }
    let nested = |harness: &str, repo: &str| {
        format!(
            "its harness's directory, {harness}, is outside the tree it is read from, in the git repository {repo} nested in it, and no revision of the tree has that repository's files"
        )
    };
    let above = |harness: &str, top: &str| {
        format!(
            "its harness's directory, {harness}, is outside the tree it is read from, the corpus root's repository, {top}"
        )
    };
    let registration = |root: &str| match root {
        "." => "pkg-b",
        "other" => "pkg-b-other",
        _ => "layout-deep",
    };
    // Each layout's corpus root, package, directories with a .git, and why
    // every reader would refuse the package's registry, or "" where none
    // would.
    let layouts: [(&str, &str, &[&str], String); 18] = [
        (".", "p", &[], String::new()),
        (".", "p", &["."], String::new()),
        (".", "p", &["p/x", "q"], String::new()),
        (".", "p", &["p"], nested("p", "p")),
        (".", "a/b/p", &["a/b"], nested("a/b/p", "a/b")),
        (".", "a/b/p", &[".", "a", "a/b/p"], nested("a/b/p", "a")),
        ("other", ".", &["other"], above("..", "other")),
        ("other", "p", &["."], String::new()),
        ("other", "p", &["p"], nested("../p", "../p")),
        ("other", "a/p", &["a"], nested("../a/p", "../a")),
        ("other", "p", &["other"], above("../p", "other")),
        ("other", "p", &[".", "other", "p"], above("../p", "other")),
        ("other", "other/p", &["other"], String::new()),
        ("other", "other/p", &["other", "other/p"], nested("p", "p")),
        ("x/other", "p", &["x"], above("../../p", "x")),
        ("x/other", "x/p", &["x"], String::new()),
        ("x/other", "x/p", &["x/other"], above("../p", "x/other")),
        ("x/other", "x/p", &["x/p"], nested("../p", "../p")),
    ];
    run("TestRunPackageRepository", || {
        for (root, pkg, gits, why) in layouts {
            let parted = nearest(gits, pkg) != nearest(gits, root);
            assert_eq!(
                parted,
                !why.is_empty(),
                "the nearest .git of {pkg} and of {root}, with .git in {gits:?}, differ: {parted}, but the case wants the package refused: {}",
                !why.is_empty()
            );
            let gits_named = if gits.is_empty() {
                "none".to_owned()
            } else {
                gits.join(",")
            };
            let mut s = sandbox(
                &format!("TestRunPackageRepository/{pkg}_from_{root}_with_.git_in_{gits_named}"),
                "basic",
            );
            for g in gits {
                s.write(
                    &jenny::fs::join(&[g, ".git"]),
                    b"gitdir: .git/modules/x\n",
                    "a git repository's top, as a submodule's is",
                );
            }
            if root != "." {
                let twice = s.read("testdata/script/twice.txtar");
                s.write(
                    &format!("{root}/testdata/script/twice.txtar"),
                    &twice,
                    "an archive under the corpus root",
                );
            }
            s.write_package_tests(pkg, "a package with tests");
            let before = s.snapshot();
            let r = s.run(pkg, registration(root), true, &[]);
            if why.is_empty() {
                s.passes(&r);
            } else {
                s.fails(
                    &r,
                    &[&format!(
                        "every reader would refuse the package's registry: {why}. The run writes nothing.\nPass hypercase.Root a corpus root in the package's repository."
                    )],
                );
                s.unchanged(&before);
            }
            s.finish();
        }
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

/// A run refuses a package none of whose files its registry's test file
/// patterns match, since every reader would refuse the registry as stale:
/// here a package with no tests directory, whose registration runs from a
/// unit test in src/lib.rs. The update writes nothing, and a normal run
/// fails the same way, naming the patterns. With a test file in the tests
/// directory, the update writes the registry, and a normal run passes. Go:
/// TestRunNoTestFile, whose package has a Go file and no test file.
#[test]
fn test_run_no_test_file() {
    run("TestRunNoTestFile", || {
        let mut s = sandbox("TestRunNoTestFile", "basic");
        s.write(
            "p/Cargo.toml",
            b"[package]\nname = \"fixture-p\"\nversion = \"0.0.0\"\nedition = \"2024\"\n",
            "a package with no tests directory",
        );
        s.write(
            "p/src/lib.rs",
            b"// The package's library, whose unit test runs the registration.\n",
            "the library, whose unit test runs the registration",
        );
        let refusal = "every reader would refuse the package's registry: its test file patterns, tests/[^.]*.rs and tests/[^.]*/main.rs, match no regular file, or link to one, in its harness's directory, so no test compares it with what the harness registers. The run writes nothing.\nRun hypercase::main from a test file those patterns cover.";
        let before = s.snapshot();
        let r = s.run("p", "pkg-b", true, &[]);
        s.fails(&r, &[refusal]);
        s.unchanged(&before);
        let r = s.run("p", "pkg-b", false, &[]);
        s.fails(&r, &[refusal]);
        s.write_package_tests("p", "the package's test file");
        let r = s.run("p", "pkg-b", true, &[]);
        s.passes(&r);
        if !s.exists("testdata/hypercase/rust/p.json") {
            s.error("the update wrote no registry for the package with a test file");
        }
        let r = s.run("p", "pkg-b", false, &[]);
        s.passes(&r);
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
