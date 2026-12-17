// Ported from github.com/sdboyer/hypercase/closings_topology_test.go (38d7609).
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

//! The topologies' declarations: every shape a chain of converters takes,
//! where each hand-picked grid of the closings' self-test takes one. A
//! topology is a chain of one to [`MAX_CHAIN`] converters from the corpus
//! type [`Top0`], of testdata/top0/, each a file converter (B) or a stage
//! (N), then the suite list over the type the chain ends in, and the
//! package that owns each of them: the workspace's root package, a, or ./b,
//! with a owning one at least, and every stage. A package uses the
//! converters on its tests' paths that it doesn't own.
//!
//! The converter at position k is lk, whose test passes where it errs just
//! on an input that states the flaw pk. It follows its input view's lk/
//! tree: a file converter as [`steer_import`] does, making its lk/out/ tree
//! its product, and a stage as [`steer_converter`] does, passing its input
//! view on. So the base's data, data/A1 and data/B1, sits below the out/
//! tree of each file converter in turn, and list lists the view the chain
//! ends in.
//!
//! A [`Branching`] is a topology of two branches from Top0, and
//! [`CYCLE_REGISTRATIONS`] the registrations of the self-test of a used
//! path's way that closes a cycle. What the self-tests run over these,
//! the scenarios, the grids and the root-package check's refusals, is
//! [`crate::closings`]'s and this module's functions of a topology.

use std::collections::BTreeSet;
use std::marker::PhantomData;
use std::rc::Rc;

use hypercase::archive::{self, Name, View};
use hypercase::decl::{CorpusType, CorpusView, Flaw, Inputs, Output, Perturbation, Type};
use hypercase::internal::registry;
use hypercase::{
    Converter, FileConverter, Item, Owned, Registration, Suite, Used, own, root_package, r#use,
};
use jenny::fs::Fs;
use jenny::quote::quote_bytes;
use jenny::{Files, r#for, new_file};

use super::chain::{imported_from, steer_import, whole_view};
use super::converters::{converter_outputs, steer_converter};
use super::{Registered, project};
use super::{judge_err, judge_result};

/// The longest chain a topology has. On a case's path, a closing tells
/// apart the converter that fails, F, the last file converter at or before
/// it, R, which the update reruns, the file converter whose committed
/// product the scenario edits, E, the last file converter, L, and the last
/// one the case's package doesn't own, U. Chains of up to four converters
/// stand them, and the case, in every order but the eight that
/// ORDERS_PAST_MAX_CHAIN lists, which take five converters, and the
/// self-test of the orders checks that the grids give each of the others.
/// Go: maxChain.
pub const MAX_CHAIN: usize = 4;

/// The names of the converters at each position, from 1: lk at k.
const CONVERTERS: [&str; MAX_CHAIN + 1] = ["", "l1", "l2", "l3", "l4"];

/// The corpus type Top0, of testdata/top0/. Go: Top0.
pub struct Top0(CorpusView);
/// The product of the file converter at position 1, a corpus type of
/// testdata/top1/, which holds no archive. Go: Top1B.
pub struct Top1B(CorpusView);
/// Go: Top2B.
pub struct Top2B(CorpusView);
/// Go: Top3B.
pub struct Top3B(CorpusView);
/// Go: Top4B.
pub struct Top4B(CorpusView);

macro_rules! corpus_types {
    ($($t:ident),*) => {$(
        impl CorpusType for $t {
            fn from_view(view: CorpusView) -> $t {
                $t(view)
            }

            fn view(&self) -> &View {
                self.0.view()
            }
        }

        impl TopologyValue for $t {
            fn topology_view(&self) -> &View {
                self.0.view()
            }
        }
    )*};
}

corpus_types!(Top0, Top1B, Top2B, Top3B, Top4B);

/// The product of the stage at position 1: its input view, passed on. Go:
/// Top1N, held by a pointer.
pub struct Top1N {
    view: View,
}
/// Go: Top2N.
pub struct Top2N {
    view: View,
}
/// Go: Top3N.
pub struct Top3N {
    view: View,
}
/// Go: Top4N.
pub struct Top4N {
    view: View,
}

macro_rules! stages {
    ($($t:ident),*) => {$(
        impl TopologyValue for $t {
            fn topology_view(&self) -> &View {
                &self.view
            }
        }

        impl From<View> for $t {
            fn from(view: View) -> $t {
                $t { view }
            }
        }
    )*};
}

stages!(Top1N, Top2N, Top3N, Top4N);

/// What [`std::any::type_name`] names the types the self-test of a used
/// path's way that closes a cycle names, where Go's messages name them
/// `hypercase_test.Top0`, `hypercase_test.Top1B`, `*hypercase_test.Top2N`
/// and `*hypercase_test.Top3N`. The rewrite table holds these, and a test
/// checks they are type_name's.
pub const TOP0_TYPE: &str = "hypercase_selftest::fixtures::topology::Top0";
pub const TOP1B_TYPE: &str = "hypercase_selftest::fixtures::topology::Top1B";
pub const TOP2N_TYPE: &str = "hypercase_selftest::fixtures::topology::Top2N";
pub const TOP3N_TYPE: &str = "hypercase_selftest::fixtures::topology::Top3N";

/// A value a topology's converter or list takes, which gives the input view
/// it comes from. Go: topologyValue.
pub trait TopologyValue: 'static {
    fn topology_view(&self) -> &View;
}

/// A chain's kinds, a letter for each converter, B or N, and its owners, a
/// letter for each converter and then list's, a or b. Where `perturbation`
/// is set, Top0 has the perturbation t, which a owns. `starts` gives, for a
/// and then b, the position of the first converter the package registers,
/// after the corpus type it starts from: 1, after Top0, or k+1, after the
/// product of the file converter at k, and 0 for 1. Where `shadow` is set,
/// b registers, in place of the stage at that position, which a owns, a
/// copy of it it owns, named for it with an x: l2x for l2. Where `third` is
/// set, a third package, ./c, starts at that position, as starts gives it,
/// and owns listc, a copy of list, using every converter from its start,
/// a's stage at the shadow's position among them. Go: topology.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Topology {
    pub kinds: String,
    pub owners: String,
    pub perturbation: bool,
    pub starts: [usize; 2],
    pub shadow: usize,
    pub third: usize,
}

impl Topology {
    /// A topology of the kinds and owners given, with nothing else set.
    pub fn new(kinds: &str, owners: &str) -> Topology {
        Topology {
            kinds: kinds.to_owned(),
            owners: owners.to_owned(),
            ..Topology::default()
        }
    }

