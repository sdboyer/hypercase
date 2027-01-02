// Ported from github.com/sdboyer/hypercase/internal/subtree/subtree_test.go.
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

use std::collections::BTreeMap;
use std::time::{Duration, SystemTime};

use jenny::fs::MapFs;

use std::rc::Rc;

use super::super::{EXT, FormatError, pack};
use super::{DuplicateError, LinkError, NotDirError, merge, read, read_declared, rewrite};
use crate::archive::{Section, parse, parse_member};
use crate::internal::conflict;
use crate::internal::osfs;
use crate::internal::registry::{
    Format, Morphism, Path, Perturbation, Reg, Registry, Set, Suite, TypeName, VERSION, declare,
};
use crate::internal::root::{harness_of, parse_package, top_dir};
use crate::internal::testutil::{TempDir, write as write_file};

/// The packed file of `members`, by name. Go: packed.
fn packed(members: &[(&str, &[u8])]) -> Vec<u8> {
    let m: BTreeMap<String, Vec<u8>> = members
        .iter()
        .map(|(n, data)| ((*n).to_owned(), data.to_vec()))
        .collect();
    pack(&m).unwrap_or_else(|err| panic!("{err}"))
}

/// The members of an archive's packed file in a harness directory are its
/// sections, named as the grammar names them in the harness directory's
/// language, whatever their names a disk could keep; a member the layout
/// has no place for is unknown. An archive with no packed file has no
/// members. Go: TestRead.
#[test]
fn test_read() {
    const DIR: &str = "testdata/hypercase/rust/_top";
    let fsys: MapFs = [
        (
            format!("{DIR}/sheet/twice.hypercase"),
            packed(&[
                ("out/evaluate/table.txt", b"A1 6"),
                ("out/evaluate/Values.txt", b"X\n"),
                ("out/evaluate/values.txt", b"x\n"),
                ("out/evaluate/a:b", b"x\n"),
                ("out/evaluate/.hypercase-tmp-table.txt-123", b"x\n"),
                ("via/parse/cells/A1", b"6\n"),
                ("variant/cycle/out/evaluate/error.txt", b"cycle\n"),
                ("perturbation/looped/in/sheet/A1", b"=A1\n"),
                ("perturbation/looped/declined", &[0xff]),
                ("perturbation/looped/out/evaluate/error.txt", b"cycle\n"),
                ("notes.txt", b"x\n"),
                ("in/sheet/A1", b"1\n"),
            ]),
        ),
        (
            format!("{DIR}/sheet/other.hypercase"),
            packed(&[("out/evaluate/table.txt", b"x\n")]),
        ),
    ]
    .into_iter()
    .collect();
    let f = read(&fsys, DIR, "rust", "sheet", "twice").unwrap_or_else(|err| panic!("{err}"));
    let names: Vec<&str> = f.sections.iter().map(|s| s.name.as_str()).collect();
    assert_eq!(
        names,
        [
            "out/evaluate/rust/.hypercase-tmp-table.txt-123",
            "out/evaluate/rust/Values.txt",
            "out/evaluate/rust/a:b",
            "out/evaluate/rust/table.txt",
            "out/evaluate/rust/values.txt",
            "perturbation/looped/rust/in/sheet/A1",
            "perturbation/looped/rust/out/evaluate/rust/error.txt",
            "variant/cycle/out/evaluate/rust/error.txt",
            "via/parse/rust/cells/A1",
        ],
        "sections"
    );
    assert_eq!(f.sections[3].data, b"A1 6", "the member's bytes");
    assert_eq!(
        f.unknown,
        ["in/sheet/A1", "notes.txt", "perturbation/looped/declined"],
        "unknown"
    );
    match read(&fsys, DIR, "rust", "sheet", "gone") {
        Ok(none) if none.sections.is_empty() && none.unknown.is_empty() => {}
        got => panic!("an archive with no packed file reads as {got:?}; want no members"),
    }
}

