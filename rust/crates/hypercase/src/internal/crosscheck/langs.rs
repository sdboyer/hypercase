// Ported from github.com/sdboyer/hypercase/internal/crosscheck/langs/langs.go (cd7eb18d).
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

//! Compares, across languages, what is one in every language that has it:
//! a test of one name, which each language runs, so on each variant
//! its hypercases in every language commit the same files, and a
//! perturbation of one name, which makes the same variant of each input in
//! every language. It is the cross-check hypercase has built in, which no
//! registry lists. The root-package check fails a normal run on each
//! difference it finds, and hypercase view shows each comparison's
//! standing, both through this module, so the two agree on what it
//! compares. Nothing here is harness-related.

use std::collections::{BTreeMap, BTreeSet};

use crate::archive::{
    Archive, DECLINED, DELETE, IN, InputId, InputKind, Member, OUT, TestId, VIA, variants,
};
use crate::internal::hypercases;
use crate::internal::registry::{Corpus, CorpusPerturbation, Declared, Reg, Test};

/// One file a side commits, by its top and its path: a hypercase's
/// `out/<test>/<lang>/<path>`, or its `via/<test>/<lang>/<path>`, a file
/// morphism's product; or a variant's `in/<path>`, or its delete or
/// declined section, whose path is "". Files order by their tops, then
/// their paths: the fields' order, which the derived Ord compares in. Go:
/// File, and File.Compare.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct File {
    pub top: &'static str,
    pub path: String,
}

/// One language's side of a comparison: a hypercase, of its input and its test,
/// or a perturbation's variant, of its input and the zero test. Go: Side.
#[derive(Clone, Debug)]
pub struct Side<'a> {
    pub input: InputId,
    pub test: TestId,
    /// The registry whose update writes the side: its test's owner's, or
    /// its perturbation's.
    pub reg: &'a Reg,
    /// What the side commits that the comparison compares: a hypercase's files
    /// under `out/<test>/<lang>/`, its outcome, its inputs file and its
    /// declared outputs, and a file morphism's product; or a variant's in/
    /// tree, and its delete or declined section.
    pub files: BTreeMap<File, Vec<u8>>,
    /// That the language's update has written the side: a hypercase that commits
    /// a file, or a variant that commits a section, its hypercases' sections
    /// among them.
    pub written: bool,
    /// That a gap marks the side's hypercase, or its variant, or the
    /// perturbation's variant the hypercase is on, which says that language's
    /// files are wrong, so the comparison leaves the side out.
    pub marked: bool,
    /// Of a hypercase's side, that the gap that marks it is its variant's: a gap
    /// marks the perturbation's variant the hypercase is on, and none marks the
    /// hypercase.
    pub by_variant: bool,
}

impl Side<'_> {
    /// The side's language: its test's, or its variant's. Go: Side.Lang.
    pub fn lang(&self) -> &str {
        if self.test.is_zero() {
            self.input.lang()
        } else {
            self.test.lang()
        }
    }

    /// Whether the comparison compares the side: one written that no gap
    /// marks. Go: Side.compared.
    fn compared(&self) -> bool {
        self.written && !self.marked
    }

    /// The member of the archive that is the side's file `f`. Go:
    /// Side.Section.
    pub fn section(&self, f: &File) -> Member {
        match f.top {
            OUT => self.input.out(&self.test, &f.path),
            VIA => self.input.via(&self.test, &f.path),
            IN => self.input.r#in(&f.path),
            top => self.input.section(top),
        }
    }
}

/// What two or more languages each have of one thing that they make alike:
/// a test's hypercases of one input, each language's on the base, or on one
/// hand-written variant, or on the variant its own perturbation of one name
/// makes; or those variants themselves. Its sides are each language's, in
/// the order of their owners' registries. Go: Comparison.
#[derive(Clone, Debug)]
pub struct Comparison<'a> {
    pub sides: Vec<Side<'a>>,
}

/// How one side's files differ from another's. Go: Difference.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Difference {
    /// The two sides, by their places in the comparison's sides: `against`
    /// is the first side it compares, and `of` one it compares after it.
    pub against: usize,
    pub of: usize,
    /// Those one of them commits and the other doesn't, and those both
    /// commit whose bytes differ, by top, then path.
    pub files: Vec<File>,
}

