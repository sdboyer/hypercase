// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

//! What every self-test file shares: the sandbox, run by this package's
//! child, and the pending baseline.

use std::panic::{self, AssertUnwindSafe};
use std::path::Path;

#[allow(unused_imports)]
pub use hypercase::records::Status;
#[allow(unused_imports)]
pub use hypercase_selftest::sandbox::{ChildRun, Run, Sandbox};

/// The child's binary.
pub const CHILD: &str = env!("CARGO_BIN_EXE_hypercase-selftest-child");

/// The sandbox of the Go test `test`, a copy of the fixture `fixture`.
#[allow(dead_code)]
pub fn sandbox(test: &str, fixture: &str) -> Sandbox {
    Sandbox::new(CHILD, test, fixture)
}

/// The reason pending.txt gives for the Go test `test` of hypercase's root
/// package, `.`, if it lists it.
fn pending_reason(test: &str) -> Option<String> {
    let file = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../pending.txt");
    let text = std::fs::read_to_string(&file).unwrap_or_else(|e| panic!("{}: {e}", file.display()));
    let mut found = None;
    for (n, line) in text.lines().enumerate() {
        match line.split(' ').collect::<Vec<_>>()[..] {
            [s, t, reason] if !s.is_empty() && !t.is_empty() && !reason.is_empty() => {
                if s == "." && t == test {
                    found = Some(reason.to_string());
                }
            }
            _ => panic!(
                "{}:{}: not `<suite> <archive-or-test> <reason>`: {line:?}",
                file.display(),
                n + 1
            ),
        }
    }
    found
}

/// Runs `f`, the body of the Go test `test`. Where pending.txt lists the
/// test, it is expected to fail: its panic is caught and the test passes,
/// while a body that passes fails the test, so that its entry is removed.
#[allow(dead_code)]
pub fn run(test: &str, f: impl FnOnce()) {
    let Some(reason) = pending_reason(test) else {
        f();
        return;
    };
    if panic::catch_unwind(AssertUnwindSafe(f)).is_ok() {
        panic!("{test} passes, but pending.txt lists it as pending ({reason}): remove its entry");
    }
}

/// Where `what` first occurs in `data`.
#[allow(dead_code)]
pub fn find(data: &[u8], what: &[u8]) -> Option<usize> {
    data.windows(what.len()).position(|w| w == what)
}

/// Whether `data` holds `what`. Go: bytes.Contains.
#[allow(dead_code)]
pub fn holds(data: &[u8], what: &str) -> bool {
    find(data, what.as_bytes()).is_some()
}
