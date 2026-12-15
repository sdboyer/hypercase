// Ported from github.com/sdboyer/hypercase/walkthrough/sheets/sheet/name.go (368a072).
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

use std::cmp::Ordering;
use std::fmt;

// A sheet's bounds: columns A to XFD, rows 1 to 1048576.
pub(crate) const LAST_COL: usize = 16384;
pub(crate) const LAST_ROW: usize = 1048576;

/// A cell's place: its column and row, both counted from 1. Go: pos.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub(crate) struct Pos {
    pub(crate) col: usize,
    pub(crate) row: usize,
}

/// Reads a cell name such as B12: one to three capital letters, then a row
/// number with no leading zero, within a sheet's bounds. Go: parseName,
/// which reads the name's bytes, as this does.
pub(crate) fn parse_name(s: &[u8]) -> Option<Pos> {
    let mut i = 0;
    while i < s.len() && s[i].is_ascii_uppercase() {
        i += 1;
    }
    if i == 0 || i > 3 || i == s.len() || s[i] == b'0' || s.len() - i > 7 {
        return None;
    }
    let mut p = Pos::default();
    for &c in &s[..i] {
        p.col = p.col * 26 + usize::from(c - b'A') + 1;
    }
    for &c in &s[i..] {
        if !c.is_ascii_digit() {
            return None;
        }
        p.row = p.row * 10 + usize::from(c - b'0');
    }
    if p.col > LAST_COL || p.row > LAST_ROW {
        return None;
    }
    Some(p)
}

/// The cell's name. Go: pos.String.
impl fmt::Display for Pos {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let mut col = Vec::new();
        let mut c = self.col;
        while c > 0 {
            col.push(b'A' + ((c - 1) % 26) as u8);
            c = (c - 1) / 26;
        }
        col.reverse();
        let col = std::str::from_utf8(&col).expect("a column's letters are ASCII");
        write!(f, "{col}{}", self.row)
    }
}

impl Pos {
    /// Orders cells row by row, then column by column. Go: pos.compare.
    pub(crate) fn compare(self, q: Pos) -> Ordering {
        self.row.cmp(&q.row).then(self.col.cmp(&q.col))
    }
}

/// Orders names in cell order. A string that is not a cell name sorts after
/// every cell name, and among such strings, byte by byte. Go: compareNames.
pub(crate) fn compare_names(a: &str, b: &str) -> Ordering {
    match (parse_name(a.as_bytes()), parse_name(b.as_bytes())) {
        (Some(p), Some(q)) => p.compare(q),
        (Some(_), None) => Ordering::Less,
        (None, Some(_)) => Ordering::Greater,
        (None, None) => a.cmp(b),
    }
}
