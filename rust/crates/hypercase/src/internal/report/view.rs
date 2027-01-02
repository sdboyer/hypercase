// Ported from github.com/sdboyer/hypercase/internal/report/view.go (14b8f25f).
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

use std::collections::{BTreeMap, BTreeSet};

use jenny::fs::Fs;

use super::links::{Linker, Text};
use super::load::{
    HypercaseKey, InputKey, RefusedEntry, Revision, Snapshot, UnreadSet, load, read_registries,
    registered, unlisted_base, unread_base,
};
use super::report::{Located, corpus_root, locate, names_none, product_prefix};
use super::{Problem, Rev, bad_range};
use crate::archive::{
    FAILED, InputId, InputKind, OUTCOME_FILE, PANICKED, PASSED, SKIPPED, STATES, STOPPED, Section,
    TestId, VIA,
};
use crate::internal::crosscheck::langs;
use crate::internal::gitfs::{Repo, Tree, WorkTree, work_tree};
use crate::internal::registry;
use crate::internal::root::{self as introot, RepoDir};
use crate::internal::{base64, crosscheck, osfs, revmap, utf8, view};

#[cfg(test)]
mod view_test;

/// The name a view gives the working tree, its revision when it is given
/// none. Go: WorkingTree.
pub const WORKING_TREE: &str = "the working tree";

/// What a view is asked for.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ViewOptions {
    /// The directory the view runs in, in a git working tree.
    pub dir: String,
    /// git's environment, or `None` for this process's. Go: a nil slice.
    pub env: Option<Vec<String>>,
    /// The corpus root, relative to `dir` and inside the repository, as
    /// [`Options`](super::Options)' `root` is, and found as a report finds
    /// it when empty, at the revision shown.
    pub root: String,
    /// The revision to show, which must resolve to a commit, or empty for
    /// the working tree, which the view reads from disk as it reads a
    /// commit, following no symbolic link ([`work_tree`]).
    pub rev: String,
    /// The revision to show what changed since, which must resolve to a
    /// commit, or empty for none. The view finds the corpus root at `rev`,
    /// or at `base` where `rev` has no workspace there, as a report finds it
    /// at its second revision or its first.
    pub base: String,
}

/// Names the view, in what it says. Go: viewCommand.
pub(super) const VIEW_COMMAND: &str = "view";

/// A revision's tree, as the view reads it: a commit's, or the working
/// tree. Go: the fs.FS of either.
enum RevTree {
    Commit(Tree),
    Work(WorkTree),
}

impl RevTree {
    /// The tree, as [`corpus_root`] and [`read_registries`] read it.
    fn fs(&self) -> &dyn Fs {
        match self {
            RevTree::Commit(tree) => tree,
            RevTree::Work(tree) => tree,
        }
    }

    /// The tree, as [`load`] reads it.
    fn revision(&self) -> &dyn Revision {
        match self {
            RevTree::Commit(tree) => tree,
            RevTree::Work(tree) => tree,
        }
    }
}

/// Reads one revision of a corpus root, through the loader the report
/// reads each of its revisions with, and returns its model: its
/// registries' packages, flaws, types and tests; each corpus's matrix; the
/// archives' sections; and the problems the loader found. Given a base, it
/// reads the base too, and the model's changes are what changed since it,
/// of the hypercases as the report ranks them, of the corpus checks' findings as
/// the report gives them, and of what the report ranks no hypercase on. It reads
/// every registry of the corpus root before it reads anything else, and
/// refuses one of a version it doesn't read at the revision shown. At the
/// base, it reads nothing else, and the model has no changes, and a problem
/// that says why, as a report says it. So it is for a corpus's directory
/// with an entry that is no input, as
/// [`walk::inputs`](crate::internal::walk::inputs) refuses it, which fails
/// the view at the revision shown. Go: BuildView.
pub fn build_view(opts: &ViewOptions) -> Result<view::Model, jenny::Error> {
    let repo = Repo::open(&opts.dir, opts.env.as_deref())?;
    // Go defers the repository's Close, and drops its error.
    let r = build_view_in(&repo, opts);
    let _ = repo.close();
    r
}

/// The lock of the corpus root `root` in the working tree whose top is
/// `top`, on disk, or empty where the corpus root has no testdata/
/// directory, whose lock file is in it: there, no update writes, and the
/// view takes no lock. Go: workingLock.
fn working_lock(top: &str, root: &RepoDir) -> String {
    let dir = jenny::fs::join(&[top, root.dir()]);
    match osfs::lstat(&introot::testdata_in(&dir)) {
        Ok(fi) if fi.is_dir() => introot::lock_in(&dir),
        _ => String::new(),
    }
}

