// Ported from github.com/sdboyer/hypercase/walkthrough/sheets/sheet/resolve.go (368a072).
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

use std::collections::HashMap;
use std::rc::Rc;

use crate::error::{CODE_CYCLE, CODE_DANGLING, new_error};
use crate::{BoxError, Cell, Parsed};

/// A parsed sheet whose cells are ordered so that each comes after the
/// cells it refers to.
#[derive(Clone, Debug)]
pub struct Graph {
    pub(crate) order: Vec<Rc<Cell>>,
}

impl Graph {
    /// The cells' names in the order [`Graph::evaluate`] computes them.
    pub fn order(&self) -> Vec<String> {
        self.order.iter().map(|c| c.name.clone()).collect()
    }
}

/// Go: the states of Resolve's walk, unvisited, visiting and done.
#[derive(Clone, Copy, PartialEq, Eq)]
enum State {
    Unvisited,
    Visiting,
    Done,
}

/// Orders the cells of p so that each comes after the cells it refers to.
/// It fails with S202 on the first reference, in cell order, to a cell p
/// doesn't have, and otherwise with S201 on the first cycle it finds. A
/// cycle's message starts from its first cell in cell order: A1 -> B1 -> A1:
/// cycle.
///
/// Go keys the walk by the cells' pointers; here a cell is its index in p.
pub fn resolve(p: &Parsed) -> Result<Graph, BoxError> {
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

    struct Walk<'a> {
        p: &'a Parsed,
        by_name: HashMap<&'a str, usize>,
        state: Vec<State>,
        stack: Vec<usize>,
        order: Vec<Rc<Cell>>,
    }

    impl Walk<'_> {
        // STACK: recursion as deep as the longest chain of references.
        fn visit(&mut self, c: usize) -> Result<(), BoxError> {
            match self.state[c] {
                State::Done => return Ok(()),
                State::Visiting => {
                    let at = self
                        .stack
                        .iter()
                        .position(|&s| s == c)
                        .expect("on the stack");
                    let cells: Vec<&Cell> = self.stack[at..]
                        .iter()
                        .map(|&s| &*self.p.cells[s])
                        .collect();
                    return Err(cycle_error(&cells));
                }
                State::Unvisited => {}
            }
            self.state[c] = State::Visiting;
            self.stack.push(c);
            let p = self.p;
            for r in &p.cells[c].refs {
                self.visit(self.by_name[r.as_str()])?;
            }
            self.stack.pop();
            self.state[c] = State::Done;
            self.order.push(p.cells[c].clone());
            Ok(())
        }
    }

    let mut w = Walk {
        p,
        by_name,
        state: vec![State::Unvisited; p.cells.len()],
        stack: Vec::new(),
        order: Vec::new(),
    };
    for c in 0..p.cells.len() {
        w.visit(c)?;
    }
    Ok(Graph { order: w.order })
}

/// Reports the cycle through cells, each referring to the next and the last
/// to the first. Go: cycleError.
pub(crate) fn cycle_error(cells: &[&Cell]) -> BoxError {
    let mut first = 0;
    for (i, c) in cells.iter().enumerate() {
        if c.pos.compare(cells[first].pos).is_lt() {
            first = i;
        }
    }
    let cells: Vec<&Cell> = cells[first..]
        .iter()
        .chain(&cells[..first])
        .copied()
        .collect();
    let mut names = Vec::with_capacity(cells.len() + 1);
    let mut at = Vec::with_capacity(cells.len());
    for c in &cells {
        names.push(c.name.as_str());
        at.extend(c.at());
    }
    names.push(&cells[0].name);
    new_error(CODE_CYCLE, at, format!("{}: cycle", names.join(" -> ")))
}
