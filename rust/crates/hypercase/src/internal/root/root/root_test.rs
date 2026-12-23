// Ported from github.com/sdboyer/hypercase/internal/root/root_test.go (14b8f25f).
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

use jenny::fs::MapFs;
use serde::{Deserialize, Serialize};

use super::{
    CorpusRoot, NestedError, OutsideTestError, Pkg, SkippedError, UnwalkedError, archive_file,
    archive_name, cut_testdata, find, find_workspace, has_workspace_table, ignored, is_testdata,
    is_workspace_dir, lock_in, package_of, packages, parse_corpus_root, parse_pkg, rel, test_files,
    test_paths, testdata_in, walked, workspace,
};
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
    let ab = dir.join("a/b");
    let (top, ab) = (
        is_workspace_dir(dir.path()).expect("the workspace root's manifest read"),
        is_workspace_dir(&ab).expect("no manifest to read"),
    );
    assert!(
        top && !ab,
        "is_workspace_dir: got {top} for the workspace root and {ab} for a directory whose Cargo.toml is a directory; want true and false"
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

/// A manifest that exists and can't be read is an error for each reader
/// that asks whether its directory is a workspace's root, not a directory
/// that is none: package_of and within fail with it, where taking it for no
/// workspace would make a package of a nested workspace's directory and
/// find the corpus root in the outer workspace. The readers' walk,
/// packages, asks no such thing, so it goes past the manifest. Go has no
/// such error, as IsModule reads no go.mod.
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
    let want = "open a/n/Cargo.toml: permission denied";
    let (pkgs, err) = packages(&fsys);
    assert_eq!(
        (
            pkgs.iter().map(|p| p.dir().to_owned()).collect::<Vec<_>>(),
            err.map(|e| e.to_string())
        ),
        (
            vec![
                ".".to_owned(),
                "a".to_owned(),
                "a/n".to_owned(),
                "a/n/d".to_owned()
            ],
            None
        ),
        "packages"
    );
    assert_eq!(
        package_of(&fsys, "a/n/d").map_err(|e| e.to_string()),
        Err(want.to_owned()),
        "package_of"
    );
    let root = parse_corpus_root("a/n/d").expect("a corpus root");
    assert_eq!(
        root.within(&fsys).map_err(|e| e.to_string()),
        Err(want.to_owned()),
        "within"
    );
}

/// The walk of every reader of registries goes into every directory but
/// those named testdata, or whose names start with ., and below them,
/// whether or not they have manifests: below target, a nested workspace and
/// a directory whose name starts with _ too, since it knows no toolchain.
/// walked accepts each of them, and refuses each directory packages leaves
/// out, saying which directory the walk skips, and why. Go: TestPackages,
/// whose directories named vendor are named target here.
#[test]
fn test_packages() {
    let fsys = map_fs(&[
        ("Cargo.toml", WORKSPACE),
        ("a/b/x.rs", ""),
        ("a/empty/.keep", ""),
        ("testdata/c/x.rs", ""),
        ("target/v/x.rs", ""),
        (".hidden/x.rs", ""),
        ("_skip/x.rs", ""),
        ("a/target/x.rs", ""),
        ("a/.x/p/x.rs", ""),
        ("nested/Cargo.toml", WORKSPACE),
        ("nested/p/x.rs", ""),
        ("member/Cargo.toml", PACKAGE),
    ]);
    let (got, err) = packages(&fsys);
    if let Some(err) = err {
        panic!("{err}");
    }
    let dirs: Vec<&str> = got.iter().map(|p| p.dir()).collect();
    let want = [
        ".", "_skip", "a", "a/b", "a/empty", "a/target", "member", "nested", "nested/p", "target",
        "target/v",
    ];
    assert_eq!(dirs, want, "packages");
    for d in want {
        match walked(d) {
            Ok(p) if p.dir() == d => {}
            got => panic!(
                "walked({d}) = {:?}; want it accepted",
                got.map_err(|e| e.to_string())
            ),
        }
    }
    let named = "it skips each directory named testdata";
    let dot = "it skips each directory whose name starts with .";
    for (dir, skip, why) in [
        ("testdata", "testdata", named),
        ("testdata/c", "testdata", named),
        (".hidden", ".hidden", dot),
        ("a/.x/p", "a/.x", dot),
    ] {
        let err = walked(dir).expect_err("a refusal");
        let ue = err.find::<UnwalkedError>();
        assert!(
            ue.is_some_and(|ue| ue.dir == dir && ue.skip == skip && ue.why == why),
            "walked({dir}) = {err}; want it refused, as the walk skips {skip}: {why}"
        );
    }
    for bad in ["", "/a", "a/", "../a"] {
        assert!(
            walked(bad).is_err(),
            "walked({bad:?}) accepted no slash path"
        );
    }
}

