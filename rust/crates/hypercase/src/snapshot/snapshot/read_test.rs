// Ported from github.com/sdboyer/hypercase/snapshot/read_test.go.
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.
//
// The fixture's languages are swapped from Go's, as the other tests here
// swap them: the root package's registry is Rust's, and the package r's is
// Go's.

use std::collections::BTreeMap;
use std::sync::mpsc;
use std::time::Duration;

use super::helpers_test::{
    Temps, corpus_in, fails, is, join, new_bare_module, read_file, sheet_type_name, write_file,
    write_registry_of,
};
use super::{Case, Mark, marks, read_merged};
use crate::archive::{self, CheckedArchive, InputId, Section, TestId};
use crate::internal::conflict;
use crate::internal::registry::{self, Registry};
use crate::internal::root as introot;
use crate::internal::{cases, gittest, osfs, rootlock, subtree, tempwrite};
use crate::root::Corpus;
use crate::toolchain::LANG;

/// The archive of the merged reader's tests, as a person writes it: a
/// cycle, with a hand-written variant, extra, whose cycle is the same, and
/// the gaps of a base's case, of the variant's case by `variant/*`, of a
/// case of the variant of the perturbation looped, and of the variant of
/// the perturbation emptied itself. Go: loopArchive.
fn loop_archive() -> String {
    format!(
        "A1 and B1 refer to each other.
-- in/sheet/A1 --
=B1
-- in/sheet/B1 --
=A1
-- flaws --
circular
-- gaps --
{}-- variant/extra/about --
C1 is a number no formula refers to, so the cycle is the same.
-- variant/extra/in/sheet/C1 --
4
",
        LOOP_GAPS
    )
}

