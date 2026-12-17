// Ported from github.com/sdboyer/hypercase/internal/report/load.go (95db1046).
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

use jenny::fs::{DirEntry, FileInfo, FileMode, Fs, Invalid, PathError, valid_path};

use super::findings::CheckKey;
use super::{Problem, Rev};
use crate::archive::{
    self, Archive, DECLINED, DELETE, FAILURE_FILE, FLAWS, GAPS, IN, InputKind, OUT, OUTCOME_FILE,
    Outcome, PASSED, PERTURBATION, PROPERTIES, SKIPPED, STOPPED, VARIANT, VIA,
};
use crate::internal::cases::{self, Case};
use crate::internal::gitfs::{Tree, WorkTree, trim_space};
use crate::internal::registry::{self, FormatError, IssueLink, Registry};
use crate::internal::{bytepath, osfs, revmap, utf8};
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
    pub(super) links: Vec<IssueLink>,
    /// The registries that give each link pattern, by path.
    pub(super) link_regs: BTreeMap<String, Vec<String>>,
    /// The description of each corpus type, by its directory.
    pub(super) types: BTreeMap<String, String>,
    /// Each test the registries claim, by name, which is unique per corpus
    /// root.
    pub(super) tests: BTreeMap<String, ClaimedTest>,
    /// Each flaw's description, by name.
    pub(super) flaws: BTreeMap<String, String>,
    /// The names of the properties the registries list.
    pub(super) properties: BTreeSet<String>,
    /// Each corpus's perturbations, by name: corpus, then perturbation, to its
    /// declaration.
    pub(super) perturbations: BTreeMap<String, BTreeMap<String, registry::Perturbation>>,
    /// The perturbations over each corpus that some registry owns, whose
    /// package writes their variants' own inputs.
    pub(super) owned: BTreeMap<String, BTreeMap<String, bool>>,
    /// The names of the file converters any registry declares over each
    /// corpus, whose cases commit a product under `via/<converter>/`.
    pub(super) file_converters: BTreeMap<String, BTreeSet<String>>,
    pub(super) inputs: BTreeMap<InputKey, InputAt>,
    pub(super) cases: BTreeMap<CaseKey, CaseAt>,
    /// The names of the converters some registry declares that no registry
    /// owns, which skip nothing, as every converter.
    pub(super) used_converters: BTreeSet<String>,
    /// The text of the gaps line that marks a case.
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
    /// `via/<converter>/` section whose converter no registry declares as a
    /// file converter over the corpus.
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

/// A test that the registries claim: a suite, or a converter its package
/// owns. Go: aTest.
pub(super) struct ClaimedTest {
    pub(super) description: String,
    /// Its output declarations, and a file converter's product
    /// declarations, each as `via/<converter>/<pattern>`.
    pub(super) outputs: Vec<registry::Output>,
    pub(super) classifier: Option<registry::Classifier>,
    pub(super) corpora: BTreeSet<String>,
    /// The registry that claims the test records that the project supplies
    /// Positions.
    pub(super) positions: bool,
    /// The registries that claim the test, by path. When two do, the test
    /// is in conflict, and the report shows neither one's description,
    /// outputs or classifier.
    pub(super) registries: Vec<String>,
    pub(super) conflict: bool,
    /// The first registry that claims the test declares it with no probe:
    /// as a converter, or as a suite whose registry records that it has
    /// none.
    pub(super) no_probe: bool,
}

impl Snapshot {
    /// The test of the name that the registries claim over the corpus, if
    /// they do. Go: snapshot.test.
    pub(super) fn test(&self, corpus: &str, name: &str) -> Option<&ClaimedTest> {
        self.tests.get(name).filter(|c| c.corpora.contains(corpus))
    }
}

/// The kinds of input: the base, which an archive's in/ has, and its
/// variants, hand-written or a perturbation's, in the order the inputs of an
/// archive sort in. Go: the constants base, variant and perturbation.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum Kind {
    Base,
    Variant,
    Perturbation,
}

/// Names an input: `<corpus>/<archive>`, then `variant/<name>` or
/// `perturbation/<name>` for a variant. Go: inputKey.
///
/// Inputs order by corpus, then archive, then the base before its
/// hand-written variants and those before its perturbations' variants, each
/// by name, so an archive's inputs sit together: the fields' order, which
/// the derived Ord compares in. Go: inputKey.compare.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(super) struct InputKey {
    pub(super) corpus: String,
    pub(super) archive: String,
    pub(super) kind: Kind,
    pub(super) name: String,
}

