// Ported from github.com/sdboyer/hypercase/walkthrough/sheets/step03/sheetcorpus/inputs.go (368a072).
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

// walkthrough/sheets/step03/sheetcorpus/inputs.rs

use std::sync::Arc;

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
