// Ported from github.com/sdboyer/hypercase/internal/gitfs/gitfs.go (95db1046).
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

use std::cell::RefCell;
use std::collections::{BTreeMap, HashMap};
use std::error::Error as StdError;
use std::fmt;
use std::io::{BufRead, BufReader, ErrorKind, Read, Write};
use std::process::{Child, ChildStdin, ChildStdout, Stdio};
use std::rc::Rc;
use std::sync::LazyLock;
use std::thread::JoinHandle;

use jenny::fs::{
    DirEntry, FileInfo, FileMode, Fs, Invalid, NotExist, OsError, PathError, valid_path,
};
use jenny::quote::quote_bytes;

use crate::internal::{bytepath, dirs, exec, osfs, utf8};

#[cfg(test)]
mod gitfs_test;

// Paths and names that git records are bytes, which need not be UTF-8, and
// Go keeps them in strings, which carry such bytes. A tree keeps them as
// bytes, so that a name that isn't UTF-8 is never read as another file's;
// it is out of reach of [`Fs`]'s `&str` paths, as fs.ValidPath puts it out
// of reach of Go's. Where one must become text, it does so with U+FFFD:
// in error messages, and in the names of [`FileInfo`] and [`DirEntry`],
// which [`jenny::fs`] holds as `String`s.

/// A git repository, as seen from a directory in its working tree.
///
/// Go's Repo is a pointer that each tree holds; a Repo here is a handle,
/// whose clones and trees share one repository. Go's Repo holds a mutex
/// over its git cat-file and the blobs it has read; a Repo here is for one
/// thread, and keeps that state in a RefCell, so a [`Tree`] reads through a
/// shared borrow.
#[derive(Clone)]
pub struct Repo(Rc<RepoInner>);

struct RepoInner {
    dir: String,
    /// git's environment, or `None` for this process's.
    env: Option<Vec<String>>,
    prefix: Vec<u8>,
    cat: RefCell<CatState>,
}

/// The state Go's Repo keeps under its mutex.
#[derive(Default)]
struct CatState {
    cat: Option<Cat>,
    /// cat's stderr, read once it exits.
    cat_stderr: Vec<u8>,
    /// The failure that stopped cat, which every later read gives.
    cat_err: Option<jenny::Error>,
    blobs: HashMap<Vec<u8>, Rc<[u8]>>,
}

/// A running `git cat-file --batch`. Go: Repo's cat, in, outPipe and out,
/// with the goroutine os/exec runs to copy cat's stderr to catStderr.
struct Cat {
    child: Child,
    input: ChildStdin,
    out: BufReader<ChildStdout>,
    stderr: JoinHandle<Vec<u8>>,
}

impl Repo {
    /// Opens the repository whose working tree holds `dir`. Each git
    /// command runs in `dir` with `env` as its environment, or with this
    /// process's environment when `env` is `None`. Go: Open, whose nil
    /// env is `None`, and whose empty one is an empty environment.
    pub fn open(dir: &str, env: Option<&[String]>) -> Result<Repo, jenny::Error> {
        let mut r = RepoInner {
            dir: dir.to_owned(),
            env: env.map(<[String]>::to_vec),
            prefix: Vec::new(),
            cat: RefCell::default(),
        };
        let out = r.git(&["rev-parse", "--show-prefix"])?;
        let prefix = out.strip_suffix(b"\n").unwrap_or(&out);
        let prefix = prefix.strip_suffix(b"/").unwrap_or(prefix);
        r.prefix = if prefix.is_empty() {
            b".".to_vec()
        } else {
            prefix.to_vec()
        };
        Ok(Repo(Rc::new(r)))
    }

    /// The directory the repository was opened in, as a slash path relative
    /// to the top of the working tree: `.` for the top. It is bytes, as git
    /// gives them, since a directory's name need not be UTF-8.
    pub fn prefix(&self) -> &[u8] {
        &self.0.prefix
    }

    /// The top of the working tree, as `git rev-parse --show-toplevel`
    /// gives it, so a caller that reads the working tree itself reads it
    /// from the top, as [`Repo::tree`] gives a revision. A top that isn't
    /// UTF-8 is an error, where Go returns it: the paths hypercase reads
    /// files at are `&str`s, which can't name it.
    pub fn top(&self) -> Result<String, jenny::Error> {
        let out = self.0.git(&["rev-parse", "--show-toplevel"])?;
        let top = out.strip_suffix(b"\n").unwrap_or(&out);
        String::from_utf8(top.to_vec()).map_err(|_| {
            jenny::Error::new(format!(
                "git rev-parse gives the top of the working tree as {}, which isn't UTF-8",
                quote_bytes(top)
            ))
        })
    }

