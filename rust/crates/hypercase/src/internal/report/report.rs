// Ported from github.com/sdboyer/hypercase/internal/report/report.go (38d7609).
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

use std::collections::BTreeMap;
use std::fmt;

use jenny::fs::Fs;

use super::findings::{findings_changes, only};
use super::inputs::{inputs_of, line_diff, once_diffs};
use super::links::{Linker, new_linker};
use super::load::{
    CaseKey, CellAt, CellKey, Found, InputsAt, Snapshot, and_list, load, read_registries,
    unreadable,
};
use super::{Corpus, Described, FindingsChange, Inputs, Matrix, Text, describe, matrices};
use crate::archive::VIA;
use crate::internal::gitfs::{Repo, Tree};
use crate::internal::root::has_workspace_table;
use crate::internal::{bytepath, diff, registry, revmap};
use crate::toolchain::MANIFEST;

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

/// A revision: the name it was given by, and its commit.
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
    /// What the report found that it can't show as it is: at B, then at A.
    pub problems: Vec<Problem>,
    /// The corpus checks whose findings changed, by package, then check.
    pub findings: Vec<FindingsChange>,
    /// The cells that changed, in rank order, and within a rank by case,
    /// then column.
    pub changes: Vec<Change>,
    /// The corpora at B, by name.
    pub matrices: Vec<Matrix>,
    /// Each corpus at B or at A, described, by name.
    pub corpora: Vec<Corpus>,
    /// Each property, described, by name.
    pub properties: Vec<Described>,
}

/// What the report found at one revision that it can't show as it is. The
/// report shows the problem, and doesn't pick.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Problem {
    /// The revision's name.
    pub at: String,
    /// The file, then the section and line in it, from the top of the
    /// repository, or empty for the corpus root as a whole.
    pub r#where: String,
    pub msg: String,
}

/// A class of change to a cell, in rank order.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Rank {
    /// The cell's outcome differs. It is the default, as Go's zero Rank.
    #[default]
    OutcomeChanged,
    /// The cell is only at B.
    Appeared,
    /// The cell is only at A.
    Disappeared,
    /// Another of its files differs, under the same outcome.
    BytesChanged,
    /// Its inputs file alone differs, under the same outcome.
    RangesChanged,
}

/// The rank's words: `outcome changed`, `appeared`, `disappeared`, `bytes
/// changed` and `ranges changed`. Go: Rank.String.
impl fmt::Display for Rank {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Rank::OutcomeChanged => "outcome changed",
            Rank::Appeared => "appeared",
            Rank::Disappeared => "disappeared",
            Rank::BytesChanged => "bytes changed",
            Rank::RangesChanged => "ranges changed",
        })
    }
}

/// One cell's change.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Change {
    pub rank: Rank,
    pub case: String,
    pub column: String,
    /// The outcome at A, as the outcome file holds it less its newline, or
    /// empty where the cell isn't. It is bytes, as the file holds it.
    pub before: Vec<u8>,
    /// The outcome at B, as `before` is at A.
    pub after: Vec<u8>,
    /// The cell's other files that were added, changed or removed, or whose
    /// reverse maps alone changed, by path, then, for a file lift's cell,
    /// its product's, by path. Its inputs file is none of them.
    pub files: Vec<FileChange>,
    /// What the case states, at B, or at A for a cell that disappeared.
    pub properties: Vec<Property>,
    /// The text of the gaps line that marks the cell, at the same revision,
    /// or empty.
    pub gap: Text,
}

/// One file of a cell that changed, by its path under the column's
/// directory, or, for a file of a file lift's product, by its path from
/// the case's `via/`, as `via/<lift>/<path>`: its bytes, with a line diff
/// from A to B, or its reverse map alone.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FileChange {
    pub path: String,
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

/// A line of a file's reverse map that one revision's map holds and the
/// other's lacks.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RangeLine {
    /// `b'-'` for A's and `b'+'` for B's.
    pub kind: u8,
    /// The line as the inputs file writes it, less its indent.
    pub text: String,
}

