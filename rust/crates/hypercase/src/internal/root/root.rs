// Ported from github.com/sdboyer/hypercase/internal/root/root.go (14b8f25f).
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

use std::cmp::Ordering;
use std::collections::BTreeSet;
use std::error::Error as StdError;
use std::fmt;

use jenny::fs::{Fs, valid_path};
use jenny::quote::{quote, quote_bytes};
use serde::{Deserialize, Deserializer, Serialize, Serializer};

use crate::archive::LOCK_FILE;
use crate::internal::osfs;
use crate::toolchain::{
    AUTOTESTS, EDITION, EDITION_2015, IGNORED_DIRS, IGNORED_PREFIXES, MANIFEST, NESTED_WHY,
    PACKAGE_TABLE, PACKAGE_WORKSPACE, ROOT, ROOT_MODIFIER, TEST_FILES, TEST_NAME, TEST_PATH,
    TEST_TABLE, WORKSPACE_TABLE,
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
    let (top, rel) = on_disk(dir)?;
    match find_workspace(&osfs::dir_fs(&top), &rel)? {
        Some(m) => Ok(jenny::fs::join(&[&top, &m])),
        None => Err(jenny::Error::new(format!(
            "no {} in {} or any directory above it",
            MANIFEST.rust,
            jenny::fs::join(&[&top, &rel])
        ))),
    }
}

/// `dir`, on disk, as the root of its volume, `top`, and its slash path
/// from there, `rel`, so that a reader of [`osfs::dir_fs`] of `top` reads
/// it and every directory above it. Go: OnDisk.
pub fn on_disk(dir: &str) -> Result<(String, String), jenny::Error> {
    let dir = osfs::abs(dir)?;
    // Go's filepath.VolumeName is empty on Unix.
    let top = "/".to_owned();
    let rel = osfs::rel(&top, &dir)?;
    Ok((top, rel))
}

/// The entry that makes a directory on disk the top of a git repository's
/// working tree, as git finds one: a directory, or a file, as a submodule's
/// or a linked worktree's is. Go: GitEntry.
pub const GIT_ENTRY: &str = ".git";

/// `dir`, on disk, as the top of the git repository it is in, `top`, and
/// its slash path from there, `rel`, so that a reader of [`osfs::dir_fs`]
/// of `top` reads what a reader of the repository's tree reads, and nothing
/// above it. The top is the nearest directory, from `dir` upward, with a
/// [`GIT_ENTRY`]. Where none has one, it is a [`NoRepoError`]: a
/// repository's registries are at its top, so a directory in none has none.
/// Go: RepoOnDisk.
pub fn repo_on_disk(dir: &str) -> Result<(String, String), jenny::Error> {
    let (vol, rel) = on_disk(dir)?;
    let mut d = rel.clone();
    loop {
        let top = jenny::fs::join(&[&vol, &d]);
        match osfs::lstat(&jenny::fs::join(&[&top, GIT_ENTRY])) {
            Ok(_) => {
                let rel = osfs::rel(&top, &jenny::fs::join(&[&vol, &rel]))?;
                return Ok((top, rel));
            }
            Err(err) if err.is_not_exist() => {}
            Err(err) => return Err(err),
        }
        if d == "." {
            return Err(NoRepoError {
                dir: jenny::fs::join(&[&vol, &rel]),
            }
            .into());
        }
        d = jenny::fs::dir(&d);
    }
}

/// A directory that is in no git repository, as [`repo_on_disk`] finds
/// one: none from it upward has a [`GIT_ENTRY`]. Go: NoRepoError.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NoRepoError {
    /// The directory, on disk.
    pub dir: String,
}

/// Go: `*NoRepoError`'s Error method.
impl fmt::Display for NoRepoError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "no directory, from {} upward, has a .git, so it is in no git repository",
            self.dir
        )
    }
}

impl StdError for NoRepoError {}

impl From<NoRepoError> for jenny::Error {
    fn from(e: NoRepoError) -> jenny::Error {
        jenny::Error::typed(e)
    }
}

/// The directory of everything the updates of a repository's packages
/// write, relative to its top: `testdata/hypercase/`, [`TESTDATA`] and
/// [`REGISTRIES_DIR`](crate::archive::REGISTRIES_DIR). It has a directory
/// for each language, named by it, with a harness directory for each of
/// that language's packages in the repository, named as
/// [`RepoDir::harness_dir`] names it, which has the package's registry,
/// [`REGISTRY_FILE`], and everything else its update writes. Go:
/// Registries.
pub const REGISTRIES: &str = "testdata/hypercase";

