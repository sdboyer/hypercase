// Ported from github.com/sdboyer/hypercase/snapshot/rewrite_test.go (8359db6).
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::{Arc, Mutex, mpsc};

use jenny::fs::FileMode;

use super::create_test::dirs;
use super::helpers_test::{
    Temps, UPDATE_VAR, absent, corpus, corpus_in, fails, is_child, join, new_bare_module,
    new_format_value, project, read_file, rerun, same, sheet_format, twice, write_file,
};
use super::{load, rewrite_inputs};
use crate::archive::{self, LOCK_FILE, Section};
use crate::internal::{hooks, osfs};
use crate::root::Corpus;

/// The one section `name`, holding `data`. Go: section.
pub(super) fn section(name: &str, data: &str) -> Vec<Section> {
    vec![Section {
        name: name.to_owned(),
        data: data.as_bytes().to_vec(),
    }]
}

/// twice with one section's bytes replaced, as text. Go: replaced.
#[track_caller]
fn replaced(name: &str, old: &str, new: &str) -> Vec<u8> {
    let marker = format!("-- {name} --\n");
    let data = String::from_utf8(twice()).expect("twice is text");
    let from = format!("{marker}{old}");
    assert!(data.contains(&from), "twice has no {name} holding {old:?}");
    data.replacen(&from, &format!("{marker}{new}"), 1)
        .into_bytes()
}

/// rewrite_inputs replaces a base section, and every other byte of the
/// archive is as it was: the comment, the flaws and gaps sections, the
/// other inputs and the variants, each in its place. Go: TestRewriteBase.
#[test]
fn test_rewrite_base() {
    let t = Temps::default();
    let (corp, path) = corpus(&t);
    rewrite_inputs(&corp, &project(), &path, "", &section("in/sheet/B1", "4\n"))
        .unwrap_or_else(|err| panic!("{err}"));
    same(&path, &replaced("in/sheet/B1", "3\n", "4\n"));
}

/// rewrite_inputs on cycle replaces variant/cycle/in/sheet/B1, passed as
/// in/sheet/B1, and the base's in/sheet/B1 is as it was. Go:
/// TestRewriteVariant.
#[test]
fn test_rewrite_variant() {
    let t = Temps::default();
    let (corp, path) = corpus(&t);
    rewrite_inputs(
        &corp,
        &project(),
        &path,
        "cycle",
        &section("in/sheet/B1", "=C1\n"),
    )
    .unwrap_or_else(|err| panic!("{err}"));
    same(
        &path,
        &replaced("variant/cycle/in/sheet/B1", "=A1\n", "=C1\n"),
    );
}

