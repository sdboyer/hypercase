// Ported from github.com/sdboyer/hypercase/internal/report/describe.go (14b8f25f).
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

use std::collections::{BTreeMap, BTreeSet};

use super::Text;
use super::links::Linker;
use super::load::{ClaimedTest, Snapshot};
use crate::archive::{InputKind, TestId};
use crate::internal::registry;

/// Something a registry or an archive describes, with its description: at
/// B, or at A for what B lacks, which `only_at_a` records.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Described {
    pub name: String,
    pub description: Text,
    pub only_at_a: bool,
}

/// One corpus, described, and what the registries declare over it. Its
/// name is its directory, and its description its corpus type's.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Corpus {
    /// Go: the embedded Described.
    pub described: Described,
    /// By name, then language.
    pub tests: Vec<TestDescribed>,
    /// Its corpus type's, by name, then language.
    pub perturbations: Vec<PerturbationDescribed>,
    /// The archives and hand-written variants only at A, by input, which no
    /// row of the matrix at B describes.
    pub inputs: Vec<Described>,
}

/// A test, named `<name>/<lang>`, with its output declarations and its
/// classifier.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TestDescribed {
    /// Go: the embedded Described.
    pub described: Described,
    /// By pattern, those of one pattern as their registry lists them.
    pub outputs: Vec<OutputDescribed>,
    pub classifier: Option<Described>,
}

/// An output declaration, named by its pattern, with what its inputs states
/// at the revision it is described from: one of
/// [`INPUTS_FUNC`](crate::internal::registry::INPUTS_FUNC),
/// [`INPUTS_POSITIONS`](crate::internal::registry::INPUTS_POSITIONS),
/// [`INPUTS_ALL`](crate::internal::registry::INPUTS_ALL) and
/// [`INPUTS_NONE`](crate::internal::registry::INPUTS_NONE).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct OutputDescribed {
    /// Go: the embedded Described.
    pub described: Described,
    pub inputs: String,
    /// The registry that claims its test there records that the project
    /// supplies Positions.
    pub positions: bool,
}

/// A perturbation, as the registries of one language list it, named
/// `<name>/<lang>`, with the flaws it gives and keeps.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PerturbationDescribed {
    /// Go: the embedded Described.
    pub described: Described,
    pub gives: Vec<String>,
    pub keeps: Vec<String>,
}

