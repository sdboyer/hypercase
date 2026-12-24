// Ported from github.com/sdboyer/hypercase/internal/report/load.go (14b8f25f).
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

use jenny::fs::{DirEntry, FileInfo, FileMode, Fs, Invalid, PathError, valid_path};

use super::findings::CheckKey;
use super::report::Located;
use super::{Problem, Rev};
use crate::archive::{
    self, ABOUT, Archive, CaseId, DECLINED, DELETE, FAILURE_FILE, FLAWS, GAPS, IN, InputId,
    InputKind, OUT, OUTCOME_FILE, Outcome, PASSED, PROPERTIES, SKIPPED, STOPPED, TestId, VIA,
};
use crate::internal::cases::{self, Case};
use crate::internal::gitfs::{Tree, WorkTree, trim_space};
use crate::internal::registry::{
    self, DeclaredFailure, Disagreement, FormatError, IssueLink, Refusal, SetError, SetFailure,
};
use crate::internal::walk::{self, Entry, EntryError, Listing};
use crate::internal::{osfs, revmap};
use crate::toolchain::{RUN_HYPERCASE, WORKSPACE};

/// A corpus root as one revision commits it: its registries, and the inputs
/// and cases of the archives in the corpora they declare. Go: snapshot.
///
/// Go's maps that only ever store true are sets here, and every map is
/// ordered, so that a walk over one is in the sorted order Go walks it in
/// wherever the order shows.
pub(super) struct Snapshot {
    /// The command that loads it, which its problems name. Go: cmd, report
    /// or view.
    pub(super) cmd: &'static str,
    /// The command compares the revision with another, as the report does.
    pub(super) compares: bool,
    pub(super) rev: Rev,
    /// The corpus root, as a slash path from the top of the repository. It
    /// is bytes, as git gives the names of the directories it is under.
    pub(super) root: Vec<u8>,
    pub(super) loc: Located,
    /// The revision's registries, merged, which it is loaded from: none,
    /// where the revision has no workspace at the corpus root.
    pub(super) declared: registry::Declared,
    pub(super) links: Vec<IssueLink>,
    /// The registries that give each link pattern, by path.
    pub(super) link_regs: BTreeMap<String, Vec<String>>,
    /// The description of each corpus type, by its directory.
    pub(super) types: BTreeMap<String, String>,
    /// The corpus directories the registries declare.
    pub(super) dirs: BTreeSet<String>,
    /// The tests packages own, by name and language, which is unique per
    /// corpus root.
    pub(super) tests: BTreeMap<TestId, OwnedTest>,
    /// Each flaw's description, by name.
    pub(super) flaws: BTreeMap<String, String>,
    /// The names of the properties the registries list.
    pub(super) properties: BTreeSet<String>,
    /// Each corpus's perturbations, by the variant each makes in the
    /// language of the registries that list it: corpus, then variant, to
    /// its perturbation's declaration.
    pub(super) perturbations: BTreeMap<String, BTreeMap<InputId, registry::Perturbation>>,
    /// What the registries say of the tests over each corpus, as
    /// [`registry::Declared::file_converters`] reads them, as `hypercase
    /// strip` and the root-package check read them: whether each is a file
    /// converter, whose case commits a product under
    /// `via/<converter>/<lang>/`.
    pub(super) file_converters: BTreeMap<String, BTreeMap<TestId, bool>>,
    pub(super) inputs: BTreeMap<InputKey, InputAt>,
    pub(super) cases: BTreeMap<CaseKey, CaseAt>,
    /// The converters packages only use, which no package owns, which skip
    /// nothing, as every converter.
    pub(super) used_converters: BTreeSet<TestId>,
    /// The text of the gap that marks a case.
    pub(super) gaps: BTreeMap<CaseKey, Vec<u8>>,
    /// Where that line is, as a problem names it.
    pub(super) gap_at: BTreeMap<CaseKey, String>,
    /// The hand-written variants' cases that a `variant/*` line of the
    /// base's marks.
    pub(super) shared: BTreeSet<CaseKey>,
    /// Each archive's sections, by their whole names, which a range names.
    /// The names are the bytes of the archive's section names, as a range
    /// names a section by its bytes.
    pub(super) sections: BTreeMap<ArchiveKey, BTreeMap<Vec<u8>, Vec<u8>>>,
    /// Each archive as parsed, its sections in their order.
    pub(super) archives: BTreeMap<ArchiveKey, Archive>,
    /// The sections of each archive that the loader leaves out, each with a
    /// problem that says why, by name.
    pub(super) dropped: BTreeMap<ArchiveKey, BTreeSet<String>>,
    pub(super) problems: Vec<Problem>,
    /// The cases whose product the report leaves out: those with a
    /// `via/<converter>/<lang>/` section whose converter no registry
    /// declares as a file converter over the corpus.
    pub(super) left_out: BTreeSet<CaseKey>,
    /// The description of each corpus check a registry lists; `findings`
    /// each check's findings, as its findings file has them; and `unread`
    /// the checks whose findings the report can't read: a listed check with
    /// no findings file, or one whose file isn't as an update writes it.
    pub(super) checks: BTreeMap<CheckKey, String>,
    pub(super) findings: BTreeMap<CheckKey, Vec<Vec<u8>>>,
    pub(super) unread: BTreeSet<CheckKey>,
}

/// Names an archive: its corpus, and its name. Go: archiveKey.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(super) struct ArchiveKey {
    pub(super) corpus: String,
    pub(super) archive: String,
}

/// A test a package owns: a suite, or a converter. Go: aTest.
pub(super) struct OwnedTest {
    pub(super) description: String,
    /// Its output declarations, and a file converter's product
    /// declarations, each as `via/<converter>/<lang>/<pattern>`.
    pub(super) outputs: Vec<registry::Output>,
    pub(super) classifier: Option<registry::Classifier>,
    pub(super) corpora: BTreeSet<String>,
    /// The registry of the package that owns the test records that the
    /// project supplies Positions.
    pub(super) positions: bool,
    /// The test has no probe: a converter, or a suite whose registry
    /// records that it has none.
    pub(super) no_probe: bool,
}

impl Snapshot {
    /// The test a package owns over the corpus, if one does. Go:
    /// snapshot.test.
    pub(super) fn test(&self, corpus: &str, id: &TestId) -> Option<&OwnedTest> {
        self.tests.get(id).filter(|c| c.corpora.contains(corpus))
    }

    /// Whether the registries list, over the corpus, the perturbation that
    /// makes the variant `in_`. A package of the variant's language owns
    /// each they list. Go: snapshot.listed.
    pub(super) fn listed(&self, corpus: &str, in_: &InputId) -> bool {
        self.perturbations
            .get(corpus)
            .is_some_and(|trs| trs.contains_key(in_))
    }
}

/// Names an input: its corpus, its archive, and the input within the
/// archive. Go: inputKey.
///
/// Inputs order by corpus, then archive, then as [`InputId`]'s order is
/// within the archive, so an archive's inputs sit together: the fields'
/// order, which the derived Ord compares in. Go: inputKey.compare.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(super) struct InputKey {
    pub(super) corpus: String,
    pub(super) archive: String,
    /// Go: in.
    pub(super) input: InputId,
}

impl InputKey {
    /// The base of an archive.
    pub(super) fn base(corpus: &str, archive: &str) -> InputKey {
        InputKey {
            corpus: corpus.to_owned(),
            archive: archive.to_owned(),
            input: InputId::BASE,
        }
    }

    /// The input's address. Go: inputKey.id.
    pub(super) fn id(&self) -> CaseId {
        CaseId::new(&self.corpus, &self.archive, &self.input, &TestId::ZERO)
    }
}

