// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

//! The process's stdout and stderr, which the command writes as a Go
//! program writes `os.Stdout` and `os.Stderr`, so that its writes fail, and
//! end it, as the Go implementation's do.
//!
//! Each write goes to the descriptor at once, through a duplicate of it, so
//! that it fails as the system's write fails, as Go's does: unlike
//! [`std::io::Stdout`], it holds nothing in a buffer, and takes no error for
//! success. A formatted write (`write!`) is formatted whole, then written in
//! one call, as Go's `fmt.Fprintf` makes one write.
//!
//! A write that fails because the pipe's reader is gone ends the process by
//! SIGPIPE, as Go's runtime ends a Go program whose write to stdout or
//! stderr finds the pipe broken. Rust's runtime ignores SIGPIPE, so without
//! this the write would fail with EPIPE, and the command go on.

use std::fmt;
use std::fs::File;
use std::io::{self, Write};
use std::os::fd::{AsFd, OwnedFd};

/// The process's stdout or stderr.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Stream {
    Stdout,
    Stderr,
}

impl Stream {
    /// A duplicate of the stream's descriptor, which writes what the stream
    /// does.
    fn dup(self) -> io::Result<OwnedFd> {
        match self {
            Stream::Stdout => io::stdout().as_fd().try_clone_to_owned(),
            Stream::Stderr => io::stderr().as_fd().try_clone_to_owned(),
        }
    }

    /// Runs `write` on a duplicate of the stream's descriptor, and ends the
    /// process by SIGPIPE where it fails for a broken pipe.
    fn write_with<T>(self, write: impl FnOnce(&mut File) -> io::Result<T>) -> io::Result<T> {
        let res = self.dup().and_then(|fd| write(&mut File::from(fd)));
        if let Err(e) = &res
            && e.kind() == io::ErrorKind::BrokenPipe
        {
            sigpipe();
        }
        res
    }
}

impl Write for Stream {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.write_with(|f| f.write(buf))
    }

    fn write_all(&mut self, buf: &[u8]) -> io::Result<()> {
        self.write_with(|f| f.write_all(buf))
    }

    fn write_fmt(&mut self, args: fmt::Arguments<'_>) -> io::Result<()> {
        self.write_all(fmt::format(args).as_bytes())
    }

    /// There's nothing to flush: each write went to the descriptor.
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

/// Ends the process by SIGPIPE. signal-hook puts back the signal's default
/// action, which ends the process, unblocks the signal and raises it; where
/// the process outlives it, as the first process of a PID namespace does,
/// signal-hook aborts it.
fn sigpipe() {
    // It returns, with an error, only for a signal whose default action it
    // doesn't know.
    let _ = signal_hook::low_level::emulate_default_handler(signal_hook::consts::SIGPIPE);
}
