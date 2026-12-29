// Ported from github.com/sdboyer/hypercase/internal/cases/cases.go (14b8f25f).
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

use std::collections::BTreeMap;

use crate::archive::{
    Archive, CheckedArchive, DECLINED, DELETE, FAILURE_FILE, GAPS, Gap, IN, InputId, InputKind,
    Member, OUT, OUTCOME_FILE, Outcome, TestId, VIA, parse_gaps, parse_outcome, variants,
};

/// A case, named by its input and its test, in the language of the
/// hypercase that ran it. A case with [`TestId::ZERO`] for its test names
/// a perturbation's variant itself, whose in/, delete and declined
/// sections a gap that names the variant, then `*`, marks.
#[derive(Clone, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Case {
    pub input: InputId,
    pub test: TestId,
}

/// The case a section gives, by its member: that of a test's
/// `out/<test>/<lang>/…` or `via/<test>/<lang>/…` in any input, or a
/// perturbation's variant itself, with [`TestId::ZERO`] for its test, for
/// the variant's `in/…`, `delete` or `declined`; or `None` when it gives
/// none. Go: Of, returning `(Case, bool)`.
pub fn of(m: &Member) -> Option<Case> {
    let top = m.top();
    if top == OUT || top == VIA {
        return Some(Case {
            input: m.input().clone(),
            test: m.test().clone(),
        });
    }
    if (top == IN || top == DELETE || top == DECLINED)
        && m.input().kind() == Some(InputKind::Perturbation)
    {
        return Some(Case {
            input: m.input().clone(),
            test: TestId::ZERO,
        });
    }
    None
}

/// Whether a section, by its member, one that gives a case, is part of
/// that case. An `out/<test>/<lang>/…` is. A `via/<test>/<lang>/…` is a
/// file converter's product, part of the converter's case and of no other
/// test's, so it is unless `file_converters` gives its test false.
/// `file_converters` says, of the tests over the archive's corpus that the
/// caller knows, in each language, which are file converters. A test it
/// doesn't hold may be a file converter, so a `via/` of one is part of its
/// case; an empty map, Go's nil, knows no test.
pub fn part(m: &Member, file_converters: &BTreeMap<TestId, bool>) -> bool {
    m.top() != VIA || product(m.test(), file_converters)
}

/// Whether a case of `test` may have a product, its `via/<test>/<lang>/…`
/// sections, as [`part`] takes them: unless `file_converters` gives `test`
/// false. Go: Product.
pub fn product(test: &TestId, file_converters: &BTreeMap<TestId, bool>) -> bool {
    file_converters.get(test).copied().unwrap_or(true)
}

/// The sections an archive commits under `dir`, by their paths below it:
/// one test's `out/<test>/<lang>/` or one file converter's
/// `via/<converter>/<lang>/` in an input, as [`InputId::out_dir`] and
/// [`InputId::via_dir`] write it, or a perturbation's variant's sections,
/// under its prefix or its in/. It runs for each case, often more than once,
/// over every section of the archive, so it matches each name by the
/// directory, and takes none apart. Go: Committed.
pub fn committed(a: &Archive, dir: &str) -> BTreeMap<String, Vec<u8>> {
    let mut files = BTreeMap::new();
    for s in &a.sections {
        if let Some(p) = s.name.strip_prefix(dir) {
            files.insert(p.to_owned(), s.data.clone());
        }
    }
    files
}

/// The gap that marks a case, or a perturbation's variant.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Mark {
    /// The input whose case it marks, or the variant it marks.
    pub input: InputId,
    /// The section that holds the gap: `gaps`, for the base's cases, a
    /// perturbation's variant's, and a hand-written variant's that a
    /// `variant/*` gap marks, or `variant/<name>/gaps`, for a hand-written
    /// variant's that its own gap marks.
    pub gaps: String,
    /// The gap's line number in `gaps`.
    pub line: usize,
    /// The gap's text: what is right, and the issue it waits on, as the
    /// gap's bytes, which need not be UTF-8, as a Go string's needn't.
    pub text: Vec<u8>,
}

