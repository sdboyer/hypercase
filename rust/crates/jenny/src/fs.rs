// Ported from github.com/sdboyer/jenny/fs.go (6ed1519).
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

//! The [`FS`] that holds a jenny's output, and the file systems it is
//! written to and verified against: the [`Fs`] trait, which an FS
//! implements, with the types, errors and slash-separated path functions
//! that go with it, an in-memory [`MapFs`], and a directory of the OS,
//! [`dir_fs`]. These are Go's `io/fs`, `path`, `testing/fstest.MapFS` and
//! `os.DirFS`, as far as jenny and its users need them.

mod fsys;
mod mapfs;
mod os;
mod path;

use std::cell::OnceCell;
use std::collections::{BTreeMap, HashMap};
use std::fmt;
use std::sync::Arc;

pub use self::fsys::{
    DirEntry, Exist, FileInfo, FileMode, Fs, Invalid, NotExist, PathError, Step, valid_path,
    walk_dir,
};
pub use self::mapfs::MapFs;
pub use self::os::OsError;
#[cfg(not(target_family = "wasm"))]
pub use self::os::{DirFs, dir_fs};
#[cfg(not(target_family = "wasm"))]
pub use self::os::{mkdir_all, write_file};
pub use self::path::{BadPattern, base, clean, dir, ext, is_abs, join, r#match, split};
use crate::Error;
use crate::file::{Bytes, File, Files, Meta, to_bytes, validate_files};
pub use crate::iofs::sub;
use crate::jenny::{NamedJenny, map_files};
use crate::observe::Obs;
use crate::paths::to_lower;
use crate::quote::quote;

/// FS is a pseudo-filesystem that supports batch-writing its contents to
/// the real filesystem, or batch-comparing its contents to the real
/// filesystem. Its intended use is for idiomatic code generators run by a
/// build step, where it is expected that the results of codegen are
/// committed to version control.
///
/// In such cases, the normal behavior of a generator is to write files to
/// disk, but in CI, that behavior should change to verify that what is
/// already on disk is identical to the results of code generation. This
/// allows CI to ensure that the results of code generation are always up to
/// date. FS supports these related behaviors through its [`FS::write`] and
/// [`FS::verify`] methods, respectively. Neither is built for wasm, which
/// has no file system; [`FS::verify_fs`] is.
///
/// FS behaves like an immutable append-only data structure - [`File`]s may
/// not be removed once [`FS::add`]ed. If a path conflict occurs when adding
/// a new file or merging another FS, an error is returned. Paths that
/// differ only by case conflict, since they collide on case-insensitive
/// filesystems.
///
/// Every File added to FS must have a relative path. An absolute path may
/// be provided as a universal prefix on calls to FS.write or FS.verify.
///
/// FS implements [`Fs`], backed by a copy of [`MapFs`], Go's
/// `testing/fstest.MapFS`. It has the same scaling limitations as a MapFs
/// for large numbers of files.
/// Go's FS has mutexes that make it safe for concurrent use; this one is
/// for one thread, and adding to it takes `&mut self`.
///
/// FS holds files as bytes: a [`Tree`](crate::Tree) is rendered when it's
/// added.
///
/// Note that the statelessness of FS entails that if a particular Jenny
/// input goes away, FS.verify cannot know what orphaned generated files
/// should be removed.
#[derive(Default)]
pub struct FS {
    m: BTreeMap<String, MapFile>,

    /// folded maps the lowercased form of each path in m to the path
    /// itself, so conflicts can be detected case-insensitively, consistent
    /// with [`Files::validate`].
    folded: HashMap<String, String>,

    /// The [`MapFs`] that m is, built when it is first read after a change.
    /// Go's FS holds an fstest.MapFS as m.
    view: OnceCell<MapFs>,
}

/// A file in an [`FS`]: its data, and the jennies that made it. Go: the
/// fstest.MapFile, with the From stack in its Sys.
struct MapFile {
    data: Vec<u8>,
    sys: Vec<Arc<dyn NamedJenny>>,
}

/// jennystack joins the names of the jennies in js with colons. Go: the
/// String method of jennystack.
pub(crate) fn jennystack(js: &[Arc<dyn NamedJenny>]) -> String {
    let strs: Vec<String> = js.iter().map(|j| j.jenny_name()).collect();
    strs.join(":")
}

/// NewFS creates a new FS, ready for use.
pub fn new_fs() -> FS {
    FS::default()
}

impl FS {
    /// Write writes all of the files to their indicated paths.
    ///
    /// If the provided prefix path is non-empty, it will be prepended to all
    /// file entries in the map for writing. prefix may be an absolute path.
    ///
    /// Write writes the files one at a time, in path order, and stops at the
    /// first that fails; files already written are left in place. Go's
    /// writes up to twelve at once, stops starting new writes once its
    /// context is done or once any write fails, and reports the failure
    /// that happened first.
    // TODO try to undo already-written files on error (only best effort,
    // it's impossible to guarantee)
    #[cfg(not(target_family = "wasm"))]
    pub fn write(&self, prefix: &str) -> Result<(), Error> {
        for (p, it) in &self.m {
            let local = localize(p).map_err(|err| {
                Error::wrap(format!("{p}: cannot be written on this OS: {err}"), err)
            })?;
            let path = join(&[prefix, &local]);
            mkdir_all(&dir(&path), FileMode::PERM).map_err(|err| {
                Error::wrap(
                    format!("{path}: failed to ensure parent directory exists: {err}"),
                    err,
                )
            })?;
            write_file(&path, &it.data, FileMode(0o644)).map_err(|err| {
                Error::wrap(format!("{path}: error while writing file: {err}"), err)
            })?;
        }
        Ok(())
    }

    /// AsFiles returns a Files representing the contents of the FS, each as
    /// [`Bytes`].
    ///
    /// The contents are sorted lexicographically, and it is guaranteed that
    /// the invariants enforced by [`Files::validate`] are met.
    pub fn as_files(&self) -> Files {
        self.contents()
            .into_iter()
            .map(|b| -> File { b.into() })
            .collect()
    }

    /// contents returns the files in the FS, sorted by path.
    pub(crate) fn contents(&self) -> Vec<Bytes> {
        self.m.iter().map(|(path, mf)| to_file(path, mf)).collect()
    }

    /// The files in the FS, sorted by path, as path and data.
    pub(crate) fn data(&self) -> impl Iterator<Item = (&str, &[u8])> {
        self.m
            .iter()
            .map(|(p, mf)| (p.as_str(), mf.data.as_slice()))
    }

    /// Add adds one or more files to the FS, rendering each
    /// [`Tree`](crate::Tree). An error is returned if the path of any
    /// provided files already exists in the FS, or if one fails to render.
    pub fn add(&mut self, flist: &[File]) -> Result<(), Error> {
        let rendered = render(flist)?;
        self.add_rendered(rendered)
    }

    fn add_rendered(&mut self, flist: Vec<Bytes>) -> Result<(), Error> {
        let mut errs = Vec::new();

        for f in &flist {
            if let Some(existing) = self.folded.get(&to_lower(f.path())) {
                let rf = &self.m[existing];
                if existing == f.path() {
                    errs.push(Error::new(format!(
                        "cannot create {} for jenny {}, path already created by jenny {}",
                        f.path(),
                        quote(&f.from_string()),
                        quote(&jennystack(&rf.sys)),
                    )));
                } else {
                    errs.push(Error::new(format!(
                        "cannot create {} for jenny {}, path differs only by case from {}, created by jenny {}",
                        f.path(),
                        quote(&f.from_string()),
                        existing,
                        quote(&jennystack(&rf.sys)),
                    )));
                }
            }
        }

        if let Some(err) = Error::join(errs) {
            return Err(err);
        }

        for f in flist {
            let Bytes { meta, data, .. } = f;
            self.folded.insert(to_lower(&meta.path), meta.path.clone());
            self.m.insert(
                meta.path,
                MapFile {
                    data,
                    sys: meta.from,
                },
            );
        }
        self.view = OnceCell::new();
        Ok(())
    }

    /// Merge combines all the entries from the provided FS into the receiver
    /// FS. Duplicate paths, including paths that differ only by case, result
    /// in an error.
    ///
    /// Go's Merge of an FS into itself reports every path as a duplicate;
    /// here it does not compile:
    ///
    /// ```compile_fail,E0502
    /// let mut fs = jenny::new_fs();
    /// let _ = fs.merge(&fs);
    /// ```
    pub fn merge(&mut self, fs2: &FS) -> Result<(), Error> {
        self.add_rendered(fs2.contents())
    }

    /// Len returns the number of items in the FS.
    #[allow(clippy::len_without_is_empty)] // Go: Len
    pub fn len(&self) -> usize {
        self.m.len()
    }

    /// Map creates a new FS by passing each file in the receiver FS through
    /// the provided [`FileMapper`].
    pub fn map<'a>(&self, r#fn: impl Into<FileMapper<'a>>) -> Result<FS, Error> {
        let nflist = map_files(Obs::none(), "", self.as_files(), &r#fn.into())?;
        let rendered = render(&nflist)?;
        let mut fs2 = new_fs();
        fs2.add_rendered(rendered)?;
        Ok(fs2)
    }

    /// The MapFs that the FS's files are. Go: fs.m.
    pub(crate) fn view(&self) -> &MapFs {
        self.view.get_or_init(|| {
            self.m
                .iter()
                .map(|(p, mf)| (p.clone(), mf.data.clone()))
                .collect()
        })
    }
}

impl fmt::Debug for FS {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_list().entries(self.contents()).finish()
    }
}

