// Ported from github.com/sdboyer/hypercase/walkthrough/sheets/step02/evaluate_test.go (368a072).
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

// walkthrough/sheets/step02/tests/evaluate_test.rs

// Note for the Rust edition of the walkthrough: Go's step 2 switches with a
// `-update` test flag, which a libtest test binary can't take (it refuses
// any flag it doesn't define), so the switch here is the UPDATE environment
// variable. Go's step 3 motivates the project's update variable by the flag
// covering one package ("go test ./... -update fails ... in every package
// whose tests don't define the flag"); an environment variable reaches
// every package, so that motivation needs recasting.

use std::path::Path;

/// Set to rewrite the golden files instead of comparing with them.
const UPDATE: &str = "UPDATE";

fn update() -> bool {
    std::env::var_os(UPDATE).is_some_and(|v| !v.is_empty())
}

#[test]
fn test_evaluate() {
    let tests: &[(&str, &[(&str, &str)])] = &[
        ("twice", &[("A1", "=B1*2"), ("B1", "3")]),
        ("prices", &[("A1", "4"), ("B1", "6"), ("C1", "=A1+B1")]),
    ];
    for &(name, cells) in tests {
        let values = match sheet::eval_cells(cells.iter().copied()) {
            Ok(values) => values,
            Err(err) => panic!("{name}: {err}"),
        };
        let got = values.format();
        let golden = Path::new("testdata").join(format!("{name}.golden"));
        if update() {
            if let Err(err) = std::fs::write(&golden, &got) {
                panic!("{name}: {err}");
            }
            continue;
        }
        let want = match std::fs::read(&golden) {
            Ok(want) => want,
            Err(err) => panic!("{name}: {err}"),
        };
        assert!(
            got == want,
            "{} differs:\ngot:\n{}\nwant:\n{}\n\
             If the change is intended, run {UPDATE}=1 cargo test -p step02 and read the diff.",
            golden.display(),
            String::from_utf8_lossy(&got),
            String::from_utf8_lossy(&want),
        );
    }
}