/// Whether `dir`, on disk, has a `testdata/hypercase/` of its own, a
/// directory, as [`Fs::stat`] tells one: it is the top of a repository, or
/// of a copy of one, as each of hypercase's fixtures is, so the archive
/// walk passes over it. Go: HasRegistries.
pub fn has_registries(dir: &str) -> bool {
    registries_in(&osfs::dir_fs(dir), ".")
}

/// Whether `dir`, a slash path in `fsys`, has a `testdata/hypercase/` of its
/// own, a directory, as [`Fs::stat`] tells one. Go: hasRegistries.
fn registries_in(fsys: &dyn Fs, dir: &str) -> bool {
    fsys.stat(&jenny::fs::join(&[dir, REGISTRIES]))
        .is_ok_and(|fi| fi.is_dir())
}

/// The corpus root of `dir`, a directory's path from the repository's
/// top: the nearest directory, from `dir` upward, among `roots`, the
/// corpus roots the repository's registries name, as every command finds
/// its corpus root. It is `None` where none is. `fsys` is the repository's
/// tree, from its top. Climbing, it stops at a directory below the top with
/// a `testdata/hypercase/` of its own in `fsys`, the top of another
/// repository or of a copy of one, which the archive walk passes over, and
/// returns an [`OtherTopError`] naming it. Go: NearestRoot, whose `ok` is
/// false where this is `None`.
pub fn nearest_root(
    fsys: &dyn Fs,
    roots: &[RepoDir],
    dir: &RepoDir,
) -> Result<Option<RepoDir>, OtherTopError> {
    let mut d = dir.dir.clone();
    loop {
        if d != "." && registries_in(fsys, &d) {
            return Err(OtherTopError {
                dir: RepoDir { dir: d },
            });
        }
        if let Some(c) = roots.iter().find(|c| c.dir == d) {
            return Ok(Some(c.clone()));
        }
        if d == "." {
            return Ok(None);
        }
        d = jenny::fs::dir(&d);
    }
}

/// A directory below a repository's top with a `testdata/hypercase/` of its
/// own, as [`nearest_root`] meets one: the top of another repository, or of
/// a copy of one, as each of hypercase's fixtures is, which no corpus root of
/// the repository has in it. Go: OtherTopError.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OtherTopError {
    /// The directory, from the repository's top.
    pub dir: RepoDir,
}

/// Go: `*OtherTopError`'s Error method.
impl fmt::Display for OtherTopError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{} has a {REGISTRIES}/ of its own, so it is the top of another repository, or of a copy of one, and no corpus root of this repository has it in it",
            self.dir
        )
    }
}

impl StdError for OtherTopError {}

impl From<OtherTopError> for jenny::Error {
    fn from(e: OtherTopError) -> jenny::Error {
        jenny::Error::typed(e)
    }
}

/// Whether `s` is a clean slash path relative to a directory: `.`, for the
/// directory itself, or names joined by single slashes, none of them empty
/// or `.`, where each `..` comes before every other name, to start above
/// the directory, as Go's path.Clean leaves a relative path. Go: relPath.
fn rel_path(s: &str) -> bool {
    !s.is_empty() && !jenny::fs::is_abs(s) && jenny::fs::clean(s) == s
}

/// How many `..` names start `s`, a path [`rel_path`] accepts: how many
/// directories above its base it starts. Go: up.
fn up(s: &str) -> usize {
    s.split('/').take_while(|e| *e == "..").count()
}

/// What the name of a harness directory writes for each `/` of its
/// package's path. Go: fileSep.
const FILE_SEP: &str = "~";

/// The name of the harness directory of the package at the repository's
/// top. [`parse_package`] refuses a package at the top-level directory of
/// this name, so no other package's harness directory has it. Go:
/// TopHarness.
pub const TOP_HARNESS: &str = "_top";

/// The name of a package's registry in its harness directory. Go:
/// RegistryFile.
pub const REGISTRY_FILE: &str = "registry.json";

