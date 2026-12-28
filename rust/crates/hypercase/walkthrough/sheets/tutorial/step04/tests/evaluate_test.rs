// Ported from github.com/sdboyer/hypercase/walkthrough/sheets/tutorial/step04/evaluate_test.go (95db1046).
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

// walkthrough/sheets/tutorial/step04/tests/evaluate_test.rs

use std::sync::Arc;

use hypercase::archive::{Name, View};
use hypercase::decl::{Flaw, Inputs, Output};
use hypercase::{RawSuite, Registration, Suite, T};

// A flaw names a known invalid condition in an input.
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
        hypercase::root("tutorial/step04").into(),
        hypercase::root_package().into(),
        circular().into(),
        evaluate().into(),
    ]);
    r
}

fn evaluate() -> RawSuite {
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
        run: Arc::new(|t: &T, input: &View| {
            let out = match sheet::eval_table_fs(input) {
                Ok(out) => out,
                Err(err) => {
                    // Only fail if this input did not declare the circular flaw.
                    if !t.has(&[circular()]) {
                        t.error(format!("can't evaluate the sheet: {err}"));
                    }
                    // Records the error message in out/evaluate/rust/error.txt.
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
    .raw(Name::new("sheet"))
}

fn main() {
    hypercase::main(registration)
}
