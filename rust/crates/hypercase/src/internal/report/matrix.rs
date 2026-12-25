// Ported from github.com/sdboyer/hypercase/internal/report/matrix.go (95db1046).
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

use std::collections::BTreeMap;

use super::links::Linker;
use super::load::{CaseKey, InputKey, Snapshot};
use super::{Change, Flaw, Rank, Text};
use crate::archive::TestId;

/// One corpus at B: its inputs by its tests.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Matrix {
    pub corpus: String,
    /// Its corpus type's description, or empty.
    pub description: Text,
    /// By name.
    pub tests: Vec<Test>,
    /// By input.
    pub rows: Vec<Row>,
}

/// One of a corpus's tests: each the registries at B claim over the
/// corpus, and each that some case or gap names.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Test {
    /// Written `<name>/<lang>`.
    pub name: String,
    /// Empty for a test no registry claims.
    pub description: Text,
    pub(super) id: TestId,
}

/// One input of a corpus.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Row {
    pub input: String,
    pub description: Text,
    pub flaws: Vec<Flaw>,
    /// The gap that marks a perturbation's variant itself, or `None`.
    pub gap: Option<VariantGap>,
    /// One per test, in the matrix's test order.
    pub cases: Vec<Case>,
}

/// The gap that marks a perturbation's variant itself, at one revision: its
/// text, and how the run judges it there. `closed` records that the
/// perturbation's variants in the other languages that commit sections and
/// that no gap marks, of one at least, are the same as it, so the gap is
/// closed, and the root-package check fails it until it is removed.
/// `unrecorded` records that the archive has none of the variant's in/,
/// delete and declined sections, so the update writes the variant as though
/// no gap marked it. A gap that is neither is a known gap. Go: VariantGap.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct VariantGap {
    pub text: Text,
    pub closed: bool,
    pub unrecorded: bool,
}

impl VariantGap {
    /// Names the gap as the report shows it: a closed gap, an unrecorded
    /// gap or a known gap. Go: VariantGap.Label.
    pub fn label(&self) -> &'static str {
        if self.closed {
            "closed gap"
        } else if self.unrecorded {
            "unrecorded gap"
        } else {
            "known gap"
        }
    }
}

impl Snapshot {
    /// The gap that marks an input itself, or `None`. Go:
    /// snapshot.variantGap.
    pub(super) fn variant_gap(&self, k: &InputKey, links: &Linker) -> Option<VariantGap> {
        let input = self.inputs.get(k).filter(|i| !i.gap.is_empty())?;
        Some(VariantGap {
            text: links.text(&input.gap),
            closed: input.gap_closed,
            unrecorded: input.gap_unrecorded,
        })
    }
}

/// One case of the matrix.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Case {
    pub test: String,
    /// The case exists: its outcome file does.
    pub present: bool,
    /// Its outcome, as the outcome file has it less its newline: empty for
    /// a case that isn't. It is bytes, as the file has it.
    pub outcome: Vec<u8>,
    /// The outcome's first word, as `outcome` is.
    pub state: String,
    /// The text of the gap that marks the case, or empty.
    pub gap: Text,
    /// The line of `gap` is a `variant/*` line of the base's, which marks
    /// the case of a hand-written variant whose failure is the base's.
    pub shared: bool,
    /// The run fails the case as committed: its outcome says failed or
    /// panicked and no gap marks it, it says skipped under a test
    /// that skips nothing, or a gap marks it and it says passed, a
    /// gap that is closed. A gap on a case that ran nothing does
    /// neither this nor `known_gap`.
    pub fails: bool,
    /// A gap marks the case and its test passed, so the gap is
    /// closed.
    pub closed: bool,
    /// A gap marks a case the run runs, and judges failed.
    pub known_gap: bool,
    /// The case changed between A and B, and `change` says how.
    pub changed: bool,
    pub change: Rank,
}

/// Each corpus the registries at B declare, by name. `flaws` has each
/// flaw's description. Go: matrices.
pub(super) fn matrices(
    b: &Snapshot,
    changes: &[Change],
    flaws: &BTreeMap<String, String>,
    links: &Linker,
) -> Vec<Matrix> {
    let mut changed: BTreeMap<(&str, &str), Rank> = BTreeMap::new();
    for ch in changes {
        if ch.rank != Rank::Disappeared {
            changed.insert((&ch.input, &ch.test), ch.rank);
        }
    }
    let mut out = Vec::new();
    for corpus in b.corpora().iter().cloned() {
        let mut m = Matrix {
            description: links.text(b.types.get(&corpus).map_or(b"", |d| d.as_bytes())),
            corpus,
            tests: Vec::new(),
            rows: Vec::new(),
        };
        let corpus = &m.corpus;
        let mut tests = b.tests_over(corpus);
        for k in b.cases.keys() {
            if k.c.corpus == *corpus {
                tests.insert(k.test.clone());
            }
        }
        for k in b.gaps.keys() {
            if k.c.corpus == *corpus {
                tests.insert(k.test.clone());
            }
        }
        for id in tests {
            let description = b
                .test(corpus, &id)
                .map(|c| links.text(c.description.as_bytes()))
                .unwrap_or_default();
            m.tests.push(Test {
                name: id.to_string(),
                description,
                id,
            });
        }
        // The inputs of a map sort by their keys' order.
        let inputs: Vec<&InputKey> = b.inputs.keys().filter(|k| k.corpus == *corpus).collect();
        for k in inputs {
            let mut row = Row {
                input: k.to_string(),
                description: links.text(&b.inputs[k].description),
                flaws: b.stated_flaws(k, flaws, links),
                gap: b.variant_gap(k, links),
                cases: Vec::new(),
            };
            for test in &m.tests {
                let ck = CaseKey {
                    c: k.clone(),
                    test: test.id.clone(),
                };
                let mut kase = Case {
                    test: test.name.clone(),
                    ..Case::default()
                };
                if let Some(c) = b.cases.get(&ck) {
                    kase.present = true;
                    kase.outcome = c.line.clone();
                    kase.state = c.state().to_owned();
                }
                if let Some(text) = b.gaps.get(&ck) {
                    kase.gap = links.text(text);
                    kase.shared = b.shared.contains(&ck);
                }
                let v = b.judge(&ck);
                (kase.fails, kase.closed, kase.known_gap) = (v.fails, v.closed, v.known_gap);
                if let Some(&r) = changed.get(&(row.input.as_str(), test.name.as_str())) {
                    kase.changed = true;
                    kase.change = r;
                }
                row.cases.push(kase);
            }
            m.rows.push(row);
        }
        out.push(m);
    }
    out
}

impl Rank {
    /// The rank's name for the page's style sheet. Go: Rank.class.
    pub(super) fn class(self) -> String {
        class(&self.to_string())
    }
}

/// A rank's name, or how a file changed, for the page's style sheet: its
/// words joined by hyphens. Go: class.
pub(super) fn class(s: &str) -> String {
    s.replace(' ', "-")
}
