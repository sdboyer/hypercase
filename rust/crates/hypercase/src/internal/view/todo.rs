// Ported from github.com/sdboyer/hypercase/internal/view/todo.go (14b8f25f).
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

use std::cmp::Ordering;
use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

use super::{
    CaseChange, FindingsChange, HypercaseChange, Input, KIND_APPEARED, KIND_BYTES, KIND_DECLINED,
    KIND_DISAPPEARED, KIND_GAP, KIND_OUTCOME, KIND_RANGES, KIND_STANDING, Member, MemberChange,
    Model, Problem, Row, STAND_MISSING, STAND_NO_OUTCOME, STAND_NONE, STAND_UNREACHED, Segment,
    Text, hypercase_address, hypercase_at, no_variant, own_stage, rows_by_input, test_ids,
};
use crate::archive::{FAILED, HypercaseId, PANICKED, SKIPPED, TestId};
use crate::internal::json;

#[cfg(test)]
mod todo_test;

/// What a person has to do about the revision, or, given changes, about
/// the change: the lists a page shows a switch away from its matrix, in
/// the order a person takes them up, each one only where it has something
/// in it. A hypercase is in one list at most, the first of these that takes it:
///
///   - [`TODO_FAILED`], [`TODO_CLOSED`], [`TODO_MISPLACED`] and
///     [`TODO_NO_OUTCOME`], which the run fails or refuses, or an update
///     has yet to write, whatever changed, [`TODO_NO_OUTCOME`]'s missing
///     variant taking every change of its variant, under each test;
///   - [`TODO_APPROVE`], given changes: every other hypercase that changed;
///   - [`TODO_GAPS`]: every other known gap.
///
/// No list has a member of a [`Case`](super::Case) whose corpus doesn't reach its test
/// ([`STAND_UNREACHED`](super::STAND_UNREACHED)), which the matrix counts
/// in none. A page shows them in `lists`' order, which puts
/// [`TODO_APPROVE`] first.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Todo {
    pub lists: Vec<TodoList>,
}

/// Given changes, the hypercases that changed and that no list before it in the
/// order of taking takes: those whose outputs are new, changed or removed,
/// which a person approves against what their test received, then those
/// with a change no output records. Its groups are the kinds of change, in
/// [`TODO_KINDS`]' order. Go: TodoApprove.
pub const TODO_APPROVE: &str = "approve";
/// Given changes, the report's changed hypercases that the matrix
/// doesn't show ([`Changes::unplaced`](super::Changes::unplaced)), none
/// of which a page opens. Go: TodoUnplaced.
pub const TODO_UNPLACED: &str = "unplaced";
/// Given changes, the corpus checks whose findings changed, which a person
/// approves as a hypercase's outputs. Go: TodoFindings.
pub const TODO_FINDINGS: &str = "findings";
/// The hypercases the run fails as committed
/// ([`Hypercase::fails`](super::Hypercase::fails)) but the closed gaps: grouped by
/// their outcome's state, failed, panicked, or skipped under a test with no
/// probe. Go: TodoFailed.
pub const TODO_FAILED: &str = "failed";
/// The hypercases a gap marks whose test passed
/// ([`Hypercase::closed`](super::Hypercase::closed)), and the perturbations' variants
/// a gap marks that are the same as the other languages'
/// ([`Row::gap_closed`]), each with no test: a gap that is closed, which
/// the run fails until the gap is removed. Go: TodoClosed.
pub const TODO_CLOSED: &str = "closed";
/// The hypercases a gap marks that ran nothing
/// ([`Hypercase::misplaced`](super::Hypercase::misplaced)), which the run refuses.
/// Go: TodoMisplaced.
pub const TODO_MISPLACED: &str = "misplaced";
/// What an update has yet to write: the hypercases with no outcome under a test
/// their corpus reaches ([`STAND_NO_OUTCOME`]), grouped apart from the
/// perturbations whose variant is missing ([`STAND_MISSING`]), each once,
/// with no test. Go: TodoNoOutcome.
pub const TODO_NO_OUTCOME: &str = "nooutcome";
/// The problems with the corpus at the head, but for the misplaced gaps
/// [`TODO_MISPLACED`] shows. Go: TodoProblems.
pub const TODO_PROBLEMS: &str = "problems";
/// The known gaps no list before it takes, those that mark a
/// perturbation's variant itself each with no test, grouped by the issue
/// each gap names. Go: TodoGaps.
pub const TODO_GAPS: &str = "gaps";

