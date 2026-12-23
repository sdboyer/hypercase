//! Helpers for hypercase's unit tests, such as Go's `t.TempDir`.

use std::path::Path;
use std::sync::atomic::{AtomicUsize, Ordering};

use jenny::fs::{Fs, Step, walk_dir};

/// A new, empty directory, removed when dropped. Go: `t.TempDir`, with
/// symlinks in its path resolved, as the tests that compare paths resolve
/// them.
pub(crate) struct TempDir(String);

impl TempDir {
    pub(crate) fn new() -> TempDir {
        static N: AtomicUsize = AtomicUsize::new(0);
        let n = N.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!("hypercase-test-{}-{n}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("create the temporary directory");
        let dir = std::fs::canonicalize(&dir).expect("canonicalize the temporary directory");
        TempDir(dir.to_str().expect("a UTF-8 path").to_owned())
    }

    /// The directory's path.
    pub(crate) fn path(&self) -> &str {
        &self.0
    }

    /// The path of the slash path `name` in the directory.
    pub(crate) fn join(&self, name: &str) -> String {
        Path::new(&self.0)
            .join(name)
            .to_str()
            .expect("a UTF-8 path")
            .to_owned()
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// Go: os.WriteFile of `data` to `name`, mode 0644, after os.MkdirAll of
/// its directory.
pub(crate) fn write(name: &str, data: &[u8]) {
    if let Some(dir) = Path::new(name).parent() {
        std::fs::create_dir_all(dir).expect("create the file's directory");
    }
    std::fs::write(name, data).expect("write the file");
}

/// Go: os.MkdirAll of `dir`, mode 0755.
pub(crate) fn mkdir_all(dir: &str) {
    std::fs::create_dir_all(dir).expect("create the directory");
}

/// Go: filepath.EvalSymlinks, which the tests expect to succeed.
pub(crate) fn eval(p: &str) -> String {
    std::fs::canonicalize(p)
        .expect("resolve the path's symlinks")
        .to_str()
        .expect("a UTF-8 path")
        .to_owned()
}

/// Go: fstest.TestFS, which is not ported, as far as it checks that the
/// expected files are found: walking the file system from "." finds each,
/// each can be stated as the walk lists it, a file reads as many bytes as
/// it states, and each directory lists its entries sorted. It also checks
/// that the walk finds no other file, which Go's checks only when it
/// expects none.
pub(crate) fn test_fs(fsys: &dyn Fs, expected: &[&str]) -> Result<(), String> {
    let mut found = Vec::new();
    walk_dir(fsys, ".", &mut |path, d, err| {
        if let Some(err) = err {
            return Err(err);
        }
        let d = d.expect("an entry");
        let info = fsys.stat(path)?;
        if info.is_dir() != d.is_dir()
            || info.name() != d.name()
            || info.mode() != d.type_bits() | info.mode().perm()
        {
            return Err(jenny::Error::new(format!(
                "{path}: stat gives {info:?}, read_dir {d:?}"
            )));
        }
        if d.is_dir() {
            let names: Vec<String> = fsys
                .read_dir(path)?
                .iter()
                .map(|e| e.name().to_owned())
                .collect();
            if !names.is_sorted() {
                return Err(jenny::Error::new(format!(
                    "{path}: read_dir gives {names:?}"
                )));
            }
        } else {
            let data = fsys.read_file(path)?;
            if data.len() as i64 != info.size() {
                return Err(jenny::Error::new(format!(
                    "{path}: read {} bytes, stat gives {}",
                    data.len(),
                    info.size()
                )));
            }
            found.push(path.to_owned());
        }
        Ok(Step::Continue)
    })
    .map_err(|err| err.to_string())?;
    let mut want: Vec<&str> = expected.to_vec();
    want.sort();
    if found != want {
        return Err(format!("found the files {found:?}, want {want:?}"));
    }
    Ok(())
}

/// The corpus root `s`, which the test states. Go: mustRoot.
pub(crate) fn must_root(s: &str) -> crate::internal::root::CorpusRoot {
    crate::internal::root::parse_corpus_root(s).expect("the test states a corpus root")
}
