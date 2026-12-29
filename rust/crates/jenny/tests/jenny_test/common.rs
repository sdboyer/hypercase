// Ported from github.com/sdboyer/jenny/jenny_test.go, tree_test.go and
// fs_test.go (0b7b485): the helpers and fixtures the tests share.
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

use std::any::type_name;
use std::collections::BTreeMap;
use std::error::Error as _;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use jenny::{
    Builder, Error, FS, File, Files, Jenny, NamedJenny, bytes_of, new_file, new_fs, tree_of,
};

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Group {
    pub name: String,
    pub types: Vec<Type>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Type {
    pub name: String,
}

pub fn typ(name: &str) -> Type {
    Type {
        name: name.to_owned(),
    }
}

/// paths returns the Path of each File, in order.
pub fn paths(fl: &[File]) -> Vec<String> {
    fl.iter().map(|f| f.path().to_owned()).collect()
}

/// contents returns a map of path to rendered content.
pub fn contents(fl: &[File]) -> BTreeMap<String, String> {
    fl.iter()
        .map(|f| {
            let data = f.render().expect("render");
            (
                f.path().to_owned(),
                String::from_utf8(data).expect("UTF-8 content"),
            )
        })
        .collect()
}

/// A map of path to content. Go: a map[string]string literal.
pub fn strmap(pairs: &[(&str, &str)]) -> BTreeMap<String, String> {
    pairs
        .iter()
        .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
        .collect()
}

/// The name of a [`jenny::Tree`] of T, as jenny's errors give it. Go: the
/// `%T` and `%v` of a `jenny.Tree[T]`.
pub fn tree_name<T>() -> String {
    format!("jenny::Tree<{}>", type_name::<T>())
}

/// The kind of f, as Go's `%T` gives it: Bytes, or a Tree of one of the
/// tests' value types.
fn kind(f: &File) -> String {
    if bytes_of(f).is_some() {
        "jenny::Bytes".to_owned()
    } else if tree_of::<Words>(f).is_some() {
        tree_name::<Words>()
    } else if tree_of::<i64>(f).is_some() {
        tree_name::<i64>()
    } else {
        panic!("{}: a Tree of a type describe doesn't know", f.path())
    }
}

/// describe returns, in order, each File's path, From, kind and rendered
/// content, for comparing Files that hold private fields.
pub fn describe(fl: &[File]) -> Vec<String> {
    let c = contents(fl);
    fl.iter()
        .map(|f| {
            format!(
                "{} ({}) {} {}",
                f.path(),
                f.from_string(),
                kind(f),
                quote(&c[f.path()])
            )
        })
        .collect()
}

pub fn must_gen<I>(j: &Jenny<'_, I>, r#in: &[I]) -> Files {
    match j.generate(r#in) {
        Ok(fl) => fl,
        Err(err) => panic!("unexpected error: {err}"),
    }
}

pub fn ty() -> Builder<'static, Type> {
    jenny::r#for([jenny::input_name(|t: &Type| t.name.clone())])
}

pub fn o2o(t: &Type) -> Result<Option<File>, Error> {
    Ok(Some(
        new_file(format!("{}.o2o", t.name), t.name.as_str(), &[]).into(),
    ))
}

pub fn o2m(t: &Type) -> Result<Files, Error> {
    Ok(Files(vec![
        new_file(format!("{}.o2m.1", t.name), t.name.as_str(), &[]).into(),
        new_file(format!("{}.o2m.2", t.name), t.name.as_str(), &[]).into(),
    ]))
}

pub fn m2o(ts: &[Type]) -> Result<Option<File>, Error> {
    let names: Vec<&str> = ts.iter().map(|t| t.name.as_str()).collect();
    Ok(Some(new_file("index.m2o", names.join(","), &[]).into()))
}

pub fn m2m(ts: &[Type]) -> Result<Files, Error> {
    Ok(ts
        .iter()
        .map(|t| -> File { new_file(format!("{}.m2m", t.name), t.name.as_str(), &[]).into() })
        .collect())
}

pub fn ab() -> Vec<Type> {
    vec![typ("a"), typ("b")]
}

/// A one-input generator func that makes no file.
pub fn nothing<I>(_: &I) -> Result<Option<File>, Error> {
    Ok(None)
}

/// words is a stand-in for an AST: a value that renders to bytes.
#[derive(Clone, Debug, PartialEq)]
pub struct Words(pub Vec<String>);

pub fn words(ws: &[&str]) -> Words {
    Words(ws.iter().map(|w| (*w).to_owned()).collect())
}

pub fn render_words(w: &Words) -> Result<Vec<u8>, Error> {
    Ok(w.0.join(" ").into_bytes())
}

/// A jenny's name in a File's From. Go: src.
pub struct Src(String);

impl NamedJenny for Src {
    fn jenny_name(&self) -> String {
        self.0.clone()
    }
}

pub fn src(s: &str) -> Arc<dyn NamedJenny> {
    Arc::new(Src(s.to_owned()))
}

pub fn fs_with(fl: &[File]) -> FS {
    let mut jfs = new_fs();
    if let Err(err) = jfs.add(fl) {
        panic!("{err}");
    }
    jfs
}

/// A new, empty directory, removed when dropped. Go: `t.TempDir`.
pub struct TempDir(PathBuf);

impl TempDir {
    pub fn new() -> TempDir {
        static N: AtomicUsize = AtomicUsize::new(0);
        let n = N.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!("jenny-test-{}-{n}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("create the temporary directory");
        TempDir(std::fs::canonicalize(&dir).expect("canonicalize the temporary directory"))
    }

    pub fn path(&self) -> &str {
        self.0.to_str().expect("a UTF-8 path")
    }

    /// The path of name in the directory.
    pub fn join(&self, name: &str) -> String {
        self.0.join(name).to_str().expect("a UTF-8 path").to_owned()
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// Whether err is target itself, or wraps it, directly or through the
/// sources of errors of types of their own. Go: `errors.Is` of an error
/// that is compared by identity.
pub fn is(err: &Error, target: &Error) -> bool {
    if err.same(target) || err.wrapped().iter().any(|e| is(e, target)) {
        return true;
    }
    let mut source = err.source();
    while let Some(e) = source {
        if let Some(e) = e.downcast_ref::<Error>() {
            return is(e, target);
        }
        source = e.source();
    }
    false
}

/// s quoted as Go's `%q` quotes it. The tests quote only ASCII text, so
/// this escapes as Go does for ASCII, and refuses any other text.
pub fn quote(s: &str) -> String {
    assert!(s.is_ascii(), "quote: {s:?} is not ASCII");
    let mut out = String::from('"');
    for b in s.bytes() {
        match b {
            b'"' | b'\\' => {
                out.push('\\');
                out.push(b as char);
            }
            0x07 => out.push_str("\\a"),
            0x08 => out.push_str("\\b"),
            0x0c => out.push_str("\\f"),
            b'\n' => out.push_str("\\n"),
            b'\r' => out.push_str("\\r"),
            b'\t' => out.push_str("\\t"),
            0x0b => out.push_str("\\v"),
            0x20..=0x7e => out.push(b as char),
            _ => out.push_str(&format!("\\x{b:02x}")),
        }
    }
    out.push('"');
    out
}
