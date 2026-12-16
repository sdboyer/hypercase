// Ported from github.com/sdboyer/hypercase/internal/walk/walk.go (368a072).
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

use std::collections::BTreeSet;
use std::error::Error as StdError;
use std::fmt;

use jenny::fs::{DirEntry, FileMode, Step};
use jenny::quote::quote;

use crate::archive::{CHECKS_DIR, NAME_RULE, valid_name};
use crate::internal::osfs;
use crate::internal::root::has_workspace_table;
use crate::toolchain::MANIFEST;

/// Calls `file` with each file under `td`, a corpus root's `testdata/`, in
/// lexical order. It skips each directory below `td` that is another corpus
/// root, as `others` holds it by its path, or whose manifest has a workspace
/// table, the root of a nested workspace, as
/// [`toolchain::MANIFEST`](crate::toolchain::MANIFEST) describes them. It
/// returns the walk's error, which ends it.
///
/// No file under a corpus root's `testdata/`, `td` included, is a symbolic
/// link. It follows none: it returns, in the links, each one it reaches,
/// whatever it names, and calls `file` with none of them. Go: Testdata,
/// which returns the links found before an error with the error; here the
/// error is the second of the pair.
pub fn testdata(
    td: &str,
    others: &BTreeSet<String>,
    file: &mut dyn FnMut(&str, &DirEntry),
) -> (Vec<String>, Option<jenny::Error>) {
    let mut links = Vec::new();
    let err = osfs::walk_dir(td, &mut |p, d, err| {
        if let Some(err) = err {
            return Err(err);
        }
        let d = d.expect("an entry the walk read");
        if (d.type_bits() & FileMode::SYMLINK).0 != 0 {
            links.push(p.to_owned());
            return Ok(Step::Continue);
        }
        if d.is_dir() {
            if p != td && (others.contains(p) || nested_workspace(p)) {
                return Ok(Step::SkipDir);
            }
            return Ok(Step::Continue);
        }
        file(p, d);
        Ok(Step::Continue)
    })
    .err();
    (links, err)
}

/// Whether the directory `p` is the root of a nested workspace: its
/// manifest is a regular file, with a workspace table. Go: IsFile of the
/// directory's go.mod, as every go.mod is a module's root.
fn nested_workspace(p: &str) -> bool {
    let manifest = jenny::fs::join(&[p, MANIFEST.rust]);
    is_file(&manifest) && osfs::read_file(&manifest).is_ok_and(|data| has_workspace_table(&data))
}

/// The fix for the symbolic links [`link_reason`] words: a Go format, with
/// one `%s` for the word it gives for them. Go: LinkFix.
pub const LINK_FIX: &str =
    "Remove %s, or replace it with a copy of what it names, if it names anything";

/// Why the symbolic links [`testdata`] returned for `td` are refused,
/// naming each with `name`, and the word [`LINK_FIX`] takes for them: `it`
/// for one, `each` for more. The root-package check, `hypercase strip` and
/// an update word their refusals with it, so the three give one reason and
/// one fix. Go: LinkReason, returning `(reason, it string)`.
pub fn link_reason(
    td: &str,
    links: &[String],
    name: &dyn Fn(&str) -> String,
) -> (String, &'static str) {
    if links.len() == 1 && links[0] == td {
        return (
            format!(
                "{} is a symbolic link, and a corpus root's testdata/ is a directory that holds none",
                name(td)
            ),
            "it",
        );
    }
    if links.len() == 1 {
        return (
            format!(
                "testdata/ holds no symbolic links: {} is one",
                name(&links[0])
            ),
            "it",
        );
    }
    let names: Vec<String> = links.iter().map(|l| name(l)).collect();
    let (last, init) = names.split_last().expect("links to word");
    (
        format!(
            "testdata/ holds no symbolic links: {} and {last} are links",
            init.join(", ")
        ),
        "each",
    )
}

/// Whether `p` names a regular file.
pub fn is_file(p: &str) -> bool {
    osfs::stat(p).is_ok_and(|fi| fi.mode().is_regular())
}

/// Why `path` is no archive of the corpus root `root`, or `Ok` when it is
/// one: a file of a corpus's directory, `testdata/<corpus>/<archive>.txtar`
/// under the root, where the corpus's directory is not `testdata/checks/`,
/// which holds corpus checks' findings, and each name follows the naming
/// rule. Only such an archive's cases run, so only it is one an update
/// writes. The error ends with the fix: it is a [`PathError`], but where
/// the path can't be made relative to the root.
pub fn check_path(root: &str, path: &str) -> Result<(), jenny::Error> {
    let abs_root = osfs::abs(root)?;
    let abs_path = osfs::abs(path)?;
    let rel = osfs::rel(&abs_root, &abs_path)?;
    // Go's filepath.ToSlash, the identity on Unix.
    match archive_path(&rel) {
        Some(e) => Err(e.into()),
        None => Ok(()),
    }
}

/// Why a path is no archive of the corpus root, and what to do about it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PathError {
    pub reason: String,
    pub fix: String,
}

/// Go: `*PathError`'s Error method, `Reason + ". " + Fix`.
impl fmt::Display for PathError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}. {}", self.reason, self.fix)
    }
}

impl StdError for PathError {}

impl From<PathError> for jenny::Error {
    fn from(e: PathError) -> jenny::Error {
        jenny::Error::typed(e)
    }
}

/// [`check_path`]'s rule for `rel`, a slash path relative to the corpus
/// root: `None` when it names an archive. Go: ArchivePath, returning a nil
/// `*PathError` for one.
pub fn archive_path(rel: &str) -> Option<PathError> {
    let parts: Vec<&str> = rel.split('/').collect();
    let file = parts[parts.len() - 1];
    let name = file.strip_suffix(".txtar");
    const NAME_ONE: &str =
        "Name an archive of the corpus root, testdata/<corpus>/<archive>.txtar under it";
    let e = |reason: String, fix: &str| {
        Some(PathError {
            reason,
            fix: fix.to_owned(),
        })
    };
    if parts[0] == ".." || parts[0] != "testdata" || parts.len() < 2 {
        return e(
            "it is not under the corpus root's testdata/, where a corpus's archives are".to_owned(),
            NAME_ONE,
        );
    }
    let Some(name) = name else {
        return e(
            format!("an archive's file name ends in .txtar, and {file} doesn't"),
            NAME_ONE,
        );
    };
    if parts.len() == 2 {
        return e(
            "an archive belongs in a corpus's directory, testdata/<corpus>/, and this one is directly in testdata/".to_owned(),
            "Move it into one, or delete it",
        );
    }
    if parts.len() > 3 {
        return e(
            format!(
                "an archive belongs directly in a corpus's directory, testdata/<corpus>/, and this one is below testdata/{}/, so it is no input",
                parts[1]
            ),
            "Move it into a corpus's directory, or delete it",
        );
    }
    if parts[1] == CHECKS_DIR {
        return e(
            format!(
                "testdata/{CHECKS_DIR}/ holds corpus checks' findings, so no corpus has the directory"
            ),
            "Move the archive into a corpus's directory, or delete it",
        );
    }
    if !valid_name(parts[1]) {
        return e(
            format!(
                "the directory's name, {}, breaks the naming rule: {NAME_RULE}, so no corpus has it",
                quote(parts[1])
            ),
            "Rename the directory",
        );
    }
    if !valid_name(name) {
        return e(
            format!(
                "the archive's name, {}, breaks the naming rule: {NAME_RULE}, so none of its cases run, and no update writes it",
                quote(name)
            ),
            "Rename the archive",
        );
    }
    None
}

#[cfg(test)]
mod walk_test;
