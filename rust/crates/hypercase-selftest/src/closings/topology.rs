// Ported from github.com/sdboyer/hypercase/closings_topology_test.go (38d7609).
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

//! The topology grids: the closings' self-test's grids made from every
//! shape a chain of morphisms takes, where each hand-picked grid takes one
//! ([`crate::fixtures::topology`]), and what the self-tests of the
//! topologies' paths run over them.
//!
//! A topology's grid crosses each way the hand-picked grids make a
//! morphism fail, for each morphism on the chain, with each edit of what
//! the archive commits that they make. A morphism fails by erring on the
//! input, which states the flaw it errs on or doesn't, by its jenny's
//! fault, for a file morphism, or by its panic. The archive commits a file
//! morphism's product with a file changed, a file short or a file extra,
//! or with a morphism's tree saying it fails, in each way, for each
//! morphism that reads the product, a morphism's outcome beside an
//! error.txt, or list's files stale or with a stray. Every scenario is a
//! hand-written variant of one archive, which each run reads at once.
//! [`perturbation_grid`] gives one chain the perturbation t, whose variant
//! is one to an archive, so its scenarios each run on an archive of its
//! own.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use hypercase::archive::InputId;
use hypercase::toolchain::LANG;

use super::{
    ClosingGrid, EditFn, GridEdit, GridPkg, GridScenario, cross, drop, edit, insert, none,
    packed_prefix, rust_test, seq, set,
};
use crate::fixtures::topology::{
    Branching, Topology, UsedRefusal, sort_refusals, topologies, topology_tree,
};
use crate::sandbox::{Run, Sandbox, show};

/// The topology grids, one for each topology, and [`perturbation_grid`]. Go:
/// topologyGrids.
pub fn topology_grids() -> Vec<ClosingGrid> {
    let mut gs: Vec<ClosingGrid> = topologies().iter().map(grid).collect();
    gs.push(perturbation_grid());
    gs
}

/// The base of a topology's archive at the corpus type at position
/// `from`: the data, data/A1 and data/B1, below the out/ tree of each
/// file morphism past it.
fn base_text(kinds: &str, from: usize) -> String {
    let at = topology_tree(kinds, from, kinds.len() + 1);
    format!(
        "A chain of morphisms, each following its tree.\n-- in/{at}A1 --\n1\n-- in/{at}B1 --\n2\n"
    )
}

/// The grid of the topology NB, a stage, l1, then a file morphism, l2, then
/// list, which a owns, with the perturbation t. Its scenarios run on archives
/// of their own, each of which the first update writes, with t's variant.
/// One that adds l1's error to the base's t/add/ tree makes l1 err on what
/// t makes, which the update stages the variant on, and not the inputs the
/// archive holds for it: in the update, the input stops at l1, before the
/// variant's hypercases past it and every file morphism on their paths. Each is
/// crossed with an edit of what the archive commits for the variant. Go:
/// perturbationGrid.
pub fn perturbation_grid() -> ClosingGrid {
    let tp = Topology {
        perturbation: true,
        ..Topology::new("NB", "aaa")
    };
    let archive = "testdata/top0/base.txtar".to_owned();
    let base = base_text(&tp.kinds, 0);
    let prep_archive = archive.clone();
    let v = InputId::perturbation("t", LANG.rust).prefix();
    let fails = vec![
        edit("no morphism fails", none()),
        edit(
            "t makes l1 err",
            insert("in/t/add/l1/error", "l1 errs on the input\n", "out/"),
        ),
    ];
    let commits = vec![
        edit("the archive commits what the first update wrote", none()),
        edit(
            "l1's error committed",
            set(&format!("{v}out/l1/rust/error.txt"), "stale\n"),
        ),
        edit(
            "l2's product with a file changed",
            set(
                &format!(
                    "{v}via/l2/rust/{}A1",
                    topology_tree(&tp.kinds, 2, tp.kinds.len() + 1)
                ),
                "9\n",
            ),
        ),
        edit(
            "list's files stale",
            set(&format!("{v}out/list/rust/files.txt"), "0 files\n"),
        ),
    ];
    ClosingGrid {
        name: tp.name(),
        archive,
        pkgs: vec![GridPkg::new("", &tp.registration(b'a'))],
        prep: Some(Arc::new(move |s: &mut Sandbox| {
            s.write(&prep_archive, base.as_bytes(), "the topology's base")
        })),
        scenarios: cross(&[fails, commits]),
        ..ClosingGrid::default()
    }
}