    fn kind(&self, k: usize) -> u8 {
        self.kinds.as_bytes()[k - 1]
    }

    fn owner_at(&self, i: usize) -> u8 {
        self.owners.as_bytes()[i]
    }

    /// The position of the first converter the package `pkg`, a, b or c,
    /// registers. Go: start.
    pub fn start(&self, pkg: u8) -> usize {
        if pkg == b'c' {
            return self.third;
        }
        self.starts[(pkg - b'a') as usize].max(1)
    }

    /// The position of the last test the package `pkg` owns: for c,
    /// listc's, past the chain. Go: last.
    pub fn last(&self, pkg: u8) -> usize {
        if pkg == b'c' {
            return self.kinds.len() + 1;
        }
        self.owners.rfind(pkg as char).map_or(0, |i| i + 1)
    }

    /// The topology's name, which its registrations' names start with. Go:
    /// name.
    pub fn name(&self) -> String {
        let mut name = format!("topology-{}-{}", self.kinds, self.owners);
        if self.perturbation {
            name.push_str("-t");
        }
        if self.starts != [0, 0] {
            name.push_str(&format!("-s{}{}", self.start(b'a'), self.start(b'b')));
        }
        if self.shadow > 0 {
            name.push_str(&format!("-x{}", self.shadow));
        }
        if self.third > 0 {
            name.push_str(&format!("-c{}", self.third));
        }
        name
    }

    /// The name of the registration of the package `pkg`, a, b or c, which
    /// [`registration`] reads. Go: registration.
    pub fn registration(&self, pkg: u8) -> String {
        format!("{}-{}", self.name(), pkg as char)
    }

    /// The topology's packages: a, b where it owns a test, and c where
    /// third is set. Go: pkgs.
    pub fn pkgs(&self) -> Vec<u8> {
        let mut pkgs = vec![b'a'];
        if self.owners.contains('b') {
            pkgs.push(b'b');
        }
        if self.third > 0 {
            pkgs.push(b'c');
        }
        pkgs
    }

    /// The positions of the corpus types the packages start from, each
    /// once. Go: startCorpora.
    pub fn start_corpora(&self) -> Vec<usize> {
        let mut out = Vec::new();
        for p in self.pkgs() {
            let c = self.start(p) - 1;
            if !out.contains(&c) {
                out.push(c);
            }
        }
        out
    }

