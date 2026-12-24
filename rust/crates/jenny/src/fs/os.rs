// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

use std::error::Error as StdError;
use std::fmt;
use std::io;

use crate::Error;
#[cfg(not(target_family = "wasm"))]
use {
    super::fsys::{DirEntry, FileInfo, FileMode, Fs, Invalid, PathError, valid_path},
    std::io::{Read, Write},
};

/// An error of the operating system, which prints as Go prints the errno
/// it carries: `no such file or directory`, where Rust prints `No such file
/// or directory (os error 2)`. Its source is the [`io::Error`], so that
/// [`Error::is_not_exist`] and [`Error::is_exist`] see its kind.
///
/// An errno Go's table for the OS has text for prints that text, where jenny
/// knows it: on macOS and Linux, for the errnos file operations commonly
/// give. Any other prints as Go prints an errno beyond its table, `errno N`.
/// An error that carries no errno prints as the [`io::Error`] does.
#[derive(Debug)]
pub struct OsError(pub io::Error);

impl fmt::Display for OsError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let Some(errno) = self.0.raw_os_error() else {
            return fmt::Display::fmt(&self.0, f);
        };
        match ERRNO_TEXT.iter().find(|&&(n, _)| n == errno) {
            Some((_, text)) => f.write_str(text),
            None => write!(f, "errno {errno}"),
        }
    }
}

impl StdError for OsError {
    fn source(&self) -> Option<&(dyn StdError + 'static)> {
        Some(&self.0)
    }
}

impl From<OsError> for Error {
    fn from(e: OsError) -> Error {
        Error::typed(e)
    }
}

/// Go's text for each errno, from `syscall.Errno(n).Error()` of Go 1.27.3
/// on darwin.
#[cfg(target_os = "macos")]
const ERRNO_TEXT: &[(i32, &str)] = &[
    (1, "operation not permitted"),            // EPERM
    (2, "no such file or directory"),          // ENOENT
    (4, "interrupted system call"),            // EINTR
    (5, "input/output error"),                 // EIO
    (6, "device not configured"),              // ENXIO
    (9, "bad file descriptor"),                // EBADF
    (13, "permission denied"),                 // EACCES
    (16, "resource busy"),                     // EBUSY
    (17, "file exists"),                       // EEXIST
    (18, "cross-device link"),                 // EXDEV
    (19, "operation not supported by device"), // ENODEV
    (20, "not a directory"),                   // ENOTDIR
    (21, "is a directory"),                    // EISDIR
    (22, "invalid argument"),                  // EINVAL
    (23, "too many open files in system"),     // ENFILE
    (24, "too many open files"),               // EMFILE
    (26, "text file busy"),                    // ETXTBSY
    (27, "file too large"),                    // EFBIG
    (28, "no space left on device"),           // ENOSPC
    (30, "read-only file system"),             // EROFS
    (31, "too many links"),                    // EMLINK
    (32, "broken pipe"),                       // EPIPE
    (35, "resource temporarily unavailable"),  // EAGAIN
    (62, "too many levels of symbolic links"), // ELOOP
    (63, "file name too long"),                // ENAMETOOLONG
    (66, "directory not empty"),               // ENOTEMPTY
    (69, "disc quota exceeded"),               // EDQUOT
];

/// Go's text for each errno, from `syscall.Errno(n).Error()` of Go 1.27.3
/// on linux.
#[cfg(target_os = "linux")]
const ERRNO_TEXT: &[(i32, &str)] = &[
    (1, "operation not permitted"),            // EPERM
    (2, "no such file or directory"),          // ENOENT
    (4, "interrupted system call"),            // EINTR
    (5, "input/output error"),                 // EIO
    (6, "no such device or address"),          // ENXIO
    (9, "bad file descriptor"),                // EBADF
    (11, "resource temporarily unavailable"),  // EAGAIN
    (13, "permission denied"),                 // EACCES
    (16, "device or resource busy"),           // EBUSY
    (17, "file exists"),                       // EEXIST
    (18, "invalid cross-device link"),         // EXDEV
    (19, "no such device"),                    // ENODEV
    (20, "not a directory"),                   // ENOTDIR
    (21, "is a directory"),                    // EISDIR
    (22, "invalid argument"),                  // EINVAL
    (23, "too many open files in system"),     // ENFILE
    (24, "too many open files"),               // EMFILE
    (26, "text file busy"),                    // ETXTBSY
    (27, "file too large"),                    // EFBIG
    (28, "no space left on device"),           // ENOSPC
    (30, "read-only file system"),             // EROFS
    (31, "too many links"),                    // EMLINK
    (32, "broken pipe"),                       // EPIPE
    (36, "file name too long"),                // ENAMETOOLONG
    (39, "directory not empty"),               // ENOTEMPTY
    (40, "too many levels of symbolic links"), // ELOOP
    (122, "disk quota exceeded"),              // EDQUOT
];

