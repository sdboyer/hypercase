// Ported from github.com/sdboyer/hypercase/archive/lock_test.go (95db1046).
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

use std::cell::Cell;
use std::os::unix::fs::{MetadataExt, PermissionsExt};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::rc::Rc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc;
use std::sync::{Arc, Condvar, Mutex};
use std::thread;
use std::time::Duration;

use super::{LOCK_FILE, create_file, modify, remove_file};
use crate::archive::{Archive, is_temp};
use crate::internal::testutil::TempDir;
use crate::internal::{hooks, osfs};

const WELL_FORMED: &str = "Pancakes for two.
-- in/recipe/pancakes.txt --
serves: 2
flour: 100 g
-- out/scale/card.txt --
serves: 4
flour: 200 g
-- out/scale/empty --
";

/// The well-formed archive in a temp dir, with its path and its corpus
/// root's lock path. Go: modifyFixture.
fn modify_fixture() -> (TempDir, String, String) {
    let dir = TempDir::new();
    let name = dir.join("x.txtar");
    std::fs::write(&name, WELL_FORMED).expect("write the archive");
    let lock = dir.join(LOCK_FILE);
    (dir, name, lock)
}

/// Go: scaled.
fn scaled(a: &Archive, _: &[u8]) -> Result<Option<Archive>, jenny::Error> {
    let mut a = a.clone();
    a.sections[1].data = b"serves: 8\n".to_vec();
    Ok(Some(a))
}

/// The steps the test and the other writer record, in their order.
#[derive(Clone, Default)]
struct Steps(Arc<Mutex<Vec<String>>>);

impl Steps {
    fn record(&self, s: &str) {
        self.0.lock().expect("the steps").push(s.to_owned());
    }

    fn get(&self) -> Vec<String> {
        self.0.lock().expect("the steps").clone()
    }
}

/// Opens the lock file and takes its lock, as another update does, and
/// waits for it. Go: lockedfile.OpenFile(lock, os.O_RDWR|os.O_CREATE,
/// 0o666).
fn take_lock(lock: &str) -> std::fs::File {
    use std::os::unix::fs::OpenOptionsExt;
    let f = std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .mode(0o666)
        .open(lock)
        .expect("open the lock file");
    f.lock().expect("take the lock");
    f
}

fn read(name: &str) -> Vec<u8> {
    std::fs::read(name).unwrap_or_default()
}

fn contains(data: &[u8], s: &[u8]) -> bool {
    data.windows(s.len()).any(|w| w == s)
}

/// Another update, B, that asks for the lock while modify, A, holds it,
/// gets it only after A's rename, and holds it on the file at the lock
/// path, the one every later update opens. Go:
/// TestModifyHoldsTheLockAcrossTheRename.
#[test]
fn test_modify_holds_the_lock_across_the_rename() {
    let (_dir, name, lock) = modify_fixture();
    let steps = Steps::default();
    let (held_tx, held) = mpsc::channel();
    let (s, l) = (steps.clone(), lock.clone());
    hooks::MODIFY.set(Some(Rc::new(move |step: &str| {
        s.record(&format!("A {step}"));
        if step == "read" {
            let (s, l, tx) = (s.clone(), l.clone(), held_tx.clone());
            thread::spawn(move || {
                let f = take_lock(&l);
                s.record("B locked");
                let _ = tx.send(f);
            });
        }
    })));
    let err = modify(&lock, &name, scaled);
    hooks::MODIFY.set(None);
    err.expect("modify");
    let f = held.recv().expect("B's lock");
    assert_eq!(
        steps.get(),
        [
            "A lock",
            "A locked",
            "A read",
            "A renamed",
            "A unlock",
            "B locked"
        ],
        "the order the steps ran in"
    );
    let holds = f.metadata().expect("stat B's file");
    let at_path = std::fs::metadata(&lock).expect("stat the lock path");
    assert!(
        holds.dev() == at_path.dev() && holds.ino() == at_path.ino(),
        "B holds the lock on a file that is no longer at the lock path"
    );
    let data = read(&name);
    assert!(
        contains(&data, b"serves: 8\n"),
        "A's write didn't land:\n{}",
        String::from_utf8_lossy(&data)
    );
}

/// The names of the temp files in `dir`.
fn temps(dir: &str) -> Vec<String> {
    std::fs::read_dir(dir)
        .expect("read the directory")
        .map(|e| {
            e.expect("an entry")
                .file_name()
                .to_str()
                .expect("a UTF-8 name")
                .to_owned()
        })
        .filter(|n| is_temp(n))
        .collect()
}