/// A directory of a repository, as a slash path from the repository's top:
/// `.` for the top itself, and never one that starts with `..`, since
/// nothing above the top is the repository's. A registry records its
/// corpus root as one, and its harness directory is named by its
/// package's. Only [`parse_repo_dir`], [`parse_package`],
/// [`package_of_harness_dir`], [`top_dir`] and decoding make one. The
/// default RepoDir is none. Go: RepoDir.
#[derive(Clone, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct RepoDir {
    dir: String,
}

/// The repository's top, `.`. Go: TopDir.
pub fn top_dir() -> RepoDir {
    RepoDir {
        dir: ".".to_owned(),
    }
}

/// The directory `s`, a slash path from the repository's top, or why it is
/// none: `s` is a clean path, as [`rel_path`] says, that doesn't start
/// with `..`. Go: ParseRepoDir.
pub fn parse_repo_dir(s: &str) -> Result<RepoDir, jenny::Error> {
    if !rel_path(s) || up(s) > 0 {
        return Err(jenny::Error::new(format!(
            "{} is no clean slash path from the repository's top, such as walkthrough/sheets or .",
            quote(s)
        )));
    }
    Ok(RepoDir { dir: s.to_owned() })
}

/// The package directory `s`, a slash path from the repository's top, or
/// why no harness directory can be named by it: `s` is a directory
/// [`parse_repo_dir`] accepts, with no `~`, which the name of a harness
/// directory writes for each `/`, and is not the top-level directory
/// [`TOP_HARNESS`], whose name is the harness directory of the package at
/// the top. Go: ParsePackage.
pub fn parse_package(s: &str) -> Result<RepoDir, jenny::Error> {
    let d = parse_repo_dir(s)?;
    if s.contains(FILE_SEP) {
        return Err(jenny::Error::new(format!(
            "{} has a {FILE_SEP}, which the name of a harness directory writes for each /",
            quote(s)
        )));
    }
    if s == TOP_HARNESS {
        return Err(jenny::Error::new(format!(
            "{}, the name of the harness directory of the package at the repository's top",
            quote(s)
        )));
    }
    Ok(d)
}

/// The package whose harness directory is named `name`, as
/// [`RepoDir::harness_dir`] names it, or `None` where `name` is the harness
/// directory of none. Go: PackageOfHarnessDir, whose `ok` is false where
/// this is `None`.
pub fn package_of_harness_dir(name: &str) -> Option<RepoDir> {
    if name == TOP_HARNESS {
        return Some(top_dir());
    }
    if name.contains('/') {
        return None;
    }
    parse_package(&name.replace(FILE_SEP, "/"))
        .ok()
        .filter(|d| *d != top_dir())
}

/// How a harness directory is named, as [`RepoDir::harness_dir`] names it,
/// with [`FILE_SEP`] and [`TOP_HARNESS`]. Go: HarnessDirRule.
pub const HARNESS_DIR_RULE: &str = "its package's path from the repository's top, each / written ~, or _top for the package at the top";

impl RepoDir {
    /// The directory, a slash path from the repository's top. Go: Dir.
    pub fn dir(&self) -> &str {
        &self.dir
    }

    /// The name of the harness directory of the package in the directory,
    /// in its language's directory under `testdata/hypercase/`: its path
    /// from the repository's top, each `/` written `~`, as `cmd~sheet` for
    /// `cmd/sheet`, or [`TOP_HARNESS`] for the top's own package. Go:
    /// HarnessDir.
    pub fn harness_dir(&self) -> String {
        if self.dir == "." {
            return TOP_HARNESS.to_owned();
        }
        self.dir.replace('/', FILE_SEP)
    }
}

/// The directory, as [`RepoDir::dir`] gives it. Go: String.
impl fmt::Display for RepoDir {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.dir)
    }
}

/// The directory, a slash path from the repository's top. Go: MarshalText.
impl Serialize for RepoDir {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(&self.dir)
    }
}

/// The directory a string names, by [`parse_repo_dir`]; a string that
/// names none is refused. Null decodes as none, the default RepoDir, as
/// Go's decoding leaves a RepoDir it reads null into. Go: UnmarshalText.
impl<'de> Deserialize<'de> for RepoDir {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<RepoDir, D::Error> {
        match Option::<String>::deserialize(d)? {
            None => Ok(RepoDir::default()),
            Some(s) => parse_repo_dir(&s).map_err(serde::de::Error::custom),
        }
    }
}