/// A name the archive lacks, one outside in/, one passed twice, a variant
/// the archive lacks, a perturbation's variant, whose inputs are in the top
/// package's harness directory, which rewrite_inputs doesn't read, content
/// with a line shaped like a section marker, a rewrite that leaves the
/// archive with a problem of form, no sections, an archive
/// outside the corpus root, the path and the variant swapped either way,
/// no corpus root, a path under the corpus root with no archive to read,
/// or a directory there, and an archive in testdata/checks/ or in a
/// directory whose name breaks the naming rule: each fails, naming it, and
/// the archive is byte-identical. Go: TestRewriteRefuses.
#[test]
fn test_rewrite_refuses() {
    let t = Temps::default();
    let (corp, path) = corpus(&t);
    write_file(
        &join(
            corp.workspace(),
            "testdata/hypercase/rust/_top/sheet/twice.hypercase",
        ),
        b"== perturbation/looped/in/sheet/A1 4 ==\n=A1\n\n",
    );
    let before = read_file(&path);
    let other = new_format_value(&t);
    let twice_b1 = {
        let mut ss = section("in/sheet/B1", "4\n");
        ss.extend(section("in/sheet/B1", "5\n"));
        ss
    };
    let cases: Vec<(&Corpus, &str, Vec<Section>, String)> = vec![
        (
            &corp,
            "",
            section("in/sheet/C1", "1\n"),
            format!("{path} has no section in/sheet/C1"),
        ),
        (
            &corp,
            "cycle",
            section("in/sheet/A1", "1\n"),
            format!("{path} has no section variant/cycle/in/sheet/A1"),
        ),
        (
            &corp,
            "",
            section("flaws", "circular\n"),
            "the section flaws isn't under in/".to_owned(),
        ),
        (
            &corp,
            "cycle",
            section("variant/cycle/in/sheet/B1", "1\n"),
            "the section variant/cycle/in/sheet/B1 isn't under in/".to_owned(),
        ),
        (
            &corp,
            "",
            twice_b1,
            "the section in/sheet/B1 is passed twice".to_owned(),
        ),
        (
            &corp,
            "gone",
            section("in/sheet/B1", "1\n"),
            format!("{path} has no variant/gone/"),
        ),
        (
            &corp,
            "looped",
            section("in/sheet/A1", "=B1\n"),
            format!(
                "{path} has no variant/looped/.\nName one of its hand-written variants: cycle, missing."
            ),
        ),
        (
            &corp,
            "",
            section("in/sheet/B1", "3\n-- in/sheet/C1 --\n4\n"),
            "the section in/sheet/B1 can't be held in an archive: its line 2 is shaped like a section marker".to_owned(),
        ),
        (
            &corp,
            "",
            section("in/sheet/B1", "3"),
            "the section in/sheet/B1 can't be held in an archive: it has no final newline"
                .to_owned(),
        ),
        (
            &corp,
            "",
            Vec::new(),
            format!("there are no sections to rewrite in {path}"),
        ),
        (
            &other,
            "",
            section("in/sheet/B1", "4\n"),
            format!("{path} isn't in a corpus's directory under"),
        ),
    ];
    for (c, variant, sections, want) in &cases {
        fails(
            rewrite_inputs(c, &project(), &path, variant, sections),
            &[want],
        );
        same(&path, &before);
    }
    // The path and the variant swapped: no variant's name is an archive's
    // path.
    fails(
        rewrite_inputs(
            &corp,
            &project(),
            "cycle",
            &path,
            &section("in/sheet/B1", "1\n"),
        ),
        &["cycle: it is not under the corpus root's testdata/"],
    );
    same(&path, &before);
    fails(
        rewrite_inputs(&corp, &project(), "", &path, &section("in/sheet/B1", "1\n")),
        &["the archive's path is empty.\nPass the path of the input's archive."],
    );
    same(&path, &before);
    fails(
        rewrite_inputs(
            &Corpus::default(),
            &project(),
            &path,
            "",
            &section("in/sheet/B1", "4\n"),
        ),
        &["RewriteInputs was given no corpus root.\nFind it with root.Find"],
    );
    same(&path, &before);
    // A path under the corpus root where no archive can be read is refused
    // as such, not as a write that failed.
    let gone = join(&jenny::fs::dir(&path), "gone.txtar");
    fails(
        rewrite_inputs(&corp, &project(), &gone, "", &section("in/sheet/B1", "4\n")),
        &[
            &format!("reading {gone}: "),
            "no such file or directory.\nName an archive that exists, and that can be read.",
        ],
    );
    absent(&gone);
    let dir = join(&jenny::fs::dir(&path), "dir.txtar");
    osfs::mkdir(&dir, FileMode(0o755)).unwrap_or_else(|err| panic!("{err}"));
    fails(
        rewrite_inputs(&corp, &project(), &dir, "", &section("in/sheet/B1", "4\n")),
        &[&format!(
            "{dir} isn't a file, and an archive is one.\nName the input's archive."
        )],
    );
    // An archive in testdata/checks/, or in a directory whose name breaks
    // the naming rule, is no input, and is refused as load refuses it.
    for rel in ["testdata/checks/twice.txtar", "testdata/Grid/twice.txtar"] {
        let p = join(&corp.dir(), rel);
        write_file(&p, &before);
        fails(
            rewrite_inputs(&corp, &project(), &p, "", &section("in/sheet/B1", "4\n")),
            &[&format!("{p}: "), "so no run reads it as an input."],
        );
        same(&p, &before);
    }

    // A variant that only replaces B1, rewritten to hold the base's B1,
    // has the base's input view.
    let four = join(&corp.dir(), "testdata/sheet/four.txtar");
    let data = b"A1 is twice B1.\n-- in/sheet/A1 --\n=B1*2\n-- in/sheet/B1 --\n3\n-- variant/four/about --\nB1 is 4.\n-- variant/four/in/sheet/B1 --\n4\n";
    write_file(&four, data);
    fails(
        rewrite_inputs(
            &corp,
            &project(),
            &four,
            "four",
            &section("in/sheet/B1", "3\n"),
        ),
        &[
            &format!("{four} would have problems of form once rewritten"),
            "variant/four: the variant's input view equals the base's",
        ],
    );
    same(&four, data);
}

