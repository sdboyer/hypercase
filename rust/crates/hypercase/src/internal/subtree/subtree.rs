// Ported from github.com/sdboyer/hypercase/internal/subtree/subtree.go.
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::error::Error as StdError;
use std::fmt;

use jenny::fs::{FileMode, Fs, PathError};

use super::pack::{EXT, pack, unpack};
use crate::archive::{
    self, Archive, CheckedArchive, DECLINED, DELETE, IN, InputId, InputKind, Section, TestId, VIA,
    parse_harness_path, parse_member, valid_name,
};
use crate::internal::registry::{self, Declared, Reg};
use crate::internal::root as introot;
use crate::internal::{conflict, osfs, rootlock, tempwrite, walk};

/// The directory of a harness directory's findings, one file for each
/// corpus check, named `<check>.txt`. Go: ChecksDir.
pub const CHECKS_DIR: &str = archive::CHECKS_DIR;

/// The path of an archive's packed file in a harness directory, below it:
/// `<corpus>/<archive>.hypercase`. Go: PackedFile.
pub fn packed_file(corpus: &str, name: &str) -> String {
    format!("{corpus}/{name}{EXT}")
}

/// The name of the archive whose packed file has the given name, an entry
/// of a corpus's directory in a harness directory, where it is one: the
/// name of an archive with [`EXT`] after it. Go: ArchiveOf.
pub fn archive_of(entry: &str) -> Option<&str> {
    entry.strip_suffix(EXT).filter(|name| valid_name(name))
}

/// The packed file and the member's name of `p`, a member's location as a
/// message names it: the packed file's slash path, a slash and the
/// member's name, where `p` is one: where it has a packed file's name,
/// `<archive>.hypercase`, before a slash. Go: SplitMember.
pub fn split_member(p: &str) -> Option<(&str, &str)> {
    let sep = format!("{EXT}/");
    let mut i = 0;
    while let Some(j) = p[i..].find(&sep) {
        let (file, name) = (&p[..i + j + EXT.len()], &p[i + j + EXT.len() + 1..]);
        if archive_of(&jenny::fs::base(file)).is_some() && !name.is_empty() {
            return Some((file, name));
        }
        i += j + EXT.len();
    }
    None
}

/// What a harness directory of one language has for one archive: the
/// members of its packed file the layout places, and those it has no place
/// for. Go: Files.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Files {
    /// The members the layout places, each named as the archive's grammar
    /// names it, by [`parse_harness_path`], in the packed file's order.
    pub sections: Vec<Section>,
    /// The names of the members the layout has no place for, in the packed
    /// file's order, which is sorted.
    pub unknown: Vec<String>,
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

/// A file other than a directory where a harness directory, or a corpus's
/// directory in one, would be. The report lists one in a harness directory
/// as a file the layout has no place for, and every other reader refuses
/// it. Go: NotDirError.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NotDirError {
    /// Its slash path in the tree read.
    pub path: String,
    /// Whether it is where a corpus's directory would be.
    pub corpus: bool,
}

/// Go: `*NotDirError`'s Error method.
impl fmt::Display for NotDirError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.corpus {
            return write!(
                f,
                "{} is no directory, and a harness directory has a directory for each corpus, of its archives' packed files",
                self.path
            );
        }
        write!(
            f,
            "{} is no directory, and a package's harness directory is one",
            self.path
        )
    }
}

impl StdError for NotDirError {}

impl From<NotDirError> for jenny::Error {
    fn from(e: NotDirError) -> jenny::Error {
        jenny::Error::typed(e)
    }
}

