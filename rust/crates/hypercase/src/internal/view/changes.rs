// Ported from github.com/sdboyer/hypercase/internal/view/changes.go (14b8f25f).
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

// Go's changes.go: its types and constants, Compare and its helpers, and
// the helpers that other files share with Compare: sections_of and
// plain_text, which new_matrix uses, and rows_by_input and variant_of,
// which the stages use. Its allSections, which only the stages use, is in
// stages.rs.

use std::collections::BTreeMap;
use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};

use super::{
    Case, Hypercase, Matrix, Member, STAND_DECLINED, STAND_HYPERCASE, STAND_MISSING, STAND_NONE,
    STAND_UNRECORDED, TestLang, hypercase_address, hypercase_at, new_matrix, row_key, test_ids,
};
use super::{
    Input, MARK_FAILED, MARK_GAP, MARK_PASSED, Model, PERTURBATION_VARIANT, Problem, Rev, Row,
    Section, Segment, Type,
};
use crate::archive::{DECLINED, HypercaseId, TestId};
use crate::internal::json;

#[cfg(test)]
pub(crate) mod changes_test;

/// What changed between a base revision and the model's, the head: the
/// page's subject, where a view is asked for two revisions.
///
/// A [`Case`] changed where one of its members did: a variant whose hypercase
/// the report ranks, whose gap or declined section changed, or whose
/// standing changed where no hypercase records it. Each member's change has
/// kinds, in [`KINDS`]' order, and a mark, which says how its hypercase stands
/// at the head: [`MARK_FAILED`], [`MARK_GAP`] or [`MARK_PASSED`]. Changes
/// are ordered by significance: by mark, failed first, then by kind, in
/// [`KINDS`]' order, ties as the head's matrix orders them.
///
/// Where no archive of either revision records whether a perturbation
/// declined the base ([`STAND_UNRECORDED`](super::STAND_UNRECORDED)), the
/// perturbation's standings that made no variant count as the same.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Changes {
    pub base: Rev,
    /// The tests of both revisions, by name, as [`test_ids`] gives them.
    /// Go: tests.
    #[serde(skip)]
    pub(super) test_ids: BTreeMap<String, TestId>,
    /// The hypercases with a change, each language's part apart, by
    /// significance, ties in the head's order of row groups, inputs and
    /// tests, then those only the base has, in its.
    pub cases: Vec<CaseChange>,
    /// How many base cases have a change of each mark, an input's and a test's
    /// once, whichever of the test's languages changed, by their most
    /// significant member's mark, in [`CHANGE_MARKS`]' order, a mark with
    /// none left out.
    pub marks: Vec<MarkCount>,
    /// How many variants have a change of each kind, each once, whichever
    /// [`Case`]s it changed in, in [`KINDS`]' order, a kind with none left
    /// out.
    pub kinds: Vec<KindCount>,
    /// The variants of the head's inputs that only the base has, in the
    /// head's order of inputs, then the base's order of variants, with a
    /// perturbation that made no variant at the base among them (one that
    /// declined the base, one whose variant was missing, or one of no
    /// recorded decline) where the head has no such perturbation. A
    /// perturbation that made no variant at the head is no such variant:
    /// the head has it.
    pub gone: Vec<GoneVariant>,
    /// The inputs the base has and the head doesn't, by archive path.
    pub inputs: Vec<GoneInput>,
    /// The tests the base has and the head doesn't, by name, then language.
    pub tests: Vec<GoneTest>,
    /// The inputs the head has and the base doesn't, by archive path.
    pub new_inputs: Vec<String>,
    /// The tests the head has and the base doesn't, by name, then language.
    pub new_tests: Vec<String>,
    /// The type nodes only the base has, by ID, which the base's row groups
    /// and test groups name.
    pub types: Vec<Type>,
    /// How a page lays out the row groups: those with a change first, by
    /// significance, then the rest, in the head's order; and in each, its
    /// inputs, likewise.
    pub rows: Vec<RowOrder>,
    /// How a page lays out the groups of tests, as `rows` lays out the row
    /// groups.
    pub test_groups: Vec<TestGroupOrder>,
    /// How many inputs and tests at both revisions have no change and
    /// aren't unreached, which a page folds. One only one revision has is
    /// never counted.
    pub unchanged: Unchanged,
    /// How many inputs and tests at both revisions have no change that the
    /// change doesn't reach, as [`Unreached`] says, which a page folds.
    pub unreached: Unreached,
    /// The corpus checks whose findings changed, as the report gives them,
    /// by package, then check.
    pub findings: Vec<FindingsChange>,
    /// The problems with the corpus at the base, as the model's problems are
    /// the head's.
    pub problems: Vec<Problem>,
    /// The report's changed hypercases that the matrix doesn't show,
    /// in the report's order, so a page can show them apart.
    pub unplaced: Vec<HypercaseChange>,
}

// The kinds of a member's change, in order of significance. The first five
// are the report's ranks of a hypercase's change, by the names the report gives
// them: a member whose hypercase the report ranks takes its rank. The rest are
// changes the report ranks no hypercase on: a gap that marks the hypercase was
// added, removed or reworded; a perturbation that declined the base at both
// revisions declined it otherwise, by its declined section's bytes; and a
// standing changed that no hypercase records, as a perturbation's that is added
// or removed where it makes no variant, or that declined the base where its
// variant was missing.

/// Go: KindOutcome.
pub const KIND_OUTCOME: &str = "outcome changed";
/// Go: KindDisappeared.
pub const KIND_DISAPPEARED: &str = "disappeared";
/// Go: KindBytes.
pub const KIND_BYTES: &str = "bytes changed";
/// Go: KindRanges.
pub const KIND_RANGES: &str = "ranges changed";
/// Go: KindAppeared.
pub const KIND_APPEARED: &str = "appeared";
/// Go: KindGap.
pub const KIND_GAP: &str = "gap changed";
/// Go: KindDeclined.
pub const KIND_DECLINED: &str = "declined changed";
/// Go: KindStanding.
pub const KIND_STANDING: &str = "standing changed";

/// The kinds of a member's change, in order of significance. Go: Kinds.
pub const KINDS: [&str; 8] = [
    KIND_OUTCOME,
    KIND_DISAPPEARED,
    KIND_BYTES,
    KIND_RANGES,
    KIND_APPEARED,
    KIND_GAP,
    KIND_DECLINED,
    KIND_STANDING,
];

/// The marks of a change, in order of significance. Go: ChangeMarks.
pub const CHANGE_MARKS: [&str; 3] = [MARK_FAILED, MARK_GAP, MARK_PASSED];

/// One [`Case`]'s changes.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct CaseChange {
    pub corpus: String,
    pub archive: String,
    pub test: String,
    /// Its variants that changed: the head's, in its order, then those only
    /// the base has, in its.
    pub members: Vec<MemberChange>,
    /// Its most significant member's mark.
    pub mark: String,
    /// Its most significant member's first kind.
    pub kind: String,
    /// How many of its members are of each kind, in [`KINDS`]' order, a
    /// kind no member has left out.
    pub kinds: Vec<KindCount>,
    /// How many of its members are a hypercase at the head alone.
    pub added: usize,
    /// How many are a hypercase at the base alone.
    pub removed: usize,
    /// How many are a hypercase at both.
    pub changed: usize,
    /// How many are a hypercase at neither.
    pub other: usize,
}

