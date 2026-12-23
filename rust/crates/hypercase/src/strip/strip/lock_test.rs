// Ported from github.com/sdboyer/hypercase/strip/lock_test.go (368a072).
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.
//
// Go's hooks are package variables, so its tests that set them run one at
// a time. Here they are thread-local: each test sets them on its own
// thread, and a test whose strip runs on a thread of its own sets them
// there.

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::{Arc, Mutex, mpsc};

use super::strip_test::{corpus_root, read_file};
use super::{Selection, archive, remove};
use crate::archive::{LOCK_FILE, is_temp};
use crate::internal::{hooks, osfs};

/// The steps of the writes the hooks see, in order, from any thread. Go:
/// steps.
#[derive(Clone, Default)]
struct Steps(Arc<Mutex<Vec<String>>>);

impl Steps {
    fn add(&self, step: &str) {
        self.0.lock().expect("the steps").push(step.to_owned());
    }

    fn got(&self) -> Vec<String> {
        self.0.lock().expect("the steps").clone()
    }
}

const TWICE: &str = "A1 is twice B1.
-- in/sheet/A1 --
=B1*2
-- in/sheet/B1 --
3
-- out/evaluate/go/outcome --
accepted
-- out/evaluate/go/values.txt --
A1 6
B1 3
";

const TWICE_STRIPPED: &str = "A1 is twice B1.
-- in/sheet/A1 --
=B1*2
-- in/sheet/B1 --
3
";

/// Takes the lock on the lock file at `lock`, as another writer does. Go:
/// lockedfile.OpenFile, and lockedfile.MutexAt's Lock.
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

/// strip takes the corpus root's lock before it reads an archive, and
/// releases it only after the rename. What it reads is the archive as it
/// is once the lock is held, and another writer, B, that asks for the lock
/// while strip holds it gets it only after strip's rename. Go:
/// TestLockAroundEachArchive.
#[test]
fn test_lock_around_each_archive() {
    let root = corpus_root(&[(
        "sheet/twice.txtar",
        "A1 is twice B1.\n-- in/sheet/A1 --\n=B1*2\n",
    )]);
    let p = root.join("testdata/sheet/twice.txtar");
    let lock = root.join(&format!("testdata/{LOCK_FILE}"));
    let s = Steps::default();
    let problems = Rc::new(RefCell::new(Vec::<String>::new()));
    let (held_tx, held_rx) = mpsc::channel::<std::io::Result<std::fs::File>>();
    let (st, pr, path) = (s.clone(), problems.clone(), p.clone());
    hooks::MODIFY.set(Some(Rc::new(move |step: &str| {
        st.add(&format!("strip {step}"));
        match step {
            "locked" => {
                // The archive an update wrote just before strip took the
                // lock.
                if let Err(err) = std::fs::write(&path, TWICE) {
                    pr.borrow_mut().push(err.to_string());
                }
            }
            "read" => {
                let (st, lock, path, tx) =
                    (st.clone(), lock.clone(), path.clone(), held_tx.clone());
                std::thread::spawn(move || {
                    let f = take_lock(&lock);
                    let data = read_file(&path);
                    st.add(&format!(
                        "B locked, and reads the stripped archive: {}",
                        data == TWICE_STRIPPED.as_bytes()
                    ));
                    let _ = tx.send(f);
                });
            }
            "renamed" => {
                let data = read_file(&path);
                if data != TWICE_STRIPPED.as_bytes() {
                    pr.borrow_mut().push(format!(
                        "at the rename, the archive is:\n{}",
                        String::from_utf8_lossy(&data)
                    ));
                }
            }
            _ => {}
        }
    })));
    let r = archive(root.path(), &p, &Selection::default());
    hooks::MODIFY.set(None);
    let r = r.unwrap_or_else(|err| panic!("{err}"));
    let mut problems = problems.take();
    match held_rx.recv() {
        Ok(Ok(f)) => drop(f),
        Ok(Err(err)) => problems.push(format!("B's lock: {err}")),
        Err(_) => problems.push("B never took the lock".to_owned()),
    }
    let want = ["out/evaluate/go/outcome", "out/evaluate/go/values.txt"];
    if r.removed != want {
        problems.push(format!(
            "archive removed {:?}, not {want:?}: it didn't read the archive as it was once the lock was held",
            r.removed
        ));
    }
    let want = [
        "strip lock",
        "strip locked",
        "strip read",
        "strip renamed",
        "strip unlock",
        "B locked, and reads the stripped archive: true",
    ];
    let got = s.got();
    if got != want {
        problems.push(format!("the steps ran in the order {got:?}, not {want:?}"));
    }
    assert!(problems.is_empty(), "{}", problems.join("\n"));
}

