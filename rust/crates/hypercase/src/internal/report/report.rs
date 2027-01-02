// Ported from github.com/sdboyer/hypercase/internal/report/report.go (14b8f25f).
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

use jenny::fs::Fs;

use super::findings::{findings_changes, only};
use super::inputs::{inputs_of, line_diff, once_diffs};
use super::links::{Linker, new_linker};
use super::load::{
    HypercaseAt, HypercaseKey, InputKey, InputsFile, RefusedEntry, Snapshot, UnreadSet, and_list,
    load, path_join, read_registries, registered, unlisted_base, unread_base,
};
use super::view::misplaced_gaps;
use super::{
    Corpus, Described, FindingsChange, Inputs, Matrix, Text, VariantGap, describe, matrices,
};
use crate::archive::{InputId, PASSED, TestId};
use crate::internal::gitfs::{Repo, Tree};
use crate::internal::registry::SetFailure;
use crate::internal::root::{self as introot, RepoDir, parse_repo_dir};
use crate::internal::{bytepath, diff, registry, revmap};

#[cfg(test)]
mod report_test;

/// What a report is asked for.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Options {
    /// The directory the report runs in, in a git working tree.
    pub dir: String,
    /// git's environment, or `None` for this process's. Go: a nil slice.
    pub env: Option<Vec<String>>,
    /// The corpus root, relative to `dir` and inside the repository; an
    /// absolute path is refused. When it is empty, the corpus root is found as
    /// every command finds it: the nearest directory, from `dir` upward, that
    /// a registry at B names as its corpus root, or at A where none at B
    /// does.
    pub root: String,
    /// The first revision to compare.
    pub a: String,
    /// The second revision to compare.
    pub b: String,
}

/// A revision: the name it was given by, and its commit, or, for the
/// working tree, which only the view reads, an empty commit.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Rev {
    pub name: String,
    pub commit: String,
}

/// What changed in a corpus root between two revisions.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Report {
    pub a: Rev,
    pub b: Rev,
    /// The corpus root, as a slash path from the top of the repository. It
    /// is bytes, as git names the directories it is under.
    pub root: Vec<u8>,
    /// Where it isn't empty, that the report read nothing at A, and so
    /// shows no change, only the corpus at B: a registry of the corpus root
    /// there is of a version this hypercase doesn't read, or a corpus's
    /// directory there has an entry that is no input. The report then has
    /// no findings or changes, and no problem at A.
    pub unread: String,
    /// What the report found that it can't show as it is: at B, then at A.
    pub problems: Vec<Problem>,
    /// The corpus checks whose findings changed, by package, then check.
    pub findings: Vec<FindingsChange>,
    /// The perturbations' variants whose own gap changed, by input.
    pub variant_gaps: Vec<VariantGapChange>,
    /// The hypercases that changed, in rank order, and within a rank by input,
    /// then test.
    pub changes: Vec<Change>,
    /// The corpora at B, by name.
    pub matrices: Vec<Matrix>,
    /// Each corpus at B or at A, described, by name.
    pub corpora: Vec<Corpus>,
    /// Each flaw, described, by name.
    pub flaws: Vec<Described>,
}

/// What the report found at one revision that it can't show as it is. The
/// report shows the problem, and doesn't pick.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Problem {
    /// The revision's name.
    pub at: String,
    /// The report found the problem at A, not at B. The two revisions may
    /// go by the same name.
    pub from_a: bool,
    /// The file, then the section and line in it, from the top of the
    /// repository, or empty for the corpus root as a whole.
    pub r#where: String,
    pub msg: String,
    /// For a gap that marks a hypercase that ran nothing, the hypercase's
    /// address, as the view names it; empty for any other problem.
    pub hypercase: String,
}

/// A class of change to a hypercase. The ranks go in the order a report lists
/// them: first the changes to hypercases that existed at A, then the hypercases that
/// appeared.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Rank {
    /// The hypercase's outcome differs. It is the default, as Go's zero Rank.
    #[default]
    OutcomeChanged,
    /// The hypercase is only at A.
    Disappeared,
    /// Another of its files differs, under the same outcome.
    BytesChanged,
    /// Its inputs file alone differs, under the same outcome.
    RangesChanged,
    /// The hypercase is only at B.
    Appeared,
}

