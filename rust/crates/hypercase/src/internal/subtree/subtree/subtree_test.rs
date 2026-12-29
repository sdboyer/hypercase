// Ported from github.com/sdboyer/hypercase/internal/subtree/subtree_test.go.
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

use std::collections::BTreeMap;
use std::time::{Duration, SystemTime};

use jenny::fs::MapFs;

use super::{DuplicateError, LinkError, merge, read, write};
use crate::archive::{Section, parse};
use crate::internal::osfs;
use crate::internal::testutil::{TempDir, write as write_file};

/// The files of an archive's directory in a harness directory are its
/// members' sections, named as the grammar names them in the harness
/// directory's language; a file the layout has no place for is unknown,
/// and a temp file is a temp file. An archive's directory that isn't there
/// has no files. Go: TestRead.
#[test]
fn test_read() {
    const DIR: &str = "testdata/hypercase/rust/~";
    let files: [(&str, &[u8]); 10] = [
        ("/sheet/twice/out/evaluate/table.txt", b"A1 6"),
        ("/sheet/twice/via/parse/cells/A1", b"6\n"),
        (
            "/sheet/twice/variant/cycle/out/evaluate/error.txt",
            b"cycle\n",
        ),
        ("/sheet/twice/perturbation/looped/in/sheet/A1", b"=A1\n"),
        ("/sheet/twice/perturbation/looped/declined", &[0xff]),
        (
            "/sheet/twice/perturbation/looped/out/evaluate/error.txt",
            b"cycle\n",
        ),
        ("/sheet/twice/notes.txt", b"x\n"),
        ("/sheet/twice/in/sheet/A1", b"1\n"),
        (
            "/sheet/twice/out/evaluate/.hypercase-tmp-table.txt-123",
            b"x\n",
        ),
        ("/sheet/other/out/evaluate/table.txt", b"x\n"),
    ];
    let fsys: MapFs = files
        .iter()
        .map(|(p, data)| (format!("{DIR}{p}"), data.to_vec()))
        .collect();
    let f = read(&fsys, DIR, "rust", "sheet", "twice").unwrap_or_else(|err| panic!("{err}"));
    let names: Vec<&str> = f.sections.iter().map(|s| s.name.as_str()).collect();
    assert_eq!(
        names,
        [
            "out/evaluate/rust/table.txt",
            "perturbation/looped/rust/in/sheet/A1",
            "perturbation/looped/rust/out/evaluate/rust/error.txt",
            "variant/cycle/out/evaluate/rust/error.txt",
            "via/parse/rust/cells/A1",
        ],
        "sections"
    );
    assert_eq!(f.sections[0].data, b"A1 6", "the file's bytes");
    assert_eq!(
        f.unknown,
        ["in/sheet/A1", "notes.txt", "perturbation/looped/declined"],
        "unknown"
    );
    assert_eq!(
        f.temps,
        ["out/evaluate/.hypercase-tmp-table.txt-123"],
        "temps"
    );
    match read(&fsys, DIR, "rust", "sheet", "gone") {
        Ok(none)
            if none.sections.is_empty() && none.unknown.is_empty() && none.temps.is_empty() => {}
        got => panic!("an archive's directory that isn't there reads as {got:?}; want no files"),
    }
}

/// A symbolic link under an archive's directory fails the read, naming it.
/// Go: TestReadLink, on disk, as a MapFs has no symbolic link.
#[test]
fn test_read_link() {
    const DIR: &str = "testdata/hypercase/go/~";
    let top = TempDir::new();
    let link = format!("{DIR}/sheet/twice/out/evaluate/table.txt");
    write_file(&top.join(&format!("{DIR}/x")), b"x\n");
    osfs::mkdir_all(
        &jenny::fs::dir(&top.join(&link)),
        jenny::fs::FileMode(0o755),
    )
    .unwrap_or_else(|err| panic!("{err}"));
    osfs::symlink("../../../../x", &top.join(&link)).unwrap_or_else(|err| panic!("{err}"));
    match read(&osfs::dir_fs(top.path()), DIR, "go", "sheet", "twice") {
        Err(err) if err.find::<LinkError>().is_some_and(|le| le.path == link) => {}
        got => panic!("read gives {got:?}, want a LinkError naming the link"),
    }
}

