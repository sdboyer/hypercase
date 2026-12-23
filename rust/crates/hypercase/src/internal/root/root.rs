// Ported from github.com/sdboyer/hypercase/internal/root/root.go (14b8f25f).
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

use std::collections::BTreeSet;
use std::error::Error as StdError;
use std::fmt;

use jenny::fs::{Fs, valid_path};
use jenny::quote::{quote, quote_bytes};
use serde::{Deserialize, Deserializer, Serialize, Serializer};

use crate::archive::{CHECKS_DIR, LOCK_FILE};
use crate::internal::osfs;
use crate::toolchain::{
    IGNORED_DIRS, IGNORED_PREFIXES, MANIFEST, NESTED_WHY, ROOT, TEST_FILES, TEST_PATH, TEST_TABLE,
    WORKSPACE, WORKSPACE_TABLE,
};

/// The directory, in a package's directory and in a corpus root, of
/// hypercase's files there.
const TESTDATA: &str = "testdata";

/// Whether `dir`, a slash path in `fsys`, has a manifest: its
/// [`MANIFEST`](crate::toolchain::MANIFEST) exists and is no directory.
fn has_manifest(fsys: &dyn Fs, dir: &str) -> bool {
    fsys.stat(&jenny::fs::join(&[dir, MANIFEST.rust]))
        .is_ok_and(|fi| !fi.is_dir())
}

/// Whether `dir`, a slash path in `fsys`, is a workspace's root: it has a
/// manifest, by [`has_manifest`], and the manifest has a
/// [`WORKSPACE_TABLE`](crate::toolchain::WORKSPACE_TABLE). Below the
/// workspace root, such a directory is a nested workspace. A manifest that
/// exists and can't be read is an error. Go: IsModule, whose go.mod need
/// only exist and be no directory, as every go.mod is a module's root, so
/// it reads none.
pub fn is_workspace(fsys: &dyn Fs, dir: &str) -> Result<bool, jenny::Error> {
    if !has_manifest(fsys, dir) {
        return Ok(false);
    }
    let data = fsys.read_file(&jenny::fs::join(&[dir, MANIFEST.rust]))?;
    Ok(has_workspace_table(&data))
}

/// Whether `dir`, on disk, is a workspace's root, by [`is_workspace`]. Go:
/// IsModuleDir.
pub fn is_workspace_dir(dir: &str) -> Result<bool, jenny::Error> {
    is_workspace(&osfs::dir_fs(dir), ".")
}

/// The workspace root of `dir`, a slash path in `fsys`: the nearest
/// directory, from `dir` upward, that is a workspace's root, by
/// [`is_workspace`], or else the nearest that has a manifest that exists
/// and is no directory. It is `None` where there is neither, and an error
/// where [`is_workspace`] gives one. Go: FindModule, the nearest directory
/// whose go.mod exists and is no directory.
pub fn find_workspace(fsys: &dyn Fs, dir: &str) -> Result<Option<String>, jenny::Error> {
    let mut nearest = None;
    let mut d = dir.to_owned();
    loop {
        if has_manifest(fsys, &d) {
            if is_workspace(fsys, &d)? {
                return Ok(Some(d));
            }
            nearest.get_or_insert_with(|| d.clone());
        }
        if d == "." {
            return Ok(nearest);
        }
        d = jenny::fs::dir(&d);
    }
}

/// The workspace root of `dir`, on disk: [`find_workspace`] over the
/// volume's root, so the disk and a tree share it. The workspace root is
/// an absolute path. Go: Module.
pub fn workspace(dir: &str) -> Result<String, jenny::Error> {
    let dir = osfs::abs(dir)?;
    // Go's filepath.VolumeName is empty on Unix.
    let top = "/";
    let rel = osfs::rel(top, &dir)?;
    match find_workspace(&osfs::dir_fs(top), &rel)? {
        Some(m) => Ok(jenny::fs::join(&[top, &m])),
        None => Err(jenny::Error::new(format!(
            "no {} in {dir} or any directory above it",
            MANIFEST.rust
        ))),
    }
}

