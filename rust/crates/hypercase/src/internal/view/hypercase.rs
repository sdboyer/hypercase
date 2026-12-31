// Ported from github.com/sdboyer/hypercase/internal/view/hypercase.go (14b8f25f).
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

use super::{
    Case, Corpus, MORPHISM, Model, PERTURBATION_VARIANT, Path, Row, SUITE, Section, Test,
    plain_text, sections_of,
};
use crate::archive::{
    CaseId, DECLINED, DELETE, IN, InputId, SKIPPED, STOPPED, TestId, parse_member,
};
use crate::internal::registry::{RAW_INPUT, raw_id};
use crate::internal::{base64, json};

#[cfg(test)]
pub(crate) mod hypercase_test;

/// The revision's hypercases, laid out as a page shows them. Down its side
/// are inputs, archives' bases, grouped by their corpus's type, in row
/// groups; across its top are tests, every suite and morphism, grouped by
/// the type each consumes, in test groups. Both kinds of group are in
/// morphism order, so each chain of morphisms stays together. A test of
/// one name is one test, which each language that has it runs, so a test
/// group's tests of one name are one test of the matrix.
///
/// Where an input meets a test is a hypercase: the cases the test ran on
/// the input's variants, in each language that runs it. A hypercase has
/// only its own cases. Each of its axes is in the matrix with every member:
/// the input's variants, the base included, with the perturbations that
/// declined the base, down the side; the test's variants across the top;
/// and the paths from the input's type to the test's, for each pair of a
/// row group and a test group. A member that is no case of the hypercase
/// stands in it with a reason: stopped, where the input stopped at a
/// morphism on the path, skipped by the test's probe, declined, missing,
/// with no variant and no recorded decline, or with no outcome. Each
/// language's part of a hypercase is a [`Hypercase`] of its own, of that
/// language's test.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Matrix {
    /// Every type node in morphism order: a topological order of the
    /// morphism graph, depth first from each type no morphism reaches, by
    /// ID, so each chain of morphisms stays together. The raw input view
    /// of a corpus comes just before its corpus type. On a cycle of
    /// morphisms, which a run refuses but a registry can record, the types
    /// no walk from such a type reaches come last, in the reverse of a
    /// postorder walk from each in turn, last ID first.
    pub order: Vec<String>,
    /// The test groups: one for each type some test consumes, in morphism
    /// order, then one whose type is empty for the tests whose type the
    /// model doesn't know: a test no registry lists, of a name no registry
    /// lists in any language.
    pub test_groups: Vec<TestGroup>,
    /// The groups' tests in each of their languages, by name, in the order
    /// of the groups' tests, then of each one's languages: every test some
    /// corpus reaches, each once.
    pub tests: Vec<String>,
    /// The row groups: one for each corpus type, in morphism order, then
    /// one whose type is empty for the corpora with no type.
    pub rows: Vec<RowGroup>,
    /// The axes some hypercase expands, in the order [`AXIS_VARIANTS`],
    /// [`AXIS_PATHS`], [`AXIS_TEST_VARIANTS`]: those a page can expand for
    /// every input or test at once.
    pub expands: Vec<String>,
}

/// The axis of a hypercase that is the input's variants. Go: AxisVariants.
pub const AXIS_VARIANTS: &str = "variants";
/// The axis of a hypercase that is the paths from the input's type to the
/// test's: its row group's reach of the test's test group. Go: AxisPaths.
pub const AXIS_PATHS: &str = "paths";
/// The axis of a hypercase that is the test's variants. Go:
/// AxisTestVariants.
pub const AXIS_TEST_VARIANTS: &str = "testVariants";

/// The tests that consume one type: its suites, by name, then the morphisms
/// from it, by where the type each makes is in morphism order, then by name. A
/// test's name relates the type it consumes in each of its languages, and
/// registries that can't be related so are refused. A name relates no raw input
/// views, but registries in which suites of one name run over the raw input
/// views of different corpora are refused too, so every language's test of a
/// name is in one group, whichever package owns it. A test no registry lists,
/// whose type the model doesn't know, is in the group of the tests of its name
/// that registries list, where they list one, and otherwise in the last group.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct TestGroup {
    pub r#type: String,
    pub tests: Vec<MatrixTest>,
}

/// One test of the matrix, a test group's tests of one name, with its
/// variant axis.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct MatrixTest {
    /// The test's name, which its test in each language has, as
    /// `evaluate`.
    pub name: String,
    /// Its test in each language that runs it, by language.
    pub langs: Vec<TestLang>,
    /// The test's variants, by name. No registry or archive records a
    /// mutant, so each test has one: its base, the test itself, in each of
    /// its languages, named as the test is.
    pub variants: Vec<String>,
    /// [`AXIS_TEST_VARIANTS`] where some hypercase of the test expands its
    /// variants, and empty otherwise, as for every test while each has one
    /// variant.
    pub expands: Vec<String>,
}

/// A test of the matrix in one language: the language, and the test
/// there, by its name, as `evaluate/rust`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct TestLang {
    pub lang: String,
    pub test: String,
}

/// The inputs of the corpora of one type.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct RowGroup {
    pub r#type: String,
    /// The corpora of the type, by name.
    pub corpora: Vec<String>,
    /// What the type reaches of each test group, in the matrix's order of
    /// test groups.
    pub reach: Vec<Reach>,
    /// The corpora's inputs, by corpus, then by archive.
    pub inputs: Vec<Input>,
}