/// An edit of a variant, by the prefix its sections start with.
pub type PrefixedEdit = Arc<dyn Fn(&str) -> EditFn + Send + Sync>;

/// One side of a topology's scenario: an edit of the variant whose sections
/// start with a prefix, which says what it does. `at` is the position of
/// the morphism it makes fail, for a way a morphism fails, and of the
/// file morphism whose committed product it edits, for an edit of what the
/// archive commits, and 0 for an edit that does neither. Go: topologyEdit.
#[derive(Clone)]
pub struct TopologyEdit {
    pub name: String,
    pub does: String,
    pub at: usize,
    pub f: PrefixedEdit,
}

/// One of a topology's scenarios: a way one morphism fails, under the
/// variant's in/, crossed with an edit of what the archive commits for the
/// variant. Go: topologyScenario.
#[derive(Clone)]
pub struct TopologyScenario {
    pub name: String,
    pub fail: TopologyEdit,
    pub commit: TopologyEdit,
}

fn tedit(name: &str, does: &str, at: usize, f: PrefixedEdit) -> TopologyEdit {
    TopologyEdit {
        name: name.to_owned(),
        does: does.to_owned(),
        at,
        f,
    }
}

/// Sets the section `name`, under the prefix.
fn set_at(name: String, data: String) -> PrefixedEdit {
    Arc::new(move |prefix| set(&format!("{prefix}{name}"), &data))
}