/// Whether a manifest's bytes declare its
/// [`WORKSPACE_TABLE`](crate::toolchain::WORKSPACE_TABLE): a table header
/// whose first key is `workspace`, as `[workspace]` or
/// `[workspace.dependencies]`, or a key of the root table whose first part
/// is `workspace`, as `workspace = { members = [] }` or
/// `workspace.members = []`. Go has no counterpart: every go.mod is a
/// module's root.
///
/// It reads the manifest's lines, not its whole TOML: a line inside a
/// multi-line string that reads as such a header or key is read as one.
pub fn has_workspace_table(manifest: &[u8]) -> bool {
    let text = String::from_utf8_lossy(manifest);
    let mut root_table = true;
    for line in text.lines() {
        let line = line.trim_start_matches([' ', '\t']);
        if let Some(header) = line.strip_prefix('[') {
            root_table = false;
            let header = header.strip_prefix('[').unwrap_or(header);
            if first_key(header) == Some(WORKSPACE_TABLE) {
                return true;
            }
        } else if root_table && first_key(line) == Some(WORKSPACE_TABLE) {
            let after = line[key_len(line)..].trim_start_matches([' ', '\t']);
            if after.starts_with('.') || after.starts_with('=') {
                return true;
            }
        }
    }
    false
}

/// The paths that a manifest's [`TEST_TABLE`] tables give, by their
/// [`TEST_PATH`] keys, to the files of their test targets, in the
/// manifest's order and as they are written, relative to the package's
/// directory: a `[[test]]` header starts such a table, and any other header
/// ends it. Go has no counterpart: a Go package's tests are its `_test.go`
/// files.
///
/// It reads the manifest's lines, not its whole TOML, as
/// [`has_workspace_table`] does: a line inside a multi-line string that
/// reads as such a header or key is read as one, and a test target given
/// in an inline table isn't read. A path is read to its next quote, with
/// no escape undone. It reads no `autotests` key, so a manifest that
/// turns off the targets of its tests directory still has them, as Go reads
/// no build constraints.
pub fn test_paths(manifest: &[u8]) -> Vec<String> {
    let text = String::from_utf8_lossy(manifest);
    let mut in_test = false;
    let mut paths = Vec::new();
    for line in text.lines() {
        let line = line.trim_start_matches([' ', '\t']);
        if let Some(header) = line.strip_prefix('[') {
            in_test = header.strip_prefix('[').is_some_and(|h| {
                let h = h.trim_start_matches([' ', '\t']);
                first_key(h) == Some(TEST_TABLE)
                    && h[key_len(h)..]
                        .trim_start_matches([' ', '\t'])
                        .starts_with("]]")
            });
        } else if in_test && first_key(line) == Some(TEST_PATH) {
            let value = line[key_len(line)..]
                .trim_start_matches([' ', '\t'])
                .strip_prefix('=')
                .map(|v| v.trim_start_matches([' ', '\t']));
            if let Some(p) = value.and_then(quoted) {
                paths.push(p.to_owned());
            }
        }
    }
    paths
}

/// The test file patterns of a package whose manifest is `manifest`, as
/// its registry records them, sorted, each once: those of
/// [`TEST_FILES`](crate::toolchain::TEST_FILES), and the path each
/// [`TEST_TABLE`] table gives, by [`test_paths`], cleaned, with each meta
/// character of Go's path.Match escaped, so that it matches only itself. A
/// path that is absolute, or that leaves the package's directory, names no
/// file under it, where a reader matches the patterns, so it is refused,
/// as an [`OutsideTestError`]. A path that names the directory itself
/// names no file, and is left out. Go has no counterpart: a Go package's
/// are root.TestFiles alone.
pub fn test_files(manifest: &[u8]) -> Result<Vec<String>, OutsideTestError> {
    let mut ps: BTreeSet<String> = TEST_FILES.rust.iter().map(|p| p.to_string()).collect();
    for path in test_paths(manifest) {
        let p = jenny::fs::clean(&path);
        if jenny::fs::is_abs(&p) || !valid_path(&p) {
            return Err(OutsideTestError { path });
        }
        if p == "." {
            continue;
        }
        let mut escaped = String::with_capacity(p.len());
        for c in p.chars() {
            if matches!(c, '*' | '?' | '[' | '\\') {
                escaped.push('\\');
            }
            escaped.push(c);
        }
        ps.insert(escaped);
    }
    Ok(ps.into_iter().collect())
}

