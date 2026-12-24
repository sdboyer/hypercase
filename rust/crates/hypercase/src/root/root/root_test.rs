// Ported from github.com/sdboyer/hypercase/root/root_test.go (368a072).
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

use super::find;
use crate::internal::testutil::{TempDir, eval, mkdir_all, write};

/// The corpus root is the workspace root found from the directory, with the
/// package's corpus root, relative to it, from there: find returns both,
/// and the path as passed. A corpus root may lie outside the workspace, as
/// `..` does. A path that isn't a clean slash path relative to the
/// workspace root is refused, and so is a directory in no workspace. Go:
/// TestFind, with a workspace's manifest for the go.mod.
#[test]
fn test_find() {
    let dir = TempDir::new();
    let deep = dir.join("a/b");
    mkdir_all(&deep);
    write(&dir.join("Cargo.toml"), b"[workspace]\n");
    for (rel, want) in [
        (".", dir.path().to_owned()),
        ("corp", dir.join("corp")),
        ("a/corp", dir.join("a/corp")),
        ("..", jenny::fs::dir(dir.path())),
        (
            "../corp",
            jenny::fs::join(&[&jenny::fs::dir(dir.path()), "corp"]),
        ),
    ] {
        let c = find(&deep, rel).expect("a corpus root");
        let got = c.dir();
        assert!(
            eval(&jenny::fs::dir(&got)) == eval(&jenny::fs::dir(&want))
                && jenny::fs::base(&got) == jenny::fs::base(&want),
            "find({deep}, {rel:?}).dir() = {got}, want {want}"
        );
        assert_eq!(
            eval(c.workspace()),
            eval(dir.path()),
            "find({deep}, {rel:?}).workspace()"
        );
        assert_eq!(c.rel(), rel, "find({deep}, {rel:?}).rel()");
    }
    for rel in ["/corp", "corp/", "./corp", "a/../corp", "corp/..", ""] {
        let err = find(&deep, rel).expect_err("a refusal");
        assert_eq!(
            err.to_string(),
            format!(
                "the corpus root {rel:?} isn't a clean slash path relative to the workspace root, such as walkthrough/step05 or .."
            ),
            "find accepted the corpus root {rel:?}"
        );
    }
    let lone = TempDir::new();
    assert!(
        find(lone.path(), ".").is_err(),
        "find found a corpus root outside any workspace"
    );
}