/// A write that fails after its temp file is written leaves the archive as
/// it was, with no temp file, and releases the lock, so the next update
/// completes. Go: TestModifyFailedWrite.
#[test]
fn test_modify_failed_write() {
    let (dir, name, lock) = modify_fixture();
    hooks::AFTER_TEMP.set(Some(Rc::new(|_: &str| Err(jenny::Error::new("disk full")))));
    let err = modify(&lock, &name, scaled);
    hooks::AFTER_TEMP.set(None);
    assert!(err.is_err(), "modify succeeded, and its write failed");
    let data = read(&name);
    assert!(
        data == WELL_FORMED.as_bytes(),
        "a failed write changed the archive:\n{}",
        String::from_utf8_lossy(&data)
    );
    let left = temps(dir.path());
    assert!(
        left.is_empty(),
        "a failed write left its temp file, {left:?}"
    );
    modify(&lock, &name, scaled).expect("the next update");
    let data = read(&name);
    assert!(
        contains(&data, b"serves: 8\n"),
        "the next update didn't land:\n{}",
        String::from_utf8_lossy(&data)
    );
}

/// modify writes nothing when f returns `None`, an error, or the bytes it
/// read. Go: TestModifyWritesNothing.
#[test]
fn test_modify_writes_nothing() {
    let (_dir, name, lock) = modify_fixture();
    let wrote = Rc::new(Cell::new(false));
    let w = wrote.clone();
    hooks::AFTER_TEMP.set(Some(Rc::new(move |_: &str| {
        w.set(true);
        Ok(())
    })));
    let none = modify(&lock, &name, |_, _| Ok(None));
    let refused = jenny::Error::new("refused");
    let r = refused.clone();
    let err = modify(&lock, &name, move |_, _| Err(r));
    let same = modify(&lock, &name, |a, _| Ok(Some(a.clone())));
    hooks::AFTER_TEMP.set(None);
    none.expect("modify of None");
    assert!(
        err.as_ref().is_err_and(|err| err.same(&refused)),
        "modify returned {err:?}, not f's error"
    );
    same.expect("modify of the archive read");
    assert!(!wrote.get(), "modify wrote a temp file");
}

/// remove_file removes the file while it holds the lock, and another
/// writer, B, that asks for the lock once it is held gets it only after
/// the removal. A file already gone is no error. Go: TestRemoveFile.
#[test]
fn test_remove_file() {
    let (_dir, name, lock) = modify_fixture();
    let steps = Steps::default();
    let (held_tx, held) = mpsc::channel();
    let (s, l, n) = (steps.clone(), lock.clone(), name.clone());
    hooks::MODIFY.set(Some(Rc::new(move |step: &str| {
        s.record(&format!("A {step}"));
        if step == "locked" {
            let (s, l, n, tx) = (s.clone(), l.clone(), n.clone(), held_tx.clone());
            thread::spawn(move || {
                let f = take_lock(&l);
                let gone = osfs::stat(&n).is_err_and(|err| err.is_not_exist());
                s.record(&format!("B locked, the file gone: {gone}"));
                let _ = tx.send(f);
            });
        }
    })));
    let err = remove_file(&lock, &name);
    hooks::MODIFY.set(None);
    err.expect("remove_file");
    drop(held.recv().expect("B's lock"));
    assert_eq!(
        steps.get(),
        [
            "A lock",
            "A locked",
            "A removed",
            "A unlock",
            "B locked, the file gone: true"
        ],
        "the order the steps ran in"
    );
    remove_file(&lock, &name).expect("removing a file already gone");
}

/// Fails unless nothing is at `name`. Go: absentFile.
fn absent_file(name: &str) {
    match osfs::lstat(name) {
        Err(err) if err.is_not_exist() => {}
        got => panic!("{name} is there: {got:?}"),
    }
}

/// Fails if `dir` holds a temp file. Go: noTemps.
fn no_temps(dir: &str) {
    let left = temps(dir);
    assert!(left.is_empty(), "{dir} holds the temp files {left:?}");
}