/// On any other OS, jenny knows no errno's text.
#[cfg(not(any(target_os = "macos", target_os = "linux")))]
const ERRNO_TEXT: &[(i32, &str)] = &[];

/// A file system for the tree of files beneath the directory dir. Go:
/// `os.DirFS`.
///
/// It reads only paths within the tree, though a symbolic link in it may
/// lead out of it. Its errors are [`PathError`]s of the name read, as
/// Go's are, of an [`OsError`] where the OS fails.
#[cfg(not(target_family = "wasm"))]
pub fn dir_fs(dir: &str) -> DirFs {
    DirFs(dir.to_owned())
}

/// The file system of [`dir_fs`]. Go: `os.dirFS`.
#[cfg(not(target_family = "wasm"))]
#[derive(Clone, Debug)]
pub struct DirFs(String);

#[cfg(not(target_family = "wasm"))]
impl DirFs {
    /// The OS path of name, or the error that keeps it from having one, as
    /// Go's dirFS.join gives them.
    fn join(&self, name: &str) -> Result<String, Error> {
        let dir = &self.0;
        if dir.is_empty() {
            return Err(Error::new("os: DirFS with empty root"));
        }
        if !valid_path(name) || name.contains('\0') {
            return Err(Invalid.into());
        }
        if dir.ends_with('/') {
            return Ok(format!("{dir}{name}"));
        }
        Ok(format!("{dir}/{name}"))
    }
}

/// The operation of an error reading the entries of an open directory. Go:
/// "readdir" on darwin, and "readdirent" on linux.
#[cfg(not(target_family = "wasm"))]
const READDIR_OP: &str = if cfg!(target_os = "macos") {
    "readdir"
} else {
    "readdirent"
};

#[cfg(not(target_family = "wasm"))]
impl Fs for DirFs {
    /// Go: dirFS.ReadFile.
    fn read_file(&self, name: &str) -> Result<Vec<u8>, Error> {
        let full = self
            .join(name)
            .map_err(|err| PathError::new("readfile", name, err))?;
        let os_err = |op: &str, e: io::Error| PathError::new(op, name, OsError(e));
        let mut f = std::fs::File::open(&full).map_err(|e| os_err("open", e))?;
        let mut data = Vec::new();
        f.read_to_end(&mut data).map_err(|e| os_err("read", e))?;
        Ok(data)
    }

    /// Go: dirFS.ReadDir. An entry's info is read with the directory, and
    /// describes a symbolic link itself; where it can't be read, the entry
    /// is described by its type alone. An entry gone before its type is
    /// read is left out.
    fn read_dir(&self, name: &str) -> Result<Vec<DirEntry>, Error> {
        let full = self
            .join(name)
            .map_err(|err| PathError::new("readdir", name, err))?;
        let os_err = |op: &str, e: io::Error| PathError::new(op, name, OsError(e));
        let mut entries = Vec::new();
        for ent in std::fs::read_dir(&full).map_err(|e| os_err("open", e))? {
            let ent = ent.map_err(|e| os_err(READDIR_OP, e))?;
            let fname = ent.file_name().to_string_lossy().into_owned();
            let typ = match ent.file_type() {
                Ok(t) => mode_of_type(&t),
                Err(e) if e.kind() == io::ErrorKind::NotFound => continue,
                Err(e) => return Err(os_err("lstat", e).into()),
            };
            let info = match ent.metadata() {
                Ok(md) => file_info(&fname, &md),
                Err(_) => FileInfo::new(fname, 0, typ),
            };
            entries.push(DirEntry::from(info));
        }
        entries.sort_by(|a, b| a.name().cmp(b.name()));
        Ok(entries)
    }

    /// Go: dirFS.Stat, which follows a symbolic link.
    fn stat(&self, name: &str) -> Result<FileInfo, Error> {
        let full = self
            .join(name)
            .map_err(|err| PathError::new("stat", name, err))?;
        let md = std::fs::metadata(&full).map_err(|e| PathError::new("stat", name, OsError(e)))?;
        Ok(file_info(os_base(&full), &md))
    }

    /// Go: dirFS.ReadLink. A target that is not UTF-8 has U+FFFD in place
    /// of its invalid bytes.
    fn read_link(&self, name: &str) -> Result<String, Error> {
        let full = self
            .join(name)
            .map_err(|err| PathError::new("readlink", name, err))?;
        let target =
            std::fs::read_link(&full).map_err(|e| PathError::new("readlink", name, OsError(e)))?;
        Ok(target.to_string_lossy().into_owned())
    }