/// The kinds of change, as [`TODO_APPROVE`] groups its hypercases: the new hypercases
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

/// The group of [`TODO_NO_OUTCOME`] of the hypercases with no outcome. Go:
/// TodoGroupNoOutcome.
pub const TODO_GROUP_NO_OUTCOME: &str = STAND_NO_OUTCOME;
/// The group of [`TODO_NO_OUTCOME`] of the missing variants. Go:
/// TodoGroupMissing.
pub const TODO_GROUP_MISSING: &str = STAND_MISSING;

/// One list of a [`Todo`]. A list of hypercases has its hypercases in `groups`;
/// [`TODO_PROBLEMS`] has `problems` instead, [`TODO_FINDINGS`] `findings`,
/// and [`TODO_UNPLACED`] `unplaced`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct TodoList {
    pub kind: String,
    /// How many items the list has: its hypercases, its problems, its checks or
    /// its changes.
    pub n: usize,
    #[serde(skip_serializing_if = "json::is_empty")]
    pub groups: Vec<TodoGroup>,
    #[serde(skip_serializing_if = "json::is_empty")]
    pub problems: Vec<Problem>,
    #[serde(skip_serializing_if = "json::is_empty")]
    pub findings: Vec<FindingsChange>,
    #[serde(skip_serializing_if = "json::is_empty")]
    pub unplaced: Vec<HypercaseChange>,
}

/// Hypercases of one list that share what the list groups them by, in the
/// head's matrix's order, or, in [`TODO_APPROVE`], in the order of the
/// changes' [`Case`](super::Case)s.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct TodoGroup {
    /// The group's kind: in [`TODO_APPROVE`], its hypercases' kind of change; in
    /// [`TODO_FAILED`], their outcome's state; in [`TODO_NO_OUTCOME`],
    /// [`TODO_GROUP_NO_OUTCOME`] or [`TODO_GROUP_MISSING`]; and empty in any
    /// other list.
    #[serde(skip_serializing_if = "json::is_empty")]
    pub kind: String,
    /// In [`TODO_GAPS`], the issue the group's gaps name: the first link of
    /// each gap's text. It is `None` for the group of gaps that link to
    /// none, which comes last, and in any other list.
    #[serde(skip_serializing_if = "json::is_empty")]
    pub issue: Option<Segment>,
    pub hypercases: Vec<TodoHypercase>,
}