/// A harness's directory, where the code that registers with hypercase is,
/// as a slash path from the harness's corpus root: `.` for the corpus root
/// itself, and one that starts with `..` for a directory outside it. A
/// reader names a registry's package by it. Only [`harness_of`] makes one.
/// The default Harness is none. Go: Harness.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct Harness {
    dir: String,
}

/// The harness of the package `pkg` over the corpus root `c`, both
/// directories of one repository: `pkg`'s path from `c`. Go: HarnessOf.
pub fn harness_of(c: &RepoDir, pkg: &RepoDir) -> Harness {
    let (from, to) = (names(&c.dir), names(&pkg.dir));
    let n = from.iter().zip(&to).take_while(|(a, b)| a == b).count();
    let mut elems = vec![".."; from.len() - n];
    elems.extend_from_slice(&to[n..]);
    let dir = if elems.is_empty() {
        ".".to_owned()
    } else {
        elems.join("/")
    };
    Harness { dir }
}

impl Harness {
    /// The harness's directory, a slash path from the corpus root. Go: Dir.
    pub fn dir(&self) -> &str {
        &self.dir
    }

    /// How many directories above the corpus root the harness's path
    /// starts: the `..` names it starts with. Go: Up.
    pub fn up(&self) -> usize {
        up(&self.dir)
    }
}

/// The harness's directory, as [`Harness::dir`] gives it. Go: String.
impl fmt::Display for Harness {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.dir)
    }
}

/// Orders harnesses by their paths, a name at a time, so a harness comes
/// before those below it, as a walk of the tree meets them: `.`, then
/// `..`, `../go`, `cmd`, `cmd/sheet` and `cmd-x`. Go: CompareHarness.
pub fn compare_harness(a: &Harness, b: &Harness) -> Ordering {
    names(&a.dir).cmp(&names(&b.dir))
}

/// The names of a slash path, none for `.`. Go: names.
fn names(p: &str) -> Vec<&str> {
    if p == "." {
        return Vec::new();
    }
    p.split('/').collect()
}

/// Whether a manifest's bytes declare its
/// [`WORKSPACE_TABLE`](crate::toolchain::WORKSPACE_TABLE): a table header
/// whose first key is `workspace`, as `[workspace]` or
/// `[workspace.dependencies]`, or a key of the root table whose first part
/// is `workspace`, as `workspace = { members = [] }` or
/// `workspace.members = []`. Go has no counterpart: every go.mod is a
/// module's root.
///
/// It reads the manifest's lines, not its whole TOML, and passes over each
/// line inside a multi-line string, which is part of a value, as
/// `manifest_lines` gives them.
pub fn has_workspace_table(manifest: &[u8]) -> bool {
    let text = String::from_utf8_lossy(manifest);
    let mut root_table = true;
    for (_, line) in manifest_lines(&text) {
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

/// What a manifest's lines say of its package's test targets, as
/// [`test_targets`] reads them. Go has no counterpart: a Go package's tests
/// are its `_test.go` files.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TestTargets {
    /// The [`AUTOTESTS`] key of the [`PACKAGE_TABLE`], where it has one.
    pub autotests: Option<bool>,
    /// The [`EDITION`] key of the [`PACKAGE_TABLE`].
    pub edition: Edition,
    /// The [`PACKAGE_WORKSPACE`] key of the [`PACKAGE_TABLE`], where it has
    /// one, by its line, in any form: the path of the workspace whose
    /// edition the package inherits, which the scan doesn't read.
    pub workspace: Option<UnreadError>,
    /// Each [`TEST_TABLE`] table, in the manifest's order.
    pub tables: Vec<TestTable>,
}

/// The [`EDITION`] key of a manifest's [`PACKAGE_TABLE`], as
/// [`test_targets`] reads it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Edition {
    /// The table has no such key, so Cargo takes the package's edition as
    /// [`EDITION_2015`].
    #[default]
    Absent,
    /// The edition the key gives.
    Given(String),
    /// The workspace's edition, which `edition.workspace = true` inherits,
    /// as [`workspace_edition`] reads it.
    Workspace,
}

/// One [`TEST_TABLE`] table of a manifest, as [`test_targets`] reads it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TestTable {
    /// Its [`TEST_NAME`] key, where it has one.
    pub name: Option<String>,
    /// Its [`TEST_PATH`] key, where it has one, as the manifest writes it.
    pub path: Option<String>,
}

