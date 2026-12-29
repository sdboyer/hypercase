// Ported from github.com/sdboyer/hypercase/internal/subtree/subtree.go.
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::error::Error as StdError;
use std::fmt;

use jenny::fs::{FileMode, Fs, Step};

use crate::archive::{
    self, Archive, DECLINED, DELETE, IN, InputId, InputKind, Section, TestId, VIA, is_temp,
    parse_harness_path, parse_member,
};
use crate::internal::registry::{self, Declared, Reg};
use crate::internal::osfs;

/// The directory of a harness directory's findings, one file for each
/// corpus check, named `<check>.txt`. Go: ChecksDir.
pub const CHECKS_DIR: &str = archive::CHECKS_DIR;

/// The directory of an archive's files in a harness directory:
/// `<corpus>/<archive>`, below the harness directory. Go: ArchiveDir.
pub fn archive_dir(corpus: &str, name: &str) -> String {
    format!("{corpus}/{name}")
}

/// What a harness directory of one language has for one archive: the
/// files of its members, and what the layout has no place for. Go: Files.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Files {
    /// The members' files, each named as the archive's grammar names its
    /// member, by [`parse_harness_path`], in their paths' order.
    pub sections: Vec<Section>,
    /// The paths, below the archive's directory, of the files the layout
    /// has no place for, sorted, those of `unportable` among them.
    pub unknown: Vec<String>,
    /// Why a checkout can't keep each file of `unknown` whose path, below
    /// the archive's directory, [`archive::unportable`] refuses, by that
    /// path: no update writes such a file, since an update refuses to.
    pub unportable: BTreeMap<String, String>,
    /// The paths, below the archive's directory, of the temp files writes
    /// left, as [`is_temp`] tells them, sorted.
    pub temps: Vec<String>,
}

/// A symbolic link in a harness directory, which no reader follows, since
/// a revision's tree has no files under one. Go: LinkError.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LinkError {
    /// Its slash path in the tree read.
    pub path: String,
}

/// Go: `*LinkError`'s Error method.
impl fmt::Display for LinkError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{} is a symbolic link, and a revision's tree has no files under a link, so only a reader of the files on disk would find what it links to",
            self.path
        )
    }
}

impl StdError for LinkError {}

impl From<LinkError> for jenny::Error {
    fn from(e: LinkError) -> jenny::Error {
        jenny::Error::typed(e)
    }
}

/// The files the harness directory `dir`, a slash path in `fsys`, of the
/// language `lang`, has for the archive of the given name in the corpus:
/// those under `<corpus>/<archive>/`. An archive's directory that isn't
/// there has no files. A symbolic link anywhere under it, or in place of
/// it, of the corpus's directory or of the harness directory, is a
/// [`LinkError`]. A declined file that isn't UTF-8, which a reason is not,
/// is unknown, and so is a file whose path below the archive's directory a
/// checkout can't keep, as [`archive::unportable`] judges it, which no
/// update wrote, since an update refuses to. Go: Read.
pub fn read(
    fsys: &dyn Fs,
    dir: &str,
    lang: &str,
    corpus: &str,
    name: &str,
) -> Result<Files, jenny::Error> {
    let top = jenny::fs::join(&[dir, &archive_dir(corpus, name)]);
    let mut f = Files::default();
    for p in [dir.to_owned(), jenny::fs::join(&[dir, corpus]), top.clone()] {
        match fsys.lstat(&p) {
            Err(err) if err.is_not_exist() => return Ok(f),
            Err(err) => return Err(err),
            Ok(fi) if fi.mode().0 & FileMode::SYMLINK.0 != 0 => {
                return Err(LinkError { path: p }.into());
            }
            Ok(_) => {}
        }
    }
    jenny::fs::walk_dir(fsys, &top, &mut |p, d, err| {
        let d = match (d, err) {
            (_, Some(err)) if err.is_not_exist() && p == top => return Ok(Step::SkipAll),
            (_, Some(err)) => return Err(err),
            (Some(d), None) => d,
            (None, None) => return Ok(Step::Continue),
        };
        if d.type_bits().0 & FileMode::SYMLINK.0 != 0 {
            return Err(LinkError { path: p.to_owned() }.into());
        }
        if d.is_dir() {
            return Ok(Step::Continue);
        }
        let rel = p.strip_prefix(&format!("{top}/")).unwrap_or(p).to_owned();
        if is_temp(d.name()) {
            f.temps.push(rel);
            return Ok(Step::Continue);
        }
        let m = match parse_harness_path(lang, &rel) {
            Ok(m) if d.type_bits().is_regular() => m,
            _ => {
                f.unknown.push(rel);
                return Ok(Step::Continue);
            }
        };
        let data = fsys.read_file(p)?;
        if m.top() == DECLINED && std::str::from_utf8(&data).is_err() {
            f.unknown.push(rel);
            return Ok(Step::Continue);
        }
        f.sections.push(Section {
            name: m.to_string(),
            data,
        });
        Ok(Step::Continue)
    })?;
    f.leave_unportable();
    f.unknown.sort();
    f.temps.sort();
    Ok(f)
}

