// Ported from github.com/sdboyer/hypercase/walkthrough/sheets/tutorial/step08/evaluate_test.go (95db1046).
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

// walkthrough/sheets/tutorial/step08/tests/evaluate_test.rs

mod looped_test;
mod parse_test;

use std::sync::Arc;

use hypercase::archive::Name;
use hypercase::decl::{FormatType, Flaw, Inputs, Output};
use hypercase::{Registration, Suite, T};

use looped_test::looped;
use parse_test::{Cells, cells_format, parse, sheet_format};

fn circular() -> Flaw {
    Flaw {
        name: Name::new("circular"),
        description: "Some cell's formula refers back to itself, directly or through other cells."
            .to_owned(),
    }
}

// doc:begin register
fn registration() -> Registration {
    let mut r = Registration::new();
    r.register([
        tutorial::project().into(),
        hypercase::root("tutorial/step08").into(),
        hypercase::root_package().into(),
        circular().into(),
        sheet_format().into(),
        cells_format().into(),
        hypercase::own([parse().into(), looped().into()]).into(),
        evaluate().into(),
    ]);
    r
}

// doc:end register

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
        run: Arc::new(|t: &T, input: &Cells| {
            let out = match sheet::eval_cells_fs(input.view()) {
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
        }),
        classifier: None,
    }
}

fn main() {
    hypercase::main(registration)
}
