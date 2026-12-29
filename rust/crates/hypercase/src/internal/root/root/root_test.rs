// Ported from github.com/sdboyer/hypercase/internal/root/root_test.go (14b8f25f).
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

use jenny::fs::MapFs;
use serde::{Deserialize, Serialize};

use super::{
    CorpusRoot, Edition, FILE_SEP, HARNESS_DIR_RULE, Harness, NoRepoError, OtherTopError,
    OutsideTestError, REGISTRIES, RepoDir, SkippedError, TEST_STEM, TESTDATA, TOP_HARNESS,
    TestFilesError, TestTable, TestTargets, UnreadError, archive_file, archive_name,
    compare_harness, corpus, cut_testdata, find_workspace, harness_of, has_registries,
    has_workspace_table, ignored, is_testdata, lock_in, nearest_root, package_of,
    package_of_harness_dir, parse_corpus_root, parse_package, parse_repo_dir, rel, repo_on_disk,
    test_files, test_targets, testdata_in, top_dir, workspace, workspace_edition,
};
use crate::archive::REGISTRIES_DIR;
use crate::internal::osfs;
use crate::internal::testutil::{TempDir, eval, mkdir_all, write};
use crate::toolchain::{NESTED_WHY, TEST_FILES};

const WORKSPACE: &str = "[workspace]\nmembers = []\n";
const PACKAGE: &str = "[package]\nname = \"x\"\n";

/// The workspace root is the nearest directory, from the one given upward,
/// whose manifest has a workspace table, and a nested workspace's is its
/// own. A directory named Cargo.toml is no manifest. Go: TestModule, with a
/// workspace's manifest for each go.mod.
#[test]
fn test_workspace() {
    let dir = TempDir::new();
    let deep = dir.join("a/b/c");
    let nested = dir.join("a/nested/d");
    for d in [&deep, &nested, &dir.join("a/b/Cargo.toml")] {
        mkdir_all(d);
    }
    for m in [dir.path(), &dir.join("a/nested")] {
        write(&jenny::fs::join(&[m, "Cargo.toml"]), WORKSPACE.as_bytes());
    }
    for (from, want) in [
        (deep.clone(), dir.path().to_owned()),
        (dir.path().to_owned(), dir.path().to_owned()),
        (nested.clone(), dir.join("a/nested")),
    ] {
        let got = workspace(&from).expect("a workspace root");
        assert_eq!(eval(&got), eval(&want), "workspace({from})");
    }
    assert_eq!(
        rel(dir.path(), &jenny::fs::join(&[&deep, "x.txtar"])),
        "a/b/c/x.txtar",
        "rel"
    );
}

/// How the nested workspace's Cargo.toml is made in a case of
/// [`test_workspace_as_cargo_finds_it`], at the path given.
type MakeManifest = fn(&str);

/// A symbolic link at `new` to `old`, which the test makes.
fn symlink(old: &str, new: &str) {
    osfs::symlink(old, new).unwrap_or_else(|err| panic!("{err}"));
}

/// The workspace root is the one cargo finds, from a directory in a
/// workspace nested in another, whatever the nested workspace's Cargo.toml
/// is: a file, a symbolic link to a file, one that names nothing, or one
/// that names itself. Where Cargo.toml can't be read as a file, both go on
/// to the outer workspace. A directory named Cargo.toml is the one case
/// where they part: cargo fails, where the go command goes on to the outer
/// module, and [`workspace`] goes on, as the go command does. Go:
/// TestModuleAsGoFindsIt, with `cargo locate-project --workspace` for `go
/// env GOMOD`, run by the cargo that runs the test.
#[test]
fn test_workspace_as_cargo_finds_it() {
    let cargo = std::env::var("CARGO").expect("cargo sets CARGO for the tests it runs");
    // Whether cargo takes the nested workspace's directory as its root, or
    // None where cargo fails.
    let table: [(&str, MakeManifest, Option<bool>); 5] = [
        ("a file", |p| write(p, WORKSPACE.as_bytes()), Some(true)),
        ("a directory", |p| mkdir_all(p), None),
        (
            "a link to a file",
            |p| {
                write(&format!("{p}.real"), WORKSPACE.as_bytes());
                symlink("Cargo.toml.real", p);
            },
            Some(true),
        ),
        (
            "a link that names nothing",
            |p| symlink("none", p),
            Some(false),
        ),
        (
            "a link that names itself",
            |p| symlink("Cargo.toml", p),
            Some(false),
        ),
    ];
    for (name, make, nested) in table {
        let outer = TempDir::new();
        let inner = outer.join("inner");
        mkdir_all(&inner);
        write(&outer.join("Cargo.toml"), WORKSPACE.as_bytes());
        make(&jenny::fs::join(&[&inner, "Cargo.toml"]));
        let out = std::process::Command::new(&cargo)
            .args(["locate-project", "--workspace", "--message-format", "plain"])
            .current_dir(&inner)
            .output()
            .unwrap_or_else(|err| panic!("{name}: running cargo: {err}"));
        let got = workspace(&inner).unwrap_or_else(|err| panic!("{name}: {err}"));
        let Some(nested) = nested else {
            assert!(
                !out.status.success(),
                "{name}: cargo locate-project found {}, and the test expects it to fail",
                String::from_utf8_lossy(&out.stdout).trim()
            );
            assert_eq!(eval(&got), eval(outer.path()), "{name}: workspace");
            continue;
        };
        assert!(
            out.status.success(),
            "{name}: cargo locate-project: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        let found = String::from_utf8(out.stdout).expect("a UTF-8 path");
        let cargo_root = eval(&jenny::fs::dir(found.trim()));
        let want = eval(if nested { &inner } else { outer.path() });
        assert_eq!(
            cargo_root, want,
            "{name}: cargo finds the workspace root {cargo_root}, and the test expects {want}"
        );
        assert_eq!(
            eval(&got),
            cargo_root,
            "{name}: workspace = {got}, and cargo finds {cargo_root}"
        );
    }
}

/// The map file system of `files`, by slash path.
fn map_fs(files: &[(&str, &str)]) -> MapFs {
    files
        .iter()
        .map(|(p, data)| ((*p).to_owned(), data.as_bytes().to_vec()))
        .collect()
}

/// A workspace root is a directory whose manifest has a workspace table, and
/// a directory's workspace root is the nearest one from it upward, or else
/// the nearest directory whose manifest exists and is no directory. A tree
/// with none above a directory gives none. Go: TestFindModule.
#[test]
fn test_find_workspace() {
    let mut files = vec![
        ("Cargo.toml", WORKSPACE),
        ("a/b/c/x.txt", ""),
        ("a/n/Cargo.toml", WORKSPACE),
        ("a/n/d/x.txt", ""),
        ("a/dir/Cargo.toml/x", ""), // a directory named Cargo.toml
        ("a/dir/e/x.txt", ""),
        ("a/p/Cargo.toml", PACKAGE), // a package's manifest, with no workspace table
        ("a/p/src/x.rs", ""),
        ("top/loose/x.txt", ""),
        ("top/loose/Cargo.tomlx", ""),
    ];
    let fsys = map_fs(&files);
    for (dir, want) in [
        (".", "."),
        ("a/b/c", "."),
        ("a/n", "a/n"),
        ("a/n/d", "a/n"),
        ("a/dir/e", "."),
        ("a/dir", "."),
        ("a/p/src", "."),
        ("top/loose", "."),
    ] {
        assert_eq!(
            find_workspace(&fsys, dir).expect("no error").as_deref(),
            Some(want),
            "find_workspace({dir})"
        );
    }
    files.retain(|(p, _)| *p != "Cargo.toml");
    let fsys = map_fs(&files);
    assert_eq!(
        find_workspace(&fsys, "a/b/c").expect("no error"),
        None,
        "find_workspace with no Cargo.toml above"
    );
    // With no workspace table above, the nearest manifest is the root.
    assert_eq!(
        find_workspace(&fsys, "a/p/src")
            .expect("no error")
            .as_deref(),
        Some("a/p"),
        "find_workspace with only a package's manifest above"
    );
}

/// A tree whose files named in `unreadable` exist, by `stat`, and can't be
/// read.
struct Unreadable {
    fsys: MapFs,
    unreadable: &'static [&'static str],
}

