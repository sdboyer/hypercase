// Ported from github.com/sdboyer/hypercase/internal/crosscheck/langs/langs.go (cd7eb18d).
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

//! Compares, across languages, what is one in every language that has it:
//! a test of one name, which each language runs, so each of its cases
//! commits the same files in every language, and a perturbation of one
//! name, which makes the same variant of each input in every language. It
//! is the cross-check hypercase has built in, which no registry lists. The
//! root-package check fails a normal run on each difference it finds that
//! no line of the input's differences section says is by design, and
//! hypercase view shows each comparison's standing, both through this
//! module, so the two agree on what it compares. Nothing here is
//! harness-related.

use std::collections::{BTreeMap, BTreeSet};

use crate::archive::Difference as Line;
use crate::archive::{
    Archive, DECLINED, DELETE, DIFFERENCES, IN, InputId, InputKind, Member, OUT, TestId, VIA,
    parse_differences, variants,
};
use crate::internal::cases;
use crate::internal::registry::{Corpus, CorpusPerturbation, Declared, Reg, Test};

/// One file a side commits, by its top and its path: a case's
/// `out/<test>/<lang>/<path>`, or its `via/<test>/<lang>/<path>`, a file
/// converter's product; or a variant's `in/<path>`, or its delete or
/// declined section, whose path is "". Files order by their tops, then
/// their paths: the fields' order, which the derived Ord compares in. Go:
/// File, and File.Compare.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct File {
    pub top: &'static str,
    pub path: String,
}

/// One language's side of a comparison: a case, of its input and its test,
/// or a perturbation's variant, of its input and the zero test. Go: Side.
#[derive(Clone, Debug)]
pub struct Side<'a> {
    pub input: InputId,
    pub test: TestId,
    /// The registry whose update writes the side: its test's owner's, or
    /// its perturbation's.
    pub reg: &'a Reg,
    /// What the side commits that the comparison compares: a case's files
    /// under `out/<test>/<lang>/`, its outcome, its inputs file and its
    /// declared outputs, and a file converter's product; or a variant's in/
    /// tree, and its delete or declined section.
    pub files: BTreeMap<File, Vec<u8>>,
    /// That the language's update has written the side: a case that commits
    /// a file, or a variant that commits a section, its cases' sections
    /// among them.
    pub written: bool,
    /// That a gap marks the side's case, or its variant, or the
    /// perturbation's variant the case is on, which says that language's
    /// files are wrong, so the comparison leaves the side out.
    pub marked: bool,
    /// Of a case's side, that the gap that marks it is its variant's: a gap
    /// marks the perturbation's variant the case is on, and none marks the
    /// case.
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
/// a test's cases of one input, each language's on the base, or on one
/// hand-written variant, or on the variant its own perturbation of one name
/// makes; or those variants themselves. Its sides are each language's, in
/// the order of their owners' registries. Go: Comparison.
#[derive(Clone, Debug)]
pub struct Comparison<'a> {
    pub sides: Vec<Side<'a>>,
    /// The lines of the input's differences section that name two of a
    /// test's comparison's sides, each of which says that their cases
    /// differ by design. A comparison of a perturbation's variants, or of
    /// the cases on them, has none: only the base's differences section,
    /// and each hand-written variant's, mark comparisons, of their own
    /// input's cases.
    pub by_design: Vec<Line>,
}

/// A line of a comparison's `by_design` whose two sides commit the same
/// files. Go: StaleLine.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StaleLine {
    pub line: Line,
    /// The places in the comparison's sides of the line's two cases, in the
    /// order the line names them.
    pub sides: [usize; 2],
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
    /// The line of the input's differences section that says the two
    /// sides' cases differ by design, where one does, so the difference
    /// fails no run.
    pub by_design: Option<Line>,
}

/// The files one of the sides `x` and `y` commits and the other doesn't,
/// and those both commit whose bytes differ, by top, then path. Go:
/// differing.
fn differing(x: &Side<'_>, y: &Side<'_>) -> Vec<File> {
    let keys: BTreeSet<&File> = x.files.keys().chain(y.files.keys()).collect();
    keys.into_iter()
        .filter(|k| x.files.get(*k) != y.files.get(*k))
        .cloned()
        .collect()
}