/// The rank's words: `outcome changed`, `disappeared`, `bytes changed`,
/// `ranges changed` and `appeared`. Go: Rank.String.
impl fmt::Display for Rank {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Rank::OutcomeChanged => "outcome changed",
            Rank::Disappeared => "disappeared",
            Rank::BytesChanged => "bytes changed",
            Rank::RangesChanged => "ranges changed",
            Rank::Appeared => "appeared",
        })
    }
}

/// One hypercase's change.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Change {
    pub rank: Rank,
    pub input: String,
    /// The hypercase's test, written `<name>/<lang>`, and `test_id` the same, as
    /// the loader built it.
    pub test: String,
    pub(super) test_id: TestId,
    /// The outcome at A, as the outcome file has it less its newline, or
    /// empty where the hypercase isn't. It is bytes, as the file has it.
    pub before: Vec<u8>,
    /// The outcome at B, as `before` is at A.
    pub after: Vec<u8>,
    /// The hypercase's other files that were added, changed or removed, or whose
    /// reverse maps alone changed, by path, then, for a file morphism's
    /// hypercase, its product's, by path. Its inputs file is none of them.
    pub files: Vec<FileChange>,
    /// How its inputs file changed, as a file's `how` says: added, changed
    /// or removed, or empty where it didn't. Of a file morphism's hypercase
    /// whose product the report leaves out, its product's maps aren't
    /// compared.
    pub inputs: String,
    /// What the input states, at B, or at A for a hypercase that disappeared.
    pub flaws: Vec<Flaw>,
    /// The text of the gap that marks the hypercase, at the same revision,
    /// or empty.
    pub gap: Text,
    /// The hypercase's test passed where `gap` marks it, so the gap is closed,
    /// and the run fails the hypercase until the gap is removed.
    pub gap_closed: bool,
    /// The test ran nothing where `gap` marks it, so the run refuses the
    /// gap.
    pub gap_misplaced: bool,
    /// `gap` is a `variant/*` gap of the base's, which marks the hypercase of a
    /// hand-written variant whose failure is the base's.
    pub gap_shared: bool,
    /// The text of the gap that marked the hypercase as a known gap at A, where
    /// the change closed the gap: no gap marks the hypercase at B, and its
    /// outcome there says passed. It is empty otherwise, as it is for a gap
    /// at A that marked no known gap: on no hypercase, where the test ran
    /// nothing, or on a hypercase the run failed, as one whose test passed.
    pub closed: Text,
    /// `closed` was a `variant/*` gap of the base's.
    pub closed_shared: bool,
}

/// A perturbation's variant whose own gap changed between A and B: one
/// revision alone has the gap, or its text, or how the run judges it,
/// differs. `before` and `after` are the gap at A and at B, each `None`
/// where no gap marks the variant there. Go: VariantGapChange.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct VariantGapChange {
    pub input: String,
    pub before: Option<VariantGap>,
    pub after: Option<VariantGap>,
}

impl VariantGapChange {
    /// The gap the change shows: B's, or A's where B has none. Go:
    /// VariantGapChange.Gap.
    pub fn gap(&self) -> &VariantGap {
        self.after
            .as_ref()
            .or(self.before.as_ref())
            .expect("a change has a gap at one revision")
    }

    /// How the gap changed, after the gap's label: added, removed, or, for
    /// one at both revisions, reworded, where the run judges it alike at
    /// both, and now, where it judges it otherwise at B. Go:
    /// VariantGapChange.Words.
    pub fn words(&self) -> String {
        match (&self.before, &self.after) {
            (None, Some(after)) => format!("{} added", after.label()),
            (Some(before), None) => format!("{} removed", before.label()),
            (Some(before), Some(after))
                if before.closed == after.closed && before.unrecorded == after.unrecorded =>
            {
                format!("{} reworded", after.label())
            }
            (_, after) => format!("{} now", after.as_ref().expect("a gap at B").label()),
        }
    }
}