/// The topology's scenarios: each way the hand-picked grids make a
/// morphism on the chain fail, and none, crossed with each edit of what
/// the archive commits that they make, and none. Go: scenarios.
pub fn scenarios(tp: &Topology) -> Vec<TopologyScenario> {
    let n = tp.kinds.len();
    let kind = |k: usize| tp.kinds.as_bytes()[k - 1];
    let none_at: PrefixedEdit = Arc::new(|_| none());
    let mut fails = vec![tedit("none", "no morphism fails", 0, none_at.clone())];
    let mut commits = vec![tedit(
        "none",
        "the archive commits what the first update wrote",
        0,
        none_at,
    )];
    let data = |k: usize| format!("via/l{k}/rust/{}", topology_tree(&tp.kinds, k, n + 1));
    for k in 1..=n {
        let l = format!("l{k}");
        let tree = format!("in/{}", topology_tree(&tp.kinds, 0, k));
        let stated: PrefixedEdit = {
            let (tree, l) = (tree.clone(), l.clone());
            Arc::new(move |prefix| {
                seq(vec![
                    set(&format!("{prefix}flaws"), &format!("p{k}\n")),
                    set(
                        &format!("{prefix}{tree}error"),
                        &format!("{l} errs on the input\n"),
                    ),
                ])
            })
        };
        fails.push(tedit(
            &format!("{l}-errs-stated"),
            &format!("{l} errs on the input, which states p{k}"),
            k,
            stated,
        ));
        fails.push(tedit(
            &format!("{l}-errs"),
            &format!("{l} errs on the input, which states no flaw"),
            k,
            set_at(format!("{tree}error"), format!("{l} errs on the input\n")),
        ));
        if kind(k) == b'B' {
            let dk = data(k);
            let short: PrefixedEdit = {
                let dk = dk.clone();
                Arc::new(move |prefix| drop(&format!("{prefix}{dk}A1")))
            };
            fails.push(tedit(
                &format!("{l}-faults"),
                &format!("{l}'s jenny fails"),
                k,
                set_at(format!("{tree}fail"), format!("{l}'s jenny fails\n")),
            ));
            commits.push(tedit(
                &format!("{l}-product-changed"),
                &format!("the archive commits {l}'s product with a file changed"),
                k,
                set_at(format!("{dk}A1"), "9\n".to_owned()),
            ));
            commits.push(tedit(
                &format!("{l}-product-short"),
                &format!("the archive commits {l}'s product short of a file"),
                k,
                short,
            ));
            commits.push(tedit(
                &format!("{l}-product-extra"),
                &format!("the archive commits {l}'s product with a file it doesn't make"),
                k,
                set_at(format!("{dk}Z9"), "9\n".to_owned()),
            ));
            // A morphism that reads the product, up to the next file
            // morphism, fails on what it commits, in each way, where it
            // doesn't on what lk makes.
            for j in k + 1..=n {
                let lj = format!("l{j}");
                let at = format!("via/l{k}/rust/{}", topology_tree(&tp.kinds, k, j));
                let was = format!("the archive commits {l}'s product with {lj}'s tree saying ");
                commits.push(tedit(
                    &format!("{l}-product-makes-{lj}-err"),
                    &format!("{was}it errs on the input"),
                    k,
                    set_at(format!("{at}error"), format!("{lj} errs on the input\n")),
                ));
                if kind(j) == b'B' {
                    commits.push(tedit(
                        &format!("{l}-product-makes-{lj}-fault"),
                        &format!("{was}its jenny fails"),
                        k,
                        set_at(format!("{at}fail"), format!("{lj}'s jenny fails\n")),
                    ));
                }
                commits.push(tedit(
                    &format!("{l}-product-makes-{lj}-panic"),
                    &format!("{was}it panics"),
                    k,
                    set_at(format!("{at}panic"), format!("{lj} panics\n")),
                ));
                if kind(j) == b'B' {
                    break;
                }
            }
        }
        fails.push(tedit(
            &format!("{l}-panics"),
            &format!("{l} panics"),
            k,
            set_at(format!("{tree}panic"), format!("{l} panics\n")),
        ));
        commits.push(tedit(
            &format!("{l}-error-committed"),
            &format!("the archive commits an error.txt of {l}'s that its run doesn't write"),
            0,
            set_at(
                InputId::BASE.out(&rust_test(&l), "error.txt").to_string(),
                "stale\n".to_owned(),
            ),
        ));
    }
    commits.push(tedit(
        "list-files-stale",
        "the archive commits list's files stale",
        0,
        set_at("out/list/rust/files.txt".to_owned(), "0 files\n".to_owned()),
    ));
    commits.push(tedit(
        "list-stray",
        "the archive commits a file of list's that it doesn't make",
        0,
        set_at("out/list/rust/stray.txt".to_owned(), "a stray\n".to_owned()),
    ));
    let mut out = Vec::new();
    for f in &fails {
        for c in &commits {
            out.push(TopologyScenario {
                name: format!("f-{}-c-{}", f.name, c.name),
                fail: f.clone(),
                commit: c.clone(),
            });
        }
    }
    out
}

