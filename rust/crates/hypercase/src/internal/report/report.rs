// Ported from github.com/sdboyer/hypercase/internal/report/report.go (14b8f25f).
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

use std::collections::BTreeMap;
use std::fmt;

use jenny::fs::Fs;

use super::findings::{findings_changes, only};
use super::inputs::{inputs_of, line_diff, once_diffs};
use super::links::{Linker, new_linker};
use super::load::{
    CaseAt, CaseKey, InputKey, InputsFile, RefusedEntry, Snapshot, SubFs, UnreadSet, and_list,
    load, path_join, read_registries, registered, rel_to, sub, unlisted_base, unread_base,
    unreadable,
};
use super::view::misplaced_gaps;
use super::{Corpus, Described, FindingsChange, Inputs, Matrix, Text, describe, matrices};
use crate::archive::{InputId, PASSED, TestId};
use crate::internal::gitfs::{Repo, Tree};
use crate::internal::root::{
    self as introot, CorpusRoot, NestedError, UnwalkedError, parse_corpus_root,
};
use crate::internal::{bytepath, diff, registry, revmap};
use crate::toolchain::{MANIFEST, ROOT, WORKSPACE};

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
    /// a test finds it: the one the registry of the package in `dir` records,
    /// at B, or at A where B has no workspace there, or, with no registry
    /// there, the workspace root, from any directory of the workspace.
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
    /// there is of a format this hypercase doesn't read, or a corpus's
    /// directory there has an entry that is no input. The report then has
    /// no findings or changes, and no problem at A.
    pub unread: String,
    /// What the report found that it can't show as it is: at B, then at A.
    pub problems: Vec<Problem>,
    /// The corpus checks whose findings changed, by package, then check.
    pub findings: Vec<FindingsChange>,
    /// The cases that changed, in rank order, and within a rank by input,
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
    /// For a gap that marks a case that ran nothing, the case's
    /// address, as the view names it; empty for any other problem.
    pub case: String,
}

/// A class of change to a case. The ranks go in the order a report lists
/// them: first the changes to cases that existed at A, then the cases that
/// appeared.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Rank {
    /// The case's outcome differs. It is the default, as Go's zero Rank.
    #[default]
    OutcomeChanged,
    /// The case is only at A.
    Disappeared,
    /// Another of its files differs, under the same outcome.
    BytesChanged,
    /// Its inputs file alone differs, under the same outcome.
    RangesChanged,
    /// The case is only at B.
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

/// One case's change.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Change {
    pub rank: Rank,
    pub input: String,
    /// The case's test, written `<name>/<lang>`, and `test_id` the same, as
    /// the loader built it.
    pub test: String,
    pub(super) test_id: TestId,
    /// The outcome at A, as the outcome file has it less its newline, or
    /// empty where the case isn't. It is bytes, as the file has it.
    pub before: Vec<u8>,
    /// The outcome at B, as `before` is at A.
    pub after: Vec<u8>,
    /// The case's other files that were added, changed or removed, or whose
    /// reverse maps alone changed, by path, then, for a file converter's
    /// case, its product's, by path. Its inputs file is none of them.
    pub files: Vec<FileChange>,
    /// How its inputs file changed, as a file's `how` says: added, changed
    /// or removed, or empty where it didn't. Of a file converter's case
    /// whose product the report leaves out, its product's maps aren't
    /// compared.
    pub inputs: String,
    /// What the input states, at B, or at A for a case that disappeared.
    pub flaws: Vec<Flaw>,
    /// The text of the gap that marks the case, at the same revision,
    /// or empty.
    pub gap: Text,
    /// The case's test passed where `gap` marks it, so the gap is closed,
    /// and the run fails the case until the gap is removed.
    pub gap_closed: bool,
    /// The case ran nothing where `gap` marks it, so the run refuses the
    /// gap.
    pub gap_misplaced: bool,
    /// `gap` is a `variant/*` gap of the base's, which marks the case of a
    /// hand-written variant whose failure is the base's.
    pub gap_shared: bool,
    /// The text of the gap that marked the case as a known gap at A, where
    /// the change closed the gap: no gap marks the case at B, and its
    /// outcome there says passed. It is empty otherwise, as it is for a gap
    /// at A that marked no known gap: on no case, on a case that ran
    /// nothing, or on one the run failed, as one whose test passed.
    pub closed: Text,
    /// `closed` was a `variant/*` gap of the base's.
    pub closed_shared: bool,
}

