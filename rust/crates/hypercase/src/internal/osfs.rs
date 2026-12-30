// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

//! The operating system's files, as hypercase reads and writes them: thin
//! functions over `std::fs` and `std::env` whose errors read as the Go
//! implementation's do, so that a message hypercase prints is the same,
//! byte for byte, as Go's.
//!
//! Every error of a file operation is a [`PathError`] of the operation and
//! the path, around an [`OsError`], which prints the OS's error as Go
//! prints it: `open x: no such file or directory`. The operations are Go's
//! names for them: `open` for reading, writing and creating a file, and
//! `write`, `sync`, `stat`, `lstat`, `mkdir`, `remove`, `chmod` and
//! `readlink`. A rename or
//! a symbolic link, which name two paths, fails with a [`LinkError`].
//!
//! Paths are the OS's, which on the Unix systems hypercase runs on are
//! slash paths: [`jenny::fs`]'s path functions work on them, and this
//! module adds [`abs`] and [`rel`]. Go's `filepath.ToSlash` and
//! `filepath.FromSlash` change nothing on Unix, so no code calls them.

use std::collections::HashSet;
use std::error::Error as StdError;
use std::fmt;
use std::hash::{BuildHasher, Hasher};
use std::io::{self, Read, Write};
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::{DirBuilderExt, MetadataExt, OpenOptionsExt, PermissionsExt};

use jenny::Error;
use jenny::fs::{DirEntry, FileInfo, FileMode, Fs, OsError, PathError, Step, base, clean, join};
pub use jenny::fs::{DirFs, dir_fs, mkdir_all, write_file};

/// The name of the null device. Go: `os.DevNull`.
pub const DEV_NULL: &str = "/dev/null";

/// The error of an operation on two paths, as a rename or a symbolic link
/// names them. It prints as `{op} {old} {new}: {err}`. Go: `os.LinkError`.
#[derive(Clone, Debug)]
pub struct LinkError {
    pub op: String,
    pub old: String,
    pub new: String,
    pub err: Error,
}

impl fmt::Display for LinkError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} {} {}: {}", self.op, self.old, self.new, self.err)
    }
}

impl StdError for LinkError {
    fn source(&self) -> Option<&(dyn StdError + 'static)> {
        Some(&self.err)
    }
}

impl From<LinkError> for Error {
    fn from(e: LinkError) -> Error {
        Error::typed(e)
    }
}

/// The error of the operation op on path, of the OS error e.
fn path_error(op: &str, path: &str, e: io::Error) -> Error {
    PathError::new(op, path, OsError(e)).into()
}

/// The error of the operation op on the paths old and new, of the OS
/// error e.
fn link_error(op: &str, old: &str, new: &str, e: io::Error) -> Error {
    LinkError {
        op: op.to_owned(),
        old: old.to_owned(),
        new: new.to_owned(),
        err: OsError(e).into(),
    }
    .into()
}

/// The named file's contents.
pub fn read_file(name: &str) -> Result<Vec<u8>, Error> {
    let mut f = std::fs::File::open(name).map_err(|e| path_error("open", name, e))?;
    let mut data = Vec::new();
    f.read_to_end(&mut data)
        .map_err(|e| path_error("read", name, e))?;
    Ok(data)
}

/// Makes the directory name, of the permissions perm before the umask.
pub fn mkdir(name: &str, perm: FileMode) -> Result<(), Error> {
    std::fs::DirBuilder::new()
        .mode(perm.perm().0)
        .create(name)
        .map_err(|e| path_error("mkdir", name, e))
}