/// The input's address, as a case's name has it. Go: inputKey.String.
impl fmt::Display for InputKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.id().fmt(f)
    }
}

/// Names a case: its input, then its test, in the order cases sort in. Go:
/// caseKey, and caseKey.compare.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(super) struct CaseKey {
    pub(super) c: InputKey,
    pub(super) test: TestId,
}

impl CaseKey {
    /// The case's address. Go: caseKey.id.
    pub(super) fn id(&self) -> CaseId {
        CaseId::new(&self.c.corpus, &self.c.archive, &self.c.input, &self.test)
    }
}

/// Go: inputAt.
pub(super) struct InputAt {
    /// The archive, from the top of the repository.
    pub(super) path: String,
    pub(super) description: Vec<u8>,
    pub(super) flaws: Vec<Stated>,
}

/// A flaw an input states. `how` is empty for one its own section states,
/// and [`GIVEN`] or [`KEPT`] for a perturbation's variant's. Go: stated.
pub(super) struct Stated {
    pub(super) name: String,
    pub(super) how: &'static str,
}

/// How a perturbation's variant states a flaw the perturbation gives it.
/// Go: Given.
pub const GIVEN: &str = "given";

/// How a perturbation's variant states a flaw the perturbation keeps, and
/// the base states. Go: Kept.
pub const KEPT: &str = "kept";

/// A case's committed files: its outcome, its inputs file, the rest of its
/// files under `out/<test>/<lang>/`, and, for a file converter's case, its
/// product under `via/<test>/<lang>/`. A case exists at a revision when its
/// outcome file does. Go: caseAt.
pub(super) struct CaseAt {
    /// Its outcome, where its outcome file is read. add_archive leaves no
    /// case without one in the snapshot. Go: known and outcome.
    pub(super) outcome: Option<Outcome>,
    /// The outcome file, less its newline.
    pub(super) line: Vec<u8>,
    /// By path under `out/<test>/<lang>/`, less outcome and inputs.
    pub(super) files: BTreeMap<String, Vec<u8>>,
    /// By path under `via/<test>/<lang>/`.
    pub(super) product: BTreeMap<String, Vec<u8>>,
    /// The case's inputs file, or `None` where it has none.
    pub(super) inputs: Option<InputsFile>,
}

/// A case's inputs file: its bytes, and the reverse maps it has, by the
/// file each maps, a product's file as `via/<test>/<lang>/<path>`. `maps`
/// is `None` where the report shows none of them: where the file doesn't
/// parse, or the case didn't run. Go: inputsFile.
pub(super) struct InputsFile {
    pub(super) data: Vec<u8>,
    pub(super) maps: Option<BTreeMap<Vec<u8>, revmap::File>>,
}

impl InputsFile {
    /// The inputs file's bytes less its maps of the files under `prefix`,
    /// as [`revmap::format`] writes what is left, or its bytes where
    /// `prefix` is empty or the report reads no maps from it. Go:
    /// inputsFile.less.
    pub(super) fn less(&self, prefix: &str) -> Vec<u8> {
        let Some(maps) = self.maps.as_ref().filter(|_| !prefix.is_empty()) else {
            return self.data.clone();
        };
        let files: Vec<revmap::File> = maps
            .iter()
            .filter(|(p, _)| !p.starts_with(prefix.as_bytes()))
            .map(|(_, f)| f.clone())
            .collect();
        revmap::format(&files)
    }
}

impl CaseAt {
    /// A case with no files, before its outcome file is read.
    fn empty() -> CaseAt {
        CaseAt {
            outcome: None,
            line: Vec::new(),
            files: BTreeMap::new(),
            product: BTreeMap::new(),
            inputs: None,
        }
    }

    /// Whether its outcome file is read: whether it has an outcome. Go:
    /// caseAt.known.
    pub(super) fn known(&self) -> bool {
        self.outcome.is_some()
    }

    /// Its outcome's state, or empty where it has no outcome. Go:
    /// caseAt.outcome.State, of the zero Outcome where it has none.
    pub(super) fn state(&self) -> &'static str {
        self.outcome.as_ref().map_or("", Outcome::state)
    }

    /// Whether the case ran: whether it is passed, failed or panicked, and
    /// so has an inputs file. Go: caseAt.ran.
    pub(super) fn ran(&self) -> bool {
        self.state() != SKIPPED && self.state() != STOPPED
    }

    /// The reverse map of one of the case's files, by its path under
    /// `out/<test>/<lang>/`, or as `via/<test>/<lang>/<path>` for its
    /// product's, or `None` where the case's inputs file gives none: where
    /// the case has none, the report shows none of its maps, or it doesn't
    /// map the file. Go: caseAt.mapOf, whose nil case is `case_map_of`'s
    /// `None`.
    pub(super) fn map_of(&self, path: &str) -> Option<&revmap::File> {
        self.inputs.as_ref()?.maps.as_ref()?.get(path.as_bytes())
    }
}

/// [`CaseAt::map_of`] of a case that may not be. Go: caseAt.mapOf, of a
/// nil case.
pub(super) fn case_map_of<'a>(c: Option<&'a CaseAt>, path: &str) -> Option<&'a revmap::File> {
    c?.map_of(path)
}

impl Snapshot {
    /// Whether a test skips nothing: a package owns it, as a converter or
    /// as a suite whose registry records no probe, or it is a converter
    /// that packages only use. Go: snapshot.noProbe.
    pub(super) fn no_probe(&self, id: &TestId) -> bool {
        match self.tests.get(id) {
            Some(c) => c.no_probe,
            None => self.used_converters.contains(id),
        }
    }

    /// Whether a run runs a case: one that ran, or one whose outcome says
    /// skipped under a test that skips nothing, which the run runs and
    /// whose outcome it fails. Go: snapshot.runs.
    pub(super) fn runs(&self, ck: &CaseKey, c: &CaseAt) -> bool {
        c.ran() || (c.state() == SKIPPED && self.no_probe(&ck.test))
    }

    /// How the run judges a case as the snapshot commits it, or no verdict
    /// for a case that isn't. Go: snapshot.judge.
    pub(super) fn judge(&self, ck: &CaseKey) -> Verdict {
        let Some(c) = self.cases.get(ck) else {
            return Verdict::default();
        };
        let state = c.state();
        if self.gaps.contains_key(ck) {
            if !self.runs(ck, c) {
                return Verdict {
                    misplaced: true,
                    ..Verdict::default()
                };
            }
            // A case the run runs that says skipped is under a test with no
            // probe.
            let closed = state == PASSED;
            let fails = closed || state == SKIPPED;
            return Verdict {
                fails,
                closed,
                known_gap: !fails,
                misplaced: false,
            };
        }
        match state {
            archive::FAILED | archive::PANICKED => Verdict {
                fails: true,
                ..Verdict::default()
            },
            SKIPPED => Verdict {
                fails: self.no_probe(&ck.test),
                ..Verdict::default()
            },
            _ => Verdict::default(),
        }
    }
}

/// How the run judges a case as committed. The report's matrix and its
/// changes both read it, so they agree. Go: verdict.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct Verdict {
    /// The run fails the case: its outcome says failed or panicked, the
    /// test's own verdict, and no gap marks it; it says skipped under
    /// a test that skips nothing, which the run runs and which can't keep
    /// that outcome, whether or not a gap marks it; or it is closed.
    pub(super) fails: bool,
    /// A gap marks the case and its test passed, so the gap is
    /// closed, and the run fails the case until the gap is removed.
    pub(super) closed: bool,
    /// The case is a known gap: a gap marks a case the run runs, and
    /// judges failed, its test's failure known to be wrong.
    pub(super) known_gap: bool,
    /// A gap marks a case that ran nothing, which the run refuses: one the
    /// probe skipped, or where converting stopped. Such a gap neither fails
    /// the case nor makes it a known gap.
    pub(super) misplaced: bool,
}

