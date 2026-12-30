// Ported from github.com/sdboyer/hypercase/internal/report/load.go (14b8f25f).
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

use jenny::fs::{FileMode, Fs};

use super::findings::CheckKey;
use super::report::Located;
use super::{Problem, Rev};
use crate::archive::{
    self, ABOUT, Archive, CaseId, DECLINED, DELETE, DIFFERENCES, FAILURE_FILE, FLAWS, GAPS, IN,
    InputId, InputKind, OUT, OUTCOME_FILE, Outcome, PASSED, PROPERTIES, SKIPPED, STOPPED, TestId, VIA,
};
use crate::internal::cases::{self, Case};
use crate::internal::crosscheck::langs;
use crate::internal::gitfs::{Tree, WorkTree, trim_space};
use crate::internal::registry::{
    self, DeclaredFailure, Disagreement, FormatError, IssueLink, Refusal, RootCheckError, SetError,
    SetFailure,
};
use crate::internal::revmap;
use crate::internal::root as introot;
use crate::internal::walk::{self, Entry, EntryError, Listing};
use crate::internal::{rootlock, subtree};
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
    /// The cases whose product the report leaves out: those with a member
    /// under `via/<converter>/` in a packed file that no update writes, as
    /// a revision whose registries declare no file converter of that name
    /// over the corpus has.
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
    /// declarations, each as `via/<converter>/<pattern>`.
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
    /// The text of the gap that marks the input itself, a perturbation's
    /// variant, or empty where none does. `gap_closed` and `gap_unrecorded`
    /// are how the run judges it, as [`Snapshot::judge_variant_gaps`] sets
    /// them.
    pub(super) gap: Vec<u8>,
    pub(super) gap_closed: bool,
    pub(super) gap_unrecorded: bool,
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

/// A case's inputs file: its bytes, and its reverse maps, by the file each
/// maps, a product's file as `via/<test>/<lang>/<path>`: in `maps`, each
/// as [`revmap::File::resolve`] resolves it in the case's language, naming
/// the sections the archive commits, which the report shows, and in
/// `written`, each as the file writes it, its ranges in the same order.
/// `maps` and `written` are `None` where the report shows none of them:
/// where the file doesn't parse, or the case didn't run. Go: inputsFile.
pub(super) struct InputsFile {
    pub(super) data: Vec<u8>,
    pub(super) maps: Option<BTreeMap<Vec<u8>, revmap::File>>,
    pub(super) written: Option<BTreeMap<Vec<u8>, revmap::File>>,
}

impl InputsFile {
    /// The inputs file's bytes less its maps of the files whose paths, as
    /// the file writes them, are under `prefix`, as [`revmap::format`]
    /// writes what is left, or its bytes where `prefix` is empty or the
    /// report reads no maps from it. Go: inputsFile.less.
    pub(super) fn less(&self, prefix: &str) -> Vec<u8> {
        let Some(written) = self.written.as_ref().filter(|_| !prefix.is_empty()) else {
            return self.data.clone();
        };
        let files: Vec<revmap::File> = written
            .values()
            .filter(|f| !f.path.starts_with(prefix.as_bytes()))
            .cloned()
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
    /// map the file. Its ranges name the sections the archive commits them
    /// in. Go: caseAt.mapOf, whose nil case is `case_map_of`'s `None`.
    pub(super) fn map_of(&self, path: &str) -> Option<&revmap::File> {
        self.inputs.as_ref()?.maps.as_ref()?.get(path.as_bytes())
    }
}

/// [`CaseAt::map_of`] of a case that may not be. Go: caseAt.mapOf, of a
/// nil case.
pub(super) fn case_map_of<'a>(c: Option<&'a CaseAt>, path: &str) -> Option<&'a revmap::File> {
    c?.map_of(path)
}

/// The reverse map of a case's file as [`case_map_of`] gives it, but as
/// the inputs file writes it, with no language in its names. Go:
/// caseAt.writtenOf, of a case that may be nil.
pub(super) fn case_written_of<'a>(c: Option<&'a CaseAt>, path: &str) -> Option<&'a revmap::File> {
    c?.map_of(path)?;
    c?.inputs.as_ref()?.written.as_ref()?.get(path.as_bytes())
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
    /// The tree as [`subtree::read_declared`] reads it. Go: the fs.FS
    /// itself.
    fn fs(&self) -> &dyn Fs;
}

impl Revision for Tree {
    fn read_file(&self, name: &str) -> Result<Vec<u8>, jenny::Error> {
        Fs::read_file(self, name)
    }