/// The changes to the gaps that mark perturbations' variants themselves,
/// by input. It compares a gap's text as the archive writes it, and links
/// it as B does. Go: variantGapChanges.
pub(super) fn variant_gap_changes(
    a: &Snapshot,
    b: &Snapshot,
    links: &Linker,
) -> Vec<VariantGapChange> {
    let mut marked: BTreeSet<&InputKey> = BTreeSet::new();
    for s in [a, b] {
        marked.extend(
            s.inputs
                .iter()
                .filter(|(_, i)| !i.gap.is_empty())
                .map(|(k, _)| k),
        );
    }
    let judged = |s: &Snapshot, k: &InputKey| {
        s.inputs
            .get(k)
            .map(|i| (i.gap.clone(), i.gap_closed, i.gap_unrecorded))
            .unwrap_or_default()
    };
    marked
        .into_iter()
        .filter(|k| judged(a, k) != judged(b, k))
        .map(|k| VariantGapChange {
            input: k.to_string(),
            before: a.variant_gap(k, links),
            after: b.variant_gap(k, links),
        })
        .collect()
}

/// One file of a hypercase that changed, by its path under the test's directory,
/// or, for a file of a file morphism's product, by its path from the
/// input's `via/`, as `via/<morphism>/<lang>/<path>`: its bytes, with a
/// line diff from A to B, or its reverse map alone.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FileChange {
    /// The file's path in its hypercase's out/ directory, or, for a file of the
    /// hypercase's product, its path under via/, which starts with via/, the
    /// hypercase's test and the test's language.
    pub path: String,
    /// The file is one of the hypercase's product.
    pub product: bool,
    /// `added`, `changed` or `removed`, or [`RANGES_ONLY`].
    pub how: String,
    /// The line diff.
    pub diff: Vec<diff::Line>,
    /// How many of the diff's lines are only at B.
    pub added: usize,
    /// How many of the diff's lines are only at A.
    pub removed: usize,
    /// The diff left out a stretch it can't align, so `added` and
    /// `removed` don't count the file's change.
    pub unaligned: bool,
    /// What changed in the file's reverse map, where both revisions map it:
    /// the lines of the map at A that B's lacks, then those of B's that A's
    /// lacks.
    pub ranges: Vec<RangeLine>,
    /// The input lines the file comes from, or `None` where the page shows
    /// none: where no revision it shows maps the file, or each range it
    /// maps names lines the archive doesn't hold.
    pub inputs: Option<Inputs>,
}

/// How a file changed whose bytes are the same at both revisions, and whose
/// reverse map isn't. Go: RangesOnly.
pub const RANGES_ONLY: &str = "ranges changed";

/// A line of a file's reverse map that one revision's map has and the
/// other's lacks.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RangeLine {
    /// `b'-'` for A's and `b'+'` for B's.
    pub kind: u8,
    /// The line as the inputs file writes it, less its indent.
    pub text: String,
}

/// A flaw an input states, with its description at B, or at A for a flaw
/// B lacks.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Flaw {
    pub name: String,
    pub description: Text,
    /// Empty for what the input's own flaws section states, and
    /// [`GIVEN`](super::GIVEN) or [`KEPT`](super::KEPT) for what a
    /// perturbation's variant states.
    pub how: String,
}

/// Reads both revisions and compares them. It reads every registry of the
/// corpus root at both before it reads anything else. It refuses one of a
/// format it doesn't read at B. At A, it reads nothing else, and the report
/// says so ([`Report::unread`]): a change that moves the hypercase a
/// project requires to one that no longer reads the base's version is
/// reported on, not refused. So is a corpus's directory with an entry that
/// is no input, as [`walk::inputs`](crate::internal::walk::inputs) refuses
/// it: it fails the report at B, and at A, which can't be changed, the
/// report reads nothing more there and says so.
pub fn build(opts: &Options) -> Result<Report, jenny::Error> {
    let repo = Repo::open(&opts.dir, opts.env.as_deref())?;
    // Go defers the repository's Close, and drops its error.
    let r = build_in(&repo, opts);
    let _ = repo.close();
    r
}