/// What [`load`] reads of a revision's tree: Go's fs.FS, through
/// fs.ReadDir, fs.ReadFile and, as [`walk::inputs`] lists a corpus's
/// directory, fs.Lstat. Go's ReadDir gives entries whose Info is read only
/// when asked, and load reads none of it, so a tree lists its entries
/// without reading their blobs.
pub(super) trait Revision: Listing {
    /// Go: fs.ReadFile.
    fn read_file(&self, name: &str) -> Result<Vec<u8>, jenny::Error>;
}

impl Revision for Tree {
    fn read_file(&self, name: &str) -> Result<Vec<u8>, jenny::Error> {
        Fs::read_file(self, name)
    }
}

/// Go: fs.Lstat of a commit's tree, which has no Lstat method, is its
/// Stat, which follows no link.
impl Listing for Tree {
    fn lstat(&self, name: &str) -> Result<FileMode, jenny::Error> {
        Fs::stat(self, name).map(|fi| fi.mode())
    }

    fn read_dir(&self, name: &str) -> Result<Vec<Entry>, jenny::Error> {
        Ok(self
            .read_dir_entries(name)?
            .into_iter()
            .map(|e| Entry {
                name: e.name().to_vec(),
                is_dir: e.is_dir(),
                r#type: e.r#type(),
            })
            .collect())
    }
}

/// The working tree, which only the view reads. Go: workTree, through
/// fs.ReadDir and fs.ReadFile, which call its ReadDir and ReadFile.
impl Revision for WorkTree {
    fn read_file(&self, name: &str) -> Result<Vec<u8>, jenny::Error> {
        Fs::read_file(self, name)
    }
}

/// Go: fs.Lstat of the working tree, which has no Lstat method, is its
/// Stat, which follows no link.
impl Listing for WorkTree {
    fn lstat(&self, name: &str) -> Result<FileMode, jenny::Error> {
        Fs::stat(self, name).map(|fi| fi.mode())
    }

    fn read_dir(&self, name: &str) -> Result<Vec<Entry>, jenny::Error> {
        Ok(self
            .read_dir_bytes(name)?
            .into_iter()
            .map(|(name, e)| Entry {
                name,
                is_dir: e.is_dir(),
                r#type: e.type_bits(),
            })
            .collect())
    }
}

/// The tests' trees, which Go's tests make with fstest.MapFS.
#[cfg(test)]
impl Revision for crate::archive::View {
    fn read_file(&self, name: &str) -> Result<Vec<u8>, jenny::Error> {
        Fs::read_file(self, name)
    }
}

/// A name for a file system's method, from a path's bytes: Go's
/// fs.ValidPath refuses a name that isn't UTF-8, as a tree's methods do
/// with `op`, so such a name is that refusal here.
pub(super) fn fs_name<'a>(op: &str, name: &'a [u8]) -> Result<&'a str, jenny::Error> {
    std::str::from_utf8(name).map_err(|_| {
        PathError::new(
            op,
            &String::from_utf8_lossy(name),
            jenny::Error::from(Invalid),
        )
        .into()
    })
}

/// What [`read_registries`] reads a revision's tree through: Go's fs.FS,
/// of which [`sub`] gives a subtree. Go dispatches fs.Stat of a subtree,
/// which has no Stat method, to the tree's Open; here the tree says how it
/// opens a name and states what it opened.
pub(super) trait SubFs: Fs {
    /// Go: fs.Stat of a subFS of the tree: the tree's Open, then the
    /// opened file's Stat.
    fn open_stat(&self, name: &str) -> Result<FileInfo, jenny::Error>;
}

/// Go: Tree.Open, which reads a file's blob and refuses a symbolic link,
/// then the opened file's Stat, which can't fail.
impl SubFs for Tree {
    fn open_stat(&self, name: &str) -> Result<FileInfo, jenny::Error> {
        self.open(name)?.stat()
    }
}

/// Go: workTree.Open, which refuses a symbolic link, then the opened
/// os.File's Stat.
impl SubFs for WorkTree {
    fn open_stat(&self, name: &str) -> Result<FileInfo, jenny::Error> {
        let f = self.open(name)?;
        osfs::fstat(&f, name)
    }
}

/// The subtree of a revision's tree under the directory `dir`. Go:
/// fs.Sub(tree, dir), which gives the tree itself for `.`; for another
/// directory it gives Go's subFS, since neither a commit's tree nor the
/// working tree has a Sub method of its own.
/// A directory that isn't UTF-8 is no valid path, as Go's fs.ValidPath
/// says.
pub(super) fn sub<'a>(tree: &'a dyn SubFs, dir: &[u8]) -> Result<SubTree<'a>, jenny::Error> {
    let dir = fs_name("sub", dir)?;
    if !valid_path(dir) {
        return Err(PathError::new("sub", dir, jenny::Error::from(Invalid)).into());
    }
    if dir == "." {
        return Ok(SubTree::Whole(tree));
    }
    Ok(SubTree::Sub {
        fsys: tree,
        dir: dir.to_owned(),
    })
}

/// A subtree of a revision's tree, as [`sub`] gives it. Go: the tree, or
/// the subFS that fs.Sub wraps it in.
///
/// Go's subFS has no Stat method, so fs.Stat of a name in it opens the
/// name in the tree and states what it opened ([`SubFs::open_stat`]): it
/// inherits the refusals of the tree's Open, which, in a commit's tree,
/// reads a file's blob, and refuses a symbolic link with the op `open`.
/// [`jenny::fs::sub`] states the name through the tree's own stat, which
/// refuses neither, so this one is the tree's own. A commit's tree lists
/// its directories by its [`Fs::read_dir`], which reads every file's blob
/// as it lists them, as Go's entries' Info would; Go's subFS lists them
/// without.
pub(super) enum SubTree<'a> {
    /// Go: fs.Sub of `.`, the tree itself.
    Whole(&'a dyn SubFs),
    /// Go: subFS.
    Sub { fsys: &'a dyn SubFs, dir: String },
}

impl SubTree<'_> {
    /// The subtree as a file system.
    pub(super) fn as_fs(&self) -> &dyn Fs {
        match self {
            SubTree::Whole(tree) => *tree,
            SubTree::Sub { .. } => self,
        }
    }

    fn parts(&self) -> (&dyn SubFs, &str) {
        match self {
            SubTree::Whole(tree) => (*tree, "."),
            SubTree::Sub { fsys, dir } => (*fsys, dir),
        }
    }

    /// Maps `name` to the fully-qualified name `dir/name`. Go:
    /// subFS.fullName.
    fn full_name(&self, op: &str, name: &str) -> Result<String, jenny::Error> {
        if !valid_path(name) {
            return Err(PathError::new(op, name, jenny::Error::from(Invalid)).into());
        }
        let (_, dir) = self.parts();
        Ok(jenny::fs::join(&[dir, name]))
    }

    /// Maps `name`, which should start with dir, back to the suffix after
    /// dir. Go: subFS.shorten.
    fn shorten<'n>(&self, name: &'n str) -> Option<&'n str> {
        let (_, dir) = self.parts();
        if name == dir {
            return Some(".");
        }
        let (n, d) = (name.as_bytes(), dir.as_bytes());
        if n.len() >= d.len() + 2 && n[d.len()] == b'/' && &n[..d.len()] == d {
            return Some(&name[d.len() + 1..]);
        }
        None
    }

    /// Shortens any error's path name to remove the leading dir. Go:
    /// subFS.fixErr, whose type assertion this downcast is.
    fn fix_err(&self, err: jenny::Error) -> jenny::Error {
        if let Some(e) = err.downcast_ref::<PathError>()
            && let Some(short) = self.shorten(&e.path)
        {
            return PathError::new(&e.op, short, e.err.clone()).into();
        }
        err
    }
}