impl Files {
    /// Moves each section whose file's path, below the archive's
    /// directory, [`archive::unportable`] refuses, to `unknown`, and records
    /// why in `unportable`: first those it refuses alone, then each that
    /// differs only in case from one before it, by path, or whose directory
    /// does. Go: Files.leaveUnportable.
    fn leave_unportable(&mut self) {
        let path_of = |s: &Section| {
            parse_member(&s.name)
                .map(|m| m.harness_path())
                .unwrap_or_default()
        };
        // Most archives' files have no such path, which one check of them
        // all finds.
        let paths: Vec<String> = self.sections.iter().map(path_of).collect();
        if archive::unportable(&paths).is_empty() {
            return;
        }
        let mut why = BTreeMap::new();
        let mut rest = Vec::new();
        for s in &self.sections {
            let p = path_of(s);
            if let Some(pr) = archive::unportable(std::slice::from_ref(&p)).into_iter().next() {
                why.insert(p, pr.msg);
                continue;
            }
            rest.push(p);
        }
        // A path that differs only in case from another's, or whose
        // directory does, is the problem's section, or below it.
        for pr in archive::unportable(&rest) {
            for p in &rest {
                if *p == pr.section || p.starts_with(&format!("{}/", pr.section)) {
                    why.insert(p.clone(), pr.msg.clone());
                }
            }
        }
        if why.is_empty() {
            return;
        }
        let unknown = &mut self.unknown;
        self.sections.retain(|s| {
            let p = path_of(s);
            if why.contains_key(&p) {
                unknown.push(p);
                return false;
            }
            true
        });
        self.unportable = why;
    }
}

/// A member two harness directories that a reader merges each have a file
/// of. Go: DuplicateError.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DuplicateError {
    /// The member, as the archive's grammar names it.
    pub name: String,
}

/// Go: `*DuplicateError`'s Error method.
impl fmt::Display for DuplicateError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "two harness directories each have a file of {}",
            self.name
        )
    }
}

impl StdError for DuplicateError {}

impl From<DuplicateError> for jenny::Error {
    fn from(e: DuplicateError) -> jenny::Error {
        jenny::Error::typed(e)
    }
}

/// The archive `a`, which has only what people write, with the sections of
/// each of `files` added, in their places, as
/// [`Archive::place`](crate::archive::Archive::place) places them. A name
/// two of them have, or `a` has, is a [`DuplicateError`]. Go: Merge.
pub fn merge(a: &Archive, files: &[Vec<Section>]) -> Result<Archive, jenny::Error> {
    let mut m = Archive {
        comment: a.comment.clone(),
        sections: a.sections.clone(),
    };
    let mut seen: HashSet<&str> = a.sections.iter().map(|s| s.name.as_str()).collect();
    for ss in files {
        for s in ss {
            if !seen.insert(s.name.as_str()) {
                return Err(DuplicateError {
                    name: s.name.clone(),
                }
                .into());
            }
            m.sections.push(s.clone());
        }
    }
    Ok(m.place())
}

