// Ported from github.com/sdboyer/hypercase/internal/walk/walk.go (14b8f25f).
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

use std::collections::BTreeSet;
use std::error::Error as StdError;
use std::fmt;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicUsize, Ordering};

use jenny::fs::{DirEntry, FileMode, PathError as FsPathError, Step};
use jenny::quote::{quote, quote_bytes};

use crate::archive::{
    NAME_RULE, REGISTRIES_DIR, is_temp, reserved_for, valid_corpus_dir, valid_name,
};
use crate::internal::{osfs, root};
use crate::toolchain::IGNORED_PREFIXES;

/// Calls `file` with each file under `td`, a corpus root's `testdata/`, in
/// lexical order. It knows no language. It passes over `td`'s
/// `hypercase/`, the repository's registries where the corpus root is the
/// repository's top; over each directory in `others`, by its path on disk,
/// the other corpus roots the repository's registries name; and over each
/// directory below `td` with a `testdata/hypercase/` of its own, as
/// [`root::has_registries`] tells one: the top of another repository, or
/// of a copy of one, as each of hypercase's fixtures is. It returns the
/// walk's error, which ends it.
///
/// No file under a corpus root's `testdata/`, `td` included, is a symbolic
/// link. It follows none: it returns, in the links, each one it reaches,
/// whatever it names, and calls `file` with none of them. Go: Testdata,
/// which returns the links found before an error with the error; here the
/// error is the second of the pair.
pub fn testdata(
    td: &str,
    others: &[String],
    file: &mut dyn FnMut(&str, &DirEntry),
) -> (Vec<String>, Option<jenny::Error>) {
    walk_testdata(td, others, true, file)
}

/// The corpus roots among `roots`, the corpus roots of the repository
/// whose top is `top`, on disk, other than `own`, each by its path on disk,
/// as [`testdata`] takes them. Go: Others.
pub fn others(top: &str, own: &root::RepoDir, roots: &[root::RepoDir]) -> Vec<String> {
    roots
        .iter()
        .filter(|c| *c != own)
        .map(|c| jenny::fs::join(&[top, c.dir()]))
        .collect()
}

/// Each symbolic link under `dir`, `dir` included, in lexical order, or
/// else the first error a walk in that order meets. It follows none, and
/// passes over no directory: an update writes in the repository's
/// `testdata/hypercase/` and in each corpus's directory, which may have
/// another corpus root in it, and a run reads a corpus's directory whole,
/// so each refuses a link anywhere under the directory it writes in or
/// reads.
///
/// It reads the directories at each depth several at once: a harness
/// directory has a directory for each case of each archive, which reads
/// one after another would wait on in turn. Go: Links; here the error is
/// the second of the pair.
pub fn links(dir: &str) -> (Vec<String>, Option<jenny::Error>) {
    match osfs::lstat(dir) {
        Err(err) => return (Vec::new(), Some(err)),
        Ok(fi) if (fi.mode() & FileMode::SYMLINK).0 != 0 => return (vec![dir.to_owned()], None),
        Ok(fi) if !fi.is_dir() => return (Vec::new(), None),
        Ok(_) => {}
    }
    let mut links = Vec::new();
    // The first directory, in lexical order, that couldn't be read, and
    // why.
    let mut failed: Option<(String, jenny::Error)> = None;
    let mut level = vec![dir.to_owned()];
    while !level.is_empty() {
        let mut below = Vec::new();
        for (d, read) in level.iter().zip(read_dirs(&level)) {
            let entries = match read {
                Ok(entries) => entries,
                Err(err) => {
                    if failed.as_ref().is_none_or(|(at, _)| lexical(d, at).is_lt()) {
                        failed = Some((d.clone(), err));
                    }
                    continue;
                }
            };
            for e in entries {
                let p = jenny::fs::join(&[d, e.name()]);
                if (e.type_bits() & FileMode::SYMLINK).0 != 0 {
                    links.push(p);
                } else if e.is_dir() {
                    below.push(p);
                }
            }
        }
        level = below;
    }
    if let Some((_, err)) = failed {
        return (Vec::new(), Some(err));
    }
    links.sort_by(|a, b| lexical(a, b));
    (links, None)
}