/// [`build`], in the repository it opened. Go: the rest of Build.
fn build_in(repo: &Repo, opts: &Options) -> Result<Report, jenny::Error> {
    let mut revs: [Rev; 2] = Default::default();
    let mut trees: [Option<Tree>; 2] = [None, None];
    for (i, name) in [&opts.a, &opts.b].into_iter().enumerate() {
        let commit = repo.resolve(name)?;
        revs[i] = Rev {
            name: name.clone(),
            commit: commit.clone(),
        };
        trees[i] = Some(repo.tree(&commit)?);
    }
    let [Some(ta), Some(tb)] = trees else {
        unreachable!("both trees are read");
    };
    let trees = [&ta, &tb];
    let root = corpus_root(COMMAND, &opts.root, repo.prefix(), &revs, &[&ta, &tb])?;
    let mut regs: [registry::Declared; 2] = Default::default();
    let mut locs: [Located; 2] = Default::default();
    let mut unread: Option<UnreadSet> = None;
    for i in 0..2 {
        locs[i] = locate(&root);
        match read_registries(COMMAND, &revs[i], trees[i], &locs[i]) {
            Ok(d) => regs[i] = d,
            Err(err) if i == 0 && err.find::<UnreadSet>().is_some() => {
                unread = err.find::<UnreadSet>().cloned();
            }
            Err(err) => return Err(err),
        }
    }
    const ADVICE: &str = "Name a corpus root with --root, relative to the current directory, or run the report inside one";
    if !registered(&regs[1]) {
        if registered(&regs[0]) || unread.is_some() {
            return Err(jenny::Error::new(format!(
                "{} at {}, though some do at {}, and the report shows the corpus at its second revision.\n{ADVICE}",
                names_none(&root),
                revs[1].name,
                revs[0].name
            )));
        }
        return Err(jenny::Error::new(format!(
            "{}, at {} or at {}.\n{ADVICE}",
            names_none(&root),
            revs[0].name,
            revs[1].name
        )));
    }
    let [ra, rb] = regs;
    let mut refused: Option<RefusedEntry> = None;
    let a = match load(COMMAND, unread.is_none(), &revs[0], trees[0], &locs[0], ra) {
        Ok(a) => a,
        Err(err) if err.find::<RefusedEntry>().is_some() => {
            refused = err.find::<RefusedEntry>().cloned();
            // The base is read as one with no registry, which declares no
            // corpus, as it is where its registry is unread.
            load(
                COMMAND,
                false,
                &revs[0],
                trees[0],
                &locs[0],
                registry::Declared::default(),
            )?
        }
        Err(err) => return Err(err),
    };
    let compares = unread.is_none() && refused.is_none();
    let mut b = load(COMMAND, compares, &revs[1], trees[1], &locs[1], rb)?;
    let links = b.linker();
    let mut r = Report {
        a: a.rev.clone(),
        b: b.rev.clone(),
        root: root.dir().as_bytes().to_vec(),
        ..Report::default()
    };
    if unread.is_some() || refused.is_some() {
        r.unread = match (&unread, &refused) {
            (Some(unread), _) => unread_base(unread, &b.rev),
            (None, Some(refused)) => unlisted_base(COMMAND, refused, &b.rev),
            (None, None) => unreachable!("one of them is set"),
        };
        r.problems = b.problems.clone();
        r.problems.extend(misplaced_gaps(&b));
        r.matrices = matrices(&b, &[], &b.flaws, &links);
        (r.corpora, r.flaws) = describe(&a, &b, &links);
        return Ok(r);
    }
    for (s, from_a) in [(&b, false), (&a, true)] {
        let mut ps = s.problems.clone();
        ps.extend(misplaced_gaps(s));
        for p in &mut ps {
            p.from_a = from_a;
        }
        r.problems.extend(ps);
    }
    // A flaw's description is B's, or A's where B lists no flaw of its
    // name.
    let mut flaws = a.flaws.clone();
    flaws.extend(b.flaws.iter().map(|(k, v)| (k.clone(), v.clone())));
    r.findings = findings_changes(&a, &b, &links);
    r.variant_gaps = variant_gap_changes(&a, &b, &links);
    r.changes = changes(&a, &b, &flaws, &links);
    r.matrices = matrices(&b, &r.changes, &flaws, &links);
    (r.corpora, r.flaws) = describe(&a, &b, &links);
    Ok(r)
}