impl jenny::fs::Fs for Unreadable {
    fn read_file(&self, path: &str) -> Result<Vec<u8>, jenny::Error> {
        if self.unreadable.contains(&path) {
            return Err(jenny::fs::PathError::new(
                "open",
                path,
                jenny::Error::new("permission denied"),
            )
            .into());
        }
        self.fsys.read_file(path)
    }

    fn read_dir(&self, path: &str) -> Result<Vec<jenny::fs::DirEntry>, jenny::Error> {
        self.fsys.read_dir(path)
    }

    fn stat(&self, path: &str) -> Result<jenny::fs::FileInfo, jenny::Error> {
        self.fsys.stat(path)
    }
}

/// A manifest that exists and can't be read is an error for the reader
/// that asks whether its directory is a workspace's root, not a directory
/// that is none: package_of fails with it, where taking it for no
/// workspace would make a package of a nested workspace's directory. Go
/// has no such error, as IsModule reads no go.mod.
#[test]
fn test_unreadable_manifest() {
    let fsys = Unreadable {
        fsys: map_fs(&[
            ("Cargo.toml", WORKSPACE),
            ("a/n/Cargo.toml", WORKSPACE),
            ("a/n/d/x.txt", ""),
        ]),
        unreadable: &["a/n/Cargo.toml"],
    };
    assert_eq!(
        package_of(&fsys, "a/n/d").map_err(|e| e.to_string()),
        Err("open a/n/Cargo.toml: permission denied".to_owned()),
        "package_of"
    );
}

/// A directory's corpus root is the nearest one from it upward among the
/// corpus roots a repository's registries name, the directory itself
/// among them, and a directory with none above it has none. Climbing, it
/// stops at a directory below the top with a testdata/hypercase/ of its
/// own, the top of another repository or of a copy of one, and refuses, as
/// it does from that directory itself, though the top above it is a corpus
/// root. A testdata/hypercase that is a file is none, and the top's own is
/// the repository's. Go: TestNearestRoot.
#[test]
fn test_nearest_root() {
    let dir = |s: &str| parse_repo_dir(s).unwrap_or_else(|err| panic!("{err}"));
    let roots: Vec<RepoDir> = [".", "go", "deep/testdata/x", "a~b"]
        .into_iter()
        .map(dir)
        .collect();
    let fsys = map_fs(&[
        ("testdata/hypercase/go/..json", "{}"),
        ("fx/testdata/hypercase/go/..json", "{}"),
        ("fx/a/b/x_test.go", "package b\n"),
        ("go/testdata/hypercase", "a file\n"),
        ("deep/testdata/x/y/testdata/sheet/a.txtar", "A sheet.\n"),
    ]);
    for (from, want) in [
        (".", Ok(".")),
        ("a/b/c", Ok(".")),
        ("go", Ok("go")),
        ("go/sheet", Ok("go")),
        ("gone", Ok(".")),
        ("deep/testdata/x/y", Ok("deep/testdata/x")),
        ("deep/testdata", Ok(".")),
        ("a~b/c", Ok("a~b")),
        ("fx", Err("fx")),
        ("fx/a/b", Err("fx")),
    ] {
        let got = nearest_root(&fsys, &roots, &dir(from));
        assert_eq!(
            got.as_ref()
                .map(|c| c.as_ref().map(RepoDir::dir))
                .map_err(|e| e.dir.dir()),
            want.map(Some),
            "nearest_root({from})"
        );
    }
    assert_eq!(
        OtherTopError { dir: dir("fx") }.to_string(),
        "fx has a testdata/hypercase/ of its own, so it is the top of another repository, or of a copy of one, and no corpus root of this repository has it in it"
    );
    assert_eq!(
        nearest_root(&fsys, &roots[1..], &top_dir()),
        Ok(None),
        "nearest_root of the top, which no registry names"
    );
    assert_eq!(
        nearest_root(&fsys, &[], &roots[1]),
        Ok(None),
        "nearest_root with no corpus root"
    );
}

/// A directory has registries of its own where its `testdata/hypercase/`
/// is a directory, as the top of a repository, or of a copy of one, has,
/// and not where it is a file, or missing. Go: TestHasRegistries.
#[test]
fn test_has_registries() {
    let dir = TempDir::new();
    for d in ["top/testdata/hypercase", "a/b", "file/testdata"] {
        mkdir_all(&dir.join(d));
    }
    write(&dir.join("file/testdata/hypercase"), b"");
    for (d, want) in [
        ("top", true),
        ("a", false),
        ("file", false),
        ("missing", false),
    ] {
        assert_eq!(has_registries(&dir.join(d)), want, "has_registries({d})");
    }
}

/// On disk, a directory is read from the top of its git repository, the
/// nearest directory from it upward with a .git, a directory or a file, as
/// git finds a working tree's top, and its path is from there. A directory
/// in no repository is refused, naming it. Go: TestRepoOnDisk.
#[test]
fn test_repo_on_disk() {
    let dir = TempDir::new();
    for d in ["r/.git", "r/a/b", "r/s/c"] {
        mkdir_all(&dir.join(d));
    }
    write(&dir.join("r/s/.git"), b"gitdir: ../.git/modules/s\n");
    for (from, top, want_rel) in [
        ("r/a/b", "r", "a/b"),
        ("r", "r", "."),
        ("r/s/c", "r/s", "c"),
        ("r/s", "r/s", "."),
    ] {
        let (got_top, got_rel) = repo_on_disk(&dir.join(from))
            .unwrap_or_else(|err| panic!("repo_on_disk({from}): {err}"));
        assert!(
            eval(&got_top) == eval(&dir.join(top)) && got_rel == want_rel,
            "repo_on_disk({from}) = {got_top}, {got_rel}; want {top}, {want_rel}"
        );
    }
    let none = TempDir::new();
    let got = repo_on_disk(none.path());
    let want = format!(
        "no directory, from {} upward, has a .git, so it is in no git repository",
        none.path()
    );
    match &got {
        Err(err)
            if err.find::<NoRepoError>().map(|e| e.dir.as_str()) == Some(none.path())
                && err.to_string() == want => {}
        got => panic!(
            "repo_on_disk of a temp dir in no repository = {:?}; want it refused, naming the temp dir",
            got.as_ref().map_err(|e| e.to_string())
        ),
    }
}