/// How many members changed in one kind.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct KindCount {
    pub kind: String,
    pub n: usize,
}

/// How many base cases have a change of one mark.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct MarkCount {
    pub mark: String,
    pub n: usize,
}

/// A variant of an input that only the base has, or a perturbation only the
/// base has that made no variant there.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct GoneVariant {
    pub archive: String,
    pub input: String,
    /// Its name in its archive, as [`Variant::id`](super::Variant::id)
    /// gives it.
    #[serde(skip_serializing_if = "json::is_empty")]
    pub id: String,
    pub kind: String,
    #[serde(skip_serializing_if = "json::is_empty")]
    pub name: String,
    /// A perturbation's variant's language, as
    /// [`Variant::lang`](super::Variant::lang) gives it.
    #[serde(skip_serializing_if = "json::is_empty")]
    pub lang: String,
}

/// An input only the base has: its corpus, its archive and its name, its
/// address, as [`Input::address`](super::Input::address) gives it, its row
/// group's type at the base, and its variants there.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct GoneInput {
    pub corpus: String,
    pub archive: String,
    pub name: String,
    pub address: String,
    pub r#type: String,
    pub variants: Vec<GoneVariant>,
}

/// A test only the base has, with the type it consumes there.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct GoneTest {
    pub name: String,
    pub r#type: String,
}

/// A row group as a page lays it out.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct RowOrder {
    /// The group's type.
    pub r#type: String,
    /// The group's index among the head's matrix's row groups, or -1 for a
    /// group of inputs only the base has, of a type the head has no input
    /// of.
    pub group: i64,
    /// The group's inputs: those that changed, by significance, then the
    /// rest, in the head's order.
    pub inputs: Vec<InputOrder>,
    /// How many of `inputs` changed.
    pub changed: usize,
    /// Its most significant change's mark, or empty for a group with none.
    #[serde(skip_serializing_if = "json::is_empty")]
    pub mark: String,
    /// Its most significant change's kind, or empty for a group with none.
    #[serde(skip_serializing_if = "json::is_empty")]
    pub kind: String,
}

/// An input as a page lays it out.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct InputOrder {
    pub archive: String,
    /// An input only the base has, which [`Changes::inputs`] names.
    #[serde(skip_serializing_if = "json::is_empty")]
    pub gone: bool,
    /// An input only the head has, which [`Changes::new_inputs`] names.
    #[serde(skip_serializing_if = "json::is_empty")]
    pub new: bool,
    /// Its most significant change's mark, or empty for an input with none.
    #[serde(skip_serializing_if = "json::is_empty")]
    pub mark: String,
    /// Its most significant change's kind, or empty for an input with none.
    #[serde(skip_serializing_if = "json::is_empty")]
    pub kind: String,
    /// Its variants that changed in some [`Case`] of it, by input, by
    /// significance: each by its most significant change in any [`Case`]
    /// of the input, ties in its order of variants, then the base's order
    /// of those only the base has.
    pub variants: Vec<String>,
    /// How many variants of its rows of variants with none that changed, as
    /// [`row_key`](super::row_key) groups its variants and those only the
    /// base has, aren't unreached, which a page folds.
    pub unchanged: usize,
    /// How many variants of its rows of variants with none that changed the
    /// change doesn't reach, as [`Unreached`] says, which a page folds.
    pub unreached: usize,
}

/// A group of tests, those that consume one type, as a page lays it out.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct TestGroupOrder {
    /// The group's type.
    pub r#type: String,
    /// The group's index among the head's matrix's groups of tests, or -1
    /// for a group of tests only the base has, of a type no test of the
    /// head consumes.
    pub group: i64,
    /// The group's tests, each a name's tests in every language, as a
    /// [`MatrixTest`](super::MatrixTest) is: those that changed, by
    /// significance, then the rest, in the head's order.
    pub tests: Vec<TestOrder>,
    /// How many of `tests` changed.
    pub changed: usize,
    /// Its most significant change's mark, or empty for a group with none.
    #[serde(skip_serializing_if = "json::is_empty")]
    pub mark: String,
    /// Its most significant change's kind, or empty for a group with none.
    #[serde(skip_serializing_if = "json::is_empty")]
    pub kind: String,
}

/// A test as a page lays it out: a test of one name, in each language
/// either revision has it in.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct TestOrder {
    /// The test's name, as [`MatrixTest::name`](super::MatrixTest::name)
    /// gives it.
    pub name: String,
    /// Its test in each language, by language: the head's, as its
    /// [`MatrixTest`](super::MatrixTest) gives them, and those only the
    /// base has.
    pub langs: Vec<TestLangOrder>,
    /// A test whose every language's test only the base has, which
    /// [`Changes::tests`] names.
    #[serde(skip_serializing_if = "json::is_empty")]
    pub gone: bool,
    /// A test whose every language's test only the head has, which
    /// [`Changes::new_tests`] names.
    #[serde(skip_serializing_if = "json::is_empty")]
    pub new: bool,
    /// Its most significant change's mark, in any of its languages, or
    /// empty for a test with none.
    #[serde(skip_serializing_if = "json::is_empty")]
    pub mark: String,
    /// Its most significant change's kind, in any of its languages, or
    /// empty for a test with none.
    #[serde(skip_serializing_if = "json::is_empty")]
    pub kind: String,
}

/// A test of a [`TestOrder`] in one language.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct TestLangOrder {
    #[serde(flatten)]
    pub test_lang: TestLang,
    /// Only the base has it.
    #[serde(skip_serializing_if = "json::is_empty")]
    pub gone: bool,
    /// Only the head has it.
    #[serde(skip_serializing_if = "json::is_empty")]
    pub new: bool,
}

/// How many inputs and tests at both revisions have no change and aren't
/// unreached. A test is at both revisions where each of its languages'
/// tests is.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Unchanged {
    pub inputs: usize,
    pub tests: usize,
}

/// How many inputs and tests at both revisions have no change that the
/// change doesn't reach. A test reaches an input at a revision where their
/// [`Case`] there is reached, its `unreached` empty, in any of the test's
/// languages, and a test with a change is one with a change in any of its
/// languages. Where some [`Case`] changed, an input is unreached where no
/// test with a change reaches it at either revision, and a test where it
/// reaches no input with a change at either revision; an input's variant
/// in a row of variants with none that changed, which
/// [`InputOrder::unreached`] counts, is unreached where no test with a
/// change reaches its input at a revision that has the variant. Where no
/// [`Case`] changed, nothing is unreached: there is no change for it to be
/// outside of.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Unreached {
    pub inputs: usize,
    pub tests: usize,
}