/// Names the report, in what it says. Go: command.
pub(super) const COMMAND: &str = "report";

impl Snapshot {
    /// The linker of the snapshot's link patterns. It records a problem for
    /// each pattern that isn't a regular expression, which links no text in
    /// what the snapshot's command shows. Go: snapshot.linker.
    pub(super) fn linker(&mut self) -> Linker {
        let (links, bad) = new_linker(&self.links);
        for bl in bad {
            let regs = self.link_regs.get(&bl.pattern).cloned().unwrap_or_default();
            let verb = if regs.len() > 1 { "give" } else { "gives" };
            let msg = format!(
                "{} {verb} the issue link pattern {}, which is not a regular expression ({}), so the {} links no text through it.",
                and_list(&regs),
                jenny::quote::quote(&bl.pattern),
                bl.err,
                self.cmd
            );
            self.problem("", msg);
        }
        links
    }
}

/// The corpus root, as a directory of the repository. Given one, it is relative
/// to the directory the command runs in, whose path from the top is `prefix`.
/// Without one, it is found as every command finds it, by
/// [`introot::nearest_root`]: the nearest directory, from `prefix` upward, that
/// a registry at the last of `revs` names as its corpus root, or at the one
/// before it where none there does, and so on, each read from its tree in
/// `trees`, refusing a directory on the way, below the top, that is another
/// repository's top in that revision's tree. The registries are read and
/// checked by [`registry::read_roots`], so that a file at the last revision
/// that no reader takes fails the command, as an [`UnreadSet`], and an earlier
/// revision with such a file names no corpus root. `cmd` names the command, in
/// what it says.
///
/// `prefix` is bytes, as git names directories. A registry names its corpus
/// root in JSON, which is UTF-8, so the search starts at the nearest
/// directory at or above `prefix` whose path is UTF-8, and a given corpus
/// root whose path isn't is one no registry names. Go: corpusRoot, whose
/// paths are strings of any bytes.
pub(super) fn corpus_root(
    cmd: &str,
    given: &str,
    prefix: &[u8],
    revs: &[Rev],
    trees: &[&dyn Fs],
) -> Result<RepoDir, jenny::Error> {
    if !given.is_empty() {
        if jenny::fs::is_abs(given) {
            return Err(jenny::Error::new(format!(
                "--root {given} is an absolute path. Name the corpus root relative to the current directory"
            )));
        }
        // Go's filepath.ToSlash, the identity on Unix.
        let root = bytepath::join(&[prefix, given.as_bytes()]);
        let Ok(root) = String::from_utf8(root) else {
            let names: Vec<&str> = revs.iter().map(|r| r.name.as_str()).collect();
            return Err(jenny::Error::new(format!(
                "no registry in {}/ names the corpus root {}, at {}.\nName a corpus root with --root, relative to the current directory, or run the {cmd} inside one",
                introot::REGISTRIES,
                String::from_utf8_lossy(&bytepath::join(&[prefix, given.as_bytes()])),
                names.join(" or at ")
            )));
        };
        return parse_repo_dir(&root)
            .map_err(|_| jenny::Error::new(format!("--root {given} is outside the repository")));
    }
    let mut d = prefix.to_vec();
    let here = loop {
        if let Ok(s) = std::str::from_utf8(&d) {
            break parse_repo_dir(s)?;
        }
        d = bytepath::dir(&d);
    };
    for i in (0..revs.len()).rev() {
        let roots = match registry::read_roots(trees[i]) {
            Ok(roots) => roots,
            Err(SetFailure::Refused(errs)) if i == revs.len() - 1 => {
                return Err(jenny::Error::typed(UnreadSet {
                    cmd: cmd.to_owned(),
                    rev: revs[i].clone(),
                    errs,
                    disagreements: Vec::new(),
                    unchecked: Vec::new(),
                }));
            }
            Err(SetFailure::Refused(_)) => continue,
            Err(SetFailure::Reading(err)) => {
                return Err(jenny::Error::wrap(
                    format!("finding the registries at {}: {err}", revs[i].name),
                    err,
                ));
            }
        };
        match introot::nearest_root(trees[i], &roots, &here) {
            Err(err) => {
                return Err(jenny::Error::new(format!(
                    "{err}, at {}.\nRun the {cmd} in that repository, or name a corpus root of this one with --root, relative to the current directory.",
                    revs[i].name
                )));
            }
            Ok(Some(root)) => return Ok(root),
            Ok(None) => {}
        }
    }
    let names: Vec<&str> = revs.iter().map(|r| r.name.as_str()).collect();
    Err(jenny::Error::new(format!(
        "no registry in {}/ names a directory from {} upward as its corpus root, at {}.\nName the corpus root with --root, relative to the current directory, or run the {cmd} inside one.",
        introot::REGISTRIES,
        String::from_utf8_lossy(prefix),
        names.join(" or at ")
    )))
}

