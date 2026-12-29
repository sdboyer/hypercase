// Ported from github.com/sdboyer/hypercase/internal/subtree/subtree_test.go.
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

use std::collections::BTreeMap;
use std::time::{Duration, SystemTime};

use jenny::fs::MapFs;

use std::rc::Rc;

use super::{DuplicateError, LinkError, merge, read, read_declared, write};
use crate::archive::{Section, parse};
use crate::internal::osfs;
use crate::internal::registry::{
    Converter, FORMAT, Path, Perturbation, Reg, Registry, Set, Suite, Type, TypeName, declare,
};
use crate::internal::root::{harness_of, parse_package, top_dir};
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

/// A file whose path, below the archive's directory, a checkout can't keep
/// is unknown, and read records why: one archive::unportable refuses alone,
/// and one that differs only in case from one before it, by path, or whose
/// directory does. Go: TestReadUnportable.
#[test]
fn test_read_unportable() {
    const DIR: &str = "testdata/hypercase/rust/~";
    let files: [(&str, &[u8]); 8] = [
        ("/sheet/twice/out/evaluate/table.txt", b"A1 6\n"),
        ("/sheet/twice/out/evaluate/con.txt", b"x\n"),
        ("/sheet/twice/out/evaluate/.git/x", b"x\n"),
        ("/sheet/twice/out/evaluate/Values.txt", b"x\n"),
        ("/sheet/twice/out/evaluate/values.txt", b"x\n"),
        ("/sheet/twice/via/parse/Sheet/A1", b"6\n"),
        ("/sheet/twice/via/parse/sheet/A1", b"6\n"),
        ("/sheet/twice/via/parse/sheet/B1", b"7\n"),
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
            "out/evaluate/rust/Values.txt",
            "out/evaluate/rust/table.txt",
            "via/parse/rust/Sheet/A1",
        ],
        "sections"
    );
    assert_eq!(
        f.unknown,
        [
            "out/evaluate/.git/x",
            "out/evaluate/con.txt",
            "out/evaluate/values.txt",
            "via/parse/sheet/A1",
            "via/parse/sheet/B1",
        ],
        "unknown"
    );
    let case = |other: &str| {
        format!("it differs from {other} only in case, and a disk that ignores case keeps the two as one")
    };
    let want: BTreeMap<String, String> = [
        (
            "out/evaluate/.git/x",
            r#"git commits no file whose path has an element named ".git""#.to_string(),
        ),
        (
            "out/evaluate/con.txt",
            "a Go module can't have a file of that name: Windows reserves the name con".to_string(),
        ),
        ("out/evaluate/values.txt", case("out/evaluate/Values.txt")),
        ("via/parse/sheet/A1", case("via/parse/Sheet")),
        ("via/parse/sheet/B1", case("via/parse/Sheet")),
    ]
    .into_iter()
    .map(|(p, why)| (p.to_string(), why))
    .collect();
    assert_eq!(f.unportable, want, "unportable");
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

