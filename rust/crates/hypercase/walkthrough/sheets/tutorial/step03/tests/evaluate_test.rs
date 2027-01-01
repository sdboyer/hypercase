// Ported from github.com/sdboyer/hypercase/walkthrough/sheets/tutorial/step03/evaluate_test.go (95db1046).
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

// walkthrough/sheets/tutorial/step03/tests/evaluate_test.rs

use std::sync::Arc;

use hypercase::archive::{Name, View};
use hypercase::decl::{Inputs, Output};
use hypercase::{RawSuite, Registration, Suite, T};

fn registration() -> Registration {
    let mut r = Registration::new();
    r.register([
        tutorial::project().into(),
        // Root directory that anchors this suite's corpus files.
        hypercase::root("tutorial/step03").into(),
        // Checks the whole corpus root for unused inputs and stale outputs.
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
            pattern: "table.txt".to_owned(),
            description: "The evaluated sheet as a fixed-width ASCII table.".to_owned(),
            // Which input files this output depends on.
            inputs: Some(Inputs::All),
        }],
        run: Arc::new(|t: &T, input: &View| {
            let out = sheet::eval_table_fs(input).unwrap_or_else(|err| t.fatal(err));
            t.write_file("table.txt", out);
        }),
        classifier: None,
    }
    .raw(Name::new("sheet"))
}

// Runs every hypercase registered in this package.
fn main() {
    hypercase::main(registration)
}