    /// The registration of the package `pkg`, a, b or c: the flaws of its
    /// chain, the corpus type it starts from and each file converter's
    /// product past it, the tests it owns, and the converters it uses,
    /// those on its tests' paths from its start that it doesn't own, but
    /// for b the stage its shadow replaces, whose copy it owns. c owns
    /// listc. Go: register.
    pub fn register(&self, pkg: u8) -> Registration {
        let start = self.start(pkg);
        let mut items: Vec<Item> = vec![project().into()];
        if start == 1 {
            let mut top0 = topology_top0();
            if self.perturbation {
                top0.perturbations = vec![topology_perturbation()];
            }
            items.push(top0.into());
        } else {
            items.push(topology_type(start - 1));
        }
        if pkg == b'a' {
            items.push(root_package().into());
        }
        for k in 1..=self.kinds.len() {
            items.push(topology_flaw(k).into());
            if k >= start && self.kind(k) == b'B' {
                items.push(topology_type(k));
            }
        }
        let last = self.last(pkg) as isize - 1;
        let n = self.kinds.len();
        let (mut owned, mut used): (Vec<Owned>, Vec<Used>) = (Vec::new(), Vec::new());
        for i in 0..self.owners.len() {
            if pkg == b'c' && i == n {
                owned.push(self.test(i, Some("listc")).owned());
            } else if self.owner_at(i) == pkg {
                owned.push(self.test(i, None).owned());
            } else if pkg == b'b' && i + 1 == self.shadow {
                owned.push(self.test(i, Some(&format!("l{}x", i + 1))).owned());
            } else if (i as isize) < last && i + 1 >= start {
                used.push(self.test(i, None).used());
            }
        }
        if self.perturbation && pkg == b'a' {
            owned.push(topology_perturbation().into());
        }
        items.push(own(owned).into());
        if !used.is_empty() {
            items.push(r#use(used).into());
        }
        let mut r = Registration::new();
        r.register(items);
        r
    }

    /// The topology's test at index `i`: the converter at position i+1, or
    /// list, past the chain, named `name` where it is given. Go: test,
    /// and renamed of what it gives.
    pub fn test(&self, i: usize, name: Option<&str>) -> Test {
        let n = self.kinds.len();
        if i == n {
            return topology_list(&self.kinds, name);
        }
        let k = i + 1;
        if k == 1 {
            return topology_converter::<Top0>(&self.kinds, k, name);
        }
        let b = self.kind(k - 1) == b'B';
        match (k, b) {
            (2, true) => topology_converter::<Top1B>(&self.kinds, k, name),
            (2, false) => topology_converter::<Top1N>(&self.kinds, k, name),
            (3, true) => topology_converter::<Top2B>(&self.kinds, k, name),
            (3, false) => topology_converter::<Top2N>(&self.kinds, k, name),
            (_, true) => topology_converter::<Top3B>(&self.kinds, k, name),
            (_, false) => topology_converter::<Top3N>(&self.kinds, k, name),
        }
    }

    /// The package that owns the converter at position `k` that the package
    /// `pkg` registers: b for its shadow. Go: owner.
    pub fn owner(&self, pkg: u8, k: usize) -> u8 {
        if k == self.shadow && pkg == b'b' {
            return b'b';
        }
        self.owner_at(k - 1)
    }

    /// The positions of the corpus types from which the package `pkg`
    /// reaches the test at position `j`: its start's, and each file
    /// converter's past it, before j. Go: corpora.
    pub fn corpora(&self, pkg: u8, j: usize) -> Vec<usize> {
        let start = self.start(pkg);
        let mut out = vec![start - 1];
        for k in start..j {
            if self.kind(k) == b'B' {
                out.push(k);
            }
        }
        out
    }

    /// The converters the package `pkg` reaches the test at position `j`
    /// through from the corpus type at position `c`, nearest the test
    /// first. Go: converters.
    pub fn converters(&self, pkg: u8, j: usize, c: usize) -> Vec<String> {
        let mut out = Vec::new();
        let mut m = j as isize - 1;
        while m > c as isize {
            let mu = m as usize;
            let mut name = format!("l{mu}");
            if self.owner(pkg, mu) == b'b' && mu == self.shadow {
                name.push('x');
            }
            out.push(name);
            m -= 1;
        }
        out
    }

    /// Whether each package starts at or before the first test it owns,
    /// listc for c, and each converter a package uses has an owner that
    /// starts at or before it. Go: usesOwned.
    pub fn uses_owned(&self) -> bool {
        for p in self.pkgs() {
            let mut first = self.owners.find(p as char).map_or(0, |i| i + 1);
            if p == b'c' {
                first = self.kinds.len() + 1;
            }
            if self.start(p) > first {
                return false;
            }
            for k in self.start(p)..self.last(p) {
                let o = self.owner_at(k - 1);
                if o != p && self.start(o) > k {
                    return false;
                }
            }
        }
        true
    }

    /// What the root-package check reads of the converters the package
    /// `pkg` uses: each one's name and owner, and its paths in pkg's
    /// registry and in its owner's, each as route shows it. Go:
    /// usedSignature.
    pub fn used_signature(&self, pkg: u8) -> String {
        let mut b = String::new();
        for k in self.start(pkg)..self.last(pkg) {
            let o = self.owner(pkg, k);
            if o == pkg {
                continue;
            }
            let converter = format!("l{k}");
            b.push_str(&format!("{converter}, owned by {}:", pkg_dir(o)));
            for c in self.corpora(pkg, k) {
                b.push_str(&format!(
                    " {};",
                    used_route(&format!("top{c}"), &self.converters(pkg, k, c), &converter)
                ));
            }
            b.push_str(" owned:");
            for c in self.corpora(o, k) {
                b.push_str(&format!(
                    " {};",
                    used_route(&format!("top{c}"), &self.converters(o, k, c), &converter)
                ));
            }
            b.push('\n');
        }
        b
    }

    /// The root-package check's failures over the topology, from its
    /// description alone: one for each package that uses a converter, and
    /// each corpus it reaches the converter from that the converter's owner
    /// doesn't reach it from alike, as where the user starts earlier, or
    /// reaches it by another path, as through b's shadow. Go: refusals.
    pub fn refusals(&self) -> Vec<UsedRefusal> {
        let mut out = Vec::new();
        for u in self.pkgs() {
            for k in self.start(u)..self.last(u) {
                let o = self.owner(u, k);
                if o == u {
                    continue;
                }
                let converter = format!("l{k}");
                for c in self.corpora(u, k) {
                    let corpus = format!("top{c}");
                    let mut r = UsedRefusal {
                        user: pkg_dir(u),
                        owner: pkg_dir(o),
                        corpus: corpus.clone(),
                        converter: converter.clone(),
                        mine: used_route(&corpus, &self.converters(u, k, c), &converter),
                        theirs: String::new(),
                    };
                    if !self.corpora(o, k).contains(&c) {
                    } else if self.converters(u, k, c) != self.converters(o, k, c) {
                        r.theirs = used_route(&corpus, &self.converters(o, k, c), &converter);
                    } else {
                        continue;
                    }
                    out.push(r);
                }
            }
        }
        out
    }

    /// Checks that the registry of each package of the topology, in the
    /// sandbox at `read`, records each test's paths as the chain gives
    /// them, and returns what is wrong. Go: checkPaths.
    pub fn check_paths(&self, read: &dyn Fn(&str) -> Vec<u8>) -> Vec<String> {
        let mut errs = Vec::new();
        let n = self.kinds.len();
        for p in self.pkgs() {
            let got = registry_tests(read, &pkg_dir(p));
            if got.is_empty() {
                errs.push(format!("{}'s registry records no test", pkg_dir(p)));
            }
            for j in 1..=n + 1 {
                let mut test = format!("l{j}");
                if j == n + 1 && p == b'c' {
                    test = "listc".to_owned();
                } else if j == n + 1 {
                    test = "list".to_owned();
                } else if j == self.shadow && self.owner(p, j) == b'b' {
                    test.push('x');
                }
                let want: Vec<registry::Path> = self
                    .corpora(p, j)
                    .into_iter()
                    .map(|c| registry::Path {
                        corpus: format!("top{c}"),
                        converters: self.converters(p, j, c),
                    })
                    .collect();
                if let Some(ps) = got.iter().find(|(name, _)| *name == test).map(|(_, ps)| ps)
                    && *ps != want
                {
                    errs.push(format!(
                        "{}'s registry records {test}'s paths as {ps:?}, and the chain gives {want:?}",
                        pkg_dir(p)
                    ));
                }
            }
        }
        errs
    }
}

/// Every chain of one to [`MAX_CHAIN`] converters, crossed with every
/// assignment of its file converters and list to a and b in which a owns
/// one at least, with a owning every stage. A stage's owner moves only the
/// stage's own case: a package runs the stages on its tests' paths in both
/// runs, owned or used, where it reads a file converter's committed product
/// in a normal run unless it owns the converter. And where b owns a stage,
/// swapping a and b gives a topology here in which a does, whose cases
/// stand to the file converters' owners as the stage's did. Go: topologies.
pub fn topologies() -> Vec<Topology> {
    let mut chains = vec![String::new()];
    let mut all = Vec::new();
    for _ in 0..MAX_CHAIN {
        let mut next = Vec::new();
        for c in &chains {
            next.push(format!("{c}B"));
            next.push(format!("{c}N"));
        }
        chains = next;
        all.extend(chains.iter().cloned());
    }
    let mut out = Vec::new();
    for kinds in all {
        for mask in 0..(1usize << (kinds.len() + 1)) {
            let owners: String = (0..=kinds.len())
                .map(|i| if mask >> i & 1 == 1 { 'b' } else { 'a' })
                .collect();
            if owners.contains('a') && !stages_owned_by_b(&kinds, &owners) {
                out.push(Topology::new(&kinds, &owners));
            }
        }
    }
    out
}

/// Whether `owners` gives b a stage of `kinds`. Go: stagesOwnedByB.
fn stages_owned_by_b(kinds: &str, owners: &str) -> bool {
    kinds
        .bytes()
        .zip(owners.bytes())
        .any(|(k, o)| k == b'N' && o == b'b')
}

/// The longest chain [`used_path_topologies`] gives. Go: maxUsedChain.
pub const MAX_USED_CHAIN: usize = 3;

/// The topologies, of chains of one to [`MAX_USED_CHAIN`] converters, in
/// which packages reach the converters they use in every way the
/// root-package check tells apart, and [`topologies`] doesn't give: a and b
/// each own a test, a package starts from Top0 or from the product of any
/// file converter before the first test it owns, owns or uses each
/// converter past its start up to its last test, and finds the owner of
/// each converter it uses starting at or before it; and b may register, in
/// place of a stage a owns that b would use, a copy of it it owns, its
/// shadow. So a package uses a converter from a corpus its owner doesn't
/// run it over where the user starts earlier, and by another path where one
/// of them reaches it through the shadow, and each beside topologies that
/// differ in a start or a shadow, which the check accepts. Go:
/// usedPathTopologies.
pub fn used_path_topologies() -> Vec<Topology> {
    let have: BTreeSet<Topology> = topologies().into_iter().collect();
    let mut out = Vec::new();
    for n in 1..=MAX_USED_CHAIN {
        for kmask in 0..(1usize << n) {
            let kinds: String = (0..n)
                .map(|i| if kmask >> i & 1 == 1 { 'N' } else { 'B' })
                .collect();
            let mut starts = vec![1];
            for k in 1..=n {
                if kinds.as_bytes()[k - 1] == b'B' {
                    starts.push(k + 1);
                }
            }
            for omask in 0..(1usize << (n + 1)) {
                let owners: String = (0..=n)
                    .map(|i| if omask >> i & 1 == 1 { 'b' } else { 'a' })
                    .collect();
                if !owners.contains('a') || !owners.contains('b') {
                    continue;
                }
                for &sa in &starts {
                    for &sb in &starts {
                        let mut tp = Topology {
                            starts: [sa, sb],
                            ..Topology::new(&kinds, &owners)
                        };
                        if !tp.uses_owned() {
                            continue;
                        }
                        let mut shadows = vec![0];
                        let last = owners.rfind('b').map_or(0, |i| i + 1);
                        let mut j = sb;
                        while j < last && j <= n {
                            if kinds.as_bytes()[j - 1] == b'N' && owners.as_bytes()[j - 1] == b'a' {
                                shadows.push(j);
                            }
                            j += 1;
                        }
                        for x in shadows {
                            tp.shadow = x;
                            if sa == 1 && sb == 1 && x == 0 {
                                tp.starts = [0, 0];
                                if have.contains(&tp) {
                                    continue;
                                }
                            }
                            out.push(tp.clone());
                        }
                    }
                }
            }
        }
    }
    out
}

/// The topologies of [`topologies`], of chains of up to [`MAX_USED_CHAIN`]
/// converters, and of [`used_path_topologies`], with ./c added, from each
/// start from which the converters it uses have owners that start at or
/// before them. Go: thirdPackageCandidates.
pub fn third_package_candidates() -> Vec<Topology> {
    let mut bases: Vec<Topology> = topologies()
        .into_iter()
        .filter(|tp| tp.kinds.len() <= MAX_USED_CHAIN)
        .collect();
    bases.extend(used_path_topologies());
    let mut out = Vec::new();
    for mut tp in bases {
        let mut starts = vec![1];
        for k in 1..=tp.kinds.len() {
            if tp.kind(k) == b'B' {
                starts.push(k + 1);
            }
        }
        for c in starts {
            tp.third = c;
            if tp.uses_owned() {
                out.push(tp.clone());
            }
        }
    }
    out
}

/// [`third_package_candidates`], one for each signature c's converters
/// give, as [`Topology::used_signature`] words it. The pruning rests on the
/// check of used paths reading no more of c's uses than the signature
/// holds: it compares each use with the converter's owner's entry alone. No
/// run checks the root-package check over the candidates it drops, and the
/// self-test of the signatures checks refusals, the oracle, alone. What a
/// and b do, the topologies without c vary. Go: thirdPackageTopologies.
pub fn third_package_topologies() -> Vec<Topology> {
    let mut out = Vec::new();
    let mut seen = BTreeSet::new();
    for tp in third_package_candidates() {
        if seen.insert(tp.used_signature(b'c')) {
            out.push(tp);
        }
    }
    out
}

/// One failure of the root-package check over a converter a package uses:
/// the user's directory, the owner's, the corpus, the converter, the user's
/// path from the corpus to the converter, and the owner's, or none where
/// the owner doesn't run the converter over the corpus, each path as route
/// shows it. Go: usedRefusal, whose order of fields its sort keeps.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct UsedRefusal {
    pub user: String,
    pub owner: String,
    pub corpus: String,
    pub converter: String,
    pub mine: String,
    pub theirs: String,
}