/// The mode of a file whose metadata is md, in Go's layout.
fn mode_of(md: &std::fs::Metadata) -> FileMode {
    let raw = md.mode();
    let typ = match raw & 0o170000 {
        0o040000 => FileMode::DIR,
        0o120000 => FileMode::SYMLINK,
        0o060000 => FileMode::DEVICE,
        0o020000 => FileMode::DEVICE | FileMode::CHAR_DEVICE,
        0o010000 => FileMode::NAMED_PIPE,
        0o140000 => FileMode::SOCKET,
        // A whiteout, which macOS has and Go counts as a device.
        0o160000 if cfg!(target_os = "macos") => FileMode::DEVICE,
        _ => FileMode(0),
    };
    let mut mode = typ | FileMode(raw & 0o777);
    for (bit, m) in [
        (0o4000, FileMode::SETUID),
        (0o2000, FileMode::SETGID),
        (0o1000, FileMode::STICKY),
    ] {
        if raw & bit != 0 {
            mode = mode | m;
        }
    }
    mode
}

/// The description of the file name, whose metadata is md: its name is
/// name's last element.
fn file_info(name: &str, md: &std::fs::Metadata) -> FileInfo {
    FileInfo::new(base(name), md.len() as i64, mode_of(md))
}

/// The description of the named file, following a symbolic link.
pub fn stat(name: &str) -> Result<FileInfo, Error> {
    let md = std::fs::metadata(name).map_err(|e| path_error("stat", name, e))?;
    Ok(file_info(name, &md))
}

/// The description of the named file; of a symbolic link, the link's own.
pub fn lstat(name: &str) -> Result<FileInfo, Error> {
    let md = std::fs::symlink_metadata(name).map_err(|e| path_error("lstat", name, e))?;
    Ok(file_info(name, &md))
}

/// The description of the open file f, whose name is name. Go:
/// `File.Stat`.
pub fn fstat(f: &std::fs::File, name: &str) -> Result<FileInfo, Error> {
    let md = f.metadata().map_err(|e| path_error("stat", name, e))?;
    Ok(file_info(name, &md))
}

/// A file's identity, the device and inode a stat of it gives, which
/// [`same_file`] compares. Go keeps them in the `Sys` of a FileInfo, which
/// [`FileInfo`] doesn't hold.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FileId {
    dev: u64,
    ino: u64,
}

/// The description of the named file, as [`stat`] gives it, and its
/// [`FileId`].
pub fn stat_id(name: &str) -> Result<(FileInfo, FileId), Error> {
    let md = std::fs::metadata(name).map_err(|e| path_error("stat", name, e))?;
    let id = FileId {
        dev: md.dev(),
        ino: md.ino(),
    };
    Ok((file_info(name, &md), id))
}

/// The description of the named file, as [`lstat`] gives it, a symbolic
/// link's own and not what it links to, and its [`FileId`].
pub fn lstat_id(name: &str) -> Result<(FileInfo, FileId), Error> {
    let md = std::fs::symlink_metadata(name).map_err(|e| path_error("lstat", name, e))?;
    let id = FileId {
        dev: md.dev(),
        ino: md.ino(),
    };
    Ok((file_info(name, &md), id))
}

/// Whether a and b identify the same file. Go: `os.SameFile`.
pub fn same_file(a: &FileId, b: &FileId) -> bool {
    a == b
}

/// The operation of an error reading the entries of an open directory, as
/// Go names it: "readdir" on macOS, and "readdirent" on Linux.
const READDIR_OP: &str = if cfg!(target_os = "macos") {
    "readdir"
} else {
    "readdirent"
};

/// The entries of the named directory, sorted by name. An entry describes
/// a symbolic link itself; where its description can't be read, it is
/// described by its type alone, and an entry gone before its type is read
/// is left out.
pub fn read_dir(name: &str) -> Result<Vec<DirEntry>, Error> {
    let mut entries: Vec<DirEntry> = read_dir_bytes(name)?.into_iter().map(|(_, e)| e).collect();
    entries.sort_by(|a, b| a.name().cmp(b.name()));
    Ok(entries)
}

