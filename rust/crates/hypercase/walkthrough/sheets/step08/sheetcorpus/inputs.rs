// Ported from github.com/sdboyer/hypercase/walkthrough/sheets/step08/sheetcorpus/inputs.go (368a072).
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

// walkthrough/sheets/step08/sheetcorpus/inputs.rs

use std::error::Error;
use std::sync::Arc;

use hypercase::archive::View;
use hypercase::decl::{Inputs, Range};
use jenny::fs::Fs;

/// Maps an output file to every cell of the sheet, whole: a cell's value
/// depends on the cells its formula refers to, and theirs on others.
pub fn cells() -> Inputs {
    Inputs::Func(Arc::new(|input, _| {
        // Go's fs.Glob(in, "sheet/*"), which finds nothing in a view with
        // no sheet/.
        let Ok(cells) = input.read_dir("sheet") else {
            return Ok(Vec::new());
        };
        Ok(cells
            .iter()
            .map(|c| Range {
                path: format!("sheet/{}", c.name()),
                ..Range::default() // 0, 0: the whole file
            })
            .collect())
    }))
}

/// Maps an output file to the cells that hold a formula, whole: the cells
/// format prints.
pub fn formulas() -> Inputs {
    Inputs::Func(Arc::new(|input, _| {
        let p = sheet::parse(input)?;
        let mut rs = Vec::new();
        for name in p.formulas() {
            rs.push(Range {
                path: format!("sheet/{name}"),
                ..Range::default()
            });
        }
        Ok(rs)
    }))
}

/// Finds the lines an error points at, sheet::positions's: each line it
/// names, or the whole file for a position about the file as a whole,
/// whose line is 0. Its paths are in the input view already, so it doesn't
/// read the view.
pub(crate) fn positions(_: &View, err: &(dyn Error + 'static)) -> Vec<Range> {
    let positions = sheet::positions(err);
    let mut rs = Vec::new();
    for p in positions.unwrap_or_default() {
        rs.push(Range {
            path: p.path,
            start: p.line,
            end: p.line,
        });
    }
    rs
}