/// One hypercase of a to-do list, or, in [`TODO_NO_OUTCOME`]'s group
/// [`TODO_GROUP_MISSING`], one perturbation's missing variant, or, in
/// [`TODO_CLOSED`] and [`TODO_GAPS`], one perturbation's variant a gap
/// marks.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct TodoHypercase {
    /// Its archive's path.
    pub archive: String,
    /// The archive's input's name, its base's
    /// [`Row::input`](super::Row::input).
    pub name: String,
    /// Its variant, by [`Row::input`](super::Row::input).
    pub input: String,
    /// The address [`TodoHypercase::input`] writes out. Go: id.
    #[serde(skip)]
    pub hypercase_id: HypercaseId,
    /// The variant's kind, from whichever revision has it, the head first.
    pub kind: String,
    /// The variant's name, from whichever revision has it, the head first.
    #[serde(skip_serializing_if = "json::is_empty")]
    pub variant: String,
    /// The variant's language, a perturbation's, from whichever revision
    /// has it, the head first.
    #[serde(skip_serializing_if = "json::is_empty")]
    pub lang: String,
    /// Its test, or empty for a missing variant, a variant a gap marks, and
    /// a change of a perturbation that made no variant at either revision,
    /// whose `tests` are the tests whose hypercases it changed in with its
    /// kind of change, in the changes' order: the change is the variant's,
    /// the same under each, so it is one item for each kind of change.
    #[serde(skip_serializing_if = "json::is_empty")]
    pub test: String,
    #[serde(skip_serializing_if = "json::is_empty")]
    pub tests: Vec<String>,
    /// The hypercase's address, as [`Hypercase::address`](super::Hypercase::address) names
    /// it, where a page opens it: where its member opens
    /// ([`Member::opens`](super::Member::opens)), or, in [`TODO_APPROVE`],
    /// where it changed. It is empty where none does, as for a missing
    /// variant, a variant a gap marks and a hypercase with no outcome.
    #[serde(skip_serializing_if = "json::is_empty")]
    pub address: String,
    /// Names the item uniquely in the [`Todo`], for a page to keep what it
    /// shows of it by: its address, or, where it has none, its list's kind,
    /// its group's kind, its input and its test.
    pub key: String,
    /// The stage, by ID, a page's handle opens the hypercase at on the left: its
    /// test's immediate input, what its test received, the stage just
    /// before the test's on the hypercase's first path. Empty where the head has
    /// no stages of the hypercase.
    #[serde(skip_serializing_if = "json::is_empty")]
    pub l: String,
    /// The stage, by ID, a page's handle opens the hypercase at on the right:
    /// its output, the test's stage. Empty where the head has no stages of
    /// the hypercase.
    #[serde(skip_serializing_if = "json::is_empty")]
    pub r: String,
    /// The address of the hypercase a page opens before it, in the order of the
    /// lists a page shows, then of their groups and hypercases, or empty at the
    /// start.
    #[serde(skip_serializing_if = "json::is_empty")]
    pub prev: String,
    /// The address of the hypercase a page opens after it, as `prev`, or empty at
    /// the end.
    #[serde(skip_serializing_if = "json::is_empty")]
    pub next: String,
    /// Its standing in its [`Case`](super::Case) at the head, as
    /// [`Member::standing`](super::Member::standing) gives it, or
    /// [`STAND_NONE`](super::STAND_NONE) where the head lacks the hypercase's
    /// variant or its [`Case`](super::Case), as for a variant a gap marks, which is in
    /// none.
    pub standing: String,
    /// In [`TODO_MISPLACED`], where its gap is, as the loader's
    /// problem names it.
    #[serde(skip_serializing_if = "json::is_empty")]
    pub r#where: String,
    /// In [`TODO_CLOSED`] and [`TODO_MISPLACED`], the issue its gap
    /// names, the first link of its text, or `None` where it links to none.
    #[serde(skip_serializing_if = "json::is_empty")]
    pub issue: Option<Segment>,
}

