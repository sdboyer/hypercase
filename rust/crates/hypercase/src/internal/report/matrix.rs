// Ported from github.com/sdboyer/hypercase/internal/report/matrix.go (6e78c84).
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

use std::collections::BTreeMap;

use super::links::Linker;
use super::load::{CaseKey, CellKey, Snapshot};
use super::{Change, Property, Rank, Text};

/// One corpus at B: its cases by its columns.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Matrix {
    pub corpus: String,
    /// Its corpus type's description, or empty.
    pub description: Text,
    /// By name.
    pub columns: Vec<Column>,
    /// By case.
    pub rows: Vec<Row>,
}

/// One of a corpus's columns: each the registries at B claim over the
/// corpus, and each that some cell or gaps line names.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Column {
    pub name: String,
    /// Empty for a column no registry claims.
    pub description: Text,
}

/// One case of a corpus.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Row {
    pub case: String,
    pub description: Text,
    pub properties: Vec<Property>,
    /// One per column, in the matrix's column order.
    pub cells: Vec<Cell>,
}

/// One cell of the matrix.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Cell {
    pub column: String,
    /// The cell exists: its outcome file does.
    pub present: bool,
    /// Its outcome, as the outcome file holds it less its newline: empty
    /// for a cell that isn't. It is bytes, as the file holds it.
    pub outcome: Vec<u8>,
    /// The outcome's first word, as `outcome` is.
    pub state: String,
    /// The text of the gaps line that marks the cell, or empty.
    pub gap: Text,
    /// A line marks the cell, and the cell exists.
    pub frozen: bool,
    /// The cell changed between A and B, and `change` says how.
    pub changed: bool,
    pub change: Rank,
}

/// Each corpus the registries at B declare, by name. `props` holds each
/// property's description. Go: matrices.
pub(super) fn matrices(
    b: &Snapshot,
    changes: &[Change],
    props: &BTreeMap<String, String>,
    links: &Linker,
) -> Vec<Matrix> {
    let mut changed: BTreeMap<(&str, &str), Rank> = BTreeMap::new();
    for ch in changes {
        if ch.rank != Rank::Disappeared {
            changed.insert((&ch.case, &ch.column), ch.rank);
        }
    }
    let mut out = Vec::new();
    for corpus in b.corpora() {
        let mut m = Matrix {
            description: links.text(b.types.get(&corpus).map_or(b"", |d| d.as_bytes())),
            corpus,
            columns: Vec::new(),
            rows: Vec::new(),
        };
        let corpus = &m.corpus;
        let mut cols = b.columns_over(corpus);
        for k in b.cells.keys() {
            if k.c.corpus == *corpus {
                cols.insert(k.column.clone());
            }
        }
        for k in b.gaps.keys() {
            if k.c.corpus == *corpus {
                cols.insert(k.column.clone());
            }
        }
        for name in cols {
            let description = b
                .column(corpus, &name)
                .map(|c| links.text(c.description.as_bytes()))
                .unwrap_or_default();
            m.columns.push(Column { name, description });
        }
        // The cases of a map sort by their keys' order.
        let cases: Vec<&CaseKey> = b.cases.keys().filter(|k| k.corpus == *corpus).collect();
        for k in cases {
            let mut row = Row {
                case: k.string(),
                description: links.text(&b.cases[k].description),
                properties: b.properties(k, props, links),
                cells: Vec::new(),
            };
            for col in &m.columns {
                let ck = CellKey {
                    c: k.clone(),
                    column: col.name.clone(),
                };
                let mut cell = Cell {
                    column: col.name.clone(),
                    ..Cell::default()
                };
                if let Some(c) = b.cells.get(&ck) {
                    cell.present = true;
                    cell.outcome = c.line.clone();
                    cell.state = c.state().to_owned();
                }
                if let Some(text) = b.gaps.get(&ck) {
                    cell.gap = links.text(text);
                    cell.frozen = cell.present;
                }
                if let Some(&r) = changed.get(&(row.case.as_str(), col.name.as_str())) {
                    cell.changed = true;
                    cell.change = r;
                }
                row.cells.push(cell);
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
