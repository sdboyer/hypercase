// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

//! The sandbox bounds each run of the child
//! ([`hypercase_selftest::sandbox::CHILD_BOUND`]): a child that runs past
//! its bound ends itself, and its run fails the test with a message that
//! names the test, the registration and the package. Go's sandbox has no
//! bound, and no test of one.

mod common;

use std::panic::{self, AssertUnwindSafe};
use std::time::{Duration, Instant};

use common::sandbox;
use hypercase::archive::LOCK_FILE;

/// An update writes the hypercases of an input that commits none under the corpus
/// root's lock, which the test holds, so the child waits on the lock for as
/// long as the test holds it. It ends itself at its bound, and the run
/// fails the test.
#[test]
fn test_child_past_its_bound() {
    const BOUND: Duration = Duration::from_millis(500);
    let mut s = sandbox("TestChildPastItsBound", "basic");
    s.write(
        "testdata/script/new.txtar",
        b"A new input, whose hypercases the update writes.\n-- in/do/out/values.txt --\nA1 1\n",
        "an input that commits no hypercases",
    );
    s.set_bound(BOUND);
    let lock_path = s.path(&format!("testdata/{LOCK_FILE}"));
    let lock = std::fs::File::create(&lock_path)
        .unwrap_or_else(|e| panic!("{}: {e}", lock_path.display()));
    lock.lock()
        .unwrap_or_else(|e| panic!("locking {}: {e}", lock_path.display()));
    let start = Instant::now();
    let ran = panic::catch_unwind(AssertUnwindSafe(|| s.update("echo", &[])));
    let took = start.elapsed();
    drop(lock);
    let Err(payload) = ran else {
        panic!("the update ran while the test held the archive's lock");
    };
    let msg = payload
        .downcast_ref::<String>()
        .cloned()
        .unwrap_or_else(|| "a panic with no message".to_owned());
    assert!(
        msg.starts_with("TestChildPastItsBound: the child's run of the registration echo, in the package ., went past its bound of 500ms, so the child ended itself."),
        "the run's failure: {msg}"
    );
    assert!(
        msg.contains("selftest: the child ran past its bound of 500ms, so it ends itself"),
        "the run's failure holds the child's output: {msg}"
    );
    assert!(
        took >= BOUND,
        "the run ended after {took:?}, before its bound"
    );
    s.finish();
}
