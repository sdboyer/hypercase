// Ported from github.com/sdboyer/jenny/fs_verify.go (0b7b485), and FS.Verify
// from github.com/sdboyer/jenny/fs.go (0b7b485).
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

use std::fmt;

use crate::Error;
#[cfg(not(target_family = "wasm"))]
use crate::fs::dir_fs;
use crate::fs::{FS, Fs};

/// DriftError reports one generated file whose persisted copy is missing or
/// differs from it, as found by [`FS::verify_fs`] and [`FS::verify`].
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DriftError {
    /// Path is the generated File's [`File::path`](crate::File::path),
    /// which is also its name in the persisted [`Fs`]: slash-separated on
    /// every OS.
    pub path: String,

    /// Missing is true if the persisted copy does not exist. Diff is then
    /// empty.
    pub missing: bool,

    /// Diff is the difference between the persisted copy and the generated
    /// file: every line of the two, the persisted lines that the generated
    /// file lacks prefixed `- `, the generated lines that the persisted copy
    /// lacks prefixed `+ `, and the lines both have prefixed with two
    /// spaces. Go's is that of github.com/google/go-cmp/cmp.Diff, with the
    /// persisted contents as "-" and the generated contents as "+", which
    /// go-cmp formats differently from run to run on purpose.
    pub diff: String,
}

impl fmt::Display for DriftError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.missing {
            return write!(
                f,
                "{}: generated file should exist, but does not",
                self.path
            );
        }
        write!(f, "{} would have changed:\n\n{}", self.path, self.diff)
    }
}

impl std::error::Error for DriftError {}

impl From<DriftError> for Error {
    fn from(e: DriftError) -> Error {
        Error::typed(e)
    }
}

impl FS {
    /// Verify is [`FS::verify_fs`] against the directory prefix, read
    /// through [`dir_fs`]. prefix may be an absolute path; an empty prefix
    /// is the current directory.
    #[cfg(not(target_family = "wasm"))]
    pub fn verify(&self, prefix: &str) -> Result<(), Error> {
        let prefix = if prefix.is_empty() { "." } else { prefix };
        self.verify_fs(&dir_fs(prefix))
    }

    /// VerifyFS checks the contents of each file against its persisted
    /// copy, the file of the same name in persisted. persisted may be any
    /// [`Fs`], such as a directory through [`dir_fs`],
    /// an [`FS`] or a [`MapFs`](crate::fs::MapFs). Files in persisted that
    /// the FS doesn't contain are ignored.
    ///
    /// If any files are missing or differ, VerifyFS returns a
    /// [`DriftError`] for each, combined with [`Error::join`] in path
    /// order; use [`Error::find`] to find them. If reading persisted
    /// fails other than by a file not existing, VerifyFS returns that error
    /// instead, and no DriftErrors.
    ///
    /// VerifyFS reads the files one at a time, in path order, and stops at
    /// the first that it cannot read. Go's reads up to twelve at once, stops
    /// early if its context is done, and reports the read failure that
    /// happened first.
    pub fn verify_fs(&self, persisted: &dyn Fs) -> Result<(), Error> {
        let mut diffs: Vec<Error> = Vec::new();

        for (path, data) in self.data() {
            let ob = match persisted.read_file(path) {
                Ok(ob) => ob,
                Err(err) if err.is_not_exist() => {
                    diffs.push(
                        DriftError {
                            path: path.to_owned(),
                            missing: true,
                            diff: String::new(),
                        }
                        .into(),
                    );
                    continue;
                }
                Err(err) => {
                    let err = Error::wrap(format!("{path}: error reading file: {err}"), err);
                    return Err(Error::wrap(
                        format!("io error while verifying tree: {err}"),
                        err,
                    ));
                }
            };
            if ob != data {
                diffs.push(
                    DriftError {
                        path: path.to_owned(),
                        missing: false,
                        diff: diff(&ob, data),
                    }
                    .into(),
                );
            }
        }

        match Error::join(diffs) {
            Some(err) => Err(err),
            None => Ok(()),
        }
    }
}

/// The lines of old and new, as [`DriftError::diff`] gives them: those of
/// the longest common subsequence of their lines prefixed with two spaces,
/// the others prefixed `- ` for old and `+ ` for new. Lines are split at
/// each `\n`, so that old and new differ in their lines wherever they
/// differ at all.
///
/// The lines that old and new begin and end with in common are set aside
/// before the subsequence is found, so the time and memory it takes is
/// quadratic only in the lines between them.
fn diff(old: &[u8], new: &[u8]) -> String {
    let a: Vec<&[u8]> = old.split(|&b| b == b'\n').collect();
    let b: Vec<&[u8]> = new.split(|&b| b == b'\n').collect();

    let pre = a.iter().zip(&b).take_while(|(x, y)| x == y).count();
    let suf = a[pre..]
        .iter()
        .rev()
        .zip(b[pre..].iter().rev())
        .take_while(|(x, y)| x == y)
        .count();
    let (ma, mb) = (&a[pre..a.len() - suf], &b[pre..b.len() - suf]);

    // lcs[i][j] is the length of the longest common subsequence of ma[i..]
    // and mb[j..].
    let w = mb.len() + 1;
    let mut lcs = vec![0u32; (ma.len() + 1) * w];
    for i in (0..ma.len()).rev() {
        for j in (0..mb.len()).rev() {
            lcs[i * w + j] = if ma[i] == mb[j] {
                lcs[(i + 1) * w + j + 1] + 1
            } else {
                lcs[(i + 1) * w + j].max(lcs[i * w + j + 1])
            };
        }
    }

    let mut out = String::new();
    let mut line = |prefix: &str, l: &[u8]| {
        out.push_str(prefix);
        out.push_str(&String::from_utf8_lossy(l));
        out.push('\n');
    };
    for l in &a[..pre] {
        line("  ", l);
    }
    let (mut i, mut j) = (0, 0);
    while i < ma.len() || j < mb.len() {
        if i < ma.len() && j < mb.len() && ma[i] == mb[j] {
            line("  ", ma[i]);
            i += 1;
            j += 1;
        } else if i < ma.len() && (j == mb.len() || lcs[(i + 1) * w + j] >= lcs[i * w + j + 1]) {
            line("- ", ma[i]);
            i += 1;
        } else {
            line("+ ", mb[j]);
            j += 1;
        }
    }
    for l in &a[a.len() - suf..] {
        line("  ", l);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::diff;

    #[test]
    fn diff_lines() {
        assert_eq!(diff(b"old\n", b"new\n"), "- old\n+ new\n  \n");
        assert_eq!(
            diff(b"a\nb\nc\nd", b"a\nc\nx\nd"),
            "  a\n- b\n  c\n+ x\n  d\n"
        );
        // A missing final newline is a difference in the last line.
        assert_eq!(diff(b"a\n", b"a"), "  a\n- \n");
        assert_eq!(diff(b"", b"a"), "- \n+ a\n");
    }
}
