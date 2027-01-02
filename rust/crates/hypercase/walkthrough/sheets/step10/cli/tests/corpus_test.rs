// Ported from github.com/sdboyer/hypercase/walkthrough/sheets/step10/cli/corpus_test.go (95db1046).
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

// walkthrough/sheets/step10/cli/tests/corpus_test.rs

use std::sync::Arc;

use hypercase::archive::Name;
use hypercase::decl::{FormatType, Inputs, Output};
use hypercase::{Registration, Suite, T};
use step10::Sheet;

fn registration() -> Registration {
    let mut r = Registration::new();
    r.register([
        step10::project().into(),
        hypercase::root("step10").into(),
        step10::malformed().into(),
        step10::circular().into(),
        step10::dangling().into(),
        step10::sheet_format().into(),
        step10::csv_format().into(),
        hypercase::r#use([step10::import().into()]).into(), // computed here; import's sections are left alone
        hypercase::own([calc().into()]).into(),
    ]);
    r
}

fn calc() -> Suite<Sheet> {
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
        run: Arc::new(|t: &T, input: &Sheet| {
            let err = sheet::calc(input.view(), &mut t.stdout(), &mut t.stderr()).err();
            let msg = err.as_ref().map(|err| err.to_string());
            if let Some(err) = err {
                t.write_error(err);
            }
            let bad = t.has(&[step10::malformed(), step10::circular(), step10::dangling()]);
            match msg {
                Some(msg) if !bad => t.error(format!("calc failed: {msg}")),
                None if bad => t.error("calc ran a sheet it can't compute"),
                _ => {}
            }
        }),
        classifier: None,
    }
}

fn main() {
    hypercase::main(registration)
}
