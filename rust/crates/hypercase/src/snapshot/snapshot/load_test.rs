// Ported from github.com/sdboyer/hypercase/snapshot/load_test.go (8359db6).
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::rc::Rc;

use jenny::fs::{FileMode, Fs};

use super::helpers_test::{
    Sheet, Temps, absent, cells, corpus, corpus_in, fails, is_child, is_root, join,
    new_bare_module, new_corpus, project, read_file, rerun, serialized, sheet_name, sheet_type,
    sheet_type_in, twice, write_file, write_registry_of,
};
use super::rewrite_test::section;
use super::{create, extract, load, rewrite_inputs};
use crate::archive::{self, Name};
use crate::decl::{CorpusType, Type};
use crate::internal::registry::{self, Registry};
use crate::internal::testutil::must_root;
use crate::internal::{hooks, osfs};
use crate::toolchain::LANG;

/// Every file of a tree, by path. Go: files.
#[track_caller]
fn files(tree: &dyn Fs) -> BTreeMap<String, String> {
    let paths = archive::paths(tree).unwrap_or_else(|err| panic!("{err}"));
    paths
        .into_iter()
        .map(|p| {
            let data = tree.read_file(&p).unwrap_or_else(|err| panic!("{err}"));
            let data = String::from_utf8(data).expect("a file of text");
            (p, data)
        })
        .collect()
}

/// The files, by path, from pairs. Go: a map[string]string literal.
fn want(fs: &[(&str, &str)]) -> BTreeMap<String, String> {
    fs.iter()
        .map(|&(p, d)| (p.to_owned(), d.to_owned()))
        .collect()
}

/// Go: sameFiles.
#[track_caller]
fn same_files(what: &str, got: &BTreeMap<String, String>, want: &BTreeMap<String, String>) {
    assert!(got == want, "{what} holds:\n{got:?}\nnot:\n{want:?}");
}

/// Go: bytes.Contains.
fn contains(data: &[u8], s: &[u8]) -> bool {
    data.windows(s.len()).any(|w| w == s)
}

/// load returns a value whose tree holds exactly the serialized files and
/// bytes, the trees as its top-level directories. Go: TestLoad.
#[test]
fn test_load() {
    let t = Temps::default();
    let path = create(
        &new_corpus(&t),
        &project(),
        &sheet_type(),
        "twice",
        &serialized(&[("sheet", &cells())]),
    )
    .unwrap_or_else(|err| panic!("{err}"));
    let s = load(&sheet_type(), &path).unwrap_or_else(|err| panic!("{err}"));
    same_files(
        "the loaded input",
        &files(s.view()),
        &want(&[("sheet/A1", "=B1*2\n"), ("sheet/B1", "3\n")]),
    );
}

/// load isn't given the corpus root, so it takes an archive at
/// testdata/sheet/twice.txtar under a directory in no workspace, which no
/// registry records and no package's tests read. Go: TestLoadAnyDirectory.
#[test]
fn test_load_any_directory() {
    let t = Temps::default();
    let path = join(&t.dir(), "testdata/sheet/twice.txtar");
    write_file(&path, &twice());
    if let Err(err) = load(&sheet_type(), &path) {
        panic!("load of an archive under no corpus root: {err}");
    }
}

/// A path relative to the working directory names the archive as an
/// absolute one does, a bare file name in the archive's own directory
/// included: load, extract and rewrite_inputs each take it. It changes the
/// working directory, so it runs in a process of its own. Go:
/// TestRelativePath.
#[test]
fn test_relative_path() {
    if !is_child() {
        rerun(module_path!(), "test_relative_path", &[]);
        return;
    }
    let t = Temps::default();
    let (corp, path) = corpus(&t);
    std::env::set_current_dir(jenny::fs::dir(&path)).expect("change the working directory");
    let mut problems = Vec::new();
    for rel in ["twice.txtar", "./twice.txtar", "../sheet/twice.txtar"] {
        if let Err(err) = load(&sheet_type(), rel) {
            problems.push(format!("load({rel:?}): {err}"));
        }
        if let Err(err) = extract(rel, "", &join(&t.dir(), "x")) {
            problems.push(format!("extract({rel:?}): {err}"));
        }
        if let Err(err) = rewrite_inputs(&corp, &project(), rel, "", &section("in/sheet/B1", "4\n"))
        {
            problems.push(format!("rewrite_inputs({rel:?}): {err}"));
        }
    }
    let data = read_file(&path);
    if !contains(&data, b"-- in/sheet/B1 --\n4\n") {
        problems.push(format!(
            "rewrite_inputs didn't rewrite in/sheet/B1:\n{}",
            String::from_utf8_lossy(&data)
        ));
    }
    assert!(problems.is_empty(), "{}", problems.join("\n"));
}