impl InputKey {
    /// The base of an archive.
    fn base(corpus: &str, archive: &str) -> InputKey {
        InputKey {
            corpus: corpus.to_owned(),
            archive: archive.to_owned(),
            kind: Kind::Base,
            name: String::new(),
        }
    }

    /// The prefix of the input's sections in its archive: `variant/<name>/`
    /// or `perturbation/<name>/`, and empty for the base. Go:
    /// inputKey.prefix.
    pub(super) fn prefix(&self) -> String {
        match self.kind {
            Kind::Variant => format!("{VARIANT}/{}/", self.name),
            Kind::Perturbation => format!("{PERTURBATION}/{}/", self.name),
            Kind::Base => String::new(),
        }
    }
}

/// Go: inputKey.String.
impl fmt::Display for InputKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let suffix = format!("/{}", self.prefix());
        write!(
            f,
            "{}/{}{}",
            self.corpus,
            self.archive,
            suffix.strip_suffix('/').unwrap_or(&suffix)
        )
    }
}

/// Names a case: its input, then its test, in the order cases sort in. Go:
/// caseKey, and caseKey.compare.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(super) struct CaseKey {
    pub(super) c: InputKey,
    pub(super) test: String,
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
/// files under `out/<test>/`, and, for a file converter's case, its product
/// under `via/<test>/`. A case exists at a revision when its outcome file
/// does. Go: caseAt.
pub(super) struct CaseAt {
    /// Its outcome, where its outcome file is read. add_archive leaves no
    /// case without one in the snapshot. Go: known and outcome.
    pub(super) outcome: Option<Outcome>,
    /// The outcome file, less its newline.
    pub(super) line: Vec<u8>,
    /// By path under `out/<test>/`, less outcome and inputs.
    pub(super) files: BTreeMap<String, Vec<u8>>,
    /// By path under `via/<test>/`.
    pub(super) product: BTreeMap<String, Vec<u8>>,
    /// The case's inputs file, or `None` where it has none.
    pub(super) inputs: Option<InputsFile>,
}