/// A Rust run registers only in a package where the readers' walk goes,
/// whether or not it has a manifest, and nowhere else: not below a
/// directory named testdata, target or whose name starts with ., nor in a
/// nested workspace. A package's manifest under the workspace's is no
/// nested workspace. package_of refuses each of those, saying which
/// directory hypercase registers no package in, and why. Go: TestPackageOf,
/// whose directories named vendor are named target here, and whose
/// directories whose names start with _, which Cargo doesn't skip, are
/// packages here.
#[test]
fn test_package_of() {
    let fsys = map_fs(&[
        ("Cargo.toml", WORKSPACE),
        ("a/b/x.rs", ""),
        ("nested/Cargo.toml", WORKSPACE),
        ("member/Cargo.toml", PACKAGE),
        ("dirmod/Cargo.toml/x", ""), // a directory named Cargo.toml makes no workspace
    ]);
    for d in [
        ".",
        "_skip",
        "a",
        "a/b",
        "a/empty",
        "dirmod",
        "dirmod/Cargo.toml",
        "member",
    ] {
        match package_of(&fsys, d) {
            Ok(p) if p.dir() == d => {}
            got => panic!(
                "package_of({d}) = {:?}; want it accepted",
                got.map_err(|e| e.to_string())
            ),
        }
    }
    let named = |n: &str| format!("it skips each directory named {n}");
    let dot = "it skips each directory whose name starts with .".to_owned();
    for (dir, skip, why) in [
        ("testdata", "testdata", named("testdata")),
        ("testdata/c", "testdata", named("testdata")),
        ("target/v", "target", named("target")),
        ("a/target", "a/target", named("target")),
        (".hidden", ".hidden", dot.clone()),
        ("a/.x/p", "a/.x", dot),
        ("nested", "nested", NESTED_WHY.rust.to_owned()),
        ("nested/p", "nested", NESTED_WHY.rust.to_owned()),
    ] {
        let err = package_of(&fsys, dir).expect_err("a refusal");
        let se = err.find::<SkippedError>();
        assert!(
            se.is_some_and(|se| se.dir == dir && se.skip == skip && se.why == why),
            "package_of({dir}) = {err}; want it refused, as hypercase skips {skip}: {why}"
        );
    }
    for bad in ["", "/a", "a/", "../a"] {
        let err = package_of(&fsys, bad).expect_err("a refusal");
        assert_eq!(
            err.to_string(),
            format!("{bad:?} is no slash path from the workspace root"),
            "package_of({bad:?})"
        );
    }
}

/// The refusal names the directory where hypercase registers no package,
/// and the package's, when it is below that one. Go: TestSkippedError.
#[test]
fn test_skipped_error() {
    for (e, want) in [
        (
            SkippedError {
                dir: "target".to_owned(),
                skip: "target".to_owned(),
                why: "it skips each directory named target".to_owned(),
            },
            "hypercase registers no package in target: it skips each directory named target",
        ),
        (
            SkippedError {
                dir: "testdata/p".to_owned(),
                skip: "testdata".to_owned(),
                why: "it skips each directory named testdata".to_owned(),
            },
            "hypercase registers no package in testdata, or in testdata/p below it: it skips each directory named testdata",
        ),
    ] {
        assert_eq!(e.to_string(), want);
    }
}

/// A struct with a directory, as a registry has its corpus root.
#[derive(Debug, Deserialize, Serialize)]
struct WithDir {
    dir: RepoDir,
}

