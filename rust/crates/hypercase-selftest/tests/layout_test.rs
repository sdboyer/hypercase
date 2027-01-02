// Ported from github.com/sdboyer/hypercase/layout_test.go (160facc3).
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

//! Where a run looks: the package's directory, which must be one where
//! hypercase registers packages, the corpus root the package passes to
//! hypercase::root, and the top of the package's repository, whose
//! testdata/hypercase/ has its registries. These tests have no
//! transcripts: each fails on any error it notes.

mod common;

use common::*;
use hypercase::internal::registry::{self, Update};
use hypercase::internal::root::top_dir;
use hypercase::toolchain::TEST_COMMAND;
use hypercase_selftest::fixtures::FIXTURE_UPDATE;
use hypercase_selftest::sandbox::rust_registry;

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
    let reg = s.read("testdata/hypercase/rust/p/registry.json");
    match registry::peek(&reg) {
        Ok(h) if h.test_files == ["tests/corpus.rs", "tests/corpus/main.rs"] => {}
        got => s.error(format!(
            "the update's registry of p: got {:?}, want the test files of the target corpus alone",
            got.map(|h| h.test_files).map_err(|e| e.to_string())
        )),
    }
    s.remove("p/tests/corpus.rs", "the test target is gone");
    let refusal = "every reader would refuse the package's registry: its test file patterns, tests/corpus.rs and tests/corpus/main.rs, match no regular file, or link to one, in its package's directory, so no test compares it with what the package registers. The run writes nothing.\nRun hypercase::main from a test file those patterns cover.";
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
    let reg = s.read("testdata/hypercase/rust/p/registry.json");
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
/// its registry at the top of its repository, named by the package's path
/// from there, recording its corpus root, the root of its workspace. Go:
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
        s.names_root(
            "testdata/hypercase/rust/testdata~p/registry.json",
            "testdata/p",
        );
        s.finish();
    });
}

/// A run refuses a package at the top-level directory _top, here a
/// workspace of its own, since _top is the name of the harness directory of
/// the package at the top. An update writes nothing, and a normal run fails
/// the same way. A package below _top runs, and its harness directory is
/// named _top~p. Go: TestRunTopNamedPackage.
#[test]
fn test_run_top_named_package() {
    run("TestRunTopNamedPackage", || {
        let mut s = sandbox("TestRunTopNamedPackage", "basic");
        let twice = s.read("testdata/script/twice.txtar");
        for (dir, name) in [("_top", "top"), ("_top/p", "top-p")] {
            s.write(
                &format!("{dir}/Cargo.toml"),
                format!("[workspace]\n\n[package]\nname = \"{name}\"\nversion = \"0.0.0\"\nedition = \"2024\"\n").as_bytes(),
                "the package's directory, a workspace of its own",
            );
            s.write_package_tests(dir, "a package with tests, in a workspace of its own");
            s.write(
                &format!("{dir}/testdata/script/twice.txtar"),
                &twice,
                "an archive of the package's workspace",
            );
        }
        let refusal = "the package's path from the top of its repository is \"_top\", the name of the harness directory of the package at the repository's top, so no registry is named for it. The run writes nothing.\nRename the package's directory.";
        let before = s.snapshot();
        let r = s.run("_top", "echo", true, &[]);
        s.fails(&r, &[refusal]);
        s.unchanged(&before);
        let r = s.run("_top", "echo", false, &[]);
        s.fails(&r, &[refusal]);
        let r = s.run("_top/p", "echo", true, &[]);
        s.passes(&r);
        s.names_root("testdata/hypercase/rust/_top~p/registry.json", "_top/p");
        s.finish();
    });
}

/// A package may pass hypercase::root a corpus root inside a workspace
/// nested in its own. Its registry is at the top of the repository, as
/// every registry is, named by the package's path from there, recording the
/// corpus root sub, where each reader of the corpus root finds it, whatever
/// workspace the corpus root lies in. The update writes it there, and a
/// normal run passes. Go: TestRunNestedCorpusRoot.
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
        s.names_root("testdata/hypercase/rust/_top/registry.json", "sub");
        let r = s.normal("layout-nested", &[]);
        s.passes(&r);
        s.finish();
    });
}