impl Comparison<'_> {
    /// Whether gaps leave the comparison none to compare: a gap marks one of
    /// its sides at least, which says that language's files are wrong, so
    /// the comparison leaves the side out, and fewer than two sides written
    /// remain that no gap marks. Go: Comparison.Exempt.
    pub fn exempt(&self) -> bool {
        self.sides.iter().filter(|x| x.compared()).count() < 2
            && self.sides.iter().any(|x| x.marked)
    }

    /// How each side the comparison compares after the first differs from
    /// it, for each that does. It compares the sides written that no gap
    /// marks. A side not written isn't compared, as one whose language's
    /// update hasn't written it yet, which that language's normal run
    /// reports; nor is a side a gap marks, which says its files are wrong.
    /// An exempt comparison has none. Go: Comparison.Differences.
    pub fn differences(&self) -> Vec<Difference> {
        let Some(first) = self.sides.iter().position(Side::compared) else {
            return Vec::new();
        };
        let x = &self.sides[first];
        let mut out = Vec::new();
        for (i, y) in self.sides.iter().enumerate().skip(first + 1) {
            if !y.compared() {
                continue;
            }
            let keys: BTreeSet<&File> = x.files.keys().chain(y.files.keys()).collect();
            let files: Vec<File> = keys
                .into_iter()
                .filter(|k| x.files.get(*k) != y.files.get(*k))
                .cloned()
                .collect();
            if !files.is_empty() {
                out.push(Difference {
                    against: first,
                    of: i,
                    files,
                });
            }
        }
        out
    }

    /// The places in `sides` of the variants a gap marks whose gap is
    /// closed, in a comparison of a perturbation's variants: each marked
    /// side that commits a file, where the sides written that no gap marks,
    /// of one at least, each commit the same files as it. Another marked
    /// side settles nothing, so two languages may mark the same wrong
    /// variant. A comparison of a test's hypercases has none, since a hypercase's own
    /// run judges its gap. Go: Comparison.Closed.
    pub fn closed(&self) -> Vec<usize> {
        let mut out = Vec::new();
        for (i, x) in self.sides.iter().enumerate() {
            if !x.test.is_zero() || !x.marked || x.files.is_empty() {
                continue;
            }
            let others: Vec<&Side<'_>> = self
                .sides
                .iter()
                .filter(|y| !y.marked && y.written)
                .collect();
            if !others.is_empty() && others.iter().all(|y| y.files == x.files) {
                out.push(i);
            }
        }
        out
    }
}

/// The files of the archive `a` that record the perturbation's variant
/// `id`, which a comparison of its variants compares: its in/ tree, and its
/// delete or declined section. A variant that has none of them is one the
/// archive doesn't record. Go: VariantFiles.
pub fn variant_files(a: &Archive, id: &InputId) -> BTreeMap<File, Vec<u8>> {
    let mut files = BTreeMap::new();
    for (p, data) in hypercases::committed(a, &id.in_dir()) {
        files.insert(File { top: IN, path: p }, data);
    }
    for top in [DELETE, DECLINED] {
        if let Some(data) = a.section(&id.section(top).to_string()) {
            files.insert(
                File {
                    top,
                    path: String::new(),
                },
                data.to_vec(),
            );
        }
    }
    files
}

/// The tests packages own over the corpus `c`, as the registries `d`
/// declare them, by name, each name's in the order of their owners'
/// registries. A name with two or more is a test that many languages run
/// over the corpus, whose hypercases [`compare`] compares. Go: Tests.
pub fn tests<'a>(d: &'a Declared, c: &Corpus) -> BTreeMap<&'a str, Vec<&'a Test>> {
    // each registry's place in the registries' order
    let order = |g: &Reg| {
        d.regs
            .iter()
            .position(|r| r.lang == g.lang && r.package == g.package)
            .unwrap_or(usize::MAX)
    };
    let mut tests: BTreeMap<&str, Vec<&Test>> = BTreeMap::new();
    for t in d.owned(&c.dir) {
        tests.entry(t.id.name()).or_default().push(t);
    }
    for ts in tests.values_mut() {
        ts.sort_by_key(|t| order(t.owner.as_ref().expect("an owned test has an owner")));
    }
    tests
}

