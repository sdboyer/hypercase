// Ported from github.com/sdboyer/hypercase/internal/root/root.go (368a072).
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

use crate::internal::osfs;
use crate::toolchain::{MANIFEST, WORKSPACE_TABLE};

/// The workspace root of `dir`, as
/// [`toolchain::MANIFEST`](crate::toolchain::MANIFEST) describes it: the
/// nearest directory, from `dir` upward, whose manifest has a
/// [`WORKSPACE_TABLE`](crate::toolchain::WORKSPACE_TABLE), or else the
/// nearest that holds a manifest. Go: Module, the nearest directory that
/// holds a go.mod, which is always a module's root.
pub fn workspace(dir: &str) -> Result<String, jenny::Error> {
    let dir = osfs::abs(dir)?;
    let mut nearest = None;
    let mut d = dir.clone();
    loop {
        let manifest = jenny::fs::join(&[d.as_str(), MANIFEST.rust]);
        match osfs::stat(&manifest) {
            Ok(_) => {
                if has_workspace_table(&osfs::read_file(&manifest)?) {
                    return Ok(d);
                }
                nearest.get_or_insert_with(|| d.clone());
            }
            Err(err) if !err.is_not_exist() => return Err(err),
            Err(_) => {}
        }
        let parent = jenny::fs::dir(&d);
        if parent == d {
            return nearest.ok_or_else(|| {
                jenny::Error::new(format!(
                    "no {} in {dir} or any directory above it",
                    MANIFEST.rust
                ))
            });
        }
        d = parent;
    }
}

/// Whether a manifest's bytes declare its
/// [`WORKSPACE_TABLE`](crate::toolchain::WORKSPACE_TABLE): a table header
/// whose first key is `workspace`, as `[workspace]` or
/// `[workspace.dependencies]`, or a key of the root table whose first part
/// is `workspace`, as `workspace = { members = [] }` or
/// `workspace.members = []`. Go has no counterpart: every go.mod is a
/// module's root.
///
/// It reads the manifest's lines, not its whole TOML: a line inside a
/// multi-line string that reads as such a header or key is read as one.
pub fn has_workspace_table(manifest: &[u8]) -> bool {
    let text = String::from_utf8_lossy(manifest);
    let mut root_table = true;
    for line in text.lines() {
        let line = line.trim_start_matches([' ', '\t']);
        if let Some(header) = line.strip_prefix('[') {
            root_table = false;
            let header = header.strip_prefix('[').unwrap_or(header);
            if first_key(header) == Some(WORKSPACE_TABLE) {
                return true;
            }
        } else if root_table && first_key(line) == Some(WORKSPACE_TABLE) {
            let after = line[key_len(line)..].trim_start_matches([' ', '\t']);
            if after.starts_with('.') || after.starts_with('=') {
                return true;
            }
        }
    }
    false
}

/// The first part of the dotted key that `s` starts with, after any space:
/// a bare key, or a quoted one, as its text between the quotes.
fn first_key(s: &str) -> Option<&str> {
    let s = s.trim_start_matches([' ', '\t']);
    let n = key_len(s);
    let key = &s[..n];
    match key.as_bytes().first()? {
        b'"' | b'\'' => key.get(1..key.len().checked_sub(1)?),
        _ => Some(key),
    }
}

/// The length of the first part of the dotted key that `s` starts with: a
/// bare key's letters, digits, hyphens and underscores, or a quoted key,
/// its quotes included. A quoted key holding an escape is read to the
/// escaped quote, which no manifest's workspace key holds.
fn key_len(s: &str) -> usize {
    let b = s.as_bytes();
    match b.first() {
        Some(&q @ (b'"' | b'\'')) => match b[1..].iter().position(|&c| c == q) {
            Some(i) => i + 2,
            None => 0,
        },
        _ => b
            .iter()
            .take_while(|&&c| c.is_ascii_alphanumeric() || c == b'-' || c == b'_')
            .count(),
    }
}

/// `target` relative to `base`, with slashes; `target` itself, with
/// slashes, when it can't be made relative.
pub fn rel(base: &str, target: &str) -> String {
    // Go's filepath.ToSlash, the identity on Unix.
    match osfs::rel(base, target) {
        Ok(r) => r,
        Err(_) => target.to_owned(),
    }
}

#[cfg(test)]
mod root_test;