impl UsedRefusal {
    /// The refusal as Go's fmt.Sprint shows it, which its sort compares:
    /// its fields, space-separated, in braces.
    pub fn sprint(&self) -> String {
        format!(
            "{{{} {} {} {} {} {}}}",
            self.user, self.owner, self.corpus, self.converter, self.mine, self.theirs
        )
    }

    /// The refusal as Go's `%+v` shows it, in a list of refusals.
    pub fn plus_v(&self) -> String {
        format!(
            "{{user:{} owner:{} corpus:{} converter:{} mine:{} theirs:{}}}",
            self.user, self.owner, self.corpus, self.converter, self.mine, self.theirs
        )
    }
}

/// Sorts refusals as Go's sortRefusals does, by their fmt.Sprint.
pub fn sort_refusals(rs: &mut [UsedRefusal]) {
    rs.sort_by_key(UsedRefusal::sprint);
}

/// Refusals, one to a line. Go: refusalLines.
pub fn refusal_lines(rs: &[UsedRefusal]) -> String {
    rs.iter()
        .map(|r| format!("  {}", r.plus_v()))
        .collect::<Vec<_>>()
        .join("\n")
}

/// The path from the corpus to the converter through `converters`, nearest
/// the converter first, as route shows it. Go: usedRoute.
pub fn used_route(corpus: &str, converters: &[String], converter: &str) -> String {
    let mut s = format!("testdata/{corpus}/");
    for l in converters.iter().rev() {
        s.push_str(" → ");
        s.push_str(l);
    }
    format!("{s} → {converter}")
}

/// The directory of the package `pkg`, a, b or c, as the root-package
/// check names it. Go: pkgDir.
pub fn pkg_dir(pkg: u8) -> String {
    if pkg == b'a' {
        return ".".to_owned();
    }
    format!("./{}", pkg as char)
}

