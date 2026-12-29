// Ported from github.com/sdboyer/hypercase/walkthrough/sheets/step04/evaluate_test.go (38d7609).
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

// walkthrough/sheets/step04/tests/evaluate_test.rs

use std::sync::Arc;

use hypercase::archive::{Name, View};
use hypercase::decl::{Inputs, Output};
use hypercase::{RawSuite, Registration, Suite, T};

// doc:begin suite
fn registration() -> Registration {
    let mut r = Registration::new();
    r.register([
        step04::project().into(),
        hypercase::root("step04").into(),
        hypercase::root_package().into(),
        step04::circular().into(),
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
                pattern: "values.txt".to_owned(),
                description: "Each cell's value, one per line, in cell order.".to_owned(),
                inputs: Some(step04::cells()),
            },
            Output {
                pattern: "error.txt".to_owned(),
                description: "Why the sheet can't be evaluated.".to_owned(),
                inputs: Some(Inputs::FromPositions),
            },
        ],
        run: Arc::new(|t: &T, input: &View| {
            let values = sheet::eval(input); // as in step 3
            let values = match values {
                Ok(values) => values,
                Err(err) => {
                    if !t.has(&[step04::circular()]) {
                        t.error(format!("can't evaluate the sheet: {err}"));
                    }
                    t.write_error(err);
                    return;
                }
            };
            if t.has(&[step04::circular()]) {
                t.error("evaluated a circular sheet");
            }
            t.write_file("values.txt", values.format());
        }),
        classifier: None,
    }
    .raw(Name::new("sheet"))
}

// doc:end suite

fn main() {
    hypercase::main(registration)
}