/// One variant of a [`Case`] that changed.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct MemberChange {
    /// The variant, by [`Variant::input`](super::Variant::input).
    pub input: String,
    /// The address [`MemberChange::input`] writes out. Go: id.
    #[serde(skip)]
    pub hypercase_id: HypercaseId,
    /// Its hypercase's address, which a page opens whether the head has the
    /// hypercase or only the base does.
    pub address: String,
    /// Its kind, from whichever revision has it, the head first.
    pub kind: String,
    /// Its name, from whichever revision has it, the head first.
    #[serde(skip_serializing_if = "json::is_empty")]
    pub name: String,
    /// Its language, as [`Variant::lang`](super::Variant::lang) gives it,
    /// from whichever revision has it, the head first.
    #[serde(skip_serializing_if = "json::is_empty")]
    pub lang: String,
    /// The kinds of its change, in [`KINDS`]' order.
    pub kinds: Vec<String>,
    /// How its hypercase stands at the head, as Go's changeMark says.
    pub mark: String,
    /// Its standing at the base: one of a [`Member`](super::Member)'s
    /// standings but [`STAND_UNREACHED`](super::STAND_UNREACHED), or
    /// [`STAND_NONE`](super::STAND_NONE).
    pub from: String,
    /// Its standing at the head, as `from` is at the base.
    pub to: String,
    /// Its outcome at the base, or empty where it has none.
    pub from_outcome: String,
    /// Its outcome at the head, or empty where it has none.
    pub to_outcome: String,
    /// Its gap's text differs, between `from_gap` and `to_gap`.
    pub gap: bool,
    /// The gap's text at the base, with its links. Go: a Text that
    /// is never nil, written as a list.
    pub from_gap: Vec<Segment>,
    /// The gap's text at the head, with its links, as `from_gap`.
    pub to_gap: Vec<Segment>,
    /// The gap at the base marks a hypercase that ran nothing
    /// ([`Hypercase::misplaced`](super::Hypercase::misplaced)).
    #[serde(skip_serializing_if = "json::is_empty")]
    pub from_misplaced: bool,
    /// The gap at the head marks a hypercase that ran nothing.
    #[serde(skip_serializing_if = "json::is_empty")]
    pub to_misplaced: bool,
    /// The gap at the base marks a hypercase whose test passed
    /// ([`Hypercase::closed`](super::Hypercase::closed)).
    #[serde(skip_serializing_if = "json::is_empty")]
    pub from_closed: bool,
    /// The gap at the head marks a hypercase whose test passed.
    #[serde(skip_serializing_if = "json::is_empty")]
    pub to_closed: bool,
    /// The gap at the base is the base's `variant/*` line
    /// ([`Hypercase::shared`](super::Hypercase::shared)).
    #[serde(skip_serializing_if = "json::is_empty")]
    pub from_shared: bool,
    /// The gap at the head is the base's `variant/*` line.
    #[serde(skip_serializing_if = "json::is_empty")]
    pub to_shared: bool,
    /// Where it is a perturbation that declined the base, the reason its
    /// archive gives at the base.
    pub from_declined: String,
    /// Where it is a perturbation that declined the base, the reason its
    /// archive gives at the head.
    pub to_declined: String,
    /// It declined the base at both and its declined section's bytes
    /// differ, though the reasons, as text, can read alike.
    pub declined: bool,
    /// The report's changed files of its hypercase, where the report ranks the
    /// hypercase, each with its diff and the input lines it comes from.
    pub files: Vec<FileChange>,
    /// How its hypercase's inputs file changed, as [`HypercaseChange::inputs`] says.
    #[serde(skip_serializing_if = "json::is_empty")]
    pub inputs: String,
}

/// The report's change of one hypercase: its input and its test, its rank, as
/// [`KINDS`] names the report's ranks, and its files that changed. `inputs`
/// is how its inputs file changed, which is none of its files, as a file's
/// `how` says: added, changed or removed, or empty where it didn't.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct HypercaseChange {
    pub input: String,
    pub test: String,
    pub rank: String,
    pub files: Vec<FileChange>,
    #[serde(skip_serializing_if = "json::is_empty")]
    pub inputs: String,
}

/// One file of a hypercase that changed, as the report gives it: by its path
/// under its test's directory, or, for a file of a file morphism's
/// product, as `via/<morphism>/<path>`; with `section`, the
/// archive section that contains it at the head, or at the base for a file
/// only it has. `how` is added, changed or removed, or [`FILE_RANGES_ONLY`]
/// where the file's bytes are the same at both and its reverse map isn't.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct FileChange {
    pub path: String,
    pub section: String,
    pub how: String,
    /// The line diff from the base to the head.
    pub diff: Vec<Line>,
    /// How many of the diff's lines are only at the head.
    pub added: usize,
    /// How many of the diff's lines are only at the base.
    pub removed: usize,
    /// The diff left out a stretch it can't align, so the counts don't
    /// count the file's change.
    #[serde(skip_serializing_if = "json::is_empty")]
    pub unaligned: bool,
    /// What changed in the file's reverse map, where both revisions map it:
    /// the lines of the base's map that the head's lacks, of kind del, then
    /// those of the head's the base's lacks, of kind add.
    pub ranges: Vec<Line>,
    /// The input lines the file comes from, or `None` where the report
    /// shows none.
    pub inputs: Option<Inputs>,
}

/// How a file changed whose bytes are the same at both revisions, and whose
/// reverse map isn't. Go: FileRangesOnly.
pub const FILE_RANGES_ONLY: &str = "ranges changed";

/// A line of a diff, of a reverse map or of an excerpt, as the report's
/// page shows it: `kind` is [`LINE_ADD`] for a line only the head has,
/// [`LINE_DEL`] for one only the base has, [`LINE_CTX`] for one both have,
/// [`LINE_SKIP`] for one that stands for lines left out, and
/// [`LINE_UNALIGNED`] for one that stands for a stretch a diff can't align;
/// `text` is its text, with the line that says it has no final newline,
/// where it hasn't.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Line {
    pub kind: String,
    pub text: String,
}

/// The kind of a [`Line`] only the head has. Go: LineAdd.
pub const LINE_ADD: &str = "add";
/// The kind of a [`Line`] only the base has. Go: LineDel.
pub const LINE_DEL: &str = "del";
/// The kind of a [`Line`] both revisions have. Go: LineCtx.
pub const LINE_CTX: &str = "ctx";
/// The kind of a [`Line`] that stands for lines left out. Go: LineSkip.
pub const LINE_SKIP: &str = "skip";
/// The kind of a [`Line`] that stands for a stretch a diff can't align.
/// Go: LineUnaligned.
pub const LINE_UNALIGNED: &str = "unaligned";

/// The input lines a changed file comes from, as the report gives them.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Inputs {
    /// What each shown revision's reverse map of it states, the base's then
    /// the head's, each `None` where none of that revision's shows.
    pub maps: [Option<InputsMap>; 2],
    /// The lines its ranges point at, by section.
    pub excerpts: Vec<Excerpt>,
    /// What the report's cap on those lines leaves out, as it says it, or
    /// empty.
    pub cut: String,
}

/// What one revision's reverse map of a changed file states: `all`, that
/// the file depends on all of its hypercase's inputs, and `ranges`, that it
/// comes from some ranges, a file with neither coming from no input lines;
/// and `note`, why the map may not be what the hypercase's run gives, or empty.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct InputsMap {
    pub at: String,
    pub all: bool,
    pub ranges: bool,
    #[serde(skip_serializing_if = "json::is_empty")]
    pub note: String,
}

/// Lines of one archive section that a changed file's ranges point at, at
/// the revisions `at` names, each line of kind [`LINE_DEL`] where only the
/// base's ranges point at it, [`LINE_ADD`] where only the head's do, and
/// [`LINE_SKIP`] where it stands for lines left out. `diff`, `added`,
/// `removed` and `unaligned` are the section's line diff, where both
/// revisions have it with other bytes, on the section's last excerpt, and
/// only on the first file of a change that shows the section; `diff_at` is
/// the path of that file, on the others' excerpts. `note` says why the
/// lines may not be the ones the hypercase read, or is empty.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Excerpt {
    pub section: String,
    pub at: Vec<String>,
    pub lines: Vec<Line>,
    pub diff: Vec<Line>,
    pub added: usize,
    pub removed: usize,
    #[serde(skip_serializing_if = "json::is_empty")]
    pub unaligned: bool,
    #[serde(skip_serializing_if = "json::is_empty")]
    pub diff_at: String,
    #[serde(skip_serializing_if = "json::is_empty")]
    pub note: String,
}