    /// The commit a revision names, such as `main` or `HEAD~2`. A revision
    /// git can't resolve names no commit: `git rev-parse` exits 1, writing
    /// nothing on stderr. One that git fails on otherwise is an error that
    /// holds rev-parse's stderr.
    ///
    /// `rev-parse --verify` prints the commit's object name in hex, which
    /// is UTF-8; a git that printed other bytes would have them replaced
    /// with U+FFFD here, where Go keeps them.
    pub fn resolve(&self, rev: &str) -> Result<String, jenny::Error> {
        let commit = format!("{rev}^{{commit}}");
        let (out, stderr, err) = self.0.run(&[
            "rev-parse",
            "--verify",
            "--quiet",
            "--end-of-options",
            &commit,
        ]);
        match err {
            Some(_) if !stderr.is_empty() => Err(jenny::Error::new(format!(
                "git rev-parse: {}",
                utf8::to_string(&stderr)
            ))),
            Some(_) => Err(jenny::Error::new(format!(
                "{rev} names no commit in this repository"
            ))),
            None => Ok(String::from_utf8_lossy(trim_space(&out)).into_owned()),
        }
    }

    /// A commit's subject: the first paragraph of its message, its lines
    /// joined by spaces, as `git log`'s `%s` gives it, or `""` for a commit
    /// with no message. Each byte of it that isn't UTF-8 is U+FFFD, where
    /// Go keeps the bytes.
    pub fn subject(&self, commit: &str) -> Result<String, jenny::Error> {
        let out = self.0.git(&[
            "log",
            "-1",
            "--no-show-signature",
            "--format=%s",
            "--end-of-options",
            commit,
        ])?;
        Ok(utf8::to_string(out.strip_suffix(b"\n").unwrap_or(&out)))
    }

    /// A commit's tree as a read-only file system, whose root is the top of
    /// the working tree. Its files are read from the object store when they
    /// are first read. A symbolic link is a file of mode
    /// [`FileMode::SYMLINK`], which reading and [`Tree::open`] refuse, and
    /// whose target [`Fs::read_link`] gives. A submodule is a file of mode
    /// [`MODE_SUBMODULE`], which reading and [`Tree::open`] refuse, since
    /// its files are in another repository. Go: Tree, returning an `fs.FS`.
    pub fn tree(&self, commit: &str) -> Result<Tree, jenny::Error> {
        let out = self
            .0
            .git(&["ls-tree", "-r", "-z", "--full-tree", commit])?;
        let mut files = BTreeMap::new();
        for rec in out.strip_suffix(&[0]).unwrap_or(&out).split(|&b| b == 0) {
            if rec.is_empty() {
                continue;
            }
            let (meta, name, ok) = match rec.iter().position(|&b| b == b'\t') {
                Some(i) => (&rec[..i], &rec[i + 1..], true),
                None => (rec, &b""[..], false),
            };
            let fields = fields(meta);
            if !ok || fields.len() != 3 {
                return Err(jenny::Error::new(format!(
                    "git ls-tree gave a line it doesn't document: {}",
                    quote_bytes(rec)
                )));
            }
            let (mode, hash) = (fields[0], fields[2]);
            let m = match mode {
                b"100644" => FileMode(0o444),
                b"100755" => FileMode(0o555),
                b"120000" => FileMode::SYMLINK | FileMode(0o777),
                b"160000" => MODE_SUBMODULE,
                _ => {
                    return Err(jenny::Error::new(format!(
                        "git ls-tree gave {} the mode {}, which it doesn't document",
                        utf8::to_string(name),
                        utf8::to_string(mode)
                    )));
                }
            };
            files.insert(
                name.to_vec(),
                Entry {
                    mode: m,
                    hash: hash.to_vec(),
                },
            );
        }
        let dirs = dirs::index_bytes(files.keys().cloned());
        Ok(Tree {
            repo: self.clone(),
            files,
            dirs,
        })
    }

    /// Stops the repository's `git cat-file`, if one runs.
    pub fn close(&self) -> Result<(), jenny::Error> {
        let mut st = self.0.cat.borrow_mut();
        if st.cat.is_none() {
            return Ok(());
        }
        st.stop_cat()
    }