/// [`build_view`], in the repository it opened. Go: the rest of
/// BuildView.
fn build_view_in(repo: &Repo, opts: &ViewOptions) -> Result<view::Model, jenny::Error> {
    let commit_of = |name: &str| -> Result<(Rev, RevTree), jenny::Error> {
        let commit = repo.resolve(name)?;
        let tree = repo.tree(&commit)?;
        let rev = Rev {
            name: name.to_owned(),
            commit,
        };
        Ok((rev, RevTree::Commit(tree)))
    };
    let mut revs = Vec::new();
    let mut trees = Vec::new();
    if !opts.base.is_empty() {
        let (rev, tree) = commit_of(&opts.base)?;
        revs.push(rev);
        trees.push(tree);
    }
    let mut work_top = String::new(); // the working tree's top on disk, where the view shows it
    let (rev, tree) = if opts.rev.is_empty() {
        work_top = repo.top()?;
        let rev = Rev {
            name: WORKING_TREE.to_owned(),
            commit: String::new(),
        };
        (rev, RevTree::Work(work_tree(&work_top)))
    } else {
        commit_of(&opts.rev)?
    };
    revs.push(rev.clone());
    trees.push(tree);
    let fss: Vec<&dyn Fs> = trees.iter().map(RevTree::fs).collect();
    let root = corpus_root(VIEW_COMMAND, &opts.root, repo.prefix(), &revs, &fss)?;
    let mut head = revs.len() - 1;
    let mut regs: Vec<registry::Declared> =
        revs.iter().map(|_| registry::Declared::default()).collect();
    let mut locs: Vec<Located> = revs.iter().map(|_| Located::default()).collect();
    let mut unread: Option<UnreadSet> = None;
    for i in 0..revs.len() {
        locs[i] = locate(&root);
        if i == head && opts.rev.is_empty() {
            locs[i].lock = working_lock(&work_top, &root);
        }
        match read_registries(VIEW_COMMAND, &revs[i], fss[i], &locs[i]) {
            Ok(d) => regs[i] = d,
            Err(err) if i < head && err.find::<UnreadSet>().is_some() => {
                unread = err.find::<UnreadSet>().cloned();
            }
            Err(err) => return Err(err),
        }
    }
    const ADVICE: &str = "Name a corpus root with --root, relative to the current directory, or run the view inside one";
    if !registered(&regs[head]) {
        if head > 0 && (registered(&regs[0]) || unread.is_some()) {
            return Err(jenny::Error::new(format!(
                "{} at {}, though some do at {}, and the view shows the corpus at {}.\n{ADVICE}",
                names_none(&root),
                rev.name,
                revs[0].name,
                rev.name
            )));
        }
        return Err(jenny::Error::new(format!(
            "{} at {}.\n{ADVICE}",
            names_none(&root),
            rev.name
        )));
    }
    if unread.is_some() {
        // The base is left unread, and the view shows the revision alone.
        revs.drain(..head);
        trees.drain(..head);
        regs.drain(..head);
        locs.drain(..head);
        head = 0;
    }
    let mut snaps = Vec::new();
    let mut refused: Option<RefusedEntry> = None;
    let mut ds = regs.into_iter();
    for i in 0..revs.len() {
        let d = ds.next().expect("a revision's registries");
        match load(
            VIEW_COMMAND,
            head > 0,
            &revs[i],
            trees[i].revision(),
            &locs[i],
            d,
        ) {
            Ok(s) => snaps.push(s),
            Err(err) if i < head && err.find::<RefusedEntry>().is_some() => {
                refused = err.find::<RefusedEntry>().cloned();
                break;
            }
            Err(err) => return Err(err),
        }
    }
    if refused.is_some() {
        // A base whose corpus has an entry that is no input is left
        // unread too, and the revision is read as one compared with none.
        revs.drain(..head);
        trees.drain(..head);
        locs.drain(..head);
        head = 0;
        let d = ds.next().expect("the head's registries");
        snaps = vec![load(
            VIEW_COMMAND,
            false,
            &revs[0],
            trees[0].revision(),
            &locs[0],
            d,
        )?];
    }
    // Each revision's subject, which the loader doesn't read.
    let mut subjects = vec![String::new(); revs.len()];
    for (i, r) in revs.iter().enumerate() {
        if r.commit.is_empty() {
            continue;
        }
        subjects[i] = repo.subject(&r.commit)?;
    }
    let hs = &mut snaps[head];
    let links = hs.linker();
    let mut m = new_model(hs, &links);
    m.rev.subject = subjects[head].clone();
    if let Some(unread) = &unread {
        m.problems.insert(
            0,
            view::Problem {
                r#where: unread.path(),
                msg: unread_base(unread, &rev),
                ..view::Problem::default()
            },
        );
    } else if let Some(refused) = &refused {
        m.problems.insert(
            0,
            view::Problem {
                r#where: refused.err.path.clone(),
                msg: unlisted_base(VIEW_COMMAND, refused, &rev),
                ..view::Problem::default()
            },
        );
    }
    if head > 0 {
        // The base's model links its text with the base's own patterns,
        // and has a problem for each of them that isn't a regular
        // expression, as the head's has for its.
        let base_links = snaps[0].linker();
        let bm = new_model(&snaps[0], &base_links);
        let mut ch = super::viewchanges::view_changes(&snaps[0], &snaps[head], &bm, &mut m, &links);
        ch.base.subject = subjects[0].clone();
        m.changes = Some(ch);
    }
    m.navigate();
    m.add_todo();
    Ok(m)
}

/// The model of a snapshot, from the registries it is loaded from. Every
/// list in it has one order, so the model depends only on the snapshot.
/// Go: newModel.
pub(super) fn new_model(s: &Snapshot, links: &Linker) -> view::Model {
    let d = &s.declared;
    let text = |b: &[u8]| view_text(links.text(b));
    let mut m = view::Model {
        rev: view::Rev {
            name: s.rev.name.clone(),
            commit: s.rev.commit.clone(),
            ..view::Rev::default()
        },
        root: utf8::to_string(&s.root),
        registry_version: d.regs.iter().map(|g| g.registry.version).fold(0, i64::max),
        ..view::Model::default()
    };
    for p in &s.problems {
        m.problems.push(view::Problem {
            r#where: p.r#where.clone(),
            msg: p.msg.clone(),
            ..view::Problem::default()
        });
    }
    m.packages = view_packages(s, d, &text);
    let (lang_checks, pairs) = view_lang_checks(s, d);
    m.cross_checks = view_cross_checks(s, d, &text);
    m.cross_checks.extend(lang_checks);
    m.flaws = view_flaws(s, d, &text);
    let (tests, codes) = view_tests(s, d, &text);
    let types = view_types(s, d, &tests, &text);
    m.types = types.values().cloned().collect();
    // Go: slices.SortedFunc, by depth, then ID, which is unique.
    m.types
        .sort_by(|a, b| a.depth.cmp(&b.depth).then_with(|| a.id.cmp(&b.id)));
    m.corpora = view_corpora(s, d, &tests, &types, &pairs, &text);
    for p in misplaced_gaps(s) {
        m.problems.push(view::Problem {
            r#where: p.r#where,
            msg: p.msg,
            hypercase: p.hypercase,
        });
    }
    m.archives = view_archives(s);
    // Each test's end states, from its hypercases in every corpus.
    let mut hypercases: BTreeMap<&str, Vec<view::Hypercase>> = BTreeMap::new();
    for c in &m.corpora {
        for r in &c.rows {
            for hc in &r.hypercases {
                if hc.present {
                    hypercases.entry(&hc.test).or_default().push(hc.clone());
                }
            }
        }
    }
    let mut out = Vec::new();
    for (id, c) in &tests {
        let mut c = c.clone();
        c.end_states = end_states(
            &c,
            hypercases.get(c.name.as_str()).map_or(&[], Vec::as_slice),
            codes.get(id).copied().unwrap_or(false),
        );
        out.push(c);
    }
    m.tests = out;
    m.matrix = Some(view::new_matrix(&m));
    m.add_stages();
    m
}

