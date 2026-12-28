// Ported from github.com/sdboyer/jenny/file.go (0b7b485).
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

use std::collections::HashMap;
use std::fmt;
use std::ops::{Deref, DerefMut};
use std::sync::Arc;

use crate::Error;
use crate::fs::jennystack;
use crate::jenny::NamedJenny;
use crate::paths::{check_path, path_join, to_lower};
use crate::tree::{ErasedTree, Tree, TreeType};

/// File is a single file, intended to be written or compared against
/// existing files on disk through an [`FS`](crate::FS). Its content is held
/// in one of two kinds: [`Bytes`], made with [`new_file`], or [`Tree`], a
/// value such as a syntax tree, in whatever language the file is written
/// in, that is rendered to bytes only when they're needed.
///
/// File is sealed: only this crate's kinds make one, through `From`. That
/// lets the framework move ([`Jenny::prefix`](crate::Jenny::prefix),
/// [`move`](crate::move)) and stamp ([`Builder::new`](crate::Builder::new))
/// any File and keep its kind, so a [`tree_mapper`](crate::tree_mapper)
/// still finds its Tree afterwards.
///
/// # Asking what a File holds
///
/// A File is opaque. Ask what it holds with these:
///
/// - [`tree_of`] returns the value of a [`Tree`].
/// - [`bytes_of`] returns the data of a [`Bytes`].
///
/// To get any File's content as bytes, whatever its kind, call
/// [`File::render`].
///
/// Go's File is an interface, which a nil pointer to a kind also satisfies.
/// Go's jenny treats such a pointer exactly as a nil File wherever user code
/// hands it Files, and provides IsNil and the jennylint analyzer against
/// the hazard. A Rust File is never a pointer, and no file is `None`: an
/// `Option<File>` stands where Go has a File that may be nil, and a
/// [`Files`] cannot hold a nil at all.
///
/// Convert a kind to a File with `.into()`. `File::from(b)` names the
/// method [`File::from`], Go's `From`, before the `From` trait.
#[derive(Clone)]
pub struct File(Kind);

/// The kind of a [`File`]'s content.
#[derive(Clone)]
enum Kind {
    Bytes(Bytes),
    Tree(Arc<dyn ErasedTree>),
}

impl File {
    /// Path is the slash-separated path of the File, relative to the output
    /// root.
    pub fn path(&self) -> &str {
        &self.meta().path
    }

    /// From is the stack of named jennies responsible for producing the
    /// File, outermost first. Jennies made with
    /// [`Builder::new`](crate::Builder::new) add themselves to it.
    #[allow(clippy::wrong_self_convention)] // Go: From
    pub fn from(&self) -> &[Arc<dyn NamedJenny>] {
        &self.meta().from
    }

    /// FromString joins the names of the jennies in From with colons.
    #[allow(clippy::wrong_self_convention)] // Go: FromString
    pub fn from_string(&self) -> String {
        jennystack(self.from())
    }

    /// Render returns the File's content as bytes.
    pub fn render(&self) -> Result<Vec<u8>, Error> {
        match &self.0 {
            Kind::Bytes(b) => b.render(),
            Kind::Tree(t) => t.render(),
        }
    }

    /// Validate checks that the File's path is a clean, relative,
    /// slash-separated path (per [`valid_path`](crate::fs::valid_path), Go's
    /// `io/fs.ValidPath`) that means the same thing on every OS, and that it
    /// has at least one jenny in its From.
    ///
    /// A path that means the same thing on every OS has no backslashes, no
    /// colons (drive letters or stream names on Windows), no NUL bytes, and
    /// no element that Windows reserves as a device name, such as NUL, COM1
    /// or aux.go. These rules don't depend on the OS Validate runs on, so a
    /// path is rejected wherever it is generated, not only when it is
    /// written on Windows.
    ///
    /// The path rules guarantee that writing the File beneath a directory,
    /// as [`FS::write`](crate::FS::write) does, can never place it outside
    /// that directory, and that the File is reachable through the
    /// [`FS`](crate::FS)'s [`Fs`](crate::fs::Fs) implementation.
    pub fn validate(&self) -> Result<(), Error> {
        match &self.0 {
            Kind::Bytes(b) => b.validate(),
            Kind::Tree(t) => t.validate(),
        }
    }

    /// withPath returns a copy of the File with its path passed through f.
    pub(crate) fn with_path(self, f: impl FnOnce(&str) -> String) -> File {
        match self.0 {
            Kind::Bytes(mut b) => {
                b.meta = b.meta.with_path(f);
                File(Kind::Bytes(b))
            }
            Kind::Tree(t) => File(Kind::Tree(t.with_meta(t.meta().clone().with_path(f)))),
        }
    }

    /// stamped returns a copy of the File with nj outermost in its From.
    pub(crate) fn stamped(self, nj: Arc<dyn NamedJenny>) -> File {
        match self.0 {
            Kind::Bytes(mut b) => {
                b.meta = b.meta.by(nj);
                File(Kind::Bytes(b))
            }
            Kind::Tree(t) => File(Kind::Tree(t.with_meta(t.meta().clone().by(nj)))),
        }
    }

