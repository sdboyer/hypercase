// Ported from github.com/sdboyer/hypercase/archive/lock.go (368a072).
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

use std::io::ErrorKind;
use std::os::unix::fs::OpenOptionsExt;

use jenny::fs::{Exist, OsError, PathError};

use super::{Archive, parse, write, write_file};
use crate::internal::{hooks, osfs};

/// The name of a corpus root's lock file, in the root's testdata/
/// directory. Every update under the root takes it exclusively around each
/// archive's write in its harness directory and around its stale step's
/// deletions, and every run that reads another package's harness directory
/// takes it shared around each archive's read, making it where it is
/// missing. [`modify`] takes it around each read-modify-write of an
/// archive, and [`create_file`] and [`remove_file`] around a file's
/// creation or removal. It is never renamed or removed, and git ignores
/// it.
pub const LOCK_FILE: &str = ".hypercase.lock";

/// Calls the modify hook of [`internal::hooks`](crate::internal::hooks),
/// through which tests sequence the steps of [`modify`], [`remove_file`]
/// and [`create_file`].
fn hook(step: &str) {
    let modify = hooks::MODIFY.with(|h| h.borrow().clone());
    if let Some(modify) = modify {
        modify(step);
    }
}

/// The lock on a lock file, held until it is dropped, which calls the
/// unlock step's hook and then releases the lock. A panic that unwinds past
/// it releases it too, as Go's deferred unlock runs when a panic unwinds
/// past it. Go: the unlock func that `lockedfile.MutexAt(path).Lock()`
/// returns, deferred after a call of the hook.
struct Locked(std::fs::File);

impl Drop for Locked {
    fn drop(&mut self) {
        hook("unlock");
        // Go: lockedfile's closeFile, which unlocks the file before it
        // closes it, and whose error the Mutex's unlock func drops. Rust
        // closes the file when it is dropped.
        let _ = self.0.unlock();
    }
}

/// Takes the lock on the file at `lock_path`, creating it, of mode 0666
/// less the umask, if it doesn't exist, and waits as long as another holds
/// the lock. Go: `lockedfile.MutexAt(lockPath).Lock()`, which opens the
/// file with O_RDWR|O_CREATE and takes flock(2)'s LOCK_EX on it, retrying
/// when a signal interrupts it, as [`std::fs::File::lock`] takes it on
/// unix. Its errors are Go's: a [`PathError`] of the operation "open", or
/// of "Lock", lockedfile's name for the lock it takes.
fn lock(lock_path: &str) -> Result<Locked, jenny::Error> {
    let f = std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .mode(0o666)
        .open(lock_path)
        .map_err(|e| jenny::Error::from(PathError::new("open", lock_path, OsError(e))))?;
    loop {
        match f.lock() {
            Ok(()) => return Ok(Locked(f)),
            Err(e) if e.kind() == ErrorKind::Interrupted => {}
            Err(e) => return Err(PathError::new("Lock", lock_path, OsError(e)).into()),
        }
    }
}

/// A read-modify-write of the archive at `path`, under the lock on the file
/// at `lock_path`: it takes the lock, re-reads the archive, and calls `f`
/// with what it read, parsed and as the bytes it was parsed from. It writes
/// the archive `f` returns with [`write`](super::write), by temp file and
/// rename, and only then releases the lock. When `f` returns `None`, or an
/// archive whose bytes are those read, nothing is written. An error from
/// `f` is returned, and nothing is written.
///
/// The lock is an OS advisory lock, [`std::fs::File::lock`], which the
/// kernel releases when the process exits, however it exits. It is taken
/// on a file of its own, never on the archive, because the rename replaces
/// the archive's file: a waiter holding the old file would take a lock
/// nobody else waits on.
pub fn modify(
    lock_path: &str,
    path: &str,
    f: impl FnOnce(&Archive, &[u8]) -> Result<Option<Archive>, jenny::Error>,
) -> Result<(), jenny::Error> {
    hook("lock");
    let _locked = lock(lock_path)?;
    hook("locked");
    let data = osfs::read_file(path)?;
    hook("read");
    let Some(next) = f(&parse(&data), &data)? else {
        return Ok(());
    };
    if next.format() == data {
        return Ok(());
    }
    write(path, &next)?;
    hook("renamed");
    Ok(())
}

/// Removes the named file while it holds the lock on the file at
/// `lock_path`, as [`modify`] does, around the removal alone. The lock
/// orders the removal only with what else takes it: [`modify`]'s writes,
/// [`create_file`]'s creations and other removals. An update writes
/// registries and findings files with [`write_file`](super::write_file),
/// which takes no lock. A file that is already gone is no error.
pub fn remove_file(lock_path: &str, name: &str) -> Result<(), jenny::Error> {
    hook("lock");
    let _locked = lock(lock_path)?;
    hook("locked");
    if let Err(err) = osfs::remove(name)
        && !err.is_not_exist()
    {
        return Err(err);
    }
    hook("removed");
    Ok(())
}

/// Writes `data` as the named file, which doesn't exist yet, while it holds
/// the lock on the file at `lock_path`, as [`modify`] does. Under the lock,
/// it refuses a name that exists with an error that is
/// [`Exist`], and leaves that file as it was.
/// Otherwise it writes the file with [`write_file`](super::write_file),
/// through a temp file in the same directory, synced and renamed to the
/// name, so a reader sees no file or the whole one, never part of one, and
/// the new file's mode is 0644. A write that fails leaves no file and
/// removes its temp file; a write cut short, as by a crash, leaves only the
/// temp file.
///
/// The lock orders the creation with what else takes it: other creations,
/// [`modify`]'s writes and [`remove_file`]'s removals. So two creations of
/// one name never both write it, and a file another creation made while
/// this one waited for the lock is refused. A writer that takes no lock is
/// outside that order: a file it puts at the name after the check is
/// replaced.
pub fn create_file(lock_path: &str, name: &str, data: &[u8]) -> Result<(), jenny::Error> {
    hook("lock");
    let _locked = lock(lock_path)?;
    hook("locked");
    match osfs::lstat(name) {
        Ok(_) => return Err(PathError::new("create", name, Exist).into()),
        Err(err) if !err.is_not_exist() => return Err(err),
        Err(_) => {}
    }
    write_file(name, data)?;
    hook("renamed");
    Ok(())
}

#[cfg(test)]
mod lock_test;