/// What [`osfs::read_dir`] gives for each of `dirs`, in their order, read
/// several at once. Go: readDirs.
fn read_dirs(dirs: &[String]) -> Vec<Result<Vec<DirEntry>, jenny::Error>> {
    let read: Vec<OnceLock<Result<Vec<DirEntry>, jenny::Error>>> =
        dirs.iter().map(|_| OnceLock::new()).collect();
    let workers = std::thread::available_parallelism()
        .map_or(1, |n| n.get())
        .min(dirs.len());
    let next = AtomicUsize::new(0);
    std::thread::scope(|s| {
        for _ in 0..workers {
            s.spawn(|| {
                loop {
                    let i = next.fetch_add(1, Ordering::Relaxed);
                    let Some(d) = dirs.get(i) else {
                        break;
                    };
                    let _ = read[i].set(osfs::read_dir(d));
                }
            });
        }
    });
    read.into_iter()
        .map(|r| r.into_inner().expect("each directory read"))
        .collect()
}

/// Compares two paths on disk in the order a walk in lexical order reaches
/// them: each directory before what is under it, and the entries of a
/// directory in the order of their names. Go: lexical.
fn lexical(a: &str, b: &str) -> std::cmp::Ordering {
    a.split('/').cmp(b.split('/'))
}

/// Each symbolic link under `dir`, `dir` included, as [`links`] finds them,
/// but passing over `skip`, a directory under `dir`, and what is under it:
/// an update walks the repository's testdata/ so, and walks only its own
/// harness directory under testdata/hypercase/, where it writes. Go:
/// LinksOutside, which returns the links found before an error with the
/// error; here the error is the second of the pair.
pub fn links_outside(dir: &str, skip: &str) -> (Vec<String>, Option<jenny::Error>) {
    let mut links = Vec::new();
    let err = osfs::walk_dir(dir, &mut |p, d, err| {
        if let Some(err) = err {
            return Err(err);
        }
        let d = d.expect("an entry the walk read");
        if (d.type_bits() & FileMode::SYMLINK).0 != 0 {
            links.push(p.to_owned());
        } else if p == skip && d.is_dir() {
            return Ok(Step::SkipDir);
        }
        Ok(Step::Continue)
    })
    .err();
    (links, err)
}

/// Walks `td` for [`testdata`], passing over `others`, or for [`links`],
/// where `pass` is false and it passes over no directory. Go: walkTestdata.
fn walk_testdata(
    td: &str,
    others: &[String],
    pass: bool,
    file: &mut dyn FnMut(&str, &DirEntry),
) -> (Vec<String>, Option<jenny::Error>) {
    let registries = jenny::fs::join(&[td, REGISTRIES_DIR]);
    let mut links = Vec::new();
    let err = osfs::walk_dir(td, &mut |p, d, err| {
        if let Some(err) = err {
            return Err(err);
        }
        let d = d.expect("an entry the walk read");
        if (d.type_bits() & FileMode::SYMLINK).0 != 0 {
            links.push(p.to_owned());
            return Ok(Step::Continue);
        }
        if d.is_dir() {
            if pass
                && (p == registries
                    || p != td && (others.iter().any(|o| o == p) || root::has_registries(p)))
            {
                return Ok(Step::SkipDir);
            }
            return Ok(Step::Continue);
        }
        file(p, d);
        Ok(Step::Continue)
    })
    .err();
    (links, err)
}

/// Each file under `td`, a corpus root's `testdata/`, that [`testdata`]
/// reaches, passing over `others`, and whose name [`root::archive_name`]
/// takes as an archive's, but those in the directory of one of `corpora`,
/// by its name, or below it: an archive directly in `td`, or in a directory
/// of no corpus among them. They come in the walk's order. It returns what
/// [`testdata`] returns besides: each symbolic link it reaches, and the
/// walk's error. It is the one rule of which archives lie outside a set of
/// corpora, which the root-package check, `hypercase strip` and a
/// hypothesis's hint share. Go: ArchivesOutside.
pub fn archives_outside(
    td: &str,
    others: &[String],
    corpora: &BTreeSet<String>,
) -> (Vec<String>, Vec<String>, Option<jenny::Error>) {
    let mut archives = Vec::new();
    let (links, err) = testdata(td, others, &mut |p, d| {
        let dir = jenny::fs::dir(&root::rel(td, p));
        let (top, _) = dir.split_once('/').unwrap_or((&dir, ""));
        if root::archive_name(d.name()).is_some() && (dir == "." || !corpora.contains(top)) {
            archives.push(p.to_owned());
        }
    });
    (archives, links, err)
}