    /// Go: dirFS.Lstat, which follows no symbolic link.
    fn lstat(&self, name: &str) -> Result<FileInfo, Error> {
        let full = self
            .join(name)
            .map_err(|err| PathError::new("lstat", name, err))?;
        let md = std::fs::symlink_metadata(&full)
            .map_err(|e| PathError::new("lstat", name, OsError(e)))?;
        Ok(file_info(os_base(&full), &md))
    }
}

/// The last element of the OS path p, as Go's os package names the file it
/// stats: p without its trailing slashes and what comes before its last
/// slash, or "/" for the root.
#[cfg(not(target_family = "wasm"))]
fn os_base(p: &str) -> &str {
    let trimmed = p.trim_end_matches('/');
    if trimmed.is_empty() && !p.is_empty() {
        return "/";
    }
    trimmed.rfind('/').map_or(trimmed, |i| &trimmed[i + 1..])
}

/// The description of the file name, with metadata md.
#[cfg(not(target_family = "wasm"))]
fn file_info(name: &str, md: &std::fs::Metadata) -> FileInfo {
    FileInfo::new(name, md.len() as i64, mode_of(md))
}

/// The mode of a file with metadata md, as Go's os package gives it.
#[cfg(all(unix, not(target_family = "wasm")))]
fn mode_of(md: &std::fs::Metadata) -> FileMode {
    use std::os::unix::fs::MetadataExt;
    let raw = md.mode();
    let mut mode = FileMode(raw & 0o777);
    mode = mode
        | match raw & 0o170000 {
            0o060000 => FileMode::DEVICE,
            0o160000 if cfg!(target_os = "macos") => FileMode::DEVICE, // a whiteout
            0o020000 => FileMode::DEVICE | FileMode::CHAR_DEVICE,
            0o040000 => FileMode::DIR,
            0o010000 => FileMode::NAMED_PIPE,
            0o120000 => FileMode::SYMLINK,
            0o140000 => FileMode::SOCKET,
            _ => FileMode(0),
        };
    for (bit, m) in [
        (0o2000, FileMode::SETGID),
        (0o4000, FileMode::SETUID),
        (0o1000, FileMode::STICKY),
    ] {
        if raw & bit != 0 {
            mode = mode | m;
        }
    }
    mode
}

/// The mode of a file with metadata md, as Go's os package gives it on
/// Windows: read-only or not, a directory, or a symbolic link.
#[cfg(not(any(unix, target_family = "wasm")))]
fn mode_of(md: &std::fs::Metadata) -> FileMode {
    let mut mode = if md.permissions().readonly() {
        FileMode(0o444)
    } else {
        FileMode(0o666)
    };
    if md.is_dir() {
        mode = mode | FileMode::DIR | FileMode(0o111);
    }
    if md.file_type().is_symlink() {
        mode = mode | FileMode::SYMLINK;
    }
    mode
}

/// The type bits of a file of type t.
#[cfg(not(target_family = "wasm"))]
fn mode_of_type(t: &std::fs::FileType) -> FileMode {
    #[cfg(unix)]
    {
        use std::os::unix::fs::FileTypeExt;
        if t.is_block_device() {
            return FileMode::DEVICE;
        }
        if t.is_char_device() {
            return FileMode::DEVICE | FileMode::CHAR_DEVICE;
        }
        if t.is_fifo() {
            return FileMode::NAMED_PIPE;
        }
        if t.is_socket() {
            return FileMode::SOCKET;
        }
    }
    if t.is_dir() {
        FileMode::DIR
    } else if t.is_symlink() {
        FileMode::SYMLINK
    } else {
        FileMode(0)
    }
}

/// ENOTDIR, which is 20 on every unix.
#[cfg(not(target_family = "wasm"))]
fn not_a_directory() -> io::Error {
    if cfg!(unix) {
        io::Error::from_raw_os_error(20)
    } else {
        io::ErrorKind::NotADirectory.into()
    }
}