/// An archive that isn't in txtar's canonical form, such as one with no
/// final newline, is refused, since the rewrite would change its other
/// bytes too, and it is byte-identical. Go: TestRewriteRefusesUnplaced.
#[test]
fn test_rewrite_refuses_unplaced() {
    let t = Temps::default();
    let (corp, path) = corpus(&t);
    let mut before = twice();
    if before.last() == Some(&b'\n') {
        before.pop();
    }
    write_file(&path, &before);
    fails(
        rewrite_inputs(&corp, &project(), &path, "", &section("in/sheet/B1", "4\n")),
        &[&format!(
            "{path} isn't in txtar's canonical form, so rewriting its inputs would change other bytes too.\nCorrect its form by hand, so that each section's name line reads -- <name> -- and the comment and each section end in a newline, then rewrite the inputs."
        )],
    );
    same(&path, &before);

    let bad = join(&corp.dir(), "testdata/sheet/typo.txtar");
    write_file(&bad, b"A typo.\n-- ni/sheet/A1 --\n1\n");
    fails(
        rewrite_inputs(&corp, &project(), &bad, "", &section("in/sheet/A1", "2\n")),
        &[&format!("{bad} has problems of form")],
    );
}

/// Takes the lock on the lock file at `lock`, as another writer of archives
/// does. Go: lockedfile.OpenFile.
fn take_lock(lock: &str) -> std::io::Result<std::fs::File> {
    use std::os::unix::fs::OpenOptionsExt;
    let f = std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .mode(0o666)
        .open(lock)?;
    f.lock()?;
    Ok(f)
}

/// Observed through the archive's hooks, rewrite_inputs takes the corpus
/// root's lock before it re-reads the archive, and releases it after the
/// rename: another writer of archives, as create or a second
/// rewrite_inputs, that asks for the lock at the re-read gets it only once
/// rewrite_inputs has released it.
/// test_rewrite_rereads_under_the_lock shows the re-read is what it writes
/// from. Go: TestRewriteLocks.
#[test]
fn test_rewrite_locks() {
    let t = Temps::default();
    let (corp, path) = corpus(&t);
    let lock = join(&corp.dir(), &format!("testdata/{LOCK_FILE}"));
    let steps = Arc::new(Mutex::new(Vec::<String>::new()));
    let (held_tx, held_rx) = mpsc::channel::<std::io::Result<std::fs::File>>();
    let st = steps.clone();
    hooks::MODIFY.set(Some(Rc::new(move |step: &str| {
        st.lock()
            .expect("the steps")
            .push(format!("rewrite {step}"));
        if step == "read" {
            let (st, lock, tx) = (st.clone(), lock.clone(), held_tx.clone());
            std::thread::spawn(move || {
                let f = take_lock(&lock);
                st.lock()
                    .expect("the steps")
                    .push("other locked".to_owned());
                let _ = tx.send(f);
            });
        }
    })));
    let r = rewrite_inputs(&corp, &project(), &path, "", &section("in/sheet/B1", "4\n"));
    hooks::MODIFY.set(None);
    r.unwrap_or_else(|err| panic!("{err}"));
    let mut problems = Vec::new();
    match held_rx.recv() {
        Ok(Ok(f)) => drop(f),
        Ok(Err(err)) => problems.push(format!("the other writer's lock: {err}")),
        Err(_) => problems.push("the other writer never took the lock".to_owned()),
    }
    let got = steps.lock().expect("the steps").clone();
    let want = [
        "rewrite lock",
        "rewrite locked",
        "rewrite read",
        "rewrite renamed",
        "rewrite unlock",
        "other locked",
    ];
    if got != want {
        problems.push(format!("the steps ran in the order {got:?}, not {want:?}"));
    }
    assert!(problems.is_empty(), "{}", problems.join("\n"));
}