/// A corpus whose directory is named testdata, which the naming rule
/// admits, holds inputs at testdata/testdata/<name>.txtar, and load,
/// extract and rewrite_inputs each take one, by its absolute path and by
/// relative ones. It changes the working directory, so it runs in a
/// process of its own. Go: TestTestdataCorpus.
#[test]
fn test_testdata_corpus() {
    if !is_child() {
        rerun(module_path!(), "test_testdata_corpus", &[]);
        return;
    }
    let t = Temps::default();
    let typ = sheet_type_in(Name::new("testdata"));
    let module = new_bare_module(&t);
    write_registry_of(
        &module,
        &Registry {
            lang: LANG.rust.to_owned(),
            corpus_root: must_root("corp"),
            types: vec![registry::Type {
                dir: typ.dir.as_str().to_owned(),
                r#type: sheet_name(),
                ..registry::Type::default()
            }],
            ..Registry::default()
        },
        true,
    );
    let corp = corpus_in(&module, "corp");
    let path = join(&corp.dir(), "testdata/testdata/twice.txtar");
    write_file(&path, &twice());
    std::env::set_current_dir(jenny::fs::dir(&path)).expect("change the working directory");
    let mut problems = Vec::new();
    for p in [path.as_str(), "twice.txtar", "../testdata/twice.txtar"] {
        if let Err(err) = load(&typ, p) {
            problems.push(format!("load({p:?}): {err}"));
        }
        if let Err(err) = extract(p, "", &join(&t.dir(), "x")) {
            problems.push(format!("extract({p:?}): {err}"));
        }
        if let Err(err) = rewrite_inputs(&corp, &project(), p, "", &section("in/sheet/B1", "4\n")) {
            problems.push(format!("rewrite_inputs({p:?}): {err}"));
        }
    }
    let data = read_file(&path);
    if !contains(&data, b"-- in/sheet/B1 --\n4\n") {
        problems.push(format!(
            "rewrite_inputs didn't rewrite in/sheet/B1:\n{}",
            String::from_utf8_lossy(&data)
        ));
    }
    assert!(problems.is_empty(), "{}", problems.join("\n"));
}