/// create_file writes a new file of mode 0644, through a temp file it
/// doesn't leave. It refuses a name that exists, a file or a symbolic link
/// whose target is missing, with an error that is ERR_EXIST, leaves what is
/// there as it was, and writes no temp file. Go: TestCreateFile.
#[test]
fn test_create_file() {
    let dir = TempDir::new();
    let lock = dir.join(LOCK_FILE);
    let name = dir.join("new.txtar");
    create_file(&lock, &name, b"An input.\n").expect("create_file");
    let mode = std::fs::metadata(&name)
        .expect("stat the file")
        .permissions()
        .mode()
        & 0o7777;
    assert_eq!(mode, 0o644, "a new file's mode is {mode:o}");
    no_temps(dir.path());
    let wrote = Rc::new(Cell::new(false));
    let w = wrote.clone();
    hooks::AFTER_TEMP.set(Some(Rc::new(move |_: &str| {
        w.set(true);
        Ok(())
    })));
    let over_file = create_file(&lock, &name, b"Another input.\n");
    let dangling = dir.join("dangling.txtar");
    std::os::unix::fs::symlink("missing", &dangling).expect("make a symbolic link");
    let over_link = create_file(&lock, &dangling, b"An input.\n");
    hooks::AFTER_TEMP.set(None);
    assert!(
        over_file.as_ref().is_err_and(|err| err.is_exist()),
        "create_file over an existing file returned {over_file:?}, not ERR_EXIST"
    );
    assert_eq!(
        read(&name),
        b"An input.\n",
        "a refused create_file changed the file"
    );
    assert!(
        over_link.as_ref().is_err_and(|err| err.is_exist()),
        "create_file over a symbolic link whose target is missing returned {over_link:?}, not ERR_EXIST"
    );
    let target = osfs::readlink(&dangling);
    assert!(
        target.as_deref().is_ok_and(|t| t == "missing"),
        "a refused create_file replaced the symbolic link: {target:?}"
    );
    absent_file(&jenny::fs::join(&[dir.path(), "missing"]));
    no_temps(dir.path());
    assert!(!wrote.get(), "a refused create_file wrote a temp file");
}

/// Of eight create_files of one name at once, exactly one writes the file,
/// and each of the others gets ERR_EXIST. Each waits at its "locked" step
/// until all eight have reached it, or for a moment, so create_files that
/// held the lock together would all look for the file before any wrote
/// it. Under the lock, no two are ever there together, and the wait
/// changes nothing. Go: TestCreateFileConcurrent, whose one hook every
/// writer sees; here each writer's thread sets its own.
#[test]
fn test_create_file_concurrent() {
    const N: usize = 8;
    let dir = TempDir::new();
    let lock = dir.join(LOCK_FILE);
    let name = dir.join("new.txtar");
    let arrived = Arc::new(AtomicUsize::new(0));
    let all = Arc::new((Mutex::new(false), Condvar::new()));
    let writers: Vec<_> = (0..N)
        .map(|i| {
            let (lock, name, arrived, all) =
                (lock.clone(), name.clone(), arrived.clone(), all.clone());
            thread::spawn(move || {
                hooks::MODIFY.set(Some(Rc::new(move |step: &str| {
                    if step != "locked" {
                        return;
                    }
                    let (done, cv) = &*all;
                    let mut done = done.lock().expect("the arrivals");
                    if arrived.fetch_add(1, Ordering::SeqCst) + 1 == N {
                        *done = true;
                        cv.notify_all();
                    }
                    let _ = cv
                        .wait_timeout_while(done, Duration::from_millis(20), |done| !*done)
                        .expect("the arrivals");
                })));
                let r = create_file(&lock, &name, format!("writer {i}\n").as_bytes());
                hooks::MODIFY.set(None);
                // Whether it wrote the file, or why not.
                r.map_err(|err| (err.is_exist(), err.to_string()))
            })
        })
        .collect();
    let mut won = None;
    for (i, w) in writers.into_iter().enumerate() {
        match w.join().expect("a writer") {
            Ok(()) => {
                if let Some(won) = won {
                    panic!("writers {won} and {i} both created the file");
                }
                won = Some(i);
            }
            Err((true, _)) => {}
            Err((false, err)) => {
                panic!("writer {i} failed otherwise than with ERR_EXIST: {err}")
            }
        }
    }
    let won = won.expect("a writer that created the file");
    assert_eq!(
        String::from_utf8_lossy(&read(&name)),
        format!("writer {won}\n"),
        "the file holds other than what writer {won} wrote"
    );
    no_temps(dir.path());
}