impl Model {
    /// Gives the model its to-do lists, from its matrix, its rows, its
    /// problems and its changes. It needs the matrix and the rows' stages.
    /// Go: Model.AddTodo.
    pub fn add_todo(&mut self) {
        let todo = {
            let m = &*self;
            let mx = m.matrix.as_ref().expect("the model has its matrix");
            let mut t = Todoer::new(m);
            if let Some(ch) = &m.changes {
                t.tests = ch.test_ids.clone();
                for gi in &ch.inputs {
                    t.names.insert(&gi.archive, gi.address.clone());
                }
            }
            for g in &mx.rows {
                for input in &g.inputs {
                    t.names.insert(&input.archive, input.address.clone());
                }
            }
            let mut gaps = Vec::new();
            for g in &mx.rows {
                for input in &g.inputs {
                    for (vi, v) in input.variants.iter().enumerate() {
                        if v.missing {
                            let missing = Member {
                                standing: STAND_MISSING.to_owned(),
                                ..Member::default()
                            };
                            let tc = t.new_hypercase(input, vi, "", &missing);
                            t.add(TODO_NO_OUTCOME, TODO_GROUP_MISSING, None, tc);
                            t.missing.insert(&v.input);
                        }
                        // A gap that marks a perturbation's variant itself is
                        // an item of its own, with no test: a closed one, or
                        // a known one. One that marks a variant the archive
                        // doesn't record is neither.
                        if let Some(row) = t
                            .rows
                            .get(v.input.as_str())
                            .copied()
                            .filter(|r| !r.gap.is_empty())
                        {
                            let none = Member {
                                standing: STAND_NONE.to_owned(),
                                ..Member::default()
                            };
                            let mut tc = t.new_hypercase(input, vi, "", &none);
                            if row.gap_closed {
                                tc.issue = issue_of(&row.gap);
                                t.add(TODO_CLOSED, "", None, tc);
                            } else if !row.gap_unrecorded {
                                gaps.push(tc);
                            }
                        }
                        for (ti, test) in mx.tests.iter().enumerate() {
                            let Some(mb) = &input.cases[ti].members[vi] else {
                                continue;
                            };
                            let row = t.rows.get(v.input.as_str()).copied();
                            let hc = row.and_then(|r| hypercase_at(r, test));
                            let mut tc = t.new_hypercase(input, vi, test, mb);
                            if mb.standing == STAND_UNREACHED {
                                continue;
                            }
                            if mb.standing == STAND_NO_OUTCOME {
                                t.add(TODO_NO_OUTCOME, TODO_GROUP_NO_OUTCOME, None, tc);
                                continue;
                            }
                            let Some(hc) = hc.filter(|k| k.present) else {
                                continue;
                            };
                            if hc.misplaced {
                                tc.r#where = t.where_of(&hc.address);
                                tc.issue = issue_of(&hc.gap);
                                t.misplaced.insert(&hc.address);
                                t.add(TODO_MISPLACED, "", None, tc);
                            } else if hc.closed {
                                tc.issue = issue_of(&hc.gap);
                                t.add(TODO_CLOSED, "", None, tc);
                            } else if hc.fails {
                                t.add(TODO_FAILED, &hc.state, None, tc);
                            } else if hc.known_gap {
                                gaps.push(tc);
                            }
                        }
                    }
                }
            }
            if let Some(ch) = &m.changes {
                // A variant's change, as one, under every test it changed
                // under, by its archive, its input and its kind.
                let mut under: BTreeMap<(&str, &str, &str), Vec<String>> = BTreeMap::new();
                for cc in &ch.cases {
                    for mc in &cc.members {
                        if of_variant(mc) {
                            let k = (cc.archive.as_str(), mc.input.as_str(), mc.kinds[0].as_str());
                            under.entry(k).or_default().push(cc.test.clone());
                        }
                    }
                }
                let mut added = BTreeSet::new();
                for cc in &ch.cases {
                    for mc in &cc.members {
                        if t.taken.contains(&(mc.input.clone(), cc.test.clone()))
                            || t.missing.contains(mc.input.as_str())
                        {
                            continue;
                        }
                        let mut tc = t.changed_hypercase(cc, mc);
                        if of_variant(mc) {
                            let k = (cc.archive.as_str(), mc.input.as_str(), mc.kinds[0].as_str());
                            if !added.insert(k) {
                                continue;
                            }
                            (tc.test, tc.tests, tc.address) =
                                (String::new(), under[&k].clone(), String::new());
                        }
                        t.add(TODO_APPROVE, &mc.kinds[0], None, tc);
                    }
                }
                if !ch.unplaced.is_empty() {
                    t.list(TODO_UNPLACED).unplaced = ch.unplaced.clone();
                }
                if !ch.findings.is_empty() {
                    t.list(TODO_FINDINGS).findings = ch.findings.clone();
                }
            }
            for tc in gaps {
                if t.taken.contains(&(tc.input.clone(), tc.test.clone())) {
                    continue;
                }
                let row = t.rows.get(tc.input.as_str()).copied();
                let issue = if tc.test.is_empty() {
                    row.and_then(|r| issue_of(&r.gap))
                } else {
                    let hc = row.and_then(|r| hypercase_at(r, &tc.test));
                    hc.and_then(|k| issue_of(&k.gap))
                };
                t.add(TODO_GAPS, "", issue, tc);
            }
            for p in &m.problems {
                if !t.misplaced.contains(p.hypercase.as_str()) {
                    t.list(TODO_PROBLEMS).problems.push(p.clone());
                }
            }
            t.done()
        };
        self.todo = Some(todo);
    }
}