/// The section of a manifest a line of it is in, as [`test_targets`] reads
/// it.
enum Section {
    Root,
    Package,
    Test,
    Other,
}

/// What a manifest's bytes say of its package's test targets, by its lines,
/// not its whole TOML, as [`manifest_lines`] gives them: the [`AUTOTESTS`]
/// and [`EDITION`] keys of its [`PACKAGE_TABLE`], the line of its
/// [`PACKAGE_WORKSPACE`] key, whose value it doesn't read, and each
/// [`TEST_TABLE`] table, which a `[[test]]` header starts and any other
/// header ends, with its [`TEST_NAME`] and [`TEST_PATH`] keys. The value of
/// each of the others is read on its line: a string, basic with no escape
/// or literal, a bare `true` or `false`, or, for the edition, the
/// workspace's.
///
/// A line that gives these keys in another form, which the lines alone
/// can't be read in, is refused, as an [`UnreadError`], rather than read
/// wrong: a key of the root table whose first part is [`TEST_TABLE`] or
/// [`PACKAGE_TABLE`], as an inline `test = [{ name = "it" }]` array or
/// `package.autotests = false`, and a value of one of these keys in any
/// other form, as a multi-line string. Go has no counterpart.
pub fn test_targets(manifest: &[u8]) -> Result<TestTargets, UnreadError> {
    let text = String::from_utf8_lossy(manifest);
    let mut t = TestTargets::default();
    let mut section = Section::Root;
    for (n, line) in manifest_lines(&text) {
        let unread = || UnreadError {
            line: n,
            text: line.to_owned(),
        };
        if let Some(header) = line.strip_prefix('[') {
            section = match header.strip_prefix('[') {
                Some(h) if table_header(h, TEST_TABLE, "]]") => {
                    t.tables.push(TestTable::default());
                    Section::Test
                }
                Some(_) => Section::Other,
                None if table_header(header, PACKAGE_TABLE, "]") => Section::Package,
                None => Section::Other,
            };
            continue;
        }
        let Some(key) = first_key(line) else {
            continue;
        };
        let rest = line[key_len(line)..].trim_start_matches([' ', '\t']);
        // A line of an array that spans lines may start with what reads as
        // a key, but no = or . follows it.
        if !rest.starts_with(['=', '.']) {
            continue;
        }
        match section {
            Section::Root if key == TEST_TABLE || key == PACKAGE_TABLE => return Err(unread()),
            Section::Package if key == AUTOTESTS => {
                t.autotests = Some(bool_value(rest).ok_or_else(unread)?);
            }
            Section::Package if key == EDITION => {
                t.edition = if workspace_value(rest) {
                    Edition::Workspace
                } else {
                    Edition::Given(string_value(rest).ok_or_else(unread)?)
                };
            }
            Section::Package if key == PACKAGE_WORKSPACE => t.workspace = Some(unread()),
            Section::Test if key == TEST_NAME || key == TEST_PATH => {
                let v = Some(string_value(rest).ok_or_else(unread)?);
                let table = t
                    .tables
                    .last_mut()
                    .expect("a [[test]] header starts a table");
                if key == TEST_NAME {
                    table.name = v;
                } else {
                    table.path = v;
                }
            }
            _ => {}
        }
    }
    Ok(t)
}

/// The edition a workspace's manifest gives the packages that inherit it,
/// by its lines, as [`test_targets`] reads them: the [`EDITION`] key of its
/// `[workspace.package]` table, a string on its line. It is `None` where
/// the manifest gives none in that form. Go has no counterpart.
pub fn workspace_edition(manifest: &[u8]) -> Option<String> {
    let text = String::from_utf8_lossy(manifest);
    let mut in_table = false;
    let mut edition = None;
    for (_, line) in manifest_lines(&text) {
        if let Some(header) = line.strip_prefix('[') {
            let h = header.trim_start_matches([' ', '\t']);
            in_table = !header.starts_with('[')
                && first_key(h) == Some(WORKSPACE_TABLE)
                && h[key_len(h)..]
                    .trim_start_matches([' ', '\t'])
                    .strip_prefix('.')
                    .is_some_and(|h| table_header(h, PACKAGE_TABLE, "]"));
        } else if in_table && first_key(line) == Some(EDITION) {
            edition = string_value(line[key_len(line)..].trim_start_matches([' ', '\t']));
        }
    }
    edition
}