/// A packed file unpack refuses fails the read with a [`FormatError`] that
/// names it and the byte offset, one with git's conflict markers with a
/// [`conflict::Error`] that names it, the byte and how to end the conflict,
/// and a packed file that is a directory fails it, naming it. A plain file
/// on disk where the corpus's directory or the harness directory would be
/// fails it with a [`NotDirError`] that names it, though the system's lstat
/// of the packed file below it fails as no directory. Go: TestReadRefused.
#[test]
fn test_read_refused() {
    const DIR: &str = "testdata/hypercase/go/_top";
    let file = format!("{DIR}/sheet/twice.hypercase");
    let fsys: MapFs = [(
        file.clone(),
        b"== out/evaluate/outcome 9 ==\npassed\n".to_vec(),
    )]
    .into_iter()
    .collect();
    match read(&fsys, DIR, "go", "sheet", "twice") {
        Err(err)
            if err
                .find::<FormatError>()
                .is_some_and(|fe| fe.path == file && fe.offset == 0) => {}
        got => panic!("read gives {got:?}, want a FormatError naming the file at byte 0"),
    }
    let fsys: MapFs = [(
        file.clone(),
        b"== out/evaluate/outcome 7 ==\n<<<<<<< HEAD\npassed\n=======\nfailed\n>>>>>>> main\n\n".to_vec(),
    )]
    .into_iter()
    .collect();
    let want = format!(
        "{file} has git's conflict markers at byte 29. {}",
        conflict::PROCEDURE
    );
    match read(&fsys, DIR, "go", "sheet", "twice") {
        Err(err) if err.find::<conflict::Error>().is_some() && err.to_string() == want => {}
        got => panic!("read of a packed file with conflict markers gives {got:?}, want {want:?}"),
    }
    let fsys: MapFs = [(format!("{file}/out/evaluate/outcome"), b"passed\n".to_vec())]
        .into_iter()
        .collect();
    match read(&fsys, DIR, "go", "sheet", "twice") {
        Err(err) if err.to_string().contains(&format!("{file} is no file")) => {}
        got => panic!("read of a directory gives {got:?}, want an error naming it"),
    }
    for (at, want) in [
        (
            format!("{DIR}/sheet"),
            format!(
                "{DIR}/sheet is no directory, and a harness directory has a directory for each corpus, of its archives' packed files"
            ),
        ),
        (
            DIR.to_owned(),
            format!("{DIR} is no directory, and a package's harness directory is one"),
        ),
    ] {
        let top = TempDir::new();
        write_file(&top.join(&at), b"passed\n");
        match read(&osfs::dir_fs(top.path()), DIR, "go", "sheet", "twice") {
            Err(err) if err.find::<NotDirError>().is_some() && err.to_string() == want => {}
            got => panic!("with a file at {at}, read gives {got:?}, want a NotDirError:\n{want}"),
        }
    }
}

