// Ported from github.com/sdboyer/hypercase/walkthrough/sheets/sheet/calc.go (368a072).
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

use std::collections::HashMap;
use std::io::{self, Write};

use jenny::fs::Fs;

use crate::eval::append_value;
use crate::name::Pos;
use crate::{BoxError, parse, resolve};

/// Evaluates the sheet in fsys and writes its values to stdout as CSV, one
/// row of the sheet per line, from row 1 to the last row with a cell and
/// from column A to the last column with one. An empty cell is an empty
/// field. For each cell whose value is a division by zero of its own, in
/// cell order, it writes a warning to stderr.
/// It returns the error that stops the sheet being evaluated, and writes
/// nothing when there is one, and a writer's error as the writer returned
/// it.
pub fn calc(fsys: &dyn Fs, stdout: &mut dyn Write, stderr: &mut dyn Write) -> Result<(), BoxError> {
    let p = parse(fsys)?;
    let g = resolve(&p)?;
    let (vals, divs) = g.evaluate_divs();

    let mut last = Pos::default();
    let mut at = HashMap::with_capacity(p.cells.len());
    for c in &p.cells {
        last.col = last.col.max(c.pos.col);
        last.row = last.row.max(c.pos.row);
        at.insert(c.pos, vals.0.get(&c.name).copied().unwrap_or(0.0));
    }
    let mut out = Vec::new();
    for row in 1..=last.row {
        for col in 1..=last.col {
            if col > 1 {
                out.push(b',');
            }
            if let Some(&v) = at.get(&Pos { col, row }) {
                append_value(&mut out, v);
            }
        }
        out.push(b'\n');
    }
    write(stdout, &out)?;

    let mut warn = Vec::new();
    for c in &divs {
        warn.extend_from_slice(format!("{}: divides by zero\n", c.name).as_bytes());
    }
    if !warn.is_empty() {
        write(stderr, &warn)?;
    }
    Ok(())
}

/// Go: w.Write(b). A Go writer writes all of b or fails, as `write_all`
/// does, and Go calls it even for an empty b, as `write_all` does not.
fn write(w: &mut dyn Write, b: &[u8]) -> io::Result<()> {
    if b.is_empty() {
        w.write(b).map(drop)
    } else {
        w.write_all(b)
    }
}