/// The tests, suites and converters, owned or used, that the registry of
/// the package in the directory `dir` records, by name, with their paths,
/// in the order the registry lists them: converters, then suites. `read`
/// reads a file of the sandbox. Go: registryTests.
pub fn registry_tests(
    read: &dyn Fn(&str) -> Vec<u8>,
    dir: &str,
) -> Vec<(String, Vec<registry::Path>)> {
    let p = jenny::fs::join(&[dir, "testdata/hypercase.json"]);
    let g = registry::parse(&read(&p)).unwrap_or_else(|e| panic!("{p}: {e}"));
    let mut got: Vec<(String, Vec<registry::Path>)> = Vec::new();
    let mut put =
        |name: &str, paths: &[registry::Path]| match got.iter_mut().find(|(n, _)| n == name) {
            Some(e) => e.1 = paths.to_vec(),
            None => got.push((name.to_owned(), paths.to_vec())),
        };
    for l in &g.converters {
        put(&l.name, &l.paths);
    }
    for c in &g.suites {
        put(&c.name, &c.paths);
    }
    got
}

/// A test of a topology or a branching, made for its registration: a
/// converter, which a package owns or uses, or a suite, which a package
/// owns and none uses.
pub struct Test {
    owned: Owned,
    used: Option<Used>,
}

impl Test {
    /// The test as its package owns it.
    pub fn owned(self) -> Owned {
        self.owned
    }

    /// The converter as a package that doesn't own it uses it.
    pub fn used(self) -> Used {
        self.used
            .unwrap_or_else(|| panic!("selftest: a package uses a suite"))
    }

    fn suite(owned: Owned) -> Test {
        Test { owned, used: None }
    }
}

/// The corpus type Top0, of testdata/top0/. Go: topologyTop0.
pub fn topology_top0() -> Type<Top0> {
    Type {
        dir: Name::new("top0"),
        description: "Trees of instructions, under in/<converter>/, that a chain of converters follows, and the data, under in/data/ or below a file converter's tree.".to_owned(),
        perturbations: Vec::new(),
    }
}

/// The perturbation t of Top0: it makes the base's input view with t/made
/// added, and the base's t/add/ tree laid over it, so that a scenario that
/// adds to that tree makes a converter fail on what t makes, and not on the
/// inputs the archive holds for its variant. Go: topologyPerturbation.
pub fn topology_perturbation() -> Perturbation<Top0> {
    Perturbation {
        name: Name::new("t"),
        description: "Adds t/made to the base, and lays the base's t/add/ tree over it.".to_owned(),
        gives: Vec::new(),
        keeps: Vec::new(),
        probe: None,
        jenny: r#for::<Top0>([]).new("t", |base: &Top0| -> Result<Files, jenny::Error> {
            let paths = archive::paths(base.view())?;
            let mut files = std::collections::BTreeMap::new();
            files.insert("t/made".to_owned(), b"made by t\n".to_vec());
            for p in paths {
                let data = base.view().read_file(&p)?;
                if let Some(rel) = p.strip_prefix("t/add/") {
                    files.insert(rel.to_owned(), data.clone());
                }
                files.insert(p, data);
            }
            Ok(Files(
                files
                    .into_iter()
                    .map(|(p, data)| new_file(p, data, &[]).into())
                    .collect(),
            ))
        }),
    }
}

/// The flaw pk, which the converter at position k errs on. Go:
/// topologyFlaw.
pub fn topology_flaw(k: usize) -> Flaw {
    Flaw {
        name: Name::parse(&format!("p{k}")).expect("a flaw's name"),
        description: format!("The input is one the converter l{k} errs on."),
    }
}

/// The corpus type of the products of the file converter at position k, of
/// testdata/topk/. Go: topologyType.
pub fn topology_type(k: usize) -> Item {
    let description = format!("The products of the file converter l{k}.");
    match k {
        1 => Type::<Top1B> {
            dir: Name::new("top1"),
            description,
            perturbations: Vec::new(),
        }
        .into(),
        2 => Type::<Top2B> {
            dir: Name::new("top2"),
            description,
            perturbations: Vec::new(),
        }
        .into(),
        3 => Type::<Top3B> {
            dir: Name::new("top3"),
            description,
            perturbations: Vec::new(),
        }
        .into(),
        _ => Type::<Top4B> {
            dir: Name::new("top4"),
            description,
            perturbations: Vec::new(),
        }
        .into(),
    }
}

/// The converter at position k of a chain, on `In`, the type the converter
/// before it makes, named `name` where it is given. Go: topologyConverter.
fn topology_converter<In: TopologyValue>(kinds: &str, k: usize, name: Option<&str>) -> Test {
    let b = kinds.as_bytes()[k - 1] == b'B';
    match (k, b) {
        (1, true) => converter_test(topology_file::<In, Top1B>(kinds, k), name),
        (1, false) => converter_test(topology_stage::<In, Top1N>(k), name),
        (2, true) => converter_test(topology_file::<In, Top2B>(kinds, k), name),
        (2, false) => converter_test(topology_stage::<In, Top2N>(k), name),
        (3, true) => converter_test(topology_file::<In, Top3B>(kinds, k), name),
        (3, false) => converter_test(topology_stage::<In, Top3N>(k), name),
        (_, true) => converter_test(topology_file::<In, Top4B>(kinds, k), name),
        (_, false) => converter_test(topology_stage::<In, Top4N>(k), name),
    }
}

/// A converter or a suite whose name can be set: Go's renamed sets the Name
/// field of a copy of the declaration, by reflection.
trait Named {
    fn set_name(&mut self, name: Name);
}

impl<In: 'static, Out: 'static> Named for Converter<In, Out> {
    fn set_name(&mut self, name: Name) {
        self.name = name;
    }
}

impl<In: 'static, Out: CorpusType> Named for FileConverter<In, Out> {
    fn set_name(&mut self, name: Name) {
        self.name = name;
    }
}

impl<T: 'static> Named for Suite<T> {
    fn set_name(&mut self, name: Name) {
        self.name = name;
    }
}

/// `l` named `name` where it is given.
fn renamed<L: Named>(mut l: L, name: Option<&str>) -> L {
    if let Some(name) = name {
        l.set_name(Name::parse(name).expect("a test's name"));
    }
    l
}

/// A converter as a test, made twice by `l`: as its package owns it, and as
/// another uses it.
fn converter_test<L: Named>(l: impl Fn() -> L, name: Option<&str>) -> Test
where
    Owned: From<L>,
    Used: From<L>,
{
    Test {
        owned: renamed(l(), name).into(),
        used: Some(renamed(l(), name).into()),
    }
}

