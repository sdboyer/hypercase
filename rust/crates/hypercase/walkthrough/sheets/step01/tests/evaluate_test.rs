// Ported from github.com/sdboyer/hypercase/walkthrough/sheets/step01/evaluate_test.go (368a072).
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

// walkthrough/sheets/step01/tests/evaluate_test.rs

use sheet::Values;

struct Test {
    name: &'static str,
    cells: &'static [(&'static str, &'static str)],
    want: Values,
}

#[test]
fn test_evaluate() {
    let tests = [
        Test {
            name: "twice",
            cells: &[("A1", "=B1*2"), ("B1", "3")],
            want: Values::from([("A1", 6.0), ("B1", 3.0)]),
        },
        Test {
            name: "prices",
            cells: &[("A1", "4"), ("B1", "6"), ("C1", "=A1+B1")],
            want: Values::from([("A1", 4.0), ("B1", 6.0), ("C1", 10.0)]),
        },
    ];
    for tt in tests {
        let got = match sheet::eval_cells(tt.cells.iter().copied()) {
            Ok(got) => got,
            Err(err) => panic!("{}: {err}", tt.name),
        };
        assert_eq!(got, tt.want, "{}", tt.name);
    }
}
