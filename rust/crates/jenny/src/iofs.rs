// Ported from Go's io/fs/glob.go and io/fs/sub.go (Go 1.27.3), over a
// borrowed file system.
// Copyright The Go Authors. Licensed under the BSD 3-Clause License, as Go is.

//! The parts of Go's `io/fs` that an [`FS`](crate::FS) uses for its `Glob`
//! and `Sub` methods: `fs.Glob`, and `fs.Sub` of a file system that is
//! owned rather than shared, which [`fs::sub`](crate::fs::sub) is.
//!
//! Go's `path.Match` is `r#match`, which reports [`BadPattern`].

use crate::Error;
use crate::fs::{BadPattern, DirEntry, FileInfo, Fs, Invalid, PathError, r#match, valid_path};
use crate::paths::path_join;

/// Glob returns the names of all files matching pattern or an empty list if
/// there is no matching file. The syntax of patterns is the same as in
/// `r#match`. The pattern may describe hierarchical names such as
/// usr/*/bin/ed.
///
/// Glob ignores file system errors such as I/O errors reading directories.
/// The only possible returned error is [`BadPattern`], reporting that the
/// pattern is malformed.
///
/// Glob uses [`Fs::read_dir`] to traverse the directory tree and look for
/// matches for the pattern. Go: `fs.Glob` of a file system that does not
/// implement `fs.GlobFS`.
pub(crate) fn glob(fsys: &dyn Fs, pattern: &str) -> Result<Vec<String>, Error> {
    glob_with_limit(fsys, pattern, 0)
}

// STACK: recurses once per directory level of pattern that has a meta
// character, at most 10000 levels.
fn glob_with_limit(fsys: &dyn Fs, pattern: &str, depth: usize) -> Result<Vec<String>, Error> {
    // This limit is added to prevent stack exhaustion issues. See
    // CVE-2022-30630.
    const PATH_SEPARATORS_LIMIT: usize = 10000;
    if depth > PATH_SEPARATORS_LIMIT {
        return Err(BadPattern.into());
    }

    // Check pattern is well-formed.
    r#match(pattern, "")?;
    if !has_meta(pattern) {
        if fsys.stat(pattern).is_err() {
            return Ok(Vec::new());
        }
        return Ok(vec![pattern.to_owned()]);
    }

    let (dir, file) = path_split(pattern);
    let dir = clean_glob_path(dir);

    if !has_meta(dir) {
        return glob_dir(fsys, dir, file, Vec::new());
    }

    // Prevent infinite recursion. See issue 15879.
    if dir == pattern {
        return Err(BadPattern.into());
    }

    let m = glob_with_limit(fsys, dir, depth + 1)?;
    let mut matches = Vec::new();
    for d in m {
        matches = glob_dir(fsys, &d, file, matches)?;
    }
    Ok(matches)
}

/// cleanGlobPath prepares path for glob matching.
fn clean_glob_path(path: &str) -> &str {
    match path {
        "" => ".",
        _ => &path[..path.len() - 1], // chop off trailing separator
    }
}

/// glob searches for files matching pattern in the directory dir and
/// appends them to matches, returning the updated list. If the directory
/// cannot be opened, glob returns the existing matches. New matches are
/// added in lexicographical order.
///
/// Go returns the matches so far together with a bad pattern's error; an
/// error here is the only result.
fn glob_dir(
    fsys: &dyn Fs,
    dir: &str,
    pattern: &str,
    mut matches: Vec<String>,
) -> Result<Vec<String>, Error> {
    let Ok(infos) = fsys.read_dir(dir) else {
        return Ok(matches); // ignore I/O error
    };

    for info in infos {
        let n = info.name();
        if r#match(pattern, n)? {
            matches.push(path_join(dir, n));
        }
    }
    Ok(matches)
}

/// hasMeta reports whether path contains any of the magic characters
/// recognized by path.Match.
fn has_meta(path: &str) -> bool {
    path.bytes()
        .any(|c| matches!(c, b'*' | b'?' | b'[' | b'\\'))
}

