// The file-system interface jenny reads, after Go's io/fs (Go 1.27.3):
// fs.ValidPath and fs.WalkDir follow Go's.
// Copyright The Go Authors. Licensed under the BSD 3-Clause License, as Go is.

use std::error::Error as StdError;
use std::fmt;
use std::ops::{BitAnd, BitOr};
use std::rc::Rc;
use std::sync::Arc;

use super::path::join;
use crate::Error;

/// A file system of slash-separated paths, which an [`FS`](crate::FS) is,
/// and which [`FS::verify_fs`](crate::FS::verify_fs) reads. Go: `io/fs.FS`,
/// with the methods of `fs.ReadFileFS`, `fs.ReadDirFS`, `fs.StatFS` and
/// `fs.ReadLinkFS`.
///
/// Paths are those [`valid_path`] accepts. Errors should be
/// [`PathError`]s, as Go's are, so that [`Error::is_not_exist`] finds a
/// [`NotExist`] in them.
pub trait Fs {
    /// Reads the named file and returns its contents. Go: `fs.ReadFile`.
    fn read_file(&self, path: &str) -> Result<Vec<u8>, Error>;

    /// Reads the named directory and returns its entries sorted by file
    /// name. Go: `fs.ReadDir`.
    fn read_dir(&self, path: &str) -> Result<Vec<DirEntry>, Error>;

    /// Returns a description of the named file. Go: `fs.Stat`.
    fn stat(&self, path: &str) -> Result<FileInfo, Error>;

    /// Returns the target of the named symbolic link. A file system with no
    /// links fails, as by default, with an [`Invalid`] error. Go:
    /// `fs.ReadLink`.
    fn read_link(&self, path: &str) -> Result<String, Error> {
        Err(PathError::new("readlink", path, Invalid).into())
    }

    /// Returns a description of the named file, which, of a symbolic link,
    /// describes the link, not following it. A file system with no links
    /// gives its [`Fs::stat`], as by default. Go: `fs.Lstat`.
    fn lstat(&self, path: &str) -> Result<FileInfo, Error> {
        self.stat(path)
    }

    /// The root directory of the file system as an OS file path, or `None`
    /// if it has none, as by default.
    fn os_root(&self) -> Option<&str> {
        None
    }
}

/// The file system a pointer points to.
macro_rules! fs_through {
    ($ptr:ident) => {
        impl<F: Fs + ?Sized> Fs for $ptr<F> {
            fn read_file(&self, path: &str) -> Result<Vec<u8>, Error> {
                (**self).read_file(path)
            }

            fn read_dir(&self, path: &str) -> Result<Vec<DirEntry>, Error> {
                (**self).read_dir(path)
            }

            fn stat(&self, path: &str) -> Result<FileInfo, Error> {
                (**self).stat(path)
            }

            fn read_link(&self, path: &str) -> Result<String, Error> {
                (**self).read_link(path)
            }

            fn lstat(&self, path: &str) -> Result<FileInfo, Error> {
                (**self).lstat(path)
            }

            fn os_root(&self) -> Option<&str> {
                (**self).os_root()
            }
        }
    };
}

fs_through!(Box);
fs_through!(Rc);
fs_through!(Arc);

impl<F: Fs + ?Sized> Fs for &F {
    fn read_file(&self, path: &str) -> Result<Vec<u8>, Error> {
        (**self).read_file(path)
    }

    fn read_dir(&self, path: &str) -> Result<Vec<DirEntry>, Error> {
        (**self).read_dir(path)
    }

    fn stat(&self, path: &str) -> Result<FileInfo, Error> {
        (**self).stat(path)
    }

    fn read_link(&self, path: &str) -> Result<String, Error> {
        (**self).read_link(path)
    }

    fn lstat(&self, path: &str) -> Result<FileInfo, Error> {
        (**self).lstat(path)
    }

    fn os_root(&self) -> Option<&str> {
        (**self).os_root()
    }
}

/// A file's mode and permission bits, in the layout of Go's
/// `io/fs.FileMode`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct FileMode(pub u32);

