// Ported from github.com/sdboyer/hypercase/harnessfs_test.go.
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use jenny::fs::{DirEntry, FileInfo, Fs, MapFs};

use super::HarnessFs;
use crate::internal::subtree;
use crate::toolchain::LANG;

/// A tree that counts each read of each name, by the read's kind and the
/// name, and whose files a test replaces. Go: countingFS.
#[derive(Clone, Default)]
struct CountingFs {
    fsys: Arc<Mutex<MapFs>>,
    counts: Arc<Mutex<HashMap<String, usize>>>,
}

impl CountingFs {
    fn count(&self, read: String) {
        *self.counts.lock().unwrap().entry(read).or_default() += 1;
    }

    fn count_of(&self, read: &str) -> usize {
        self.counts.lock().unwrap().get(read).copied().unwrap_or(0)
    }
}

impl Fs for CountingFs {
    fn read_file(&self, path: &str) -> Result<Vec<u8>, jenny::Error> {
        self.count(format!("readfile {path}"));
        self.fsys.lock().unwrap().read_file(path)
    }

    fn read_dir(&self, path: &str) -> Result<Vec<DirEntry>, jenny::Error> {
        self.count(format!("readdir {path}"));
        self.fsys.lock().unwrap().read_dir(path)
    }

    fn stat(&self, path: &str) -> Result<FileInfo, jenny::Error> {
        self.count(format!("stat {path}"));
        self.fsys.lock().unwrap().stat(path)
    }

    fn lstat(&self, path: &str) -> Result<FileInfo, jenny::Error> {
        self.count(format!("lstat {path}"));
        self.fsys.lock().unwrap().lstat(path)
    }

    fn read_link(&self, path: &str) -> Result<String, jenny::Error> {
        self.count(format!("readlink {path}"));
        self.fsys.lock().unwrap().read_link(path)
    }
}

/// A packed file with the one member out/parse/outcome, whose bytes are
/// `data`. Go: packedOutcome.
fn packed_outcome(data: &str) -> Vec<u8> {
    let m = [("out/parse/outcome".to_owned(), data.as_bytes().to_vec())].into();
    subtree::pack(&m).unwrap_or_else(|err| panic!("{err}"))
}

/// The tree of two harness directories, h and h2, each with the packed
/// file of the archive prices.
fn tree(h: &str, h2: &str) -> MapFs {
    [
        ("h/sheet/prices.hypercase", h),
        ("h2/sheet/prices.hypercase", h2),
    ]
    .into_iter()
    .map(|(name, data)| (name.to_owned(), packed_outcome(data)))
    .collect()
}

/// What a run's reads of harness directories rest on: a [`HarnessFs`]
/// reads each archive's packed file in the run's own harness directory
/// once, and a packed file that isn't there once too, gives each reader its
/// own list of the members it read, and reads again what forget forgot. It
/// reads each archive's packed file in another package's harness directory,
/// here h2, whose name starts with the same letters, each time, so a read
/// sees what that package's update wrote since. Go: TestHarnessFS.
#[test]
fn test_harness_fs() {
    let counting = CountingFs::default();
    *counting.fsys.lock().unwrap() = tree("ok\n", "other\n");
    let h = HarnessFs::new(Box::new(counting.clone()), "h");
    let outcome = |dir: &str| -> String {
        let f = h
            .read(dir, LANG.rust, "sheet", "prices")
            .unwrap_or_else(|err| panic!("{err}"));
        let names: Vec<&str> = f.sections.iter().map(|s| s.name.as_str()).collect();
        assert_eq!(
            names,
            ["out/parse/rust/outcome"],
            "reading {dir} gave other members than the one member out/parse/rust/outcome"
        );
        String::from_utf8(f.sections[0].data.clone()).unwrap()
    };

    for _ in 0..3 {
        outcome("h");
        outcome("h2");
        h.read("h", LANG.rust, "sheet", "gone")
            .unwrap_or_else(|err| panic!("{err}"));
    }
    let mut wrong: Vec<String> = counting
        .counts
        .lock()
        .unwrap()
        .iter()
        .filter_map(|(name, n)| {
            let want = if format!("{name}/").contains(" h2/") {
                3
            } else if name == "lstat h" || name == "lstat h/sheet" {
                // Above both archives' packed files, so read once for each.
                2
            } else {
                1
            };
            (*n != want).then(|| format!("{n} reads of {name}, not {want}"))
        })
        .collect();
    wrong.sort();
    assert!(
        wrong.is_empty(),
        "after three reads of each archive, the tree had {wrong:?}"
    );
    assert_eq!(
        counting.count_of("lstat h/sheet/gone.hypercase"),
        1,
        "the archive with no packed file had other than one lstat"
    );
    assert_eq!(
        counting.count_of("readfile h2/sheet/prices.hypercase"),
        3,
        "the packed file of h2 had other than three reads"
    );

    let mut f = h
        .read("h", LANG.rust, "sheet", "prices")
        .unwrap_or_else(|err| panic!("{err}"));
    f.sections[0].data = b"XX".to_vec();
    assert_eq!(
        outcome("h"),
        "ok\n",
        "after a reader changed the list of members a read gave it, the next read gave other bytes"
    );

    *counting.fsys.lock().unwrap() = tree("new\n", "new\n");
    assert_eq!(
        outcome("h"),
        "ok\n",
        "before forget, a read of h gave other bytes than the first read gave"
    );
    assert_eq!(
        outcome("h2"),
        "new\n",
        "before forget, a read of h2 gave other bytes than the member's bytes now"
    );
    h.forget();
    assert_eq!(
        outcome("h"),
        "new\n",
        "after forget, a read of h gave other bytes than the member's bytes now"
    );
}

/// prefetch reads the packed file of each archive it is given, there or
/// not, in the run's own harness directory, so that the reads of them that
/// follow read nothing more. Go: TestHarnessFSPrefetch.
#[test]
fn test_harness_fs_prefetch() {
    let counting = CountingFs::default();
    let names: Vec<String> = ["gone", "a", "b", "c", "d"].map(String::from).to_vec();
    *counting.fsys.lock().unwrap() = names[1..]
        .iter()
        .map(|name| {
            (
                format!("h/sheet/{name}.hypercase"),
                packed_outcome(&format!("{name}\n")),
            )
        })
        .collect();
    let h = HarnessFs::new(Box::new(counting.clone()), "h");
    h.prefetch("sheet", &names);
    for name in &names[1..] {
        assert_eq!(
            counting.count_of(&format!("readfile h/sheet/{name}.hypercase")),
            1,
            "prefetch read the packed file of {name} other than once"
        );
    }
    let before = counting.counts.lock().unwrap().clone();
    for name in &names {
        let f = h
            .read("h", LANG.rust, "sheet", name)
            .unwrap_or_else(|err| panic!("{err}"));
        let want = if name == "gone" { 0 } else { 1 };
        assert_eq!(
            f.sections.len(),
            want,
            "reading {name} after prefetch gave other than {want} members"
        );
    }
    let after = counting.counts.lock().unwrap().clone();
    assert_eq!(after, before, "the reads after prefetch read the tree again");
}
