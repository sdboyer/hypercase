// Ported from github.com/sdboyer/hypercase/walkthrough/sheets/step05/format/corpus_test.go (38d7609).
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

// walkthrough/sheets/step05/format/tests/corpus_test.rs

use std::sync::Arc;

use hypercase::archive::{Name, View};
use hypercase::decl::{Inputs, Output};
use hypercase::{RawSuite, Registration, Suite, T};

// doc:begin format
fn registration() -> Registration {
    let mut r = Registration::new();
    r.register([
        step05::project().into(),
        hypercase::root("step05").into(),
        step05::malformed().into(),
        format().into(),
    ]);
    r
}

fn format() -> RawSuite {
    Suite {
        name: Name::new("format"),
        description: "Prints each formula back in canonical form.".to_owned(),
        probe: Some(Arc::new(|input: &View| {
            if !sheet::has_formula(input) {
                return Err("no formulas".to_owned());
            }
            Ok(())
        })),
        outputs: vec![
            Output {
                pattern: "formulas.txt".to_owned(),
                description: "Each formula cell and its formula, in cell order.".to_owned(),
                inputs: Some(step05::formulas()),
            },
            Output {
                pattern: "error.txt".to_owned(),
                description: "Why the sheet doesn't parse.".to_owned(),
                inputs: Some(Inputs::FromPositions),
            },
        ],
        run: Arc::new(|t: &T, input: &View| {
            let p = match sheet::parse(input) {
                Ok(p) => p,
                Err(err) => {
                    if !t.has(&[step05::malformed()]) {
                        t.error(format!("can't parse the sheet: {err}"));
                    }
                    t.write_error(err);
                    return;
                }
            };
            if t.has(&[step05::malformed()]) {
                t.error("parsed a malformed sheet");
            }
            t.write_file("formulas.txt", sheet::format(&p));
        }),
        classifier: None,
    }
    .raw(Name::new("sheet"))
}

// doc:end format

fn main() {
    hypercase::main(registration)
}