/// Linked text as the model has it: each segment's bytes as a string, one
/// U+FFFD for each byte that isn't UTF-8. Go: viewText.
pub(super) fn view_text(t: Text) -> view::Text {
    view::Text(
        t.0.into_iter()
            .map(|seg| view::Segment {
                text: utf8::to_string(&seg.text),
                url: utf8::to_string(&seg.url),
            })
            .collect(),
    )
}

/// The packages whose registries record the corpus root, in their order,
/// each with its corpus checks: those its registry lists, and, before
/// registries listed them, those whose findings files the loader read by
/// name, whether it could parse them or not. Go: viewPackages.
fn view_packages(
    s: &Snapshot,
    d: &registry::Declared,
    text: &dyn Fn(&[u8]) -> view::Text,
) -> Vec<view::Package> {
    let mut out = Vec::new();
    for g in &d.regs {
        let pkg = s.loc.at(g.package.dir());
        let mut p = view::Package {
            dir: pkg.clone(),
            registry: g.path(),
            registry_version: g.registry.version,
            root_package: g.registry.root_package,
            codes: g.registry.codes,
            positions: g.registry.positions,
            checks: Vec::new(),
        };
        let mut names = BTreeSet::new();
        names.extend(s.checks.keys().filter(|k| k.pkg == pkg).map(|k| &k.name));
        names.extend(s.findings.keys().filter(|k| k.pkg == pkg).map(|k| &k.name));
        names.extend(s.unread.iter().filter(|k| k.pkg == pkg).map(|k| &k.name));
        for name in names {
            let k = super::findings::CheckKey {
                pkg: pkg.clone(),
                name: name.clone(),
            };
            let mut c = view::Check {
                name: name.clone(),
                description: text(s.checks.get(&k).map_or(b"", |d| d.as_bytes())),
                findings: None,
                read: !s.unread.contains(&k),
            };
            if c.read {
                c.findings = Some(
                    s.findings
                        .get(&k)
                        .map_or(&[][..], Vec::as_slice)
                        .iter()
                        .map(|f| utf8::to_string(f))
                        .collect(),
                );
            }
            p.checks.push(c);
        }
        out.push(p);
    }
    out
}

/// Each cross-check the registries list, by package, in the packages'
/// order, then by name, with the groups of tests it pairs among the tests
/// that have hypercases, and the standing of each input that some test of a
/// group has a hypercase of. A hypercase's files are those it commits under
/// `out/<test>/`, its outcome and its inputs file among them, as the
/// run compares them. Go: viewCrossChecks.
fn view_cross_checks(
    s: &Snapshot,
    d: &registry::Declared,
    text: &dyn Fn(&[u8]) -> view::Text,
) -> Vec<view::CrossCheck> {
    let mut out = Vec::new();
    // input → test → the hypercase's files
    let mut by_input: BTreeMap<&InputKey, BTreeMap<&TestId, BTreeMap<String, Vec<u8>>>> =
        BTreeMap::new();
    for (k, hc) in &s.hypercases {
        let mut files = hc.files.clone();
        files.insert(OUTCOME_FILE.to_owned(), hc.line.clone());
        if let Some(inputs) = &hc.inputs {
            files.insert(revmap::NAME.to_owned(), inputs.data.clone());
        }
        by_input.entry(&k.c).or_default().insert(&k.test, files);
    }
    for g in &d.regs {
        let lang = g.lang.as_str();
        let tests: Vec<String> = s
            .hypercases
            .keys()
            .filter(|k| k.test.lang() == lang)
            .map(|k| k.test.name().to_owned())
            .collect::<BTreeSet<_>>()
            .into_iter()
            .collect();
        // A cross-check compares the hypercases of the tests in the language of
        // its registry, as the run of that language compares them: what
        // crosscheck::compare reads of each input's hypercases, by name.
        let views: BTreeMap<&InputKey, BTreeMap<&str, &BTreeMap<String, Vec<u8>>>> = by_input
            .iter()
            .map(|(k, hypercases)| {
                let in_lang = hypercases
                    .iter()
                    .filter(|(t, _)| t.lang() == lang)
                    .map(|(t, f)| (t.name(), f))
                    .collect();
                (*k, in_lang)
            })
            .collect();
        let written = |names: &[String]| -> Vec<String> {
            names
                .iter()
                .map(|n| TestId::new(n, lang).to_string())
                .collect()
        };
        let mut checks = Vec::new();
        for c in g.registry.checks.iter().flatten() {
            let Some(cc) = &c.cross_check else {
                continue;
            };
            let mut cl = view::CrossCheck {
                name: c.name.clone(),
                description: text(c.description.as_bytes()),
                package: s.loc.at(g.package.dir()),
                built_in: false,
                tests: cc.tests.clone(),
                files: cc.files.clone(),
                groups: Vec::new(),
            };
            for g in crosscheck::pairs(&cc.tests, &tests) {
                let mut grp = view::CrossCheckGroup {
                    tests: written(&g),
                    inputs: Vec::new(),
                };
                for (input, hypercases) in &views {
                    if !g.iter().any(|t| hypercases.contains_key(t.as_str())) {
                        continue;
                    }
                    let (standing, mut detail) = crosscheck::compare(&g, hypercases, &cl.files);
                    if standing == crosscheck::Standing::Unpaired {
                        detail = written(&detail);
                    }
                    grp.inputs.push(view::CrossCheckInput {
                        inputs: vec![input.to_string(); g.len()],
                        standing: standing.as_str().to_owned(),
                        detail,
                        product: Vec::new(),
                        unwritten: Vec::new(),
                        marked: Vec::new(),
                        by_variant: Vec::new(),
                    });
                }
                cl.groups.push(grp);
            }
            checks.push(cl);
        }
        // Go: slices.SortFunc, by name, which is unique in a registry.
        checks.sort_by(|a, b| a.name.cmp(&b.name));
        out.extend(checks);
    }
    out
}