/// That no registry names the corpus root `root`, as the command says it.
/// Go: namesNone.
pub(super) fn names_none(root: &RepoDir) -> String {
    format!(
        "no registry in {}/ names the corpus root {root}",
        introot::REGISTRIES
    )
}

/// A corpus root of one revision. Go: located.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct Located {
    /// The corpus root, as a directory of the repository.
    pub(super) dir: RepoDir,
    /// The corpus root's lock on disk, which the loader takes shared
    /// around each archive's read of the harness directories, where the
    /// revision is the working tree and the corpus root has a testdata/
    /// directory; or empty, where it takes none, as at a commit, whose
    /// files no update writes.
    pub(super) lock: String,
}

/// Locates the corpus root `root`. Go: locate.
pub(super) fn locate(root: &RepoDir) -> Located {
    Located {
        dir: root.clone(),
        lock: String::new(),
    }
}

impl Located {
    /// `rel`, a slash path from the corpus root, from the top of the
    /// repository. Go: at.
    pub(super) fn at(&self, rel: &str) -> String {
        path_join(&[self.dir.dir(), rel])
    }

    /// The corpus root at the top of the repository, which the tests that
    /// load a snapshot load. Go: atModuleRoot, of view_test.go.
    #[cfg(test)]
    pub(super) fn at_workspace_root() -> Located {
        locate(&introot::top_dir())
    }
}