impl FileMode {
    /// d: a directory. Go: `fs.ModeDir`.
    pub const DIR: FileMode = FileMode(1 << 31);
    /// L: a symbolic link. Go: `fs.ModeSymlink`.
    pub const SYMLINK: FileMode = FileMode(1 << 27);
    /// D: a device file. Go: `fs.ModeDevice`.
    pub const DEVICE: FileMode = FileMode(1 << 26);
    /// p: a named pipe. Go: `fs.ModeNamedPipe`.
    pub const NAMED_PIPE: FileMode = FileMode(1 << 25);
    /// S: a Unix domain socket. Go: `fs.ModeSocket`.
    pub const SOCKET: FileMode = FileMode(1 << 24);
    /// u: setuid. Go: `fs.ModeSetuid`.
    pub const SETUID: FileMode = FileMode(1 << 23);
    /// g: setgid. Go: `fs.ModeSetgid`.
    pub const SETGID: FileMode = FileMode(1 << 22);
    /// c: a Unix character device, when [`FileMode::DEVICE`] is set. Go:
    /// `fs.ModeCharDevice`.
    pub const CHAR_DEVICE: FileMode = FileMode(1 << 21);
    /// t: sticky. Go: `fs.ModeSticky`.
    pub const STICKY: FileMode = FileMode(1 << 20);
    /// ?: a file of no other known type. Go: `fs.ModeIrregular`.
    pub const IRREGULAR: FileMode = FileMode(1 << 19);
    /// The type bits. Go: `fs.ModeType`.
    pub const TYPE: FileMode = FileMode(
        FileMode::DIR.0
            | FileMode::SYMLINK.0
            | FileMode::NAMED_PIPE.0
            | FileMode::SOCKET.0
            | FileMode::DEVICE.0
            | FileMode::CHAR_DEVICE.0
            | FileMode::IRREGULAR.0,
    );
    /// The Unix permission bits. Go: `fs.ModePerm`.
    pub const PERM: FileMode = FileMode(0o777);

    /// Whether the mode describes a directory. Go: `FileMode.IsDir`.
    pub fn is_dir(self) -> bool {
        self.0 & FileMode::DIR.0 != 0
    }

    /// Whether the mode describes a regular file: no type bit is set. Go:
    /// `FileMode.IsRegular`.
    pub fn is_regular(self) -> bool {
        self.0 & FileMode::TYPE.0 == 0
    }

    /// The Unix permission bits of the mode. Go: `FileMode.Perm`.
    pub fn perm(self) -> FileMode {
        self & FileMode::PERM
    }

    /// The type bits of the mode. Go: `FileMode.Type`.
    pub fn type_bits(self) -> FileMode {
        self & FileMode::TYPE
    }
}

impl BitOr for FileMode {
    type Output = FileMode;

    fn bitor(self, rhs: FileMode) -> FileMode {
        FileMode(self.0 | rhs.0)
    }
}

impl BitAnd for FileMode {
    type Output = FileMode;

    fn bitand(self, rhs: FileMode) -> FileMode {
        FileMode(self.0 & rhs.0)
    }
}

/// A description of a file. Go: `fs.FileInfo`, without its modification
/// time and Sys.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FileInfo {
    name: String,
    size: i64,
    mode: FileMode,
}

impl FileInfo {
    /// A description of a file of the base name `name`, `size` bytes long,
    /// of mode `mode`.
    pub fn new(name: impl Into<String>, size: i64, mode: FileMode) -> FileInfo {
        FileInfo {
            name: name.into(),
            size,
            mode,
        }
    }

    /// The base name of the file. Go: `FileInfo.Name`.
    pub fn name(&self) -> &str {
        &self.name
    }

    /// The length in bytes of a regular file. Go: `FileInfo.Size`.
    pub fn size(&self) -> i64 {
        self.size
    }

    /// Go: `FileInfo.Mode`.
    pub fn mode(&self) -> FileMode {
        self.mode
    }

    /// Whether the file is a directory. Go: `FileInfo.IsDir`.
    pub fn is_dir(&self) -> bool {
        self.mode.is_dir()
    }
}

/// An entry read from a directory, with the [`FileInfo`] of the file it
/// names. Go: `fs.DirEntry`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DirEntry {
    info: FileInfo,
}

/// The entry of the file info describes. Go: `fs.FileInfoToDirEntry`.
impl From<FileInfo> for DirEntry {
    fn from(info: FileInfo) -> DirEntry {
        DirEntry { info }
    }
}

impl DirEntry {
    /// The name of the file or subdirectory the entry names: only the final
    /// element of its path. Go: `DirEntry.Name`.
    pub fn name(&self) -> &str {
        self.info.name()
    }

    /// Whether the entry names a directory. Go: `DirEntry.IsDir`.
    pub fn is_dir(&self) -> bool {
        self.info.is_dir()
    }

    /// The type bits of the entry. Go: `DirEntry.Type`.
    pub fn type_bits(&self) -> FileMode {
        self.info.mode().type_bits()
    }

    /// The description of the file or subdirectory the entry names. Go:
    /// `DirEntry.Info`, which cannot fail here.
    pub fn info(&self) -> &FileInfo {
        &self.info
    }
}

/// An error of an operation on a path, recording the operation and the
/// path. Go: `fs.PathError`.
#[derive(Clone, Debug)]
pub struct PathError {
    pub op: String,
    pub path: String,
    pub err: Error,
}