    /// An object's bytes. Go: blob, whose callers don't modify the bytes
    /// they share.
    fn blob(&self, hash: &[u8]) -> Result<Rc<[u8]>, jenny::Error> {
        let r = &*self.0;
        let mut st = r.cat.borrow_mut();
        if let Some(data) = st.blobs.get(hash) {
            return Ok(data.clone());
        }
        if let Some(err) = &st.cat_err {
            return Err(err.clone());
        }
        if st.cat.is_none() {
            let cmd = r.command(&["cat-file", "--batch"]);
            st.cat_stderr.clear();
            let mut child = cmd
                .start(Stdio::piped(), Stdio::piped(), Stdio::piped())
                .map_err(|err| jenny::Error::wrap(format!("git cat-file: {err}"), err))?;
            let input = child.stdin.take().expect("cat-file's stdin, piped");
            let out = child.stdout.take().expect("cat-file's stdout, piped");
            let mut stderr = child.stderr.take().expect("cat-file's stderr, piped");
            let stderr = std::thread::spawn(move || {
                // Go's copy to catStderr ends at an error with what it read.
                let mut buf = Vec::new();
                let _ = stderr.read_to_end(&mut buf);
                buf
            });
            st.cat = Some(Cat {
                child,
                input,
                out: BufReader::new(out),
                stderr,
            });
        }
        let cat = st.cat.as_mut().expect("cat-file, started above");
        let mut line = hash.to_vec();
        line.push(b'\n');
        if let Err(e) = cat.input.write_all(&line) {
            // Go: the error of writing to the *os.File of StdinPipe, which
            // os.Pipe names "|1".
            let err = PathError::new("write", "|1", OsError(e)).into();
            return Err(st.cat_failed(err));
        }
        let mut head = Vec::new();
        if let Err(err) = read_string(&mut cat.out, &mut head) {
            return Err(st.cat_failed(err));
        }
        let fields = fields(&head);
        if fields.len() == 2 && fields[0] == hash && fields[1] == b"missing" {
            return Err(jenny::Error::new(format!(
                "git cat-file finds no object {} in the repository",
                utf8::to_string(hash)
            )));
        }
        let mut size: i64 = -1;
        if fields.len() == 3 && fields[0] == hash {
            // Go's strconv.Atoi fails on bytes that aren't UTF-8, as they
            // are no digits, and reads a sign and decimal digits as this
            // parse does.
            if let Ok(s) = std::str::from_utf8(fields[2])
                && let Ok(n) = s.parse::<i64>()
            {
                size = n;
            }
        }
        if size < 0 {
            // The header doesn't say how much content follows it, so no later
            // read can find its own header: each gives this error, with what
            // cat-file wrote on stderr, if anything. Stopping cat-file before it
            // has written what follows may fail it with a broken pipe, so its
            // exit status is left out.
            let _ = st.stop_cat();
            let mut err = jenny::Error::new(format!(
                "git cat-file gave {} for the blob {}",
                quote_bytes(trim_space(&head)),
                utf8::to_string(hash)
            ));
            let msg = trim_space(&st.cat_stderr);
            if !msg.is_empty() {
                err = jenny::Error::wrap(format!("{err}: {}", utf8::to_string(msg)), err);
            }
            st.cat_err = Some(err.clone());
            return Err(err);
        }
        if fields[1] != b"blob" {
            // Another kind of object, whose content is read past, so that the
            // next read finds its own header.
            //
            // Candidate Go bug, ported as is: Go reads past int64(size)+1
            // bytes, which wraps to a negative count for the largest size,
            // and io.CopyN of a negative count reads nothing and returns no
            // error. So a header that claims that size for another kind of
            // object reads past none of what follows it.
            let n = size.wrapping_add(1);
            if n > 0
                && let Err(err) = copy_n_discard(&mut cat.out, n as u64)
            {
                return Err(st.cat_failed(err));
            }
            return Err(jenny::Error::new(format!(
                "git cat-file gives a {}, not a blob, for {}",
                utf8::to_string(fields[1]),
                utf8::to_string(hash)
            )));
        }
        // Go's int is 64 bits, as size is. A size whose content can't be
        // held fails Go's make, and fails this allocation; the largest wraps
        // in Go's size+1, which make refuses, and overflows this capacity.
        let size = size as usize;
        let mut data = vec![0; size + 1]; // the content, then a newline
        if let Err(err) = read_full(&mut cat.out, &mut data) {
            return Err(st.cat_failed(err));
        }
        data.truncate(size);
        let data: Rc<[u8]> = data.into();
        st.blobs.insert(hash.to_vec(), data.clone());
        Ok(data)
    }
}

impl RepoInner {
    /// A git command that runs in the repository's directory, with its
    /// environment.
    fn command(&self, args: &[&str]) -> exec::Command {
        let mut cmd = exec::command("git", args);
        cmd.dir = self.dir.clone();
        cmd.env = self.env.clone();
        cmd
    }

    /// Runs a git command in the repository's directory, and returns its
    /// stdout. Go: git.
    fn git(&self, args: &[&str]) -> Result<Vec<u8>, jenny::Error> {
        let (out, stderr, err) = self.run(args);
        if let Some(err) = err {
            if !stderr.is_empty() {
                return Err(jenny::Error::new(format!(
                    "git {}: {}",
                    args[0],
                    utf8::to_string(&stderr)
                )));
            }
            return Err(jenny::Error::wrap(format!("git {}: {err}", args[0]), err));
        }
        Ok(out)
    }

    /// Runs a git command in the repository's directory, and returns its
    /// stdout, and its stderr less the space at either end, with the error
    /// of starting it or of its exit. Go: run.
    fn run(&self, args: &[&str]) -> (Vec<u8>, Vec<u8>, Option<jenny::Error>) {
        let (out, errb, err) = self.command(args).output_and_stderr();
        (out, trim_space(&errb).to_vec(), err)
    }
}