/// The archive's gaps section. Go: loopGaps.
const LOOP_GAPS: &str = "evaluate/rust Names each cell of the cycle once. Waits on sheets#7.
variant/* evaluate/rust Names each cell of the cycle once. Waits on sheets#7.
perturbation/looped/rust evaluate/rust Names the cell that refers to itself. Waits on sheets#8.
perturbation/emptied/rust * Keeps a formula that refers to a cell the sheet has. Waits on sheets#9.
";

/// The members of the archive's packed file in the Rust harness directory
/// of the workspace's root package, by name, as its update writes them: the
/// cases of evaluate in Rust, whose error.txt of the base has no final
/// newline and whose error.txt of looped's variant has a line shaped like a
/// txtar marker, which txtar can't carry; the variant of looped, its in/ and
/// delete; and emptied's decline. Go: loopGo.
const LOOP_OWN: &[(&str, &[u8])] = &[
    ("out/evaluate/outcome", b"failed\n"),
    (
        "out/evaluate/failure",
        b"evaluate failed: cycle: A1 -> B1 -> A1\n",
    ),
    ("out/evaluate/error.txt", b"cycle: A1 -> B1 -> A1"),
    ("variant/extra/out/evaluate/outcome", b"failed\n"),
    (
        "variant/extra/out/evaluate/failure",
        b"evaluate failed: cycle: A1 -> B1 -> A1\n",
    ),
    (
        "variant/extra/out/evaluate/error.txt",
        b"cycle: A1 -> B1 -> A1",
    ),
    ("perturbation/looped/in/sheet/A1", b"=A1\n"),
    ("perturbation/looped/delete", b"sheet/B1\n"),
    ("perturbation/looped/out/evaluate/outcome", b"failed\n"),
    (
        "perturbation/looped/out/evaluate/failure",
        b"evaluate failed: cycle: A1 -> A1\n",
    ),
    (
        "perturbation/looped/out/evaluate/error.txt",
        b"cycle: A1 -> A1\n-- sheet/A1 --\n=A1\n",
    ),
    (
        "perturbation/emptied/declined",
        b"the base states circular, which emptied neither gives nor keeps\n",
    ),
];

/// The members of the archive's packed file in the Go harness directory of
/// the package r: the base's case of evaluate in Go, whose error.txt has a
/// byte that isn't UTF-8. Go: loopRust.
const LOOP_OTHER: &[(&str, &[u8])] = &[
    ("out/evaluate/outcome", b"failed\n"),
    (
        "out/evaluate/failure",
        b"evaluate failed: cycle: A1 -> B1 -> A1\n",
    ),
    ("out/evaluate/error.txt", b"cycle: A1 \xff B1\n"),
];

/// The sections the merged reader reads of the archive, in its order: the
/// archive's own, and each member an update writes, by the registries,
/// named as the archive's grammar names it. Go: loopMerged.
fn loop_merged() -> Vec<Section> {
    let sections: &[(&str, &[u8])] = &[
        ("in/sheet/A1", b"=B1\n"),
        ("in/sheet/B1", b"=A1\n"),
        ("flaws", b"circular\n"),
        ("gaps", LOOP_GAPS.as_bytes()),
        ("out/evaluate/go/error.txt", b"cycle: A1 \xff B1\n"),
        (
            "out/evaluate/go/failure",
            b"evaluate failed: cycle: A1 -> B1 -> A1\n",
        ),
        ("out/evaluate/go/outcome", b"failed\n"),
        ("out/evaluate/rust/error.txt", b"cycle: A1 -> B1 -> A1"),
        (
            "out/evaluate/rust/failure",
            b"evaluate failed: cycle: A1 -> B1 -> A1\n",
        ),
        ("out/evaluate/rust/outcome", b"failed\n"),
        (
            "variant/extra/about",
            b"C1 is a number no formula refers to, so the cycle is the same.\n",
        ),
        ("variant/extra/in/sheet/C1", b"4\n"),
        (
            "variant/extra/out/evaluate/rust/error.txt",
            b"cycle: A1 -> B1 -> A1",
        ),
        (
            "variant/extra/out/evaluate/rust/failure",
            b"evaluate failed: cycle: A1 -> B1 -> A1\n",
        ),
        ("variant/extra/out/evaluate/rust/outcome", b"failed\n"),
        (
            "perturbation/emptied/rust/declined",
            b"the base states circular, which emptied neither gives nor keeps\n",
        ),
        ("perturbation/looped/rust/in/sheet/A1", b"=A1\n"),
        ("perturbation/looped/rust/delete", b"sheet/B1\n"),
        (
            "perturbation/looped/rust/out/evaluate/rust/error.txt",
            b"cycle: A1 -> A1\n-- sheet/A1 --\n=A1\n",
        ),
        (
            "perturbation/looped/rust/out/evaluate/rust/failure",
            b"evaluate failed: cycle: A1 -> A1\n",
        ),
        (
            "perturbation/looped/rust/out/evaluate/rust/outcome",
            b"failed\n",
        ),
    ];
    sections
        .iter()
        .map(|(name, data)| Section {
            name: (*name).to_owned(),
            data: data.to_vec(),
        })
        .collect()
}

const SHEET_DESC: &str =
    "A spreadsheet: one file per cell under in/sheet/, holding a number or a formula.";

/// The flaw the archive states. Go: loopFlaw.
fn loop_flaw() -> registry::Flaw {
    registry::Flaw {
        name: "circular".to_owned(),
        description: "Some cell's formula refers back to itself, directly or through other cells."
            .to_owned(),
    }
}

/// The sheet's type as the Go registry of r records it. Go: rustSheet.
fn go_sheet() -> registry::TypeName {
    registry::TypeName {
        spelling: "m.Sheet".to_owned(),
        path: "example.com/m.Sheet".to_owned(),
    }
}

/// The sheet's type in the root package's registry, with the perturbations
/// emptied and looped, which the root package owns.
fn sheet_type(
    typ: registry::TypeName,
    perturbations: Vec<registry::Perturbation>,
) -> registry::Type {
    registry::Type {
        dir: "sheet".to_owned(),
        description: SHEET_DESC.to_owned(),
        r#type: typ,
        perturbations,
    }
}

/// The perturbations of the root package. Go: emptied and looped.
fn perturbations() -> Vec<registry::Perturbation> {
    vec![
        registry::Perturbation {
            name: "emptied".to_owned(),
            description: "Removes every formula but A1's.".to_owned(),
            owned: true,
            ..registry::Perturbation::default()
        },
        registry::Perturbation {
            name: "looped".to_owned(),
            description: "Makes A1 refer to itself, and removes B1.".to_owned(),
            gives: vec!["circular".to_owned()],
            owned: true,
            ..registry::Perturbation::default()
        },
    ]
}

/// The suite evaluate over the sheet, which consumes `typ`. Go: evaluate.
fn evaluate(typ: registry::TypeName) -> registry::Suite {
    registry::Suite {
        name: "evaluate".to_owned(),
        description: "Evaluates every cell of the sheet.".to_owned(),
        consumes: typ,
        corpora: vec!["sheet".to_owned()],
        paths: vec![registry::Path {
            corpus: "sheet".to_owned(),
            ..registry::Path::default()
        }],
        probe: Some(false),
        outputs: vec![registry::Output {
            pattern: "error.txt".to_owned(),
            description: "The cells of the cycle the sheet has, if any.".to_owned(),
            inputs: registry::INPUTS_NONE.to_owned(),
        }],
        ..registry::Suite::default()
    }
}

/// The package at `dir`, a slash path from the top. Go: mustPackage.
fn must_package(dir: &str) -> introot::RepoDir {
    introot::parse_package(dir).unwrap_or_else(|err| panic!("{err}"))
}

/// Makes a workspace, the top of a git repository, whose corpus root corp
/// has the archive loop, with the registries of the Rust root package and
/// of the Go package r, each recording the root-package check, and the
/// packed files of loop that their updates write. It returns the corpus
/// root and the archive's path. Go: mergedCorpus.
fn merged_corpus(t: &Temps) -> (Corpus, String) {
    let module = new_bare_module(t);
    write_registry_of(
        &module,
        "corp",
        &Registry {
            root_package: true,
            flaws: vec![loop_flaw()],
            types: vec![sheet_type(sheet_type_name(), perturbations())],
            suites: vec![evaluate(sheet_type_name())],
            ..Registry::default()
        },
        true,
    );
    let r = must_package("r");
    write_file(
        &join(&module, &registry::path_of(LANG.go, &r)),
        &go_registry().marshal(),
    );
    write_file(&join(&module, "r/m_test.go"), b"package m\n");
    write_packed(
        &module,
        &registry::dir_of(LANG.rust, &introot::top_dir()),
        LOOP_OWN,
    );
    write_packed(&module, &registry::dir_of(LANG.go, &r), LOOP_OTHER);
    let c = corpus_in(&module, "corp");
    let path = join(&c.dir(), "testdata/sheet/loop.txtar");
    write_file(&path, loop_archive().as_bytes());
    (c, path)
}

/// The registry of the Go package r, whose corpus root is corp: the sheet's
/// type in Go, and the suite evaluate. Go: rustRegistry.
fn go_registry() -> Registry {
    Registry {
        corpus_root: introot::parse_repo_dir("corp").unwrap_or_else(|err| panic!("{err}")),
        test_files: vec!["[^._]*_test.go".to_owned()],
        update: registry::Update {
            dir: introot::top_dir(),
            command: "M_UPDATE_GOLDEN=1 go test ./...".to_owned(),
        },
        root_package: true,
        types: vec![sheet_type(go_sheet(), Vec::new())],
        suites: vec![evaluate(go_sheet())],
        ..Registry::default()
    }
}

/// Writes `members`, by name, as the packed file of the archive loop in the
/// harness directory `dir`, a slash path from the top of the repository at
/// `top`. Go: writePacked.
fn write_packed(top: &str, dir: &str, members: &[(&str, &[u8])]) {
    let m: BTreeMap<String, Vec<u8>> = members
        .iter()
        .map(|(n, d)| ((*n).to_owned(), d.to_vec()))
        .collect();
    write_file(
        &packed_path(top, dir),
        &subtree::pack(&m).unwrap_or_else(|err| panic!("{err}")),
    );
}

/// `members`, by name, with the member `name` set to `data`. Go: with.
fn with<'a>(
    members: &[(&'a str, &'a [u8])],
    name: &'a str,
    data: &'a [u8],
) -> Vec<(&'a str, &'a [u8])> {
    let mut m: Vec<(&str, &[u8])> = members
        .iter()
        .filter(|(n, _)| *n != name)
        .copied()
        .collect();
    m.push((name, data));
    m
}

/// The path on disk of the packed file of the archive loop in the harness
/// directory `dir`, a slash path from the top of the repository at `top`.
/// Go: packedPath.
fn packed_path(top: &str, dir: &str) -> String {
    join(
        top,
        &format!("{dir}/{}", subtree::packed_file("sheet", "loop")),
    )
}

/// read_merged reads the archive merged with every member an update writes
/// for it, by the registries, in every language, each in its place and
/// named as the archive's grammar names it, byte for byte: an output with
/// no final newline, a line shaped like a txtar marker and a byte that
/// isn't UTF-8 among them. The result is what the run's root-package check
/// reads, by subtree::read_declared, and its variants are the hand-written
/// one, then the perturbations', the one emptied declined among them, where
/// the archive's file alone, as archive::parse reads it, has the
/// hand-written one only, and no outputs. Go: TestReadMerged.
#[test]
fn test_read_merged() {
    let t = Temps::default();
    let (c, path) = merged_corpus(&t);
    let a = read_merged(&c, &path).unwrap_or_else(|err| panic!("{err}"));
    assert!(
        a.archive().comment == b"A1 and B1 refer to each other.\n",
        "the comment is {:?}",
        String::from_utf8_lossy(&a.archive().comment)
    );
    let (got, want) = (
        section_lines(&a.archive().sections),
        section_lines(&loop_merged()),
    );
    assert!(
        got == want,
        "the merged sections are:\n{got}\nwant:\n{want}"
    );
    for s in loop_merged() {
        assert!(
            a.archive().section(&s.name) == Some(s.data.as_slice()),
            "the section {} is {:?}; want {:?}",
            s.name,
            a.archive().section(&s.name),
            s.data
        );
    }
    let want = [
        "variant/extra",
        "perturbation/emptied/rust",
        "perturbation/looped/rust",
    ];
    assert!(
        variant_names(&a) == want,
        "the merged archive's variants are {:?}, want {want:?}",
        variant_names(&a)
    );

    let alone = archive::parse(loop_archive().as_bytes());
    let checked = alone.check().unwrap_or_else(|ps| panic!("{ps:?}"));
    assert!(
        variant_names(&checked) == ["variant/extra"],
        "the archive's file alone has the variants {:?}, want [variant/extra]",
        variant_names(&checked)
    );
    assert!(
        alone.section("out/evaluate/rust/outcome").is_none(),
        "the archive's file alone has an output"
    );

    let (top, rel) = introot::repo_on_disk(&c.dir()).unwrap_or_else(|err| panic!("{err}"));
    let at = introot::parse_repo_dir(&rel).unwrap_or_else(|err| panic!("{err}"));
    let d = registry::read_declared(&osfs::dir_fs(&top), &at, false)
        .unwrap_or_else(|err| panic!("{err:?}"));
    let (run, _) = subtree::read_declared(&osfs::dir_fs(&top), &d, "sheet", "loop", &alone)
        .unwrap_or_else(|err| panic!("{err}"));
    let (got, want) = (
        section_lines(&a.archive().sections),
        section_lines(&run.sections),
    );
    assert!(
        got == want && a.archive().comment == run.comment,
        "read_merged reads:\n{got}\nand the run reads:\n{want}"
    );
}

/// marks of the merged archive is what the run reads with cases::marks: the
/// base's case, the hand-written variant's that the `variant/*` gap marks,
/// as its failure is the base's, looped's variant's case, and emptied's
/// variant itself. Of the archive's file alone, which has no failure files,
/// the `variant/*` gap marks nothing. Go: TestMarks.
#[test]
fn test_marks() {
    let t = Temps::default();
    let (c, path) = merged_corpus(&t);
    let a = read_merged(&c, &path).unwrap_or_else(|err| panic!("{err}"));
    let evaluate = TestId::new("evaluate", LANG.rust);
    let looped = InputId::perturbation("looped", LANG.rust);
    let emptied = InputId::perturbation("emptied", LANG.rust);
    let extra = InputId::variant("extra");
    let mark = |input: &InputId, line: usize, text: &str| Mark {
        input: input.clone(),
        gaps: "gaps".to_owned(),
        line,
        text: text.as_bytes().to_vec(),
    };
    let case = |input: &InputId, test: &TestId| Case {
        input: input.clone(),
        test: test.clone(),
    };
    let want = BTreeMap::from([
        (
            case(&InputId::BASE, &evaluate),
            mark(
                &InputId::BASE,
                1,
                "Names each cell of the cycle once. Waits on sheets#7.",
            ),
        ),
        (
            case(&extra, &evaluate),
            mark(
                &extra,
                2,
                "Names each cell of the cycle once. Waits on sheets#7.",
            ),
        ),
        (
            case(&looped, &evaluate),
            mark(
                &looped,
                3,
                "Names the cell that refers to itself. Waits on sheets#8.",
            ),
        ),
        (
            case(&emptied, &TestId::ZERO),
            mark(
                &emptied,
                4,
                "Keeps a formula that refers to a cell the sheet has. Waits on sheets#9.",
            ),
        ),
    ]);
    let got = marks(&a);
    let (s, w) = (mark_lines(&got), mark_lines(&want));
    assert!(s == w, "marks gives:\n{s}\nwant:\n{w}");
    let run = cases::marks(&a);
    let (s, w) = (mark_lines(&got), mark_lines(&run));
    assert!(s == w, "marks gives:\n{s}\nand the run reads:\n{w}");
    let alone = marks(
        &archive::parse(loop_archive().as_bytes())
            .check()
            .unwrap_or_else(|ps| panic!("{ps:?}")),
    );
    assert!(
        !alone.contains_key(&case(&extra, &evaluate)) && alone.len() == 3,
        "marks of the archive's file alone gives:\n{}\nwant every mark but the variant's",
        mark_lines(&alone)
    );
}

/// read_merged reads the archive and its packed files under the corpus
/// root's lock, shared, so it waits while an update, which takes it
/// exclusively, writes them: while the test has the lock exclusively,
/// read_merged is still running a second later, and returns the merged
/// archive once the test releases it. Go: TestReadMergedLock.
#[test]
fn test_read_merged_lock() {
    let t = Temps::default();
    let (c, path) = merged_corpus(&t);
    let taken =
        rootlock::exclusive(&introot::lock_in(&c.dir())).unwrap_or_else(|err| panic!("{err}"));
    let read = std::thread::scope(|s| {
        let (done, finished) = mpsc::channel();
        let (c, path) = (&c, &path);
        s.spawn(move || {
            let _ = done.send(read_merged(c, path));
        });
        if let Ok(r) = finished.recv_timeout(Duration::from_secs(1)) {
            drop(taken);
            panic!(
                "read_merged returned while the test had the lock exclusively: {:?}",
                r.map(|_| "an archive")
            );
        }
        drop(taken);
        finished.recv().expect("read_merged's result")
    });
    let a = read
        .unwrap_or_else(|err| panic!("read_merged failed once the test released the lock: {err}"));
    let (got, want) = (
        section_lines(&a.archive().sections),
        section_lines(&loop_merged()),
    );
    assert!(
        got == want,
        "once the test released the lock, the merged sections are:\n{got}\nwant:\n{want}"
    );
}

/// read_merged lists the archive's corpus directory under the corpus
/// root's lock alone, so it sees the directory as a writer that had the
/// lock left it, and lists it once: while the test has the lock
/// exclusively, with a temp file in the directory, as snapshot's write of
/// an archive leaves while it has the lock, and a directory the run
/// refuses, extra.txtar, read_merged is still running a second later, and
/// returns the merged archive once the test removes them and releases the
/// lock. Go: TestReadMergedListsUnderLock.
#[test]
fn test_read_merged_lists_under_lock() {
    let t = Temps::default();
    let (c, path) = merged_corpus(&t);
    let taken =
        rootlock::exclusive(&introot::lock_in(&c.dir())).unwrap_or_else(|err| panic!("{err}"));
    let tmp = join(
        &jenny::fs::dir(&path),
        &format!("{}loop.txtar-1", tempwrite::PREFIX),
    );
    write_file(&tmp, loop_archive().as_bytes());
    let extra = join(&jenny::fs::dir(&path), "extra.txtar");
    std::fs::create_dir(&extra).unwrap_or_else(|err| panic!("{err}"));
    let read = std::thread::scope(|s| {
        let (done, finished) = mpsc::channel();
        let (c, path) = (&c, &path);
        s.spawn(move || {
            let _ = done.send(read_merged(c, path));
        });
        if let Ok(r) = finished.recv_timeout(Duration::from_secs(1)) {
            drop(taken);
            panic!(
                "read_merged returned while the test had the lock exclusively, with a write's temp file and extra.txtar in the corpus's directory: {:?}",
                r.map(|_| "an archive")
            );
        }
        std::fs::remove_file(&tmp).unwrap_or_else(|err| panic!("{err}"));
        std::fs::remove_dir(&extra).unwrap_or_else(|err| panic!("{err}"));
        drop(taken);
        finished.recv().expect("read_merged's result")
    });
    let a = read.unwrap_or_else(|err| {
        panic!(
            "read_merged failed once the test removed the temp file and extra.txtar and released the lock: {err}"
        )
    });
    let (got, want) = (
        section_lines(&a.archive().sections),
        section_lines(&loop_merged()),
    );
    assert!(
        got == want,
        "once the test released the lock, the merged sections are:\n{got}\nwant:\n{want}"
    );
}

/// A corpus root whose `testdata/` is a symbolic link fails read_merged
/// with the run's message before it takes the corpus root's lock, whose
/// file is in `testdata/`: no lock file is left where the link links to,
/// outside the repository. The archive's path through the link's target,
/// as canonicalize gives it, fails with the same message, and so does a
/// path unrelated to the corpus root, in a corpus no registry declares;
/// and where the link links to nothing, it fails with the same message, not
/// on the lock. Go: TestReadMergedLinkedTestdata.
#[test]
fn test_read_merged_linked_testdata() {
    const WANT: &str = "corp/testdata is a symbolic link, and a corpus root's testdata/ is a directory that holds none.\nRemove it, or replace it with a copy of what it names, if it names anything.";
    let t = Temps::default();
    let (c, path) = merged_corpus(&t);
    let td = join(&c.dir(), "testdata");
    let target = join(&t.dir(), "testdata");
    std::fs::rename(&td, &target).unwrap_or_else(|err| panic!("{err}"));
    std::os::unix::fs::symlink(&target, &td).unwrap_or_else(|err| panic!("{err}"));
    is(&read_merged(&c, &path), WANT);
    let resolved = std::fs::canonicalize(&path).unwrap_or_else(|err| panic!("{err}"));
    is(&read_merged(&c, &resolved.to_string_lossy()), WANT);
    is(
        &read_merged(&c, &join(&t.dir(), "testdata/notes/loop.txtar")),
        WANT,
    );
    let lock = join(&target, jenny::fs::base(&introot::lock_in(&c.dir())));
    assert!(
        osfs::lstat(&lock).is_err_and(|err| err.is_not_exist()),
        "read_merged leaves a lock file where the corpus root's testdata/ links to, {lock}"
    );
    std::fs::remove_dir_all(&target).unwrap_or_else(|err| panic!("{err}"));
    is(&read_merged(&c, &path), WANT);
}

/// An archive's path through a symbolic link to the corpus root's
/// `testdata/`, from outside the corpus root, names an archive in a
/// corpus's directory under it, so read_merged reads it as it reads the
/// archive's own path; and where the archive has problems of form, or is
/// in a corpus no registry declares, read_merged's message on the path
/// through the link names it as its message on the archive's own path
/// does, by its path from `c`'s workspace root. Go:
/// TestReadMergedThroughLink.
#[test]
fn test_read_merged_through_link() {
    let t = Temps::default();
    let (c, path) = merged_corpus(&t);
    let alias = join(&t.dir(), "testdata");
    std::os::unix::fs::symlink(join(&c.dir(), "testdata"), &alias)
        .unwrap_or_else(|err| panic!("{err}"));
    let through = join(&alias, "sheet/loop.txtar");
    let a = read_merged(&c, &through).unwrap_or_else(|err| panic!("{err}"));
    let own = read_merged(&c, &path).unwrap_or_else(|err| panic!("{err}"));
    let (got, want) = (
        section_lines(&a.archive().sections),
        section_lines(&own.archive().sections),
    );
    assert!(
        got == want && a.archive().comment == own.archive().comment,
        "through the link, read_merged reads:\n{got}\nwant what it reads by the archive's own path:\n{want}"
    );
    write_file(
        &path,
        format!("{}-- notes --\nx\n", loop_archive()).as_bytes(),
    );
    const NAMED: &str = "corp/testdata/sheet/loop.txtar has problems of form";
    let own_err = match read_merged(&c, &path) {
        Err(err) if err.to_string().starts_with(NAMED) => err.to_string(),
        got => panic!(
            "by the archive's own path, read_merged gives {:?}\nwant an error that starts:\n{NAMED}",
            got.map(|_| "an archive")
        ),
    };
    is(&read_merged(&c, &through), &own_err);
    let notes = join(&c.dir(), "testdata/notes/loop.txtar");
    write_file(&notes, loop_archive().as_bytes());
    const UNDECLARED: &str = "no registry of the corpus root corp declares the directory testdata/notes/, as a corpus type's directory or the corpus of a suite over the raw input, so no update writes the files of corp/testdata/notes/loop.txtar.";
    let own_err = match read_merged(&c, &notes) {
        Err(err) if err.to_string().starts_with(UNDECLARED) => err.to_string(),
        got => panic!(
            "by the archive's own path, read_merged gives {:?}\nwant an error that starts:\n{UNDECLARED}",
            got.map(|_| "an archive")
        ),
    };
    is(
        &read_merged(&c, &join(&alias, "notes/loop.txtar")),
        &own_err,
    );
}

/// [`subtree::read_archive`] reads the archive from the corpus's directory
/// it lists, under the lock. A file of the archive's name in another
/// directory, which passes every check before that read, fails it, with a
/// message that names the file and the corpus's directory, and so does a
/// path in a directory that doesn't exist; a path through a symbolic link
/// to the corpus's directory names the archive in it, which read_archive
/// reads as it reads the archive's own path; and with the corpus's
/// directory gone, the archive's own path gets the message on a missing
/// archive, of which [`jenny::Error::is_not_exist`] is true. Go:
/// TestReadArchiveCorpusDir.
#[test]
fn test_read_archive_corpus_dir() {
    let t = Temps::default();
    let (c, path) = merged_corpus(&t);
    let read = |file: &str| {
        subtree::read_archive(
            &c.dir(),
            "sheet",
            "loop",
            file,
            &c.corpus_root().named(),
            c.workspace(),
        )
    };
    let elsewhere = join(&t.dir(), "sheet/loop.txtar");
    write_file(&elsewhere, loop_archive().as_bytes());
    let got = read(&elsewhere);
    assert!(
        got.is_err(),
        "read_archive reads {elsewhere}, in no corpus's directory"
    );
    const NOT_IN: &str = " isn't in corp/testdata/sheet/, the directory of its corpus under the corpus root corp.\nName the archive by its path in that directory.";
    is(
        &got,
        &format!("{}{NOT_IN}", introot::rel(c.workspace(), &elsewhere)),
    );
    let nowhere = join(&t.dir(), "gone/sheet/loop.txtar");
    is(
        &read(&nowhere),
        &format!("{}{NOT_IN}", introot::rel(c.workspace(), &nowhere)),
    );
    let alias = join(&t.dir(), "sheet");
    std::os::unix::fs::symlink(jenny::fs::dir(&path), &alias).unwrap_or_else(|err| panic!("{err}"));
    let a = read(&join(&alias, "loop.txtar")).unwrap_or_else(|err| panic!("{err}"));
    let own = read(&path).unwrap_or_else(|err| panic!("{err}"));
    let (got, want) = (
        section_lines(&a.archive().sections),
        section_lines(&own.archive().sections),
    );
    assert!(
        got == want && a.archive().comment == own.archive().comment,
        "through the link, read_archive reads:\n{got}\nwant what it reads by the archive's own path:\n{want}"
    );
    std::fs::remove_dir_all(jenny::fs::dir(&path)).unwrap_or_else(|err| panic!("{err}"));
    let got = read(&path);
    is(
        &got,
        "reading corp/testdata/sheet/loop.txtar: no such file or directory.\nName an archive that exists, and that can be read.",
    );
    assert!(
        got.is_err_and(|err| err.is_not_exist()),
        "is_not_exist is false of read_archive's error"
    );
}

/// read_merged's error on a path with no archive is the message on a
/// missing archive, which names the path from `c`'s workspace root and no
/// path on disk, and wraps the error that says so, so that
/// [`jenny::Error::is_not_exist`] is true of it: where the file is missing
/// from the corpus's directory, and where a directory on the way to it is
/// missing, as the corpus's directory, `c`'s `testdata/`, or directories of
/// a path outside `c`. is_not_exist is false of its error on a failure of
/// another kind, though no archive is at the path: in the directory of a
/// corpus no registry declares, or where a dangling symbolic link is in the
/// archive's place. Each case has a corpus of its own. Go:
/// TestReadMergedNotExist.
#[test]
fn test_read_merged_not_exist() {
    const MISSING: &str =
        ": no such file or directory.\nName an archive that exists, and that can be read.";
    // Each case changes c, whose archive is at path, and returns the path
    // read_merged is given.
    type Change = fn(&Temps, &Corpus, &str) -> String;
    let table: Vec<(&str, Change, bool)> = vec![
        (
            "no archive in the corpus's directory",
            |_, _, path| join(&jenny::fs::dir(path), "gone.txtar"),
            true,
        ),
        (
            "a corpus no registry declares",
            |_, c, _| {
                let dir = join(&c.dir(), "testdata/notes");
                std::fs::create_dir(&dir).unwrap_or_else(|err| panic!("{err}"));
                join(&dir, "gone.txtar")
            },
            false,
        ),
        (
            "a dangling symbolic link in the archive's place",
            |_, _, path| {
                let p = join(&jenny::fs::dir(path), "dangling.txtar");
                std::os::unix::fs::symlink("dangling.gone", &p)
                    .unwrap_or_else(|err| panic!("{err}"));
                p
            },
            false,
        ),
        (
            "a path outside c whose directories are missing",
            |t, _, _| join(&t.dir(), "gone/testdata/sheet/loop.txtar"),
            true,
        ),
        (
            "no corpus's directory",
            |_, _, path| {
                std::fs::remove_dir_all(jenny::fs::dir(path)).unwrap_or_else(|err| panic!("{err}"));
                path.to_owned()
            },
            true,
        ),
        (
            "no testdata/ in c",
            |_, c, path| {
                std::fs::remove_dir_all(join(&c.dir(), "testdata"))
                    .unwrap_or_else(|err| panic!("{err}"));
                path.to_owned()
            },
            true,
        ),
    ];
    let mut failed = Vec::new();
    for (name, change, want) in table {
        let t = Temps::default();
        let (c, path) = merged_corpus(&t);
        let p = change(&t, &c, &path);
        match read_merged(&c, &p) {
            Ok(_) => failed.push(format!(
                "{name}: read_merged reads an archive where there is none"
            )),
            Err(err) if err.is_not_exist() != want => failed.push(format!(
                "{name}: is_not_exist is {}, want {want}, for the error:\n{err}",
                err.is_not_exist()
            )),
            Err(err) => {
                let msg = format!("reading {}{MISSING}", introot::rel(c.workspace(), &p));
                if want && err.to_string() != msg {
                    failed.push(format!(
                        "{name}: the error is:\n{err}\nwant the message on a missing archive:\n{msg}"
                    ));
                }
            }
        }
    }
    assert!(failed.is_empty(), "{}", failed.join("\n"));
}

/// read_merged reads the registries under the corpus root's lock too,
/// after the update that has it exclusively releases it: a registry the run
/// refuses, written while the test has the lock and read_merged waits for
/// it, fails read_merged once the test releases the lock. Go:
/// TestReadMergedRegistriesLock.
#[test]
fn test_read_merged_registries_lock() {
    let t = Temps::default();
    let (c, path) = merged_corpus(&t);
    let taken =
        rootlock::exclusive(&introot::lock_in(&c.dir())).unwrap_or_else(|err| panic!("{err}"));
    let read = std::thread::scope(|s| {
        let (done, finished) = mpsc::channel();
        let (c, path) = (&c, &path);
        s.spawn(move || {
            let _ = done.send(read_merged(c, path));
        });
        if let Ok(r) = finished.recv_timeout(Duration::from_secs(1)) {
            drop(taken);
            panic!(
                "read_merged returned while the test had the lock exclusively: {:?}",
                r.map(|_| "an archive")
            );
        }
        write_registry_of(
            &join(c.workspace(), "gone"),
            "corp",
            &Registry {
                types: vec![sheet_type(sheet_type_name(), Vec::new())],
                ..Registry::default()
            },
            false,
        );
        drop(taken);
        finished.recv().expect("read_merged's result")
    });
    const WANT: &str =
        "testdata/hypercase/rust/gone/registry.json is a registry, and its test file patterns";
    match read {
        Err(err) if err.to_string().starts_with(WANT) => {}
        got => panic!(
            "once the test released the lock, read_merged gives {:?}, want the refusal of the registry written while read_merged waited, which starts:\n{WANT}",
            got.map(|_| "an archive")
        ),
    }
}

/// An update writes its package's registry outside the corpus root's lock,
/// then takes the lock to rewrite the packed files, so a read between the
/// two finds the new registry beside the old packed file. Where the update
/// drops a suite, as the Go package's registry here drops evaluate,
/// read_merged fails on the suite's members, which the update is about to
/// remove, as members no update writes. The test records today's message:
/// hypercase#310 tracks the update's write of its registry outside the
/// corpus root's lock. Go: TestReadMergedMidUpdate.
#[test]
fn test_read_merged_mid_update() {
    let t = Temps::default();
    let (c, path) = merged_corpus(&t);
    let reg = Registry {
        suites: Vec::new(),
        ..go_registry()
    };
    write_file(
        &join(
            c.workspace(),
            &registry::path_of(LANG.go, &must_package("r")),
        ),
        &reg.marshal(),
    );
    const WANT: &str = "testdata/hypercase/go/r/sheet/loop.hypercase/out/evaluate/error.txt is a member no update writes, by what the registries say.\nDelete it, or run hypercase strip, which removes it.\n\
        testdata/hypercase/go/r/sheet/loop.hypercase/out/evaluate/failure is a member no update writes, by what the registries say.\nDelete it, or run hypercase strip, which removes it.\n\
        testdata/hypercase/go/r/sheet/loop.hypercase/out/evaluate/outcome is a member no update writes, by what the registries say.\nDelete it, or run hypercase strip, which removes it.";
    match read_merged(&c, &path) {
        Err(err) if err.to_string() == WANT => {}
        got => panic!(
            "read_merged gives {:?}, want:\n{WANT}",
            got.map(|_| "an archive")
        ),
    }
}

/// A change to the fixture, given the corpus root and the archive's path,
/// which returns the path to read.
type Change = fn(&Corpus, &str) -> String;

/// read_merged returns no archive, and the run's message where a run fails,
/// wherever a run would fail or no update writes the archive's files: a
/// registry the run refuses, as stale or for git's conflict markers;
/// registries that disagree; a language none of whose registries records
/// the root-package check; a symbolic link in place of the archive, of its
/// corpus's directory or of `testdata/`, dangling or not; an entry of the
/// corpus's directory that is no archive, as a directory in the archive's
/// place, or a temp file, which no write the lock lets run can be making; a
/// packed file that can't be read, or that has git's
/// conflict markers; a symbolic link in a harness directory; a member of a
/// packed file no update writes, by the registries, a perturbation's
/// declined member that isn't UTF-8 among them; an archive outside a
/// corpus's directory, or none; a corpus root no registry names; a corpus
/// no registry declares; an archive with problems of form; and an archive
/// that, merged with its packed files, has problems of form, as where one
/// member's file is another's directory. A message names a registry and a
/// member by its path from the workspace root, and a packed file that can't
/// be read by its path from the top. Go: TestReadMergedRefuses.
#[test]
fn test_read_merged_refuses() {
    const ARCHIVE_PATH: &str = "corp/testdata/sheet/loop.txtar";
    let own_dir = || registry::dir_of(LANG.rust, &introot::top_dir());
    let procedure = conflict::PROCEDURE;
    let table: Vec<(&str, Change, String)> = vec![
        (
            "a stale registry",
            |c, path| {
                let pkg = join(c.workspace(), "gone");
                write_registry_of(
                    &pkg,
                    "corp",
                    &Registry {
                        types: vec![sheet_type(sheet_type_name(), Vec::new())],
                        ..Registry::default()
                    },
                    false,
                );
                path.to_owned()
            },
            "testdata/hypercase/rust/gone/registry.json is a registry, and its test file patterns, tests/[^.]*.rs and tests/[^.]*/main.rs, match no regular file, or link to one, in its package's directory, so no test compares it with what the package registers.\nDelete its harness directory, testdata/hypercase/rust/gone/, or restore its package's tests.".to_owned(),
        ),
        (
            "a registry with git's conflict markers",
            |c, path| {
                let p = join(c.workspace(), &registry::path_of(LANG.rust, &introot::top_dir()));
                let data = read_file(&p);
                write_file(&p, &[b"<<<<<<< HEAD\n=======\n>>>>>>> main\n".as_slice(), &data].concat());
                path.to_owned()
            },
            format!("testdata/hypercase/rust/_top/registry.json has git's conflict markers at byte 0. {procedure}"),
        ),
        (
            "registries that disagree",
            |c, path| {
                write_registry_of(
                    &join(c.workspace(), "other"),
                    "corp",
                    &Registry {
                        flaws: vec![registry::Flaw {
                            name: "circular".to_owned(),
                            description: "Another.".to_owned(),
                        }],
                        types: vec![sheet_type(sheet_type_name(), Vec::new())],
                        ..Registry::default()
                    },
                    true,
                );
                path.to_owned()
            },
            "the registries of the corpus root corp disagree: ".to_owned(),
        ),
        (
            "a language with no root-package check",
            |c, path| {
                let p = join(c.workspace(), &registry::path_of(LANG.go, &must_package("r")));
                let mut g = registry::parse(&read_file(&p)).unwrap_or_else(|err| panic!("{err}"));
                g.root_package = false;
                write_file(&p, &g.marshal());
                path.to_owned()
            },
            "for the corpus root corp, no go registry records a root-package check, so no run of that language reports what no test there owns. A corpus root has a root package in each language whose tests run over it.\nRegister the root-package check in one go package over the corpus root, then run that package's update, which records the check in its registry.".to_owned(),
        ),
        (
            "a packed file that can't be read",
            |c, path| {
                let dir = registry::dir_of(LANG.rust, &introot::top_dir());
                write_file(&packed_path(c.workspace(), &dir), b"== out/evaluate/outcome 9 ==\nfailed\n");
                path.to_owned()
            },
            format!("reading the files of {ARCHIVE_PATH} in the harness directories: {}/sheet/loop.hypercase, at byte 0: the member out/evaluate/outcome has 9 bytes by its header, which run past the end of the file, 7 bytes on", own_dir()),
        ),
        (
            "a packed file with git's conflict markers",
            |c, path| {
                let dir = registry::dir_of(LANG.rust, &introot::top_dir());
                write_file(
                    &packed_path(c.workspace(), &dir),
                    b"== out/evaluate/outcome 7 ==\n<<<<<<< HEAD\nfailed\n=======\npassed\n>>>>>>> main\n\n",
                );
                path.to_owned()
            },
            format!("reading the files of {ARCHIVE_PATH} in the harness directories: {}/sheet/loop.hypercase has git's conflict markers at byte 29. {procedure}", own_dir()),
        ),
        (
            "a symbolic link in a harness directory",
            |c, path| {
                let dir = registry::dir_of(LANG.rust, &introot::top_dir());
                let p = packed_path(c.workspace(), &dir);
                std::fs::rename(&p, format!("{p}.real")).unwrap_or_else(|err| panic!("{err}"));
                std::os::unix::fs::symlink(format!("{}.real", jenny::fs::base(&p)), &p)
                    .unwrap_or_else(|err| panic!("{err}"));
                path.to_owned()
            },
            format!("reading the files of {ARCHIVE_PATH} in the harness directories: {}/sheet/loop.hypercase is a symbolic link, and a revision's tree has no files under a link, so only a reader of the files on disk would find what it links to", own_dir()),
        ),
        (
            "an archive that is a symbolic link",
            |c, path| {
                std::fs::rename(path, join(&c.dir(), "loop.real")).unwrap_or_else(|err| panic!("{err}"));
                std::os::unix::fs::symlink("../../loop.real", path).unwrap_or_else(|err| panic!("{err}"));
                path.to_owned()
            },
            format!("testdata/ holds no symbolic links: {ARCHIVE_PATH} is one.\nRemove it, or replace it with a copy of what it names, if it names anything."),
        ),
        (
            "a corpus directory that is a symbolic link",
            |c, path| {
                let dir = jenny::fs::dir(path);
                std::fs::rename(&dir, join(&c.dir(), "sheet.real")).unwrap_or_else(|err| panic!("{err}"));
                std::os::unix::fs::symlink("../sheet.real", &dir).unwrap_or_else(|err| panic!("{err}"));
                path.to_owned()
            },
            "testdata/ holds no symbolic links: corp/testdata/sheet is one.\nRemove it, or replace it with a copy of what it names, if it names anything.".to_owned(),
        ),
        (
            "a testdata/ that is a symbolic link",
            |c, path| {
                let td = join(&c.dir(), "testdata");
                std::fs::rename(&td, join(&c.dir(), "testdata.real")).unwrap_or_else(|err| panic!("{err}"));
                std::os::unix::fs::symlink("testdata.real", &td).unwrap_or_else(|err| panic!("{err}"));
                path.to_owned()
            },
            "corp/testdata is a symbolic link, and a corpus root's testdata/ is a directory that holds none.\nRemove it, or replace it with a copy of what it names, if it names anything.".to_owned(),
        ),
        (
            "an entry of the corpus's directory that is no archive",
            |_, path| {
                std::fs::create_dir(join(&jenny::fs::dir(path), "extra.txtar")).unwrap_or_else(|err| panic!("{err}"));
                path.to_owned()
            },
            "corp/testdata/sheet/extra.txtar is no archive a run reads: it is a directory, and an archive is a regular file directly in its corpus's directory.\nMove it out of the corpus's directory, or delete it.".to_owned(),
        ),
        (
            "an archive that is a dangling symbolic link",
            |_, path| {
                std::fs::remove_file(path).unwrap_or_else(|err| panic!("{err}"));
                std::os::unix::fs::symlink("loop.gone", path).unwrap_or_else(|err| panic!("{err}"));
                path.to_owned()
            },
            format!("testdata/ holds no symbolic links: {ARCHIVE_PATH} is one.\nRemove it, or replace it with a copy of what it names, if it names anything."),
        ),
        (
            "a testdata/ that is a dangling symbolic link",
            |c, path| {
                let td = join(&c.dir(), "testdata");
                std::fs::remove_dir_all(&td).unwrap_or_else(|err| panic!("{err}"));
                std::os::unix::fs::symlink("testdata.gone", &td).unwrap_or_else(|err| panic!("{err}"));
                path.to_owned()
            },
            "corp/testdata is a symbolic link, and a corpus root's testdata/ is a directory that holds none.\nRemove it, or replace it with a copy of what it names, if it names anything.".to_owned(),
        ),
        (
            "a directory in the archive's place",
            |_, path| {
                std::fs::remove_file(path).unwrap_or_else(|err| panic!("{err}"));
                std::fs::create_dir(path).unwrap_or_else(|err| panic!("{err}"));
                path.to_owned()
            },
            format!("{ARCHIVE_PATH} is no archive a run reads: it is a directory, and an archive is a regular file directly in its corpus's directory.\nMove it out of the corpus's directory, or delete it."),
        ),
        (
            "a temp file in the corpus's directory",
            |_, path| {
                write_file(&join(&jenny::fs::dir(path), &format!("{}loop.txtar-1", tempwrite::PREFIX)), loop_archive().as_bytes());
                path.to_owned()
            },
            format!("corp/testdata/sheet/{}loop.txtar-1 is a temp file left by a write that was cut short.\nDelete it.", tempwrite::PREFIX),
        ),
        (
            "a member no update writes",
            |c, path| {
                let dir = registry::dir_of(LANG.rust, &introot::top_dir());
                write_packed(c.workspace(), &dir, &with(LOOP_OWN, "out/format/outcome", b"passed\n"));
                path.to_owned()
            },
            format!("{}/sheet/loop.hypercase/out/format/outcome is a member no update writes, by what the registries say.\nDelete it, or run hypercase strip, which removes it.", own_dir()),
        ),
        (
            "a declined member that isn't UTF-8",
            |c, path| {
                let dir = registry::dir_of(LANG.rust, &introot::top_dir());
                write_packed(c.workspace(), &dir, &with(LOOP_OWN, "perturbation/emptied/declined", b"the base states circular \xff\n"));
                path.to_owned()
            },
            format!("{}/sheet/loop.hypercase/perturbation/emptied/declined is a perturbation's declined member, and its bytes aren't UTF-8: a declined member says, in text, why the perturbation declines the base.\nDelete it, or run hypercase strip, which removes it.", own_dir()),
        ),
        (
            "a member's file that is another's directory",
            |c, path| {
                let dir = registry::dir_of(LANG.rust, &introot::top_dir());
                write_packed(c.workspace(), &dir, &with(LOOP_OWN, "out/evaluate/error.txt/x", b"x\n"));
                path.to_owned()
            },
            format!("{ARCHIVE_PATH}, merged with its packed files, has problems of form:\n  out/evaluate/rust/error.txt: it is also the directory of out/evaluate/rust/error.txt/x\nFix the packed files by hand."),
        ),
        (
            "an archive outside a corpus's directory",
            |c, _| {
                let p = join(c.workspace(), "testdata/sheet/loop.txtar");
                write_file(&p, loop_archive().as_bytes());
                p
            },
            "isn't in a corpus's directory under ".to_owned(),
        ),
        (
            "no archive",
            |_, path| join(&jenny::fs::dir(path), "gone.txtar"),
            "gone.txtar: no such file or directory.\nName an archive that exists, and that can be read.".to_owned(),
        ),
        (
            "a corpus no registry declares",
            |c, _| {
                let p = join(&c.dir(), "testdata/notes/loop.txtar");
                write_file(&p, loop_archive().as_bytes());
                p
            },
            "no registry of the corpus root corp declares the directory testdata/notes/, as a corpus type's directory or the corpus of a suite over the raw input, so no update writes the files of corp/testdata/notes/loop.txtar.\nName an archive of a corpus that a package of the corpus root registers.".to_owned(),
        ),
        (
            "an archive with problems of form",
            |_, path| {
                write_file(path, format!("{}-- notes --\nx\n", loop_archive()).as_bytes());
                path.to_owned()
            },
            format!("{ARCHIVE_PATH} has problems of form, so none of its cases run, and no update writes their files:\n  notes: "),
        ),
    ];
    let mut failed = Vec::new();
    for (name, change, want) in table {
        let t = Temps::default();
        let (c, path) = merged_corpus(&t);
        let got = read_merged(&c, &change(&c, &path));
        match got {
            Err(err) if err.to_string().contains(&want) => {}
            got => failed.push(format!(
                "{name}: read_merged gives {:?}\nwant no archive, and an error containing:\n{want}",
                got.map(|_| "an archive")
            )),
        }
    }
    assert!(failed.is_empty(), "{}", failed.join("\n"));
}

