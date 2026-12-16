// Ported from github.com/sdboyer/jenny/paths.go (0b7b485).
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

use crate::Error;
use crate::fs::{clean, join, valid_path};
use crate::quote::quote;

/// checkPath enforces the path rules of [`File::validate`](crate::File::validate).
/// A File's path is an io/fs name, slash-separated on every OS, so it is
/// checked with [`valid_path`] (Go: `io/fs.ValidPath`) and package path,
/// never path/filepath, whose answers depend on the OS running the check.
///
/// The rules reject everything path/filepath.Localize rejects on any OS, so
/// that a path valid on one OS can be written on all of them, and a
/// generator can't produce output that fails only on Windows.
pub(crate) fn check_path(p: &str) -> Result<(), Error> {
    if path_is_abs(p) {
        return Err(Error::new(format!("{p}: File paths must be relative")));
    }
    if !valid_path(p) || p.contains('\\') {
        return Err(Error::new(format!(
            "{p}: File paths must be clean and slash-separated, with no '.', '..' or empty elements and no backslashes"
        )));
    }
    if p.contains([':', '\0']) {
        return Err(Error::new(format!(
            "{p}: File paths must not contain a colon, which Windows reads as a drive letter or stream name, or a NUL byte"
        )));
    }
    for elem in p.split('/') {
        if windows_device(elem) {
            return Err(Error::new(format!(
                "{p}: File paths must not use {}, which Windows reserves as a device name",
                quote(elem)
            )));
        }
    }
    Ok(())
}

/// windowsDevice reports whether a path element names a Windows device,
/// such as NUL or COM1, which Windows opens in place of a file in any
/// directory.
///
/// Whether a device name followed by an extension (nul.txt) is also
/// reserved depends on the Windows version, so such names are always
/// rejected, as golang.org/x/mod/module.CheckFilePath does for module zips.
/// The set and matching otherwise follow Go's own check, which
/// path/filepath.Localize applies on Windows.
fn windows_device(elem: &str) -> bool {
    let base = elem.split_once('.').map_or(elem, |(base, _)| base);
    let base = base.trim_end_matches(' ').to_uppercase();
    match base.as_str() {
        "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$" => return true,
        _ => {}
    }
    if base.starts_with("COM") || base.starts_with("LPT") {
        match &base[3..] {
            "1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9" | "¹" | "²" | "³" => {
                return true;
            }
            _ => {}
        }
    }
    false
}

/// Reports whether p is absolute. Go: `path.IsAbs`.
pub(crate) fn path_is_abs(p: &str) -> bool {
    p.starts_with('/')
}

/// Joins a and b into a single slash-separated path, and cleans it. Go:
/// `path.Join` of two elements, which is `path/filepath.Join` on unix.
pub(crate) fn path_join(a: &str, b: &str) -> String {
    join(&[a, b])
}

/// The shortest path equivalent to p by purely lexical processing. Go:
/// `path.Clean`, which is `path/filepath.Clean` on unix.
pub(crate) fn path_clean(p: &str) -> String {
    clean(p)
}

/// p with each character mapped to its lower case, one character for one,
/// as Go maps it. Go: `strings.ToLower`, which maps İ (U+0130) to i, where
/// Rust's [`str::to_lowercase`] gives i and a combining dot, and maps Σ to
/// σ wherever it is, where Rust gives ς at the end of a word.
pub(crate) fn to_lower(p: &str) -> String {
    p.chars()
        .map(|c| c.to_lowercase().next().unwrap_or(c))
        .collect()
}