/// A package in no git repository, no directory from it upward with a
/// .git, has no top for its registry to be at, as in a package download.
/// So the run refuses it, in an update and a normal run, writes nothing,
/// and says to run the package's tests in a git checkout. With a .git at
/// the top again, the update and a normal run pass. Go:
/// TestRunNoRepository.
#[test]
fn test_run_no_repository() {
    run("TestRunNoRepository", || {
        let mut s = sandbox("TestRunNoRepository", "basic");
        s.remove(".git", "the sandbox is a repository no more");
        let refusal = "the run finds no repository of the package: no directory, from $SANDBOX upward, has a .git, so it is in no git repository. A repository's registries are at its top, the nearest directory with a .git, so the run writes nothing. A package download is in no repository, so a run from one finds none.\nRun the package's tests in a git checkout of its repository.";
        let before = s.snapshot();
        let r = s.update("echo", &[]);
        s.fails(&r, &[refusal]);
        s.unchanged(&before);
        if s.exists(".git") {
            s.error("the refused update wrote .git, which no snapshot has");
        }
        let r = s.normal("echo", &[]);
        s.fails(&r, &[refusal]);
        s.write(
            ".git/HEAD",
            b"ref: refs/heads/main\n",
            "the sandbox is a repository again",
        );
        let r = s.update("echo", &[]);
        s.passes(&r);
        let r = s.normal("echo", &[]);
        s.passes(&r);
        s.finish();
    });
}