impl Fs for SubTree<'_> {
    /// Go: subFS.ReadFile.
    fn read_file(&self, name: &str) -> Result<Vec<u8>, jenny::Error> {
        let full = self.full_name("read", name)?;
        Fs::read_file(self.parts().0, &full).map_err(|err| self.fix_err(err))
    }

    /// Go: subFS.ReadDir.
    fn read_dir(&self, name: &str) -> Result<Vec<DirEntry>, jenny::Error> {
        let full = self.full_name("read", name)?;
        Fs::read_dir(self.parts().0, &full).map_err(|err| self.fix_err(err))
    }

    /// Go: fs.Stat of a subFS, which has no Stat method: subFS.Open, then
    /// the opened file's Stat, which can't fail.
    fn stat(&self, name: &str) -> Result<FileInfo, jenny::Error> {
        let full = self.full_name("open", name)?;
        self.parts()
            .0
            .open_stat(&full)
            .map_err(|err| self.fix_err(err))
    }

    /// Go: subFS.ReadLink.
    fn read_link(&self, name: &str) -> Result<String, jenny::Error> {
        let full = self.full_name("readlink", name)?;
        Fs::read_link(self.parts().0, &full).map_err(|err| self.fix_err(err))
    }

    /// Go: subFS.Lstat.
    fn lstat(&self, name: &str) -> Result<FileInfo, jenny::Error> {
        let full = self.full_name("lstat", name)?;
        Fs::lstat(self.parts().0, &full).map_err(|err| self.fix_err(err))
    }

    /// A subFS does not implement OSRootFS.
    fn os_root(&self) -> Option<&str> {
        None
    }
}

/// Reads the corpus root's registries at a revision, merged as a
/// [`registry::Declared`] of the revision's workspace, which a snapshot is
/// loaded from. Registries the set refuses, or that disagree, are an
/// [`UnreadSet`], which says why, for `cmd`, the command. Go:
/// readRegistries, whose module is a Go module.
pub(super) fn read_registries(
    cmd: &str,
    rev: &Rev,
    tree: &dyn SubFs,
    loc: &Located,
) -> Result<registry::Declared, jenny::Error> {
    let sub = sub(tree, loc.module.as_bytes())?;
    let unread = |errs, disagreements| {
        jenny::Error::typed(UnreadSet {
            cmd: cmd.to_owned(),
            rev: rev.clone(),
            loc: loc.clone(),
            errs,
            disagreements,
        })
    };
    match registry::read_declared(sub.as_fs(), &loc.root) {
        Ok(d) => Ok(d),
        Err(DeclaredFailure::Set(SetFailure::Refused(errs))) => Err(unread(errs, Vec::new())),
        Err(DeclaredFailure::Disagree(ds)) => Err(unread(Vec::new(), ds.0)),
        Err(DeclaredFailure::Set(SetFailure::Reading(err))) => Err(jenny::Error::wrap(
            format!("finding the registries at {}: {err}", rev.name),
            err,
        )),
    }
}

/// The registries of packages, each by its directory, merged as
/// [`registry::declare`] merges them, the packages in the order of their
/// directories. Go: declare, of view_test.go, which the tests that load a
/// snapshot load from.
#[cfg(test)]
pub(super) fn declare(regs: Vec<(&str, registry::Registry)>) -> registry::Declared {
    let regs: BTreeMap<&str, registry::Registry> = regs.into_iter().collect();
    let empty = crate::archive::View::new(BTreeMap::new());
    let set = registry::Set {
        root: crate::internal::root::CorpusRoot::workspace_root(),
        regs: regs
            .into_iter()
            .map(|(dir, g)| registry::Reg {
                package: crate::internal::root::package_of(&empty, dir)
                    .unwrap_or_else(|err| panic!("{err}")),
                registry: std::rc::Rc::new(g),
            })
            .collect(),
        others: Vec::new(),
    };
    registry::declare(set).unwrap_or_else(|err| panic!("{err}"))
}

/// Whether `d`, a revision's registries merged, has a registry, which
/// records the corpus root. Go: registered.
pub(super) fn registered(d: &registry::Declared) -> bool {
    !d.regs.is_empty()
}

/// A revision's registries that a [`registry::Set`] of the corpus root
/// refuses, `errs`, or that disagree, `disagreements`, as `cmd`, the
/// command, read them; one of the two has some. Go: unreadSet.
#[derive(Clone, Debug)]
pub(super) struct UnreadSet {
    pub(super) cmd: String,
    pub(super) rev: Rev,
    pub(super) loc: Located,
    pub(super) errs: Vec<SetError>,
    pub(super) disagreements: Vec<Disagreement>,
}

impl UnreadSet {
    /// The first registry the set refuses, by its path from the top of the
    /// repository, or "" for registries that disagree. Go: path.
    pub(super) fn path(&self) -> String {
        match self.errs.first() {
            Some(se) => self.loc.at(&se.path()),
            None => String::new(),
        }
    }
}

/// Go: unreadSet.Error: what [`unreadable`] says of each registry, and
/// each disagreement, a line each.
impl fmt::Display for UnreadSet {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let mut msgs: Vec<String> = self
            .errs
            .iter()
            .map(|se| {
                unreadable(&self.cmd, &self.loc.at(&se.path()), &self.rev, &se.why).to_string()
            })
            .collect();
        for d in &self.disagreements {
            msgs.push(format!(
                "the registries at {} disagree: {}\n{}",
                self.rev.name, d.fact, d.fix
            ));
        }
        f.write_str(&msgs.join("\n"))
    }
}

impl std::error::Error for UnreadSet {}

/// What the command says of a base whose registries a set refuses, or that
/// disagree, `e`'s: why of each, and that it shows no change since the
/// base, only the corpus at head. The base can't be changed, so it gives no
/// fix. Go: unreadBase.
pub(super) fn unread_base(e: &UnreadSet, head: &Rev) -> String {
    let shows = format!(
        "The {} shows no change since {}, only the corpus at {}.",
        e.cmd, e.rev.name, head.name
    );
    if !e.disagreements.is_empty() {
        let facts: Vec<&str> = e.disagreements.iter().map(|d| d.fact.as_str()).collect();
        return format!(
            "the registries at {} disagree: {}\n{shows}",
            e.rev.name,
            facts.join("\n")
        );
    }
    let whats: Vec<String> = e
        .errs
        .iter()
        .map(|se| refusal(&e.loc.at(&se.path()), &e.rev, &se.why))
        .collect();
    format!("{}. {shows}", whats.join("; "))
}

/// Why the registry at `p`, at `rev`, can't be read, for `why`, the
/// reason [`registry::read_set`] or [`registry::peek`] gives. Go: refusal.
fn refusal(p: &str, rev: &Rev, why: &Refusal) -> String {
    if let Some(fe) = why.format_error() {
        return format!(
            "{p} at {} has registry format {}, and this hypercase reads format {}",
            rev.name,
            fe.format,
            registry::FORMAT
        );
    }
    match why {
        Refusal::Stale(_) => format!("{p} at {} is a registry, and {why}", rev.name),
        Refusal::Head(err) | Refusal::Parse(err) => {
            format!("{p} at {} can't be read: {err}", rev.name)
        }
    }
}