/// The comparisons of the archive `a`, an input of the corpus `c`, as the
/// registries `d` declare what runs over the corpus. A test of one name
/// that two languages run over the corpus has a comparison for the base,
/// and one for each hand-written variant, of every language's hypercase of that
/// input. A perturbation of one name that two languages list for the
/// corpus's type has a comparison of the variants each language's makes of
/// the base, and one for each test of one name that two of those languages
/// run, of each language's hypercase on the variant its own perturbation makes.
/// The tests come by name, and the perturbations by name, the variants'
/// comparison before their hypercases'.
///
/// A side is marked where a gap marks it, as [`hypercases::marks`] reads the
/// archive's gaps: a hypercase's where a gap marks the hypercase, or the
/// perturbation's variant the hypercase is on, which says the variant is wrong,
/// and with it what each of its hypercases commits; and a variant's where a gap
/// marks the variant. A gap marks a variant only where the archive records
/// it, as [`variant_files`] reads it, as a normal run and the loader judge
/// it. Go: Compare.
pub fn compare<'a>(d: &'a Declared, c: &'a Corpus, a: &Archive) -> Vec<Comparison<'a>> {
    let tests = tests(d, c);
    let marks = hypercases::marks_of(a);
    let has = |input: &InputId, test: TestId| {
        marks.contains_key(&hypercases::Hypercase {
            input: input.clone(),
            test,
        })
    };
    // Whether a gap marks the hypercase of `test` on `input`, or, for the zero
    // test, the variant `input`; or marks `input`, a perturbation's variant
    // the archive records, and so each hypercase on it, which the second says of
    // a hypercase no gap marks itself.
    let mark = |input: &InputId, test: &TestId| {
        let whole = has(input, TestId::ZERO) && !variant_files(a, input).is_empty();
        if test.is_zero() {
            return (whole, false);
        }
        let own = has(input, test.clone());
        (own || whole, whole && !own)
    };
    let mut out = Vec::new();
    // Adds the comparisons of the hypercases of each test that two languages
    // run, each language's on the input `input_of` gives for it, if any.
    let hypercases_of = |out: &mut Vec<Comparison<'a>>,
                         input_of: &dyn Fn(&str) -> Option<InputId>| {
        for ts in tests.values() {
            let mut sides = Vec::new();
            for t in ts {
                let Some(input) = input_of(t.id.lang()) else {
                    continue;
                };
                let mut files = BTreeMap::new();
                for (p, data) in hypercases::committed(a, &input.out_dir(&t.id)) {
                    files.insert(File { top: OUT, path: p }, data);
                }
                if t.morphism().is_some_and(|l| l.file) {
                    for (p, data) in hypercases::committed(a, &input.via_dir(&t.id)) {
                        files.insert(File { top: VIA, path: p }, data);
                    }
                }
                let (marked, by_variant) = mark(&input, &t.id);
                sides.push(Side {
                    marked,
                    by_variant,
                    input,
                    test: t.id.clone(),
                    reg: t.owner.as_ref().expect("an owned test has an owner"),
                    written: !files.is_empty(),
                    files,
                });
            }
            if sides.len() > 1 {
                out.push(Comparison { sides });
            }
        }
    };
    hypercases_of(&mut out, &|_| Some(InputId::BASE));
    for v in variants(a) {
        if v.id.kind() == Some(InputKind::Variant) {
            hypercases_of(&mut out, &|_| Some(v.id.clone()));
        }
    }
    for ps in d.perturbation_langs(c).values() {
        if ps.len() < 2 {
            continue;
        }
        let sides = ps
            .iter()
            .map(|q: &&CorpusPerturbation| Side {
                input: q.id.clone(),
                test: TestId::default(),
                reg: &q.owner,
                files: variant_files(a, &q.id),
                written: !hypercases::committed(a, &q.id.prefix()).is_empty(),
                marked: mark(&q.id, &TestId::default()).0,
                by_variant: false,
            })
            .collect();
        out.push(Comparison { sides });
        hypercases_of(&mut out, &|lang| {
            ps.iter()
                .find(|q| q.id.lang() == lang)
                .map(|q| q.id.clone())
        });
    }
    out
}