impl Comparison<'_> {
    /// The place in `sides` of the side of the test `id`. Go:
    /// Comparison.side.
    fn side(&self, id: &TestId) -> Option<usize> {
        self.sides.iter().position(|x| &x.test == id)
    }

    /// The line of `by_design` that says the cases of the sides at `a` and
    /// `b` differ by design, if one does: a line whose two sides the
    /// comparison compares, one of which commits the same files as `a`, and
    /// the other the same files as `b`. With three languages or more, a
    /// line so accepts the difference between any two sides that commit its
    /// own two sides' files, whichever side the comparison compares first.
    /// Go: Comparison.byDesign.
    pub fn by_design_of(&self, a: usize, b: usize) -> Option<&Line> {
        let same = |i: usize, j: usize| differing(&self.sides[i], &self.sides[j]).is_empty();
        self.by_design.iter().find(|l| {
            let (Some(i), Some(j)) = (self.side(&l.tests[0]), self.side(&l.tests[1])) else {
                return false;
            };
            self.sides[i].compared()
                && self.sides[j].compared()
                && ((same(i, a) && same(j, b)) || (same(i, b) && same(j, a)))
        })
    }

    /// The lines of `by_design` whose two sides the comparison compares,
    /// each written and marked by no gap, and commit the same files: the
    /// difference the line says is by design is gone, so the line fails
    /// the comparison. A line one of whose sides isn't compared is neither
    /// stale nor in force: that side's language's normal run reports a side
    /// not written, and a gap says a marked side's files are wrong. Go:
    /// Comparison.Stale.
    pub fn stale(&self) -> Vec<StaleLine> {
        let mut out = Vec::new();
        for l in &self.by_design {
            let (Some(i), Some(j)) = (self.side(&l.tests[0]), self.side(&l.tests[1])) else {
                continue;
            };
            if !self.sides[i].compared() || !self.sides[j].compared() {
                continue;
            }
            if differing(&self.sides[i], &self.sides[j]).is_empty() {
                out.push(StaleLine {
                    line: l.clone(),
                    sides: [i, j],
                });
            }
        }
        out
    }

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
    /// An exempt comparison has none. A difference between two sides that a
    /// line of `by_design` accepts, as [`Comparison::by_design_of`] judges
    /// it, has that line, which says it is by design. Go:
    /// Comparison.Differences.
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
            let files = differing(x, y);
            if !files.is_empty() {
                out.push(Difference {
                    against: first,
                    of: i,
                    files,
                    by_design: self.by_design_of(first, i).cloned(),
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
    /// variant. A comparison of a test's cases has none, since a case's own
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
    for (p, data) in cases::committed(a, &id.in_dir()) {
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
/// over the corpus, whose cases [`compare`] compares. Go: Tests.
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
/// and one for each hand-written variant, of every language's case of that
/// input. A perturbation of one name that two languages list for the
/// corpus's type has a comparison of the variants each language's makes of
/// the base, and one for each test of one name that two of those languages
/// run, of each language's case on the variant its own perturbation makes.
/// The tests come by name, and the perturbations by name, the variants'
/// comparison before their cases'.
///
/// A side is marked where a gap marks it, as [`cases::marks`] reads the
/// archive's gaps: a case's where a gap marks the case, or the
/// perturbation's variant the case is on, which says the variant is wrong,
/// and with it what each of its cases commits; and a variant's where a gap
/// marks the variant. A gap marks a variant only where the archive records
/// it, as [`variant_files`] reads it, as a normal run and the loader judge
/// it.
///
/// A comparison of a test's cases on the base, or on a hand-written
/// variant, has the lines of that input's differences section that name two
/// of its sides, as `by_design`. Go: Compare.
pub fn compare<'a>(d: &'a Declared, c: &'a Corpus, a: &Archive) -> Vec<Comparison<'a>> {
    let tests = tests(d, c);
    let marks = cases::marks_of(a);
    let has = |input: &InputId, test: TestId| {
        marks.contains_key(&cases::Case {
            input: input.clone(),
            test,
        })
    };
    // Whether a gap marks the case of `test` on `input`, or, for the zero
    // test, the variant `input`; or marks `input`, a perturbation's variant
    // the archive records, and so each case on it, which the second says of
    // a case no gap marks itself.
    let mark = |input: &InputId, test: &TestId| {
        let whole = has(input, TestId::ZERO) && !variant_files(a, input).is_empty();
        if test.is_zero() {
            return (whole, false);
        }
        let own = has(input, test.clone());
        (own || whole, whole && !own)
    };
    let mut out = Vec::new();
    // Adds the comparisons of the cases of each test that two languages
    // run, each language's on the input `input_of` gives for it, if any.
    let cases_of = |out: &mut Vec<Comparison<'a>>,
                    input_of: &dyn Fn(&str) -> Option<InputId>,
                    differences: &[Line]| {
        for ts in tests.values() {
            let mut sides = Vec::new();
            for t in ts {
                let Some(input) = input_of(t.id.lang()) else {
                    continue;
                };
                let mut files = BTreeMap::new();
                for (p, data) in cases::committed(a, &input.out_dir(&t.id)) {
                    files.insert(File { top: OUT, path: p }, data);
                }
                if t.converter().is_some_and(|l| l.file) {
                    for (p, data) in cases::committed(a, &input.via_dir(&t.id)) {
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
            if sides.len() < 2 {
                continue;
            }
            let mut cn = Comparison {
                sides,
                by_design: Vec::new(),
            };
            for l in differences {
                if cn.side(&l.tests[0]).is_some() && cn.side(&l.tests[1]).is_some() {
                    cn.by_design.push(l.clone());
                }
            }
            out.push(cn);
        }
    };
    let base = a
        .section(DIFFERENCES)
        .map(|data| parse_differences(data).0)
        .unwrap_or_default();
    cases_of(&mut out, &|_| Some(InputId::BASE), &base);
    for v in variants(a) {
        if v.id.kind() == Some(InputKind::Variant) {
            cases_of(&mut out, &|_| Some(v.id.clone()), &v.differences);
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
                written: !cases::committed(a, &q.id.prefix()).is_empty(),
                marked: mark(&q.id, &TestId::default()).0,
                by_variant: false,
            })
            .collect();
        out.push(Comparison {
            sides,
            by_design: Vec::new(),
        });
        cases_of(
            &mut out,
            &|lang| {
                ps.iter()
                    .find(|q| q.id.lang() == lang)
                    .map(|q| q.id.clone())
            },
            &[],
        );
    }
    out
}