/// A command reads the archive, another rewrite writes it, then the
/// command's rewrite_inputs runs: the other rewrite's section survives,
/// since rewrite_inputs replaces sections of the archive it re-reads. Go:
/// TestRewriteRereads.
#[test]
fn test_rewrite_rereads() {
    let t = Temps::default();
    let (corp, path) = corpus(&t);
    if let Err(err) = load(&sheet_format(), &path) {
        panic!("{err}");
    }
    to_y9(&corp.dir(), &path).unwrap_or_else(|err| panic!("{err}"));
    rewrite_inputs(&corp, &project(), &path, "", &section("in/sheet/B1", "4\n"))
        .unwrap_or_else(|err| panic!("{err}"));
    same(&path, &rewritten_twice());
}

/// Another rewrite of twice under the corpus root's lock: it rewrites
/// in/sheet/D1 to refer to Y9. Go: toY9.
fn to_y9(dir: &str, path: &str) -> Result<(), jenny::Error> {
    archive::modify(
        &join(dir, &format!("testdata/{LOCK_FILE}")),
        path,
        |a, _| {
            let mut a = a.clone();
            for s in &mut a.sections {
                if s.name == "in/sheet/D1" {
                    s.data = b"=Y9\n".to_vec();
                }
            }
            Ok(Some(a))
        },
    )
}

/// twice with in/sheet/B1 rewritten to 4, and the in/sheet/D1 [`to_y9`]
/// writes. Go: rewrittenTwice.
fn rewritten_twice() -> Vec<u8> {
    let want = String::from_utf8(replaced("in/sheet/B1", "3\n", "4\n")).expect("text");
    want.replacen("-- in/sheet/D1 --\n=Z9\n", "-- in/sheet/D1 --\n=Y9\n", 1)
        .into_bytes()
}

/// Another rewrite that writes the archive once rewrite_inputs has been
/// called, and just before it takes the lock, keeps its section, since
/// rewrite_inputs writes from what it reads under the lock, never from a
/// read before it. Go: TestRewriteRereadsUnderTheLock.
#[test]
fn test_rewrite_rereads_under_the_lock() {
    let t = Temps::default();
    let (corp, path) = corpus(&t);
    let updated = Rc::new(Cell::new(false));
    let uerr: Rc<RefCell<Option<jenny::Error>>> = Rc::new(RefCell::new(None));
    let (u, e, dir, p) = (updated.clone(), uerr.clone(), corp.dir(), path.clone());
    hooks::MODIFY.set(Some(Rc::new(move |step: &str| {
        if step == "lock" && !u.get() {
            u.set(true);
            *e.borrow_mut() = to_y9(&dir, &p).err();
        }
    })));
    let r = rewrite_inputs(&corp, &project(), &path, "", &section("in/sheet/B1", "4\n"));
    hooks::MODIFY.set(None);
    r.unwrap_or_else(|err| panic!("{err}"));
    if !updated.get() || uerr.borrow().is_some() {
        panic!(
            "the other rewrite didn't run before the lock: ran {}, {:?}",
            updated.get(),
            uerr.borrow()
        );
    }
    same(&path, &rewritten_twice());
}

/// rewrite_inputs judges the form of the bytes it parsed the archive from.
/// An archive not in txtar's canonical form when it is read under the lock
/// is refused, though a writer that takes no lock puts the canonical form
/// back before the judging. Go: TestRewriteJudgesWhatItRead.
#[test]
fn test_rewrite_judges_what_it_read() {
    let t = Temps::default();
    let (corp, path) = corpus(&t);
    let mut unplaced = twice();
    if unplaced.last() == Some(&b'\n') {
        unplaced.pop();
    }
    write_file(&path, &unplaced);
    let p = path.clone();
    hooks::MODIFY.set(Some(Rc::new(move |step: &str| {
        if step == "read" {
            write_file(&p, &twice());
        }
    })));
    let r = rewrite_inputs(&corp, &project(), &path, "", &section("in/sheet/B1", "4\n"));
    hooks::MODIFY.set(None);
    fails(r, &[&format!("{path} isn't in txtar's canonical form")]);
    same(&path, &twice());
}

/// The workspace root of the corpus whose archive
/// test_rewrite_during_update's process of its own rewrites.
const MODULE_VAR: &str = "HYPERCASE_SNAPSHOT_MODULE";