/// A property a case states, with its description at B, or at A for a
/// property B lacks.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Property {
    pub name: String,
    pub description: Text,
    /// Empty for what the case's own properties section states, and
    /// [`GIVEN`](super::GIVEN) or [`KEPT`](super::KEPT) for what a
    /// perturbation's variant states.
    pub how: String,
}

/// Reads both revisions and compares them. It reads every registry of the
/// corpus root at both, and refuses one of a format it doesn't read,
/// before it reads anything else.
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
    let root = corpus_root(&opts.root, repo.prefix(), &revs, trees)?;
    let mut regs: [Vec<Found>; 2] = Default::default();
    for i in 0..2 {
        if let Some(module) = find_module(trees[i], &root) {
            regs[i] = read_registries(&revs[i], trees[i], &module, &root)?;
        }
    }
    const ADVICE: &str = "Name the corpus root with -root, relative to the current directory, or run the report from the directory of a package that registers it";
    let shown = String::from_utf8_lossy(&root);
    if regs[0].is_empty() && regs[1].is_empty() {
        return Err(jenny::Error::new(format!(
            "no registry records the corpus root {shown}, at {} or at {}.\n{ADVICE}",
            revs[0].name, revs[1].name
        )));
    }
    if regs[1].is_empty() {
        return Err(jenny::Error::new(format!(
            "no registry records the corpus root {shown} at {}, though some do at {}, and the report shows the corpus at its second revision.\n{ADVICE}",
            revs[1].name, revs[0].name
        )));
    }
    let a = load(&revs[0], trees[0], &root, &regs[0])?;
    let mut b = load(&revs[1], trees[1], &root, &regs[1])?;
    let (links, bad) = new_linker(&b.links);
    for bl in bad {
        let regs = b.link_regs.get(&bl.pattern).cloned().unwrap_or_default();
        let verb = if regs.len() > 1 { "give" } else { "gives" };
        let msg = format!(
            "{} {verb} the issue link pattern {}, which is not a regular expression ({}), so the report links no text through it.",
            and_list(&regs),
            jenny::quote::quote(&bl.pattern),
            bl.err
        );
        b.problem("", msg);
    }
    let mut r = Report {
        a: a.rev.clone(),
        b: b.rev.clone(),
        root: root.clone(),
        ..Report::default()
    };
    r.problems = b.problems.iter().chain(&a.problems).cloned().collect();
    // A property's description is B's, or A's where B lists no property of
    // its name.
    let mut props = a.props.clone();
    props.extend(b.props.iter().map(|(k, v)| (k.clone(), v.clone())));
    r.findings = findings_changes(&a, &b, &links);
    r.changes = changes(&a, &b, &props, &links);
    r.matrices = matrices(&b, &r.changes, &props, &links);
    (r.corpora, r.properties) = describe(&a, &b, &links);
    Ok(r)
}

/// The corpus root, as a slash path from the top of the repository. Given
/// one, it is relative to the directory the report runs in, whose path from
/// the top is `prefix`. Without one, it is found as a test finds it, at B,
/// or at A when B has no workspace there: the corpus root that the registry
/// of the package in that directory records, or else the workspace root.
/// The paths are bytes, as git names directories. Go: corpusRoot, whose
/// root is the module root.
fn corpus_root(
    given: &str,
    prefix: &[u8],
    revs: &[Rev; 2],
    trees: [&Tree; 2],
) -> Result<Vec<u8>, jenny::Error> {
    if !given.is_empty() {
        if jenny::fs::is_abs(given) {
            return Err(jenny::Error::new(format!(
                "-root {given} is an absolute path. Name the corpus root relative to the current directory"
            )));
        }
        // Go's filepath.ToSlash, the identity on Unix.
        let root = bytepath::join(&[prefix, given.as_bytes()]);
        if root == b".." || root.starts_with(b"../") {
            return Err(jenny::Error::new(format!(
                "-root {given} is outside the repository"
            )));
        }
        return Ok(root);
    }
    for i in [1, 0] {
        let Some(module) = find_module(trees[i], prefix) else {
            continue;
        };
        let p = bytepath::join(&[prefix, b"testdata", registry::NAME.as_bytes()]);
        if stat_not_exist(trees[i], &p) {
            return Ok(module);
        }
        let shown = String::from_utf8_lossy(&p).into_owned();
        let data = super::load::fs_name("readfile", &p)
            .and_then(|p| Fs::read_file(trees[i], p))
            .map_err(|err| {
                jenny::Error::wrap(format!("reading {shown} at {}: {err}", revs[i].name), err)
            })?;
        let h = registry::peek(&data).map_err(|err| unreadable(&shown, &revs[i], err))?;
        return Ok(bytepath::join(&[&module, h.corpus_root.as_bytes()]));
    }
    Err(jenny::Error::new(format!(
        "no {} is in {} or any directory above it, at {} or at {}",
        MANIFEST.rust,
        String::from_utf8_lossy(prefix),
        revs[0].name,
        revs[1].name
    )))
}