/// Go: filepath.Localize, on unix, which rejects only an invalid path and a
/// NUL byte, neither of which a File's path can have.
#[cfg(not(target_family = "wasm"))]
fn localize(p: &str) -> Result<String, Error> {
    if !valid_path(p) || p.contains('\0') {
        return Err(Error::new("invalid path"));
    }
    Ok(p.to_owned())
}

/// render validates flist, and renders each File in it to Bytes.
fn render(flist: &[File]) -> Result<Vec<Bytes>, Error> {
    validate_files(flist)?;

    let mut errs = Vec::new();
    let mut out = Vec::with_capacity(flist.len());
    for f in flist {
        match to_bytes(f) {
            Ok(b) => out.push(b),
            Err(err) => errs.push(Error::wrap(
                format!(
                    "rendering {} from {} failed: {err}",
                    f.path(),
                    quote(&f.from_string()),
                ),
                err,
            )),
        }
    }
    match Error::join(errs) {
        Some(err) => Err(err),
        None => Ok(out),
    }
}

/// A func that transforms a File into a new File.
type MapFn<'a> = Arc<dyn Fn(File) -> Result<File, Error> + Send + Sync + 'a>;

/// FileMapper takes a File and transforms it into a new File. Go's
/// FileMapper can return a nil File, which is an error; this one always
/// returns a File.
///
/// [`bytes_mapper`] and [`tree_mapper`](crate::tree_mapper) make
/// FileMappers that work on a file's bytes, or on the value of a
/// [`Tree`](crate::Tree). A FileMapper written directly can ask what kind
/// of File it's given, with [`tree_of`](crate::tree_of) and
/// [`bytes_of`](crate::bytes_of), for example to work on a Tree when it has
/// one and on bytes otherwise; [`move`](crate::move) changes a File's
/// path without rendering it.
///
/// Work on a Tree's value must come before work on its bytes, because a
/// BytesMapper turns a Tree into Bytes, and a TreeMapper after it reports
/// an error.
///
/// Any `Fn(File) -> Result<File, Error>` converts into a FileMapper, so
/// a closure can be passed wherever one is taken. Clones of a FileMapper
/// share its func.
#[derive(Clone)]
pub struct FileMapper<'a>(MapFn<'a>);