/// Whether `h`, a header after its opening brackets, names the table
/// `name` and closes with `close`, with any space between.
fn table_header(h: &str, name: &str, close: &str) -> bool {
    let h = h.trim_start_matches([' ', '\t']);
    first_key(h) == Some(name)
        && h[key_len(h)..]
            .trim_start_matches([' ', '\t'])
            .starts_with(close)
}

/// The text of `rest`, what follows a key on its line, where it assigns
/// the key a string that ends on the line: a basic string with no escape,
/// or a literal string, but no multi-line one, and then nothing but a
/// comment.
fn string_value(rest: &str) -> Option<String> {
    let v = rest.strip_prefix('=')?.trim_start_matches([' ', '\t']);
    if v.starts_with("\"\"\"") || v.starts_with("'''") {
        return None;
    }
    let s = quoted(v)?;
    if v.starts_with('"') && s.contains('\\') {
        return None;
    }
    ends_line(&v[s.len() + 2..]).then(|| s.to_owned())
}

/// The value of `rest`, what follows a key on its line, where it assigns
/// the key a bare `true` or `false`, and then nothing but a comment.
fn bool_value(rest: &str) -> Option<bool> {
    let v = rest.strip_prefix('=')?.trim_start_matches([' ', '\t']);
    [("true", true), ("false", false)]
        .into_iter()
        .find_map(|(word, b)| v.strip_prefix(word).filter(|r| ends_line(r)).map(|_| b))
}

/// Whether `rest`, what follows the [`EDITION`] key on its line, inherits
/// the workspace's, as `edition.workspace = true` or
/// `edition = { workspace = true }`, and then nothing but a comment.
fn workspace_value(rest: &str) -> bool {
    let v: String = rest.chars().filter(|c| *c != ' ' && *c != '\t').collect();
    let inherit = format!("{WORKSPACE_TABLE}=true");
    [format!(".{inherit}"), format!("={{{inherit}}}")]
        .iter()
        .any(|form| v.strip_prefix(form.as_str()).is_some_and(ends_line))
}

/// Each line of a manifest's text, `text`, that starts outside a multi-line
/// string, by its number, from 1, and its text after any space it starts
/// with. A line that starts inside a multi-line string, basic (`"""`) or
/// literal (`'''`), is part of a value, not a header or a key, whatever it
/// reads as. Where such a string opens, and where it closes, is read as
/// TOML reads it: quotes in another string or in a comment open none.
fn manifest_lines(text: &str) -> Vec<(usize, &str)> {
    let mut lines = Vec::new();
    let mut open = None;
    for (i, raw) in text.lines().enumerate() {
        let rest = match open {
            Some(q) => match closes(raw, q) {
                Some(n) => &raw[n..],
                None => continue,
            },
            None => {
                lines.push((i + 1, raw.trim_start_matches([' ', '\t'])));
                raw
            }
        };
        open = left_open(rest);
    }
    lines
}

/// The quote of the multi-line string that `s`, a line's text read from
/// outside any string, leaves open at its end: `"` for a basic one, `'` for
/// a literal one, or `None` where it leaves none open.
fn left_open(s: &str) -> Option<u8> {
    let b = s.as_bytes();
    let mut i = 0;
    while i < b.len() {
        match b[i] {
            b'#' => return None,
            q @ (b'"' | b'\'') if b[i..].starts_with(&[q; 3]) => match closes(&s[i + 3..], q) {
                Some(n) => i += 3 + n,
                None => return Some(q),
            },
            q @ (b'"' | b'\'') => i += 1 + ends_one(&s[i + 1..], q)?,
            _ => i += 1,
        }
    }
    None
}

/// The length of the text of `s`, a line's text inside a multi-line string
/// of the quote `q`, through the quotes that close it, or `None` where it
/// doesn't close on the line. A backslash escapes the character after it in
/// a basic string. Up to two quotes may stand just before the three that
/// close it, so the string ends after the last of a run of three or more.
fn closes(s: &str, q: u8) -> Option<usize> {
    let b = s.as_bytes();
    let mut i = 0;
    while i < b.len() {
        if q == b'"' && b[i] == b'\\' {
            i += 2;
        } else if b[i..].starts_with(&[q; 3]) {
            return Some(i + b[i..].iter().take_while(|&&c| c == q).count());
        } else {
            i += 1;
        }
    }
    None
}