/// A case's inputs file: its bytes, and the reverse maps it has, by the
/// file each maps, a product's file as `via/<test>/<path>`. `maps` is
/// `None` where the report shows none of them: where the file doesn't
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
    /// `out/<test>/`, or as `via/<test>/<path>` for its product's, or
    /// `None` where the case's inputs file gives none: where the case has
    /// none, the report shows none of its maps, or it doesn't map the file.
    /// Go: caseAt.mapOf, whose nil case is `case_map_of`'s `None`.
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
    /// Whether a test skips nothing: one registry alone claims it, as a
    /// converter or as a suite whose registry records no probe, or it is a
    /// converter that no registry owns. Go: snapshot.noProbe.
    pub(super) fn no_probe(&self, name: &str) -> bool {
        match self.tests.get(name) {
            Some(c) => !c.conflict && c.no_probe,
            None => self.used_converters.contains(name),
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
    /// test's own verdict, and no gaps line marks it; it says skipped under
    /// a test that skips nothing, which the run runs and which can't keep
    /// that outcome, whether or not a gaps line marks it; or it is closed.
    pub(super) fails: bool,
    /// A gaps line marks the case and its test passed, so the gap is
    /// closed, and the run fails the case until the line goes.
    pub(super) closed: bool,
    /// The case is a known gap: a gaps line marks a case the run runs, and
    /// judges failed, its test's failure known to be wrong.
    pub(super) known_gap: bool,
    /// A gaps line marks a case that ran nothing, which the run refuses: one
    /// the probe skipped, or where converting stopped. Such a line neither
    /// fails the case nor makes it a known gap.
    pub(super) misplaced: bool,
}

/// One of the corpus root's registries, as a revision commits it. Go:
/// found.
pub(super) struct Found {
    /// From the top of the repository.
    pub(super) path: String,
    pub(super) reg: Registry,
}

/// What [`load`] reads of a revision's tree: Go's fs.FS, through
/// fs.ReadDir and fs.ReadFile. Go's ReadDir gives entries whose Info is
/// read only when asked, and load reads none of it, so a tree lists its
/// entries without reading their blobs.
pub(super) trait Revision {
    /// Go: fs.ReadFile.
    fn read_file(&self, name: &str) -> Result<Vec<u8>, jenny::Error>;
    /// The entries of a directory, sorted. Go: fs.ReadDir, of whose entries
    /// load reads the name, IsDir and Type.
    fn read_dir(&self, name: &str) -> Result<Vec<Entry>, jenny::Error>;
}

/// An entry of a directory, as [`Revision::read_dir`] lists it. Its name is
/// bytes, as git records it.
pub(super) struct Entry {
    pub(super) name: Vec<u8>,
    pub(super) is_dir: bool,
    pub(super) r#type: FileMode,
}

impl Revision for Tree {
    fn read_file(&self, name: &str) -> Result<Vec<u8>, jenny::Error> {
        Fs::read_file(self, name)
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

    fn read_dir(&self, name: &str) -> Result<Vec<Entry>, jenny::Error> {
        Ok(Fs::read_dir(self, name)?
            .into_iter()
            .map(|e| Entry {
                name: e.name().as_bytes().to_vec(),
                is_dir: e.is_dir(),
                r#type: e.type_bits(),
            })
            .collect())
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

    /// A subFS does not implement OSRootFS.
    fn os_root(&self) -> Option<&str> {
        None
    }
}

/// Reads the registries of a revision's workspace that record the corpus
/// root, which a snapshot is loaded from. It reads each of a format from
/// [`registry::OLDEST`] to [`registry::FORMAT`], and refuses another, as
/// [`unreadable`] says, for `cmd`, the command. It refuses one whose head
/// names the corpus root, and that is of a format it doesn't read, with an
/// [`UnreadRegistry`], but only once it has read the rest, so a registry
/// it refuses for any other reason is refused so, whatever their order.
/// Another corpus root's registry it leaves unread, whatever its format.
/// `module` is the workspace root and `root` the corpus root, as slash
/// paths from the top of the repository. Go: readRegistries, whose module
/// is a Go module.
pub(super) fn read_registries(
    cmd: &str,
    rev: &Rev,
    tree: &dyn SubFs,
    module: &[u8],
    root: &[u8],
) -> Result<Vec<Found>, jenny::Error> {
    let sub = sub(tree, module)?;
    let module = std::str::from_utf8(module).expect("a subtree's directory is UTF-8");
    let (pkgs, err) = registry::find_fs(sub.as_fs());
    if let Some(err) = err {
        return Err(jenny::Error::wrap(
            format!("finding the registries at {}: {err}", rev.name),
            err,
        ));
    }
    let rel = rel_to(module.as_bytes(), root);
    let mut out = Vec::new();
    let mut unread: Option<UnreadRegistry> = None;
    for pkg in pkgs {
        let p = path_join(&[module, &pkg, "testdata", registry::NAME]);
        let data = Fs::read_file(tree, &p).map_err(|err| {
            jenny::Error::wrap(format!("reading {p} at {}: {err}", rev.name), err)
        })?;
        let head = registry::peek(&data);
        if let Ok(h) = &head
            && h.corpus_root.as_bytes() != rel
        {
            continue;
        }
        match (head, registry::parse_any(&data)) {
            (Ok(_), Err(err)) if err.find::<FormatError>().is_some() => {
                if unread.is_none() {
                    let format = err.find::<FormatError>().expect("found above").format;
                    unread = Some(UnreadRegistry {
                        path: p.clone(),
                        format,
                        err: unreadable(cmd, &p, rev, err),
                    });
                }
            }
            // What it can't tell of its head is why it is refused.
            (Err(perr), _) => return Err(unreadable(cmd, &p, rev, perr)),
            (Ok(_), Err(err)) => return Err(unreadable(cmd, &p, rev, err)),
            (Ok(_), Ok(g)) => out.push(Found { path: p, reg: g }),
        }
    }
    if let Some(u) = unread {
        return Err(jenny::Error::typed(u));
    }
    Ok(out)
}

/// A registry of the corpus root of a format this hypercase doesn't read,
/// by its path from the top of the repository, and what the command says
/// of it. Go: formatError.
#[derive(Clone, Debug)]
pub(super) struct UnreadRegistry {
    pub(super) path: String,
    pub(super) format: i64,
    pub(super) err: jenny::Error,
}

impl fmt::Display for UnreadRegistry {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.err.fmt(f)
    }
}

impl std::error::Error for UnreadRegistry {}

/// What `cmd`, the command, says of a base it reads nothing at, since a
/// registry of the corpus root there, `fe`'s, is of a format this hypercase
/// doesn't read: that it shows no change since the base, only the corpus
/// at head. Go: unreadBase.
pub(super) fn unread_base(cmd: &str, fe: &UnreadRegistry, base: &Rev, head: &Rev) -> String {
    let reads = if registry::OLDEST == registry::FORMAT {
        format!("format {}", registry::FORMAT)
    } else {
        format!("formats {} to {}", registry::OLDEST, registry::FORMAT)
    };
    format!(
        "{} at {} has registry format {}, and this hypercase reads {reads}, so the {cmd} shows no change since {}, only the corpus at {}.",
        fe.path, base.name, fe.format, base.name, head.name
    )
}

/// Go: path.Join, of slash paths that are UTF-8.
pub(super) fn path_join(elem: &[&str]) -> String {
    jenny::fs::join(elem)
}

/// The error of a registry that can't be read. One of a format older than
/// [`registry::OLDEST`] gives its format and the oldest this hypercase
/// reads, and one of a newer format than [`registry::FORMAT`] says which
/// hypercase `cmd`, the command, reads it: a commit's, or, in the working
/// tree, which has no commit, the one its workspace requires, each run as
/// the command was, where it was. Go: unreadable.
pub(super) fn unreadable(cmd: &str, p: &str, rev: &Rev, err: jenny::Error) -> jenny::Error {
    if let Some(fe) = err.find::<FormatError>() {
        if fe.format < registry::OLDEST {
            return jenny::Error::new(format!(
                "{p} at {} has registry format {}, and the oldest format this hypercase reads is {}.",
                rev.name,
                fe.format,
                registry::OLDEST
            ));
        }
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
        return jenny::Error::new(format!(
            "{p} at {} has registry format {}, and the newest format this hypercase reads is {}.\n{advice}",
            rev.name,
            fe.format,
            registry::FORMAT
        ));
    }
    jenny::Error::wrap(format!("{p} at {} can't be read: {err}", rev.name), err)
}

/// Reads the corpus root at a revision, from the registries that record
/// it, for `cmd`, the command, which compares the revision with another
/// where `compares` says so: every archive in the corpora they declare,
/// and each of their packages' findings files. `root` is the corpus root,
/// as a slash path from the top of the repository. Go: load.
pub(super) fn load(
    cmd: &'static str,
    compares: bool,
    rev: &Rev,
    tree: &dyn Revision,
    root: &[u8],
    regs: &[Found],
) -> Result<Snapshot, jenny::Error> {
    let mut s = Snapshot {
        cmd,
        compares,
        rev: rev.clone(),
        root: root.to_vec(),
        links: Vec::new(),
        link_regs: BTreeMap::new(),
        types: BTreeMap::new(),
        tests: BTreeMap::new(),
        flaws: BTreeMap::new(),
        properties: BTreeSet::new(),
        perturbations: BTreeMap::new(),
        owned: BTreeMap::new(),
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
    let mut declared = BTreeSet::new(); // the corpora's directories
    for f in regs {
        let g = &f.reg;
        s.links.extend(g.issue_links.iter().cloned());
        for l in &g.issue_links {
            let regs = s.link_regs.entry(l.pattern.clone()).or_default();
            if !regs.contains(&f.path) {
                regs.push(f.path.clone());
            }
        }
        for p in &g.flaws {
            s.flaws
                .entry(p.name.clone())
                .or_insert_with(|| p.description.clone());
        }
        for p in &g.properties {
            s.properties.insert(p.name.clone());
        }
        for ty in &g.types {
            declared.insert(ty.dir.clone());
            s.types
                .entry(ty.dir.clone())
                .or_insert_with(|| ty.description.clone());
            let perturbations = s.perturbations.entry(ty.dir.clone()).or_default();
            let owned = s.owned.entry(ty.dir.clone()).or_default();
            for tr in &ty.perturbations {
                perturbations
                    .entry(tr.name.clone())
                    .or_insert_with(|| tr.clone());
                let o = owned.entry(tr.name.clone()).or_default();
                *o = *o || tr.owned;
            }
        }
        let mut claim = |name: &str,
                         description: &str,
                         outputs: Vec<registry::Output>,
                         classifier: Option<registry::Classifier>,
                         corpora: &[String],
                         no_probe: bool| {
            let c = s
                .tests
                .entry(name.to_owned())
                .or_insert_with(|| ClaimedTest {
                    description: description.to_owned(),
                    outputs,
                    classifier,
                    corpora: BTreeSet::new(),
                    positions: g.positions,
                    registries: Vec::new(),
                    conflict: false,
                    no_probe,
                });
            if !c.registries.contains(&f.path) {
                c.registries.push(f.path.clone());
            }
            for corpus in corpora {
                declared.insert(corpus.clone());
                c.corpora.insert(corpus.clone());
            }
        };
        for suite in &g.suites {
            claim(
                &suite.name,
                &suite.description,
                suite.outputs.clone(),
                suite.classifier.clone(),
                &suite.corpora,
                suite.probe == Some(false),
            );
        }
        for l in &g.converters {
            if l.file {
                for corpus in &l.corpora {
                    s.file_converters
                        .entry(corpus.clone())
                        .or_default()
                        .insert(l.name.clone());
                }
            }
            if l.owned {
                // A file converter's product declarations are described
                // with its outputs, each named via/<converter>/<pattern>,
                // as its product's files are shown, and its map names them.
                let mut outputs = l.outputs.clone();
                for o in &l.product_files {
                    outputs.push(registry::Output {
                        pattern: format!("{VIA}/{}/{}", l.name, o.pattern),
                        description: o.description.clone(),
                        inputs: o.inputs.clone(),
                    });
                }
                claim(&l.name, &l.description, outputs, None, &l.corpora, true);
            } else {
                s.used_converters.insert(l.name.clone());
            }
        }
    }
    let mut conflicts = Vec::new();
    for (name, c) in &mut s.tests {
        if c.registries.len() > 1 {
            conflicts.push(format!(
                "{} each claim the test {name}, and a test's name is unique per corpus root, so the {cmd} shows neither one's description of it.",
                and_list(&c.registries)
            ));
            c.description = String::new();
            c.outputs = Vec::new();
            c.classifier = None;
            c.conflict = true;
        }
    }
    for msg in conflicts {
        s.problem("", msg);
    }
    for corpus in &declared {
        let dir = bytepath::join(&[root, b"testdata", corpus.as_bytes()]);
        let entries = match fs_name("readdir", &dir).and_then(|d| tree.read_dir(d)) {
            Err(err) if err.is_not_exist() => continue, // a declared directory that doesn't exist yet
            Err(err) => {
                return Err(jenny::Error::wrap(
                    format!("reading {} at {}: {err}", utf8::to_string(&dir), rev.name),
                    err,
                ));
            }
            Ok(entries) => entries,
        };
        for e in entries {
            let Some(name) = e.name.strip_suffix(b".txtar") else {
                continue;
            };
            if e.is_dir {
                continue;
            }
            let p = bytepath::join(&[&dir, &e.name]);
            if !e.r#type.is_regular() {
                return Err(jenny::Error::new(format!(
                    "{} at {} is not a regular file, and an archive is one",
                    String::from_utf8_lossy(&p),
                    rev.name
                )));
            }
            let data = fs_name("readfile", &p)
                .and_then(|p| tree.read_file(p))
                .map_err(|err| {
                    jenny::Error::wrap(
                        format!("reading {} at {}: {err}", utf8::to_string(&p), rev.name),
                        err,
                    )
                })?;
            // A tree reads no file whose name isn't UTF-8.
            let p = String::from_utf8(p).expect("a path the tree read is UTF-8");
            let name =
                std::str::from_utf8(name).expect("the name of a file the tree read is UTF-8");
            s.add_archive(corpus, name, &p, &data)
                .map_err(|err| jenny::Error::wrap(format!("{p} at {}: {err}", rev.name), err))?;
        }
    }
    s.unclaimed_tests();
    s.read_findings(tree, regs)?;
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
    /// The archive's cases, in the order found.
    cases: Vec<CaseKey>,
    /// The sections the loader leaves out, until the cases with no outcome
    /// file are gone, when the snapshot takes them.
    dropped: BTreeSet<String>,
}

impl Snapshot {
    /// The input of the key, made where the archive has none yet. Go:
    /// addArchive's inputOf.
    fn input_of(&mut self, st: &mut ArchiveState, k: &InputKey) -> &mut InputAt {
        if !self.inputs.contains_key(k) && k.kind == Kind::Perturbation {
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
            st.cases.push(ck.clone());
        }
        self.cases.entry(ck.clone()).or_insert_with(CaseAt::empty)
    }

    /// Reads the inputs and cases of the archive at `p`. It places each
    /// section by its name: an input's in/ sections and its other
    /// hand-written sections, and a perturbation's in/ and delete, belong
    /// to the input, its `out/<test>/` sections to its cases, and its
    /// `via/<converter>/` sections, a file converter's product, to the
    /// converter's case. A perturbation's declined section says why the
    /// perturbation declines the base, and it places it in no input: the
    /// report doesn't show it, and the section is a problem only where no
    /// corpus type lists the perturbation and the archive has no other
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
            let (input, rest) = archive::split_input(&sec.name);
            let mut k = base_key.clone();
            if let Some((kind, vname)) = input {
                if vname.is_empty() || rest.is_empty() {
                    self.cant_place(&mut st, p, &sec.name);
                    continue;
                }
                k = InputKey {
                    corpus: corpus.to_owned(),
                    archive: name.to_owned(),
                    kind: match kind {
                        InputKind::Variant => Kind::Variant,
                        InputKind::Perturbation => Kind::Perturbation,
                    },
                    name: vname.to_owned(),
                };
            }
            let kind = input.map(|(kind, _)| kind);
            let (top, below) = cut(rest, "/");
            if top == OUT {
                let (test, file) = cut(below, "/");
                if test.is_empty() || file.is_empty() || !valid_path(below) {
                    self.cant_place(&mut st, p, &sec.name);
                    continue;
                }
                self.place(&mut st, &k);
                let ck = CaseKey {
                    c: k.clone(),
                    test: test.to_owned(),
                };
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
                // the converter's case.
                let (converter, file) = cut(below, "/");
                if converter.is_empty() || file.is_empty() || !valid_path(below) {
                    self.cant_place(&mut st, p, &sec.name);
                    continue;
                }
                let ck = CaseKey {
                    c: k.clone(),
                    test: converter.to_owned(),
                };
                if !self
                    .file_converters
                    .get(corpus)
                    .is_some_and(|l| l.contains(converter))
                {
                    let msg = format!(
                        "the section is a product of {converter}, and no registry declares a file converter of that name over testdata/{corpus}/, so the {} leaves it out{}.",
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
                    .insert(file.to_owned(), sec.data.clone());
            } else if (top == IN && !below.is_empty()) || (kind.is_some() && rest == DELETE) {
                // An input, or a variant's deleted inputs.
                self.place(&mut st, &k);
            } else if kind == Some(InputKind::Perturbation) && rest == DECLINED {
                st.declined.push(k);
            } else if kind == Some(InputKind::Variant) && rest == archive::ABOUT {
                self.place(&mut st, &k).description = trim_space(&sec.data).to_vec();
            } else if kind != Some(InputKind::Perturbation) && rest == FLAWS {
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
            } else if kind != Some(InputKind::Perturbation) && rest == PROPERTIES {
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
            } else if kind != Some(InputKind::Perturbation) && rest == GAPS {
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
                    if !g.perturbation.is_empty() {
                        // The line is the base's, and marks a case of the
                        // perturbation's variant, which is shown even where
                        // the variant has no sections.
                        ck.c = InputKey {
                            corpus: corpus.to_owned(),
                            archive: name.to_owned(),
                            kind: Kind::Perturbation,
                            name: g.perturbation.clone(),
                        };
                        self.input_of(&mut st, &ck.c);
                        if !self
                            .perturbations
                            .get(corpus)
                            .is_some_and(|t| t.contains_key(&g.perturbation))
                        {
                            let msg = format!(
                                "the line names perturbation/{}, and no corpus type of testdata/{corpus}/ lists a perturbation of that name.",
                                g.perturbation
                            );
                            self.problem(&r#where, msg);
                        }
                    }
                    if self.test(corpus, &g.test).is_none() {
                        let msg = format!(
                            "the line names the test {}, and no registry claims a test of that name over testdata/{corpus}/.",
                            g.test
                        );
                        self.problem(&r#where, msg);
                    }
                    self.gaps.insert(ck.clone(), g.text);
                    self.gap_at.insert(ck, r#where);
                }
            } else {
                self.cant_place(&mut st, p, &sec.name);
            }
        }
        let akey = ArchiveKey {
            corpus: corpus.to_owned(),
            archive: name.to_owned(),
        };
        self.sections.insert(akey.clone(), sections);
        for ck in &st.cases {
            let c = &self.cases[ck];
            if c.known() {
                continue;
            }
            // The case's files are under out/<test>/, and a file
            // converter's product under via/<test>/.
            let mut dirs = Vec::new();
            let mut has = "files";
            if !c.files.is_empty() || c.inputs.is_some() {
                dirs.push(format!("{}{OUT}/{}/", ck.c.prefix(), ck.test));
            }
            if !c.product.is_empty() {
                dirs.push(format!("{}{VIA}/{}/", ck.c.prefix(), ck.test));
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
            let out = format!("{}{OUT}/{}/", ck.c.prefix(), ck.test);
            for f in c.files.keys() {
                st.dropped.insert(format!("{out}{f}"));
            }
            if c.inputs.is_some() {
                st.dropped.insert(format!("{out}{}", revmap::NAME));
            }
            for f in c.product.keys() {
                st.dropped
                    .insert(format!("{}{VIA}/{}/{f}", ck.c.prefix(), ck.test));
            }
        }
        self.dropped
            .insert(akey.clone(), std::mem::take(&mut st.dropped));
        for ck in &st.cases {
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
                .is_some_and(|t| t.contains_key(&k.name));
            if !listed && !st.with_sections.contains(k) {
                let msg = format!(
                    "no corpus type of testdata/{corpus}/ lists the perturbation {}, and the archive records that it declines the base.",
                    k.name
                );
                self.problem(&format!("{p}, {}", k.prefix()), msg);
            }
        }
        for k in &st.perturbations {
            let Some(tr) = self.perturbations.get(corpus).and_then(|t| t.get(&k.name)) else {
                if st.with_sections.contains(k) {
                    let msg = format!(
                        "no corpus type of testdata/{corpus}/ lists the perturbation {}, so the {} can't say what its variant states.",
                        k.name, self.cmd
                    );
                    self.problem(&format!("{p}, {}", k.prefix()), msg);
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
            if c.kind != VARIANT || m.gaps != GAPS {
                continue;
            }
            marked.insert(m.line);
            let ck = CaseKey {
                c: InputKey {
                    corpus: corpus.to_owned(),
                    archive: name.to_owned(),
                    kind: Kind::Variant,
                    name: c.name.clone(),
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
            let failure = format!("{OUT}/{}/{FAILURE_FILE}", g.test);
            let why = match a.section(&failure) {
                None => format!("the base's case of {} commits no failure", g.test),
                Some(base)
                    if archive::variants(a).iter().any(|v| {
                        let own = marks.contains_key(&Case {
                            kind: VARIANT.to_owned(),
                            name: v.name.clone(),
                            test: g.test.clone(),
                        });
                        let got = a.section(&format!("{}{failure}", v.prefix()));
                        v.kind == InputKind::Variant
                            && !own
                            && got == Some(base)
                            && cases::commits_panic(a, &v.prefix(), &g.test)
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
    /// `via/<test>/<path>`, except where the report leaves the product out,
    /// whose files it doesn't compare. `p` is the archive's path. Go:
    /// snapshot.checkInputs.
    fn check_inputs(&mut self, p: &str, ck: &CaseKey) {
        let dir = format!("{p}, {}{OUT}/{}/", ck.c.prefix(), ck.test);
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
                .insert(format!(
                    "{}{OUT}/{}/{}",
                    ck.c.prefix(),
                    ck.test,
                    revmap::NAME
                ));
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
        let via = format!("{VIA}/{}/", ck.test);
        let mut files: BTreeSet<Vec<u8>> = BTreeSet::new();
        for f in c.files.keys() {
            if f != FAILURE_FILE {
                files.insert(f.as_bytes().to_vec());
            }
        }
        for f in c.product.keys() {
            files.insert(format!("{via}{f}").into_bytes());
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
        let mut count: BTreeMap<(String, String), usize> = BTreeMap::new(); // corpus, test → cases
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
            let dir = bytepath::join(&[&self.root, b"testdata", corpus.as_bytes()]);
            let msg = format!(
                "the directory holds {cases} of the test {test}, and no registry claims a test of that name over it."
            );
            self.problem(&format!("{}/", String::from_utf8_lossy(&dir)), msg);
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

/// Go: strings.Cut, of which the found flag is dropped.
pub(super) fn cut<'a>(s: &'a str, sep: &str) -> (&'a str, &'a str) {
    s.split_once(sep).unwrap_or((s, ""))
}

/// The bad range, as [`super::inputs`] reads it.
use super::inputs::bad_range;