/// While the variable the project's update variable names is set,
/// rewrite_inputs fails, naming it, takes no lock, and leaves the archive
/// byte-identical. With it unset, the same call replaces the section, and
/// writes no registry. Setting the variable is the half
/// run in a process of its own, on the corpus this process made. Go:
/// TestRewriteDuringUpdate, which also refuses a project with no
/// UpdateVar, which no UpdateVar is.
#[test]
fn test_rewrite_during_update() {
    if is_child() {
        let module = std::env::var(MODULE_VAR).expect("the corpus's workspace root");
        let corp = corpus_in(&module, "corp");
        let path = join(&corp.dir(), "testdata/sheet/twice.txtar");
        let before = read_file(&path);
        let steps = Rc::new(RefCell::new(Vec::<String>::new()));
        let st = steps.clone();
        hooks::MODIFY.set(Some(Rc::new(move |step: &str| {
            st.borrow_mut().push(step.to_owned());
        })));
        let r = rewrite_inputs(&corp, &project(), &path, "", &section("in/sheet/B1", "4\n"));
        hooks::MODIFY.set(None);
        fails(
            r,
            &[&format!("{UPDATE_VAR} is set, so this may be an update")],
        );
        same(&path, &before);
        absent(&join(&corp.dir(), &format!("testdata/{LOCK_FILE}")));
        let steps = steps.borrow();
        assert!(
            steps.is_empty(),
            "rewrite_inputs took steps {steps:?} during an update"
        );
        return;
    }
    let t = Temps::default();
    let (corp, path) = corpus(&t);
    let registries = dirs(&join(corp.workspace(), "testdata/hypercase"));
    rerun(
        module_path!(),
        "test_rewrite_during_update",
        &[(UPDATE_VAR, "1"), (MODULE_VAR, corp.workspace())],
    );
    rewrite_inputs(&corp, &project(), &path, "", &section("in/sheet/B1", "4\n"))
        .unwrap_or_else(|err| panic!("{err}"));
    same(&path, &replaced("in/sheet/B1", "3\n", "4\n"));
    assert_eq!(
        dirs(&join(corp.workspace(), "testdata/hypercase")),
        registries,
        "the registries rewrite_inputs left"
    );
}

/// rewrite_inputs reads no registry, so it rewrites an input in a workspace
/// that has none, as before a project's first update. Go:
/// TestRewriteNoRegistry.
#[test]
fn test_rewrite_no_registry() {
    let t = Temps::default();
    let module = new_bare_module(&t);
    let path = join(&module, "corp/testdata/sheet/twice.txtar");
    write_file(&path, &twice());
    rewrite_inputs(
        &corpus_in(&module, "corp"),
        &project(),
        &path,
        "",
        &section("in/sheet/B1", "4\n"),
    )
    .unwrap_or_else(|err| panic!("{err}"));
    same(&path, &replaced("in/sheet/B1", "3\n", "4\n"));
}

/// A rewrite_inputs whose write fails after the temp file is written
/// leaves the archive as it was, with no temp file left over, and releases
/// the lock, so the next rewrite completes. Go: TestRewriteFailedWrite.
#[test]
fn test_rewrite_failed_write() {
    let t = Temps::default();
    let (corp, path) = corpus(&t);
    let before = read_file(&path);
    let temp = Rc::new(RefCell::new(String::new()));
    let tp = temp.clone();
    hooks::AFTER_TEMP.set(Some(Rc::new(move |tmp: &str| {
        *tp.borrow_mut() = tmp.to_owned();
        Err(jenny::Error::new("the disk is full"))
    })));
    let r = rewrite_inputs(&corp, &project(), &path, "", &section("in/sheet/B1", "4\n"));
    hooks::AFTER_TEMP.set(None);
    fails(
        r,
        &[&format!(
            "rewriting {path}: the disk is full.\nThe archive is as it was."
        )],
    );
    same(&path, &before);
    let temp = temp.borrow();
    assert!(!temp.is_empty(), "the write made no temp file");
    absent(&temp);
    if let Err(err) = rewrite_inputs(&corp, &project(), &path, "", &section("in/sheet/B1", "4\n")) {
        panic!("the next rewrite failed: {err}");
    }
}