/// What a row group's type reaches of one test group's: the path axis of
/// every hypercase of the pair.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Reach {
    /// The row group's type is the test group's, or a chain of morphisms
    /// goes from the one to the other, or the test group's is the raw input
    /// view of one of the row group's corpora.
    pub by_type: bool,
    /// The distinct paths of morphisms that the test group's tests record
    /// from the row group's corpora, each nearest the tests first, each
    /// morphism by its name, which it has in every language, sorted: none
    /// where no test of the group runs over any of the corpora, and `None`
    /// where one that does records no path from one it runs over. A path
    /// from a test's own type has no morphisms. A test's path in each
    /// language goes through that language's morphisms, so the paths of a
    /// test's languages that go through morphisms of the same names are
    /// one path.
    pub paths: Option<Vec<Vec<String>>>,
}

/// One archive's base, with its variant axis and its hypercases.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Input {
    pub corpus: String,
    /// The archive's path.
    pub archive: String,
    /// The archive's name.
    pub name: String,
    /// The address of its base, `<corpus>/<name>`, as [`CaseId`] writes
    /// it.
    pub address: String,
    /// The input's variant axis: the base, then its hand-written variants,
    /// in the corpus's row order, then the corpus type's perturbations, by
    /// name, each the variant it made, or the perturbation's having
    /// declined the base, or its variant's missing. A perturbation's variant
    /// that no corpus type lists, which the loader names a problem, is
    /// among them, by name. Each perturbation's variant is one language's;
    /// a page draws the variants of one perturbation name, every
    /// language's, in one row, as [`row_key`] keys them.
    pub variants: Vec<Variant>,
    /// One for each of the matrix's tests, in its order.
    pub hypercases: Vec<Hypercase>,
    /// The input's axes that some hypercase of it expands: [`AXIS_VARIANTS`]
    /// and [`AXIS_PATHS`], in that order.
    pub expands: Vec<String>,
}

/// One member of an input's variant axis.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Variant {
    /// Its name, as [`Row::input`] gives it, or, for a perturbation that
    /// made no variant, the name its variant would have.
    pub input: String,
    /// The address [`Variant::input`] writes out. Go: id.
    #[serde(skip)]
    pub case_id: CaseId,
    /// Its name in its archive: empty for the base, or `variant/<name>` or
    /// `perturbation/<name>/<lang>`, as [`InputId`] gives it.
    #[serde(skip_serializing_if = "json::is_empty")]
    pub id: String,
    /// [`BASE`](super::BASE), [`HAND_VARIANT`](super::HAND_VARIANT) or
    /// [`PERTURBATION_VARIANT`].
    pub kind: String,
    /// A variant's name.
    #[serde(skip_serializing_if = "json::is_empty")]
    pub name: String,
    /// A perturbation's variant's language, the hypercase's that makes it,
    /// as [`InputId`] gives it, and empty for any other.
    #[serde(skip_serializing_if = "json::is_empty")]
    pub lang: String,
    /// How many derivation steps the variant is from its archive's base, as
    /// [`height`] counts them: 0 for the base, and 1 for a hand-written
    /// variant or a perturbation's variant, made or not. A page draws it as
    /// the height of each entry of the variant's row.
    pub height: usize,
    /// Why a perturbation declined the base, as the archive records it, or
    /// `None`.
    #[serde(skip_serializing_if = "json::is_empty")]
    pub declined: Option<Declined>,
    /// A perturbation of which the archive has neither a variant nor a
    /// recorded decline, and that a package owns, whose update writes both:
    /// a variant an update has yet to make, or that a strip removed.
    #[serde(skip_serializing_if = "json::is_empty")]
    pub missing: bool,
    /// A perturbation of which the archive has neither a variant nor a
    /// recorded decline, and that no package owns, so no archive records
    /// whether it declined the base.
    #[serde(skip_serializing_if = "json::is_empty")]
    pub unrecorded: bool,
    /// The variant's input view, by path, as a run makes it: the base's
    /// `in/` sections with its own laid over them, less each path its
    /// delete section lists. Empty for a perturbation that made no variant.
    pub files: Vec<InputFile>,
    /// The base's paths the view lacks. Empty for a perturbation that made
    /// no variant.
    pub deleted: Vec<String>,
}

/// The key of the row a page draws a variant in: its kind and its name, so
/// that one perturbation's variants of every language share a row, and the
/// base and each hand-written variant have one of their own. Go: rowKey.
pub(super) fn row_key(kind: &str, name: &str) -> String {
    format!("{kind}/{name}")
}

/// The rows a page draws an input's variants in, in the order of their
/// first variant: each the indexes in [`Input::variants`] of its variants,
/// as [`row_key`] groups them. Go: variantRows.
pub(super) fn variant_rows(input: &Input) -> Vec<Vec<usize>> {
    let mut rows: Vec<Vec<usize>> = Vec::new();
    let mut at: BTreeMap<String, usize> = BTreeMap::new();
    for (i, v) in input.variants.iter().enumerate() {
        let r = *at.entry(row_key(&v.kind, &v.name)).or_insert_with(|| {
            rows.push(Vec::new());
            rows.len() - 1
        });
        rows[r].push(i);
    }
    rows
}

/// A perturbation that made no variant of a base.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Declined {
    /// The text of the archive's `perturbation/<name>/<lang>/declined`
    /// section, trimmed: the probe's reason, or that the base states a flaw
    /// the perturbation neither gives nor keeps.
    pub reason: String,
}

/// One file of a variant's input view: its path in the view, and the
/// section of the archive that has it, the base's or the variant's own.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct InputFile {
    pub path: String,
    pub section: String,
}

/// Why a corpus doesn't reach a test: a test whose type no chain of
/// morphisms reaches from the corpus's. Go: ByType.
pub const BY_TYPE: &str = "type";
/// Why a corpus doesn't reach a test: a test whose type the corpus's
/// reaches, or whose type the model doesn't know, as for a test no
/// registry lists, and that doesn't run over the corpus. Under a test that
/// doesn't run over the corpus, an input whose own archive has a case, or a
/// gap, of the test is reached, with no outcome where the case doesn't
/// exist, and the corpus's other inputs aren't. Go: NotRun.
pub const NOT_RUN: &str = "corpus";