impl CatState {
    /// Stops the repository's git cat-file, and returns its failure,
    /// holding what it wrote on stderr. It closes the pipe cat-file writes
    /// to before it waits, so a cat-file blocked writing what no read will
    /// take gets a broken pipe, and exits. Go: stopCat.
    fn stop_cat(&mut self) -> Result<(), jenny::Error> {
        let Cat {
            mut child,
            input,
            out,
            stderr,
        } = self.cat.take().expect("a running cat-file");
        drop(input);
        drop(out);
        let status = child.wait();
        // Go's Wait waits for the copy of stderr, which ends when every
        // process that holds the pipe has closed it.
        self.cat_stderr = stderr.join().unwrap_or_default();
        let err = match status {
            Ok(status) => exec::exit_error(status),
            Err(e) => Some(OsError(e).into()),
        };
        if let Some(err) = err {
            let msg = trim_space(&self.cat_stderr);
            if !msg.is_empty() {
                return Err(jenny::Error::new(format!(
                    "git cat-file: {}",
                    utf8::to_string(msg)
                )));
            }
            return Err(jenny::Error::wrap(format!("git cat-file: {err}"), err));
        }
        Ok(())
    }

    /// Records that reading from git cat-file failed with err, and returns
    /// the error every later read gives: cat-file's own failure, with its
    /// stderr, when it exited with one. Go: catFailed.
    fn cat_failed(&mut self, err: jenny::Error) -> jenny::Error {
        let err = match self.stop_cat() {
            Err(stop) => stop,
            Ok(()) => jenny::Error::wrap(format!("git cat-file: {err}"), err),
        };
        self.cat_err = Some(err.clone());
        err
    }
}

/// The error of reading cat-file's stdout. Go: the error of reading the
/// *os.File of StdoutPipe, which os.Pipe names "|0".
fn read_error(e: std::io::Error) -> jenny::Error {
    PathError::new("read", "|0", OsError(e)).into()
}

/// The end of a stream, where a read finds none of what it reads. Go:
/// io.EOF.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Eof;

impl fmt::Display for Eof {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("EOF")
    }
}

impl StdError for Eof {}

impl From<Eof> for jenny::Error {
    fn from(e: Eof) -> jenny::Error {
        jenny::Error::typed(e)
    }
}

/// The end of a stream partway through what a read reads. Go:
/// io.ErrUnexpectedEOF.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct UnexpectedEof;

impl fmt::Display for UnexpectedEof {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("unexpected EOF")
    }
}

impl StdError for UnexpectedEof {}

impl From<UnexpectedEof> for jenny::Error {
    fn from(e: UnexpectedEof) -> jenny::Error {
        jenny::Error::typed(e)
    }
}

/// Reads until the first newline, into buf, which ends with it. Go:
/// bufio.Reader.ReadString('\n'), whose error at the end of the stream
/// before a newline is io.EOF.
fn read_string(r: &mut impl BufRead, buf: &mut Vec<u8>) -> Result<(), jenny::Error> {
    match r.read_until(b'\n', buf) {
        Ok(_) if buf.last() == Some(&b'\n') => Ok(()),
        Ok(_) => Err(Eof.into()),
        Err(e) => Err(read_error(e)),
    }
}

/// Reads exactly `buf.len()` bytes. Go: io.ReadFull, whose error is io.EOF
/// if no bytes were read, and io.ErrUnexpectedEOF if some were.
fn read_full(r: &mut impl Read, buf: &mut [u8]) -> Result<(), jenny::Error> {
    let mut n = 0;
    while n < buf.len() {
        match r.read(&mut buf[n..]) {
            Ok(0) if n == 0 => return Err(Eof.into()),
            Ok(0) => return Err(UnexpectedEof.into()),
            Ok(m) => n += m,
            Err(e) if e.kind() == ErrorKind::Interrupted => {}
            Err(e) => return Err(read_error(e)),
        }
    }
    Ok(())
}

/// Reads past `n` bytes. Go: io.CopyN to io.Discard, whose error is io.EOF
/// if fewer are read.
fn copy_n_discard(r: &mut impl Read, n: u64) -> Result<(), jenny::Error> {
    match std::io::copy(&mut r.take(n), &mut std::io::sink()) {
        Ok(written) if written == n => Ok(()),
        Ok(_) => Err(Eof.into()),
        Err(e) => Err(read_error(e)),
    }
}

/// `s` less the white space at either end, as Unicode defines it; a byte
/// that isn't UTF-8 is none. Go: strings.TrimSpace, over bytes.
pub(crate) fn trim_space(mut s: &[u8]) -> &[u8] {
    while !s.is_empty() {
        let (r, n) = utf8::first_char(s);
        if !r.is_whitespace() {
            break;
        }
        s = &s[n..];
    }
    while !s.is_empty() {
        let (r, n) = utf8::last_char(s);
        if !r.is_whitespace() {
            break;
        }
        s = &s[..s.len() - n];
    }
    s
}