/// What changed in one corpus check's findings, as the report gives it: the
/// check, by the directory of the package that registers it and its name,
/// with its description, and its findings only at the base and only at the
/// head, each as a diff shows a line.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct FindingsChange {
    pub package: String,
    pub check: String,
    /// Go: a Text that is never nil, written as a list.
    pub description: Vec<Segment>,
    pub disappeared: Vec<String>,
    pub appeared: Vec<String>,
}

/// One revision's [`Case`], its input and the model's rows and sections,
/// for [`compare`]: the input and the [`Case`] are `None` where the
/// revision has no such [`Case`]. Go: side.
#[derive(Clone, Copy)]
struct Side<'a> {
    input: Option<&'a Input>,
    kase: Option<&'a Case>,
    rows: &'a BTreeMap<&'a str, &'a Row>,
    secs: &'a BTreeMap<&'a str, BTreeMap<&'a str, &'a Section>>,
}

/// Names a hypercase: its corpus, its archive and its test. Go: Compare's
/// key.
type Key<'a> = (&'a str, &'a str, &'a str);

/// A [`Case`] a corpus reaches, and its input. Go: Compare's entry.
#[derive(Clone, Copy)]
struct Entry<'a> {
    key: Key<'a>,
    input: &'a Input,
    kase: &'a Case,
}

/// A matrix's [`Case`]s that their corpus reaches, in its order of row
/// groups, inputs and tests, as a list and by key, and its inputs, reached
/// or not, by archive. Go: Compare's collect.
#[allow(clippy::type_complexity)] // Go: collect's three results
fn collect(
    mx: &Matrix,
) -> (
    Vec<Entry<'_>>,
    BTreeMap<Key<'_>, Entry<'_>>,
    BTreeMap<&str, &Input>,
) {
    let mut list = Vec::new();
    let mut by_key = BTreeMap::new();
    let mut inputs = BTreeMap::new();
    for g in &mx.rows {
        for input in &g.inputs {
            inputs.insert(input.archive.as_str(), input);
            for kase in &input.cases {
                if !kase.unreached.is_empty() {
                    continue;
                }
                let e = Entry {
                    key: (
                        input.corpus.as_str(),
                        input.archive.as_str(),
                        kase.test.as_str(),
                    ),
                    input,
                    kase,
                };
                list.push(e);
                by_key.insert(e.key, e);
            }
        }
    }
    (list, by_key, inputs)
}