impl PathError {
    /// The error err of the operation op on path.
    pub fn new(op: &str, path: &str, err: impl Into<Error>) -> PathError {
        PathError {
            op: op.to_owned(),
            path: path.to_owned(),
            err: err.into(),
        }
    }
}

impl fmt::Display for PathError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} {}: {}", self.op, self.path, self.err)
    }
}

impl StdError for PathError {
    fn source(&self) -> Option<&(dyn StdError + 'static)> {
        Some(&self.err)
    }
}

impl From<PathError> for Error {
    fn from(e: PathError) -> Error {
        Error::typed(e)
    }
}

/// Unit error types, each with Go's text.
macro_rules! unit_errors {
    ($($(#[$doc:meta])* $name:ident => $text:literal;)*) => {$(
        $(#[$doc])*
        #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
        pub struct $name;

        impl fmt::Display for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str($text)
            }
        }

        impl StdError for $name {}

        impl From<$name> for Error {
            fn from(e: $name) -> Error {
                Error::typed(e)
            }
        }
    )*};
}

unit_errors! {
    /// "file does not exist", which [`Error::is_not_exist`] finds. Go:
    /// `fs.ErrNotExist`.
    NotExist => "file does not exist";
    /// "file already exists", which [`Error::is_exist`] finds. Go:
    /// `fs.ErrExist`.
    Exist => "file already exists";
    /// "invalid argument". Go: `fs.ErrInvalid`.
    Invalid => "invalid argument";
}

/// Reports whether name is a path that an [`Fs`] accepts: an unrooted,
/// slash-separated sequence of elements, none of which is "", "." or "..",
/// or the name "." of the root itself. Go: `fs.ValidPath`, whose check for
/// invalid UTF-8 a `&str` needs not.
pub fn valid_path(name: &str) -> bool {
    name == "." || name.split('/').all(|elem| !matches!(elem, "" | "." | ".."))
}

/// What the func that [`walk_dir`] calls tells it to do next. Go: a nil
/// error, `fs.SkipDir` or `fs.SkipAll`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    /// Go on walking.
    Continue,
    /// Skip the directory the func was called for, or, called for a file,
    /// the rest of the directory the file is in.
    SkipDir,
    /// Skip everything not yet walked, and stop the walk.
    SkipAll,
}

/// Walks the tree of fsys rooted at root, calling f for each file or
/// directory in the tree, root included, in lexical order. Go:
/// `fs.WalkDir`, with [`Step`] in place of `fs.SkipDir` and `fs.SkipAll`.
///
/// f is given the path of each, which has root as its prefix, its entry,
/// and no error. Where root can't be stat'ed, f is given root, no entry and
/// the error. Where a directory can't be read, f is called for it a second
/// time, with its entry and the error; [`Step::Continue`] then walks
/// on past it. An error f returns stops the walk, and walk_dir returns it.
/// [`Step::SkipDir`] and [`Step::SkipAll`] are as [`Step`] says.
#[allow(clippy::type_complexity)] // Go: fs.WalkDirFunc
pub fn walk_dir(
    fsys: &dyn Fs,
    root: &str,
    f: &mut dyn FnMut(&str, Option<&DirEntry>, Option<Error>) -> Result<Step, Error>,
) -> Result<(), Error> {
    match fsys.stat(root) {
        Err(err) => f(root, None, Some(err)),
        Ok(info) => walk(fsys, root, &DirEntry::from(info), f),
    }
    .map(|_| ())
}

/// Walks name, whose entry is d. Go: walkDir.
// STACK: recursion as deep as the file tree.
#[allow(clippy::type_complexity)] // Go: fs.WalkDirFunc
fn walk(
    fsys: &dyn Fs,
    name: &str,
    d: &DirEntry,
    f: &mut dyn FnMut(&str, Option<&DirEntry>, Option<Error>) -> Result<Step, Error>,
) -> Result<Step, Error> {
    let step = f(name, Some(d), None)?;
    if step != Step::Continue || !d.is_dir() {
        return Ok(skipped(step, d));
    }

    let entries = match fsys.read_dir(name) {
        Ok(entries) => entries,
        Err(err) => {
            // Second call, to report the error reading the directory.
            let step = f(name, Some(d), Some(err))?;
            if step != Step::Continue {
                return Ok(skipped(step, d));
            }
            Vec::new()
        }
    };

    for e in &entries {
        match walk(fsys, &join(&[name, e.name()]), e, f)? {
            Step::Continue => {}
            Step::SkipDir => break,
            Step::SkipAll => return Ok(Step::SkipAll),
        }
    }
    Ok(Step::Continue)
}

/// What a walk of d returns when f returned step for it: a directory it
/// skips is done with, and goes on with its parent.
fn skipped(step: Step, d: &DirEntry) -> Step {
    if step == Step::SkipDir && d.is_dir() {
        Step::Continue
    } else {
        step
    }
}
