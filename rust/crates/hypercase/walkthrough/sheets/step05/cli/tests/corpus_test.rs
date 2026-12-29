// Ported from github.com/sdboyer/hypercase/walkthrough/sheets/step05/cli/corpus_test.go (38d7609).
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

// walkthrough/sheets/step05/cli/tests/corpus_test.rs

use std::sync::Arc;

use hypercase::archive::{Name, View};
use hypercase::decl::{Inputs, Output};
use hypercase::{RawSuite, Registration, Suite, T};

// doc:begin calc
fn registration() -> Registration {
    let mut r = Registration::new();
    r.register([
        step05::project().into(),
        hypercase::root("step05").into(),
        step05::malformed().into(),
        step05::circular().into(),
        step05::dangling().into(),
        calc().into(),
    ]);
    r
}

fn calc() -> RawSuite {
    Suite {
        name: Name::new("calc"),
        description: "Runs the calc command on the sheet.".to_owned(),
        probe: None,
        outputs: vec![
            Output {
                pattern: "stdout.txt".to_owned(),
                description: "The sheet's values as CSV, one row per line.".to_owned(),
                inputs: Some(Inputs::All),
            },
            Output {
                pattern: "stderr.txt".to_owned(),
                description: "A warning for each cell that divides by zero.".to_owned(),
                inputs: Some(Inputs::All),
            },
            Output {
                pattern: "error.txt".to_owned(),
                description: "Why calc failed.".to_owned(),
                inputs: Some(Inputs::FromPositions),
            },
        ],
        run: Arc::new(|t: &T, input: &View| {
            let err = sheet::calc(input, &mut t.stdout(), &mut t.stderr()).err();
            let msg = err.as_ref().map(|err| err.to_string());
            if let Some(err) = err {
                t.write_error(err);
            }
            let bad = t.has(&[step05::malformed(), step05::circular(), step05::dangling()]);
            match msg {
                Some(msg) if !bad => t.error(format!("calc failed: {msg}")),
                None if bad => t.error("calc ran a sheet it can't compute"),
                _ => {}
            }
        }),
        classifier: None,
    }
    .raw(Name::new("sheet"))
}

// doc:end calc

fn main() {
    hypercase::main(registration)
}