/// The length of the text of `s`, a line's text inside a string of the
/// quote `q` on one line, through the quote that closes it, or `None` where
/// the line doesn't close it. A backslash escapes the character after it in
/// a basic string.
fn ends_one(s: &str, q: u8) -> Option<usize> {
    let b = s.as_bytes();
    let mut i = 0;
    while i < b.len() {
        if q == b'"' && b[i] == b'\\' {
            i += 2;
        } else if b[i] == q {
            return Some(i + 1);
        } else {
            i += 1;
        }
    }
    None
}

/// Whether `rest`, what follows a value on its line, is nothing but space
/// and a comment.
fn ends_line(rest: &str) -> bool {
    let rest = rest.trim_start_matches([' ', '\t']);
    rest.is_empty() || rest.starts_with('#')
}

/// What stands for a test target's name in each of
/// [`TEST_FILES`](crate::toolchain::TEST_FILES): Cargo finds the file of a
/// [`TEST_TABLE`] table that gives no [`TEST_PATH`] at each with the
/// table's [`TEST_NAME`] in its place.
const TEST_STEM: &str = "[^.]*";

/// The test file patterns of a package whose manifest is `manifest`, by
/// [`test_targets`], as its registry records them, sorted, each once. Those of
/// [`TEST_FILES`](crate::toolchain::TEST_FILES) are Cargo's targets of the
/// package's tests directory, which [`AUTOTESTS`] turns on or off. Where the
/// package has no such key, they are on, but where it declares a [`TEST_TABLE`]
/// table and its edition is [`EDITION_2015`]: its [`EDITION`] key's, or the
/// workspace's that it inherits, by [`workspace_edition`] of `workspace`, the
/// manifest of the workspace the package lies in. Its [`PACKAGE_WORKSPACE`] key
/// may name another workspace, whose manifest the scan doesn't read, so where
/// the inherited edition decides whether they are on, the key is refused, as an
/// [`UnreadError`]. Beside them, each [`TEST_TABLE`] table gives its target's
/// file: its [`TEST_PATH`], or, with the tests directory's targets off, where
/// it has none, each of [`TEST_FILES`](crate::toolchain::TEST_FILES) with its
/// [`TEST_NAME`] in place of [`TEST_STEM`], where Cargo finds the file. A
/// file's path is cleaned, with each meta character of Go's path.Match escaped,
/// so that it matches only itself. A path that is absolute, or that leaves the
/// package's directory, names no file under it, where a reader matches the
/// patterns, so it is refused, as an [`OutsideTestError`]. A path that names
/// the directory itself names no file, and is left out. A package with no
/// pattern left has no test target hypercase reads, and is refused. Go has no
/// counterpart: a Go package's are root.TestFiles alone.
pub fn test_files(manifest: &[u8], workspace: &[u8]) -> Result<Vec<String>, TestFilesError> {
    let t = test_targets(manifest).map_err(TestFilesError::Unread)?;
    let autotests = match (t.autotests, &t.edition) {
        (Some(on), _) => on,
        (None, _) if t.tables.is_empty() => true,
        (None, Edition::Absent) => false,
        (None, Edition::Given(e)) => e != EDITION_2015,
        (None, Edition::Workspace) => {
            if let Some(err) = &t.workspace {
                return Err(TestFilesError::Unread(err.clone()));
            }
            workspace_edition(workspace).ok_or(TestFilesError::NoWorkspaceEdition)? != EDITION_2015
        }
    };
    let mut ps = BTreeSet::new();
    if autotests {
        ps.extend(TEST_FILES.rust.iter().map(|p| p.to_string()));
    }
    for table in t.tables {
        let paths = match (table.path, table.name) {
            (Some(path), _) => vec![path],
            (None, Some(name)) if !autotests => TEST_FILES
                .rust
                .iter()
                .map(|p| p.replacen(TEST_STEM, &name, 1))
                .collect(),
            (None, _) => Vec::new(),
        };
        for path in paths {
            let p = jenny::fs::clean(&path);
            if jenny::fs::is_abs(&p) || !valid_path(&p) {
                return Err(TestFilesError::Outside(OutsideTestError { path }));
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
    }
    if ps.is_empty() {
        return Err(TestFilesError::NoTarget);
    }
    Ok(ps.into_iter().collect())
}

/// Why [`test_files`] refuses a manifest. Go has no counterpart.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TestFilesError {
    /// A line [`test_targets`] doesn't read.
    Unread(UnreadError),
    /// A test target's file outside the package's directory.
    Outside(OutsideTestError),
    /// No test target: the tests directory's targets are off, and no
    /// [`TEST_TABLE`] table gives a target's file.
    NoTarget,
    /// The package inherits its edition, which decides whether the tests
    /// directory's targets are on, and [`workspace_edition`] finds none in
    /// the workspace's manifest.
    NoWorkspaceEdition,
}

impl fmt::Display for TestFilesError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            TestFilesError::Unread(err) => err.fmt(f),
            TestFilesError::Outside(err) => err.fmt(f),
            TestFilesError::NoTarget => write!(
                f,
                "it turns off the test targets of the package's tests directory, and no [[{TEST_TABLE}]] table gives a test target's file, so no test file pattern could match one"
            ),
            TestFilesError::NoWorkspaceEdition => write!(
                f,
                "the package inherits its {EDITION} from the workspace, which decides whether Cargo makes a test target of each file of the tests directory, and the workspace's manifest gives none as a string on a line of its [{WORKSPACE_TABLE}.{PACKAGE_TABLE}] table"
            ),
        }
    }
}