/// The cases the archive's gaps mark, with the gap that marks each: the
/// base's gaps mark the base's cases and, by entries that name a
/// perturbation, its variant's, or the variant itself, for an entry whose
/// test is `*`; a hand-written variant's gaps mark its own.
/// A `variant/*` gap of the base's marks each hand-written variant's case
/// of its test that the variant's own gaps don't mark, and whose committed
/// failure file is the base's case's, byte for byte, as the run judges it
/// where the case's committed files are its run's, but for a case whose
/// committed outcome says panicked. A case with no committed failure file
/// has none to match, and neither has a base without one. Go: Marks, of an
/// archive that Check passes, as strip and the root-package check give it.
pub fn marks(a: &CheckedArchive) -> BTreeMap<Case, Mark> {
    marks_of(a.archive())
}

/// [`marks`] of any archive, whose form the report doesn't check, as Go's
/// Marks is of the report's archives. Its gaps and variants are read as
/// [`CheckedArchive::gaps`] and [`CheckedArchive::variants`] read them.
pub(crate) fn marks_of(a: &Archive) -> BTreeMap<Case, Mark> {
    let mut m = BTreeMap::new();
    let mut shared: Vec<Gap> = Vec::new();
    let gaps = a
        .section(GAPS)
        .map_or_else(Vec::new, |data| parse_gaps(data).0);
    let base_gaps = InputId::BASE.section(GAPS).to_string();
    for g in gaps {
        if g.variants {
            shared.push(g);
            continue;
        }
        let mut c = Case {
            test: g.test.clone(),
            ..Case::default()
        };
        if !g.perturbation.is_base() {
            c.input = g.perturbation.clone();
        }
        let input = c.input.clone();
        m.insert(
            c,
            Mark {
                input,
                gaps: base_gaps.clone(),
                line: g.line,
                text: g.text,
            },
        );
    }
    for v in variants(a) {
        if v.id.kind() != Some(InputKind::Variant) {
            continue;
        }
        for g in &v.gaps {
            m.insert(
                Case {
                    input: v.id.clone(),
                    test: g.test.clone(),
                },
                Mark {
                    input: v.id.clone(),
                    gaps: v.id.section(GAPS).to_string(),
                    line: g.line,
                    text: g.text.clone(),
                },
            );
        }
        for g in &shared {
            let c = Case {
                input: v.id.clone(),
                test: g.test.clone(),
            };
            if m.contains_key(&c) {
                continue;
            }
            let base = a.section(&InputId::BASE.out(&g.test, FAILURE_FILE).to_string());
            if let Some(base) = base
                && commits_failure(a, &v.id, &g.test, base)
            {
                m.insert(
                    c,
                    Mark {
                        input: v.id.clone(),
                        gaps: base_gaps.clone(),
                        line: g.line,
                        text: g.text.clone(),
                    },
                );
            }
        }
    }
    m
}

/// Whether the input commits, for its case of `test`, a failure file that
/// is `want`, byte for byte, and no outcome that says panicked: whether a
/// `variant/*` line of the base's marks the case, as the archive commits
/// it, where the input's own gaps don't and `want` is the base's failure.
/// The run reads a case whose test didn't run the same way. Go:
/// CommitsFailure.
pub fn commits_failure(a: &Archive, input: &InputId, test: &TestId, want: &[u8]) -> bool {
    a.section(&input.out(test, FAILURE_FILE).to_string())
        .is_some_and(|got| got == want)
        && !commits_panic(a, input, test)
}

/// Whether the input commits, for its case of `test`, an outcome that says
/// panicked. Go: CommitsPanic.
pub fn commits_panic(a: &Archive, input: &InputId, test: &TestId) -> bool {
    a.section(&input.out(test, OUTCOME_FILE).to_string())
        .is_some_and(|data| matches!(parse_outcome(data), Ok(Outcome::Panicked { .. })))
}

#[cfg(test)]
mod cases_test;
