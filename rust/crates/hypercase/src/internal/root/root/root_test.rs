// Ported from github.com/sdboyer/hypercase/internal/root/root_test.go (368a072).
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

use super::{has_workspace_table, rel, workspace};
use crate::internal::testutil::{TempDir, eval, mkdir_all, write};

const WORKSPACE: &[u8] = b"[workspace]\nmembers = []\n";
const PACKAGE: &[u8] = b"[package]\nname = \"x\"\n";

/// The workspace root is the nearest directory, from the one given upward,
/// whose manifest has a workspace table, and a nested workspace's is its
/// own. Go: TestModule, with a workspace's manifest for each go.mod.
#[test]
fn test_workspace() {
    let dir = TempDir::new();
    let deep = dir.join("a/b/c");
    let nested = dir.join("a/nested/d");
    for d in [&deep, &nested] {
        mkdir_all(d);
    }
    for m in [dir.path(), &dir.join("a/nested")] {
        write(&jenny::fs::join(&[m, "Cargo.toml"]), WORKSPACE);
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

/// A package's manifest under a workspace's is passed over for the
/// workspace's, and with no workspace's above it, the nearest manifest is
/// the root. Go has no counterpart: every go.mod is a module's root.
#[test]
fn test_workspace_packages() {
    let dir = TempDir::new();
    let deep = dir.join("ws/pkg/src");
    mkdir_all(&deep);
    write(&dir.join("ws/Cargo.toml"), WORKSPACE);
    write(&dir.join("ws/pkg/Cargo.toml"), PACKAGE);
    let got = workspace(&deep).expect("a workspace root");
    assert_eq!(eval(&got), eval(&dir.join("ws")), "workspace({deep})");

    let lone = TempDir::new();
    let deep = lone.join("outer/inner/src");
    mkdir_all(&deep);
    write(&lone.join("outer/Cargo.toml"), PACKAGE);
    write(&lone.join("outer/inner/Cargo.toml"), PACKAGE);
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