/// A corpus root may lie in a git repository nested in the package's, as a
/// submodule does. Every reader of the corpus root reads the registries at
/// the top of that repository, and the package's registry is at the top of
/// the package's, where none of them reads it. So the run refuses the
/// package, in an update and a normal run, writes nothing, and says to pass
/// a corpus root in the package's repository. The normal run refuses it so
/// too where another hypercase wrote its registry. With the corpus root in
/// the package's repository, the update writes the registry, and a normal
/// run passes. Go: TestRunOtherRepository.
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
        let refusal = "the corpus root sub is outside the package's repository, whose top is ., from the workspace root, as where either is in a repository nested in the other's, and the package's registry is at the top of the package's repository, where no reader of the corpus root reads it. The run writes nothing.\nPass hypercase.Root a corpus root in the package's repository.";
        let before = s.snapshot();
        let r = s.update("layout-nested", &[]);
        s.fails(&r, &[refusal]);
        s.unchanged(&before);
        s.write(
            "testdata/hypercase/rust/_top/registry.json",
            format!(
                "{{\"version\": {}, \"corpusRoot\": \"sub\", \"testFiles\": [\"tests/[^.]*.rs\"]}}\n",
                registry::VERSION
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
/// submodule does. Its registry is at the top of its own repository, where
/// no reader of the corpus root reads it, so the run refuses the package,
/// in an update and a normal run, writes nothing, and says to pass a corpus
/// root in the package's repository. A registry of the package at the top
/// of the corpus root's repository, as another hypercase may have written
/// it, has the package's test files on disk, and in no commit of that
/// repository, which records only the nested repository's commit, so every
/// reader refuses it, and the root package's normal run says what every
/// reader says of it. With the package in the corpus root's repository,
/// its update writes its registry, and a normal run passes. Go:
/// TestRunNestedRepository.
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
        let nested = "testdata/hypercase/rust/sub~pkg/registry.json";
        let refusal = "the workspace-root corpus is outside the package's repository, whose top is sub, from the workspace root, as where either is in a repository nested in the other's, and the package's registry is at the top of the package's repository, where no reader of the corpus root reads it. The run writes nothing.\nPass hypercase.Root a corpus root in the package's repository.";
        let before = s.snapshot();
        let r = s.run("sub/pkg", "pkg-b", true, &[]);
        s.fails(&r, &[refusal]);
        s.unchanged(&before);
        let r = s.run("sub/pkg", "pkg-b", false, &[]);
        s.fails(&r, &[refusal]);
        s.write(
            nested,
            format!(
                "{{\"version\": {}, \"corpusRoot\": \".\", \"testFiles\": [\"tests/[^.]*.rs\"]}}\n",
                registry::VERSION
            )
            .as_bytes(),
            "a registry of the package, as another hypercase may have written it",
        );
        let r = s.normal("echo", &[]);
        s.fails(
            &r,
            &[&format!(
                "{nested} is a registry, and its package's directory, sub/pkg, is outside the tree it is read from, in the git repository sub nested in it, and no revision of the tree has that repository's files.\nDelete its harness directory, testdata/hypercase/rust/sub~pkg/, and pass hypercase.Root, in its package, a corpus root in the package's repository."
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
/// above it, below the package's. The package's registry is at the top of
/// the package's repository, the nearest from the package's directory, so
/// no directory of its path from there is another repository's. The run
/// refuses each such package, naming the top of the package's repository,
/// and writes nothing. A .git off the package's path, or above both, parts
/// nothing, and the update writes the package's registry. The sandbox's top
/// has its .git, above every other. The test checks each layout's refusal,
/// or none, against the nearest .git of each. Go:
/// TestRunPackageRepository.
#[test]
fn test_run_package_repository() {
    // The nearest directory of `gits`, or the sandbox's top, from `dir`
    // upward.
    fn nearest(gits: &[&str], dir: &str) -> String {
        let mut d = dir.to_owned();
        while d != "." {
            if gits.contains(&d.as_str()) {
                return d;
            }
            d = jenny::fs::dir(&d);
        }
        d
    }
    let root_name = |root: &str| match root {
        "." => "the workspace-root corpus".to_owned(),
        _ => format!("the corpus root {root}"),
    };
    let registration = |root: &str| match root {
        "." => "pkg-b",
        "other" => "pkg-b-other",
        _ => "layout-deep",
    };
    // Each layout's corpus root, package, directories below the sandbox's
    // top with a .git, and whether the run refuses the package.
    let layouts: [(&str, &str, &[&str], bool); 17] = [
        (".", "p", &[], false),
        (".", "p", &["p/x", "q"], false),
        (".", "p", &["p"], true),
        (".", "a/b/p", &["a/b"], true),
        (".", "a/b/p", &["a", "a/b/p"], true),
        ("other", ".", &["other"], true),
        ("other", "p", &[], false),
        ("other", "p", &["p"], true),
        ("other", "a/p", &["a"], true),
        ("other", "p", &["other"], true),
        ("other", "p", &["other", "p"], true),
        ("other", "other/p", &["other"], false),
        ("other", "other/p", &["other", "other/p"], true),
        ("x/other", "p", &["x"], true),
        ("x/other", "x/p", &["x"], false),
        ("x/other", "x/p", &["x/other"], true),
        ("x/other", "x/p", &["x/p"], true),
    ];
    run("TestRunPackageRepository", || {
        for (root, pkg, gits, refused) in layouts {
            let top = nearest(gits, pkg);
            let parted = top != nearest(gits, root);
            assert_eq!(
                parted, refused,
                "the nearest .git of {pkg} and of {root}, with .git in {gits:?}, differ: {parted}, but the case wants the package refused: {refused}"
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
            if !refused {
                s.passes(&r);
            } else {
                s.fails(
                    &r,
                    &[&format!(
                        "{} is outside the package's repository, whose top is {top}, from the workspace root, as where either is in a repository nested in the other's, and the package's registry is at the top of the package's repository, where no reader of the corpus root reads it. The run writes nothing.\nPass hypercase.Root a corpus root in the package's repository.",
                        root_name(root)
                    )],
                );
                s.unchanged(&before);
            }
            s.finish();
        }
    });
}

/// A package's registry records the update that writes it: its command,
/// and the directory to run it in, from the top of the package's
/// repository, which is the workspace root where the workspace root is in
/// the repository, and else the top. Here the package x/p and its corpus
/// root x/other lie in a repository whose top is x, nested in the
/// workspace, as a submodule with no Cargo.toml of its own is, so the
/// workspace root is above the top, and the registry records the top,
/// where cargo test --workspace runs every package of the workspace. Go:
/// TestRunUpdateDir.
#[test]
fn test_run_update_dir() {
    let mut s = sandbox("TestRunUpdateDir", "basic");
    s.write(
        "x/.git",
        b"gitdir: ../.git/modules/x\n",
        "a git repository at x, nested in the fixture's, as a submodule is",
    );
    let twice = s.read("testdata/script/twice.txtar");
    s.write(
        "x/other/testdata/script/twice.txtar",
        &twice,
        "an archive under the corpus root x/other",
    );
    s.write_package_tests("x/p", "a package with tests, in x");
    let r = s.run("x/p", "layout-deep", true, &[]);
    s.passes(&r);
    let reg = "x/testdata/hypercase/rust/p/registry.json";
    let g = registry::parse(&s.read(reg)).unwrap_or_else(|err| panic!("{reg}: {err}"));
    let want = Update {
        dir: top_dir(),
        command: format!("{FIXTURE_UPDATE}=1 {}", TEST_COMMAND.rust),
    };
    assert_eq!(
        g.update, want,
        "the registry records the update {:?}, want {want:?}",
        g.update
    );
    s.finish();
}

/// Where the workspace root is in no repository, as above the top of the
/// package's repository where no directory has a .git, the registry
/// records the top, as where the workspace root is in another repository.
/// Here the package x/p and its corpus root x/other lie in a repository
/// whose top is x, and no directory from the workspace root upward has a
/// .git. Go: TestRunUpdateDirNoRepository.
#[test]
fn test_run_update_dir_no_repository() {
    let mut s = sandbox("TestRunUpdateDirNoRepository", "basic");
    s.remove(".git", "the workspace root is in no repository");
    s.write(
        "x/.git/HEAD",
        b"ref: refs/heads/main\n",
        "a git repository at x, in the workspace",
    );
    let twice = s.read("testdata/script/twice.txtar");
    s.write(
        "x/other/testdata/script/twice.txtar",
        &twice,
        "an archive under the corpus root x/other",
    );
    s.write_package_tests("x/p", "a package with tests, in x");
    let r = s.run("x/p", "layout-deep", true, &[]);
    s.passes(&r);
    let reg = "x/testdata/hypercase/rust/p/registry.json";
    let g = registry::parse(&s.read(reg)).unwrap_or_else(|err| panic!("{reg}: {err}"));
    let want = Update {
        dir: top_dir(),
        command: format!("{FIXTURE_UPDATE}=1 {}", TEST_COMMAND.rust),
    };
    assert_eq!(
        g.update, want,
        "the registry records the update {:?}, want {want:?}",
        g.update
    );
    s.finish();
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
        let why = "its package's path, link, goes through the symbolic link link, and a revision's tree has no files under a link, so only a reader of the files on disk would find the package's test files";
        let refusal = format!(
            "every reader would refuse the package's registry: {why}. The run writes nothing.\nRun the package's tests by its real path."
        );
        let r = s.run_env("link", "pkg-b", &[&pwd, "FIXTURE_UPDATE_GOLDEN=1"], &[]);
        s.fails(&r, &[&refusal]);
        if s.exists("testdata/hypercase/rust/link/registry.json") {
            s.error("the refused update wrote the registry named by the link's path");
        }
        let r = s.run_env("link", "pkg-b", &[&pwd], &[]);
        s.fails(&r, &[&refusal]);
        let r = s.run("real", "pkg-b", true, &[]);
        s.passes(&r);
        if !s.exists("testdata/hypercase/rust/real/registry.json") {
            s.error("the update by the package's real path wrote no registry");
        }
        let r = s.run("real", "pkg-b", false, &[]);
        s.passes(&r);
        s.write(
            "testdata/hypercase/rust/link/registry.json",
            format!(
                "{{\"version\": {}, \"corpusRoot\": \".\", \"testFiles\": [\"tests/[^.]*.rs\"]}}\n",
                registry::VERSION
            )
            .as_bytes(),
            "a registry named by the link's path",
        );
        let r = s.run("real", "pkg-b", false, &[]);
        s.fails(
            &r,
            &[&format!(
                "testdata/hypercase/rust/link/registry.json is a registry, and {why}.\nDelete its harness directory, testdata/hypercase/rust/link/, and run its package's tests by the package's real path."
            )],
        );
        s.finish();
    });
}

/// A corpus root reached through a symbolic link, as hypercase.Root("other")
/// reaches one where other is a link, would have the package's registry
/// name the link's path, which every reader refuses: a revision's tree has
/// no files under a link, so only a reader of the files on disk would find
/// the corpus root's inputs. So the run refuses the package, in an update
/// and a normal run, writes nothing, and says to pass the corpus root's
/// real path. A registry that names the link's path, as another hypercase
/// may have written it, fails the root package's normal run, which says
/// what every reader says of it. Go: TestRunLinkedCorpusRoot.
#[test]
fn test_run_linked_corpus_root() {
    run("TestRunLinkedCorpusRoot", || {
        let mut s = sandbox("TestRunLinkedCorpusRoot", "basic");
        let twice = s.read("testdata/script/twice.txtar");
        s.write(
            "real/testdata/script/twice.txtar",
            &twice,
            "an archive under the directory real",
        );
        if let Err(err) = std::os::unix::fs::symlink("real", s.path("other")) {
            eprintln!("skipped: making a symbolic link failed: {err}");
            return;
        }
        s.note("other is a symbolic link to real");
        s.write_package_tests("p", "a package with tests");
        let why = "its corpus root's path, other, goes through the symbolic link other, and a revision's tree has no files under a link, so only a reader of the files on disk would find the corpus root's inputs";
        let refusal = format!(
            "every reader would refuse the package's registry: {why}. The run writes nothing.\nPass hypercase.Root the corpus root's real path, a directory of the package's repository."
        );
        let r = s.run("p", "pkg-b-other", true, &[]);
        s.fails(&r, &[&refusal]);
        if s.exists("testdata/hypercase/rust/p/registry.json") {
            s.error("the refused update wrote the registry that names the link's path");
        }
        let r = s.run("p", "pkg-b-other", false, &[]);
        s.fails(&r, &[&refusal]);
        s.write(
            "testdata/hypercase/rust/p/registry.json",
            format!(
                "{{\"version\": {}, \"corpusRoot\": \"other\", \"testFiles\": [\"tests/[^.]*.rs\"]}}\n",
                registry::VERSION
            )
            .as_bytes(),
            "a registry that names the link's path, as another hypercase may have written it",
        );
        let r = s.normal("echo", &[]);
        s.fails(
            &r,
            &[&format!(
                "testdata/hypercase/rust/p/registry.json is a registry, and {why}.\nDelete its harness directory, testdata/hypercase/rust/p/, and pass hypercase.Root, in its package, the corpus root's real path, a directory of the package's repository."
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
        let refusal = "every reader would refuse the package's registry: its test file patterns, tests/[^.]*.rs and tests/[^.]*/main.rs, match no regular file, or link to one, in its package's directory, so no test compares it with what the package registers. The run writes nothing.\nRun hypercase::main from a test file those patterns cover.";
        let before = s.snapshot();
        let r = s.run("p", "pkg-b", true, &[]);
        s.fails(&r, &[refusal]);
        s.unchanged(&before);
        let r = s.run("p", "pkg-b", false, &[]);
        s.fails(&r, &[refusal]);
        s.write_package_tests("p", "the package's test file");
        let r = s.run("p", "pkg-b", true, &[]);
        s.passes(&r);
        if !s.exists("testdata/hypercase/rust/p/registry.json") {
            s.error("the update wrote no registry for the package with a test file");
        }
        let r = s.run("p", "pkg-b", false, &[]);
        s.passes(&r);
        s.finish();
    });
}

/// A run that can't find its corpus root's directory fails, saying where
/// it looked, and writes nothing, in an update and a normal run. Once the
/// directory is there, a normal run fails on the package's registry, which
/// records another corpus root, and says to run the update, which writes
/// the package's registry. Then a normal run passes. Go:
/// TestRunNoCorpusRoot.
#[test]
fn test_run_no_corpus_root() {
    run("TestRunNoCorpusRoot", || {
        let mut s = sandbox("TestRunNoCorpusRoot", "basic");
        let gone = "the run can't find the corpus root gone, which the package passes to hypercase.Root: it looked for the directory gone, from the workspace root, and none is there, so it writes nothing.\nMake the directory, or pass hypercase.Root the corpus root's path from the workspace root.";
        let before = s.snapshot();
        let r = s.update("layout-gone", &[]);
        s.fails(&r, &[gone]);
        s.unchanged(&before);
        let r = s.normal("layout-gone", &[]);
        s.fails(&r, &[gone]);
        let twice = s.read("testdata/script/twice.txtar");
        s.write(
            "gone/testdata/script/twice.txtar",
            &twice,
            "the corpus root gone, new, with an archive",
        );
        let r = s.normal("layout-gone", &[]);
        s.fails(
            &r,
            &[
                "testdata/hypercase/rust/_top/registry.json differs from what the package registers (-committed +registered):",
                "-   \"corpusRoot\": \".\",",
                "+   \"corpusRoot\": \"gone\",",
                "Run FIXTURE_UPDATE_GOLDEN=1 cargo test --workspace to write it",
            ],
        );
        let r = s.update("layout-gone", &[]);
        s.passes(&r);
        s.names_root("testdata/hypercase/rust/_top/registry.json", "gone");
        let r = s.normal("layout-gone", &[]);
        s.passes(&r);
        s.finish();
    });
}

/// A crate has one test target that calls hypercase::main. Once the run of
/// one target, here the child, writes the registry in the package's
/// harness directory, the run of a second target of the crate, here a copy
/// of the child under another name, fails at its first update and at its
/// first normal run alike, naming both targets and the crate, and writes
/// nothing. Go has no counterpart: a Go package has one test binary.
#[test]
fn test_run_second_target() {
    let mut s = sandbox("TestRunSecondTarget", "basic");
    let r = s.update("layout-echo", &[]);
    s.passes(&r);
    let reg = rust_registry(".");
    let g = registry::parse(&s.read(&reg)).unwrap_or_else(|err| panic!("{reg}: {err}"));
    assert_eq!(
        g.target, "hypercase-selftest-child",
        "the registry records the target {:?}, want the child's",
        g.target
    );

    // cp makes the copy, so that no process of this test binary has it
    // open for writing. Made by std::fs::copy, the copy failed to run at
    // random on Linux with "Text file busy" (hypercase#313). Linux refuses
    // to run a file a process has open for writing; that a process another
    // test's thread starts keeps the copy open is untested. A hard link
    // writes nothing, but the copy's directory and Cargo's target
    // directory may be on two file systems, as they are in a container
    // whose target directory is a volume.
    let second = s.temp_dir().join("second_target");
    let copied = std::process::Command::new("cp")
        .arg(CHILD)
        .arg(&second)
        .output()
        .unwrap_or_else(|err| panic!("copying the child: {err}"));
    assert!(
        copied.status.success(),
        "copying the child: cp {}: {}",
        copied.status,
        String::from_utf8_lossy(&copied.stderr)
    );
    s.set_child(&second);
    let want = format!(
        "{reg} was written by the run of the test target hypercase-selftest-child, and this run is of second_target, a test target of the crate of Cargo.toml. A crate has one test target that calls hypercase::main, so the run writes nothing.\nWhere hypercase-selftest-child is another target of the crate, call hypercase::main from one of the two alone. Where second_target is hypercase-selftest-child renamed, give it its name hypercase-selftest-child again, or delete {}/ and run {FIXTURE_UPDATE}=1 {} to write it again.",
        jenny::fs::dir(&reg),
        TEST_COMMAND.rust
    );
    let before = s.snapshot();
    let r = s.update("layout-echo", &[]);
    s.fails(&r, &[&want]);
    s.unchanged(&before);
    let r = s.normal("layout-echo", &[]);
    s.fails(&r, &[&want]);
    s.unchanged(&before);
    s.finish();
}
