// Ported from github.com/sdboyer/hypercase/internal/rootlock/rootlock_test.go.
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

use std::sync::mpsc;
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

use super::{Lock, exclusive, shared};
use crate::internal::testutil::TempDir;

/// A way to take the lock.
type Take = fn(&str) -> Result<Lock, jenny::Error>;

/// What the reads and writes of harness directories rest on, within one
/// process, as the threads of a run of inputs at once take the lock:
/// readers share it, a writer waits for every reader to release it, and a
/// reader waits for the writer. A wait is shown by the order the takers
/// record, after a pause that gives a taker that doesn't wait the time to
/// record first: a lock that works passes, however long the pause, and one
/// that let the taker through fails, unless the taker took longer than the
/// pause. Go: TestLock.
#[test]
fn test_lock() {
    let missing = TempDir::new();
    assert!(
        shared(&missing.join("testdata/.hypercase.lock")).is_err(),
        "shared took the lock in a directory that is missing"
    );
    let dir = TempDir::new();
    let path = dir.join(".hypercase.lock");

    let order = Arc::new(Mutex::new(Vec::<&str>::new()));
    let record = {
        let order = order.clone();
        move |s: &'static str| order.lock().unwrap().push(s)
    };
    // Takes the lock with take on a thread, records name once it has it,
    // and releases it; the handle joins it.
    let waiter = |take: Take, name: &'static str| {
        let (path, record) = (path.clone(), record.clone());
        thread::spawn(move || {
            let lock = take(&path).unwrap_or_else(|err| panic!("{err}"));
            record(name);
            drop(lock);
        })
    };

    let first = shared(&path).unwrap_or_else(|err| panic!("{err}"));
    let (tx, second) = mpsc::channel();
    {
        let path = path.clone();
        thread::spawn(move || {
            let _ = tx.send(shared(&path).unwrap_or_else(|err| panic!("{err}")));
        });
    }
    match second.recv_timeout(Duration::from_secs(60)) {
        Ok(lock) => drop(lock),
        Err(_) => panic!("a second reader waited a minute for the first to release the lock"),
    }

    let w = waiter(exclusive, "writer");
    thread::sleep(Duration::from_millis(50));
    record("reader releases");
    drop(first);
    w.join().expect("the writer");

    let writer = exclusive(&path).unwrap_or_else(|err| panic!("{err}"));
    let r = waiter(shared, "reader");
    thread::sleep(Duration::from_millis(50));
    record("writer releases");
    drop(writer);
    r.join().expect("the reader");

    assert_eq!(
        *order.lock().unwrap(),
        ["reader releases", "writer", "writer releases", "reader"],
        "the order the takers recorded"
    );
}
