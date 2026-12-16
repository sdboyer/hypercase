// Ported from github.com/sdboyer/hypercase/walkthrough/sheets/cmd/calc/main.go (368a072).
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

//! Command calc prints a sheet's values.
//!
//! Usage:
//!
//! ```text
//! calc DIR
//! ```
//!
//! DIR is a sheet: a directory with one file per cell, named for the cell
//! (A1, B1, …), holding a number or a formula such as =B1*2. calc writes the
//! values to stdout as CSV, one row of the sheet per line, and a warning to
//! stderr for each cell whose value is a division by zero of its own. When
//! the sheet can't be evaluated, calc writes why to stderr and exits with
//! status 1.

use std::fmt;
use std::io::{self, Read, Write};
use std::os::fd::{AsFd, OwnedFd};

use jenny::Error;
use jenny::fs::{
    DirEntry, FileInfo, Fs, Invalid, NotExist, OsError, PathError, dir_fs, join, valid_path,
};

#[cfg(test)]
mod main_test;

fn main() {
    // Go takes its arguments as bytes; one that is not UTF-8 panics here,
    // as the paths of jenny's file systems are strings.
    let args: Vec<String> = std::env::args().skip(1).collect();
    std::process::exit(run(&args, &mut Stream::Stdout, &mut Stream::Stderr));
}

fn run(args: &[String], stdout: &mut dyn Write, stderr: &mut dyn Write) -> i32 {
    if args.len() != 1 {
        let _ = writeln!(stderr, "usage: calc DIR");
        return 2;
    }
    let dir = &args[0];
    match std::fs::metadata(dir) {
        Err(e) => {
            let _ = writeln!(stderr, "calc: {}", PathError::new("stat", dir, OsError(e)));
            return 1;
        }
        Ok(info) if !info.is_dir() => {
            let _ = writeln!(stderr, "calc: {dir} is not a directory");
            return 1;
        }
        Ok(_) => {}
    }
    let m = Mount { dir: dir.clone() };
    if let Err(err) = sheet::calc(&m, stdout, stderr) {
        let _ = writeln!(stderr, "calc: {err}");
        return 1;
    }
    0
}

/// The process's stdout or stderr, written as Go writes os.Stdout and
/// os.Stderr. Each write goes to the descriptor at once, through a
/// duplicate of it, with nothing held in a buffer. A formatted write
/// (`write!`) is formatted whole, then written in one call, as Go's
/// fmt.Fprintf makes one write. A write that fails because the pipe's
/// reader is gone ends the process by SIGPIPE, as Go's runtime ends a Go
/// program; Rust's runtime ignores SIGPIPE.
#[derive(Clone, Copy)]
enum Stream {
    Stdout,
    Stderr,
}

impl Stream {
    /// A duplicate of the stream's descriptor.
    fn dup(self) -> io::Result<OwnedFd> {
        match self {
            Stream::Stdout => io::stdout().as_fd().try_clone_to_owned(),
            Stream::Stderr => io::stderr().as_fd().try_clone_to_owned(),
        }
    }

    /// Runs `write` on a duplicate of the stream's descriptor, and ends the
    /// process by SIGPIPE where it fails for a broken pipe.
    fn write_with<T>(
        self,
        write: impl FnOnce(&mut std::fs::File) -> io::Result<T>,
    ) -> io::Result<T> {
        let res = self
            .dup()
            .and_then(|fd| write(&mut std::fs::File::from(fd)));
        if let Err(e) = &res
            && e.kind() == io::ErrorKind::BrokenPipe
        {
            // It returns, with an error, only for a signal whose default
            // action it doesn't know.
            let _ = signal_hook::low_level::emulate_default_handler(signal_hook::consts::SIGPIPE);
        }
        res
    }
}

impl Write for Stream {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.write_with(|f| f.write(buf))
    }

    fn write_all(&mut self, buf: &[u8]) -> io::Result<()> {
        self.write_with(|f| f.write_all(buf))
    }

    fn write_fmt(&mut self, args: fmt::Arguments<'_>) -> io::Result<()> {
        self.write_all(fmt::format(args).as_bytes())
    }

    /// There's nothing to flush: each write went to the descriptor.
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