/// The archive's sections and the harness directories' files merge into
/// one archive with each section in its place, and a member two of them
/// have is a [`DuplicateError`]. Go: TestMerge.
#[test]
fn test_merge() {
    let a = parse(b"A sheet.\n-- in/sheet/A1 --\n6\n-- variant/cycle/about --\nA cycle.\n-- variant/cycle/in/sheet/A1 --\n=A1\n");
    let section = |name: &str, data: &str| Section {
        name: name.to_owned(),
        data: data.as_bytes().to_vec(),
    };
    let go_files = vec![
        section("variant/cycle/out/evaluate/go/error.txt", "cycle\n"),
        section("out/evaluate/go/table.txt", "A1 6\n"),
    ];
    let rust_files = vec![section("out/evaluate/rust/table.txt", "A1 6\n")];
    let m = merge(&a, &[go_files.clone(), rust_files]).unwrap_or_else(|err| panic!("{err}"));
    let want = "A sheet.\n-- in/sheet/A1 --\n6\n-- out/evaluate/go/table.txt --\nA1 6\n-- out/evaluate/rust/table.txt --\nA1 6\n-- variant/cycle/about --\nA cycle.\n-- variant/cycle/in/sheet/A1 --\n=A1\n-- variant/cycle/out/evaluate/go/error.txt --\ncycle\n";
    assert_eq!(String::from_utf8_lossy(&m.format()), want, "merged");
    assert_eq!(
        a.sections.len(),
        3,
        "merge changed the archive it was given"
    );
    match merge(&a, &[go_files.clone(), go_files[..1].to_vec()]) {
        Err(err)
            if err
                .find::<DuplicateError>()
                .is_some_and(|de| de.name == "variant/cycle/out/evaluate/go/error.txt") => {}
        got => panic!("merge of a member twice gives {got:?}, want a DuplicateError naming it"),
    }
}

/// Write writes each file whose bytes differ, leaves each that is as it
/// would write it, removes what it is told to, and then each directory it
/// emptied, up to the archive's directory, and none above. Go: TestWrite.
#[test]
fn test_write() {
    let top = TempDir::new();
    let dir = top.join("sheet/twice");
    let set = |files: &[(&str, &str)]| -> BTreeMap<String, Vec<u8>> {
        files
            .iter()
            .map(|(p, data)| ((*p).to_owned(), data.as_bytes().to_vec()))
            .collect()
    };
    write(
        &dir,
        &set(&[
            ("out/evaluate/table.txt", "A1 6"),
            ("out/evaluate/inputs", "x\n"),
            ("via/parse/cells/A1", "6\n"),
        ]),
        &[],
    )
    .unwrap_or_else(|err| panic!("{err}"));
    let same = jenny::fs::join(&[&dir, "out/evaluate/inputs"]);
    let old = SystemTime::now() - Duration::from_secs(3600);
    std::fs::File::options()
        .write(true)
        .open(&same)
        .and_then(|f| f.set_modified(old))
        .unwrap_or_else(|err| panic!("{err}"));
    write(
        &dir,
        &set(&[
            ("out/evaluate/inputs", "x\n"),
            ("out/evaluate/table.txt", "A1 7\n"),
        ]),
        &[
            "via/parse/cells/A1".to_owned(),
            "via/parse/cells/gone".to_owned(),
        ],
    )
    .unwrap_or_else(|err| panic!("{err}"));
    assert!(
        std::fs::metadata(&same)
            .and_then(|md| md.modified())
            .is_ok_and(|t| t == old),
        "write rewrote a file whose bytes were the same"
    );
    assert_eq!(
        osfs::read_file(&jenny::fs::join(&[&dir, "out/evaluate/table.txt"])).ok(),
        Some(b"A1 7\n".to_vec()),
        "table.txt"
    );
    assert!(
        osfs::lstat(&jenny::fs::join(&[&dir, "via"])).is_err_and(|err| err.is_not_exist()),
        "write left via/, which it emptied"
    );
    write(
        &dir,
        &BTreeMap::new(),
        &[
            "out/evaluate/table.txt".to_owned(),
            "out/evaluate/inputs".to_owned(),
        ],
    )
    .unwrap_or_else(|err| panic!("{err}"));
    assert!(
        osfs::lstat(&dir).is_err_and(|err| err.is_not_exist()),
        "write left the archive's directory, which it emptied"
    );
    assert!(
        osfs::lstat(&top.join("sheet")).is_ok(),
        "write removed the corpus's directory, above the archive's"
    );
}