/// A symbolic link in place of the archive's directory, the corpus's
/// directory or the harness directory fails the read, naming it, though
/// what it links to is a directory of files. Go: TestReadLinkAbove.
#[test]
fn test_read_link_above() {
    const DIR: &str = "testdata/hypercase/go/~";
    for link in [format!("{DIR}/sheet/twice"), format!("{DIR}/sheet"), DIR.to_owned()] {
        let top = TempDir::new();
        for f in [
            "elsewhere/out/evaluate/table.txt",
            "elsewhere/twice/out/evaluate/table.txt",
            "elsewhere/sheet/twice/out/evaluate/table.txt",
        ] {
            write_file(&top.join(f), b"x\n");
        }
        osfs::mkdir_all(
            &jenny::fs::dir(&top.join(&link)),
            jenny::fs::FileMode(0o755),
        )
        .unwrap_or_else(|err| panic!("{err}"));
        let target = format!("{}elsewhere", "../".repeat(link.matches('/').count()));
        osfs::symlink(&target, &top.join(&link)).unwrap_or_else(|err| panic!("{err}"));
        match read(&osfs::dir_fs(top.path()), DIR, "go", "sheet", "twice") {
            Err(err) if err.find::<LinkError>().is_some_and(|le| le.path == link) => {}
            got => panic!("with {link} a link, read gives {got:?}, want a LinkError naming it"),
        }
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

/// read_declared merges the archive with the files of the archive's
/// directory that each package's update writes, by the registries: a
/// case's files in the harness directory of the package that owns its
/// test, a suite, a file converter or a value converter, whose via/ only a
/// file converter's has, of the base and of each of the archive's
/// hand-written variants; and a perturbation's variant's input in the
/// harness directory of the package that owns the perturbation, whose
/// cases' files are their tests' owners'. It leaves out, by their paths
/// from the top, every other file of the archive's directory in each
/// harness directory, a file the layout has no place for and a temp file
/// among them, and every file of the archive's directory of a corpus no
/// registry declares. Go: TestReadDeclared.
#[test]
fn test_read_declared() {
    let name = |s: &str| TypeName {
        spelling: s.to_owned(),
        path: s.to_owned(),
    };
    let (sheet, parsed) = (name("a.Sheet"), name("a.Parsed"));
    let over = vec!["sheet".to_owned()];
    let path = |converters: &[&str]| Path {
        corpus: "sheet".to_owned(),
        converters: converters.iter().map(|c| c.to_string()).collect(),
    };
    let ty = |owned: bool| Type {
        dir: "sheet".to_owned(),
        description: "A sheet.".to_owned(),
        r#type: sheet.clone(),
        perturbations: vec![Perturbation {
            name: "looped".to_owned(),
            description: "Loops.".to_owned(),
            owned,
            ..Perturbation::default()
        }],
    };
    let top = Registry {
        format: FORMAT,
        types: vec![ty(true)],
        converters: vec![
            Converter {
                name: "parse".to_owned(),
                description: "Parses.".to_owned(),
                input: sheet.clone(),
                product: parsed.clone(),
                owned: true,
                corpora: over.clone(),
                paths: vec![path(&[])],
                ..Converter::default()
            },
            Converter {
                name: "copy".to_owned(),
                description: "Copies.".to_owned(),
                input: sheet.clone(),
                product: sheet.clone(),
                owned: true,
                file: true,
                corpora: over.clone(),
                paths: vec![path(&[])],
                ..Converter::default()
            },
        ],
        suites: vec![Suite {
            name: "evaluate".to_owned(),
            description: "Evaluates.".to_owned(),
            consumes: parsed.clone(),
            corpora: over.clone(),
            paths: vec![path(&["parse"])],
            probe: Some(false),
            ..Suite::default()
        }],
        ..Registry::default()
    };
    let b = Registry {
        format: FORMAT,
        types: vec![ty(false)],
        suites: vec![Suite {
            name: "calc".to_owned(),
            description: "Runs calc.".to_owned(),
            consumes: sheet.clone(),
            corpora: over.clone(),
            paths: vec![path(&[])],
            probe: Some(false),
            ..Suite::default()
        }],
        ..Registry::default()
    };
    let regs: Vec<Reg> = [(".", top), ("b", b)]
        .into_iter()
        .map(|(dir, g)| {
            let pkg = parse_package(dir).unwrap_or_else(|err| panic!("{err}"));
            Reg {
                lang: "go".to_owned(),
                package: harness_of(&top_dir(), &pkg),
                dir: pkg,
                registry: Rc::new(g),
            }
        })
        .collect();
    let d = declare(Set {
        regs,
        roots: Vec::new(),
    })
    .unwrap_or_else(|err| panic!("{err}"));
    const TP: &str = "testdata/hypercase/go/~/";
    const BP: &str = "testdata/hypercase/go/b/";
    let fsys: MapFs = [
        "sheet/x/out/evaluate/values.txt",
        "sheet/x/out/parse/error.txt",
        "sheet/x/out/copy/outcome",
        "sheet/x/via/copy/sheet/A1",
        "sheet/x/via/parse/sheet/A1",
        "sheet/x/via/evaluate/sheet/A1",
        "sheet/x/variant/v/out/evaluate/values.txt",
        "sheet/x/variant/gone/out/evaluate/values.txt",
        "sheet/x/perturbation/looped/in/sheet/A1",
        "sheet/x/perturbation/looped/out/evaluate/values.txt",
        "sheet/x/out/calc/outcome",
        "sheet/x/notes.txt",
        "sheet/x/out/evaluate/.hypercase-tmp-values.txt-1",
        "sheet/y/out/evaluate/values.txt",
        "nope/x/out/evaluate/values.txt",
        "checks/codes.txt",
    ]
    .iter()
    .map(|p| format!("{TP}{p}"))
    .chain(
        [
            "sheet/x/out/calc/outcome",
            "sheet/x/out/evaluate/values.txt",
            "sheet/x/perturbation/looped/in/sheet/A1",
            "sheet/x/perturbation/looped/out/calc/outcome",
        ]
        .iter()
        .map(|p| format!("{BP}{p}")),
    )
    .map(|p| (p, b"x\n".to_vec()))
    .collect();
    let a = parse(b"A sheet.\n-- in/sheet/A1 --\n1\n-- variant/v/about --\nA variant.\n-- variant/v/in/sheet/A1 --\n2\n");
    let (m, left) =
        read_declared(&fsys, &d, "sheet", "x", &a).unwrap_or_else(|err| panic!("{err}"));
    let names: Vec<&str> = m.sections.iter().map(|s| s.name.as_str()).collect();
    assert_eq!(
        names,
        [
            "in/sheet/A1",
            "via/copy/go/sheet/A1",
            "out/calc/go/outcome",
            "out/copy/go/outcome",
            "out/evaluate/go/values.txt",
            "out/parse/go/error.txt",
            "variant/v/about",
            "variant/v/in/sheet/A1",
            "variant/v/out/evaluate/go/values.txt",
            "perturbation/looped/go/in/sheet/A1",
            "perturbation/looped/go/out/calc/go/outcome",
            "perturbation/looped/go/out/evaluate/go/values.txt",
        ],
        "merged sections"
    );
    let want_left: Vec<String> = [
        format!("{BP}sheet/x/out/evaluate/values.txt"),
        format!("{BP}sheet/x/perturbation/looped/in/sheet/A1"),
        format!("{TP}sheet/x/notes.txt"),
        format!("{TP}sheet/x/out/calc/outcome"),
        format!("{TP}sheet/x/out/evaluate/.hypercase-tmp-values.txt-1"),
        format!("{TP}sheet/x/variant/gone/out/evaluate/values.txt"),
        format!("{TP}sheet/x/via/evaluate/sheet/A1"),
        format!("{TP}sheet/x/via/parse/sheet/A1"),
    ]
    .into();
    assert_eq!(left, want_left, "left out");
    let (m, left) = read_declared(&fsys, &d, "nope", "x", &a).unwrap_or_else(|err| panic!("{err}"));
    assert_eq!(
        m.sections.len(),
        a.sections.len(),
        "for a corpus no registry declares, the sections merged"
    );
    assert_eq!(
        left,
        [format!("{TP}nope/x/out/evaluate/values.txt")],
        "for a corpus no registry declares, the files left out"
    );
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

/// `write` puts a file in the place of a directory whose last file it
/// removes, and a directory in the place of a file it removes, as an update
/// does where a case's file becomes a directory, or the reverse. Go:
/// TestWriteFileAndDirectory.
#[test]
fn test_write_file_and_directory() {
    for (name, was, now) in [
        (
            "a file becomes a directory",
            "out/evaluate/table",
            "out/evaluate/table/a1.txt",
        ),
        (
            "a directory becomes a file",
            "out/evaluate/table/a1.txt",
            "out/evaluate/table",
        ),
    ] {
        let top = TempDir::new();
        let dir = top.join("sheet/twice");
        let files = |pairs: &[(&str, &str)]| -> BTreeMap<String, Vec<u8>> {
            pairs
                .iter()
                .map(|(p, data)| ((*p).to_owned(), data.as_bytes().to_vec()))
                .collect()
        };
        write(
            &dir,
            &files(&[(was, "A1 6\n"), ("out/evaluate/outcome", "passed\n")]),
            &[],
        )
        .unwrap_or_else(|err| panic!("{name}: {err}"));
        write(
            &dir,
            &files(&[(now, "A1 7\n"), ("out/evaluate/outcome", "passed\n")]),
            &[was.to_owned()],
        )
        .unwrap_or_else(|err| panic!("{name}: {err}"));
        let want = BTreeMap::from([
            (now.to_owned(), "A1 7\n".to_owned()),
            ("out/evaluate/outcome".to_owned(), "passed\n".to_owned()),
        ]);
        assert_eq!(files_in(&dir), want, "{name}: the archive's directory");
    }
}

/// `write` leaves a file whose name it changes only in case under its new
/// name, with the bytes it writes, whether they are the old file's or not.
/// On a disk that ignores case, such as macOS's, the old file is the new
/// name's: a write that compared the new name with it, and then removed
/// the old name, would remove the file. Linux's disks keep case, so this
/// fails only on a disk that ignores it. Go: TestWriteRenameInCase.
#[test]
fn test_write_rename_in_case() {
    for now in ["A1 6\n", "A1 7\n"] {
        let top = TempDir::new();
        let dir = top.join("sheet/twice");
        write(
            &dir,
            &BTreeMap::from([(
                "out/evaluate/values.txt".to_owned(),
                b"A1 6\n".to_vec(),
            )]),
            &[],
        )
        .unwrap_or_else(|err| panic!("{err}"));
        write(
            &dir,
            &BTreeMap::from([(
                "out/evaluate/Values.txt".to_owned(),
                now.as_bytes().to_vec(),
            )]),
            &["out/evaluate/values.txt".to_owned()],
        )
        .unwrap_or_else(|err| panic!("{err}"));
        let want = BTreeMap::from([("out/evaluate/Values.txt".to_owned(), now.to_owned())]);
        assert_eq!(files_in(&dir), want, "the archive's directory");
    }
}

/// The files below `dir`, by their slash paths below it, as the names its
/// directories list them by, with their bytes. Go: filesIn.
fn files_in(dir: &str) -> BTreeMap<String, String> {
    fn walk(dir: &std::path::Path, rel: &str, files: &mut BTreeMap<String, String>) {
        let entries = std::fs::read_dir(dir).unwrap_or_else(|err| panic!("{err}"));
        for e in entries {
            let e = e.unwrap_or_else(|err| panic!("{err}"));
            let name = e.file_name().into_string().expect("a UTF-8 name");
            let rel = if rel.is_empty() {
                name
            } else {
                format!("{rel}/{name}")
            };
            if e.file_type().unwrap_or_else(|err| panic!("{err}")).is_dir() {
                walk(&e.path(), &rel, files);
            } else {
                let data = std::fs::read(e.path()).unwrap_or_else(|err| panic!("{err}"));
                files.insert(rel, String::from_utf8(data).expect("UTF-8 bytes"));
            }
        }
    }
    let mut files = BTreeMap::new();
    walk(std::path::Path::new(dir), "", &mut files);
    files
}