/// The archive `a`, which has only what people write, of the given name in
/// the corpus, merged with the files of its cases that the registries `d`
/// say each package's update writes, read from `fsys`, rooted at the top of
/// the repository: of each test, those of the harness directory of the
/// package that owns it, its via/ only a file converter's, and of each
/// perturbation's variants' inputs, those of the package that owns the
/// perturbation, in every language. It returns too the paths of the files
/// it leaves out of the archive's directory in each registry's harness
/// directory, slash paths from the top, sorted: those no update of the
/// package writes, the files the layout has no place for, and temp files.
/// What else a harness directory has is the business of its package's run,
/// which fails on it, as a stale entry or a file the layout has no place
/// for. Go: ReadDeclared.
pub fn read_declared(
    fsys: &dyn Fs,
    d: &Declared,
    corpus: &str,
    name: &str,
    a: &Archive,
) -> Result<(Archive, Vec<String>), jenny::Error> {
    read_declared_with(
        &mut |dir, lang| read(fsys, dir, lang, corpus, name),
        d,
        corpus,
        name,
        a,
    )
}

/// [`read_declared`], reading the archive's files in each harness
/// directory, `dir`, of the language `lang`, with `read_dir`, which returns
/// what [`read`] would. Go: ReadDeclaredWith.
pub fn read_declared_with(
    read_dir: &mut dyn FnMut(&str, &str) -> Result<Files, jenny::Error>,
    d: &Declared,
    corpus: &str,
    name: &str,
    a: &Archive,
) -> Result<(Archive, Vec<String>), jenny::Error> {
    let writes = d.corpus(corpus).map(|c| declared_writes(d, c, a));
    let mut files = Vec::new();
    let mut left = Vec::new();
    for g in &d.regs {
        let harness = registry::dir_of(&g.lang, &g.dir);
        let dir = jenny::fs::join(&[harness.as_str(), &archive_dir(corpus, name)]);
        let f = read_dir(&harness, &g.lang)?;
        let mut written = Vec::new();
        for s in f.sections {
            let m = parse_member(&s.name).expect("a member read named");
            if writes.as_ref().is_some_and(|w| w.writes(g, &m)) {
                written.push(s);
            } else {
                left.push(format!("{dir}/{}", m.harness_path()));
            }
        }
        for p in f.unknown.iter().chain(&f.temps) {
            left.push(format!("{dir}/{p}"));
        }
        files.push(written);
    }
    let m = merge(a, &files)?;
    left.sort();
    Ok((m, left))
}

/// Whether, by the registries, the update of a registry's package writes
/// the file of a member of an archive of a corpus: [`DeclaredWrites::writes`].
/// Go: the func declaredWrites returns.
struct DeclaredWrites<'d> {
    d: &'d Declared,
    variants: HashSet<InputId>,
    owners: HashMap<&'d TestId, &'d Reg>,
    perturbations: HashMap<&'d InputId, &'d Reg>,
}

/// What the update of each registry's package writes of an archive `a` of
/// the corpus `c`, by the registries `d`. Go: declaredWrites.
fn declared_writes<'d>(
    d: &'d Declared,
    c: &'d registry::Corpus,
    a: &Archive,
) -> DeclaredWrites<'d> {
    let mut owners = HashMap::new();
    for t in d.owned(&c.dir) {
        owners.insert(&t.id, t.owner.as_ref().expect("an owned test has an owner"));
    }
    DeclaredWrites {
        d,
        variants: archive::variants(a).into_iter().map(|v| v.id).collect(),
        owners,
        perturbations: c
            .perturbations
            .iter()
            .map(|cp| (&cp.id, &cp.owner))
            .collect(),
    }
}

