// Ported from github.com/sdboyer/hypercase/internal/cells/cells.go (38d7609).
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

use std::collections::BTreeMap;

use crate::archive::{CaseKind, CheckedArchive, GAPS, OUT, PERTURBATION, VARIANT, VIA, split_case};

/// A cell, named by its case and its column. `kind` and `name` are empty
/// for the base's cells.
#[derive(Clone, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Cell {
    pub kind: String,
    pub name: String,
    pub column: String,
}

/// Go: strings.Cut, of which the found flag is dropped.
fn cut<'a>(s: &'a str, sep: &str) -> (&'a str, &'a str) {
    s.split_once(sep).unwrap_or((s, ""))
}

/// The cell the named section's name gives, that of a column's
/// `out/<column>/…` or `via/<column>/…` in any case, or `None` when it
/// gives none. Go: Of, returning `(Cell, bool)`.
pub fn of(section: &str) -> Option<Cell> {
    let (case, rest) = split_case(section);
    let (top, below) = rest.split_once('/')?;
    if top != OUT && top != VIA {
        return None;
    }
    let (col, _) = cut(below, "/");
    let (kind, name) = match case {
        Some((kind, name)) => (kind.as_str().to_owned(), name.to_owned()),
        None => (String::new(), String::new()),
    };
    Some(Cell {
        kind,
        name,
        column: col.to_owned(),
    })
}

/// Whether the named section, one whose name gives a cell, is part of that
/// cell. An `out/<column>/…` is. A `via/<column>/…` is a file lift's
/// product, part of the lift's cell and of no other column's, so it is
/// unless `file_lifts` gives its column false. `file_lifts` says, of the
/// columns over the archive's corpus that the caller knows, which are file
/// lifts. A column it doesn't hold may be a file lift, so a `via/` of one
/// is part of its cell; an empty map, Go's nil, knows no column.
pub fn part(section: &str, file_lifts: &BTreeMap<String, bool>) -> bool {
    let (_, rest) = split_case(section);
    let Some(col) = rest.strip_prefix("via/") else {
        return true;
    };
    let (col, _) = cut(col, "/");
    file_lifts.get(col).copied().unwrap_or(true)
}

/// The gaps line that marks a cell.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Mark {
    /// Empty for the base, or `variant/<name>` or `perturbation/<name>` for
    /// one of its variants.
    pub case: String,
    /// The section that holds the line: `gaps`, for the base's cells and a
    /// perturbation's variant's, or `variant/<name>/gaps`, for a hand-written
    /// variant's.
    pub gaps: String,
    /// The line's number in `gaps`.
    pub line: usize,
}

/// The cells the archive's gaps lines mark, with the line that marks each:
/// the base's gaps mark the base's cells and, by lines that name a
/// perturbation, its variant's; a hand-written variant's gaps mark its own.
/// Go: Marks, of an archive that Check passes, as strip and the
/// root-package check give it.
pub fn marks(a: &CheckedArchive) -> BTreeMap<Cell, Mark> {
    let mut m = BTreeMap::new();
    for g in a.gaps() {
        let mut c = Cell {
            column: g.column.clone(),
            ..Cell::default()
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
                case: cs,
                gaps: GAPS.to_owned(),
                line: g.line,
            },
        );
    }
    for v in a.variants() {
        if v.kind != CaseKind::Variant {
            continue;
        }
        for g in &v.gaps {
            m.insert(
                Cell {
                    kind: VARIANT.to_owned(),
                    name: v.name.clone(),
                    column: g.column.clone(),
                },
                Mark {
                    case: v.case(),
                    gaps: format!("{}{GAPS}", v.prefix()),
                    line: g.line,
                },
            );
        }
    }
    m
}

#[cfg(test)]
mod cells_test;