/// The standing of a comparison [`langs::compare`] makes, as the
/// root-package check judges it, of the sides written that no gap marks:
/// exempt where gaps leave fewer than two of them, as
/// [`langs::Comparison::exempt`] judges it; else differs where one differs
/// from the first, with the files that differ, each once, by top, then
/// path; else unpaired where some side no gap marks isn't written; else
/// agrees. The places in its sides of the sides no gap marks that aren't
/// written, and of those a gap marks, come after. A comparison of no side
/// written has no standing, `None`. Go: langStanding.
fn lang_standing(
    cn: &langs::Comparison,
) -> (
    Option<crosscheck::Standing>,
    Vec<langs::File>,
    Vec<usize>,
    Vec<usize>,
) {
    let unwritten: Vec<usize> = (0..cn.sides.len())
        .filter(|&i| !cn.sides[i].marked && !cn.sides[i].written)
        .collect();
    let marked: Vec<usize> = (0..cn.sides.len())
        .filter(|&i| cn.sides[i].marked)
        .collect();
    // Go: slices.SortFunc, then slices.Compact.
    let files: Vec<langs::File> = cn
        .differences()
        .into_iter()
        .flat_map(|df| df.files)
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect();
    let standing = if !cn.sides.iter().any(|x| x.written) {
        None
    } else if cn.exempt() {
        Some(crosscheck::Standing::Exempt)
    } else if !files.is_empty() {
        Some(crosscheck::Standing::Differs)
    } else if !unwritten.is_empty() {
        Some(crosscheck::Standing::Unpaired)
    } else {
        Some(crosscheck::Standing::Agrees)
    };
    let files = if standing == Some(crosscheck::Standing::Differs) {
        files
    } else {
        Vec::new()
    };
    (standing, files, unwritten, marked)
}

/// The cross-checks hypercase has built in, by name, and the variant pairs
/// of each corpus, by its directory, both from the comparisons
/// [`langs::compare`] makes, as the root-package check compares them, each
/// with its standing as [`lang_standing`] judges it. There is a cross-check
/// for each test name that two or more languages run over a corpus, whose
/// group is those languages' tests, in the order of their owners'
/// registries, with an input for each comparison of the tests' hypercases that
/// has a standing. Where a perturbation is of fewer of a name's languages
/// than its tests, the comparisons of its variants' hypercases are a group of
/// their own. Each comparison of a perturbation's variants that has a
/// standing is a variant pair of its corpus, by archive, then perturbation
/// name. Go: viewLangChecks.
fn view_lang_checks(
    s: &Snapshot,
    d: &registry::Declared,
) -> (
    Vec<view::CrossCheck>,
    BTreeMap<String, Vec<view::VariantPair>>,
) {
    /// A group's tests, and each input's standing, after the first test's
    /// input, which orders the group's inputs. Go: viewLangChecks's group
    /// and item.
    struct Group {
        tests: Vec<String>,
        items: Vec<(InputKey, view::CrossCheckInput)>,
    }
    /// The group of a test's name and its tests, which it adds where
    /// `by_name` has none. Go: viewLangChecks's groupOf.
    fn group_of<'g>(
        by_name: &'g mut BTreeMap<String, Vec<Group>>,
        name: &str,
        tests: Vec<String>,
    ) -> &'g mut Group {
        let gs = by_name.entry(name.to_owned()).or_default();
        match gs.iter().position(|g| g.tests == tests) {
            Some(i) => &mut gs[i],
            None => {
                gs.push(Group {
                    tests,
                    items: Vec::new(),
                });
                gs.last_mut().expect("a group was just added")
            }
        }
    }
    // a test's name → its groups, in the order found
    let mut by_name: BTreeMap<String, Vec<Group>> = BTreeMap::new();
    // a corpus's directory → its variant pairs
    let mut pairs: BTreeMap<String, Vec<view::VariantPair>> = BTreeMap::new();
    let written =
        |ids: &[&TestId]| -> Vec<String> { ids.iter().map(|id| id.to_string()).collect() };
    for c in &d.corpora {
        for (name, ts) in langs::tests(d, c) {
            if ts.len() > 1 {
                let ids: Vec<&TestId> = ts.iter().map(|t| &t.id).collect();
                group_of(&mut by_name, name, written(&ids));
            }
        }
        for (k, a) in s.archives.iter().filter(|(k, _)| k.corpus == c.dir) {
            for cn in langs::compare(d, c, a) {
                let (Some(standing), files, unwritten, marked) = lang_standing(&cn) else {
                    continue;
                };
                let at = |input: &InputId| InputKey {
                    corpus: c.dir.clone(),
                    archive: k.archive.clone(),
                    input: input.clone(),
                };
                let inputs: Vec<String> =
                    cn.sides.iter().map(|x| at(&x.input).to_string()).collect();
                let pick = |places: &[usize]| -> Vec<String> {
                    places.iter().map(|&i| inputs[i].clone()).collect()
                };
                if cn.sides[0].test.is_zero() {
                    // A perturbation's variants, of no test.
                    let mut p = view::VariantPair {
                        inputs: inputs.clone(),
                        standing: standing.as_str().to_owned(),
                        ..view::VariantPair::default()
                    };
                    if standing != crosscheck::Standing::Exempt {
                        p.marked = pick(&marked);
                    }
                    match standing {
                        crosscheck::Standing::Exempt => p.detail = pick(&marked),
                        crosscheck::Standing::Differs => {
                            p.detail = files
                                .iter()
                                .map(|f| {
                                    if f.path.is_empty() {
                                        f.top.to_owned()
                                    } else {
                                        format!("{}/{}", f.top, f.path)
                                    }
                                })
                                .collect();
                            p.unwritten = pick(&unwritten);
                        }
                        crosscheck::Standing::Unpaired => p.detail = pick(&unwritten),
                        crosscheck::Standing::Agrees => {}
                    }
                    pairs.entry(c.dir.clone()).or_default().push(p);
                    continue;
                }
                let ids: Vec<&TestId> = cn.sides.iter().map(|x| &x.test).collect();
                let tests = |places: &[usize]| -> Vec<String> {
                    places.iter().map(|&i| ids[i].to_string()).collect()
                };
                // the places of the sides marked by their variants' gaps
                let by_variant: Vec<usize> = marked
                    .iter()
                    .copied()
                    .filter(|&i| cn.sides[i].by_variant)
                    .collect();
                let mut std = view::CrossCheckInput {
                    inputs: inputs.clone(),
                    standing: standing.as_str().to_owned(),
                    by_variant: tests(&by_variant),
                    ..view::CrossCheckInput::default()
                };
                if standing != crosscheck::Standing::Exempt {
                    std.marked = tests(&marked);
                }
                match standing {
                    crosscheck::Standing::Exempt => std.detail = tests(&marked),
                    crosscheck::Standing::Unpaired => std.detail = tests(&unwritten),
                    crosscheck::Standing::Differs => {
                        for f in files {
                            if f.top == VIA {
                                std.product.push(f.path);
                            } else {
                                std.detail.push(f.path);
                            }
                        }
                        std.unwritten = tests(&unwritten);
                    }
                    crosscheck::Standing::Agrees => {}
                }
                group_of(&mut by_name, cn.sides[0].test.name(), written(&ids))
                    .items
                    .push((at(&cn.sides[0].input), std));
            }
        }
    }
    let mut out = Vec::new();
    for (name, gs) in by_name {
        let mut cl = view::CrossCheck {
            name,
            built_in: true,
            ..view::CrossCheck::default()
        };
        for mut g in gs {
            for t in &g.tests {
                if !cl.tests.contains(t) {
                    cl.tests.push(t.clone());
                }
            }
            // Go: slices.SortFunc, by inputKey.compare, which is unique in
            // a group.
            g.items.sort_by(|a, b| a.0.cmp(&b.0));
            cl.groups.push(view::CrossCheckGroup {
                tests: g.tests,
                inputs: g.items.into_iter().map(|(_, std)| std).collect(),
            });
        }
        out.push(cl);
    }
    (out, pairs)
}