impl StdError for TestFilesError {}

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

/// Why [`test_targets`] refuses a manifest: a line that gives one of the
/// keys that decide the package's test targets in a form it doesn't read.
/// Go has no counterpart.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UnreadError {
    /// The line's number, from 1.
    pub line: usize,
    /// The line, from its first character other than space.
    pub text: String,
}

impl fmt::Display for UnreadError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "its line {}, {}, gives a key that decides the package's test targets in a form hypercase doesn't read",
            self.line,
            quote(&self.text)
        )
    }
}

impl StdError for UnreadError {}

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

/// A package's directory: one where a run registers a package, whether or
/// not it has a manifest. Only [`package_of`] makes one. Go: Pkg.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Pkg {
    /// A slash path from the workspace root, `.` for the root package.
    dir: String,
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
/// workspace. It is a Rust run's rule of where it registers, which no
/// reader applies. Go: PackageOf.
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
/// as a slash path relative to the workspace root, `.` for the workspace
/// root itself, and one that starts with `..` for a directory outside the
/// workspace. Only [`parse_corpus_root`] and [`CorpusRoot::workspace_root`]
/// make one. The default CorpusRoot is none. Go: CorpusRoot.
#[derive(Clone, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct CorpusRoot {
    dir: String,
}

/// The corpus root `s`, a clean slash path relative to the workspace root,
/// as [`rel_path`] says, or why it is none. Go: ParseCorpusRoot.
pub fn parse_corpus_root(s: &str) -> Result<CorpusRoot, jenny::Error> {
    if !rel_path(s) {
        return Err(jenny::Error::new(format!(
            "the corpus root {} isn't a clean slash path relative to the {}, such as walkthrough/step05 or ..",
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

    /// The corpus root in a message, as a run names it: the workspace-root
    /// corpus, or the corpus root and its path relative to the workspace
    /// root. Go: Named.
    pub fn named(&self) -> String {
        if *self == CorpusRoot::workspace_root() {
            return format!("the {} corpus", ROOT_MODIFIER.rust);
        }
        format!("the corpus root {}", self.dir)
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
        jenny::fs::join(&[&self.dir, &corpus(dir)])
    }

    /// The path of an archive, `testdata/<corpus>/<name>.txtar` under the
    /// corpus root, a slash path from the workspace root.
    pub fn archive(&self, corpus: &str, name: &str) -> String {
        jenny::fs::join(&[&self.dir, TESTDATA, corpus, &archive_file(name)])
    }
}

/// The directory of a corpus, `testdata/<dir>/`, a slash path from its
/// corpus root. Go: Corpus.
pub fn corpus(dir: &str) -> String {
    jenny::fs::join(&[TESTDATA, dir])
}

/// Go: String.
impl fmt::Display for CorpusRoot {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.dir)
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

#[cfg(test)]
mod root_test;