/// `s` split around each run of white space, as Unicode defines it; a byte
/// that isn't UTF-8 is none. Go: strings.Fields, over bytes.
fn fields(s: &[u8]) -> Vec<&[u8]> {
    let mut out = Vec::new();
    let mut start = None;
    let mut i = 0;
    while i < s.len() {
        let (r, n) = utf8::first_char(&s[i..]);
        if r.is_whitespace() {
            if let Some(st) = start.take() {
                out.push(&s[st..i]);
            }
        } else if start.is_none() {
            start = Some(i);
        }
        i += n;
    }
    if let Some(st) = start {
        out.push(&s[st..]);
    }
    out
}

/// The text of a path or name that git recorded, for an error message or a
/// name [`jenny::fs`] holds as a `String`.
fn text(b: &[u8]) -> String {
    String::from_utf8_lossy(b).into_owned()
}

/// The mode of a submodule in a commit's tree, as [`Repo::tree`] gives it:
/// the tree records only the submodule's commit, which is another
/// repository's, so it is neither a file nor a directory of the tree. Go:
/// ModeSubmodule.
pub const MODE_SUBMODULE: FileMode = FileMode::IRREGULAR;

/// A commit's tree, as [`Repo::tree`] gives it. Go: the unexported tree,
/// which [`Repo::tree`] returns as an `fs.FS`.
pub struct Tree {
    repo: Repo,
    files: BTreeMap<Vec<u8>, Entry>,
    /// Each directory's entries, sorted.
    dirs: BTreeMap<Vec<u8>, Vec<Vec<u8>>>,
}

#[derive(Clone)]
struct Entry {
    mode: FileMode,
    hash: Vec<u8>,
}

static ERR_SYMLINK: LazyLock<jenny::Error> =
    LazyLock::new(|| jenny::Error::new("is a symbolic link, which hypercase doesn't follow"));

static ERR_SUBMODULE: LazyLock<jenny::Error> =
    LazyLock::new(|| jenny::Error::new("is a submodule, whose files are in another repository"));

/// The description of a directory. Go: info, of a directory.
fn dir_info(name: String) -> FileInfo {
    FileInfo::new(name, 0, FileMode::DIR | FileMode(0o555))
}

impl Tree {
    /// Opens a file or a directory. Go: tree.Open. A file's content is read
    /// when it is opened; a directory's entries are listed, and their
    /// content is not read.
    pub fn open(&self, name: &str) -> Result<File, jenny::Error> {
        if !valid_path(name) {
            return Err(PathError::new("open", name, jenny::Error::from(Invalid)).into());
        }
        if let Some(e) = self.files.get(name.as_bytes()) {
            let data = self.read("open", name, e)?;
            return Ok(File::Regular(RegularFile {
                info: FileInfo::new(jenny::fs::base(name), data.len() as i64, e.mode),
                data,
                off: 0,
            }));
        }
        if self.dirs.contains_key(name.as_bytes()) {
            let entries = self.read_dir_entries(name)?;
            return Ok(File::Dir(Dir {
                info: dir_info(jenny::fs::base(name).to_owned()),
                entries,
                off: 0,
            }));
        }
        Err(PathError::new("open", name, jenny::Error::from(NotExist)).into())
    }

    fn read(&self, op: &str, name: &str, e: &Entry) -> Result<Rc<[u8]>, jenny::Error> {
        if e.mode.0 & FileMode::SYMLINK.0 != 0 {
            return Err(PathError::new(op, name, ERR_SYMLINK.clone()).into());
        }
        if e.mode.type_bits() == MODE_SUBMODULE {
            return Err(PathError::new(op, name, ERR_SUBMODULE.clone()).into());
        }
        self.repo
            .blob(&e.hash)
            .map_err(|err| PathError::new(op, name, err).into())
    }

    /// Describes a file. A regular file's size is its blob's, read from the
    /// object store; a symbolic link's is that of its target's name; and a
    /// submodule's is 0, since the tree has none of its files. Go:
    /// fileInfo.
    fn file_info(&self, name: &[u8], e: &Entry) -> Result<FileInfo, jenny::Error> {
        file_info(&self.repo, name, e)
    }

    /// The entries of a directory, sorted, whose files' blobs are read only
    /// when an entry's [`TreeDirEntry::info`] asks. Go: tree.ReadDir; the
    /// [`Fs::read_dir`] of a tree reads them all.
    pub fn read_dir_entries(&self, name: &str) -> Result<Vec<TreeDirEntry>, jenny::Error> {
        if !valid_path(name) {
            return Err(PathError::new("readdir", name, jenny::Error::from(Invalid)).into());
        }
        let Some(kids) = self.dirs.get(name.as_bytes()) else {
            return Err(PathError::new("readdir", name, jenny::Error::from(NotExist)).into());
        };
        let mut entries = Vec::with_capacity(kids.len());
        for k in kids {
            let full = bytepath::join(&[name.as_bytes(), k]);
            if let Some(e) = self.files.get(&full) {
                entries.push(TreeDirEntry(EntryKind::File {
                    repo: self.repo.clone(),
                    path: full,
                    e: e.clone(),
                }));
            } else {
                entries.push(TreeDirEntry(EntryKind::Dir { name: k.clone() }));
            }
        }
        Ok(entries)
    }
}

