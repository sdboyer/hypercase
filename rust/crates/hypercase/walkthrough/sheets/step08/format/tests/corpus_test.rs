// Ported from github.com/sdboyer/hypercase/walkthrough/sheets/step08/format/corpus_test.go (38d7609).
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

// walkthrough/sheets/step08/format/tests/corpus_test.rs

use std::sync::Arc;

use hypercase::archive::Name;
use hypercase::decl::Output;
use hypercase::{Registration, Suite, T};

fn registration() -> Registration {
    let mut r = Registration::new();
    r.register([
        step08::project().into(),
        hypercase::root("step08").into(),
        step08::circular().into(),
        step08::dangling().into(),
        step08::sheet_type().into(),
        hypercase::r#use([step08::parse().into()]).into(), // computed here; parse's sections are left alone
        hypercase::own([format().into()]).into(),
    ]);
    r
}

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
            inputs: Some(step08::formulas()),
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