/// Creates the directory path, and any parents it needs, of permissions
/// perm before the umask. A path that is already a directory is no error.
/// Go: `os.MkdirAll`, whose errors it reports.
#[cfg(not(target_family = "wasm"))]
pub fn mkdir_all(path: &str, perm: FileMode) -> Result<(), Error> {
    // If path is already a directory, or a file, that's the answer.
    if let Ok(md) = std::fs::metadata(path) {
        if md.is_dir() {
            return Ok(());
        }
        return Err(PathError::new("mkdir", path, OsError(not_a_directory())).into());
    }

    // Make the parent: path up to the slash before its last element.
    let trimmed = path.trim_end_matches('/');
    let parent = &trimmed[..trimmed.rfind('/').unwrap_or(0)];
    if !parent.is_empty() {
        mkdir_all(parent, perm)?;
    }

    let mut b = std::fs::DirBuilder::new();
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut b, perm.0);
    if let Err(e) = b.create(path) {
        // A path such as "foo/." may name a directory that exists.
        if std::fs::symlink_metadata(path).is_ok_and(|md| md.is_dir()) {
            return Ok(());
        }
        return Err(PathError::new("mkdir", path, OsError(e)).into());
    }
    Ok(())
}

/// Writes data to the file path, creating it with permissions perm before
/// the umask, or truncating it. Go: `os.WriteFile`, whose errors it
/// reports.
#[cfg(not(target_family = "wasm"))]
pub fn write_file(path: &str, data: &[u8], perm: FileMode) -> Result<(), Error> {
    let mut opts = std::fs::OpenOptions::new();
    opts.write(true).create(true).truncate(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut opts, perm.0);
    #[cfg(not(unix))]
    let _ = perm;
    let mut f = opts
        .open(path)
        .map_err(|e| PathError::new("open", path, OsError(e)))?;
    f.write_all(data)
        .map_err(|e| PathError::new("write", path, OsError(e)))?;
    Ok(())
}

#[cfg(all(test, any(target_os = "macos", target_os = "linux")))]
mod tests {
    use std::path::PathBuf;

    use super::*;

    /// A new directory, removed when dropped.
    struct TempDir(PathBuf);

