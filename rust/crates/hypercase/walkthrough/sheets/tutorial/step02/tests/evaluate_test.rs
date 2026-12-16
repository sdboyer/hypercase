// Ported from github.com/sdboyer/hypercase/walkthrough/sheets/tutorial/step02/evaluate_test.go (95db1046).
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

// walkthrough/sheets/tutorial/step02/tests/evaluate_test.rs

use std::path::Path;

struct Test {
    name: &'static str,
    input: &'static str,
}

#[test]
fn test_evaluate() {
    let tests = [
        Test {
            name: "twice",
            input: "
  |    A    |    B    |
--+---------+---------+
1 | =B1*2   | 3       |
2 |         |         |
",
        },
        Test {
            name: "prices",
            input: "
  |    A    |    B    |
--+---------+---------+
1 | 4       | 6       |
2 | =A1+B1  |         |
",
        },
    ];
    for tt in tests {
        let got = sheet::eval_table(tt.input).unwrap_or_else(|err| panic!("{}: {err}", tt.name));
        let want_path = Path::new("testdata").join(format!("{}_golden.txt", tt.name));
        let want = std::fs::read(&want_path).unwrap_or_else(|err| panic!("{}: {err}", tt.name));
        assert!(
            got.as_bytes() == want,
            "{} differs:\ngot:\n{got}\nwant:\n{}",
            want_path.display(),
            String::from_utf8_lossy(&want)
        );
    }
}