/// The entries of the named directory, as [`read_dir`] gives them, each
/// with its name's bytes, sorted by those. An entry's name has U+FFFD in
/// place of bytes that aren't UTF-8; the bytes are the name as the
/// operating system gives it, as Go's `os.ReadDir` gives it.
pub fn read_dir_bytes(name: &str) -> Result<Vec<(Vec<u8>, DirEntry)>, Error> {
    let rd = std::fs::read_dir(name).map_err(|e| path_error("open", name, e))?;
    let mut entries = Vec::new();
    for ent in rd {
        let ent = ent.map_err(|e| path_error(READDIR_OP, name, e))?;
        let raw = ent.file_name().as_bytes().to_vec();
        let fname = String::from_utf8_lossy(&raw).into_owned();
        let typ = match ent.file_type() {
            Ok(t) => mode_of_type(&t),
            Err(e) if e.kind() == io::ErrorKind::NotFound => continue,
            Err(e) => return Err(path_error("lstat", &format!("{name}/{fname}"), e)),
        };
        let info = match ent.metadata() {
            Ok(md) => file_info(&fname, &md),
            Err(_) => FileInfo::new(fname, 0, typ),
        };
        entries.push((raw, DirEntry::from(info)));
    }
    entries.sort_by(|a, b| a.0.cmp(&b.0));
    Ok(entries)
}

/// The type bits of a file of type t.
fn mode_of_type(t: &std::fs::FileType) -> FileMode {
    use std::os::unix::fs::FileTypeExt;
    if t.is_dir() {
        FileMode::DIR
    } else if t.is_symlink() {
        FileMode::SYMLINK
    } else if t.is_block_device() {
        FileMode::DEVICE
    } else if t.is_char_device() {
        FileMode::DEVICE | FileMode::CHAR_DEVICE
    } else if t.is_fifo() {
        FileMode::NAMED_PIPE
    } else if t.is_socket() {
        FileMode::SOCKET
    } else {
        FileMode(0)
    }
}

/// The bits of `chmod(2)` for mode: its permissions, setuid, setgid and
/// sticky.
fn unix_mode(mode: FileMode) -> u32 {
    let mut m = mode.perm().0;
    for (bit, fm) in [
        (0o4000, FileMode::SETUID),
        (0o2000, FileMode::SETGID),
        (0o1000, FileMode::STICKY),
    ] {
        if (mode & fm).0 != 0 {
            m |= bit;
        }
    }
    m
}

/// Changes the mode of the named file, or of a symbolic link's target.
pub fn chmod(name: &str, mode: FileMode) -> Result<(), Error> {
    std::fs::set_permissions(name, std::fs::Permissions::from_mode(unix_mode(mode)))
        .map_err(|e| path_error("chmod", name, e))
}

/// Changes the mode of the open file f, whose name is name.
pub fn fchmod(f: &std::fs::File, name: &str, mode: FileMode) -> Result<(), Error> {
    f.set_permissions(std::fs::Permissions::from_mode(unix_mode(mode)))
        .map_err(|e| path_error("chmod", name, e))
}

/// Writes all of data to the open file f, whose name is name. Go:
/// `File.Write`.
pub fn write(f: &mut std::fs::File, name: &str, data: &[u8]) -> Result<(), Error> {
    f.write_all(data).map_err(|e| path_error("write", name, e))
}

/// Commits what was written to the open file f, whose name is name, to
/// stable storage: on macOS with `F_FULLFSYNC`, as Go does. Go:
/// `File.Sync`.
pub fn sync(f: &std::fs::File, name: &str) -> Result<(), Error> {
    f.sync_all().map_err(|e| path_error("sync", name, e))
}

/// EEXIST, which is 17 on every Unix.
const EEXIST: i32 = 17;

/// ENOTDIR, which is 20 on every Unix.
const ENOTDIR: i32 = 20;