/// The refusal names the directory the walk skips, and the package's, when
/// it is below that one. Go: TestUnwalkedError.
#[test]
fn test_unwalked_error() {
    for (e, want) in [
        (
            UnwalkedError {
                dir: ".x".to_owned(),
                skip: ".x".to_owned(),
                why: "it skips each directory whose name starts with .".to_owned(),
            },
            "hypercase reads no registry in .x: it skips each directory whose name starts with .",
        ),
        (
            UnwalkedError {
                dir: "testdata/p".to_owned(),
                skip: "testdata".to_owned(),
                why: "it skips each directory named testdata".to_owned(),
            },
            "hypercase reads no registry in testdata, or in testdata/p below it: it skips each directory named testdata",
        ),
    ] {
        assert_eq!(e.to_string(), want);
        assert_eq!(e.testdata(), format!("{}/testdata", e.dir), "testdata");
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

/// A struct with a package directory, as a registry has one, its harness.
#[derive(Debug, Deserialize, Serialize)]
struct WithPkg {
    pkg: Pkg,
}

/// A package directory is a slash path from the workspace root that
/// [`valid_path`](jenny::fs::valid_path) accepts, and nothing else is,
/// whether parsed or decoded. It encodes as its path, and reads back as
/// itself. Null decodes as none, as Go's decoding leaves a Pkg it reads
/// null into. Go: TestParsePkg.
#[test]
fn test_parse_pkg() {
    for s in [".", "a", "a/b", "_x/.y/testdata"] {
        let p = parse_pkg(s).unwrap_or_else(|err| panic!("parse_pkg({s:?}): {err}"));
        assert_eq!(p.dir(), s, "parse_pkg({s:?})");
        let data = serde_json::to_string(&WithPkg { pkg: p.clone() })
            .unwrap_or_else(|err| panic!("{err}"));
        assert_eq!(data, format!(r#"{{"pkg":"{s}"}}"#), "encoding {s:?}");
        let back: WithPkg =
            serde_json::from_str(&data).unwrap_or_else(|err| panic!("decoding {s:?}: {err}"));
        assert_eq!(back.pkg, p, "the package {s} read back");
    }
    for s in ["", "./a", "a/", "/a", "../a", "a//b"] {
        let want =
            format!("{s:?} is no slash path from the workspace root, such as internal/registry");
        match parse_pkg(s) {
            Err(err) if err.to_string() == want => {}
            got => panic!(
                "parse_pkg({s:?}) = {:?}; want it refused: {want}",
                got.map_err(|e| e.to_string())
            ),
        }
        // serde_json adds where in the JSON it failed, where Go's
        // encoding/json gives the error alone.
        match serde_json::from_str::<WithPkg>(&format!(r#"{{"pkg": "{s}"}}"#)) {
            Err(err) if err.to_string().starts_with(&want) => {}
            got => panic!("decoding {s:?} = {got:?}; want it refused: {want}"),
        }
    }
    let d: WithPkg = serde_json::from_str(r#"{"pkg": null}"#).unwrap_or_else(|err| panic!("{err}"));
    assert_eq!(d.pkg, Pkg::default(), "decoding null");
}

/// A package's testdata/ and findings directory, from the workspace root.
/// Go: TestPkgPaths.
#[test]
fn test_pkg_paths() {
    let fsys = map_fs(&[("Cargo.toml", WORKSPACE)]);
    for (dir, testdata, findings) in [
        (".", "testdata", "testdata/checks"),
        ("a/b", "a/b/testdata", "a/b/testdata/checks"),
    ] {
        let p = package_of(&fsys, dir).unwrap_or_else(|err| panic!("{err}"));
        assert_eq!(
            (p.testdata(), p.findings()),
            (testdata.to_owned(), findings.to_owned()),
            "the package {dir}"
        );
    }
}

/// A struct with a corpus root, as a registry has one.
#[derive(Debug, Deserialize, Serialize)]
struct WithRoot {
    root: CorpusRoot,
}

/// A corpus root is a slash path relative to the workspace root that
/// [`valid_path`](jenny::fs::valid_path) accepts, and nothing else is,
/// whether parsed or decoded. It gives back the path it was parsed from, and
/// encodes as it. Null decodes as none, as Go's decoding leaves a
/// CorpusRoot it reads null into. Go: TestParseCorpusRoot.
#[test]
fn test_parse_corpus_root() {
    for s in [".", "sheets", "walkthrough/step05", "_x/.y/testdata"] {
        let c =
            parse_corpus_root(s).unwrap_or_else(|err| panic!("parse_corpus_root({s:?}): {err}"));
        assert_eq!(
            (c.as_str(), c.to_string().as_str()),
            (s, s),
            "parse_corpus_root({s:?})"
        );
        let d: WithRoot = serde_json::from_str(&format!(r#"{{"root": "{s}"}}"#))
            .unwrap_or_else(|err| panic!("decoding {s:?}: {err}"));
        assert_eq!(d.root, c, "decoding {s:?}");
        let data = serde_json::to_string(&c).unwrap_or_else(|err| panic!("{err}"));
        assert_eq!(data, format!("\"{s}\""), "encoding {s:?}");
    }
    for s in [
        "",
        "sheets/",
        "./sheets",
        "/sheets",
        "../sheets",
        "a//b",
        "a/./b",
    ] {
        let want = format!(
            "the corpus root {s:?} isn't a slash path relative to the workspace root, such as walkthrough/step05"
        );
        match parse_corpus_root(s) {
            Err(err) if err.to_string() == want => {}
            got => panic!(
                "parse_corpus_root({s:?}) = {:?}; want it refused: {want}",
                got.map_err(|e| e.to_string())
            ),
        }
        let got = serde_json::from_str::<WithRoot>(&format!(r#"{{"root": "{s}"}}"#));
        assert!(got.is_err(), "decoding {s:?} = {got:?}; want it refused");
    }
    let d: WithRoot =
        serde_json::from_str(r#"{"root": null}"#).unwrap_or_else(|err| panic!("{err}"));
    assert_eq!(d.root, CorpusRoot::default(), "decoding null");
    assert_eq!(CorpusRoot::workspace_root().as_str(), ".", "workspace_root");
    assert!(
        CorpusRoot::default() != CorpusRoot::workspace_root(),
        "the default CorpusRoot is the workspace root, and should be none"
    );
}

/// A corpus root's testdata/, lock, corpus directories and archives, from
/// the workspace root, and its lock and testdata/ on disk. Go:
/// TestCorpusRootPaths.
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

/// A corpus root lies in the workspace it is relative to, unless it lies
/// inside a nested one, which the refusal names. A package's manifest is no
/// nested workspace. find refuses it so on disk, after finding the
/// package's workspace. Go: TestIn.
#[test]
fn test_within() {
    let fsys = map_fs(&[
        ("Cargo.toml", WORKSPACE),
        ("sheets/x.txt", ""),
        ("sub/Cargo.toml", WORKSPACE),
        ("sub/c/testdata/x", ""),
        ("dirmod/Cargo.toml/x", ""),
        ("dirmod/c/testdata", ""),
        ("member/Cargo.toml", PACKAGE),
        ("member/c/testdata/x", ""),
    ]);
    for s in [".", "sheets", "missing/below", "dirmod/c", "member/c"] {
        let c = parse_corpus_root(s).unwrap_or_else(|err| panic!("{err}"));
        if let Err(err) = c.within(&fsys) {
            panic!("the corpus root {s}: {err}; want it in the workspace");
        }
    }
    for (root, nested) in [("sub", "sub"), ("sub/c", "sub"), ("sub/c/missing", "sub")] {
        let c = parse_corpus_root(root).unwrap_or_else(|err| panic!("{err}"));
        let err = c.within(&fsys).expect_err("a refusal");
        assert!(
            err.find::<NestedError>()
                .is_some_and(|ne| ne.root == c && ne.nested == nested),
            "the corpus root {root}: {err}; want it refused, inside the workspace at {nested}"
        );
    }
    let c = parse_corpus_root("sub/c").unwrap_or_else(|err| panic!("{err}"));
    assert_eq!(
        c.within(&fsys).expect_err("a refusal").to_string(),
        "the corpus root sub/c lies inside the workspace at sub, nested in the workspace the corpus root is relative to",
        "the refusal"
    );

    let dir = TempDir::new();
    for p in ["Cargo.toml", "sub/Cargo.toml"] {
        write(&dir.join(p), WORKSPACE.as_bytes());
    }
    write(&dir.join("a/x.txt"), b"");
    let a = dir.join("a");
    let got = find(&a, &c);
    assert!(
        got.as_ref()
            .is_err_and(|err| err.find::<NestedError>().is_some()),
        "find with a corpus root in a nested workspace = {:?}; want it refused",
        got.map_err(|e| e.to_string())
    );
    let ok = parse_corpus_root("a").unwrap_or_else(|err| panic!("{err}"));
    let got = find(&a, &ok).unwrap_or_else(|err| panic!("{err}"));
    assert_eq!(eval(&got), eval(dir.path()), "find");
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
/// don't.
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
    ] {
        assert!(
            !has_workspace_table(m.as_bytes()),
            "{m:?} has no workspace table"
        );
    }
}

/// The paths that manifests' lines give their test targets, and those they
/// don't give.
#[test]
fn test_test_paths() {
    for (m, want) in [
        ("", vec![]),
        ("[package]\nname = \"x\"", vec![]),
        ("[[test]]\nname = \"it\"", vec![]),
        ("[[test]]\npath = \"check/it.rs\"", vec!["check/it.rs"]),
        ("[[test]]\npath = 'check/it.rs'", vec!["check/it.rs"]),
        ("[[test]]\npath=\"a.rs\" # a comment", vec!["a.rs"]),
        ("  [[ test ]]\n\tpath = \"a.rs\"", vec!["a.rs"]),
        ("[[\"test\"]]\npath = \"a.rs\"", vec!["a.rs"]),
        (
            "[[test]]\npath = \"../shared/it.rs\"",
            vec!["../shared/it.rs"],
        ),
        (
            "[[test]]\npath = \"a.rs\"\n\n[[test]]\nname = \"b\"\npath = \"b.rs\"",
            vec!["a.rs", "b.rs"],
        ),
        (
            "[[test]]\nname = \"a\"\n[dependencies]\npath = \"a.rs\"",
            vec![],
        ),
        ("[[bench]]\npath = \"a.rs\"", vec![]),
        ("[[example]]\npath = \"a.rs\"", vec![]),
        ("[test]\npath = \"a.rs\"", vec![]),
        ("[[test.x]]\npath = \"a.rs\"", vec![]),
        ("[[tests]]\npath = \"a.rs\"", vec![]),
        ("path = \"a.rs\"", vec![]),
        ("[[test]]\n# path = \"a.rs\"", vec![]),
        ("[[test]]\npaths = \"a.rs\"", vec![]),
        ("[[test]]\npath = a.rs", vec![]),
        ("[[test]]\npath = \"a.rs", vec![]),
    ] {
        assert_eq!(test_paths(m.as_bytes()), want, "{m:?}");
    }
}

/// A package's test file patterns: Rust's, and the path of each
/// `[[test]]` table, cleaned and with Go's path.Match meta characters
/// escaped, sorted, each once. A path that is absolute, or leaves the
/// package's directory, is refused, by the path as the manifest writes it,
/// and one that names the directory itself is left out. Each escaped path
/// matches itself alone. Go has no counterpart: a Go package's are
/// root.TestFiles alone.
#[test]
fn test_test_files() {
    let rust: Vec<&str> = TEST_FILES.rust.to_vec();
    let with = |more: &[&str]| {
        let mut v: Vec<String> = rust.iter().chain(more).map(|p| p.to_string()).collect();
        v.sort();
        v
    };
    for (m, want) in [
        ("", with(&[])),
        ("[[test]]\npath = \"check/it.rs\"", with(&["check/it.rs"])),
        (
            "[[test]]\npath = \"./check//it.rs\"",
            with(&["check/it.rs"]),
        ),
        ("[[test]]\npath = \"tests/a.rs\"", with(&["tests/a.rs"])),
        (
            "[[test]]\npath = \"b.rs\"\n[[test]]\npath = \"a.rs\"\n[[test]]\npath = \"b.rs\"",
            with(&["a.rs", "b.rs"]),
        ),
        ("[[test]]\npath = \"t/[x]*?.rs\"", with(&[r"t/\[x]\*\?.rs"])),
        ("[[test]]\npath = 'a\\b.rs'", with(&[r"a\\b.rs"])),
        ("[[test]]\npath = \".\"", with(&[])),
    ] {
        assert_eq!(test_files(m.as_bytes()), Ok(want), "{m:?}");
    }
    for (m, path) in [
        ("[[test]]\npath = \"../shared/it.rs\"", "../shared/it.rs"),
        ("[[test]]\npath = \"a/../../it.rs\"", "a/../../it.rs"),
        ("[[test]]\npath = \"/abs/it.rs\"", "/abs/it.rs"),
        (
            "[[test]]\npath = \"a.rs\"\n[[test]]\npath = \"../b.rs\"",
            "../b.rs",
        ),
    ] {
        let want = OutsideTestError {
            path: path.to_owned(),
        };
        assert_eq!(test_files(m.as_bytes()), Err(want), "{m:?}");
    }
    assert_eq!(
        OutsideTestError {
            path: "../shared/it.rs".to_owned()
        }
        .to_string(),
        "a [[test]] target's path is \"../shared/it.rs\", which is no relative path inside the package's directory"
    );
    for name in ["t/[x]*?.rs", r"a\b.rs", "check/it.rs"] {
        let m = format!("[[test]]\npath = '{name}'");
        let ps = test_files(m.as_bytes()).unwrap_or_else(|err| panic!("{m:?}: {err}"));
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