/// The topology's grid. Each scenario is a hand-written variant of the
/// base, which the first update writes as it writes the base, and which
/// the scenario then edits. Go: grid.
pub fn grid(tp: &Topology) -> ClosingGrid {
    let n = tp.kinds.len();
    let archive = "testdata/top0/base.txtar".to_owned();
    let two = tp.owners.contains('b');
    let mut g = ClosingGrid {
        name: tp.name(),
        archive: archive.clone(),
        packed: true,
        pkgs: vec![GridPkg::new("", &tp.registration(b'a'))],
        ..ClosingGrid::default()
    };
    if two {
        g.pkgs.push(GridPkg::new("b", &tp.registration(b'b')));
    }
    // Each test's hypercase, in the package that owns it, past the last file
    // morphism on its path that the package doesn't own.
    let test_name = |i: usize| {
        if i == n {
            "list".to_owned()
        } else {
            format!("l{}", i + 1)
        }
    };
    let (kinds, owners) = (tp.kinds.as_bytes(), tp.owners.as_bytes());
    for i in 0..owners.len() {
        for j in (0..i).rev() {
            if kinds[j] == b'B' && owners[j] != owners[i] {
                let pkg = if owners[i] == b'a' { "." } else { "b" };
                g.unowned
                    .insert(format!("{pkg} {}", test_name(i)), test_name(j));
                break;
            }
        }
    }
    let mut b = base_text(&tp.kinds, 0);
    for sc in scenarios(tp) {
        let (f, c) = (&sc.fail, &sc.commit);
        let prefix = format!("{}/", packed_prefix(&sc.name));
        // A variant changes a file of the base: each adds its name, in a
        // tree no morphism reads, which no file morphism's product holds.
        b.push_str(&format!(
            "-- {prefix}about --\n{}{}, and {}.\n-- {prefix}in/scenario/name --\n{}\n",
            f.does[..1].to_uppercase(),
            &f.does[1..],
            c.does,
            sc.name
        ));
        g.scenarios.push(GridScenario {
            name: sc.name.clone(),
            edits: vec![
                GridEdit {
                    name: f.name.clone(),
                    f: (f.f)(&prefix),
                },
                GridEdit {
                    name: c.name.clone(),
                    f: (c.f)(&prefix),
                },
            ],
        });
    }
    g.prep = Some(Arc::new(move |s: &mut Sandbox| {
        s.write(
            &archive,
            b.as_bytes(),
            "the topology's base, and a variant for each scenario",
        );
        if two {
            s.write_package_tests("b", "./b is a package with tests");
        }
    }));
    g
}

/// Words the order in which the morphisms a closing tells apart stand on
/// the path of a hypercase, and the hypercase, c, on a chain of `kinds`: the hypercase is
/// the test at position `c`, list's past the chain. The morphism at
/// position `f` fails, F, for f other than 0, and R is the last file
/// morphism at or before it, where it is on the hypercase's path; E is the file
/// morphism at position `e`, whose committed product the scenario edits,
/// for e other than 0; L is the last file morphism on the hypercase's path, and
/// U the last there that `unowned` says the hypercase's package doesn't own. A
/// morphism past the hypercase is none of its: neither the hypercase's run nor what
/// the archive commits for it reads what that morphism makes. Labels at
/// one position are joined by =, in their order, and positions by <, along
/// the chain. Go: pathOrder.
pub fn path_order(
    kinds: &str,
    c: usize,
    f: usize,
    e: usize,
    unowned: impl Fn(usize) -> bool,
) -> String {
    let kb = kinds.as_bytes();
    let mut at: BTreeMap<usize, Vec<&str>> = BTreeMap::new();
    at.insert(c, vec!["c"]);
    let last_file = |mut j: usize| {
        while j >= 1 && kb[j - 1] != b'B' {
            j -= 1;
        }
        j
    };
    if f > 0 && f <= c {
        at.entry(f).or_default().push("F");
        let r = last_file(f);
        if f < c && r > 0 {
            at.entry(r).or_default().push("R");
        }
    }
    if e > 0 && e <= c {
        at.entry(e).or_default().push("E");
    }
    let l = last_file(c - 1);
    if l > 0 {
        at.entry(l).or_default().push("L");
    }
    let mut j = last_file(c - 1);
    while j > 0 {
        if unowned(j) {
            at.entry(j).or_default().push("U");
            break;
        }
        j = last_file(j - 1);
    }
    let groups: Vec<String> = at
        .into_values()
        .map(|mut ls| {
            ls.sort();
            ls.join("=")
        })
        .collect();
    groups.join("<")
}

/// The shortest chain that gives an order, as [`chain_orders`] finds it:
/// its kinds, the hypercase's position, the failing morphism's, the edited
/// product's, and the last unowned file morphism's, 0 for none. Go:
/// orderChain.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OrderChain {
    pub kinds: String,
    pub c: usize,
    pub f: usize,
    pub e: usize,
    pub last: usize,
}

