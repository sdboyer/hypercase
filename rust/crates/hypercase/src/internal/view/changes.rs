// Ported from github.com/sdboyer/hypercase/internal/view/changes.go (47c280d9).
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

// The types and constants of Go's changes.go, and the helpers that other
// files share with Compare: sections_of and plain_text, which new_matrix
// uses, and rows_by_input and variant_of, which the stages use. Compare and
// the rest of its helpers are not ported yet.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use super::{
    Input, MARK_FAILED, MARK_GAP, MARK_PASSED, Model, Problem, Rev, Row, Section, Segment,
};
use crate::internal::json;

/// What changed between a base revision and the model's, the head: the
/// page's subject, where a view is asked for two revisions.
///
/// A hypercase changed where one of its members did: a variant whose case
/// the report ranks, whose gaps line or declined section changed, or whose
/// standing changed where no case records it. Each member's change has
/// kinds, in [`KINDS`]' order, and a mark, which says how its case stands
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
    /// The hypercases with a change, by significance, ties in the head's
    /// order of row groups, inputs and tests, then those only the base
    /// has, in its.
    pub hypercases: Vec<HypercaseChange>,
    /// How many hypercases have a change of each mark, their most
    /// significant member's, in [`CHANGE_MARKS`]' order, a mark with none
    /// left out.
    pub marks: Vec<MarkCount>,
    /// How many variants have a change of each kind, each once, whichever
    /// hypercases it changed in, in [`KINDS`]' order, a kind with none left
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
    /// The tests the base has and the head doesn't, by name.
    pub tests: Vec<GoneTest>,
    /// The inputs the head has and the base doesn't, by archive path.
    pub new_inputs: Vec<String>,
    /// The tests the head has and the base doesn't, by name.
    pub new_tests: Vec<String>,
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
    /// What the loader found at the base that it can't show as it is, as
    /// the model's problems are the head's.
    pub problems: Vec<Problem>,
    /// The report's changes of cases in no hypercase, in the report's
    /// order, so a page can show them apart.
    pub unplaced: Vec<CaseChange>,
}

// The kinds of a member's change, in order of significance. The first five
// are the report's ranks of a case's change, by the names the report gives
// them: a member whose case the report ranks takes its rank. The rest are
// changes the report ranks no case on: a gaps line that marks the case was
// added, removed or reworded; a perturbation that declined the base at both
// revisions declined it otherwise, by its declined section's bytes; and a
// standing changed that no case records, as a perturbation's that is added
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
pub const KIND_GAP: &str = "gaps line changed";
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

/// One hypercase's changes.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct HypercaseChange {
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
    /// How many of its members are a case at the head alone.
    pub added: usize,
    /// How many are a case at the base alone.
    pub removed: usize,
    /// How many are a case at both.
    pub changed: usize,
    /// How many are a case at neither.
    pub other: usize,
}

/// How many members changed in one kind.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct KindCount {
    pub kind: String,
    pub n: usize,
}

/// How many hypercases have a change of one mark.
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
    pub kind: String,
    #[serde(skip_serializing_if = "json::is_empty")]
    pub name: String,
}

/// An input only the base has: its corpus, its archive and its name, its
/// row group's type at the base, and its variants there.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct GoneInput {
    pub corpus: String,
    pub archive: String,
    pub name: String,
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
    /// Its variants that changed in some hypercase of it, by case, by
    /// significance: each by its most significant change in any hypercase
    /// of the input, ties in its order of variants, then the base's order
    /// of those only the base has.
    pub variants: Vec<String>,
    /// How many of its other variants, those only the base has among them,
    /// aren't unreached, which a page folds.
    pub unchanged: usize,
    /// How many of its other variants the change doesn't reach, as
    /// [`Unreached`] says, which a page folds.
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
    /// The group's tests: those that changed, by significance, then the
    /// rest, in the head's order.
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

/// A test as a page lays it out.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct TestOrder {
    pub name: String,
    /// A test only the base has, which [`Changes::tests`] names.
    #[serde(skip_serializing_if = "json::is_empty")]
    pub gone: bool,
    /// A test only the head has, which [`Changes::new_tests`] names.
    #[serde(skip_serializing_if = "json::is_empty")]
    pub new: bool,
    /// Its most significant change's mark, or empty for a test with none.
    #[serde(skip_serializing_if = "json::is_empty")]
    pub mark: String,
    /// Its most significant change's kind, or empty for a test with none.
    #[serde(skip_serializing_if = "json::is_empty")]
    pub kind: String,
}