/// What changed in `head` since `base`. `hypercases` are the report's changes of
/// the hypercases between the two, which say how each hypercase's outcome and files
/// changed. A [`Case`] whose corpus doesn't reach its test has no
/// hypercase there. Go: Compare.
pub fn compare(base: &Model, head: &Model, hypercases: &[HypercaseChange]) -> Changes {
    let mut ch = Changes {
        base: base.rev.clone(),
        test_ids: test_ids(&[base, head]),
        ..Changes::default()
    };
    let (bm, hm) = (new_matrix(base), new_matrix(head));
    let (brows, hrows) = (rows_by_input(base), rows_by_input(head));
    let (bsecs, hsecs) = (sections_of(base), sections_of(head));
    let bs = Side {
        input: None,
        kase: None,
        rows: &brows,
        secs: &bsecs,
    };
    let hs = Side {
        input: None,
        kase: None,
        rows: &hrows,
        secs: &hsecs,
    };
    let mut by_hypercase = BTreeMap::new();
    for c in hypercases {
        by_hypercase.insert((c.input.as_str(), c.test.as_str()), c);
    }
    let mut placed = BTreeSet::new();
    let (blist, bkeys, binputs) = collect(&bm);
    let (hlist, hkeys, hinputs) = collect(&hm);
    let mut ra = ReachedAt {
        inputs: [&binputs, &hinputs],
        pairs: [BTreeSet::new(), BTreeSet::new()],
    };
    for (i, list) in [&blist, &hlist].into_iter().enumerate() {
        for e in list {
            ra.pairs[i].insert((e.key.1, e.key.2));
        }
    }
    // Each Case of the head, with the base's of its key, then each
    // only the base has.
    let mut sides = Vec::new();
    for e in &hlist {
        let h = Side {
            input: Some(e.input),
            kase: Some(e.kase),
            ..hs
        };
        let b = match bkeys.get(&e.key) {
            Some(be) => Side {
                input: Some(be.input),
                kase: Some(be.kase),
                ..bs
            },
            None => bs,
        };
        sides.push((e.key, b, h));
    }
    for e in &blist {
        if hkeys.contains_key(&e.key) {
            continue;
        }
        let b = Side {
            input: Some(e.input),
            kase: Some(e.kase),
            ..bs
        };
        sides.push((e.key, b, hs));
    }
    for ((corpus, archive, test), b, h) in sides {
        let mut variants: Vec<&HypercaseId> = Vec::new();
        let mut seen: BTreeSet<&str> = BTreeSet::new();
        for s in [h, b] {
            let Some(input) = s.input else {
                continue;
            };
            for v in &input.variants {
                if seen.insert(&v.input) {
                    variants.push(&v.hypercase_id);
                }
            }
        }
        let mut cc = CaseChange {
            corpus: corpus.to_owned(),
            archive: archive.to_owned(),
            test: test.to_owned(),
            ..CaseChange::default()
        };
        for c in variants {
            let id = ch.test_ids.get(test).cloned().unwrap_or_default();
            if let Some(mc) = member_change(c, test, &id, b, h, &by_hypercase) {
                placed.insert((mc.input.clone(), test));
                cc.members.push(mc);
            }
        }
        if !cc.members.is_empty() {
            cc.summarize();
            ch.cases.push(cc);
        }
    }
    for g in &hm.rows {
        for input in &g.inputs {
            let Some(bin) = binputs.get(input.archive.as_str()) else {
                ch.new_inputs.push(input.archive.clone());
                continue;
            };
            for v in &bin.variants {
                if variant_of(input, &v.input).is_none() {
                    ch.gone.push(GoneVariant {
                        archive: input.archive.clone(),
                        input: v.input.clone(),
                        id: v.id.clone(),
                        kind: v.kind.clone(),
                        name: v.name.clone(),
                        lang: v.lang.clone(),
                    });
                }
            }
        }
    }
    ch.new_inputs.sort();
    for c in hypercases {
        if !placed.contains(&(c.input.clone(), c.test.as_str())) {
            ch.unplaced.push(c.clone());
        }
    }
    for g in &bm.rows {
        for input in &g.inputs {
            if hinputs.contains_key(input.archive.as_str()) {
                continue;
            }
            let mut gi = GoneInput {
                corpus: input.corpus.clone(),
                archive: input.archive.clone(),
                name: input.name.clone(),
                address: input.address.clone(),
                r#type: g.r#type.clone(),
                variants: Vec::new(),
            };
            for v in &input.variants {
                gi.variants.push(GoneVariant {
                    archive: input.archive.clone(),
                    input: v.input.clone(),
                    id: v.id.clone(),
                    kind: v.kind.clone(),
                    name: v.name.clone(),
                    lang: v.lang.clone(),
                });
            }
            ch.inputs.push(gi);
        }
    }
    // Go: slices.SortFunc, by archive, which names one input of a matrix.
    ch.inputs.sort_by(|a, b| a.archive.cmp(&b.archive));
    let htests: BTreeSet<&str> = hm.tests.iter().map(String::as_str).collect();
    let btests: BTreeSet<&str> = bm.tests.iter().map(String::as_str).collect();
    for g in &bm.test_groups {
        for mt in &g.tests {
            for l in &mt.langs {
                if !htests.contains(l.test.as_str()) {
                    ch.tests.push(GoneTest {
                        name: l.test.clone(),
                        r#type: g.r#type.clone(),
                    });
                }
            }
        }
    }
    // Tests are by name, then language, as the matrix's are. Go:
    // slices.SortFunc, by name, which a matrix has once.
    let ids = &ch.test_ids;
    let id = |name: &str| ids.get(name).cloned().unwrap_or_default();
    ch.tests.sort_by(|a, b| id(&a.name).cmp(&id(&b.name)));
    for t in &hm.tests {
        if !btests.contains(t.as_str()) {
            ch.new_tests.push(t.clone());
        }
    }
    ch.new_tests.sort_by(|a, b| id(a).cmp(&id(b)));
    let htypes: BTreeSet<&str> = head.types.iter().map(|t| t.id.as_str()).collect();
    ch.types = base
        .types
        .iter()
        .filter(|t| !htypes.contains(t.id.as_str()))
        .cloned()
        .collect();
    ch.types.sort_by(|a, b| a.id.cmp(&b.id));
    // Go: slices.SortStableFunc, as sort_by_key is stable.
    ch.cases.sort_by_key(|x| significance(&x.mark, &x.kind));
    // Each language's test of either matrix, and its test of the matrix: the
    // head's test of its name, where the head has one, though in another group,
    // as where the test's type changed, and otherwise the base's. A matrix has
    // the tests of a name in one group, as new_matrix groups them.
    let mut of: BTreeMap<String, MatrixTestAt> = BTreeMap::new();
    let mut named: BTreeMap<&str, MatrixTestAt> = BTreeMap::new();
    for g in &hm.test_groups {
        for mt in &g.tests {
            // new_matrix groups them so.
            if let Some((typ, _)) = named.get(mt.name.as_str()) {
                panic!(
                    "view: the head's matrix has {} in the groups of {typ} and {}, though a matrix has the tests of a name in one group",
                    mt.name, g.r#type
                );
            }
            named.insert(&mt.name, (g.r#type.clone(), mt.name.clone()));
        }
    }
    for mx in [&bm, &hm] {
        for g in &mx.test_groups {
            for mt in &g.tests {
                let at = named
                    .get(mt.name.as_str())
                    .cloned()
                    .unwrap_or_else(|| (g.r#type.clone(), mt.name.clone()));
                for l in &mt.langs {
                    of.insert(l.test.clone(), at.clone());
                }
            }
        }
    }
    ch.count(&of);
    ch.layout(&hm, &ra, &of);
    ch
}

/// A test of a matrix, by its group's type and its name. Go: matrixTest.
type MatrixTestAt = (String, String);

/// Which tests reach which inputs at each revision, the base's then the
/// head's: the revision's inputs, by archive, and each pair of an archive
/// and a test whose [`Case`] is reached there. Go: reachedAt.
struct ReachedAt<'a> {
    inputs: [&'a BTreeMap<&'a str, &'a Input>; 2],
    pairs: [BTreeSet<(&'a str, &'a str)>; 2],
}

impl ReachedAt<'_> {
    /// Whether a test reaches an archive's input at either revision, or,
    /// where `variant` isn't empty, at one whose input has the variant. Go:
    /// reachedAt.reaches.
    fn reaches(&self, archive: &str, test: &str, variant: &str) -> bool {
        (0..2).any(|i| {
            self.pairs[i].contains(&(archive, test))
                && (variant.is_empty() || variant_of(self.inputs[i][archive], variant).is_some())
        })
    }
}

impl Changes {
    /// Counts the base cases with a change of each mark, each input's and
    /// test's once, by its most significant change in any of the test's
    /// languages, and the variants with a change of each kind, each once.
    /// `of` gives each language's test its test of the matrix. Go:
    /// Changes.count.
    fn count(&mut self, of: &BTreeMap<String, MatrixTestAt>) {
        let mut marks: BTreeMap<String, usize> = BTreeMap::new();
        let mut kinds: BTreeMap<&str, usize> = BTreeMap::new();
        let none = MatrixTestAt::default();
        // each base case's most significant change
        let mut best: BTreeMap<(&str, &MatrixTestAt), Rank> = BTreeMap::new();
        let mut seen = BTreeSet::new(); // a kind, an archive and a variant
        for cc in &self.cases {
            let r = significance(&cc.mark, &cc.kind);
            best.entry((&cc.archive, of.get(&cc.test).unwrap_or(&none)))
                .and_modify(|old| *old = (*old).min(r))
                .or_insert(r);
            for m in &cc.members {
                for k in &m.kinds {
                    if seen.insert((k, &cc.archive, &m.input)) {
                        *kinds.entry(k).or_default() += 1;
                    }
                }
            }
        }
        for r in best.values() {
            *marks.entry(r.words().0).or_default() += 1;
        }
        for m in CHANGE_MARKS {
            if let Some(&n) = marks.get(m) {
                self.marks.push(MarkCount {
                    mark: m.to_owned(),
                    n,
                });
            }
        }
        for k in KINDS {
            if let Some(&n) = kinds.get(k) {
                self.kinds.push(KindCount {
                    kind: k.to_owned(),
                    n,
                });
            }
        }
    }
}

/// A change's significance: its mark's place among [`CHANGE_MARKS`], then
/// its kind's among [`KINDS`], each less where more significant, and -1
/// for a mark or a kind that isn't among them, as Go's slices.Index gives.
/// Ranks order by mark, then kind, the fields' order, which the derived Ord
/// compares in, so the more significant of two is the least, Go's least.
/// Go: rank, and rank.compare.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
struct Rank {
    mark: isize,
    kind: isize,
}

/// The rank of what has no change, which ranks after every change. Go:
/// noRank.
const NO_RANK: Rank = Rank {
    mark: CHANGE_MARKS.len() as isize,
    kind: KINDS.len() as isize,
};

/// The rank of a change of a mark and a kind, or [`NO_RANK`] where the mark
/// is empty. Go: significance.
fn significance(mark: &str, kind: &str) -> Rank {
    if mark.is_empty() {
        return NO_RANK;
    }
    let index =
        |list: &[&str], s: &str| list.iter().position(|x| *x == s).map_or(-1, |i| i as isize);
    Rank {
        mark: index(&CHANGE_MARKS, mark),
        kind: index(&KINDS, kind),
    }
}

impl Rank {
    /// The rank's mark and kind, or empty for [`NO_RANK`]. A rank of a mark
    /// or a kind that isn't among them panics, as Go's index of -1 does. Go:
    /// rank.words.
    fn words(self) -> (String, String) {
        if self == NO_RANK {
            return (String::new(), String::new());
        }
        let at = |list: &[&str], i: isize| -> String {
            list[usize::try_from(i).expect("a rank's place is in its list")].to_owned()
        };
        (at(&CHANGE_MARKS, self.mark), at(&KINDS, self.kind))
    }
}

impl CaseChange {
    /// Records a [`Case`]'s most significant change, how many of its
    /// members changed in each kind, and its tally of hypercases. Go:
    /// CaseChange.summarize.
    fn summarize(&mut self) {
        let mut best = NO_RANK;
        let mut n: BTreeMap<&str, usize> = BTreeMap::new();
        for m in &self.members {
            best = best.min(significance(&m.mark, &m.kinds[0]));
            for k in &m.kinds {
                *n.entry(k).or_default() += 1;
            }
            if m.to == STAND_HYPERCASE && m.from != STAND_HYPERCASE {
                self.added += 1;
            } else if m.from == STAND_HYPERCASE && m.to != STAND_HYPERCASE {
                self.removed += 1;
            } else if m.from == STAND_HYPERCASE {
                self.changed += 1;
            } else {
                self.other += 1;
            }
        }
        (self.mark, self.kind) = best.words();
        for k in KINDS {
            if let Some(&n) = n.get(k) {
                self.kinds.push(KindCount {
                    kind: k.to_owned(),
                    n,
                });
            }
        }
    }
}

impl Changes {
    /// Orders the row groups and the groups of tests a page shows, and in each
    /// its inputs or its tests: those with a change first, each by its most
    /// significant change, ties in the head's order, those only the base has
    /// after the head's; then those with none, in the head's order. An input
    /// only the base has sits in the head's group of its type, where there is
    /// one, and otherwise in a group of its own, after the head's groups; so
    /// does a language's test only the base has, in the group of its test of
    /// the matrix, which `of` gives, as a language of that test. A test's
    /// change is its most significant in any of its languages. It also counts
    /// the inputs and the tests at both revisions with no change, and the
    /// variants of each input's rows of variants with none, each unchanged or
    /// unreached, as [`Unreached`] says. `hm` is the head's matrix, `ra` which
    /// tests reach which inputs, `of` each language's test's test of the
    /// matrix, and the [`Case`]s are in their order. Go: Changes.layout.
    fn layout(&mut self, hm: &Matrix, ra: &ReachedAt, of: &BTreeMap<String, MatrixTestAt>) {
        let mut input_rank: BTreeMap<&str, Rank> = BTreeMap::new();
        let mut test_rank: BTreeMap<&str, Rank> = BTreeMap::new();
        // an archive → its variants that changed, each with its most
        // significant change
        let mut changed: BTreeMap<&str, BTreeMap<&str, Rank>> = BTreeMap::new();
        for cc in &self.cases {
            let r = significance(&cc.mark, &cc.kind);
            input_rank
                .entry(&cc.archive)
                .and_modify(|old| *old = (*old).min(r))
                .or_insert(r);
            test_rank
                .entry(&cc.test)
                .and_modify(|old| *old = (*old).min(r))
                .or_insert(r);
            let vs = changed.entry(&cc.archive).or_default();
            for m in &cc.members {
                let r = significance(&m.mark, &m.kinds[0]);
                vs.entry(&m.input)
                    .and_modify(|old| *old = (*old).min(r))
                    .or_insert(r);
            }
        }
        let rank_of =
            |ranks: &BTreeMap<&str, Rank>, k: &str| ranks.get(k).copied().unwrap_or(NO_RANK);
        // Each variant as the layout counts it: its input, its kind, its
        // language and its name.
        type VariantAt<'v> = (&'v str, &'v str, &'v str, &'v str);
        let mut gone_of: BTreeMap<&str, Vec<VariantAt>> = BTreeMap::new();
        for v in &self.gone {
            gone_of
                .entry(&v.archive)
                .or_default()
                .push((&v.input, &v.kind, &v.lang, &v.name));
        }
        let none_changed = self.cases.is_empty();
        // The languages' tests of each test of the matrix with a change in
        // any of its languages.
        let changed_tests: BTreeSet<&MatrixTestAt> =
            test_rank.keys().filter_map(|t| of.get(*t)).collect();
        let with_change: Vec<&str> = of
            .iter()
            .filter(|(_, mt)| changed_tests.contains(mt))
            .map(|(t, _)| t.as_str())
            .collect();
        // Whether a test with a change reaches an archive's input in any of its
        // languages, or whether no Case changed. Where `v` isn't None, the
        // test reaches it at a revision that has the variant `v`, and runs on
        // it: a perturbation's variant, only in the perturbation's language.
        let reached_by = |archive: &str, v: Option<VariantAt>| {
            none_changed
                || with_change.iter().any(|t| match v {
                    None => ra.reaches(archive, t, ""),
                    Some((input, kind, lang, _)) => {
                        (kind != PERTURBATION_VARIANT
                            || self.test_ids.get(*t).is_some_and(|id| id.lang() == lang))
                            && ra.reaches(archive, t, input)
                    }
                })
        };
        // Whether a test reaches an input with a change, or whether no
        // Case changed.
        let reaches_changed =
            |test: &str| none_changed || input_rank.keys().any(|a| ra.reaches(a, test, ""));
        // An input laid out, of its variants, then those of them only the
        // base has.
        let no_variants = BTreeMap::new();
        let input_order = |archive: &str, gone: bool, variants: &[VariantAt]| {
            let mut io = InputOrder {
                archive: archive.to_owned(),
                gone,
                ..InputOrder::default()
            };
            (io.mark, io.kind) = rank_of(&input_rank, archive).words();
            let vs = changed.get(archive).unwrap_or(&no_variants);
            // Each row of variants, by its key, in the order of its first:
            // whether one of its variants changed, and how many of the rest
            // the change reaches and doesn't.
            let mut keys: Vec<String> = Vec::new();
            let mut rows: BTreeMap<String, (bool, usize, usize)> = BTreeMap::new();
            for &v in variants {
                let k = row_key(v.1, v.3);
                if !rows.contains_key(&k) {
                    keys.push(k.clone());
                }
                let r = rows.entry(k).or_default();
                if vs.contains_key(v.0) {
                    io.variants.push(v.0.to_owned());
                    r.0 = true;
                } else if reached_by(archive, Some(v)) {
                    r.1 += 1;
                } else {
                    r.2 += 1;
                }
            }
            for k in &keys {
                if let (false, reached, unreached) = rows[k] {
                    io.unchanged += reached;
                    io.unreached += unreached;
                }
            }
            // Go: slices.SortStableFunc, as sort_by_key is stable.
            io.variants.sort_by_key(|v| vs[v.as_str()]);
            io
        };

        let new_input: BTreeSet<&str> = self.new_inputs.iter().map(String::as_str).collect();
        let new_test: BTreeSet<&str> = self.new_tests.iter().map(String::as_str).collect();
        let mut unchanged = Unchanged::default();
        let mut unreached = Unreached::default();
        let mut rows: Vec<RowOrder> = Vec::new();
        let mut group: BTreeMap<&str, usize> = BTreeMap::new(); // a type → its row group's place
        for (gi, g) in hm.rows.iter().enumerate() {
            group.insert(&g.r#type, rows.len());
            let mut ro = RowOrder {
                r#type: g.r#type.clone(),
                group: gi as i64,
                ..RowOrder::default()
            };
            for input in &g.inputs {
                let mut vs: Vec<VariantAt> = input
                    .variants
                    .iter()
                    .map(|v| {
                        (
                            v.input.as_str(),
                            v.kind.as_str(),
                            v.lang.as_str(),
                            v.name.as_str(),
                        )
                    })
                    .collect();
                vs.extend(gone_of.get(input.archive.as_str()).into_iter().flatten());
                let mut io = input_order(&input.archive, false, &vs);
                io.new = new_input.contains(input.archive.as_str());
                ro.inputs.push(io);
            }
            rows.push(ro);
        }
        for gi in &self.inputs {
            let at = match group.get(gi.r#type.as_str()) {
                Some(&at) => at,
                None => {
                    group.insert(&gi.r#type, rows.len());
                    rows.push(RowOrder {
                        r#type: gi.r#type.clone(),
                        group: -1,
                        ..RowOrder::default()
                    });
                    rows.len() - 1
                }
            };
            let vs: Vec<VariantAt> = gi
                .variants
                .iter()
                .map(|v| {
                    (
                        v.input.as_str(),
                        v.kind.as_str(),
                        v.lang.as_str(),
                        v.name.as_str(),
                    )
                })
                .collect();
            rows[at].inputs.push(input_order(&gi.archive, true, &vs));
        }
        for ro in &mut rows {
            // Go: slices.SortStableFunc, as sort_by_key is stable.
            ro.inputs.sort_by_key(|x| significance(&x.mark, &x.kind));
            let mut best = NO_RANK;
            for io in &ro.inputs {
                if io.mark.is_empty() {
                    if io.gone || io.new {
                    } else if reached_by(&io.archive, None) {
                        unchanged.inputs += 1;
                    } else {
                        unreached.inputs += 1;
                    }
                    continue;
                }
                ro.changed += 1;
                best = best.min(significance(&io.mark, &io.kind));
            }
            (ro.mark, ro.kind) = best.words();
        }
        rows.sort_by_key(|x| significance(&x.mark, &x.kind));

        let mut test_groups: Vec<TestGroupOrder> = Vec::new();
        let mut cgroup: BTreeMap<&str, usize> = BTreeMap::new(); // a type → its group of tests' place
        for (gi, g) in hm.test_groups.iter().enumerate() {
            cgroup.insert(&g.r#type, test_groups.len());
            let mut tg = TestGroupOrder {
                r#type: g.r#type.clone(),
                group: gi as i64,
                ..TestGroupOrder::default()
            };
            for mt in &g.tests {
                tg.tests.push(TestOrder {
                    name: mt.name.clone(),
                    langs: mt
                        .langs
                        .iter()
                        .map(|l| TestLangOrder {
                            test_lang: l.clone(),
                            new: new_test.contains(l.test.as_str()),
                            ..TestLangOrder::default()
                        })
                        .collect(),
                    ..TestOrder::default()
                });
            }
            test_groups.push(tg);
        }
        // A test only the base has is a language of its test of the matrix, in
        // that test's group, the head's where it has one.
        for gt in &self.tests {
            let (typ, _) = &of[&gt.name];
            let at = match cgroup.get(typ.as_str()) {
                Some(&at) => at,
                None => {
                    cgroup.insert(typ, test_groups.len());
                    test_groups.push(TestGroupOrder {
                        r#type: typ.clone(),
                        group: -1,
                        ..TestGroupOrder::default()
                    });
                    test_groups.len() - 1
                }
            };
            let id = self.test_ids.get(&gt.name).cloned().unwrap_or_default();
            let tg = &mut test_groups[at];
            let i = match tg.tests.iter().position(|to| to.name == id.name()) {
                Some(i) => i,
                None => {
                    tg.tests.push(TestOrder {
                        name: id.name().to_owned(),
                        ..TestOrder::default()
                    });
                    tg.tests.len() - 1
                }
            };
            tg.tests[i].langs.push(TestLangOrder {
                test_lang: TestLang {
                    lang: id.lang().to_owned(),
                    test: gt.name.clone(),
                },
                gone: true,
                ..TestLangOrder::default()
            });
        }
        // Whether only one revision has some language of a test. Go: alone.
        let alone = |to: &TestOrder| to.langs.iter().any(|l| l.gone || l.new);
        for tg in &mut test_groups {
            for to in &mut tg.tests {
                // Go: slices.SortFunc, by language, which a test has once.
                to.langs
                    .sort_by(|a, b| a.test_lang.lang.cmp(&b.test_lang.lang));
                to.gone = to.langs.iter().all(|l| l.gone);
                to.new = to.langs.iter().all(|l| l.new);
                let best = to
                    .langs
                    .iter()
                    .map(|l| rank_of(&test_rank, &l.test_lang.test))
                    .fold(NO_RANK, Rank::min);
                (to.mark, to.kind) = best.words();
            }
            // Go: slices.SortStableFunc, as sort_by_key is stable.
            tg.tests.sort_by_key(|x| significance(&x.mark, &x.kind));
            let mut best = NO_RANK;
            for t in &tg.tests {
                if t.mark.is_empty() {
                    if alone(t) {
                    } else if t.langs.iter().any(|l| reaches_changed(&l.test_lang.test)) {
                        unchanged.tests += 1;
                    } else {
                        unreached.tests += 1;
                    }
                    continue;
                }
                tg.changed += 1;
                best = best.min(significance(&t.mark, &t.kind));
            }
            (tg.mark, tg.kind) = best.words();
        }
        test_groups.sort_by_key(|x| significance(&x.mark, &x.kind));
        self.rows = rows;
        self.test_groups = test_groups;
        self.unchanged = unchanged;
        self.unreached = unreached;
    }
}

/// Whether a standing is a perturbation's that made no variant. Go:
/// noVariant.
pub(super) fn no_variant(s: &str) -> bool {
    s == STAND_DECLINED || s == STAND_MISSING || s == STAND_UNRECORDED
}

/// A variant's standing in one side's hypercase, and its hypercase there, where
/// it has one: [`STAND_NONE`] where the hypercase has no member of it, as of
/// another language's perturbation's variant. Go: standingOf.
fn standing_of<'a>(s: Side<'a>, variant: &str, test: &str) -> (&'a str, Option<&'a Hypercase>) {
    let (Some(input), Some(kase)) = (s.input, s.kase) else {
        return (STAND_NONE, None);
    };
    let Some(mb) = variant_of(input, variant).and_then(|i| kase.members[i].as_ref()) else {
        return (STAND_NONE, None);
    };
    let standing = mb.standing.as_str();
    match s.rows.get(variant) {
        Some(row) if !no_variant(standing) => (standing, hypercase_at(row, test)),
        _ => (standing, None),
    }
}

/// The member of a variant in one side's [`Case`], which has the variant
/// and a member of it. Go: `s.kase.Members[variantOf(s.input, variant)]`.
fn member_at<'a>(s: Side<'a>, variant: &str) -> &'a Member {
    let (Some(input), Some(kase)) = (s.input, s.kase) else {
        panic!("no Case has {variant}");
    };
    let i = variant_of(input, variant)
        .unwrap_or_else(|| panic!("{} has no variant {variant}", input.archive));
    kase.members[i].as_ref().unwrap_or_else(|| {
        panic!(
            "{}'s Case of {} has no member of {variant}",
            input.archive, kase.test
        )
    })
}

/// What changed of one variant of a [`Case`], by its address `id`, or
/// `None` where nothing did, of the test of the name `test`, as the model
/// writes it, and `test_id`. `hypercases` are the report's changes, by input and
/// test. Go: memberChange.
fn member_change(
    id: &HypercaseId,
    test: &str,
    test_id: &TestId,
    b: Side,
    h: Side,
    hypercases: &BTreeMap<(&str, &str), &HypercaseChange>,
) -> Option<MemberChange> {
    let variant = id.to_string();
    let variant = variant.as_str();
    let (from, bhc) = standing_of(b, variant, test);
    let (to, hhc) = standing_of(h, variant, test);
    let mut mc = MemberChange {
        input: variant.to_owned(),
        hypercase_id: id.clone(),
        address: hypercase_address(id, test_id),
        from: from.to_owned(),
        to: to.to_owned(),
        ..MemberChange::default()
    };
    for s in [h, b] {
        let Some(input) = s.input else {
            continue;
        };
        if let Some(i) = variant_of(input, variant) {
            mc.kind = input.variants[i].kind.clone();
            mc.name = input.variants[i].name.clone();
            mc.lang = input.variants[i].lang.clone();
            break;
        }
    }
    // A gap can mark a hypercase that doesn't exist, so a hypercase's gap is
    // compared whether it is present or not.
    if let Some(c) = bhc
        && !c.gap.is_empty()
    {
        (
            mc.from_gap,
            mc.from_misplaced,
            mc.from_closed,
            mc.from_shared,
        ) = (c.gap.0.clone(), c.misplaced, c.closed, c.shared);
    }
    if let Some(c) = hhc
        && !c.gap.is_empty()
    {
        (mc.to_gap, mc.to_misplaced, mc.to_closed, mc.to_shared) =
            (c.gap.0.clone(), c.misplaced, c.closed, c.shared);
    }
    if let Some(c) = bhc
        && c.present
    {
        mc.from_outcome = c.outcome.clone();
    }
    if let Some(c) = hhc
        && c.present
    {
        mc.to_outcome = c.outcome.clone();
    }
    mc.gap = plain_text(&mc.from_gap) != plain_text(&mc.to_gap);
    if from == STAND_DECLINED {
        mc.from_declined = member_at(b, variant).reason.clone();
    }
    if to == STAND_DECLINED {
        mc.to_declined = member_at(h, variant).reason.clone();
    }
    if from == STAND_DECLINED && to == STAND_DECLINED {
        // The reasons are text, in which different bytes that aren't UTF-8
        // read alike, so the sections' bytes are compared. A section the
        // side lacks is Go's zero Section.
        fn bytes<'a>(s: Side<'a>, name: &str) -> (&'a str, bool) {
            let input = s.input.expect("a perturbation that declined has its input");
            s.secs
                .get(input.archive.as_str())
                .and_then(|secs| secs.get(name))
                .map_or(("", false), |sec| (sec.data.as_str(), sec.base64))
        }
        let name = id.input().section(DECLINED).to_string();
        mc.declined = bytes(b, &name) != bytes(h, &name);
    }
    let ranked = hypercases.get(&(variant, test));
    if let Some(hc) = ranked {
        mc.kinds.push(hc.rank.clone());
        mc.files.extend(hc.files.iter().cloned());
        mc.inputs = hc.inputs.clone();
    }
    if mc.gap {
        mc.kinds.push(KIND_GAP.to_owned());
    }
    if mc.declined {
        mc.kinds.push(KIND_DECLINED.to_owned());
    }
    // A perturbation with no recorded decline may have declined the base,
    // so against it, every standing of a perturbation that made no variant
    // is the same. One that made no variant in a Case the other
    // revision doesn't have, of an input it doesn't have or under a test it
    // doesn't reach, is no hypercase at either, so it changed no standing
    // either. One that the other revision's Case has no variant of, a
    // perturbation added or removed there, changed its standing. A standing
    // that a hypercase records changes with the hypercase, which the report ranks.
    let same = from == to
        || no_variant(from)
            && no_variant(to)
            && (from == STAND_UNRECORDED || to == STAND_UNRECORDED)
        || b.kase.is_none() && from == STAND_NONE && no_variant(to)
        || h.kase.is_none() && no_variant(from) && to == STAND_NONE;
    if !same && ranked.is_none() {
        mc.kinds.push(KIND_STANDING.to_owned());
    }
    // The kinds are pushed in KINDS' order.
    if mc.kinds.is_empty() {
        return None;
    }
    mc.mark = change_mark(to, bhc, hhc, &mc.kinds).to_owned();
    Some(mc)
}

/// The mark of a member's change. It is [`MARK_FAILED`] where the member is
/// a hypercase at the head that the run fails as committed ([`Hypercase::fails`]):
/// its test failed or panicked on it, and no gap marks it, or a gap marks
/// it and its test passed, a gap that is closed while it stays. Otherwise
/// it is [`MARK_GAP`] where a gap marks the member's hypercase, whether the hypercase
/// exists or not, at one revision and not the other, or marks it at either
/// and the change is more than the gap's words: a known gap opened or
/// moved, or a gap removed. A gap on a hypercase that ran nothing is no known
/// gap but a misplaced gap ([`Hypercase::misplaced`]), which neither fails the
/// hypercase nor makes it a known gap, so it counts as none. Otherwise it is
/// [`MARK_PASSED`]. `to` is the member's standing at the head, `bhc` and
/// `hhc` its hypercase at the base and at the head, or `None`, and `kinds` its
/// change's kinds. Go: changeMark.
fn change_mark(
    to: &str,
    bhc: Option<&Hypercase>,
    hhc: Option<&Hypercase>,
    kinds: &[String],
) -> &'static str {
    if to == STAND_HYPERCASE && hhc.is_some_and(|c| c.present && c.fails) {
        return MARK_FAILED;
    }
    let bg = bhc.is_some_and(|c| !c.gap.is_empty() && !c.misplaced);
    let hg = hhc.is_some_and(|c| !c.gap.is_empty() && !c.misplaced);
    if bg != hg || (bg || hg) && kinds.iter().any(|k| k != KIND_GAP) {
        return MARK_GAP;
    }
    MARK_PASSED
}

/// Each archive's sections that the loader didn't drop, by name, by the
/// archive's path. Go: sectionsOf.
pub(super) fn sections_of(m: &Model) -> BTreeMap<&str, BTreeMap<&str, &Section>> {
    let mut secs = BTreeMap::new();
    for a in &m.archives {
        let s = a
            .sections
            .iter()
            .filter(|sec| !sec.dropped)
            .map(|sec| (sec.name.as_str(), sec))
            .collect();
        secs.insert(a.path.as_str(), s);
    }
    secs
}

/// The rows of the model's corpora, by input. Go: rowsByInput.
pub(super) fn rows_by_input(m: &Model) -> BTreeMap<&str, &Row> {
    let mut rows = BTreeMap::new();
    for c in &m.corpora {
        for r in &c.rows {
            rows.insert(r.input.as_str(), r);
        }
    }
    rows
}

/// The index of a variant among an input's, by its input, or `None`. Go:
/// variantOf, which gives -1 for none.
pub(super) fn variant_of(input: &Input, c: &str) -> Option<usize> {
    input.variants.iter().position(|v| v.input == c)
}

/// The text of a run of segments, less its links. Go: plainText.
pub(super) fn plain_text(t: &[Segment]) -> String {
    t.iter().map(|seg| seg.text.as_str()).collect()
}
