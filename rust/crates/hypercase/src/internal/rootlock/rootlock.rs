// Ported from github.com/sdboyer/hypercase/internal/rootlock/rootlock.go.
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

use std::fs::{File, OpenOptions};
use std::io::ErrorKind;
use std::os::unix::fs::OpenOptionsExt;

use jenny::fs::{OsError, PathError};

/// A lock on a corpus root's lock file, which lasts until it is dropped:
/// dropping it releases it. Go: the release func that [`exclusive`] and
/// [`shared`] return.
#[must_use = "the lock is released when it is dropped"]
pub struct Lock(File);

impl Drop for Lock {
    fn drop(&mut self) {
        // Go: lockedfile's closeFile, which unlocks the file before it
        // closes it, and drops the error.
        let _ = self.0.unlock();
    }
}

/// Takes the lock on the file at `path` for a write, making the file, of
/// mode 0666 less the umask, where it is missing. It waits while anyone
/// else has the lock. Go: Exclusive, which takes
/// `lockedfile.MutexAt(path).Lock()`: the file opened with
/// O_RDWR|O_CREATE, and flock(2)'s LOCK_EX on it. Its errors are Go's: a
/// [`PathError`] of the operation "open", or of "Lock".
pub fn exclusive(path: &str) -> Result<Lock, jenny::Error> {
    let f = OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .mode(0o666)
        .open(path)
        .map_err(|e| open_error(path, e))?;
    take(f, path, "Lock", File::lock)
}

/// Takes the lock on the file at `path` for a read, making the file, of
/// mode 0666 less the umask, where it is missing. Readers share it, and it
/// waits while a writer has it. Go: Shared, which opens the file with
/// lockedfile, O_RDONLY|O_CREATE, and takes flock(2)'s LOCK_SH on it. Its
/// errors are Go's: a [`PathError`] of the operation "open", or of
/// "RLock".
///
/// Rust opens a file read-only only where it exists, so a missing file is
/// made first, opened for writing as [`exclusive`] opens it and closed at
/// once, and then opened read-only. Either way the reader opens the file
/// at the path, read-only, and an empty file is all that is made.
pub fn shared(path: &str) -> Result<Lock, jenny::Error> {
    let f = match OpenOptions::new().read(true).open(path) {
        Err(e) if e.kind() == ErrorKind::NotFound => {
            OpenOptions::new()
                .write(true)
                .create(true)
                .truncate(false)
                .mode(0o666)
                .open(path)
                .map_err(|e| open_error(path, e))?;
            OpenOptions::new()
                .read(true)
                .open(path)
                .map_err(|e| open_error(path, e))?
        }
        opened => opened.map_err(|e| open_error(path, e))?,
    };
    take(f, path, "RLock", File::lock_shared)
}

fn open_error(path: &str, e: std::io::Error) -> jenny::Error {
    PathError::new("open", path, OsError(e)).into()
}

/// Takes the lock on `f`, the file at `path`, with `lock`, retrying when a
/// signal interrupts it, as Go's filelock does. `op` names the lock in an
/// error, as Go's does.
fn take(
    f: File,
    path: &str,
    op: &str,
    lock: fn(&File) -> std::io::Result<()>,
) -> Result<Lock, jenny::Error> {
    loop {
        match lock(&f) {
            Ok(()) => return Ok(Lock(f)),
            Err(e) if e.kind() == ErrorKind::Interrupted => {}
            Err(e) => return Err(PathError::new(op, path, OsError(e)).into()),
        }
    }
}

#[cfg(test)]
mod rootlock_test;