/// A symbolic link in place of the packed file, the corpus's directory or
/// the harness directory fails the read, naming it, though what it leads to
/// is a packed file or a directory of them. Go: TestReadLink, on disk, as a
/// MapFs has no symbolic link.
#[test]
fn test_read_link() {
    const DIR: &str = "testdata/hypercase/go/_top";
    for link in [
        format!("{DIR}/sheet/twice.hypercase"),
        format!("{DIR}/sheet"),
        DIR.to_owned(),
    ] {
        let top = TempDir::new();
        for f in [
            "elsewhere.hypercase",
            "elsewhere/twice.hypercase",
            "elsewhere/sheet/twice.hypercase",
        ] {
            write_file(
                &top.join(f),
                &packed(&[("out/evaluate/outcome", b"passed\n")]),
            );
        }
        osfs::mkdir_all(
            &jenny::fs::dir(&top.join(&link)),
            jenny::fs::FileMode(0o755),
        )
        .unwrap_or_else(|err| panic!("{err}"));
        let mut target = format!("{}elsewhere", "../".repeat(link.matches('/').count()));
        if link.ends_with(EXT) {
            target.push_str(EXT);
        }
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

/// read_declared merges the archive with the members of the archive's
/// packed files that each package's update writes, by the registries: a
/// hypercase's files in the harness directory of the package that owns its
/// test, a suite, a file morphism or a value morphism, whose via/ only a
/// file morphism's has, of the base and of each of the archive's
/// hand-written variants; and a perturbation's variant's input in the
/// harness directory of the package that owns the perturbation, whose
/// hypercases' files are their tests' owners'. It leaves out, by their packed
/// files' paths from the top and their names, every other member of the
/// archive's packed file in each harness directory, a member the layout has
/// no place for among them, and every member of the archive's packed file
/// of a corpus no registry declares. Go: TestReadDeclared.
#[test]
fn test_read_declared() {
    let name = |s: &str| TypeName {
        spelling: s.to_owned(),
        path: s.to_owned(),
    };
    let (sheet, parsed) = (name("a.Sheet"), name("a.Parsed"));
    let over = vec!["sheet".to_owned()];
    let path = |morphisms: &[&str]| Path {
        corpus: "sheet".to_owned(),
        morphisms: morphisms.iter().map(|c| c.to_string()).collect(),
    };
    let ty = |owned: bool| Format {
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
        version: VERSION,
        formats: vec![ty(true)],
        morphisms: vec![
            Morphism {
                name: "parse".to_owned(),
                description: "Parses.".to_owned(),
                input: sheet.clone(),
                product: parsed.clone(),
                owned: true,
                corpora: over.clone(),
                paths: vec![path(&[])],
                ..Morphism::default()
            },
            Morphism {
                name: "copy".to_owned(),
                description: "Copies.".to_owned(),
                input: sheet.clone(),
                product: sheet.clone(),
                owned: true,
                file: true,
                corpora: over.clone(),
                paths: vec![path(&[])],
                ..Morphism::default()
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
        version: VERSION,
        formats: vec![ty(false)],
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
    const TP: &str = "testdata/hypercase/go/_top/";
    const BP: &str = "testdata/hypercase/go/b/";
    let x: &[u8] = b"x\n";
    let fsys: MapFs = [
        (
            format!("{TP}sheet/x.hypercase"),
            packed(&[
                ("out/evaluate/values.txt", x),
                ("out/parse/error.txt", x),
                ("out/copy/outcome", x),
                ("via/copy/sheet/A1", x),
                ("via/parse/sheet/A1", x),
                ("via/evaluate/sheet/A1", x),
                ("variant/v/out/evaluate/values.txt", x),
                ("variant/gone/out/evaluate/values.txt", x),
                ("perturbation/looped/in/sheet/A1", x),
                ("perturbation/looped/out/evaluate/values.txt", x),
                ("out/calc/outcome", x),
                ("notes.txt", x),
            ]),
        ),
        (
            format!("{TP}sheet/y.hypercase"),
            packed(&[("out/evaluate/values.txt", x)]),
        ),
        (
            format!("{TP}nope/x.hypercase"),
            packed(&[("out/evaluate/values.txt", x)]),
        ),
        (format!("{TP}checks/codes.txt"), x.to_vec()),
        (
            format!("{BP}sheet/x.hypercase"),
            packed(&[
                ("out/calc/outcome", x),
                ("out/evaluate/values.txt", x),
                ("perturbation/looped/in/sheet/A1", x),
                ("perturbation/looped/out/calc/outcome", x),
            ]),
        ),
    ]
    .into_iter()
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
        format!("{TP}sheet/x.hypercase/notes.txt"),
        format!("{TP}sheet/x.hypercase/out/calc/outcome"),
        format!("{TP}sheet/x.hypercase/variant/gone/out/evaluate/values.txt"),
        format!("{TP}sheet/x.hypercase/via/evaluate/sheet/A1"),
        format!("{TP}sheet/x.hypercase/via/parse/sheet/A1"),
        format!("{BP}sheet/x.hypercase/out/evaluate/values.txt"),
        format!("{BP}sheet/x.hypercase/perturbation/looped/in/sheet/A1"),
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
        [format!("{TP}nope/x.hypercase/out/evaluate/values.txt")],
        "for a corpus no registry declares, the members left out"
    );
}

/// The edit of `rewrite` that removes the members named `remove`, and then
/// sets each of `members`.
fn set(members: &[(&str, &str)], remove: &[&str]) -> impl FnOnce(&mut BTreeMap<String, Vec<u8>>) {
    let members: Vec<(String, Vec<u8>)> = members
        .iter()
        .map(|(n, data)| ((*n).to_owned(), data.as_bytes().to_vec()))
        .collect();
    let remove: Vec<String> = remove.iter().map(|n| (*n).to_owned()).collect();
    move |m| {
        for n in &remove {
            m.remove(n);
        }
        m.extend(members);
    }
}

/// rewrite writes the packed file where its bytes change, and leaves it
/// where they don't; keeps each member the edit leaves, the layout's or
/// not; and removes the file, and the corpus's directory it empties, once
/// no member is left, and nothing above. Go: TestRewrite.
#[test]
fn test_rewrite() {
    let top = TempDir::new();
    let file = top.join(&format!("sheet/twice{EXT}"));
    rewrite(
        &file,
        set(
            &[
                ("out/evaluate/table.txt", "A1 6"),
                ("out/evaluate/inputs", "x\n"),
                ("notes.txt", "a person's\n"),
            ],
            &[],
        ),
    )
    .unwrap_or_else(|err| panic!("{err}"));
    let old = SystemTime::now() - Duration::from_secs(3600);
    std::fs::File::options()
        .write(true)
        .open(&file)
        .and_then(|f| f.set_modified(old))
        .unwrap_or_else(|err| panic!("{err}"));
    rewrite(&file, set(&[("out/evaluate/inputs", "x\n")], &[]))
        .unwrap_or_else(|err| panic!("{err}"));
    assert!(
        std::fs::metadata(&file)
            .and_then(|md| md.modified())
            .is_ok_and(|t| t == old),
        "rewrite wrote a packed file whose bytes were the same"
    );
    rewrite(
        &file,
        set(
            &[("out/evaluate/table.txt", "A1 7\n")],
            &["out/evaluate/inputs", "out/evaluate/gone"],
        ),
    )
    .unwrap_or_else(|err| panic!("{err}"));
    let want = BTreeMap::from([(
        "sheet/twice.hypercase".to_owned(),
        "== notes.txt 11 ==\na person's\n\n== out/evaluate/table.txt 5 ==\nA1 7\n\n".to_owned(),
    )]);
    assert_eq!(files_in(top.path()), want, "the harness directory");
    rewrite(&file, set(&[], &["out/evaluate/table.txt", "notes.txt"]))
        .unwrap_or_else(|err| panic!("{err}"));
    assert!(
        osfs::lstat(&top.join("sheet")).is_err_and(|err| err.is_not_exist()),
        "rewrite left the corpus's directory, which it emptied"
    );
    assert!(
        osfs::lstat(top.path()).is_ok(),
        "rewrite removed the harness directory, above the corpus's"
    );
    if let Err(err) = rewrite(&file, set(&[], &["out/evaluate/table.txt"])) {
        panic!("rewrite of no members, with no packed file, gives {err}");
    }
}

/// rewrite of a packed file unpack refuses fails with a [`FormatError`]
/// naming it, and leaves it as it was. Go: TestRewriteRefused.
#[test]
fn test_rewrite_refused() {
    let top = TempDir::new();
    let file = top.join(&format!("sheet/twice{EXT}"));
    const BAD: &[u8] = b"== out/evaluate/outcome 9 ==\npassed\n";
    write_file(&file, BAD);
    match rewrite(&file, set(&[("out/evaluate/outcome", "passed\n")], &[])) {
        Err(err) if err.find::<FormatError>().is_some_and(|fe| fe.path == file) => {}
        got => panic!("rewrite gives {got:?}, want a FormatError naming the file"),
    }
    assert_eq!(
        osfs::read_file(&file).ok().as_deref(),
        Some(BAD),
        "rewrite changed the file it refused"
    );
}

/// What an update writes for an archive reads back as it wrote it, whatever
/// the names of its members, as a disk would or wouldn't keep them as
/// files: a member a whose name becomes a directory's, a/b, and back;
/// values.txt replaced with Values.txt, a name that differs only in case; a
/// name with a colon; and a name with a temp file's prefix. The packed file
/// is the corpus directory's one entry after each. Go: TestRewriteRoundTrip.
#[test]
fn test_rewrite_round_trip() {
    let cases: [(&str, &[&[(&str, &str)]]); 4] = [
        (
            "a file becomes a directory, and back",
            &[
                &[
                    ("out/evaluate/table", "A1 6\n"),
                    ("out/evaluate/outcome", "passed\n"),
                ],
                &[
                    ("out/evaluate/table/a1.txt", "A1 7\n"),
                    ("out/evaluate/outcome", "passed\n"),
                ],
                &[
                    ("out/evaluate/table", "A1 8\n"),
                    ("out/evaluate/outcome", "passed\n"),
                ],
            ],
        ),
        (
            "a name changes only in case",
            &[
                &[("out/evaluate/values.txt", "A1 6\n")],
                &[("out/evaluate/Values.txt", "A1 6\n")],
                &[
                    ("out/evaluate/Values.txt", "A1 7\n"),
                    ("out/evaluate/values.txt", "A1 6\n"),
                ],
            ],
        ),
        ("a name with a colon", &[&[("out/evaluate/a:b", "x\n")]]),
        (
            "a name with a temp file's prefix",
            &[&[("out/evaluate/.hypercase-tmp-x", "x\n")]],
        ),
    ];
    const DIR: &str = "testdata/hypercase/go/_top";
    for (name, steps) in cases {
        let top = TempDir::new();
        let file = top.join(&format!("{DIR}/sheet/twice{EXT}"));
        for (i, step) in steps.iter().enumerate() {
            let want: BTreeMap<String, String> = step
                .iter()
                .map(|(n, data)| ((*n).to_owned(), (*data).to_owned()))
                .collect();
            let members: BTreeMap<String, Vec<u8>> = want
                .iter()
                .map(|(n, data)| (n.clone(), data.as_bytes().to_vec()))
                .collect();
            rewrite(&file, |m| *m = members)
                .unwrap_or_else(|err| panic!("{name}: step {i}: {err}"));
            let f = read(&osfs::dir_fs(top.path()), DIR, "go", "sheet", "twice")
                .unwrap_or_else(|err| panic!("{name}: step {i}: {err}"));
            let got: BTreeMap<String, String> = f
                .sections
                .iter()
                .map(|s| {
                    let m = parse_member(&s.name)
                        .unwrap_or_else(|err| panic!("{name}: step {i}: {err}"));
                    (
                        m.harness_path(),
                        String::from_utf8_lossy(&s.data).into_owned(),
                    )
                })
                .collect();
            assert_eq!(got, want, "{name}: step {i} reads back");
            assert!(
                f.unknown.is_empty(),
                "{name}: step {i}: unknown {:?}",
                f.unknown
            );
            let entries = std::fs::read_dir(jenny::fs::dir(&file))
                .map(|es| es.count())
                .unwrap_or_else(|err| panic!("{name}: step {i}: {err}"));
            assert_eq!(
                entries, 1,
                "{name}: step {i}: the corpus's directory's entries; want the packed file alone"
            );
        }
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
