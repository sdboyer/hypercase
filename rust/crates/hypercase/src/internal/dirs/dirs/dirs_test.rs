// Ported from github.com/sdboyer/hypercase/internal/dirs/dirs_test.go (368a072).
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

use std::collections::BTreeMap;

use super::{index, index_bytes};

fn strs(v: &[&str]) -> Vec<String> {
    v.iter().map(|s| s.to_string()).collect()
}

/// TestIndex: every directory the paths imply is indexed, with its entries
/// sorted, whatever order the paths come in, and the root always is.
#[test]
fn test_index() {
    let want: BTreeMap<String, Vec<String>> = [
        (".", strs(&["a", "b.txt", "do"])),
        ("a", strs(&["b", "c.txt"])),
        ("a/b", strs(&["d.txt", "e.txt"])),
        ("do", strs(&["out"])),
        ("do/out", strs(&["x.txt"])),
    ]
    .into_iter()
    .map(|(k, v)| (k.to_string(), v))
    .collect();
    let mut paths = strs(&["do/out/x.txt", "a/b/e.txt", "b.txt", "a/c.txt", "a/b/d.txt"]);
    for _ in 0..2 {
        let got = index(paths.clone());
        assert_eq!(got, want, "Index({paths:?}) = {got:?}, want {want:?}");
        paths.reverse();
    }
    // Go wants the root's entries nil; an empty Vec is the same value here.
    let got = index(Vec::<String>::new());
    let root: BTreeMap<String, Vec<String>> = [(".".to_string(), Vec::new())].into_iter().collect();
    assert_eq!(
        got, root,
        "Index of no paths = {got:?}, want the root alone"
    );
}

/// TestIndex's cases for index_bytes, which indexes the same directories,
/// and keeps a name that isn't UTF-8 as its bytes, sorted by byte.
#[test]
fn test_index_bytes() {
    let bytes = |m: BTreeMap<String, Vec<String>>| -> BTreeMap<Vec<u8>, Vec<Vec<u8>>> {
        m.into_iter()
            .map(|(k, v)| {
                (
                    k.into_bytes(),
                    v.into_iter().map(String::into_bytes).collect(),
                )
            })
            .collect()
    };
    let paths = strs(&["do/out/x.txt", "a/b/e.txt", "b.txt", "a/c.txt", "a/b/d.txt"]);
    let got = index_bytes(paths.iter().map(|p| p.clone().into_bytes()));
    assert_eq!(got, bytes(index(paths)));

    let got = index_bytes([
        b"d\xff/x".to_vec(),
        b"d\xff/\xfe".to_vec(),
        b"\xc3".to_vec(),
    ]);
    let want: BTreeMap<Vec<u8>, Vec<Vec<u8>>> = [
        (&b"."[..], vec![b"d\xff".to_vec(), b"\xc3".to_vec()]),
        (&b"d\xff"[..], vec![b"x".to_vec(), b"\xfe".to_vec()]),
    ]
    .into_iter()
    .map(|(k, v)| (k.to_vec(), v))
    .collect();
    assert_eq!(got, want);
}
