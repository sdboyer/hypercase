// Ported from github.com/sdboyer/hypercase/walkthrough/sheets/step05/corpus_test.go (38d7609).
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

// walkthrough/sheets/step05/tests/corpus_test.rs

use std::sync::Arc;

use hypercase::archive::{Name, View};
use hypercase::decl::{Inputs, Output};
use hypercase::{RawSuite, Registration, Suite, T};

// doc:begin evaluate
fn registration() -> Registration {
    let mut r = Registration::new();
    r.register([
        step05::project().into(),
        hypercase::root("step05").into(),
        hypercase::root_package().into(),
        step05::malformed().into(),
        step05::circular().into(),
        step05::dangling().into(),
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
                inputs: Some(step05::cells()),
            },
            Output {
                pattern: "error.txt".to_owned(),
                description: "Why the sheet can't be evaluated.".to_owned(),
                inputs: Some(Inputs::FromPositions),
            },
        ],
        run: Arc::new(|t: &T, input: &View| {
            let values = sheet::eval(input);
            let bad = t.has(&[step05::malformed(), step05::circular(), step05::dangling()]);
            let values = match values {
                Ok(values) => values,
                Err(err) => {
                    if !bad {
                        t.error(format!("can't evaluate the sheet: {err}"));
                    }
                    t.write_error(err);
                    return;
                }
            };
            if bad {
                t.error("evaluated a malformed, circular or dangling sheet");
            }
            t.write_file("values.txt", values.format());
        }),
        classifier: None,
    }
    .raw(Name::new("sheet"))
}

fn main() {
    hypercase::main(registration)
}

// doc:end evaluate