/// Builds a model's to-do lists. Go: todoer.
struct Todoer<'m> {
    m: &'m Model,
    /// The tests of the model, and of the base it compares, by name, as
    /// [`test_ids`] gives them.
    tests: BTreeMap<String, TestId>,
    rows: BTreeMap<&'m str, &'m Row>,
    /// The inputs' names, by archive, the head's first.
    names: BTreeMap<&'m str, String>,
    /// The hypercases some list takes, by input and test.
    taken: BTreeSet<(String, String)>,
    /// The variants [`TODO_NO_OUTCOME`] takes, by input.
    missing: BTreeSet<&'m str>,
    /// The addresses of the hypercases [`TODO_MISPLACED`] takes.
    misplaced: BTreeSet<&'m str>,
    lists: BTreeMap<&'static str, TodoList>,
}

impl<'m> Todoer<'m> {
    /// A builder of `m`'s to-do lists, with no list yet. Go: the todoer
    /// AddTodo makes.
    fn new(m: &'m Model) -> Self {
        Todoer {
            m,
            tests: test_ids(&[m]),
            rows: rows_by_input(m),
            names: BTreeMap::new(),
            taken: BTreeSet::new(),
            missing: BTreeSet::new(),
            misplaced: BTreeSet::new(),
            lists: BTreeMap::new(),
        }
    }

    /// The test of the name, as the model writes it, or [`TestId::ZERO`]
    /// for a name no test of the model has. Go: todoer.tests' lookup.
    fn test_id(&self, name: &str) -> TestId {
        self.tests.get(name).cloned().unwrap_or_default()
    }

    /// A list of the to-do lists, made where there is none. Go: todoer.list.
    fn list(&mut self, kind: &'static str) -> &mut TodoList {
        self.lists.entry(kind).or_insert_with(|| TodoList {
            kind: kind.to_owned(),
            ..TodoList::default()
        })
    }

    /// Adds a hypercase to a list, in its group of a kind and an issue, with its
    /// handles. Go: todoer.add.
    fn add(
        &mut self,
        kind: &'static str,
        group: &str,
        issue: Option<Segment>,
        mut tc: TodoHypercase,
    ) {
        (tc.l, tc.r) = self.judge(&tc);
        tc.key = tc.address.clone();
        if tc.key.is_empty() {
            tc.key = format!(
                "{kind} {group} {}",
                hypercase_address(&tc.hypercase_id, &self.test_id(&tc.test))
            );
        }
        if !tc.test.is_empty() {
            self.taken.insert((tc.input.clone(), tc.test.clone()));
        }
        let l = self.list(kind);
        let url = issue_url(issue.as_ref());
        let i = match l
            .groups
            .iter()
            .position(|g| g.kind == group && issue_url(g.issue.as_ref()) == url)
        {
            Some(i) => i,
            None => {
                l.groups.push(TodoGroup {
                    kind: group.to_owned(),
                    issue,
                    hypercases: Vec::new(),
                });
                l.groups.len() - 1
            }
        };
        l.groups[i].hypercases.push(tc);
    }