/// Whether stating the name in a tree fails because nothing has it. Go:
/// errors.Is(err, fs.ErrNotExist) of fs.Stat, which a tree refuses with
/// fs.ErrInvalid on a name that isn't UTF-8.
fn stat_not_exist(tree: &Tree, name: &[u8]) -> bool {
    match std::str::from_utf8(name) {
        Ok(name) => Fs::stat(tree, name).is_err_and(|err| err.is_not_exist()),
        Err(_) => false,
    }
}

/// The workspace root of a directory in a tree, as
/// [`toolchain::MANIFEST`](crate::toolchain::MANIFEST) describes it: the
/// nearest directory, from `dir` upward, whose manifest is a regular file
/// with a [`WORKSPACE_TABLE`](crate::toolchain::WORKSPACE_TABLE), or else
/// the nearest whose manifest is a regular file. A manifest that can't be
/// stated or read marks no root. Go: findModule, the nearest directory that
/// holds a go.mod, which is always a module's root.
fn find_module(tree: &Tree, dir: &[u8]) -> Option<Vec<u8>> {
    let mut nearest = None;
    let mut d = dir.to_vec();
    loop {
        let manifest = bytepath::join(&[&d, MANIFEST.rust.as_bytes()]);
        // A tree states no name that isn't UTF-8.
        if let Ok(manifest) = std::str::from_utf8(&manifest)
            && Fs::stat(tree, manifest).is_ok_and(|fi| fi.mode().is_regular())
        {
            if Fs::read_file(tree, manifest).is_ok_and(|data| has_workspace_table(&data)) {
                return Some(d);
            }
            nearest.get_or_insert_with(|| d.clone());
        }
        if d == b"." {
            return nearest;
        }
        d = bytepath::dir(&d);
    }
}

/// Compares every cell of the two snapshots, and ranks those that changed.
/// A cell whose product either revision leaves out has no product to
/// compare. A cell whose files are the same ranks on its inputs file, byte
/// for byte, less the maps of a product either revision leaves out.
/// `props` holds each property's description. Go: changes.
fn changes(
    a: &Snapshot,
    b: &Snapshot,
    props: &BTreeMap<String, String>,
    links: &Linker,
) -> Vec<Change> {
    let mut keys: Vec<&CellKey> = a.cells.keys().chain(b.cells.keys()).collect();
    keys.sort();
    keys.dedup();

    let mut out = Vec::new();
    for k in keys {
        let (ca, cb) = (a.cells.get(k), b.cells.get(k));
        let mut ch = Change {
            rank: Rank::default(),
            case: k.c.string(),
            column: k.column.clone(),
            before: Vec::new(),
            after: Vec::new(),
            files: Vec::new(),
            properties: Vec::new(),
            gap: Text::default(),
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
            (None, None) => unreachable!("a cell at A or at B"),
        }
        let left_out = a.left_out.contains(k) || b.left_out.contains(k);
        ch.files = file_changes([a, b], k, !left_out);
        once_diffs(&mut ch.files);
        if ch.rank == Rank::BytesChanged && !ch.files.iter().any(|f| f.how != RANGES_ONLY) {
            let product = if left_out {
                format!("{VIA}/{}/", k.column)
            } else {
                String::new()
            };
            if inputs_equal(inputs(ca), inputs(cb), &product) {
                continue;
            }
            ch.rank = Rank::RangesChanged;
        }
        ch.properties = at.properties(&k.c, props, links);
        if let Some(text) = at.gaps.get(k) {
            ch.gap = links.text(text);
        }
        out.push(ch);
    }
    out.sort_by_key(|ch| ch.rank);
    out
}