/// The descriptions of each corpus and each flaw at B, and at A of what B
/// lacks, each by name. Go: describe.
pub(super) fn describe(
    a: &Snapshot,
    b: &Snapshot,
    links: &Linker,
) -> (Vec<Corpus>, Vec<Described>) {
    // The snapshot to describe a thing from: B when it has it, and A
    // otherwise. Go: describe's pick.
    let pick = |at_b: bool| if at_b { (b, false) } else { (a, true) };
    let mut corpora = Vec::new();
    let in_b = b.corpora();
    for dir in union(&a.corpora(), &in_b) {
        let desc = b
            .types
            .get(&dir)
            .or_else(|| a.types.get(&dir))
            .map_or("", String::as_str);
        let mut c = Corpus {
            described: Described {
                name: dir.clone(),
                description: links.text(desc.as_bytes()),
                only_at_a: !in_b.contains(&dir),
            },
            ..Corpus::default()
        };

        for id in union(&a.tests_over(&dir), &b.tests_over(&dir)) {
            let test_b = b.test(&dir, &id);
            let test_a = a.test(&dir, &id);
            let (test, only_a) = match test_b {
                Some(test) => (test, false),
                None => (test_a.expect("a test at A or at B"), true),
            };
            let mut cd = TestDescribed {
                described: Described {
                    name: id.to_string(),
                    description: links.text(test.description.as_bytes()),
                    only_at_a: only_a,
                },
                ..TestDescribed::default()
            };
            let output = |o: &registry::Output, test: &ClaimedTest, only_a: bool| OutputDescribed {
                described: Described {
                    name: o.pattern.clone(),
                    description: links.text(o.description.as_bytes()),
                    only_at_a: only_a,
                },
                inputs: o.inputs.clone(),
                positions: test.positions,
            };
            for o in &test.outputs {
                cd.outputs.push(output(o, test, only_a));
            }
            if let Some(cl) = &test.classifier {
                cd.classifier = Some(Described {
                    name: cl.name.clone(),
                    description: links.text(cl.description.as_bytes()),
                    only_at_a: only_a,
                });
            }
            // What the test declares at A and not at B, B lacks: an output
            // declaration of another pattern, or a classifier. A test in
            // conflict at either revision has no declarations to take from.
            if let (Some(test_a), Some(test_b)) = (test_a, test_b)
                && !test_a.conflict
                && !test_b.conflict
            {
                for o in &test_a.outputs {
                    if !test_b.outputs.iter().any(|p| p.pattern == o.pattern) {
                        cd.outputs.push(output(o, test_a, true));
                    }
                }
                if let Some(cl) = &test_a.classifier
                    && test_b.classifier.is_none()
                {
                    cd.classifier = Some(Described {
                        name: cl.name.clone(),
                        description: links.text(cl.description.as_bytes()),
                        only_at_a: true,
                    });
                }
            }
            // Go: slices.SortStableFunc by pattern; sort_by is stable.
            cd.outputs
                .sort_by(|x, y| x.described.name.cmp(&y.described.name));
            c.tests.push(cd);
        }

        let none = BTreeMap::new();
        let ta = a.perturbations.get(&dir).unwrap_or(&none);
        let tb = b.perturbations.get(&dir).unwrap_or(&none);
        for id in union(ta, tb) {
            let (s, only_a) = pick(tb.contains_key(&id));
            let tr = &s.perturbations[&dir][&id];
            c.perturbations.push(PerturbationDescribed {
                described: Described {
                    name: id.name_and_lang(),
                    description: links.text(tr.description.as_bytes()),
                    only_at_a: only_a,
                },
                gives: tr.gives.clone(),
                keeps: tr.keeps.clone(),
            });
        }

        // The inputs of a map sort by their keys' order.
        for (k, ca) in &a.inputs {
            if !b.inputs.contains_key(k)
                && k.corpus == dir
                && k.input.kind() != Some(InputKind::Perturbation)
            {
                c.inputs.push(Described {
                    name: k.to_string(),
                    description: links.text(&ca.description),
                    only_at_a: true,
                });
            }
        }
        corpora.push(c);
    }

    let mut flaws = Vec::new();
    for name in union(&a.flaws, &b.flaws) {
        let (s, only_a) = pick(b.flaws.contains_key(&name));
        flaws.push(Described {
            description: links.text(s.flaws[&name].as_bytes()),
            name,
            only_at_a: only_a,
        });
    }
    (corpora, flaws)
}

impl Snapshot {
    /// The directories of the corpora the registries declare: each corpus
    /// type's, and each a test runs over. Go: snapshot.corpora.
    pub(super) fn corpora(&self) -> BTreeSet<String> {
        let mut out: BTreeSet<String> = self.types.keys().cloned().collect();
        for c in self.tests.values() {
            out.extend(c.corpora.iter().cloned());
        }
        out
    }

    /// The tests the registries claim over a corpus. Go:
    /// snapshot.testsOver.
    pub(super) fn tests_over(&self, corpus: &str) -> BTreeSet<TestId> {
        self.tests
            .iter()
            .filter(|(_, c)| c.corpora.contains(corpus))
            .map(|(id, _)| id.clone())
            .collect()
    }
}

/// The keys of two maps or sets, sorted by the keys' order. Go: union, of
/// two maps, sorted by compare.
fn union<'a, K, X, Y>(x: X, y: Y) -> Vec<K>
where
    K: Ord + Clone + 'a,
    X: Keys<'a, K>,
    Y: Keys<'a, K>,
{
    let mut keys: BTreeSet<&K> = x.keys_of().collect();
    keys.extend(y.keys_of());
    keys.into_iter().cloned().collect()
}

/// What [`union`] takes the keys of.
trait Keys<'a, K: 'a> {
    fn keys_of(self) -> impl Iterator<Item = &'a K>;
}

impl<'a, K, V> Keys<'a, K> for &'a BTreeMap<K, V> {
    fn keys_of(self) -> impl Iterator<Item = &'a K> {
        self.keys()
    }
}

impl<'a, K> Keys<'a, K> for &'a BTreeSet<K> {
    fn keys_of(self) -> impl Iterator<Item = &'a K> {
        self.iter()
    }
}
