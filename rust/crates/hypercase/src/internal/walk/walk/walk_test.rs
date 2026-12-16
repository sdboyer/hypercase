// Ported from github.com/sdboyer/hypercase/internal/walk/walk_test.go (368a072).
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

use std::collections::BTreeSet;

use super::{is_file, link_reason, testdata};
use crate::internal::osfs;
use crate::internal::testutil::{TempDir, write};

/// `p` relative to `td`, with slashes, which on Unix it has already.
fn rel(td: &str, p: &str) -> String {
    osfs::rel(td, p).expect("a path under td")
}

/// testdata calls file with each file under testdata/, in lexical order,
/// past each directory below it whose manifest has a workspace table or
/// that is another corpus root, but not testdata/ itself, and returns the
/// walk's error, as for a testdata/ that doesn't exist. A directory whose
/// manifest is a package's alone is walked. Go: TestTestdata, with a
/// workspace's manifest for each go.mod.
#[test]
fn test_testdata() {
    let dir = TempDir::new();
    let td = dir.path();
    for (f, data) in [
        ("a/x.txtar", &b""[..]),
        ("a/y.txt", b""),
        ("b.txtar", b""),
        ("nested/Cargo.toml", b"[workspace]\n"),
        ("nested/z.txtar", b""),
        ("other/w.txtar", b""),
        ("other-not/v.txtar", b""),
        ("pkg/Cargo.toml", b"[package]\nname = \"pkg\"\n"),
        ("pkg/u.txtar", b""),
    ] {
        write(&dir.join(f), data);
    }
    let others = BTreeSet::from([jenny::fs::join(&[td, "other"])]);
    let mut got = Vec::new();
    let (links, err) = testdata(td, &others, &mut |p, _| got.push(rel(td, p)));
    let want = [
        "a/x.txtar",
        "a/y.txt",
        "b.txtar",
        "other-not/v.txtar",
        "pkg/Cargo.toml",
        "pkg/u.txtar",
    ];
    assert!(
        err.is_none() && links.is_empty() && got == want,
        "testdata visited {got:?}, with the links {links:?} and the error {err:?}; want {want:?}"
    );

    // A workspace's manifest directly in testdata/ makes no nested
    // workspace of testdata/ itself, which the walk reads whole.
    let mut got = Vec::new();
    let (_, err) = testdata(
        &jenny::fs::join(&[td, "nested"]),
        &BTreeSet::new(),
        &mut |p, _| got.push(jenny::fs::base(p).to_owned()),
    );
    let want = ["Cargo.toml", "z.txtar"];
    assert!(
        err.is_none() && got == want,
        "testdata of a testdata/ that holds a workspace's manifest visited {got:?}, with the error {err:?}; want {want:?}"
    );

    let mut got = Vec::new();
    let (_, err) = testdata(
        &jenny::fs::join(&[td, "missing"]),
        &BTreeSet::new(),
        &mut |p, _| got.push(p.to_owned()),
    );
    assert!(
        err.as_ref().is_some_and(|err| err.is_not_exist()) && got.is_empty(),
        "testdata of a missing directory visited {got:?}, with the error {err:?}; want none, and an error that it doesn't exist"
    );
}

/// testdata follows no symbolic link, and returns each one under
/// testdata/, whatever it names and wherever it sits: a link to a
/// directory, to a file, to another corpus root, under testdata/checks/,
/// below a corpus's directory, one that names nothing, a loop, and one in
/// place of testdata/. It calls file with none of them. Go:
/// TestTestdataLinks.
#[test]
fn test_testdata_links() {
    let dir = TempDir::new();
    for f in [
        "shared/sheet/x.txtar",
        "shared/other/w.txtar",
        "td/a/z.txtar",
        "td/b.txtar",
        "td/checks/found.txt",
    ] {
        write(&dir.join(f), b"");
    }
    let td = dir.join("td");
    for (link, target) in [
        ("td/sheet", "../shared/sheet"),
        ("td/c.txtar", "b.txtar"),
        ("td/other", "../shared/other"),
        ("td/checks/linked.txt", "found.txt"),
        ("td/a/old", "../../shared/sheet"),
        ("td/dangling", "../shared/missing"),
        ("td/loop", "loop"),
        ("linked", "td"),
    ] {
        std::os::unix::fs::symlink(target, dir.join(link)).expect("make a symbolic link");
    }
    let others = BTreeSet::from([jenny::fs::join(&[&td, "other"])]);
    let mut got = Vec::new();
    let (links, err) = testdata(&td, &others, &mut |p, _| got.push(rel(&td, p)));
    let rels: Vec<String> = links.iter().map(|l| rel(&td, l)).collect();
    let want = ["a/z.txtar", "b.txtar", "checks/found.txt"];
    let want_links = [
        "a/old",
        "c.txtar",
        "checks/linked.txt",
        "dangling",
        "loop",
        "other",
        "sheet",
    ];
    assert!(
        err.is_none() && got == want && rels == want_links,
        "testdata visited {got:?}, with the links {rels:?} and the error {err:?}; want {want:?}, with the links {want_links:?}"
    );

    let mut got = Vec::new();
    let linked = dir.join("linked");
    let (links, err) = testdata(&linked, &BTreeSet::new(), &mut |p, _| {
        got.push(p.to_owned())
    });
    assert!(
        err.is_none() && got.is_empty() && links == [linked.clone()],
        "testdata of a link in place of testdata/ visited {got:?}, with the links {links:?} and the error {err:?}; want none, with the link alone"
    );
}

/// A link in place of testdata/ is worded on its own, one link under it as
/// one, and more as a list, which the fix's word, "each", matches. Go:
/// TestLinkReason.
#[test]
fn test_link_reason() {
    // Go's filepath.ToSlash, the identity on Unix.
    let name = |p: &str| p.to_owned();
    for (links, reason, it) in [
        (
            &["td"][..],
            "td is a symbolic link, and a corpus root's testdata/ is a directory that holds none",
            "it",
        ),
        (
            &["td/sheet"],
            "testdata/ holds no symbolic links: td/sheet is one",
            "it",
        ),
        (
            &["td/a", "td/b"],
            "testdata/ holds no symbolic links: td/a and td/b are links",
            "each",
        ),
        (
            &["td/a", "td/b", "td/c"],
            "testdata/ holds no symbolic links: td/a, td/b and td/c are links",
            "each",
        ),
    ] {
        let links: Vec<String> = links.iter().map(|l| (*l).to_owned()).collect();
        assert_eq!(
            link_reason("td", &links, &name),
            (reason.to_owned(), it),
            "link_reason(td, {links:?})"
        );
    }
}

/// A regular file is one, and a directory and a missing path aren't. Go:
/// TestIsFile.
#[test]
fn test_is_file() {
    let dir = TempDir::new();
    let f = dir.join("Cargo.toml");
    write(&f, b"");
    for (p, want) in [
        (f.clone(), true),
        (dir.path().to_owned(), false),
        (dir.join("missing"), false),
    ] {
        assert_eq!(is_file(&p), want, "is_file({p})");
    }
}
