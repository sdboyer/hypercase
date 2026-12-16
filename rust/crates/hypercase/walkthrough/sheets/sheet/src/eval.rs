// Ported from github.com/sdboyer/hypercase/walkthrough/sheets/sheet/eval.go (368a072).
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

use std::collections::BTreeMap;
use std::rc::Rc;

use crate::Cell;
use crate::formula::{Expr, append_number};
use crate::name::compare_names;
use crate::resolve::Graph;

/// Maps each cell's name to its value. A division by zero gives NaN, which
/// [`Values::format`] writes as #DIV/0!, and a result too large for a
/// float64 gives +Inf, which it writes as #NUM!. Either passes through every
/// operation that reads it, and where an operation reads both, its left
/// operand's wins. Since NaN equals nothing, `==` never reports Values
/// holding a NaN equal.
///
/// Go's Values is a map type, `map[string]float64`; this wraps one, and
/// [`Values::from`] builds one from a literal list of names and values.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Values(pub BTreeMap<String, f64>);

impl<const N: usize> From<[(&str, f64); N]> for Values {
    fn from(values: [(&str, f64); N]) -> Values {
        Values(
            values
                .into_iter()
                .map(|(name, v)| (name.to_owned(), v))
                .collect(),
        )
    }
}

impl Values {
    /// Writes each cell and its value, one per line, in cell order: A1 6.
    pub fn format(&self) -> Vec<u8> {
        let mut names: Vec<&String> = self.0.keys().collect();
        names.sort_by(|a, b| compare_names(a, b));
        let mut b = Vec::new();
        for name in names {
            b.extend_from_slice(name.as_bytes());
            b.push(b' ');
            append_value(&mut b, self.0[name]);
            b.push(b'\n');
        }
        b
    }
}

pub(crate) fn append_value(b: &mut Vec<u8>, v: f64) {
    if v.is_nan() {
        b.extend_from_slice(b"#DIV/0!");
    } else if v.is_infinite() {
        b.extend_from_slice(b"#NUM!");
    } else if v == 0.0 {
        b.push(b'0'); // and never -0
    } else {
        append_number(b, v);
    }
}

/// Go: divZero.
const DIV_ZERO: f64 = f64::NAN;
/// Go: overflow.
const OVERFLOW: f64 = f64::INFINITY;

fn is_fault(v: f64) -> bool {
    v.is_nan() || v.is_infinite()
}

impl Graph {
    /// Computes the value of every cell.
    pub fn evaluate(&self) -> Values {
        self.evaluate_divs().0
    }

    /// Computes the value of every cell, and returns as well the cells whose
    /// value is a division by zero of their own, in cell order. Go:
    /// evaluate, beside Evaluate.
    pub(crate) fn evaluate_divs(&self) -> (Values, Vec<Rc<Cell>>) {
        let mut vals = Values::default();
        let mut divs = Vec::new();
        for c in &self.order {
            let Some(formula) = &c.formula else {
                vals.0.insert(c.name.clone(), c.value);
                continue;
            };
            let mut ev = Evaluator {
                vals: &vals,
                divided: false,
            };
            let v = ev.eval(formula);
            let divided = ev.divided;
            vals.0.insert(c.name.clone(), v);
            if divided {
                divs.push(c.clone());
            }
        }
        // The positions of distinct cells differ, so the order is total.
        divs.sort_by(|a, b| a.pos.compare(b.pos));
        (vals, divs)
    }
}

pub(crate) struct Evaluator<'a> {
    pub(crate) vals: &'a Values,
    /// Some division in the formula had a zero divisor.
    pub(crate) divided: bool,
}

impl Evaluator<'_> {
    /// Go: evaluator.eval, whose panic on an unknown expression the enum
    /// rules out.
    pub(crate) fn eval(&mut self, e: &Expr) -> f64 {
        match e {
            Expr::Number(v) => *v,
            // Go reads a missing name as 0.
            Expr::Ref(r) => self.vals.0.get(r).copied().unwrap_or(0.0),
            Expr::Binary { op, l, r } => {
                // A fault stops the formula: nothing to its right is
                // evaluated, so a division past it never runs, and never
                // warns.
                let l = self.eval(l);
                if is_fault(l) {
                    return l;
                }
                let r = self.eval(r);
                if is_fault(r) {
                    return r;
                }
                let v = match op {
                    b'+' => l + r,
                    b'-' => l - r,
                    b'*' => l * r,
                    b'/' => {
                        if r == 0.0 {
                            self.divided = true;
                            return DIV_ZERO;
                        }
                        l / r
                    }
                    // Go's switch has no default, and leaves v 0; the
                    // parser makes no other operator.
                    _ => 0.0,
                };
                if v.is_infinite() {
                    return OVERFLOW;
                }
                v
            }
        }
    }
}
