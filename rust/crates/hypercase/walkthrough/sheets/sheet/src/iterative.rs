// Ported from github.com/sdboyer/hypercase/walkthrough/sheets/sheet/iterative.go (95db1046).
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

use std::collections::HashMap;

use jenny::fs::Fs;

use crate::error::{CODE_DANGLING, new_error};
use crate::eval::Evaluator;
use crate::resolve::cycle_error;
use crate::table::eval_cells_fs_with;
use crate::{BoxError, Cell, Parsed, Values};

/// Reads the cell files under cells/ in fsys, evaluates them, and returns
/// the evaluated ASCII table. It returns the same results as
/// [`eval_cells_fs`](crate::eval_cells_fs), but uses a different
/// algorithm: instead of sorting the cells first, it goes over them
/// repeatedly.
pub fn eval_cells_iterative_fs(fsys: &dyn Fs) -> Result<Vec<u8>, BoxError> {
    eval_cells_fs_with(fsys, eval_iterative)
}

/// Computes the value of every cell of p without sorting the cells first.
/// It goes over the cells repeatedly. On each pass it computes every cell
/// whose references all have values already, and it stops after a pass
/// that computes no new cell. Any cell that still has no value is on a
/// cycle, or refers to a cell that is. Its values and errors are the same
/// as those of [`resolve`](crate::resolve) and
/// [`Graph::evaluate`](crate::Graph::evaluate).
///
/// Go keys its walk by the cells' pointers; here a cell is its index in p.
fn eval_iterative(p: &Parsed) -> Result<Values, BoxError> {
    let mut by_name: HashMap<&str, usize> = HashMap::with_capacity(p.cells.len());
    for (i, c) in p.cells.iter().enumerate() {
        by_name.insert(&c.name, i);
    }
    for c in &p.cells {
        for r in &c.refs {
            if !by_name.contains_key(r.as_str()) {
                return Err(new_error(
                    CODE_DANGLING,
                    c.at(),
                    format!("{}: {r} doesn't exist", c.name),
                ));
            }
        }
    }

    let mut vals = Values::default();
    let mut computed = true;
    while computed {
        computed = false;
        for c in &p.cells {
            if vals.0.contains_key(&c.name) || !c.refs.iter().all(|r| vals.0.contains_key(r)) {
                continue;
            }
            let v = match &c.formula {
                None => c.value,
                Some(formula) => Evaluator {
                    vals: &vals,
                    divided: false,
                }
                .eval(formula),
            };
            vals.0.insert(c.name.clone(), v);
            computed = true;
        }
    }
    if vals.0.len() == p.cells.len() {
        return Ok(vals);
    }

    // The cycle resolve reports is the one this walk ends on: from the
    // first cell with no value, in cell order, to the first reference of
    // each that has none.
    let valued = |name: &str| vals.0.contains_key(name);
    let mut walk: Vec<usize> = Vec::new();
    let mut c = p
        .cells
        .iter()
        .position(|c| !valued(&c.name))
        .expect("a cell with no value");
    while !walk.contains(&c) {
        walk.push(c);
        let r = p.cells[c]
            .refs
            .iter()
            .find(|r| !valued(r))
            .expect("a cell with no value refers to one");
        c = by_name[r.as_str()];
    }
    let from = walk.iter().position(|&w| w == c).expect("on the walk");
    let cells: Vec<&Cell> = walk[from..].iter().map(|&w| &*p.cells[w]).collect();
    Err(cycle_error(&cells))
}
