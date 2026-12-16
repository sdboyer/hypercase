// Ported from github.com/sdboyer/hypercase/walkthrough/sheets/sheet/loop.go (368a072).
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

use jenny::fs::{Fs, MapFs};

use crate::formula::Expr;
use crate::r#move::{check_files, probe, refusal};
use crate::{BoxError, CellFile, parse_cell, read_cells};

/// Reports whether `r#loop` would change the sheet in fsys, and why not
/// when it wouldn't: the sheet has no cells, or its first cell, in cell
/// order, already holds a reference to itself and nothing else, however it
/// is spelled (=A1, = (A1)). A sheet holding something that is not a cell
/// file, or one that can't be read, is loopable: `r#loop` reports what is
/// wrong with it.
pub fn loopable(fsys: &dyn Fs) -> (String, bool) {
    probe(r#loop(fsys).err().as_ref())
}

/// Returns the sheet in fsys with its first cell, in cell order, replaced by
/// a reference to itself, so the sheet has a cycle: A1 becomes =A1. Every
/// other cell is kept byte for byte, and the sheet is at sheet/ in the
/// returned file system. It fails on anything under sheet/ that is not a
/// cell file, and on a sheet [`loopable`] declines, since it would then
/// change nothing. Go: Loop.
pub fn r#loop(fsys: &dyn Fs) -> Result<Box<dyn Fs>, BoxError> {
    let files = read_cells(fsys)?;
    check_files(&files)?;
    let why = loop_refusal(&files);
    if !why.is_empty() {
        return Err(refusal(why));
    }
    let out: MapFs = files
        .into_iter()
        .enumerate()
        .map(|(i, f)| {
            let data = if i == 0 {
                format!("={}\n", f.name).into_bytes()
            } else {
                f.data
            };
            (f.path, data)
        })
        .collect();
    Ok(Box::new(out))
}

/// Says why `r#loop` would leave a sheet's cells, in cell order,
/// unchanged, or is "" when it wouldn't.
pub(crate) fn loop_refusal(files: &[CellFile]) -> String {
    let Some(first) = files.first() else {
        return "the sheet has no cells".to_owned();
    };
    let Ok(c) = parse_cell(first) else {
        return String::new();
    };
    match &c.formula {
        Some(Expr::Ref(r)) if *r == c.name => format!("{} already refers to itself", c.name),
        _ => String::new(),
    }
}
