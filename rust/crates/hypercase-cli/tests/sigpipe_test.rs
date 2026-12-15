// Not ported from Go: Go's hypercase has no test of a write to a broken
// pipe, which the Go runtime handles for every Go program (os/signal's
// package documentation, "SIGPIPE"). This runs the hypercase binary into a
// broken pipe, to check that it writes stderr through a writer of its own
// that reproduces that handling.

use std::os::unix::process::ExitStatusExt;
use std::process::{ChildStdin, Command, Stdio};

/// The hypercase binary Cargo built for this test.
const HYPERCASE: &str = env!("CARGO_BIN_EXE_hypercase");

/// SIGPIPE's number, the same on darwin and linux.
const SIGPIPE: i32 = 13;

/// The write end of a pipe whose reader is closed: the stdin of a process
/// that exits without reading it.
fn broken_pipe() -> ChildStdin {
    let mut reader = Command::new("true")
        .stdin(Stdio::piped())
        .spawn()
        .unwrap_or_else(|e| panic!("true: {e}"));
    let w = reader.stdin.take().expect("a piped stdin");
    reader.wait().unwrap_or_else(|e| panic!("true: {e}"));
    w
}

/// hypercase given no command writes its usage to stderr; with the reader
/// of stderr gone, that write ends it by SIGPIPE, as it ends Go's, rather
/// than letting it exit 2.
#[test]
fn test_broken_pipe() {
    let res = Command::new(HYPERCASE)
        .stdin(Stdio::null())
        .stderr(broken_pipe())
        .output()
        .unwrap_or_else(|e| panic!("hypercase: {e}"));
    assert!(
        res.status.signal() == Some(SIGPIPE) && res.stdout.is_empty(),
        "hypercase: got {}, want death by SIGPIPE and nothing on stdout:\n{}",
        res.status,
        String::from_utf8_lossy(&res.stdout)
    );
}
