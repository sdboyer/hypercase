// Ported from github.com/sdboyer/hypercase/archive/tree.go (368a072).
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

use std::collections::HashSet;
use std::error::Error as StdError;
use std::fmt;

use jenny::fs::{FileMode, Fs, Step, valid_path, walk_dir};
use jenny::quote::quote;

use super::{Section, holds, holds_name};

/// The walk that turns a tree of files into sections: each regular file of
/// `tree` becomes the section `prefix` + its path, holding its bytes
/// exactly as read, whatever their size. `prefix` is empty, or a slash path
/// ending in a slash, such as in/sheet/. The sections are sorted by name,
/// so one tree always gives the same sections. A tree with no files gives
/// none.
///
/// It reads every file of the tree, and refuses what no archive can hold,
/// so that what it returns reads back as the tree: an empty directory; a
/// file that isn't regular, such as a symlink, a device or a socket; and a
/// file whose data [`holds`](super::holds) or whose section's name
/// [`holds_name`](super::holds_name) says an archive can't hold as written,
/// such as one holding a line shaped like a section marker. It fails on
/// any error reading the tree. Each refusal and failure is a [`TreeError`]
/// naming the path in the tree, and it returns no sections with it.
pub fn tree_sections(prefix: &str, tree: &dyn Fs) -> Result<Vec<Section>, jenny::Error> {
    if !prefix.is_empty() {
        let dir = prefix.strip_suffix('/');
        if !dir.is_some_and(|dir| dir != "." && valid_path(dir)) {
            return Err(jenny::Error::new(format!(
                "the prefix {} is neither empty nor a slash path ending in a slash",
                quote(prefix)
            )));
        }
    }
    let mut ss = Vec::new();
    // The directories below the root, as the walk visits them.
    let mut dirs = Vec::new();
    // The directories that hold an entry.
    let mut full = HashSet::new();
    walk_dir(tree, ".", &mut |p, d, err| {
        if let Some(err) = err {
            return Err(tree_error(p, err));
        }
        let d = d.expect("an entry the walk read");
        if p != "." {
            // Go: path.Dir, which is filepath.Dir on unix.
            full.insert(jenny::fs::dir(p));
        }
        if d.is_dir() {
            if p != "." {
                dirs.push(p.to_owned());
            }
            return Ok(Step::Continue);
        }
        if !d.type_bits().is_regular() {
            return Err(tree_error(
                p,
                jenny::Error::new(format!(
                    "it is {}, not a regular file, and an archive holds only regular files",
                    kind_of(d.type_bits())
                )),
            ));
        }
        let data = tree.read_file(p).map_err(|err| tree_error(p, err))?;
        let name = format!("{prefix}{p}");
        holds(&data).map_err(|err| tree_error(p, err))?;
        if let Err(err) = holds_name(&name) {
            return Err(tree_error(
                p,
                jenny::Error::new(format!(
                    "its section, {}, can't be held in an archive: {}",
                    quote(&name),
                    err
                )),
            ));
        }
        ss.push(Section { name, data });
        Ok(Step::Continue)
    })?;
    for d in &dirs {
        if !full.contains(d) {
            return Err(tree_error(
                d,
                jenny::Error::new(
                    "it is an empty directory, and an archive holds a directory only as the files in it",
                ),
            ));
        }
    }
    ss.sort_by(|a, b| a.name.cmp(&b.name));
    Ok(ss)
}

fn tree_error(path: &str, err: jenny::Error) -> jenny::Error {
    TreeError {
        path: path.to_owned(),
        err,
    }
    .into()
}

/// Why [`tree_sections`] can't read a tree's file, or a directory, as
/// sections.
#[derive(Debug)]
pub struct TreeError {
    /// The path in the tree.
    pub path: String,
    pub err: jenny::Error,
}

impl fmt::Display for TreeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", self.path, self.err)
    }
}

impl StdError for TreeError {
    fn source(&self) -> Option<&(dyn StdError + 'static)> {
        Some(&self.err)
    }
}

impl From<TreeError> for jenny::Error {
    fn from(e: TreeError) -> jenny::Error {
        jenny::Error::typed(e)
    }
}

/// The kind of a file that isn't regular, in a message.
fn kind_of(m: FileMode) -> &'static str {
    if (m & FileMode::SYMLINK).0 != 0 {
        "a symlink"
    } else if (m & FileMode::NAMED_PIPE).0 != 0 {
        "a named pipe"
    } else if (m & FileMode::SOCKET).0 != 0 {
        "a socket"
    } else if (m & FileMode::DEVICE).0 != 0 {
        "a device"
    } else {
        "an irregular file"
    }
}

#[cfg(test)]
mod tree_test;