/// An entry of a corpus's directory, at a revision, that [`walk::inputs`]
/// refuses. Go: refusedEntry.
#[derive(Clone, Debug)]
pub(super) struct RefusedEntry {
    pub(super) rev: Rev,
    pub(super) err: EntryError,
}

/// Go: refusedEntry.Error.
impl fmt::Display for RefusedEntry {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(
            &self
                .err
                .message(&format!("{} at {}", self.err.path, self.rev.name)),
        )
    }
}

impl std::error::Error for RefusedEntry {}

/// What `cmd`, the command, says of a base whose corpus has an entry that
/// is no input, `e`: that it shows only the corpus at head. The base can't
/// be changed, so it gives no fix. Go: unlistedBase.
pub(super) fn unlisted_base(cmd: &str, e: &RefusedEntry, head: &Rev) -> String {
    format!(
        "{}, so the {cmd} shows no change since {}, only the corpus at {}.",
        e.err.what(&format!("{} at {}", e.err.path, e.rev.name)),
        e.rev.name,
        head.name
    )
}

/// Go: path.Join, of slash paths that are UTF-8.
pub(super) fn path_join(elem: &[&str]) -> String {
    jenny::fs::join(elem)
}

/// The error of a registry that can't be read, as [`refusal`] says. One of
/// a newer format than [`registry::FORMAT`] says which hypercase `cmd`, the
/// command, reads it: a commit's, or, in the working tree, which has no
/// commit, the one its workspace requires, each run as the command was,
/// where it was. Go: unreadable.
pub(super) fn unreadable(cmd: &str, p: &str, rev: &Rev, why: &Refusal) -> jenny::Error {
    let err = match why {
        Refusal::Stale(_) => return jenny::Error::new(format!("{}.", refusal(p, rev, why))),
        Refusal::Head(err) | Refusal::Parse(err) => err,
    };
    match err.find::<FormatError>() {
        Some(fe) if fe.format > registry::FORMAT => {
            let advice = if rev.commit.is_empty() {
                format!(
                    "Run the {cmd} with the hypercase its {} requires, which reads it: run the same command as {}.",
                    WORKSPACE.rust, RUN_HYPERCASE.rust
                )
            } else {
                format!(
                    "Run the {cmd} from {}'s hypercase, which reads it: in a checkout of {}, run the same command as {}.",
                    rev.name, rev.name, RUN_HYPERCASE.rust
                )
            };
            jenny::Error::new(format!("{}.\n{advice}", refusal(p, rev, why)))
        }
        Some(_) => jenny::Error::new(format!("{}.", refusal(p, rev, why))),
        None => jenny::Error::wrap(
            format!("{p} at {} can't be read: {err}", rev.name),
            err.clone(),
        ),
    }
}

/// Reads the corpus root at a revision, from its registries, merged as
/// `d`, empty where the revision has none, for `cmd`, the command, which
/// compares the revision with another where `compares` says so: every
/// archive in the corpora they declare, as [`walk::inputs`] lists them, and
/// each of their packages' findings files. An entry of a corpus's
/// directory that [`walk::inputs`] refuses is a [`RefusedEntry`]. Go: load,
/// whose nil d is an empty one here.
pub(super) fn load(
    cmd: &'static str,
    compares: bool,
    rev: &Rev,
    tree: &dyn Revision,
    loc: &Located,
    d: registry::Declared,
) -> Result<Snapshot, jenny::Error> {
    let mut s = Snapshot {
        cmd,
        compares,
        rev: rev.clone(),
        root: loc.path.clone(),
        loc: loc.clone(),
        declared: registry::Declared::default(),
        links: Vec::new(),
        link_regs: BTreeMap::new(),
        types: BTreeMap::new(),
        dirs: BTreeSet::new(),
        tests: BTreeMap::new(),
        flaws: BTreeMap::new(),
        properties: BTreeSet::new(),
        perturbations: BTreeMap::new(),
        file_converters: BTreeMap::new(),
        inputs: BTreeMap::new(),
        cases: BTreeMap::new(),
        used_converters: BTreeSet::new(),
        gaps: BTreeMap::new(),
        gap_at: BTreeMap::new(),
        shared: BTreeSet::new(),
        sections: BTreeMap::new(),
        archives: BTreeMap::new(),
        dropped: BTreeMap::new(),
        problems: Vec::new(),
        left_out: BTreeSet::new(),
        checks: BTreeMap::new(),
        findings: BTreeMap::new(),
        unread: BTreeSet::new(),
    };
    for g in &d.regs {
        s.links.extend(g.registry.issue_links.iter().cloned());
        for l in &g.registry.issue_links {
            let p = loc.at(&g.path());
            let regs = s.link_regs.entry(l.pattern.clone()).or_default();
            if !regs.contains(&p) {
                regs.push(p);
            }
        }
    }
    for f in &d.flaws {
        s.flaws
            .insert(f.entry.name.clone(), f.entry.description.clone());
    }
    for p in &d.properties {
        s.properties.insert(p.entry.name.clone());
    }
    for c in &d.corpora {
        s.dirs.insert(c.dir.clone());
        if let Some(ty) = &c.r#type {
            s.types.insert(c.dir.clone(), ty.description.clone());
        }
        s.perturbations.insert(
            c.dir.clone(),
            c.perturbations
                .iter()
                .map(|tr| (tr.id.clone(), tr.entry.clone()))
                .collect(),
        );
        s.file_converters
            .insert(c.dir.clone(), d.file_converters(&c.dir));
    }
    for t in &d.tests {
        let Some(owner) = &t.owner else {
            s.used_converters.insert(t.id.clone());
            continue;
        };
        let mut c = OwnedTest {
            description: String::new(),
            outputs: Vec::new(),
            classifier: None,
            corpora: t.corpora().into_iter().collect(),
            positions: owner.registry.positions,
            no_probe: true,
        };
        match &t.entry {
            registry::TestEntry::Suite(su) => {
                c.description = su.description.clone();
                c.outputs = su.outputs.clone();
                c.classifier = su.classifier.clone();
                c.no_probe = su.probe == Some(false);
            }
            registry::TestEntry::Converter(l) => {
                // A file converter's product declarations are described
                // with its outputs, each named
                // via/<converter>/<lang>/<pattern>, as its product's files
                // are shown, and its map names them.
                c.description = l.description.clone();
                c.outputs = l.outputs.clone();
                for o in &l.product_files {
                    c.outputs.push(registry::Output {
                        pattern: InputId::BASE.via(&t.id, &o.pattern).to_string(),
                        description: o.description.clone(),
                        inputs: o.inputs.clone(),
                    });
                }
            }
        }
        s.tests.insert(t.id.clone(), c);
    }
    for c in &d.corpora {
        let corpus = &c.dir;
        let dir = loc.at(&loc.root.corpus(corpus));
        let inputs =
            walk::inputs(tree, &dir, false).map_err(|err| match err.find::<EntryError>() {
                Some(e) => jenny::Error::typed(RefusedEntry {
                    rev: rev.clone(),
                    err: e.clone(),
                }),
                None => jenny::Error::wrap(format!("reading {dir} at {}: {err}", rev.name), err),
            })?;
        for input in inputs {
            let data = tree.read_file(&input.path).map_err(|err| {
                jenny::Error::wrap(
                    format!("reading {} at {}: {err}", input.path, rev.name),
                    err,
                )
            })?;
            s.add_archive(corpus, &input.name, &input.path, &data)
                .map_err(|err| {
                    jenny::Error::wrap(format!("{} at {}: {err}", input.path, rev.name), err)
                })?;
        }
    }
    s.unclaimed_tests();
    s.read_findings(tree, &d)?;
    s.declared = d;
    Ok(s)
}