    impl TempDir {
        fn new(tag: &str) -> TempDir {
            let dir = std::env::temp_dir().join(format!("jenny-os-{tag}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(&dir).unwrap();
            TempDir(dir)
        }

        fn path(&self) -> &str {
            self.0.to_str().unwrap()
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn os_error_text() {
        let text = |e: io::Error| OsError(e).to_string();
        assert_eq!(
            text(io::Error::from_raw_os_error(2)),
            "no such file or directory"
        );
        assert_eq!(text(io::Error::from_raw_os_error(20)), "not a directory");
        assert_eq!(text(io::Error::from_raw_os_error(4000)), "errno 4000");
        assert_eq!(text(io::Error::other("no errno")), "no errno");

        let err: Error =
            PathError::new("open", "x", OsError(io::Error::from_raw_os_error(2))).into();
        assert!(err.is_not_exist() && !err.is_exist());
        let err: Error = OsError(io::Error::from_raw_os_error(17)).into();
        assert!(err.is_exist() && err.to_string() == "file exists");
    }

    /// The texts are those of Go's os.DirFS, os.MkdirAll and os.WriteFile.
    #[test]
    fn dir_fs_errors() {
        let tmp = TempDir::new("dirfs");
        let dir = tmp.path();
        std::fs::write(format!("{dir}/a.txt"), "a").unwrap();
        std::fs::create_dir(format!("{dir}/d")).unwrap();
        std::fs::write(format!("{dir}/d/b.txt"), "bb").unwrap();
        let fsys = dir_fs(dir);

        assert_eq!(fsys.read_file("d/b.txt").unwrap(), b"bb");
        let entries = fsys.read_dir(".").unwrap();
        let names: Vec<(&str, bool, FileMode)> = entries
            .iter()
            .map(|e| (e.name(), e.is_dir(), e.type_bits()))
            .collect();
        assert_eq!(
            names,
            [("a.txt", false, FileMode(0)), ("d", true, FileMode::DIR)]
        );
        let info = fsys.stat("d/b.txt").unwrap();
        assert_eq!(
            (info.name(), info.size(), info.mode().is_regular()),
            ("b.txt", 2, true)
        );
        let root = fsys.stat(".").unwrap();
        assert_eq!((root.name(), root.is_dir()), (".", true));

        for (err, want) in [
            (
                fsys.read_file("missing.txt").err(),
                "open missing.txt: no such file or directory",
            ),
            (fsys.read_file("d").err(), "read d: is a directory"),
            (
                fsys.read_file("../x").err(),
                "readfile ../x: invalid argument",
            ),
            (
                fsys.read_file("a\0b").err(),
                "readfile a\0b: invalid argument",
            ),
            (fsys.read_dir("a.txt").err(), "open a.txt: not a directory"),
            (
                fsys.read_dir("missing").err(),
                "open missing: no such file or directory",
            ),
            (
                fsys.read_dir("/abs").err(),
                "readdir /abs: invalid argument",
            ),
            (
                fsys.stat("missing").err(),
                "stat missing: no such file or directory",
            ),
            (fsys.stat("a.txt/x").err(), "stat a.txt/x: not a directory"),
            (fsys.stat("").err(), "stat : invalid argument"),
            (
                dir_fs("").read_file("a").err(),
                "readfile a: os: DirFS with empty root",
            ),
        ] {
            assert_eq!(err.map(|e| e.to_string()).as_deref(), Some(want));
        }
        assert!(fsys.read_file("missing.txt").unwrap_err().is_not_exist());

        for (err, want) in [
            (
                mkdir_all(&format!("{dir}/a.txt/sub"), FileMode::PERM).err(),
                format!("mkdir {dir}/a.txt: not a directory"),
            ),
            (
                mkdir_all(&format!("{dir}/a.txt"), FileMode::PERM).err(),
                format!("mkdir {dir}/a.txt: not a directory"),
            ),
            (
                write_file(&format!("{dir}/nodir/x"), b"x", FileMode(0o644)).err(),
                format!("open {dir}/nodir/x: no such file or directory"),
            ),
            (
                write_file(&format!("{dir}/d"), b"x", FileMode(0o644)).err(),
                format!("open {dir}/d: is a directory"),
            ),
        ] {
            assert_eq!(err.map(|e| e.to_string()), Some(want));
        }
        mkdir_all(&format!("{dir}/e/f/"), FileMode::PERM).unwrap();
        mkdir_all(&format!("{dir}/e/f"), FileMode::PERM).unwrap();
        write_file(&format!("{dir}/e/f/g"), b"g", FileMode(0o644)).unwrap();
        assert_eq!(fsys.read_file("e/f/g").unwrap(), b"g");
    }

    /// A DirFs reads a symbolic link as Go's os.DirFS does: its target, by
    /// read_link, and the link itself, by lstat, where stat follows it.
    /// The texts are Go's. So do a pointer to it and a subtree of it, by
    /// crate::iofs::sub.
    #[test]
    fn dir_fs_links() {
        let tmp = TempDir::new("links");
        let dir = tmp.path();
        std::fs::create_dir(format!("{dir}/d")).unwrap();
        std::fs::write(format!("{dir}/d/a.txt"), "a").unwrap();
        std::os::unix::fs::symlink("a.txt", format!("{dir}/d/l")).unwrap();
        let fsys = dir_fs(dir);

        assert_eq!(fsys.read_link("d/l").unwrap(), "a.txt");
        let link = fsys.lstat("d/l").unwrap();
        assert_eq!(
            (link.name(), link.mode().type_bits()),
            ("l", FileMode::SYMLINK)
        );
        assert!(fsys.stat("d/l").unwrap().mode().is_regular());
        assert!(fsys.lstat("d/a.txt").unwrap().mode().is_regular());
        for (err, want) in [
            (
                fsys.read_link("d/a.txt").err(),
                "readlink d/a.txt: invalid argument",
            ),
            (
                fsys.read_link("missing").err(),
                "readlink missing: no such file or directory",
            ),
            (
                fsys.read_link("../x").err(),
                "readlink ../x: invalid argument",
            ),
            (
                fsys.lstat("missing").map(|_| ()).err(),
                "lstat missing: no such file or directory",
            ),
        ] {
            let err = err.map(|e| e.to_string());
            assert_eq!(err.as_deref(), Some(want));
        }

        // So does a pointer to it, as a file system.
        fn read(f: impl Fs) -> (String, FileMode) {
            let target = f.read_link("d/l").unwrap_or_else(|e| e.to_string());
            let mode = f.lstat("d/l").map(|fi| fi.mode().type_bits());
            (target, mode.unwrap_or_default())
        }
        let want = ("a.txt".to_owned(), FileMode::SYMLINK);
        assert_eq!(read(&fsys), want);
        assert_eq!(read(Box::new(fsys.clone())), want);
        assert_eq!(read(std::rc::Rc::new(fsys.clone())), want);
        assert_eq!(read(std::sync::Arc::new(fsys.clone())), want);

        let sub = crate::iofs::sub(fsys, "d").unwrap();
        assert_eq!(sub.read_link("l").unwrap(), "a.txt");
        assert_eq!(
            sub.lstat("l").unwrap().mode().type_bits(),
            FileMode::SYMLINK
        );
        assert_eq!(
            sub.read_link("a.txt").unwrap_err().to_string(),
            "readlink a.txt: invalid argument"
        );
    }
}
