// Ported from github.com/sdboyer/hypercase/internal/view/todo.go (47c280d9).
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

// The types and constants of Go's todo.go. AddTodo and its helpers are not
// ported yet.

use serde::{Deserialize, Serialize};

use super::{
    CaseChange, FindingsChange, KIND_APPEARED, KIND_BYTES, KIND_DECLINED, KIND_DISAPPEARED,
    KIND_GAP, KIND_OUTCOME, KIND_RANGES, KIND_STANDING, Problem, STAND_MISSING, STAND_NO_OUTCOME,
    Segment,
};
use crate::internal::json;

/// What a person has to do about the revision, or, given changes, about
/// the change: the lists a page shows a switch away from its matrix, in
/// the order a person takes them up, each one only where it has something
/// in it. A case is in one list at most, the first of these that takes it:
///
///   - [`TODO_FAILED`], [`TODO_CLOSED`], [`TODO_MISPLACED`] and
///     [`TODO_NO_OUTCOME`], which the run fails or refuses, or an update
///     has yet to write, whatever changed, [`TODO_NO_OUTCOME`]'s missing
///     variant taking every change of its variant, under each test;
///   - [`TODO_APPROVE`], given changes: every other case that changed;
///   - [`TODO_GAPS`]: every other known gap.
///
/// No list has a member of a hypercase whose corpus doesn't reach its test
/// ([`STAND_UNREACHED`](super::STAND_UNREACHED)), which the matrix counts
/// in none. A page shows them in `lists`' order, which puts
/// [`TODO_APPROVE`] first.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Todo {
    pub lists: Vec<TodoList>,
}

/// Given changes, the cases that changed and that no list before it in the
/// order of taking takes: those whose outputs are new, changed or removed,
/// which a person approves against what their test received, then those
/// with a change no output records. Its groups are the kinds of change, in
/// [`TODO_KINDS`]' order. Go: TodoApprove.
pub const TODO_APPROVE: &str = "approve";
/// Given changes, the report's changes of cases in no hypercase
/// ([`Changes::unplaced`](super::Changes::unplaced)), which a page opens
/// no case of. Go: TodoUnplaced.
pub const TODO_UNPLACED: &str = "unplaced";
/// Given changes, the corpus checks whose findings changed, which a person
/// approves as a case's outputs. Go: TodoFindings.
pub const TODO_FINDINGS: &str = "findings";
/// The cases the run fails as committed
/// ([`Case::fails`](super::Case::fails)) but the closed gaps: grouped by
/// their outcome's state, failed, panicked, or skipped under a test with no
/// probe. Go: TodoFailed.
pub const TODO_FAILED: &str = "failed";
/// The cases a gaps line marks whose test passed
/// ([`Case::closed`](super::Case::closed)): a gap that is closed, which the
/// run fails until the line goes. Go: TodoClosed.
pub const TODO_CLOSED: &str = "closed";
/// The cases a gaps line marks that ran nothing
/// ([`Case::misplaced`](super::Case::misplaced)), which the run refuses.
/// Go: TodoMisplaced.
pub const TODO_MISPLACED: &str = "misplaced";
/// What an update has yet to write: the cases with no outcome under a test
/// their corpus reaches ([`STAND_NO_OUTCOME`]), grouped apart from the
/// perturbations whose variant is missing ([`STAND_MISSING`]), each once,
/// with no test. Go: TodoNoOutcome.
pub const TODO_NO_OUTCOME: &str = "nooutcome";
/// What the loader found that it can't show as it is, at the head, but for
/// the misplaced gaps lines [`TODO_MISPLACED`] shows. Go: TodoProblems.
pub const TODO_PROBLEMS: &str = "problems";
/// The known gaps no list before it takes, grouped by the issue each gaps
/// line names. Go: TodoGaps.
pub const TODO_GAPS: &str = "gaps";

/// The kinds of change, as [`TODO_APPROVE`] groups its cases: the new cases
/// first, then those whose outputs changed, those removed, and those with a
/// change no output records. Go: TodoKinds.
pub const TODO_KINDS: [&str; 8] = [
    KIND_APPEARED,
    KIND_OUTCOME,
    KIND_BYTES,
    KIND_RANGES,
    KIND_DISAPPEARED,
    KIND_GAP,
    KIND_DECLINED,
    KIND_STANDING,
];

/// The group of [`TODO_NO_OUTCOME`] of the cases with no outcome. Go:
/// TodoGroupNoOutcome.
pub const TODO_GROUP_NO_OUTCOME: &str = STAND_NO_OUTCOME;
/// The group of [`TODO_NO_OUTCOME`] of the missing variants. Go:
/// TodoGroupMissing.
pub const TODO_GROUP_MISSING: &str = STAND_MISSING;