/// Renames oldpath to newpath, replacing a file at newpath. A directory at
/// newpath is an error, "file exists", unless it is oldpath itself under
/// another name, as a rename that changes only case on a file system that
/// ignores case has it.
pub fn rename(oldpath: &str, newpath: &str) -> Result<(), Error> {
    if let Ok(new) = std::fs::symlink_metadata(newpath)
        && new.is_dir()
    {
        match std::fs::symlink_metadata(oldpath) {
            Err(e) => return Err(link_error("rename", oldpath, newpath, e)),
            Ok(old) => {
                if newpath == oldpath || old.dev() != new.dev() || old.ino() != new.ino() {
                    let e = io::Error::from_raw_os_error(EEXIST);
                    return Err(link_error("rename", oldpath, newpath, e));
                }
            }
        }
    }
    std::fs::rename(oldpath, newpath).map_err(|e| link_error("rename", oldpath, newpath, e))
}

/// Removes the named file or empty directory. Where both fail, the error
/// is the directory's, unless that says the name is no directory.
pub fn remove(name: &str) -> Result<(), Error> {
    let Err(file_err) = std::fs::remove_file(name) else {
        return Ok(());
    };
    let Err(dir_err) = std::fs::remove_dir(name) else {
        return Ok(());
    };
    let e = if dir_err.raw_os_error() == Some(ENOTDIR) {
        file_err
    } else {
        dir_err
    };
    Err(path_error("remove", name, e))
}

/// Removes path and everything under it. A path that doesn't exist is no
/// error, nor is an empty path. A path whose last element is "." can't be
/// removed: its error is `RemoveAll {path}: invalid argument`. Any other
/// failure is a [`PathError`] of the operation `unlinkat` on path.
pub fn remove_all(path: &str) -> Result<(), Error> {
    if path.is_empty() {
        return Ok(());
    }
    if path == "." || path.ends_with("/.") {
        let e = io::Error::from_raw_os_error(22); // EINVAL
        return Err(path_error("RemoveAll", path, e));
    }
    match remove(path) {
        Ok(()) => return Ok(()),
        Err(err) if err.is_not_exist() => return Ok(()),
        Err(_) => {}
    }
    match std::fs::remove_dir_all(path) {
        Ok(()) => Ok(()),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(path_error("unlinkat", path, e)),
    }
}

/// Makes newname a symbolic link to oldname.
pub fn symlink(oldname: &str, newname: &str) -> Result<(), Error> {
    std::os::unix::fs::symlink(oldname, newname)
        .map_err(|e| link_error("symlink", oldname, newname, e))
}

/// The target of the named symbolic link. A target that is not UTF-8 has
/// U+FFFD in place of its invalid bytes.
pub fn readlink(name: &str) -> Result<String, Error> {
    match std::fs::read_link(name) {
        Ok(p) => Ok(p.to_string_lossy().into_owned()),
        Err(e) => Err(path_error("readlink", name, e)),
    }
}

/// The directory for temporary files: $TMPDIR if it is set and not empty,
/// and /tmp otherwise. It need not exist. Go: `os.TempDir`.
pub fn temp_dir() -> String {
    let dir = getenv("TMPDIR");
    if dir.is_empty() {
        return "/tmp".to_owned();
    }
    dir
}

/// An absolute path of the current directory: $PWD where it names the
/// current directory, and otherwise the OS's. Go: `os.Getwd`.
pub fn getwd() -> Result<String, Error> {
    let pwd = getenv("PWD");
    if pwd.starts_with('/') {
        let dot = std::fs::metadata(".").map_err(|e| path_error("stat", ".", e))?;
        if let Ok(md) = std::fs::metadata(&pwd)
            && md.dev() == dot.dev()
            && md.ino() == dot.ino()
        {
            return Ok(pwd);
        }
    }
    match std::env::current_dir() {
        Ok(dir) => Ok(dir.to_string_lossy().into_owned()),
        Err(e) => {
            let e = OsError(e);
            Err(Error::wrap(format!("getwd: {e}"), e))
        }
    }
}

/// The value of the environment variable key, or "" where it is not set.
/// A key that is empty or holds `=` names no variable. A value that is not
/// UTF-8 has U+FFFD in place of its invalid bytes. Go: `os.Getenv`.
pub fn getenv(key: &str) -> String {
    if key.is_empty() || key.contains('=') {
        return String::new();
    }
    std::env::var_os(key).map_or_else(String::new, |v| v.to_string_lossy().into_owned())
}