/// Each order [`path_order`] words on some chain of up to `longest`
/// morphisms, of each kind, for each hypercase, failing morphism or none,
/// edited product or none, and last file morphism on the hypercase's path that
/// its package doesn't own or none, with the shortest such chain. Go:
/// chainOrders.
pub fn chain_orders(longest: usize) -> BTreeMap<String, OrderChain> {
    let mut out = BTreeMap::new();
    for n in 1..=longest {
        for mask in 0..(1usize << n) {
            let mut kinds = String::new();
            let mut file_at = vec![0];
            for j in 0..n {
                if mask >> j & 1 == 1 {
                    kinds.push('B');
                    file_at.push(j + 1);
                } else {
                    kinds.push('N');
                }
            }
            for c in 1..=n + 1 {
                for f in 0..=n {
                    for &e in &file_at {
                        for &u in &file_at {
                            if u >= c {
                                continue;
                            }
                            let o = path_order(&kinds, c, f, e, |j| j == u);
                            out.entry(o).or_insert_with(|| OrderChain {
                                kinds: kinds.clone(),
                                c,
                                f,
                                e,
                                last: u,
                            });
                        }
                    }
                }
            }
        }
    }
    out
}

/// The orders, as [`path_order`] words them, that only a chain of more than
/// [`MAX_CHAIN`](crate::fixtures::topology::MAX_CHAIN) morphisms gives.
/// Go: ordersPastMaxChain.
pub const ORDERS_PAST_MAX_CHAIN: [&str; 8] = [
    "E<R<F<U<L<c",
    "E<U<R<F<L<c",
    "R<F<E<U<L<c",
    "R<F<U<E<L<c",
    "R<F<U<L<E=c",
    "U<E<R<F<L<c",
    "U<R<F<E<L<c",
    "U<R<F<L<E=c",
];

/// The first line of a failure of the root-package check over a morphism a
/// package uses: the morphism's name, before `/{lang}`, its language, the
/// user, the user's path and its corpus, the owner, and the corpus the
/// owner doesn't run the morphism over, or the owner's path. Go:
/// usedFailure, whose `\S` and `\w` are ASCII classes, spelled out here,
/// where the regex crate's are Unicode's.
const USED_FAILURE: &str = r"the morphism ([^\t\n\f\r ]+)/{lang} is used by ([^\t\n\f\r ]+) on the path (testdata/([0-9A-Za-z_]+)/(?: → [^\t\n\f\r ]+)*), and ([^\t\n\f\r ]+), which owns it, (?:doesn't run it over testdata/([0-9A-Za-z_]+)/|runs it on the path (testdata/[0-9A-Za-z_]+/(?: → [^\t\n\f\r ]+)*)), so ";

/// Reads the root-package check's failures over morphisms packages use in
/// a run's messages, `out`, each as a [`UsedRefusal`], sorted, and says
/// what is wrong: a failure that names its morphism or its corpus twice
/// otherwise, or a failure it can't read that speaks of a used morphism.
/// Go: usedFailures.
pub fn used_failures(out: &str) -> (Vec<UsedRefusal>, Vec<String>) {
    let re = regex::Regex::new(&USED_FAILURE.replacen("{lang}", &regex::escape(LANG.rust), 1))
        .expect("usedFailure compiles");
    let mut errors = Vec::new();
    let mut got = Vec::new();
    let ms: Vec<Vec<&str>> = re
        .captures_iter(out)
        .map(|c| c.iter().map(|m| m.map_or("", |m| m.as_str())).collect())
        .collect();
    for m in &ms {
        let r = UsedRefusal {
            user: m[2].to_owned(),
            owner: m[5].to_owned(),
            corpus: m[4].to_owned(),
            morphism: m[1].to_owned(),
            mine: m[3].to_owned(),
            theirs: m[7].to_owned(),
        };
        if !m[6].is_empty() && m[6] != r.corpus {
            errors.push(format!(
                "a failure names the corpora testdata/{}/ and testdata/{}/: {:?}",
                r.corpus, m[6], m[0]
            ));
        }
        for p in [&r.mine, &r.theirs] {
            if !p.is_empty()
                && (!p.starts_with(&format!("testdata/{}/", r.corpus))
                    || !p.ends_with(&format!(" → {}", r.morphism)))
            {
                errors.push(format!(
                    "a failure over {} from testdata/{}/ gives the path {p}: {:?}",
                    r.morphism, r.corpus, m[0]
                ));
            }
        }
        got.push(r);
    }
    let n = out.matches(" is used by ").count();
    if n != ms.len() {
        errors.push(format!(
            "of the {n} failures over used morphisms, {} can be read:\n{out}",
            ms.len()
        ));
    }
    sort_refusals(&mut got);
    (got, errors)
}