/// Why [`test_files`] refuses a manifest: a [`TEST_TABLE`] table gives its
/// target a path that names no file inside the package's directory, as a
/// path relative to it. A reader matches a registry's test file patterns
/// under its package's directory, so no pattern the registry records could
/// match the target's file. Go has no counterpart: go test compiles only
/// the files in a package's directory.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OutsideTestError {
    /// The path, as the manifest writes it.
    pub path: String,
}

impl fmt::Display for OutsideTestError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "a [[{TEST_TABLE}]] target's {TEST_PATH} is {}, which is no relative path inside the package's directory",
            quote(&self.path)
        )
    }
}

impl StdError for OutsideTestError {}

/// The text of the string that `s` starts with, between its quotes, basic
/// or literal, read to the closing quote.
fn quoted(s: &str) -> Option<&str> {
    let q = s.chars().next().filter(|&c| c == '"' || c == '\'')?;
    let rest = &s[1..];
    rest.find(q).map(|i| &rest[..i])
}

/// The first part of the dotted key that `s` starts with, after any space:
/// a bare key, or a quoted one, as its text between the quotes.
fn first_key(s: &str) -> Option<&str> {
    let s = s.trim_start_matches([' ', '\t']);
    let n = key_len(s);
    let key = &s[..n];
    match key.as_bytes().first()? {
        b'"' | b'\'' => key.get(1..key.len().checked_sub(1)?),
        _ => Some(key),
    }
}

/// The length of the first part of the dotted key that `s` starts with: a
/// bare key's letters, digits, hyphens and underscores, or a quoted key,
/// its quotes included. A quoted key holding an escape is read to the
/// escaped quote, which no manifest's workspace key holds.
fn key_len(s: &str) -> usize {
    let b = s.as_bytes();
    match b.first() {
        Some(&q @ (b'"' | b'\'')) => match b[1..].iter().position(|&c| c == q) {
            Some(i) => i + 2,
            None => 0,
        },
        _ => b
            .iter()
            .take_while(|&&c| c.is_ascii_alphanumeric() || c == b'-' || c == b'_')
            .count(),
    }
}

/// `target` relative to `base`, with slashes; `target` itself, with
/// slashes, when it can't be made relative.
pub fn rel(base: &str, target: &str) -> String {
    // Go's filepath.ToSlash, the identity on Unix.
    match osfs::rel(base, target) {
        Ok(r) => r,
        Err(_) => target.to_owned(),
    }
}

/// Whether a run registers no package in a directory of this name for its
/// start: one whose name starts with one of
/// [`IGNORED_PREFIXES`](crate::toolchain::IGNORED_PREFIXES). Go: Ignored,
/// of a name that starts with . or _.
pub fn ignored(name: &str) -> bool {
    IGNORED_PREFIXES.rust.iter().any(|p| name.starts_with(p))
}

/// Why a run registers no package in a directory of this name below the
/// workspace root, or `None` where it does: one that
/// [`IGNORED_DIRS`](crate::toolchain::IGNORED_DIRS) names, or one whose
/// name starts with one of
/// [`IGNORED_PREFIXES`](crate::toolchain::IGNORED_PREFIXES). Go: skipped,
/// where go test ./... is what skips it.
fn skipped(name: &str) -> Option<String> {
    if IGNORED_DIRS.rust.contains(&name) {
        return Some(format!("it skips each directory named {name}"));
    }
    if ignored(name) {
        return Some(format!(
            "it skips each directory whose name starts with {}",
            IGNORED_PREFIXES.rust.join(" or ")
        ));
    }
    None
}