/// The mark of a hypercase with a case the run fails as committed
/// ([`Case::fails`]): its test failed or panicked on it, and no gap
/// marks it; its outcome says skipped under a test with no probe, whether
/// or not a gap marks it; or a gap marks it and its test
/// passed, a gap that is closed. Go: MarkFailed.
pub const MARK_FAILED: &str = "failed";
/// The mark of a hypercase with no such case and some known gap: a case
/// whose test fails and that a gap marks. Go: MarkGap.
pub const MARK_GAP: &str = "gap";
/// The mark of a hypercase whose every case passed. Go: MarkPassed.
pub const MARK_PASSED: &str = "passed";

/// The standing of a variant the test ran: a case of the hypercase. Go:
/// StandCase.
pub const STAND_CASE: &str = "case";
/// The standing of a variant the test's probe skipped: reached, and not for
/// the test. One whose outcome says skipped under a test with no probe is a
/// case the run fails, since the run runs it. Go: StandNA.
pub const STAND_NA: &str = "na";
/// The standing of a variant where the input stopped: a morphism on the
/// path had no product for it, so no input of its reaches the test. Go:
/// StandStopped.
pub const STAND_STOPPED: &str = "stopped";
/// The standing of a variant with no outcome under a test the corpus
/// reaches: an update has yet to write its case, as for a variant or a test
/// added since or an archive strip stripped; or the test is one no registry
/// lists, or a gap marks a case that doesn't exist. Go:
/// StandNoOutcome.
pub const STAND_NO_OUTCOME: &str = "nooutcome";
/// The standing of a perturbation that declined the base, and so made no
/// variant. Go: StandDeclined.
pub const STAND_DECLINED: &str = "declined";
/// The standing of a perturbation whose variant is missing, as
/// [`Variant::missing`] says. Go: StandMissing.
pub const STAND_MISSING: &str = "missing";
/// The standing of a perturbation with no variant and no recorded decline,
/// as [`Variant::unrecorded`] says. Go: StandUnrecorded.
pub const STAND_UNRECORDED: &str = "unrecorded";
/// The standing of any member of a hypercase whose corpus doesn't reach its
/// test. Go: StandUnreached.
pub const STAND_UNREACHED: &str = "unreached";
/// The standing of no such variant, or no such hypercase: the archive, its
/// variant or the test doesn't exist at a revision, or the corpus doesn't
/// reach the test there. Only changes use it. Go: StandNone.
pub const STAND_NONE: &str = "none";

/// Where one input meets one test.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Hypercase {
    pub test: String,
    /// Why the input's corpus doesn't reach the test, [`BY_TYPE`] or
    /// [`NOT_RUN`], or empty where it does.
    #[serde(skip_serializing_if = "json::is_empty")]
    pub unreached: String,
    /// The morphisms the test's input passes through from the input's
    /// corpus, as the test's paths give them, nearest the test first: none
    /// where the test doesn't run over the corpus, and `None` where it does
    /// and records no path from it.
    pub paths: Option<Vec<Path>>,
    /// Each variant's standing in the hypercase, in the order of the
    /// input's variants, under the test's one variant: `None` for a variant
    /// another language's perturbation makes, or would make, which no test
    /// of the test's language runs on.
    pub members: Vec<Option<Member>>,
    /// How many members are cases.
    pub cases: usize,
    /// How many members the probe skipped.
    pub na: usize,
    /// [`MARK_FAILED`], [`MARK_GAP`] or [`MARK_PASSED`], from the cases, or
    /// empty when there is none.
    pub mark: String,
    /// How many cases the run fails.
    pub failed: usize,
    /// How many cases are known gaps.
    pub gaps: usize,
    /// Where the test reaches the input and the hypercase has no case, the
    /// standing every member of a variant that exists has, when they all
    /// have the same standing and reason, which a page words the hypercase
    /// by; otherwise empty.
    #[serde(skip_serializing_if = "json::is_empty")]
    pub standing: String,
    /// The reason that goes with `standing`, as `standing` says.
    #[serde(skip_serializing_if = "json::is_empty")]
    pub reason: String,
    /// The hypercase's merge key, as [`Member::key`] is a member's: where
    /// it has no case, the key every member of a variant that exists has,
    /// when they all have the same one; otherwise empty. So a hypercase
    /// whose variants a page opens has none, though it may have a standing.
    #[serde(skip_serializing_if = "json::is_empty")]
    pub key: String,
    /// The hypercase's axes that have more than one member, in the order
    /// [`AXIS_VARIANTS`], [`AXIS_PATHS`], [`AXIS_TEST_VARIANTS`]: those a page
    /// can expand it along. An axis of one member, as each test's variants
    /// and a corpus type's one path to a test, or of none, as paths no
    /// registry records, expands into nothing a page doesn't show already.
    pub expands: Vec<String>,
}

/// One variant's standing in a hypercase.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Member {
    /// One of [`STAND_CASE`], [`STAND_NA`], [`STAND_STOPPED`],
    /// [`STAND_NO_OUTCOME`], [`STAND_DECLINED`], [`STAND_MISSING`],
    /// [`STAND_UNRECORDED`] and [`STAND_UNREACHED`].
    pub standing: String,
    /// The morphism the input stopped at, the reason the test's probe
    /// skipped it, the reason the perturbation declined the base, as its
    /// [`Variant::declined`] gives it, or, for a variant with no outcome,
    /// the text of the gap that marks the case, if one does.
    #[serde(skip_serializing_if = "json::is_empty")]
    pub reason: String,
    /// The member's merge key: members a page shows next to each other that
    /// have the same key show as one. A member a page opens has none, so
    /// each shows apart. Any other member's key is its standing and its
    /// reason, with what the reason is about: the corpus's type for a test
    /// it doesn't reach by type, the corpus for one that doesn't run over
    /// it, and otherwise the input. A perturbation of no recorded decline,
    /// missing or unrecorded, has no reason, so two such members next to
    /// each other share a key, whoever owns each.
    #[serde(skip_serializing_if = "json::is_empty")]
    pub key: String,
    /// A page opens the member's case, to show its files: a case's, one the
    /// test's probe skipped, and a stopped one whose case a gap marks
    /// or has files, which nothing else shows.
    #[serde(skip_serializing_if = "json::is_empty")]
    pub opens: bool,
}

