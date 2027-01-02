// Ported from github.com/sdboyer/hypercase/walkthrough/sheets/step06/corpus_test.go (38d7609).
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

// walkthrough/sheets/step06/tests/corpus_test.rs

use std::sync::Arc;

use hypercase::archive::Name;
use hypercase::decl::Output;
use hypercase::{Registration, Suite, T};

// doc:begin evaluate
fn registration() -> Registration {
    let mut r = Registration::new();
    r.register([
        step06::project().into(),
        hypercase::root("step06").into(),
        hypercase::root_package().into(),
        step06::malformed().into(),
        step06::circular().into(),
        step06::dangling().into(),
        step06::sheet_format().into(),
        hypercase::own([
            step06::parse().into(),
            step06::resolve().into(),
            evaluate().into(),
        ])
        .into(),
    ]);
    r
}

fn evaluate() -> Suite<sheet::Graph> {
    Suite {
        name: Name::new("evaluate"),
        description: "Evaluates every cell of the sheet.".to_owned(),
        probe: None,
        outputs: vec![Output {
            pattern: "values.txt".to_owned(),
            description: "Each cell's value, one per line, in cell order.".to_owned(),
            inputs: Some(step06::cells()),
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

// doc:end evaluate