/// What [`Snapshot::add_archive`] gathers of one archive as it reads its
/// sections. Go: the locals of addArchive that its closures share.
#[derive(Default)]
struct ArchiveState {
    /// The archive's path, from the top of the repository.
    path: String,
    /// The archive's perturbations' variants.
    perturbations: Vec<InputKey>,
    /// The variants whose declined section the archive has.
    declined: Vec<InputKey>,
    /// The inputs a section is placed in.
    with_sections: BTreeSet<InputKey>,
    /// The archive's cases, in the order found. Go: inArchive.
    in_archive: Vec<CaseKey>,
    /// The sections the loader leaves out, until the cases with no outcome
    /// file are gone, when the snapshot takes them.
    dropped: BTreeSet<String>,
}

impl Snapshot {
    /// The input of the key, made where the archive has none yet. Go:
    /// addArchive's inputOf.
    fn input_of(&mut self, st: &mut ArchiveState, k: &InputKey) -> &mut InputAt {
        if !self.inputs.contains_key(k) && k.input.kind() == Some(InputKind::Perturbation) {
            st.perturbations.push(k.clone());
        }
        self.inputs.entry(k.clone()).or_insert_with(|| InputAt {
            path: st.path.clone(),
            description: Vec::new(),
            flaws: Vec::new(),
        })
    }

    /// The input of the key, which a section is placed in. Go: addArchive's
    /// place.
    fn place(&mut self, st: &mut ArchiveState, k: &InputKey) -> &mut InputAt {
        st.with_sections.insert(k.clone());
        self.input_of(st, k)
    }

    /// Leaves a section out, with a problem that says why. Go: addArchive's
    /// drop.
    fn drop_section(&mut self, st: &mut ArchiveState, p: &str, section: &str, msg: String) {
        st.dropped.insert(section.to_owned());
        self.problem(&format!("{p}, {section}"), msg);
    }

    /// Go: addArchive's cantPlace.
    fn cant_place(&mut self, st: &mut ArchiveState, p: &str, section: &str) {
        let msg = format!(
            "the {} can't place the section in an input or a case, and leaves it out.",
            self.cmd
        );
        self.drop_section(st, p, section, msg);
    }

    /// The case of the key, made where the archive has none yet. Go:
    /// addArchive's caseOf.
    fn case_of(&mut self, st: &mut ArchiveState, ck: &CaseKey) -> &mut CaseAt {
        if !self.cases.contains_key(ck) {
            st.in_archive.push(ck.clone());
        }
        self.cases.entry(ck.clone()).or_insert_with(CaseAt::empty)
    }

