// Ported from github.com/sdboyer/hypercase/internal/cases/cases.go (95db1046).
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

use std::collections::BTreeMap;

use crate::archive::{
    Archive, CheckedArchive, FAILURE_FILE, GAPS, Gap, InputKind, OUT, OUTCOME_FILE, Outcome,
    PERTURBATION, VARIANT, VIA, parse_gaps, parse_outcome, split_input, variants,
};

/// A case, named by its input and its test. `kind` and `name` are empty
/// for the base's cases.
#[derive(Clone, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Case {
    pub kind: String,
    pub name: String,
    pub test: String,
}

/// Go: strings.Cut, of which the found flag is dropped.
fn cut<'a>(s: &'a str, sep: &str) -> (&'a str, &'a str) {
    s.split_once(sep).unwrap_or((s, ""))
}

/// The case the named section's name gives, that of a test's
/// `out/<test>/…` or `via/<test>/…` in any input, or `None` when it gives
/// none. Go: Of, returning `(Case, bool)`.
pub fn of(section: &str) -> Option<Case> {
    let (input, rest) = split_input(section);
    let (top, below) = rest.split_once('/')?;
    if top != OUT && top != VIA {
        return None;
    }
    let (test, _) = cut(below, "/");
    let (kind, name) = match input {
        Some((kind, name)) => (kind.as_str().to_owned(), name.to_owned()),
        None => (String::new(), String::new()),
    };
    Some(Case {
        kind,
        name,
        test: test.to_owned(),
    })
}

/// Whether the named section, one whose name gives a case, is part of that
/// case. An `out/<test>/…` is. A `via/<test>/…` is a file converter's
/// product, part of the converter's case and of no other test's, so it is
/// unless `file_converters` gives its test false. `file_converters` says,
/// of the tests over the archive's corpus that the caller knows, which are
/// file converters. A test it doesn't hold may be a file converter, so a
/// `via/` of one is part of its case; an empty map, Go's nil, knows no
/// test.
pub fn part(section: &str, file_converters: &BTreeMap<String, bool>) -> bool {
    let (_, rest) = split_input(section);
    let Some(test) = rest.strip_prefix("via/") else {
        return true;
    };
    let (test, _) = cut(test, "/");
    file_converters.get(test).copied().unwrap_or(true)
}

/// The gaps line that marks a case.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Mark {
    /// Empty for the base, or `variant/<name>` or `perturbation/<name>` for
    /// one of its variants.
    pub input: String,
    /// The section that holds the line: `gaps`, for the base's cases, a
    /// perturbation's variant's, and a hand-written variant's that a
    /// `variant/*` line marks, or `variant/<name>/gaps`, for a hand-written
    /// variant's that its own line marks.
    pub gaps: String,
    /// The line's number in `gaps`.
    pub line: usize,
    /// The line's text: what is right, and the issue it waits on, as the
    /// line's bytes, which need not be UTF-8, as a Go string's needn't.
    pub text: Vec<u8>,
}

/// The cases the archive's gaps lines mark, with the line that marks each:
/// the base's gaps mark the base's cases and, by lines that name a
/// perturbation, its variant's; a hand-written variant's gaps mark its own.
/// A `variant/*` line of the base's marks each hand-written variant's case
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
    for g in gaps {
        if g.variants {
            shared.push(g);
            continue;
        }
        let mut c = Case {
            test: g.test.clone(),
            ..Case::default()
        };
        let mut cs = String::new();
        if !g.perturbation.is_empty() {
            c.kind = PERTURBATION.to_owned();
            c.name = g.perturbation.clone();
            cs = format!("{PERTURBATION}/{}", g.perturbation);
        }
        m.insert(
            c,
            Mark {
                input: cs,
                gaps: GAPS.to_owned(),
                line: g.line,
                text: g.text,
            },
        );
    }
    for v in variants(a) {
        if v.kind != InputKind::Variant {
            continue;
        }
        for g in &v.gaps {
            m.insert(
                Case {
                    kind: VARIANT.to_owned(),
                    name: v.name.clone(),
                    test: g.test.clone(),
                },
                Mark {
                    input: v.input(),
                    gaps: format!("{}{GAPS}", v.prefix()),
                    line: g.line,
                    text: g.text.clone(),
                },
            );
        }
        for g in &shared {
            let c = Case {
                kind: VARIANT.to_owned(),
                name: v.name.clone(),
                test: g.test.clone(),
            };
            if m.contains_key(&c) {
                continue;
            }
            let base = a.section(&format!("{OUT}/{}/{FAILURE_FILE}", g.test));
            if let Some(base) = base
                && commits_failure(a, &v.prefix(), &g.test, base)
            {
                m.insert(
                    c,
                    Mark {
                        input: v.input(),
                        gaps: GAPS.to_owned(),
                        line: g.line,
                        text: g.text.clone(),
                    },
                );
            }
        }
    }
    m
}

/// Whether the input whose sections' names start with `prefix` commits,
/// for its case of `test`, a failure file that is `want`, byte for byte,
/// and no outcome that says panicked: whether a `variant/*` line of the
/// base's marks the case, as the archive commits it, where the input's own
/// gaps don't and `want` is the base's failure. The run reads a case whose
/// test didn't run the same way. Go: CommitsFailure.
pub fn commits_failure(a: &Archive, prefix: &str, test: &str, want: &[u8]) -> bool {
    a.section(&format!("{prefix}{OUT}/{test}/{FAILURE_FILE}"))
        .is_some_and(|got| got == want)
        && !commits_panic(a, prefix, test)
}

/// Whether the input whose sections' names start with `prefix` commits,
/// for its case of `test`, an outcome that says panicked. Go:
/// CommitsPanic.
pub fn commits_panic(a: &Archive, prefix: &str, test: &str) -> bool {
    a.section(&format!("{prefix}{OUT}/{test}/{OUTCOME_FILE}"))
        .is_some_and(|data| matches!(parse_outcome(data), Ok(Outcome::Panicked { .. })))
}

#[cfg(test)]
mod cases_test;
