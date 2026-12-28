// Ported from github.com/sdboyer/hypercase/walkthrough/sheets/step12/format/corpus_test.go (95db1046).
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

// walkthrough/sheets/step12/format/tests/corpus_test.rs

use std::sync::Arc;

use hypercase::archive::Name;
use hypercase::decl::Output;
use hypercase::{Registration, Suite, T};

// doc:begin register
fn registration() -> Registration {
    let mut r = Registration::new();
    r.register([
        step12::project().into(),
        hypercase::root("step12").into(),
        step12::circular().into(),
        step12::dangling().into(),
        step12::sheet_type().into(),
        step12::csv_type().into(),
        hypercase::r#use([step12::import().into(), step12::parse().into()]).into(), // computed here; their sections are left alone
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
            inputs: Some(step12::formulas()),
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
