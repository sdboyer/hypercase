// Ported from github.com/sdboyer/hypercase/archive/write.go (368a072).
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

use super::{Archive, holds, parse};
use crate::internal::tempwrite;

/// Whether a file name is that of a temp file a write creates. One that is
/// still there was left by a write that was cut short.
pub fn is_temp(name: &str) -> bool {
    jenny::fs::base(name).starts_with(tempwrite::PREFIX)
}

/// Whether a file name is that of a temp file a write of the file named
/// `file` creates beside it: its name is `file`'s, with the temp prefix
/// before and a random number after. A temp file of another file in the
/// same directory is none of `file`'s, whatever its name. Go: IsTempOf.
pub fn is_temp_of(name: &str, file: &str) -> bool {
    jenny::fs::base(name)
        .strip_prefix(tempwrite::PREFIX)
        .and_then(|r| r.strip_prefix(file))
        .and_then(|r| r.strip_prefix('-'))
        .is_some_and(|rest| !rest.is_empty() && rest.bytes().all(|b| b.is_ascii_digit()))
}

/// Writes `data` to the named file through a temp file in the same
/// directory, synced and renamed over it, so a reader sees the old file or
/// the new one, never part of one, as [`tempwrite::synced`] writes one. The
/// file keeps its mode; a new one is 0644. A failed write leaves the file
/// as it was and removes the temp file. Go: WriteFile.
pub fn write_file(name: &str, data: &[u8]) -> Result<(), jenny::Error> {
    tempwrite::synced(name, data)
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