/// A corpus root no registry names has no file an update writes, so
/// read_merged refuses it, saying to run the updates, and leaves no lock
/// file in it; and so does a corpus root in no git repository. Go:
/// TestReadMergedNoRegistry.
#[test]
fn test_read_merged_no_registry() {
    let t = Temps::default();
    let module = new_bare_module(&t);
    let c = corpus_in(&module, "corp");
    let path = join(&c.dir(), "testdata/sheet/loop.txtar");
    write_file(&path, loop_archive().as_bytes());
    is(
        &read_merged(&c, &path),
        "no registry names the corpus root corp as its corpus root, so no update writes the files of corp/testdata/sheet/loop.txtar.\nRun the update of each package whose tests read the archive: it writes the package's registry, then the archive's files.",
    );
    let lock = introot::lock_in(&c.dir());
    assert!(
        osfs::lstat(&lock).is_err_and(|err| err.is_not_exist()),
        "read_merged of a corpus root no registry names leaves its lock file {lock}"
    );

    std::fs::remove_dir(join(&module, ".git")).unwrap_or_else(|err| panic!("{err}"));
    gittest::in_no_repo(&module);
    fails(
        read_merged(&c, &path),
        &[
            "the corpus root corp has no registry: no directory, from ",
            "so it is in no git repository, and a repository's registries are at its top, so no update writes the files of corp/testdata/sheet/loop.txtar.",
        ],
    );
    match read_merged(&Corpus::default(), &path) {
        Err(err)
            if err
                .to_string()
                .starts_with("ReadMerged was given no corpus root.") => {}
        got => panic!(
            "read_merged of no corpus root gives {:?}",
            got.map(|_| "an archive")
        ),
    }
}

/// Each section's name and bytes, escaped, a line each. Go: sectionLines.
fn section_lines(ss: &[Section]) -> String {
    ss.iter()
        .map(|s| format!("{} \"{}\"\n", s.name, s.data.escape_ascii()))
        .collect()
}

/// The archive's variants, by their inputs' names. Go: variantNames.
fn variant_names(a: &CheckedArchive) -> Vec<String> {
    a.variants().iter().map(|v| v.id.to_string()).collect()
}

/// Each mark, a line each, sorted. Go: markLines.
fn mark_lines(m: &BTreeMap<Case, Mark>) -> String {
    let mut lines: Vec<String> = m
        .iter()
        .map(|(c, mk)| {
            format!(
                "{} {}: {} {}:{} {}",
                c.input,
                c.test,
                mk.input,
                mk.gaps,
                mk.line,
                String::from_utf8_lossy(&mk.text)
            )
        })
        .collect();
    lines.sort();
    lines.join("\n")
}