/// The fix for the symbolic links [`link_reason`] words: a Go format, with
/// one `%s` for the word it gives for them. Go: LinkFix.
pub const LINK_FIX: &str =
    "Remove %s, or replace it with a copy of what it names, if it names anything";

/// Why the one symbolic link under `testdata/`, named `name`, is refused.
/// Go: oneLink.
fn one_link(name: &str) -> String {
    format!("testdata/ holds no symbolic links: {name} is one")
}

/// Why the symbolic links [`testdata`] returned for `td` are refused,
/// naming each with `name`, and the word [`LINK_FIX`] takes for them: `it`
/// for one, `each` for more. The root-package check, `hypercase strip` and
/// an update word their refusals with it, so the three give one reason and
/// one fix. Go: LinkReason, returning `(reason, it string)`.
pub fn link_reason(
    td: &str,
    links: &[String],
    name: &dyn Fn(&str) -> String,
) -> (String, &'static str) {
    if links.len() == 1 && links[0] == td {
        return (
            format!(
                "{} is a symbolic link, and a corpus root's testdata/ is a directory that holds none",
                name(td)
            ),
            "it",
        );
    }
    if links.len() == 1 {
        return (one_link(&name(&links[0])), "it");
    }
    let names: Vec<String> = links.iter().map(|l| name(l)).collect();
    let (last, init) = names.split_last().expect("links to word");
    (
        format!(
            "testdata/ holds no symbolic links: {} and {last} are links",
            init.join(", ")
        ),
        "each",
    )
}

/// Whether `p` names a regular file.
pub fn is_file(p: &str) -> bool {
    osfs::stat(p).is_ok_and(|fi| fi.mode().is_regular())
}

/// Why `path` is no archive of the corpus root `root`, or `Ok` when it is
/// one: a file of a corpus's directory, `testdata/<corpus>/<archive>.txtar`
/// under the root, where the corpus's directory is not `checks`, the name
/// of a harness directory's directory of corpus checks' findings, and each
/// name follows the naming rule. Only such an archive's cases run, so only
/// its cases' files are ones an update writes. The error ends with the fix: it is a [`PathError`], but where
/// the path can't be made relative to the root.
pub fn check_path(root: &str, path: &str) -> Result<(), jenny::Error> {
    let abs_root = osfs::abs(root)?;
    let abs_path = osfs::abs(path)?;
    let rel = osfs::rel(&abs_root, &abs_path)?;
    // Go's filepath.ToSlash, the identity on Unix.
    match archive_path(&rel) {
        Some(e) => Err(e.into()),
        None => Ok(()),
    }
}

/// Refuses a file the runner reads no input from, by the rule of an archive
/// of a corpus root, [`archive_path`], for a reader that isn't given the
/// corpus root: it judges the last three elements of `abs`, the file's
/// absolute path, when the first of them is testdata, as an input's are,
/// corpus testdata/'s among them, and otherwise the path from its nearest
/// directory named testdata, whose refusal says where an archive is. Its
/// message names the file `p`, as the reader was given it. Go: CheckFile.
pub fn check_file(p: &str, abs: &str) -> Result<(), jenny::Error> {
    // Go's filepath.ToSlash, the identity on Unix.
    let parts: Vec<&str> = abs.split('/').collect();
    let n = parts.len();
    let rel = if n >= 3 && root::is_testdata(parts[n - 3]) {
        parts[n - 3..].join("/")
    } else {
        match parts.iter().rposition(|p| root::is_testdata(p)) {
            Some(i) => parts[i..].join("/"),
            None => parts[n - 1].to_owned(),
        }
    };
    match archive_path(&rel) {
        Some(e) => Err(jenny::Error::new(format!(
            "{p}: {}, so no run reads it as an input.\n{}.",
            e.reason, e.fix
        ))),
        None => Ok(()),
    }
}

/// Why a path is no archive of the corpus root, and what to do about it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PathError {
    pub reason: String,
    pub fix: String,
}