    fn fs(&self) -> &dyn Fs {
        self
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

    fn fs(&self) -> &dyn Fs {
        self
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

    fn fs(&self) -> &dyn Fs {
        self
    }
}

/// Reads the corpus root's registries at a revision, merged as a
/// [`registry::Declared`], which a snapshot is loaded from. Registries the
/// set refuses, or that disagree, or of a language none of whose registries
/// records the root-package check, are an [`UnreadSet`], which says why,
/// for `cmd`, the command. Go: readRegistries.
pub(super) fn read_registries(
    cmd: &str,
    rev: &Rev,
    tree: &dyn Fs,
    loc: &Located,
) -> Result<registry::Declared, jenny::Error> {
    let unread = |errs, disagreements, unchecked| {
        jenny::Error::typed(UnreadSet {
            cmd: cmd.to_owned(),
            rev: rev.clone(),
            errs,
            disagreements,
            unchecked,
        })
    };
    match registry::read_declared(tree, &loc.dir, false) {
        Ok(d) => {
            let unchecked = d.unchecked();
            if unchecked.is_empty() {
                Ok(d)
            } else {
                Err(unread(Vec::new(), Vec::new(), unchecked))
            }
        }
        Err(DeclaredFailure::Set(SetFailure::Refused(errs))) => {
            Err(unread(errs, Vec::new(), Vec::new()))
        }
        Err(DeclaredFailure::Disagree(ds)) => Err(unread(Vec::new(), ds.0, Vec::new())),
        Err(DeclaredFailure::Set(SetFailure::Reading(err))) => Err(jenny::Error::wrap(
            format!("finding the registries at {}: {err}", rev.name),
            err,
        )),
    }
}

/// The Go registries of packages, each by its directory under the corpus
/// root at the top of the repository, merged as [`registry::declare`]
/// merges them, in the order of their directories. Go: declare, of
/// view_test.go, which the tests that load a snapshot load from.
#[cfg(test)]
pub(super) fn declare(regs: Vec<(&str, registry::Registry)>) -> registry::Declared {
    let regs: BTreeMap<&str, registry::Registry> = regs.into_iter().collect();
    declare_regs(
        regs.into_iter()
            .map(|(dir, g)| reg_at(crate::toolchain::LANG.go, dir, g))
            .collect(),
    )
}

/// `regs`, merged in their order, as [`registry::declare`] merges them.
/// Go: declareRegs, of view_test.go.
#[cfg(test)]
pub(super) fn declare_regs(regs: Vec<registry::Reg>) -> registry::Declared {
    registry::declare(registry::Set {
        regs,
        roots: Vec::new(),
    })
    .unwrap_or_else(|err| panic!("{err}"))
}

/// The registry `g` of the package of the language `lang` in `dir`, under
/// the corpus root at the top of the repository. Go: regAt, of
/// view_test.go.
#[cfg(test)]
pub(super) fn reg_at(lang: &str, dir: &str, g: registry::Registry) -> registry::Reg {
    use crate::internal::root::{harness_of, parse_package, top_dir};
    let pkg = parse_package(dir).unwrap_or_else(|err| panic!("{err}"));
    registry::Reg {
        lang: lang.to_owned(),
        package: harness_of(&top_dir(), &pkg),
        dir: pkg,
        registry: std::rc::Rc::new(g),
    }
}

/// Loads a tree of the files given, by path, as [`load`] does, once
/// [`harnessed`] moves each file an update writes out of the archives that
/// have it. Go: loadHarnessed, of view_test.go, whose tree is an
/// fstest.MapFS.
#[cfg(test)]
pub(super) fn load_harnessed(
    cmd: &'static str,
    compares: bool,
    rev: &Rev,
    files: BTreeMap<String, Vec<u8>>,
    loc: &Located,
    d: registry::Declared,
) -> Result<Snapshot, jenny::Error> {
    let tree = crate::archive::View::new(harnessed(files, &d));
    load(cmd, compares, rev, &tree, loc, d)
}

/// `files`, a corpus root at the top of the repository, with each
/// update-written section of each archive of a corpus's directory moved to
/// the member an update writes of it, in the archive's packed file in the
/// harness directory of the package that `d` says writes it: the package
/// that owns the test, for a case's file, and the one that owns the
/// perturbation, for a perturbation's variant's in/, delete and declined. A
/// section of a test or perturbation no package owns goes to the harness
/// directory of the first registry of its language, where no update writes
/// it. Go: harnessed, of view_test.go.
#[cfg(test)]
pub(super) fn harnessed(
    files: BTreeMap<String, Vec<u8>>,
    d: &registry::Declared,
) -> BTreeMap<String, Vec<u8>> {
    let mut out = BTreeMap::new();
    // By packed file: its members, by name.
    let mut members: BTreeMap<String, BTreeMap<String, Vec<u8>>> = BTreeMap::new();
    for (p, data) in files {
        let found = p
            .strip_prefix("testdata/")
            .and_then(|rest| rest.split_once('/'))
            .and_then(|(corpus, file)| Some((corpus, file.strip_suffix(".txtar")?)))
            .filter(|(_, name)| !name.contains('/') && data.ends_with(b"\n"));
        let Some((corpus, name)) = found else {
            out.insert(p, data);
            continue;
        };
        let a = archive::parse(&data);
        let mut hand = Archive {
            comment: a.comment,
            sections: Vec::new(),
        };
        for sec in a.sections {
            let m = match archive::parse_member(&sec.name) {
                Ok(m) if !m.hand_written() => m,
                _ => {
                    hand.sections.push(sec);
                    continue;
                }
            };
            let g = writer_of(d, corpus, &m);
            let file = format!(
                "{}/{}",
                registry::dir_of(&g.lang, &g.dir),
                subtree::packed_file(corpus, name)
            );
            members
                .entry(file)
                .or_default()
                .insert(m.harness_path(), sec.data);
        }
        out.insert(p.clone(), hand.format());
    }
    for (file, ms) in members {
        let data = subtree::pack(&ms).unwrap_or_else(|err| panic!("{err}"));
        out.insert(file, data);
    }
    out
}

/// The registry, of `d`, of the package whose update writes the file of the
/// member `m` of an archive of the corpus, as [`harnessed`] says. Go:
/// writerOf, of view_test.go.
#[cfg(test)]
fn writer_of<'d>(
    d: &'d registry::Declared,
    corpus: &str,
    m: &archive::Member,
) -> &'d registry::Reg {
    let (r#in, top) = (m.input(), m.top());
    let mut lang = m.test().lang();
    if r#in.kind() == Some(InputKind::Perturbation) && [IN, DELETE, DECLINED].contains(&top) {
        lang = r#in.lang();
        if let Some(cp) = d
            .corpus(corpus)
            .and_then(|c| c.perturbations.iter().find(|cp| cp.id == *r#in))
        {
            return &cp.owner;
        }
    } else if let Some(owner) = d.test(m.test()).and_then(|t| t.owner.as_ref()) {
        return owner;
    }
    d.regs
        .iter()
        .find(|g| g.lang == lang)
        .unwrap_or_else(|| panic!("no {lang} registry for the harness directory of {m}"))
}

/// Whether `d`, a revision's registries merged, has a registry, which
/// records the corpus root. Go: registered.
pub(super) fn registered(d: &registry::Declared) -> bool {
    !d.regs.is_empty()
}

/// A revision's registries that a [`registry::Set`] of the corpus root
/// refuses, `errs`, or that disagree, `disagreements`, or of languages none
/// of whose registries records the root-package check, `unchecked`, as
/// `cmd`, the command, read them; one of the three has some. Go: unreadSet.
#[derive(Clone, Debug)]
pub(super) struct UnreadSet {
    pub(super) cmd: String,
    pub(super) rev: Rev,
    pub(super) errs: Vec<SetError>,
    pub(super) disagreements: Vec<Disagreement>,
    pub(super) unchecked: Vec<RootCheckError>,
}

impl UnreadSet {
    /// The first registry the set refuses, by its path from the top of the
    /// repository, or "" for registries that disagree, or that lack a
    /// root-package check. Go: path.
    pub(super) fn path(&self) -> String {
        match self.errs.first() {
            Some(se) => se.path.clone(),
            None => String::new(),
        }
    }
}

/// Go: unreadSet.Error: what [`unreadable`] says of each registry, and
/// each disagreement, and each language that lacks a root-package check, a
/// line each.
impl fmt::Display for UnreadSet {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let mut msgs: Vec<String> = self
            .errs
            .iter()
            .map(|se| unreadable(&self.cmd, &se.path, &self.rev, &se.why).to_string())
            .collect();
        for d in &self.disagreements {
            msgs.push(format!(
                "the registries at {} disagree: {}\n{}",
                self.rev.name, d.fact, d.fix
            ));
        }
        for u in &self.unchecked {
            msgs.push(format!("at {}, {u}.\n{}", self.rev.name, u.fix()));
        }
        f.write_str(&msgs.join("\n"))
    }
}

impl std::error::Error for UnreadSet {}

/// What the command says of a base whose registries a set refuses, or that
/// disagree, or that lack a root-package check, `e`'s: why of each, and
/// that it shows no change since the base, only the corpus at head. The
/// base can't be changed, so it gives no fix. Go: unreadBase.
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
    if !e.unchecked.is_empty() {
        let whys: Vec<String> = e
            .unchecked
            .iter()
            .map(|u| format!("at {}, {u}.", e.rev.name))
            .collect();
        return format!("{}\n{shows}", whys.join("\n"));
    }
    let whats: Vec<String> = e
        .errs
        .iter()
        .map(|se| refusal(&se.path, &e.rev, &se.why))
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
        Refusal::Unowned(err) | Refusal::Parse(err) => {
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
        Refusal::Unowned(err) | Refusal::Parse(err) => err,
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
        root: loc.dir.dir().as_bytes().to_vec(),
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
            let p = g.path();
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
        if !c.types.is_empty() {
            s.types.insert(c.dir.clone(), c.description.clone());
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
                // with its outputs, each named via/<converter>/<pattern>,
                // as its product's files are shown, and its map names them.
                c.description = l.description.clone();
                c.outputs = l.outputs.clone();
                for o in &l.product_files {
                    c.outputs.push(registry::Output {
                        pattern: revmap::product(&InputId::BASE, t.id.name(), &o.pattern),
                        description: o.description.clone(),
                        inputs: o.inputs.clone(),
                    });
                }
            }
        }
        s.tests.insert(t.id.clone(), c);
    }
    let mut read: BTreeMap<String, BTreeSet<String>> = BTreeMap::new(); // by corpus: the archives read
    for c in &d.corpora {
        let corpus = &c.dir;
        let dir = loc.at(&introot::corpus(corpus));
        let inputs =
            walk::inputs(tree, &dir, false).map_err(|err| match err.find::<EntryError>() {
                Some(e) => jenny::Error::typed(RefusedEntry {
                    rev: rev.clone(),
                    err: e.clone(),
                }),
                None => jenny::Error::wrap(format!("reading {dir} at {}: {err}", rev.name), err),
            })?;
        let names = read.entry(corpus.clone()).or_default();
        for input in inputs {
            names.insert(input.name.clone());
            let data = tree.read_file(&input.path).map_err(|err| {
                jenny::Error::wrap(
                    format!("reading {} at {}: {err}", input.path, rev.name),
                    err,
                )
            })?;
            s.add_archive(tree, &d, corpus, &input.name, &input.path, &data)
                .map_err(|err| {
                    jenny::Error::wrap(format!("{} at {}: {err}", input.path, rev.name), err)
                })?;
        }
    }
    s.read_harness_dirs(tree, &d, &read)?;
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
    /// The archive's cases, in the order found. Go: inArchive.
    in_archive: Vec<CaseKey>,
    /// The variants a gap marks.
    marking: Vec<InputKey>,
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
            gap: Vec::new(),
            gap_closed: false,
            gap_unrecorded: false,
        })
    }

    /// Go: addArchive's cantPlace.
    fn cant_place(&mut self, st: &mut ArchiveState, p: &str, section: &str) {
        st.dropped.insert(section.to_owned());
        let msg = format!(
            "the {} can't place the section in an input or a case, and leaves it out.",
            self.cmd
        );
        self.problem(&format!("{p}, {section}"), msg);
    }

    /// The case of the key, made where the archive has none yet. Go:
    /// addArchive's caseOf.
    fn case_of(&mut self, st: &mut ArchiveState, ck: &CaseKey) -> &mut CaseAt {
        if !self.cases.contains_key(ck) {
            st.in_archive.push(ck.clone());
        }
        self.cases.entry(ck.clone()).or_insert_with(CaseAt::empty)
    }

    /// Reads the inputs and cases of the archive at `p`, whose bytes are
    /// `data`, merged with the files of its cases in harness directories in
    /// `tree`, as [`subtree::read_declared`] reads them: those the
    /// registries `d` say each package's update writes. A section of the
    /// archive an update writes is a problem, since an archive has only
    /// what people write, and so is each file of a harness directory it
    /// leaves out. It places each section by its name: an input's in/
    /// sections and its other hand-written sections, and a perturbation's
    /// in/ and delete, belong to the input, its `out/<test>/<lang>/`
    /// sections to its cases, and its `via/<converter>/<lang>/` sections, a
    /// file converter's product, to the converter's case. A perturbation's
    /// declined section says why the perturbation declines the base, and it
    /// places it in no input: the report doesn't show it. A section it
    /// can't place is a problem, and so is a case with no outcome file,
    /// which doesn't exist. It reads what an input states and what a case's
    /// outcome is with the archive module's parsers, and fails on a section
    /// of those it can't read. A problem names a case's file by its
    /// member's name in the archive's packed file in a harness directory. It
    /// judges the gaps that mark its perturbations' variants by `d`. Go:
    /// snapshot.addArchive.
    fn add_archive(
        &mut self,
        tree: &dyn Revision,
        d: &registry::Declared,
        corpus: &str,
        name: &str,
        p: &str,
        data: &[u8],
    ) -> Result<(), jenny::Error> {
        let parsed = archive::parse(data);
        let mut hand = Archive {
            comment: parsed.comment,
            sections: Vec::new(),
        };
        let mut written = Vec::new(); // the archive's sections an update writes
        for sec in parsed.sections {
            if archive::parse_member(&sec.name).is_ok_and(|m| !m.hand_written()) {
                written.push(sec.name);
                continue;
            }
            hand.sections.push(sec);
        }
        // An update writes an archive's packed file in a harness directory
        // under the corpus root's lock, so a read of the working tree takes
        // it shared, as rootlock says.
        let lock = if self.loc.lock.is_empty() {
            None
        } else {
            Some(rootlock::shared(&self.loc.lock).map_err(|err| {
                jenny::Error::wrap(
                    format!(
                        "taking the lock {} to read the files of {p}: {err}",
                        self.loc.lock
                    ),
                    err,
                )
            })?)
        };
        // A file that isn't a directory where a corpus's directory would
        // be, in a harness directory, has no members of the archive, and
        // read_harness_dirs lists it as a file the layout has no place for.
        // Of the members read has no place for, a perturbation's declined
        // member is one whose bytes aren't UTF-8.
        let fsys = tree.fs();
        let mut not_text = BTreeSet::new();
        let read = subtree::read_declared_with(
            &mut |dir, lang| match subtree::read(fsys, dir, lang, corpus, name) {
                Err(err)
                    if err
                        .find::<subtree::NotDirError>()
                        .is_some_and(|ne| ne.corpus) =>
                {
                    Ok(subtree::Files::default())
                }
                Ok(f) => {
                    for u in &f.unknown {
                        if archive::parse_harness_path(lang, u).is_ok_and(|m| m.top() == DECLINED) {
                            not_text.insert(format!(
                                "{}/{u}",
                                jenny::fs::join(&[dir, &subtree::packed_file(corpus, name)])
                            ));
                        }
                    }
                    Ok(f)
                }
                got => got,
            },
            d,
            corpus,
            name,
            &hand,
        );
        drop(lock);
        let (a, unread) = read?;
        for f in unread {
            let mut also = "";
            // A file converter's product, where a registry declares one of
            // the name over the corpus, is the members of the packed file in
            // the harness directory of the package that owns it, which
            // read_declared read: a member it leaves out, in another, takes
            // nothing from the case.
            if let Some(k) = self.product_of(d, corpus, name, &f).filter(|k| {
                !self
                    .file_converters
                    .get(corpus)
                    .is_some_and(|fc| fc.get(&k.test).copied().unwrap_or(false))
            }) {
                self.left_out.insert(k);
                also = self.also(", and doesn't compare its case's product");
            }
            let why = if not_text.contains(&f) {
                "its bytes aren't UTF-8, and a perturbation's declined member says, in text, why the perturbation declines the base"
            } else {
                "no update writes the member, by what the registries say"
            };
            let msg = format!(
                "{why}, so the {} leaves it out{also}. {HARNESS_FIX}",
                self.cmd
            );
            self.problem(&f, msg);
        }
        let base_key = InputKey::base(corpus, name);
        self.inputs.insert(
            base_key.clone(),
            InputAt {
                path: p.to_owned(),
                description: trim_space(&a.comment).to_vec(),
                flaws: Vec::new(),
                gap: Vec::new(),
                gap_closed: false,
                gap_unrecorded: false,
            },
        );
        let mut st = ArchiveState {
            path: p.to_owned(),
            ..ArchiveState::default()
        };
        for sec in &written {
            let msg = format!(
                "an update writes this file, in a packed file in a harness directory under testdata/hypercase/, and an archive has only what people write, so the {} leaves it out.",
                self.cmd
            );
            self.problem(&format!("{p}, {sec}"), msg);
        }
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
                self.input_of(&mut st, &k);
                let ck = CaseKey {
                    c: k.clone(),
                    test: m.test().clone(),
                };
                let file = m.path();
                if file == revmap::NAME {
                    let parsed = revmap::parse(&sec.data);
                    let none = BTreeMap::new();
                    let product =
                        cases::product(m.test(), self.file_converters.get(corpus).unwrap_or(&none));
                    let c = self.case_of(&mut st, &ck);
                    c.inputs = Some(InputsFile {
                        data: sec.data.clone(),
                        maps: None,
                        written: None,
                    });
                    match parsed {
                        Err(err) => {
                            let msg = format!(
                                "the inputs file can't be read: {err}. So the {} shows no ranges for the case's files.",
                                self.cmd
                            );
                            self.problem(&format!("{p}, {}", m.harness_path()), msg);
                        }
                        Ok(parsed) => {
                            let (mut maps, mut written) = (BTreeMap::new(), BTreeMap::new());
                            for f in parsed {
                                let r = f.resolve(m.test(), product);
                                written.insert(r.path.clone(), f);
                                maps.insert(r.path.clone(), r);
                            }
                            let inputs = c.inputs.as_mut().expect("set above");
                            inputs.maps = Some(maps);
                            inputs.written = Some(written);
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
                let ck = CaseKey {
                    c: k.clone(),
                    test: m.test().clone(),
                };
                self.input_of(&mut st, &k);
                self.case_of(&mut st, &ck)
                    .product
                    .insert(m.path().to_owned(), sec.data.clone());
            } else if top == IN || top == DELETE {
                // An input, or a variant's deleted inputs.
                self.input_of(&mut st, &k);
            } else if top == DECLINED {
            } else if top == ABOUT {
                self.input_of(&mut st, &k).description = trim_space(&sec.data).to_vec();
            } else if top == FLAWS {
                let (names, ps) = archive::parse_flaws_in(&sec.name, &sec.data);
                if let Some(first) = ps.first() {
                    return Err(jenny::Error::new(first.to_string()));
                }
                self.input_of(&mut st, &k);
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
                self.input_of(&mut st, &k);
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
                self.input_of(&mut st, &k);
                for g in gaps {
                    if g.variants {
                        // The line marks hand-written variants' cases by
                        // their failure files, which shared_gaps reads once
                        // every section is placed. The base's own line for
                        // its test names the test too.
                        continue;
                    }
                    let r#where = format!("{p}, {}, line {}", sec.name, g.line);
                    if g.marks_variant() {
                        // The line marks the perturbation's variant itself,
                        // which is shown even where it has no sections.
                        let vk = InputKey {
                            corpus: corpus.to_owned(),
                            archive: name.to_owned(),
                            input: g.perturbation.clone(),
                        };
                        self.input_of(&mut st, &vk).gap = g.text;
                        st.marking.push(vk.clone());
                        if !self
                            .perturbations
                            .get(corpus)
                            .is_some_and(|t| t.contains_key(&g.perturbation))
                        {
                            let msg = format!(
                                "the line names {}, and no corpus type of testdata/{corpus}/ in a {} registry lists a perturbation named {}.",
                                vk.input,
                                g.perturbation.lang(),
                                g.perturbation.name()
                            );
                            self.problem(&r#where, msg);
                        }
                        continue;
                    }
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
            } else if top == DIFFERENCES {
                let (ds, ps) = archive::parse_differences_in(&sec.name, &sec.data);
                if let Some(first) = ps.first() {
                    return Err(jenny::Error::new(first.to_string()));
                }
                self.input_of(&mut st, &k);
                for d in ds {
                    for id in &d.tests {
                        if self.test(corpus, id).is_none() {
                            let msg = format!(
                                "the line names the test {id}, and no {} registry claims a test named {} over testdata/{corpus}/.",
                                id.lang(),
                                id.name()
                            );
                            self.problem(&format!("{p}, {}, line {}", sec.name, d.line), msg);
                        }
                    }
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
                dirs.push(out_dir(ck));
            }
            if !c.product.is_empty() {
                dirs.push(via_dir(ck));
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
        for k in &st.perturbations {
            let Some(tr) = self.perturbations.get(corpus).and_then(|t| t.get(&k.input)) else {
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
        self.judge_variant_gaps(d, corpus, name, &a, &st.marking);
        self.archives.insert(akey, a);
        Ok(())
    }

    /// Judges each gap of the archive `a`, `name` in the corpus, that marks
    /// a perturbation's variant itself, one of `marking`, as the run judges
    /// it, by the registries `d`. The gap is unrecorded where the archive
    /// records none of the variant, as [`langs::variant_files`] reads it, so
    /// the update writes the variant as though no gap marked it. It is
    /// closed where the root-package check judges it closed, as
    /// [`langs::Comparison::closed`] does. Go: judgeVariantGaps.
    fn judge_variant_gaps(
        &mut self,
        d: &registry::Declared,
        corpus: &str,
        name: &str,
        a: &Archive,
        marking: &[InputKey],
    ) {
        for k in marking {
            let input = self.inputs.get_mut(k).expect("a variant a gap marks");
            input.gap_unrecorded = langs::variant_files(a, &k.input).is_empty();
        }
        let Some(c) = d
            .corpora
            .iter()
            .find(|c| c.dir == corpus)
            .filter(|_| !marking.is_empty())
        else {
            return;
        };
        for cn in langs::compare(d, c, a) {
            for at in cn.closed() {
                let k = InputKey {
                    corpus: corpus.to_owned(),
                    archive: name.to_owned(),
                    input: cn.sides[at].input.clone(),
                };
                self.inputs
                    .get_mut(&k)
                    .expect("a variant a gap marks")
                    .gap_closed = true;
            }
        }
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
    /// [`revmap::product`] names them. Each problem names a file and a
    /// section as the inputs file names them, with no language in the name,
    /// and a file of the case it doesn't map as [`revmap::product`] names a
    /// product's; one an inputs file names as it did before registry format
    /// 22, with a language in the name, which resolves to no file or
    /// section, has a problem that says how to name it, as a case a gap
    /// marks keeps such a file, which no update rewrites. `p` is the
    /// archive's path. Go: snapshot.checkInputs.
    fn check_inputs(&mut self, p: &str, ck: &CaseKey) {
        let dir = format!("{p}, {}", out_dir(ck));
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
            let inputs = self
                .cases
                .get_mut(ck)
                .expect("the case checked")
                .inputs
                .as_mut()
                .expect("its inputs file");
            inputs.maps = None;
            inputs.written = None;
            return;
        }
        let (Some(maps), Some(written)) = (&inputs.maps, &inputs.written) else {
            return; // it doesn't parse, which is a problem already
        };
        // An inputs file maps a product's files by the base's via/ names,
        // which resolve to the base's sections. files names each file of
        // the case by the section it resolves to, as the inputs file names
        // it.
        let via = InputId::BASE.via_dir(&ck.test);
        let mut files: BTreeMap<Vec<u8>, String> = BTreeMap::new();
        for f in c.files.keys() {
            if f != FAILURE_FILE {
                files.insert(f.as_bytes().to_vec(), f.clone());
            }
        }
        for f in c.product.keys() {
            files.insert(
                InputId::BASE.via(&ck.test, f).to_string().into_bytes(),
                revmap::product(&InputId::BASE, ck.test.name(), f),
            );
        }
        let sections = &self.sections[&ArchiveKey {
            corpus: ck.c.corpus.clone(),
            archive: ck.c.archive.clone(),
        }];
        let own = product_prefix(&ck.test);
        // old holds the files the inputs file maps by their names before
        // format 22.
        let mut old: BTreeSet<Vec<u8>> = BTreeSet::new();
        let mut msgs = Vec::new();
        for (f, m) in maps {
            let w = &written[f];
            let name = String::from_utf8_lossy(f);
            let was = w.path.strip_prefix(via.as_bytes());
            if files.contains_key(f) {
            } else if let Some(p) = was.filter(|_| w.path != *f && files.contains_key(&w.path)) {
                old.insert(w.path.clone());
                msgs.push(format!(
                    "the inputs file maps {}, which names the case's file as inputs files did before registry format 22, with a language in the name, so the {} shows no ranges for it. {KEPT_INPUTS}, name the file {}.",
                    String::from_utf8_lossy(&w.path),
                    self.cmd,
                    revmap::product(&InputId::BASE, ck.test.name(), &String::from_utf8_lossy(p))
                ));
            } else if self.left_out.contains(ck) && w.path.starts_with(own.as_bytes()) {
            } else {
                msgs.push(format!(
                    "the inputs file maps {}, and the case has no such file.",
                    String::from_utf8_lossy(&w.path)
                ));
            }
            for (r, wr) in m.ranges.iter().zip(&w.ranges) {
                let why = bad_range(r, &String::from_utf8_lossy(&wr.section), sections);
                if why.is_empty() {
                    continue;
                }
                let renamed = std::str::from_utf8(&wr.section)
                    .ok()
                    .filter(|_| {
                        !sections.contains_key(&r.section)
                            && wr.section != r.section
                            && sections.contains_key(&wr.section)
                    })
                    .and_then(|s| archive::parse_member(s).ok());
                match renamed {
                    Some(m) => msgs.push(format!(
                        "the inputs file maps {name} to {wr}, which names its section as inputs files did before registry format 22, with a language in the name, so the {} shows no lines of the range. {KEPT_INPUTS}, name the section {}.",
                        self.cmd,
                        revmap::written(&m)
                    )),
                    None => msgs.push(format!(
                        "the inputs file maps {} to {wr}, and {why}, so the {} shows no lines of the range.",
                        String::from_utf8_lossy(&w.path),
                        self.cmd
                    )),
                }
            }
        }
        for (f, named) in &files {
            if !maps.contains_key(f) && !old.contains(f) {
                msgs.push(format!(
                    "the inputs file doesn't map {named}, a file of the case, so the {} shows no ranges for it.",
                    self.cmd
                ));
            }
        }
        for msg in msgs {
            self.problem(&inputs_path, msg);
        }
    }

    /// Lists as a problem each file and directory of the harness directory
    /// of each registry `d` has that belongs to no archive `read` names,
    /// whose members no reader reads, by its path from the top of the
    /// repository: a corpus's directory no registry declares, a packed file
    /// whose archive isn't among those read, and anything the layout has no
    /// place for. A harness directory's registry.json is its
    /// registry, and its checks/ [`Snapshot::read_findings`] reads. Go:
    /// snapshot.readHarnessDirs.
    fn read_harness_dirs(
        &mut self,
        tree: &dyn Revision,
        d: &registry::Declared,
        read: &BTreeMap<String, BTreeSet<String>>,
    ) -> Result<(), jenny::Error> {
        let no_place = format!(
            "a harness directory has no place for it, so the {} leaves it out. {HARNESS_FIX}",
            self.cmd
        );
        for g in &d.regs {
            let hd = registry::dir_of(&g.lang, &g.dir);
            let entries = match tree.read_dir(&hd) {
                Ok(entries) => entries,
                Err(err) if err.is_not_exist() => Vec::new(),
                Err(err) => {
                    return Err(jenny::Error::wrap(
                        format!("reading {hd} at {}: {err}", self.rev.name),
                        err,
                    ));
                }
            };
            for e in entries {
                let name = String::from_utf8_lossy(&e.name).into_owned();
                let p = format!("{hd}/{name}");
                if name == introot::REGISTRY_FILE || name == subtree::CHECKS_DIR && e.is_dir {
                    continue;
                }
                if !e.is_dir || !archive::valid_corpus_dir(&name) {
                    self.problem(&p, no_place.clone());
                    continue;
                }
                let Some(archives) = read.get(&name) else {
                    let msg = format!(
                        "no registry declares a corpus of testdata/{name}/, so the {} reads no archive's files here. {HARNESS_FIX}",
                        self.cmd
                    );
                    self.problem(&format!("{p}/"), msg);
                    continue;
                };
                let entries = tree.read_dir(&p).map_err(|err| {
                    jenny::Error::wrap(format!("reading {p} at {}: {err}", self.rev.name), err)
                })?;
                for a in entries {
                    let entry = String::from_utf8_lossy(&a.name).into_owned();
                    match subtree::archive_of(&entry).filter(|_| a.r#type.is_regular()) {
                        None => self.problem(&format!("{p}/{entry}"), no_place.clone()),
                        Some(an) if !archives.contains(an) => {
                            let msg = format!(
                                "testdata/{name}/{} is no archive the {} reads, so it reads no member here. {HARNESS_FIX}",
                                introot::archive_file(an),
                                self.cmd
                            );
                            self.problem(&format!("{p}/{entry}"), msg);
                        }
                        Some(_) => {}
                    }
                }
            }
        }
        Ok(())
    }

    /// The case whose product the member `f` of a harness directory, by its
    /// packed file's path from the top of the repository, a slash and its
    /// name, would be a file of, if it is one: a member under
    /// `via/<converter>/` of the given archive's packed file, in a harness
    /// directory of one of the registries `d`. Go: snapshot.productOf.
    fn product_of(
        &self,
        d: &registry::Declared,
        corpus: &str,
        name: &str,
        f: &str,
    ) -> Option<CaseKey> {
        for g in &d.regs {
            let file = path_join(&[
                &registry::dir_of(&g.lang, &g.dir),
                &subtree::packed_file(corpus, name),
            ]);
            let Some(rel) = f.strip_prefix(&format!("{file}/")) else {
                continue;
            };
            if let Ok(m) = archive::parse_harness_path(&g.lang, rel)
                && m.top() == VIA
            {
                return Some(CaseKey {
                    c: InputKey {
                        corpus: corpus.to_owned(),
                        archive: name.to_owned(),
                        input: m.input().clone(),
                    },
                    test: m.test().clone(),
                });
            }
        }
        None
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

/// How a problem with a file, a directory or a member of a harness
/// directory that no reader reads ends. Go: harnessFix.
const HARNESS_FIX: &str = "Delete it, or run hypercase strip, which removes it.";

/// The directory of a case's files, in its archive's packed file in a
/// harness directory, as a problem names it: `<prefix>out/<test>/`. Go:
/// outDir.
fn out_dir(ck: &CaseKey) -> String {
    format!("{}{OUT}/{}/", ck.c.input.harness_prefix(), ck.test.name())
}

/// The directory of a case's product, in its archive's packed file in a
/// harness directory, as a problem names it: `<prefix>via/<test>/`. Go:
/// viaDir.
fn via_dir(ck: &CaseKey) -> String {
    format!("{}{VIA}/{}/", ck.c.input.harness_prefix(), ck.test.name())
}

/// How the fix of a problem of a name an inputs file writes as it did
/// before registry format 22 starts. Go: keptInputs.
const KEPT_INPUTS: &str =
    "An update doesn't rewrite the inputs file of a case a gap marks: in the inputs file";

/// The bad range, as [`super::inputs`] reads it.
use super::inputs::bad_range;
/// The prefix of a product's files, as [`super::report`] names them.
use super::report::product_prefix;