/// The matrix of a model's types, tests, corpora and archives. Go:
/// NewMatrix.
pub fn new_matrix(m: &Model) -> Matrix {
    let g = new_graph(m);
    let mut mx = Matrix {
        order: g.order.clone(),
        ..Matrix::default()
    };
    let reached: BTreeSet<&str> = m
        .corpora
        .iter()
        .flat_map(|c| c.tests.iter().map(String::as_str))
        .collect();
    let at: BTreeMap<&str, usize> = g
        .order
        .iter()
        .enumerate()
        .map(|(i, id)| (id.as_str(), i))
        .collect();
    // A test no registry lists, whose type the model doesn't know, stands as
    // the tests of its name registries list do: in their group, ranked as they
    // are. Those consume one type.
    let mut listed: BTreeMap<&str, &Test> = BTreeMap::new();
    for c in m.tests.iter().filter(|c| !c.kind.is_empty()) {
        let l = *listed.entry(c.id.name()).or_insert(c);
        // The registries' check refuses tests of one name that consume two
        // types.
        if g.consumes_of(&c.name) != g.consumes_of(&l.name) {
            panic!(
                "view: {} consumes {} and {} {}, though a test of one name consumes one type",
                l.name,
                g.consumes_of(&l.name),
                c.name,
                g.consumes_of(&c.name)
            );
        }
    }
    fn as_listed<'a>(listed: &BTreeMap<&str, &'a Test>, c: &'a Test) -> &'a Test {
        match listed.get(c.id.name()) {
            Some(l) if c.kind.is_empty() => l,
            _ => c,
        }
    }
    let mut by_type: BTreeMap<&str, Vec<&Test>> = BTreeMap::new();
    for c in &m.tests {
        if reached.contains(c.name.as_str()) {
            by_type
                .entry(g.consumes_of(&as_listed(&listed, c).name))
                .or_default()
                .push(c);
        }
    }
    let ids: Vec<&str> = g.order.iter().map(String::as_str).chain([""]).collect();
    for &id in &ids {
        let Some(cs) = by_type.get_mut(id) else {
            continue;
        };
        // Go: slices.SortStableFunc.
        cs.sort_by(|a, b| {
            test_rank(as_listed(&listed, a), &at)
                .cmp(&test_rank(as_listed(&listed, b), &at))
                .then_with(|| a.id.cmp(&b.id))
        });
        // The tests of one name rank alike, and are by name, then
        // language, so each name's are next to each other.
        let mut cg = TestGroup {
            r#type: id.to_owned(),
            tests: Vec::new(),
        };
        for c in cs.iter() {
            if cg.tests.last().is_none_or(|mt| mt.name != c.id.name()) {
                cg.tests.push(MatrixTest {
                    name: c.id.name().to_owned(),
                    langs: Vec::new(),
                    variants: vec![c.id.name().to_owned()],
                    expands: Vec::new(),
                });
            }
            let mt = cg.tests.last_mut().expect("a test of the name");
            mt.langs.push(TestLang {
                lang: c.id.lang().to_owned(),
                test: c.name.clone(),
            });
            mx.tests.push(c.name.clone());
        }
        mx.test_groups.push(cg);
    }

    let decls: BTreeMap<&str, &Test> = m.tests.iter().map(|c| (c.name.as_str(), c)).collect();
    let none = Test::default();
    let sections = sections_of(m);
    let mut corpora_of: BTreeMap<&str, Vec<&Corpus>> = BTreeMap::new();
    for c in &m.corpora {
        corpora_of.entry(c.r#type.as_str()).or_default().push(c);
    }
    for &id in &ids {
        let Some(cs) = corpora_of.get(id) else {
            continue;
        };
        let mut rg = RowGroup {
            r#type: id.to_owned(),
            corpora: cs.iter().map(|c| c.name.clone()).collect(),
            reach: Vec::new(),
            inputs: Vec::new(),
        };
        for cg in &mx.test_groups {
            rg.reach.push(reach(&g, cs, cg, &decls, &none));
        }
        for c in cs {
            rg.inputs
                .extend(new_inputs(&g, c, &mx.tests, &decls, &none, &sections));
        }
        mx.rows.push(rg);
    }
    mx.expand();
    mx
}

/// The axes of a hypercase, in their order. Go: axes.
const AXES: [&str; 3] = [AXIS_VARIANTS, AXIS_PATHS, AXIS_TEST_VARIANTS];

impl Matrix {
    /// Records the axes each hypercase expands, those with more than one
    /// member, and from them those each input, each test and the matrix
    /// expand. Go: Matrix.expand.
    fn expand(&mut self) {
        // A hypercase's test, by its place in the matrix's tests: its test
        // group, and its place in it.
        let mut tests = Vec::new();
        for (gi, cg) in self.test_groups.iter().enumerate() {
            for (ti, mt) in cg.tests.iter().enumerate() {
                for _ in &mt.langs {
                    tests.push((gi, ti));
                }
            }
        }
        let mut of_test: BTreeMap<(usize, usize), BTreeSet<&str>> =
            tests.iter().map(|&at| (at, BTreeSet::new())).collect();
        let mut all = BTreeSet::new();
        let test_groups = &self.test_groups;
        for rg in &mut self.rows {
            for input in &mut rg.inputs {
                let mut of = BTreeSet::new();
                for (hi, h) in input.hypercases.iter_mut().enumerate() {
                    let (g, t) = tests[hi];
                    let members = h.members.iter().flatten().count();
                    let extent = |ax: &str| match ax {
                        AXIS_VARIANTS => members,
                        AXIS_PATHS => rg.reach[g].paths.as_ref().map_or(0, Vec::len),
                        _ => test_groups[g].tests[t].variants.len(),
                    };
                    h.expands = Vec::new();
                    for ax in AXES {
                        if extent(ax) > 1 {
                            h.expands.push(ax.to_owned());
                            of.insert(ax);
                            of_test.get_mut(&(g, t)).expect("its test").insert(ax);
                            all.insert(ax);
                        }
                    }
                }
                input.expands = in_order(&of, &[AXIS_VARIANTS, AXIS_PATHS]);
            }
        }
        for (&(g, t), set) in &of_test {
            self.test_groups[g].tests[t].expands = in_order(set, &[AXIS_TEST_VARIANTS]);
        }
        self.expands = in_order(&all, &AXES);
    }
}

/// The axes of a set among some, in their order. Go: inOrder.
fn in_order(set: &BTreeSet<&str>, some: &[&str]) -> Vec<String> {
    some.iter()
        .filter(|ax| set.contains(*ax))
        .map(|ax| (*ax).to_owned())
        .collect()
}

/// Orders a test group's tests: suites, then morphisms, by where the type
/// each makes is in morphism order, then the tests no registry lists. Go:
/// testRank.
fn test_rank(c: &Test, at: &BTreeMap<&str, usize>) -> usize {
    match c.kind.as_str() {
        SUITE => 0,
        MORPHISM => 1 + at.get(c.to.as_str()).copied().unwrap_or(0),
        _ => 1 + at.len(),
    }
}

/// The morphism graph of a model: its type nodes in morphism order, the
/// type each test consumes, and which types each reaches through
/// morphisms. Go: graph.
struct Graph {
    order: Vec<String>,
    /// Each test's type: a suite's, the type a morphism goes from. A test
    /// no registry lists has none.
    consumes: BTreeMap<String, String>,
    /// For each type, the types it reaches through morphisms, its own
    /// among them.
    reaches: BTreeMap<String, BTreeSet<String>>,
}

impl Graph {
    /// The type a test consumes, or empty for one that has none. Go:
    /// graph.consumes[test].
    fn consumes_of(&self, test: &str) -> &str {
        self.consumes.get(test).map_or("", String::as_str)
    }

    /// Whether a corpus reaches a test's type through morphisms: its type
    /// is the test's, or reaches it, or the test consumes the corpus's raw
    /// input view, or the raw input view of several corpora, which every
    /// corpus has. Go: graph.byType.
    fn by_type(&self, c: &Corpus, test: &str) -> bool {
        let t = self.consumes_of(test);
        !t.is_empty()
            && (self.reaches.get(&c.r#type).is_some_and(|r| r.contains(t))
                || t == raw_id(&c.name)
                || t == RAW_INPUT)
    }
}

/// Go: newGraph.
fn new_graph(m: &Model) -> Graph {
    let mut g = Graph {
        order: Vec::new(),
        consumes: BTreeMap::new(),
        reaches: BTreeMap::new(),
    };
    let known: BTreeSet<&str> = m.types.iter().map(|t| t.id.as_str()).collect();
    let ids: Vec<&str> = known.iter().copied().collect();
    let mut morphisms: BTreeMap<&str, Vec<&str>> = BTreeMap::new(); // a type → the types morphisms from it make
    for c in &m.tests {
        match c.kind.as_str() {
            SUITE => {
                g.consumes.insert(c.name.clone(), c.consumes.clone());
            }
            MORPHISM => {
                g.consumes.insert(c.name.clone(), c.from.clone());
                if known.contains(c.from.as_str()) && known.contains(c.to.as_str()) {
                    let tos = morphisms.entry(c.from.as_str()).or_default();
                    if !tos.contains(&c.to.as_str()) {
                        tos.push(&c.to);
                    }
                }
            }
            _ => {}
        }
    }
    let type_of: BTreeMap<&str, &str> = m
        .corpora
        .iter()
        .map(|c| (c.name.as_str(), c.r#type.as_str()))
        .collect();
    // The order walks morphisms; no morphism goes to a raw input view, so
    // each is a root, and moves after to just before its corpus type.
    let mut next: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
    let mut into: BTreeSet<&str> = BTreeSet::new();
    for (&from, tos) in &morphisms {
        let mut sorted = tos.clone();
        sorted.sort();
        next.insert(from, sorted);
        into.extend(tos.iter().copied());
    }
    // The reverse of a postorder that starts from the last root and walks
    // each type's successors last first is a topological order that keeps
    // the roots, and each type's successors, in ID order.
    let mut seen: BTreeSet<&str> = BTreeSet::new();
    let roots: Vec<&str> = ids
        .iter()
        .copied()
        .filter(|id| !into.contains(id))
        .collect();
    let mut order = walk_from(&roots, &next, &mut seen);
    order.extend(walk_from(&ids, &next, &mut seen));
    // A raw input view has no successor but its corpus type, so moving it
    // to just before the type keeps the order topological.
    let mut raw_of: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
    let mut moved: BTreeSet<&str> = BTreeSet::new();
    for t in &m.types {
        let to = type_of.get(t.corpus.as_str()).copied().unwrap_or("");
        if t.raw && known.contains(to) {
            raw_of.entry(to).or_default().push(&t.id);
            moved.insert(&t.id);
        }
    }
    for id in order {
        if !moved.contains(id) {
            if let Some(raws) = raw_of.get_mut(id) {
                raws.sort();
                g.order.extend(raws.iter().map(|r| (*r).to_owned()));
            }
            g.order.push(id.to_owned());
        }
    }

    for &id in &ids {
        let mut r = BTreeSet::new();
        visit(id, &morphisms, &mut r);
        g.reaches.insert(id.to_owned(), r);
    }
    g
}

/// The reverse of the postorder of a walk from each of `starts` that
/// `seen` doesn't have, last first, each type's successors in `next` last
/// first; `seen` gains each type walked. Go: newGraph's from.
fn walk_from<'a>(
    starts: &[&'a str],
    next: &BTreeMap<&'a str, Vec<&'a str>>,
    seen: &mut BTreeSet<&'a str>,
) -> Vec<&'a str> {
    fn walk<'a>(
        id: &'a str,
        next: &BTreeMap<&'a str, Vec<&'a str>>,
        seen: &mut BTreeSet<&'a str>,
        post: &mut Vec<&'a str>,
    ) {
        seen.insert(id);
        for &n in next.get(id).into_iter().flatten().rev() {
            if !seen.contains(n) {
                walk(n, next, seen, post);
            }
        }
        post.push(id);
    }
    let mut post = Vec::new();
    for &id in starts.iter().rev() {
        if !seen.contains(id) {
            walk(id, next, seen, &mut post);
        }
    }
    post.reverse();
    post
}

/// Adds to `r` the type `id`, and each type morphisms reach from it. Go:
/// newGraph's visit.
fn visit<'a>(id: &'a str, morphisms: &BTreeMap<&'a str, Vec<&'a str>>, r: &mut BTreeSet<String>) {
    r.insert(id.to_owned());
    for &n in morphisms.get(id).into_iter().flatten() {
        if !r.contains(n) {
            visit(n, morphisms, r);
        }
    }
}

/// What the corpora of one type reach of a test group. `none` is the zero
/// test, a test no registry lists, whose declaration `decls` lacks. Go:
/// reach.
fn reach(
    g: &Graph,
    corpora: &[&Corpus],
    cg: &TestGroup,
    decls: &BTreeMap<&str, &Test>,
    none: &Test,
) -> Reach {
    // The group's tests in each of their languages.
    let tests: Vec<&str> = cg
        .tests
        .iter()
        .flat_map(|mt| mt.langs.iter().map(|l| l.test.as_str()))
        .collect();
    let mut r = Reach::default();
    for c in corpora {
        for t in &tests {
            r.by_type = r.by_type || g.by_type(c, t);
        }
    }
    let of = |name: &str| corpora.iter().any(|c| c.name == name);
    let mut paths: Vec<Vec<String>> = Vec::new();
    for t in &tests {
        // A test no registry lists runs over no corpus.
        let decl = decls.get(t).copied().unwrap_or(none);
        let decl_corpora = &decl.corpora;
        let decl_paths = decl.paths.as_deref().unwrap_or_default();
        if decl.kind.is_empty() || !decl_corpora.iter().any(|c| of(c)) {
            continue;
        }
        // A test over the corpora that records no path from one of them
        // leaves the group's paths from them unknown.
        for c in corpora {
            if decl_corpora.contains(&c.name) && !decl_paths.iter().any(|p| p.corpus == c.name) {
                return r;
            }
        }
        for p in decl_paths {
            if !of(&p.corpus) {
                continue;
            }
            // A registry's path names only morphisms it lists, each a test
            // of the model, in the path's test's language: the registry's
            // check refuses any other.
            let morphisms: Vec<String> = p
                .morphisms
                .iter()
                .map(|l| {
                    let c = decls.get(l.as_str()).unwrap_or_else(|| {
                        panic!(
                            "view: {t}'s path from {} names {l}, which is no test of the model",
                            p.corpus
                        )
                    });
                    c.id.name().to_owned()
                })
                .collect();
            if !paths.contains(&morphisms) {
                paths.push(morphisms);
            }
        }
    }
    // Go: slices.SortFunc with slices.Compare, which Vec's Ord is.
    paths.sort();
    r.paths = Some(paths);
    r
}

/// A corpus's inputs, one for each archive, in the order of its rows. Go:
/// newInputs.
fn new_inputs(
    g: &Graph,
    corpus: &Corpus,
    tests: &[String],
    decls: &BTreeMap<&str, &Test>,
    none: &Test,
    sections: &BTreeMap<&str, BTreeMap<&str, &Section>>,
) -> Vec<Input> {
    let mut by_archive: BTreeMap<&str, Vec<&Row>> = BTreeMap::new();
    let mut order = Vec::new();
    for r in &corpus.rows {
        if !by_archive.contains_key(r.archive.as_str()) {
            order.push(r.archive.as_str());
        }
        by_archive.entry(r.archive.as_str()).or_default().push(r);
    }
    order
        .into_iter()
        .map(|a| {
            new_input(
                g,
                corpus,
                &by_archive[a],
                tests,
                decls,
                none,
                sections.get(a),
            )
        })
        .collect()
}

/// Go: newInput.
fn new_input(
    g: &Graph,
    corpus: &Corpus,
    rows: &[&Row],
    tests: &[String],
    decls: &BTreeMap<&str, &Test>,
    none: &Test,
    secs: Option<&BTreeMap<&str, &Section>>,
) -> Input {
    let first = &rows[0].id;
    let at = CaseId::new(
        first.corpus(),
        first.archive(),
        &InputId::BASE,
        &TestId::ZERO,
    );
    let mut input = Input {
        corpus: corpus.name.clone(),
        archive: rows[0].archive.clone(),
        name: first.archive().to_owned(),
        address: at.to_string(),
        ..Input::default()
    };
    let mut made: BTreeMap<&InputId, &Row> = BTreeMap::new();
    for &r in rows {
        if r.kind == PERTURBATION_VARIANT {
            made.insert(r.id.input(), r);
        }
    }
    // The rows of the variants, in the order of the input's variants: None
    // for a perturbation that made no variant.
    let mut vrows: Vec<Option<&Row>> = Vec::new();
    for &r in rows {
        if r.kind != PERTURBATION_VARIANT {
            input.variants.push(new_variant(r, secs));
            vrows.push(Some(r));
        }
    }
    let mut ids: BTreeSet<InputId> = BTreeSet::new();
    let mut owner: BTreeMap<InputId, &str> = BTreeMap::new();
    for tr in &corpus.perturbations {
        let id = InputId::perturbation(&tr.name, &tr.lang);
        ids.insert(id.clone());
        owner.insert(id, tr.owner.as_str());
    }
    ids.extend(made.keys().map(|&id| id.clone()));
    for id in ids {
        if let Some(&r) = made.get(&id) {
            input.variants.push(new_variant(r, secs));
            vrows.push(Some(r));
            continue;
        }
        let addr = CaseId::new(at.corpus(), at.archive(), &id, &TestId::ZERO);
        let mut v = Variant {
            input: addr.to_string(),
            case_id: addr,
            id: id.to_string(),
            kind: PERTURBATION_VARIANT.to_owned(),
            name: id.name().to_owned(),
            lang: id.lang().to_owned(),
            height: height(&id),
            ..Variant::default()
        };
        // Only the owner's update writes a declined section.
        let declined = secs.and_then(|s| s.get(id.section(DECLINED).to_string().as_str()));
        if let Some(d) = declined {
            v.declined = Some(Declined {
                reason: section_text(d).trim().to_owned(),
            });
        } else if !owner.get(&id).copied().unwrap_or("").is_empty() {
            v.missing = true;
        } else {
            v.unrecorded = true;
        }
        input.variants.push(v);
        vrows.push(None);
    }
    for t in tests {
        let decl = decls.get(t.as_str()).copied().unwrap_or(none);
        let h = new_hypercase(g, corpus, &input, &vrows, t, decl);
        input.hypercases.push(h);
    }
    input
}

/// The variant of an input's row, with its input view, from its archive's
/// sections, by name: the base's for an empty row. Go: newVariant.
pub(super) fn new_variant(r: &Row, secs: Option<&BTreeMap<&str, &Section>>) -> Variant {
    let input = r.id.input();
    let mut v = Variant {
        input: r.input.clone(),
        case_id: r.id.clone(),
        id: input.to_string(),
        kind: r.kind.clone(),
        name: r.name.clone(),
        lang: input.lang().to_owned(),
        height: height(input),
        ..Variant::default()
    };
    // input → path → section
    let mut own: BTreeMap<InputId, BTreeMap<String, &str>> = BTreeMap::new();
    for &name in secs.into_iter().flat_map(|s| s.keys()) {
        if let Ok(m) = parse_member(name)
            && m.top() == IN
        {
            own.entry(m.input().clone())
                .or_default()
                .insert(m.path().to_owned(), name);
        }
    }
    // Go: maps.Clone of a map that may be nil.
    let mut files = own.get(&InputId::BASE).cloned().unwrap_or_default();
    let base = files.clone();
    if !input.is_base() {
        // As a run makes a variant's view: its in/ laid over the base's,
        // then each line of its delete section, as written, removed.
        if let Some(o) = own.get(input) {
            files.extend(o.iter().map(|(p, name)| (p.clone(), *name)));
        }
        let delete = input.section(DELETE).to_string();
        let d = secs
            .and_then(|s| s.get(delete.as_str()))
            .map(|s| section_text(s))
            .unwrap_or_default();
        if !d.is_empty() {
            for line in d.strip_suffix('\n').unwrap_or(&d).split('\n') {
                files.remove(line);
            }
        }
    }
    for (p, section) in &files {
        v.files.push(InputFile {
            path: p.clone(),
            section: (*section).to_owned(),
        });
    }
    for p in base.keys() {
        if !files.contains_key(p) {
            v.deleted.push(p.clone());
        }
    }
    v
}

/// How many derivation steps an input is from its archive's base: none for
/// the base, and one for a hand-written variant or a perturbation's
/// variant, each derived from the base in one step. Go: height.
fn height(id: &InputId) -> usize {
    if id.is_base() { 0 } else { 1 }
}

/// A section's text: its bytes, decoded where the model has them as base64
/// for not being UTF-8, with each run of bytes that isn't UTF-8 shown as
/// one U+FFFD. Go: sectionText, whose runs are strings.ToValidUTF8's.
fn section_text(s: &Section) -> String {
    if !s.base64 {
        return s.data.clone();
    }
    let Some(b) = base64::decode(&s.data) else {
        // The loader writes it.
        panic!("view: a section's base64 doesn't decode: {}", s.data);
    };
    let mut out = String::with_capacity(b.len());
    let mut invalid = false;
    for chunk in b.utf8_chunks() {
        if !chunk.valid().is_empty() {
            out.push_str(chunk.valid());
            invalid = false;
        }
        if !chunk.invalid().is_empty() {
            if !invalid {
                out.push(char::REPLACEMENT_CHARACTER);
            }
            invalid = true;
        }
    }
    out
}

/// The address of the case of `test` in the input of the address `input`,
/// or the input's own for [`TestId::ZERO`]. Go: caseAddress.
pub(super) fn case_address(input: &CaseId, test: &TestId) -> String {
    CaseId::new(input.corpus(), input.archive(), input.input(), test).to_string()
}

/// Joins a standing, its reason and what the reason is about. Go:
/// mergeKey.
fn merge_key(parts: &[&str]) -> String {
    parts.join("\x00")
}

/// Go: newHypercase.
fn new_hypercase(
    g: &Graph,
    corpus: &Corpus,
    input: &Input,
    vrows: &[Option<&Row>],
    test: &str,
    decl: &Test,
) -> Hypercase {
    let mut h = Hypercase {
        test: test.to_owned(),
        ..Hypercase::default()
    };
    // A test runs over the corpora its declaration lists. A test no
    // registry lists runs over none: its corpora are those its cases and
    // gaps name.
    let over = decl.corpora.contains(&corpus.name) && !decl.kind.is_empty();
    if decl.paths.is_some() || !over {
        let paths: Vec<Path> = decl
            .paths
            .iter()
            .flatten()
            .filter(|p| p.corpus == corpus.name)
            .cloned()
            .collect();
        h.paths = (!paths.is_empty() || !over).then_some(paths);
    }
    // A perturbation's variant is its language's: no test of another
    // language runs on it, and the archive's grammar refuses a case or a gap
    // of one there.
    let own = |v: &Variant| v.kind != PERTURBATION_VARIANT || v.lang == decl.id.lang();
    // Under a test that doesn't run over the corpus, only an input whose
    // own archive has a case or a gap of it reaches it.
    let mut reached = corpus.tests.iter().any(|t| t == test);
    if reached && !over {
        reached = vrows.iter().flatten().any(|r| case_at(r, test).is_some());
    }
    if !reached {
        h.unreached = NOT_RUN.to_owned();
        h.key = merge_key(&[STAND_UNREACHED, NOT_RUN, &corpus.name]);
        if !g.consumes_of(test).is_empty() && !g.by_type(corpus, test) {
            h.unreached = BY_TYPE.to_owned();
            h.key = merge_key(&[STAND_UNREACHED, BY_TYPE, &corpus.r#type]);
        }
        for v in &input.variants {
            h.members.push(own(v).then(|| Member {
                standing: STAND_UNREACHED.to_owned(),
                key: h.key.clone(),
                ..Member::default()
            }));
        }
        return h;
    }
    let mut keys: BTreeSet<String> = BTreeSet::new(); // the keys of the members of variants that exist
    let mut whys: BTreeSet<(String, String)> = BTreeSet::new(); // and their standings and reasons
    let mut exist = 0;
    let archive = input.archive.as_str();
    for (i, v) in input.variants.iter().enumerate() {
        if !own(v) {
            if let Some(r) = vrows[i] {
                // The archive's grammar refuses it.
                assert!(
                    case_at(r, test).is_none(),
                    "view: {} has a case of {test}, a test of another language",
                    r.input
                );
            }
            h.members.push(None);
            continue;
        }
        let Some(r) = vrows[i] else {
            let mb = if let Some(d) = &v.declined {
                Member {
                    standing: STAND_DECLINED.to_owned(),
                    reason: d.reason.clone(),
                    key: merge_key(&[STAND_DECLINED, &d.reason, archive]),
                    ..Member::default()
                }
            } else if v.missing {
                Member {
                    standing: STAND_MISSING.to_owned(),
                    key: merge_key(&[STAND_MISSING, archive]),
                    ..Member::default()
                }
            } else {
                Member {
                    standing: STAND_UNRECORDED.to_owned(),
                    key: merge_key(&[STAND_UNRECORDED, archive]),
                    ..Member::default()
                }
            };
            h.members.push(Some(mb));
            continue;
        };
        exist += 1;
        let kase = case_at(r, test);
        let mb = match kase {
            Some(kase) if kase.present && kase.state == STOPPED => {
                let mut mb = Member {
                    standing: STAND_STOPPED.to_owned(),
                    reason: kase.detail.clone(),
                    key: merge_key(&[STAND_STOPPED, &kase.detail, archive]),
                    ..Member::default()
                };
                if !kase.gap.is_empty() || !kase.files.is_empty() || !kase.product.is_empty() {
                    mb.key = String::new();
                    mb.opens = true;
                }
                mb
            }
            Some(kase) if kase.present && kase.state == SKIPPED && !decl.no_probe() => {
                h.na += 1;
                Member {
                    standing: STAND_NA.to_owned(),
                    reason: kase.detail.clone(),
                    opens: true,
                    ..Member::default()
                }
            }
            Some(kase) if kase.present => {
                h.cases += 1;
                if kase.known_gap {
                    h.gaps += 1;
                } else if kase.fails {
                    h.failed += 1;
                }
                Member {
                    standing: STAND_CASE.to_owned(),
                    opens: true,
                    ..Member::default()
                }
            }
            _ => {
                let gap = kase.map(|k| plain_text(&k.gap.0)).unwrap_or_default();
                Member {
                    standing: STAND_NO_OUTCOME.to_owned(),
                    key: merge_key(&[STAND_NO_OUTCOME, &gap, archive]),
                    reason: gap,
                    ..Member::default()
                }
            }
        };
        keys.insert(mb.key.clone());
        whys.insert((mb.standing.clone(), mb.reason.clone()));
        h.members.push(Some(mb));
    }
    if h.cases == 0 && exist > 0 && keys.len() == 1 {
        h.key = keys.into_iter().next().expect("one key");
    }
    if h.cases == 0 && whys.len() == 1 {
        (h.standing, h.reason) = whys.into_iter().next().expect("one standing");
    }
    h.mark = if h.cases == 0 {
        String::new()
    } else if h.failed > 0 {
        MARK_FAILED.to_owned()
    } else if h.gaps > 0 {
        MARK_GAP.to_owned()
    } else {
        MARK_PASSED.to_owned()
    };
    h
}

/// The case of a row under a test, if the row has one. Go: caseAt.
pub(super) fn case_at<'a>(r: &'a Row, test: &str) -> Option<&'a Case> {
    r.cases.iter().find(|c| c.test == test)
}