/// Go: `path.Split`, which splits immediately following the final slash.
fn path_split(path: &str) -> (&str, &str) {
    let i = path.rfind('/').map_or(0, |i| i + 1);
    (&path[..i], &path[i..])
}

/// Sub returns an [`Fs`] corresponding to the subtree rooted at fsys's dir.
///
/// If dir is ".", Sub returns fsys unchanged. Otherwise, Sub returns a new
/// Fs implementation sub that, in effect, reads name as fsys reads
/// `path.Join(dir, name)`. Sub does not check if the directory currently
/// exists. Go: `fs.Sub`, of a file system that does not implement
/// `fs.SubFS`.
pub fn sub<'a>(fsys: impl Fs + 'a, dir: &str) -> Result<Box<dyn Fs + 'a>, Error> {
    if !valid_path(dir) {
        return Err(PathError::new("sub", dir, Invalid).into());
    }
    if dir == "." {
        return Ok(Box::new(fsys));
    }
    Ok(Box::new(SubFs {
        fsys,
        dir: dir.to_owned(),
    }))
}

/// The subtree of a file system rooted at a directory. Go: `fs.subFS`.
///
/// Go's subFS also implements Glob, which [`Fs`] has no counterpart for.
struct SubFs<F> {
    fsys: F,
    dir: String,
}

impl<F: Fs> SubFs<F> {
    /// fullName maps name to the fully-qualified name dir/name.
    fn full_name(&self, op: &str, name: &str) -> Result<String, Error> {
        if !valid_path(name) {
            return Err(PathError::new(op, name, Invalid).into());
        }
        Ok(path_join(&self.dir, name))
    }

    /// shorten maps name, which should start with dir, back to the suffix
    /// after dir.
    fn shorten<'n>(&self, name: &'n str) -> Option<&'n str> {
        if name == self.dir {
            return Some(".");
        }
        let (n, d) = (name.as_bytes(), self.dir.as_bytes());
        if n.len() >= d.len() + 2 && n[d.len()] == b'/' && &n[..d.len()] == d {
            return Some(&name[d.len() + 1..]);
        }
        None
    }

    /// fixErr shortens any reported names in PathErrors by stripping dir.
    /// Go changes the path of the error in place.
    fn fix_err(&self, err: Error) -> Error {
        if let Some(e) = err.downcast_ref::<PathError>()
            && let Some(short) = self.shorten(&e.path)
        {
            return PathError::new(&e.op, short, e.err.clone()).into();
        }
        err
    }
}

impl<F: Fs> Fs for SubFs<F> {
    fn read_file(&self, name: &str) -> Result<Vec<u8>, Error> {
        let full = self.full_name("read", name)?;
        self.fsys.read_file(&full).map_err(|err| self.fix_err(err))
    }

    fn read_dir(&self, name: &str) -> Result<Vec<DirEntry>, Error> {
        let full = self.full_name("read", name)?;
        self.fsys.read_dir(&full).map_err(|err| self.fix_err(err))
    }

    /// Go: `fs.Stat` of a subFS, which has no Stat method, so that it opens
    /// the file, and stats that.
    fn stat(&self, name: &str) -> Result<FileInfo, Error> {
        let full = self.full_name("open", name)?;
        self.fsys.stat(&full).map_err(|err| self.fix_err(err))
    }

    /// Go: subFS.ReadLink.
    fn read_link(&self, name: &str) -> Result<String, Error> {
        let full = self.full_name("readlink", name)?;
        self.fsys.read_link(&full).map_err(|err| self.fix_err(err))
    }

    /// Go: subFS.Lstat.
    fn lstat(&self, name: &str) -> Result<FileInfo, Error> {
        let full = self.full_name("lstat", name)?;
        self.fsys.lstat(&full).map_err(|err| self.fix_err(err))
    }

    /// A subFS has no OS root.
    fn os_root(&self) -> Option<&str> {
        None
    }
}