/// The run's messages, joined: what [`used_failures`] reads, as Go's reads
/// the run's output.
pub fn messages(r: &Run) -> String {
    r.records.messages.all().join("\n")
}

/// The first message of a run that a node gives other than the failed
/// hypercases, which `hypercases` names by their paths, and the node that gives it.
/// It passes over the log of what ran, and, where `root` is set, the
/// root-package check's failures on used morphisms. Go: failureOutside,
/// which reads go test -v's output by the test each line follows; here each
/// message of the record stream names its node.
pub fn failure_outside(
    r: &Run,
    hypercases: &BTreeSet<String>,
    root: bool,
) -> Option<(String, String)> {
    for rec in &r.stream {
        let hypercase::records::Record::Message { path, text } = rec else {
            continue;
        };
        let test = path.join("/");
        let first = text.split('\n').next().unwrap_or("");
        if hypercases.contains(&test)
            || first == "what ran, in order:"
            || root && first.contains(" is used by ")
        {
            continue;
        }
        return Some((test, first.to_owned()));
    }
    None
}

/// Runs the update of each package of `g` in `s`, and panics where one
/// fails. Go: updateAll.
pub fn update_all(s: &Sandbox, g: &ClosingGrid) {
    for (i, r) in g.run_all(s, true, None).iter().enumerate() {
        if !r.ok() {
            panic!(
                "the update of {:?} failed:\n{}",
                g.pkgs[i].pkg,
                s.sandboxed(&show(r))
            );
        }
    }
}

/// What the self-test of the topologies' paths runs: a topology, or a
/// branching. Go: pathTopology.
pub trait PathTopology: Send + Sync {
    fn name(&self) -> String;
    /// A sandbox of the child `child`, for the test named `test`, holding
    /// the topology's packages and a base archive at each corpus type a
    /// package starts from, after the first update, and the grid of its
    /// packages.
    fn sandbox(&self, child: &str, test: &str) -> (Sandbox, ClosingGrid);
    fn refusals(&self) -> Vec<UsedRefusal>;
    /// What is wrong with the paths each package's registry, in `s`,
    /// records.
    fn check_paths(&self, s: &Sandbox) -> Vec<String>;
}

impl PathTopology for Topology {
    fn name(&self) -> String {
        Topology::name(self)
    }

    fn sandbox(&self, child: &str, test: &str) -> (Sandbox, ClosingGrid) {
        let mut s = Sandbox::new(child, test, "");
        let mut g = ClosingGrid::default();
        for p in self.pkgs() {
            let mut dir = String::new();
            if p != b'a' {
                dir = (p as char).to_string();
                s.write_package_tests(
                    &dir,
                    &format!(
                        "{} is a package with tests",
                        crate::fixtures::topology::pkg_dir(p)
                    ),
                );
            }
            g.pkgs.push(GridPkg::new(&dir, &self.registration(p)));
        }
        for c in self.start_corpora() {
            s.write(
                &format!("testdata/top{c}/base.txtar"),
                base_text(&self.kinds, c).as_bytes(),
                "the topology's base, where a package starts",
            );
        }
        update_all(&s, &g);
        (s, g)
    }

    fn refusals(&self) -> Vec<UsedRefusal> {
        Topology::refusals(self)
    }