/// create_file, A, looks for the file and writes it while it holds the
/// lock. Another writer, B, that asks for the lock once A's temp file is
/// written gets it only after A's rename and unlock, and finds the file
/// there. A's hook waits for B to take the lock, or for a moment, so a
/// create_file that wrote without the lock would have B take it before A's
/// rename. Go: TestCreateFileHoldsTheLock.
#[test]
fn test_create_file_holds_the_lock() {
    let dir = TempDir::new();
    let lock = dir.join(LOCK_FILE);
    let name = dir.join("new.txtar");
    let steps = Steps::default();
    let s = steps.clone();
    hooks::MODIFY.set(Some(Rc::new(move |step: &str| {
        s.record(&format!("A {step}"))
    })));
    let (held_tx, held) = mpsc::channel();
    let (s, l, n) = (steps.clone(), lock.clone(), name.clone());
    hooks::AFTER_TEMP.set(Some(Rc::new(move |_: &str| {
        s.record("A wrote its temp file");
        let (b_tx, b_locked) = mpsc::channel();
        let (s, l, n, tx) = (s.clone(), l.clone(), n.clone(), held_tx.clone());
        thread::spawn(move || {
            let f = take_lock(&l);
            let there = osfs::stat(&n).is_ok();
            s.record(&format!("B locked, the file there: {there}"));
            let _ = b_tx.send(());
            let _ = tx.send(f);
        });
        let _ = b_locked.recv_timeout(Duration::from_millis(50));
        Ok(())
    })));
    let err = create_file(&lock, &name, b"An input.\n");
    hooks::MODIFY.set(None);
    hooks::AFTER_TEMP.set(None);
    err.expect("create_file");
    assert!(
        steps.get().iter().any(|s| s == "A wrote its temp file"),
        "create_file wrote no temp file, so B never asked for the lock"
    );
    drop(held.recv().expect("B's lock"));
    assert_eq!(
        steps.get(),
        [
            "A lock",
            "A locked",
            "A wrote its temp file",
            "A renamed",
            "A unlock",
            "B locked, the file there: true"
        ],
        "the order the steps ran in"
    );
}

/// A create_file cut short once its temp file is written, here by a panic
/// in the hook, which no cleanup undoes, leaves no file at the name, only
/// the temp file, which is_temp recognizes. Its lock is released, as a
/// process's exit releases it, and the next create_file writes the file.
/// Go: TestCreateFileCutShort.
#[test]
fn test_create_file_cut_short() {
    let dir = TempDir::new();
    let lock = dir.join(LOCK_FILE);
    let name = dir.join("new.txtar");
    hooks::AFTER_TEMP.set(Some(Rc::new(|_: &str| -> Result<(), jenny::Error> {
        panic!("the process dies")
    })));
    let r = catch_unwind(AssertUnwindSafe(|| {
        create_file(&lock, &name, b"An input.\n")
    }));
    hooks::AFTER_TEMP.set(None);
    assert!(r.is_err(), "the hook's panic didn't cut create_file short");
    absent_file(&name);
    let left: Vec<String> = std::fs::read_dir(dir.path())
        .expect("read the directory")
        .map(|e| {
            e.expect("an entry")
                .file_name()
                .to_str()
                .expect("a UTF-8 name")
                .to_owned()
        })
        .filter(|n| n != LOCK_FILE)
        .collect();
    assert!(
        left.len() == 1 && is_temp(&left[0]),
        "a cut-short create_file left {left:?}, not one temp file"
    );
    create_file(&lock, &name, b"An input.\n").expect("the next create_file");
    assert_eq!(read(&name), b"An input.\n", "the next create_file wrote");
}

/// The lock orders create_file only with what takes it. A file that a
/// writer taking no lock puts at the name after create_file looked for
/// it, here from the hook once the temp file is written, is replaced, and
/// create_file returns no error. Go: TestCreateFileOutsideWriter.
#[test]
fn test_create_file_outside_writer() {
    let dir = TempDir::new();
    let lock = dir.join(LOCK_FILE);
    let name = dir.join("new.txtar");
    let n = name.clone();
    hooks::AFTER_TEMP.set(Some(Rc::new(move |_: &str| {
        std::fs::write(&n, "A person's input.\n").expect("write the file");
        Ok(())
    })));
    let err = create_file(&lock, &name, b"An input.\n");
    hooks::AFTER_TEMP.set(None);
    err.expect("create_file");
    assert_eq!(
        read(&name),
        b"An input.\n",
        "the file holds other than what create_file wrote"
    );
    no_temps(dir.path());
}