/// The environment, as `key=value` entries, each key once. Text that is
/// not UTF-8 has U+FFFD in place of its invalid bytes. Go: `os.Environ`.
pub fn environ() -> Vec<String> {
    let mut seen = HashSet::new();
    std::env::vars_os()
        .filter(|(k, _)| seen.insert(k.clone()))
        .map(|(k, v)| format!("{}={}", k.to_string_lossy(), v.to_string_lossy()))
        .collect()
}

/// A random decimal number, for the name of a temporary file.
fn random_name() -> String {
    let mut h = std::collections::hash_map::RandomState::new().build_hasher();
    h.write_u32(std::process::id());
    (h.finish() as u32).to_string()
}

/// Creates a new file in the directory dir, for reading and writing, of
/// mode 0600 before the umask, and returns it and its name. The name is
/// pattern with a random number in place of its last `*`, or after it
/// where it has none. A pattern that holds a slash is an error. Go:
/// `os.CreateTemp`, with a dir that is not empty.
pub fn create_temp(dir: &str, pattern: &str) -> Result<(std::fs::File, String), Error> {
    if pattern.contains('/') {
        let err = Error::new("pattern contains path separator");
        return Err(PathError::new("createtemp", pattern, err).into());
    }
    let (prefix, suffix) = pattern.rsplit_once('*').unwrap_or((pattern, ""));
    let prefix = if dir.ends_with('/') {
        format!("{dir}{prefix}")
    } else {
        format!("{dir}/{prefix}")
    };
    for _ in 0..10000 {
        let name = format!("{prefix}{}{suffix}", random_name());
        match std::fs::OpenOptions::new()
            .read(true)
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(&name)
        {
            Ok(f) => return Ok((f, name)),
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(path_error("open", &name, e)),
        }
    }
    let err = jenny::fs::Exist;
    Err(PathError::new("createtemp", &format!("{prefix}*{suffix}"), err).into())
}

/// Creates a new directory in the directory dir, of mode 0700 before the
/// umask, and returns its name. The name is pattern with a random number
/// in place of its last `*`, or after it where it has none. A pattern with
/// a slash in it is an error. Go: `os.MkdirTemp`, with a dir that is not
/// empty.
pub fn mkdir_temp(dir: &str, pattern: &str) -> Result<String, Error> {
    if pattern.contains('/') {
        let err = Error::new("pattern contains path separator");
        return Err(PathError::new("mkdirtemp", pattern, err).into());
    }
    let (prefix, suffix) = pattern.rsplit_once('*').unwrap_or((pattern, ""));
    let prefix = if dir.ends_with('/') {
        format!("{dir}{prefix}")
    } else {
        format!("{dir}/{prefix}")
    };
    for _ in 0..10000 {
        let name = format!("{prefix}{}{suffix}", random_name());
        match std::fs::DirBuilder::new().mode(0o700).create(&name) {
            Ok(()) => return Ok(name),
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(path_error("mkdir", &name, e)),
        }
    }
    let err = jenny::fs::Exist;
    Err(PathError::new("mkdirtemp", &format!("{prefix}*{suffix}"), err).into())
}

/// An absolute path for path: path itself where it is absolute, and
/// otherwise path joined to the current directory, cleaned. Go:
/// `filepath.Abs`.
pub fn abs(path: &str) -> Result<String, Error> {
    if path.starts_with('/') {
        return Ok(clean(path));
    }
    Ok(join(&[&getwd()?, path]))
}

/// The elements of a cleaned path, as [`rel`] compares them: an empty
/// first element for a rooted path, and none for an empty one.
fn elements(p: &str) -> Vec<&str> {
    match p {
        "" => Vec::new(),
        "/" => vec![""],
        _ => p.split('/').collect(),
    }
}