/// Go: `*PathError`'s Error method, `Reason + ". " + Fix`.
impl fmt::Display for PathError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}. {}", self.reason, self.fix)
    }
}

impl StdError for PathError {}

impl From<PathError> for jenny::Error {
    fn from(e: PathError) -> jenny::Error {
        jenny::Error::typed(e)
    }
}

/// [`check_path`]'s rule for `rel`, a slash path relative to the corpus
/// root: `None` when it names an archive. Go: ArchivePath, returning a nil
/// `*PathError` for one.
pub fn archive_path(rel: &str) -> Option<PathError> {
    let file = &rel[rel.rfind('/').map_or(0, |i| i + 1)..];
    let name = root::archive_name(file);
    let below = root::cut_testdata(rel);
    let parts: Vec<&str> = below.unwrap_or_default().split('/').collect();
    const NAME_ONE: &str =
        "Name an archive of the corpus root, testdata/<corpus>/<archive>.txtar under it";
    let e = |reason: String, fix: &str| {
        Some(PathError {
            reason,
            fix: fix.to_owned(),
        })
    };
    if below.is_none_or(str::is_empty) {
        return e(
            "it is not under the corpus root's testdata/, where a corpus's archives are".to_owned(),
            NAME_ONE,
        );
    }
    let Some(name) = name else {
        return e(not_txtar(file), NAME_ONE);
    };
    if parts.len() == 1 {
        return e(
            "an archive belongs in a corpus's directory, testdata/<corpus>/, and this one is directly in testdata/".to_owned(),
            "Move it into one, or delete it",
        );
    }
    if parts.len() > 2 {
        return e(
            format!(
                "an archive belongs directly in a corpus's directory, testdata/<corpus>/, and this one is below testdata/{}/, so it is no input",
                parts[0]
            ),
            "Move it into a corpus's directory, or delete it",
        );
    }
    if !valid_name(parts[0]) {
        return e(
            format!(
                "the directory's name, {}, breaks the naming rule: {NAME_RULE}, so no corpus has it",
                quote(parts[0])
            ),
            "Rename the directory",
        );
    }
    if !valid_corpus_dir(parts[0]) {
        return e(
            format!(
                "testdata/{}/ is reserved for {}, so no corpus has the directory",
                parts[0],
                reserved_for(parts[0])
            ),
            "Move the archive into a corpus's directory, or delete it",
        );
    }
    if !valid_name(name) {
        return e(bad_name(name.as_bytes()), RENAME_ARCHIVE);
    }
    None
}

/// Why a file named `file` is no archive. Go: notTxtar.
fn not_txtar(file: &str) -> String {
    format!("an archive's file name ends in .txtar, and {file} doesn't")
}

/// Why a file named `<name>.txtar` is no archive; [`RENAME_ARCHIVE`] is the
/// fix. The name is bytes, as a directory's entry has it. Go: badName.
fn bad_name(name: &[u8]) -> String {
    format!(
        "the archive's name, {}, breaks the naming rule: {NAME_RULE}, so none of its cases run, and no update writes its files",
        quote_bytes(name)
    )
}

/// Go: renameArchive.
const RENAME_ARCHIVE: &str = "Rename the archive";

/// What [`inputs`] reads of a tree. Go: the fs.FS Inputs takes, through
/// fs.Lstat and fs.ReadDir.
pub trait Listing {
    /// The mode of the named file, of a symbolic link the link's own. Go:
    /// fs.Lstat, which, of a tree with no Lstat method, is its Stat: a
    /// revision's tree's follows no link.
    fn lstat(&self, name: &str) -> Result<FileMode, jenny::Error>;

    /// The entries of the named directory, sorted by name. Go: fs.ReadDir,
    /// of whose entries Inputs reads the name and type.
    fn read_dir(&self, name: &str) -> Result<Vec<Entry>, jenny::Error>;
}

/// An entry of a directory, as [`Listing::read_dir`] lists it. Its name is
/// bytes, as the operating system or git records it.
pub struct Entry {
    pub name: Vec<u8>,
    pub is_dir: bool,
    pub r#type: FileMode,
}

/// The tree of files beneath a directory on disk, read as [`inputs`] reads
/// it. Go: os.DirFS, whose Lstat follows no link, and whose errors name
/// the name read, not the path on disk.
pub struct OsDir<'a>(pub &'a str);

