// Ported from github.com/sdboyer/hypercase/walkthrough/sheets/step10/format/corpus_test.go (95db1046).
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

// walkthrough/sheets/step10/print/tests/corpus_test.rs

use std::sync::Arc;

use hypercase::archive::Name;
use hypercase::decl::Output;
use hypercase::{Registration, Suite, T};

// doc:begin register
fn registration() -> Registration {
    let mut r = Registration::new();
    r.register([
        step10::project().into(),
        hypercase::root("step10").into(),
        step10::circular().into(),
        step10::dangling().into(),
        step10::sheet_format().into(),
        step10::csv_format().into(),
        hypercase::r#use([step10::import().into(), step10::parse().into()]).into(), // computed here; their sections are left alone
        hypercase::own([print().into()]).into(),
    ]);
    r
}

// doc:end register

fn print() -> Suite<sheet::Parsed> {
    Suite {
        name: Name::new("print"),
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
            inputs: Some(step10::formulas()),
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
