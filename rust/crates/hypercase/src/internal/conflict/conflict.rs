// Ported from github.com/sdboyer/hypercase/internal/conflict/conflict.go.
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

use std::error::Error as StdError;
use std::fmt;

/// Says how to end a merge conflict in the files an update writes, as
/// AGENTS.md's rule 8 says it of hypercase's own repository. Go: Procedure.
pub const PROCEDURE: &str = "An update writes every file under testdata/hypercase/, and no one merges them by hand: take the main branch's side of every file under testdata/hypercase/, run each language's update until it changes nothing, then run the tests normally.";

/// A file an update writes that has git's conflict markers. Go: Error.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Error {
    /// The file's slash path, where the reader knows it.
    pub path: String,
    /// The offset, in bytes, of the line of the first marker.
    pub offset: usize,
}

/// Go: `*Error`'s Error method.
impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let file = if self.path.is_empty() {
            "the file"
        } else {
            &self.path
        };
        write!(
            f,
            "{file} has git's conflict markers at byte {}. {PROCEDURE}",
            self.offset
        )
    }
}

impl StdError for Error {}

impl From<Error> for jenny::Error {
    fn from(e: Error) -> jenny::Error {
        jenny::Error::typed(e)
    }
}

/// The lines of git's conflict markers, as a merge writes them: the first
/// and the last start with their marker and a space, and the middle one is
/// its marker alone.
const OURS: &[u8] = b"<<<<<<< ";
const MIDDLE: &[u8] = b"=======";
const THEIRS: &[u8] = b">>>>>>> ";

/// The offset of the first line of git's conflict markers in `data`, or
/// `None` where it has none: a line that starts with `<<<<<<< `, then a
/// line that is `=======`, then a line that starts with `>>>>>>> `. A
/// reader asks it of a file it can't parse, since a file it can parse may
/// have such lines in what it records. Go: Find.
pub fn find(data: &[u8]) -> Option<usize> {
    // seen: how many of the three lines it has seen, in order.
    let (mut start, mut seen) = (0, 0);
    let mut off = 0;
    while off < data.len() {
        let end = data[off..]
            .iter()
            .position(|&b| b == b'\n')
            .map_or(data.len(), |i| off + i);
        let line = &data[off..end];
        if seen == 0 && line.starts_with(OURS) {
            (start, seen) = (off, 1);
        } else if seen == 1 && line == MIDDLE {
            seen = 2;
        } else if seen == 2 && line.starts_with(THEIRS) {
            return Some(start);
        }
        off = end + 1;
    }
    None
}

#[cfg(test)]
mod conflict_test;
