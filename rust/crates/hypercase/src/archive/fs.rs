// Ported from github.com/sdboyer/hypercase/archive/fs.go (8359db6).
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

use std::collections::BTreeMap;
use std::rc::Rc;
use std::sync::LazyLock;

use jenny::fs::{
    DirEntry, FileInfo, FileMode, Fs, Invalid, NotExist, PathError, Step, valid_path, walk_dir,
};

use crate::internal::dirs;

/// A case's input view: a read-only file system holding files by slash
/// path, with the trees as its top-level directories. Directories are
/// implied by the paths. Clones share the files, and no reader can change
/// them. Go: the fs.FS that NewFS returns, a memFS.
///
/// Go's memFS also opens its files and directories, as fs.FS's Open does;
/// [`Fs`] reads a file whole, lists a directory, or states either, and has
/// no Open.
#[derive(Clone, Debug, Default)]
pub struct View {
    files: Rc<BTreeMap<String, Vec<u8>>>,
    /// Each directory's entries, sorted.
    dirs: Rc<BTreeMap<String, Vec<String>>>,
}

impl View {
    /// A view holding the given files, keyed by slash path. Go: NewFS,
    /// which copies the files; the view takes them.
    pub fn new(files: BTreeMap<String, Vec<u8>>) -> View {
        let dirs = dirs::index(files.keys().cloned());
        View {
            files: Rc::new(files),
            dirs: Rc::new(dirs),
        }
    }

    /// Every file's path, sorted. Go: memFS.paths, which [`paths`] gives
    /// for a view in Go; here a caller that holds a view calls this.
    pub(crate) fn paths(&self) -> Vec<String> {
        self.files.keys().cloned().collect()
    }
}

/// "is a directory", the error of reading a directory as a file. Go:
/// errIsDir, a pathErr.
static ERR_IS_DIR: LazyLock<jenny::Error> = LazyLock::new(|| jenny::Error::new("is a directory"));

/// "not a directory", the error of listing a file as a directory. Go:
/// errNotDir, a pathErr.
static ERR_NOT_DIR: LazyLock<jenny::Error> = LazyLock::new(|| jenny::Error::new("not a directory"));

/// The description of a file of `size` bytes, or of a directory. Go:
/// fileInfo, whose modification time is the zero time.
fn file_info(name: &str, size: Option<usize>) -> FileInfo {
    match size {
        Some(size) => FileInfo::new(name, size as i64, FileMode(0o444)),
        None => FileInfo::new(name, 0, FileMode::DIR | FileMode(0o555)),
    }
}

/// Go: path.Base, which is filepath.Base on unix.
fn base(name: &str) -> String {
    jenny::fs::base(name).to_owned()
}

impl Fs for View {
    /// Go: memFS.ReadFile.
    fn read_file(&self, name: &str) -> Result<Vec<u8>, jenny::Error> {
        if !valid_path(name) {
            return Err(PathError::new("readfile", name, jenny::Error::from(Invalid)).into());
        }
        if let Some(data) = self.files.get(name) {
            return Ok(data.clone());
        }
        if self.dirs.contains_key(name) {
            return Err(PathError::new("readfile", name, ERR_IS_DIR.clone()).into());
        }
        Err(PathError::new("readfile", name, jenny::Error::from(NotExist)).into())
    }

    /// Go: memFS.ReadDir.
    fn read_dir(&self, name: &str) -> Result<Vec<DirEntry>, jenny::Error> {
        if !valid_path(name) {
            return Err(PathError::new("readdir", name, jenny::Error::from(Invalid)).into());
        }
        let Some(kids) = self.dirs.get(name) else {
            if self.files.contains_key(name) {
                return Err(PathError::new("readdir", name, ERR_NOT_DIR.clone()).into());
            }
            return Err(PathError::new("readdir", name, jenny::Error::from(NotExist)).into());
        };
        Ok(kids
            .iter()
            .map(|k| {
                let full = jenny::fs::join(&[name, k.as_str()]);
                let size = self.files.get(&full).map(Vec::len);
                DirEntry::from(file_info(k, size))
            })
            .collect())
    }

    /// Go: memFS.Stat.
    fn stat(&self, name: &str) -> Result<FileInfo, jenny::Error> {
        if !valid_path(name) {
            return Err(PathError::new("stat", name, jenny::Error::from(Invalid)).into());
        }
        if let Some(data) = self.files.get(name) {
            return Ok(file_info(&base(name), Some(data.len())));
        }
        if self.dirs.contains_key(name) {
            return Ok(file_info(&base(name), None));
        }
        Err(PathError::new("stat", name, jenny::Error::from(NotExist)).into())
    }

    fn os_root(&self) -> Option<&str> {
        None
    }
}

/// The path of every file in a file system, sorted. It reads the file
/// system with [`walk_dir`], so it works on any [`Fs`].
///
/// Go's Paths gives a view's paths without the walk, by a type assertion
/// that [`Fs`] has no counterpart of: here the walk reads a view too, and
/// misses a path no walk reaches, one that isn't valid or that is also the
/// directory of another. The crate's callers that hold a [`View`] read its
/// paths with `View::paths` instead, as Go's type assertion would.
pub fn paths(fsys: &dyn Fs) -> Result<Vec<String>, jenny::Error> {
    let mut ps = Vec::new();
    let err = walk_dir(fsys, ".", &mut |p, d, err| {
        if let Some(err) = err {
            return Err(err);
        }
        if !d.expect("an entry the walk read").is_dir() {
            ps.push(p.to_owned());
        }
        Ok(Step::Continue)
    });
    ps.sort();
    // Go returns the paths found before an error with the error. No caller
    // reads them when the error is set: snapshot.go's writeView, twice,
    // and perturbations.go's holdsExactly, and in tests closings_test.go's
    // viewFiles and closings_topology_test.go's jenny and Run, each return
    // or give up on the error first. So this returns the error alone.
    err.map(|()| ps)
}