/// The members the harness directory `dir`, a slash path in `fsys`, of the
/// language `lang`, has for the archive of the given name in the corpus:
/// those of its packed file, `<corpus>/<archive>.hypercase`. An archive
/// with no packed file there has no members. A symbolic link in place of
/// the packed file, of the corpus's directory or of the harness directory
/// is a [`LinkError`], another file that isn't a directory in place of
/// either directory is a [`NotDirError`], and a packed file [`unpack`]
/// can't read is the [`FormatError`](super::FormatError) or
/// [`conflict::Error`](crate::internal::conflict::Error) it gives, with its
/// path. A member the layout has no place for, by [`parse_harness_path`],
/// is unknown, and so is a declined member that isn't UTF-8, which a
/// reason is not. Go: Read.
pub fn read(
    fsys: &dyn Fs,
    dir: &str,
    lang: &str,
    corpus: &str,
    name: &str,
) -> Result<Files, jenny::Error> {
    let file = jenny::fs::join(&[dir, &packed_file(corpus, name)]);
    let mut f = Files::default();
    for p in [
        dir.to_owned(),
        jenny::fs::join(&[dir, corpus]),
        file.clone(),
    ] {
        match fsys.lstat(&p) {
            Err(err) if err.is_not_exist() => return Ok(f),
            Err(err) => return Err(err),
            Ok(fi) if fi.mode().0 & FileMode::SYMLINK.0 != 0 => {
                return Err(LinkError { path: p }.into());
            }
            Ok(fi) if p != file && !fi.is_dir() => {
                let corpus = p != dir;
                return Err(NotDirError { path: p, corpus }.into());
            }
            Ok(fi) if p == file && !fi.mode().is_regular() => {
                return Err(jenny::Error::new(format!(
                    "{p} is no file, and a harness directory has an archive's members in a file, {}",
                    packed_file(corpus, "<archive>")
                )));
            }
            Ok(_) => {}
        }
    }
    let data = fsys.read_file(&file)?;
    let ms = unpack(&data).map_err(|e| e.named(&file))?;
    for mb in ms {
        match parse_harness_path(lang, &mb.name) {
            Ok(m) if !(m.top() == DECLINED && std::str::from_utf8(&mb.data).is_err()) => {
                f.sections.push(Section {
                    name: m.to_string(),
                    data: mb.data,
                });
            }
            _ => f.unknown.push(mb.name),
        }
    }
    Ok(f)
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
/// the corpus, merged with the members of its packed files that the
/// registries `d` say each package's update writes, read from `fsys`,
/// rooted at the top of the repository: of each test, those of the harness
/// directory of the package that owns it, its via/ only a file
/// morphism's, and of each perturbation's variants' inputs, those of the
/// package that owns the perturbation, in every language. It returns too
/// the members it leaves out of the archive's packed file in each
/// registry's harness directory, each by its packed file's slash path from
/// the top, a slash and its name, sorted: those no update of the package
/// writes, and those the layout has no place for. What else a harness
/// directory has is the business of its package's run, which fails on it,
/// as a stale entry or a file or member the layout has no place for. Go:
/// ReadDeclared.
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

/// [`read_declared`], reading the archive's members in each harness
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
        let file = jenny::fs::join(&[harness.as_str(), &packed_file(corpus, name)]);
        let f = read_dir(&harness, &g.lang)?;
        let mut written = Vec::new();
        for s in f.sections {
            let m = parse_member(&s.name).expect("a member read named");
            if writes.as_ref().is_some_and(|w| w.writes(g, &m)) {
                written.push(s);
            } else {
                left.push(format!("{file}/{}", m.harness_path()));
            }
        }
        for u in &f.unknown {
            left.push(format!("{file}/{u}"));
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
                .and_then(|t| t.morphism())
                .is_some_and(|l| l.file)
        {
            return false;
        }
        same(o, g)
    }
}