/// A path to targpath relative to basepath: one that, joined to basepath,
/// names targpath, by the paths' text alone, cleaned. One path rooted and
/// the other not, or a basepath that would need its parent's name, is an
/// error. Go: `filepath.Rel`, on Unix.
pub fn rel(basepath: &str, targpath: &str) -> Result<String, Error> {
    let base = clean(basepath);
    let targ = clean(targpath);
    if base == targ {
        return Ok(".".to_owned());
    }
    let cant = || Error::new(format!("Rel: can't make {targpath} relative to {basepath}"));
    let base = if base == "." { "" } else { base.as_str() };
    if base.starts_with('/') != targ.starts_with('/') {
        return Err(cant());
    }
    let b = elements(base);
    let t = elements(&targ);
    let common = b.iter().zip(&t).take_while(|(x, y)| x == y).count();
    if b.get(common) == Some(&"..") {
        return Err(cant());
    }
    if common == b.len() {
        return Ok(t[common..].join("/"));
    }
    let mut up = vec![".."; b.len() - common];
    up.extend(&t[common..]);
    Ok(clean(&up.join("/")))
}

/// The OS's files as an [`Fs`] whose stat doesn't follow a symbolic link,
/// for [`walk_dir`], which hands it OS paths.
struct Lstat;

impl Fs for Lstat {
    fn read_file(&self, path: &str) -> Result<Vec<u8>, Error> {
        read_file(path)
    }

    fn read_dir(&self, path: &str) -> Result<Vec<DirEntry>, Error> {
        read_dir(path)
    }

    fn stat(&self, path: &str) -> Result<FileInfo, Error> {
        lstat(path)
    }
}