    fn meta(&self) -> &Meta {
        match &self.0 {
            Kind::Bytes(b) => &b.meta,
            Kind::Tree(t) => t.meta(),
        }
    }

    /// The File as [`Bytes`], if it is one. Go: the type assertion
    /// `f.(Bytes)`, after normalize.
    pub(crate) fn as_bytes(&self) -> Option<&Bytes> {
        match &self.0 {
            Kind::Bytes(b) => Some(b),
            Kind::Tree(_) => None,
        }
    }

    /// The File as a [`Tree`] of T, if it is one. Go: the type assertion
    /// `f.(Tree[T])`, after normalize.
    pub(crate) fn as_tree<T: 'static>(&self) -> Option<&Tree<T>> {
        match &self.0 {
            Kind::Bytes(_) => None,
            Kind::Tree(t) => t.as_any().downcast_ref::<Tree<T>>(),
        }
    }
}

impl From<Bytes> for File {
    fn from(b: Bytes) -> File {
        File(Kind::Bytes(b))
    }
}

impl<T: Send + Sync + 'static> From<Tree<T>> for File {
    fn from(t: Tree<T>) -> File {
        File(Kind::Tree(Arc::new(t)))
    }
}

impl fmt::Debug for File {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match &self.0 {
            Kind::Bytes(b) => b.fmt(f),
            Kind::Tree(t) => f
                .debug_struct("Tree")
                .field("type", &t.tree_type().to_string())
                .field("path", &t.meta().path)
                .field("from", &jennystack(&t.meta().from))
                .finish_non_exhaustive(),
        }
    }
}

/// TreeOf returns the value of f if f is a [`Tree`] of T, and `None`
/// otherwise. Go: TreeOf, which returns the zero T and false where this
/// returns `None`.
pub fn tree_of<T: 'static>(f: &File) -> Option<&T> {
    f.as_tree::<T>().map(Tree::value)
}

/// BytesOf returns the data of f if f is a [`Bytes`], and `None` otherwise.
/// It doesn't render a [`Tree`]: call [`File::render`] for any File's
/// content as bytes. Go: BytesOf, which returns nil and false where this
/// returns `None`.
pub fn bytes_of(f: &File) -> Option<&[u8]> {
    f.as_bytes().map(Bytes::data)
}

/// Move returns a copy of f at path p, with its content, kind and From
/// unchanged. Unlike rebuilding the file with [`new_file`], it doesn't
/// render a [`Tree`]. Go: Move, which returns nil for a nil f, which a Rust
/// File cannot be.
pub fn r#move(f: File, p: &str) -> File {
    f.with_path(|_| p.to_owned())
}

/// meta is the path and provenance every File has.
#[derive(Clone, Default)]
pub(crate) struct Meta {
    pub(crate) path: String,
    pub(crate) from: Vec<Arc<dyn NamedJenny>>,
}

impl Meta {
    /// Go: meta.Validate, whose rules [`File::validate`] gives.
    pub(crate) fn validate(&self) -> Result<(), Error> {
        if self.path.is_empty() {
            return Err(Error::new("File paths must not be empty"));
        }
        check_path(&self.path)?;
        if self.from.is_empty() {
            return Err(Error::new(format!(
                "{}: File must have at least one From jenny",
                self.path
            )));
        }
        Ok(())
    }

    pub(crate) fn with_path(mut self, f: impl FnOnce(&str) -> String) -> Meta {
        self.path = f(&self.path);
        self
    }

    fn by(mut self, nj: Arc<dyn NamedJenny>) -> Meta {
        self.from.insert(0, nj);
        self
    }
}

/// prefixer returns a func that places a path beneath dir.
pub(crate) fn prefixer(dir: &str) -> impl Fn(&str) -> String + '_ {
    move |p| path_join(dir, p)
}

/// NewFile returns a [`Bytes`] file at path with the given data.
pub fn new_file(
    path: impl Into<String>,
    data: impl Into<Vec<u8>>,
    from: &[Arc<dyn NamedJenny>],
) -> Bytes {
    Bytes {
        meta: Meta {
            path: path.into(),
            from: from.to_vec(),
        },
        data: data.into(),
        rendered_from: None,
    }
}

/// Bytes is a File whose content is a byte slice. Make one with
/// [`new_file`].
///
/// The default Bytes has an empty path, and is invalid: `None` is the only
/// "no file".
#[derive(Clone, Default)]
pub struct Bytes {
    pub(crate) meta: Meta,

    pub(crate) data: Vec<u8>,

    /// renderedFrom is the type of the Tree these bytes were rendered from,
    /// if any, so that a TreeMapper for that Tree can report that a
    /// BytesMapper ran before it. It's provenance, not a copy of the tree.
    pub(crate) rendered_from: Option<TreeType>,
}