/// Compares every hypercase of the two snapshots, and ranks those that changed.
/// A hypercase whose product either revision leaves out has no product to
/// compare. A hypercase whose files are the same ranks on its inputs file, byte
/// for byte, less the maps of a product either revision leaves out.
/// `flaws` has each flaw's description. Go: changes.
pub(super) fn changes(
    a: &Snapshot,
    b: &Snapshot,
    flaws: &BTreeMap<String, String>,
    links: &Linker,
) -> Vec<Change> {
    let mut keys: Vec<&HypercaseKey> = a.hypercases.keys().chain(b.hypercases.keys()).collect();
    keys.sort();
    keys.dedup();

    let mut out = Vec::new();
    for k in keys {
        let (ca, cb) = (a.hypercases.get(k), b.hypercases.get(k));
        let mut ch = Change {
            input: k.c.to_string(),
            test: k.test.to_string(),
            test_id: k.test.clone(),
            ..Change::default()
        };
        let mut at = b;
        match (ca, cb) {
            (None, Some(cb)) => (ch.rank, ch.after) = (Rank::Appeared, cb.line.clone()),
            (Some(ca), None) => {
                (ch.rank, ch.before) = (Rank::Disappeared, ca.line.clone());
                at = a;
            }
            (Some(ca), Some(cb)) if ca.line != cb.line => {
                (ch.rank, ch.before, ch.after) =
                    (Rank::OutcomeChanged, ca.line.clone(), cb.line.clone());
            }
            (Some(ca), Some(cb)) => {
                (ch.rank, ch.before, ch.after) =
                    (Rank::BytesChanged, ca.line.clone(), cb.line.clone());
            }
            (None, None) => unreachable!("a hypercase at A or at B"),
        }
        let left_out = a.left_out.contains(k) || b.left_out.contains(k);
        ch.files = file_changes([a, b], k, !left_out);
        once_diffs(&mut ch.files);
        // An inputs file maps a product's files under product_prefix,
        // which a revision that leaves the product out reads as no file of
        // the hypercase.
        let product = if left_out {
            product_prefix(&k.test)
        } else {
            String::new()
        };
        ch.inputs = inputs_change(inputs(ca), inputs(cb), &product).to_owned();
        if ch.rank == Rank::BytesChanged && !ch.files.iter().any(|f| f.how != RANGES_ONLY) {
            if ch.inputs.is_empty() {
                continue;
            }
            ch.rank = Rank::RangesChanged;
        }
        ch.flaws = at.stated_flaws(&k.c, flaws, links);
        if let Some(text) = at.gaps.get(k) {
            let v = at.judge(k);
            ch.gap = links.text(text);
            ch.gap_closed = v.closed;
            ch.gap_misplaced = v.misplaced;
            ch.gap_shared = at.shared.contains(k);
        }
        if let Some(text) = a.gaps.get(k)
            && a.judge(k).known_gap
            && cb.is_some_and(|cb| cb.state() == PASSED)
            && !b.gaps.contains_key(k)
        {
            ch.closed = links.text(text);
            ch.closed_shared = a.shared.contains(k);
        }
        out.push(ch);
    }
    // Go: slices.SortStableFunc by rank; sort_by_key is stable.
    out.sort_by_key(|ch| ch.rank);
    out
}

/// A hypercase's inputs file, where it is and has one.
fn inputs(c: Option<&HypercaseAt>) -> Option<&InputsFile> {
    c?.inputs.as_ref()
}

/// How a hypercase's inputs file changed from `a` to `b`, as a file's `how`
/// says, or empty where it didn't: where both are absent, or both present
/// with the same bytes, less the maps of the files under `product`, where
/// `product` isn't empty. Go: inputsChange.
fn inputs_change(a: Option<&InputsFile>, b: Option<&InputsFile>, product: &str) -> &'static str {
    match (a, b) {
        (None, None) => "",
        (None, Some(_)) => "added",
        (Some(_), None) => "removed",
        (Some(a), Some(b)) if a.less(product) == b.less(product) => "",
        (Some(_), Some(_)) => "changed",
    }
}

/// A hypercase's files, other than its outcome and its inputs file, that differ
/// between two revisions, or whose reverse maps alone do, by path, then its
/// product's, by path, each with its diff and its input lines, when
/// `products` says to compare them. `snaps` are the revisions, either of
/// which may lack the hypercase. Go: fileChanges.
fn file_changes(snaps: [&Snapshot; 2], k: &HypercaseKey, products: bool) -> Vec<FileChange> {
    let hypercases = [snaps[0].hypercases.get(k), snaps[1].hypercases.get(k)];
    let none = BTreeMap::new();
    let mut files = [&none, &none];
    let mut product = [&none, &none];
    for (i, c) in hypercases.iter().enumerate() {
        if let Some(c) = c {
            (files[i], product[i]) = (&c.files, &c.product);
        }
    }
    if !products {
        product = [&none, &none];
    }
    let mut out = changed_files(snaps, hypercases, k, files, false);
    out.extend(changed_files(snaps, hypercases, k, product, true));
    out
}

/// What the path of a file of a file morphism's product starts with, as
/// the report names it and an inputs file maps it: `via/<morphism>/`, as
/// in its archive's packed file in a harness directory. Go: productPrefix.
pub(super) fn product_prefix(morphism: &TestId) -> String {
    revmap::product(&InputId::BASE, morphism.name(), "")
}

