// Ported from github.com/sdboyer/hypercase/walkthrough/sheets/sheet/move.go (8359db6).
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

use std::fmt;

use jenny::fs::{Fs, MapFs};

use crate::error::find;
use crate::formula::{TokenKind, lex};
use crate::name::{LAST_ROW, Pos, parse_name};
use crate::{BoxError, CellFile, check_file, cut_line, read_cells, trim_left};

/// Reports whether [`move_down`] would move the sheet in fsys, and why not
/// when it wouldn't: the sheet has no cells, or a cell, or a reference in a
/// formula, is on the last row, with no row below it. A sheet holding
/// something that is not a cell file, or one that can't be read, is
/// movable: [`move_down`] reports what is wrong with it.
pub fn movable(fsys: &dyn Fs) -> (String, bool) {
    probe(move_down(fsys).err().as_ref())
}

/// Returns the sheet in fsys moved one row down: A1 becomes A2, and every
/// reference in a formula is rewritten to the moved cell, so =B1*2 becomes
/// =B2*2. Everything else in each cell's file is kept byte for byte, and a
/// cell that is not a formula moves unchanged, however malformed. A
/// reference to a missing cell moves too. The sheet is at sheet/ in the
/// returned file system. It fails on anything under sheet/ that is not a
/// cell file, and on a sheet [`movable`] declines.
pub fn move_down(fsys: &dyn Fs) -> Result<Box<dyn Fs>, BoxError> {
    let files = read_cells(fsys)?;
    let at = check_files(&files)?;
    move_down_files(&files, &at)
}

/// Returns each cell file's position, and fails on the first file, in cell
/// order, that can't be a cell.
pub(crate) fn check_files(files: &[CellFile]) -> Result<Vec<Pos>, BoxError> {
    files.iter().map(check_file).collect()
}

/// Why a perturbation can't apply to a sheet: a fact about the sheet, not
/// something wrong with it. Go: refusal.
#[derive(Debug)]
pub(crate) struct Refusal(String);

impl fmt::Display for Refusal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for Refusal {}

/// Go: the conversion refusal(why), as an error.
pub(crate) fn refusal(why: String) -> BoxError {
    Box::new(Refusal(why))
}

/// Answers a perturbation's probe from the error the perturbation gave on the
/// sheet, or `None` (Go's nil) when it gave none: it declines the sheet,
/// with the reason, on a refusal, and lets the sheet through on any other
/// error, for the perturbation to report.
pub(crate) fn probe(err: Option<&BoxError>) -> (String, bool) {
    match err.and_then(|err| find::<Refusal>(&**err)) {
        Some(r) => (r.0.clone(), false),
        None => (String::new(), true),
    }
}

/// Moves cell files, at their positions, one row down. It refuses a sheet
/// with no cells, which it would leave unchanged, and one with a cell or
/// reference on the last row. Go: moveDown, beside MoveDown.
fn move_down_files(files: &[CellFile], at: &[Pos]) -> Result<Box<dyn Fs>, BoxError> {
    if files.is_empty() {
        return Err(refusal("the sheet has no cells".to_owned()));
    }
    let mut out = Vec::with_capacity(files.len());
    for (f, p) in files.iter().zip(at) {
        if p.row == LAST_ROW {
            return Err(refusal(format!(
                "{} is on the last row, so it can't move down",
                f.name
            )));
        }
        let data = move_refs(&f.name, &f.data)?;
        let moved = Pos {
            col: p.col,
            row: p.row + 1,
        };
        out.push((format!("sheet/{moved}"), data));
    }
    Ok(Box::new(out.into_iter().collect::<MapFs>()))
}

/// Rewrites each reference in the formula on a cell file's first line to
/// the cell one row down. It refuses a reference on the last row.
fn move_refs(name: &str, data: &[u8]) -> Result<Vec<u8>, BoxError> {
    let (line, _) = cut_line(data);
    let eq = line.len() - trim_left(line, b" \t").len();
    if eq == line.len() || line[eq] != b'=' {
        return Ok(data.to_vec());
    }
    let src = eq + 1;
    let mut out = Vec::new();
    let mut done = 0;
    for t in lex(&line[src..]) {
        if t.kind != TokenKind::Ref {
            continue;
        }
        let p = parse_name(t.text).expect("a reference token is a cell name");
        if p.row == LAST_ROW {
            return Err(refusal(format!(
                "{name}: {} is on the last row, so it can't move down",
                std::str::from_utf8(t.text).expect("a cell name is ASCII")
            )));
        }
        let off = src + t.off;
        out.extend_from_slice(&data[done..off]);
        let moved = Pos {
            col: p.col,
            row: p.row + 1,
        };
        out.extend_from_slice(moved.to_string().as_bytes());
        done = off + t.text.len();
    }
    out.extend_from_slice(&data[done..]);
    Ok(out)
}
