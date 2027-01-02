// Ported from github.com/sdboyer/hypercase/walkthrough/sheets/step07/corpus_test.go (38d7609).
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

// walkthrough/sheets/step07/tests/corpus_test.rs

use std::sync::Arc;

use hypercase::archive::Name;
use hypercase::decl::Output;
use hypercase::{Registration, Suite, T};

// doc:begin register
fn registration() -> Registration {
    let mut r = Registration::new();
    r.register([
        step07::project().into(),
        hypercase::root("step07").into(),
        hypercase::root_package().into(),
        step07::malformed().into(),
        step07::circular().into(),
        step07::dangling().into(),
        step07::sheet_format().into(),
        hypercase::own([
            step07::parse().into(),
            step07::resolve().into(),
            evaluate().into(),
        ])
        .into(),
        hypercase::own([step07::looped().into(), step07::renamed().into()]).into(),
    ]);
    r
}

// doc:end register

fn evaluate() -> Suite<sheet::Graph> {
    Suite {
        name: Name::new("evaluate"),
        description: "Evaluates every cell of the sheet.".to_owned(),
        probe: None,
        outputs: vec![Output {
            pattern: "values.txt".to_owned(),
            description: "Each cell's value, one per line, in cell order.".to_owned(),
            inputs: Some(step07::cells()),
        }],
        run: Arc::new(|t: &T, g: &sheet::Graph| {
            t.write_file("values.txt", g.evaluate().format());
        }),
        classifier: None,
    }
}

fn main() {
    hypercase::main(registration)
}