/// Walks the tree of the OS's files rooted at root, as
/// [`jenny::fs::walk_dir`] walks a file system: f is called for root and
/// for each file and directory under it, in lexical order, with paths that
/// have root as their prefix. It follows no symbolic link, root included.
/// Go: `filepath.WalkDir`.
#[allow(clippy::type_complexity)] // Go: fs.WalkDirFunc
pub fn walk_dir(
    root: &str,
    f: &mut dyn FnMut(&str, Option<&DirEntry>, Option<Error>) -> Result<Step, Error>,
) -> Result<(), Error> {
    jenny::fs::walk_dir(&Lstat, root, f)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A new directory, removed when dropped.
    struct TempDir(String);

    impl TempDir {
        fn new(tag: &str) -> TempDir {
            let dir = format!("{}/hypercase-osfs-{tag}-{}", temp_dir(), std::process::id());
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(&dir).unwrap();
            TempDir(dir)
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    /// Each want is what Go's filepath.Rel gives.
    #[test]
    fn rel_cases() {
        for (base, targ, want) in [
            ("a/b", "a/b", Ok(".")),
            ("a/b/.", "a/b", Ok(".")),
            ("a/b", "a/b/.", Ok(".")),
            ("./a/b", "a/b", Ok(".")),
            ("a/b", "./a/b", Ok(".")),
            ("ab/cd", "ab/cde", Ok("../cde")),
            ("ab/cd", "ab/c", Ok("../c")),
            ("a/b", "a/b/c/d", Ok("c/d")),
            ("a/b", "a/b/../c", Ok("../c")),
            ("a/b/../c", "a/b", Ok("../b")),
            ("a/b/c", "a/c/d", Ok("../../c/d")),
            ("a/b", "c/d", Ok("../../c/d")),
            ("a/b/c/d", "a/b", Ok("../..")),
            ("a/b/c/d", "a/b/", Ok("../..")),
            ("a/b/c/d/", "a/b", Ok("../..")),
            ("a/b/c/d/", "a/b/", Ok("../..")),
            ("../../a/b", "../../a/b/c/d", Ok("c/d")),
            ("/a/b", "/a/b", Ok(".")),
            ("/a/b/.", "/a/b", Ok(".")),
            ("/a/b", "/a/b/.", Ok(".")),
            ("/ab/cd", "/ab/cde", Ok("../cde")),
            ("/ab/cd", "/ab/c", Ok("../c")),
            ("/a/b", "/a/b/c/d", Ok("c/d")),
            ("/a/b", "/a/b/../c", Ok("../c")),
            ("/a/b/../c", "/a/b", Ok("../b")),
            ("/a/b/c", "/a/c/d", Ok("../../c/d")),
            ("/a/b", "/c/d", Ok("../../c/d")),
            ("/a/b/c/d", "/a/b", Ok("../..")),
            ("/a/b/c/d", "/a/b/", Ok("../..")),
            ("/a/b/c/d/", "/a/b", Ok("../..")),
            ("/a/b/c/d/", "/a/b/", Ok("../..")),
            ("/../../a/b", "/../../a/b/c/d", Ok("c/d")),
            (".", "a/b", Ok("a/b")),
            (".", "..", Ok("..")),
            ("a", ".", Ok("..")),
            ("", "a", Ok("a")),
            ("/", "/a/b", Ok("a/b")),
            ("/a", "/", Ok("..")),
            ("..", "a", Err("Rel: can't make a relative to ..")),
            ("../a", "b", Err("Rel: can't make b relative to ../a")),
            ("a", "/a", Err("Rel: can't make /a relative to a")),
            ("/a", "a", Err("Rel: can't make a relative to /a")),
        ] {
            let got = rel(base, targ).map_err(|e| e.to_string());
            let want = want.map(str::to_owned).map_err(str::to_owned);
            assert_eq!(got, want, "rel({base:?}, {targ:?})");
        }
    }

    #[test]
    fn errors() {
        let tmp = TempDir::new("errors");
        let dir = tmp.0.as_str();
        write_file(&format!("{dir}/f"), b"f", FileMode(0o644)).unwrap();
        mkdir(&format!("{dir}/d"), FileMode(0o755)).unwrap();
        for (err, want) in [
            (
                read_file(&format!("{dir}/missing")).err(),
                format!("open {dir}/missing: no such file or directory"),
            ),
            (
                read_file(&format!("{dir}/d")).err(),
                format!("read {dir}/d: is a directory"),
            ),
            (
                stat(&format!("{dir}/missing")).err(),
                format!("stat {dir}/missing: no such file or directory"),
            ),
            (
                lstat(&format!("{dir}/f/x")).err(),
                format!("lstat {dir}/f/x: not a directory"),
            ),
            (
                mkdir(&format!("{dir}/d"), FileMode(0o755)).err(),
                format!("mkdir {dir}/d: file exists"),
            ),
            (
                read_dir(&format!("{dir}/f")).err(),
                format!("open {dir}/f: not a directory"),
            ),
            (
                remove(&format!("{dir}/missing")).err(),
                format!("remove {dir}/missing: no such file or directory"),
            ),
            (
                chmod(&format!("{dir}/missing"), FileMode(0o644)).err(),
                format!("chmod {dir}/missing: no such file or directory"),
            ),
            (
                readlink(&format!("{dir}/f")).err(),
                format!("readlink {dir}/f: invalid argument"),
            ),
            (
                rename(&format!("{dir}/missing"), &format!("{dir}/g")).err(),
                format!("rename {dir}/missing {dir}/g: no such file or directory"),
            ),
            (
                rename(&format!("{dir}/f"), &format!("{dir}/d")).err(),
                format!("rename {dir}/f {dir}/d: file exists"),
            ),
            (
                symlink("f", &format!("{dir}/d")).err(),
                format!("symlink f {dir}/d: file exists"),
            ),
            (
                remove_all(&format!("{dir}/d/.")).err(),
                format!("RemoveAll {dir}/d/.: invalid argument"),
            ),
            (
                create_temp(dir, "a/b*").err(),
                "createtemp a/b*: pattern contains path separator".to_owned(),
            ),
        ] {
            assert_eq!(err.map(|e| e.to_string()), Some(want));
        }
        assert!(stat(&format!("{dir}/missing")).unwrap_err().is_not_exist());
        assert!(
            mkdir(&format!("{dir}/d"), FileMode(0o755))
                .unwrap_err()
                .is_exist()
        );
        let err = rename(&format!("{dir}/missing"), &format!("{dir}/g")).unwrap_err();
        assert!(err.find::<LinkError>().is_some() && err.is_not_exist());
    }

    #[test]
    fn files() {
        let tmp = TempDir::new("files");
        let dir = tmp.0.as_str();
        mkdir_all(&format!("{dir}/a/b"), FileMode(0o755)).unwrap();
        write_file(&format!("{dir}/a/b/f"), b"data", FileMode(0o640)).unwrap();
        symlink("b/f", &format!("{dir}/a/link")).unwrap();

        let info = stat(&format!("{dir}/a/link")).unwrap();
        assert_eq!(
            (info.name(), info.size(), info.mode()),
            ("link", 4, FileMode(0o640))
        );
        let info = lstat(&format!("{dir}/a/link")).unwrap();
        assert_eq!(info.mode().type_bits(), FileMode::SYMLINK);
        assert_eq!(readlink(&format!("{dir}/a/link")).unwrap(), "b/f");
        let names: Vec<(String, bool)> = read_dir(&format!("{dir}/a"))
            .unwrap()
            .iter()
            .map(|e| (e.name().to_owned(), e.is_dir()))
            .collect();
        assert_eq!(names, [("b".to_owned(), true), ("link".to_owned(), false)]);

        chmod(&format!("{dir}/a/b/f"), FileMode(0o600)).unwrap();
        assert_eq!(
            stat(&format!("{dir}/a/b/f")).unwrap().mode(),
            FileMode(0o600)
        );

        let (_, a) = stat_id(&format!("{dir}/a/b/f")).unwrap();
        let (_, b) = stat_id(&format!("{dir}/a/link")).unwrap();
        let (_, c) = stat_id(&format!("{dir}/a/b")).unwrap();
        assert!(same_file(&a, &b) && !same_file(&a, &c));

        let (_, name) = create_temp(&format!("{dir}/a"), ".tmp-*-x").unwrap();
        let tmp_name = base(&name);
        assert!(
            tmp_name.starts_with(".tmp-") && tmp_name.ends_with("-x"),
            "{name}"
        );
        assert_eq!(
            stat(&name).unwrap().mode(),
            FileMode(0o600) & stat(&name).unwrap().mode()
        );
        rename(&name, &format!("{dir}/a/renamed")).unwrap();
        assert_eq!(read_file(&format!("{dir}/a/renamed")).unwrap(), b"");

        let mut walked = Vec::new();
        walk_dir(&format!("{dir}/a"), &mut |p, d, err| {
            assert!(err.is_none(), "{err:?}");
            let d = d.expect("an entry");
            walked.push((rel(dir, p).unwrap(), d.is_dir()));
            Ok(Step::Continue)
        })
        .unwrap();
        assert_eq!(
            walked,
            [
                ("a".to_owned(), true),
                ("a/b".to_owned(), true),
                ("a/b/f".to_owned(), false),
                ("a/link".to_owned(), false),
                ("a/renamed".to_owned(), false),
            ]
        );

        remove(&format!("{dir}/a/renamed")).unwrap();
        remove_all(&format!("{dir}/a")).unwrap();
        remove_all(&format!("{dir}/a")).unwrap();
        assert!(stat(&format!("{dir}/a")).unwrap_err().is_not_exist());
    }

    #[test]
    fn environment() {
        assert_eq!(getenv(""), "");
        assert_eq!(getenv("A=B"), "");
        assert_eq!(getenv("HYPERCASE_OSFS_SURELY_UNSET"), "");
        let path = getenv("PATH");
        assert!(environ().contains(&format!("PATH={path}")));
        assert!(abs("x").unwrap().ends_with("/x"));
        assert_eq!(abs("/a/../b/").unwrap(), "/b");
    }
}
