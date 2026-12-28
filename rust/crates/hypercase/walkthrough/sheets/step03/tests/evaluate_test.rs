// Ported from github.com/sdboyer/hypercase/walkthrough/sheets/step03/evaluate_test.go (38d7609).
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

// walkthrough/sheets/step03/tests/evaluate_test.rs

use std::sync::Arc;

use hypercase::archive::{Name, View};
use hypercase::decl::Output;
use hypercase::{RawSuite, Registration, Suite, T};

fn registration() -> Registration {
    let mut r = Registration::new();
    r.register([
        step03::project().into(),
        hypercase::root("step03").into(),
        hypercase::root_package().into(),
        evaluate().into(),
    ]);
    r
}

fn evaluate() -> RawSuite {
    Suite {
        name: Name::new("evaluate"),
        description: "Evaluates every cell of the sheet.".to_owned(),
        probe: None,
        outputs: vec![Output {
            pattern: "values.txt".to_owned(),
            description: "Each cell's value, one per line, in cell order.".to_owned(),
            inputs: Some(step03::cells()),
        }],
        run: Arc::new(|t: &T, input: &View| {
            let values = sheet::eval(input) // the cells under sheet/
                .unwrap_or_else(|err| t.fatal(err));
            t.write_file("values.txt", values.format());
        }),
        classifier: None,
    }
    .raw(Name::new("sheet"))
}

fn main() {
    hypercase::main(registration)
}
