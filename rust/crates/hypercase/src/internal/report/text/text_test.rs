// Ported from github.com/sdboyer/hypercase/internal/report/text_test.go (95db1046).
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

use super::super::{Change, Problem, Rank, Report};

fn problem(at: &str, r#where: &str, msg: &str) -> Problem {
    Problem {
        at: at.to_owned(),
        r#where: r#where.to_owned(),
        msg: msg.to_owned(),
        ..Problem::default()
    }
}

/// Go: TestWriteText. The plain text gives the problems first, under one
/// heading, by revision in the report's order, each with its place where
/// it has one, then the ranked changes. With no problems, it gives the
/// changes alone.
#[test]
fn test_write_text() {
    let changes = vec![Change {
        rank: Rank::Appeared,
        input: "sheet/x".to_owned(),
        test: "calc".to_owned(),
        after: b"passed".to_vec(),
        ..Change::default()
    }];
    for (name, problems, want) in [
        ("none", Vec::new(), "appeared\n  sheet/x calc: passed\n"),
        (
            "both revisions",
            vec![
                problem(
                    "b",
                    "testdata/sheet/x.txtar, gaps, line 1",
                    "the line names the test y.",
                ),
                problem("b", "", "two registries claim calc."),
                problem(
                    "a",
                    "testdata/sheet/",
                    "the directory holds 1 hypercase of z.",
                ),
            ],
            "problems\n  at b\n    testdata/sheet/x.txtar, gaps, line 1: the line names the test y.\n    two registries claim calc.\n  at a\n    testdata/sheet/: the directory holds 1 hypercase of z.\nappeared\n  sheet/x calc: passed\n",
        ),
    ] {
        let r = Report {
            problems,
            changes: changes.clone(),
            ..Report::default()
        };
        let mut b = Vec::new();
        r.write_text(&mut b)
            .unwrap_or_else(|err| panic!("{name}: {err}"));
        let got = String::from_utf8(b).expect("the text is UTF-8");
        assert_eq!(got, want, "{name}");
    }
}