/// Whether `name` is that of the directory, in a package's directory and
/// in a corpus root, of hypercase's files there. Go: IsTestdata.
pub fn is_testdata(name: &str) -> bool {
    name == TESTDATA
}

/// `rel`, a slash path relative to a package's directory or a corpus root,
/// below its `testdata/`, or `None` where it isn't below it. Go:
/// CutTestdata.
pub fn cut_testdata(rel: &str) -> Option<&str> {
    rel.strip_prefix(TESTDATA)?.strip_prefix('/')
}

/// The `testdata/` of `dir`, on disk: what [`Pkg::testdata`] and
/// [`CorpusRoot::testdata`] give, below `dir` itself. It is for a caller
/// that has a corpus root's directory, or a package's, and not yet its
/// workspace. Go: TestdataIn.
pub fn testdata_in(dir: &str) -> String {
    jenny::fs::join(&[dir, TESTDATA])
}

/// The lock of the corpus root `dir`, on disk: what [`CorpusRoot::lock`]
/// gives, below `dir` itself. It is for a caller that has a corpus root's
/// directory and not its workspace. Go: LockIn.
pub fn lock_in(dir: &str) -> String {
    jenny::fs::join(&[dir, TESTDATA, LOCK_FILE])
}

/// A package's directory: the directory of a registry's `testdata/`, which
/// the registry records as its harness's path, whether or not it has a
/// manifest. Only [`packages`], [`package_of`], [`walked`], [`parse_pkg`]
/// and decoding make one. The default Pkg is none. Go: Pkg.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Pkg {
    /// A slash path from the workspace root, `.` for the root package.
    dir: String,
}

/// The package directory `s`, a slash path from the workspace root that
/// [`valid_path`](jenny::fs::valid_path) accepts, or why it is none. Go:
/// ParsePkg.
pub fn parse_pkg(s: &str) -> Result<Pkg, jenny::Error> {
    if !valid_path(s) {
        return Err(jenny::Error::new(format!(
            "{} is no slash path from the {}, such as internal/registry",
            quote(s),
            ROOT.rust
        )));
    }
    Ok(Pkg { dir: s.to_owned() })
}

/// The package's directory, a slash path from the workspace root. Go:
/// MarshalText.
impl Serialize for Pkg {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(&self.dir)
    }
}

/// The package directory a string names, by [`parse_pkg`]; a string that
/// names none is refused. Null decodes as none, the default Pkg, as Go's
/// decoding leaves a Pkg it reads null into. Go: UnmarshalText.
impl<'de> Deserialize<'de> for Pkg {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Pkg, D::Error> {
        match Option::<String>::deserialize(d)? {
            None => Ok(Pkg::default()),
            Some(s) => parse_pkg(&s).map_err(serde::de::Error::custom),
        }
    }
}

impl Pkg {
    /// The package's directory, a slash path from the workspace root: `.`
    /// for the workspace's root package.
    pub fn dir(&self) -> &str {
        &self.dir
    }

    /// The package's `testdata/`, a slash path from the workspace root.
    pub fn testdata(&self) -> String {
        jenny::fs::join(&[&self.dir, TESTDATA])
    }

    /// The directory of the package's findings, its `testdata/checks/`, a
    /// slash path from the workspace root.
    pub fn findings(&self) -> String {
        jenny::fs::join(&[&self.dir, TESTDATA, CHECKS_DIR])
    }
}