/// Go: tree.fileInfo, which reads the blob through the tree's repository.
fn file_info(repo: &Repo, name: &[u8], e: &Entry) -> Result<FileInfo, jenny::Error> {
    if e.mode.type_bits() == MODE_SUBMODULE {
        return Ok(FileInfo::new(text(bytepath::base(name)), 0, e.mode));
    }
    let data = repo
        .blob(&e.hash)
        .map_err(|err| jenny::Error::from(PathError::new("stat", &text(name), err)))?;
    Ok(FileInfo::new(
        text(bytepath::base(name)),
        data.len() as i64,
        e.mode,
    ))
}

impl Fs for Tree {
    fn read_file(&self, name: &str) -> Result<Vec<u8>, jenny::Error> {
        if !valid_path(name) {
            return Err(PathError::new("readfile", name, jenny::Error::from(Invalid)).into());
        }
        let Some(e) = self.files.get(name.as_bytes()) else {
            return Err(PathError::new("readfile", name, jenny::Error::from(NotExist)).into());
        };
        Ok(self.read("readfile", name, e)?.to_vec())
    }

    /// Go: tree.ReadDir, whose entry for a file reads the blob's size only
    /// when its Info is asked for, and fails only then. A
    /// [`DirEntry`] holds its [`FileInfo`], and can't fail, so this reads
    /// every file's blob as it lists the directory, and fails with the
    /// first error Go's Info would give, where Go's ReadDir succeeds. A
    /// name that isn't UTF-8 is listed with U+FFFD in place of its bytes.
    fn read_dir(&self, name: &str) -> Result<Vec<DirEntry>, jenny::Error> {
        self.read_dir_entries(name)?
            .iter()
            .map(|e| e.info().map(DirEntry::from))
            .collect()
    }

    fn stat(&self, name: &str) -> Result<FileInfo, jenny::Error> {
        if !valid_path(name) {
            return Err(PathError::new("stat", name, jenny::Error::from(Invalid)).into());
        }
        if let Some(e) = self.files.get(name.as_bytes()) {
            return self.file_info(name.as_bytes(), e);
        }
        if self.dirs.contains_key(name.as_bytes()) {
            return Ok(dir_info(jenny::fs::base(name).to_owned()));
        }
        Err(PathError::new("stat", name, jenny::Error::from(NotExist)).into())
    }

    /// The target of the symbolic link `name`, its blob, with U+FFFD in
    /// place of bytes that aren't UTF-8; what is no link is refused with
    /// [`Invalid`]. Its [`Fs::lstat`] is its stat, which follows no link.
    /// Go: tree.ReadLink.
    fn read_link(&self, name: &str) -> Result<String, jenny::Error> {
        if !valid_path(name) {
            return Err(PathError::new("readlink", name, jenny::Error::from(Invalid)).into());
        }
        let e = match self.files.get(name.as_bytes()) {
            None if !self.dirs.contains_key(name.as_bytes()) => {
                return Err(PathError::new("readlink", name, jenny::Error::from(NotExist)).into());
            }
            Some(e) if e.mode.0 & FileMode::SYMLINK.0 != 0 => e,
            _ => {
                return Err(PathError::new("readlink", name, jenny::Error::from(Invalid)).into());
            }
        };
        let data = self
            .repo
            .blob(&e.hash)
            .map_err(|err| jenny::Error::from(PathError::new("readlink", name, err)))?;
        Ok(text(&data))
    }

    /// A tree is no OS directory: Go's tree doesn't implement OSRootFS.
    fn os_root(&self) -> Option<&str> {
        None
    }
}

/// An entry of a tree's directory, as [`Tree::read_dir_entries`] lists it.
/// Go: the fs.DirEntry values of tree.ReadDir: a dirEntry for a file, whose
/// Info reads the blob's size only when asked, and fs.FileInfoToDirEntry's
/// for a directory.
#[derive(Clone)]
pub struct TreeDirEntry(EntryKind);

#[derive(Clone)]
enum EntryKind {
    /// Go: dirEntry.
    File { repo: Repo, path: Vec<u8>, e: Entry },
    /// Go: fs.FileInfoToDirEntry of a directory's info.
    Dir { name: Vec<u8> },
}

impl TreeDirEntry {
    /// The name of the file or directory, as bytes, since a name git
    /// records need not be UTF-8. Go: DirEntry.Name.
    pub fn name(&self) -> &[u8] {
        match &self.0 {
            EntryKind::File { path, .. } => bytepath::base(path),
            EntryKind::Dir { name } => name,
        }
    }

    /// Go: DirEntry.IsDir.
    pub fn is_dir(&self) -> bool {
        matches!(self.0, EntryKind::Dir { .. })
    }