impl OsDir<'_> {
    /// The path on disk of `name`. Go: dirFS.join, of a valid path.
    fn join(&self, name: &str) -> String {
        if name == "." {
            return self.0.to_owned();
        }
        jenny::fs::join(&[self.0, name])
    }
}

/// An error of an operation on the path on disk, naming `name` in its
/// place, as os.DirFS's methods name it.
fn named(err: jenny::Error, name: &str) -> jenny::Error {
    match err.downcast_ref::<FsPathError>() {
        Some(e) => FsPathError::new(&e.op, name, e.err.clone()).into(),
        None => err,
    }
}

impl Listing for OsDir<'_> {
    /// Go: dirFS.Lstat.
    fn lstat(&self, name: &str) -> Result<FileMode, jenny::Error> {
        osfs::lstat(&self.join(name))
            .map(|fi| fi.mode())
            .map_err(|err| named(err, name))
    }

    /// Go: dirFS.ReadDir.
    fn read_dir(&self, name: &str) -> Result<Vec<Entry>, jenny::Error> {
        Ok(osfs::read_dir_bytes(&self.join(name))
            .map_err(|err| named(err, name))?
            .into_iter()
            .map(|(name, e)| Entry {
                name,
                is_dir: e.is_dir(),
                r#type: e.type_bits(),
            })
            .collect())
    }
}

/// The trees of tests, as Go's tests list an fs.FS: an archive's input
/// view, of which Go's fs.Lstat is its Stat. hypercase's own corpus lists
/// the corpus directory of each input of its listings with it.
#[cfg(any(test, feature = "testkit"))]
impl Listing for crate::archive::View {
    fn lstat(&self, name: &str) -> Result<FileMode, jenny::Error> {
        jenny::fs::Fs::stat(self, name).map(|fi| fi.mode())
    }

    fn read_dir(&self, name: &str) -> Result<Vec<Entry>, jenny::Error> {
        Ok(jenny::fs::Fs::read_dir(self, name)?
            .into_iter()
            .map(|e| Entry {
                name: e.name().as_bytes().to_vec(),
                is_dir: e.is_dir(),
                r#type: e.type_bits(),
            })
            .collect())
    }
}

/// An archive a corpus's directory lists. Go: Input.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Input {
    /// The archive's name: its file's name, less `.txtar`.
    pub name: String,
    /// The file's path in the tree listed.
    pub path: String,
}

/// Whether [`inputs`] passes over an entry of this name: one starting with
/// `.` or `_`, such as an editor's lock file. Go: root.Ignored, the names
/// the Go toolchain ignores; a corpus is read by both ports, so they list
/// it alike.
fn passed_over(name: &str) -> bool {
    IGNORED_PREFIXES.go.iter().any(|p| name.starts_with(p))
}