    /// The to-do hypercase of an input's variant and a test, its member in their
    /// [`Case`](super::Case). Go: todoer.newHypercase.
    fn new_hypercase(&self, input: &Input, vi: usize, test: &str, mb: &Member) -> TodoHypercase {
        let v = &input.variants[vi];
        let mut tc = TodoHypercase {
            archive: input.archive.clone(),
            name: input.address.clone(),
            input: v.input.clone(),
            hypercase_id: v.hypercase_id.clone(),
            kind: v.kind.clone(),
            variant: v.name.clone(),
            lang: v.lang.clone(),
            test: test.to_owned(),
            standing: mb.standing.clone(),
            ..TodoHypercase::default()
        };
        if !test.is_empty() && mb.opens {
            let row = self.rows.get(v.input.as_str()).copied();
            if let Some(hc) = row.and_then(|r| hypercase_at(r, test)) {
                tc.address = hc.address.clone();
            }
        }
        tc
    }

    /// The to-do hypercase of a [`Case`](super::Case)'s member that changed. Go:
    /// todoer.changedHypercase.
    fn changed_hypercase(&self, cc: &CaseChange, mc: &MemberChange) -> TodoHypercase {
        TodoHypercase {
            archive: cc.archive.clone(),
            // Go: a missing name is the empty string.
            name: self
                .names
                .get(cc.archive.as_str())
                .cloned()
                .unwrap_or_default(),
            input: mc.input.clone(),
            hypercase_id: mc.hypercase_id.clone(),
            kind: mc.kind.clone(),
            variant: mc.name.clone(),
            lang: mc.lang.clone(),
            test: cc.test.clone(),
            standing: mc.to.clone(),
            // A page opens a change whether the head has its hypercase or only
            // the base does.
            address: mc.address.clone(),
            ..TodoHypercase::default()
        }
    }

    /// Where the gap that marks a hypercase is, as the problem the loader
    /// found with it names it, or empty. Go: todoer.where.
    fn where_of(&self, address: &str) -> String {
        let p = self.m.problems.iter().find(|p| p.hypercase == address);
        p.map_or_else(String::new, |p| p.r#where.clone())
    }

    /// The stages a hypercase opens at, as [`TodoHypercase::l`] and [`TodoHypercase::r`]
    /// say, or empty for each where the head has no stages of it. Go:
    /// todoer.judge.
    fn judge(&self, tc: &TodoHypercase) -> (String, String) {
        let none = (String::new(), String::new());
        let Some(&row) = self.rows.get(tc.input.as_str()) else {
            return none;
        };
        if tc.test.is_empty() {
            return none;
        }
        let Some(p) = hypercase_at(row, &tc.test).and_then(|k| k.paths.first()) else {
            return none;
        };
        let own = own_stage(&self.test_id(&tc.test));
        let Some(at) = p.iter().position(|id| *id == own).filter(|&i| i >= 1) else {
            return none;
        };
        (p[at - 1].clone(), p[at].clone())
    }

    /// The to-do lists, in the order a page shows them, with each list's
    /// count and each hypercase's `prev` and `next`. Go: todoer.done.
    fn done(mut self) -> Todo {
        let mut td = Todo::default();
        for kind in [
            TODO_APPROVE,
            TODO_UNPLACED,
            TODO_FINDINGS,
            TODO_FAILED,
            TODO_CLOSED,
            TODO_MISPLACED,
            TODO_NO_OUTCOME,
            TODO_PROBLEMS,
            TODO_GAPS,
        ] {
            let Some(mut l) = self.lists.remove(kind) else {
                continue;
            };
            if let Some(order) = group_order(kind) {
                // Go: slices.SortStableFunc, by the index of each group's
                // kind in the order, -1 where the order lacks it, which
                // sorts first, as None does.
                l.groups
                    .sort_by_key(|g| order.iter().position(|k| *k == g.kind));
            }
            if kind == TODO_GAPS {
                sort_issues(&mut l.groups);
            }
            l.n = l.problems.len() + l.findings.len() + l.unplaced.len();
            l.n += l.groups.iter().map(|g| g.hypercases.len()).sum::<usize>();
            td.lists.push(l);
        }
        let mut order = Vec::new();
        for l in &mut td.lists {
            for g in &mut l.groups {
                order.extend(g.hypercases.iter_mut().filter(|c| !c.address.is_empty()));
            }
        }
        let addresses: Vec<String> = order.iter().map(|c| c.address.clone()).collect();
        for (i, tc) in order.into_iter().enumerate() {
            if i > 0 {
                tc.prev = addresses[i - 1].clone();
            }
            if let Some(next) = addresses.get(i + 1) {
                tc.next = next.clone();
            }
        }
        td
    }
}

/// Whether a member's change is its variant's alone: a perturbation's that
/// made no variant at either revision, or that only one revision has, which
/// no hypercase records. Go: ofVariant.
fn of_variant(mc: &MemberChange) -> bool {
    let none = |s: &str| no_variant(s) || s == STAND_NONE;
    none(&mc.from) && none(&mc.to)
}

/// The order of a list's groups, where they have one. Go: groupOrder.
fn group_order(kind: &str) -> Option<&'static [&'static str]> {
    match kind {
        TODO_APPROVE => Some(&TODO_KINDS),
        TODO_FAILED => Some(&[FAILED, PANICKED, SKIPPED]),
        TODO_NO_OUTCOME => Some(&[TODO_GROUP_NO_OUTCOME, TODO_GROUP_MISSING]),
        _ => None,
    }
}

