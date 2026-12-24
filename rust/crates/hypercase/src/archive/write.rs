// Ported from github.com/sdboyer/hypercase/archive/write.go (368a072).
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

use jenny::fs::FileMode;

use super::{Archive, holds, parse};
use crate::internal::{hooks, osfs};

/// The start of the name of every temp file a write creates. A temp file
/// sits beside the file it writes, and its name never ends in .txtar, so no
/// run reads one as an archive.
const TEMP_PREFIX: &str = ".hypercase-tmp-";

/// Whether a file name is that of a temp file a write creates. One that is
/// still there was left by a write that was cut short.
pub fn is_temp(name: &str) -> bool {
    jenny::fs::base(name).starts_with(TEMP_PREFIX)
}

/// Whether a file name is that of a temp file a write of the file named
/// `file` creates beside it: its name is `file`'s, with the temp prefix
/// before and a random number after. A temp file of another file in the
/// same directory is none of `file`'s, whatever its name. Go: IsTempOf.
pub fn is_temp_of(name: &str, file: &str) -> bool {
    jenny::fs::base(name)
        .strip_prefix(TEMP_PREFIX)
        .and_then(|r| r.strip_prefix(file))
        .and_then(|r| r.strip_prefix('-'))
        .is_some_and(|rest| !rest.is_empty() && rest.bytes().all(|b| b.is_ascii_digit()))
}

/// Writes `data` to the named file through a temp file in the same
/// directory, synced and renamed over it, so a reader sees the old file or
/// the new one, never part of one. The file keeps its mode; a new one is
/// 0644. A failed write leaves the file as it was and removes the temp
/// file.
pub fn write_file(name: &str, data: &[u8]) -> Result<(), jenny::Error> {
    let mut mode = FileMode(0o644);
    match osfs::stat(name) {
        Ok(fi) => mode = fi.mode().perm(),
        Err(err) if !err.is_not_exist() => return Err(err),
        Err(_) => {}
    }
    let (f, tmp) = osfs::create_temp(
        &jenny::fs::dir(name),
        &format!("{TEMP_PREFIX}{}-*", jenny::fs::base(name)),
    )?;
    let written = write_temp(f, &tmp, name, data, mode);
    if written.is_err() {
        // Go drops the error.
        let _ = osfs::remove(&tmp);
    }
    written
}

/// Writes `data` to the temp file `f`, named `tmp`, of the given mode,
/// syncs and closes it, and renames it over the named file: [`write_file`]
/// past the temp file's creation, which removes the temp file when this
/// fails. Go closes the file on each error; here it is closed when it is
/// dropped, and the error of closing it, which Rust drops, is not reported.
fn write_temp(
    mut f: std::fs::File,
    tmp: &str,
    name: &str,
    data: &[u8],
    mode: FileMode,
) -> Result<(), jenny::Error> {
    osfs::write(&mut f, tmp, data)?;
    osfs::fchmod(&f, tmp, mode)?;
    osfs::sync(&f, tmp)?;
    drop(f);
    let after_temp = hooks::AFTER_TEMP.with(|h| h.borrow().clone());
    if let Some(after_temp) = after_temp {
        after_temp(tmp)?;
    }
    osfs::rename(tmp, name)
}

/// Formats the archive and writes it to the named file with
/// [`write_file`]. Before anything is written, it reads the bytes back and
/// compares each section with what it meant to write, so no section is
/// ever written in a form that reads back differently.
pub fn write(name: &str, a: &Archive) -> Result<(), jenny::Error> {
    let data = a
        .read_back()
        .map_err(|err| jenny::Error::wrap(format!("{name}: {err}"), err))?;
    write_file(name, &data)
}

impl Archive {
    /// Formats the archive, reads the bytes back, and compares the comment
    /// and each section, its name and its data, with what it meant to
    /// write. It returns the bytes when every part reads back as meant, and
    /// otherwise why not, naming the first section that doesn't. It is the
    /// check every write makes before it writes.
    pub fn read_back(&self) -> Result<Vec<u8>, jenny::Error> {
        let data = self.format();
        reads_back(self, &data)?;
        Ok(data)
    }
}

/// Go: readsBack.
fn reads_back(a: &Archive, data: &[u8]) -> Result<(), jenny::Error> {
    let b = parse(data);
    if a.comment != b.comment {
        return Err(jenny::Error::new("the comment would read back differently"));
    }
    for (i, s) in a.sections.iter().enumerate() {
        if let Err(err) = holds(&s.data) {
            return Err(jenny::Error::wrap(
                format!("section {} can't be held: {err}", s.name),
                err,
            ));
        }
        if b.sections.get(i) != Some(s) {
            return Err(jenny::Error::new(format!(
                "section {} would read back differently",
                s.name
            )));
        }
    }
    if b.sections.len() != a.sections.len() {
        return Err(jenny::Error::new(format!(
            "the archive would read back with {} sections, not {}",
            b.sections.len(),
            a.sections.len()
        )));
    }
    Ok(())
}