impl<'a> FileMapper<'a> {
    /// A FileMapper of r#fn. Go: the conversion `FileMapper(fn)`.
    pub fn new(r#fn: impl Fn(File) -> Result<File, Error> + Send + Sync + 'a) -> FileMapper<'a> {
        FileMapper(Arc::new(r#fn))
    }

    /// Passes f through the FileMapper. Go: a call of the FileMapper.
    pub fn call(&self, f: File) -> Result<File, Error> {
        (self.0)(f)
    }
}

impl<'a, F> From<F> for FileMapper<'a>
where
    F: Fn(File) -> Result<File, Error> + Send + Sync + 'a,
{
    fn from(r#fn: F) -> FileMapper<'a> {
        FileMapper::new(r#fn)
    }
}

/// BytesMapper returns a [`FileMapper`] that passes the content of every
/// file through fn. A [`Tree`](crate::Tree) is rendered first, and replaced
/// with [`Bytes`], so mappers after it see bytes. The Bytes record that
/// they were rendered from a Tree, so that a
/// [`tree_mapper`](crate::tree_mapper) for it reports the mistake rather
/// than silently finding no Tree.
///
/// fn is given the File as it was before rendering, and the bytes to map.
pub fn bytes_mapper<'a>(
    r#fn: impl Fn(&File, Vec<u8>) -> Result<Vec<u8>, Error> + Send + Sync + 'a,
) -> FileMapper<'a> {
    FileMapper::new(move |f: File| {
        let mut b = to_bytes(&f)?;
        b.data = r#fn(&f, std::mem::take(&mut b.data))?;
        Ok(b.into())
    })
}

/// Go: toFile, which makes Bytes of a path and its MapFile.
fn to_file(path: &str, mf: &MapFile) -> Bytes {
    Bytes {
        meta: Meta {
            path: path.to_owned(),
            from: mf.sys.clone(),
        },
        data: mf.data.clone(),
        rendered_from: None,
    }
}