/// While an update holds the corpus root's lock, strip waits for it. Strip
/// asks for the lock, the update releases it, and only then does strip
/// hold it and read the archive. Go: TestWaitsForTheLock, whose strip, on
/// a goroutine of its own, reads the test's hook; here strip's thread sets
/// its own.
#[test]
fn test_waits_for_the_lock() {
    let root = corpus_root(&[("sheet/twice.txtar", TWICE)]);
    let p = root.join("testdata/sheet/twice.txtar");
    let unlock = take_lock(&root.join(&format!("testdata/{LOCK_FILE}")))
        .unwrap_or_else(|err| panic!("{err}"));
    let s = Steps::default();
    let (asked_tx, asked_rx) = mpsc::channel::<()>();
    let (st, dir, path) = (s.clone(), root.path().to_owned(), p.clone());
    let done = std::thread::spawn(move || {
        hooks::MODIFY.set(Some(Rc::new(move |step: &str| {
            st.add(&format!("strip {step}"));
            if step == "lock" {
                let _ = asked_tx.send(());
            }
        })));
        archive(&dir, &path, &Selection::default())
    });
    let mut problems = Vec::new();
    asked_rx.recv().expect("strip asks for the lock");
    let data = read_file(&p);
    if data != TWICE.as_bytes() {
        problems.push(format!(
            "strip changed the archive while the update held the lock:\n{}",
            String::from_utf8_lossy(&data)
        ));
    }
    s.add("the update unlocks");
    drop(unlock);
    if let Err(err) = done.join().expect("strip's thread") {
        panic!("{err}");
    }
    let want = [
        "strip lock",
        "the update unlocks",
        "strip locked",
        "strip read",
        "strip renamed",
        "strip unlock",
    ];
    let got = s.got();
    if got != want {
        problems.push(format!("the steps ran in the order {got:?}, not {want:?}"));
    }
    let data = read_file(&p);
    if data != TWICE_STRIPPED.as_bytes() {
        problems.push(format!(
            "once the lock was free, strip left:\n{}",
            String::from_utf8_lossy(&data)
        ));
    }
    assert!(problems.is_empty(), "{}", problems.join("\n"));
}

/// An archive with nothing to strip is read under the lock and never
/// opened for writing: no temp file is written, no rename is made, and the
/// file is the one that was there. Go: TestNothingToStrip.
#[test]
fn test_nothing_to_strip() {
    let root = corpus_root(&[("sheet/twice.txtar", TWICE_STRIPPED)]);
    let p = root.join("testdata/sheet/twice.txtar");
    let (_, before) = osfs::stat_id(&p).unwrap_or_else(|err| panic!("{err}"));
    let s = Steps::default();
    let (st, tt) = (s.clone(), s.clone());
    hooks::MODIFY.set(Some(Rc::new(move |step: &str| st.add(step))));
    hooks::AFTER_TEMP.set(Some(Rc::new(move |tmp: &str| {
        tt.add(&format!("temp {}", jenny::fs::base(tmp)));
        Ok(())
    })));
    // Go resets the hooks in a deferred call; the thread a test runs on
    // ends with it, and its hooks with it.
    let r = archive(root.path(), &p, &Selection::default()).unwrap_or_else(|err| panic!("{err}"));
    let mut problems = Vec::new();
    if !r.removed.is_empty() || !r.gaps.is_empty() {
        problems.push(format!(
            "archive = {r:?}, of an archive with nothing to strip"
        ));
    }
    remove(root.path(), &p, &[]).unwrap_or_else(|err| panic!("{err}"));
    hooks::MODIFY.set(None);
    hooks::AFTER_TEMP.set(None);
    let (got, want) = (s.got(), ["lock", "locked", "read", "unlock"]);
    if got != want {
        problems.push(format!("the steps were {got:?}, not {want:?}"));
    }
    let (_, after) = osfs::stat_id(&p).unwrap_or_else(|err| panic!("{err}"));
    if !osfs::same_file(&before, &after) {
        problems.push("the archive's file was replaced".to_owned());
    }
    assert!(problems.is_empty(), "{}", problems.join("\n"));
}

/// A write that fails once its temp file is written leaves the archive as
/// it was, with no temp file, and releases the lock, so the next strip
/// completes. Go: TestFailedWrite.
#[test]
fn test_failed_write() {
    let root = corpus_root(&[("sheet/twice.txtar", TWICE)]);
    let p = root.join("testdata/sheet/twice.txtar");
    let s = Steps::default();
    let st = s.clone();
    hooks::MODIFY.set(Some(Rc::new(move |step: &str| st.add(step))));
    hooks::AFTER_TEMP.set(Some(Rc::new(|_: &str| Err(jenny::Error::new("disk full")))));
    let r = archive(root.path(), &p, &Selection::default());
    hooks::MODIFY.set(None);
    hooks::AFTER_TEMP.set(None);
    let msg = r.as_ref().err().map(|err| err.to_string());
    if !msg.as_ref().is_some_and(|m| {
        m.contains("stripping it failed, and the archive is as it was: ")
            && m.contains("disk full. Fix what failed")
    }) {
        panic!("archive = {r:?}, want the failed write");
    }
    let mut problems = Vec::new();
    let data = read_file(&p);
    if data != TWICE.as_bytes() {
        problems.push(format!(
            "a failed write changed the archive:\n{}",
            String::from_utf8_lossy(&data)
        ));
    }
    let dir = jenny::fs::dir(&p);
    for e in std::fs::read_dir(&dir).into_iter().flatten().flatten() {
        let name = e.file_name().to_string_lossy().into_owned();
        if is_temp(&name) {
            problems.push(format!("a failed write left its temp file, {name}"));
        }
    }
    let (got, want) = (s.got(), ["lock", "locked", "read", "unlock"]);
    if got != want {
        problems.push(format!("the steps were {got:?}, not {want:?}"));
    }
    if let Err(err) = archive(root.path(), &p, &Selection::default()) {
        panic!("{}\nthe next strip failed: {err}", problems.join("\n"));
    }
    let data = read_file(&p);
    if data != TWICE_STRIPPED.as_bytes() {
        problems.push(format!(
            "the next strip left:\n{}",
            String::from_utf8_lossy(&data)
        ));
    }
    assert!(problems.is_empty(), "{}", problems.join("\n"));
}