/// Each flaw the registries list, by name, with its description as the
/// report gives it, and the packages that register it. Go: viewFlaws.
fn view_flaws(
    s: &Snapshot,
    d: &registry::Declared,
    text: &dyn Fn(&[u8]) -> view::Text,
) -> Vec<view::Flaw> {
    d.flaws
        .iter()
        .map(|f| view::Flaw {
            name: f.entry.name.clone(),
            description: text(s.flaws.get(&f.entry.name).map_or(b"", |d| d.as_bytes())),
            packages: s.pkg_dirs(&f.packages),
        })
        .collect()
}

impl Snapshot {
    /// The directories of registries' harnesses, from the top of the
    /// repository, in their order, each once: the view gives packages by
    /// directory, and packages of two languages may share one. Go:
    /// snapshot.pkgDirs.
    fn pkg_dirs(&self, regs: &[registry::Reg]) -> Vec<String> {
        let mut out: Vec<String> = Vec::new();
        for g in regs {
            let dir = self.loc.at(g.package.dir());
            if !out.contains(&dir) {
                out.push(dir);
            }
        }
        out
    }
}

/// Every test the registries list, a morphism that packages only use among
/// them, and every test a hypercase or a gap names that none lists, by name and
/// language, with whether the project of the registry that declares each
/// supplies Codes. Go: viewTests.
fn view_tests(
    s: &Snapshot,
    d: &registry::Declared,
    text: &dyn Fn(&[u8]) -> view::Text,
) -> (BTreeMap<TestId, view::Test>, BTreeMap<TestId, bool>) {
    // The corpora whose hypercases or gaps name a test.
    let mut named: BTreeMap<&TestId, BTreeSet<&str>> = BTreeMap::new();
    for k in s.hypercases.keys().chain(s.gaps.keys()) {
        named.entry(&k.test).or_default().insert(&k.c.corpus);
    }

    let outputs = |os: &[registry::Output]| -> Vec<view::Output> {
        os.iter()
            .map(|o| view::Output {
                pattern: o.pattern.clone(),
                description: text(o.description.as_bytes()),
                inputs: o.inputs.clone(),
            })
            .collect()
    };
    // A path's morphisms are in the language of its test.
    let paths = |ps: &[registry::Path], lang: &str| -> Vec<view::Path> {
        ps.iter()
            .map(|p| view::Path {
                corpus: p.corpus.clone(),
                morphisms: p
                    .morphisms
                    .iter()
                    .map(|l| TestId::new(l, lang).to_string())
                    .collect(),
            })
            .collect()
    };
    let new_test = |id: &TestId| view::Test {
        name: id.to_string(),
        id: id.clone(),
        lang: id.lang().to_owned(),
        ..view::Test::default()
    };

    let mut tests = BTreeMap::new();
    let mut codes = BTreeMap::new();
    for t in &d.tests {
        let mut c = new_test(&t.id);
        // Each may list no corpus, and the page reads the test's corpora
        // as a list.
        c.corpora = t.corpora();
        c.paths = Some(paths(&t.paths(), t.id.lang()));
        for u in &t.uses {
            c.users.push(s.loc.at(u.reg.package.dir()));
        }
        match &t.owner {
            Some(owner) => {
                c.owner = s.loc.at(owner.package.dir());
                c.registries = vec![owner.path()];
                codes.insert(t.id.clone(), owner.registry.codes);
            }
            None => {
                // A morphism that packages only use: the first user's
                // entry, with every user's corpora and paths.
                codes.insert(t.id.clone(), t.uses[0].reg.registry.codes);
            }
        }
        match &t.entry {
            registry::TestEntry::Suite(su) => {
                c.kind = view::SUITE.to_owned();
                c.description = text(su.description.as_bytes());
                c.consumes = d.input_type(t).id.clone();
                c.probe = su.probe;
                c.outputs = outputs(&su.outputs);
                if let Some(cl) = &su.classifier {
                    c.classifier = Some(view::Classifier {
                        name: cl.name.clone(),
                        description: text(cl.description.as_bytes()),
                    });
                }
            }
            registry::TestEntry::Morphism(l) => {
                c.kind = view::MORPHISM.to_owned();
                c.description = text(l.description.as_bytes());
                c.from = d.input_type(t).id.clone();
                c.to = d.product_type(t).map(|n| n.id.clone()).unwrap_or_default();
                c.file = l.file;
                c.outputs = outputs(&l.outputs);
                c.product_files = outputs(&l.product_files);
                if c.file {
                    c.product_dir = product_prefix(&t.id);
                }
            }
        }
        tests.insert(t.id.clone(), c);
    }
    for (id, corpora) in named {
        if !tests.contains_key(id) {
            let mut c = new_test(id);
            c.corpora = corpora.into_iter().map(str::to_owned).collect();
            tests.insert(id.clone(), c);
        }
    }
    (tests, codes)
}