/// How many inputs and tests at both revisions have no change and aren't
/// unreached.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Unchanged {
    pub inputs: usize,
    pub tests: usize,
}

/// How many inputs and tests at both revisions have no change that the
/// change doesn't reach. A test reaches an input at a revision where their
/// hypercase there is reached, its `unreached` empty. Where some hypercase
/// changed, an input is unreached where no test with a change reaches it at
/// either revision, and a test where it reaches no input with a change at
/// either revision; an input's variant with no change, which
/// [`InputOrder::unreached`] counts, is unreached where no test with a
/// change reaches its input at a revision that has the variant. Where no
/// hypercase changed, nothing is unreached: there is no change for it to be
/// outside of.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Unreached {
    pub inputs: usize,
    pub tests: usize,
}

/// One variant of a hypercase that changed.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct MemberChange {
    /// The variant, by [`Variant::input`](super::Variant::input).
    pub input: String,
    /// Its kind, from whichever revision has it, the head first.
    pub kind: String,
    /// Its name, from whichever revision has it, the head first.
    #[serde(skip_serializing_if = "json::is_empty")]
    pub name: String,
    /// The kinds of its change, in [`KINDS`]' order.
    pub kinds: Vec<String>,
    /// How its case stands at the head, as Go's changeMark says.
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
    /// Its gaps line's text differs, between `from_gap` and `to_gap`.
    pub gap: bool,
    /// The gaps line's text at the base, with its links. Go: a Text that
    /// is never nil, written as a list.
    pub from_gap: Vec<Segment>,
    /// The gaps line's text at the head, with its links, as `from_gap`.
    pub to_gap: Vec<Segment>,
    /// The gaps line at the base marks a case that ran nothing
    /// ([`Case::misplaced`](super::Case::misplaced)).
    #[serde(skip_serializing_if = "json::is_empty")]
    pub from_misplaced: bool,
    /// The gaps line at the head marks a case that ran nothing.
    #[serde(skip_serializing_if = "json::is_empty")]
    pub to_misplaced: bool,
    /// The gaps line at the base marks a case whose test passed
    /// ([`Case::closed`](super::Case::closed)).
    #[serde(skip_serializing_if = "json::is_empty")]
    pub from_closed: bool,
    /// The gaps line at the head marks a case whose test passed.
    #[serde(skip_serializing_if = "json::is_empty")]
    pub to_closed: bool,
    /// The gaps line at the base is the base's `variant/*` line
    /// ([`Case::shared`](super::Case::shared)).
    #[serde(skip_serializing_if = "json::is_empty")]
    pub from_shared: bool,
    /// The gaps line at the head is the base's `variant/*` line.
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
    /// The report's changed files of its case, where the report ranks the
    /// case, each with its diff and the input lines it comes from.
    pub files: Vec<FileChange>,
    /// How its case's inputs file changed, as [`CaseChange::inputs`] says.
    #[serde(skip_serializing_if = "json::is_empty")]
    pub inputs: String,
}

/// The report's change of one case: its input and its test, its rank, as
/// [`KINDS`] names the report's ranks, and its files that changed. `inputs`
/// is how its inputs file changed, which is none of its files, as a file's
/// `how` says: added, changed or removed, or empty where it didn't.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct CaseChange {
    pub input: String,
    pub test: String,
    pub rank: String,
    pub files: Vec<FileChange>,
    #[serde(skip_serializing_if = "json::is_empty")]
    pub inputs: String,
}

/// One file of a case that changed, as the report gives it: by its path
/// under its test's directory, or, for a file of a file lift's product, as
/// `via/<lift>/<path>`; with `section`, the archive section that contains
/// it at the head, or at the base for a file only it has. `how` is added,
/// changed or removed, or [`FILE_RANGES_ONLY`] where the file's bytes are
/// the same at both and its reverse map isn't.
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
/// the file depends on all of its case's inputs, and `ranges`, that it
/// comes from some ranges, a file with neither coming from no input lines;
/// and `note`, why the map may not be what the case's run gives, or empty.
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
/// lines may not be the ones the case read, or is empty.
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