/// Lists the archives of `dir`, a corpus's directory in `fsys`, in lexical
/// order. It is the one rule of which files of a corpus's directory are
/// inputs, which the run, the corpus checks, the root-package check,
/// `hypercase strip`, `hypercase sections`, the report, the view and
/// [`snapshot::read_merged`](crate::snapshot::read_merged) share.
///
/// It passes over each entry whose name starts with `.` or `_`, such as an
/// editor's lock file, but a temp file a write left ([`is_temp`]), which it
/// refuses as a write cut short. `in_flight` says that other writes may be
/// in flight in `dir`, as during an update, where other packages write, or
/// before the corpus root's lock is taken, while snapshot may be writing an
/// archive under it: it passes over a temp file then, since it may be one
/// of theirs. Every other entry must be a regular file named
/// `<name>.txtar`, whose name follows the naming rule, and is an input. It
/// refuses any other entry, with an [`EntryError`], as soon as it finds it:
/// a symbolic link, a directory, any other file that isn't a regular one, a
/// file whose name doesn't end in `.txtar`, and one whose archive's name
/// breaks the naming rule. A `dir` that doesn't exist lists no input, and
/// one that is itself a symbolic link, as [`Listing::lstat`] tells, is
/// refused, and nothing is read through it. Go: Inputs.
pub fn inputs(fsys: &dyn Listing, dir: &str, in_flight: bool) -> Result<Vec<Input>, jenny::Error> {
    match fsys.lstat(dir) {
        Err(err) if err.is_not_exist() => return Ok(Vec::new()),
        Err(err) => return Err(err),
        Ok(mode) if (mode & FileMode::SYMLINK).0 != 0 => {
            return Err(EntryError {
                path: dir.to_owned(),
                dir: true,
                reason: "it is a symbolic link".to_owned(),
                fix: LINK_FIX.replacen("%s", "it", 1),
            }
            .into());
        }
        Ok(_) => {}
    }
    let mut inputs = Vec::new();
    for e in fsys.read_dir(dir)? {
        // A name that isn't UTF-8 breaks the naming rule, and is words in
        // a refusal alone. The refusal's path, and the words of a name that
        // doesn't end in .txtar, give the lossy form of such a name, where
        // Go's give its bytes; the archive's name the naming rule refuses
        // is quoted from its bytes.
        let ename = String::from_utf8_lossy(&e.name);
        let p = jenny::fs::join(&[dir, &ename]);
        let refuse = |reason: String, fix: &str| -> jenny::Error {
            EntryError {
                path: p.clone(),
                dir: false,
                reason,
                fix: fix.to_owned(),
            }
            .into()
        };
        const MOVE_OUT: &str = "Move it out of the corpus's directory, or delete it";
        if is_temp(&ename) {
            if in_flight {
                continue;
            }
            return Err(refuse(String::new(), "Delete it"));
        }
        if passed_over(&ename) {
            continue;
        }
        if (e.r#type & FileMode::SYMLINK).0 != 0 {
            return Err(refuse(
                "it is a symbolic link, and an archive is a regular file".to_owned(),
                &LINK_FIX.replacen("%s", "it", 1),
            ));
        }
        if e.is_dir {
            return Err(refuse(
                "it is a directory, and an archive is a regular file directly in its corpus's directory".to_owned(),
                MOVE_OUT,
            ));
        }
        if !e.r#type.is_regular() {
            return Err(refuse(
                "it is not a regular file, and an archive is one".to_owned(),
                MOVE_OUT,
            ));
        }
        let Some(name) = root::archive_name(&ename) else {
            return Err(refuse(
                not_txtar(&ename),
                "If it is an archive, give its name the extension .txtar. If not, move it out of the corpus's directory, or delete it",
            ));
        };
        // The archive's name as the entry's bytes have it: the suffix is
        // ASCII, which the lossy name keeps as it is.
        let raw = &e.name[..e.name.len() - (ename.len() - name.len())];
        if std::str::from_utf8(raw).is_err() || !valid_name(name) {
            return Err(refuse(bad_name(raw), RENAME_ARCHIVE));
        }
        inputs.push(Input {
            name: name.to_owned(),
            path: p.clone(),
        });
    }
    Ok(inputs)
}

/// Why an entry of a corpus's directory is no input, or why the directory
/// itself is listed by no reader, and what to do about it. Go: EntryError.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EntryError {
    /// The entry's path in the tree listed, or the directory's.
    pub path: String,
    /// The directory itself is refused: it is a symbolic link.
    pub dir: bool,
    /// Why the entry is no archive a run reads, or "" for a temp file a
    /// write left.
    pub reason: String,
    pub fix: String,
}

impl EntryError {
    /// What the entry is, naming it `name`: a temp file left by a write
    /// that was cut short, or no archive a run reads, and why; or, for the
    /// directory itself, a symbolic link, in the words [`link_reason`]
    /// gives one. Go: EntryError.What.
    pub fn what(&self, name: &str) -> String {
        if self.dir {
            return one_link(name);
        }
        if self.reason.is_empty() {
            return format!("{name} is a temp file left by a write that was cut short");
        }
        format!("{name} is no archive a run reads: {}", self.reason)
    }

    /// The refusal of the entry, naming it `name`: what it is, then a line
    /// with the fix. Go: EntryError.Message.
    pub fn message(&self, name: &str) -> String {
        format!("{}.\n{}.", self.what(name), self.fix)
    }
}

/// Go: `*EntryError`'s Error method.
impl fmt::Display for EntryError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message(&self.path))
    }
}

impl StdError for EntryError {}

impl From<EntryError> for jenny::Error {
    fn from(e: EntryError) -> jenny::Error {
        jenny::Error::typed(e)
    }
}

#[cfg(test)]
mod walk_test;
