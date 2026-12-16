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
    // Each case's failure is collected, as Go's t.Run reports each
    // subtest's, so that one failing case doesn't hide the rest.
    let mut errs = Vec::new();
    for tt in tests {
        let got = match sheet::eval_table(tt.input) {
            Ok(got) => got,
            Err(err) => {
                errs.push(format!("{}: {err}", tt.name));
                continue;
            }
        };
        let want_path = Path::new("testdata").join(format!("{}_golden.txt", tt.name));
        let want = match std::fs::read(&want_path) {
            Ok(want) => want,
            Err(err) => {
                errs.push(format!("{}: {err}", tt.name));
                continue;
            }
        };
        if got.as_bytes() != want {
            errs.push(format!(
                "{} differs:\ngot:\n{got}\nwant:\n{}",
                want_path.display(),
                String::from_utf8_lossy(&want)
            ));
        }
    }
    assert!(errs.is_empty(), "{}", errs.join("\n"));
}