/// The path a hypercase's inputs file maps the changed file `fc` under, in the
/// hypercase's reverse maps: its path, or for a file of its product, the name
/// of the base's `via/<morphism>/<lang>/` section that commits it. Go:
/// mapKey.
pub(super) fn map_key(fc: &FileChange, test: &TestId) -> String {
    if !fc.product {
        return fc.path.clone();
    }
    let prefix = product_prefix(test);
    InputId::BASE
        .via(test, fc.path.strip_prefix(&prefix).unwrap_or(&fc.path))
        .to_string()
}

/// The files that differ between two revisions' sets of a hypercase's files, or
/// of its product's, as `product` says, or whose reverse maps alone do, by
/// path, each with its diff, what changed in its map and its input lines.
/// A product's file's path is under [`product_prefix`]. Either hypercase may be
/// `None`. Go: changedFiles.
fn changed_files(
    snaps: [&Snapshot; 2],
    hypercases: [Option<&HypercaseAt>; 2],
    k: &HypercaseKey,
    set: [&BTreeMap<String, Vec<u8>>; 2],
    product: bool,
) -> Vec<FileChange> {
    let (ca, cb) = (hypercases[0], hypercases[1]);
    let (fa, fb) = (set[0], set[1]);
    let mut paths: Vec<&String> = fa.keys().chain(fb.keys()).collect();
    paths.sort();
    paths.dedup();
    let mut out = Vec::new();
    for p in paths {
        let (da, db) = (fa.get(p), fb.get(p));
        let mut fc = FileChange {
            path: p.clone(),
            product,
            ..FileChange::default()
        };
        if product {
            fc.path = format!("{}{p}", product_prefix(&k.test));
        }
        if da.is_some() && db.is_some() {
            let key = map_key(&fc, &k.test);
            fc.ranges = range_changes(
                super::load::hypercase_written_of(ca, &key),
                super::load::hypercase_written_of(cb, &key),
            );
        }
        fc.how = match (da, db) {
            (None, _) => "added",
            (_, None) => "removed",
            (Some(da), Some(db)) if da != db => "changed",
            _ if !fc.ranges.is_empty() => RANGES_ONLY,
            _ => continue,
        }
        .to_owned();
        if fc.how != RANGES_ONLY {
            let none = Vec::new();
            (fc.diff, fc.added, fc.removed, fc.unaligned) =
                line_diff(da.unwrap_or(&none), db.unwrap_or(&none));
        }
        fc.inputs = inputs_of(snaps, hypercases, k, &fc, [da.is_some(), db.is_some()]);
        out.push(fc);
    }
    out
}

/// The lines of a file's reverse map at A that B's lacks, then those of
/// B's that A's lacks, each in its map's order, or none unless both maps
/// are given. The maps are canonical, so neither has a line twice, and
/// they are equal exactly when no line is returned. Go: rangeChanges.
fn range_changes(a: Option<&revmap::File>, b: Option<&revmap::File>) -> Vec<RangeLine> {
    let (Some(a), Some(b)) = (a, b) else {
        return Vec::new();
    };
    let (la, lb) = (a.lines(), b.lines());
    let mut out = Vec::new();
    for l in only(&la, &lb) {
        out.push(RangeLine {
            kind: b'-',
            text: l,
        });
    }
    for l in only(&lb, &la) {
        out.push(RangeLine {
            kind: b'+',
            text: l,
        });
    }
    out
}

impl Snapshot {
    /// What an input states, each with its description from `flaws`. Go:
    /// snapshot.statedFlaws.
    pub(super) fn stated_flaws(
        &self,
        k: &InputKey,
        flaws: &BTreeMap<String, String>,
        links: &Linker,
    ) -> Vec<Flaw> {
        let Some(c) = self.inputs.get(k) else {
            return Vec::new();
        };
        c.flaws
            .iter()
            .map(|st| Flaw {
                name: st.name.clone(),
                description: links.text(flaws.get(&st.name).map_or(b"", |d| d.as_bytes())),
                how: st.how.to_owned(),
            })
            .collect()
    }
}