/// One list of a [`Todo`]. A list of cases has its cases in `groups`;
/// [`TODO_PROBLEMS`] has `problems` instead, [`TODO_FINDINGS`] `findings`,
/// and [`TODO_UNPLACED`] `unplaced`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct TodoList {
    pub kind: String,
    /// How many items the list has: its cases, its problems, its checks or
    /// its changes.
    pub n: usize,
    #[serde(skip_serializing_if = "json::is_empty")]
    pub groups: Vec<TodoGroup>,
    #[serde(skip_serializing_if = "json::is_empty")]
    pub problems: Vec<Problem>,
    #[serde(skip_serializing_if = "json::is_empty")]
    pub findings: Vec<FindingsChange>,
    #[serde(skip_serializing_if = "json::is_empty")]
    pub unplaced: Vec<CaseChange>,
}

/// Cases of one list that share what the list groups them by, in the
/// head's matrix's order, or, in [`TODO_APPROVE`], in the order of the
/// changes' hypercases.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct TodoGroup {
    /// The group's kind: in [`TODO_APPROVE`], its cases' kind of change; in
    /// [`TODO_FAILED`], their outcome's state; in [`TODO_NO_OUTCOME`],
    /// [`TODO_GROUP_NO_OUTCOME`] or [`TODO_GROUP_MISSING`]; and empty in any
    /// other list.
    #[serde(skip_serializing_if = "json::is_empty")]
    pub kind: String,
    /// In [`TODO_GAPS`], the issue the group's gaps lines name: the first
    /// link of each line's text. It is `None` for the group of lines that
    /// link to none, which comes last, and in any other list.
    #[serde(skip_serializing_if = "json::is_empty")]
    pub issue: Option<Segment>,
    pub cases: Vec<TodoCase>,
}

/// One case of a to-do list, or, in [`TODO_NO_OUTCOME`]'s group
/// [`TODO_GROUP_MISSING`], one perturbation's missing variant.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct TodoCase {
    /// Its archive's path.
    pub archive: String,
    /// The archive's input's name, its base's
    /// [`Row::input`](super::Row::input).
    pub name: String,
    /// Its variant, by [`Row::input`](super::Row::input).
    pub input: String,
    /// The variant's kind, from whichever revision has it, the head first.
    pub kind: String,
    /// The variant's name, from whichever revision has it, the head first.
    #[serde(skip_serializing_if = "json::is_empty")]
    pub variant: String,
    /// Its test, or empty for a missing variant, and for a change of a
    /// perturbation that made no variant at either revision, whose `tests`
    /// are the tests whose hypercases it changed in with its kind of
    /// change, in the changes' order: the change is the variant's, the same
    /// under each, so it is one item for each kind of change.
    #[serde(skip_serializing_if = "json::is_empty")]
    pub test: String,
    #[serde(skip_serializing_if = "json::is_empty")]
    pub tests: Vec<String>,
    /// The case's address, as [`Case::address`](super::Case::address) names
    /// it, where a page opens it: where its member opens
    /// ([`Member::opens`](super::Member::opens)), or, in [`TODO_APPROVE`],
    /// where it changed. It is empty where none does, as for a missing
    /// variant and a case with no outcome.
    #[serde(skip_serializing_if = "json::is_empty")]
    pub address: String,
    /// Names the item uniquely in the [`Todo`], for a page to keep what it
    /// shows of it by: its address, or, where it has none, its list's kind,
    /// its group's kind, its input and its test.
    pub key: String,
    /// The stage, by ID, a page's handle opens the case at on the left: its
    /// test's immediate input, what its test received, the stage just
    /// before the test's first on the case's first path. Empty where the
    /// head has no stages of the case.
    #[serde(skip_serializing_if = "json::is_empty")]
    pub l: String,
    /// The stage, by ID, a page's handle opens the case at on the right: its
    /// output, the test's stage that has the first of its files that
    /// changed since the base, or else the test's last: a file lift's own
    /// files, after its product. Empty where the head has no stages of the
    /// case.
    #[serde(skip_serializing_if = "json::is_empty")]
    pub r: String,
    /// The address of the case a page opens before it, in the order of the
    /// lists a page shows, then of their groups and cases, or empty at the
    /// start.
    #[serde(skip_serializing_if = "json::is_empty")]
    pub prev: String,
    /// The address of the case a page opens after it, as `prev`, or empty at
    /// the end.
    #[serde(skip_serializing_if = "json::is_empty")]
    pub next: String,
    /// Its standing in its hypercase at the head, as
    /// [`Member::standing`](super::Member::standing) gives it, or
    /// [`STAND_NONE`](super::STAND_NONE) where the head lacks the case's
    /// variant or its hypercase.
    pub standing: String,
    /// In [`TODO_MISPLACED`], where its gaps line is, as the loader's
    /// problem names it.
    #[serde(skip_serializing_if = "json::is_empty")]
    pub r#where: String,
    /// In [`TODO_CLOSED`] and [`TODO_MISPLACED`], the issue its gaps line
    /// names, the first link of its text, or `None` where it links to none.
    #[serde(skip_serializing_if = "json::is_empty")]
    pub issue: Option<Segment>,
}
