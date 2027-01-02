// Ported from github.com/sdboyer/hypercase/walkthrough/sheets/tutorial/step10/evaluate_test.go (95db1046).
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

// walkthrough/sheets/tutorial/step10/tests/evaluate_test.rs

mod looped_test;
mod parse_test;

use std::sync::Arc;

use hypercase::archive::Name;
use hypercase::decl::{FormatType, Flaw, Inputs, Output};
use hypercase::{CrossCheck, Registration, RunFn, Suite, T};
use jenny::fs::Fs;

use looped_test::looped;
use parse_test::{Cells, cells_format, parse, sheet_format};

fn circular() -> Flaw {
    Flaw {
        name: Name::new("circular"),
        description: "Some cell's formula refers back to itself, directly or through other cells."
            .to_owned(),
    }
}

fn registration() -> Registration {
    let mut r = Registration::new();
    r.register([
        tutorial::project().into(),
        hypercase::root("tutorial/step10").into(),
        hypercase::root_package().into(),
        circular().into(),
        sheet_format().into(),
        cells_format().into(),
        hypercase::own([parse().into(), looped().into()]).into(),
        evaluate().into(),
        evaluate_iterative().into(),
        evaluators_agree().into(),
    ]);
    r
}

fn evaluate() -> Suite<Cells> {
    Suite {
        name: Name::new("evaluate"),
        description: "Evaluates every cell of the sheet.".to_owned(),
        probe: None,
        outputs: vec![
            Output {
                pattern: "table.txt".to_owned(),
                description: "The evaluated sheet as a fixed-width ASCII table.".to_owned(),
                inputs: Some(Inputs::All),
            },
            Output {
                pattern: "error.txt".to_owned(),
                description: "Why the sheet can't be evaluated.".to_owned(),
                inputs: Some(Inputs::All),
            },
        ],
        run: evaluate_with(sheet::eval_cells_fs),
        classifier: None,
    }
}

fn evaluate_iterative() -> Suite<Cells> {
    Suite {
        name: Name::new("evaluate-iterative"),
        description: "Evaluates every cell of the sheet with the second evaluator, which goes over the cells repeatedly.".to_owned(),
        probe: None,
        outputs: evaluate().outputs,
        run: evaluate_with(sheet::eval_cells_iterative_fs),
        classifier: None,
    }
}

/// Returns the test body that evaluate and evaluate-iterative share. The
/// body calls the given evaluator on the input.
fn evaluate_with(eval: fn(&dyn Fs) -> Result<Vec<u8>, sheet::BoxError>) -> RunFn<Cells> {
    Arc::new(move |t: &T, input: &Cells| {
        let out = match eval(input.view()) {
            Ok(out) => out,
            Err(err) => {
                if !t.has(&[circular()]) {
                    t.error(format!("can't evaluate the sheet: {err}"));
                }
                t.write_error(err);
                return;
            }
        };
        if t.has(&[circular()]) {
            t.error("evaluated a circular sheet");
        }
        t.write_file("table.txt", out);
    })
}

// doc:begin cross-check
fn evaluators_agree() -> CrossCheck {
    CrossCheck {
        name: Name::new("evaluators-agree"),
        description: "Each test whose name ends in -iterative commits the same files as the test without it, for every input.".to_owned(),
        tests: vec!["*-iterative".to_owned(), "*".to_owned()],
        files: Vec::new(),
    }
}

// doc:end cross-check

fn main() {
    hypercase::main(registration)
}
