// Ported from github.com/sdboyer/hypercase/internal/dirs/dirs.go (368a072).
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

use std::collections::{BTreeMap, BTreeSet};

use crate::internal::bytepath;

#[cfg(test)]
mod dirs_test;

/// Each directory the slash paths of `files` imply, with the names of its
/// entries, sorted. The root, `.`, is always a directory. Go: Index, over
/// an `iter.Seq[string]`.
pub fn index(files: impl IntoIterator<Item = String>) -> BTreeMap<String, Vec<String>> {
    // Go's sets are map[string]bool, sorted when the index is made; a
    // BTreeSet sorts as slices.Sorted does, by byte order.
    let mut kids: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    kids.insert(".".to_string(), BTreeSet::new());
    for name in files {
        let mut child = name;
        while child != "." {
            let dir = jenny::fs::dir(&child);
            let known = kids.contains_key(&dir);
            kids.entry(dir.clone())
                .or_default()
                .insert(jenny::fs::base(&child).to_owned());
            if known {
                break;
            }
            child = dir;
        }
    }
    kids.into_iter()
        .map(|(dir, set)| (dir, set.into_iter().collect()))
        .collect()
}

/// [`index`] of paths held as bytes, as Go's strings hold them: a name
/// that isn't UTF-8 keeps its bytes, and the entries sort by byte, as Go's
/// do. A revision's tree holds the names git records, which need not be
/// UTF-8. Go: Index.
pub fn index_bytes(files: impl IntoIterator<Item = Vec<u8>>) -> BTreeMap<Vec<u8>, Vec<Vec<u8>>> {
    let mut kids: BTreeMap<Vec<u8>, BTreeSet<Vec<u8>>> = BTreeMap::new();
    kids.insert(b".".to_vec(), BTreeSet::new());
    for name in files {
        let mut child = name;
        while child != b"." {
            let dir = bytepath::dir(&child);
            let known = kids.contains_key(&dir);
            kids.entry(dir.clone())
                .or_default()
                .insert(bytepath::base(&child).to_vec());
            if known {
                break;
            }
            child = dir;
        }
    }
    kids.into_iter()
        .map(|(dir, set)| (dir, set.into_iter().collect()))
        .collect()
}
