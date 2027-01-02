// Ported from github.com/sdboyer/hypercase/walkthrough/sheets/step11/format/corpus_test.go (95db1046).
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

// walkthrough/sheets/step11/print/tests/corpus_test.rs

use std::sync::Arc;

use hypercase::archive::Name;
use hypercase::decl::Output;
use hypercase::{Registration, Suite, T};

// doc:begin register
fn registration() -> Registration {
    let mut r = Registration::new();
    r.register([
        step11::project().into(),
        hypercase::root("step11").into(),
        step11::circular().into(),
        step11::dangling().into(),
        step11::sheet_format().into(),
        step11::csv_format().into(),
        hypercase::r#use([step11::import().into(), step11::parse().into()]).into(), // computed here; their sections are left alone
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
            inputs: Some(step11::formulas()),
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