/// Where the tree of the converter at position `j` sits, or the data, for j
/// past the chain, in the input view the converter at position `from`
/// makes, or in the input's, for from 0: below the out/ tree of each file
/// converter between them. Go: topologyTree.
pub fn topology_tree(kinds: &str, from: usize, j: usize) -> String {
    let mut b = String::new();
    for m in from + 1..j {
        if kinds.as_bytes()[m - 1] == b'B' {
            b.push_str(&format!("l{m}/out/"));
        }
    }
    if j > kinds.len() {
        return b + "data/";
    }
    b + &format!("l{j}/")
}

/// The file converter at position k of a chain of `kinds`: its product
/// holds the trees of the converters past it, up to the data. Go:
/// topologyFile.
fn topology_file<In: TopologyValue, Out: CorpusType>(
    kinds: &str,
    k: usize,
) -> impl Fn() -> FileConverter<In, Out> {
    let mut product = Vec::new();
    for j in k + 1..=kinds.len() {
        product.push((
            format!("{}*", topology_tree(kinds, k, j)),
            format!("What l{j} does, as its tree says."),
        ));
    }
    product.push((
        format!("{}*", topology_tree(kinds, k, kinds.len() + 1)),
        "The data list lists.".to_owned(),
    ));
    topology_file_of::<In, Out>(k, product)
}

/// The file converter at position k, whose product holds the files
/// `product` declares, by pattern and description, each from what the
/// converter's tree makes. Go: topologyFileOf.
fn topology_file_of<In: TopologyValue, Out: CorpusType>(
    k: usize,
    product: Vec<(String, String)>,
) -> impl Fn() -> FileConverter<In, Out> {
    let name = CONVERTERS[k];
    move || {
        let j = r#for::<In>([]).new(name, move |input: &In| -> Result<Files, jenny::Error> {
            steer_import(name, input.topology_view())
        });
        FileConverter {
            name: Name::parse(name).expect("a converter's name"),
            description: format!(
                "Makes its input view's {name}/out/ tree its product, as its {name}/ tree says."
            ),
            outputs: vec![Output {
                pattern: "error.txt".to_owned(),
                description: "Why the converter errs on the input.".to_owned(),
                inputs: Some(Inputs::FromPositions),
            }],
            product: product
                .iter()
                .map(|(pattern, description)| Output {
                    pattern: pattern.clone(),
                    description: description.clone(),
                    inputs: Some(Inputs::Func(imported_from(name))),
                })
                .collect(),
            run: Rc::new(move |t, input: &In| {
                let made = j.generate_with(|c| t.calls(c), std::slice::from_ref(input));
                judge_err(
                    t,
                    made.as_ref().err().map(|e| e as &dyn std::fmt::Display),
                    &[topology_flaw(k)],
                );
                Ok(made?)
            }),
            product_type: PhantomData,
        }
    }
}

/// The stage at position k, which passes its input view on as `Out`. Go:
/// topologyStage.
fn topology_stage<In: TopologyValue, Out: From<View> + 'static>(
    k: usize,
) -> impl Fn() -> Converter<In, Out> {
    let name = CONVERTERS[k];
    move || Converter {
        name: Name::parse(name).expect("a converter's name"),
        description: format!("Passes its input view on, as its {name}/ tree says."),
        outputs: converter_outputs(),
        run: Rc::new(move |t, input: &In| {
            let err = steer_converter(t, name, input.topology_view());
            judge_result(t, &err, &[topology_flaw(k)]);
            err?;
            Ok(Out::from(input.topology_view().clone()))
        }),
    }
}

/// list over the type a chain of `kinds` ends in, named `name` where it is
/// given. Go: topologyList.
fn topology_list(kinds: &str, name: Option<&str>) -> Test {
    let b = kinds.as_bytes()[kinds.len() - 1] == b'B';
    let owned = match (kinds.len(), b) {
        (1, true) => renamed(topology_suite::<Top1B>(), name).into(),
        (1, false) => renamed(topology_suite::<Top1N>(), name).into(),
        (2, true) => renamed(topology_suite::<Top2B>(), name).into(),
        (2, false) => renamed(topology_suite::<Top2N>(), name).into(),
        (3, true) => renamed(topology_suite::<Top3B>(), name).into(),
        (3, false) => renamed(topology_suite::<Top3N>(), name).into(),
        (_, true) => renamed(topology_suite::<Top4B>(), name).into(),
        (_, false) => renamed(topology_suite::<Top4N>(), name).into(),
    };
    Test::suite(owned)
}

/// list: the files of the input view the chain ends in, with their bytes.
/// Go: topologySuite.
pub fn topology_suite<In: TopologyValue>() -> Suite<In> {
    Suite {
        name: Name::new("list"),
        description: "Lists the files of the input view the chain ends in, with their bytes."
            .to_owned(),
        probe: None,
        outputs: vec![Output {
            pattern: "files.txt".to_owned(),
            description: "How many files the view holds, then each one's path and bytes, quoted."
                .to_owned(),
            inputs: Some(Inputs::Func(whole_view())),
        }],
        run: Rc::new(|t, input: &In| {
            let view = input.topology_view();
            let paths = archive::paths(view).unwrap_or_else(|err| t.fatal(err.to_string()));
            let mut b = format!("{} files\n", paths.len());
            for p in paths {
                let data = view
                    .read_file(&p)
                    .unwrap_or_else(|err| t.fatal(err.to_string()));
                b.push_str(&format!("{p} {}\n", quote_bytes(&data)));
            }
            t.write_file("files.txt", b);
        }),
        classifier: None,
    }
}

/// A topology of two branches from Top0, where [`topologies`] gives chains
/// alone: the file converters l1 and l2 take Top0 and make Top1B and Top2B,
/// the stages l3 and l4 take those, and the suites list3 and list4 list
/// what l3 and l4 make. `owners` gives the owner, a or b, of the tests of
/// [`BRANCH_TESTS`], in their order, and `late`, for a and then b, that the
/// package starts from Top1B and Top2B, and not from Top0. A package
/// registers the tests it owns, the converters before them on their branch,
/// from its start, that it doesn't own, as used, and the corpus type of
/// each branch it registers a test of. Go: branching.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Branching {
    pub owners: String,
    pub late: [bool; 2],
}

/// A branching's tests: l1 and l2, then l3 and l4, then list3 and list4.
/// The test at index i is on branch i%2+1, at depth i/2. Go: branchTests.
pub const BRANCH_TESTS: [&str; 6] = ["l1", "l2", "l3", "l4", "list3", "list4"];