    /// The type bits of the entry. Go: DirEntry.Type.
    pub fn r#type(&self) -> FileMode {
        match &self.0 {
            EntryKind::File { e, .. } => e.mode.type_bits(),
            EntryKind::Dir { .. } => FileMode::DIR,
        }
    }

    /// The description of the file or directory, whose name is the entry's
    /// with U+FFFD in place of bytes that aren't UTF-8. A file's reads its
    /// blob. Go: DirEntry.Info.
    pub fn info(&self) -> Result<FileInfo, jenny::Error> {
        match &self.0 {
            EntryKind::File { repo, path, e } => file_info(repo, path, e),
            EntryKind::Dir { name } => Ok(dir_info(text(name))),
        }
    }
}

/// A file or directory that [`Tree::open`] opened. Go: the fs.File it
/// returns, a *file or a *dir.
pub enum File {
    Regular(RegularFile),
    Dir(Dir),
}

impl File {
    /// Go: File.Stat.
    pub fn stat(&self) -> Result<FileInfo, jenny::Error> {
        match self {
            File::Regular(f) => f.stat(),
            File::Dir(d) => d.stat(),
        }
    }

    /// Go: File.Read.
    pub fn read(&mut self, p: &mut [u8]) -> Result<usize, jenny::Error> {
        match self {
            File::Regular(f) => f.read(p),
            File::Dir(d) => d.read(p),
        }
    }

    /// Go: File.Close.
    pub fn close(&self) -> Result<(), jenny::Error> {
        match self {
            File::Regular(f) => f.close(),
            File::Dir(d) => d.close(),
        }
    }
}

/// An open file, whose content was read when it was opened. Go: file,
/// whose reader is a bytes.Reader.
pub struct RegularFile {
    info: FileInfo,
    data: Rc<[u8]>,
    off: usize,
}

impl RegularFile {
    pub fn stat(&self) -> Result<FileInfo, jenny::Error> {
        Ok(self.info.clone())
    }

    /// Go: bytes.Reader.Read, which gives io.EOF at the end.
    pub fn read(&mut self, p: &mut [u8]) -> Result<usize, jenny::Error> {
        if self.off >= self.data.len() {
            return Err(Eof.into());
        }
        let n = p.len().min(self.data.len() - self.off);
        p[..n].copy_from_slice(&self.data[self.off..self.off + n]);
        self.off += n;
        Ok(n)
    }

    pub fn close(&self) -> Result<(), jenny::Error> {
        Ok(())
    }
}

/// An open directory. Go: dir.
pub struct Dir {
    info: FileInfo,
    entries: Vec<TreeDirEntry>,
    off: usize,
}

impl Dir {
    pub fn stat(&self) -> Result<FileInfo, jenny::Error> {
        Ok(self.info.clone())
    }

    pub fn read(&mut self, _p: &mut [u8]) -> Result<usize, jenny::Error> {
        Err(PathError::new(
            "read",
            self.info.name(),
            jenny::Error::new("is a directory"),
        )
        .into())
    }

    pub fn close(&self) -> Result<(), jenny::Error> {
        Ok(())
    }

    /// The next `n` entries, or all the rest when `n` is not positive. Go:
    /// dir.ReadDir, an fs.ReadDirFile's, whose error after the last entry,
    /// when `n` is positive, is io.EOF.
    pub fn read_dir(&mut self, n: isize) -> Result<Vec<TreeDirEntry>, jenny::Error> {
        let rest = &self.entries[self.off..];
        if n <= 0 {
            self.off = self.entries.len();
            return Ok(rest.to_vec());
        }
        if rest.is_empty() {
            return Err(Eof.into());
        }
        let n = (n as usize).min(rest.len());
        self.off += n;
        Ok(rest[..n].to_vec())
    }
}

/// The working tree whose top is `top`, as a read-only file system, read as
/// a revision's [`Tree`] is: a symbolic link is a file of mode
/// [`FileMode::SYMLINK`], which reading and [`WorkTree::open`] refuse, and
/// whose target [`Fs::read_link`] gives, no path in the tree goes through
/// one, and reading finds no file at a directory. The top is the tree's
/// root even when `top` is reached through a link. So a clean checkout's
/// links read as its commit's do. Its files are read from disk when they
/// are read, untracked ones included, and each path is checked for links
/// before it is read, so a link put in its way between the two is followed,
/// which no test shows. Go: WorkTree, returning an `fs.FS`.
pub fn work_tree(top: &str) -> WorkTree {
    WorkTree {
        top: top.to_owned(),
    }
}

/// A working tree, as [`work_tree`] gives it. Go: workTree.
pub struct WorkTree {
    top: String,
}

/// err, an error of [`osfs`] on an OS path, as the error of `op` on the
/// tree's `name`, around the same error of the operating system's. Go:
/// `&fs.PathError{Op: op, Path: name, Err: errors.Unwrap(err)}`.
fn on_name(op: &str, name: &str, err: jenny::Error) -> jenny::Error {
    let inner = err
        .downcast_ref::<PathError>()
        .map(|e| e.err.clone())
        .expect("osfs's errors are PathErrors");
    PathError::new(op, name, inner).into()
}

