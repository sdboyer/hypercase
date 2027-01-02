// Ported from github.com/sdboyer/hypercase/walkthrough/sheets/step11/corpus_test.go (95db1046).
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

// walkthrough/sheets/step11/tests/corpus_test.rs

use std::collections::BTreeSet;
use std::sync::Arc;

use hypercase::archive::{Name, Outcome};
use hypercase::decl::Output;
use hypercase::{Hypercase, Check, Classifier, Registration, RunResult, Suite, T};

// doc:begin register
fn registration() -> Registration {
    let mut r = Registration::new();
    r.register([
        step11::project().into(),
        hypercase::root("step11").into(),
        hypercase::root_package().into(),
        step11::malformed().into(),
        step11::circular().into(),
        step11::dangling().into(),
        step11::unterminated().into(),
        step11::stray_quote().into(),
        step11::out_of_range().into(),
        step11::sheet_format().into(),
        step11::csv_format().into(),
        hypercase::own([
            step11::import().into(),
            step11::parse().into(),
            step11::resolve().into(),
            evaluate().into(),
        ])
        .into(),
        hypercase::own([step11::looped().into(), step11::renamed().into()]).into(),
        hypercase::own([codes().into()]).into(),
    ]);
    r
}

// doc:end register

fn evaluate() -> Suite<sheet::Graph> {
    Suite {
        name: Name::new("evaluate"),
        description: "Evaluates every cell of the sheet.".to_owned(),
        probe: None,
        outputs: vec![Output {
            pattern: "values.txt".to_owned(),
            description: "Each cell's value, one per line, in cell order.".to_owned(),
            inputs: Some(step11::cells()),
        }],
        run: Arc::new(|t: &T, g: &sheet::Graph| {
            t.write_file("values.txt", g.evaluate().format());
        }),
        classifier: Some(Classifier {
            name: Name::new("div-zero"),
            description: "Adds div-zero when some cell divides by zero.".to_owned(),
            classify: Arc::new(|_g: &sheet::Graph, got: &RunResult| {
                const DIV_ZERO: &[u8] = b"#DIV/0!";
                let values = got.file("values.txt").unwrap_or_default();
                if values.windows(DIV_ZERO.len()).any(|w| w == DIV_ZERO) {
                    return Ok(Some("div-zero".to_owned()));
                }
                Ok(None)
            }),
        }),
    }
}

fn codes() -> Check {
    Check {
        name: Name::new("codes"),
        description: "Every code the formula evaluator and the CSV importer define is the code of some hypercase's error.".to_owned(),
        run: Arc::new(|hypercases: &[Hypercase]| {
            let mut seen = BTreeSet::new();
            for c in hypercases {
                // empty unless the hypercase's test wrote an error
                for code in c.outcome.iter().filter_map(Outcome::codes).flatten() {
                    seen.insert(code.as_bytes());
                }
            }
            let (mut found, mut missing) = (Vec::new(), Vec::new());
            for &code in sheet::CODES.iter().chain(sheet::CSV_CODES) {
                if seen.contains(code.as_bytes()) {
                    found.push(code.to_owned());
                } else {
                    missing.push(code);
                }
            }
            if !missing.is_empty() {
                return Err(format!("no hypercase's error has {}", missing.join(", ")).into());
            }
            Ok(found)
        }),
    }
}

fn main() {
    hypercase::main(registration)
}