/// One file of a case that changed, by its path under the test's directory,
/// or, for a file of a file converter's product, by its path from the
/// input's `via/`, as `via/<converter>/<lang>/<path>`: its bytes, with a
/// line diff from A to B, or its reverse map alone.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FileChange {
    /// The file's path in its case's out/ directory, or, for a file of the
    /// case's product, its path under via/, which starts with via/, the
    /// case's test and the test's language.
    pub path: String,
    /// The file is one of the case's product.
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
/// project requires to one that no longer reads the base's format is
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
        locs[i] = locate(trees[i], &revs[i], &root)?;
        if locs[i].ok {
            match read_registries(COMMAND, &revs[i], trees[i], &locs[i]) {
                Ok(d) => regs[i] = d,
                Err(err) if i == 0 && err.find::<UnreadSet>().is_some() => {
                    unread = err.find::<UnreadSet>().cloned();
                }
                Err(err) => return Err(err),
            }
        }
    }
    const ADVICE: &str = "Name the corpus root with --root, relative to the current directory, or run the report from the directory of a package that registers it";
    let shown = String::from_utf8_lossy(&root);
    if !registered(&regs[1]) {
        if registered(&regs[0]) || unread.is_some() {
            return Err(jenny::Error::new(format!(
                "no registry records the corpus root {shown} at {}, though some do at {}, and the report shows the corpus at its second revision.\n{ADVICE}",
                revs[1].name, revs[0].name
            )));
        }
        return Err(jenny::Error::new(format!(
            "no registry records the corpus root {shown}, at {} or at {}.\n{ADVICE}",
            revs[0].name, revs[1].name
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
        root: root.clone(),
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

/// The corpus root, as a slash path from the top of the repository. Given
/// one, it is relative to the directory the command runs in, whose path
/// from the top is `prefix`. Without one, it is found as a test finds it,
/// at the last of `revs` that has a workspace there, each read from its
/// tree in `trees`: the corpus root that the registry of the package in
/// that directory records, or else the workspace root. A directory the
/// walk of every reader doesn't go into has no registry a reader reads:
/// one with a registry file in it is refused, as strip refuses it. A
/// registry that records another harness than its directory is a nested
/// project's, or a copy, and is left out, as the walk leaves it out. A
/// corpus root that lies inside a workspace nested in the package's is
/// refused, by [`CorpusRoot::within`]. `cmd` names the command, in what it says. The
/// paths are bytes, as git names directories. Go: corpusRoot, whose root
/// is the module root.
pub(super) fn corpus_root(
    cmd: &str,
    given: &str,
    prefix: &[u8],
    revs: &[Rev],
    trees: &[&dyn SubFs],
) -> Result<Vec<u8>, jenny::Error> {
    if !given.is_empty() {
        if jenny::fs::is_abs(given) {
            return Err(jenny::Error::new(format!(
                "--root {given} is an absolute path. Name the corpus root relative to the current directory"
            )));
        }
        // Go's filepath.ToSlash, the identity on Unix.
        let root = bytepath::join(&[prefix, given.as_bytes()]);
        if root == b".." || root.starts_with(b"../") {
            return Err(jenny::Error::new(format!(
                "--root {given} is outside the repository"
            )));
        }
        return Ok(root);
    }
    for i in (0..revs.len()).rev() {
        let Some(module) = find_module(trees[i], &revs[i], prefix)? else {
            continue;
        };
        let sub = sub(trees[i], module.as_bytes())?;
        let rel = rel_to(module.as_bytes(), prefix);
        let pkg = std::str::from_utf8(&rel)
            .map_err(|_| introot::no_package_path(&rel))
            .and_then(introot::walked);
        let pkg = match pkg {
            Ok(pkg) => pkg,
            Err(err) => {
                let Some(unwalked) = err.find::<UnwalkedError>() else {
                    return Err(err);
                };
                let (stray, ok) = registry::stray(sub.as_fs(), unwalked);
                let stray = path_join(&[&module, &stray]);
                match ok {
                    Err(err) => {
                        return Err(jenny::Error::wrap(
                            format!("reading {stray} at {}: {err}", revs[i].name),
                            err,
                        ));
                    }
                    Ok(true) => {
                        return Err(jenny::Error::new(format!(
                            "{unwalked}, so the current directory is no package's, and {stray} at {} is no registry a run writes or the {cmd} reads.\nName the corpus root with --root, relative to the current directory, or run the {cmd} from the directory of a package that registers it.",
                            revs[i].name
                        )));
                    }
                    Ok(false) => return Ok(module.into_bytes()),
                }
            }
        };
        let p = path_join(&[&module, &registry::path_of(&pkg)]);
        if Fs::stat(trees[i], &p).is_err_and(|err| err.is_not_exist()) {
            return Ok(module.into_bytes());
        }
        let data = Fs::read_file(trees[i], &p).map_err(|err| {
            jenny::Error::wrap(format!("reading {p} at {}: {err}", revs[i].name), err)
        })?;
        let h = registry::peek(&data)
            .map_err(|err| unreadable(cmd, &p, &revs[i], &registry::Refusal::Head(err)))?;
        if !h.at(&pkg) {
            return Ok(module.into_bytes());
        }
        if let Err(err) = h.corpus_root.within(sub.as_fs())
            && let Some(nested) = err.find::<NestedError>()
        {
            let m = path_join(&[&module, &nested.nested]);
            let w = WORKSPACE.rust;
            return Err(jenny::Error::new(format!(
                "{p} at {} records the corpus root {}, which lies inside the {w} at {m}, and not in the {w} at {module}, the package's, and the {cmd} reads a corpus root's registries in the {w} it lies in.\nMove the corpus root out of the {w} at {m}, or name it with --root, relative to the current directory, to show it as a corpus root of that {w}.",
                revs[i].name, h.corpus_root
            )));
        }
        return Ok(path_join(&[&module, h.corpus_root.as_str()]).into_bytes());
    }
    let names: Vec<&str> = revs.iter().map(|r| r.name.as_str()).collect();
    Err(jenny::Error::new(format!(
        "no {} is in {} or any directory above it, at {}",
        MANIFEST.rust,
        String::from_utf8_lossy(prefix),
        names.join(" or at ")
    )))
}

/// The workspace root of a directory in a tree, a slash path from the top
/// of the repository, by [`introot::find_workspace`], from the nearest
/// directory at or above `dir` whose path is UTF-8: a tree states no other
/// path, so no directory whose path isn't is a workspace root. Its error
/// names `rev`, the revision of the tree. Go: root.FindModule, whose
/// fs.Stat refuses a path that isn't UTF-8.
fn find_module(tree: &dyn Fs, rev: &Rev, dir: &[u8]) -> Result<Option<String>, jenny::Error> {
    let mut d = dir.to_vec();
    loop {
        if let Ok(s) = std::str::from_utf8(&d) {
            return introot::find_workspace(tree, s).map_err(|err| {
                jenny::Error::wrap(
                    format!("finding the {} at {}: {err}", ROOT.rust, rev.name),
                    err,
                )
            });
        }
        d = bytepath::dir(&d);
    }
}

/// A corpus root of one revision, in the workspace that revision has
/// there. Go: located.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct Located {
    /// The corpus root, a slash path from the top of the repository. It is
    /// bytes, as git gives the names of the directories it is under.
    pub(super) path: Vec<u8>,
    /// Whether the revision has a workspace there.
    pub(super) ok: bool,
    /// The workspace root, a slash path from the top of the repository.
    pub(super) module: String,
    /// The corpus root, relative to the workspace root.
    pub(super) root: CorpusRoot,
}

/// Locates the corpus root at `p`, a slash path from the top of the
/// repository, in `tree`, the tree of `rev`: in the workspace found from
/// it, as a test finds it. Go: locate.
pub(super) fn locate(tree: &dyn Fs, rev: &Rev, p: &[u8]) -> Result<Located, jenny::Error> {
    let none = Located {
        path: p.to_vec(),
        ..Located::default()
    };
    let Some(module) = find_module(tree, rev, p)? else {
        return Ok(none);
    };
    let rel = rel_to(module.as_bytes(), p);
    let Some(root) = std::str::from_utf8(&rel)
        .ok()
        .and_then(|rel| parse_corpus_root(rel).ok())
    else {
        return Ok(none);
    };
    Ok(Located {
        path: p.to_vec(),
        ok: true,
        module,
        root,
    })
}

impl Located {
    /// `rel`, a slash path from the workspace root, from the top of the
    /// repository. Go: at.
    pub(super) fn at(&self, rel: &str) -> String {
        path_join(&[&self.module, rel])
    }

    /// The workspace-root corpus of a workspace at the top of the
    /// repository, which the tests that load a snapshot load. Go:
    /// atModuleRoot, of view_test.go.
    #[cfg(test)]
    pub(super) fn at_workspace_root() -> Located {
        Located {
            path: b".".to_vec(),
            ok: true,
            module: ".".to_owned(),
            root: CorpusRoot::workspace_root(),
        }
    }
}

/// Compares every case of the two snapshots, and ranks those that changed.
/// A case whose product either revision leaves out has no product to
/// compare. A case whose files are the same ranks on its inputs file, byte
/// for byte, less the maps of a product either revision leaves out.
/// `flaws` has each flaw's description. Go: changes.
pub(super) fn changes(
    a: &Snapshot,
    b: &Snapshot,
    flaws: &BTreeMap<String, String>,
    links: &Linker,
) -> Vec<Change> {
    let mut keys: Vec<&CaseKey> = a.cases.keys().chain(b.cases.keys()).collect();
    keys.sort();
    keys.dedup();

    let mut out = Vec::new();
    for k in keys {
        let (ca, cb) = (a.cases.get(k), b.cases.get(k));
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
            (None, None) => unreachable!("a case at A or at B"),
        }
        let left_out = a.left_out.contains(k) || b.left_out.contains(k);
        ch.files = file_changes([a, b], k, !left_out);
        once_diffs(&mut ch.files);
        let product = if left_out {
            InputId::BASE.via_dir(&k.test)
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

/// A case's inputs file, where it is and has one.
fn inputs(c: Option<&CaseAt>) -> Option<&InputsFile> {
    c?.inputs.as_ref()
}

/// How a case's inputs file changed from `a` to `b`, as a file's `how`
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

/// A case's files, other than its outcome and its inputs file, that differ
/// between two revisions, or whose reverse maps alone do, by path, then its
/// product's, by path, each with its diff and its input lines, when
/// `products` says to compare them. `snaps` are the revisions, either of
/// which may lack the case. Go: fileChanges.
fn file_changes(snaps: [&Snapshot; 2], k: &CaseKey, products: bool) -> Vec<FileChange> {
    let cases = [snaps[0].cases.get(k), snaps[1].cases.get(k)];
    let none = BTreeMap::new();
    let mut files = [&none, &none];
    let mut product = [&none, &none];
    for (i, c) in cases.iter().enumerate() {
        if let Some(c) = c {
            (files[i], product[i]) = (&c.files, &c.product);
        }
    }
    if !products {
        product = [&none, &none];
    }
    let mut out = changed_files(snaps, cases, k, files, "");
    out.extend(changed_files(
        snaps,
        cases,
        k,
        product,
        &InputId::BASE.via_dir(&k.test),
    ));
    out
}

/// The files that differ between two revisions' sets of a case's files, or
/// whose reverse maps alone do, by path, each with its diff, what changed
/// in its map and its input lines, and each path after the prefix, which is
/// also the path its map is under. Either case may be `None`. Go:
/// changedFiles.
fn changed_files(
    snaps: [&Snapshot; 2],
    cases: [Option<&CaseAt>; 2],
    k: &CaseKey,
    set: [&BTreeMap<String, Vec<u8>>; 2],
    prefix: &str,
) -> Vec<FileChange> {
    let (ca, cb) = (cases[0], cases[1]);
    let (fa, fb) = (set[0], set[1]);
    let mut paths: Vec<&String> = fa.keys().chain(fb.keys()).collect();
    paths.sort();
    paths.dedup();
    let mut out = Vec::new();
    for p in paths {
        let (da, db) = (fa.get(p), fb.get(p));
        let mut fc = FileChange {
            path: format!("{prefix}{p}"),
            product: !prefix.is_empty(),
            ..FileChange::default()
        };
        if da.is_some() && db.is_some() {
            fc.ranges = range_changes(
                super::load::case_map_of(ca, &fc.path),
                super::load::case_map_of(cb, &fc.path),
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
        fc.inputs = inputs_of(snaps, cases, k, &fc, [da.is_some(), db.is_some()]);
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
