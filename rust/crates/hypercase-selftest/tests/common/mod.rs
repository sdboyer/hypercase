// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

//! What every self-test file shares: the sandbox, run by this package's
//! child, and the pending baseline.

use std::any::Any;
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
/// test, it is expected to fail as its reason allows: its panic is caught,
/// and [`pending_verdict`] says whether the test passes.
#[allow(dead_code)]
pub fn run(test: &str, f: impl FnOnce()) {
    let Some(reason) = pending_reason(test) else {
        f();
        return;
    };
    let caught = panic::catch_unwind(AssertUnwindSafe(f)).err();
    let msg = caught.as_deref().map(panic_message);
    if let Err(e) = pending_verdict(test, &reason, msg.as_deref()) {
        panic!("{e}");
    }
}

/// The message of a panic, from its payload.
fn panic_message(payload: &(dyn Any + Send)) -> String {
    if let Some(s) = payload.downcast_ref::<String>() {
        s.clone()
    } else if let Some(s) = payload.downcast_ref::<&str>() {
        (*s).to_owned()
    } else {
        "a panic with no message".to_owned()
    }
}

/// Whether the Go test `test`, which pending.txt lists for `reason`, fails
/// as the reason allows: `panic` is the message its body panicked with, or
/// None where the body passed. A test that passes fails, so that its entry
/// is removed. A test listed as `form` must fail on its comparison with
/// its transcript: its panic is the report of [`Sandbox::done`], and one of
/// the report's errors is that the run differs from the transcript. The
/// errors the test noted before it aren't checked. A test listed for a
/// part of catching up waits on code not yet ported, which may fail
/// anywhere, so any panic will do. The error is the message the test fails
/// with.
pub fn pending_verdict(test: &str, reason: &str, panic: Option<&str>) -> Result<(), String> {
    let Some(msg) = panic else {
        return Err(format!(
            "{test} passes, but pending.txt lists it as pending ({reason}): remove its entry"
        ));
    };
    if reason != "form" {
        return Ok(());
    }
    let rel = format!("testdata/transcripts/{}.txt", test.replace('/', "-"));
    let differs = format!("the run differs from {rel}:");
    match msg.strip_prefix(&format!("{test}: ")) {
        Some(errors)
            if errors.starts_with(&differs) || errors.contains(&format!("\n\n{differs}")) =>
        {
            Ok(())
        }
        _ => Err(format!(
            "{test} fails, but pending.txt lists it as pending ({reason}), which requires it to fail on its comparison with {rel}. It panicked with:\n{msg}"
        )),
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