/// The directories of the workspace whose root is `fsys`'s root where a
/// registry may sit, in lexical order, and the walk's error, which ends
/// it: every directory under the workspace root but those named
/// `testdata` and those whose names start with `.`, whatever language's
/// toolchain runs tests there. It is the walk of every reader of
/// registries, which knows no language: it goes into the directories a
/// toolchain skips, such as nested workspaces and build output, where a
/// registry that records another path than its own is a nested project's
/// or a copy, which the reader leaves out. It follows no symbolic link.
/// Go: Packages, which returns the packages found before an error with the
/// error.
pub fn packages(fsys: &dyn Fs) -> (Vec<Pkg>, Option<jenny::Error>) {
    let mut pkgs = Vec::new();
    let err = jenny::fs::walk_dir(fsys, ".", &mut |p, d, err| {
        if let Some(err) = err {
            return Err(err);
        }
        let d = d.expect("an entry the walk read");
        if !d.is_dir() {
            return Ok(jenny::fs::Step::Continue);
        }
        if p != "." && unwalked(d.name()).is_some() {
            return Ok(jenny::fs::Step::SkipDir);
        }
        pkgs.push(Pkg { dir: p.to_owned() });
        Ok(jenny::fs::Step::Continue)
    })
    .err();
    (pkgs, err)
}

/// Why [`packages`] doesn't go into a directory of this name below the
/// workspace root, or `None` where it does. Go: unwalked.
fn unwalked(name: &str) -> Option<&'static str> {
    if name == TESTDATA {
        return Some("it skips each directory named testdata");
    }
    if name.starts_with('.') {
        return Some("it skips each directory whose name starts with .");
    }
    None
}

/// A directory that [`packages`] doesn't go into, so no reader of
/// registries reads one there. Go: UnwalkedError.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UnwalkedError {
    /// The directory, a slash path from the workspace root.
    pub dir: String,
    /// The directory the walk skips: `dir`, or one above it.
    pub skip: String,
    /// Why it skips `skip`.
    pub why: String,
}

impl UnwalkedError {
    /// The `testdata/` a package in the directory would have, a slash path
    /// from the workspace root.
    pub fn testdata(&self) -> String {
        jenny::fs::join(&[&self.dir, TESTDATA])
    }
}

/// Go: `*UnwalkedError`'s Error method.
impl fmt::Display for UnwalkedError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.skip == self.dir {
            return write!(
                f,
                "hypercase reads no registry in {}: {}",
                self.dir, self.why
            );
        }
        write!(
            f,
            "hypercase reads no registry in {}, or in {} below it: {}",
            self.skip, self.dir, self.why
        )
    }
}

impl StdError for UnwalkedError {}

impl From<UnwalkedError> for jenny::Error {
    fn from(e: UnwalkedError) -> jenny::Error {
        jenny::Error::typed(e)
    }
}

/// The package directory `dir`, a slash path from the workspace root, as
/// [`packages`] walks it, or an [`UnwalkedError`] where the walk doesn't go
/// into it. Go: Walked.
pub fn walked(dir: &str) -> Result<Pkg, jenny::Error> {
    if !valid_path(dir) {
        return Err(no_package_path(dir.as_bytes()));
    }
    if dir == "." {
        return Ok(Pkg {
            dir: dir.to_owned(),
        });
    }
    let elems: Vec<&str> = dir.split('/').collect();
    for (i, name) in elems.iter().enumerate() {
        if let Some(why) = unwalked(name) {
            return Err(UnwalkedError {
                dir: dir.to_owned(),
                skip: elems[..=i].join("/"),
                why: why.to_owned(),
            }
            .into());
        }
    }
    Ok(Pkg {
        dir: dir.to_owned(),
    })
}

/// A directory where a run registers no package, so [`package_of`]
/// refuses it as a package's. Go: SkippedError, which says go test ./...
/// skips it: cargo test --workspace runs a member wherever it is, so here
/// hypercase is what skips it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SkippedError {
    /// The directory, a slash path from the workspace root.
    pub dir: String,
    /// The directory hypercase skips: `dir`, or one above it.
    pub skip: String,
    /// Why it skips `skip`.
    pub why: String,
}

/// Go: `*SkippedError`'s Error method.
impl fmt::Display for SkippedError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.skip == self.dir {
            return write!(
                f,
                "hypercase registers no package in {}: {}",
                self.dir, self.why
            );
        }
        write!(
            f,
            "hypercase registers no package in {}, or in {} below it: {}",
            self.skip, self.dir, self.why
        )
    }
}

impl StdError for SkippedError {}