/// A hand-written archive with an in/params/ tree, or with a top-level
/// name outside the closed set; one that isn't in the type's directory;
/// one whose name breaks the naming rule, or isn't an archive's; one
/// outside testdata/<dir>/, directly in testdata/ or below a corpus's
/// directory; one in testdata/checks/, or in a directory whose name breaks
/// the naming rule; one that can't be read; and an empty path: load
/// refuses each, naming the path. Go: TestLoadRefuses.
#[test]
fn test_load_refuses() {
    let t = Temps::default();
    let root = t.dir();
    let at = |rel: &str, data: &str| {
        let p = join(&root, rel);
        write_file(&p, data.as_bytes());
        p
    };
    let gone = join(&root, "testdata/sheet/gone.txtar");
    let reading_gone = format!("reading {gone}");
    let cases: Vec<(String, Vec<&str>)> = vec![
        (
            at(
                "testdata/sheet/params.txtar",
                "An input with parameters.\n-- in/sheet/A1 --\n1\n-- in/params/x --\n2\n",
            ),
            vec![
                "has problems of form",
                "in/params/x: the tree name params is reserved",
            ],
        ),
        (
            at(
                "testdata/sheet/typo.txtar",
                "A typo.\n-- ni/sheet/A1 --\n1\n",
            ),
            vec![
                "has problems of form",
                "ni/sheet/A1: ni is not one of the framework's top-level names",
            ],
        ),
        (
            at(
                "testdata/csv/prices.txtar",
                "A CSV.\n-- in/csv/prices.csv --\n4,6\n",
            ),
            vec!["is in testdata/csv/, and the corpus type's directory is sheet"],
        ),
        (
            at("testdata/sheet/Twice.txtar", "A1.\n-- in/sheet/A1 --\n1\n"),
            vec![r#"the archive's name, "Twice", breaks the naming rule"#],
        ),
        (
            at("testdata/sheet/twice.txt", "A1.\n-- in/sheet/A1 --\n1\n"),
            vec![
                "an archive's file name ends in .txtar, and twice.txt doesn't, so no run reads it as an input.",
            ],
        ),
        (
            at("sheet/twice.txtar", "A1.\n-- in/sheet/A1 --\n1\n"),
            vec!["it is not under the corpus root's testdata/"],
        ),
        (
            at("testdata/twice.txtar", "A1.\n-- in/sheet/A1 --\n1\n"),
            vec!["this one is directly in testdata/"],
        ),
        (
            at(
                "testdata/sheet/old/twice.txtar",
                "A1.\n-- in/sheet/A1 --\n1\n",
            ),
            vec!["this one is below testdata/sheet/"],
        ),
        (
            at("testdata/checks/twice.txtar", "A1.\n-- in/sheet/A1 --\n1\n"),
            vec!["testdata/checks/ holds corpus checks' findings, so no corpus has the directory"],
        ),
        (
            at("testdata/Grid/twice.txtar", "A1.\n-- in/sheet/A1 --\n1\n"),
            vec![r#"the directory's name, "Grid", breaks the naming rule"#],
        ),
        (gone.clone(), vec![reading_gone.as_str()]),
    ];
    for (path, want) in &cases {
        let mut wants = vec![path.as_str()];
        wants.extend(want.iter().copied());
        fails(load(&sheet_type(), path), &wants);
    }
    let checks: Type<Sheet> = Type {
        dir: Name::new("checks"),
        description: String::new(),
        perturbations: Vec::new(),
    };
    fails(
        load(
            &checks,
            &at("testdata/checks/x.txtar", "X.\n-- in/sheet/A1 --\n1\n"),
        ),
        &["the corpus type's directory, checks, is reserved"],
    );
    fails(
        load(&sheet_type(), ""),
        &["the archive's path is empty.\nPass the path of the input's archive."],
    );
}

/// extract of the base writes exactly the files and bytes load's tree
/// holds, under <dir>/<tree>/. Go: TestExtractBase.
#[test]
fn test_extract_base() {
    let t = Temps::default();
    let (_, path) = corpus(&t);
    let s = load(&sheet_type(), &path).unwrap_or_else(|err| panic!("{err}"));
    let dir = join(&t.dir(), "twice");
    extract(&path, "", &dir).unwrap_or_else(|err| panic!("{err}"));
    let w = files(s.view());
    same_files(&dir, &files(&osfs::dir_fs(&dir)), &w);
    same_files(
        "the base",
        &w,
        &want(&[
            ("sheet/A1", "=B1*2\n"),
            ("sheet/B1", "3\n"),
            ("sheet/D1", "=Z9\n"),
        ]),
    );
}

/// extract of cycle writes the base with variant/cycle/'s overlay and
/// deletions applied: the replaced B1 holds the overlay's bytes, the added
/// C1 is there, and the deleted D1 isn't. Go: TestExtractVariant.
#[test]
fn test_extract_variant() {
    let t = Temps::default();
    let (_, path) = corpus(&t);
    let dir = join(&t.dir(), "cycle");
    extract(&path, "cycle", &dir).unwrap_or_else(|err| panic!("{err}"));
    same_files(
        &dir,
        &files(&osfs::dir_fs(&dir)),
        &want(&[
            ("sheet/A1", "=B1*2\n"),
            ("sheet/B1", "=A1\n"),
            ("sheet/C1", "=B1\n"),
        ]),
    );
}

/// extract to an existing dir fails, naming it, and leaves it as it was.
/// extract of a variant the archive lacks fails, naming it, and creates no
/// dir; so does extract of looped, which only a perturbation's variant is,
/// and the message says a perturbation's variant isn't extracted, and of a
/// perturbation's variant whose decline the archive records, and the message
/// says the perturbation declines the base, unless another language's
/// hypercase made a variant, which the message names. So does extract to a
/// dir whose parent is missing, of an archive load refuses, of an empty
/// path, named as such, and of an archive in testdata/checks/ or in a
/// directory whose name breaks the naming rule. Go: TestExtractRefuses.
#[test]
fn test_extract_refuses() {
    let t = Temps::default();
    let (_, path) = corpus(&t);
    let dir = join(&t.dir(), "x");
    write_file(&join(&dir, "mine"), b"a person's file\n");
    fails(
        extract(&path, "", &dir),
        &[&format!(
            "{dir} exists, and Extract writes a directory of its own"
        )],
    );
    same_files(
        &dir,
        &files(&osfs::dir_fs(&dir)),
        &want(&[("mine", "a person's file\n")]),
    );

    for (variant, want) in [
        (
            "gone",
            format!(
                "{path} has no variant/gone/.\nName one of its hand-written variants: cycle, missing."
            ),
        ),
        (
            "looped",
            format!(
                "{path} has no variant/looped/, only perturbation/looped/go/, and a perturbation's variant isn't extracted"
            ),
        ),
    ] {
        let dir = join(&t.dir(), "x");
        fails(extract(&path, variant, &dir), &[&want]);
        absent(&dir);
    }
    let declined = join(&t.dir(), "testdata/sheet/last-row.txtar");
    write_file(
        &declined,
        b"A1048576 is on the last row.\n-- in/sheet/A1048576 --\n1\n-- perturbation/renamed/go/declined --\nA1048576 is on the last row, so it can't move down\n",
    );
    let dir = join(&t.dir(), "x");
    fails(
        extract(&declined, "renamed", &dir),
        &[&format!(
            "{declined} has no variant/renamed/, and perturbation/renamed/go/declined records that the perturbation declines the base, so the archive holds no variant of it.\nName the base, with no variant, or a hand-written variant."
        )],
    );
    absent(&dir);
    // Where one language's hypercase declines the base and another's made
    // a variant, the archive holds that variant, and the message names it.
    write_file(
        &declined,
        b"A1048576 is on the last row.\n-- in/sheet/A1048576 --\n1\n-- perturbation/renamed/go/declined --\nA1048576 is on the last row, so it can't move down\n-- perturbation/renamed/rust/in/sheet/A1 --\n1\n-- perturbation/renamed/rust/delete --\nsheet/A1048576\n",
    );
    fails(
        extract(&declined, "renamed", &dir),
        &[&format!(
            "{declined} has no variant/renamed/, only perturbation/renamed/rust/, and a perturbation's variant isn't extracted"
        )],
    );
    absent(&dir);
    write_file(
        &declined,
        b"A1048576 is on the last row.\n-- in/sheet/A1048576 --\n1\n-- perturbation/renamed/go/declined --\nA1048576 is on the last row, so it can't move down\n-- perturbation/renamed/rust/declined --\nA1048576 is on the last row, so it can't move down\n",
    );
    fails(
        extract(&declined, "renamed", &dir),
        &[&format!(
            "{declined} has no variant/renamed/, and perturbation/renamed/go/declined and perturbation/renamed/rust/declined record that the perturbation declines the base, so the archive holds no variant of it."
        )],
    );
    absent(&dir);
    let dir = join(&t.dir(), "no/x");
    fails(extract(&path, "", &dir), &[&format!("creating {dir}")]);
    absent(&dir);

    let root = t.dir();
    let bad = join(&root, "testdata/sheet/typo.txtar");
    write_file(&bad, b"A typo.\n-- ni/sheet/A1 --\n1\n");
    let dir = join(&t.dir(), "x");
    fails(
        extract(&bad, "", &dir),
        &[&format!("{bad} has problems of form")],
    );
    absent(&dir);
    fails(
        extract("", "", &dir),
        &["the archive's path is empty.\nPass the path of the input's archive."],
    );
    absent(&dir);
    for rel in ["testdata/checks/twice.txtar", "testdata/Grid/twice.txtar"] {
        let p = join(&root, rel);
        write_file(&p, &twice());
        fails(
            extract(&p, "", &dir),
            &[&format!("{p}: "), "so no run reads it as an input."],
        );
        absent(&dir);
    }
}

/// extract of a variant of an archive with no hand-written variant says
/// so. Go: TestExtractNoVariants.
#[test]
fn test_extract_no_variants() {
    let t = Temps::default();
    let path = create(
        &new_corpus(&t),
        &project(),
        &sheet_type(),
        "twice",
        &serialized(&[("sheet", &cells())]),
    )
    .unwrap_or_else(|err| panic!("{err}"));
    let dir = join(&t.dir(), "x");
    fails(
        extract(&path, "cycle", &dir),
        &[&format!(
            "{path} has no variant/cycle/, and no hand-written variant at all"
        )],
    );
    absent(&dir);
}

/// extract of a variant whose delete names a path the base lacks fails,
/// naming the variant, and creates no dir. Go: TestExtractUndefinedVariant.
#[test]
fn test_extract_undefined_variant() {
    let t = Temps::default();
    let root = t.dir();
    let path = join(&root, "testdata/sheet/twice.txtar");
    write_file(
        &path,
        b"A1 is twice B1.\n-- in/sheet/A1 --\n=B1*2\n-- in/sheet/B1 --\n3\n-- variant/gone/about --\nQ1 is gone.\n-- variant/gone/delete --\nsheet/Q1\n",
    );
    let dir = join(&t.dir(), "x");
    fails(
        extract(&path, "gone", &dir),
        &[
            &format!("{path}: the variant gone defines no input"),
            "variant/gone/delete, line 1: the base has no sheet/Q1 to remove",
        ],
    );
    absent(&dir);
}

/// A write made to fail part-way leaves no dir. Go: TestExtractFailsPartWay.
#[test]
fn test_extract_fails_part_way() {
    let t = Temps::default();
    let (_, path) = corpus(&t);
    let dir = join(&t.dir(), "x");
    let wrote = Rc::new(RefCell::new(Vec::<String>::new()));
    let w = wrote.clone();
    hooks::EXTRACT_FILE.set(Some(Rc::new(move |p: &str| {
        w.borrow_mut().push(p.to_owned());
        if w.borrow().len() == 2 {
            return Err(jenny::Error::new("the disk is full"));
        }
        Ok(())
    })));
    let r = extract(&path, "", &dir);
    hooks::EXTRACT_FILE.set(None);
    fails(
        r,
        &[&format!(
            "writing {}: the disk is full, so {dir} is removed.\nFix what stopped the write",
            join(&dir, "sheet/B1")
        )],
    );
    absent(&dir);
}

/// Gives a directory mode 0o755 again when dropped. Go: the test's
/// t.Cleanup that chmods it.
struct Writable(String);

impl Drop for Writable {
    fn drop(&mut self) {
        let _ = osfs::chmod(&self.0, FileMode(0o755));
    }
}

/// A write that fails part-way, after which extract can't remove dir, here
/// because the hook made dir's parent read-only, fails naming both
/// failures, and says to remove the directory. Go: TestExtractRemoveFails.
#[test]
fn test_extract_remove_fails() {
    let t = Temps::default();
    if is_root(&t) {
        eprintln!("skipped: root removes from a read-only directory");
        return;
    }
    let (_, path) = corpus(&t);
    let parent = t.dir();
    let _writable = Writable(parent.clone());
    let dir = join(&parent, "x");
    let p = parent.clone();
    hooks::EXTRACT_FILE.set(Some(Rc::new(move |_: &str| {
        osfs::chmod(&p, FileMode(0o555))?;
        Err(jenny::Error::new("the disk is full"))
    })));
    let r = extract(&path, "", &dir);
    hooks::EXTRACT_FILE.set(None);
    fails(
        r,
        &[&format!(
            "writing {}: the disk is full, and removing {dir}: unlinkat {dir}: permission denied.\nRemove the directory. Fix what stopped the write, and extract the input again.",
            join(&dir, "sheet/A1")
        )],
    );
    if let Err(err) = std::fs::metadata(&dir) {
        panic!("extract removed {dir}, though its parent is read-only: {err}");
    }
}

/// Files that don't read back as the view, as on a filesystem that folds
/// names, fail extract, and leave no dir. Go: TestExtractReadsBack.
#[test]
fn test_extract_reads_back() {
    let t = Temps::default();
    let (_, path) = corpus(&t);
    type Change = fn(&str) -> Result<(), jenny::Error>;
    let cases: [(Change, &str); 2] = [
        (
            |p| osfs::write_file(p, b"changed\n", FileMode(0o644)),
            "holds other bytes than the view's sheet/A1",
        ),
        (
            |p| osfs::write_file(&join(&jenny::fs::dir(p), "Z1"), b"", FileMode(0o644)),
            "the files under",
        ),
    ];
    for (change, want) in cases {
        let dir = join(&t.dir(), "x");
        hooks::EXTRACT_FILE.set(Some(Rc::new(move |p: &str| {
            if jenny::fs::base(p) == "A1" {
                return change(p);
            }
            Ok(())
        })));
        let r = extract(&path, "", &dir);
        hooks::EXTRACT_FILE.set(None);
        fails(
            r,
            &[
                "doesn't read back as the input's view",
                want,
                &format!(
                    "{dir} is removed.\nExtract to a filesystem that keeps each name and each byte as written."
                ),
            ],
        );
        absent(&dir);
    }
}