/// Presents a directory of cells as the sheet/ the sheet package reads. An
/// error opening a cell names the cell's file by its path on disk. Go:
/// mount, which holds os.DirFS(dir) as well, to open the cells with; here
/// [`dir_fs_open`] stands for that.
struct Mount {
    dir: String,
}

impl Mount {
    /// Go: mount.Open, the one method of Go's file system. The sheet package
    /// reaches it through the methods of [`Fs`], each of which opens the
    /// file with it, as Go's fs.ReadFile, fs.ReadDir and fs.Stat do.
    fn open(&self, name: &str) -> Result<File, Error> {
        if name == "sheet" {
            return self.open_cell(".");
        }
        if let Some(rest) = name.strip_prefix("sheet/")
            && valid_path(name)
        {
            return self.open_cell(rest);
        }
        Err(PathError::new("open", name, NotExist).into())
    }

    /// Go: mount.open.
    fn open_cell(&self, name: &str) -> Result<File, Error> {
        dir_fs_open(&self.dir, name).map_err(|err| match err.downcast_ref::<PathError>() {
            Some(e) => {
                PathError::new(&e.op, &join(&[self.dir.as_str(), name]), e.err.clone()).into()
            }
            None => err,
        })
    }
}

/// A file [`dir_fs_open`] opened. Go: *os.File.
struct File {
    /// The path it was opened by. Go: File.Name.
    name: String,
    /// Its name in the directory it was opened in.
    cell: String,
    f: std::fs::File,
}

impl File {
    /// err, an error of a [`jenny::fs::DirFs`] about the file, with the
    /// path the file was opened by in place of its name in the directory.
    fn renamed(&self, err: Error) -> Error {
        match err.downcast_ref::<PathError>() {
            Some(e) => PathError::new(&e.op, &self.name, e.err.clone()).into(),
            None => err,
        }
    }
}

/// Opens name in the file system of the directory dir. Go: the Open method
/// of os.DirFS(dir), which jenny's [`jenny::fs::DirFs`] does not have, with
/// the join of its path on unix, where filepathlite.Localize rejects only an
/// invalid path and a NUL byte.
fn dir_fs_open(dir: &str, name: &str) -> Result<File, Error> {
    let fullname = if dir.is_empty() {
        Err(Error::new("os: DirFS with empty root"))
    } else if !valid_path(name) || name.contains('\0') {
        Err(Invalid.into())
    } else if dir.ends_with('/') {
        Ok(format!("{dir}{name}"))
    } else {
        Ok(format!("{dir}/{name}"))
    };
    let fullname = fullname.map_err(|err| Error::from(PathError::new("open", name, err)))?;
    // Go: dirFS.Open undoes the mix of separators in the error's path, by
    // putting name back; the mount replaces that path again.
    match std::fs::File::open(&fullname) {
        Ok(f) => Ok(File {
            name: fullname,
            cell: name.to_owned(),
            f,
        }),
        Err(e) => Err(PathError::new("open", name, OsError(e)).into()),
    }
}

impl Fs for Mount {
    /// Go: fs.ReadFile of the mount, which opens the file with Open and
    /// reads it to its end.
    fn read_file(&self, name: &str) -> Result<Vec<u8>, Error> {
        let mut f = self.open(name)?;
        let mut data = Vec::new();
        f.f.read_to_end(&mut data)
            .map_err(|e| PathError::new("read", &f.name, OsError(e)))?;
        Ok(data)
    }

    /// Go: fs.ReadDir of the mount, which opens the directory with Open and
    /// reads its entries, sorted by name. A [`std::fs::File`] can't read a
    /// directory's entries, so a [`jenny::fs::DirFs`] reads them by the
    /// path it was opened by. On a file that is not a directory, that fails
    /// with the operation "open", where Go's names the call that fails
    /// (fdopendir on darwin); the sheet package reads only directories,
    /// after a stat.
    fn read_dir(&self, name: &str) -> Result<Vec<DirEntry>, Error> {
        let f = self.open(name)?;
        dir_fs(&self.dir)
            .read_dir(&f.cell)
            .map_err(|err| f.renamed(err))
    }

    /// Go: fs.Stat of the mount, which opens the file with Open and stats
    /// it.
    fn stat(&self, name: &str) -> Result<FileInfo, Error> {
        let f = self.open(name)?;
        dir_fs(&self.dir)
            .stat(&f.cell)
            .map_err(|err| f.renamed(err))
    }
}
