// Ported from github.com/sdboyer/hypercase/internal/tempwrite/tempwrite.go.
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

use jenny::fs::FileMode;

use crate::internal::{hooks, osfs};

/// The start of the name of every temp file a write creates. A temp file
/// sits beside the file it writes, and its name never ends in .txtar, so no
/// run reads one as an archive. Go: Prefix.
pub const PREFIX: &str = ".hypercase-tmp-";

/// Writes `data` to the named file through a temp file in the same
/// directory, synced and renamed over it. The file keeps its mode; a new
/// one is 0644. A failed write leaves the file as it was and removes the
/// temp file. It is for the files people write, the archives, where a
/// crash after the rename must not leave a file empty or cut short. Go:
/// Synced.
pub fn synced(name: &str, data: &[u8]) -> Result<(), jenny::Error> {
    write(name, data, true)
}

/// Writes as [`synced`] does, but doesn't sync the temp file before the
/// rename. It is for the files an update writes in a harness directory,
/// each of which an update writes again. A crash soon after the rename can
/// leave one empty or cut short, where the file system had not yet written
/// its bytes, and the next normal run fails on it: it compares an output or
/// a corpus check's findings with what the run gives, and parses a
/// registry. The rename still means no reader sees part of a file while the
/// system runs. A sync costs some milliseconds a file on some systems, and
/// an update of every case writes thousands. Go: Unsynced.
pub fn unsynced(name: &str, data: &[u8]) -> Result<(), jenny::Error> {
    write(name, data, false)
}

/// Go: write.
fn write(name: &str, data: &[u8], sync: bool) -> Result<(), jenny::Error> {
    let mut mode = FileMode(0o644);
    match osfs::stat(name) {
        Ok(fi) => mode = fi.mode().perm(),
        Err(err) if !err.is_not_exist() => return Err(err),
        Err(_) => {}
    }
    let (f, tmp) = osfs::create_temp(
        &jenny::fs::dir(name),
        &format!("{PREFIX}{}-*", jenny::fs::base(name)),
    )?;
    let written = write_temp(f, &tmp, name, data, mode, sync);
    if written.is_err() {
        // Go drops the error.
        let _ = osfs::remove(&tmp);
    }
    written
}

/// Writes `data` to the temp file `f`, named `tmp`, of the given mode,
/// syncs it where `sync` says to, closes it, and renames it over the named
/// file: [`write`] past the temp file's creation, which removes the temp
/// file when this fails. Go closes the file on each error; here it is
/// closed when it is dropped, and the error of closing it, which Rust
/// drops, is not reported.
fn write_temp(
    mut f: std::fs::File,
    tmp: &str,
    name: &str,
    data: &[u8],
    mode: FileMode,
    sync: bool,
) -> Result<(), jenny::Error> {
    osfs::write(&mut f, tmp, data)?;
    osfs::fchmod(&f, tmp, mode)?;
    if sync {
        osfs::sync(&f, tmp)?;
    }
    drop(f);
    let after_temp = hooks::AFTER_TEMP.with(|h| h.borrow().clone());
    if let Some(after_temp) = after_temp {
        after_temp(tmp)?;
    }
    osfs::rename(tmp, name)
}

#[cfg(test)]
mod tempwrite_test;