/// A directory of a repository is a clean slash path from its top that
/// doesn't start with `..`, and nothing else is, whether parsed or
/// decoded. It encodes as its path, and reads back as itself. A package's
/// is one with no `~` too, and not the top-level directory `_top`, and its
/// harness directory is named by its path, each `/` written `~`, or `_top`
/// for the top's, and the name reads back as the package; a name that is
/// no package's harness directory reads as none. A directory below `_top`
/// is a package's, since its harness directory's name is no other's. Go:
/// TestParseRepoDir.
#[test]
fn test_parse_repo_dir() {
    for (dir, file) in [
        (".", "_top"),
        ("_top/x", "_top~x"),
        ("x/_top", "x~_top"),
        ("a", "a"),
        ("cmd/sheet", "cmd~sheet"),
        ("walkthrough/sheets/step05", "walkthrough~sheets~step05"),
        ("_x/.y/testdata", "_x~.y~testdata"),
        ("a.json", "a.json"),
        ("a..b", "a..b"),
    ] {
        let d = parse_repo_dir(dir).unwrap_or_else(|err| panic!("parse_repo_dir({dir:?}): {err}"));
        assert_eq!(
            (d.dir(), d.to_string().as_str()),
            (dir, dir),
            "parse_repo_dir({dir:?})"
        );
        assert_eq!(
            parse_package(dir).map_err(|e| e.to_string()),
            Ok(d.clone()),
            "parse_package({dir:?})"
        );
        let data = serde_json::to_string(&WithDir { dir: d.clone() })
            .unwrap_or_else(|err| panic!("{err}"));
        assert_eq!(
            data,
            format!(r#"{{"dir":"{dir}"}}"#),
            "the directory {dir} encodes"
        );
        let back: WithDir =
            serde_json::from_str(&data).unwrap_or_else(|err| panic!("decoding {dir:?}: {err}"));
        assert_eq!(back.dir, d, "the directory {dir} read back");
        assert_eq!(
            d.harness_dir(),
            file,
            "the package {dir}'s harness directory's name"
        );
        assert_eq!(
            package_of_harness_dir(file),
            Some(d),
            "package_of_harness_dir({file})"
        );
    }
    assert_eq!(top_dir().dir(), ".", "top_dir");
    for s in [
        "", "./a", "a/", "/a", "a//b", "a/../b", "a/..", "a/./b", "..", "../go", "../../a",
    ] {
        let want = format!(
            "{s:?} is no clean slash path from the repository's top, such as walkthrough/sheets or ."
        );
        for (name, got) in [
            ("parse_repo_dir", parse_repo_dir(s)),
            ("parse_package", parse_package(s)),
        ] {
            match got {
                Err(err) if err.to_string() == want => {}
                got => panic!(
                    "{name}({s:?}) = {:?}; want it refused: {want}",
                    got.map_err(|e| e.to_string())
                ),
            }
        }
        // serde_json adds where in the JSON it failed, where Go's
        // encoding/json gives the error alone.
        match serde_json::from_str::<WithDir>(&format!(r#"{{"dir": "{s}"}}"#)) {
            Err(err) if err.to_string().starts_with(&want) => {}
            got => panic!("decoding {s:?} = {got:?}; want it refused: {want}"),
        }
    }
    assert_eq!(
        parse_repo_dir("a~b/c")
            .map(|d| d.dir().to_owned())
            .map_err(|e| e.to_string()),
        Ok("a~b/c".to_owned()),
        "parse_repo_dir(a~b/c), as a corpus root may have a ~"
    );
    assert_eq!(
        parse_package("a~b/c").map_err(|e| e.to_string()),
        Err(
            r#""a~b/c" has a ~, which the name of a harness directory writes for each /"#
                .to_owned()
        ),
        "parse_package(a~b/c)"
    );
    assert_eq!(
        parse_package("_top").map_err(|e| e.to_string()),
        Err(
            r#""_top", the name of the harness directory of the package at the repository's top"#
                .to_owned()
        ),
        "parse_package(_top)"
    );
    assert_eq!(
        parse_repo_dir("_top")
            .map(|d| d.dir().to_owned())
            .map_err(|e| e.to_string()),
        Ok("_top".to_owned()),
        "parse_repo_dir(_top), as a corpus root may be _top"
    );
    for name in [
        "", ".", "..", "~", "~~", "~a", "a~", "a~~b", "a~..~b", "..~go", "a~.~b", "a/b",
    ] {
        assert_eq!(
            package_of_harness_dir(name),
            None,
            "package_of_harness_dir({name})"
        );
    }
    let d: WithDir = serde_json::from_str(r#"{"dir": null}"#).unwrap_or_else(|err| panic!("{err}"));
    assert_eq!(d.dir, RepoDir::default(), "decoding null");
    assert_eq!(
        HARNESS_DIR_RULE,
        format!(
            "its package's path from the repository's top, each / written {FILE_SEP}, or {TOP_HARNESS} for the package at the top"
        ),
        "HARNESS_DIR_RULE"
    );
}

/// A package's harness is its path from its corpus root, which starts with
/// `..` where the package is outside it. Go: TestHarnessOf.
#[test]
fn test_harness_of() {
    let dir = |s: &str| parse_repo_dir(s).unwrap_or_else(|err| panic!("{err}"));
    for (root, pkg, harness, up) in [
        (".", ".", ".", 0),
        (".", "cmd/sheet", "cmd/sheet", 0),
        ("step05", "step05/format", "format", 0),
        ("step05", "step05", ".", 0),
        ("step05", ".", "..", 1),
        ("a/b", "a/go", "../go", 1),
        ("a/b/c", "x/y", "../../../x/y", 3),
        ("ab", "a", "../a", 1),
        ("a", "ab", "../ab", 1),
    ] {
        let h = harness_of(&dir(root), &dir(pkg));
        assert_eq!(
            (h.dir(), h.to_string().as_str(), h.up()),
            (harness, harness, up),
            "harness_of({root}, {pkg})"
        );
    }
}

/// Harnesses are ordered by their paths, a name at a time, as a walk of
/// the tree meets them. Go: TestCompareHarness.
#[test]
fn test_compare_harness() {
    let c = parse_repo_dir("r").unwrap_or_else(|err| panic!("{err}"));
    let mut hs: Vec<Harness> = [
        "r/cmd-x",
        "r/cmd/sheet",
        ".",
        "r/cmd",
        "r",
        "go",
        "r/a/b/c",
        "r/a/b",
    ]
    .into_iter()
    .map(|s| harness_of(&c, &parse_repo_dir(s).unwrap_or_else(|err| panic!("{err}"))))
    .collect();
    hs.sort_by(compare_harness);
    let got: Vec<&str> = hs.iter().map(Harness::dir).collect();
    assert_eq!(
        got,
        [
            ".",
            "..",
            "../go",
            "a/b",
            "a/b/c",
            "cmd",
            "cmd/sheet",
            "cmd-x"
        ],
        "sorted"
    );
}

/// A package's testdata/, from the workspace root. Go: TestPkgPaths.
#[test]
fn test_pkg_paths() {
    let fsys = map_fs(&[("Cargo.toml", WORKSPACE)]);
    for (dir, testdata) in [(".", "testdata"), ("a/b", "a/b/testdata")] {
        let p = package_of(&fsys, dir).unwrap_or_else(|err| panic!("{err}"));
        assert_eq!(p.testdata(), testdata, "the package {dir}");
    }
}

/// A corpus root is a clean slash path relative to the workspace root,
/// which may start with `..` for one outside the workspace, and nothing
/// else is. It gives back the path it was parsed from. Go:
/// TestParseCorpusRoot.
#[test]
fn test_parse_corpus_root() {
    for s in [
        ".",
        "sheets",
        "walkthrough/step05",
        "_x/.y/testdata",
        "..",
        "../sheets",
        "../../a/b",
    ] {
        let c =
            parse_corpus_root(s).unwrap_or_else(|err| panic!("parse_corpus_root({s:?}): {err}"));
        assert_eq!(
            (c.as_str(), c.to_string().as_str()),
            (s, s),
            "parse_corpus_root({s:?})"
        );
    }
    for s in [
        "", "sheets/", "./sheets", "/sheets", "a//b", "a/./b", "a/../b", "a/..",
    ] {
        let want = format!(
            "the corpus root {s:?} isn't a clean slash path relative to the workspace root, such as walkthrough/step05 or .."
        );
        match parse_corpus_root(s) {
            Err(err) if err.to_string() == want => {}
            got => panic!(
                "parse_corpus_root({s:?}) = {:?}; want it refused: {want}",
                got.map_err(|e| e.to_string())
            ),
        }
    }
    assert_eq!(CorpusRoot::workspace_root().as_str(), ".", "workspace_root");
    assert!(
        CorpusRoot::default() != CorpusRoot::workspace_root(),
        "the default CorpusRoot is the workspace root, and should be none"
    );
}

/// A corpus root's testdata/, lock, corpus directories and archives, from
/// the workspace root, a corpus's directory from the corpus root, and its
/// lock and testdata/ on disk. Go: TestCorpusRootPaths.
#[test]
fn test_corpus_root_paths() {
    for (root, want) in [
        (
            ".",
            [
                "testdata",
                "testdata/.hypercase.lock",
                "testdata/sheet",
                "testdata/sheet/twice.txtar",
            ],
        ),
        (
            "walkthrough/step05",
            [
                "walkthrough/step05/testdata",
                "walkthrough/step05/testdata/.hypercase.lock",
                "walkthrough/step05/testdata/sheet",
                "walkthrough/step05/testdata/sheet/twice.txtar",
            ],
        ),
        (
            "..",
            [
                "../testdata",
                "../testdata/.hypercase.lock",
                "../testdata/sheet",
                "../testdata/sheet/twice.txtar",
            ],
        ),
    ] {
        let c = parse_corpus_root(root).unwrap_or_else(|err| panic!("{err}"));
        let got = [
            c.testdata(),
            c.lock(),
            c.corpus("sheet"),
            c.archive("sheet", "twice"),
        ];
        assert_eq!(got, want, "the corpus root {root}");
    }
    assert_eq!(corpus("sheet"), "testdata/sheet", "corpus(sheet)");
    assert_eq!(
        REGISTRIES,
        jenny::fs::join(&[TESTDATA, REGISTRIES_DIR]),
        "REGISTRIES"
    );
    assert_eq!(lock_in("x/y"), "x/y/testdata/.hypercase.lock", "lock_in");
    assert_eq!(testdata_in("x/y"), "x/y/testdata", "testdata_in");
}

/// An archive's file name is its name and .txtar, and a file's name gives
/// an archive's name only where it ends in .txtar. Go: TestArchiveFile.
#[test]
fn test_archive_file() {
    assert_eq!(archive_file("twice"), "twice.txtar", "archive_file(twice)");
    for (file, want) in [
        ("twice.txtar", Some("twice")),
        ("twice.txt", None),
        ("twice.txtar.bak", None),
        ("twice", None),
    ] {
        assert_eq!(archive_name(file), want, "archive_name({file})");
    }
}

/// A Rust run registers no package below a directory whose name starts
/// with ., where the readers' walk doesn't go, and skips no other directory
/// by its name's first character, as cargo test --workspace runs a member
/// whatever its directory's name; and hypercase's directory in a package or
/// a corpus root is testdata/, which a path relative to either is below or
/// not. Go: TestNames, whose Go ignores a name that starts with . or _.
#[test]
fn test_names() {
    assert!(ignored(".x"), "ignored(.x)");
    for name in ["_x", "x", "x_", "x.rs"] {
        assert!(!ignored(name), "ignored({name})");
    }
    assert!(
        is_testdata("testdata") && !is_testdata("testdata2"),
        "is_testdata is wrong"
    );
    for (rel, want) in [
        ("testdata/sheet/x.txtar", "sheet/x.txtar"),
        ("testdata/", ""),
    ] {
        assert_eq!(cut_testdata(rel), Some(want), "cut_testdata({rel})");
    }
    for rel in ["testdata", "sheet/x.txtar", "../testdata/x", "testdata2/x"] {
        assert_eq!(cut_testdata(rel), None, "cut_testdata({rel})");
    }
}

/// A package's manifest under a workspace's is passed over for the
/// workspace's, and with no workspace's above it, the nearest manifest is
/// the root. Go has no counterpart: every go.mod is a module's root.
#[test]
fn test_workspace_packages() {
    let dir = TempDir::new();
    let deep = dir.join("ws/pkg/src");
    mkdir_all(&deep);
    write(&dir.join("ws/Cargo.toml"), WORKSPACE.as_bytes());
    write(&dir.join("ws/pkg/Cargo.toml"), PACKAGE.as_bytes());
    let got = workspace(&deep).expect("a workspace root");
    assert_eq!(eval(&got), eval(&dir.join("ws")), "workspace({deep})");

    let lone = TempDir::new();
    let deep = lone.join("outer/inner/src");
    mkdir_all(&deep);
    write(&lone.join("outer/Cargo.toml"), PACKAGE.as_bytes());
    write(&lone.join("outer/inner/Cargo.toml"), PACKAGE.as_bytes());
    let got = workspace(&deep).expect("a workspace root");
    assert_eq!(
        eval(&got),
        eval(&lone.join("outer/inner")),
        "workspace({deep})"
    );
}

/// A directory with no manifest in it or above it has no workspace root.
#[test]
fn test_workspace_none() {
    let dir = TempDir::new();
    let err = workspace(dir.path()).expect_err("no workspace root");
    assert_eq!(
        err.to_string(),
        format!("no Cargo.toml in {} or any directory above it", dir.path())
    );
}

/// The manifests whose lines declare a workspace table, and those that
/// don't. A line inside a multi-line string, as a package's description
/// may have, declares none, whatever it reads as, and a table after the
/// string is read.
#[test]
fn test_has_workspace_table() {
    for m in [
        "[workspace]",
        "[workspace]\nmembers = [\"a\"]",
        "  [workspace]",
        "[ workspace ]",
        "[workspace.dependencies]\nx = \"1\"",
        "[workspace.package]",
        "[[workspace.metadata.x]]",
        "[\"workspace\"]",
        "['workspace'.lints]",
        "workspace = { members = [] }",
        "workspace.members = []",
        "workspace . members = []",
        "\"workspace\" = {}",
        "[package]\nname = \"x\"\n[workspace]",
        "# a comment\nworkspace={}",
        "[package]\ndescription = \"\"\"\nx\n\"\"\"\n[workspace]",
    ] {
        assert!(
            has_workspace_table(m.as_bytes()),
            "{m:?} has a workspace table"
        );
    }
    for m in [
        "",
        "[package]\nname = \"x\"",
        "[package]\nworkspace = \"..\"",
        "[workspaces]",
        "[workspace-x]",
        "[package.workspace]",
        "# [workspace]",
        "workspaces = {}",
        "workspace_x = 1",
        "\"workspace.x\" = 1",
        "[dependencies]\nworkspace = \"1\"",
        "[package]\nname = \"x\"\ndescription = \"\"\"\n[workspace]\nworkspace.members = []\n\"\"\"",
        "[package]\nname = \"x\"\ndescription = '''\n[workspace]\n'''",
    ] {
        assert!(
            !has_workspace_table(m.as_bytes()),
            "{m:?} has no workspace table"
        );
    }
}

/// A [`TestTable`] of `name` and `path`.
fn table(name: Option<&str>, path: Option<&str>) -> TestTable {
    TestTable {
        name: name.map(str::to_owned),
        path: path.map(str::to_owned),
    }
}

/// What manifests' lines say of their test targets: the autotests and
/// edition keys of the package table, the line of its workspace key, in any
/// form, and the name and path of each `[[test]]` table, in the forms the
/// scan reads, and nothing of other tables, or of a line inside a
/// multi-line string, basic or literal, whatever it reads as. A key that
/// decides the test targets in another form is refused, by its line.
#[test]
fn test_test_targets() {
    let tables = |ts: Vec<TestTable>| TestTargets {
        tables: ts,
        ..TestTargets::default()
    };
    let package = |autotests: Option<bool>, edition: Edition| TestTargets {
        autotests,
        edition,
        ..TestTargets::default()
    };
    let given = |e: &str| Edition::Given(e.to_owned());
    let workspace_key = |edition: Edition, line: usize, text: &str| TestTargets {
        edition,
        workspace: Some(UnreadError {
            line,
            text: text.to_owned(),
        }),
        ..TestTargets::default()
    };
    for (m, want) in [
        ("", TestTargets::default()),
        ("[package]\nname = \"x\"", TestTargets::default()),
        ("[workspace]\n\n", TestTargets::default()),
        (
            "[[test]]\nname = \"it\"",
            tables(vec![table(Some("it"), None)]),
        ),
        (
            "[[test]]\npath = \"check/it.rs\"",
            tables(vec![table(None, Some("check/it.rs"))]),
        ),
        (
            "[[test]]\npath = 'check/it.rs'",
            tables(vec![table(None, Some("check/it.rs"))]),
        ),
        (
            "[[test]]\npath=\"a.rs\" # a comment",
            tables(vec![table(None, Some("a.rs"))]),
        ),
        (
            "  [[ test ]]\n\tpath = \"a.rs\"",
            tables(vec![table(None, Some("a.rs"))]),
        ),
        (
            "[[\"test\"]]\npath = \"a.rs\"",
            tables(vec![table(None, Some("a.rs"))]),
        ),
        (
            "[[test]]\npath = \"../shared/it.rs\"",
            tables(vec![table(None, Some("../shared/it.rs"))]),
        ),
        (
            "[[test]]\npath = \"a.rs\"\n\n[[test]]\nname = \"b\"\npath = \"b.rs\"",
            tables(vec![
                table(None, Some("a.rs")),
                table(Some("b"), Some("b.rs")),
            ]),
        ),
        (
            "[[test]]\nname = \"a\"\n[dependencies]\npath = \"a.rs\"",
            tables(vec![table(Some("a"), None)]),
        ),
        ("[[bench]]\npath = \"a.rs\"", TestTargets::default()),
        ("[[example]]\npath = \"a.rs\"", TestTargets::default()),
        ("[test]\npath = \"a.rs\"", TestTargets::default()),
        ("[[test.x]]\npath = \"a.rs\"", TestTargets::default()),
        ("[[tests]]\npath = \"a.rs\"", TestTargets::default()),
        ("path = \"a.rs\"", TestTargets::default()),
        (
            "[dependencies]\ntest = { path = \"x\" }",
            TestTargets::default(),
        ),
        (
            "[[test]]\n# path = \"a.rs\"",
            tables(vec![table(None, None)]),
        ),
        (
            "[[test]]\npaths = \"a.rs\"",
            tables(vec![table(None, None)]),
        ),
        (
            "cargo-features = [\n  \"test\",\n  'package',\n]\n[[test]]\nrequired-features = [\n  \"path\",\n]",
            tables(vec![table(None, None)]),
        ),
        (
            "[package]\nautotests = false",
            package(Some(false), Edition::Absent),
        ),
        (
            "[ package ]\nautotests=true # on",
            package(Some(true), Edition::Absent),
        ),
        (
            "[package.metadata]\nautotests = false",
            TestTargets::default(),
        ),
        ("[lib]\nautotests = false", TestTargets::default()),
        (
            "[package]\nedition = \"2021\"",
            package(None, given("2021")),
        ),
        ("[package]\nedition = '2015'", package(None, given("2015"))),
        (
            "[package]\nedition.workspace = true",
            package(None, Edition::Workspace),
        ),
        (
            "[package]\nedition = { workspace = true } # inherited",
            package(None, Edition::Workspace),
        ),
        (
            "[package]\ndescription = \"\"\"\n[[test]]\npath = \"x\"\n\"\"\"",
            TestTargets::default(),
        ),
        (
            "[package]\ndescription = '''\n[[test]]\npath = \"x\"\n'''",
            TestTargets::default(),
        ),
        (
            "[package]\ndescription = \"\"\"a\n\\\"\"\"\n'''\n[[test]]\npath = \"x\"\n\"\"\"\n[[test]]\npath = \"a.rs\"",
            tables(vec![table(None, Some("a.rs"))]),
        ),
        (
            "[package.metadata]\nx = [\"\"\"\n[[test]]\n\"\"\"\", \"\"\"\n[[test]]\npath = \"x\"\n\"\"\"]\n[[test]]\nname = \"it\"",
            tables(vec![table(Some("it"), None)]),
        ),
        (
            "[package]\ndescription = \"\"\"a\"\"\" # '''\nedition = \"2021\"\nkeywords = ['\"\"\"', \"'''\"]\nautotests = false",
            package(Some(false), given("2021")),
        ),
        (
            "[package.metadata]\nx = [\"\"\"\na\"\"\", '''\n[[test]]\npath = \"x\"\n''']\n[[test]]\nname = \"it\"",
            tables(vec![table(Some("it"), None)]),
        ),
        (
            "[package]\nworkspace = \"../ws\"",
            workspace_key(Edition::Absent, 2, "workspace = \"../ws\""),
        ),
        (
            "[package]\nedition.workspace = true\n  workspace='../ws' # the workspace",
            workspace_key(Edition::Workspace, 3, "workspace='../ws' # the workspace"),
        ),
        (
            "[package]\nworkspace = 1\nedition = \"2021\"",
            workspace_key(given("2021"), 2, "workspace = 1"),
        ),
        (
            "[package]\n\"workspace\".x = \"\"\"\n../ws\"\"\"",
            workspace_key(Edition::Absent, 2, "\"workspace\".x = \"\"\""),
        ),
        (
            "[dependencies]\nworkspace = \"../ws\"",
            TestTargets::default(),
        ),
        ("[workspace]\nworkspace = \"../ws\"", TestTargets::default()),
        (
            "[package.metadata]\nworkspace = \"../ws\"",
            TestTargets::default(),
        ),
        (
            "[package]\nworkspaces = \"../ws\"\nworkspace-x = 1",
            TestTargets::default(),
        ),
        (
            "[package]\ndescription = '''\nworkspace = \"../ws\"\n'''",
            TestTargets::default(),
        ),
    ] {
        assert_eq!(test_targets(m.as_bytes()), Ok(want), "{m:?}");
    }
    for (m, line) in [
        ("test = [{ name = \"it\", path = \"check/it.rs\" }]", 1),
        ("\"test\" = []", 1),
        ("name = \"x\"\ntest.path = \"a.rs\"", 2),
        ("package.autotests = false", 1),
        ("package = { name = \"x\" }", 1),
        ("[package]\nautotests = \"false\"", 2),
        ("[package]\nautotests = no", 2),
        ("[package]\nautotests = false true", 2),
        ("[package]\nedition = 2021", 2),
        ("[package]\nedition.workspace = false", 2),
        ("[package]\nedition = \"\"\"2021\"\"\"", 2),
        ("[[test]]\npath = \"\"\"a.rs\"\"\"", 2),
        ("[[test]]\npath = '''a.rs'''", 2),
        ("[[test]]\npath = a.rs", 2),
        ("[[test]]\npath = \"a.rs", 2),
        ("[[test]]\npath = \"a\\\\b.rs\"", 2),
        ("[[test]]\npath = \"a\\\"b.rs\"", 2),
        ("[[test]]\npath = \"a.rs\" x", 2),
        ("[[test]]\nname.x = \"a\"", 2),
        ("[[test]]\nname = \"a\"\n\n  name = { x = 1 }", 4),
        (
            "[package]\ndescription = \"\"\"\n[[test]]\n\"\"\"\n[[test]]\npath = a.rs",
            6,
        ),
    ] {
        let text = m.lines().nth(line - 1).unwrap().trim_start().to_owned();
        assert_eq!(
            test_targets(m.as_bytes()),
            Err(UnreadError { line, text }),
            "{m:?}"
        );
    }
    assert_eq!(
        UnreadError {
            line: 3,
            text: "test = []".to_owned()
        }
        .to_string(),
        "its line 3, \"test = []\", gives a key that decides the package's test targets in a form hypercase doesn't read"
    );
}

/// A manifest written from what the scan reads of one, in the forms it
/// reads, reads back as that: [`test_targets`] round-trips each, with its
/// strings basic and literal. The workspace key is written as its line
/// gives it, on the line it gives, the third.
#[test]
fn test_test_targets_round_trip() {
    let render = |t: &TestTargets, quote: char| {
        let mut m = String::from("[package]\nname = \"x\"\n");
        if let Some(w) = &t.workspace {
            assert_eq!(w.line, 3, "the workspace key's line");
            m.push_str(&format!("{}\n", w.text));
        }
        if let Some(on) = t.autotests {
            m.push_str(&format!("autotests = {on}\n"));
        }
        match &t.edition {
            Edition::Absent => {}
            Edition::Given(e) => m.push_str(&format!("edition = {quote}{e}{quote}\n")),
            Edition::Workspace => m.push_str("edition.workspace = true\n"),
        }
        for table in &t.tables {
            m.push_str("\n[[test]]\nharness = false\n");
            for (key, v) in [("name", &table.name), ("path", &table.path)] {
                if let Some(v) = v {
                    m.push_str(&format!("{key} = {quote}{v}{quote}\n"));
                }
            }
        }
        m
    };
    for t in [
        TestTargets::default(),
        TestTargets {
            autotests: Some(false),
            edition: Edition::Given("2024".to_owned()),
            workspace: None,
            tables: vec![
                table(Some("corpus"), None),
                table(Some("it"), Some("check/it.rs")),
                table(None, Some("tests/a b.rs")),
                table(None, None),
            ],
        },
        TestTargets {
            autotests: Some(true),
            edition: Edition::Workspace,
            workspace: Some(UnreadError {
                line: 3,
                text: "workspace = \"../ws\"".to_owned(),
            }),
            tables: vec![table(Some("x"), Some(""))],
        },
        TestTargets {
            autotests: None,
            edition: Edition::Given("2015".to_owned()),
            workspace: Some(UnreadError {
                line: 3,
                text: "workspace = '../a b'".to_owned(),
            }),
            tables: vec![table(Some("[x]*?"), Some("t/[x]*?.rs"))],
        },
    ] {
        for quote in ['"', '\''] {
            let m = render(&t, quote);
            assert_eq!(test_targets(m.as_bytes()), Ok(t.clone()), "{m}");
        }
    }
}

/// The edition a workspace's manifest gives the packages that inherit it: a
/// string on a line of its `[workspace.package]` table, and none in any
/// other form. A line inside a multi-line string is neither a header nor a
/// key.
#[test]
fn test_workspace_edition() {
    for (m, want) in [
        ("", None),
        ("[workspace]\nmembers = []", None),
        ("[workspace.package]\nedition = \"2024\"", Some("2024")),
        (
            "[ workspace . package ]\nedition='2021' # all",
            Some("2021"),
        ),
        (
            "[workspace.package]\nedition = \"2021\"\n[package]\nedition = \"2015\"",
            Some("2021"),
        ),
        ("[workspace]\npackage.edition = \"2021\"", None),
        ("workspace.package.edition = \"2021\"", None),
        ("[workspace.package]\nedition.workspace = true", None),
        ("[workspace.package.x]\nedition = \"2021\"", None),
        ("[[workspace.package]]\nedition = \"2021\"", None),
        ("[package]\nedition = \"2021\"", None),
        (
            "[workspace.package]\ndescription = \"\"\"\n[workspace]\n\"\"\"\nedition = \"2024\"",
            Some("2024"),
        ),
        (
            "[workspace]\ndescription = '''\n[workspace.package]\nedition = \"2015\"\n'''",
            None,
        ),
    ] {
        assert_eq!(
            workspace_edition(m.as_bytes()),
            want.map(str::to_owned),
            "{m:?}"
        );
    }
}

/// A package's test file patterns: Rust's, where Cargo makes a target of
/// each file of the tests directory, and the file of each `[[test]]` table,
/// its path, or, with the tests directory's targets off, the files Cargo
/// finds it at by its name, cleaned and with Go's path.Match meta
/// characters escaped, sorted, each once. The tests directory's targets
/// are off where autotests is false, and where it is absent, a `[[test]]`
/// table is declared, and the edition, the package's or the workspace's,
/// is 2015, as it is with no edition key. A path that is absolute, or
/// leaves the package's directory, is refused, by the path as the manifest
/// writes it, and one that names the directory itself is left out. A
/// package with no pattern left, one that inherits an edition the
/// workspace's manifest gives in no form the scan reads, and one that
/// inherits its edition and gives its workspace's path, which may name
/// another workspace than the manifest given, by the line of its workspace
/// key, are refused where the edition counts. Each escaped path matches
/// itself alone. Go has no counterpart: a Go package's are root.TestFiles
/// alone.
#[test]
fn test_test_files() {
    let rust: Vec<&str> = TEST_FILES.rust.to_vec();
    let with = |more: &[&str]| {
        let mut v: Vec<String> = rust.iter().chain(more).map(|p| p.to_string()).collect();
        v.sort();
        v
    };
    let only = |ps: &[&str]| ps.iter().map(|p| p.to_string()).collect::<Vec<String>>();
    const ED: &str = "[package]\nedition = \"2021\"\n";
    const WS_2015: &str = "[workspace.package]\nedition = \"2015\"\n";
    const WS_2021: &str = "[workspace.package]\nedition = \"2021\"\n";
    let ed = |rest: &str| format!("{ED}{rest}");
    for (m, ws, want) in [
        (String::new(), "", with(&[])),
        (
            ed("[[test]]\npath = \"check/it.rs\""),
            "",
            with(&["check/it.rs"]),
        ),
        (
            ed("[[test]]\npath = \"./check//it.rs\""),
            "",
            with(&["check/it.rs"]),
        ),
        (
            ed("[[test]]\npath = \"tests/a.rs\""),
            "",
            with(&["tests/a.rs"]),
        ),
        (
            ed("[[test]]\npath = \"b.rs\"\n[[test]]\npath = \"a.rs\"\n[[test]]\npath = \"b.rs\""),
            "",
            with(&["a.rs", "b.rs"]),
        ),
        (
            ed("[[test]]\npath = 't/[x]*?.rs'"),
            "",
            with(&[r"t/\[x]\*\?.rs"]),
        ),
        (ed("[[test]]\npath = 'a\\b.rs'"), "", with(&[r"a\\b.rs"])),
        (ed("[[test]]\npath = \".\""), "", with(&[])),
        (ed("[[test]]\nname = \"it\""), "", with(&[])),
        (
            ed("autotests = true\n[[test]]\nname = \"it\""),
            "",
            with(&[]),
        ),
        (
            ed("autotests = false\n[[test]]\nname = \"it\""),
            "",
            only(&["tests/it.rs", "tests/it/main.rs"]),
        ),
        (
            ed("autotests = false\n[[test]]\nname = \"[x]\""),
            "",
            only(&[r"tests/\[x].rs", r"tests/\[x]/main.rs"]),
        ),
        (
            ed("autotests = false\n[[test]]\nname = \"it\"\npath = \"check/it.rs\""),
            "",
            only(&["check/it.rs"]),
        ),
        (
            ed(
                "autotests = false\n[[test]]\nname = \"it\"\n[[test]]\nname = \"o\"\npath = \"o.rs\"",
            ),
            "",
            only(&["o.rs", "tests/it.rs", "tests/it/main.rs"]),
        ),
        (
            "[[test]]\nname = \"it\"".to_owned(),
            "",
            only(&["tests/it.rs", "tests/it/main.rs"]),
        ),
        (
            "[[test]]\npath = \"check/it.rs\"".to_owned(),
            "",
            only(&["check/it.rs"]),
        ),
        (
            "[package]\nedition = \"2015\"\n[[test]]\nname = \"it\"".to_owned(),
            "",
            only(&["tests/it.rs", "tests/it/main.rs"]),
        ),
        (
            "[package]\nedition = \"2015\"\nautotests = true\n[[test]]\nname = \"it\"".to_owned(),
            "",
            with(&[]),
        ),
        ("[package]\nedition = \"2015\"".to_owned(), "", with(&[])),
        (
            "[package]\nedition.workspace = true\n[[test]]\nname = \"it\"".to_owned(),
            WS_2015,
            only(&["tests/it.rs", "tests/it/main.rs"]),
        ),
        (
            "[package]\nedition.workspace = true\n[[test]]\nname = \"it\"".to_owned(),
            WS_2021,
            with(&[]),
        ),
        (
            "[package]\nedition.workspace = true".to_owned(),
            "",
            with(&[]),
        ),
        (
            "[package]\nedition.workspace = true\nautotests = false\n[[test]]\nname = \"it\""
                .to_owned(),
            "",
            only(&["tests/it.rs", "tests/it/main.rs"]),
        ),
        (
            "[package]\nworkspace = \"../ws\"\nedition.workspace = true".to_owned(),
            WS_2015,
            with(&[]),
        ),
        (
            "[package]\nworkspace = \"../ws\"\nedition.workspace = true\nautotests = true\n[[test]]\nname = \"it\""
                .to_owned(),
            WS_2015,
            with(&[]),
        ),
        (
            "[package]\nworkspace = \"../ws\"\nedition = \"2021\"\n[[test]]\nname = \"it\"".to_owned(),
            WS_2015,
            with(&[]),
        ),
        (
            "[package]\nworkspace = \"../ws\"\n[[test]]\nname = \"it\"".to_owned(),
            WS_2021,
            only(&["tests/it.rs", "tests/it/main.rs"]),
        ),
    ] {
        assert_eq!(
            test_files(m.as_bytes(), ws.as_bytes()),
            Ok(want),
            "{m:?} in {ws:?}"
        );
    }
    for (m, path) in [
        ("[[test]]\npath = \"../shared/it.rs\"", "../shared/it.rs"),
        ("[[test]]\npath = \"a/../../it.rs\"", "a/../../it.rs"),
        ("[[test]]\npath = \"/abs/it.rs\"", "/abs/it.rs"),
        (
            "[[test]]\npath = \"a.rs\"\n[[test]]\npath = \"../b.rs\"",
            "../b.rs",
        ),
        (
            "[package]\nautotests = false\n[[test]]\nname = \"../../x\"",
            "tests/../../x.rs",
        ),
    ] {
        let want = TestFilesError::Outside(OutsideTestError {
            path: path.to_owned(),
        });
        assert_eq!(test_files(m.as_bytes(), b""), Err(want), "{m:?}");
    }
    for (m, ws, want) in [
        ("[package]\nautotests = false", "", TestFilesError::NoTarget),
        (
            "[package]\nautotests = false\n[[test]]\npath = \".\"",
            "",
            TestFilesError::NoTarget,
        ),
        (
            "[package]\nautotests = false\n[[test]]\nharness = false",
            "",
            TestFilesError::NoTarget,
        ),
        (
            "[package]\nedition.workspace = true\n[[test]]\nname = \"it\"",
            "[workspace]\npackage.edition = \"2021\"\n",
            TestFilesError::NoWorkspaceEdition,
        ),
        (
            "[package]\nworkspace = \"../ws\"\nedition.workspace = true\n[[test]]\nname = \"it\"",
            WS_2021,
            TestFilesError::Unread(UnreadError {
                line: 2,
                text: "workspace = \"../ws\"".to_owned(),
            }),
        ),
        (
            "[package]\nworkspace = \"../ws\"\nedition.workspace = true\n[[test]]\nname = \"it\"",
            WS_2015,
            TestFilesError::Unread(UnreadError {
                line: 2,
                text: "workspace = \"../ws\"".to_owned(),
            }),
        ),
        (
            "[package]\nedition = { workspace = true }\n workspace = '../ws'\n[[test]]\npath = \"check/it.rs\"",
            "",
            TestFilesError::Unread(UnreadError {
                line: 3,
                text: "workspace = '../ws'".to_owned(),
            }),
        ),
        (
            "test = [{ name = \"it\" }]",
            "",
            TestFilesError::Unread(UnreadError {
                line: 1,
                text: "test = [{ name = \"it\" }]".to_owned(),
            }),
        ),
    ] {
        assert_eq!(
            test_files(m.as_bytes(), ws.as_bytes()),
            Err(want),
            "{m:?} in {ws:?}"
        );
    }
    assert_eq!(
        TestFilesError::Outside(OutsideTestError {
            path: "../shared/it.rs".to_owned()
        })
        .to_string(),
        "a [[test]] target's path is \"../shared/it.rs\", which is no relative path inside the package's directory"
    );
    assert_eq!(
        TestFilesError::NoTarget.to_string(),
        "it turns off the test targets of the package's tests directory, and no [[test]] table gives a test target's file, so no test file pattern could match one"
    );
    assert_eq!(
        TestFilesError::NoWorkspaceEdition.to_string(),
        "the package inherits its edition from the workspace, which decides whether Cargo makes a test target of each file of the tests directory, and the workspace's manifest gives none as a string on a line of its [workspace.package] table"
    );
    for p in TEST_FILES.rust {
        assert_eq!(
            p.matches(TEST_STEM).count(),
            1,
            "{p} has TEST_STEM, the name's place, once"
        );
    }
    for name in ["t/[x]*?.rs", r"a\b.rs", "check/it.rs"] {
        let m = format!("[[test]]\npath = '{name}'");
        let ps = test_files(m.as_bytes(), b"").unwrap_or_else(|err| panic!("{m:?}: {err}"));
        let p = ps
            .iter()
            .find(|p| !rust.contains(&p.as_str()))
            .unwrap_or_else(|| panic!("{m:?} gave no pattern of its own"));
        let elems: Vec<&str> = p.split('/').collect();
        let names: Vec<&str> = name.split('/').collect();
        assert_eq!(elems.len(), names.len(), "the pattern {p} of {name}");
        for (e, n) in elems.iter().zip(&names) {
            assert!(
                jenny::fs::r#match(e, n).unwrap_or(false),
                "the pattern {p} doesn't match {name}"
            );
        }
        for other in ["t/xab.rs", "t/x.rs", "check/it2.rs", "ab.rs"] {
            if other == name {
                continue;
            }
            let on: Vec<&str> = other.split('/').collect();
            let matched = on.len() == elems.len()
                && elems
                    .iter()
                    .zip(&on)
                    .all(|(e, n)| jenny::fs::r#match(e, n).unwrap_or(false));
            assert!(!matched, "the pattern {p} of {name} matches {other} too");
        }
    }
}
