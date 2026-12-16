// Ported from github.com/sdboyer/jenny/fs_iofs.go (0b7b485).
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

use crate::Error;
use crate::fs::{DirEntry, FS, FileInfo, Fs};
use crate::iofs;

// The Fs methods of FS are those of its MapFs view. Go's take the FS's read
// lock around those of its fstest.MapFS.

/// Go's FS also implements `io/fs.FS`'s Open, which [`Fs`] has no
/// counterpart for; Glob and Sub are [`FS::glob`] and [`FS::sub`].
impl Fs for FS {
    /// Go: ReadFile, which implements `io/fs.ReadFileFS`.
    fn read_file(&self, name: &str) -> Result<Vec<u8>, Error> {
        self.view().read_file(name)
    }

    /// Go: ReadDir, which implements `io/fs.ReadDirFS`.
    fn read_dir(&self, name: &str) -> Result<Vec<DirEntry>, Error> {
        self.view().read_dir(name)
    }

    /// Go: Stat, which implements `io/fs.StatFS`.
    fn stat(&self, name: &str) -> Result<FileInfo, Error> {
        self.view().stat(name)
    }

    /// An FS has no OS root.
    fn os_root(&self) -> Option<&str> {
        None
    }
}

impl FS {
    /// Glob returns the names of all files in the FS matching pattern, as
    /// Go's `io/fs.Glob` does. Go: Glob, which implements `io/fs.GlobFS`.
    pub fn glob(&self, pattern: &str) -> Result<Vec<String>, Error> {
        iofs::glob(self.view(), pattern)
    }

    /// Sub returns the subtree of the FS rooted at dir, as Go's `io/fs.Sub`
    /// does. The returned Fs reads through the receiver, which can't change
    /// while it is borrowed. Go: Sub, which implements `io/fs.SubFS`, and
    /// whose result observes later additions.
    pub fn sub(&self, dir: &str) -> Result<Box<dyn Fs + '_>, Error> {
        iofs::sub(FsOnly(self), dir)
    }
}

/// fsOnly hides all but the Fs methods of an FS. Go: fsOnly, which hides
/// all but `io/fs.FS`'s Open, so that the io/fs helper funcs use Open rather
/// than calling back into FS.
struct FsOnly<'a>(&'a FS);

impl Fs for FsOnly<'_> {
    fn read_file(&self, name: &str) -> Result<Vec<u8>, Error> {
        self.0.read_file(name)
    }

    fn read_dir(&self, name: &str) -> Result<Vec<DirEntry>, Error> {
        self.0.read_dir(name)
    }

    fn stat(&self, name: &str) -> Result<FileInfo, Error> {
        self.0.stat(name)
    }

    fn os_root(&self) -> Option<&str> {
        None
    }
}