    /// Reads the inputs and cases of the archive at `p`. It places each
    /// section by its name: an input's in/ sections and its other
    /// hand-written sections, and a perturbation's in/ and delete, belong
    /// to the input, its `out/<test>/<lang>/` sections to its cases, and
    /// its `via/<converter>/<lang>/` sections, a file converter's product,
    /// to the converter's case. A perturbation's declined section says why
    /// the perturbation declines the base, and it places it in no input:
    /// the report doesn't show it, and the section is a problem only where
    /// no corpus type lists the perturbation and the archive has no other
    /// section of its variant. A section it can't place is a problem, and
    /// so is a case with no outcome file, which doesn't exist. It reads
    /// what an input states and what a case's outcome is with the archive
    /// module's parsers, and fails on a section of those it can't read. Go:
    /// snapshot.addArchive.
    fn add_archive(
        &mut self,
        corpus: &str,
        name: &str,
        p: &str,
        data: &[u8],
    ) -> Result<(), jenny::Error> {
        let a = archive::parse(data);
        let base_key = InputKey::base(corpus, name);
        self.inputs.insert(
            base_key.clone(),
            InputAt {
                path: p.to_owned(),
                description: trim_space(&a.comment).to_vec(),
                flaws: Vec::new(),
            },
        );
        let mut st = ArchiveState {
            path: p.to_owned(),
            ..ArchiveState::default()
        };
        let mut sections: BTreeMap<Vec<u8>, Vec<u8>> = BTreeMap::new();
        for sec in &a.sections {
            if sections.contains_key(sec.name.as_bytes()) {
                return Err(problem(&sec.name, 0, "the section appears twice"));
            }
            sections.insert(sec.name.as_bytes().to_vec(), sec.data.clone());
            let Ok(m) = archive::parse_member(&sec.name) else {
                self.cant_place(&mut st, p, &sec.name);
                continue;
            };
            let k = InputKey {
                corpus: corpus.to_owned(),
                archive: name.to_owned(),
                input: m.input().clone(),
            };
            let top = m.top();
            if top == OUT {
                self.place(&mut st, &k);
                let ck = CaseKey {
                    c: k.clone(),
                    test: m.test().clone(),
                };
                let file = m.path();
                if file == revmap::NAME {
                    let parsed = revmap::parse(&sec.data);
                    let c = self.case_of(&mut st, &ck);
                    c.inputs = Some(InputsFile {
                        data: sec.data.clone(),
                        maps: None,
                    });
                    match parsed {
                        Err(err) => {
                            let msg = format!(
                                "the inputs file can't be read: {err}. So the {} shows no ranges for the case's files.",
                                self.cmd
                            );
                            self.problem(&format!("{p}, {}", sec.name), msg);
                        }
                        Ok(parsed) => {
                            let maps = parsed.into_iter().map(|f| (f.path.clone(), f)).collect();
                            c.inputs.as_mut().expect("set above").maps = Some(maps);
                        }
                    }
                    continue;
                }
                if file != OUTCOME_FILE {
                    let c = self.case_of(&mut st, &ck);
                    c.files.insert(file.to_owned(), sec.data.clone());
                    continue;
                }
                let c = self.case_of(&mut st, &ck);
                let o = archive::parse_outcome(&sec.data)
                    .map_err(|err| problem(&sec.name, 0, &err.to_string()))?;
                c.line = o.line();
                c.outcome = Some(o);
            } else if top == VIA {
                // A file of a file converter's product, which belongs to
                // the converter's case. A via/ of a test the registries
                // don't name over the corpus may be one, as cases::part has
                // it.
                let converter = m.test();
                let ck = CaseKey {
                    c: k.clone(),
                    test: converter.clone(),
                };
                let none = BTreeMap::new();
                if !cases::part(&m, self.file_converters.get(corpus).unwrap_or(&none)) {
                    let msg = format!(
                        "the section is a product of {converter}, and no {} registry declares a file converter named {} over testdata/{corpus}/, so the {} leaves it out{}.",
                        converter.lang(),
                        converter.name(),
                        self.cmd,
                        self.also(", and doesn't compare its case's product")
                    );
                    self.drop_section(&mut st, p, &sec.name, msg);
                    self.left_out.insert(ck);
                    continue;
                }
                self.place(&mut st, &k);
                self.case_of(&mut st, &ck)
                    .product
                    .insert(m.path().to_owned(), sec.data.clone());
            } else if top == IN || top == DELETE {
                // An input, or a variant's deleted inputs.
                self.place(&mut st, &k);
            } else if top == DECLINED {
                st.declined.push(k);
            } else if top == ABOUT {
                self.place(&mut st, &k).description = trim_space(&sec.data).to_vec();
            } else if top == FLAWS {
                let (names, ps) = archive::parse_flaws_in(&sec.name, &sec.data);
                if let Some(first) = ps.first() {
                    return Err(jenny::Error::new(first.to_string()));
                }
                self.place(&mut st, &k);
                for (i, n) in names.iter().enumerate() {
                    if !self.flaws.contains_key(n) {
                        let msg = format!(
                            "the input states {n}, and no registry lists a flaw of that name."
                        );
                        self.problem(&format!("{p}, {}, line {}", sec.name, i + 1), msg);
                    }
                }
                let c = self.inputs.get_mut(&k).expect("placed above");
                for n in names {
                    c.flaws.push(Stated { name: n, how: "" });
                }
            } else if top == PROPERTIES {
                let (stmts, ps) = archive::parse_properties_in(&sec.name, &sec.data);
                if let Some(first) = ps.first() {
                    return Err(jenny::Error::new(first.to_string()));
                }
                self.place(&mut st, &k);
                for (i, stmt) in stmts.iter().enumerate() {
                    if !self.properties.contains(&stmt.property) {
                        let msg = format!(
                            "the input states {stmt}, and no registry lists a property of that name."
                        );
                        self.problem(&format!("{p}, {}, line {}", sec.name, i + 1), msg);
                    }
                }
            } else if top == GAPS {
                let (gaps, ps) = archive::parse_gaps_in(&sec.name, &sec.data);
                if let Some(first) = ps.first() {
                    return Err(jenny::Error::new(first.to_string()));
                }
                self.place(&mut st, &k);
                for g in gaps {
                    if g.variants {
                        // The line marks hand-written variants' cases by
                        // their failure files, which shared_gaps reads once
                        // every section is placed. The base's own line for
                        // its test names the test too.
                        continue;
                    }
                    let r#where = format!("{p}, {}, line {}", sec.name, g.line);
                    let mut ck = CaseKey {
                        c: k.clone(),
                        test: g.test.clone(),
                    };
                    if !g.perturbation.is_base() {
                        // The line is the base's, and marks a case of the
                        // perturbation's variant, which is shown even where
                        // the variant has no sections.
                        ck.c = InputKey {
                            corpus: corpus.to_owned(),
                            archive: name.to_owned(),
                            input: g.perturbation.clone(),
                        };
                        self.input_of(&mut st, &ck.c);
                        if !self
                            .perturbations
                            .get(corpus)
                            .is_some_and(|t| t.contains_key(&g.perturbation))
                        {
                            let msg = format!(
                                "the line names {}, and no corpus type of testdata/{corpus}/ in a {} registry lists a perturbation named {}.",
                                ck.c.input,
                                g.perturbation.lang(),
                                g.perturbation.name()
                            );
                            self.problem(&r#where, msg);
                        }
                    }
                    if self.test(corpus, &g.test).is_none() {
                        let msg = format!(
                            "the line names the test {}, and no {} registry claims a test named {} over testdata/{corpus}/.",
                            g.test,
                            g.test.lang(),
                            g.test.name()
                        );
                        self.problem(&r#where, msg);
                    }
                    self.gaps.insert(ck.clone(), g.text);
                    self.gap_at.insert(ck, r#where);
                }
            }
        }
        let akey = ArchiveKey {
            corpus: corpus.to_owned(),
            archive: name.to_owned(),
        };
        self.sections.insert(akey.clone(), sections);
        for ck in &st.in_archive {
            let c = &self.cases[ck];
            if c.known() {
                continue;
            }
            // The case's files are under out/<test>/<lang>/, and a file
            // converter's product under via/<test>/<lang>/.
            let mut dirs = Vec::new();
            let mut has = "files";
            if !c.files.is_empty() || c.inputs.is_some() {
                dirs.push(ck.c.input.out_dir(&ck.test));
            }
            if !c.product.is_empty() {
                dirs.push(ck.c.input.via_dir(&ck.test));
                has = "files and its product,";
                if c.files.is_empty() && c.inputs.is_none() {
                    has = "its product";
                }
            }
            let msg = format!(
                "the case has {has} and no outcome file. A case exists where its outcome file does, so the {} shows no case here.",
                self.cmd
            );
            self.problem(&format!("{p}, {}", dirs.join(" and ")), msg);
            let c = self.cases.remove(ck).expect("the case checked");
            for f in c.files.keys() {
                st.dropped.insert(ck.c.input.out(&ck.test, f).to_string());
            }
            if c.inputs.is_some() {
                st.dropped
                    .insert(ck.c.input.out(&ck.test, revmap::NAME).to_string());
            }
            for f in c.product.keys() {
                st.dropped.insert(ck.c.input.via(&ck.test, f).to_string());
            }
        }
        self.dropped
            .insert(akey.clone(), std::mem::take(&mut st.dropped));
        for ck in &st.in_archive {
            if self.cases.contains_key(ck) {
                self.check_inputs(p, ck);
            }
        }
        self.shared_gaps(corpus, name, p, &a);
        let base_states: Vec<String> = self.inputs[&base_key]
            .flaws
            .iter()
            .map(|st| st.name.clone())
            .collect();
        for k in &st.declined {
            let listed = self
                .perturbations
                .get(corpus)
                .is_some_and(|t| t.contains_key(&k.input));
            if !listed && !st.with_sections.contains(k) {
                let msg = format!(
                    "no corpus type of testdata/{corpus}/ in a {} registry lists the perturbation {}, and the archive records that it declines the base.",
                    k.input.lang(),
                    k.input.name()
                );
                self.problem(&format!("{p}, {}", k.input.prefix()), msg);
            }
        }
        for k in &st.perturbations {
            let Some(tr) = self.perturbations.get(corpus).and_then(|t| t.get(&k.input)) else {
                if st.with_sections.contains(k) {
                    let msg = format!(
                        "no corpus type of testdata/{corpus}/ in a {} registry lists the perturbation {}, so the {} can't say what its variant states.",
                        k.input.lang(),
                        k.input.name(),
                        self.cmd
                    );
                    self.problem(&format!("{p}, {}", k.input.prefix()), msg);
                }
                continue;
            };
            let (names, _) = registry::variant_flaws(&tr.gives, &tr.keeps, &base_states);
            let stated: Vec<Stated> = names
                .into_iter()
                .map(|n| {
                    let how = if tr.gives.contains(&n) { GIVEN } else { KEPT };
                    Stated { name: n, how }
                })
                .collect();
            self.inputs
                .get_mut(k)
                .expect("a perturbation's variant the archive met")
                .flaws
                .extend(stated);
        }
        self.archives.insert(akey, a);
        Ok(())
    }

    /// Records the cases of an archive's hand-written variants that the
    /// base's `variant/*` lines mark, as [`cases::marks_of`] reads them from
    /// the failure files the archive commits, and a problem for each such
    /// line that marks none, which the run fails. `p` is the archive's path.
    /// Go: snapshot.sharedGaps.
    fn shared_gaps(&mut self, corpus: &str, name: &str, p: &str, a: &Archive) {
        let mut marked = BTreeSet::new(); // the lines of the base's gaps that mark a variant's case
        let marks = cases::marks_of(a);
        for (c, m) in &marks {
            if c.input.kind() != Some(InputKind::Variant) || m.gaps != GAPS {
                continue;
            }
            marked.insert(m.line);
            let ck = CaseKey {
                c: InputKey {
                    corpus: corpus.to_owned(),
                    archive: name.to_owned(),
                    input: c.input.clone(),
                },
                test: c.test.clone(),
            };
            if !self.cases.contains_key(&ck) {
                // The report leaves the case out, as one with files and no
                // outcome, so it shows no gap on it.
                continue;
            }
            self.gaps.insert(ck.clone(), m.text.clone());
            self.gap_at
                .insert(ck.clone(), format!("{p}, {GAPS}, line {}", m.line));
            self.shared.insert(ck);
        }
        let base_gaps = a
            .section(GAPS)
            .map_or_else(Vec::new, |data| archive::parse_gaps(data).0);
        for g in base_gaps {
            if !g.variants || marked.contains(&g.line) {
                continue;
            }
            let why = match a.section(&InputId::BASE.out(&g.test, FAILURE_FILE).to_string()) {
                None => format!("the base's case of {} commits no failure", g.test),
                Some(base)
                    if archive::variants(a).iter().any(|v| {
                        let own = marks.contains_key(&Case {
                            input: v.id.clone(),
                            test: g.test.clone(),
                        });
                        let got = a.section(&v.id.out(&g.test, FAILURE_FILE).to_string());
                        v.id.kind() == Some(InputKind::Variant)
                            && !own
                            && got == Some(base)
                            && cases::commits_panic(a, &v.id, &g.test)
                    }) =>
                {
                    format!(
                        "each hand-written variant's case of {} that commits the base's failure, and that the variant's own gaps don't mark, commits an outcome that says panicked, which the line doesn't mark",
                        g.test
                    )
                }
                Some(_) => format!(
                    "no hand-written variant's case of {} that the variant's own gaps don't mark commits the base's failure",
                    g.test
                ),
            };
            let msg = format!(
                "the line marks the case of {} in each hand-written variant whose failure is the base's, and it marks none: {why}. The run fails such a line.",
                g.test
            );
            self.problem(&format!("{p}, {GAPS}, line {}", g.line), msg);
        }
    }

    /// Records a problem for each way a case's inputs file disagrees with
    /// the case: a case the run runs ([`Snapshot::runs`]) and has none; one
    /// beside a case it doesn't run, whose maps the report shows none of;
    /// and, in one the report reads, each file it maps that the case lacks,
    /// each of the case's files it doesn't map but its failure file, which
    /// no inputs file maps, and each range that names a section the archive
    /// doesn't have, or lines past its last. A product's files are mapped as
    /// `via/<test>/<lang>/<path>`, except where the report leaves the
    /// product out, whose files it doesn't compare. `p` is the archive's
    /// path. Go: snapshot.checkInputs.
    fn check_inputs(&mut self, p: &str, ck: &CaseKey) {
        let dir = format!("{p}, {}", ck.c.input.out_dir(&ck.test));
        let inputs_path = format!("{dir}{}", revmap::NAME);
        let c = &self.cases[ck];
        let state = c.state();
        let runs = self.runs(ck, c);
        let Some(inputs) = &c.inputs else {
            if !runs {
                return;
            }
            let msg = if c.ran() {
                format!(
                    "the case is {state}, and has no inputs file, which every case that ran has. So the {} shows no ranges for its files.",
                    self.cmd
                )
            } else {
                format!(
                    "the case is {state}, under a test that skips no input, so a run runs it, and it has no inputs file, which every case a run runs has. So the {} shows no ranges for its files.",
                    self.cmd
                )
            };
            self.problem(&dir, msg);
            return;
        };
        if !runs {
            let msg = format!(
                "the case is {state}, and a case that didn't run has no inputs file, so the {} shows no ranges from it.",
                self.cmd
            );
            self.problem(&inputs_path, msg);
            self.dropped
                .get_mut(&ArchiveKey {
                    corpus: ck.c.corpus.clone(),
                    archive: ck.c.archive.clone(),
                })
                .expect("add_archive made the archive's set")
                .insert(ck.c.input.out(&ck.test, revmap::NAME).to_string());
            self.cases
                .get_mut(ck)
                .expect("the case checked")
                .inputs
                .as_mut()
                .expect("its inputs file")
                .maps = None;
            return;
        }
        let Some(maps) = &inputs.maps else {
            return; // it doesn't parse, which is a problem already
        };
        // An inputs file maps a product's files by the base's via/ names.
        let via = InputId::BASE.via_dir(&ck.test);
        let mut files: BTreeSet<Vec<u8>> = BTreeSet::new();
        for f in c.files.keys() {
            if f != FAILURE_FILE {
                files.insert(f.as_bytes().to_vec());
            }
        }
        for f in c.product.keys() {
            files.insert(InputId::BASE.via(&ck.test, f).to_string().into_bytes());
        }
        let sections = &self.sections[&ArchiveKey {
            corpus: ck.c.corpus.clone(),
            archive: ck.c.archive.clone(),
        }];
        let mut msgs = Vec::new();
        for (f, m) in maps {
            let name = String::from_utf8_lossy(f);
            if !files.contains(f) && !(self.left_out.contains(ck) && f.starts_with(via.as_bytes()))
            {
                msgs.push(format!(
                    "the inputs file maps {name}, and the case has no such file."
                ));
            }
            for r in &m.ranges {
                let why = bad_range(r, sections);
                if !why.is_empty() {
                    msgs.push(format!(
                        "the inputs file maps {name} to {r}, and {why}, so the {} shows no lines of the range.",
                        self.cmd
                    ));
                }
            }
        }
        for f in &files {
            if !maps.contains_key(f) {
                msgs.push(format!(
                    "the inputs file doesn't map {}, a file of the case, so the {} shows no ranges for it.",
                    String::from_utf8_lossy(f),
                    self.cmd
                ));
            }
        }
        for msg in msgs {
            self.problem(&inputs_path, msg);
        }
    }

    /// Records a problem for each test that has committed cases over a
    /// corpus, and that no registry claims over it. Go:
    /// snapshot.unclaimedTests.
    fn unclaimed_tests(&mut self) {
        let mut count: BTreeMap<(String, TestId), usize> = BTreeMap::new(); // corpus, test → cases
        for k in self.cases.keys() {
            if self.test(&k.c.corpus, &k.test).is_none() {
                *count
                    .entry((k.c.corpus.clone(), k.test.clone()))
                    .or_default() += 1;
            }
        }
        for ((corpus, test), n) in count {
            let cases = if n > 1 {
                format!("{n} cases")
            } else {
                "1 case".to_owned()
            };
            let dir = self.loc.at(&self.loc.root.corpus(&corpus));
            let msg = format!(
                "the directory holds {cases} of the test {test}, and no {} registry claims a test named {} over it.",
                test.lang(),
                test.name()
            );
            self.problem(&format!("{dir}/"), msg);
        }
    }

    /// What follows, for a command that compares two revisions, and empty
    /// for one that compares none. Go: snapshot.also.
    fn also<'a>(&self, what: &'a str) -> &'a str {
        if self.compares { what } else { "" }
    }

    /// Go: snapshot.problem.
    pub(super) fn problem(&mut self, r#where: &str, msg: String) {
        self.problems.push(Problem {
            at: self.rev.name.clone(),
            r#where: r#where.to_owned(),
            msg,
            ..Problem::default()
        });
    }
}

/// The error of a problem in an archive's section. Go: problem.
fn problem(section: &str, line: usize, msg: &str) -> jenny::Error {
    jenny::Error::new(
        archive::Problem {
            section: section.to_owned(),
            line,
            msg: msg.to_owned(),
        }
        .to_string(),
    )
}

/// Joins names as a list in prose: a, b and c. Go: andList.
pub(super) fn and_list(names: &[String]) -> String {
    match names {
        [] => String::new(),
        [one] => one.clone(),
        [head @ .., last] => format!("{} and {last}", head.join(", ")),
    }
}

/// `p` relative to `dir`, an ancestor of `p` or `p` itself. Go: relTo.
pub(super) fn rel_to(dir: &[u8], p: &[u8]) -> Vec<u8> {
    if dir == p {
        return b".".to_vec();
    }
    if dir == b"." {
        return p.to_vec();
    }
    let mut prefix = dir.to_vec();
    prefix.push(b'/');
    p.strip_prefix(prefix.as_slice()).unwrap_or(p).to_vec()
}

/// The bad range, as [`super::inputs`] reads it.
use super::inputs::bad_range;
