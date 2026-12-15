// Ported from github.com/sdboyer/hypercase/internal/report/describe.go (6e78c84).
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

use std::collections::{BTreeMap, BTreeSet};

use super::Text;
use super::links::Linker;
use super::load::{ClaimedColumn, Kind, Snapshot};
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
    /// By name.
    pub columns: Vec<ColumnDescribed>,
    /// Its corpus type's, by name.
    pub perturbations: Vec<PerturbationDescribed>,
    /// The archives and hand-written variants only at A, by case, which no
    /// row of the matrix at B describes.
    pub cases: Vec<Described>,
}

/// A column, with its output declarations and its classifier.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ColumnDescribed {
    /// Go: the embedded Described.
    pub described: Described,
    /// By pattern.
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
    /// The registry that claims its column there records that the project
    /// supplies Positions.
    pub positions: bool,
}

/// A perturbation, with the properties it gives and keeps.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PerturbationDescribed {
    /// Go: the embedded Described.
    pub described: Described,
    pub gives: Vec<String>,
    pub keeps: Vec<String>,
}

/// The descriptions of each corpus and each property at B, and at A of what
/// B lacks, each by name. Go: describe.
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

        for name in union(&a.columns_over(&dir), &b.columns_over(&dir)) {
            let col_b = b.column(&dir, &name);
            let col_a = a.column(&dir, &name);
            let (col, only_a) = match col_b {
                Some(col) => (col, false),
                None => (col_a.expect("a column at A or at B"), true),
            };
            let mut cd = ColumnDescribed {
                described: Described {
                    name: name.clone(),
                    description: links.text(col.description.as_bytes()),
                    only_at_a: only_a,
                },
                ..ColumnDescribed::default()
            };
            let output =
                |o: &registry::Output, col: &ClaimedColumn, only_a: bool| OutputDescribed {
                    described: Described {
                        name: o.pattern.clone(),
                        description: links.text(o.description.as_bytes()),
                        only_at_a: only_a,
                    },
                    inputs: o.inputs.clone(),
                    positions: col.positions,
                };
            for o in &col.outputs {
                cd.outputs.push(output(o, col, only_a));
            }
            if let Some(cl) = &col.classifier {
                cd.classifier = Some(Described {
                    name: cl.name.clone(),
                    description: links.text(cl.description.as_bytes()),
                    only_at_a: only_a,
                });
            }
            // What the column declares at A and not at B, B lacks: an
            // output declaration of another pattern, or a classifier. A
            // column in conflict at either revision has no declarations to
            // take from.
            if let (Some(col_a), Some(col_b)) = (col_a, col_b)
                && !col_a.conflict
                && !col_b.conflict
            {
                for o in &col_a.outputs {
                    if !col_b.outputs.iter().any(|p| p.pattern == o.pattern) {
                        cd.outputs.push(output(o, col_a, true));
                    }
                }
                if let Some(cl) = &col_a.classifier
                    && col_b.classifier.is_none()
                {
                    cd.classifier = Some(Described {
                        name: cl.name.clone(),
                        description: links.text(cl.description.as_bytes()),
                        only_at_a: true,
                    });
                }
            }
            // Go's unstable sort, an insertion sort for up to 12
            // outputs, keeps the order of two outputs of one pattern there
            // as this stable sort does everywhere.
            cd.outputs
                .sort_by(|x, y| x.described.name.cmp(&y.described.name));
            c.columns.push(cd);
        }

        let none = BTreeMap::new();
        let ta = a.perturbations.get(&dir).unwrap_or(&none);
        let tb = b.perturbations.get(&dir).unwrap_or(&none);
        for name in union(ta, tb) {
            let (s, only_a) = pick(tb.contains_key(&name));
            let tr = &s.perturbations[&dir][&name];
            c.perturbations.push(PerturbationDescribed {
                described: Described {
                    name,
                    description: links.text(tr.description.as_bytes()),
                    only_at_a: only_a,
                },
                gives: tr.gives.clone(),
                keeps: tr.keeps.clone(),
            });
        }

        // The cases of a map sort by their keys' order.
        for (k, ca) in &a.cases {
            if !b.cases.contains_key(k) && k.corpus == dir && k.kind != Kind::Perturbation {
                c.cases.push(Described {
                    name: k.string(),
                    description: links.text(&ca.description),
                    only_at_a: true,
                });
            }
        }
        corpora.push(c);
    }

    let mut props = Vec::new();
    for name in union(&a.props, &b.props) {
        let (s, only_a) = pick(b.props.contains_key(&name));
        props.push(Described {
            description: links.text(s.props[&name].as_bytes()),
            name,
            only_at_a: only_a,
        });
    }
    (corpora, props)
}

impl Snapshot {
    /// The directories of the corpora the registries declare: each corpus
    /// type's, and each a column runs over. Go: snapshot.corpora.
    pub(super) fn corpora(&self) -> BTreeSet<String> {
        let mut out: BTreeSet<String> = self.types.keys().cloned().collect();
        for c in self.columns.values() {
            out.extend(c.corpora.iter().cloned());
        }
        out
    }

    /// The columns the registries claim over a corpus. Go:
    /// snapshot.columnsOver.
    pub(super) fn columns_over(&self, corpus: &str) -> BTreeSet<String> {
        self.columns
            .iter()
            .filter(|(_, c)| c.corpora.contains(corpus))
            .map(|(name, _)| name.clone())
            .collect()
    }
}

/// The keys of two maps or sets, sorted. Go: union, of two maps.
fn union<'a, X, Y>(x: X, y: Y) -> Vec<String>
where
    X: Keys<'a>,
    Y: Keys<'a>,
{
    let mut keys: BTreeSet<&str> = x.keys_of().collect();
    keys.extend(y.keys_of());
    keys.into_iter().map(str::to_owned).collect()
}

/// What [`union`] takes the keys of.
trait Keys<'a> {
    fn keys_of(self) -> impl Iterator<Item = &'a str>;
}

impl<'a, V> Keys<'a> for &'a BTreeMap<String, V> {
    fn keys_of(self) -> impl Iterator<Item = &'a str> {
        self.keys().map(String::as_str)
    }
}

impl<'a> Keys<'a> for &'a BTreeSet<String> {
    fn keys_of(self) -> impl Iterator<Item = &'a str> {
        self.iter().map(String::as_str)
    }
}