/// Changes the members of the packed file at `file`, on disk, by `edit`,
/// which gets them by name, and may set and delete them. It writes the file
/// only where its bytes change, through a temp file renamed over it,
/// unsynced, as [`tempwrite::unsynced`] writes one, and removes it, with
/// its corpus's directory where that empties, where no member is left. A
/// packed file that isn't there has no members, and one [`unpack`] can't
/// read is the error it gives, with its path, and nothing written.
/// Only the update of the directory's package writes there, under the
/// corpus root's lock, taken exclusively, as rootlock says, and a reader
/// gets the old file or the new one, never part of one. A crash soon after
/// the rename can leave the file cut short, and the next normal run fails
/// on it. Go: Rewrite.
pub fn rewrite(
    file: &str,
    edit: impl FnOnce(&mut BTreeMap<String, Vec<u8>>),
) -> Result<(), jenny::Error> {
    let (old, exists) = match osfs::read_file(file) {
        Ok(data) => (data, true),
        Err(err) if err.is_not_exist() => (Vec::new(), false),
        Err(err) => return Err(err),
    };
    let ms = unpack(&old).map_err(|e| e.named(file))?;
    let mut members: BTreeMap<String, Vec<u8>> = ms.into_iter().map(|m| (m.name, m.data)).collect();
    edit(&mut members);
    if members.is_empty() {
        if !exists {
            return Ok(());
        }
        osfs::remove(file)?;
        return prune(&jenny::fs::dir(file), &BTreeSet::from([".".to_owned()]));
    }
    let data = pack(&members)?;
    if exists && old == data {
        return Ok(());
    }
    osfs::mkdir_all(&jenny::fs::dir(file), FileMode(0o755))?;
    tempwrite::unsynced(file, &data)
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

/// The archive at `file`, on disk, of the given name in the corpus, under
/// the corpus root `dir`, on disk, merged with the members of its packed
/// files that the registries of the corpus root's repository say each
/// package's update writes, as [`read_declared`] reads them: the archive
/// the run's root-package check, its corpus checks and the report read,
/// with every section an update writes in its place, in every language. It
/// checks the corpus root's `testdata/`, then reads the registries from the
/// top of the repository on disk, as a reader of the repository's tree
/// reads them, once before it takes the corpus root's lock, whose file, in
/// `testdata/`, a `testdata/` that is a symbolic link never gets, nor a
/// directory the registries refuse, or don't name as a corpus root; then
/// the registries again, the archive's corpus directory, the archive and
/// its packed files, all under the lock, shared, as
/// [`rootlock`](crate::internal::rootlock) says, so that it reads the
/// packed files as one update left them. The archive it reads is the file
/// of `file`'s name in the corpus directory it lists, where `file`'s
/// directory is that one, through symbolic links or not, so that what it
/// reads is in the directory it lists. It never returns an archive
/// without a member of its packed files: a member no update writes, by the
/// registries it reads, fails it. An update writes its package's registry
/// outside the lock, by a temp file it then renames, before it takes the
/// lock to rewrite the packed files, so a read while an update runs can
/// fail on that temp file, or on members that update is about to remove.
///
/// It returns no archive where a run would fail, and fails with the run's
/// message: on a registry the set refuses, as [`refused`] says it; on
/// registries that disagree; on a language none of whose registries records
/// the root-package check; on a symbolic link in place of the corpus root's
/// `testdata/` or of the archive's corpus directory, or anywhere in that
/// directory, the archive among them, and on an entry of the directory
/// [`walk::inputs`] refuses, as where the archive is no regular file; and
/// on a packed file it can't read, one with git's conflict markers among
/// them, or a symbolic link in a harness directory. It fails too where a run fails in another way: on a member of
/// a packed file no update writes, by the registries, a perturbation's
/// declined member that isn't UTF-8 among them, on which the run of the
/// package whose harness directory has it fails; and on an archive that,
/// merged with its packed files, has problems of form, as where one
/// member's file is another's directory, which no run reads as it is. And
/// it fails on a corpus root no registry names, a corpus no registry
/// declares, and an archive with problems of form: an update writes no file
/// of any of them, so the archive alone would pass for one with no outputs.
/// It fails too on a file whose directory isn't the archive's corpus
/// directory, which it doesn't read, as where that directory doesn't exist
/// and its path isn't the corpus directory's. Where it fails because there
/// is no archive at `file`, as where the corpus root's `testdata/`, the
/// corpus directory or the file doesn't exist, its error wraps the one that
/// says so, and [`jenny::Error::is_not_exist`] is true of it, and its
/// message gives that error's reason, not the path on disk it names. Its
/// messages name the corpus root `root_name`, and a registry, a package or
/// a member by its path relative to `base`, a directory on disk, as the
/// run's name them relative to the workspace root; the archive, by its path
/// in the corpus directory, relative to `base`, once it finds `file` there,
/// and before, by `file`'s path, relative to `base`; and a packed file it
/// can't read by its slash path from the repository's top, as the run's
/// messages do too. Go: ReadArchive.
pub fn read_archive(
    dir: &str,
    corpus: &str,
    name: &str,
    file: &str,
    root_name: &str,
    base: &str,
) -> Result<CheckedArchive, jenny::Error> {
    let abs = osfs::abs(file).map_err(|err| jenny::Error::new(format!("finding {file}: {err}")))?;
    let shown_file = introot::rel(base, &abs);
    let (top, rel) = match introot::repo_on_disk(dir) {
        Ok(found) => found,
        Err(err) if err.find::<introot::NoRepoError>().is_some() => {
            return Err(jenny::Error::new(format!(
                "{root_name} has no registry: {err}, and a repository's registries are at its top, so no update writes the files of {shown_file}.\nRead the archive in a git checkout of its repository."
            )));
        }
        Err(err) => {
            return Err(jenny::Error::new(format!(
                "finding the repository of {root_name}: {err}"
            )));
        }
    };
    let at = introot::parse_repo_dir(&rel).map_err(|err| {
        jenny::Error::new(format!("finding the repository of {root_name}: {err}"))
    })?;
    let shown = |p: &str| introot::rel(base, &jenny::fs::join(&[top.as_str(), p]));
    let fsys = osfs::dir_fs(&top);
    // Reads the registries, and fails where a run would on them, or where
    // they don't declare the archive's corpus.
    let declared = || -> Result<Declared, jenny::Error> {
        let d = match registry::read_declared(&fsys, &at, false) {
            Ok(d) => d,
            Err(registry::DeclaredFailure::Set(registry::SetFailure::Refused(errs))) => {
                let msgs: Vec<String> = errs.iter().map(|e| refused(e, &shown)).collect();
                return Err(jenny::Error::new(msgs.join("\n")));
            }
            Err(registry::DeclaredFailure::Disagree(ds)) => {
                let msgs: Vec<String> =
                    ds.0.iter()
                        .map(|e| {
                            format!(
                                "the registries of {root_name} disagree: {}\n{}",
                                e.fact, e.fix
                            )
                        })
                        .collect();
                return Err(jenny::Error::new(msgs.join("\n")));
            }
            Err(registry::DeclaredFailure::Set(registry::SetFailure::Reading(err))) => {
                return Err(jenny::Error::new(format!(
                    "reading the registries of {root_name}: {err}"
                )));
            }
        };
        if d.regs.is_empty() {
            return Err(jenny::Error::new(format!(
                "no registry names {root_name} as its corpus root, so no update writes the files of {shown_file}.\nRun the update of each package whose tests read the archive: it writes the package's registry, then the archive's files."
            )));
        }
        let unchecked = d.unchecked();
        if !unchecked.is_empty() {
            let msgs: Vec<String> = unchecked
                .iter()
                .map(|e| format!("for {root_name}, {e}.\n{}", e.fix()))
                .collect();
            return Err(jenny::Error::new(msgs.join("\n")));
        }
        if d.corpus(corpus).is_none() {
            return Err(jenny::Error::new(format!(
                "no registry of {root_name} declares the directory {}/, as a corpus type's directory or the corpus of a suite over the raw input, so no update writes the files of {shown_file}.\nName an archive of a corpus that a package of the corpus root registers.",
                introot::corpus(corpus)
            )));
        }
        Ok(d)
    };
    let td = introot::testdata_in(&jenny::fs::join(&[top.as_str(), at.dir()]));
    let cdir = jenny::fs::join(&[td.as_str(), corpus]);
    // Refuses file, whose directory isn't cdir.
    let not_in = || -> jenny::Error {
        jenny::Error::new(format!(
            "{shown_file} isn't in {}/, the directory of its corpus under {root_name}.\nName the archive by its path in that directory.",
            introot::rel(base, &cdir)
        ))
    };
    // The failure where file's directory, or td, doesn't exist, which err
    // says: no archive is there, where file names one in cdir by its text,
    // and else file isn't in cdir.
    let absent = |err: jenny::Error| -> jenny::Error {
        if jenny::fs::dir(&abs) != cdir {
            return not_in();
        }
        missing(&shown_file, err)
    };
    // The run's refusal of the symbolic links links, in td.
    let link_error = |links: &[String]| -> jenny::Error {
        let (reason, it) = walk::link_reason(&td, links, &|p| introot::rel(base, p));
        jenny::Error::new(format!(
            "{reason}.\n{}.",
            walk::LINK_FIX.replacen("%s", it, 1)
        ))
    };
    // Refuses a testdata/ that is a symbolic link, dangling or not, as the
    // run does.
    let testdata_link = || -> Result<(), jenny::Error> {
        if osfs::lstat(&td).is_ok_and(|fi| (fi.mode() & FileMode::SYMLINK).0 != 0) {
            return Err(link_error(std::slice::from_ref(&td)));
        }
        Ok(())
    };
    // Lists the archive's corpus directory as the run lists it: a symbolic
    // link in place of testdata/ or of the directory, or anywhere in it,
    // fails it, and then an entry walk::inputs refuses, each in the run's
    // words.
    let listed = || -> Result<(), jenny::Error> {
        testdata_link()?;
        if !osfs::lstat(&cdir).is_err_and(|err| err.is_not_exist()) {
            let (links, err) = walk::links(&cdir);
            if let Some(err) = err {
                return Err(jenny::Error::new(format!(
                    "reading {}: {err}",
                    introot::rel(base, &cdir)
                )));
            }
            if !links.is_empty() {
                return Err(link_error(&links));
            }
        }
        let listed = jenny::fs::join(&[at.dir(), &introot::corpus(corpus)]);
        match walk::inputs(&walk::OsDir(&top), &listed, false) {
            Ok(_) => Ok(()),
            Err(err) => Err(match err.find::<walk::EntryError>() {
                Some(e) => jenny::Error::new(e.message(&shown(&e.path))),
                None => jenny::Error::new(format!("reading {}: {err}", introot::rel(base, &cdir))),
            }),
        }
    };
    // Taking the lock makes its file, in testdata/, which a directory the
    // registries refuse, or don't name as a corpus root, never gets, and
    // nor does a testdata/ the run refuses: one that is a symbolic link
    // would have the file made where it links to, or fail the lock, where
    // it links to nothing. testdata/ is checked before the registries are
    // read, so that a testdata/ that is a symbolic link fails the read in
    // the run's words, whatever corpus the archive's path names. The
    // corpus's directory is listed under the lock alone, so a read lists
    // it once.
    testdata_link()?;
    // A corpus root with no testdata/ has no archive, nor a place for the
    // lock's file.
    if let Err(err) = osfs::lstat(&td)
        && err.is_not_exist()
    {
        return Err(absent(err));
    }
    declared()?;
    let _lock = rootlock::shared(&introot::lock_in(dir))
        .map_err(|err| jenny::Error::new(format!("taking the lock of {root_name}: {err}")))?;
    let d = declared()?;
    listed()?;
    // The archive is the file of its name in the corpus's directory, as
    // listed, where file's directory is that one, through symbolic links
    // or not, so that the archive read is in the directory listed. From
    // here on, the messages name it by its path in that directory, as the
    // run's do.
    let in_dir = match osfs::stat_id(&jenny::fs::dir(&abs)) {
        Ok((_, id)) => id,
        Err(err) if err.is_not_exist() => return Err(absent(err)),
        Err(err) => {
            return Err(jenny::Error::wrap(
                format!(
                    "reading {shown_file}: {err}.\nName an archive that exists, and that can be read."
                ),
                err,
            ));
        }
    };
    if !osfs::stat_id(&cdir).is_ok_and(|(_, id)| osfs::same_file(&in_dir, &id)) {
        return Err(not_in());
    }
    let file = jenny::fs::join(&[cdir.as_str(), jenny::fs::base(&abs)]);
    let shown_file = introot::rel(base, &file);
    let data = match osfs::read_file(&file) {
        Ok(data) => data,
        Err(err) if err.is_not_exist() => return Err(missing(&shown_file, err)),
        Err(err) => {
            return Err(jenny::Error::wrap(
                format!(
                    "reading {shown_file}: {err}.\nName an archive that exists, and that can be read."
                ),
                err,
            ));
        }
    };
    let a = archive::parse(&data);
    if let Err(ps) = a.check() {
        return Err(jenny::Error::new(format!(
            "{shown_file} has problems of form, so none of its cases run, and no update writes their files:\n{}\nFix the archive by hand.",
            problem_lines(&ps)
        )));
    }
    // Of the members read has no place for, a perturbation's declined
    // member is one whose bytes aren't UTF-8, by its location, as
    // read_declared lists the members it leaves out.
    let mut not_text = BTreeSet::new();
    let (merged, left) = read_declared_with(
        &mut |dir, lang| {
            let f = read(&fsys, dir, lang, corpus, name)?;
            for u in &f.unknown {
                if parse_harness_path(lang, u).is_ok_and(|m| m.top() == DECLINED) {
                    not_text.insert(format!(
                        "{}/{u}",
                        jenny::fs::join(&[dir, &packed_file(corpus, name)])
                    ));
                }
            }
            Ok(f)
        },
        &d,
        corpus,
        name,
        &a,
    )
    .map_err(|err| {
        jenny::Error::new(format!(
            "reading the files of {shown_file} in the harness directories: {err}"
        ))
    })?;
    if !left.is_empty() {
        let msgs: Vec<String> = left
            .iter()
            .map(|p| {
                if not_text.contains(p) {
                    format!(
                        "{} is a perturbation's declined member, and its bytes aren't UTF-8: a declined member says, in text, why the perturbation declines the base.\nDelete it, or run hypercase strip, which removes it.",
                        shown(p)
                    )
                } else {
                    format!(
                        "{} is a member no update writes, by what the registries say.\nDelete it, or run hypercase strip, which removes it.",
                        shown(p)
                    )
                }
            })
            .collect();
        return Err(jenny::Error::new(msgs.join("\n")));
    }
    merged.check_with_written().map_err(|ps| {
        jenny::Error::new(format!(
            "{shown_file}, merged with its packed files, has problems of form:\n{}\nFix the packed files by hand.",
            problem_lines(&ps)
        ))
    })
}

/// The failure on an archive that isn't there, which `err`, an error of
/// which [`jenny::Error::is_not_exist`] is true, says, named `shown`: its
/// message gives err's reason alone, and not the path on disk err may name,
/// and it wraps err, so that is_not_exist is true of it. Go: Missing.
pub fn missing(shown: &str, err: jenny::Error) -> jenny::Error {
    let reason = err
        .find::<PathError>()
        .map_or_else(|| err.to_string(), |pe| pe.err.to_string());
    jenny::Error::wrap(
        format!("reading {shown}: {reason}.\nName an archive that exists, and that can be read."),
        err,
    )
}

/// Problems of form, one a line, each indented, as the run lists them. Go:
/// problemLines.
fn problem_lines(ps: &[archive::Problem]) -> String {
    let lines: Vec<String> = ps.iter().map(|p| format!("  {p}")).collect();
    lines.join("\n")
}

/// What a registry the set refuses is and how to end it, in the words of
/// the run's message on it, for a reader that is no package's run: the run
/// formats each of its messages at its own site, so the reader repeats
/// them. `shown` names a slash path from the repository's top. Go: refused.
fn refused(e: &registry::SetError, shown: &dyn Fn(&str) -> String) -> String {
    let reg = shown(&e.path);
    // dir is the harness directory of a refused registry, whose other
    // files go with it.
    let dir = format!("{}/", shown(&jenny::fs::dir(&e.path)));
    if let Some(ce) = e.why.conflict() {
        return format!(
            "{reg} has git's conflict markers at byte {}. {}",
            ce.offset,
            conflict::PROCEDURE
        );
    }
    match &e.why {
        registry::Refusal::Stale(_) => format!(
            "{reg} is a registry, and {}.\nDelete its harness directory, {dir}, or restore its package's tests.",
            e.why
        ),
        registry::Refusal::Unowned(err) if err.find::<registry::TempError>().is_some() => {
            format!("{reg} is a temp file left by a write that was cut short.\nDelete it.")
        }
        registry::Refusal::Unowned(err) if err.find::<registry::LinkError>().is_some() => format!(
            "{reg} is a registry, and {err}.\nDelete its harness directory, {dir}, and run its package's tests by the package's real path."
        ),
        registry::Refusal::Unowned(err) if err.find::<registry::OutsideError>().is_some() => {
            format!(
                "{reg} is a registry, and {err}.\nDelete its harness directory, {dir}, and pass hypercase.Root, in its package, a corpus root in the package's repository."
            )
        }
        registry::Refusal::Unowned(err) if err.find::<registry::RootError>().is_some() => format!(
            "{reg} is a registry, and {err}.\nDelete its harness directory, {dir}, and pass hypercase.Root, in its package, the corpus root's real path, a directory of the package's repository."
        ),
        registry::Refusal::Unowned(err) if err.find::<registry::NoRegistryError>().is_some() => {
            format!(
                "{reg} can't be read: {err}, so the run can't tell what corpus root it names, or the update that writes it.\nDelete it, or run the update that writes its {}.",
                introot::REGISTRY_FILE
            )
        }
        registry::Refusal::Unowned(err) if jenny::fs::base(&e.path) == introot::REGISTRY_FILE => {
            format!(
                "{reg} can't be read: {err}, so the run can't tell what corpus root it names, or the update that writes it.\nFix the file, or delete its harness directory, {dir}."
            )
        }
        registry::Refusal::Unowned(err) => format!(
            "{reg} can't be read: {err}, so the run can't tell what corpus root it names, or the update that writes it.\nFix the file, or delete it."
        ),
        registry::Refusal::Parse(err) => format!(
            "{reg} can't be read: {err}.\nRun the update of the {} package in {} to write it.",
            e.lang,
            shown(e.package.dir())
        ),
    }
}

#[cfg(test)]
mod subtree_test;