impl WorkTree {
    /// What is at name, without following a symbolic link in the tree:
    /// where one of the directories on the way is a link, or no directory,
    /// nothing is. The top is followed, as the root. Go: workTree.lstat.
    fn lstat(&self, op: &str, name: &str) -> Result<FileInfo, jenny::Error> {
        if !valid_path(name) {
            return Err(PathError::new(op, name, jenny::Error::from(Invalid)).into());
        }
        if name == "." {
            // The top is the tree's root, not a path in it, and is read
            // whether or not it is reached through a link.
            return osfs::stat(&self.top).map_err(|err| on_name(op, name, err));
        }
        let mut p = self.top.clone();
        let elems: Vec<&str> = name.split('/').collect();
        let (last, dirs) = elems.split_last().expect("a valid path has an element");
        for e in dirs {
            p = jenny::fs::join(&[&p, e]);
            let fi = osfs::lstat(&p).map_err(|err| on_name(op, name, err))?;
            if !fi.is_dir() {
                return Err(PathError::new(op, name, jenny::Error::from(NotExist)).into());
            }
        }
        osfs::lstat(&jenny::fs::join(&[&p, last])).map_err(|err| on_name(op, name, err))
    }

    /// The OS path of name, a valid path in the tree.
    fn path(&self, name: &str) -> String {
        jenny::fs::join(&[&self.top, name])
    }

    /// Opens a file or a directory, refusing a symbolic link. Go:
    /// workTree.Open, which returns the *os.File.
    pub fn open(&self, name: &str) -> Result<std::fs::File, jenny::Error> {
        let fi = self.lstat("open", name)?;
        if fi.mode().0 & FileMode::SYMLINK.0 != 0 {
            return Err(PathError::new("open", name, ERR_SYMLINK.clone()).into());
        }
        std::fs::File::open(self.path(name))
            .map_err(|e| PathError::new("open", name, OsError(e)).into())
    }

    /// Lists a directory as [`Fs::read_dir`] does, each entry with its
    /// name's bytes, sorted by those. Go's workTree.ReadDir gives each name
    /// as the operating system does, so a name that isn't UTF-8 is out of
    /// reach of fs.ValidPath, as in a revision's tree.
    pub fn read_dir_bytes(&self, name: &str) -> Result<Vec<(Vec<u8>, DirEntry)>, jenny::Error> {
        let fi = self.lstat("readdir", name)?;
        if !fi.is_dir() {
            return Err(PathError::new("readdir", name, jenny::Error::from(NotExist)).into());
        }
        osfs::read_dir_bytes(&self.path(name)).map_err(|err| on_name("readdir", name, err))
    }
}

impl Fs for WorkTree {
    /// Go: workTree.ReadFile.
    fn read_file(&self, name: &str) -> Result<Vec<u8>, jenny::Error> {
        let fi = self.lstat("readfile", name)?;
        if fi.mode().0 & FileMode::SYMLINK.0 != 0 {
            return Err(PathError::new("readfile", name, ERR_SYMLINK.clone()).into());
        }
        if fi.is_dir() {
            return Err(PathError::new("readfile", name, jenny::Error::from(NotExist)).into());
        }
        osfs::read_file(&self.path(name)).map_err(|err| on_name("readfile", name, err))
    }

    /// Lists a directory, sorted, a symbolic link as a file of its mode. A
    /// link is no directory, as in a revision's tree. Go: workTree.ReadDir.
    fn read_dir(&self, name: &str) -> Result<Vec<DirEntry>, jenny::Error> {
        let fi = self.lstat("readdir", name)?;
        if !fi.is_dir() {
            return Err(PathError::new("readdir", name, jenny::Error::from(NotExist)).into());
        }
        osfs::read_dir(&self.path(name)).map_err(|err| on_name("readdir", name, err))
    }

    /// Go: workTree.Stat.
    fn stat(&self, name: &str) -> Result<FileInfo, jenny::Error> {
        self.lstat("stat", name)
    }

    /// Go: workTree.Lstat.
    fn lstat(&self, name: &str) -> Result<FileInfo, jenny::Error> {
        WorkTree::lstat(self, "lstat", name)
    }

    /// The target of the symbolic link `name`, with U+FFFD in place of
    /// bytes that aren't UTF-8; what is no link is refused with
    /// [`Invalid`]. Go: workTree.ReadLink.
    fn read_link(&self, name: &str) -> Result<String, jenny::Error> {
        let fi = WorkTree::lstat(self, "readlink", name)?;
        if fi.mode().0 & FileMode::SYMLINK.0 == 0 {
            return Err(PathError::new("readlink", name, jenny::Error::from(Invalid)).into());
        }
        osfs::readlink(&self.path(name)).map_err(|err| on_name("readlink", name, err))
    }
}
