// Ported from github.com/sdboyer/hypercase/internal/report/view.go (14b8f25f).
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

use std::collections::{BTreeMap, BTreeSet};

use super::links::{Linker, Text};
use super::load::{
    CaseKey, Found, InputKey, RefusedEntry, Revision, Snapshot, SubFs, UnreadSet, load,
    read_registries, unlisted_base, unread_base,
};
use super::report::{Located, corpus_root, locate};
use super::{Problem, Rev, bad_range};
use crate::archive::{
    FAILED, InputId, InputKind, OUTCOME_FILE, PANICKED, PASSED, SKIPPED, STATES, STOPPED, Section,
    TestId,
};
use crate::internal::gitfs::{Repo, Tree, WorkTree, work_tree};
use crate::internal::registry::{self, Converter, RAW_INPUT, Suite};
use crate::internal::{base64, crosscheck, revmap, utf8, view};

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
    /// The tree, as [`corpus_root`], [`locate`] and [`read_registries`]
    /// read it.
    fn sub_fs(&self) -> &dyn SubFs {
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
/// of the cases as the report ranks them, of the corpus checks' findings as
/// the report gives them, and of what the report ranks no case on. It reads
/// every registry of the corpus root before it reads anything else, and
/// refuses one of a format it doesn't read at the revision shown. At the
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
    let (rev, tree) = if opts.rev.is_empty() {
        let top = repo.top()?;
        let rev = Rev {
            name: WORKING_TREE.to_owned(),
            commit: String::new(),
        };
        (rev, RevTree::Work(work_tree(&top)))
    } else {
        commit_of(&opts.rev)?
    };
    revs.push(rev.clone());
    trees.push(tree);
    let fss: Vec<&dyn SubFs> = trees.iter().map(RevTree::sub_fs).collect();
    let root = corpus_root(VIEW_COMMAND, &opts.root, repo.prefix(), &revs, &fss)?;
    let mut head = revs.len() - 1;
    let mut regs: Vec<Vec<Found>> = revs.iter().map(|_| Vec::new()).collect();
    let mut locs: Vec<Located> = revs.iter().map(|_| Located::default()).collect();
    let mut unread: Option<UnreadSet> = None;
    for i in 0..revs.len() {
        locs[i] = locate(fss[i], &revs[i], &root)?;
        if !locs[i].ok {
            continue;
        }
        match read_registries(VIEW_COMMAND, &revs[i], fss[i], &locs[i]) {
            Ok(found) => regs[i] = found,
            Err(err) if i < head && err.find::<UnreadSet>().is_some() => {
                unread = err.find::<UnreadSet>().cloned();
            }
            Err(err) => return Err(err),
        }
    }
    const ADVICE: &str = "Name the corpus root with --root, relative to the current directory, or run the view from the directory of a package that registers it";
    let shown = String::from_utf8_lossy(&root);
    if regs[head].is_empty() {
        if head > 0 && (!regs[0].is_empty() || unread.is_some()) {
            return Err(jenny::Error::new(format!(
                "no registry records the corpus root {shown} at {}, though some do at {}, and the view shows the corpus at {}.\n{ADVICE}",
                rev.name, revs[0].name, rev.name
            )));
        }
        return Err(jenny::Error::new(format!(
            "no registry records the corpus root {shown} at {}.\n{ADVICE}",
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
    for i in 0..revs.len() {
        match load(
            VIEW_COMMAND,
            head > 0,
            &revs[i],
            trees[i].revision(),
            &locs[i],
            &regs[i],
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
        regs.drain(..head);
        locs.drain(..head);
        head = 0;
        snaps = vec![load(
            VIEW_COMMAND,
            false,
            &revs[0],
            trees[0].revision(),
            &locs[0],
            &regs[0],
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
    let mut m = new_model(hs, &regs[head], &links);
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
        let bm = new_model(&snaps[0], &regs[0], &base_links);
        let mut ch = super::viewchanges::view_changes(&snaps[0], &snaps[head], &bm, &mut m, &links);
        ch.base.subject = subjects[0].clone();
        m.changes = Some(ch);
    }
    m.navigate();
    m.add_todo();
    Ok(m)
}

/// The model of a snapshot, loaded from `regs`. Every list in it is
/// sorted, so the model depends only on the snapshot. Go: newModel.
pub(super) fn new_model(s: &Snapshot, regs: &[Found], links: &Linker) -> view::Model {
    let mut regs: Vec<&Found> = regs.iter().collect();
    regs.sort_by(|a, b| a.path.cmp(&b.path));
    let text = |b: &[u8]| view_text(links.text(b));
    let mut m = view::Model {
        rev: view::Rev {
            name: s.rev.name.clone(),
            commit: s.rev.commit.clone(),
            ..view::Rev::default()
        },
        root: utf8::to_string(&s.root),
        format: regs.iter().map(|f| f.reg.format).fold(0, i64::max),
        ..view::Model::default()
    };
    for p in &s.problems {
        m.problems.push(view::Problem {
            r#where: p.r#where.clone(),
            msg: p.msg.clone(),
            ..view::Problem::default()
        });
    }
    m.packages = view_packages(s, &regs, &text);
    m.cross_checks = view_cross_checks(s, &regs, &text);
    m.flaws = view_flaws(s, &regs, &text);
    let (tests, codes, raw) = view_tests(s, &regs, &text);
    let types = view_types(s, &regs, &tests, &raw, &text);
    m.types = types.values().cloned().collect();
    // Go: slices.SortedFunc, by depth, then ID, which is unique.
    m.types
        .sort_by(|a, b| a.depth.cmp(&b.depth).then_with(|| a.id.cmp(&b.id)));
    m.corpora = view_corpora(s, &regs, &tests, &types, &text);
    for p in misplaced_gaps(s) {
        m.problems.push(view::Problem {
            r#where: p.r#where,
            msg: p.msg,
            case: p.case,
        });
    }
    m.archives = view_archives(s);
    // Each test's end states, from its cases in every corpus.
    let mut cases: BTreeMap<&str, Vec<view::Case>> = BTreeMap::new();
    for c in &m.corpora {
        for r in &c.rows {
            for kase in &r.cases {
                if kase.present {
                    cases.entry(&kase.test).or_default().push(kase.clone());
                }
            }
        }
    }
    let mut out = Vec::new();
    for (id, c) in &tests {
        let mut c = c.clone();
        c.end_states = end_states(
            &c,
            cases.get(c.name.as_str()).map_or(&[], Vec::as_slice),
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

/// The packages whose registries record the corpus root, by directory,
/// each with its corpus checks: those its registry lists, and, before
/// registries listed them, those whose findings files the loader read by
/// name, whether it could parse them or not. Go: viewPackages.
fn view_packages(
    s: &Snapshot,
    regs: &[&Found],
    text: &dyn Fn(&[u8]) -> view::Text,
) -> Vec<view::Package> {
    let mut out = Vec::new();
    for f in regs {
        let pkg = f.pkg.clone();
        let mut p = view::Package {
            dir: pkg.clone(),
            registry: f.path.clone(),
            format: f.reg.format,
            root_package: f.reg.root_package,
            codes: f.reg.codes,
            positions: f.reg.positions,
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
    // Go: slices.SortFunc, by directory; a package has one registry, so no
    // two tie.
    out.sort_by(|a, b| a.dir.cmp(&b.dir));
    out
}

/// Each cross-check the registries list, by package, then by name, with
/// the groups of tests it pairs among the tests that have cases, and the
/// standing of each input that some test of a group has a case of. A
/// case's files are those it commits under `out/<test>/<lang>/`, its
/// outcome and its inputs file among them, as the run compares them. Go:
/// viewCrossChecks.
fn view_cross_checks(
    s: &Snapshot,
    regs: &[&Found],
    text: &dyn Fn(&[u8]) -> view::Text,
) -> Vec<view::CrossCheck> {
    let mut out = Vec::new();
    // input → test → the case's files
    let mut by_input: BTreeMap<&InputKey, BTreeMap<&TestId, BTreeMap<String, Vec<u8>>>> =
        BTreeMap::new();
    for (k, kase) in &s.cases {
        let mut files = kase.files.clone();
        files.insert(OUTCOME_FILE.to_owned(), kase.line.clone());
        if let Some(inputs) = &kase.inputs {
            files.insert(revmap::NAME.to_owned(), inputs.data.clone());
        }
        by_input.entry(&k.c).or_default().insert(&k.test, files);
    }
    for f in regs {
        let lang = f.reg.lang.as_str();
        let tests: Vec<String> = s
            .cases
            .keys()
            .filter(|k| k.test.lang() == lang)
            .map(|k| k.test.name().to_owned())
            .collect::<BTreeSet<_>>()
            .into_iter()
            .collect();
        // A cross-check compares the cases of the tests in the language of
        // its registry, as the run of that language compares them: what
        // crosscheck::compare reads of each input's cases, by name.
        let views: BTreeMap<&InputKey, BTreeMap<&str, &BTreeMap<String, Vec<u8>>>> = by_input
            .iter()
            .map(|(k, cases)| {
                let in_lang = cases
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
        for c in f.reg.checks.iter().flatten() {
            let Some(cc) = &c.cross_check else {
                continue;
            };
            let mut cl = view::CrossCheck {
                name: c.name.clone(),
                description: text(c.description.as_bytes()),
                package: f.pkg.clone(),
                tests: cc.tests.clone(),
                files: cc.files.clone(),
                groups: Vec::new(),
            };
            for g in crosscheck::pairs(&cc.tests, &tests) {
                let mut grp = view::CrossCheckGroup {
                    tests: written(&g),
                    inputs: Vec::new(),
                };
                for (input, cases) in &views {
                    if !g.iter().any(|t| cases.contains_key(t.as_str())) {
                        continue;
                    }
                    let (standing, mut detail) = crosscheck::compare(&g, cases, &cl.files);
                    if standing == crosscheck::Standing::Unpaired {
                        detail = written(&detail);
                    }
                    grp.inputs.push(view::CrossCheckInput {
                        input: input.to_string(),
                        standing: standing.as_str().to_owned(),
                        detail,
                    });
                }
                cl.groups.push(grp);
            }
            out.push(cl);
        }
    }
    // Go: slices.SortFunc, by package, then name.
    out.sort_by(|a, b| a.package.cmp(&b.package).then_with(|| a.name.cmp(&b.name)));
    out
}

/// Each flaw the registries list, by name, with its description as the
/// report gives it, and the packages that register it. Go: viewFlaws.
fn view_flaws(
    s: &Snapshot,
    regs: &[&Found],
    text: &dyn Fn(&[u8]) -> view::Text,
) -> Vec<view::Flaw> {
    let mut pkgs: BTreeMap<&str, Vec<String>> = BTreeMap::new();
    for f in regs {
        for p in &f.reg.flaws {
            let ps = pkgs.entry(&p.name).or_default();
            let pkg = f.pkg.clone();
            if !ps.contains(&pkg) {
                ps.push(pkg);
            }
        }
    }
    let mut out = Vec::new();
    for (name, description) in &s.flaws {
        let mut ps = pkgs.get(name.as_str()).cloned().unwrap_or_default();
        ps.sort();
        out.push(view::Flaw {
            name: name.clone(),
            description: text(description.as_bytes()),
            packages: ps,
        });
    }
    out
}

/// One registry's entry for a test: a suite, or a converter its package
/// owns or uses. Go: testDecl.
struct TestDecl<'a> {
    f: &'a Found,
    suite: Option<&'a Suite>,
    converter: Option<&'a Converter>,
}

impl TestDecl<'_> {
    /// The entry is a suite, or a converter its package owns: one that
    /// claims the test.
    fn claims(&self) -> bool {
        self.suite.is_some() || self.converter.is_some_and(|l| l.owned)
    }
}

/// The ID of the type node of a corpus's raw input view. Go: rawID.
fn raw_id(corpus: &str) -> String {
    format!("raw:{corpus}")
}

/// Every test the registries list, a converter that packages only use among
/// them, and every test a case or a gap names that none lists, by name and
/// language, with whether the project of the registry that declares each
/// supplies Codes, and each suite that consumes the raw input view of its
/// one corpus, with that corpus. A test that more than one registry claims
/// is in conflict, and shows none of its declarations. Go: viewTests, whose
/// viewTypes tells a raw input view by its ID, `raw:<corpus>`; a Rust type
/// path can start `raw::`, so the view is carried apart from the ID.
fn view_tests(
    s: &Snapshot,
    regs: &[&Found],
    text: &dyn Fn(&[u8]) -> view::Text,
) -> (
    BTreeMap<TestId, view::Test>,
    BTreeMap<TestId, bool>,
    BTreeMap<TestId, String>,
) {
    let mut decls: BTreeMap<TestId, Vec<TestDecl>> = BTreeMap::new();
    for f in regs {
        for su in &f.reg.suites {
            let id = TestId::new(&su.name, &f.reg.lang);
            decls.entry(id).or_default().push(TestDecl {
                f,
                suite: Some(su),
                converter: None,
            });
        }
        for l in &f.reg.converters {
            let id = TestId::new(&l.name, &f.reg.lang);
            decls.entry(id).or_default().push(TestDecl {
                f,
                suite: None,
                converter: Some(l),
            });
        }
    }
    // The corpora whose cases or gaps name a test.
    let mut named: BTreeMap<&TestId, BTreeSet<&str>> = BTreeMap::new();
    for k in s.cases.keys().chain(s.gaps.keys()) {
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
    // A path's converters are in the language of its test.
    let paths = |ps: &[registry::Path], lang: &str| -> Vec<view::Path> {
        ps.iter()
            .map(|p| view::Path {
                corpus: p.corpus.clone(),
                converters: p
                    .converters
                    .iter()
                    .map(|l| TestId::new(l, lang).to_string())
                    .collect(),
            })
            .collect()
    };

    let ids: BTreeSet<TestId> = decls.keys().chain(named.keys().copied()).cloned().collect();
    let mut tests = BTreeMap::new();
    let mut codes = BTreeMap::new();
    let mut raw = BTreeMap::new();
    for n in ids {
        let mut c = view::Test {
            name: n.to_string(),
            id: n.clone(),
            corpora: Some(Vec::new()),
            ..view::Test::default()
        };
        let ds = decls.get(&n).map_or(&[][..], Vec::as_slice);
        let sc = s.tests.get(&n);
        let mut owners = Vec::new();
        for d in ds {
            let Some(l) = d.converter else {
                continue;
            };
            if l.owned {
                owners.push(d.f.pkg.clone());
            } else if !c.users.contains(&d.f.pkg) {
                c.users.push(d.f.pkg.clone());
            }
        }
        c.users.sort();
        let d = match sc {
            Some(sc) if sc.conflict => {
                // The report shows none of a test's declarations that two
                // registries claim, and nor does the model: only the kind
                // of the first claim, a suite or a converter its registry
                // owns, and the corpora they claim it over.
                c.conflict = true;
                c.registries.extend(sc.registries.iter().cloned());
                c.registries.sort();
                c.corpora = sorted_or_none(sc.corpora.iter().cloned());
                if let Some(d) = ds
                    .iter()
                    .find(|x| x.f.path == sc.registries[0] && x.claims())
                {
                    c.kind = if d.suite.is_some() {
                        view::SUITE
                    } else {
                        view::CONVERTER
                    }
                    .to_owned();
                }
                tests.insert(n, c);
                continue;
            }
            Some(sc) => ds
                .iter()
                .filter(|x| x.f.path == sc.registries[0] && x.claims())
                .last(),
            // A converter that packages only use: the first registry's
            // entry, with every one's corpora and paths.
            None => ds.first(),
        };
        let Some(d) = d else {
            c.corpora = sorted_or_none(named.get(&n).into_iter().flatten().map(|c| c.to_string()));
            tests.insert(n, c);
            continue;
        };
        codes.insert(n.clone(), d.f.reg.codes);
        if let Some(su) = d.suite {
            c.kind = view::SUITE.to_owned();
            c.owner = d.f.pkg.clone();
            c.registries = vec![d.f.path.clone()];
            c.description = text(su.description.as_bytes());
            c.go_type = su.consumes.clone();
            c.consumes = su.consumes.clone();
            if su.consumes == RAW_INPUT && su.corpora.len() == 1 {
                c.consumes = raw_id(&su.corpora[0]);
                raw.insert(n.clone(), su.corpora[0].clone());
            }
            c.corpora = Some(su.corpora.clone());
            c.paths = Some(paths(&su.paths, n.lang()));
            c.probe = su.probe;
            c.outputs = outputs(&su.outputs);
            if let Some(cl) = &su.classifier {
                c.classifier = Some(view::Classifier {
                    name: cl.name.clone(),
                    description: text(cl.description.as_bytes()),
                });
            }
            tests.insert(n, c);
            continue;
        }
        let l = d.converter.expect("an entry is a suite or a converter");
        c.kind = view::CONVERTER.to_owned();
        if owners.len() == 1 {
            c.owner = owners.remove(0);
            c.registries = vec![d.f.path.clone()];
        }
        c.description = text(l.description.as_bytes());
        c.from = l.input.clone();
        c.to = l.product.clone();
        c.go_type = format!("{} -> {}", l.input, l.product);
        c.file = l.file;
        c.corpora = Some(l.corpora.clone());
        c.paths = Some(paths(&l.paths, n.lang()));
        if sc.is_none() {
            // No registry owns the converter, and each that uses it lists
            // the corpora whose types reach its input in its package, each
            // with its path, so the test runs over all of them.
            let mut corpora = BTreeSet::new();
            let mut ps: Vec<view::Path> = Vec::new();
            for x in ds {
                let xl = x
                    .converter
                    .expect("a converter no registry owns has only converters");
                corpora.extend(xl.corpora.iter().cloned());
                for p in paths(&xl.paths, n.lang()) {
                    if !ps.contains(&p) {
                        ps.push(p);
                    }
                }
            }
            // Each may list none, and the page reads the test's corpora as a
            // list.
            c.corpora = Some(corpora.into_iter().collect());
            // Go: slices.SortFunc, by corpus, then converters; no two are
            // equal.
            ps.sort_by(|a, b| {
                a.corpus
                    .cmp(&b.corpus)
                    .then_with(|| a.converters.cmp(&b.converters))
            });
            c.paths = Some(ps);
        }
        c.outputs = outputs(&l.outputs);
        c.product_files = outputs(&l.product_files);
        if c.file {
            c.product_dir = InputId::BASE.via_dir(&n);
        }
        tests.insert(n, c);
    }
    (tests, codes, raw)
}

/// The strings sorted, or `None` for none. Go: slices.Sorted, which gives
/// nil for an empty sequence.
fn sorted_or_none(it: impl Iterator<Item = String>) -> Option<Vec<String>> {
    let mut v: Vec<String> = it.collect();
    v.sort();
    (!v.is_empty()).then_some(v)
}

/// The type graph's nodes, by ID: each corpus type, each raw input view a
/// suite consumes, which `raw` gives by suite with its corpus, and each
/// stage a converter goes between or a suite consumes, each with its depth
/// through the converters. Go: viewTypes.
fn view_types(
    s: &Snapshot,
    regs: &[&Found],
    tests: &BTreeMap<TestId, view::Test>,
    raw: &BTreeMap<TestId, String>,
    text: &dyn Fn(&[u8]) -> view::Text,
) -> BTreeMap<String, view::Type> {
    let mut types: BTreeMap<String, view::Type> = BTreeMap::new();
    fn add<'m>(
        types: &'m mut BTreeMap<String, view::Type>,
        id: &str,
        go_type: &str,
        corpus: &str,
        raw: bool,
    ) -> &'m mut view::Type {
        types.entry(id.to_owned()).or_insert_with(|| view::Type {
            id: id.to_owned(),
            go_type: go_type.to_owned(),
            corpus: corpus.to_owned(),
            raw,
            ..view::Type::default()
        })
    }
    for f in regs {
        for ty in &f.reg.types {
            let t = add(&mut types, &ty.go_type, &ty.go_type, &ty.dir, false);
            t.description = text(s.types.get(&ty.dir).map_or(b"", |d| d.as_bytes()));
            let pkg = f.pkg.clone();
            if !t.packages.contains(&pkg) {
                t.packages.push(pkg);
            }
        }
    }
    let mut into: BTreeMap<String, Vec<String>> = BTreeMap::new(); // a type → the types converters reach it from
    for c in tests.values() {
        if let Some(corpus) = raw.get(&c.id) {
            add(&mut types, &c.consumes, RAW_INPUT, corpus, true);
        } else if !c.consumes.is_empty() {
            add(&mut types, &c.consumes, &c.consumes, "", false);
        } else if !c.from.is_empty() {
            add(&mut types, &c.from, &c.from, "", false);
            add(&mut types, &c.to, &c.to, "", false);
            into.entry(c.to.clone()).or_default().push(c.from.clone());
        }
    }
    // A type's depth is the most converters any chain takes to reach it. A
    // chain that comes back to a type it passed through stops there, so on
    // a cycle of converters, which fails a run but can be committed, depths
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
        t.packages.sort();
    }
    types
}

/// Each corpus the registries declare, by directory, with its
/// perturbations and its matrix. Go: viewCorpora.
fn view_corpora(
    s: &Snapshot,
    regs: &[&Found],
    tests: &BTreeMap<TestId, view::Test>,
    types: &BTreeMap<String, view::Type>,
    text: &dyn Fn(&[u8]) -> view::Text,
) -> Vec<view::Corpus> {
    // corpus, perturbation's variant → the package that owns its
    // perturbation
    let mut owners: BTreeMap<(&str, InputId), String> = BTreeMap::new();
    for f in regs {
        for ty in &f.reg.types {
            for tr in &ty.perturbations {
                let k = (
                    ty.dir.as_str(),
                    InputId::perturbation(&tr.name, &f.reg.lang),
                );
                if tr.owned && !owners.contains_key(&k) {
                    owners.insert(k, f.pkg.clone());
                }
            }
        }
    }
    // type_of is each corpus's type node: its corpus type, not the raw input
    // view a suite over it alone consumes; where registries give a corpus
    // two types, the first by ID.
    let mut type_of: BTreeMap<&str, &str> = BTreeMap::new();
    for (id, t) in types {
        if !t.corpus.is_empty() && !t.raw && !type_of.contains_key(t.corpus.as_str()) {
            type_of.insert(&t.corpus, id);
        }
    }
    // at is where a test sits in a matrix: converters, then suites, then
    // the tests no registry lists; then the depth of the type it consumes.
    let depth_of = |id: &str| types.get(id).map_or(0, |t| t.depth);
    let at = |id: &TestId| -> (u8, usize) {
        let c = &tests[id];
        match c.kind.as_str() {
            view::CONVERTER => (0, depth_of(&c.from)),
            view::SUITE => (1, depth_of(&c.consumes)),
            _ => (2, 0),
        }
    };
    let mut out = Vec::new();
    for dir in s.corpora() {
        let mut cp = view::Corpus {
            name: dir.clone(),
            r#type: type_of
                .get(dir.as_str())
                .copied()
                .unwrap_or_default()
                .to_owned(),
            description: text(s.types.get(&dir).map_or(b"", |d| d.as_bytes())),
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
                owner: owners
                    .get(&(dir.as_str(), id.clone()))
                    .cloned()
                    .unwrap_or_default(),
            });
        }
        let mut names = s.tests_over(&dir);
        for k in s.cases.keys().chain(s.gaps.keys()) {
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

/// A problem for each case that a gap marks and that ran nothing, which the
/// run refuses ([`Verdict::misplaced`](super::load::Verdict)): one the
/// probe skipped, or where converting stopped. They come by where the gap
/// is, then by the case's address, since a `variant/*` gap marks the cases
/// of several variants. The report and the view each list them with the
/// snapshot's problems. Go: misplacedGaps.
pub(super) fn misplaced_gaps(s: &Snapshot) -> Vec<Problem> {
    let mut out = Vec::new();
    for (ck, r#where) in &s.gap_at {
        if !s.judge(ck).misplaced {
            continue;
        }
        let c = &s.cases[ck];
        // A case that ran nothing says stopped or skipped, and each has a
        // detail: the converter, or the probe's reason.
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
            format!("converting stopped at {detail}")
        };
        out.push(Problem {
            at: s.rev.name.clone(),
            r#where: r#where.clone(),
            msg: format!(
                "the line marks {} under {}, and {why}, so the case ran nothing. A gap marks a case whose test fails, so the run refuses this one.",
                ck.c, ck.test
            ),
            case: ck.id().to_string(),
            ..Problem::default()
        });
    }
    // Go: slices.SortFunc, by where, then case. No two problems are of one
    // case, so no two tie.
    out.sort_by(|a, b| a.r#where.cmp(&b.r#where).then_with(|| a.case.cmp(&b.case)));
    out
}

/// An input's row of its corpus's matrix, with a case for each of the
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
    for test in tests {
        let ck = CaseKey {
            c: k.clone(),
            test: test.clone(),
        };
        let c = s.cases.get(&ck);
        let gap = s.gaps.get(&ck);
        if c.is_none() && gap.is_none() {
            continue;
        }
        let mut kase = view::Case {
            test: test.to_string(),
            test_id: test.clone(),
            ..view::Case::default()
        };
        if let Some(c) = c {
            kase.present = true;
            kase.outcome = utf8::to_string(&c.line);
            kase.state = c.state().to_owned();
            if let Some(o) = &c.outcome {
                kase.detail = utf8::to_string(o.detail().unwrap_or_default());
                kase.codes = o
                    .codes()
                    .into_iter()
                    .flatten()
                    .map(|code| utf8::to_string(code.as_bytes()))
                    .collect();
                kase.reads = o
                    .reads()
                    .into_iter()
                    .flatten()
                    .map(|name| name.as_str().to_owned())
                    .collect();
            }
            kase.files = c.files.keys().cloned().collect();
            // A case the run doesn't run has no inputs file, so one
            // committed beside it is a file the run fails, as each of its
            // others is.
            if c.inputs.is_some() && !s.runs(&ck, c) {
                kase.files.push(revmap::NAME.to_owned());
                kase.files.sort();
            }
            kase.product = c.product.keys().cloned().collect();
            if let Some(maps) = c.inputs.as_ref().and_then(|i| i.maps.as_ref()) {
                let mut inputs = Vec::new();
                for f in maps.values() {
                    let mut mp = view::Map {
                        path: utf8::to_string(&f.path),
                        all: f.all,
                        ranges: Vec::new(),
                    };
                    for r in &f.ranges {
                        mp.ranges.push(view::Range {
                            section: utf8::to_string(&r.section),
                            start: r.start,
                            end: r.end,
                            bad: bad_range(r, sections),
                        });
                    }
                    inputs.push(mp);
                }
                kase.inputs = Some(inputs);
            }
        }
        if let Some(gap) = gap {
            kase.gap = text(gap);
            kase.shared = s.shared.contains(&ck);
        }
        let v = s.judge(&ck);
        kase.fails = v.fails;
        kase.closed = v.closed;
        kase.known_gap = v.known_gap;
        kase.misplaced = v.misplaced;
        row.cases.push(kase);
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

/// Every outcome a test's cases could reach, and every one they do reach,
/// each with how many of `cases`, the test's cases that exist, reach it;
/// each case reaches exactly one. `codes` records that the project of the
/// registry that declares the test supplies Codes.
///
/// What a test can reach is what its registry says: passed, failed and
/// panicked, by any case; with each set of codes some case's error has,
/// where it declares error.txt, since no registry lists the codes; stopped
/// at each converter on its paths; and, for a suite, skipped where its
/// registry records a probe. A state a case reaches that the registry says
/// none can is unpredicted. A test that no registry declares, or that two
/// claim, predicts nothing, and each state a case of it reaches is reached.
/// Go: endStates.
fn end_states(c: &view::Test, cases: &[view::Case], codes: bool) -> Vec<view::EndState> {
    // The converter a stopped case stopped at, which its outcome names, as
    // the model names a test: in the case's language.
    let stopped_at = |kase: &view::Case| TestId::new(&kase.detail, kase.test_id.lang()).to_string();
    let mut t = Tally {
        cases,
        taken: vec![false; cases.len()],
        out: Vec::new(),
    };
    let declared = !c.kind.is_empty() && !c.conflict;
    let declares_error = c
        .outputs
        .iter()
        .any(|o| jenny::fs::r#match(&o.pattern, ERROR_FILE).unwrap_or(false));
    // The codes of a case's error, joined by spaces, or "" for none.
    let set_of = |kase: &view::Case| kase.codes.join(" ");
    if declared {
        for state in [PASSED, FAILED] {
            // The sets of codes the state's cases reach, sorted.
            let sets: BTreeSet<String> = cases
                .iter()
                .filter(|kase| kase.state == state)
                .map(set_of)
                .filter(|set| !set.is_empty())
                .collect();
            t.add(
                view::EndState {
                    state: state.to_owned(),
                    basis: view::POSSIBLE.to_owned(),
                    ..view::EndState::default()
                },
                &|kase| kase.state == state && set_of(kase).is_empty(),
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
                    &|kase| kase.state == state && set_of(kase) == *set,
                );
            }
        }
        let mut converters: Vec<&str> = Vec::new();
        for p in c.paths.iter().flatten() {
            for l in p.converters.iter().rev() {
                if !converters.contains(&l.as_str()) {
                    converters.push(l);
                }
            }
        }
        for l in converters {
            t.add(
                view::EndState {
                    state: STOPPED.to_owned(),
                    converter: l.to_owned(),
                    basis: view::POSSIBLE.to_owned(),
                    ..view::EndState::default()
                },
                &|kase| kase.state == STOPPED && stopped_at(kase) == l,
            );
        }
        if c.kind == view::SUITE && c.probe == Some(true) {
            t.add(
                view::EndState {
                    state: SKIPPED.to_owned(),
                    basis: view::POSSIBLE.to_owned(),
                    ..view::EndState::default()
                },
                &|kase| kase.state == SKIPPED,
            );
        }
        t.add(
            view::EndState {
                state: PANICKED.to_owned(),
                basis: view::POSSIBLE.to_owned(),
                ..view::EndState::default()
            },
            &|kase| kase.state == PANICKED,
        );
    }
    // What cases reach that the declaration doesn't predict, or every
    // state, for a test with no declaration: each state, set of codes and
    // converter, sorted, each once. Go: left.
    let rest: BTreeSet<(String, String, String)> = cases
        .iter()
        .zip(&t.taken)
        .filter(|(_, taken)| !**taken)
        .map(|(kase, _)| {
            let converter = if kase.state == STOPPED {
                stopped_at(kase)
            } else {
                String::new()
            };
            (kase.state.clone(), set_of(kase), converter)
        })
        .collect();
    for (state, set, converter) in rest {
        let mut es = view::EndState {
            state: state.clone(),
            converter: converter.clone(),
            basis: view::REACHED.to_owned(),
            ..view::EndState::default()
        };
        if !set.is_empty() {
            es.codes = set.split(' ').map(str::to_owned).collect();
        }
        if declared {
            es.basis = view::UNPREDICTED.to_owned();
        }
        t.add(es, &|kase| {
            kase.state == state
                && set_of(kase) == set
                && (state != STOPPED || stopped_at(kase) == converter)
        });
    }
    // Each state's place, as archive::STATES orders them; a state that isn't
    // one comes first, as Go's index of -1 does.
    let place = |state: &str| STATES.iter().position(|s| *s == state).map_or(0, |i| i + 1);
    t.out.sort_by_key(|es| place(&es.state));
    t.out
}

/// What [`end_states`] counts as it goes: the end states so far, and the
/// cases one of them has taken. Go: the locals endStates' add shares.
struct Tally<'c> {
    cases: &'c [view::Case],
    taken: Vec<bool>,
    out: Vec<view::EndState>,
}

impl Tally<'_> {
    /// Adds an end state, which takes each case not yet taken that it
    /// matches, and counts them. Go: endStates' add.
    fn add(&mut self, mut es: view::EndState, matches: &dyn Fn(&view::Case) -> bool) {
        for (i, kase) in self.cases.iter().enumerate() {
            if !self.taken[i] && matches(kase) {
                self.taken[i] = true;
                es.cases += 1;
            }
        }
        self.out.push(es);
    }
}
