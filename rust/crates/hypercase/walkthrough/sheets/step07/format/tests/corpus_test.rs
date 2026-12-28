// Ported from github.com/sdboyer/hypercase/walkthrough/sheets/step07/format/corpus_test.go (38d7609).
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

// walkthrough/sheets/step07/format/tests/corpus_test.rs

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
        step07::circular().into(),
        step07::dangling().into(),
        step07::sheet_type().into(),
        hypercase::r#use([step07::parse().into()]).into(), // computed here; parse's sections are left alone
        hypercase::own([format().into()]).into(),
    ]);
    r
}

// doc:end register

fn format() -> Suite<sheet::Parsed> {
    Suite {
        name: Name::new("format"),
        description: "Prints each formula back in canonical form.".to_owned(),
        probe: Some(Arc::new(|p: &sheet::Parsed| {
            if p.formulas().is_empty() {
                return Err("no formulas".to_owned());
            }
            Ok(())
        })),
        outputs: vec![Output {
            pattern: "formulas.txt".to_owned(),
            description: "Each formula cell and its formula, in cell order.".to_owned(),
            inputs: Some(step07::formulas()),
        }],
        run: Arc::new(|t: &T, p: &sheet::Parsed| {
            t.write_file("formulas.txt", sheet::format(p));
        }),
        classifier: None,
    }
}

fn main() {
    hypercase::main(registration)
}
