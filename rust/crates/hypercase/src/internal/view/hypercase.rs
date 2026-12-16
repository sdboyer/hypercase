// Ported from github.com/sdboyer/hypercase/internal/view/hypercase.go (47c280d9).
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

use serde::{Deserialize, Serialize};

use super::Path;
use crate::internal::json;

/// The revision's hypercases, laid out as a page shows them. Down its side
/// are inputs, archives' bases, grouped by their corpus's type, in row
/// groups; across its top are tests, every suite and lift, grouped by the
/// type each consumes, in test groups. Both kinds of group are in lift
/// order, so each chain of lifts stays together.
///
/// Where an input meets a test is a hypercase: the cases the test ran on
/// the input's variants. A hypercase has only its own cases. Each of its
/// axes is in the matrix with every member: the input's variants, the base
/// included, with the perturbations that declined the base, down the side;
/// the test's variants across the top; and the paths from the input's type
/// to the test's, for each pair of a row group and a test group. A member
/// that is no case of the hypercase stands in it with a reason: stopped,
/// where lifting stopped at a lift on the path, skipped by the test's
/// probe, declined, missing, with no variant and no recorded decline, or
/// with no outcome.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Matrix {
    /// Every type node in lift order: a topological order of the lift
    /// graph, depth first from each type no lift reaches, by ID, so each
    /// chain of lifts stays together. The raw input view of a corpus comes
    /// just before its corpus type. On a cycle of lifts, which a run refuses
    /// but a registry can record, the types no walk from such a type
    /// reaches come last, in the reverse of a postorder walk from each in
    /// turn, last ID first. A lift that two registries claim has no types
    /// in the model, so the graph has no edge of it.
    pub order: Vec<String>,
    /// The test groups: one for each type some test consumes, in lift
    /// order, then one whose type is empty for the tests whose type the
    /// model doesn't know: a test no registry lists, or one two claim.
    pub test_groups: Vec<TestGroup>,
    /// The groups' tests, in their order: every test some corpus reaches,
    /// each once.
    pub tests: Vec<String>,
    /// The row groups: one for each corpus type, in lift order, then one
    /// whose type is empty for the corpora with no type.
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

/// The tests that consume one type: its suites, by name, then the lifts
/// from it, by where the type each makes is in lift order, then by name.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct TestGroup {
    pub r#type: String,
    pub tests: Vec<MatrixTest>,
}

/// One test of the matrix, with its variant axis.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct MatrixTest {
    pub name: String,
    /// The test's variants, by name. No registry or archive records a
    /// mutant, so each test has one: its base, the test itself, named as
    /// the test is.
    pub variants: Vec<String>,
    /// [`AXIS_TEST_VARIANTS`] where some hypercase of the test expands its
    /// variants, and empty otherwise, as for every test while each has one
    /// variant.
    pub expands: Vec<String>,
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
    /// The row group's type is the test group's, or a chain of lifts goes
    /// from the one to the other, or the test group's is the raw input view
    /// of one of the row group's corpora; or a test two registries claim,
    /// which may be a lift, runs over one of the corpora, so what lies past
    /// it isn't known.
    pub by_type: bool,
    /// The distinct paths of lifts that the test group's tests record from
    /// the row group's corpora, each nearest the tests first, sorted: none
    /// where no test of the group runs over any of the corpora, and `None`
    /// where one that does records no path from one it runs over, as a test
    /// two registries claim doesn't, whose paths the model leaves out. A
    /// path from a test's own type has no lifts.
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
    /// The input's variant axis: the base, then its hand-written variants,
    /// in the corpus's row order, then the corpus type's perturbations, by
    /// name, each the variant it made, or the perturbation's having
    /// declined the base, or its variant's missing. A perturbation's variant
    /// that no corpus type lists, which the loader names a problem, is
    /// among them, by name.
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
    /// [`BASE`], [`HAND_VARIANT`](super::HAND_VARIANT) or
    /// [`PERTURBATION_VARIANT`].
    pub kind: String,
    /// A variant's name.
    #[serde(skip_serializing_if = "json::is_empty")]
    pub name: String,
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

/// A perturbation that made no variant of a base.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Declined {
    /// The text of the archive's `perturbation/<name>/declined` section,
    /// trimmed: the probe's reason, or that the base states a flaw the
    /// perturbation neither gives nor keeps.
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

/// Why a corpus doesn't reach a test: a test whose type no chain of lifts
/// reaches from the corpus's. Go: ByType.
pub const BY_TYPE: &str = "type";
/// Why a corpus doesn't reach a test: a test whose type the corpus's
/// reaches, or may reach past a test two registries claim, or whose type
/// the model doesn't know, as for a test no registry lists or two claim,
/// and that doesn't run over the corpus. Under a test that doesn't run over
/// the corpus, an input whose own archive has a case, or a gaps line, of
/// the test is reached, with no outcome where the case doesn't exist, and
/// the corpus's other inputs aren't. Go: NotRun.
pub const NOT_RUN: &str = "corpus";

/// The mark of a hypercase with a case the run fails as committed
/// ([`Case::fails`]): its test failed or panicked on it, and no gaps line
/// marks it; its outcome says skipped under a test with no probe, whether
/// or not a gaps line marks it; or a gaps line marks it and its test
/// passed, a gap that is closed. Go: MarkFailed.
pub const MARK_FAILED: &str = "failed";
/// The mark of a hypercase with no such case and some known gap: a case
/// whose test fails and that a gaps line marks. Go: MarkGap.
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
/// The standing of a variant where lifting stopped: a lift on the path had
/// no product for it, so no input of its reaches the test. Go:
/// StandStopped.
pub const STAND_STOPPED: &str = "stopped";
/// The standing of a variant with no outcome under a test the corpus
/// reaches: an update has yet to write its case, as for a variant or a test
/// added since or an archive strip stripped; or the test is one no registry
/// lists, or a gaps line marks a case that doesn't exist. Go:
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
    /// The lifts the test's input passes through from the input's corpus,
    /// as the test's paths give them, nearest the test first: none where
    /// the test doesn't run over the corpus, and `None` where it does and
    /// records no path from it, as a test no registry alone declares
    /// doesn't, whose paths the model leaves out.
    pub paths: Option<Vec<Path>>,
    /// Each variant's standing in the hypercase, in the order of the
    /// input's variants, under the test's one variant.
    pub members: Vec<Member>,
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
    /// standing every variant that exists has, when they all have the same
    /// standing and reason, which a page words the hypercase by; otherwise
    /// empty.
    #[serde(skip_serializing_if = "json::is_empty")]
    pub standing: String,
    /// The reason that goes with `standing`, as `standing` says.
    #[serde(skip_serializing_if = "json::is_empty")]
    pub reason: String,
    /// The hypercase's merge key, as [`Member::key`] is a member's: where
    /// it has no case, the key every variant that exists has, when they all
    /// have the same one; otherwise empty. So a hypercase whose variants a
    /// page opens has none, though it may have a standing.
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
    /// The lift lifting stopped at, the reason the test's probe skipped it,
    /// the reason the perturbation declined the base, as its
    /// [`Variant::declined`] gives it, or, for a variant with no outcome,
    /// the text of the gaps line that marks the case, if one does.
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
    /// test's probe skipped, and a stopped one whose case a gaps line marks
    /// or has files, which nothing else shows.
    #[serde(skip_serializing_if = "json::is_empty")]
    pub opens: bool,
}