/// An issue's URL, or empty for none. Go: issueURL.
fn issue_url(s: Option<&Segment>) -> &str {
    s.map_or("", |s| &s.url)
}

/// The first link of a gap's text, or `None` where it has none. Go:
/// issueOf.
fn issue_of(gap: &Text) -> Option<Segment> {
    gap.0.iter().find(|s| !s.url.is_empty()).cloned()
}

/// Sorts the groups of known gaps by their issue's text in natural order,
/// numbers by value, then by URL, the group of gaps that link to none
/// last. Go: sortIssues.
fn sort_issues(groups: &mut [TodoGroup]) {
    // Go: slices.SortStableFunc.
    groups.sort_by(|a, b| match (&a.issue, &b.issue) {
        (None, None) => Ordering::Equal,
        (None, Some(_)) => Ordering::Greater,
        (Some(_), None) => Ordering::Less,
        (Some(a), Some(b)) => natural(&a.text, &b.text).then_with(|| a.url.cmp(&b.url)),
    });
}

/// Compares two strings run by run, a run of digits with another by value,
/// of any length, so sheets#3 comes before sheets#12; runs of the same
/// value, as 007 and 7, and other runs compare as bytes. Go: natural.
fn natural(a: &str, b: &str) -> Ordering {
    let (mut a, mut b) = (a.as_bytes(), b.as_bytes());
    while !a.is_empty() && !b.is_empty() {
        let (ra, rest_a) = run(a);
        let (rb, rest_b) = run(b);
        if digit(ra[0]) && digit(rb[0]) {
            let (va, vb) = (trim_zeros(ra), trim_zeros(rb));
            let c = va.len().cmp(&vb.len()).then_with(|| va.cmp(vb));
            if c.is_ne() {
                return c;
            }
        }
        let c = ra.cmp(rb);
        if c.is_ne() {
            return c;
        }
        (a, b) = (rest_a, rest_b);
    }
    a.cmp(b)
}

/// A run of digits without its leading zeros. Go: strings.TrimLeft(s, "0").
fn trim_zeros(s: &[u8]) -> &[u8] {
    let n = s.iter().take_while(|&&c| c == b'0').count();
    &s[n..]
}

/// Whether a byte is an ASCII digit. Go: digit.
fn digit(c: u8) -> bool {
    c.is_ascii_digit()
}

/// A string's first run of digits, or of other bytes, split from the rest.
/// Go: run.
fn run(s: &[u8]) -> (&[u8], &[u8]) {
    let n = 1 + s[1..]
        .iter()
        .take_while(|&&c| digit(c) == digit(s[0]))
        .count();
    s.split_at(n)
}