    fn check_paths(&self, s: &Sandbox) -> Vec<String> {
        Topology::check_paths(self, &|p| s.read(p))
    }
}

impl PathTopology for Branching {
    fn name(&self) -> String {
        Branching::name(self)
    }

    /// A sandbox holding the branching's packages, a base archive at Top0,
    /// whose data sits below each file morphism's out/ tree, and one at
    /// the product of each branch a late package registers, after the first
    /// update, and the grid of its packages. Go: branching's sandbox.
    fn sandbox(&self, child: &str, test: &str) -> (Sandbox, ClosingGrid) {
        let mut s = Sandbox::new(child, test, "");
        s.write_package_tests("b", "./b is a package with tests");
        let g = ClosingGrid {
            pkgs: vec![
                GridPkg::new("", &self.registration(b'a')),
                GridPkg::new("b", &self.registration(b'b')),
            ],
            ..ClosingGrid::default()
        };
        s.write(
            "testdata/top0/base.txtar",
            b"Two branches of morphisms, each following its tree.\n-- in/l1/out/data/A1 --\n1\n-- in/l2/out/data/B1 --\n2\n",
            "the branching's base at Top0",
        );
        for b in 1..=2 {
            for p in *b"ab" {
                let (owned, used) = self.tests(p);
                if self.late[(p - b'a') as usize]
                    && owned.iter().chain(&used).any(|i| i % 2 + 1 == b)
                {
                    s.write(
                        &format!("testdata/top{b}/base.txtar"),
                        format!("A branch's data.\n-- in/data/A{b} --\n{b}\n").as_bytes(),
                        "the branching's base where a package starts late",
                    );
                    break;
                }
            }
        }
        update_all(&s, &g);
        (s, g)
    }

    fn refusals(&self) -> Vec<UsedRefusal> {
        Branching::refusals(self)
    }

    fn check_paths(&self, s: &Sandbox) -> Vec<String> {
        Branching::check_paths(self, &|p| s.read(p))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// used_failures reads a failure as Go's regexp reads it, whose `\S`
    /// takes a no-break space and a vertical tab, and whose `\w` takes no
    /// letter past ASCII. The refusals are what Go's FindAllStringSubmatch
    /// gives of each text.
    #[test]
    fn used_failures_reads_as_gos() {
        let nbsp = "the morphism pa\u{a0}rse/rust is used by ./b on the path testdata/export/ → import → pa\u{a0}rse, and ., which owns it, doesn't run it over testdata/export/, so x";
        assert_eq!(
            used_failures(nbsp),
            (
                vec![UsedRefusal {
                    user: "./b".to_owned(),
                    owner: ".".to_owned(),
                    corpus: "export".to_owned(),
                    morphism: "pa\u{a0}rse".to_owned(),
                    mine: "testdata/export/ → import → pa\u{a0}rse".to_owned(),
                    theirs: String::new(),
                }],
                Vec::new()
            )
        );
        let vt = "the morphism p\u{b}q/rust is used by ./b on the path testdata/grid/ → p\u{b}q, and ., which owns it, runs it on the path testdata/grid/ → l1 → p\u{b}q, so x";
        assert_eq!(
            used_failures(vt),
            (
                vec![UsedRefusal {
                    user: "./b".to_owned(),
                    owner: ".".to_owned(),
                    corpus: "grid".to_owned(),
                    morphism: "p\u{b}q".to_owned(),
                    mine: "testdata/grid/ → p\u{b}q".to_owned(),
                    theirs: "testdata/grid/ → l1 → p\u{b}q".to_owned(),
                }],
                Vec::new()
            )
        );
        let accented = "the morphism parse/rust is used by ./b on the path testdata/exporté/ → parse, and ., which owns it, doesn't run it over testdata/exporté/, so x";
        assert_eq!(
            used_failures(accented),
            (
                Vec::new(),
                vec![format!(
                    "of the 1 failures over used morphisms, 0 can be read:\n{accented}"
                )]
            )
        );
    }
}