/// The type graph's nodes, by ID: each node of the types the registries
/// name, as the registries relate them, each with its type in each language
/// and its depth through the morphisms. Go: viewTypes.
fn view_types(
    s: &Snapshot,
    d: &registry::Declared,
    tests: &BTreeMap<TestId, view::Test>,
    text: &dyn Fn(&[u8]) -> view::Text,
) -> BTreeMap<String, view::Type> {
    let mut types: BTreeMap<String, view::Type> = BTreeMap::new();
    for n in &d.types {
        types.insert(
            n.id.clone(),
            view::Type {
                id: n.id.clone(),
                corpus: n.corpus.clone(),
                raw: n.raw,
                types: n
                    .types
                    .iter()
                    .map(|lt| view::LangType {
                        lang: lt.lang.clone(),
                        spelling: lt.r#type.spelling.clone(),
                        path: lt.r#type.path.clone(),
                    })
                    .collect(),
                ..view::Type::default()
            },
        );
    }
    for c in &d.corpora {
        let Some(n) = d.format_type(c) else {
            continue;
        };
        let t = types.get_mut(&n.id).expect("a node of the registries");
        // A type of more than one directory is the first's.
        if t.corpus.is_empty() {
            t.corpus = c.dir.clone();
            t.description = text(s.formats.get(&c.dir).map_or(b"", |d| d.as_bytes()));
        }
        for p in s.pkg_dirs(&c.packages) {
            if !t.packages.contains(&p) {
                t.packages.push(p);
            }
        }
    }
    let mut into: BTreeMap<String, Vec<String>> = BTreeMap::new(); // a type → the types morphisms reach it from
    for c in tests.values() {
        if c.kind == view::MORPHISM {
            into.entry(c.to.clone()).or_default().push(c.from.clone());
        }
    }
    // A type's depth is the most morphisms any chain takes to reach it. A
    // chain that comes back to a type it passed through stops there, so on
    // a cycle of morphisms, which fails a run but can be committed, depths
    // depend on where the walk starts: at each type in turn, by ID.
    fn walk(
        id: &str,
        into: &BTreeMap<String, Vec<String>>,
        depth: &mut BTreeMap<String, usize>,
        visiting: &mut BTreeSet<String>,
    ) -> usize {
        if let Some(&d) = depth.get(id) {
            return d;
        }
        if visiting.contains(id) {
            return 0;
        }
        visiting.insert(id.to_owned());
        let mut d = 0;
        for from in into.get(id).into_iter().flatten() {
            d = d.max(walk(from, into, depth, visiting) + 1);
        }
        visiting.remove(id);
        depth.insert(id.to_owned(), d);
        d
    }
    let mut depth = BTreeMap::new();
    let mut visiting = BTreeSet::new();
    for (id, t) in &mut types {
        t.depth = walk(id, &into, &mut depth, &mut visiting);
    }
    types
}

/// Each corpus the registries declare, by directory, with its
/// perturbations, its variant pairs, as `pairs` gives them by directory,
/// and its matrix. Go: viewCorpora.
fn view_corpora(
    s: &Snapshot,
    d: &registry::Declared,
    tests: &BTreeMap<TestId, view::Test>,
    types: &BTreeMap<String, view::Type>,
    pairs: &BTreeMap<String, Vec<view::VariantPair>>,
    text: &dyn Fn(&[u8]) -> view::Text,
) -> Vec<view::Corpus> {
    // corpus, perturbation's variant → the package that owns its
    // perturbation
    let mut owners: BTreeMap<(&str, &InputId), String> = BTreeMap::new();
    for c in &d.corpora {
        for tr in &c.perturbations {
            owners.insert((&c.dir, &tr.id), s.loc.at(tr.owner.package.dir()));
        }
    }
    // type_of is each corpus's type node: its format's, not the raw input
    // view a suite over it alone consumes; where registries give a corpus
    // two types, the first by ID.
    let mut type_of: BTreeMap<&str, &str> = BTreeMap::new();
    for (id, t) in types {
        if !t.corpus.is_empty() && !t.raw && !type_of.contains_key(t.corpus.as_str()) {
            type_of.insert(&t.corpus, id);
        }
    }
    // at is where a test sits in a matrix: morphisms, then suites, then
    // the tests no registry lists; then the depth of the type it consumes.
    let depth_of = |id: &str| types.get(id).map_or(0, |t| t.depth);
    let at = |id: &TestId| -> (u8, usize) {
        let c = &tests[id];
        match c.kind.as_str() {
            view::MORPHISM => (0, depth_of(&c.from)),
            view::SUITE => (1, depth_of(&c.consumes)),
            _ => (2, 0),
        }
    };
    let mut out = Vec::new();
    for dir in s.corpora().iter().cloned() {
        let mut cp = view::Corpus {
            name: dir.clone(),
            r#type: type_of
                .get(dir.as_str())
                .copied()
                .unwrap_or_default()
                .to_owned(),
            description: text(s.formats.get(&dir).map_or(b"", |d| d.as_bytes())),
            variant_pairs: pairs.get(&dir).cloned().unwrap_or_default(),
            ..view::Corpus::default()
        };
        for (id, tr) in s.perturbations.get(&dir).into_iter().flatten() {
            cp.perturbations.push(view::Perturbation {
                name: id.name().to_owned(),
                lang: id.lang().to_owned(),
                description: text(tr.description.as_bytes()),
                gives: tr.gives.clone(),
                keeps: tr.keeps.clone(),
                probe: tr.probe,
                owner: owners.get(&(dir.as_str(), id)).cloned().unwrap_or_default(),
            });
        }
        let mut names = s.tests_over(&dir);
        for k in s.hypercases.keys().chain(s.gaps.keys()) {
            if k.c.corpus == dir {
                names.insert(k.test.clone());
            }
        }
        let mut ids: Vec<TestId> = names.into_iter().collect();
        // Go: slices.SortedFunc, by place, then depth, then name and
        // language, which are unique.
        ids.sort_by(|a, b| at(a).cmp(&at(b)).then_with(|| a.cmp(b)));
        cp.tests = ids.iter().map(TestId::to_string).collect();
        for k in s.inputs.keys().filter(|k| k.corpus == dir) {
            cp.rows.push(view_row(s, k, &ids, text));
        }
        out.push(cp);
    }
    out
}