/// A cell's inputs file, where it is and has one.
fn inputs(c: Option<&CellAt>) -> Option<&InputsAt> {
    c?.inputs.as_ref()
}

/// Whether two revisions' inputs files of a cell are the same: both absent,
/// or both present with the same bytes, less the maps of the files under
/// `product`, where `product` isn't empty. Go: inputsEqual.
fn inputs_equal(a: Option<&InputsAt>, b: Option<&InputsAt>, product: &str) -> bool {
    match (a, b) {
        (Some(a), Some(b)) => a.less(product) == b.less(product),
        (a, b) => a.is_none() && b.is_none(),
    }
}

/// A cell's files, other than its outcome and its inputs file, that differ
/// between two revisions, or whose reverse maps alone do, by path, then its
/// product's, by path, each with its diff and its input lines, when
/// `products` says to compare them. `snaps` are the revisions, either of
/// which may lack the cell. Go: fileChanges.
fn file_changes(snaps: [&Snapshot; 2], k: &CellKey, products: bool) -> Vec<FileChange> {
    let cells = [snaps[0].cells.get(k), snaps[1].cells.get(k)];
    let none = BTreeMap::new();
    let mut files = [&none, &none];
    let mut product = [&none, &none];
    for (i, c) in cells.iter().enumerate() {
        if let Some(c) = c {
            (files[i], product[i]) = (&c.files, &c.product);
        }
    }
    if !products {
        product = [&none, &none];
    }
    let mut out = changed_files(snaps, cells, k, files, "");
    out.extend(changed_files(
        snaps,
        cells,
        k,
        product,
        &format!("{VIA}/{}/", k.column),
    ));
    out
}

/// The files that differ between two revisions' sets of a cell's files, or
/// whose reverse maps alone do, by path, each with its diff, what changed
/// in its map and its input lines, and each path after the prefix, which is
/// also the path its map is under. Either cell may be `None`. Go:
/// changedFiles.
fn changed_files(
    snaps: [&Snapshot; 2],
    cells: [Option<&CellAt>; 2],
    k: &CellKey,
    set: [&BTreeMap<String, Vec<u8>>; 2],
    prefix: &str,
) -> Vec<FileChange> {
    let (ca, cb) = (cells[0], cells[1]);
    let (fa, fb) = (set[0], set[1]);
    let mut paths: Vec<&String> = fa.keys().chain(fb.keys()).collect();
    paths.sort();
    paths.dedup();
    let mut out = Vec::new();
    for p in paths {
        let (da, db) = (fa.get(p), fb.get(p));
        let mut fc = FileChange {
            path: format!("{prefix}{p}"),
            ..FileChange::default()
        };
        if da.is_some() && db.is_some() {
            fc.ranges = range_changes(
                super::load::cell_map_of(ca, &fc.path),
                super::load::cell_map_of(cb, &fc.path),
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
        fc.inputs = inputs_of(snaps, cells, k, &fc, [da.is_some(), db.is_some()]);
        out.push(fc);
    }
    out
}

/// The lines of a file's reverse map at A that B's lacks, then those of
/// B's that A's lacks, each in its map's order, or none unless both maps
/// are given. The maps are canonical, so neither holds a line twice, and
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
    /// What a case states, each with its description from `props`. Go:
    /// snapshot.properties.
    pub(super) fn properties(
        &self,
        k: &CaseKey,
        props: &BTreeMap<String, String>,
        links: &Linker,
    ) -> Vec<Property> {
        let Some(c) = self.cases.get(k) else {
            return Vec::new();
        };
        c.properties
            .iter()
            .map(|st| Property {
                name: st.name.clone(),
                description: links.text(props.get(&st.name).map_or(b"", |d| d.as_bytes())),
                how: st.how.to_owned(),
            })
            .collect()
    }
}
