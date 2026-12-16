// Ported from github.com/sdboyer/hypercase/walkthrough/sheets/tutorial/step01/evaluate_test.go (95db1046).
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

// walkthrough/sheets/tutorial/step01/tests/evaluate_test.rs

struct Test {
    name: &'static str,
    input: &'static str,
    out: &'static str,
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
            out: "
  |    A    |    B    |
--+---------+---------+
1 | 6       | 3       |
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
            out: "
  |    A    |    B    |
--+---------+---------+
1 | 4       | 6       |
2 | 10      |         |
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
        let want = tt.out.strip_prefix('\n').unwrap_or(tt.out);
        if got != want {
            errs.push(format!("{}: got:\n{got}\nwant:\n{want}", tt.name));
        }
    }
    assert!(errs.is_empty(), "{}", errs.join("\n"));
}