/// A problem for each hypercase that a gap marks and that ran nothing, which the
/// run refuses ([`Verdict::misplaced`](super::load::Verdict)): one the
/// probe skipped, or where the input stopped. They come by where the gap
/// is, then by the hypercase's address, since a `variant/*` gap marks the hypercases
/// of several variants. The report and the view each list them with the
/// snapshot's problems. Go: misplacedGaps.
pub(super) fn misplaced_gaps(s: &Snapshot) -> Vec<Problem> {
    let mut out = Vec::new();
    for (ck, r#where) in &s.gap_at {
        if !s.judge(ck).misplaced {
            continue;
        }
        let c = &s.hypercases[ck];
        // A hypercase that ran nothing says stopped or skipped, and each has a
        // detail: the morphism, or the probe's reason.
        let detail = String::from_utf8_lossy(
            c.outcome
                .as_ref()
                .and_then(|o| o.detail())
                .unwrap_or_default(),
        )
        .into_owned();
        let why = if c.state() == SKIPPED {
            format!("the test's probe skipped it: {detail}")
        } else {
            format!("the input stopped at {detail}")
        };
        out.push(Problem {
            at: s.rev.name.clone(),
            r#where: r#where.clone(),
            msg: format!(
                "the line marks {} under {}, and {why}, so the test ran nothing on it. A gap marks a hypercase whose test fails, so the run refuses this one.",
                ck.c, ck.test
            ),
            hypercase: ck.id().to_string(),
            ..Problem::default()
        });
    }
    // Go: slices.SortFunc, by where, then hypercase. No two problems are of one
    // hypercase, so no two tie.
    out.sort_by(|a, b| {
        a.r#where
            .cmp(&b.r#where)
            .then_with(|| a.hypercase.cmp(&b.hypercase))
    });
    out
}

/// An input's row of its corpus's matrix, with a hypercase for each of the
/// tests that exists or that a gap marks. Go: viewRow.
fn view_row(
    s: &Snapshot,
    k: &InputKey,
    tests: &[TestId],
    text: &dyn Fn(&[u8]) -> view::Text,
) -> view::Row {
    let ca = &s.inputs[k];
    let no_sections = BTreeMap::new();
    let sections = s
        .sections
        .get(&super::load::ArchiveKey {
            corpus: k.corpus.clone(),
            archive: k.archive.clone(),
        })
        .unwrap_or(&no_sections);
    let kind = match k.input.kind() {
        None => view::BASE,
        Some(InputKind::Variant) => view::HAND_VARIANT,
        Some(InputKind::Perturbation) => view::PERTURBATION_VARIANT,
    };
    let mut row = view::Row {
        input: k.to_string(),
        id: k.id(),
        archive: ca.path.clone(),
        prefix: k.input.prefix(),
        kind: kind.to_owned(),
        name: k.input.name().to_owned(),
        description: text(&ca.description),
        ..view::Row::default()
    };
    for st in &ca.flaws {
        row.flaws.push(view::Stated {
            name: st.name.clone(),
            how: st.how.to_owned(),
        });
    }
    if !ca.gap.is_empty() {
        (row.gap, row.gap_closed, row.gap_unrecorded) =
            (text(&ca.gap), ca.gap_closed, ca.gap_unrecorded);
    }
    for test in tests {
        let ck = HypercaseKey {
            c: k.clone(),
            test: test.clone(),
        };
        let c = s.hypercases.get(&ck);
        let gap = s.gaps.get(&ck);
        if c.is_none() && gap.is_none() {
            continue;
        }
        let mut hc = view::Hypercase {
            test: test.to_string(),
            test_id: test.clone(),
            ..view::Hypercase::default()
        };
        if let Some(c) = c {
            hc.present = true;
            hc.outcome = utf8::to_string(&c.line);
            hc.state = c.state().to_owned();
            if let Some(o) = &c.outcome {
                hc.detail = utf8::to_string(o.detail().unwrap_or_default());
                hc.codes = o
                    .codes()
                    .into_iter()
                    .flatten()
                    .map(|code| utf8::to_string(code.as_bytes()))
                    .collect();
                hc.reads = o
                    .reads()
                    .into_iter()
                    .flatten()
                    .map(|name| name.as_str().to_owned())
                    .collect();
            }
            hc.files = c.files.keys().cloned().collect();
            // A hypercase the run doesn't run has no inputs file, so one
            // committed beside it is a file the run fails, as each of its
            // others is.
            if c.inputs.is_some() && !s.runs(&ck, c) {
                hc.files.push(revmap::NAME.to_owned());
                hc.files.sort();
            }
            hc.product = c.product.keys().cloned().collect();
            if let Some((maps, written)) = c
                .inputs
                .as_ref()
                .and_then(|i| i.maps.as_ref().zip(i.written.as_ref()))
            {
                let mut inputs = Vec::new();
                for (p, f) in maps {
                    let w = &written[p];
                    let mut mp = view::Map {
                        path: utf8::to_string(&w.path),
                        all: f.all,
                        ranges: Vec::new(),
                    };
                    for (r, wr) in f.ranges.iter().zip(&w.ranges) {
                        mp.ranges.push(view::Range {
                            section: utf8::to_string(&r.section),
                            start: r.start,
                            end: r.end,
                            bad: bad_range(r, &utf8::to_string(&wr.section), sections),
                        });
                    }
                    inputs.push(mp);
                }
                hc.inputs = Some(inputs);
            }
        }
        if let Some(gap) = gap {
            hc.gap = text(gap);
            hc.shared = s.shared.contains(&ck);
        }
        let v = s.judge(&ck);
        hc.fails = v.fails;
        hc.closed = v.closed;
        hc.known_gap = v.known_gap;
        hc.misplaced = v.misplaced;
        row.hypercases.push(hc);
    }
    row
}

/// The archives the loader read, by path, each with its sections in their
/// order. Go: viewArchives.
fn view_archives(s: &Snapshot) -> Vec<view::Archive> {
    let mut out = Vec::new();
    for (k, a) in &s.archives {
        let base = InputKey::base(&k.corpus, &k.archive);
        let dropped = s.dropped.get(k);
        let mut va = view::Archive {
            path: s.inputs[&base].path.clone(),
            corpus: k.corpus.clone(),
            name: k.archive.clone(),
            sections: Vec::new(),
        };
        for Section { name, data } in &a.sections {
            let mut vs = view::Section {
                name: name.clone(),
                dropped: dropped.is_some_and(|d| d.contains(name)),
                ..view::Section::default()
            };
            match std::str::from_utf8(data) {
                Ok(text) => vs.data = text.to_owned(),
                Err(_) => (vs.data, vs.base64) = (base64::encode(data), true),
            }
            va.sections.push(vs);
        }
        out.push(va);
    }
    // Go: slices.SortFunc, by path, which is unique to an archive.
    out.sort_by(|a, b| a.path.cmp(&b.path));
    out
}

/// The output file that has a test's error. Go: errorFile.
const ERROR_FILE: &str = "error.txt";

/// Every outcome a test's hypercases could reach, and every one they do reach,
/// each with how many of `hypercases`, the test's hypercases that exist, reach it;
/// each hypercase reaches exactly one. `codes` records that the project of the
/// registry that declares the test supplies Codes.
///
/// What a test can reach is what its registry says: passed, failed and
/// panicked, by any hypercase; with each set of codes some hypercase's error has,
/// where it declares error.txt, since no registry lists the codes; stopped
/// at each morphism on its paths; and, for a suite, skipped where its
/// registry records a probe. A state a hypercase reaches that the registry says
/// none can is unpredicted. A test that no registry declares predicts
/// nothing, and each state a hypercase of it reaches is reached. Go: endStates.
fn end_states(c: &view::Test, hypercases: &[view::Hypercase], codes: bool) -> Vec<view::EndState> {
    // The morphism a stopped hypercase stopped at, which its outcome names, as
    // the model names a test: in the hypercase's language.
    let stopped_at = |hc: &view::Hypercase| TestId::new(&hc.detail, hc.test_id.lang()).to_string();
    let mut t = Tally {
        hypercases,
        taken: vec![false; hypercases.len()],
        out: Vec::new(),
    };
    let declared = !c.kind.is_empty();
    let declares_error = c
        .outputs
        .iter()
        .any(|o| jenny::fs::r#match(&o.pattern, ERROR_FILE).unwrap_or(false));
    // The codes of a hypercase's error, joined by spaces, or "" for none.
    let set_of = |hc: &view::Hypercase| hc.codes.join(" ");
    if declared {
        for state in [PASSED, FAILED] {
            // The sets of codes the state's hypercases reach, sorted.
            let sets: BTreeSet<String> = hypercases
                .iter()
                .filter(|hc| hc.state == state)
                .map(set_of)
                .filter(|set| !set.is_empty())
                .collect();
            t.add(
                view::EndState {
                    state: state.to_owned(),
                    basis: view::POSSIBLE.to_owned(),
                    ..view::EndState::default()
                },
                &|hc| hc.state == state && set_of(hc).is_empty(),
            );
            if !declares_error {
                continue;
            }
            for set in &sets {
                let basis = if codes {
                    view::REACHED
                } else {
                    view::UNPREDICTED
                };
                t.add(
                    view::EndState {
                        state: state.to_owned(),
                        codes: set.split(' ').map(str::to_owned).collect(),
                        basis: basis.to_owned(),
                        ..view::EndState::default()
                    },
                    &|hc| hc.state == state && set_of(hc) == *set,
                );
            }
        }
        let mut morphisms: Vec<&str> = Vec::new();
        for p in c.paths.iter().flatten() {
            for l in p.morphisms.iter().rev() {
                if !morphisms.contains(&l.as_str()) {
                    morphisms.push(l);
                }
            }
        }
        for l in morphisms {
            t.add(
                view::EndState {
                    state: STOPPED.to_owned(),
                    morphism: l.to_owned(),
                    basis: view::POSSIBLE.to_owned(),
                    ..view::EndState::default()
                },
                &|hc| hc.state == STOPPED && stopped_at(hc) == l,
            );
        }
        if c.kind == view::SUITE && c.probe == Some(true) {
            t.add(
                view::EndState {
                    state: SKIPPED.to_owned(),
                    basis: view::POSSIBLE.to_owned(),
                    ..view::EndState::default()
                },
                &|hc| hc.state == SKIPPED,
            );
        }
        t.add(
            view::EndState {
                state: PANICKED.to_owned(),
                basis: view::POSSIBLE.to_owned(),
                ..view::EndState::default()
            },
            &|hc| hc.state == PANICKED,
        );
    }
    // What hypercases reach that the declaration doesn't predict, or every
    // state, for a test with no declaration: each state, set of codes and
    // morphism, sorted, each once. Go: left.
    let rest: BTreeSet<(String, String, String)> = hypercases
        .iter()
        .zip(&t.taken)
        .filter(|(_, taken)| !**taken)
        .map(|(hc, _)| {
            let morphism = if hc.state == STOPPED {
                stopped_at(hc)
            } else {
                String::new()
            };
            (hc.state.clone(), set_of(hc), morphism)
        })
        .collect();
    for (state, set, morphism) in rest {
        let mut es = view::EndState {
            state: state.clone(),
            morphism: morphism.clone(),
            basis: view::REACHED.to_owned(),
            ..view::EndState::default()
        };
        if !set.is_empty() {
            es.codes = set.split(' ').map(str::to_owned).collect();
        }
        if declared {
            es.basis = view::UNPREDICTED.to_owned();
        }
        t.add(es, &|hc| {
            hc.state == state
                && set_of(hc) == set
                && (state != STOPPED || stopped_at(hc) == morphism)
        });
    }
    // Each state's place, as archive::STATES orders them; a state that isn't
    // one comes first, as Go's index of -1 does.
    let place = |state: &str| STATES.iter().position(|s| *s == state).map_or(0, |i| i + 1);
    t.out.sort_by_key(|es| place(&es.state));
    t.out
}

/// What [`end_states`] counts as it goes: the end states so far, and the
/// hypercases one of them has taken. Go: the locals endStates' add shares.
struct Tally<'c> {
    hypercases: &'c [view::Hypercase],
    taken: Vec<bool>,
    out: Vec<view::EndState>,
}

impl Tally<'_> {
    /// Adds an end state, which takes each hypercase not yet taken that it
    /// matches, and counts them. Go: endStates' add.
    fn add(&mut self, mut es: view::EndState, matches: &dyn Fn(&view::Hypercase) -> bool) {
        for (i, hc) in self.hypercases.iter().enumerate() {
            if !self.taken[i] && matches(hc) {
                self.taken[i] = true;
                es.hypercases += 1;
            }
        }
        self.out.push(es);
    }
}