/// Every branching in which a and b each own a test, and a package that
/// starts late owns neither file converter: one starts from Top0. A package
/// uses a converter from a corpus its owner doesn't run it over where it
/// starts early and the owner late, and two such uses on two branches are
/// two failures; every package reaches a test from a corpus by one path, so
/// none uses a converter by another. Go: branchings.
pub fn branchings() -> Vec<Branching> {
    let mut out = Vec::new();
    for mask in 0..(1usize << BRANCH_TESTS.len()) {
        let owners: String = (0..BRANCH_TESTS.len())
            .map(|i| if mask >> i & 1 == 1 { 'b' } else { 'a' })
            .collect();
        if !owners.contains('a') || !owners.contains('b') {
            continue;
        }
        for late in [[false, false], [false, true], [true, false]] {
            let first2 = &owners[..2];
            if (!late[0] || !first2.contains('a')) && (!late[1] || !first2.contains('b')) {
                out.push(Branching {
                    owners: owners.clone(),
                    late,
                });
            }
        }
    }
    out
}

impl Branching {
    /// Go: name.
    pub fn name(&self) -> String {
        let late: String = self
            .late
            .iter()
            .map(|&l| if l { 'l' } else { 'e' })
            .collect();
        format!("branching-{}-{late}", self.owners)
    }

    /// The name of the registration of the package `pkg`, a or b, which
    /// [`registration`] reads. Go: registration.
    pub fn registration(&self, pkg: u8) -> String {
        format!("{}-{}", self.name(), pkg as char)
    }

    fn owner_at(&self, i: usize) -> u8 {
        self.owners.as_bytes()[i]
    }

    /// The indices in [`BRANCH_TESTS`] of the tests the package `pkg`
    /// owns, and of the converters it uses. Go: tests.
    pub fn tests(&self, pkg: u8) -> (Vec<usize>, Vec<usize>) {
        let owned: Vec<usize> = (0..BRANCH_TESTS.len())
            .filter(|&i| self.owner_at(i) == pkg)
            .collect();
        let mut used = Vec::new();
        for i in 0..4 {
            if self.owner_at(i) == pkg || (self.late[(pkg - b'a') as usize] && i < 2) {
                continue;
            }
            if owned.iter().any(|&j| j % 2 == i % 2 && j > i) {
                used.push(i);
            }
        }
        (owned, used)
    }

    /// The paths by which the package `pkg` reaches the test at index `i`
    /// in [`BRANCH_TESTS`], as a registry records them: from Top0, where the
    /// package starts there, through the converters before the test on its
    /// branch, and from the product of the branch's file converter, past it,
    /// through the stage, for a suite. Go: paths.
    pub fn paths(&self, pkg: u8, i: usize) -> Vec<registry::Path> {
        let (branch, depth) = (i % 2 + 1, i / 2);
        let (value, file) = (format!("l{}", branch + 2), format!("l{branch}"));
        let mut out = Vec::new();
        if !self.late[(pkg - b'a') as usize] {
            let converters = match depth {
                1 => vec![file.clone()],
                2 => vec![value.clone(), file.clone()],
                _ => Vec::new(),
            };
            out.push(registry::Path {
                corpus: "top0".to_owned(),
                converters,
            });
        }
        if depth > 0 {
            let converters = if depth == 2 { vec![value] } else { Vec::new() };
            out.push(registry::Path {
                corpus: format!("top{branch}"),
                converters,
            });
        }
        out
    }

    /// The branching's test at index `i` in [`BRANCH_TESTS`]. Go: test.
    pub fn test(&self, i: usize) -> Test {
        // The product of the file converter at position j, which holds the
        // tree of the stage at position k.
        let product = |k: usize| {
            vec![
                (
                    format!("l{k}/*"),
                    format!("What l{k} does, as its tree says."),
                ),
                ("data/*".to_owned(), "The data a list lists.".to_owned()),
            ]
        };
        match i {
            0 => converter_test(topology_file_of::<Top0, Top1B>(1, product(3)), None),
            1 => converter_test(topology_file_of::<Top0, Top2B>(2, product(4)), None),
            2 => converter_test(topology_stage::<Top1B, Top3N>(3), None),
            3 => converter_test(topology_stage::<Top2B, Top4N>(4), None),
            4 => Test::suite(renamed(topology_suite::<Top3N>(), Some("list3")).into()),
            _ => Test::suite(renamed(topology_suite::<Top4N>(), Some("list4")).into()),
        }
    }

