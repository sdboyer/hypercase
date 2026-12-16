// Ported from github.com/sdboyer/hypercase/archive/tree_test.go (368a072).
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

use super::{TreeError, tree_sections};
use crate::archive::{Archive, Section, holds_name};
use crate::internal::txtar;

/// A tree of the files, by path and data. Go: fstest.MapFS, whose
/// directories are those its paths imply, as txtar's file system's are.
fn tree(files: &[(&str, &[u8])]) -> txtar::TxtarFs {
    txtar::fs(&txtar::Archive {
        comment: Vec::new(),
        files: files
            .iter()
            .map(|(name, data)| txtar::File {
                name: (*name).to_owned(),
                data: data.to_vec(),
            })
            .collect(),
    })
    .expect("a tree of valid paths")
}

/// The walk names each file's section by its path under the prefix, sorted
/// by name, and an empty prefix leaves the paths alone. A tree with no
/// files gives no sections. Go: TestTreeSections.
#[test]
fn test_tree_sections() {
    let t = tree(&[("b", b"2\n"), ("a/x", b"1\n"), ("a-z", b"")]);
    for (prefix, want) in [
        ("in/sheet/", ["in/sheet/a-z", "in/sheet/a/x", "in/sheet/b"]),
        ("", ["a-z", "a/x", "b"]),
    ] {
        let ss = tree_sections(prefix, &t).expect("the tree's sections");
        let got: Vec<&str> = ss.iter().map(|s| s.name.as_str()).collect();
        assert_eq!(got, want, "under {prefix:?}, the walk's sections");
    }
    let ss = tree_sections("in/sheet/", &tree(&[])).expect("no sections");
    assert!(ss.is_empty(), "an empty tree gave {ss:?}");
}

/// Over every name of up to five chars from an alphabet of a letter, a
/// slash, a dash and white space, holds_name admits exactly the names that
/// a one-section archive reads back. Go: TestHoldsNameIsTheReadBack.
#[test]
fn test_holds_name_is_the_read_back() {
    const ALPHABET: [char; 9] = ['a', '/', '-', ' ', '\t', '\n', '\r', '\u{a0}', '\u{2028}'];
    fn walk(name: &str, n: usize) {
        let a = Archive {
            sections: vec![Section {
                name: name.to_owned(),
                data: Vec::new(),
            }],
            ..Archive::default()
        };
        let rerr = a.read_back().err();
        let err = holds_name(name).err();
        assert_eq!(
            err.is_none(),
            rerr.is_none(),
            "holds_name({name:?}) = {err:?}, and the read-back says {rerr:?}"
        );
        if n > 0 {
            for r in ALPHABET {
                walk(&format!("{name}{r}"), n - 1);
            }
        }
    }
    walk("", 5);
}

/// A prefix that isn't a slash path ending in a slash is refused, and a
/// file an archive can't hold is a TreeError naming its path in the tree.
/// Go: TestTreeSectionsRefuses.
#[test]
fn test_tree_sections_refuses() {
    let t = tree(&[("a", b"1\n")]);
    for prefix in ["in/sheet", "/in/", "in//", "./"] {
        assert!(
            tree_sections(prefix, &t).is_err(),
            "the prefix {prefix:?} was accepted"
        );
    }
    let err = tree_sections("in/sheet/", &tree(&[("x/a", b"1")])).expect_err("a refusal");
    let te = err.find::<TreeError>();
    assert!(
        te.is_some_and(|te| te.path == "x/a"),
        "the walk returned {err}, not a TreeError naming x/a"
    );
}
