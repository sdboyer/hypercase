// Ported from github.com/sdboyer/hypercase/walkthrough/sheets/step12/corpus_test.go (95db1046).
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

// walkthrough/sheets/step12/tests/corpus_test.rs

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use hypercase::archive::{Name, Outcome};
use hypercase::decl::{Output, Property};
use hypercase::{
    Hypercase, Check, Classifier, Hypothesis, Polarity, Predicate, Prediction, Registration, RunResult,
    Suite, T,
};

// doc:begin register
fn registration() -> Registration {
    let mut r = Registration::new();
    r.register([
        step12::project().into(),
        hypercase::root("step12").into(),
        hypercase::root_package().into(),
        step12::malformed().into(),
        step12::circular().into(),
        step12::dangling().into(),
        step12::unterminated().into(),
        step12::stray_quote().into(),
        step12::out_of_range().into(),
        step12::sheet_format().into(),
        step12::csv_format().into(),
        hypercase::own([
            step12::import().into(),
            step12::parse().into(),
            step12::resolve().into(),
            evaluate().into(),
        ])
        .into(),
        hypercase::own([step12::looped().into(), step12::renamed().into()]).into(),
        hypercase::own([codes().into()]).into(),
        cyclic().into(),
        hypercase::own([circular().into()]).into(),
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
            inputs: Some(step12::cells()),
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

// doc:begin hypothesis
fn cyclic() -> Property {
    Property {
        name: Name::new("cyclic"),
        description: "Some cell's formula refers back to itself, directly or through other cells."
            .to_owned(),
    }
}

fn circular() -> Hypothesis {
    Hypothesis {
        name: Name::new("circular"),
        description: "resolve refuses a sheet with a cycle and accepts one without, evaluate is stopped at resolve on a sheet with a cycle, and print's outcome doesn't depend on whether a sheet has one.".to_owned(),
        property: cyclic(),
        predicate: Some(has_cycle().into()),
        predictions: vec![
            Prediction {
                test: Name::new("resolve"),
                p: "passed; codes S201".to_owned(),
                anti_p: "passed".to_owned(),
                same_outcome: false,
            },
            Prediction {
                test: Name::new("evaluate"),
                p: "stopped resolve".to_owned(),
                anti_p: String::new(),
                same_outcome: false,
            },
            Prediction {
                test: Name::new("print"),
                p: String::new(),
                anti_p: String::new(),
                same_outcome: true,
            },
        ],
    }
}

// doc:end hypothesis

// doc:begin predicate
fn has_cycle() -> Predicate<sheet::Parsed> {
    Predicate {
        description: "Neither where a formula refers to a missing cell, which resolve reports before any cycle; P where the formulas make a cycle; anti-P otherwise.".to_owned(),
        classify: Arc::new(|p: &sheet::Parsed| {
            let refs = p.refs();
            if refs.values().flatten().any(|r| !refs.contains_key(r)) {
                return Ok(Polarity::Neither);
            }
            let mut state = BTreeMap::new();
            for c in refs.keys() {
                if on_cycle(&refs, &mut state, c) {
                    return Ok(Polarity::P);
                }
            }
            Ok(Polarity::AntiP)
        }),
    }
}

/// Whether the references from `c`, followed depth first, come back to a
/// cell whose references are still being visited. `state` is 1 for such a
/// cell, and 2 for one whose references have all been visited. Every cell
/// a formula of `refs` refers to is a cell of `refs`.
fn on_cycle<'a>(
    refs: &'a BTreeMap<String, Vec<String>>,
    state: &mut BTreeMap<&'a str, u8>,
    c: &'a str,
) -> bool {
    if let Some(&s) = state.get(c) {
        return s == 1;
    }
    state.insert(c, 1);
    for r in &refs[c] {
        if on_cycle(refs, state, r) {
            return true;
        }
    }
    state.insert(c, 2);
    false
}

// doc:end predicate

fn main() {
    hypercase::main(registration)
}