impl DeclaredWrites<'_> {
    /// Whether the update of the package of the registry `g` writes the
    /// file of the member `m`.
    fn writes(&self, g: &Reg, m: &archive::Member) -> bool {
        let same = |x: &Reg, y: &Reg| x.lang == y.lang && x.dir == y.dir;
        let r#in = m.input();
        match r#in.kind() {
            Some(InputKind::Variant) if !self.variants.contains(r#in) => return false,
            Some(InputKind::Perturbation) => {
                let Some(o) = self.perturbations.get(r#in) else {
                    return false;
                };
                if [IN, DELETE, DECLINED].contains(&m.top()) {
                    return same(o, g);
                }
            }
            _ => {}
        }
        let Some(o) = self.owners.get(m.test()) else {
            return false;
        };
        if m.top() == VIA
            && !self
                .d
                .test(m.test())
                .and_then(|t| t.converter())
                .is_some_and(|l| l.file)
        {
            return false;
        }
        same(o, g)
    }
}

/// Removes, in `dir`, the directory of an archive in a harness directory on
/// disk, each file of `remove` that is there, by its path below it, and
/// then each directory that emptied, up to `dir` itself, and none above. It
/// then writes the files of `set`, by their paths below `dir`, each whose
/// bytes differ from the file there, straight over that file, unsynced.
/// Only the update of the directory's package writes there, under the
/// corpus root's lock, taken exclusively, and every reader of another
/// package's files takes the lock shared, so no reader sees part of a file.
/// A write cut short, as by a crash, leaves the file cut short, and the
/// next normal run fails on it, as it compares the file with what its case
/// gives. It removes first, so a file can take the place of a
/// directory whose files it removes, and a directory that of a file, and a
/// file whose name changes only in case is written once its old name is
/// gone, on a disk that ignores case, which would find the old file under
/// the new name. Go: Write.
pub fn write(
    dir: &str,
    set: &BTreeMap<String, Vec<u8>>,
    remove: &[String],
) -> Result<(), jenny::Error> {
    let mut emptied = BTreeSet::new();
    for p in remove {
        match osfs::remove(&jenny::fs::join(&[dir, p])) {
            Err(err) if !err.is_not_exist() => return Err(err),
            _ => {}
        }
        let mut d = jenny::fs::dir(p);
        loop {
            emptied.insert(d.clone());
            if d == "." {
                break;
            }
            d = jenny::fs::dir(&d);
        }
    }
    prune(dir, &emptied)?;
    // Each directory a write made, or found there: an archive's directory
    // has many files in each, and making one costs a system call.
    let mut made = BTreeSet::new();
    for (p, data) in set {
        let name = jenny::fs::join(&[dir, p]);
        if osfs::read_file(&name).is_ok_and(|old| old == *data) {
            continue;
        }
        let d = jenny::fs::dir(&name);
        if !made.contains(&d) {
            osfs::mkdir_all(&d, FileMode(0o755))?;
            made.insert(d);
        }
        osfs::write_file(&name, data, FileMode(0o644))?;
    }
    Ok(())
}

/// Removes each directory of `dirs`, slash paths below `dir`, that has
/// nothing in it, the deepest first, and `dir` itself, `.`, where it is
/// among them and empty then. It removes no directory above `dir`. Go:
/// Prune.
pub fn prune(dir: &str, dirs: &BTreeSet<String>) -> Result<(), jenny::Error> {
    let mut sorted: Vec<&String> = dirs.iter().filter(|d| *d != ".").collect();
    sorted.sort_by(|a, b| {
        b.matches('/')
            .count()
            .cmp(&a.matches('/').count())
            .then_with(|| a.cmp(b))
    });
    // "." has no slash, as a directory one level down has none, so it goes
    // last of all.
    let dot = ".".to_owned();
    if dirs.contains(".") {
        sorted.push(&dot);
    }
    for d in sorted {
        let name = jenny::fs::join(&[dir, d]);
        match osfs::read_dir(&name) {
            Err(err) if err.is_not_exist() => continue,
            Err(err) => return Err(err),
            Ok(entries) if !entries.is_empty() => continue,
            Ok(_) => {}
        }
        match osfs::remove(&name) {
            Err(err) if !err.is_not_exist() => return Err(err),
            _ => {}
        }
    }
    Ok(())
}

#[cfg(test)]
mod subtree_test;