impl From<SkippedError> for jenny::Error {
    fn from(e: SkippedError) -> jenny::Error {
        jenny::Error::typed(e)
    }
}

/// The package directory `dir`, a slash path from the root of the
/// workspace whose root is `fsys`'s root, or a [`SkippedError`] where a run
/// registers no package: in or below a directory that
/// [`IGNORED_DIRS`](crate::toolchain::IGNORED_DIRS) names, or one whose
/// name starts with one of
/// [`IGNORED_PREFIXES`](crate::toolchain::IGNORED_PREFIXES), or a nested
/// workspace. [`packages`] goes into each of those but `testdata` and those
/// whose names start with `.`, so it is a Rust run's rule of where it
/// registers, which no reader applies. Go: PackageOf.
pub fn package_of(fsys: &dyn Fs, dir: &str) -> Result<Pkg, jenny::Error> {
    if !valid_path(dir) {
        return Err(no_package_path(dir.as_bytes()));
    }
    if dir == "." {
        return Ok(Pkg {
            dir: dir.to_owned(),
        });
    }
    let elems: Vec<&str> = dir.split('/').collect();
    for (i, name) in elems.iter().enumerate() {
        let p = elems[..=i].join("/");
        if let Some(why) = skipped(name) {
            return Err(SkippedError {
                dir: dir.to_owned(),
                skip: p,
                why,
            }
            .into());
        }
        if is_workspace(fsys, &p)? {
            return Err(SkippedError {
                dir: dir.to_owned(),
                skip: p,
                why: NESTED_WHY.rust.to_owned(),
            }
            .into());
        }
    }
    Ok(Pkg {
        dir: dir.to_owned(),
    })
}

/// Why `dir` is no package directory: it is no slash path from the
/// workspace root that [`valid_path`](jenny::fs::valid_path) accepts, or,
/// for a caller that has a directory's path as bytes, as git gives it,
/// no UTF-8, as Go's fs.ValidPath refuses. Go: PackageOf's refusal.
pub fn no_package_path(dir: &[u8]) -> jenny::Error {
    jenny::Error::new(format!(
        "{} is no slash path from the {}",
        quote_bytes(dir),
        ROOT.rust
    ))
}

/// A corpus root: the directory a package's tests read their inputs under,
/// as a slash path relative to the workspace root that
/// [`valid_path`](jenny::fs::valid_path) accepts, `.` for the workspace
/// root itself. Only [`parse_corpus_root`], [`CorpusRoot::workspace_root`]
/// and decoding make one. The default CorpusRoot is none. Go: CorpusRoot.
#[derive(Clone, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct CorpusRoot {
    dir: String,
}

/// The corpus root `s`, a slash path relative to the workspace root, or
/// why it is none. Go: ParseCorpusRoot.
pub fn parse_corpus_root(s: &str) -> Result<CorpusRoot, jenny::Error> {
    if !valid_path(s) {
        return Err(jenny::Error::new(format!(
            "the corpus root {} isn't a slash path relative to the {}, such as walkthrough/step05",
            quote(s),
            ROOT.rust
        )));
    }
    Ok(CorpusRoot { dir: s.to_owned() })
}

impl CorpusRoot {
    /// The corpus root that is the workspace root itself, `.`: a package's
    /// when it passes none to [`root`](crate::root()). Go: ModuleRoot.
    pub fn workspace_root() -> CorpusRoot {
        CorpusRoot {
            dir: ".".to_owned(),
        }
    }

    /// The corpus root's path relative to the workspace root, as a package
    /// passes it to [`root`](crate::root()): `.` for the workspace root
    /// itself. Go: String.
    pub fn as_str(&self) -> &str {
        &self.dir
    }

    /// The corpus root's `testdata/`, a slash path from the workspace root.
    pub fn testdata(&self) -> String {
        jenny::fs::join(&[&self.dir, TESTDATA])
    }

    /// The corpus root's lock, a slash path from the workspace root.
    pub fn lock(&self) -> String {
        jenny::fs::join(&[&self.dir, TESTDATA, LOCK_FILE])
    }