    /// The registration of the package `pkg`, a or b. Go: register.
    pub fn register(&self, pkg: u8) -> Registration {
        let (owned, used) = self.tests(pkg);
        let mut items: Vec<Item> = vec![project().into()];
        if !self.late[(pkg - b'a') as usize] {
            items.push(topology_top0().into());
        }
        for b in 0..2 {
            if owned.iter().chain(&used).any(|&i| i % 2 == b) {
                items.push(topology_type(b + 1));
            }
        }
        if pkg == b'a' {
            items.push(root_package().into());
        }
        for k in 1..=4 {
            items.push(topology_flaw(k).into());
        }
        let owned_tests: Vec<Owned> = owned.iter().map(|&i| self.test(i).owned()).collect();
        let used_tests: Vec<Used> = used.iter().map(|&i| self.test(i).used()).collect();
        items.push(own(owned_tests).into());
        if !used_tests.is_empty() {
            items.push(r#use(used_tests).into());
        }
        let mut r = Registration::new();
        r.register(items);
        r
    }

    /// The root-package check's failures over the branching, from its
    /// description alone: one for each package that uses a converter, and
    /// each corpus it reaches the converter from that the converter's owner
    /// doesn't reach it from alike. Go: refusals.
    pub fn refusals(&self) -> Vec<UsedRefusal> {
        let mut out = Vec::new();
        for u in *b"ab" {
            let (_, used) = self.tests(u);
            for i in used {
                let (o, converter) = (self.owner_at(i), BRANCH_TESTS[i]);
                let theirs = self.paths(o, i);
                for p in self.paths(u, i) {
                    let mut r = UsedRefusal {
                        user: pkg_dir(u),
                        owner: pkg_dir(o),
                        corpus: p.corpus.clone(),
                        converter: converter.to_owned(),
                        mine: used_route(&p.corpus, &p.converters, converter),
                        theirs: String::new(),
                    };
                    match theirs.iter().find(|q| q.corpus == p.corpus) {
                        None => {}
                        Some(q) if p.converters != q.converters => {
                            r.theirs = used_route(&p.corpus, &q.converters, converter);
                        }
                        Some(_) => continue,
                    }
                    out.push(r);
                }
            }
        }
        out
    }

    /// Checks that the registry of each package of the branching, in the
    /// sandbox at `read`, records the tests it owns and the converters it
    /// uses, and each one's paths as [`Branching::paths`] gives them, and
    /// returns what is wrong. Go: checkPaths.
    pub fn check_paths(&self, read: &dyn Fn(&str) -> Vec<u8>) -> Vec<String> {
        let mut errs = Vec::new();
        for p in *b"ab" {
            let mut got = registry_tests(read, &pkg_dir(p));
            got.sort_by(|a, b| a.0.cmp(&b.0));
            let (owned, used) = self.tests(p);
            let mut want: Vec<(String, Vec<registry::Path>)> = owned
                .iter()
                .chain(&used)
                .map(|&i| (BRANCH_TESTS[i].to_owned(), self.paths(p, i)))
                .collect();
            want.sort_by(|a, b| a.0.cmp(&b.0));
            if got != want {
                errs.push(format!(
                    "{}'s registry records the tests and paths\n{got:?}\nand the branching gives\n{want:?}",
                    pkg_dir(p)
                ));
            }
        }
        errs
    }
}

/// The registration a name gives, as a topology's or a branching's
/// registration names it. Go: topologyRegistration, which panics on a
/// name that starts as one does and is none.
pub fn registration(name: &str) -> Option<Box<dyn FnOnce() -> Registration>> {
    if let Some(rest) = name.strip_prefix("branching-") {
        let parts: Vec<&str> = rest.split('-').collect();
        if parts.len() != 3 || parts[0].len() != 6 || parts[1].len() != 2 || parts[2].len() != 1 {
            panic!("selftest: no branching registration named {name}");
        }
        let late = parts[1].as_bytes();
        let br = Branching {
            owners: parts[0].to_owned(),
            late: [late[0] == b'l', late[1] == b'l'],
        };
        let pkg = parts[2].as_bytes()[0];
        return Some(Box::new(move || br.register(pkg)));
    }
    let rest = name.strip_prefix("topology-")?;
    let parts: Vec<&str> = rest.split('-').collect();
    if parts.len() < 3 || parts[parts.len() - 1].len() != 1 {
        panic!("selftest: no topology registration named {name}");
    }
    let mut tp = Topology::new(parts[0], parts[1]);
    let digit = |b: u8| (b - b'0') as usize;
    for p in &parts[2..parts.len() - 1] {
        let b = p.as_bytes();
        if *p == "t" {
            tp.perturbation = true;
        } else if b.len() == 3 && b[0] == b's' {
            tp.starts = [digit(b[1]), digit(b[2])];
        } else if b.len() == 2 && b[0] == b'x' {
            tp.shadow = digit(b[1]);
        } else if b.len() == 2 && b[0] == b'c' {
            tp.third = digit(b[1]);
        } else {
            panic!("selftest: no topology registration named {name}");
        }
    }
    let pkg = parts[parts.len() - 1].as_bytes()[0];
    Some(Box::new(move || tp.register(pkg)))
}

/// The registrations of the self-test of a used path's way that closes a
/// cycle: . owns the stages l2, from Top0, and l3, from l2's product, and
/// the file converter l1, from l3's product to Top1B, and ./b starts from
/// Top1B, owns l2b, a stage from Top1B to l2's product, and list, over
/// l3's, and uses l3. cycle-a-l2b has . use l2b too, and cycle-a-l2b-no-l1
/// also gives up l1. Go: cycleRegistrations.
pub const CYCLE_REGISTRATIONS: &[(&str, Registered)] = &[
    ("cycle-a", || {
        cycle_register(vec![
            root_package().into(),
            topology_top0().into(),
            own([cycle_l2().into(), cycle_l3().into(), cycle_l1().into()]).into(),
        ])
    }),
    ("cycle-b", || {
        cycle_register(vec![
            own([cycle_l2b().into(), topology_suite::<Top3N>().into()]).into(),
            r#use([cycle_l3().into()]).into(),
        ])
    }),
    ("cycle-a-l2b", || {
        cycle_register(vec![
            root_package().into(),
            topology_top0().into(),
            own([cycle_l2().into(), cycle_l3().into(), cycle_l1().into()]).into(),
            r#use([cycle_l2b().into()]).into(),
        ])
    }),
    ("cycle-a-l2b-no-l1", || {
        cycle_register(vec![
            root_package().into(),
            topology_top0().into(),
            own([cycle_l2().into(), cycle_l3().into()]).into(),
            r#use([cycle_l2b().into()]).into(),
        ])
    }),
];

/// Registers `items`, then the project, Top1B and the flaws p1 to p3.
fn cycle_register(mut items: Vec<Item>) -> Registration {
    items.extend([
        project().into(),
        topology_type(1),
        topology_flaw(1).into(),
        topology_flaw(2).into(),
        topology_flaw(3).into(),
    ]);
    let mut r = Registration::new();
    r.register(items);
    r
}

fn cycle_l2() -> Converter<Top0, Top2N> {
    topology_stage::<Top0, Top2N>(2)()
}

fn cycle_l3() -> Converter<Top2N, Top3N> {
    topology_stage::<Top2N, Top3N>(3)()
}

fn cycle_l1() -> FileConverter<Top3N, Top1B> {
    topology_file_of::<Top3N, Top1B>(
        1,
        vec![("data/*".to_owned(), "The data list lists.".to_owned())],
    )()
}

fn cycle_l2b() -> Converter<Top1B, Top2N> {
    renamed(topology_stage::<Top1B, Top2N>(2)(), Some("l2b"))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The rewrite table names the cycle's types as type_name does.
    #[test]
    fn type_names() {
        use std::any::type_name;
        assert_eq!(
            [TOP0_TYPE, TOP1B_TYPE, TOP2N_TYPE, TOP3N_TYPE],
            [
                type_name::<Top0>(),
                type_name::<Top1B>(),
                type_name::<Top2N>(),
                type_name::<Top3N>()
            ]
        );
    }

    /// Each topology's and branching's registration name gives it back.
    #[test]
    fn registration_names() {
        let mut tps = topologies();
        tps.extend(used_path_topologies());
        tps.extend(third_package_topologies());
        for tp in tps {
            for p in tp.pkgs() {
                assert!(registration(&tp.registration(p)).is_some());
            }
        }
        for br in branchings() {
            assert!(registration(&br.registration(b'a')).is_some());
        }
    }
}