/// toBytes returns f as Bytes, rendering it if it's a Tree, and recording
/// which kind of Tree it was rendered from.
pub(crate) fn to_bytes(f: &File) -> Result<Bytes, Error> {
    match &f.0 {
        Kind::Bytes(b) => Ok(b.clone()),
        Kind::Tree(t) => {
            let data = t.render()?;
            Ok(Bytes {
                meta: t.meta().clone(),
                data,
                rendered_from: Some(t.tree_type()),
            })
        }
    }
}

impl Bytes {
    /// Data returns the file's contents.
    pub fn data(&self) -> &[u8] {
        &self.data
    }

    /// Render implements [`File::render`]. It returns Data, and never fails.
    pub fn render(&self) -> Result<Vec<u8>, Error> {
        Ok(self.data.clone())
    }

    /// Validate implements [`File::validate`].
    pub fn validate(&self) -> Result<(), Error> {
        self.meta.validate()
    }

    /// Path implements [`File::path`].
    pub fn path(&self) -> &str {
        &self.meta.path
    }

    /// From implements [`File::from`].
    #[allow(clippy::wrong_self_convention)] // Go: From
    pub fn from(&self) -> &[Arc<dyn NamedJenny>] {
        &self.meta.from
    }

    /// FromString implements [`File::from_string`].
    #[allow(clippy::wrong_self_convention)] // Go: FromString
    pub fn from_string(&self) -> String {
        jennystack(&self.meta.from)
    }
}

impl fmt::Debug for Bytes {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Bytes")
            .field("path", &self.meta.path)
            .field("from", &jennystack(&self.meta.from))
            .field("data", &String::from_utf8_lossy(&self.data))
            .finish()
    }
}

/// Files is a set of File objects.
///
/// A Files is invalid (per [`Files::validate`]) if it contains a File that
/// doesn't [`File::validate`], or more than one File having the same
/// [`File::path`] (note: this is case-insensitive). Go's Files may also hold
/// a nil File, which is invalid; a Rust one cannot.
///
/// These invariants are internally enforced by [`FS`](crate::FS).
///
/// Go's Files is a slice type; this one is a `Vec` of Files, which it
/// dereferences to.
#[derive(Clone, Debug, Default)]
pub struct Files(pub Vec<File>);

impl Files {
    /// Validate checks every File with [`File::validate`], and checks that
    /// no two Files have paths that are equal, ignoring case. All problems
    /// found are returned together.
    ///
    /// Go reports the paths shared by several Files in the random order of
    /// a map; here they are in the order of the first File at each.
    pub fn validate(&self) -> Result<(), Error> {
        validate_files(&self.0)
    }
}

/// The From stacks of the Files at one path.
type Froms<'f> = Vec<&'f [Arc<dyn NamedJenny>]>;

/// Go: Files.Validate, of a slice of Files.
pub(crate) fn validate_files(fl: &[File]) -> Result<(), Error> {
    let mut errs = Vec::new();

    let mut paths: Vec<(String, Froms<'_>)> = Vec::new();
    let mut index: HashMap<String, usize> = HashMap::new();
    for f in fl {
        if let Err(err) = f.validate() {
            errs.push(err);
            continue;
        }
        let normalized_path = to_lower(f.path());
        let i = *index.entry(normalized_path.clone()).or_insert_with(|| {
            paths.push((normalized_path, Vec::new()));
            paths.len() - 1
        });
        paths[i].1.push(f.from());
    }
    for (path, froms) in &paths {
        if froms.len() > 1 {
            let fstr: Vec<String> = froms
                .iter()
                .map(|from| format!("'{}'", jennystack(from)))
                .collect();
            errs.push(Error::new(format!(
                "multiple files at path {path} from jennies: {}",
                fstr.join(", ")
            )));
        }
    }

    match Error::join(errs) {
        Some(err) => Err(err),
        None => Ok(()),
    }
}

impl Deref for Files {
    type Target = Vec<File>;

    fn deref(&self) -> &Vec<File> {
        &self.0
    }
}

impl DerefMut for Files {
    fn deref_mut(&mut self) -> &mut Vec<File> {
        &mut self.0
    }
}

impl From<Vec<File>> for Files {
    fn from(v: Vec<File>) -> Files {
        Files(v)
    }
}

impl FromIterator<File> for Files {
    fn from_iter<T: IntoIterator<Item = File>>(iter: T) -> Files {
        Files(iter.into_iter().collect())
    }
}

impl Extend<File> for Files {
    fn extend<T: IntoIterator<Item = File>>(&mut self, iter: T) {
        self.0.extend(iter);
    }
}

impl IntoIterator for Files {
    type Item = File;
    type IntoIter = std::vec::IntoIter<File>;

    fn into_iter(self) -> Self::IntoIter {
        self.0.into_iter()
    }
}

impl<'a> IntoIterator for &'a Files {
    type Item = &'a File;
    type IntoIter = std::slice::Iter<'a, File>;

    fn into_iter(self) -> Self::IntoIter {
        self.0.iter()
    }
}