    /// The directory of a corpus, `testdata/<dir>/` under the corpus root,
    /// a slash path from the workspace root.
    pub fn corpus(&self, dir: &str) -> String {
        jenny::fs::join(&[&self.dir, TESTDATA, dir])
    }

    /// The path of an archive, `testdata/<corpus>/<name>.txtar` under the
    /// corpus root, a slash path from the workspace root.
    pub fn archive(&self, corpus: &str, name: &str) -> String {
        jenny::fs::join(&[&self.dir, TESTDATA, corpus, &archive_file(name)])
    }

    /// Joins the corpus root to its workspace, whose root is `fsys`'s root.
    /// It refuses, with a [`NestedError`], a corpus root that lies inside a
    /// workspace nested in that one: the nearest workspace root from the
    /// corpus root upward, by [`find_workspace`], is a nested workspace's,
    /// by [`is_workspace`]. The report, the view and strip read a corpus
    /// root's registries in the workspace it lies in, and the registries
    /// that record it are in another. Go: In.
    pub fn within(&self, fsys: &dyn Fs) -> Result<(), jenny::Error> {
        match find_workspace(fsys, &self.dir)? {
            Some(m) if m != "." && is_workspace(fsys, &m)? => Err(NestedError {
                root: self.clone(),
                nested: m,
            }
            .into()),
            _ => Ok(()),
        }
    }
}

/// Go: String.
impl fmt::Display for CorpusRoot {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.dir)
    }
}

/// The corpus root's path relative to the workspace root. Go: MarshalText.
impl Serialize for CorpusRoot {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(&self.dir)
    }
}

/// The corpus root a string names, by [`parse_corpus_root`]; a string that
/// names none is refused. Null decodes as none, the default CorpusRoot, as
/// Go's decoding leaves a CorpusRoot it reads null into. Go: UnmarshalText.
impl<'de> Deserialize<'de> for CorpusRoot {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<CorpusRoot, D::Error> {
        match Option::<String>::deserialize(d)? {
            None => Ok(CorpusRoot::default()),
            Some(s) => parse_corpus_root(&s).map_err(serde::de::Error::custom),
        }
    }
}

/// The extension of an archive's file name. Go: archiveExt.
const ARCHIVE_EXT: &str = ".txtar";

/// The file name of the archive named `name`: `<name>.txtar`. Go:
/// ArchiveFile.
pub fn archive_file(name: &str) -> String {
    format!("{name}{ARCHIVE_EXT}")
}

/// The name of the archive whose file is named `file`, the file's name less
/// `.txtar`, or `None` where `file` doesn't end in `.txtar`, as only an
/// archive's file does. Go: ArchiveName, whose `ok` is false where this is
/// `None`.
pub fn archive_name(file: &str) -> Option<&str> {
    file.strip_suffix(ARCHIVE_EXT)
}

/// A corpus root that lies inside a workspace nested in the workspace it is
/// relative to. Go: NestedError.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NestedError {
    pub root: CorpusRoot,
    /// The nested workspace's root, a slash path from the workspace root.
    pub nested: String,
}

/// Go: `*NestedError`'s Error method.
impl fmt::Display for NestedError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let w = WORKSPACE.rust;
        write!(
            f,
            "the corpus root {} lies inside the {w} at {}, nested in the {w} the corpus root is relative to",
            self.root, self.nested
        )
    }
}

impl StdError for NestedError {}

impl From<NestedError> for jenny::Error {
    fn from(e: NestedError) -> jenny::Error {
        jenny::Error::typed(e)
    }
}

/// The workspace root of a package in `dir`, on disk, whose corpus root is
/// `c`: the workspace root of `dir`, by [`workspace`]. It refuses `c`
/// where [`CorpusRoot::within`] does. Go: Find.
pub fn find(dir: &str, c: &CorpusRoot) -> Result<String, jenny::Error> {
    let m = workspace(dir)?;
    c.within(&osfs::dir_fs(&m))?;
    Ok(m)
}

#[cfg(test)]
mod root_test;
